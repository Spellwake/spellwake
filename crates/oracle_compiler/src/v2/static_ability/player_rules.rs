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

fn land_filter_from_spell_filter(spell_flt: &ObjectFilter) -> Option<ObjectFilter> {
    let mut land_flt = ObjectFilter::default();
    if spell_flt
        .flags
        .contains(crate::v2::ir::FilterFlags::EXILED_WITH_SELF)
    {
        land_flt.flags = land_flt
            .flags
            .union(crate::v2::ir::FilterFlags::EXILED_WITH_SELF);
    }
    if spell_flt
        .flags
        .contains(crate::v2::ir::FilterFlags::WITH_ANY_COUNTER)
    {
        land_flt.flags = land_flt
            .flags
            .union(crate::v2::ir::FilterFlags::WITH_ANY_COUNTER);
    }
    land_flt.owner = spell_flt.owner;
    for pred in &spell_flt.predicates {
        if matches!(
            pred,
            crate::v2::ir::FilterPredicate::HasCounterKind(_)
                | crate::v2::ir::FilterPredicate::AmongPriorCards
                | crate::v2::ir::FilterPredicate::ExiledWithCardsNamed(_)
                | crate::v2::ir::FilterPredicate::AffectedByPriorAction(
                    crate::v2::ir::PriorActionKind::ExiledThisWay
                )
        ) {
            land_flt.predicates.push(pred.clone());
        }
    }
    if land_flt.is_empty() {
        None
    } else {
        Some(land_flt)
    }
}

fn play_from_zones(
    player: PlayerRef,
    filter: Option<ObjectFilter>,
    zones: Vec<(crate::v2::ir::ZoneRef, bool)>,
    lands: bool,
    spells: bool,
    condition: Option<ConditionExpr>,
) -> StaticAbility {
    if let [(zone, top_only)] = zones.as_slice() {
        return play_from_zone(player, filter, *zone, *top_only, lands, spells, condition);
    }
    StaticAbility::ZoneCastPermissionExt {
        player,
        filter,
        zones,
        mode: CastPermissionMode::PlayFromZone {
            top_only: false,
            lands,
            spells,
        },
        spend_as_any_color: false,
        mana_source_filter: None,
        on_cast_rider: None,
        condition,
    }
}

fn emit_zone_cast_permission(
    player: PlayerRef,
    filter: Option<ObjectFilter>,
    zones: Vec<(crate::v2::ir::ZoneRef, bool)>,
    mode: CastPermissionMode,
    spend_as_any_color: bool,
    mana_source_filter: Option<ObjectFilter>,
    condition: Option<ConditionExpr>,
) -> StaticAbility {
    if let [(zone, top_only)] = zones.as_slice()
        && (!*top_only || matches!(mode, CastPermissionMode::PlayFromZone { .. }))
        && !spend_as_any_color
        && mana_source_filter.is_none()
    {
        return zone_cast_perm(player, filter, Some(*zone), mode, condition);
    }
    StaticAbility::ZoneCastPermissionExt {
        player,
        filter,
        zones,
        mode,
        spend_as_any_color,
        mana_source_filter,
        on_cast_rider: None,
        condition,
    }
}

fn play_lands_and_cast_from_zone(
    player: PlayerRef,
    spell_flt: Option<ObjectFilter>,
    zone: crate::v2::ir::ZoneRef,
    top_only: bool,
    condition: Option<ConditionExpr>,
) -> StaticAbility {
    if let Some(ref sf) = spell_flt
        && sf.any_spell
    {
        let land_flt = land_filter_from_spell_filter(sf);
        return StaticAbility::Compound(vec![
            play_from_zone(
                player,
                land_flt,
                zone,
                top_only,
                true,
                false,
                condition.clone(),
            ),
            play_from_zone(player, spell_flt, zone, top_only, false, true, condition),
        ]);
    }
    play_from_zone(player, spell_flt, zone, top_only, true, true, condition)
}

fn play_lands_and_cast_from_zones(
    player: PlayerRef,
    spell_flt: Option<ObjectFilter>,
    zones: Vec<(crate::v2::ir::ZoneRef, bool)>,
    condition: Option<ConditionExpr>,
) -> StaticAbility {
    if let [(zone, top_only)] = zones.as_slice() {
        return play_lands_and_cast_from_zone(player, spell_flt, *zone, *top_only, condition);
    }
    if let Some(ref sf) = spell_flt
        && sf.any_spell
    {
        let land_flt = land_filter_from_spell_filter(sf);
        return StaticAbility::Compound(vec![
            play_from_zones(
                player,
                land_flt,
                zones.clone(),
                true,
                false,
                condition.clone(),
            ),
            play_from_zones(player, spell_flt, zones, false, true, condition),
        ]);
    }
    play_from_zones(player, spell_flt, zones, true, true, condition)
}

/// Match `may spend mana as though it were mana of any {color|type}` or
/// `can spend mana of any {color|type}`. Returns `Some(true)` for `any type`
/// and `Some(false)` for `any color`.
fn eat_spend_mana_as_any(ts: &mut TokenStream<'_>) -> Option<bool> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["may", "spend", "mana", "as", "though"]) {
        if ts.eat_phrase(&["it", "were", "mana", "of", "any"]) {
            if ts.eat_word("type") {
                return Some(true);
            }
            if ts.eat_word("color") {
                return Some(false);
            }
        }
        ts.restore(cp);
        return None;
    }
    if ts.eat_phrase(&["can", "spend", "mana", "of", "any"]) {
        if ts.eat_word("type") {
            return Some(true);
        }
        if ts.eat_word("color") {
            return Some(false);
        }
    }
    ts.restore(cp);
    None
}

fn wrap_spend_rule(
    filter: ObjectFilter,
    any_type: bool,
    condition: Option<ConditionExpr>,
) -> StaticAbility {
    let rule = StaticAbility::FilterRule {
        filter,
        kind: if any_type {
            FilterStaticKind::SpendManaAsAnyType
        } else {
            FilterStaticKind::SpendManaAsAnyColor
        },
    };
    match condition {
        Some(c) => StaticAbility::Conditional {
            condition: c,
            inner: Box::new(rule),
        },
        None => rule,
    }
}

fn append_static(base: StaticAbility, extra: StaticAbility) -> StaticAbility {
    match base {
        StaticAbility::Compound(mut items) => {
            items.push(extra);
            StaticAbility::Compound(items)
        }
        other => StaticAbility::Compound(vec![other, extra]),
    }
}

pub(super) fn zone_slice_is_top_of_library(
    ts: &TokenStream<'_>,
    zone: crate::v2::ir::ZoneRef,
    start: usize,
    end: usize,
) -> bool {
    if zone.zone != crate::v2::ir::ZoneKind::Library {
        return false;
    }
    use crate::v2::lexer::TokenKind;
    let tokens = &ts.tokens[start..end];
    for (i, w) in tokens.windows(4).enumerate() {
        if matches!(
            w[0].kind,
            TokenKind::Word(s) if s.eq_ignore_ascii_case("from") || s.eq_ignore_ascii_case("or")
        ) && matches!(w[1].kind, TokenKind::Word(s) if s.eq_ignore_ascii_case("the"))
            && matches!(w[2].kind, TokenKind::Word(s) if s.eq_ignore_ascii_case("top"))
            && matches!(w[3].kind, TokenKind::Word(s) if s.eq_ignore_ascii_case("of"))
        {
            let mut sub = ts.sub_stream(&ts.tokens[start + i + 4..end], ts.stage);
            if let Ok(parsed) = try_parse(&mut sub, parse_zone_ref)
                && parsed == zone
            {
                return true;
            }
        }
    }
    false
}

pub(super) fn drain_zones_with_top(
    ts: &TokenStream<'_>,
    filter: &mut ObjectFilter,
    start: usize,
    end: usize,
) -> Vec<(crate::v2::ir::ZoneRef, bool)> {
    filter
        .zones
        .drain(..)
        .map(|z| (z, zone_slice_is_top_of_library(ts, z, start, end)))
        .collect()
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

/// Parse one or more `or`-joined zone references with optional `the top of` prefixes.
pub(super) fn parse_zone_list_with_top(
    ts: &mut TokenStream<'_>,
) -> PResult<Vec<(crate::v2::ir::ZoneRef, bool)>> {
    let cp = ts.checkpoint();
    let first_top = ts.eat_phrase(&["the", "top", "of"]);
    let Ok(first_zone) = try_parse(ts, parse_zone_ref) else {
        ts.restore(cp);
        return Err(ts.err("expected zone reference"));
    };
    let mut zones = vec![(first_zone, first_top)];
    loop {
        let zcp = ts.checkpoint();
        if ts.eat_word("or") {
            let _ = ts.eat_word("from");
            let top = ts.eat_phrase(&["the", "top", "of"]);
            if let Ok(z2) = try_parse(ts, parse_zone_ref) {
                zones.push((z2, top));
                continue;
            }
        }
        ts.restore(zcp);
        break;
    }
    Ok(zones)
}

pub(super) fn wrap_optional_cond(
    inner: StaticAbility,
    condition: Option<ConditionExpr>,
) -> StaticAbility {
    match condition {
        Some(c) => StaticAbility::Conditional {
            condition: c,
            inner: Box::new(inner),
        },
        None => inner,
    }
}

fn parse_that_copy_cost_modifier(ts: &mut TokenStream<'_>) -> Option<crate::v2::ir::Effect> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["that", "copy", "costs"])
        && let Some(delta) = ts.eat_mana_cost()
    {
        let less = if ts.eat_phrase(&["less", "to", "cast"]) {
            Some(true)
        } else if ts.eat_phrase(&["more", "to", "cast"]) {
            Some(false)
        } else {
            None
        };
        if let Some(less) = less {
            return Some(crate::v2::ir::Effect::ApplyContinuous {
                effect: Box::new(StaticAbility::CostModifier {
                    subject: ObjectFilter {
                        any_spell: true,
                        predicates: vec![crate::v2::ir::FilterPredicate::IsTheCopy],
                        ..Default::default()
                    },
                    delta,
                    less,
                    scale: None,
                    min_mana: None,
                    condition: None,
                    self_spell: false,
                }),
                duration: crate::v2::ir::Duration::UntilEndOfTurn,
            });
        }
    }
    ts.restore(cp);
    None
}

fn parse_may_reveal_first_card_drawn(
    ts: &mut TokenStream<'_>,
    condition: Option<ConditionExpr>,
) -> Option<StaticAbility> {
    let cp = ts.checkpoint();
    if !ts.eat_phrase(&["may", "reveal", "the", "first", "card", "you", "draw"]) {
        ts.restore(cp);
        return None;
    }
    let your_turn_only = if ts.eat_phrase(&["on", "each", "of", "your", "turns"]) {
        true
    } else if ts.eat_phrase(&["each", "turn"]) {
        false
    } else {
        ts.restore(cp);
        return None;
    };
    let _ = ts.eat_phrase(&["as", "you", "draw", "it"]);
    if !ts.eat_period() {
        ts.restore(cp);
        return None;
    }
    let mut branches: Vec<crate::v2::ir::Effect> = Vec::new();
    while !ts.is_eof() {
        if !ts.eat_phrase(&["whenever", "you", "reveal"]) {
            branches.clear();
            break;
        }
        let Ok(flt) = try_parse(ts, parse_object_filter) else {
            branches.clear();
            break;
        };
        let _ = ts.eat_phrase(&["this", "way"]);
        if !ts.eat_comma() {
            branches.clear();
            break;
        }
        let mut branch_body: Vec<crate::v2::ir::Effect> = Vec::new();
        while !ts.is_eof() && !ts.peek_phrase(&["whenever", "you", "reveal"]) {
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
                branch_body.extend(effs);
                ts.commit_substream_eof(end, &sub);
                let _ = ts.eat_period();
                continue;
            }
            let mut sub_cp = ts.sub_stream(sl, crate::v2::ir::ParseStage::Static);
            if let Some(eff) = parse_that_copy_cost_modifier(&mut sub_cp)
                && sub_cp.is_eof()
            {
                branch_body.push(eff);
                ts.commit_substream_eof(end, &sub_cp);
                let _ = ts.eat_period();
                continue;
            }
            let mut sub_st = ts.sub_stream(sl, crate::v2::ir::ParseStage::Static);
            if let Ok(st) = super::parse_static_ability(&mut sub_st)
                && sub_st.is_eof()
            {
                branch_body.push(crate::v2::ir::Effect::ApplyContinuous {
                    effect: Box::new(st),
                    duration: crate::v2::ir::Duration::UntilEndOfTurn,
                });
                ts.commit_substream_eof(end, &sub_st);
                let _ = ts.eat_period();
                continue;
            }
            branch_body.clear();
            break;
        }
        if branch_body.is_empty() {
            branches.clear();
            break;
        }
        branches.push(crate::v2::ir::Effect::BranchCondition {
            condition: crate::v2::ir::ConditionExpr::PriorActionMatched {
                action: crate::v2::ir::PriorActionKind::RevealedThisWay,
                filter: Box::new(flt),
            },
            then_body: vec![crate::v2::ir::Effect::ReflexiveTrigger(branch_body)],
            else_body: Vec::new(),
        });
    }
    if branches.is_empty() {
        ts.restore(cp);
        return None;
    }
    let turn_cond = your_turn_only.then_some(ConditionExpr::Flag(
        crate::v2::ir::ConditionFlag::IsYourTurn,
    ));
    let merged = merge_cond(condition, turn_cond);
    Some(wrap_optional_cond(
        StaticAbility::MayRevealFirstCardDrawn { rider: branches },
        merged,
    ))
}

