//! Strictly-typed [`StaticAbility`] parser for `v2`.

use crate::ast::TurnStepAst;
use crate::v2::cost::parse_cost_list;
use crate::v2::filter::{
    parse_keyword_list, parse_object_filter, parse_subject_ref, parse_zone_ref,
};
use crate::v2::ir::{
    ActivationAbilityCategory, ActivationCostScope, CastPermissionMode, ConditionExpr,
    ConditionFlag, EventCheckKind, FilterPredicate, FilterStaticKind, HandSizeRule, LevelMarker,
    ObjectFilter, PlayerRef, PlayerRestrictionKind, RuleRestrictionKind, StaticAbility,
    StaticFlagKind, SubjectRef, SubjectStaticRule, TriggerModifierKind, ValueExpr, VarName,
    VisibilityKind,
};
use crate::v2::parser::{PResult, TokenStream, opt, try_parse};
use crate::v2::value::parse_value_expr;

/// Parse one strictly-typed [`StaticAbility`] sentence (fail-closed: zero leftover tokens).
pub(crate) mod cond_ext;
mod cost_modifiers;
mod global_rules;
mod player_rules;
mod subject_rules;
mod subject_rules_ext;
use cond_ext::{parse_static_condition, parse_static_scale_expr, parse_static_value_expr};
use cost_modifiers::{parse_cost_modifier, parse_next_spell_modifier};
use global_rules::parse_global_static_ability;
pub(crate) use global_rules::parse_gotcha_static;
use player_rules::parse_player_static_ability;

pub(super) fn and_cond(prev: Option<ConditionExpr>, extra: ConditionExpr) -> ConditionExpr {
    match prev {
        Some(p) => ConditionExpr::And(Box::new(p), Box::new(extra)),
        None => extra,
    }
}

pub(super) fn merge_cond(
    prev: Option<ConditionExpr>,
    extra: Option<ConditionExpr>,
) -> Option<ConditionExpr> {
    match extra {
        Some(c) => Some(and_cond(prev, c)),
        None => prev,
    }
}

pub(super) fn wrap_compound(mut parts: Vec<StaticAbility>) -> StaticAbility {
    if parts.len() == 1 {
        parts.remove(0)
    } else {
        StaticAbility::Compound(parts)
    }
}

pub(super) fn bound_player_for_inner_cond(player: PlayerRef) -> PlayerRef {
    match player {
        PlayerRef::EachPlayer
        | PlayerRef::EachOpponent
        | PlayerRef::EachOtherPlayer
        | PlayerRef::EachOtherOpponent
        | PlayerRef::AnyPlayer
        | PlayerRef::AnyOpponent => PlayerRef::ThatPlayer,
        other => other,
    }
}

pub(crate) fn primary_subject_of_static(st: &StaticAbility) -> Option<&SubjectRef> {
    match st {
        StaticAbility::ContinuousModifyPT { subject, .. }
        | StaticAbility::GrantKeywords { subject, .. }
        | StaticAbility::GrantAbility { subject, .. }
        | StaticAbility::SetSubtypes { subject, .. }
        | StaticAbility::SetCardTypes { subject, .. }
        | StaticAbility::RemoveAllAbilities { subject, .. }
        | StaticAbility::SetBasePT { subject, .. }
        | StaticAbility::EntersWithCountersStatic { subject, .. }
        | StaticAbility::SubjectRule { subject, .. }
        | StaticAbility::BaseStatSingle { subject, .. }
        | StaticAbility::IsCopyOf { subject, .. }
        | StaticAbility::HasAbilitiesOf { subject, .. }
        | StaticAbility::BlockAsThoughKeyword { subject, .. }
        | StaticAbility::HasAllNonlegendaryCreatureNames(subject)
        | StaticAbility::SetNameStatic { subject, .. }
        | StaticAbility::CanAttackPlayersAsThoughNoDefender { subject, .. }
        | StaticAbility::HasFullTextOf { subject, .. }
        | StaticAbility::HasStatsAndTypesOf { subject, .. }
        | StaticAbility::HasAbilitiesOfStickers { subject, .. }
        | StaticAbility::AssignCombatDamageFlexible { subject, .. } => Some(subject),
        StaticAbility::RuleRestriction {
            subject: Some(subject),
            ..
        }
        | StaticAbility::ZoneCastPermission {
            subject: Some(subject),
            ..
        } => Some(subject),
        StaticAbility::Conditional { inner, .. } | StaticAbility::BindVariable { inner, .. } => {
            primary_subject_of_static(inner)
        }
        StaticAbility::Compound(items) => items.iter().find_map(primary_subject_of_static),
        _ => None,
    }
}

fn rewrite_anaphora_subject_ref(subj: &mut SubjectRef, target: &SubjectRef) {
    if matches!(
        subj,
        SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It | crate::v2::ir::AnaphoraRef::Them)
    ) {
        *subj = target.clone();
    }
}

/// Resolve plural pronoun `"they"` in a follow-up static sentence (e.g. Radiant Destiny:
/// "Creatures you control of the chosen type get +1/+1. As long as you have the city's
/// blessing, they also have vigilance.") when the preceding static sentence in the same
/// paragraph has a plural object subject and the follow-up sentence parsed `"they"` as
/// `SubjectRef::Player(PlayerRef::ThatPlayer)` or `SubjectRef::Anaphora(AnaphoraRef::Them)`.
pub(crate) fn rewrite_plural_anaphora_in_static(st: &mut StaticAbility, target: &SubjectRef) {
    if !matches!(
        target,
        SubjectRef::All(_) | SubjectRef::Each(_) | SubjectRef::Group(_)
    ) {
        return;
    }
    match st {
        StaticAbility::GrantKeywords {
            subject, keywords, ..
        } => {
            let any_non_player_kw = keywords.iter().any(|k| {
                !matches!(
                    k.kind,
                    crate::v2::ir::KeywordKind::Hexproof
                        | crate::v2::ir::KeywordKind::Shroud
                        | crate::v2::ir::KeywordKind::Protection
                )
            });
            if matches!(
                subject,
                SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::Them)
            ) || (any_non_player_kw
                && matches!(subject, SubjectRef::Player(PlayerRef::ThatPlayer)))
            {
                *subject = target.clone();
            }
        }
        StaticAbility::ContinuousModifyPT { subject, .. }
        | StaticAbility::GrantAbility { subject, .. }
        | StaticAbility::SetSubtypes { subject, .. }
        | StaticAbility::SetCardTypes { subject, .. }
        | StaticAbility::RemoveAllAbilities { subject, .. }
        | StaticAbility::SetBasePT { subject, .. } => {
            if matches!(
                subject,
                SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::Them)
                    | SubjectRef::Player(PlayerRef::ThatPlayer)
            ) {
                *subject = target.clone();
            }
        }
        StaticAbility::Conditional { inner, .. } | StaticAbility::BindVariable { inner, .. } => {
            rewrite_plural_anaphora_in_static(inner, target);
        }
        StaticAbility::Compound(items) => {
            for item in items {
                rewrite_plural_anaphora_in_static(item, target);
            }
        }
        _ => {}
    }
}

pub(crate) fn rewrite_anaphora_subject_in_static(st: &mut StaticAbility, target: &SubjectRef) {
    match st {
        StaticAbility::ContinuousModifyPT { subject, .. }
        | StaticAbility::GrantKeywords { subject, .. }
        | StaticAbility::GrantAbility { subject, .. }
        | StaticAbility::SetSubtypes { subject, .. }
        | StaticAbility::SetCardTypes { subject, .. }
        | StaticAbility::RemoveAllAbilities { subject, .. }
        | StaticAbility::SetBasePT { subject, .. }
        | StaticAbility::EntersWithCountersStatic { subject, .. }
        | StaticAbility::SubjectRule { subject, .. }
        | StaticAbility::BaseStatSingle { subject, .. }
        | StaticAbility::IsCopyOf { subject, .. }
        | StaticAbility::HasAbilitiesOf { subject, .. }
        | StaticAbility::BlockAsThoughKeyword { subject, .. }
        | StaticAbility::HasAllNonlegendaryCreatureNames(subject)
        | StaticAbility::SetNameStatic { subject, .. }
        | StaticAbility::CanAttackPlayersAsThoughNoDefender { subject, .. }
        | StaticAbility::HasFullTextOf { subject, .. }
        | StaticAbility::HasStatsAndTypesOf { subject, .. }
        | StaticAbility::HasAbilitiesOfStickers { subject, .. }
        | StaticAbility::AssignCombatDamageFlexible { subject, .. } => {
            rewrite_anaphora_subject_ref(subject, target);
        }
        StaticAbility::RuleRestriction {
            subject: Some(subject),
            ..
        }
        | StaticAbility::ZoneCastPermission {
            subject: Some(subject),
            ..
        } => {
            rewrite_anaphora_subject_ref(subject, target);
        }
        StaticAbility::Conditional { inner, .. } | StaticAbility::BindVariable { inner, .. } => {
            rewrite_anaphora_subject_in_static(inner, target);
        }
        StaticAbility::Compound(items) => {
            for item in items {
                rewrite_anaphora_subject_in_static(item, target);
            }
        }
        _ => {}
    }
}

/// Eat an optional trailing mana-ability exclusion clause (`unless they're mana abilities`,
/// `except mana abilities`, `that aren't mana abilities`).
pub(crate) fn eat_except_mana_abilities(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_any_phrase(&[
        &["unless", "they're", "mana", "abilities"],
        &["unless", "it's", "a", "mana", "ability"],
        &["except", "mana", "abilities"],
        &["that", "aren't", "mana", "abilities"],
    ])
}

/// Eat `with {T} in their costs` / `that have {T} in their activation costs`.
pub(crate) fn eat_with_tap_in_cost(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if (ts.eat_word("with") || ts.eat_phrase(&["that", "have"]) || ts.eat_phrase(&["that", "has"]))
        && matches!(
            ts.peek().map(|t| &t.kind),
            Some(crate::v2::lexer::TokenKind::Mana(
                crate::v2::ir::ManaSymbol::Tap
            ))
        )
    {
        ts.next_tok();
        if ts.eat_any_phrase(&[
            &["in", "their", "costs"],
            &["in", "its", "cost"],
            &["in", "their", "activation", "costs"],
            &["in", "its", "activation", "cost"],
        ]) {
            return true;
        }
    }
    ts.restore(cp);
    false
}

fn eat_to_cast_or_activate(ts: &mut TokenStream<'_>) -> Option<bool> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["to", "cast", "spells", "or"]) {
        let _ = ts.eat_word("to");
        if ts.eat_phrase(&["activate", "abilities"]) {
            let except_mana = eat_except_mana_abilities(ts);
            return Some(except_mana);
        }
    }
    ts.restore(cp);
    None
}

fn eat_as_self_target_as_cast(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    let is_self_target = ts.eat_word("as")
        && ((ts.eat_tilde() && ts.eat_phrase(&["'s", "target"]))
            || ts.eat_phrase(&["this", "spell's", "target"]));
    if is_self_target
        && ts.eat_phrase(&["as", "you", "cast"])
        && (ts.eat_word("it") || ts.eat_tilde())
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_attached_or_object_filter(ts: &mut TokenStream<'_>) -> PResult<ObjectFilter> {
    let cp = ts.checkpoint();
    if ts.eat_word("enchanted") || ts.eat_word("equipped") {
        let types = if ts.eat_word("creature") {
            crate::ast::CardTypeMask::CREATURE
        } else if ts.eat_word("artifact") {
            crate::ast::CardTypeMask::ARTIFACT
        } else if ts.eat_word("land") {
            crate::ast::CardTypeMask::LAND
        } else if ts.eat_word("enchantment") {
            crate::ast::CardTypeMask::ENCHANTMENT
        } else if ts.eat_word("planeswalker") {
            crate::ast::CardTypeMask::PLANESWALKER
        } else if ts.eat_word("permanent") {
            crate::ast::CardTypeMask::EMPTY
        } else {
            ts.restore(cp);
            return parse_object_filter(ts);
        };
        return Ok(ObjectFilter {
            any_types: types,
            any_permanent: types.is_empty(),
            predicates: vec![FilterPredicate::IsAttachedHost],
            ..Default::default()
        });
    }
    ts.restore(cp);
    parse_object_filter(ts)
}

fn parse_min_mana_floor_sentence(ts: &mut TokenStream<'_>) -> Option<u8> {
    let cp = ts.checkpoint();
    let _ = ts.eat_period();
    if ts.eat_phrase(&["this", "effect", "can't", "reduce", "the"])
        && (ts.eat_phrase(&[
            "mana",
            "in",
            "that",
            "ability's",
            "activation",
            "cost",
            "to",
            "less",
            "than",
        ]) || ts.eat_phrase(&["mana", "in", "that", "cost", "to", "less", "than"])
            || ts.eat_phrase(&["amount", "of", "mana", "to", "less", "than"])
            || ts.eat_phrase(&["cost", "to", "less", "than"]))
        && let Some(n) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
        && ts.eat_word("mana")
    {
        return Some(n);
    }
    ts.restore(cp);
    None
}

fn parse_optional_activator_clause(ts: &mut TokenStream<'_>) -> Option<PlayerRef> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["you", "activate"]) {
        return Some(PlayerRef::You);
    }
    if ts.eat_phrase(&["your", "opponents", "activate"])
        || ts.eat_phrase(&["opponents", "activate"])
    {
        return Some(PlayerRef::EachOpponent);
    }
    if ts.eat_phrase(&["players", "activate"]) {
        return Some(PlayerRef::EachPlayer);
    }
    ts.restore(cp);
    None
}

fn parse_activation_cost_modifier_static(
    ts: &mut TokenStream<'_>,
    condition: Option<ConditionExpr>,
) -> PResult<StaticAbility> {
    let cp = ts.checkpoint();
    // 1. `This cost is reduced by {M} [for each ...]`
    if ts.eat_phrase(&["this", "cost", "is", "reduced", "by"])
        && let Some(delta) = ts.eat_mana_cost()
    {
        let scale = opt(ts, parse_static_scale_expr);
        return Ok(StaticAbility::ActivationCostModifier {
            scope: ActivationCostScope::ThisAbility,
            activator: None,
            delta,
            less: true,
            scale,
            min_mana: None,
            condition,
        });
    }
    ts.restore(cp);

    // 2. `~'s equip ability costs / equip abilities cost {M} less/more to activate [if it targets <flt>]`
    if ts.eat_tilde()
        && ts.eat_any_phrase(&[
            &["'s", "equip", "ability", "costs"],
            &["'s", "equip", "abilities", "cost"],
        ])
        && let Some(delta) = ts.eat_mana_cost()
    {
        let less = if ts.eat_phrase(&["less", "to", "activate"]) {
            Some(true)
        } else if ts.eat_phrase(&["more", "to", "activate"]) {
            Some(false)
        } else {
            None
        };
        if let Some(less) = less {
            let mut scope = ActivationCostScope::SelfEquip {
                target_filter: None,
            };
            let mut extra_cond = None;
            if ts.eat_phrase(&["if", "it", "targets"]) {
                if ts.eat_tilde() {
                    scope = ActivationCostScope::SelfEquip {
                        target_filter: Some(Box::new(ObjectFilter {
                            predicates: vec![FilterPredicate::NamedSelf],
                            ..Default::default()
                        })),
                    };
                } else if let Ok(tgt) = try_parse(ts, parse_attached_or_object_filter) {
                    scope = ActivationCostScope::SelfEquip {
                        target_filter: Some(Box::new(tgt)),
                    };
                } else {
                    ts.restore(cp);
                    return Err(ts.err("expected target filter after `if it targets`"));
                }
            } else if ts.eat_word("if") {
                if let Ok(c) = try_parse(ts, parse_static_condition) {
                    extra_cond = Some(c);
                } else {
                    ts.restore(cp);
                    return Err(ts.err("expected condition after `if`"));
                }
            }
            let min_mana = parse_min_mana_floor_sentence(ts);
            return Ok(StaticAbility::ActivationCostModifier {
                scope,
                activator: None,
                delta,
                less,
                scale: None,
                min_mana,
                condition: merge_cond(condition, extra_cond),
            });
        }
    }
    ts.restore(cp);

    // 2a. `Enchanted/Equipped <type>'s activated abilities cost {M} less/more to activate` (`Power Artifact`)
    {
        let ecp = ts.checkpoint();
        if ts.eat_any_word(&["enchanted", "equipped"])
            && let Some(noun_types) =
                ts.peek_word()
                    .and_then(|w| match w.to_ascii_lowercase().as_str() {
                        "artifact's" => Some(crate::ast::CardTypeMask::ARTIFACT),
                        "creature's" => Some(crate::ast::CardTypeMask::CREATURE),
                        "land's" => Some(crate::ast::CardTypeMask::LAND),
                        "enchantment's" => Some(crate::ast::CardTypeMask::ENCHANTMENT),
                        "planeswalker's" => Some(crate::ast::CardTypeMask::PLANESWALKER),
                        "permanent's" => Some(crate::ast::CardTypeMask::EMPTY),
                        _ => None,
                    })
        {
            ts.next_word();
            if ts.eat_phrase(&["activated", "abilities", "cost"])
                && let Some(delta) = ts.eat_mana_cost()
            {
                let less = if ts.eat_phrase(&["less", "to", "activate"]) {
                    Some(true)
                } else if ts.eat_phrase(&["more", "to", "activate"]) {
                    Some(false)
                } else {
                    None
                };
                if let Some(less) = less {
                    let min_mana = parse_min_mana_floor_sentence(ts);
                    return Ok(StaticAbility::ActivationCostModifier {
                        scope: ActivationCostScope::OfObjects {
                            filter: Box::new(ObjectFilter {
                                any_types: noun_types,
                                any_permanent: noun_types.is_empty(),
                                predicates: vec![FilterPredicate::IsAttachedHost],
                                ..Default::default()
                            }),
                            except_mana: false,
                        },
                        activator: None,
                        delta,
                        less,
                        scale: None,
                        min_mana,
                        condition,
                    });
                }
            }
        }
        ts.restore(ecp);
    }

    // 2a2. `The first activated ability [of <flt>] you activate [during your turn | each turn] [that targets <tgt>] costs {M} less/more to activate`
    // (`Professor Hojo`, `Tezzeret, Betrayer of Flesh`)
    {
        let fcp = ts.checkpoint();
        if ts.eat_phrase(&["the", "first", "activated", "ability"]) {
            let source_filter = if ts.eat_word("of") {
                try_parse(ts, parse_attached_or_object_filter).ok()
            } else {
                None
            };
            if ts.eat_phrase(&["you", "activate"]) {
                let mut turn_cond = ConditionExpr::Flag(ConditionFlag::FirstTimeEachTurn);
                if ts.eat_phrase(&["during", "your", "turn"]) {
                    turn_cond = ConditionExpr::And(
                        Box::new(turn_cond),
                        Box::new(ConditionExpr::Flag(ConditionFlag::IsYourTurn)),
                    );
                } else {
                    let _ = ts.eat_phrase(&["each", "turn"]);
                }
                let target_filter = if ts.eat_phrase(&["that", "targets"]) {
                    try_parse(ts, parse_attached_or_object_filter).ok()
                } else {
                    None
                };
                if ts.eat_word("costs")
                    && let Some(delta) = ts.eat_mana_cost()
                {
                    let less = if ts.eat_phrase(&["less", "to", "activate"]) {
                        Some(true)
                    } else if ts.eat_phrase(&["more", "to", "activate"]) {
                        Some(false)
                    } else {
                        None
                    };
                    if let Some(less) = less {
                        let min_mana = parse_min_mana_floor_sentence(ts);
                        let scope = if let Some(tgt) = target_filter {
                            ActivationCostScope::Targeting {
                                equip_only: false,
                                source_filter: source_filter.map(Box::new),
                                target_filter: Box::new(tgt),
                            }
                        } else if let Some(src) = source_filter {
                            ActivationCostScope::OfObjects {
                                filter: Box::new(src),
                                except_mana: false,
                            }
                        } else {
                            ActivationCostScope::Any { except_mana: false }
                        };
                        return Ok(StaticAbility::ActivationCostModifier {
                            scope,
                            activator: Some(PlayerRef::You),
                            delta,
                            less,
                            scale: None,
                            min_mana,
                            condition: Some(and_cond(condition, turn_cond)),
                        });
                    }
                }
            }
        }
        ts.restore(fcp);
    }

    // 2b. `<Category/Keyword> costs <payer> pay cost {M} less/more [for each ...].`
    // Covers `Equip/Cycling/Boast/Ninjutsu/Unearth/Encore/Exhaust/Power-up costs you pay cost {M} less`
    // and spell alternative-cost reductions (`Dash`, `Flashback`, `Blitz`: `Warbringer`, `Catalyst Stone`, `Henzie`).
    {
        let eat_costs_payer = |ts: &mut TokenStream<'_>| -> Option<(PlayerRef, Option<crate::ast::ControllerRelation>)> {
            let pcp = ts.checkpoint();
            if ts.eat_phrase(&["costs", "you", "pay", "cost"]) {
                return Some((PlayerRef::You, Some(crate::ast::ControllerRelation::You)));
            }
            ts.restore(pcp);
            if ts.eat_phrase(&["costs", "your", "opponents", "pay", "cost"])
                || ts.eat_phrase(&["costs", "opponents", "pay", "cost"])
            {
                return Some((
                    PlayerRef::EachOpponent,
                    Some(crate::ast::ControllerRelation::Opponents),
                ));
            }
            ts.restore(pcp);
            if ts.eat_phrase(&["costs", "players", "pay", "cost"]) {
                return Some((PlayerRef::EachPlayer, None));
            }
            ts.restore(pcp);
            None
        };
        const COST_CATEGORIES: &[(&str, ActivationAbilityCategory)] = &[
            ("equip", ActivationAbilityCategory::Equip),
            ("boast", ActivationAbilityCategory::Boast),
            ("cycling", ActivationAbilityCategory::Cycling),
            ("ninjutsu", ActivationAbilityCategory::Ninjutsu),
            ("unearth", ActivationAbilityCategory::Unearth),
            ("encore", ActivationAbilityCategory::Encore),
            ("loyalty", ActivationAbilityCategory::Loyalty),
            ("exhaust", ActivationAbilityCategory::Exhaust),
            ("power-up", ActivationAbilityCategory::PowerUp),
            ("outlast", ActivationAbilityCategory::Outlast),
            ("eternalize", ActivationAbilityCategory::Eternalize),
            ("embalm", ActivationAbilityCategory::Embalm),
            ("plot", ActivationAbilityCategory::Plot),
            ("warp", ActivationAbilityCategory::Warp),
            ("bestow", ActivationAbilityCategory::Bestow),
        ];
        for (word, kind) in COST_CATEGORIES {
            let ccp = ts.checkpoint();
            if ts.eat_word(word)
                && let Some((activator, _)) = eat_costs_payer(ts)
                && let Some(delta) = ts.eat_mana_cost()
            {
                let less_opt = if ts.eat_word("less") {
                    Some(true)
                } else if ts.eat_word("more") {
                    Some(false)
                } else {
                    None
                };
                if let Some(less) = less_opt {
                    let scale = opt(ts, parse_static_scale_expr);
                    let min_mana = parse_min_mana_floor_sentence(ts);
                    return Ok(StaticAbility::ActivationCostModifier {
                        scope: ActivationCostScope::Category {
                            kind: *kind,
                            source_filter: None,
                        },
                        activator: Some(activator),
                        delta,
                        less,
                        scale,
                        min_mana,
                        condition,
                    });
                }
            }
            ts.restore(ccp);
        }
        const SPELL_KW_COSTS: &[(&str, crate::v2::ir::KeywordKind)] = &[
            ("dash", crate::v2::ir::KeywordKind::Dash),
            ("flashback", crate::v2::ir::KeywordKind::Flashback),
            ("blitz", crate::v2::ir::KeywordKind::Blitz),
        ];
        for (word, kw) in SPELL_KW_COSTS {
            let ccp = ts.checkpoint();
            if ts.eat_word(word)
                && let Some((_, ctrl)) = eat_costs_payer(ts)
                && let Some(delta) = ts.eat_mana_cost()
            {
                let less_opt = if ts.eat_word("less") {
                    Some(true)
                } else if ts.eat_word("more") {
                    Some(false)
                } else {
                    None
                };
                if let Some(less) = less_opt {
                    let scale = opt(ts, parse_static_scale_expr);
                    let min_mana = parse_min_mana_floor_sentence(ts);
                    return Ok(StaticAbility::CostModifier {
                        subject: ObjectFilter {
                            any_spell: true,
                            controller: ctrl,
                            required_keywords: vec![*kw],
                            ..Default::default()
                        },
                        self_spell: false,
                        delta,
                        less,
                        scale,
                        min_mana,
                        condition,
                    });
                }
            }
            ts.restore(ccp);
        }
    }
    ts.restore(cp);

    // 3. Category / Activated / Bare `Abilities` scoped cost modifiers
    const CATEGORIES: &[(&[&str], ActivationAbilityCategory)] = &[
        (&["equip", "abilities"], ActivationAbilityCategory::Equip),
        (&["boast", "abilities"], ActivationAbilityCategory::Boast),
        (
            &["cycling", "abilities"],
            ActivationAbilityCategory::Cycling,
        ),
        (
            &["ninjutsu", "abilities"],
            ActivationAbilityCategory::Ninjutsu,
        ),
        (
            &["unearth", "abilities"],
            ActivationAbilityCategory::Unearth,
        ),
        (&["encore", "abilities"], ActivationAbilityCategory::Encore),
        (
            &["loyalty", "abilities"],
            ActivationAbilityCategory::Loyalty,
        ),
        (
            &["exhaust", "abilities"],
            ActivationAbilityCategory::Exhaust,
        ),
        (
            &["power-up", "abilities"],
            ActivationAbilityCategory::PowerUp,
        ),
        (
            &["outlast", "abilities"],
            ActivationAbilityCategory::Outlast,
        ),
        (
            &["eternalize", "abilities"],
            ActivationAbilityCategory::Eternalize,
        ),
        (&["embalm", "abilities"], ActivationAbilityCategory::Embalm),
        (&["plot", "abilities"], ActivationAbilityCategory::Plot),
        (&["warp", "abilities"], ActivationAbilityCategory::Warp),
        (&["bestow", "abilities"], ActivationAbilityCategory::Bestow),
    ];

    let mut category: Option<ActivationAbilityCategory> = None;
    let mut matched_head = false;
    for &(phrase, cat) in CATEGORIES {
        if ts.eat_phrase(phrase) {
            category = Some(cat);
            matched_head = true;
            break;
        }
    }
    if !matched_head && (ts.eat_phrase(&["activated", "abilities"]) || ts.eat_word("abilities")) {
        matched_head = true;
    }

    if matched_head {
        let mut source_filter: Option<ObjectFilter> = None;
        if ts.eat_word("of") {
            let Ok(flt) = try_parse(ts, parse_attached_or_object_filter) else {
                ts.restore(cp);
                return Err(ts.err("expected filter after `abilities of`"));
            };
            source_filter = Some(flt);
        }
        let activator = parse_optional_activator_clause(ts);
        if source_filter.is_none() && ts.eat_word("of") {
            let Ok(flt) = try_parse(ts, parse_attached_or_object_filter) else {
                ts.restore(cp);
                return Err(ts.err("expected filter after `abilities ... of`"));
            };
            source_filter = Some(flt);
        }
        let mut except_mana = eat_except_mana_abilities(ts);
        let mut target_filter: Option<ObjectFilter> = None;
        if ts.eat_phrase(&["that", "target"]) || ts.eat_phrase(&["that", "targets"]) {
            if ts.eat_tilde() {
                target_filter = Some(ObjectFilter {
                    predicates: vec![FilterPredicate::NamedSelf],
                    ..Default::default()
                });
            } else {
                let Ok(tgt) = try_parse(ts, parse_attached_or_object_filter) else {
                    ts.restore(cp);
                    return Err(ts.err("expected target filter after `that target`"));
                };
                target_filter = Some(tgt);
            }
        }
        if !except_mana {
            except_mana = eat_except_mana_abilities(ts);
        }
        if (ts.eat_word("cost") || ts.eat_word("costs"))
            && let Some(delta) = ts.eat_mana_cost()
        {
            let less = if ts.eat_phrase(&["less", "to", "activate"]) {
                Some(true)
            } else if ts.eat_phrase(&["more", "to", "activate"]) {
                Some(false)
            } else {
                None
            };
            if let Some(less) = less {
                if !except_mana {
                    except_mana = eat_except_mana_abilities(ts);
                }
                let scale = opt(ts, parse_static_scale_expr);
                let extra_cond = if ts.eat_word("if") {
                    if let Ok(c) = try_parse(ts, parse_static_condition) {
                        Some(c)
                    } else {
                        ts.restore(cp);
                        return Err(
                            ts.err("expected condition after `if` in activation cost modifier")
                        );
                    }
                } else {
                    None
                };
                if !except_mana {
                    except_mana = eat_except_mana_abilities(ts);
                }
                let where_x = {
                    let wcp = ts.checkpoint();
                    if ts.eat_comma()
                        && ts.eat_phrase(&["where", "x", "is"])
                        && let Ok(val) = try_parse(ts, parse_static_value_expr)
                    {
                        Some(val)
                    } else {
                        ts.restore(wcp);
                        None
                    }
                };
                let min_mana = parse_min_mana_floor_sentence(ts);
                let scope = if let Some(tgt) = target_filter {
                    let equip_only = match category {
                        None => false,
                        Some(ActivationAbilityCategory::Equip) => true,
                        Some(_) => {
                            ts.restore(cp);
                            return Err(
                                ts.err("targeted non-equip category activation cost modifier")
                            );
                        }
                    };
                    ActivationCostScope::Targeting {
                        equip_only,
                        source_filter: source_filter.map(Box::new),
                        target_filter: Box::new(tgt),
                    }
                } else if let Some(kind) = category {
                    if except_mana {
                        ts.restore(cp);
                        return Err(ts.err("category activation cost modifier with mana exclusion"));
                    }
                    ActivationCostScope::Category {
                        kind,
                        source_filter: source_filter.map(Box::new),
                    }
                } else if let Some(flt) = source_filter {
                    ActivationCostScope::OfObjects {
                        filter: Box::new(flt),
                        except_mana,
                    }
                } else {
                    ActivationCostScope::Any { except_mana }
                };
                let inner = StaticAbility::ActivationCostModifier {
                    scope,
                    activator,
                    delta,
                    less,
                    scale,
                    min_mana,
                    condition: merge_cond(condition, extra_cond),
                };
                return Ok(match where_x {
                    Some(expr) => StaticAbility::BindVariable {
                        var: VarName::X,
                        expr,
                        inner: Box::new(inner),
                    },
                    None => inner,
                });
            }
        }
    }
    ts.restore(cp);
    Err(ts.err("not an activation cost modifier"))
}