fn parse_card_type_choice_list(ts: &mut TokenStream<'_>) -> Option<crate::ast::CardTypeMask> {
    let cp = ts.checkpoint();
    let mut count = 0usize;
    let mut mask = crate::ast::CardTypeMask::EMPTY;
    while let Some(w) = ts.peek_word() {
        if let Some(ct) = crate::vocab::lookup_card_type(&w.to_ascii_lowercase()) {
            ts.next_word();
            mask = mask.union(ct);
            count += 1;
            let _ = ts.eat_comma();
            let _ = ts.eat_word("or");
        } else {
            break;
        }
    }
    if count >= 2 {
        Some(mask)
    } else {
        ts.restore(cp);
        None
    }
}

fn eat_untap_only_chosen_type_sentence(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_period()
        && let Ok(PlayerRef::ThatPlayer | PlayerRef::EachPlayer | PlayerRef::You) =
            try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["can", "untap", "only", "permanents"])
        && ts.eat_phrase(&["of", "the", "chosen", "type"])
    {
        let _ = ts.eat_phrase(&["this", "step"]);
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_only_untap_chosen_type(
    ts: &mut TokenStream<'_>,
    player: PlayerRef,
    condition: Option<ConditionExpr>,
) -> Option<StaticAbility> {
    let cp = ts.checkpoint();
    if ts.eat_any_word(&["choose", "chooses"])
        && let Some(mask) = parse_card_type_choice_list(ts)
        && ts.eat_any_phrase(&[
            &["during", "their", "untap", "step"],
            &["during", "your", "untap", "step"],
        ])
        && eat_untap_only_chosen_type_sentence(ts)
    {
        return Some(StaticAbility::PlayerRestriction {
            player,
            restriction: PlayerRestrictionKind::OnlyUntapChosenType(mask),
            condition,
        });
    }
    ts.restore(cp);
    None
}

fn eat_attack_nearest_opponent(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["may", "attack", "only", "the", "nearest", "opponent"])
}

fn eat_in_chosen_direction(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["in", "the"]) {
        let _ = ts.eat_word("last");
        if ts.eat_phrase(&["chosen", "direction"]) {
            return true;
        }
    }
    ts.restore(cp);
    false
}

fn parse_attack_only_chosen_direction(
    ts: &mut TokenStream<'_>,
    player: PlayerRef,
    condition: Option<ConditionExpr>,
) -> Option<StaticAbility> {
    let cp = ts.checkpoint();
    if eat_attack_nearest_opponent(ts) && eat_in_chosen_direction(ts) {
        let acp = ts.checkpoint();
        let mut include_planeswalkers = false;
        if ts.eat_word("and") {
            let valid_pw = if let Ok(pw_flt) = try_parse(ts, parse_object_filter) {
                (pw_flt.any_types.0 & crate::ast::CardTypeMask::PLANESWALKER.0) != 0
                    || (pw_flt.all_types.0 & crate::ast::CardTypeMask::PLANESWALKER.0) != 0
            } else {
                false
            };
            if valid_pw {
                include_planeswalkers = true;
            } else {
                ts.restore(acp);
            }
        }
        return Some(StaticAbility::PlayerRestriction {
            player,
            restriction: PlayerRestrictionKind::AttackOnlyChosenDirection {
                include_planeswalkers,
            },
            condition,
        });
    }
    ts.restore(cp);
    None
}

fn parse_draw_from_bottom(
    ts: &mut TokenStream<'_>,
    player: PlayerRef,
    condition: Option<ConditionExpr>,
) -> Option<StaticAbility> {
    let cp = ts.checkpoint();
    if ts.eat_any_phrase(&[
        &["draw", "cards", "from", "the", "bottom", "of"],
        &["draws", "cards", "from", "the", "bottom", "of"],
    ]) && let Ok(zone) = try_parse(ts, parse_zone_ref)
        && zone.zone == crate::v2::ir::ZoneKind::Library
        && (ts.eat_phrase(&["rather", "than", "the", "top"])
            || (ts.eat_phrase(&["instead", "of", "the", "top"]) && {
                let tcp = ts.checkpoint();
                if ts.eat_word("of") && try_parse(ts, parse_zone_ref).is_ok() {
                    true
                } else {
                    ts.restore(tcp);
                    true
                }
            }))
    {
        return Some(StaticAbility::PlayerRestriction {
            player,
            restriction: PlayerRestrictionKind::DrawFromBottom,
            condition,
        });
    }
    ts.restore(cp);
    None
}

fn parse_control_opponents_while_searching(
    ts: &mut TokenStream<'_>,
    player: PlayerRef,
    condition: Option<ConditionExpr>,
) -> Option<StaticAbility> {
    let cp = ts.checkpoint();
    if player == PlayerRef::You
        && ts.eat_word("control")
        && let Ok(PlayerRef::EachOpponent | PlayerRef::AnyOpponent) =
            try_parse(ts, parse_player_ref)
        && ts.eat_any_phrase(&[
            &["while", "they're", "searching"],
            &["while", "they", "search"],
        ])
        && let Ok(zone) = try_parse(ts, parse_zone_ref)
        && zone.zone == crate::v2::ir::ZoneKind::Library
    {
        return Some(wrap_optional_cond(
            StaticAbility::GlobalFlag(StaticFlagKind::ControlOpponentsWhileSearching),
            condition,
        ));
    }
    ts.restore(cp);
    None
}

fn parse_must_attack_with_at_least_one(
    ts: &mut TokenStream<'_>,
    player: PlayerRef,
    condition: Option<ConditionExpr>,
) -> Option<StaticAbility> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["must", "attack", "with", "at", "least", "one"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && ((flt.any_types.0 & crate::ast::CardTypeMask::CREATURE.0) != 0
            || (flt.all_types.0 & crate::ast::CardTypeMask::CREATURE.0) != 0)
        && ts.eat_phrase(&["each", "combat"])
    {
        let _ = ts.eat_phrase(&["if", "able"]);
        return Some(StaticAbility::PlayerMustAttackWithAtLeastOne {
            player,
            filter: Some(Box::new(flt)),
            target: None,
            condition,
        });
    }
    ts.restore(cp);
    None
}