fn try_trailing_phrase_cond(
    ts: &mut TokenStream<'_>,
    end_trim: usize,
    words: &[&str],
    extra_cond: ConditionExpr,
    condition: &Option<ConditionExpr>,
) -> Option<StaticAbility> {
    let n = words.len();
    if end_trim < ts.pos + n {
        return None;
    }
    let matched = words.iter().enumerate().all(|(i, &w)| {
        matches!(
            ts.tokens[end_trim - n + i].kind,
            crate::v2::lexer::TokenKind::Word(tok) if tok.eq_ignore_ascii_case(w)
        )
    });
    if !matched {
        return None;
    }
    let mut body_ts = ts.sub_stream(&ts.tokens[ts.pos..end_trim - n], ts.stage);
    let merged = and_cond(condition.clone(), extra_cond);
    if let Ok(st) = parse_static_core(&mut body_ts, Some(merged))
        && body_ts.is_eof()
    {
        ts.commit_substream_eof(ts.tokens.len(), &body_ts);
        return Some(st);
    }
    None
}

fn try_trailing_unless(
    ts: &mut TokenStream<'_>,
    body_start: usize,
    end_trim: usize,
    base_cond: Option<ConditionExpr>,
) -> Option<StaticAbility> {
    let u_idx = (body_start + 1..end_trim).find(|&idx| {
        matches!(
            ts.tokens[idx].kind,
            crate::v2::lexer::TokenKind::Word(w) if w.eq_ignore_ascii_case("unless")
        )
    })?;
    let mut cond_ts = ts.sub_stream(&ts.tokens[u_idx + 1..end_trim], ts.stage);
    let c = parse_static_condition(&mut cond_ts).ok()?;
    if !cond_ts.is_eof() {
        return None;
    }
    let merged = and_cond(base_cond, ConditionExpr::Not(Box::new(c)));
    let mut body_ts = ts.sub_stream(&ts.tokens[body_start..u_idx], ts.stage);
    let st = parse_static_core(&mut body_ts, Some(merged)).ok()?;
    if body_ts.is_eof() {
        ts.commit_substream_eof(ts.tokens.len(), &body_ts);
        Some(st)
    } else {
        None
    }
}

fn bind_active_player_anaphora(st: &mut StaticAbility) {
    match st {
        StaticAbility::ZoneCastPermission { player, filter, .. } => {
            if *player == PlayerRef::ThatPlayer {
                *player = PlayerRef::ActivePlayer;
            }
            if let Some(f) = filter
                && f.controller == Some(crate::ast::ControllerRelation::ThatPlayer)
            {
                f.controller = Some(crate::ast::ControllerRelation::ActivePlayer);
            }
        }
        StaticAbility::FilterRule { filter, .. } => {
            if filter.controller == Some(crate::ast::ControllerRelation::ThatPlayer) {
                filter.controller = Some(crate::ast::ControllerRelation::ActivePlayer);
            }
        }
        StaticAbility::PlayerRestriction { player, .. }
        | StaticAbility::VisibilityRule { player, .. }
        | StaticAbility::AdditionalLandPlayStatic { player, .. } => {
            if *player == PlayerRef::ThatPlayer {
                *player = PlayerRef::ActivePlayer;
            }
        }
        StaticAbility::Compound(parts) => {
            for p in parts {
                bind_active_player_anaphora(p);
            }
        }
        StaticAbility::Conditional { inner, .. } | StaticAbility::BindVariable { inner, .. } => {
            bind_active_player_anaphora(inner);
        }
        _ => {}
    }
}

pub fn parse_static_ability(ts: &mut TokenStream<'_>) -> PResult<StaticAbility> {
    let mut during_each_players_turn = false;
    let mut st = parse_static_ability_inner(ts, &mut during_each_players_turn)?;
    if during_each_players_turn {
        bind_active_player_anaphora(&mut st);
    }
    if let StaticAbility::Compound(ref mut parts) = st {
        for idx in 1..parts.len() {
            if let Some(prev_subj) = primary_subject_of_static(&parts[idx - 1]).cloned() {
                rewrite_plural_anaphora_in_static(&mut parts[idx], &prev_subj);
            }
        }
    }
    Ok(st)
}

fn parse_static_ability_inner(
    ts: &mut TokenStream<'_>,
    during_each_players_turn: &mut bool,
) -> PResult<StaticAbility> {
    // Optional leading (possibly stacked!) `During your turn, `, `As long as <condition>, `, or `If <condition>, `
    let mut condition: Option<ConditionExpr> = None;
    loop {
        let lcp = ts.checkpoint();
        if ts.eat_phrase(&["during", "each", "player's", "turn"]) && ts.eat_comma() {
            *during_each_players_turn = true;
            continue;
        }
        ts.restore(lcp);
        let next_cond = if ts.eat_phrase(&["as", "long", "as"]) {
            let c = parse_static_condition(ts)?;
            if !ts.eat_comma() {
                return Err(ts.err("expected `,` after `As long as <condition>`"));
            }
            Some(c)
        } else if ts.eat_phrase(&["while", "attacking"]) && ts.eat_comma() {
            Some(ConditionExpr::SubjectState {
                subject: Box::new(SubjectRef::SelfObject),
                state: crate::v2::ir::ObjectStateKind::Attacking,
            })
        } else if ts.eat_any_phrase(&[
            &["during", "your", "turn"],
            &["during", "each", "of", "your", "turns"],
        ]) && ts.eat_comma()
        {
            Some(ConditionExpr::Flag(ConditionFlag::IsYourTurn))
        } else if ts.eat_phrase(&["during", "turns", "other", "than", "yours"]) && ts.eat_comma() {
            Some(ConditionExpr::Not(Box::new(ConditionExpr::Flag(
                ConditionFlag::IsYourTurn,
            ))))
        } else if ts.eat_phrase(&["during", "combat"]) && ts.eat_comma() {
            Some(ConditionExpr::EventCheck(EventCheckKind::DuringStep(
                TurnStepAst::BeginningOfCombat,
            )))
        } else if ts.eat_phrase(&["during", "your", "main", "phase"]) && ts.eat_comma() {
            Some(ConditionExpr::And(
                Box::new(ConditionExpr::Flag(ConditionFlag::IsYourTurn)),
                Box::new(ConditionExpr::Flag(ConditionFlag::IsMainPhase)),
            ))
        } else if ts.eat_phrase(&["during", "your", "end", "step"]) && ts.eat_comma() {
            Some(ConditionExpr::And(
                Box::new(ConditionExpr::Flag(ConditionFlag::IsYourTurn)),
                Box::new(ConditionExpr::EventCheck(EventCheckKind::DuringStep(
                    TurnStepAst::EndStep,
                ))),
            ))
        } else if ts.eat_phrase(&["during", "each", "opponent's", "end", "step"]) && ts.eat_comma()
        {
            Some(ConditionExpr::And(
                Box::new(ConditionExpr::Not(Box::new(ConditionExpr::Flag(
                    ConditionFlag::IsYourTurn,
                )))),
                Box::new(ConditionExpr::EventCheck(EventCheckKind::DuringStep(
                    TurnStepAst::EndStep,
                ))),
            ))
        } else {
            ts.restore(lcp);
            let icp = ts.checkpoint();
            if ts.eat_word("if")
                && let Ok(c) = try_parse(ts, parse_static_condition)
                && ts.eat_comma()
            {
                Some(c)
            } else {
                ts.restore(icp);
                None
            }
        };
        match next_cond {
            Some(c) => condition = Some(and_cond(condition, c)),
            None => break,
        }
    }

    // CR 309: `You can't enter this dungeon unless you "venture into (~|Undercity)."` (`Undercity`)
    {
        let dcp = ts.checkpoint();
        if let Some(ab) = try_parse_wave4_static_ability(ts, condition.clone()) {
            return Ok(ab);
        }
        ts.restore(dcp);
    }
    {
        let dcp = ts.checkpoint();
        if ts.eat_phrase(&["you", "can't", "enter", "this", "dungeon", "unless", "you"])
            && let Some(crate::v2::lexer::TokenKind::Quoted(q)) = ts.peek().map(|t| &t.kind)
        {
            let q_low = q.trim().trim_end_matches('.').to_ascii_lowercase();
            if q_low == "venture into ~" || q_low == "venture into undercity" {
                ts.next_tok();
                let _ = ts.eat_period();
                if ts.is_eof() {
                    return Ok(player_rules::wrap_optional_cond(
                        StaticAbility::EnterDungeonOnlyVia(
                            crate::v2::ir::PlayerActionKind::VentureIntoUndercity,
                        ),
                        condition,
                    ));
                }
            }
        }
        ts.restore(dcp);
    }

    // CR 116.2: `Any time <player> could cast a sorcery, <effects>` (`Talon Gates`)
    {
        let scp = ts.checkpoint();
        if ts.eat_phrase(&["any", "time"])
            && let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && ts.eat_phrase(&["could", "cast", "a", "sorcery"])
            && ts.eat_comma()
            && let Some(first_tok) = ts.peek()
        {
            let rest_start = first_tok.span.start;
            let rest_end = ts.tokens.last().map_or(rest_start, |t| t.span.end);
            let rest_str = ts.source.get(rest_start..rest_end).unwrap_or("").trim();
            if !rest_str.is_empty()
                && let Ok(body) = crate::v2::clause::parse_effect_body_str(rest_str, ts.vocab)
                && !body.is_empty()
            {
                let eof_ts = TokenStream::new(rest_str, &[], ts.vocab, crate::ParseStage::Effect);
                ts.commit_substream_eof(ts.tokens.len(), &eof_ts);
                return Ok(player_rules::wrap_optional_cond(
                    StaticAbility::SorcerySpeedSpecialAction { player, body },
                    condition,
                ));
            }
        }
        ts.restore(scp);
    }

    // Leading `For every <N> <filter>, <static>` (`Meatsqueak, Hoard Lord`)
    {
        let fcp = ts.checkpoint();
        if ts.eat_phrase(&["for", "every"])
            && let Some(n) = ts.next_number(false)
            && n > 0
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && !flt.is_empty()
            && ts.eat_comma()
            && let Ok(mut inner) = try_parse(ts, |s| parse_static_core(s, condition.clone()))
        {
            let _ = ts.eat_period();
            if ts.is_eof()
                && let StaticAbility::ContinuousModifyPT {
                    scale: ref mut sc, ..
                } = inner
                && sc.is_none()
            {
                let scale_expr = ValueExpr::Div {
                    expr: Box::new(ValueExpr::Count(Box::new(flt))),
                    denom: n,
                    rounding: crate::ast::Rounding::Down,
                };
                *sc = Some(Box::new(scale_expr));
                return Ok(inner);
            }
        }
        ts.restore(fcp);
    }

    // Strip trailing `as long as <condition>` if present!
    let end_trim = ts.tokens.len()
        - usize::from(matches!(
            ts.tokens.last().map(|t| &t.kind),
            Some(crate::v2::lexer::TokenKind::Period)
        ));

    // Strip trailing `. Otherwise, <alt static ability>` (compositional across leading & trailing conditions)
    if let Some((dot_idx, else_start)) = find_otherwise_split(ts.tokens, ts.pos, end_trim) {
        let first_slice = &ts.tokens[ts.pos..dot_idx];
        let else_slice = &ts.tokens[else_start..end_trim];
        let extracted: Option<(usize, ConditionExpr)> = if let Some(ref c) = condition {
            Some((first_slice.len(), c.clone()))
        } else if let Some(ala_idx) = find_as_long_as(first_slice, 0, first_slice.len())
            && ala_idx > 0
        {
            let mut cond_ts = ts.sub_stream(&first_slice[ala_idx + 3..], ts.stage);
            parse_static_condition(&mut cond_ts)
                .ok()
                .filter(|_| cond_ts.is_eof())
                .map(|c| (ala_idx, c))
        } else if first_slice.len() > 3
            && ["during", "your", "turn"]
                .iter()
                .enumerate()
                .all(|(i, &w)| {
                    matches!(
                        first_slice[first_slice.len() - 3 + i].kind,
                        crate::v2::lexer::TokenKind::Word(tok) if tok.eq_ignore_ascii_case(w)
                    )
                })
        {
            Some((
                first_slice.len() - 3,
                ConditionExpr::Flag(ConditionFlag::IsYourTurn),
            ))
        } else if let Some(if_idx) = (1..first_slice.len()).find(|&idx| {
            matches!(
                first_slice[idx].kind,
                crate::v2::lexer::TokenKind::Word(w) if w.eq_ignore_ascii_case("if")
            )
        }) {
            let mut cond_ts = ts.sub_stream(&first_slice[if_idx + 1..], ts.stage);
            parse_static_condition(&mut cond_ts)
                .ok()
                .filter(|_| cond_ts.is_eof())
                .map(|c| (if_idx, c))
        } else {
            None
        };
        if let Some((body_len, cond_expr)) = extracted {
            let mut body_ts = ts.sub_stream(&first_slice[..body_len], ts.stage);
            let mut else_ts = ts.sub_stream(else_slice, ts.stage);
            if let Ok(first_st) = parse_static_core(&mut body_ts, Some(cond_expr.clone()))
                && body_ts.is_eof()
                && let Ok(mut else_st) =
                    parse_static_core(&mut else_ts, Some(ConditionExpr::Not(Box::new(cond_expr))))
                && else_ts.is_eof()
            {
                if let Some(subj) = primary_subject_of_static(&first_st)
                    && !matches!(
                        subj,
                        SubjectRef::Anaphora(
                            crate::v2::ir::AnaphoraRef::It | crate::v2::ir::AnaphoraRef::Them
                        )
                    )
                {
                    rewrite_anaphora_subject_in_static(&mut else_st, subj);
                }
                ts.commit_substream_eof(ts.tokens.len(), &else_ts);
                return Ok(StaticAbility::Compound(vec![first_st, else_st]));
            }
        }
    }

    // Strip trailing `, where X is <ValueExpr>` binder (including comma inside preceding quote)
    if let Some((body_end, expr_start)) = find_where_x_is(ts.tokens, ts.pos, end_trim) {
        let mut expr_ts = ts.sub_stream(&ts.tokens[expr_start..end_trim], ts.stage);
        if let Ok(expr) = parse_static_value_expr(&mut expr_ts)
            && expr_ts.is_eof()
        {
            let mut body_ts = ts.sub_stream(&ts.tokens[ts.pos..body_end], ts.stage);
            let inner = parse_static_core(&mut body_ts, condition.take())?;
            body_ts.expect_eof()?;
            ts.commit_substream_eof(ts.tokens.len(), &body_ts);
            return Ok(StaticAbility::BindVariable {
                var: VarName::X,
                expr,
                inner: Box::new(inner),
            });
        }
    }

    if condition.is_none()
        && let Some(ala_idx) = find_as_long_as(ts.tokens, ts.pos, end_trim)
        && ala_idx > ts.pos
    {
        let mut cond_ts = ts.sub_stream(&ts.tokens[ala_idx + 3..end_trim], ts.stage);
        if let Ok(c) = parse_static_condition(&mut cond_ts)
            && cond_ts.is_eof()
        {
            let mut body_ts = ts.sub_stream(&ts.tokens[ts.pos..ala_idx], ts.stage);
            let st = parse_static_core(&mut body_ts, Some(c))?;
            body_ts.expect_eof()?;
            ts.commit_substream_eof(ts.tokens.len(), &body_ts);
            return Ok(st);
        }
    }

    // Strip trailing `during your turn` or `during combat` (merging with any leading condition)
    if let Some(st) = try_trailing_phrase_cond(
        ts,
        end_trim,
        &["during", "your", "turn"],
        ConditionExpr::Flag(ConditionFlag::IsYourTurn),
        &condition,
    ) {
        return Ok(st);
    }
    if let Some(st) = try_trailing_phrase_cond(
        ts,
        end_trim,
        &["during", "your", "combat", "phase"],
        ConditionExpr::Flag(ConditionFlag::IsYourCombatPhase),
        &condition,
    ) {
        return Ok(st);
    }
    if let Some(st) = try_trailing_phrase_cond(
        ts,
        end_trim,
        &["during", "combat"],
        ConditionExpr::Flag(ConditionFlag::IsCombatPhase),
        &condition,
    ) {
        return Ok(st);
    }

    // Strip trailing `if <cond>` on static abilities
    if condition.is_none()
        && let Some(if_idx) = (ts.pos + 1..end_trim)
            .find(|&idx| matches!(ts.tokens[idx].kind, crate::v2::lexer::TokenKind::Word(w) if w.eq_ignore_ascii_case("if")))
    {
        let mut cond_ts = ts.sub_stream(&ts.tokens[if_idx + 1..end_trim], ts.stage);
        if let Ok(c) = parse_static_condition(&mut cond_ts)
            && cond_ts.is_eof()
        {
            let mut body_ts = ts.sub_stream(&ts.tokens[ts.pos..if_idx], ts.stage);
            if let Ok(st) = parse_static_core(&mut body_ts, Some(c))
                && body_ts.is_eof()
            {
                ts.commit_substream_eof(ts.tokens.len(), &body_ts);
                return Ok(st);
            }
        }
    }

    if let Some(cond) = condition.clone() {
        let rcp = ts.checkpoint();
        if let Ok(rep) = try_parse(ts, crate::v2::replacement::parse_replacement) {
            let _ = ts.eat_period();
            if ts.is_eof() {
                return Ok(StaticAbility::ConditionalReplacement {
                    condition: cond,
                    replacement: Box::new(rep),
                });
            }
        }
        ts.restore(rcp);
    }

    let base_cond = condition.clone();
    let core_cp = ts.checkpoint();
    let first_res = parse_static_core(ts, condition.take());
    let mut parts = match first_res {
        Ok(st) => vec![st],
        Err(first_err) => {
            // Fallback: trailing `unless <cond>` when the direct parse failed
            ts.restore(core_cp);
            if let Some(st) = try_trailing_unless(ts, ts.pos, end_trim, base_cond.clone()) {
                return Ok(st);
            }
            return Err(first_err);
        }
    };
    // Compositional `[, ] and <second static ability>`
    loop {
        let ccp = ts.checkpoint();
        let had_comma = ts.eat_comma();
        if ts.eat_word("and") {
            if let Ok(next) = try_parse(ts, |t| parse_static_core(t, base_cond.clone())) {
                parts.push(next);
                continue;
            }
            if had_comma
                && (base_cond.is_none()
                    || ts.peek_word().is_some_and(|w| {
                        matches!(w.to_ascii_lowercase().as_str(), "during" | "as" | "if")
                    }))
                && let Ok(next) = try_parse(ts, parse_static_ability)
            {
                parts.push(next);
                break;
            }
        }
        ts.restore(ccp);
        break;
    }
    let _ = ts.eat_period();
    // Trailing companion modifier sentences (`This effect reduces only ...`,
    // `If you cast a spell this way, ...`).
    while !ts.is_eof() {
        let tcp = ts.checkpoint();
        if ts.eat_phrase(&["this", "effect", "reduces", "only"]) {
            let _ = ts.eat_phrase(&["the", "amount", "of"]);
            let is_colored = ts.eat_word("colored")
                || ts
                    .peek_word()
                    .and_then(|w| crate::vocab::lookup_color(&w.to_ascii_lowercase()))
                    .is_some_and(|_| {
                        ts.next_word();
                        true
                    });
            if is_colored && ts.eat_phrase(&["mana", "you", "pay"]) {
                let _ = ts.eat_period();
                parts.push(StaticAbility::GlobalFlag(StaticFlagKind::CostReductionRule));
                continue;
            }
        }
        ts.restore(tcp);
        if let Some(max) = parse_cost_reduction_cap_companion(ts) {
            let _ = ts.eat_period();
            let prev = wrap_compound(std::mem::take(&mut parts));
            parts.push(StaticAbility::CostModifierMaxCap {
                inner: Box::new(prev),
                max,
            });
            continue;
        }
        ts.restore(tcp);
        let preceding_subject = parts.last().and_then(|prev| match prev {
            StaticAbility::RuleRestriction {
                subject: Some(SubjectRef::Group(f) | SubjectRef::All(f) | SubjectRef::Each(f)),
                ..
            } => Some(f.as_ref()),
            _ => None,
        });
        if let Some(extra) = global_rules::parse_ward_dont_trigger(ts, preceding_subject) {
            let _ = ts.eat_period();
            parts.push(extra);
            continue;
        }
        ts.restore(tcp);
        if let Some(extra) = parse_same_is_true_for_cant_cast(ts, &parts) {
            let _ = ts.eat_period();
            parts.extend(extra);
            continue;
        }
        ts.restore(tcp);
        if parse_zone_cast_rider_companion(ts, &mut parts) {
            let _ = ts.eat_period();
            continue;
        }
        ts.restore(tcp);
        if let Some(mut extra) = parse_if_you_do_static_companion(ts) {
            let _ = ts.eat_period();
            // CR 614.1c: "You may cast this card from your graveyard/exile... If you do, it enters with a counter."
            // Gate the entry counter on actually casting from that zone, not on ordinary hand casts.
            if let StaticAbility::EntersWithCountersStatic {
                subject: SubjectRef::SelfObject,
                condition: cond @ None,
                ..
            } = &mut extra
                && let Some(cast_zone) = find_self_cast_from_zone(&parts)
            {
                *cond = Some(ConditionExpr::CastFromZone {
                    subject: Box::new(SubjectRef::SelfObject),
                    zone: cast_zone,
                });
            }
            parts.push(extra);
            continue;
        }
        ts.restore(tcp);
        if let Some(extra) = parse_spend_only_mana_to_cast(ts, base_cond.clone()) {
            let _ = ts.eat_period();
            parts.push(extra);
            continue;
        }
        ts.restore(tcp);
        if let Some(extra) = parse_if_you_cast_a_spell_this_way(ts, base_cond.clone()) {
            let _ = ts.eat_period();
            parts.push(extra);
            continue;
        }
        ts.restore(tcp);
        if let Some(extra) = global_rules::parse_flash_sacrifice_at_cleanup(ts) {
            let _ = ts.eat_period();
            parts.push(extra);
            continue;
        }
        ts.restore(tcp);
        if let Some(extra) = global_rules::parse_same_is_true_for(ts) {
            let _ = ts.eat_period();
            parts.push(extra);
            continue;
        }
        ts.restore(tcp);
        if let Some(extra) = global_rules::parse_after_draft_turn_face_down(ts) {
            let _ = ts.eat_period();
            parts.push(extra);
            continue;
        }
        ts.restore(tcp);
        if let Some(extra) = global_rules::parse_max_mana_per_color_companion(ts) {
            let _ = ts.eat_period();
            parts.push(extra);
            continue;
        }
        ts.restore(tcp);
        if let Some(extra) = parse_keyword_cost_formula(ts) {
            let _ = ts.eat_period();
            parts.push(extra);
            continue;
        }
        ts.restore(tcp);
        if let Some(extra) = parse_mana_of_any_type_clause(ts) {
            let _ = ts.eat_period();
            parts.push(extra);
            continue;
        }
        ts.restore(tcp);
        if let Some(extra) = parse_retain_attachment_sentence(ts) {
            let _ = ts.eat_period();
            parts.push(extra);
            continue;
        }
        ts.restore(tcp);
        if let Some(extra) = global_rules::parse_continues_until_eot_if_leaves(ts) {
            let _ = ts.eat_period();
            parts.push(extra);
            continue;
        }
        ts.restore(tcp);
        if let Some(extra) = parse_granted_abilities_companion(ts) {
            let _ = ts.eat_period();
            parts.push(extra);
            continue;
        }
        ts.restore(tcp);
        if let Some((player, cost, duration)) = parse_ignore_this_effect_companion(ts) {
            let _ = ts.eat_period();
            let prev = wrap_compound(std::mem::take(&mut parts));
            parts.push(StaticAbility::IgnoreEffectWithCost {
                player,
                cost,
                duration,
                inner: Some(Box::new(prev)),
            });
            continue;
        }
        ts.restore(tcp);
        if let Ok(extra) = try_parse(ts, |s| parse_cost_modifier(s, base_cond.clone())) {
            let _ = ts.eat_period();
            parts.push(extra);
            continue;
        }
        ts.restore(tcp);
        if ts.peek_phrase(&["you", "may", "spend", "mana"])
            && let Ok(extra) = try_parse(ts, |s| parse_player_static_ability(s, base_cond.clone()))
        {
            let _ = ts.eat_period();
            parts.push(extra);
            continue;
        }
        ts.restore(tcp);
        if ts.peek_phrase(&["as", "long", "as"])
            && let Ok(extra) = try_parse(ts, parse_static_ability)
        {
            let _ = ts.eat_period();
            parts.push(extra);
            continue;
        }
        ts.restore(tcp);
        break;
    }
    // Fallback: trailing `unless <cond>` left unconsumed after a valid prefix
    if !ts.is_eof()
        && let Some(st) = try_trailing_unless(ts, core_cp_pos(ts, core_cp), end_trim, base_cond)
    {
        return Ok(st);
    }
    ts.expect_eof()?;
    Ok(wrap_compound(parts))
}

fn eat_this_effect_cant_reduce_mana(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["this", "effect", "can't", "reduce"]) {
        let _ = ts.eat_phrase(&["the", "amount", "of"]);
        if ts.eat_word("mana") {
            return true;
        }
    }
    ts.restore(cp);
    false
}

fn parse_cost_reduction_cap_companion(ts: &mut TokenStream<'_>) -> Option<crate::v2::ir::ManaCost> {
    let cp = ts.checkpoint();
    if eat_this_effect_cant_reduce_mana(ts) {
        let subj_ok = ts.eat_tilde()
            || ts.eat_phrase(&["this", "spell"])
            || ts.eat_word("it")
            || matches!(try_parse(ts, parse_object_filter), Ok(f) if !f.is_empty());
        if subj_ok && ts.eat_any_word(&["costs", "cost"]) && ts.eat_phrase(&["by", "more", "than"])
        {
            if let Some(mc) = ts.eat_mana_cost() {
                return Some(mc);
            }
            if let Some(n) = ts.next_number(false)
                && let Ok(g) = u16::try_from(n)
            {
                return Some(crate::v2::ir::ManaCost {
                    symbols: vec![crate::v2::ir::ManaSymbol::Generic(g)],
                });
            }
        }
    }
    ts.restore(cp);
    None
}

fn parse_same_is_true_for_cant_cast(
    ts: &mut TokenStream<'_>,
    parts: &[StaticAbility],
) -> Option<Vec<StaticAbility>> {
    let prev = parts.last()?;
    let StaticAbility::CantCastSpellsMatching {
        player, condition, ..
    } = prev
    else {
        return None;
    };
    let cp = ts.checkpoint();
    if !ts.eat_phrase(&["the", "same", "is", "true", "for"]) {
        return None;
    }
    let mut flts = Vec::new();
    while let Ok(flt) = try_parse(ts, parse_object_filter)
        && !flt.is_empty()
    {
        flts.push(flt);
        let sep_cp = ts.checkpoint();
        let had_comma = ts.eat_comma();
        let had_and = ts.eat_word("and");
        if !had_comma && !had_and {
            ts.restore(sep_cp);
            break;
        }
    }
    if flts.is_empty() {
        ts.restore(cp);
        return None;
    }
    let mut out = Vec::with_capacity(flts.len());
    for flt in flts {
        let is_land_only = flt.any_types == crate::ast::CardTypeMask::LAND
            || flt.all_types == crate::ast::CardTypeMask::LAND;
        let new_cond = condition.as_ref().map(|c| match c {
            ConditionExpr::ControlsMoreThan {
                player: p, other, ..
            } => ConditionExpr::ControlsMoreThan {
                player: *p,
                other: *other,
                filter: Box::new(flt.clone()),
            },
            other_c => other_c.clone(),
        });
        if is_land_only {
            out.push(StaticAbility::PlayerCantPlayLandsMatching {
                player: *player,
                filter: Box::new(flt),
                condition: new_cond,
            });
        } else {
            let mut spell_flt = flt;
            spell_flt.any_spell = true;
            out.push(StaticAbility::CantCastSpellsMatching {
                player: *player,
                filter: spell_flt,
                condition: new_cond,
            });
        }
    }
    Some(out)
}

fn has_zone_cast_permission(st: &StaticAbility) -> bool {
    match st {
        StaticAbility::ZoneCastPermission { .. } | StaticAbility::ZoneCastPermissionExt { .. } => {
            true
        }
        StaticAbility::Compound(items) => items.iter().any(has_zone_cast_permission),
        StaticAbility::Conditional { inner, .. } => has_zone_cast_permission(inner),
        _ => false,
    }
}

fn attach_zone_cast_rider(st: &mut StaticAbility, rider: Vec<crate::v2::ir::Effect>) -> bool {
    match st {
        StaticAbility::ZoneCastPermissionExt { on_cast_rider, .. } => {
            on_cast_rider.get_or_insert_with(Vec::new).extend(rider);
            true
        }
        StaticAbility::ZoneCastPermission {
            player,
            filter,
            zone,
            mode,
            condition,
            ..
        } => {
            let top_only = matches!(
                mode,
                CastPermissionMode::PlayFromZone { top_only: true, .. }
            );
            let upgraded = StaticAbility::ZoneCastPermissionExt {
                player: *player,
                filter: filter.clone(),
                zones: zone.iter().copied().map(|z| (z, top_only)).collect(),
                mode: mode.clone(),
                spend_as_any_color: false,
                mana_source_filter: None,
                on_cast_rider: Some(rider),
                condition: condition.clone(),
            };
            *st = upgraded;
            true
        }
        StaticAbility::Conditional { inner, .. } => attach_zone_cast_rider(inner, rider),
        StaticAbility::Compound(items) => {
            for item in items.iter_mut().rev() {
                if has_zone_cast_permission(item) {
                    return attach_zone_cast_rider(item, rider);
                }
            }
            false
        }
        _ => false,
    }
}

fn has_non_self_zone_cast_permission(st: &StaticAbility) -> bool {
    match st {
        StaticAbility::ZoneCastPermission { filter, .. }
        | StaticAbility::ZoneCastPermissionExt { filter, .. } => filter.is_some(),
        StaticAbility::Conditional { inner, .. } => has_non_self_zone_cast_permission(inner),
        StaticAbility::Compound(items) => items.iter().any(has_non_self_zone_cast_permission),
        _ => false,
    }
}

fn is_supported_if_you_do_zone_cast_rider(body: &[crate::v2::ir::Effect]) -> bool {
    match body {
        [
            crate::v2::ir::Effect::MutateObject {
                mutation: crate::v2::ir::ObjectMutation::GrantAbility(face),
                ..
            },
        ] => {
            let only_ltb_exile_rep = face.abilities.is_empty()
                && face.statics.is_empty()
                && face.keywords.is_empty()
                && face.spell_effects.is_empty()
                && matches!(
                    face.replacements.as_slice(),
                    [crate::v2::ir::Replacement::Rule(
                        crate::v2::ir::ReplacementRuleKind::LeaveBattlefieldExileInstead
                    )]
                );
            let only_granted_triggers = !face.abilities.is_empty()
                && face
                    .abilities
                    .iter()
                    .all(|a| matches!(a, crate::v2::ir::Ability::Triggered { .. }))
                && face.statics.is_empty()
                && face.keywords.is_empty()
                && face.spell_effects.is_empty()
                && face.replacements.is_empty();
            only_ltb_exile_rep || only_granted_triggers
        }
        [crate::v2::ir::Effect::ApplyReplacement { .. }] => true,
        _ => false,
    }
}