fn parse_reveal_each_card_drawn(
    ts: &mut TokenStream<'_>,
    player: PlayerRef,
    condition: Option<ConditionExpr>,
) -> Option<StaticAbility> {
    let cp = ts.checkpoint();
    if ts.eat_any_phrase(&[&["reveal", "each", "card"], &["reveals", "each", "card"]])
        && ts.eat_any_phrase(&[&["they", "draw"], &["you", "draw"]])
    {
        return Some(StaticAbility::PlayerRestriction {
            player,
            restriction: PlayerRestrictionKind::RevealEachCardDrawn,
            condition,
        });
    }
    ts.restore(cp);
    None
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
    if let Some((player, cost, duration)) = super::parse_ignore_this_effect_companion(ts) {
        return Ok(wrap_optional_cond(
            StaticAbility::IgnoreEffectWithCost {
                player,
                cost,
                duration,
                inner: None,
            },
            condition,
        ));
    }
    // 0c. Player-headed static abilities (`You may look at the top card of ...`,
    //     `You may play lands and cast spells from ...`,
    //     `Each opponent can cast spells only any time they could cast a sorcery`)
    {
        let cp = ts.checkpoint();
        if let Ok(player) = try_parse(ts, parse_player_ref) {
            let mut condition = condition;
            // `<player> who last chose <option> <static_predicate>` (`Two Streams Facility`)
            {
                let lc_cp = ts.checkpoint();
                if ts.eat_phrase(&["who", "last", "chose"])
                    && let Some(opt) = crate::v2::filter::parse_named_choice_option_words(ts)
                {
                    let lc_cond = ConditionExpr::PlayerLastChoseNamedOption {
                        player: super::bound_player_for_inner_cond(player),
                        option: opt,
                    };
                    condition = Some(and_cond(condition, lc_cond));
                } else {
                    ts.restore(lc_cp);
                }
            }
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
                            player: super::bound_player_for_inner_cond(player),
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
                                        player: super::bound_player_for_inner_cond(player),
                                        kind: crate::v2::ir::PlayerConditionKind::AttackedThisTurn,
                                    },
                                )),
                            });
                        }
                    }
                    ts.restore(wcp);
                    let _ = ts.eat_word("who");
                    // `who <player_who_cond> can't (play lands or cast <flt> | play lands | cast spells | cast <flt>)`
                    if let Ok(who_cond) = try_parse(ts, |s| {
                        super::cond_ext::parse_player_who_condition(s, PlayerRef::ThatPlayer)
                    }) && ts.eat_word("can't")
                    {
                        let pcond = and_cond(condition.clone(), who_cond);
                        if ts.eat_phrase(&["play", "lands", "or", "cast"])
                            && let Ok(flt) = try_parse(ts, parse_object_filter)
                            && !flt.is_empty()
                        {
                            return Ok(StaticAbility::Compound(vec![
                                StaticAbility::PlayerRestriction {
                                    player,
                                    restriction: PlayerRestrictionKind::CantPlayLands,
                                    condition: Some(pcond.clone()),
                                },
                                StaticAbility::CantCastSpellsMatching {
                                    player,
                                    filter: flt,
                                    condition: Some(pcond),
                                },
                            ]));
                        }
                        if ts.eat_phrase(&["play", "lands"]) {
                            return Ok(StaticAbility::PlayerRestriction {
                                player,
                                restriction: PlayerRestrictionKind::CantPlayLands,
                                condition: Some(pcond),
                            });
                        }
                        if ts.eat_phrase(&["cast", "spells"]) {
                            return Ok(StaticAbility::PlayerRestriction {
                                player,
                                restriction: PlayerRestrictionKind::CantCastSpells,
                                condition: Some(pcond),
                            });
                        }
                        if ts.eat_word("cast")
                            && let Ok(flt) = try_parse(ts, parse_object_filter)
                            && !flt.is_empty()
                        {
                            return Ok(StaticAbility::CantCastSpellsMatching {
                                player,
                                filter: flt,
                                condition: Some(pcond),
                            });
                        }
                    }
                    ts.restore(wcp);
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
                {
                    let is_mana_cost_tail = {
                        let m_cp = ts.checkpoint();
                        if ts.eat_any_phrase(&[
                            &["its", "mana", "cost"],
                            &["that", "spell's", "mana", "cost"],
                            &["this", "spell's", "mana", "cost"],
                        ]) || (ts.eat_tilde() && ts.eat_phrase(&["'s", "mana", "cost"]))
                        {
                            true
                        } else {
                            ts.restore(m_cp);
                            false
                        }
                    };
                    if is_mana_cost_tail {
                        let from_hand = ts.eat_phrase(&["from", "your", "hand"]);
                        if from_hand
                            && player == PlayerRef::You
                            && let Some(c) = condition
                        {
                            return Ok(StaticAbility::CastFromHandWithCostReduction {
                                condition: c,
                                alt_cost: costs,
                            });
                        }
                        return Ok(wrap_optional_cond(
                            StaticAbility::AlternativeCost(costs),
                            condition,
                        ));
                    }
                    if player == PlayerRef::You
                        && let [crate::v2::ir::Cost::PayLife(crate::v2::ir::ValueExpr::Const(n))] =
                            costs.as_slice()
                        && let Ok(life) = u16::try_from(*n)
                        && let Some(mc) = ts.eat_mana_cost()
                        && mc.symbols.len() == 1
                    {
                        return Ok(wrap_optional_cond(
                            StaticAbility::PayLifeInsteadOfManaSymbol {
                                symbol: mc.symbols[0].clone(),
                                life,
                            },
                            condition,
                        ));
                    }
                    if let Some(kw_alt) = parse_pay_alt_keyword_cost_tail(ts, costs) {
                        return Ok(kw_alt);
                    }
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
                && let Some(st) = parse_may_reveal_first_card_drawn(ts, condition.clone())
            {
                return Ok(st);
            }
            if let Some(st) = parse_only_untap_chosen_type(ts, player, condition.clone()) {
                return Ok(st);
            }
            if let Some(st) = parse_attack_only_chosen_direction(ts, player, condition.clone()) {
                return Ok(st);
            }
            if let Some(st) = parse_draw_from_bottom(ts, player, condition.clone()) {
                return Ok(st);
            }
            if let Some(st) = parse_control_opponents_while_searching(ts, player, condition.clone())
            {
                return Ok(st);
            }
            if let Some(st) = parse_must_attack_with_at_least_one(ts, player, condition.clone()) {
                return Ok(st);
            }
            if let Some(st) = parse_reveal_each_card_drawn(ts, player, condition.clone()) {
                return Ok(st);
            }
            if let Some(st) =
                parse_cant_look_at_packs_must_draft_random(ts, player, condition.clone())
            {
                return Ok(st);
            }
            if player == PlayerRef::You
                && let Some(st) = parse_assign_combat_damage_flexible(ts)
            {
                return Ok(st);
            }
            if let Some(st) = parse_pass_last_card_to_drafter(ts, player) {
                return Ok(st);
            }
            if player == PlayerRef::You
                && ts.eat_phrase(&["may", "reveal"])
                && ts.eat_tilde()
                && ts.eat_phrase(&["from", "your", "opening", "hand"])
            {
                let _ = ts.eat_period();
                if ts.eat_phrase(&["if", "you", "do"]) && ts.eat_comma() {
                    if let Some(delayed) = parse_opening_hand_delayed_trigger(ts) {
                        return Ok(StaticAbility::RevealOpeningHand {
                            effect: vec![delayed],
                        });
                    }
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
                    if ts.eat_tilde() && ts.eat_word("'s") && ts.eat_phrase(&["mana", "cost"]) {
                        return Ok(StaticAbility::AlternativeCost(costs));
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
                    let resolved_subj = if matches!(
                        player,
                        PlayerRef::EnchantedPlayer | PlayerRef::ItsController
                    ) && matches!(
                        subj,
                        SubjectRef::Anaphora(
                            crate::v2::ir::AnaphoraRef::It
                                | crate::v2::ir::AnaphoraRef::ThatCreature
                                | crate::v2::ir::AnaphoraRef::ThatPermanent
                        )
                    ) {
                        SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::EnchantedCreature)
                    } else {
                        subj
                    };
                    return Ok(StaticAbility::SubjectRule {
                        subject: resolved_subj,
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
                &["may", "hide", "it", "on", "the", "battlefield"],
                &["may", "hide", "this", "card", "on", "the", "battlefield"],
            ]) {
                return Ok(StaticAbility::HideOrSneakFromHand {
                    condition,
                    catch_exile_immediately: false,
                });
            }
            {
                let scp = ts.checkpoint();
                if ts.eat_phrase(&["may", "sneak"])
                    && ts.eat_tilde()
                    && ts.eat_phrase(&["onto", "the", "battlefield"])
                {
                    let catch_exile_immediately = eat_catch_exile_immediately_tail(ts);
                    return Ok(StaticAbility::HideOrSneakFromHand {
                        condition,
                        catch_exile_immediately,
                    });
                }
                ts.restore(scp);
            }
            {
                let fcp = ts.checkpoint();
                if ts.eat_any_word(&["play", "plays"])
                    && ts.eat_phrase(&["with", "the", "top", "card", "of"])
                    && let Ok(zref) = try_parse(ts, parse_zone_ref)
                    && zref.zone == crate::v2::ir::ZoneKind::Library
                    && eat_forehead_visibility_tail(ts)
                {
                    return Ok(StaticAbility::VisibilityRule {
                        player,
                        kind: VisibilityKind::PlayWithTopOnForeheadRevealedToOthers,
                    });
                }
                ts.restore(fcp);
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
                let fcp = ts.checkpoint();
                if ts.eat_phrase(&["and", "at", "face-down"])
                    && let Ok(flt) = try_parse(ts, parse_object_filter)
                    && !flt.is_empty()
                {
                    let _ = ts.eat_phrase(&["any", "time"]);
                    return Ok(StaticAbility::Compound(vec![
                        first,
                        wrap_optional_cond(
                            StaticAbility::LookAtFaceDownAnyTime {
                                player,
                                filter: flt,
                            },
                            condition,
                        ),
                    ]));
                }
                ts.restore(fcp);
                let ccp = ts.checkpoint();
                if ts.eat_comma() && ts.eat_word("and") {
                    if let Ok(second) = try_parse(ts, |t| parse_static_core(t, condition.clone())) {
                        return Ok(StaticAbility::Compound(vec![first, second]));
                    }
                    ts.restore(ccp);
                }
                return Ok(first);
            }
            {
                let fdcp = ts.checkpoint();
                if ts.eat_phrase(&["may", "look", "at", "face-down"])
                    && let Ok(flt) = try_parse(ts, parse_object_filter)
                    && !flt.is_empty()
                {
                    let _ = ts.eat_phrase(&["any", "time"]);
                    return Ok(wrap_optional_cond(
                        StaticAbility::LookAtFaceDownAnyTime {
                            player,
                            filter: flt,
                        },
                        condition,
                    ));
                }
                ts.restore(fdcp);
            }
            if let Some(w2) = parse_wave2_player_static(ts, player, &condition) {
                return Ok(w2);
            }
            if ts.eat_phrase(&["may", "play", "any", "number", "of", "lands"]) {
                eat_each_turn_suffix(ts);
                return Ok(StaticAbility::PlayerRestriction {
                    player,
                    restriction: PlayerRestrictionKind::PlayAnyNumberOfLands,
                    condition,
                });
            }
            if ts.eat_phrase(&["may", "play", "an", "additional", "land"]) {
                eat_each_turn_suffix(ts);
                return Ok(wrap_optional_cond(
                    StaticAbility::AdditionalLandPlayStatic { player, extra: 1 },
                    condition,
                ));
            }
            if ts.eat_any_phrase(&[
                &["play", "an", "additional", "card"],
                &["plays", "an", "additional", "card"],
                &["may", "play", "an", "additional", "card"],
            ]) {
                eat_each_turn_suffix(ts);
                return Ok(wrap_optional_cond(
                    StaticAbility::AdditionalCardPlayStatic { player, extra: 1 },
                    condition,
                ));
            }
            {
                let alcp = ts.checkpoint();
                if ts.eat_phrase(&["may", "play"])
                    && let Some(n) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
                    && ts.eat_phrase(&["additional", "lands"])
                {
                    eat_each_turn_suffix(ts);
                    return Ok(wrap_optional_cond(
                        StaticAbility::AdditionalLandPlayStatic { player, extra: n },
                        condition,
                    ));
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
                if ts.eat_phrase(&["may", "play"]) {
                    let flt_start = ts.pos;
                    if let Ok(mut flt) = try_parse(ts, parse_object_filter) {
                        let flt_end = ts.pos;
                        let is_land_only = !flt.any_card
                            && !flt.any_spell
                            && ((flt.all_types == crate::ast::CardTypeMask::LAND
                                && (flt.any_types.is_empty()
                                    || flt.any_types == crate::ast::CardTypeMask::LAND))
                                || (flt.any_types == crate::ast::CardTypeMask::LAND
                                    && flt.all_types.is_empty()));
                        let spells = !is_land_only;
                        if !ts.peek_phrase(&["and", "cast"]) {
                            if ts.eat_word("from") {
                                if let Ok(zones) = try_parse(ts, parse_zone_list_with_top)
                                    && !ts.peek_phrase(&["and", "cast"])
                                {
                                    return Ok(play_from_zones(
                                        player,
                                        Some(flt),
                                        zones,
                                        true,
                                        spells,
                                        condition,
                                    ));
                                }
                            } else if !flt.zones.is_empty() {
                                let zones = drain_zones_with_top(ts, &mut flt, flt_start, flt_end);
                                return Ok(play_from_zones(
                                    player,
                                    Some(flt),
                                    zones,
                                    true,
                                    spells,
                                    condition,
                                ));
                            }
                        }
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
                if let Some(any_type) = eat_spend_mana_as_any(ts) {
                    if ts.is_eof() || (ts.eat_period() && ts.is_eof()) {
                        let filter = ObjectFilter {
                            controller: (player == PlayerRef::You)
                                .then_some(crate::ast::ControllerRelation::You),
                            ..Default::default()
                        };
                        return Ok(wrap_spend_rule(filter, any_type, condition.clone()));
                    }
                    ts.restore(spcp);
                }
            }
            {
                let spcp = ts.checkpoint();
                if condition.is_none()
                    && let Some(any_type) = eat_spend_mana_as_any(ts)
                {
                    let cast_kind = if any_type {
                        FilterStaticKind::SpendManaAsAnyType
                    } else {
                        FilterStaticKind::SpendManaAsAnyColor
                    };
                    let act_kind = if any_type {
                        FilterStaticKind::SpendManaAsAnyTypeForAbilities
                    } else {
                        FilterStaticKind::SpendManaAsAnyColorForAbilities
                    };
                    // `to pay the activation costs of ~'s abilities` (`Manascape Refractor`)
                    if player == PlayerRef::You
                        && ts.eat_phrase(&["to", "pay", "the", "activation", "costs", "of"])
                        && ts.eat_tilde()
                        && ts.eat_phrase(&["'s", "abilities"])
                    {
                        return Ok(StaticAbility::FilterRule {
                            filter: ObjectFilter {
                                predicates: vec![crate::v2::ir::FilterPredicate::NamedSelf],
                                ..Default::default()
                            },
                            kind: act_kind,
                        });
                    }
                    let kind_opt = if ts.eat_phrase(&["to", "cast"]) {
                        Some(cast_kind)
                    } else if ts.eat_phrase(&["to", "activate", "abilities", "of"]) {
                        Some(act_kind)
                    } else {
                        None
                    };
                    if let Some(kind) = kind_opt {
                        let spell_filter = if kind == cast_kind
                            && (ts.eat_any_phrase(&[
                                &["those", "spells"],
                                &["that", "spell"],
                                &["them"],
                            ]) || ts.eat_word("it"))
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
                                if kind == cast_kind
                                    && ts.eat_phrase(&["or", "to", "activate", "abilities", "of"])
                                    && let Ok(act_flt) = try_parse(ts, parse_object_filter)
                                {
                                    return Ok(StaticAbility::Compound(vec![
                                        first,
                                        StaticAbility::FilterRule {
                                            filter: act_flt,
                                            kind: act_kind,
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
                            kind: cast_kind,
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
                    let mut absorbed_span: Option<(usize, usize)> = None;
                    let spell_flt = if ts
                        .eat_any_phrase(&[&["spells", "from"], &["a", "spell", "from"]])
                    {
                        Some(None)
                    } else {
                        let s_cp = ts.checkpoint();
                        let s_start = ts.pos;
                        if let Ok(mut sf) = try_parse(ts, parse_object_filter) {
                            let s_end = ts.pos;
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
                                            | crate::v2::ir::FilterPredicate::ExiledWithCardsNamed(
                                                _,
                                            )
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
                                absorbed_span = Some((s_start, s_end));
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
                            let zones = match (&mut spell_flt, absorbed_span) {
                                (Some(f), Some((s_start, s_end))) if !f.zones.is_empty() => {
                                    drain_zones_with_top(ts, f, s_start, s_end)
                                }
                                _ => vec![(exile_zone(), false)],
                            };
                            let base = play_lands_and_cast_from_zones(
                                player,
                                spell_flt.clone(),
                                zones,
                                condition.clone(),
                            );
                            let sc_cp = ts.checkpoint();
                            if ts.eat_comma()
                                && ts.eat_word("and")
                                && let Ok(spend_player) = try_parse(ts, parse_player_ref)
                                && let Some(any_type) = eat_spend_mana_as_any(ts)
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
                                let mut spend_flt = spell_flt.unwrap_or_default();
                                spend_flt.any_spell = true;
                                spend_flt.controller = ctrl;
                                return Ok(append_static(
                                    base,
                                    wrap_spend_rule(spend_flt, any_type, condition),
                                ));
                            }
                            ts.restore(sc_cp);
                            return Ok(base);
                        }
                        let owned_by_you =
                            ts.eat_phrase(&["among", "cards", "you", "own", "exiled", "with"]);
                        let exiled_with =
                            owned_by_you || ts.eat_phrase(&["among", "cards", "exiled", "with"]);
                        if exiled_with && ts.eat_tilde() {
                            let _ = ts.eat_phrase(&["this", "turn"]);
                            let mut exiled_flt = spell_flt.unwrap_or_default();
                            exiled_flt.flags = exiled_flt
                                .flags
                                .union(crate::v2::ir::FilterFlags::EXILED_WITH_SELF);
                            if owned_by_you {
                                exiled_flt.owner = Some(crate::ast::ControllerRelation::OwnerYou);
                            }
                            let base = play_lands_and_cast_from_zone(
                                player,
                                Some(exiled_flt.clone()),
                                exile_zone(),
                                false,
                                condition.clone(),
                            );
                            let sc_cp = ts.checkpoint();
                            if ts.eat_comma()
                                && ts.eat_word("and")
                                && let Ok(spend_player) = try_parse(ts, parse_player_ref)
                                && let Some(any_type) = eat_spend_mana_as_any(ts)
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
                                let mut spend_flt = exiled_flt;
                                spend_flt.any_spell = true;
                                spend_flt.controller = ctrl;
                                return Ok(append_static(
                                    base,
                                    wrap_spend_rule(spend_flt, any_type, condition),
                                ));
                            }
                            ts.restore(sc_cp);
                            return Ok(base);
                        }
                        if ts.eat_phrase(&["among", "those", "cards"]) {
                            return Ok(play_lands_and_cast_from_zone(
                                player,
                                spell_flt,
                                exile_zone(),
                                false,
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
                            let base = play_lands_and_cast_from_zone(
                                player,
                                final_flt,
                                exile_zone(),
                                false,
                                condition.clone(),
                            );
                            let sc_cp = ts.checkpoint();
                            if ts.eat_comma()
                                && ts.eat_word("and")
                                && let Ok(spend_player) = try_parse(ts, parse_player_ref)
                                && let Some(any_type) = eat_spend_mana_as_any(ts)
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
                                return Ok(append_static(
                                    base,
                                    wrap_spend_rule(spend_flt, any_type, condition),
                                ));
                            }
                            ts.restore(sc_cp);
                            return Ok(base);
                        }
                        if ts.eat_word("among") {
                            let a_start = ts.pos;
                            if let Ok(mut among_flt) = try_parse(ts, parse_object_filter) {
                                let a_end = ts.pos;
                                let zones = if among_flt.zones.is_empty() {
                                    vec![(exile_zone(), false)]
                                } else {
                                    drain_zones_with_top(ts, &mut among_flt, a_start, a_end)
                                };
                                return Ok(play_lands_and_cast_from_zones(
                                    player,
                                    spell_flt.or(Some(among_flt)),
                                    zones,
                                    condition,
                                ));
                            }
                        }
                        if let Ok(zones) = try_parse(ts, parse_zone_list_with_top) {
                            let perms: Vec<StaticAbility> = zones
                                .into_iter()
                                .map(|(zone, top_only)| {
                                    play_lands_and_cast_from_zone(
                                        player,
                                        spell_flt.clone(),
                                        zone,
                                        top_only,
                                        condition.clone(),
                                    )
                                })
                                .collect();
                            return Ok(wrap_compound(perms));
                        }
                    }
                }
                ts.restore(pland_cp);
            }
            {
                let plcp = ts.checkpoint();
                if ts.eat_phrase(&["may", "play"]) {
                    let play_start = ts.pos;
                    if let Ok(mut play_flt) = try_parse(ts, parse_object_filter) {
                        let play_end = ts.pos;
                        if ts.eat_phrase(&["and", "cast"]) {
                            let cast_start = ts.pos;
                            if let Ok(mut cast_flt) = try_parse(ts, parse_object_filter) {
                                let cast_end = ts.pos;
                                let play_own_zones =
                                    drain_zones_with_top(ts, &mut play_flt, play_start, play_end);
                                let cast_own_zones =
                                    drain_zones_with_top(ts, &mut cast_flt, cast_start, cast_end);
                                let trailing_zones = if cast_own_zones.is_empty() {
                                    let fcp = ts.checkpoint();
                                    if ts.eat_word("from")
                                        && let Ok(tz) = try_parse(ts, parse_zone_list_with_top)
                                    {
                                        Some(tz)
                                    } else {
                                        ts.restore(fcp);
                                        None
                                    }
                                } else {
                                    None
                                };
                                let (play_zones, cast_zones) = match (
                                    play_own_zones.is_empty(),
                                    cast_own_zones.is_empty(),
                                    trailing_zones,
                                ) {
                                    (false, false, _) => (play_own_zones, cast_own_zones),
                                    (false, true, Some(tz)) => (play_own_zones, tz),
                                    (false, true, None) => (play_own_zones.clone(), play_own_zones),
                                    (true, false, _) => (cast_own_zones.clone(), cast_own_zones),
                                    (true, true, Some(tz)) => (tz.clone(), tz),
                                    (true, true, None) => (Vec::new(), Vec::new()),
                                };
                                let is_land_filter = (play_flt.any_types.0
                                    & crate::ast::CardTypeMask::LAND.0)
                                    != 0
                                    || (play_flt.all_types.0 & crate::ast::CardTypeMask::LAND.0)
                                        != 0;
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
                                if !play_zones.is_empty() && !cast_zones.is_empty() {
                                    if is_plain_land && play_zones == cast_zones {
                                        return Ok(play_from_zones(
                                            player,
                                            Some(cast_flt),
                                            cast_zones,
                                            true,
                                            true,
                                            condition,
                                        ));
                                    }
                                    if is_land_filter {
                                        return Ok(StaticAbility::Compound(vec![
                                            play_from_zones(
                                                player,
                                                Some(play_flt),
                                                play_zones,
                                                true,
                                                false,
                                                condition.clone(),
                                            ),
                                            play_from_zones(
                                                player,
                                                Some(cast_flt),
                                                cast_zones,
                                                false,
                                                true,
                                                condition,
                                            ),
                                        ]));
                                    }
                                }
                            }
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
                if ts.eat_word("among") {
                    let a_start = ts.pos;
                    if let Ok(mut among_flt) = try_parse(ts, parse_object_filter) {
                        let a_end = ts.pos;
                        let zones = if among_flt.zones.is_empty() {
                            vec![(
                                crate::v2::ir::ZoneRef {
                                    zone: crate::v2::ir::ZoneKind::Graveyard,
                                    owner: crate::v2::ir::ZoneOwner::You,
                                },
                                false,
                            )]
                        } else {
                            drain_zones_with_top(ts, &mut among_flt, a_start, a_end)
                        };
                        return Ok(play_from_zones(
                            player,
                            Some(among_flt),
                            zones,
                            true,
                            true,
                            condition,
                        ));
                    }
                }
                let top_only = ts.eat_phrase(&["the", "top", "of"]);
                let zone = parse_zone_ref(ts)?;
                return Ok(play_from_zone(
                    player, None, zone, top_only, true, true, condition,
                ));
            }
            {
                let ew_cp = ts.checkpoint();
                if ts.eat_phrase(&["may", "play", "cards", "exiled", "with"]) {
                    let named_filter = if ts.eat_tilde() {
                        Some(Some(ObjectFilter {
                            flags: crate::v2::ir::FilterFlags::EXILED_WITH_SELF,
                            ..Default::default()
                        }))
                    } else {
                        crate::v2::filter::parse_one_proper_card_name(ts).map(|name| {
                            Some(ObjectFilter {
                                predicates: vec![
                                    crate::v2::ir::FilterPredicate::ExiledWithCardsNamed(name),
                                ],
                                ..Default::default()
                            })
                        })
                    };
                    if let Some(exiled_filter) = named_filter {
                        let base = play_from_zone(
                            player,
                            exiled_filter.clone(),
                            exile_zone(),
                            false,
                            true,
                            true,
                            condition.clone(),
                        );
                        let sc_cp = ts.checkpoint();
                        if ts.eat_comma()
                            && ts.eat_word("and")
                            && let Ok(spend_player) = try_parse(ts, parse_player_ref)
                            && let Some(any_type) = eat_spend_mana_as_any(ts)
                            && ts.eat_phrase(&["to", "cast"])
                            && ts.eat_any_phrase(&[
                                &["those", "spells"],
                                &["that", "spell"],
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
                                (PlayerRef::EachOpponent | PlayerRef::AnyOpponent, _)
                                | (_, PlayerRef::EachOpponent | PlayerRef::AnyOpponent) => {
                                    Some(crate::ast::ControllerRelation::Opponents)
                                }
                                _ => None,
                            };
                            let mut filter = match exiled_filter {
                                Some(f) => f,
                                None => ObjectFilter {
                                    flags: crate::v2::ir::FilterFlags::EXILED_WITH_SELF,
                                    ..Default::default()
                                },
                            };
                            filter.any_spell = true;
                            filter.controller = ctrl;
                            return Ok(append_static(
                                base,
                                wrap_spend_rule(filter, any_type, condition),
                            ));
                        }
                        ts.restore(sc_cp);
                        return Ok(base);
                    }
                }
                ts.restore(ew_cp);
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
            // `<player> can't attack with creatures` (e.g. `If you cast a spell this turn, you can't attack with creatures.`)
            {
                let caw_cp = ts.checkpoint();
                // `<player> can't attack with an odd/even number of creatures` (`Rule with an Even Hand`)
                {
                    let pcp = ts.checkpoint();
                    if ts.eat_phrase(&["can't", "attack", "with", "an"]) {
                        let odd = if ts.eat_word("odd") {
                            Some(true)
                        } else if ts.eat_word("even") {
                            Some(false)
                        } else {
                            None
                        };
                        if let Some(odd) = odd
                            && ts.eat_phrase(&["number", "of", "creatures"])
                        {
                            return Ok(StaticAbility::PlayerRestriction {
                                player,
                                restriction:
                                    PlayerRestrictionKind::CantAttackWithCreatureCountParity { odd },
                                condition,
                            });
                        }
                    }
                    ts.restore(pcp);
                }
                if ts.eat_phrase(&["can't", "attack", "with", "creatures"]) {
                    let ctrl = match player {
                        PlayerRef::EachOpponent | PlayerRef::AnyOpponent => {
                            Some(Some(crate::ast::ControllerRelation::Opponents))
                        }
                        PlayerRef::You => Some(Some(crate::ast::ControllerRelation::You)),
                        PlayerRef::EachPlayer | PlayerRef::AnyPlayer => Some(None),
                        _ => None,
                    };
                    if let Some(controller) = ctrl {
                        return Ok(StaticAbility::RuleRestriction {
                            subject: Some(SubjectRef::Each(Box::new(ObjectFilter {
                                any_types: crate::ast::CardTypeMask::CREATURE,
                                controller,
                                ..Default::default()
                            }))),
                            rule: RuleRestrictionKind::CantAttack,
                            condition,
                        });
                    }
                }
                ts.restore(caw_cp);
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
            if ts.eat_any_phrase(&[&["may", "cast"], &["can", "cast"]]) {
                // `<player> may cast ~ and activate ~'s abilities[. <opp> can't cast ~ and plays with their hand revealed]` (`X`)
                {
                    let xcp = ts.checkpoint();
                    if let Some(ConditionExpr::InZone { subject, zone }) = &condition
                        && **subject == SubjectRef::SelfObject
                        && ts.eat_tilde()
                        && ts.eat_phrase(&["and", "activate"])
                        && ts.eat_tilde()
                        && ts.eat_phrase(&["'s", "abilities"])
                    {
                        let active_zone = *zone;
                        let mut parts = vec![
                            StaticAbility::ZoneCastPermission {
                                player,
                                filter: None,
                                subject: Some(SubjectRef::SelfObject),
                                zone: Some(active_zone),
                                mode: CastPermissionMode::CastFromZone,
                                condition: None,
                            },
                            StaticAbility::MayActivateAbilitiesFromZone {
                                player,
                                subject: SubjectRef::SelfObject,
                                zone: active_zone,
                            },
                        ];
                        let s2_cp = ts.checkpoint();
                        if ts.eat_period()
                            && let Ok(opp) = try_parse(ts, parse_player_ref)
                            && ts.eat_phrase(&["can't", "cast"])
                            && ts.eat_tilde()
                            && ts.eat_phrase(&["and", "plays", "with", "their", "hand", "revealed"])
                        {
                            parts.push(StaticAbility::PlayerRestriction {
                                player: opp,
                                restriction: PlayerRestrictionKind::CantCastSelf,
                                condition: None,
                            });
                            parts.push(StaticAbility::PlayerRestriction {
                                player: opp,
                                restriction: PlayerRestrictionKind::PlaysWithHandRevealed,
                                condition: None,
                            });
                        } else {
                            ts.restore(s2_cp);
                        }
                        return Ok(wrap_optional_cond(
                            StaticAbility::Compound(parts),
                            condition,
                        ));
                    }
                    ts.restore(xcp);
                }
                // `<player> may cast <filter> from <zone> as though they were the card <CardName>` (`Form of the Mulldrifter`, `The Colossal Dreadmaw`)
                {
                    let ccp = ts.checkpoint();
                    if let Ok(mut flt) = try_parse(ts, parse_object_filter)
                        && ts.eat_phrase(&["as", "though", "they", "were", "the", "card"])
                        && let Some(card_name) = super::cond_ext::parse_card_name_words(ts)
                    {
                        let zone = flt.zones.pop();
                        return Ok(StaticAbility::ZoneCastPermission {
                            player,
                            filter: Some(flt),
                            subject: None,
                            zone,
                            mode: CastPermissionMode::AsThoughNamedCard(card_name),
                            condition,
                        });
                    }
                    ts.restore(ccp);
                }
                // `<player> may/can cast <filter> from <zone>` (e.g. `You can cast nonland cards from your sideboard.`)
                {
                    let sb_cp = ts.checkpoint();
                    if let Ok(mut flt) = try_parse(ts, parse_object_filter)
                        && !flt.is_empty()
                    {
                        let sb_zone = if ts.eat_word("from") {
                            try_parse(ts, parse_zone_ref)
                                .ok()
                                .filter(|z| z.zone == crate::v2::ir::ZoneKind::Sideboard)
                        } else if flt.zones.len() == 1
                            && flt.zones[0].zone == crate::v2::ir::ZoneKind::Sideboard
                        {
                            Some(flt.zones.remove(0))
                        } else {
                            None
                        };
                        if let Some(zref) = sb_zone {
                            return Ok(StaticAbility::ZoneCastPermission {
                                player,
                                filter: Some(flt),
                                subject: None,
                                zone: Some(zref),
                                mode: CastPermissionMode::CastFromZone,
                                condition,
                            });
                        }
                    }
                    ts.restore(sb_cp);
                }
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
                    let after_self_cp = ts.checkpoint();
                    let from_hand = ts.eat_phrase(&["from", "your", "hand"]);
                    if ts.eat_phrase(&["without", "paying", "its", "mana", "cost"]) {
                        let from_hand_after =
                            !from_hand && ts.eat_phrase(&["from", "your", "hand"]);
                        let is_from_hand = from_hand || from_hand_after;
                        let base = StaticAbility::ZoneCastPermission {
                            player,
                            filter: None,
                            subject: Some(SubjectRef::SelfObject),
                            zone: is_from_hand.then_some(crate::v2::ir::ZoneRef {
                                zone: crate::v2::ir::ZoneKind::Hand,
                                owner: crate::v2::ir::ZoneOwner::You,
                            }),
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
                        if is_from_hand
                            && player == PlayerRef::You
                            && let Some(c) = condition
                        {
                            return Ok(StaticAbility::CastFromHandWithCostReduction {
                                condition: c,
                                alt_cost: Vec::new(),
                            });
                        }
                        return Ok(base);
                    }
                    if from_hand {
                        ts.restore(after_self_cp);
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
                        {
                            let kw_cp = ts.checkpoint();
                            if zones.len() == 1
                                && ts.eat_any_phrase(&[&["using", "its"], &["for", "its"]])
                                && let Ok(keyword) =
                                    try_parse(ts, crate::v2::filter::parse_keyword_kind)
                                && ts.eat_any_word(&["ability", "cost"])
                            {
                                return Ok(wrap_optional_cond(
                                    StaticAbility::CastFromZoneUsingKeyword {
                                        filter: None,
                                        zones: vec![(zones[0], false)],
                                        keyword,
                                    },
                                    condition,
                                ));
                            }
                            ts.restore(kw_cp);
                        }
                        let mut mode = CastPermissionMode::CastFromZone;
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
                                filter: None,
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
                                self_spell: true,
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
                        let self_flash = |mode, cond| StaticAbility::ZoneCastPermission {
                            player,
                            filter: None,
                            subject: Some(SubjectRef::SelfObject),
                            zone: None,
                            mode,
                            condition: cond,
                        };
                        if ts.eat_phrase(&["if", "you", "pay"])
                            && let Some(mc) = ts.eat_mana_cost()
                            && ts.eat_phrase(&["more", "to", "cast", "it"])
                        {
                            return Ok(self_flash(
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
                                return Ok(self_flash(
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
                                    return Ok(self_flash(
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
                        return Ok(self_flash(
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
                    {
                        let top_only = ts.eat_phrase(&["the", "top", "of"]);
                        if let Ok(zone) = try_parse(ts, parse_zone_ref) {
                            return Ok(zone_cast_perm(
                                player,
                                Some(ObjectFilter {
                                    any_spell: true,
                                    predicates: vec![
                                        crate::v2::ir::FilterPredicate::HasNamedAbility(kw),
                                    ],
                                    ..Default::default()
                                }),
                                Some(zone),
                                CastPermissionMode::PlayFromZone {
                                    top_only,
                                    lands: false,
                                    spells: true,
                                },
                                condition,
                            ));
                        }
                    }
                    ts.restore(acp);
                }
                let flt1_start = ts.pos;
                if let Ok(mut filter) = try_parse(ts, parse_object_filter) {
                    let flt1_end = ts.pos;
                    let mut zone_span = (flt1_start, flt1_end);
                    // Support `<flt1> and <flt2>`
                    {
                        let and_cp = ts.checkpoint();
                        if ts.eat_word("and") {
                            let flt2_start = ts.pos;
                            if let Ok(mut other) = try_parse(ts, parse_object_filter) {
                                let flt2_end = ts.pos;
                                let zones_compatible =
                                    match (filter.zones.is_empty(), other.zones.is_empty()) {
                                        (false, false) => {
                                            let z1: Vec<_> = filter
                                                .zones
                                                .iter()
                                                .map(|&z| {
                                                    (
                                                        z,
                                                        zone_slice_is_top_of_library(
                                                            ts, z, flt1_start, flt1_end,
                                                        ),
                                                    )
                                                })
                                                .collect();
                                            let z2: Vec<_> = other
                                                .zones
                                                .iter()
                                                .map(|&z| {
                                                    (
                                                        z,
                                                        zone_slice_is_top_of_library(
                                                            ts, z, flt2_start, flt2_end,
                                                        ),
                                                    )
                                                })
                                                .collect();
                                            z1 == z2
                                        }
                                        _ => true,
                                    };
                                if zones_compatible {
                                    let shared_zones = if !other.zones.is_empty() {
                                        filter.zones.clear();
                                        zone_span = (flt2_start, flt2_end);
                                        std::mem::take(&mut other.zones)
                                    } else {
                                        zone_span = (flt1_start, flt1_end);
                                        std::mem::take(&mut filter.zones)
                                    };
                                    filter = ObjectFilter {
                                        zones: shared_zones,
                                        predicates: vec![crate::v2::ir::FilterPredicate::AnyOf(
                                            vec![filter, other],
                                        )],
                                        ..Default::default()
                                    };
                                } else {
                                    ts.restore(and_cp);
                                }
                            } else {
                                ts.restore(and_cp);
                            }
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
                    let exiled_with_self = filter
                        .flags
                        .contains(crate::v2::ir::FilterFlags::EXILED_WITH_SELF)
                        || if ts
                            .eat_phrase(&["from", "among", "cards", "you", "own", "exiled", "with"])
                            && ts.eat_tilde()
                        {
                            if filter.owner.is_none() {
                                filter.owner = Some(crate::ast::ControllerRelation::OwnerYou);
                            }
                            true
                        } else if ts.eat_phrase(&[
                            "from", "among", "the", "cards", "they", "don't", "own", "exiled",
                            "with",
                        ]) && ts.eat_tilde()
                        {
                            if filter.owner.is_none() {
                                filter.owner = Some(crate::ast::ControllerRelation::NotYou);
                            }
                            true
                        } else {
                            ts.eat_phrase(&["from", "among", "cards", "exiled", "with"])
                                && ts.eat_tilde()
                        };
                    if exiled_with_self {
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
                        if ts.eat_word("among") {
                            let a_start = ts.pos;
                            if let Ok(mut among_flt) = try_parse(ts, parse_object_filter) {
                                let a_end = ts.pos;
                                if ts.eat_phrase(&["your", "opponents", "own"]) {
                                    among_flt.owner =
                                        Some(crate::ast::ControllerRelation::Opponent);
                                }
                                {
                                    let ccp = ts.checkpoint();
                                    if ts.eat_word("with")
                                        && let Ok(kind) =
                                            try_parse(ts, crate::v2::filter::parse_counter_kind)
                                        && ts.eat_any_word(&["counter", "counters"])
                                        && ts.eat_any_phrase(&[&["on", "them"], &["on", "it"]])
                                    {
                                        among_flt.predicates.push(
                                            crate::v2::ir::FilterPredicate::HasCounterKind(kind),
                                        );
                                    } else {
                                        ts.restore(ccp);
                                    }
                                }
                                let zones = if among_flt.zones.is_empty() {
                                    vec![(
                                        crate::v2::ir::ZoneRef {
                                            zone: crate::v2::ir::ZoneKind::Graveyard,
                                            owner: crate::v2::ir::ZoneOwner::You,
                                        },
                                        false,
                                    )]
                                } else {
                                    drain_zones_with_top(ts, &mut among_flt, a_start, a_end)
                                };
                                if filter.owner.is_none() {
                                    filter.owner = among_flt.owner;
                                }
                                if filter.controller.is_none() {
                                    filter.controller = among_flt.controller;
                                }
                                filter.flags = filter.flags.union(among_flt.flags);
                                filter.predicates.extend(among_flt.predicates);
                                let mut mode = CastPermissionMode::PlayFromZone {
                                    top_only: zones.len() == 1 && zones[0].1,
                                    lands: false,
                                    spells: true,
                                };
                                parse_optional_by_alt_cost(ts, &mut mode, false);
                                let (spend_as_any_color, mana_source_filter) =
                                    match parse_and_spend_mana_as_any_color_for_spells(ts) {
                                        Some(src) => (true, src),
                                        None => (false, None),
                                    };
                                return Ok(StaticAbility::ZoneCastPermissionExt {
                                    player,
                                    filter: Some(filter),
                                    zones,
                                    mode,
                                    spend_as_any_color,
                                    mana_source_filter,
                                    on_cast_rider: None,
                                    condition,
                                });
                            }
                        }
                        if let Ok(zones) = try_parse(ts, parse_zone_list_with_top) {
                            let mut mode = CastPermissionMode::PlayFromZone {
                                top_only: zones.len() == 1 && zones[0].1,
                                lands: false,
                                spells: true,
                            };
                            parse_optional_by_alt_cost(ts, &mut mode, true);
                            let (spend_as_any_color, mana_source_filter) =
                                match parse_and_spend_mana_as_any_color_for_spells(ts) {
                                    Some(src) => (true, src),
                                    None => (false, None),
                                };
                            return Ok(emit_zone_cast_permission(
                                player,
                                Some(filter),
                                zones,
                                mode,
                                spend_as_any_color,
                                mana_source_filter,
                                condition,
                            ));
                        }
                    } else if !filter.zones.is_empty()
                        || filter
                            .predicates
                            .iter()
                            .any(|p| matches!(p, crate::v2::ir::FilterPredicate::AmongPriorCards))
                    {
                        let zones = if !filter.zones.is_empty() {
                            drain_zones_with_top(ts, &mut filter, zone_span.0, zone_span.1)
                        } else if let Some(zone) = extract_from_among_zone(&mut filter) {
                            vec![(
                                zone,
                                zone_slice_is_top_of_library(ts, zone, zone_span.0, zone_span.1),
                            )]
                        } else {
                            Vec::new()
                        };
                        if !zones.is_empty() {
                            if ts.eat_phrase(&["your", "opponents", "own"]) {
                                filter.owner = Some(crate::ast::ControllerRelation::Opponent);
                            }
                            {
                                let ccp = ts.checkpoint();
                                if ts.eat_word("with")
                                    && let Ok(kind) =
                                        try_parse(ts, crate::v2::filter::parse_counter_kind)
                                    && ts.eat_any_word(&["counter", "counters"])
                                    && ts.eat_any_phrase(&[&["on", "them"], &["on", "it"]])
                                {
                                    filter
                                        .predicates
                                        .push(crate::v2::ir::FilterPredicate::HasCounterKind(kind));
                                } else {
                                    ts.restore(ccp);
                                }
                            }
                            let mut mode = CastPermissionMode::PlayFromZone {
                                top_only: zones.len() == 1 && zones[0].1,
                                lands: false,
                                spells: true,
                            };
                            parse_optional_by_alt_cost(ts, &mut mode, true);
                            let (spend_as_any_color, mana_source_filter) =
                                match parse_and_spend_mana_as_any_color_for_spells(ts) {
                                    Some(src) => (true, src),
                                    None => (false, None),
                                };
                            return Ok(emit_zone_cast_permission(
                                player,
                                Some(filter),
                                zones,
                                mode,
                                spend_as_any_color,
                                mana_source_filter,
                                condition,
                            ));
                        }
                    }
                }
            }
            // `<player> can play only the first card of their program` (`The Grand Calcutron`)
            {
                let pcp = ts.checkpoint();
                if ts.eat_phrase(&["can", "play", "only", "the", "first", "card", "of"])
                    && ts.eat_any_phrase(&[&["their", "program"], &["your", "program"]])
                {
                    return Ok(wrap_optional_cond(
                        StaticAbility::CanPlayOnlyFirstCardOfProgram(player),
                        condition,
                    ));
                }
                ts.restore(pcp);
            }

            // `<player> may draw cards from anywhere in your/their library` (`Heart of a Duelist`)
            {
                let dcp = ts.checkpoint();
                if ts.eat_phrase(&["may", "draw", "cards", "from", "anywhere", "in"])
                    && let Ok(z) = try_parse(ts, parse_zone_ref)
                    && z.zone == crate::v2::ir::ZoneKind::Library
                {
                    return Ok(StaticAbility::PlayerRestriction {
                        player,
                        restriction: PlayerRestrictionKind::MayDrawFromAnywhereInLibrary,
                        condition,
                    });
                }
                ts.restore(dcp);
            }

            // `<player> may ignore the words "Activate only as a sorcery" while activating abilities` (`Terry Pin, Turboturtle`)
            {
                let icp = ts.checkpoint();
                if ts.eat_phrase(&["may", "ignore", "the", "words"])
                    && ts
                        .next_quoted()
                        .is_some_and(|q| q.eq_ignore_ascii_case("Activate only as a sorcery"))
                    && ts.eat_phrase(&["while", "activating", "abilities"])
                {
                    return Ok(StaticAbility::PlayerRestriction {
                        player,
                        restriction: PlayerRestrictionKind::IgnoreSorceryActivationRestriction,
                        condition,
                    });
                }
                ts.restore(icp);
            }

            // `<player> may begin the game with ~ in <zone>[. If you do, <effects>]` (`Buried Ogre`)
            {
                let bcp = ts.checkpoint();
                if ts.eat_any_phrase(&[
                    &["may", "begin", "the", "game", "with"],
                    &["may", "start", "the", "game", "with"],
                ]) && ts.eat_tilde()
                    && ts.eat_word("in")
                    && let Ok(zone) = try_parse(ts, parse_zone_ref)
                {
                    let mut rider = Vec::new();
                    let rcp = ts.checkpoint();
                    if ts.eat_period()
                        && ts.eat_phrase(&["if", "you", "do"])
                        && ts.eat_comma()
                        && let Ok(effs) = try_parse(ts, crate::v2::clause::parse_effect_sentence)
                    {
                        rider = effs;
                    } else {
                        ts.restore(rcp);
                    }
                    return Ok(wrap_optional_cond(
                        StaticAbility::PregameStartInZone { zone, rider },
                        condition,
                    ));
                }
                ts.restore(bcp);
            }

            // `<player> may tap ~ to increase the result of a die any player rolled by <N>` (`Snickering Squirrel`)
            {
                let scp = ts.checkpoint();
                if ts.eat_phrase(&["may", "tap"])
                    && matches!(try_parse(ts, parse_subject_ref), Ok(SubjectRef::SelfObject))
                    && ts.eat_phrase(&["to", "increase", "the", "result", "of", "a", "die"])
                    && let Ok(roller) = try_parse(ts, parse_player_ref)
                    && ts.eat_phrase(&["rolled", "by"])
                    && let Some(delta) = ts.next_number(false)
                {
                    return Ok(wrap_optional_cond(
                        StaticAbility::TapToModifyDieRoll { delta, roller },
                        condition,
                    ));
                }
                ts.restore(scp);
            }

            // `<player> can't cast ~ and plays with their hand revealed` (`X`)
            {
                let xcp = ts.checkpoint();
                if ts.eat_phrase(&["can't", "cast"])
                    && ts.eat_tilde()
                    && ts.eat_phrase(&["and", "plays", "with", "their", "hand", "revealed"])
                {
                    return Ok(StaticAbility::Compound(vec![
                        StaticAbility::PlayerRestriction {
                            player,
                            restriction: PlayerRestrictionKind::CantCastSelf,
                            condition: condition.clone(),
                        },
                        StaticAbility::PlayerRestriction {
                            player,
                            restriction: PlayerRestrictionKind::PlaysWithHandRevealed,
                            condition,
                        },
                    ]));
                }
                ts.restore(xcp);
            }
        }
        ts.restore(cp);
    }

    // Bare `Reveal ~ from your opening hand. If you do, [at the beginning of the/your first upkeep, | when each opponent casts their first spell of the game,] <effects>.`
    {
        let rcp = ts.checkpoint();
        if ts.eat_word("reveal")
            && ts.eat_tilde()
            && ts.eat_phrase(&["from", "your", "opening", "hand"])
        {
            let _ = ts.eat_period();
            if ts.eat_phrase(&["if", "you", "do"]) && ts.eat_comma() {
                if let Some(delayed) = parse_opening_hand_delayed_trigger(ts) {
                    return Ok(StaticAbility::RevealOpeningHand {
                        effect: vec![delayed],
                    });
                }
                if let Some(effs) = parse_opening_hand_sentences(ts) {
                    return Ok(StaticAbility::RevealOpeningHand { effect: effs });
                }
            }
        }
        ts.restore(rcp);
    }

    Err(ts.err("not a player-headed static ability"))
}

fn eat_power_up_ability_you_activate(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["power-up", "ability", "you", "activate"]) {
        eat_each_turn_suffix(ts);
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_pay_alt_keyword_cost_tail(
    ts: &mut TokenStream<'_>,
    alt_cost: Vec<crate::v2::ir::Cost>,
) -> Option<StaticAbility> {
    let cp = ts.checkpoint();
    // `<subj>'s (crew|saddle) cost`
    if let Ok(subj) = try_parse(ts, parse_subject_ref)
        && matches!(subj, SubjectRef::SelfObject | SubjectRef::Anaphora(_))
        && ts.eat_word("'s")
    {
        let kw = if ts.eat_word("crew") {
            Some(crate::v2::ir::KeywordKind::Crew)
        } else if ts.eat_word("saddle") {
            Some(crate::v2::ir::KeywordKind::Saddle)
        } else {
            None
        };
        if let Some(keyword) = kw
            && ts.eat_word("cost")
        {
            return Some(StaticAbility::PayAlternativeKeywordCost {
                subject: Some(subj),
                keyword: Some(keyword),
                category: None,
                first_each_turn: false,
                alt_cost,
            });
        }
    }
    ts.restore(cp);

    // `the power-up cost of the first power-up ability you activate [during each of your turns]`
    if ts.eat_phrase(&["the", "power-up", "cost", "of", "the", "first"])
        && eat_power_up_ability_you_activate(ts)
    {
        return Some(StaticAbility::PayAlternativeKeywordCost {
            subject: None,
            keyword: None,
            category: Some(crate::v2::ir::ActivationAbilityCategory::PowerUp),
            first_each_turn: true,
            alt_cost,
        });
    }
    ts.restore(cp);
    None
}

fn parse_color_word(ts: &mut TokenStream<'_>) -> Option<crate::ast::ColorMask> {
    let w = ts.peek_word()?;
    let c = crate::vocab::lookup_color(&w.to_ascii_lowercase())?;
    ts.next_word();
    Some(c)
}

fn eat_as_though_colorless_mana(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["as", "though", "it", "were", "colorless", "mana"])
}

fn eat_spend_other_mana_colorless_sentence(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_period()
        && matches!(try_parse(ts, parse_player_ref), Ok(PlayerRef::You))
        && ts.eat_phrase(&["may", "spend", "other", "mana", "only"])
        && eat_as_though_colorless_mana(ts)
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_if_you_do_rider(ts: &mut TokenStream<'_>) -> Option<Vec<crate::v2::ir::Effect>> {
    let cp = ts.checkpoint();
    if ts.eat_period()
        && ts.eat_phrase(&["if", "you", "do"])
        && ts.eat_comma()
        && let Ok(effs) = try_parse(ts, crate::v2::clause::parse_effect_sentence)
        && !effs.is_empty()
    {
        return Some(effs);
    }
    ts.restore(cp);
    None
}

fn parse_wave2_player_static(
    ts: &mut TokenStream<'_>,
    player: PlayerRef,
    condition: &Option<ConditionExpr>,
) -> Option<StaticAbility> {
    let cp = ts.checkpoint();

    // `You may spend <color> mana as though it were (mana of any color | <color2> mana)[. You may spend other mana only as though it were colorless mana.]`
    if player == PlayerRef::You
        && ts.eat_phrase(&["may", "spend"])
        && let Some(from) = parse_color_word(ts)
        && ts.eat_phrase(&["mana", "as", "though", "it", "were"])
    {
        let to_opt = if ts.eat_phrase(&["mana", "of", "any", "color"]) {
            Some(None)
        } else if let Some(c2) = parse_color_word(ts)
            && ts.eat_word("mana")
        {
            Some(Some(c2))
        } else {
            None
        };
        if let Some(to) = to_opt {
            let self_activations_only = eat_to_pay_self_activation_costs(ts);
            let first = StaticAbility::SpendColorAsColor {
                from,
                to,
                self_activations_only,
            };
            let res = if eat_spend_other_mana_colorless_sentence(ts) {
                let other = crate::ast::ColorMask(0b11111 & !from.0);
                StaticAbility::Compound(vec![
                    first,
                    StaticAbility::SpendColorAsColor {
                        from: other,
                        to: Some(crate::ast::ColorMask::EMPTY),
                        self_activations_only: false,
                    },
                ])
            } else {
                first
            };
            return Some(match condition.clone() {
                Some(c) => StaticAbility::Conditional {
                    condition: c,
                    inner: Box::new(res),
                },
                None => res,
            });
        }
    }
    ts.restore(cp);

    // `You may look at an additional <N> cards each time you (surveil|scry)`
    if player == PlayerRef::You
        && ts.eat_phrase(&["may", "look", "at", "an", "additional"])
        && let Some(extra) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
        && ts.eat_any_word(&["cards", "card"])
        && ts.eat_phrase(&["each", "time"])
        && matches!(try_parse(ts, parse_player_ref), Ok(PlayerRef::You))
    {
        let action = if ts.eat_word("surveil") {
            Some(crate::v2::ir::ScaledPlayerAction::Surveil)
        } else if ts.eat_word("scry") {
            Some(crate::v2::ir::ScaledPlayerAction::Scry)
        } else {
            None
        };
        if let Some(action) = action {
            return Some(StaticAbility::LookAdditionalCards { action, extra });
        }
    }
    ts.restore(cp);

    // `You may have ~ enter tapped. If you do, <effects>`
    if player == PlayerRef::You
        && ts.eat_phrase(&["may", "have"])
        && matches!(try_parse(ts, parse_subject_ref), Ok(SubjectRef::SelfObject))
        && ts.eat_phrase(&["enter", "tapped"])
        && let Some(rider) = parse_if_you_do_rider(ts)
    {
        return Some(StaticAbility::MayEnterTappedWithRider { rider });
    }
    ts.restore(cp);

    // `You may activate [the] loyalty abilities of <subj> twice each turn rather than [only] once`
    if player == PlayerRef::You && ts.eat_phrase(&["may", "activate"]) {
        let _ = ts.eat_word("the");
        if ts.eat_phrase(&["loyalty", "abilities", "of"])
            && let Ok(subj) = try_parse(ts, parse_subject_ref)
            && eat_twice_each_turn_rather_than_once(ts)
        {
            return Some(StaticAbility::ActivateLoyaltyTwiceEachTurn(Some(subj)));
        }
    }
    ts.restore(cp);

    // `You gain life rather than lose life from radiation`
    if player == PlayerRef::You
        && ts.eat_phrase(&[
            "gain",
            "life",
            "rather",
            "than",
            "lose",
            "life",
            "from",
            "radiation",
        ])
    {
        return Some(StaticAbility::GlobalFlag(
            StaticFlagKind::GainLifeFromRadiation,
        ));
    }
    ts.restore(cp);

    // `<player> must attack [you [or a planeswalker you control]] with at least one creature each combat if able`
    if ts.eat_phrase(&["must", "attack"]) {
        let target = parse_optional_attack_target_you(ts);
        if eat_with_at_least_one_creature_each_combat(ts) {
            return Some(StaticAbility::PlayerMustAttackWithAtLeastOne {
                player,
                filter: None,
                target: target.map(Box::new),
                condition: condition.clone(),
            });
        }
    }
    ts.restore(cp);

    // `You may activate ~'s abilities from your hand [any time you could cast an instant / any time you have priority]`
    if player == PlayerRef::You
        && ts.eat_phrase(&["may", "activate"])
        && let Ok(subject) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["'s", "abilities", "from"])
        && matches!(try_parse(ts, parse_zone_ref), Ok(z) if z.zone == crate::v2::ir::ZoneKind::Hand)
    {
        let _ = ts.eat_phrase(&["any", "time", "you", "could", "cast", "an", "instant"])
            || ts.eat_phrase(&["any", "time", "you", "have", "priority"])
            || ts.eat_phrase(&["any", "time"]);
        return Some(wrap_optional_cond(
            StaticAbility::ActivateFromHandAnyTime { subject },
            condition.clone(),
        ));
    }
    ts.restore(cp);

    // `You may discard <subj> any time you could cast an instant`
    if ts.eat_phrase(&["may", "discard"])
        && let Ok(subject) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["any", "time", "you", "could", "cast", "an", "instant"])
    {
        return Some(wrap_optional_cond(
            StaticAbility::DiscardAnyTimeAsInstant { player, subject },
            condition.clone(),
        ));
    }
    ts.restore(cp);

    // `You may activate exhaust abilities as though they haven't been activated`
    if player == PlayerRef::You
        && ts.eat_phrase(&["may", "activate", "exhaust", "abilities"])
        && eat_as_though_not_activated(ts)
    {
        return Some(wrap_optional_cond(
            StaticAbility::GlobalFlag(StaticFlagKind::ActivateExhaustAsThoughNotActivated),
            condition.clone(),
        ));
    }
    ts.restore(cp);

    // `You may plot <flt> from [the top of] <zone>`
    if player == PlayerRef::You && ts.eat_phrase(&["may", "plot"]) {
        let flt_start = ts.pos;
        if let Ok(mut filter) = try_parse(ts, parse_object_filter)
            && !filter.is_empty()
        {
            let flt_end = ts.pos;
            let zones = if ts.eat_word("from") {
                try_parse(ts, parse_zone_list_with_top).unwrap_or_default()
            } else if !filter.zones.is_empty() {
                drain_zones_with_top(ts, &mut filter, flt_start, flt_end)
            } else {
                Vec::new()
            };
            if !zones.is_empty() {
                return Some(wrap_optional_cond(
                    StaticAbility::CastFromZoneUsingKeyword {
                        filter: Some(filter),
                        zones,
                        keyword: crate::v2::ir::KeywordKind::Plot,
                    },
                    condition.clone(),
                ));
            }
        }
    }
    ts.restore(cp);

    None
}

fn eat_to_pay_self_activation_costs(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["to", "pay", "the", "activation", "costs", "of"])
        && ts.eat_tilde()
        && ts.eat_phrase(&["'s", "abilities"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_twice_each_turn_rather_than_once(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["twice", "each", "turn", "rather", "than"]) {
        let _ = ts.eat_word("only");
        if ts.eat_word("once") {
            return true;
        }
    }
    ts.restore(cp);
    false
}

fn parse_optional_attack_target_you(ts: &mut TokenStream<'_>) -> Option<SubjectRef> {
    let cp = ts.checkpoint();
    if matches!(try_parse(ts, parse_player_ref), Ok(PlayerRef::You)) {
        let pcp = ts.checkpoint();
        if ts.eat_phrase(&["or", "a", "planeswalker", "you", "control"]) {
            return Some(SubjectRef::Compound(vec![
                SubjectRef::Player(PlayerRef::You),
                SubjectRef::Group(Box::new(ObjectFilter {
                    any_types: crate::ast::CardTypeMask::PLANESWALKER,
                    controller: Some(crate::ast::ControllerRelation::You),
                    ..Default::default()
                })),
            ]));
        }
        ts.restore(pcp);
        return Some(SubjectRef::Player(PlayerRef::You));
    }
    ts.restore(cp);
    None
}

fn eat_with_at_least_one_creature_each_combat(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["with", "at", "least"])
        && ts.next_number(false) == Some(1)
        && ts.eat_phrase(&["creature", "each", "combat", "if", "able"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_as_though_not_activated(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["as", "though", "they", "haven't", "been", "activated"])
}

fn eat_as_though_any_color_mana(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_any_phrase(&[
        &["it", "were", "mana", "of", "any", "color"],
        &["it", "were", "mana", "of", "any", "type"],
    ])
}

fn eat_to_cast_those_spells(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_any_phrase(&[
        &["to", "cast", "those", "spells"],
        &["to", "cast", "that", "spell"],
        &["to", "cast", "them"],
    ])
}

fn parse_and_spend_mana_as_any_color_for_spells(
    ts: &mut TokenStream<'_>,
) -> Option<Option<ObjectFilter>> {
    let cp = ts.checkpoint();
    if ts.eat_comma()
        && ts.eat_word("and")
        && matches!(try_parse(ts, parse_player_ref), Ok(PlayerRef::You))
        && ts.eat_phrase(&["may", "spend", "mana"])
    {
        let mut source_filter = None;
        if ts.eat_word("from") {
            let fcp = ts.checkpoint();
            if let Ok(src) = try_parse(ts, parse_object_filter)
                && !src.is_empty()
            {
                source_filter = Some(src);
            } else {
                ts.restore(fcp);
            }
        }
        if ts.eat_phrase(&["as", "though"])
            && eat_as_though_any_color_mana(ts)
            && eat_to_cast_those_spells(ts)
        {
            return Some(source_filter);
        }
    }
    ts.restore(cp);
    None
}

fn parse_opening_hand_delayed_trigger(ts: &mut TokenStream<'_>) -> Option<crate::v2::ir::Effect> {
    let cp = ts.checkpoint();
    // `at the beginning of [your|the] first upkeep, <sentences>` (`Devourer of Destiny`)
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
            return Some(crate::v2::ir::Effect::DelayedTrigger {
                trigger: crate::v2::ir::DelayedTriggerKind::Step {
                    step: crate::ast::TurnStepAst::Upkeep,
                    owner,
                },
                body,
            });
        }
    }
    ts.restore(cp);
    // `when <player> casts their first spell of the game, <sentences>` (`Chancellor of the Annex`)
    if ts.eat_word("when")
        && let Ok(caster) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["casts", "their", "first", "spell", "of", "the", "game"])
        && ts.eat_comma()
        && let Some(body) = parse_opening_hand_sentences(ts)
    {
        return Some(crate::v2::ir::Effect::DelayedTrigger {
            trigger: crate::v2::ir::DelayedTriggerKind::Event(crate::v2::ir::TriggerSpec {
                events: vec![crate::v2::ir::TriggerEvent::PlayerCastsFirstSpellOfGame(
                    caster,
                )],
                intervening_if: None,
                trigger_time_cond: None,
            }),
            body,
        });
    }
    ts.restore(cp);
    None
}

fn extract_from_among_zone(filter: &mut ObjectFilter) -> Option<crate::v2::ir::ZoneRef> {
    use crate::v2::ir::{FilterFlags, FilterPredicate};
    if !filter
        .predicates
        .iter()
        .any(|p| matches!(p, FilterPredicate::AmongPriorCards))
    {
        return None;
    }
    let any_idx = filter.predicates.iter().position(|p| {
        matches!(
            p,
            FilterPredicate::AnyOf(branches)
                if branches.len() == 1 && !branches[0].zones.is_empty()
        )
    })?;
    let need_owner = filter.owner.is_none();
    let need_controller = filter.controller.is_none();
    let (zone, src_owner, src_controller, src_flags, extra_preds, remove_any) =
        if let FilterPredicate::AnyOf(branches) = &mut filter.predicates[any_idx] {
            let src = &mut branches[0];
            let zone = src.zones.pop()?;
            let src_owner = if need_owner { src.owner.take() } else { None };
            let src_controller = if need_controller {
                src.controller.take()
            } else {
                None
            };
            let src_flags = std::mem::replace(&mut src.flags, FilterFlags::EMPTY);
            let extra_preds = std::mem::take(&mut src.predicates);
            let was_any_card = std::mem::replace(&mut src.any_card, false);
            let remove_any = src.is_empty();
            src.any_card = was_any_card;
            (
                zone,
                src_owner,
                src_controller,
                src_flags,
                extra_preds,
                remove_any,
            )
        } else {
            return None;
        };
    if let Some(owner) = src_owner {
        filter.owner = Some(owner);
    }
    if let Some(controller) = src_controller {
        filter.controller = Some(controller);
    }
    filter.flags = filter.flags.union(src_flags);
    if remove_any {
        filter.predicates.remove(any_idx);
    }
    filter.predicates.extend(extra_preds);
    filter
        .predicates
        .retain(|p| !matches!(p, FilterPredicate::AmongPriorCards));
    Some(zone)
}

fn eat_must_draft_cards_at_random(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["and", "must", "draft"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && flt.any_card
        && (flt.flags.contains(crate::v2::ir::FilterFlags::AT_RANDOM)
            || ts.eat_phrase(&["at", "random"]))
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_cant_look_at_packs_must_draft_random(
    ts: &mut TokenStream<'_>,
    player: PlayerRef,
    condition: Option<ConditionExpr>,
) -> Option<StaticAbility> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["can't", "look", "at", "booster", "packs"])
        && eat_must_draft_cards_at_random(ts)
    {
        return Some(StaticAbility::RuleRestriction {
            subject: Some(SubjectRef::Player(player)),
            rule: RuleRestrictionKind::CantLookAtPacksMustDraftRandom,
            condition,
        });
    }
    ts.restore(cp);
    None
}

fn parse_divided_among_defending_and_creatures(ts: &mut TokenStream<'_>) -> Option<ObjectFilter> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["divided", "as", "you", "choose", "among"])
        && matches!(
            try_parse(ts, parse_player_ref),
            Ok(PlayerRef::DefendingPlayer)
        )
        && ts.eat_phrase(&["and/or", "any", "number", "of"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && !flt.is_empty()
    {
        return Some(flt);
    }
    ts.restore(cp);
    None
}

fn parse_assign_combat_damage_flexible(ts: &mut TokenStream<'_>) -> Option<StaticAbility> {
    let cp = ts.checkpoint();
    // `may assign <subj>'s combat damage divided as you choose among defending player and/or any number of <creatures>` (`Butcher Orgg`)
    if ts.eat_phrase(&["may", "assign"])
        && let Ok(subject) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["'s", "combat", "damage"])
        && let Some(flt) = parse_divided_among_defending_and_creatures(ts)
    {
        return Some(StaticAbility::AssignCombatDamageFlexible {
            subject,
            target_filter: Box::new(flt),
            divided_among_defending_and_creatures: true,
            single_defending_creature: false,
        });
    }
    ts.restore(cp);
    // `may have <subj> assign its combat damage to <creature_flt>` (`Cunning Giant`)
    if ts.eat_phrase(&["may", "have"])
        && let Ok(subject) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["assign", "its", "combat", "damage", "to"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && !flt.is_empty()
    {
        return Some(StaticAbility::AssignCombatDamageFlexible {
            subject,
            target_filter: Box::new(flt),
            divided_among_defending_and_creatures: false,
            single_defending_creature: true,
        });
    }
    ts.restore(cp);
    None
}

fn parse_player_who_drafted_named(ts: &mut TokenStream<'_>) -> Option<String> {
    let cp = ts.checkpoint();
    if matches!(
        try_parse(ts, parse_player_ref),
        Ok(PlayerRef::AnyPlayer | PlayerRef::EachPlayer)
    ) && ts.eat_phrase(&["who", "drafted"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && flt.any_card
    {
        if let Some(name) = flt.predicates.into_iter().find_map(|p| match p {
            crate::v2::ir::FilterPredicate::Named(n) => Some(n),
            _ => None,
        }) {
            return Some(name);
        }
        if ts.eat_word("named")
            && let Some(name) = super::cond_ext::parse_card_name_words(ts)
        {
            return Some(name);
        }
    }
    ts.restore(cp);
    None
}

fn parse_pass_last_card_to_drafter(
    ts: &mut TokenStream<'_>,
    player: PlayerRef,
) -> Option<StaticAbility> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["passes", "the", "last"])
        && let Ok(card_flt) = try_parse(ts, parse_object_filter)
        && card_flt.any_card
        && ((card_flt
            .zones
            .iter()
            .any(|z| z.zone == crate::v2::ir::ZoneKind::BoosterPack)
            && ts.eat_word("to"))
            || ts.eat_phrase(&["from", "each", "booster", "pack", "to"]))
        && let Some(name) = parse_player_who_drafted_named(ts)
    {
        return Some(StaticAbility::DraftPhaseRule {
            timing: crate::v2::ir::DraftTiming::PassLastCardToDrafter(name),
            body: vec![crate::v2::ir::Effect::ZoneOp {
                actor: player,
                op: crate::v2::ir::ZoneOpKind::Move,
                subject: SubjectRef::Group(Box::new(card_flt)),
                from: vec![crate::v2::ir::ZoneRef {
                    zone: crate::v2::ir::ZoneKind::BoosterPack,
                    owner: crate::v2::ir::ZoneOwner::Default,
                }],
                to: Some(crate::v2::ir::ZoneDest {
                    zone: crate::v2::ir::ZoneKind::DraftPool,
                    owner: crate::v2::ir::ZoneOwner::ThatPlayer,
                    library_position: None,
                    library_order: None,
                    under_control: None,
                }),
                modifiers: crate::v2::ir::EntryModifiers::default(),
                except: None,
                count: Some(crate::v2::ir::CountSpec {
                    count: crate::v2::ir::ValueExpr::Const(1),
                    up_to: false,
                    any_number: false,
                }),
            }],
        });
    }
    ts.restore(cp);
    None
}

fn eat_catch_exile_immediately_tail(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_period()
        && ts.eat_word("if")
        && matches!(try_parse(ts, parse_player_ref), Ok(PlayerRef::AnyOpponent))
        && ts.eat_phrase(&["catches", "you", "right", "away"])
        && ts.eat_comma()
        && matches!(try_parse(ts, parse_player_ref), Ok(PlayerRef::ThatPlayer))
        && ts.eat_phrase(&["may", "exile"])
        && ts.eat_tilde()
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_forehead_visibility_tail(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_any_phrase(&[
        &["held", "against", "their", "forehead"],
        &["held", "against", "their", "foreheads"],
    ]) && ts.eat_comma()
        && ts.eat_phrase(&["revealed", "to"])
        && matches!(
            try_parse(ts, parse_player_ref),
            Ok(PlayerRef::EachOtherPlayer)
        )
    {
        return true;
    }
    ts.restore(cp);
    false
}