fn parse_zone_cast_rider_companion(ts: &mut TokenStream<'_>, parts: &mut [StaticAbility]) -> bool {
    if !parts.iter().any(has_zone_cast_permission) {
        return false;
    }
    let cp = ts.checkpoint();
    let mut is_if_you_do = false;
    let filter_opt = if (ts.eat_phrase(&["when", "you", "do"])
        || ts.eat_phrase(&["when", "they", "do"]))
        && ts.eat_comma()
    {
        Some(None)
    } else if (ts.eat_phrase(&["if", "you", "do"]) || ts.eat_phrase(&["if", "they", "do"]))
        && ts.eat_comma()
    {
        if !parts.iter().any(has_non_self_zone_cast_permission) {
            ts.restore(cp);
            return false;
        }
        is_if_you_do = true;
        Some(None)
    } else if ts.eat_phrase(&["if", "you", "cast"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && !flt.is_empty()
        && ts.eat_phrase(&["this", "way"])
        && ts.eat_comma()
    {
        Some(Some(flt))
    } else {
        None
    };
    if let Some(spell_flt) = filter_opt
        && let Ok(body) = try_parse(ts, crate::v2::clause::parse_effect_sentence)
        && !body.is_empty()
        && (!is_if_you_do || is_supported_if_you_do_zone_cast_rider(&body))
    {
        let rider = match spell_flt {
            Some(flt) => vec![crate::v2::ir::Effect::BranchCondition {
                condition: ConditionExpr::PriorActionMatched {
                    action: crate::v2::ir::PriorActionKind::CastThisWay,
                    filter: Box::new(flt),
                },
                then_body: body,
                else_body: Vec::new(),
            }],
            None => body,
        };
        for part in parts.iter_mut().rev() {
            let matches_target = if is_if_you_do {
                has_non_self_zone_cast_permission(part)
            } else {
                has_zone_cast_permission(part)
            };
            if matches_target && attach_zone_cast_rider(part, rider.clone()) {
                return true;
            }
        }
    }
    ts.restore(cp);
    false
}

fn eat_as_though_any_color(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_any_phrase(&[
        &["it", "were", "mana", "of", "any", "color"],
        &["it", "were", "mana", "of", "any", "type"],
    ])
}

fn eat_to_cast_anaphora(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_any_phrase(&[
        &["to", "cast", "it"],
        &["to", "cast", "that", "spell"],
        &["to", "cast", "them"],
    ])
}

fn eat_spend_any_color_to_cast_tail(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_comma()
        && ts.eat_word("and")
        && matches!(
            try_parse(ts, crate::v2::filter::parse_player_ref),
            Ok(PlayerRef::You)
        )
        && ts.eat_phrase(&["may", "spend", "mana", "as", "though"])
        && eat_as_though_any_color(ts)
        && eat_to_cast_anaphora(ts)
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn find_otherwise_split(
    tokens: &[crate::v2::lexer::Token<'_>],
    start: usize,
    end: usize,
) -> Option<(usize, usize)> {
    use crate::v2::lexer::TokenKind;
    if end < start + 4 {
        return None;
    }
    for i in start..=end - 3 {
        if matches!(tokens[i].kind, TokenKind::Period)
            && matches!(tokens[i + 1].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("otherwise"))
            && matches!(tokens[i + 2].kind, TokenKind::Comma)
            && i + 3 < end
        {
            return Some((i, i + 3));
        }
    }
    None
}

fn eat_only_once_each_turn(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["only", "once", "each", "turn"])
}

fn eat_to_activate_those_abilities(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["to", "activate", "those", "abilities"])
}

fn eat_any_color_to_activate_those(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["it", "were", "mana", "of", "any", "color"])
        && eat_to_activate_those_abilities(ts)
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_granted_abilities_companion(ts: &mut TokenStream<'_>) -> Option<StaticAbility> {
    let cp = ts.checkpoint();
    if matches!(
        try_parse(ts, crate::v2::filter::parse_player_ref),
        Ok(PlayerRef::You)
    ) {
        if ts.eat_phrase(&["may", "activate", "each", "of", "those", "abilities"])
            && eat_only_once_each_turn(ts)
        {
            return Some(StaticAbility::ActivateGrantedAbilitiesOnceEachTurn);
        }
        if ts.eat_phrase(&["may", "spend", "mana", "as", "though"])
            && eat_any_color_to_activate_those(ts)
        {
            return Some(StaticAbility::SpendAnyColorForGrantedAbilities);
        }
    }
    ts.restore(cp);
    None
}

fn eat_this_effect_until_eot(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["this", "effect", "until", "end", "of", "turn"])
}

pub(super) fn parse_ignore_this_effect_companion(
    ts: &mut TokenStream<'_>,
) -> Option<(PlayerRef, crate::v2::ir::Cost, crate::v2::ir::Duration)> {
    let cp = ts.checkpoint();
    if let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
        && ts.eat_word("may")
        && let Ok(mut costs) = try_parse(ts, parse_cost_list)
        && costs.len() == 1
    {
        let _ = ts.eat_phrase(&["of", "their", "choice"]);
        let ignored = (ts.eat_phrase(&["for", "that", "player", "to", "ignore"])
            || ts.eat_phrase(&["to", "ignore"]))
            && eat_this_effect_until_eot(ts);
        if ignored {
            return Some((
                player,
                costs.remove(0),
                crate::v2::ir::Duration::UntilEndOfTurn,
            ));
        }
    }
    ts.restore(cp);
    None
}

fn parse_retain_attachment_sentence(ts: &mut TokenStream<'_>) -> Option<StaticAbility> {
    use crate::v2::ir::RetainAttachmentScope;
    let rcp = ts.checkpoint();
    if ts.eat_phrase(&["this", "effect", "doesn't", "remove"]) {
        if ts.eat_tilde() {
            return Some(StaticAbility::GlobalFlag(StaticFlagKind::RetainAttachment(
                RetainAttachmentScope::SelfOnly,
            )));
        }
        if (ts.eat_phrase(&["auras", "already", "attached", "to"])
            && (ts.eat_any_word(&["it", "them"])
                || ts.eat_tilde()
                || (ts.eat_word("those") && ts.next_word().is_some())))
            || ts.eat_phrase(&["auras", "that", "are", "already", "attached", "to", "it"])
        {
            return Some(StaticAbility::GlobalFlag(StaticFlagKind::RetainAttachment(
                RetainAttachmentScope::AurasAlreadyAttached,
            )));
        }
        if ts.eat_word("auras") {
            let acp = ts.checkpoint();
            if ts.eat_phrase(&["and", "equipment"]) {
                let you_control = ts.eat_phrase(&["you", "control"]);
                if ts.eat_phrase(&["that", "are", "already", "attached", "to", "it"]) {
                    return Some(StaticAbility::GlobalFlag(StaticFlagKind::RetainAttachment(
                        RetainAttachmentScope::AurasAndEquipmentAlreadyAttached { you_control },
                    )));
                }
                ts.restore(acp);
            }
            return Some(StaticAbility::GlobalFlag(StaticFlagKind::RetainAttachment(
                RetainAttachmentScope::Auras,
            )));
        }
    }
    ts.restore(rcp);
    None
}

fn parse_if_you_cast_a_spell_this_way(
    ts: &mut TokenStream<'_>,
    condition: Option<ConditionExpr>,
) -> Option<StaticAbility> {
    let acp = ts.checkpoint();
    if ts.eat_phrase(&["if", "you", "cast", "a", "spell", "this", "way"]) && ts.eat_comma() {
        if ts.eat_phrase(&[
            "you", "may", "cast", "it", "as", "though", "it", "had", "flash",
        ]) {
            return Some(StaticAbility::ZoneCastPermission {
                player: PlayerRef::You,
                filter: None,
                subject: None,
                zone: None,
                mode: CastPermissionMode::AsThoughFlash { extra_cost: None },
                condition,
            });
        }
        if ts.eat_phrase(&["you", "may", "spend", "mana", "as", "though"]) {
            let _ = ts.eat_phrase(&["it", "were", "mana", "of", "any"]);
            let kind = if ts.eat_word("color") {
                Some(FilterStaticKind::SpendManaAsAnyColor)
            } else if ts.eat_word("type") {
                Some(FilterStaticKind::SpendManaAsAnyType)
            } else {
                None
            };
            if let Some(kind) = kind {
                let _ =
                    ts.eat_any_phrase(&[&["to", "cast", "it"], &["to", "cast", "that", "spell"]]);
                return Some(StaticAbility::FilterRule {
                    filter: ObjectFilter {
                        any_spell: true,
                        ..Default::default()
                    },
                    kind,
                });
            }
            ts.restore(acp);
            return None;
        }
        let _ = ts.eat_word("you");
        let _ = ts.eat_word("may");
        if let Ok(costs) = try_parse(ts, parse_cost_list)
            && !costs.is_empty()
            && (ts.eat_phrase(&["rather", "than", "pay"])
                || ts.eat_phrase(&["rather", "than", "paying"]))
            && (ts.eat_phrase(&["its", "mana", "cost"])
                || ts.eat_phrase(&["that", "spell's", "mana", "cost"])
                || ts.eat_phrase(&["this", "spell's", "mana", "cost"])
                || (ts.eat_tilde() && ts.eat_phrase(&["'s", "mana", "cost"])))
        {
            return Some(StaticAbility::AlternativeCost(costs));
        }
    }
    ts.restore(acp);
    None
}

fn core_cp_pos(ts: &TokenStream<'_>, cp: crate::v2::parser::Checkpoint) -> usize {
    let mut probe = ts.clone();
    probe.restore(cp);
    probe.pos
}

fn find_where_x_is(
    tokens: &[crate::v2::lexer::Token<'_>],
    start: usize,
    end: usize,
) -> Option<(usize, usize)> {
    use crate::v2::lexer::TokenKind;
    if end < start + 5 {
        return None;
    }
    for i in start..=end - 5 {
        let sep_body_end = match tokens[i].kind {
            TokenKind::Comma => Some(i),
            TokenKind::Quoted(q) if q.trim_end().ends_with(',') => Some(i + 1),
            _ => None,
        };
        if let Some(body_end) = sep_body_end
            && matches!(tokens[i + 1].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("where"))
            && matches!(tokens[i + 2].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("x"))
            && matches!(tokens[i + 3].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("is"))
        {
            return Some((body_end, i + 4));
        }
    }
    None
}

fn find_as_long_as(
    tokens: &[crate::v2::lexer::Token<'_>],
    start: usize,
    end: usize,
) -> Option<usize> {
    use crate::v2::lexer::TokenKind;
    if end < start + 3 {
        return None;
    }
    for i in start..=end - 3 {
        if matches!(tokens[i].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("as"))
            && matches!(tokens[i + 1].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("long"))
            && matches!(tokens[i + 2].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("as"))
        {
            return Some(i);
        }
    }
    None
}

fn ability_preserves_condition(st: &StaticAbility) -> bool {
    match st {
        StaticAbility::ContinuousModifyPT { condition, .. }
        | StaticAbility::GrantKeywords { condition, .. }
        | StaticAbility::GrantAbility { condition, .. }
        | StaticAbility::CostModifier { condition, .. }
        | StaticAbility::RuleRestriction { condition, .. }
        | StaticAbility::PlayerRestriction { condition, .. }
        | StaticAbility::EntersWithCountersStatic { condition, .. }
        | StaticAbility::ActivationCostModifier { condition, .. }
        | StaticAbility::CantUntapMoreThan { condition, .. }
        | StaticAbility::CantCastSpellsMatching { condition, .. }
        | StaticAbility::ZoneCastPermission { condition, .. }
        | StaticAbility::ZoneCastPermissionExt { condition, .. }
        | StaticAbility::PlayerCantSacrificeForCosts { condition, .. }
        | StaticAbility::PlayerCantSacrificeSubject { condition, .. }
        | StaticAbility::PlayerCantPlayLandsMatching { condition, .. }
        | StaticAbility::PlayerCantChooseUntappedTarget { condition, .. }
        | StaticAbility::PlayerMustAttackWithAtLeastOne { condition, .. }
        | StaticAbility::AttackingDoesntTapCreatures { condition, .. }
        | StaticAbility::TapLandForManaColorOverride { condition, .. }
        | StaticAbility::SubjectRule { condition, .. } => condition.is_some(),
        StaticAbility::Conditional { .. }
        | StaticAbility::ConditionalReplacement { .. }
        | StaticAbility::CastFromHandWithCostReduction { .. } => true,
        StaticAbility::BindVariable { inner, .. }
        | StaticAbility::CostModifierMaxCap { inner, .. }
        | StaticAbility::PtModifierMaxCap { inner, .. } => ability_preserves_condition(inner),
        StaticAbility::IgnoreEffectWithCost {
            inner: Some(inner), ..
        } => ability_preserves_condition(inner),
        StaticAbility::NextSpellModifier { effect, .. } => ability_preserves_condition(effect),
        StaticAbility::Compound(parts) => {
            !parts.is_empty() && parts.iter().all(ability_preserves_condition)
        }
        StaticAbility::SkipStep { .. }
        | StaticAbility::OnlyPlayersCan { .. }
        | StaticAbility::SetSubtypes { .. }
        | StaticAbility::SetCardTypes { .. }
        | StaticAbility::RemoveAllAbilities { .. }
        | StaticAbility::SetBasePT { .. }
        | StaticAbility::AdditionalCost { .. }
        | StaticAbility::AlternativeCost(_)
        | StaticAbility::DynamicBasePT { .. }
        | StaticAbility::ControlEnchanted { .. }
        | StaticAbility::PreventDamageStatic { .. }
        | StaticAbility::AdditionalLandPlayStatic { .. }
        | StaticAbility::MaxAttackersPerCombat { .. }
        | StaticAbility::RevealOpeningHand { .. }
        | StaticAbility::LegendRuleDoesntApply(_)
        | StaticAbility::AttackTax { .. }
        | StaticAbility::VisibilityRule { .. }
        | StaticAbility::TriggerModifier { .. }
        | StaticAbility::HandSize { .. }
        | StaticAbility::GlobalFlag(_)
        | StaticAbility::LevelStructure(_)
        | StaticAbility::FilterRule { .. }
        | StaticAbility::SameIsTrueFor { .. }
        | StaticAbility::KeywordCostFormula { .. }
        | StaticAbility::CompanionRestriction(_)
        | StaticAbility::CountersRemainOnZoneChange { .. }
        | StaticAbility::MaxBlockersPerCombat(_)
        | StaticAbility::BaseStatSingle { .. }
        | StaticAbility::IsCopyOf { .. }
        | StaticAbility::HasAbilitiesOf { .. }
        | StaticAbility::DontDieForZeroLoyalty(_)
        | StaticAbility::BlockAsThoughKeyword { .. }
        | StaticAbility::KeywordCostModifier { .. }
        | StaticAbility::AsBecomesAttached(_)
        | StaticAbility::CastFromZoneUsingKeyword { .. }
        | StaticAbility::HasAllNonlegendaryCreatureNames(_)
        | StaticAbility::SetNameStatic { .. }
        | StaticAbility::CanAttackPlayersAsThoughNoDefender { .. }
        | StaticAbility::EachPlayerMustRedirectTarget { .. }
        | StaticAbility::EquipWithRestriction { .. }
        | StaticAbility::MayRevealFirstCardDrawn { .. }
        | StaticAbility::ContinuesUntilEndOfTurnIfLeaves
        | StaticAbility::KeywordWithRestriction { .. }
        | StaticAbility::SpendColorAsColor { .. }
        | StaticAbility::LookAdditionalCards { .. }
        | StaticAbility::EntersAsCopyOfStatic { .. }
        | StaticAbility::MayEnterTappedWithRider { .. }
        | StaticAbility::AsFilterEntersMutate { .. }
        | StaticAbility::AdditionalNonManaCost { .. }
        | StaticAbility::CumulativeUpkeepAction { .. }
        | StaticAbility::ProtectionFromDynamic { .. }
        | StaticAbility::ActivateGrantedAbilitiesOnceEachTurn
        | StaticAbility::SpendAnyColorForGrantedAbilities
        | StaticAbility::PayAlternativeKeywordCost { .. }
        | StaticAbility::ActivateLoyaltyTwiceEachTurn(_)
        | StaticAbility::AfterDieRollModifyResult { .. }
        | StaticAbility::SubjectNoLongerSnow(_)
        | StaticAbility::CastWhileSearchingLibrary
        | StaticAbility::MulliganExileHandDraw
        | StaticAbility::LandwalkOfBasicTypesAmong { .. }
        | StaticAbility::IgnoreEffectWithCost { inner: None, .. }
        | StaticAbility::EntersWithCopyOfEachCounterKindOnSelf { .. }
        | StaticAbility::LookAtFaceDownAnyTime { .. }
        | StaticAbility::LookAtSubjectAnyTime { .. }
        | StaticAbility::AssignAttackerDamage { .. }
        | StaticAbility::UnlockCostReduction(_)
        | StaticAbility::ActivateFromHandAnyTime { .. }
        | StaticAbility::DiscardAnyTimeAsInstant { .. }
        | StaticAbility::PayLifeInsteadOfManaSymbol { .. }
        | StaticAbility::DrawDuringStep { .. }
        // --- Stage 4C Final 422 ---
        | StaticAbility::DraftPhaseRule { .. }
        | StaticAbility::DeckMaxCopiesNamed { .. }
        | StaticAbility::EffectsCountAsNamed { .. }
        | StaticAbility::LoyaltyAbilitiesCostAdditionalDelta(_)
        | StaticAbility::FirstCardForetellCost(_)
        | StaticAbility::FirstSpellWithManaSourceGainsKeyword { .. }
        | StaticAbility::AsYouCascade(_)
        | StaticAbility::SpendOnlyColoredManaOnX
        | StaticAbility::MaxOneManaPerColorSpentThisWay
        | StaticAbility::HasFullTextOf { .. }
        | StaticAbility::HasStatsAndTypesOf { .. }
        | StaticAbility::HasAbilitiesOfStickers { .. }
        | StaticAbility::LandsOfFirstChosenTypeAreSecond
        | StaticAbility::AssignCombatDamageFlexible { .. }
        | StaticAbility::CopyKeywordExceptions(_)
        | StaticAbility::CommanderDeckRule(_)
        | StaticAbility::AsSetInMotion(_)
        | StaticAbility::PlanarDieBlankIsChaos
        | StaticAbility::SorcerySpeedSpecialAction { .. }
        | StaticAbility::EnterDungeonOnlyVia(_)
        | StaticAbility::MaxSpeed(_)
        | StaticAbility::AdditionalCardPlayStatic { .. }
        | StaticAbility::OnDayNightTransition { .. }
        | StaticAbility::PermanentsEnterNightbound
        | StaticAbility::DayNightShiftRule { .. }
        | StaticAbility::StateBasedActionsDontApply { .. }
        | StaticAbility::ModifyMinimumDeckSize { .. }
        | StaticAbility::BeforeOpeningHandChoice { .. }
        | StaticAbility::StartingDeckRestriction { .. }
        | StaticAbility::AdditionalOpeningHand { .. }
        | StaticAbility::TapToRerollDie { .. }
        | StaticAbility::ModifyDieRollResult { .. }
        | StaticAbility::TopOfLibraryIsFoodToken { .. }
        | StaticAbility::AllGraveyardsAreAlsoYours
        | StaticAbility::MaximumLifeTotal { .. }
        | StaticAbility::BountyVariantRule(_)
        | StaticAbility::BountyRewardLevels(_)
        | StaticAbility::PartyIsAlwaysFull { .. }
        | StaticAbility::CanPlayOnlyFirstCardOfProgram(_)
        | StaticAbility::AnimateLibrary { .. }
        | StaticAbility::MayActivateAbilitiesFromZone { .. }
        | StaticAbility::CombatDamageUsesTheStack
        | StaticAbility::StackIsFifo
        | StaticAbility::SequentialPhases
        | StaticAbility::ObjectsAreTokens(_)
        | StaticAbility::TargetsChosenRandomly(_)
        | StaticAbility::PregameStartInZone { .. }
        | StaticAbility::CountsAsMultipleObjects { .. }
        | StaticAbility::TokensBecomeCards { .. }
        | StaticAbility::CanBlock(_)
        | StaticAbility::CantAffectWithActions { .. }
        | StaticAbility::TapToModifyDieRoll { .. }
        | StaticAbility::DoubleDoublingEffects
        | StaticAbility::ObjectsAreMonoAndContinuous(_)
        | StaticAbility::MakeAllChoicesFor { .. }
        | StaticAbility::OpponentsMustTargetSubtypeIfAble { .. }
        | StaticAbility::OpeningHandRevealAction { .. }
        | StaticAbility::MulliganRevealAction { .. }
        | StaticAbility::SelfNameCantBeChosen
        | StaticAbility::SubtypeCountsAsSubtype { .. }
        | StaticAbility::UntilEndOfTurnEffectsDontEnd
        | StaticAbility::YouChooseAllTargets
        | StaticAbility::ChooseAnyNumberOfModes { .. }
        | StaticAbility::PlayCardsAsWrittenIgnoreErrata
        | StaticAbility::CanAttackDuringOpponentsTurns { .. }
        | StaticAbility::CountersAreAlsoPredefinedTokens { .. }
        | StaticAbility::GrantBonusPerOutsideCard { .. }
        | StaticAbility::CastPermissionOnlyLifeLossMana
        | StaticAbility::HasAllCardNames { .. }
        | StaticAbility::MayChooseSelfWhileSearchingLibrary { .. }
        | StaticAbility::LoseChosenKeywordOrAbilityWordAllZones { .. }
        | StaticAbility::MayPlayCardsAsOtherCardsWithSameManaCost { .. }
        | StaticAbility::SwapCoinFlipWithD20
        | StaticAbility::SwapD20WithCoinFlip
        | StaticAbility::EntersAsCopyOfXDifferentCreatures { .. }
        | StaticAbility::LoyaltyEqualsCount { .. }
        | StaticAbility::GrantAdventureToCards { .. }
        | StaticAbility::Ransom { .. }
        | StaticAbility::ToughnessBecomesLoyalty { .. }
        | StaticAbility::GrantLoyaltyAbilities { .. }
        | StaticAbility::SecretMission { .. }
        | StaticAbility::MayCastDuringOpponentsCombat { .. }
        | StaticAbility::AdditionalCombatAfterOpponentsFirstCombat { .. }
        | StaticAbility::ReverseTurnPhases
        | StaticAbility::ReverseTurnOrder
        | StaticAbility::AsEntersChooseConsonantExcluding { .. }
        | StaticAbility::AsEntersChooseNamedMagicCharacter
        | StaticAbility::AsEntersChooseNumberAndAdjacent
        | StaticAbility::ChangeAllChosenNumberInstancesInText
        | StaticAbility::UninstallDieResultToReplaceRoll
        | StaticAbility::EntersWithSwitchState { .. }
        | StaticAbility::PlayWithLibrariesTopRevealed { .. }
        | StaticAbility::ShareAttachmentsWith { .. }
        | StaticAbility::ShareCountersAndStickersWith { .. }
        | StaticAbility::EnchantedGraveyardIsCreature
        | StaticAbility::EntersWithCounterOnTrack { .. }
        | StaticAbility::ChecklistNodes { .. }
        | StaticAbility::ChecklistCardTypes { .. }
        | StaticAbility::ChecklistObjective { .. }
        | StaticAbility::CounterThresholdAbility { .. }
        | StaticAbility::EntersChooseFromCategories
        | StaticAbility::CategoryChoiceRow { .. }
        | StaticAbility::LegacyPointOptionRow { .. }
        | StaticAbility::StageFace { .. }
        | StaticAbility::EntersSecretlyNoteWord { .. }
        | StaticAbility::EntersSecretChoiceMatch { .. }
        | StaticAbility::MayChooseNotToUntapWithEffect { .. }
        | StaticAbility::MayEnterStuckTo { .. }
        | StaticAbility::ConsumesAndConfusesEnchantedCreature
        | StaticAbility::Gotcha { .. }
        | StaticAbility::MustSpeakInVoice { .. }
        | StaticAbility::BeforeGameChooseKeywordOrAbilityWord
        | StaticAbility::ActivateAugmentAsInstant => false,
        StaticAbility::PlayerCantSacrifice { condition, .. }
        | StaticAbility::HideOrSneakFromHand { condition, .. } => condition.is_some(),
        StaticAbility::DeckAlsoAllowsLands { inner } => ability_preserves_condition(inner),
        StaticAbility::ColorOfPlayerEyes { .. }
        | StaticAbility::EntersWithUpToPhysicalCounters { .. }
        | StaticAbility::EntersWithBodyParts { .. }
        | StaticAbility::AsEntersChooseBodyPart { .. }
        | StaticAbility::FirstTimeSayChosenWordChallenge { .. }
        | StaticAbility::BeforeCastSpellSayWordOrCounter { .. }
        | StaticAbility::WhileSearchingLibraryAction { .. }
        | StaticAbility::DeckConstructionChoiceHeader { .. }
        | StaticAbility::DeckConstructionChoiceRow { .. }
        | StaticAbility::TabletopHonorTrigger { .. }
        | StaticAbility::TabletopHonorRule { .. } => false,
    }
}

fn parse_shuffle_unkept_hands_into_library(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["shuffle", "all", "but", "one", "of", "your", "hands"])
        && ts.eat_word("into")
        && matches!(
            try_parse(ts, crate::v2::filter::parse_zone_ref),
            Ok(crate::v2::ir::ZoneRef {
                zone: crate::v2::ir::ZoneKind::Library,
                owner: crate::v2::ir::ZoneOwner::You,
            })
        )
    {
        return true;
    }
    ts.restore(cp);
    false
}

/// Wave 4 orthogonal static abilities: CR 730 Day/Night rules, CR 407 Ante deck rule,
/// CR 704 SBA override, and official Conspiracy pregame/deck rules.
fn try_parse_wave4_static_ability(
    ts: &mut TokenStream<'_>,
    condition: Option<ConditionExpr>,
) -> Option<StaticAbility> {
    let cp = ts.checkpoint();

    // 1. CR 730.2: `As it becomes (day|night), <effects>`
    if ts.eat_phrase(&["as", "it", "becomes"]) {
        let becomes_night = if ts.eat_word("day") {
            Some(false)
        } else if ts.eat_word("night") {
            Some(true)
        } else {
            None
        };
        if let Some(becomes_night) = becomes_night
            && ts.eat_comma()
            && let Some(first_tok) = ts.peek()
        {
            let rest_start = first_tok.span.start;
            let rest_end = ts.tokens.last().map_or(rest_start, |t| t.span.end);
            let rest_str = ts.source.get(rest_start..rest_end).unwrap_or("").trim();
            if !rest_str.is_empty()
                && let Ok(body) = crate::v2::clause::parse_effect_body_str(rest_str, ts.vocab)
                && !body.is_empty()
            {
                let eof_ts = TokenStream::new(rest_str, &[], ts.vocab, crate::ParseStage::Effect);
                ts.commit_substream_eof(ts.tokens.len(), &eof_ts);
                return Some(player_rules::wrap_optional_cond(
                    StaticAbility::OnDayNightTransition {
                        becomes_night,
                        body,
                    },
                    condition,
                ));
            }
        }
    }
    ts.restore(cp);

    // 2. CR 730.2b: `Permanents enter [the battlefield] nightbound.`
    if ts.eat_any_phrase(&[
        &["permanents", "enter", "the", "battlefield", "nightbound"],
        &["permanents", "enter", "nightbound"],
    ]) {
        let _ = ts.eat_period();
        if ts.is_eof() {
            return Some(player_rules::wrap_optional_cond(
                StaticAbility::PermanentsEnterNightbound,
                condition,
            ));
        }
    }
    ts.restore(cp);

    // 3. CR 730.2a: `If a player casts (no spells | at least <N> spells) during their own turn, it becomes (day|night) next turn.`
    if ts.eat_phrase(&["if", "a", "player", "casts"]) {
        let (min_spells, max_spells) = if ts.eat_phrase(&["no", "spells"]) {
            (None, Some(0u8))
        } else if ts.eat_phrase(&["at", "least"])
            && let Some(n) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
            && ts.eat_any_word(&["spell", "spells"])
        {
            (Some(n), None)
        } else {
            (None, None)
        };
        if (min_spells.is_some() || max_spells.is_some())
            && ts.eat_phrase(&["during", "their", "own", "turn"])
            && ts.eat_comma()
            && ts.eat_phrase(&["it", "becomes"])
        {
            let becomes_night = if ts.eat_word("night") {
                Some(true)
            } else if ts.eat_word("day") {
                Some(false)
            } else {
                None
            };
            if let Some(becomes_night) = becomes_night
                && ts.eat_phrase(&["next", "turn"])
            {
                let _ = ts.eat_period();
                if ts.is_eof() {
                    return Some(player_rules::wrap_optional_cond(
                        StaticAbility::DayNightShiftRule {
                            min_spells,
                            max_spells,
                            becomes_night,
                        },
                        condition,
                    ));
                }
            }
        }
    }
    ts.restore(cp);

    // 4. CR 407.1: `Remove ~ from your deck before playing if you're not playing for ante.`
    if is_remove_unless_ante_clause(ts) {
        let _ = ts.eat_period();
        if ts.is_eof() {
            return Some(player_rules::wrap_optional_cond(
                StaticAbility::GlobalFlag(StaticFlagKind::RemoveFromDeckUnlessPlayingForAnte),
                condition,
            ));
        }
    }
    ts.restore(cp);

    // 5. CR 704 override (`Rules Lawyer`): `State-based actions don't apply to <player> [or <flt>].`
    if ts.eat_phrase(&["state-based", "actions", "don't", "apply", "to"])
        && let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
    {
        let filter = if ts.eat_word("or") {
            try_parse(ts, crate::v2::filter::parse_object_filter)
                .ok()
                .map(Box::new)
        } else {
            None
        };
        let _ = ts.eat_period();
        if ts.is_eof() {
            return Some(player_rules::wrap_optional_cond(
                StaticAbility::StateBasedActionsDontApply { player, filter },
                condition,
            ));
        }
    }
    ts.restore(cp);

    // 6. Conspiracy (`Power Play`): `You are the starting player. [If multiple players would be the starting player, one of those players is chosen at random.]`
    if ts.eat_phrase(&["you", "are", "the", "starting", "player"]) {
        let _ = ts.eat_period();
        if !ts.is_eof() {
            let tiebreak_ok = ts.eat_phrase(&[
                "if", "multiple", "players", "would", "be", "the", "starting", "player",
            ]) && ts.eat_comma()
                && ts.eat_phrase(&[
                    "one", "of", "those", "players", "is", "chosen", "at", "random",
                ]);
            if !tiebreak_ok {
                ts.restore(cp);
                return None;
            }
            let _ = ts.eat_period();
        }
        if ts.is_eof() {
            return Some(player_rules::wrap_optional_cond(
                StaticAbility::GlobalFlag(StaticFlagKind::YouAreStartingPlayer),
                condition,
            ));
        }
    }
    ts.restore(cp);

    // 7. Conspiracy (`Advantageous Proclamation`): `Your minimum deck size is reduced by <N>.`
    if ts.eat_phrase(&["your", "minimum", "deck", "size", "is", "reduced", "by"])
        && let Some(n) = ts.next_number(false)
    {
        let _ = ts.eat_period();
        if ts.is_eof() {
            return Some(player_rules::wrap_optional_cond(
                StaticAbility::ModifyMinimumDeckSize {
                    player: PlayerRef::You,
                    delta: -n,
                },
                condition,
            ));
        }
    }
    ts.restore(cp);

    // 8. Conspiracy (`Emissary's Ploy`): `Before drawing your opening hand, choose <n1>, <n2>, or <n3>.`
    if ts.eat_phrase(&["before", "drawing", "your", "opening", "hand"])
        && ts.eat_comma()
        && ts.eat_word("choose")
    {
        let mut choices = Vec::new();
        while let Some(n) = ts.next_number(false).and_then(|v| u32::try_from(v).ok()) {
            choices.push(n);
            let _ = ts.eat_comma();
            let _ = ts.eat_word("or");
        }
        let _ = ts.eat_period();
        if choices.len() >= 2 && ts.is_eof() {
            return Some(player_rules::wrap_optional_cond(
                StaticAbility::BeforeOpeningHandChoice { choices },
                condition,
            ));
        }
    }
    ts.restore(cp);

    // 9. Conspiracy (`Sovereign's Realm`): `Your starting deck can't have <flt> [and your starting hand size is <N>].`
    if ts.eat_phrase(&["your", "starting", "deck", "can't", "have"])
        && let Ok(flt) = try_parse(ts, crate::v2::filter::parse_object_filter)
    {
        let starting_hand_size = if ts.eat_word("and")
            && ts.eat_phrase(&["your", "starting", "hand", "size", "is"])
            && let Some(n) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
        {
            Some(n)
        } else {
            None
        };
        let _ = ts.eat_period();
        if ts.is_eof() {
            return Some(player_rules::wrap_optional_cond(
                StaticAbility::StartingDeckRestriction {
                    forbidden_cards: Some(Box::new(flt)),
                    starting_hand_size,
                },
                condition,
            ));
        }
    }
    ts.restore(cp);

    // 10. Conspiracy (`Backup Plan`): `Draw an additional hand of <N> cards as the game begins. [Before taking mulligans, shuffle all but one of your hands into your library.]`
    if ts.eat_phrase(&["draw", "an", "additional", "hand", "of"])
        && let Some(cards) = ts.next_number(false).and_then(|v| u32::try_from(v).ok())
        && ts.eat_phrase(&["cards", "as", "the", "game", "begins"])
    {
        let _ = ts.eat_period();
        let shuffle_unkept_before_mulligans = if ts.eat_phrase(&["before", "taking", "mulligans"]) {
            if ts.eat_comma() && parse_shuffle_unkept_hands_into_library(ts) {
                true
            } else {
                ts.restore(cp);
                return None;
            }
        } else {
            false
        };
        let _ = ts.eat_period();
        if ts.is_eof() {
            return Some(player_rules::wrap_optional_cond(
                StaticAbility::AdditionalOpeningHand {
                    cards,
                    shuffle_unkept_before_mulligans,
                },
                condition,
            ));
        }
    }
    ts.restore(cp);

    // 11. Unstable (`Wall of Fortune`): `You may tap an untapped <flt> to have any player reroll a die that player rolled.`
    if ts.eat_phrase(&["you", "may", "tap"])
        && let Ok(flt) = try_parse(ts, crate::v2::filter::parse_object_filter)
        && ts.eat_phrase(&["to", "have"])
        && let Ok(target_player) = try_parse(ts, crate::v2::filter::parse_player_ref)
        && ts.eat_phrase(&["reroll", "a", "die", "that", "player", "rolled"])
    {
        let _ = ts.eat_period();
        if ts.is_eof() {
            return Some(player_rules::wrap_optional_cond(
                StaticAbility::TapToRerollDie {
                    filter: Box::new(flt),
                    target_player,
                },
                condition,
            ));
        }
    }
    ts.restore(cp);

    // 12. Unstable (`Squirrel-Powered Scheme`): `Increase the result of each die you roll by <N>.`
    if ts.eat_phrase(&["increase", "the", "result", "of", "each", "die"])
        && let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
        && ts.eat_any_word(&["roll", "rolls"])
        && ts.eat_word("by")
        && let Some(delta) = ts.next_number(false)
    {
        let _ = ts.eat_period();
        if ts.is_eof() {
            return Some(player_rules::wrap_optional_cond(
                StaticAbility::ModifyDieRollResult { player, delta },
                condition,
            ));
        }
    }
    ts.restore(cp);

    // 13. `The top card of your library is a Food token. [It's still a card.]` (`All-You-Can-Eat Buffet`)
    if ts.eat_phrase(&["the", "top", "card", "of"])
        && matches!(
            try_parse(ts, crate::v2::filter::parse_zone_ref),
            Ok(crate::v2::ir::ZoneRef {
                zone: crate::v2::ir::ZoneKind::Library,
                owner: crate::v2::ir::ZoneOwner::You,
            })
        )
        && ts.eat_phrase(&["is", "a", "food", "token"])
    {
        let _ = ts.eat_period();
        let still_card = ts.eat_phrase(&["it's", "still", "a", "card"])
            || ts.eat_phrase(&["it", "is", "still", "a", "card"]);
        let _ = ts.eat_period();
        if ts.is_eof() {
            return Some(player_rules::wrap_optional_cond(
                StaticAbility::TopOfLibraryIsFoodToken {
                    player: PlayerRef::You,
                    still_card,
                },
                condition,
            ));
        }
    }
    ts.restore(cp);

    // 14a. Unstable (`Graveyard Busybody`): `All graveyards are also your graveyards.`
    if ts.eat_phrase(&["all", "graveyards", "are", "also", "your", "graveyards"]) {
        let _ = ts.eat_period();
        if ts.is_eof() {
            return Some(player_rules::wrap_optional_cond(
                StaticAbility::AllGraveyardsAreAlsoYours,
                condition,
            ));
        }
    }
    ts.restore(cp);

    // 14b. Un-set (`Pinkie Pie`): `Your party consists of [each] <filter>, and your party is always full.`
    if ts.eat_phrase(&["your", "party", "consists", "of"]) {
        let _ = ts.eat_word("each");
        if let Ok(filter) = try_parse(ts, parse_object_filter)
            && !filter.is_empty()
            && ts.eat_comma()
            && ts.eat_phrase(&["and", "your", "party", "is", "always", "full"])
        {
            let _ = ts.eat_period();
            if ts.is_eof() {
                return Some(player_rules::wrap_optional_cond(
                    StaticAbility::PartyIsAlwaysFull {
                        filter: Box::new(filter),
                    },
                    condition,
                ));
            }
        }
    }
    ts.restore(cp);

    // 15. Commander Bounty variant (`Wanted!`): deck setup and turn-based bounty offering/escalation rules
    if let Some(rule) = try_parse_bounty_variant_rule(ts) {
        let _ = ts.eat_period();
        if ts.is_eof() {
            return Some(player_rules::wrap_optional_cond(
                StaticAbility::BountyVariantRule(rule),
                condition,
            ));
        }
    }
    ts.restore(cp);

    // 14. Unstable (`Ninja`): `You may activate ~'s augment ability any time you could cast an instant.`
    if ts.eat_phrase(&["you", "may", "activate"])
        && ts.eat_tilde()
        && ts.eat_word("'s")
        && matches!(
            try_parse(ts, crate::v2::keywords::parse_keyword_kind),
            Ok(crate::v2::ir::KeywordKind::Augment)
        )
        && ts.eat_word("ability")
        && ts.eat_phrase(&["any", "time", "you", "could", "cast", "an", "instant"])
    {
        let _ = ts.eat_period();
        if ts.is_eof() {
            return Some(player_rules::wrap_optional_cond(
                StaticAbility::ActivateAugmentAsInstant,
                condition,
            ));
        }
    }
    ts.restore(cp);

    // 15. Unstable (`Do-It-Yourself Seraph`): `~ has the text box of each card exiled with ~ in addition to its own.`
    if ts.eat_tilde()
        && ts.eat_phrase(&["has", "the", "text", "box", "of"])
        && matches!(
            try_parse(ts, crate::v2::filter::parse_subject_ref),
            Ok(SubjectRef::Each(flt))
                if *flt == ObjectFilter {
                    any_card: true,
                    flags: crate::v2::ir::FilterFlags::EXILED_WITH_SELF,
                    ..Default::default()
                }
        )
        && ts.eat_phrase(&["in", "addition", "to", "its", "own"])
    {
        let _ = ts.eat_period();
        if ts.is_eof() {
            return Some(StaticAbility::SubjectRule {
                subject: SubjectRef::SelfObject,
                rule: SubjectStaticRule::HasTextBoxOfExiledWithSelf,
                condition,
            });
        }
    }
    ts.restore(cp);

    None
}

/// Parse the CR 407.1 ante deck-removal pregame clause:
/// `Remove ~ from your deck before playing if you're not playing for ante`.
pub(crate) fn is_remove_unless_ante_clause(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_word("remove")
        && ts.eat_tilde()
        && ts.eat_phrase(&["from", "your", "deck", "before", "playing"])
        && ts.eat_word("if")
        && parse_not_playing_for_ante_guard(ts)
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_not_playing_for_ante_guard(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["you're", "not", "playing", "for", "ante"])
}

fn lookup_cost_formula_keyword(word: &str) -> Option<crate::v2::ir::KeywordKind> {
    use crate::v2::ir::KeywordKind;
    match word {
        "escape" => Some(KeywordKind::Escape),
        "replicate" => Some(KeywordKind::Replicate),
        "blitz" => Some(KeywordKind::Blitz),
        "dash" => Some(KeywordKind::Dash),
        "flashback" => Some(KeywordKind::Flashback),
        "encore" => Some(KeywordKind::Encore),
        "madness" => Some(KeywordKind::Madness),
        "emerge" => Some(KeywordKind::Emerge),
        "plot" => Some(KeywordKind::Plot),
        "mayhem" => Some(KeywordKind::Mayhem),
        "scavenge" => Some(KeywordKind::Scavenge),
        "foretell" => Some(KeywordKind::Foretell),
        "miracle" => Some(KeywordKind::Miracle),
        "unearth" => Some(KeywordKind::Unearth),
        "harmonize" => Some(KeywordKind::Harmonize),
        "sneak" => Some(KeywordKind::Sneak),
        "warp" => Some(KeywordKind::Warp),
        "embalm" => Some(KeywordKind::Embalm),
        _ => None,
    }
}

fn parse_if_you_do_static_companion(ts: &mut TokenStream<'_>) -> Option<StaticAbility> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["if", "you", "do"]) && ts.eat_comma() {
        let body_cp = ts.checkpoint();
        let subj_opt = if ts.eat_word("it") || ts.eat_tilde() {
            Some(SubjectRef::SelfObject)
        } else if ts.eat_phrase(&["that", "creature"]) {
            Some(SubjectRef::Anaphora(
                crate::v2::ir::AnaphoraRef::ThatCreature,
            ))
        } else if ts.eat_phrase(&["that", "permanent"]) {
            Some(SubjectRef::Anaphora(
                crate::v2::ir::AnaphoraRef::ThatPermanent,
            ))
        } else {
            None
        };
        if let Some(subject) = subj_opt
            && ts.eat_phrase(&["enters", "with"])
        {
            let mut additional = ts.eat_phrase(&["an", "additional"]);
            let count = if additional || ts.eat_any_word(&["a", "an"]) {
                ValueExpr::Const(1)
            } else if ts.eat_phrase(&["that", "many"]) {
                ValueExpr::PriorActionCount(crate::v2::ir::PriorActionKind::ThatMany)
            } else if let Ok(v) = try_parse(ts, parse_value_expr) {
                v
            } else {
                ts.restore(cp);
                return None;
            };
            if ts.eat_word("additional") {
                additional = true;
            }
            if let Ok(kind) = try_parse(ts, crate::v2::filter::parse_counter_kind)
                && ts.eat_any_word(&["counter", "counters"])
                && ts.eat_phrase(&["on", "it"])
            {
                return Some(StaticAbility::EntersWithCountersStatic {
                    subject,
                    kind,
                    count,
                    additional,
                    condition: None,
                });
            }
            ts.restore(cp);
            return None;
        }
        ts.restore(body_cp);
        if (ts.eat_word("it") || ts.eat_tilde())
            && ts.eat_word("gains")
            && let Some(quoted) = ts.next_quoted()
            && let Ok(ability) = ts.compile_quoted_permanent_ability(quoted)
        {
            return Some(StaticAbility::GrantAbility {
                subject: SubjectRef::SelfObject,
                ability: Box::new(ability),
                condition: None,
            });
        }
    }
    ts.restore(cp);
    None
}

fn parse_spend_only_mana_to_cast(
    ts: &mut TokenStream<'_>,
    condition: Option<ConditionExpr>,
) -> Option<StaticAbility> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["spend", "only", "mana", "produced", "by"])
        && let Ok(filter) = try_parse(ts, parse_object_filter)
        && ts.eat_phrase(&["to", "cast"])
        && (ts.eat_tilde() || ts.eat_word("it"))
    {
        let _ = ts.eat_phrase(&["this", "way"]);
        let spent_cond = ConditionExpr::Not(Box::new(ConditionExpr::FilterCheck {
            filter: Box::new(filter),
            kind: crate::v2::ir::FilterConditionKind::ManaSpentFrom,
            value: 1,
        }));
        return Some(StaticAbility::RuleRestriction {
            subject: Some(SubjectRef::SelfObject),
            rule: RuleRestrictionKind::CantBeCast,
            condition: Some(and_cond(condition, spent_cond)),
        });
    }
    ts.restore(cp);
    None
}

fn parse_reduces_only_color_mana_sentence(ts: &mut TokenStream<'_>) -> Option<StaticAbility> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["this", "effect", "reduces", "only"]) {
        let _ = ts.eat_phrase(&["the", "amount", "of"]);
        let is_colored = ts.eat_word("colored")
            || ts
                .peek_word()
                .and_then(|w| crate::vocab::lookup_color(&w.to_ascii_lowercase()))
                .is_some_and(|_| {
                    ts.next_word();
                    true
                });
        if is_colored && ts.eat_phrase(&["mana", "you", "pay"]) {
            return Some(StaticAbility::GlobalFlag(StaticFlagKind::CostReductionRule));
        }
    }
    ts.restore(cp);
    None
}

pub(crate) fn parse_keyword_cost_formula(ts: &mut TokenStream<'_>) -> Option<StaticAbility> {
    let cp = ts.checkpoint();
    if ts.eat_any_word(&["the", "its"]) {
        let keyword = if ts.eat_phrase(&["beam", "me", "up"]) {
            Some(crate::v2::ir::KeywordKind::BeamMeUp)
        } else {
            ts.next_word()
                .and_then(|kw_word| lookup_cost_formula_keyword(&kw_word.to_ascii_lowercase()))
        };
        if let Some(keyword) = keyword
            && ts.eat_phrase(&["cost", "is"])
        {
            let _ = ts.eat_phrase(&["equal", "to"]);
            let owner_ok = ts.eat_word("its")
                || (ts.eat_any_word(&["the", "that"]) && ts.eat_any_word(&["card's", "spell's"]));
            if owner_ok && ts.eat_word("mana") && ts.eat_word("cost") {
                if ts.eat_phrase(&["reduced", "by"])
                    && let Some(delta) = ts.eat_mana_cost()
                {
                    return Some(StaticAbility::Compound(vec![
                        StaticAbility::KeywordCostFormula {
                            keyword,
                            extra_cost: None,
                        },
                        StaticAbility::CostModifier {
                            subject: ObjectFilter {
                                any_spell: true,
                                required_keywords: vec![keyword],
                                ..Default::default()
                            },
                            self_spell: false,
                            delta,
                            less: true,
                            scale: None,
                            min_mana: None,
                            condition: None,
                        },
                    ]));
                }
                if ts.peek_word().is_some_and(|w| {
                    matches!(
                        w.to_ascii_lowercase().as_str(),
                        "reduced" | "minus" | "less"
                    )
                }) {
                    ts.restore(cp);
                    return None;
                }
                let extra_cost = if ts.eat_word("plus") {
                    match try_parse(ts, parse_cost_list) {
                        Ok(costs) if !costs.is_empty() => Some(costs),
                        _ => {
                            ts.restore(cp);
                            return None;
                        }
                    }
                } else {
                    None
                };
                return Some(StaticAbility::KeywordCostFormula {
                    keyword,
                    extra_cost,
                });
            }
        }
    }
    ts.restore(cp);
    None
}

fn parse_mana_of_any_type_clause(ts: &mut TokenStream<'_>) -> Option<StaticAbility> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["mana", "of", "any"]) {
        let is_type = if ts.eat_word("type") {
            true
        } else if ts.eat_word("color") {
            false
        } else {
            ts.restore(cp);
            return None;
        };
        if ts.eat_phrase(&["can", "be", "spent", "to"]) {
            let cast_kind = if is_type {
                FilterStaticKind::SpendManaAsAnyType
            } else {
                FilterStaticKind::SpendManaAsAnyColor
            };
            let act_kind = if is_type {
                FilterStaticKind::SpendManaAsAnyTypeForAbilities
            } else {
                FilterStaticKind::SpendManaAsAnyColorForAbilities
            };
            if ts.eat_word("cast")
                && (ts.eat_word("it")
                    || ts.eat_phrase(&["that", "spell"])
                    || ts.eat_phrase(&["those", "spells"]))
            {
                return Some(StaticAbility::FilterRule {
                    filter: ObjectFilter {
                        any_spell: true,
                        ..Default::default()
                    },
                    kind: cast_kind,
                });
            }
            if ts.eat_word("activate") {
                if ts.eat_tilde() && ts.eat_word("'s") && ts.eat_word("abilities") {
                    return Some(StaticAbility::FilterRule {
                        filter: ObjectFilter {
                            predicates: vec![crate::v2::ir::FilterPredicate::NamedSelf],
                            ..Default::default()
                        },
                        kind: act_kind,
                    });
                }
                if ts.eat_phrase(&["abilities", "of"])
                    && let Ok(filter) = try_parse(ts, parse_object_filter)
                {
                    return Some(StaticAbility::FilterRule {
                        filter,
                        kind: act_kind,
                    });
                }
            }
        }
    }
    ts.restore(cp);
    None
}

fn parse_static_core(
    ts: &mut TokenStream<'_>,
    condition: Option<ConditionExpr>,
) -> PResult<StaticAbility> {
    let saved_cond = condition.clone();
    let st = parse_static_core_inner(ts, condition)?;
    if let Some(cond) = saved_cond
        && !ability_preserves_condition(&st)
    {
        return Ok(StaticAbility::Conditional {
            condition: cond,
            inner: Box::new(st),
        });
    }
    Ok(st)
}

fn parse_static_core_inner(
    ts: &mut TokenStream<'_>,
    condition: Option<ConditionExpr>,
) -> PResult<StaticAbility> {
    // 0. `As an additional cost to cast this spell/~/<flt>, [you may] <cost_list>`
    {
        let ac_cp = ts.checkpoint();
        if ts.eat_phrase(&["as", "an", "additional", "cost", "to", "cast"]) {
            let spell_filter = if ts.eat_phrase(&["this", "spell"]) || ts.eat_tilde() {
                Some(None)
            } else if let Ok(flt) = try_parse(ts, parse_object_filter) {
                Some(Some(flt))
            } else {
                None
            };
            if let Some(spell_filter) = spell_filter
                && ts.eat_comma()
            {
                let optional = ts.eat_phrase(&["you", "may"]);
                let half_cp = ts.checkpoint();
                if ts.eat_phrase(&["sacrifice", "half", "the"])
                    && let Ok(flt) = try_parse(ts, parse_object_filter)
                {
                    let rounding = if ts.eat_rounded_modifier() == Some(true) {
                        crate::ast::Rounding::Up
                    } else {
                        crate::ast::Rounding::Down
                    };
                    return Ok(StaticAbility::AdditionalCost {
                        costs: vec![crate::v2::ir::Cost::Sacrifice {
                            count: ValueExpr::Div {
                                expr: Box::new(ValueExpr::Count(Box::new(flt.clone()))),
                                denom: 2,
                                rounding,
                            },
                            filter: flt,
                        }],
                        optional,
                        spell_filter,
                    });
                }
                ts.restore(half_cp);
                if let Ok(costs) = try_parse(ts, parse_cost_list)
                    && !costs.is_empty()
                {
                    return Ok(StaticAbility::AdditionalCost {
                        costs,
                        optional,
                        spell_filter,
                    });
                }
            }
        }
        ts.restore(ac_cp);
    }

    // 00. Global, combat-rule, and extended keyword statics (`global_rules.rs`)
    if let Ok(st) = try_parse(ts, |s| parse_global_static_ability(s, condition.clone())) {
        return Ok(st);
    }

    // 0aa00. Static damage redirection
    {
        let ecp = ts.checkpoint();
        if let Ok((rep, _)) = try_parse(
            ts,
            crate::v2::clause::player_actions::parse_damage_redirect_replacement,
        ) {
            return Ok(match condition {
                Some(c) => StaticAbility::ConditionalReplacement {
                    condition: c,
                    replacement: Box::new(rep),
                },
                None => StaticAbility::ConditionalReplacement {
                    condition: ConditionExpr::Flag(ConditionFlag::ControlsSelf),
                    replacement: Box::new(rep),
                },
            });
        }
        ts.restore(ecp);
    }

    // 0aa00. Bare Level Up base P/T row (`3/3`, `6/6`)
    if let Some((p, t)) = ts.next_base_pt() {
        return Ok(StaticAbility::LevelStructure(LevelMarker::BasePT(p, t)));
    }

    // 0aa0. Class level header (`Level 2`) or Level Up band (`LEVEL 1-2`, `LEVEL 3+`)
    if ts.eat_word("level")
        && let Some(lvl) = ts.next_number(false).and_then(|n| u8::try_from(n).ok())
    {
        if matches!(
            ts.peek().map(|t| &t.kind),
            Some(crate::v2::lexer::TokenKind::Plus)
        ) {
            ts.next_tok();
            return Ok(StaticAbility::LevelStructure(LevelMarker::Band {
                min: lvl,
                max: None,
            }));
        }
        if matches!(
            ts.peek().map(|t| &t.kind),
            Some(crate::v2::lexer::TokenKind::Minus)
        ) {
            ts.next_tok();
            if let Some(hi) = ts.next_number(false).and_then(|n| u8::try_from(n).ok()) {
                return Ok(StaticAbility::LevelStructure(LevelMarker::Band {
                    min: lvl,
                    max: Some(hi),
                }));
            }
        }
        return Ok(StaticAbility::LevelStructure(LevelMarker::ClassLevel(lvl)));
    }

    // 0aa0b. `If you would lose unspent mana, that mana becomes <color|colorless> instead`
    {
        let ucp = ts.checkpoint();
        if ts.eat_phrase(&["if", "you", "would", "lose", "unspent", "mana"])
            && ts.eat_comma()
            && ts.eat_phrase(&["that", "mana", "becomes"])
        {
            let color_mask = if ts.eat_word("colorless") {
                Some(crate::ast::ColorMask::EMPTY)
            } else if let Some(w) = ts.peek_word()
                && let Some(c) = crate::vocab::lookup_color(&w.to_ascii_lowercase())
            {
                ts.next_word();
                Some(c)
            } else {
                None
            };
            if let Some(mask) = color_mask
                && ts.eat_word("instead")
            {
                return Ok(StaticAbility::PlayerRestriction {
                    player: PlayerRef::You,
                    restriction: PlayerRestrictionKind::ConvertUnspentMana(mask),
                    condition,
                });
            }
        }
        ts.restore(ucp);
    }

    // 0aa0b. `If you cast a spell this way, [you] [may] ...`
    if let Some(st) = parse_if_you_cast_a_spell_this_way(ts, condition.clone()) {
        return Ok(st);
    }

    // 0aa0b2. `The/Its <kw> cost is equal to its/the card's mana cost [plus <cost>]`
    if let Some(st) = parse_keyword_cost_formula(ts) {
        return Ok(st);
    }

    // 0aa0b3. `Mana of any type/color can be spent to cast ... / activate ...`
    if let Some(st) = parse_mana_of_any_type_clause(ts) {
        return Ok(st);
    }

    // 0aa0c. `bands with other <flt>` (quoted granted banding ability)
    {
        let bcp = ts.checkpoint();
        if ts.eat_phrase(&["bands", "with", "other"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
        {
            return Ok(StaticAbility::GrantKeywords {
                subject: SubjectRef::SelfObject,
                keywords: vec![crate::v2::ir::KeywordSpec {
                    kind: crate::v2::ir::KeywordKind::Banding,
                    param: Some(crate::v2::ir::KeywordParam::Filter(Box::new(flt))),
                }],
                condition,
            });
        }
        ts.restore(bcp);
    }

    // 0aa1. Deckbuilding / Reveal-top / Max-hand / Once-per-turn statics
    if ts.eat_phrase(&[
        "play", "with", "the", "top", "card", "of", "your", "library", "revealed",
    ]) {
        return Ok(StaticAbility::VisibilityRule {
            player: PlayerRef::You,
            kind: VisibilityKind::PlayWithTopRevealed,
        });
    }
    if ts.eat_phrase(&["play", "with", "your", "hand", "revealed"]) {
        return Ok(StaticAbility::PlayerRestriction {
            player: PlayerRef::You,
            restriction: PlayerRestrictionKind::PlaysWithHandRevealed,
            condition,
        });
    }
    if ts.eat_phrase(&[
        "a", "deck", "can", "have", "any", "number", "of", "cards", "named",
    ]) {
        if ts.eat_tilde() {
            return Ok(StaticAbility::GlobalFlag(StaticFlagKind::AnyNumberInDeck));
        }
        let mut saw_name = false;
        loop {
            let ncp = ts.checkpoint();
            if ts.eat_comma() {
                if ts
                    .peek_word()
                    .is_some_and(|w| w.chars().next().is_some_and(|c| c.is_ascii_uppercase()))
                {
                    continue;
                }
                ts.restore(ncp);
                break;
            }
            if let Some(w) = ts.peek_word()
                && (w.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                    || matches!(
                        w,
                        "of" | "the" | "in" | "and" | "to" | "for" | "with" | "from" | "on"
                    ))
            {
                ts.next_word();
                saw_name = true;
            } else {
                break;
            }
        }
        if saw_name {
            return Ok(StaticAbility::GlobalFlag(StaticFlagKind::AnyNumberInDeck));
        }
    }
    if ts.eat_word("draft") && ts.eat_tilde() && ts.eat_phrase(&["face", "up"]) {
        return Ok(StaticAbility::GlobalFlag(StaticFlagKind::DraftFaceUp));
    }
    {
        let hcp = ts.checkpoint();
        let hand_player = if ts.eat_phrase(&["your", "maximum", "hand", "size"]) {
            Some(PlayerRef::You)
        } else if ts.eat_phrase(&["each", "opponent's", "maximum", "hand", "size"]) {
            Some(PlayerRef::EachOpponent)
        } else if ts.eat_phrase(&["each", "player's", "maximum", "hand", "size"]) {
            Some(PlayerRef::EachPlayer)
        } else if ts.eat_phrase(&["the", "chosen", "player's", "maximum", "hand", "size"]) {
            Some(PlayerRef::ChosenPlayer)
        } else {
            None
        };
        if let Some(player) = hand_player {
            if ts.eat_phrase(&["is", "equal", "to"]) {
                let value = parse_static_value_expr(ts)?;
                return Ok(StaticAbility::HandSize {
                    player,
                    rule: HandSizeRule::Set(value),
                });
            }
            if ts.eat_phrase(&["is", "increased", "by"])
                && let Some(n) = ts.next_number(false)
            {
                return Ok(StaticAbility::HandSize {
                    player,
                    rule: HandSizeRule::Delta(i16::try_from(n).unwrap_or(1)),
                });
            }
            if ts.eat_phrase(&["is", "reduced", "by"])
                && let Some(n) = ts.next_number(false)
            {
                return Ok(StaticAbility::HandSize {
                    player,
                    rule: HandSizeRule::Delta(-i16::try_from(n).unwrap_or(1)),
                });
            }
            if ts.eat_word("is") {
                let value = parse_value_expr(ts)?;
                return Ok(StaticAbility::HandSize {
                    player,
                    rule: HandSizeRule::Set(value),
                });
            }
        }
        ts.restore(hcp);
    }
    if ts.eat_phrase(&["players", "have", "no", "maximum", "hand", "size"])
        || ts.eat_phrase(&["each", "player", "has", "no", "maximum", "hand", "size"])
    {
        let first = StaticAbility::PlayerRestriction {
            player: PlayerRef::EachPlayer,
            restriction: PlayerRestrictionKind::NoMaxHandSize,
            condition: condition.clone(),
        };
        if parse_dont_lose_for_empty_library_tail(ts) {
            return Ok(StaticAbility::Compound(vec![
                first,
                StaticAbility::PlayerRestriction {
                    player: PlayerRef::EachPlayer,
                    restriction: PlayerRestrictionKind::CantLoseForEmptyLibrary,
                    condition,
                },
            ]));
        }
        return Ok(first);
    }
    // `No more than <N> creature(s) can attack [you/~] each combat` / `can block each combat`
    {
        let ncp = ts.checkpoint();
        if ts.eat_phrase(&["no", "more", "than"])
            && let Some(n) = ts.next_number(false)
            && (ts.eat_word("creature") || ts.eat_word("creatures"))
        {
            if ts.eat_phrase(&["can", "attack"]) {
                let target = if ts.peek_phrase(&["each", "combat"]) {
                    None
                } else {
                    opt(ts, parse_subject_ref)
                };
                if ts.eat_phrase(&["each", "combat"]) {
                    return Ok(StaticAbility::MaxAttackersPerCombat {
                        max: u8::try_from(n.max(0)).unwrap_or(1),
                        target,
                    });
                }
            } else if ts.eat_phrase(&["can", "block", "each", "combat"]) {
                return Ok(StaticAbility::MaxBlockersPerCombat(
                    u8::try_from(n.max(0)).unwrap_or(1),
                ));
            }
        }
        ts.restore(ncp);
    }
    // `Untap ~ during each other player's untap step`
    {
        let ucp = ts.checkpoint();
        if ts.eat_word("untap")
            && let Ok(subject) = try_parse(ts, parse_subject_ref)
            && ts.eat_phrase(&["during", "each", "other", "player's", "untap", "step"])
        {
            return Ok(StaticAbility::SubjectRule {
                subject,
                rule: SubjectStaticRule::UntapDuringEachOtherUntap,
                condition,
            });
        }
        ts.restore(ucp);
    }
    // `If <flt | ~> attacks, ~ also attacks if able` OR `If <flt | ~> attacks, all <flt2> attack if able`
    {
        let ecp = ts.checkpoint();
        if ts.eat_word("if") {
            let trigger_flt = if ts.eat_tilde() {
                Ok(ObjectFilter::default())
            } else {
                try_parse(ts, parse_object_filter)
            };
            if let Ok(trigger_filter) = trigger_flt
                && (ts.eat_word("attacks") || ts.eat_word("attack"))
                && ts.eat_comma()
            {
                if ts.eat_tilde() && ts.eat_phrase(&["also", "attacks", "if", "able"]) {
                    return Ok(StaticAbility::FilterRule {
                        filter: trigger_filter,
                        kind: FilterStaticKind::AlsoAttacksIfAble,
                    });
                }
                if ts.eat_word("all")
                    && let Ok(must_flt) = try_parse(ts, parse_object_filter)
                    && (ts.eat_phrase(&["attack", "if", "able"])
                        || ts.eat_phrase(&["attacks", "if", "able"]))
                {
                    return Ok(StaticAbility::SubjectRule {
                        subject: SubjectRef::All(Box::new(must_flt)),
                        rule: SubjectStaticRule::MustAttack,
                        condition,
                    });
                }
            }
        }
        ts.restore(ecp);
    }
    // `You don't lose the game for having 0 or less life`
    {
        let zcp = ts.checkpoint();
        if ts.eat_phrase(&["you", "don't", "lose", "the", "game", "for", "having"])
            && ts.next_number(false) == Some(0)
            && ts.eat_phrase(&["or", "less", "life"])
        {
            return Ok(StaticAbility::GlobalFlag(
                StaticFlagKind::DontLoseForZeroLife,
            ));
        }
        ts.restore(zcp);
    }
    // `Cast ~ only if <cond>`
    {
        let ccp = ts.checkpoint();
        if ts.eat_word("cast")
            && (ts.eat_tilde() || ts.eat_phrase(&["this", "spell"]))
            && ts.eat_phrase(&["only", "if"])
            && let Ok(cond) = try_parse(ts, parse_static_condition)
        {
            return Ok(StaticAbility::RuleRestriction {
                subject: Some(SubjectRef::SelfObject),
                rule: RuleRestrictionKind::CantBeCast,
                condition: Some(and_cond(condition, ConditionExpr::Not(Box::new(cond)))),
            });
        }
        ts.restore(ccp);
    }
    // `<flt1> [and <flt2>] entering [the battlefield] don't cause abilities [of <flt3>] to trigger`
    {
        let dcp = ts.checkpoint();
        if let Ok(mut filter) = try_parse(ts, parse_object_filter) {
            let acp = ts.checkpoint();
            if ts.eat_word("and")
                && let Ok(f2) = try_parse(ts, parse_object_filter)
            {
                filter = ObjectFilter {
                    predicates: vec![FilterPredicate::AnyOf(vec![filter, f2])],
                    ..Default::default()
                };
            } else {
                ts.restore(acp);
            }
            if ts.eat_word("entering") {
                let _ = ts.eat_phrase(&["the", "battlefield"]);
                let or_dies = ts.eat_phrase(&["or", "dying"]);
                if ts.eat_phrase(&["don't", "cause", "abilities"]) {
                    let permanent_filter = if ts.eat_word("of") {
                        opt(ts, parse_object_filter)
                    } else {
                        None
                    };
                    if ts.eat_phrase(&["to", "trigger"]) {
                        return Ok(StaticAbility::TriggerModifier {
                            kind: if or_dies {
                                TriggerModifierKind::EntersOrDiesDontTrigger
                            } else {
                                TriggerModifierKind::EntersDontTrigger
                            },
                            filter,
                            permanent_filter,
                            extra_count: 0,
                        });
                    }
                }
            }
        }
        ts.restore(dcp);
    }
    // `Double all damage that <flt> would deal`
    {
        let dcp = ts.checkpoint();
        if ts.eat_phrase(&["double", "all", "damage", "that"])
            && let Ok(source) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["would", "deal"])
        {
            return Ok(StaticAbility::FilterRule {
                filter: source,
                kind: FilterStaticKind::DoubleDamage,
            });
        }
        ts.restore(dcp);
    }
    // Scoped activation cost modifiers (`parse_activation_cost_modifier_static`)
    if let Ok(acm) = try_parse(ts, |s| {
        parse_activation_cost_modifier_static(s, condition.clone())
    }) {
        return Ok(acm);
    }
    {
        let acp = ts.checkpoint();
        if ts.eat_phrase(&["all", "creatures", "able", "to", "block"])
            && let Ok(mut subject) = try_parse(ts, parse_subject_ref)
        {
            let ocp = ts.checkpoint();
            if ts.eat_word("or")
                && let Ok(other) = try_parse(ts, parse_subject_ref)
            {
                subject = SubjectRef::Compound(vec![subject, other]);
            } else {
                ts.restore(ocp);
            }
            if ts.eat_phrase(&["do", "so"]) {
                return Ok(StaticAbility::SubjectRule {
                    subject,
                    rule: SubjectStaticRule::AllMustBlock,
                    condition,
                });
            }
        }
        ts.restore(acp);
    }
    {
        let acp = ts.checkpoint();
        if ts.eat_word("all")
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && !flt.is_empty()
            && ts.eat_phrase(&["able", "to", "block"])
            && matches!(try_parse(ts, parse_subject_ref), Ok(SubjectRef::SelfObject))
            && ts.eat_phrase(&["do", "so"])
        {
            return Ok(StaticAbility::RuleRestriction {
                subject: Some(SubjectRef::SelfObject),
                rule: RuleRestrictionKind::AllAbleMustBlockSelf(Box::new(flt)),
                condition,
            });
        }
        ts.restore(acp);
    }
    {
        let cp = ts.checkpoint();
        let your_turn_only = ts.eat_phrase(&["once", "during", "each", "of", "your", "turns"]);
        let once_turn = your_turn_only || ts.eat_phrase(&["once", "each", "turn"]);
        if once_turn && ts.eat_comma() && ts.eat_phrase(&["you", "may"]) {
            let pay_cp = ts.checkpoint();
            if ts.eat_word("pay")
                && let Some(mc) = ts.eat_mana_cost()
            {
                if ts.eat_phrase(&["to", "reroll", "one", "or", "more"])
                    && ts.eat_phrase(&["dice", "you", "rolled"])
                {
                    return Ok(StaticAbility::GrantAbility {
                        subject: SubjectRef::SelfObject,
                        ability: Box::new(crate::v2::ir::CompiledFaceV2 {
                            spell_effects: vec![crate::v2::ir::Effect::MutatePlayer {
                                player: PlayerRef::You,
                                mutation: crate::v2::ir::PlayerMutation::RerollDiceWithCost {
                                    cost: Box::new(crate::v2::ir::Cost::Mana(mc)),
                                    once_each_turn: true,
                                    your_turn_only,
                                },
                                duration: crate::v2::ir::Duration::Permanent,
                            }],
                            ..Default::default()
                        }),
                        condition,
                    });
                }
                if ts.eat_phrase(&["rather", "than", "pay", "the", "mana", "cost", "for"])
                    && let Ok(mut filter) = try_parse(ts, parse_object_filter)
                {
                    let _ = ts.eat_phrase(&["you", "cast"]);
                    let zone = if ts.eat_word("from") {
                        opt(ts, parse_zone_ref)
                    } else {
                        filter.zones.pop()
                    };
                    let free = mc.symbols.len() == 1
                        && matches!(mc.symbols[0], crate::v2::ir::ManaSymbol::Generic(0));
                    let turn_cond = your_turn_only.then_some(ConditionExpr::Flag(
                        crate::v2::ir::ConditionFlag::IsYourTurn,
                    ));
                    return Ok(StaticAbility::ZoneCastPermission {
                        player: PlayerRef::You,
                        filter: Some(filter),
                        subject: None,
                        zone,
                        mode: CastPermissionMode::OncePerTurn {
                            free,
                            alt_cost: if free {
                                None
                            } else {
                                Some(vec![crate::v2::ir::Cost::Mana(mc)])
                            },
                        },
                        condition: merge_cond(condition, turn_cond),
                    });
                }
            }
            ts.restore(pay_cp);
            if ts.eat_word("cast") || ts.eat_word("play") {
                let f1_start = ts.pos;
                if let Ok(mut filter) = try_parse(ts, parse_object_filter)
                    && filter.zones.len() <= 2
                {
                    let f1_end = ts.pos;
                    let mut zones =
                        player_rules::drain_zones_with_top(ts, &mut filter, f1_start, f1_end);
                    let mut zones_conflict = false;
                    let or_cp = ts.checkpoint();
                    if ts.eat_phrase(&["or", "cast"]) || ts.eat_phrase(&["and", "cast"]) {
                        let f2_start = ts.pos;
                        if let Ok(mut f2) = try_parse(ts, parse_object_filter) {
                            let f2_end = ts.pos;
                            let f2_zones =
                                player_rules::drain_zones_with_top(ts, &mut f2, f2_start, f2_end);
                            if zones.is_empty() {
                                zones = f2_zones;
                            } else if !f2_zones.is_empty() && f2_zones != zones {
                                zones_conflict = true;
                            }
                            filter = ObjectFilter {
                                predicates: vec![FilterPredicate::AnyOf(vec![filter, f2])],
                                ..Default::default()
                            };
                        } else {
                            ts.restore(or_cp);
                        }
                    }
                    if !zones_conflict {
                        if zones.is_empty() && ts.eat_word("from") {
                            if ts.eat_word("among") {
                                let _ = ts.eat_word("the");
                                let a_start = ts.pos;
                                if let Ok(mut among_flt) = try_parse(ts, parse_object_filter) {
                                    let a_end = ts.pos;
                                    let among_zones = if among_flt.zones.is_empty() {
                                        vec![(
                                            crate::v2::ir::ZoneRef {
                                                zone: crate::v2::ir::ZoneKind::Exile,
                                                owner: crate::v2::ir::ZoneOwner::Default,
                                            },
                                            false,
                                        )]
                                    } else {
                                        player_rules::drain_zones_with_top(
                                            ts,
                                            &mut among_flt,
                                            a_start,
                                            a_end,
                                        )
                                    };
                                    if filter.owner.is_none() {
                                        filter.owner = among_flt.owner;
                                    }
                                    if filter.controller.is_none() {
                                        filter.controller = among_flt.controller;
                                    }
                                    filter.flags = filter.flags.union(among_flt.flags);
                                    filter.predicates.extend(among_flt.predicates);
                                    zones.extend(among_zones);
                                }
                            } else if let Ok(zlist) =
                                try_parse(ts, player_rules::parse_zone_list_with_top)
                            {
                                zones.extend(zlist);
                            }
                        }
                        if zones.is_empty()
                            && filter
                                .flags
                                .contains(crate::v2::ir::FilterFlags::EXILED_WITH_SELF)
                        {
                            zones.push((
                                crate::v2::ir::ZoneRef {
                                    zone: crate::v2::ir::ZoneKind::Exile,
                                    owner: crate::v2::ir::ZoneOwner::Default,
                                },
                                false,
                            ));
                        }
                        if !zones.is_empty() {
                            while ts.eat_word("or") {
                                let oz_cp = ts.checkpoint();
                                let _ = ts.eat_word("from");
                                let top_only = ts.eat_phrase(&["the", "top", "of"]);
                                if let Ok(z2) = try_parse(ts, parse_zone_ref) {
                                    zones.push((z2, top_only));
                                } else {
                                    ts.restore(oz_cp);
                                    break;
                                }
                            }
                        }
                        let _ = ts.eat_phrase(&["this", "turn"]);
                        let free = ts.eat_phrase(&["without", "paying", "its", "mana", "cost"])
                            || ts.eat_phrase(&["without", "paying", "their", "mana", "costs"]);
                        let alt_cost = if !free && ts.eat_word("by") {
                            let costs = opt(ts, parse_cost_list);
                            let _ = ts.eat_in_addition_to_other_costs()
                                || ts.eat_any_phrase(&[
                                    &["rather", "than", "paying", "its", "mana", "cost"],
                                    &["rather", "than", "paying", "their", "mana", "costs"],
                                ]);
                            costs
                        } else {
                            None
                        };
                        let _ = ts.eat_phrase(&["rather", "than", "paying", "its", "mana", "cost"]);
                        let extra_cond = if ts.eat_word("if") {
                            opt(ts, parse_static_condition)
                        } else {
                            None
                        };
                        let turn_cond = your_turn_only.then_some(ConditionExpr::Flag(
                            crate::v2::ir::ConditionFlag::IsYourTurn,
                        ));
                        let merged = merge_cond(merge_cond(condition, turn_cond), extra_cond);
                        let spend_as_any_color = eat_spend_any_color_to_cast_tail(ts);
                        let mode = CastPermissionMode::OncePerTurn { free, alt_cost };
                        return Ok(StaticAbility::ZoneCastPermissionExt {
                            player: PlayerRef::You,
                            filter: Some(filter),
                            zones,
                            mode,
                            spend_as_any_color,
                            mana_source_filter: None,
                            on_cast_rider: None,
                            condition: merged,
                        });
                    }
                }
            }
        }
        ts.restore(cp);
    }

    // 0aa. `You control enchanted creature/permanent/enchantment/artifact/land/equipment/planeswalker`
    if ts.eat_phrase(&["you", "control", "enchanted"])
        && (ts.eat_phrase(&["artifact", "creature"])
            || ts.eat_any_word(&[
                "creature",
                "permanent",
                "artifact",
                "enchantment",
                "land",
                "equipment",
                "planeswalker",
            ]))
    {
        return Ok(StaticAbility::ControlEnchanted {
            controller: PlayerRef::You,
        });
    }
    // `Enchanted <type>'s activated abilities [with {T} in their costs] can't be activated`
    // and `(Its | Their) activated abilities [with {T} in their costs] can't be activated`
    {
        let ecp = ts.checkpoint();
        let anaph_opt = if ts.eat_word("enchanted") {
            ts.peek_word()
                .and_then(|w| match w.to_ascii_lowercase().as_str() {
                    "creature's" => Some(crate::v2::ir::AnaphoraRef::EnchantedCreature),
                    "permanent's" | "artifact's" | "land's" => {
                        Some(crate::v2::ir::AnaphoraRef::EnchantedPermanent)
                    }
                    _ => None,
                })
                .inspect(|_| {
                    ts.next_word();
                })
        } else if ts.eat_word("its") {
            Some(crate::v2::ir::AnaphoraRef::It)
        } else if ts.eat_word("their") {
            Some(crate::v2::ir::AnaphoraRef::Them)
        } else {
            None
        };
        if let Some(noun) = anaph_opt
            && ts.eat_phrase(&["activated", "abilities"])
        {
            let with_tap = eat_with_tap_in_cost(ts);
            if ts.eat_phrase(&["can't", "be", "activated"]) {
                let rule = if with_tap {
                    RuleRestrictionKind::ActivatedAbilitiesWithTapCantBeActivated
                } else {
                    let except_mana = eat_except_mana_abilities(ts);
                    RuleRestrictionKind::ActivatedAbilitiesCantBeActivated { except_mana }
                };
                return Ok(StaticAbility::RuleRestriction {
                    subject: Some(SubjectRef::Anaphora(noun)),
                    rule,
                    condition,
                });
            }
        }
        ts.restore(ecp);
    }
    // `Mana of any type can be spent to cast <flt>` / `to activate abilities of <flt>`
    {
        let mcp = ts.checkpoint();
        if condition.is_none()
            && ts.eat_phrase(&["mana", "of", "any", "type", "can", "be", "spent", "to"])
        {
            if ts.eat_word("cast")
                && let Ok(filter) = try_parse(ts, parse_object_filter)
            {
                return Ok(StaticAbility::FilterRule {
                    filter,
                    kind: FilterStaticKind::SpendManaAsAnyType,
                });
            }
            if ts.eat_phrase(&["activate", "abilities", "of"])
                && let Ok(filter) = try_parse(ts, parse_object_filter)
            {
                return Ok(StaticAbility::FilterRule {
                    filter,
                    kind: FilterStaticKind::SpendManaAsAnyTypeForAbilities,
                });
            }
        }
        ts.restore(mcp);
    }
    // 0ab. Attachment retention, cost-reduction floor, spend-only, keyword cost formula, and companion static sentences
    if let Some(st) = parse_reduces_only_color_mana_sentence(ts) {
        return Ok(st);
    }
    if let Some(st) = parse_spend_only_mana_to_cast(ts, condition.clone()) {
        return Ok(st);
    }
    if let Some(st) = parse_if_you_do_static_companion(ts) {
        return Ok(st);
    }
    if let Some(st) = parse_keyword_cost_formula(ts) {
        return Ok(st);
    }
    if let Some(st) = parse_retain_attachment_sentence(ts) {
        return Ok(st);
    }
    // `Those spells cost {M} less/more to cast if you paid life this way.`
    {
        let dcp = ts.checkpoint();
        if ts.eat_phrase(&["those", "spells", "cost"])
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
                && ts.eat_phrase(&["if", "you", "paid", "life", "this", "way"])
            {
                return Ok(StaticAbility::CostModifier {
                    subject: ObjectFilter {
                        any_spell: true,
                        ..Default::default()
                    },
                    self_spell: false,
                    delta,
                    less,
                    scale: None,
                    min_mana: None,
                    condition: Some(and_cond(
                        condition,
                        ConditionExpr::EventCheck(crate::v2::ir::EventCheckKind::PriorObjectEvent(
                            crate::v2::ir::PriorActionKind::LifePaidAsEntered,
                        )),
                    )),
                });
            }
        }
        ts.restore(dcp);
    }
    {
        let pcan_cp = ts.checkpoint();
        let p_opt = if ts.eat_phrase(&["your", "opponents", "can't"])
            || ts.eat_phrase(&["each", "opponent", "can't"])
            || ts.eat_phrase(&["opponents", "can't"])
        {
            Some(PlayerRef::EachOpponent)
        } else if ts.eat_phrase(&["an", "opponent", "can't"]) {
            Some(PlayerRef::AnyOpponent)
        } else if ts.eat_phrase(&["other", "players", "can't"])
            || ts.eat_phrase(&["each", "other", "player", "can't"])
        {
            Some(PlayerRef::EachOtherPlayer)
        } else if ts.eat_phrase(&["the", "defending", "player", "can't"])
            || ts.eat_phrase(&["defending", "player", "can't"])
        {
            Some(PlayerRef::DefendingPlayer)
        } else if ts.eat_phrase(&["players", "can't"])
            || ts.eat_phrase(&["each", "player", "can't"])
        {
            Some(PlayerRef::EachPlayer)
        } else if ts.eat_phrase(&["you", "can't"]) {
            Some(PlayerRef::You)
        } else if ts.eat_phrase(&["enchanted", "player", "can't"]) {
            Some(PlayerRef::EnchantedPlayer)
        } else if ts.eat_phrase(&["that", "player", "can't"]) {
            Some(PlayerRef::ThatPlayer)
        } else {
            None
        };
        if let Some(player) = p_opt {
            if matches!(
                player,
                PlayerRef::EachOtherPlayer | PlayerRef::EachOpponent | PlayerRef::AnyOpponent
            ) {
                let gcp = ts.checkpoint();
                if ts.eat_phrase(&["gain", "control", "of"])
                    && let Ok(subj) = try_parse(ts, parse_subject_ref)
                {
                    return Ok(StaticAbility::RuleRestriction {
                        subject: Some(subj),
                        rule: RuleRestrictionKind::CantGainControlOfByOthers,
                        condition,
                    });
                }
                ts.restore(gcp);
            }
            if ts.eat_phrase(&["gain", "or", "lose", "life"]) {
                return Ok(StaticAbility::Compound(vec![
                    StaticAbility::PlayerRestriction {
                        player,
                        restriction: PlayerRestrictionKind::CantGainLife,
                        condition: condition.clone(),
                    },
                    StaticAbility::PlayerRestriction {
                        player,
                        restriction: PlayerRestrictionKind::CantLoseLife,
                        condition,
                    },
                ]));
            }
            const SIMPLE_PLAYER_RESTRICTIONS: &[(&[&str], PlayerRestrictionKind)] = &[
                (&["gain", "life"], PlayerRestrictionKind::CantGainLife),
                (&["lose", "life"], PlayerRestrictionKind::CantLoseLife),
                (&["cycle", "cards"], PlayerRestrictionKind::CantCycle),
                (
                    &["get", "poison", "counters"],
                    PlayerRestrictionKind::CantGetPoisonCounters,
                ),
                (
                    &["search", "libraries"],
                    PlayerRestrictionKind::CantSearchLibraries,
                ),
                (
                    &["draw", "more", "than", "one", "card", "each", "turn"],
                    PlayerRestrictionKind::CantDrawMoreThanOne,
                ),
                (&["draw", "cards"], PlayerRestrictionKind::CantDrawCards),
                (
                    &["become", "the", "monarch"],
                    PlayerRestrictionKind::CantBecomeMonarch,
                ),
                (
                    &[
                        "block", "with", "more", "than", "one", "creature", "each", "combat",
                    ],
                    PlayerRestrictionKind::CantBlockWithMoreThanOne,
                ),
                (
                    &["block", "with", "more", "than", "one", "creature"],
                    PlayerRestrictionKind::CantBlockWithMoreThanOne,
                ),
            ];
            for &(phrase, restriction) in SIMPLE_PLAYER_RESTRICTIONS {
                if ts.eat_phrase(phrase) {
                    let first = StaticAbility::PlayerRestriction {
                        player,
                        restriction,
                        condition: condition.clone(),
                    };
                    let ocp = ts.checkpoint();
                    if ts.eat_word("or") {
                        for &(phrase2, restriction2) in SIMPLE_PLAYER_RESTRICTIONS {
                            if ts.eat_phrase(phrase2) {
                                return Ok(StaticAbility::Compound(vec![
                                    first,
                                    StaticAbility::PlayerRestriction {
                                        player,
                                        restriction: restriction2,
                                        condition,
                                    },
                                ]));
                            }
                        }
                    }
                    ts.restore(ocp);
                    return Ok(first);
                }
            }
            if ts.eat_phrase(&["get", "counters"]) {
                return Ok(StaticAbility::RuleRestriction {
                    subject: Some(SubjectRef::Player(player)),
                    rule: RuleRestrictionKind::CantHaveCountersPutOn,
                    condition,
                });
            }
            // `<player> can't pay life [or sacrifice <flt>] to cast spells or [to] activate abilities [except mana]`
            {
                let pl_cp = ts.checkpoint();
                let mut pay_life = false;
                let mut sac_filter: Option<ObjectFilter> = None;
                if ts.eat_phrase(&["pay", "life"]) {
                    pay_life = true;
                    let scp = ts.checkpoint();
                    if ts.eat_phrase(&["or", "sacrifice"]) {
                        if let Ok(flt) = try_parse(ts, parse_object_filter)
                            && !flt.is_empty()
                        {
                            sac_filter = Some(flt);
                        } else {
                            ts.restore(scp);
                            pay_life = false;
                        }
                    }
                } else if ts.eat_word("sacrifice")
                    && let Ok(flt) = try_parse(ts, parse_object_filter)
                    && !flt.is_empty()
                {
                    sac_filter = Some(flt);
                }
                if (pay_life || sac_filter.is_some())
                    && let Some(except_mana) = eat_to_cast_or_activate(ts)
                {
                    let mut bans = Vec::new();
                    if pay_life {
                        bans.push(StaticAbility::PlayerRestriction {
                            player,
                            restriction: PlayerRestrictionKind::CantPayLifeForCosts { except_mana },
                            condition: condition.clone(),
                        });
                    }
                    if let Some(flt) = sac_filter {
                        bans.push(StaticAbility::PlayerCantSacrificeForCosts {
                            player,
                            filter: Box::new(flt),
                            except_mana,
                            condition,
                        });
                    }
                    return Ok(wrap_compound(bans));
                }
                if !pay_life
                    && let Some(flt) = sac_filter
                    && (ts.is_eof() || ts.eat_period())
                {
                    return Ok(StaticAbility::PlayerCantSacrifice {
                        player,
                        filter: Box::new(flt),
                        condition,
                    });
                }
                ts.restore(pl_cp);
            }
            // `<player> can't spend mana to cast ~`
            {
                let sm_cp = ts.checkpoint();
                if ts.eat_phrase(&["spend", "mana", "to", "cast"])
                    && (ts.eat_tilde() || ts.eat_phrase(&["this", "spell"]))
                {
                    return Ok(StaticAbility::PlayerRestriction {
                        player,
                        restriction: PlayerRestrictionKind::CantSpendManaToCastSelf,
                        condition,
                    });
                }
                ts.restore(sm_cp);
            }
            // `<player> can't venture into the dungeon more than once each turn`
            {
                let vd_cp = ts.checkpoint();
                if ts.eat_phrase(&["venture", "into", "the", "dungeon"])
                    && ts.eat_phrase(&["more", "than", "once", "each", "turn"])
                {
                    return Ok(StaticAbility::PlayerRestriction {
                        player,
                        restriction: PlayerRestrictionKind::CantVentureMoreThanOncePerTurn,
                        condition,
                    });
                }
                ts.restore(vd_cp);
            }
            // `<player> can't choose an untapped <flt> as ~'s target as you cast it`
            {
                let ut_cp = ts.checkpoint();
                if ts.eat_word("choose")
                    && let Ok(flt) = try_parse(ts, parse_object_filter)
                    && flt.tapped == Some(false)
                    && eat_as_self_target_as_cast(ts)
                {
                    return Ok(StaticAbility::PlayerCantChooseUntappedTarget {
                        player,
                        filter: Box::new(flt),
                        condition,
                    });
                }
                ts.restore(ut_cp);
            }
            {
                let cm_cp = ts.checkpoint();
                if ts.eat_phrase(&["cast", "more", "than", "one", "spell", "each", "turn"]) {
                    return Ok(StaticAbility::PlayerRestriction {
                        player,
                        restriction: PlayerRestrictionKind::CantCastMoreThanOnePerTurn,
                        condition,
                    });
                }
                ts.restore(cm_cp);
                if ts.eat_phrase(&["cast", "more", "than"])
                    && let Some(n) = ts.next_number(false).and_then(|v| u16::try_from(v).ok())
                    && let Ok(flt) = try_parse(ts, parse_object_filter)
                    && ts.eat_phrase(&["each", "turn"])
                {
                    let cast_cond = ConditionExpr::PlayerTurnEvent {
                        player: bound_player_for_inner_cond(player),
                        event: crate::v2::ir::TurnEventKind::SpellCast,
                        filter: Some(Box::new(flt.clone())),
                        min_count: n,
                    };
                    return Ok(StaticAbility::CantCastSpellsMatching {
                        player,
                        filter: flt,
                        condition: Some(and_cond(condition, cast_cond)),
                    });
                }
                ts.restore(cm_cp);
            }
            // `<player> can't untap more than <N> <permanent(s) | flt> during their/your untap step(s)`
            {
                let u_cp = ts.checkpoint();
                if ts.eat_phrase(&["untap", "more", "than"])
                    && let Some(n) = ts.next_number(false)
                    && let Ok(max) = u8::try_from(n)
                {
                    let filter_opt = if ts.eat_any_word(&["permanent", "permanents"]) {
                        Some(None)
                    } else if let Ok(flt) = try_parse(ts, parse_object_filter) {
                        Some(Some(flt))
                    } else {
                        None
                    };
                    if let Some(filter) = filter_opt
                        && ts.eat_any_phrase(&[
                            &["during", "their", "untap", "steps"],
                            &["during", "their", "untap", "step"],
                            &["during", "your", "untap", "step"],
                        ])
                    {
                        return Ok(StaticAbility::CantUntapMoreThan {
                            player,
                            max,
                            filter,
                            condition,
                        });
                    }
                }
                ts.restore(u_cp);
            }
            // `<player> can't activate planeswalkers' loyalty abilities` / `loyalty abilities [of planeswalkers]`
            if ts.eat_any_phrase(&[
                &["activate", "planeswalkers'", "loyalty", "abilities"],
                &["activate", "loyalty", "abilities", "of", "planeswalkers"],
                &["activate", "loyalty", "abilities"],
            ]) {
                return Ok(StaticAbility::PlayerRestriction {
                    player,
                    restriction: PlayerRestrictionKind::CantActivateLoyaltyAbilities,
                    condition,
                });
            }
            // `<player> can't activate abilities [that aren't mana abilities [or loyalty abilities]]`
            if ts.eat_phrase(&["activate", "abilities"]) {
                let except_mana = eat_except_mana_abilities(ts);
                let restriction = if except_mana && ts.eat_phrase(&["or", "loyalty", "abilities"]) {
                    PlayerRestrictionKind::CantActivateNonManaOrLoyalty
                } else {
                    PlayerRestrictionKind::CantActivateAbilities { except_mana }
                };
                return Ok(StaticAbility::PlayerRestriction {
                    player,
                    restriction,
                    condition,
                });
            }
            // Bare `<player> can't play lands` (not followed by `from` or `or`)
            {
                let bpl_cp = ts.checkpoint();
                if ts.eat_phrase(&["play", "lands"])
                    && !ts
                        .peek_word()
                        .is_some_and(|w| matches!(w.to_ascii_lowercase().as_str(), "from" | "or"))
                {
                    return Ok(StaticAbility::PlayerRestriction {
                        player,
                        restriction: PlayerRestrictionKind::CantPlayLands,
                        condition,
                    });
                }
                ts.restore(bpl_cp);
            }
            // `<player> can't play lands [from <zone>] [if <cond>]` / `<player> can't play <flt> [from <zone>]`
            {
                let pl_cp = ts.checkpoint();
                if ts.eat_word("play")
                    && !ts.peek_phrase(&["lands", "or", "cast"])
                    && let Ok(mut filter) = try_parse(ts, parse_object_filter)
                {
                    if ts.eat_word("from")
                        && let Ok(z) = try_parse(ts, parse_zone_ref)
                    {
                        filter.zones.push(z);
                    }
                    let extra_cond = if ts.eat_word("if") || ts.eat_phrase(&["as", "long", "as"]) {
                        opt(ts, parse_static_condition)
                    } else {
                        None
                    };
                    return Ok(StaticAbility::CantCastSpellsMatching {
                        player,
                        filter,
                        condition: merge_cond(condition, extra_cond),
                    });
                }
                ts.restore(pl_cp);
            }
            // `<player> can't block with <flt> [with even/odd mana values]`
            {
                let bw_cp = ts.checkpoint();
                if ts.eat_phrase(&["block", "with"])
                    && let Ok(mut flt) = try_parse(ts, parse_object_filter)
                    && !flt.is_empty()
                {
                    if ts.eat_phrase(&["with", "even", "mana", "values"]) {
                        flt.predicates
                            .push(FilterPredicate::ManaValueParity { odd: false });
                    } else if ts.eat_phrase(&["with", "odd", "mana", "values"]) {
                        flt.predicates
                            .push(FilterPredicate::ManaValueParity { odd: true });
                    }
                    if flt.controller.is_none() {
                        flt.controller = match player {
                            PlayerRef::EachOpponent | PlayerRef::AnyOpponent => {
                                Some(crate::ast::ControllerRelation::Opponents)
                            }
                            PlayerRef::You => Some(crate::ast::ControllerRelation::You),
                            _ => None,
                        };
                    }
                    return Ok(StaticAbility::RuleRestriction {
                        subject: Some(SubjectRef::All(Box::new(flt))),
                        rule: RuleRestrictionKind::CantBlock,
                        condition,
                    });
                }
                ts.restore(bw_cp);
            }
            if ts.eat_phrase(&["cast", "spells"]) {
                // `or play lands with a name originally printed in the <Expansion> expansion` (`City in a Bottle`)
                {
                    let exp_cp = ts.checkpoint();
                    if ts.eat_phrase(&["or", "play", "lands"])
                        && let Some(exp) = parse_originally_printed_in_expansion(ts)
                    {
                        return Ok(StaticAbility::RuleRestriction {
                            subject: Some(SubjectRef::Player(player)),
                            rule: RuleRestrictionKind::CantPlayOrCastExpansion(exp),
                            condition,
                        });
                    }
                    ts.restore(exp_cp);
                }
                // `that share a color with the spell most recently cast this turn` (`Mana Maze`)
                {
                    let mm_cp = ts.checkpoint();
                    if ts.eat_phrase(&["that", "share", "a", "color", "with"])
                        && eat_most_recently_cast_spell(ts)
                    {
                        return Ok(StaticAbility::RuleRestriction {
                            subject: Some(SubjectRef::Player(player)),
                            rule: RuleRestrictionKind::CantCastSharingColorWithMostRecentSpell,
                            condition,
                        });
                    }
                    ts.restore(mm_cp);
                }
                let pred = if ts.eat_phrase(&["with", "the", "chosen", "name"]) {
                    Some(FilterPredicate::OfChosenName)
                } else if ts.eat_phrase(&["with", "even", "mana", "values"]) {
                    Some(FilterPredicate::ManaValueParity { odd: false })
                } else if ts.eat_phrase(&["with", "odd", "mana", "values"]) {
                    Some(FilterPredicate::ManaValueParity { odd: true })
                } else if ts.eat_phrase(&["of", "the", "chosen", "color"]) {
                    Some(FilterPredicate::OfChosenColor)
                } else if ts.eat_phrase(&["of", "the", "chosen", "type"]) {
                    Some(FilterPredicate::OfChosenCreatureType)
                } else if ts.eat_any_phrase(&[
                    &["from", "anywhere", "other", "than", "their", "hands"],
                    &["from", "anywhere", "other", "than", "your", "hand"],
                ]) {
                    Some(FilterPredicate::FromOutsideHand)
                } else if ts.eat_phrase(&["with", "the", "same", "name", "as"])
                    && let Ok(ref_subj) = try_parse(ts, parse_subject_ref)
                {
                    Some(FilterPredicate::SharesPropertyWith {
                        property: crate::v2::ir::SharedProperty::Name,
                        reference: Box::new(ref_subj),
                        negated: false,
                    })
                } else {
                    None
                };
                if let Some(p) = pred {
                    return Ok(StaticAbility::CantCastSpellsMatching {
                        player,
                        filter: ObjectFilter {
                            any_spell: true,
                            predicates: vec![p],
                            ..Default::default()
                        },
                        condition,
                    });
                }
                {
                    let mv_cp = ts.checkpoint();
                    if ts.eat_phrase(&["with", "mana", "value"])
                        && let Ok(val) = try_parse(ts, parse_value_expr)
                    {
                        let op = if ts.eat_phrase(&["or", "less"]) {
                            crate::ast::CompareOp::Le
                        } else if ts.eat_phrase(&["or", "greater"]) {
                            crate::ast::CompareOp::Ge
                        } else {
                            crate::ast::CompareOp::Eq
                        };
                        let mut filter = ObjectFilter {
                            any_spell: true,
                            ..Default::default()
                        };
                        filter.stat_bounds.push(crate::v2::ir::StatBound {
                            stat: crate::ast::StatKind::ManaValue,
                            op,
                            value: Box::new(val),
                            total: false,
                            base: false,
                        });
                        return Ok(StaticAbility::CantCastSpellsMatching {
                            player,
                            filter,
                            condition,
                        });
                    }
                    ts.restore(mv_cp);
                }
                if ts.eat_phrase(&["or", "activate", "abilities"]) {
                    let first = StaticAbility::PlayerRestriction {
                        player,
                        restriction: PlayerRestrictionKind::CantCastSpells,
                        condition: condition.clone(),
                    };
                    if ts.eat_word("of")
                        && let Ok(flt) = try_parse(ts, parse_object_filter)
                    {
                        let except_mana = eat_except_mana_abilities(ts);
                        return Ok(StaticAbility::Compound(vec![
                            first,
                            StaticAbility::RuleRestriction {
                                subject: Some(SubjectRef::All(Box::new(flt))),
                                rule: RuleRestrictionKind::ActivatedAbilitiesCantBeActivated {
                                    except_mana,
                                },
                                condition,
                            },
                        ]));
                    }
                    let except_mana = eat_except_mana_abilities(ts);
                    return Ok(StaticAbility::Compound(vec![
                        first,
                        StaticAbility::PlayerRestriction {
                            player,
                            restriction: PlayerRestrictionKind::CantActivateAbilities {
                                except_mana,
                            },
                            condition,
                        },
                    ]));
                }
                if ts.eat_word("from")
                    && let Ok(z1) = try_parse(ts, parse_zone_ref)
                {
                    let mut filter = ObjectFilter {
                        any_spell: true,
                        zones: vec![z1],
                        ..Default::default()
                    };
                    while ts.eat_word("or") {
                        if let Ok(z_more) = try_parse(ts, parse_zone_ref) {
                            filter.zones.push(z_more);
                        } else if ts.eat_phrase(&["activate", "abilities", "of", "cards", "in"])
                            && let Ok(az) = try_parse(ts, parse_zone_ref)
                        {
                            let first = StaticAbility::CantCastSpellsMatching {
                                player,
                                filter,
                                condition: condition.clone(),
                            };
                            let act_flt = ObjectFilter {
                                any_card: true,
                                zones: vec![az],
                                ..Default::default()
                            };
                            let except_mana = eat_except_mana_abilities(ts);
                            return Ok(StaticAbility::Compound(vec![
                                first,
                                StaticAbility::RuleRestriction {
                                    subject: Some(SubjectRef::All(Box::new(act_flt))),
                                    rule: RuleRestrictionKind::ActivatedAbilitiesCantBeActivated {
                                        except_mana,
                                    },
                                    condition,
                                },
                            ]));
                        } else {
                            break;
                        }
                    }
                    return Ok(StaticAbility::CantCastSpellsMatching {
                        player,
                        filter,
                        condition,
                    });
                }
                if let Some(filter) = opt(ts, parse_object_filter) {
                    return Ok(StaticAbility::CantCastSpellsMatching {
                        player,
                        filter,
                        condition,
                    });
                }
                return Ok(StaticAbility::PlayerRestriction {
                    player,
                    restriction: PlayerRestrictionKind::CantCastSpells,
                    condition,
                });
            }
            // `<player> can't cast ~ [if/unless <cond>]`
            {
                let sc_cp = ts.checkpoint();
                if ts.eat_word("cast") && (ts.eat_tilde() || ts.eat_phrase(&["this", "spell"])) {
                    let extra_cond = if ts.eat_word("if") {
                        opt(ts, parse_static_condition)
                    } else if ts.eat_word("unless") {
                        opt(ts, parse_static_condition).map(|c| ConditionExpr::Not(Box::new(c)))
                    } else {
                        None
                    };
                    if let Some(c) = extra_cond {
                        return Ok(StaticAbility::RuleRestriction {
                            subject: Some(SubjectRef::SelfObject),
                            rule: RuleRestrictionKind::CantBeCast,
                            condition: Some(and_cond(condition, c)),
                        });
                    }
                }
                ts.restore(sc_cp);
            }
            // `<player> can't cast <flt> [from <zone> [or <zone2>]]`
            {
                let ccp = ts.checkpoint();
                if ts.eat_word("cast")
                    && let Ok(mut filter) = try_parse(ts, parse_object_filter)
                {
                    if ts.eat_word("from")
                        && let Ok(z1) = try_parse(ts, parse_zone_ref)
                    {
                        filter.zones.push(z1);
                        while ts.eat_word("or") {
                            if let Ok(z2) = try_parse(ts, parse_zone_ref) {
                                filter.zones.push(z2);
                            } else {
                                break;
                            }
                        }
                    }
                    if ts.eat_phrase(&["or", "activate", "abilities"]) {
                        let except_mana = eat_except_mana_abilities(ts);
                        return Ok(StaticAbility::Compound(vec![
                            StaticAbility::CantCastSpellsMatching {
                                player,
                                filter,
                                condition: condition.clone(),
                            },
                            StaticAbility::PlayerRestriction {
                                player,
                                restriction: PlayerRestrictionKind::CantActivateAbilities {
                                    except_mana,
                                },
                                condition,
                            },
                        ]));
                    }
                    return Ok(StaticAbility::CantCastSpellsMatching {
                        player,
                        filter,
                        condition,
                    });
                }
                ts.restore(ccp);
            }
            // `<player> can't play lands or cast spells from your/their hand`
            if ts.eat_phrase(&[
                "play", "lands", "or", "cast", "spells", "from", "your", "hand",
            ]) || ts.eat_phrase(&[
                "play", "lands", "or", "cast", "spells", "from", "their", "hand",
            ]) {
                return Ok(StaticAbility::PlayerRestriction {
                    player,
                    restriction: PlayerRestrictionKind::CantPlayFromHand,
                    condition,
                });
            }
            // `<player> can't win the game / lose the game [and <p2> can't ...]`
            {
                let p_restr = if ts.eat_phrase(&["win", "the", "game"]) {
                    Some(PlayerRestrictionKind::CantWinGame)
                } else if ts.eat_phrase(&["lose", "the", "game"]) {
                    Some(PlayerRestrictionKind::CantLoseGame)
                } else {
                    None
                };
                if let Some(restriction) = p_restr {
                    let first = StaticAbility::PlayerRestriction {
                        player,
                        restriction,
                        condition: condition.clone(),
                    };
                    let acp = ts.checkpoint();
                    if ts.eat_word("and")
                        && let Ok(second) =
                            try_parse(ts, |s| parse_static_core(s, condition.clone()))
                    {
                        return Ok(StaticAbility::Compound(vec![first, second]));
                    }
                    ts.restore(acp);
                    return Ok(first);
                }
            }
            ts.restore(pcan_cp);
        }
    }

    // 0ac. `Prevent all [combat|noncombat] damage [that would be dealt [to <subj>] [by <subj>] | [that] <subj> would deal [to <subj>]]`
    {
        let p_cp = ts.checkpoint();
        if ts.eat_phrase(&["prevent", "all"]) {
            let combat_only = ts.eat_word("combat");
            let noncombat_only = !combat_only && ts.eat_word("noncombat");
            if ts.eat_word("damage") {
                let mut source = None;
                let mut target = None;
                if ts.eat_phrase(&["that", "would", "be", "dealt"]) {
                    loop {
                        if ts.eat_phrase(&["to", "and", "dealt", "by"]) {
                            let subj = parse_subject_ref(ts)?;
                            target = Some(subj.clone());
                            source = Some(subj);
                            continue;
                        }
                        if ts.eat_word("to") {
                            target = Some(parse_prevent_damage_target(ts)?);
                            continue;
                        }
                        if ts.eat_word("by") {
                            source = Some(parse_subject_ref(ts)?);
                            continue;
                        }
                        break;
                    }
                } else {
                    let acp = ts.checkpoint();
                    let _ = ts.eat_word("that");
                    if let Ok(src) = try_parse(ts, parse_subject_ref)
                        && ts.eat_phrase(&["would", "deal"])
                    {
                        source = Some(src);
                        if ts.eat_word("to") {
                            target = opt(ts, parse_prevent_damage_target);
                        }
                    } else {
                        ts.restore(acp);
                    }
                }
                return Ok(StaticAbility::PreventDamageStatic {
                    combat_only,
                    noncombat_only,
                    source,
                    target,
                });
            }
        }
        ts.restore(p_cp);
    }

    // 0ad. `This ability costs {M} less/more to activate [for each <expr>]`
    if ts.eat_phrase(&["this", "ability", "costs"]) {
        let delta = ts
            .eat_mana_cost()
            .ok_or_else(|| ts.err("expected mana delta in activation cost modifier"))?;
        let less = if ts.eat_phrase(&["less", "to", "activate"]) {
            true
        } else if ts.eat_phrase(&["more", "to", "activate"]) {
            false
        } else {
            return Err(ts.err("expected `less/more to activate`"));
        };
        let scale = opt(ts, parse_static_scale_expr);
        return Ok(StaticAbility::ActivationCostModifier {
            scope: ActivationCostScope::ThisAbility,
            activator: None,
            delta,
            less,
            scale,
            min_mana: parse_min_mana_floor_sentence(ts),
            condition,
        });
    }

    // 0a. `~ can be your commander` / `~ enters prepared` / `~'s power and toughness are each equal to <val>`
    {
        let cp = ts.checkpoint();
        let self_or_its = if ts.eat_tilde() {
            let _ = ts.eat_word("'s");
            true
        } else {
            ts.eat_word("its")
        };
        if self_or_its {
            if ts.eat_phrase(&["can", "be", "your", "commander"]) {
                return Ok(StaticAbility::GlobalFlag(StaticFlagKind::CanBeCommander));
            }
            if ts.eat_phrase(&["is", "all", "colors"]) {
                let _ = ts.eat_period();
                let _ = ts.eat_phrase(&[
                    "this", "ability", "doesn't", "affect", "its", "color", "identity",
                ]);
                return Ok(StaticAbility::GlobalFlag(StaticFlagKind::AllColors));
            }
            if ts.eat_phrase(&["is", "the", "color", "of", "your", "eyes"]) {
                return Ok(StaticAbility::ColorOfPlayerEyes {
                    subject: Box::new(SubjectRef::SelfObject),
                    player: PlayerRef::You,
                });
            }
            if ts.eat_phrase(&["enters", "prepared"]) {
                return Ok(StaticAbility::GlobalFlag(StaticFlagKind::EntersPrepared));
            }
            if ts.eat_phrase(&["power", "and", "toughness", "are", "each", "equal", "to"]) {
                let val = if ts.eat_phrase(&["the", "life", "paid", "as", "it", "entered"]) {
                    ValueExpr::PriorActionCount(crate::v2::ir::PriorActionKind::LifePaidAsEntered)
                } else {
                    parse_static_value_expr(ts)?
                };
                let toughness = if ts.eat_phrase(&["and", "its", "toughness", "is", "equal", "to"])
                {
                    if ts.eat_phrase(&["that", "number", "plus"])
                        && let Some(n) = ts.next_number(false)
                    {
                        ValueExpr::Add(Box::new(val.clone()), Box::new(ValueExpr::Const(n)))
                    } else {
                        parse_static_value_expr(ts)?
                    }
                } else {
                    val.clone()
                };
                return Ok(StaticAbility::DynamicBasePT {
                    subject: None,
                    power: Some(val),
                    toughness: Some(toughness),
                });
            }
            if ts.eat_phrase(&["power", "and", "toughness", "are", "each"])
                && let Some(n) = ts.next_number(false)
            {
                return Ok(StaticAbility::SetBasePT {
                    subject: SubjectRef::SelfObject,
                    power: n,
                    toughness: n,
                });
            }
            if ts.eat_phrase(&["base", "power", "is", "equal", "to"]) {
                let val = parse_static_value_expr(ts)?;
                return Ok(StaticAbility::DynamicBasePT {
                    subject: None,
                    power: Some(val),
                    toughness: None,
                });
            }
            if ts.eat_phrase(&["power", "is", "equal", "to"]) {
                let mut val = parse_static_value_expr(ts)?;
                let mut toughness =
                    if ts.eat_phrase(&["and", "its", "toughness", "is", "equal", "to"]) {
                        if ts.eat_phrase(&["that", "number", "plus"])
                            && let Some(n) = ts.next_number(false)
                        {
                            Some(ValueExpr::Add(
                                Box::new(val.clone()),
                                Box::new(ValueExpr::Const(n)),
                            ))
                        } else {
                            Some(parse_static_value_expr(ts)?)
                        }
                    } else {
                        None
                    };
                // `. Round to the nearest ½.` (`Avatar of Me`)
                let rcp = ts.checkpoint();
                if ts.eat_period()
                    && ts.eat_phrase(&["round", "to", "the", "nearest"])
                    && ts.next_half_number() == Some(1)
                {
                    if let ValueExpr::PlayerHeightInFeet {
                        round_to_nearest_half,
                        ..
                    } = &mut val
                    {
                        *round_to_nearest_half = true;
                    }
                    if let Some(ValueExpr::PlayerAmericanShoeSize {
                        round_to_nearest_half,
                        ..
                    }) = &mut toughness
                    {
                        *round_to_nearest_half = true;
                    }
                } else {
                    ts.restore(rcp);
                }
                return Ok(StaticAbility::DynamicBasePT {
                    subject: None,
                    power: Some(val),
                    toughness,
                });
            }
            if ts.eat_phrase(&["toughness", "is", "equal", "to"]) {
                let val = parse_static_value_expr(ts)?;
                return Ok(StaticAbility::DynamicBasePT {
                    subject: None,
                    power: None,
                    toughness: Some(val),
                });
            }
        }
        ts.restore(cp);
    }

    // 0b. `Skip your <step>` / `<player> skip(s) their <step> steps`
    if ts.eat_phrase(&["skip", "your"]) {
        let step = if ts.eat_phrase(&["draw", "step"]) {
            TurnStepAst::DrawStep
        } else if ts.eat_phrase(&["upkeep", "step"]) || ts.eat_word("upkeep") {
            TurnStepAst::Upkeep
        } else if ts.eat_phrase(&["untap", "step"]) {
            TurnStepAst::UntapStep
        } else if ts.eat_phrase(&["end", "step"]) {
            TurnStepAst::EndStep
        } else {
            return Err(ts.err("expected step name after `Skip your`"));
        };
        return Ok(StaticAbility::SkipStep {
            player: PlayerRef::You,
            step,
        });
    }
    {
        let skcp = ts.checkpoint();
        if let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && ts.eat_any_phrase(&[&["skip", "their"], &["skips", "their"]])
        {
            const STEP_PHRASES: &[(&[&str], TurnStepAst)] = &[
                (&["untap", "steps"], TurnStepAst::UntapStep),
                (&["untap", "step"], TurnStepAst::UntapStep),
                (&["upkeep", "steps"], TurnStepAst::Upkeep),
                (&["upkeep", "step"], TurnStepAst::Upkeep),
                (&["draw", "steps"], TurnStepAst::DrawStep),
                (&["draw", "step"], TurnStepAst::DrawStep),
                (&["end", "steps"], TurnStepAst::EndStep),
                (&["end", "step"], TurnStepAst::EndStep),
            ];
            if let Some((_, step)) = STEP_PHRASES.iter().find(|(p, _)| ts.eat_phrase(p)) {
                return Ok(StaticAbility::SkipStep {
                    player,
                    step: *step,
                });
            }
        }
        ts.restore(skcp);
    }

    // 0b. Trigger-doubling static (delegated to `global_rules.rs`)
    if let Ok(tm) = try_parse(ts, global_rules::parse_trigger_doubler) {
        return Ok(tm);
    }

    // 0c. Player-headed static abilities (`player_rules.rs`)
    if let Ok(st) = try_parse(ts, |s| parse_player_static_ability(s, condition.clone())) {
        return Ok(st);
    }

    // 0d. `Damage [that would be dealt by <subj>] can't be prevented`
    {
        let dcp = ts.checkpoint();
        if ts.eat_word("damage") {
            let subj = if ts.eat_phrase(&["that", "would", "be", "dealt", "by"]) {
                try_parse(ts, parse_subject_ref).ok()
            } else {
                None
            };
            if ts.eat_phrase(&["can't", "be", "prevented"]) {
                return Ok(StaticAbility::RuleRestriction {
                    subject: subj,
                    rule: RuleRestrictionKind::DamageCantBePrevented,
                    condition,
                });
            }
        }
        ts.restore(dcp);
    }
    {
        let lcp = ts.checkpoint();
        if ts.eat_word("the")
            && ts
                .next_quoted()
                .is_some_and(|q| q.eq_ignore_ascii_case("legend rule"))
            && ts.eat_phrase(&["doesn't", "apply"])
        {
            let filter = if ts.eat_word("to") {
                if ts.eat_word("them") || ts.eat_word("it") {
                    None
                } else {
                    opt(ts, parse_object_filter)
                }
            } else {
                None
            };
            return Ok(StaticAbility::LegendRuleDoesntApply(filter));
        }
        ts.restore(lcp);
    }
    {
        let acp = ts.checkpoint();
        if ts.eat_phrase(&["activated", "abilities"]) {
            let mut with_tap = eat_with_tap_in_cost(ts);
            let subject = if ts.eat_word("of") {
                if let Ok(flt) = try_parse(ts, parse_object_filter) {
                    Some(SubjectRef::All(Box::new(flt)))
                } else {
                    ts.restore(acp);
                    None
                }
            } else {
                None
            };
            if !with_tap {
                with_tap = eat_with_tap_in_cost(ts);
            }
            if (subject.is_some() || with_tap) && ts.eat_phrase(&["can't", "be", "activated"]) {
                let rule = if with_tap {
                    RuleRestrictionKind::ActivatedAbilitiesWithTapCantBeActivated
                } else {
                    let except_mana = eat_except_mana_abilities(ts);
                    RuleRestrictionKind::ActivatedAbilitiesCantBeActivated { except_mana }
                };
                return Ok(StaticAbility::RuleRestriction {
                    subject,
                    rule,
                    condition,
                });
            }
        }
        ts.restore(acp);
    }

    // 1. `The next/first <flt> you/they cast this/each turn ...`
    if let Ok(nsm) = try_parse(ts, |s| parse_next_spell_modifier(s, condition.clone())) {
        return Ok(nsm);
    }

    // 1z. `Spells and abilities can't be countered`
    if ts.eat_phrase(&["spells", "and", "abilities", "can't", "be", "countered"]) {
        return Ok(StaticAbility::RuleRestriction {
            subject: Some(SubjectRef::All(Box::new(ObjectFilter {
                any_spell: true,
                is_ability: true,
                ..Default::default()
            }))),
            rule: RuleRestrictionKind::CantBeCountered,
            condition,
        });
    }

    // 2. Static spell cost modifier:
    //    `[The first ]<filter> [<caster> cast(s)] [each turn] cost(s) {M} more/less to cast [for each <expr>] [and can't be countered]`
    if let Ok(cm) = try_parse(ts, |s| parse_cost_modifier(s, condition.clone())) {
        if ts.eat_phrase(&["and", "can't", "be", "countered"]) {
            let cant_be_countered_subject = match &cm {
                StaticAbility::CostModifier {
                    subject,
                    self_spell: false,
                    ..
                } => Some(SubjectRef::All(Box::new(subject.clone()))),
                _ => None,
            };
            return Ok(StaticAbility::Compound(vec![
                cm,
                StaticAbility::RuleRestriction {
                    subject: cant_be_countered_subject,
                    rule: RuleRestrictionKind::CantBeCountered,
                    condition,
                },
            ]));
        }
        return Ok(cm);
    }

    // 2b. `it's a[n] [P/T] [color] [subtypes] <types> [with base power and toughness P/T | with power and toughness each equal to its mana value] [in addition to its other types] [and can't be blocked] [and [it] has <kws>]`
    {
        let itcp = ts.checkpoint();
        if ts.eat_phrase(&["it's", "a"]) || ts.eat_phrase(&["it's", "an"]) {
            let mut base_pt = ts.next_base_pt();
            let mut colors = crate::ast::ColorMask::EMPTY;
            let mut card_types = crate::ast::CardTypeMask::EMPTY;
            let mut subtypes = Vec::new();
            while let Some(w) = ts.peek_word() {
                let low = w.to_ascii_lowercase();
                if let Some(c) = crate::vocab::lookup_color(&low) {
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
            if !card_types.is_empty() || !subtypes.is_empty() {
                let mut parts = Vec::new();
                let subj = SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It);
                if base_pt.is_none()
                    && ts.eat_phrase(&["with", "base", "power", "and", "toughness"])
                {
                    base_pt = ts.next_base_pt();
                }
                {
                    let wcp = ts.checkpoint();
                    if ts.eat_word("with")
                        && let Ok((keywords, _)) = try_parse(ts, parse_keyword_list)
                    {
                        parts.push(StaticAbility::GrantKeywords {
                            subject: subj.clone(),
                            keywords,
                            condition: condition.clone(),
                        });
                    } else {
                        ts.restore(wcp);
                    }
                }
                {
                    let mv_cp = ts.checkpoint();
                    if ts.eat_phrase(&["with", "power", "and", "toughness", "each", "equal", "to"])
                        && let Ok(mv) = try_parse(ts, parse_value_expr)
                    {
                        parts.push(StaticAbility::DynamicBasePT {
                            subject: None,
                            power: Some(mv.clone()),
                            toughness: Some(mv),
                        });
                    } else {
                        ts.restore(mv_cp);
                    }
                }
                let keep_existing = ts.eat_in_addition_to_other_types();
                if !colors.is_empty() {
                    parts.push(StaticAbility::SubjectRule {
                        subject: subj.clone(),
                        rule: SubjectStaticRule::SetColors {
                            colors,
                            keep_existing,
                        },
                        condition: condition.clone(),
                    });
                }
                if let Some((power, toughness)) = base_pt {
                    parts.push(StaticAbility::SetBasePT {
                        subject: subj.clone(),
                        power,
                        toughness,
                    });
                }
                if !card_types.is_empty() {
                    parts.push(StaticAbility::SetCardTypes {
                        subject: subj.clone(),
                        card_types,
                        keep_existing,
                    });
                }
                if !subtypes.is_empty() {
                    parts.push(StaticAbility::SetSubtypes {
                        subject: subj.clone(),
                        subtypes,
                        keep_existing,
                    });
                }
                loop {
                    let t2 = ts.checkpoint();
                    let _ = ts.eat_comma();
                    if ts.eat_phrase(&["and", "can't"])
                        && let Ok(rule) = try_parse(ts, subject_rules_ext::parse_cant_rule)
                    {
                        parts.push(StaticAbility::RuleRestriction {
                            subject: Some(subj.clone()),
                            rule,
                            condition: condition.clone(),
                        });
                        continue;
                    }
                    ts.restore(t2);
                    let _ = ts.eat_comma();
                    if ts.eat_any_phrase(&[&["and", "it", "has"], &["and", "has"]])
                        && let Ok((keywords, _)) = try_parse(ts, parse_keyword_list)
                    {
                        parts.push(StaticAbility::GrantKeywords {
                            subject: subj.clone(),
                            keywords,
                            condition: condition.clone(),
                        });
                        continue;
                    }
                    ts.restore(t2);
                    break;
                }
                return Ok(wrap_compound(parts));
            }
        }
        ts.restore(itcp);
    }

    // 3. Subject-headed static abilities (`<subj> gets/get +X/+Y ...`, `<subj> can't ...`, etc.)
    subject_rules::parse_subject_static_ability(ts, condition)
}

fn parse_originally_printed_in_expansion(ts: &mut TokenStream<'_>) -> Option<String> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["with", "a", "name", "originally", "printed", "in", "the"])
        && let Some(exp) = cond_ext::parse_card_name_words(ts)
        && ts.eat_word("expansion")
    {
        return Some(exp);
    }
    ts.restore(cp);
    None
}

fn eat_most_recently_cast_spell(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_word("the")
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && flt.any_spell
        && ts.eat_phrase(&["most", "recently", "cast", "this", "turn"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_prevent_damage_target_one(ts: &mut TokenStream<'_>) -> PResult<SubjectRef> {
    let mut subj = parse_subject_ref(ts)?;
    let bcp = ts.checkpoint();
    if ts.eat_phrase(&["banded", "with"]) && ts.eat_tilde() {
        match &mut subj {
            SubjectRef::Group(flt) | SubjectRef::All(flt) | SubjectRef::Each(flt) => {
                flt.predicates.push(FilterPredicate::BandedWithSelf);
            }
            _ => ts.restore(bcp),
        }
    } else {
        ts.restore(bcp);
    }
    Ok(subj)
}

fn parse_prevent_damage_target(ts: &mut TokenStream<'_>) -> PResult<SubjectRef> {
    let first = parse_prevent_damage_target_one(ts)?;
    let mut parts = vec![first];
    loop {
        let ccp = ts.checkpoint();
        let _ = ts.eat_comma();
        if ts.eat_any_word(&["and", "or"]) {
            let _ = ts.eat_word("to");
            if let Ok(more) = try_parse(ts, parse_prevent_damage_target_one) {
                parts.push(more);
                continue;
            }
        }
        ts.restore(ccp);
        break;
    }
    Ok(if parts.len() == 1 {
        parts.remove(0)
    } else {
        SubjectRef::Compound(parts)
    })
}

fn find_self_cast_from_zone(parts: &[StaticAbility]) -> Option<crate::v2::ir::ZoneRef> {
    for part in parts {
        let inner = match part {
            StaticAbility::Conditional { inner, .. } => inner.as_ref(),
            other => other,
        };
        match inner {
            StaticAbility::ZoneCastPermission {
                subject: Some(SubjectRef::SelfObject),
                zone: Some(zr),
                ..
            } if matches!(
                zr.zone,
                crate::v2::ir::ZoneKind::Graveyard | crate::v2::ir::ZoneKind::Exile
            ) =>
            {
                return Some(*zr);
            }
            StaticAbility::ZoneCastPermissionExt {
                filter: None,
                zones,
                ..
            } if zones.len() == 1
                && matches!(
                    zones[0].0.zone,
                    crate::v2::ir::ZoneKind::Graveyard | crate::v2::ir::ZoneKind::Exile
                ) =>
            {
                return Some(zones[0].0);
            }
            _ => {}
        }
    }
    None
}

fn try_parse_bounty_variant_rule(
    ts: &mut TokenStream<'_>,
) -> Option<crate::v2::ir::BountyRuleKind> {
    use crate::v2::ir::BountyRuleKind;
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["before", "the", "game"])
        && ts.eat_comma()
        && ts.eat_phrase(&["shuffle", "at", "least"])
        && let Some(n) = ts.next_number(false)
        && let Ok(min_unique) = u8::try_from(n)
        && ts.eat_phrase(&[
            "unique",
            "bounty",
            "cards",
            "into",
            "a",
            "face-down",
            "pile",
        ])
    {
        return Some(BountyRuleKind::PregameDeckSetup { min_unique });
    }
    ts.restore(cp);
    if ts.eat_phrase(&["as", "the", "starting", "player's"])
        && let Some(turn_num) = ts
            .next_word()
            .and_then(|w| match w.to_ascii_lowercase().as_str() {
                "first" => Some(1u8),
                "second" => Some(2u8),
                "third" => Some(3u8),
                "fourth" => Some(4u8),
                _ => None,
            })
        && ts.eat_phrase(&["turn", "begins"])
        && ts.eat_comma()
        && ts.eat_phrase(&["reveal", "the", "top", "bounty", "card"])
    {
        return Some(BountyRuleKind::RevealOnStartingPlayersNthTurn(turn_num));
    }
    ts.restore(cp);
    if ts.eat_phrase(&["claim", "the", "revealed", "bounty"])
        && parse_during_your_turn_collect_reward(ts)
    {
        return Some(BountyRuleKind::ClaimDuringYourTurn);
    }
    ts.restore(cp);
    if ts.eat_phrase(&["as", "each", "turn", "begins"])
        && ts.eat_comma()
        && parse_bounty_offer_and_restock_body(ts)
    {
        return Some(BountyRuleKind::OfferNextOrRestockEachTurn);
    }
    ts.restore(cp);
    if ts.eat_word("if") && parse_bounty_unclaimed_escalation_body(ts) {
        return Some(BountyRuleKind::EscalateIfUnclaimedLastTurn);
    }
    ts.restore(cp);
    None
}

fn parse_during_your_turn_collect_reward(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["during", "your", "turn", "and"])
        && ts.eat_phrase(&["collect", "your", "reward"])
    {
        if matches!(
            ts.peek().map(|t| &t.kind),
            Some(crate::v2::lexer::TokenKind::Bang)
        ) {
            ts.next_tok();
        }
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_bounty_offer_and_restock_body(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if parse_bounty_offer_clause(ts) && ts.eat_period() && parse_bounty_restock_clause(ts) {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_bounty_offer_clause(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    let cond = ts.eat_phrase(&["if", "no", "bounty", "is", "being", "offered"]);
    if !cond || !ts.eat_comma() {
        ts.restore(cp);
        return false;
    }
    if ts.eat_phrase(&["reveal", "the", "next", "one"]) {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_bounty_restock_clause(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    let cond = ts.eat_phrase(&["if", "the", "pile", "is", "empty"]);
    if !cond || !ts.eat_comma() {
        ts.restore(cp);
        return false;
    }
    if ts.eat_phrase(&["shuffle", "all", "claimed", "bounties", "and", "restock"]) {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_bounty_unclaimed_escalation_body(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    let cond = ts.eat_phrase(&["the", "bounty", "went", "unclaimed", "last", "turn"]);
    if !cond || !ts.eat_comma() {
        ts.restore(cp);
        return false;
    }
    if ts.eat_phrase(&["increase", "its", "reward", "to", "the", "next", "level"]) {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_dont_lose_for_empty_library_tail(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["and", "don't", "lose", "the", "game"])
        && parse_drawing_from_empty_library(ts)
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_drawing_from_empty_library(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["for", "drawing", "from", "an", "empty", "library"]) {
        return true;
    }
    ts.restore(cp);
    false
}
