//! Compositional `for each ...` / `for every ...` [`ValueExpr`] parser for `v2`.

use crate::ast::{CompareOp, PlayerStatKind, Rounding};
use crate::v2::filter::{
    parse_counter_kind, parse_object_filter, parse_one_proper_card_name, parse_player_ref,
    parse_sticker_kind, parse_sticker_predicate_tail, parse_subject_ref, parse_zone_ref,
};
use crate::v2::ir::{
    AnaphoraRef, ConditionExpr, CounterKind, FilterFlags, FilterPredicate, ManaSymbol,
    ObjectFilter, PlayerConditionKind, PlayerRef, PriorActionKind, SubjectRef, TurnEventKind,
    ValueExpr, VisibleSeatItem, ZoneKind, ZoneOwner, ZoneRef,
};
use crate::v2::lexer::TokenKind;
use crate::v2::parser::{PResult, TokenStream, try_parse};

use super::{
    eat_counted_filter_tails, eat_domain_lands_player, eat_subtype_category_word, eat_table,
    eat_turn_event_actor, parse_cards_put_into_graveyard_this_turn, parse_coins_heads_count,
    parse_color_chroma, parse_counted_filter_value_tail, parse_counters_put_this_turn,
    parse_creatures_left_bf_this_turn, parse_distinct_counter_kinds,
    parse_graveyard_with_condition, parse_keyword_numeric_value, parse_mana_colors_spent_this_way,
    parse_mana_spent_on_x, parse_matching_chosen_colors, parse_modes_chosen_count,
    parse_player_whose_condition, parse_ring_tempted_count, parse_times_attacked_this_turn,
    parse_times_descended, parse_unspent_mana_count, parse_votes_count, player_stat, turn_event,
};

/// Parse the expression following `for each ` or `for every ` into a typed [`ValueExpr`].
pub fn parse_for_each_expr(ts: &mut TokenStream<'_>) -> PResult<ValueExpr> {
    // `for every <N> [different] <subtype_kind> types among <filter>` -> Div { expr: DistinctSubtypesAmong, denom: N, rounding: Down }
    // `for every <N> <filter>` -> Div { expr: Count(flt), denom: N, rounding: Down }
    if ts.eat_phrase(&["for", "every"]) {
        let denom = ts
            .next_number(false)
            .ok_or_else(|| ts.err("expected divisor after `for every`"))?;
        {
            let st_cp = ts.checkpoint();
            let _ = ts.eat_word("different");
            if let Some(category) = eat_subtype_category_word(ts)
                && (ts.eat_phrase(&["types", "among"]) || ts.eat_phrase(&["type", "among"]))
                && let Ok(flt) = try_parse(ts, parse_object_filter)
            {
                return Ok(ValueExpr::Div {
                    expr: Box::new(ValueExpr::DistinctSubtypesAmong {
                        filter: Box::new(flt),
                        category,
                    }),
                    denom,
                    rounding: Rounding::Down,
                });
            }
            ts.restore(st_cp);
        }
        let flt = parse_object_filter(ts)?;
        return Ok(ValueExpr::Div {
            expr: Box::new(ValueExpr::Count(Box::new(flt))),
            denom,
            rounding: Rounding::Down,
        });
    }

    if !ts.eat_phrase(&["for", "each"]) {
        return Err(ts.err("expected `for each` or `for every`"));
    }

    let mut lhs = parse_for_each_atom(ts)?;
    loop {
        let acp = ts.checkpoint();
        if ts.eat_any_phrase(&[&["and", "each"], &["and", "for", "each"]])
            && let Ok(rhs) = try_parse(ts, parse_for_each_atom)
        {
            lhs = ValueExpr::Add(Box::new(lhs), Box::new(rhs));
            continue;
        }
        ts.restore(acp);
        break;
    }
    Ok(lhs)
}

fn parse_for_each_atom(ts: &mut TokenStream<'_>) -> PResult<ValueExpr> {
    // `word in <subj>'s name` (`Bosom Buddy`: `for each word in that spell's name`)
    {
        let wcp = ts.checkpoint();
        if ts.eat_phrase(&["word", "in"]) {
            if ts.eat_phrase(&["that", "spell's", "name"]) {
                return Ok(ValueExpr::WordsInName(Box::new(SubjectRef::Anaphora(
                    crate::v2::ir::AnaphoraRef::ThatSpell,
                ))));
            }
            if ts.eat_phrase(&["that", "card's", "name"]) {
                return Ok(ValueExpr::WordsInName(Box::new(SubjectRef::Anaphora(
                    crate::v2::ir::AnaphoraRef::ThatCard,
                ))));
            }
            if ts.eat_phrase(&["its", "name"]) {
                return Ok(ValueExpr::WordsInName(Box::new(SubjectRef::Anaphora(
                    crate::v2::ir::AnaphoraRef::It,
                ))));
            }
            if let Ok(subj) = try_parse(ts, parse_subject_ref)
                && ts.eat_word("'s")
                && ts.eat_word("name")
            {
                return Ok(ValueExpr::WordsInName(Box::new(subj)));
            }
        }
        ts.restore(wcp);
    }

    // `<Faction Name> watermark among <flt>` (`Druid of the Sacred Beaker`)
    {
        let wcp = ts.checkpoint();
        let mut parts = Vec::new();
        while parts.len() < 6 {
            if ts
                .peek_word()
                .is_some_and(|w| w.eq_ignore_ascii_case("watermark"))
            {
                break;
            }
            if let Some(w) = ts.peek_word() {
                let first_upper = w.chars().next().is_some_and(|c| c.is_ascii_uppercase());
                if first_upper
                    || (!parts.is_empty()
                        && (w.eq_ignore_ascii_case("of") || w.eq_ignore_ascii_case("the")))
                {
                    parts.push(w.to_string());
                    ts.next_tok();
                    continue;
                }
            }
            break;
        }
        if !parts.is_empty()
            && ts.eat_phrase(&["watermark", "among"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && !flt.is_empty()
        {
            return Ok(ValueExpr::CountWatermarks {
                watermark: crate::v2::ir::WatermarkSpec::Named(parts.join(" ")),
                filter: Box::new(flt),
            });
        }
        ts.restore(wcp);
    }

    // `different expansion symbol among <flt>` (`Symbol Status`)
    {
        let ecp = ts.checkpoint();
        if ts.eat_phrase(&["different", "expansion", "symbol", "among"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && !flt.is_empty()
        {
            return Ok(ValueExpr::DistinctExpansionSymbols(Box::new(flt)));
        }
        ts.restore(ecp);
    }
    // `creature in that band` (`Chatzuk, Mighty Guitarist`)
    if ts.eat_phrase(&["creature", "in", "that", "band"]) {
        return Ok(ValueExpr::CountInThatBand);
    }
    // `line of flavor text <subj> has` (`Meet and Greet "Sisay"`)
    {
        let fcp = ts.checkpoint();
        if ts.eat_phrase(&["line", "of", "flavor", "text"])
            && let Ok(subj) = try_parse(ts, parse_subject_ref)
            && ts.eat_any_word(&["has", "have"])
        {
            return Ok(ValueExpr::LinesOfFlavorText(Box::new(subj)));
        }
        ts.restore(fcp);
    }
    // `unique vowel in (the creature's|that creature's|its) name` (`Disemvowel`)
    {
        let vcp = ts.checkpoint();
        if ts.eat_phrase(&["unique", "vowel", "in"]) {
            let subj = if ts.eat_any_phrase(&[&["the", "creature's"], &["that", "creature's"]]) {
                Some(SubjectRef::Anaphora(AnaphoraRef::ThatCreature))
            } else if ts.eat_word("its") {
                Some(SubjectRef::Anaphora(AnaphoraRef::It))
            } else {
                None
            };
            if let Some(s) = subj
                && ts.eat_word("name")
            {
                return Ok(ValueExpr::UniqueVowelsInName(Box::new(s)));
            }
        }
        ts.restore(vcp);
    }

    // `crime <player> [has/have] committed this turn` (e.g. "for each crime that player committed this turn")
    {
        let cp = ts.checkpoint();
        if ts.eat_word("crime")
            && let Some(p) = eat_turn_event_actor(ts)
            && ts.eat_phrase(&["committed", "this", "turn"])
        {
            return Ok(ValueExpr::CrimesCommittedThisTurn(p));
        }
        ts.restore(cp);
    }
    // `spell <player> [have/has] cast [from anywhere other than <poss> hand] this turn [other than the first]`
    {
        let cp = ts.checkpoint();
        if ts.eat_word("spell") {
            let player = eat_turn_event_actor(ts);
            if ts.eat_word("cast") {
                if let Some(p) = player
                    && ts.eat_phrase(&["from", "anywhere", "other", "than"])
                    && let Ok(hand_zone) = try_parse(ts, parse_zone_ref)
                    && hand_zone.zone == ZoneKind::Hand
                    && ts.eat_phrase(&["this", "turn"])
                {
                    return Ok(ValueExpr::SpellsCastOutsideHandThisTurn(p));
                }
                if ts.eat_phrase(&["this", "turn"]) {
                    if let Some(p) = player {
                        let ocp = ts.checkpoint();
                        if ts.eat_phrase(&["from", "anywhere", "other", "than"])
                            && let Ok(hand_zone) = try_parse(ts, parse_zone_ref)
                            && hand_zone.zone == ZoneKind::Hand
                        {
                            return Ok(ValueExpr::SpellsCastOutsideHandThisTurn(p));
                        }
                        ts.restore(ocp);
                    }
                    let exclude_first = ts.eat_phrase(&["other", "than", "the", "first"]);
                    return Ok(ValueExpr::EventCountThisTurn {
                        event: TurnEventKind::SpellCast,
                        player,
                        exclude_first,
                    });
                }
            }
        }
        ts.restore(cp);
    }

    // `mana from <filter> [that was] spent to (cast <subj> | activate this ability)`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["mana", "from"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
        {
            let _ = ts.eat_phrase(&["that", "was"]);
            if (ts.eat_phrase(&["spent", "to", "cast"])
                && (ts.eat_tilde()
                    || ts.eat_phrase(&["this", "spell"])
                    || ts.eat_word("it")
                    || ts.eat_word("them")))
                || ts.eat_phrase(&["spent", "to", "activate", "this", "ability"])
            {
                return Ok(ValueExpr::ManaSpentFromFilter(Box::new(flt)));
            }
        }
        ts.restore(cp);
    }

    if ts.eat_phrase(&["dilemma", "you've", "faced", "this", "turn"]) {
        return Ok(ValueExpr::DilemmasFacedThisTurn);
    }

    if ts.eat_any_phrase(&[
        &["spell", "or", "ability", "countered", "this", "way"],
        &["spell", "countered", "this", "way"],
        &["ability", "countered", "this", "way"],
    ]) {
        return Ok(ValueExpr::PriorActionCount(
            PriorActionKind::CounteredThisWay,
        ));
    }

    if let Some(val) = parse_unspent_mana_count(ts) {
        return Ok(val);
    }

    // `[previous] time <player> cast your/their/a commander or ~ / it's been cast from the command zone this game`
    if let Some(val) = super::parse_commander_cast_count(ts, "time") {
        return Ok(val);
    }
    if let Some(val) = parse_times_descended(ts, "time") {
        return Ok(val);
    }
    if let Some(val) = parse_modes_chosen_count(ts, "time") {
        return Ok(val);
    }
    if let Some(val) = parse_ring_tempted_count(ts, "time") {
        return Ok(val);
    }
    if let Some(val) = parse_times_attacked_this_turn(ts, "time") {
        return Ok(val);
    }
    if let Some(val) = parse_matching_chosen_colors(ts, &["of", "the", "chosen", "colors"]) {
        return Ok(val);
    }
    if let Some(val) = parse_keyword_numeric_value(ts, "point") {
        return Ok(val);
    }
    if ts.eat_phrase(&["different", "result"]) {
        return Ok(ValueExpr::DieRollDistinctResults);
    }
    if ts.eat_any_phrase(&[
        &["unique", "vowel", "on", "that", "name", "sticker"],
        &["unique", "vowel", "on", "that", "sticker"],
    ]) {
        return Ok(ValueExpr::UniqueVowelsOnSticker);
    }
    if ts.eat_phrase(&["even", "result"]) {
        return Ok(ValueExpr::DieRollMatchingCount {
            parity_even: Some(true),
            exact: None,
        });
    }
    if ts.eat_phrase(&["odd", "result"]) {
        return Ok(ValueExpr::DieRollMatchingCount {
            parity_even: Some(false),
            exact: None,
        });
    }
    {
        let rcp = ts.checkpoint();
        if ts.eat_phrase(&["result", "of"])
            && let Some(n) = ts.next_number(false)
            && let Ok(val) = u8::try_from(n)
        {
            return Ok(ValueExpr::DieRollMatchingCount {
                parity_even: None,
                exact: Some(val),
            });
        }
        ts.restore(rcp);
    }
    if ts.eat_phrase(&["creature", "chosen", "before", "it"]) {
        return Ok(ValueExpr::CreaturesChosenBeforeIt);
    }
    {
        let acp = ts.checkpoint();
        if ts.eat_word("additional")
            && let Some(cost) = ts.eat_mana_cost()
            && ts.eat_phrase(&["you", "paid"])
        {
            return Ok(ValueExpr::AdditionalCostPaidCount(cost));
        }
        ts.restore(acp);
    }
    {
        let rcp = ts.checkpoint();
        if ts.eat_word("time")
            && let Ok(subj) = try_parse(ts, parse_subject_ref)
            && ts.eat_phrase(&["regenerated", "this", "turn"])
        {
            return Ok(ValueExpr::TimesRegeneratedThisTurn(Box::new(subj)));
        }
        ts.restore(rcp);
    }
    {
        let ncp = ts.checkpoint();
        if ts.eat_phrase(&["creature", "type", "noted", "for"]) {
            if ts.eat_any_phrase(&[&["cards", "named"], &["a", "card", "named"]])
                && let Some(name) = parse_one_proper_card_name(ts)
                && !name.is_empty()
            {
                return Ok(ValueExpr::NotedTypesCount {
                    card_name: Some(name),
                    subject: None,
                });
            }
            if let Ok(subj) = try_parse(ts, parse_subject_ref) {
                let named_opt = match &subj {
                    SubjectRef::Group(flt) => flt.predicates.iter().find_map(|p| match p {
                        FilterPredicate::Named(n) if !n.is_empty() => Some(n.clone()),
                        _ => None,
                    }),
                    SubjectRef::TargetObject { filter, .. } => {
                        filter.predicates.iter().find_map(|p| match p {
                            FilterPredicate::Named(n) if !n.is_empty() => Some(n.clone()),
                            _ => None,
                        })
                    }
                    _ => None,
                };
                if let Some(name) = named_opt {
                    return Ok(ValueExpr::NotedTypesCount {
                        card_name: Some(name),
                        subject: Some(Box::new(subj)),
                    });
                }
            }
        }
        ts.restore(ncp);
    }
    {
        let scp = ts.checkpoint();
        let kind = parse_sticker_kind(ts);
        if ts.eat_word("sticker")
            && ts.eat_word("on")
            && let Ok(subj) = try_parse(ts, parse_subject_ref)
        {
            let pred = parse_sticker_predicate_tail(ts, kind);
            return Ok(ValueExpr::Count(Box::new(ObjectFilter {
                predicates: vec![FilterPredicate::TargetsSubject(Box::new(subj)), pred],
                ..Default::default()
            })));
        }
        ts.restore(scp);
    }
    if ts.eat_phrase(&["mana", "spent", "to", "cast"]) && (ts.eat_tilde() || ts.eat_word("it")) {
        return Ok(ValueExpr::ManaPaidThisWay);
    }
    if ts.eat_phrase(&["different", "mana", "value", "among", "cards", "in"])
        && let Ok(zref) = try_parse(ts, parse_zone_ref)
    {
        return Ok(ValueExpr::DistinctManaValues(zref));
    }
    {
        let mv_cp = ts.checkpoint();
        if ts.eat_phrase(&["different", "mana", "value", "among"])
            && let Ok(mut flt) = try_parse(ts, parse_object_filter)
        {
            flt.predicates
                .push(crate::v2::ir::FilterPredicate::SharesPropertyWith {
                    property: crate::v2::ir::SharedProperty::ManaValue,
                    reference: Box::new(SubjectRef::Each(Box::default())),
                    negated: true,
                });
            return Ok(ValueExpr::Count(Box::new(flt)));
        }
        ts.restore(mv_cp);
    }
    {
        let mc_cp = ts.checkpoint();
        if ts.eat_phrase(&["different", "mana", "cost", "among"])
            && let Ok(mut flt) = try_parse(ts, parse_object_filter)
        {
            if flt.zones.is_empty() {
                let zcp = ts.checkpoint();
                if ts.eat_word("in")
                    && let Ok(zref) = try_parse(ts, parse_zone_ref)
                {
                    flt.zones.push(zref);
                } else {
                    ts.restore(zcp);
                }
            }
            return Ok(ValueExpr::DistinctManaCostsAmong(Box::new(flt)));
        }
        ts.restore(mc_cp);
    }
    {
        let dp_cp = ts.checkpoint();
        if ts.eat_phrase(&["different", "power", "among"])
            && let Ok(mut flt) = try_parse(ts, parse_object_filter)
        {
            flt.flags = flt.flags.union(FilterFlags::DIFFERENT_POWERS);
            return Ok(ValueExpr::Count(Box::new(flt)));
        }
        ts.restore(dp_cp);
    }
    {
        let sct_cp = ts.checkpoint();
        if ts.eat_phrase(&["card", "type"])
            && (ts.eat_phrase(&["they", "share", "with"])
                || ts.eat_phrase(&["it", "shares", "with"]))
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && flt.flags.contains(FilterFlags::EXILED_WITH_SELF)
        {
            return Ok(ValueExpr::SharedCardTypesWithExiledBySelf);
        }
        ts.restore(sct_cp);
    }
    {
        let dcp = ts.checkpoint();
        let _ = ts.eat_word("different");
        if ts.eat_phrase(&["card", "type", "among"]) {
            if ts.eat_word("them") {
                return Ok(ValueExpr::DistinctCardTypesAmong(Box::new(ObjectFilter {
                    any_card: true,
                    predicates: vec![FilterPredicate::AmongPriorCards],
                    ..Default::default()
                })));
            }
            let had_those = ts.eat_any_word(&["those", "these"]);
            if !had_those {
                let _ = ts.eat_word("the");
            }
            if let Ok(mut flt) = try_parse(ts, parse_object_filter) {
                let sac_cp = ts.checkpoint();
                if let Some(player) = eat_turn_event_actor(ts)
                    && ts.eat_phrase(&["sacrificed", "this", "turn"])
                {
                    return Ok(ValueExpr::DistinctCardTypesSacrificedThisTurn {
                        player,
                        filter: Some(Box::new(flt)),
                    });
                }
                ts.restore(sac_cp);
                if had_those {
                    flt.predicates.push(FilterPredicate::AmongPriorCards);
                }
                eat_counted_filter_tails(ts, &mut flt);
                return Ok(ValueExpr::DistinctCardTypesAmong(Box::new(flt)));
            }
        }
        ts.restore(dcp);
    }
    {
        let ccp = ts.checkpoint();
        if ts.eat_phrase(&["color", "of"])
            && let Ok(subj) = try_parse(ts, parse_subject_ref)
        {
            return Ok(ValueExpr::ColorCount(Box::new(subj)));
        }
        ts.restore(ccp);
    }
    {
        let ccp = ts.checkpoint();
        if ts.eat_word("counter") {
            if ts.eat_word("on")
                && let Ok(subject) = try_parse(ts, parse_subject_ref)
            {
                return Ok(ValueExpr::CounterCount {
                    subject: Box::new(subject),
                    kind: CounterKind::Any,
                });
            }
            if ts.eat_word("among") {
                if ts.eat_phrase(&["players", "and", "permanents"])
                    || ts.eat_phrase(&["permanents", "and", "players"])
                {
                    return Ok(ValueExpr::Add(
                        Box::new(ValueExpr::CounterCount {
                            subject: Box::new(SubjectRef::Player(PlayerRef::EachPlayer)),
                            kind: CounterKind::Any,
                        }),
                        Box::new(ValueExpr::CounterCount {
                            subject: Box::new(SubjectRef::All(Box::new(ObjectFilter {
                                any_permanent: true,
                                ..Default::default()
                            }))),
                            kind: CounterKind::Any,
                        }),
                    ));
                }
                if let Ok(flt) = try_parse(ts, parse_object_filter) {
                    return Ok(ValueExpr::CounterCount {
                        subject: Box::new(SubjectRef::All(Box::new(flt))),
                        kind: CounterKind::Any,
                    });
                }
            }
            if let Some(val) = parse_counters_put_this_turn(ts, CounterKind::Any) {
                return Ok(val);
            }
        }
        ts.restore(ccp);
    }

    // `target beyond the first` / `target` / `color of mana spent to cast ~` / `opponent you have` / `of its colors` / `card in your hand`
    if ts.eat_phrase(&["target", "beyond", "the", "first"]) {
        return Ok(ValueExpr::TargetsBeyondFirst);
    }
    {
        let tcp = ts.checkpoint();
        if ts.eat_word("target") {
            if ts.eat_phrase(&["it", "has"]) || ts.eat_phrase(&["that", "spell", "has"]) {
                return Ok(ValueExpr::TargetCount);
            }
            let at_boundary = ts.is_eof()
                || matches!(
                    ts.peek().map(|t| &t.kind),
                    Some(TokenKind::Period | TokenKind::Comma | TokenKind::Semicolon)
                )
                || ts.peek_word().is_some_and(|w| {
                    matches!(
                        w.to_ascii_lowercase().as_str(),
                        "and" | "or" | "if" | "until" | "during" | "this" | "instead"
                    )
                });
            if at_boundary {
                return Ok(ValueExpr::TargetCount);
            }
        }
        ts.restore(tcp);
    }
    if ts.eat_phrase(&["color", "of", "mana", "spent", "to", "cast"])
        && (ts.eat_tilde() || ts.eat_word("it") || ts.eat_phrase(&["that", "spell"]))
    {
        return Ok(ValueExpr::ColorsOfManaSpent);
    }
    if ts.eat_phrase(&["creature", "in", "your", "party"]) {
        return Ok(ValueExpr::PartySize(PlayerRef::You));
    }
    {
        let kcp = ts.checkpoint();
        if ts.eat_word("time")
            && (ts.eat_tilde() || ts.eat_word("it"))
            && ts.eat_phrase(&["was", "kicked"])
        {
            return Ok(ValueExpr::TimesKicked);
        }
        ts.restore(kcp);
    }
    {
        let dcp = ts.checkpoint();
        if ts.eat_phrase(&["basic", "land", "type"])
            && let Some(player) = eat_domain_lands_player(ts)
        {
            return Ok(ValueExpr::DomainCount(player));
        }
        ts.restore(dcp);
    }
    if ts.eat_phrase(&["attraction", "you've", "visited", "this", "turn"]) {
        return Ok(ValueExpr::VisitedAttractionsThisTurn);
    }
    if let Some(val) = parse_color_chroma(ts, "symbol") {
        return Ok(val);
    }
    // `[differently named] dungeon <player> completed [this game]`
    {
        let dg_cp = ts.checkpoint();
        let distinct = ts.eat_phrase(&["differently", "named"]);
        if ts.eat_word("dungeon")
            && let Some(player) = eat_turn_event_actor(ts)
            && ts.eat_word("completed")
        {
            let _ = ts.eat_phrase(&["this", "game"]);
            return Ok(ValueExpr::DungeonsCompleted { player, distinct });
        }
        ts.restore(dg_cp);
    }
    // `supertype, card type, and subtype <subject> has`
    {
        let tt_cp = ts.checkpoint();
        if ts.eat_word("supertype")
            && ts.eat_comma()
            && ts.eat_phrase(&["card", "type"])
            && ts.eat_comma()
            && ts.eat_phrase(&["and", "subtype"])
            && let Ok(subj) = try_parse(ts, parse_subject_ref)
            && ts.eat_any_word(&["has", "have"])
        {
            return Ok(ValueExpr::TotalTypesAndSubtypes(Box::new(subj)));
        }
        ts.restore(tt_cp);
    }
    // `[different] <subtype_kind> type among <filter>`
    {
        let st_cp = ts.checkpoint();
        let _ = ts.eat_word("different");
        if let Some(category) = eat_subtype_category_word(ts)
            && ts.eat_phrase(&["type", "among"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
        {
            return Ok(ValueExpr::DistinctSubtypesAmong {
                filter: Box::new(flt),
                category,
            });
        }
        ts.restore(st_cp);
    }
    if ts.eat_phrase(&["opponent", "you", "have"]) {
        return Ok(ValueExpr::OpponentsCount);
    }
    if ts.eat_any_phrase(&[
        &["of", "those", "cards", "that", "are", "still", "exiled"],
        &["of", "those", "cards", "that", "remain", "exiled"],
        &["of", "them", "that", "are", "still", "exiled"],
        &["of", "them", "that", "remain", "exiled"],
    ]) {
        return Ok(ValueExpr::Count(Box::new(ObjectFilter {
            any_card: true,
            zones: vec![ZoneRef {
                zone: ZoneKind::Exile,
                owner: ZoneOwner::Any,
            }],
            predicates: vec![
                FilterPredicate::AmongPriorCards,
                FilterPredicate::AffectedByPriorAction(PriorActionKind::ExiledThisWay),
            ],
            ..Default::default()
        })));
    }
    if ts.eat_any_phrase(&[
        &["of", "those", "creatures"],
        &["of", "the", "creatures"],
        &["of", "those", "permanents"],
        &["of", "those", "cards"],
        &["of", "them"],
    ]) {
        return Ok(ValueExpr::PriorActionCount(PriorActionKind::ThatMany));
    }
    if let Some(val) = parse_mana_colors_spent_this_way(ts) {
        return Ok(val);
    }
    {
        let mcp = ts.checkpoint();
        if let Some(sym) = ts.next_mana() {
            if let Some(val) = parse_mana_spent_on_x(ts, &sym) {
                return Ok(val);
            }
            if sym == ManaSymbol::Energy {
                if ts.eat_phrase(&["paid", "this", "way"]) {
                    return Ok(ValueExpr::PriorActionCount(
                        PriorActionKind::EnergyPaidThisWay,
                    ));
                }
                if let Some(player) = eat_turn_event_actor(ts) {
                    let paid_lost = if ts.eat_any_phrase(&[
                        &["paid", "or", "lost", "this", "turn"],
                        &["lost", "or", "paid", "this", "turn"],
                    ]) {
                        Some((true, true))
                    } else if ts.eat_phrase(&["paid", "this", "turn"]) {
                        Some((true, false))
                    } else if ts.eat_phrase(&["lost", "this", "turn"]) {
                        Some((false, true))
                    } else {
                        None
                    };
                    if let Some((paid, lost)) = paid_lost {
                        return Ok(ValueExpr::EnergyTurnCount { player, paid, lost });
                    }
                }
            }
            if sym == ManaSymbol::Snow
                && ts.eat_phrase(&["spent", "to", "cast"])
                && (ts.eat_tilde() || ts.eat_word("it"))
            {
                return Ok(ValueExpr::SnowManaSpent);
            }
        }
        ts.restore(mcp);
    }
    // `<mana_cost> spent to cast (it|~|this spell|that spell)`
    {
        let mg_cp = ts.checkpoint();
        if let Some(cost) = ts.eat_mana_cost()
            && ts.eat_phrase(&["spent", "to", "cast"])
            && (ts.eat_tilde()
                || ts.eat_word("it")
                || ts.eat_phrase(&["this", "spell"])
                || ts.eat_phrase(&["that", "spell"]))
        {
            return Ok(ValueExpr::ManaGroupSpentToCast(cost));
        }
        ts.restore(mg_cp);
    }
    if ts.eat_any_phrase(&[
        &["of", "the", "exiled", "cards"],
        &["card", "exiled", "this", "way"],
    ]) {
        return Ok(ValueExpr::PriorActionCount(PriorActionKind::ExiledThisWay));
    }
    if ts.eat_phrase(&["card", "looked", "at", "while", "scrying", "this", "way"]) {
        return Ok(ValueExpr::PriorActionCount(
            PriorActionKind::LookedAtScryingThisWay,
        ));
    }
    if ts.eat_phrase(&["card", "drawn", "this", "way"]) {
        return Ok(ValueExpr::PriorActionCount(PriorActionKind::ThatMany));
    }
    if let Some(val) = parse_cards_put_into_graveyard_this_turn(ts, "card") {
        return Ok(val);
    }
    {
        let ccp = ts.checkpoint();
        if ts.eat_word("card") {
            if ts.eat_phrase(&["fewer", "than"])
                && let Some(n) = ts.next_number(false)
                && ts.eat_word("in")
            {
                const HAND_OWNER: &[(&[&str], PlayerRef)] = &[
                    (&["their", "hand"], PlayerRef::ThatPlayer),
                    (&["your", "hand"], PlayerRef::You),
                    (&["that", "player's", "hand"], PlayerRef::ThatPlayer),
                    (&["target", "player's", "hand"], PlayerRef::TargetPlayer),
                    (&["target", "opponent's", "hand"], PlayerRef::TargetOpponent),
                ];
                if let Some(player) = eat_table(ts, HAND_OWNER) {
                    return Ok(ValueExpr::Sub(
                        Box::new(ValueExpr::Const(n)),
                        Box::new(player_stat(player, PlayerStatKind::CardsInHand)),
                    ));
                }
            }
            ts.restore(ccp);
            ts.eat_word("card");
            if let Some(player) = eat_turn_event_actor(ts) {
                if ts.eat_phrase(&["drawn", "this", "turn"]) {
                    return Ok(turn_event(TurnEventKind::CardDrawn, Some(player)));
                }
                if ts.eat_phrase(&["discarded", "this", "turn"]) {
                    return Ok(turn_event(TurnEventKind::CardDiscarded, Some(player)));
                }
            }
        }
        ts.restore(ccp);
    }
    if let Some(val) = parse_coins_heads_count(ts, "coin") {
        return Ok(val);
    }
    // `for each [coin] flip [you win|won|lose|lost]`
    {
        let fcp = ts.checkpoint();
        if ts.eat_phrase(&["coin", "flip"]) || ts.eat_word("flip") {
            let ycp = ts.checkpoint();
            if ts.eat_word("you") {
                if ts.eat_any_word(&["win", "won"]) {
                    return Ok(ValueExpr::CoinsHeadsCount);
                }
                if ts.eat_any_word(&["lose", "lost"]) {
                    return Ok(ValueExpr::CoinsTailsCount);
                }
                ts.restore(ycp);
            }
            return Ok(ValueExpr::PriorActionCount(PriorActionKind::ThatMany));
        }
        ts.restore(fcp);
    }
    // `for each graveyard with <condition>`
    {
        let gcp = ts.checkpoint();
        if ts.eat_phrase(&["graveyard", "with"])
            && let Ok(cond) = try_parse(ts, parse_graveyard_with_condition)
        {
            return Ok(ValueExpr::CountPlayersWithCondition {
                opponents_only: false,
                condition: Box::new(cond),
            });
        }
        ts.restore(gcp);
    }
    {
        let ccp = ts.checkpoint();
        if let Ok(ck) = try_parse(ts, parse_counter_kind)
            && ts.eat_any_phrase(&[
                &["counter", "removed", "this", "way"],
                &["counters", "removed", "this", "way"],
            ])
        {
            return Ok(ValueExpr::CountersChangedThisWay {
                kind: ck,
                removed: true,
                filter: None,
            });
        }
        ts.restore(ccp);
        if ts.eat_any_phrase(&[
            &["counter", "removed", "this", "way"],
            &["counters", "removed", "this", "way"],
        ]) {
            return Ok(ValueExpr::PriorActionCount(
                PriorActionKind::CountersRemovedThisWay,
            ));
        }
        ts.restore(ccp);
        let ck2 = try_parse(ts, parse_counter_kind).ok();
        if ts.eat_any_word(&["counter", "counters"])
            && ts.eat_phrase(&["put", "on"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["this", "way"])
        {
            return Ok(ValueExpr::CountersChangedThisWay {
                kind: ck2.unwrap_or(CounterKind::Any),
                removed: false,
                filter: Some(Box::new(flt)),
            });
        }
        ts.restore(ccp);
    }
    if ts.eat_phrase(&[
        "creature", "that", "died", "under", "your", "control", "this", "turn",
    ]) {
        return Ok(turn_event(
            TurnEventKind::CreatureDied,
            Some(PlayerRef::You),
        ));
    }
    if ts.eat_phrase(&["creature", "that", "died", "this", "turn"]) {
        return Ok(turn_event(TurnEventKind::CreatureDied, None));
    }
    if let Some(val) = parse_creatures_left_bf_this_turn(ts, "creature") {
        return Ok(val);
    }
    // `one <actor> gained control of this way`
    {
        let gcp = ts.checkpoint();
        if ts.eat_word("one")
            && let Some(_actor) = eat_turn_event_actor(ts)
            && ts.eat_phrase(&["gained", "control", "of", "this", "way"])
        {
            return Ok(ValueExpr::PriorActionCount(
                PriorActionKind::GainedControlThisWay,
            ));
        }
        ts.restore(gcp);
    }
    {
        let onecp = ts.checkpoint();
        if ts.next_number(false) == Some(1) {
            if ts.eat_phrase(&["damage", "prevented", "this", "way"]) {
                return Ok(ValueExpr::PriorActionCount(
                    PriorActionKind::DamagePreventedThisWay,
                ));
            }
            if ts.eat_phrase(&["damage", "dealt", "this", "way"]) {
                return Ok(ValueExpr::PriorActionCount(
                    PriorActionKind::DealtDamageThisWay,
                ));
            }
            {
                let dcp = ts.checkpoint();
                let noncombat_only = ts.eat_word("noncombat");
                if ts.eat_phrase(&["damage", "dealt", "to"]) {
                    if ts.eat_phrase(&["your", "opponents"]) {
                        let _ = ts.eat_phrase(&["so", "far"]);
                        if ts.eat_phrase(&["this", "turn"]) {
                            return Ok(ValueExpr::DamageDealtToOpponentsThisTurn {
                                noncombat_only,
                            });
                        }
                    }
                    if !noncombat_only {
                        ts.restore(dcp);
                        if ts.eat_phrase(&["damage", "dealt", "to"]) {
                            let player_opt = if ts.eat_word("them") {
                                Some(PlayerRef::ThatPlayer)
                            } else {
                                try_parse(ts, parse_player_ref).ok()
                            };
                            if let Some(player) = player_opt {
                                let _ = ts.eat_phrase(&["so", "far"]);
                                if ts.eat_phrase(&["this", "turn"]) {
                                    return Ok(ValueExpr::DamageDealtToPlayerThisTurn(player));
                                }
                                if player == PlayerRef::ThatPlayer
                                    && (ts.is_eof()
                                        || matches!(
                                            ts.peek().map(|t| &t.kind),
                                            Some(
                                                TokenKind::Period
                                                    | TokenKind::Comma
                                                    | TokenKind::Semicolon
                                            )
                                        ))
                                {
                                    return Ok(ValueExpr::PriorActionCount(
                                        PriorActionKind::DealtDamageThisWay,
                                    ));
                                }
                            }
                        }
                    }
                }
                ts.restore(dcp);
            }
            if ts.eat_phrase(&["life", "you", "gained", "this", "turn"]) {
                return Ok(turn_event(TurnEventKind::LifeGained, Some(PlayerRef::You)));
            }
            if ts.eat_any_phrase(&[
                &["life", "they", "gained", "this", "turn"],
                &["life", "that", "player", "gained", "this", "turn"],
            ]) {
                return Ok(turn_event(
                    TurnEventKind::LifeGained,
                    Some(PlayerRef::ThatPlayer),
                ));
            }
            if ts.eat_phrase(&["life", "you", "lost", "this", "turn"]) {
                return Ok(turn_event(TurnEventKind::LifeLost, Some(PlayerRef::You)));
            }
            if ts.eat_any_phrase(&[
                &["life", "your", "opponents", "have", "lost", "this", "turn"],
                &["life", "your", "opponents", "lost", "this", "turn"],
            ]) {
                return Ok(turn_event(
                    TurnEventKind::LifeLost,
                    Some(PlayerRef::EachOpponent),
                ));
            }
            if ts.eat_any_phrase(&[
                &["life", "you", "lost"],
                &["life", "lost", "this", "way"],
                &["life", "they", "lost"],
                &["life", "that", "player", "lost"],
                &["life", "you", "paid", "this", "way"],
                &["life", "they", "paid", "this", "way"],
            ]) {
                return Ok(ValueExpr::PriorActionCount(
                    PriorActionKind::LifeLostThisWay,
                ));
            }
            if ts.eat_any_phrase(&[
                &["life", "you", "gained"],
                &["life", "gained", "this", "way"],
                &["life", "they", "gained"],
                &["life", "that", "player", "gained"],
            ]) {
                return Ok(ValueExpr::PriorActionCount(
                    PriorActionKind::LifeGainedThisWay,
                ));
            }
        }
        ts.restore(onecp);
    }
    // `(opponent | of your opponents | player) <attacked / dealt damage / whose / with / who / bare opponent>`
    {
        let pcp = ts.checkpoint();
        let opp_only = if ts.eat_phrase(&["of", "your", "opponents"]) || ts.eat_word("opponent") {
            Some(true)
        } else if ts.eat_word("player") {
            Some(false)
        } else {
            None
        };
        if let Some(opponents_only) = opp_only {
            if ts.eat_phrase(&["being", "attacked"]) {
                return Ok(ValueExpr::PlayersBeingAttackedCount { opponents_only });
            }
            {
                let acp = ts.checkpoint();
                if ts.eat_phrase(&["you're", "attacking"])
                    || ts.eat_phrase(&["you", "are", "attacking"])
                {
                    return Ok(ValueExpr::AttackingPlayersTargetsCount {
                        attacker: PlayerRef::You,
                        opponents_only,
                    });
                }
                if let Some(actor) = eat_turn_event_actor(ts) {
                    if ts.eat_phrase(&["is", "attacking"]) || ts.eat_phrase(&["are", "attacking"]) {
                        return Ok(ValueExpr::AttackingPlayersTargetsCount {
                            attacker: actor,
                            opponents_only,
                        });
                    }
                    if ts.eat_phrase(&["attacked", "this", "combat"]) {
                        return Ok(ValueExpr::PlayersAttackedThisCombat {
                            attacker: actor,
                            opponents_only,
                        });
                    }
                    if ts.eat_phrase(&["attacked", "this", "turn"]) || ts.eat_word("attacked") {
                        return Ok(ValueExpr::PlayersAttackedThisTurn {
                            attacker: actor,
                            opponents_only,
                        });
                    }
                }
                ts.restore(acp);
                let target_spell = if ts.eat_word("it") {
                    Some(SubjectRef::Anaphora(AnaphoraRef::It))
                } else if ts.eat_tilde() {
                    Some(SubjectRef::SelfObject)
                } else if ts.eat_phrase(&["that", "spell"]) {
                    Some(SubjectRef::Anaphora(AnaphoraRef::ThatSpell))
                } else {
                    None
                };
                if let Some(spell) = target_spell
                    && ts.eat_word("targets")
                {
                    let player_ref = if opponents_only {
                        PlayerRef::EachOpponent
                    } else {
                        PlayerRef::EachPlayer
                    };
                    return Ok(ValueExpr::TargetsMatchingCount {
                        spell: Box::new(spell),
                        filter: Box::new(ObjectFilter {
                            predicates: vec![FilterPredicate::ControlledByPlayerRef(player_ref)],
                            ..Default::default()
                        }),
                    });
                }
                ts.restore(acp);
            }
            {
                let dcp = ts.checkpoint();
                let _ = ts.eat_any_phrase(&[&["who", "was"], &["that", "was"]]);
                if ts.eat_word("dealt") {
                    let combat_only = ts.eat_word("combat");
                    if ts.eat_phrase(&["damage", "this", "turn"]) {
                        return Ok(ValueExpr::CountPlayersWithCondition {
                            opponents_only,
                            condition: Box::new(ConditionExpr::PlayerCheck {
                                player: PlayerRef::ThatPlayer,
                                kind: PlayerConditionKind::DealtDamageThisTurn { combat_only },
                            }),
                        });
                    }
                    if opponents_only
                        && (ts.eat_phrase(&["damage", "this", "way"])
                            || (ts.eat_word("damage")
                                && !ts.peek_word().is_some_and(|w| {
                                    w.eq_ignore_ascii_case("this")
                                        || w.eq_ignore_ascii_case("by")
                                        || w.eq_ignore_ascii_case("to")
                                })))
                        && !ts.peek_word().is_some_and(|w| {
                            w.eq_ignore_ascii_case("by") || w.eq_ignore_ascii_case("this")
                        })
                    {
                        return Ok(ValueExpr::OpponentsDealtDamageThisWay { combat_only });
                    }
                }
                ts.restore(dcp);
            }
            {
                let whcp = ts.checkpoint();
                if ts.eat_word("whose")
                    && let Ok(cond) = try_parse(ts, parse_player_whose_condition)
                {
                    return Ok(ValueExpr::CountPlayersWithCondition {
                        opponents_only,
                        condition: Box::new(cond),
                    });
                }
                ts.restore(whcp);
            }
            {
                let wcp = ts.checkpoint();
                if ts.eat_word("with")
                    && let Some(n) = ts.next_number(false)
                    && ts.eat_word("or")
                {
                    let op = if ts.eat_any_word(&["more", "greater"]) {
                        Some(CompareOp::Ge)
                    } else if ts.eat_any_word(&["fewer", "less"]) {
                        Some(CompareOp::Le)
                    } else {
                        None
                    };
                    if let Some(op) = op
                        && ts.eat_phrase(&["cards", "in"])
                    {
                        let _ = ts.eat_word("their");
                        if ts.eat_word("hand") {
                            return Ok(ValueExpr::CountPlayersWithCondition {
                                opponents_only,
                                condition: Box::new(ConditionExpr::Compare {
                                    lhs: Box::new(player_stat(
                                        PlayerRef::ThatPlayer,
                                        PlayerStatKind::CardsInHand,
                                    )),
                                    op,
                                    rhs: Box::new(ValueExpr::Const(n)),
                                }),
                            });
                        }
                    }
                }
                ts.restore(wcp);
            }
            if ts.eat_word("who") {
                if !opponents_only
                    && ts.eat_any_phrase(&[
                        &["has", "lost", "the", "game"],
                        &["have", "lost", "the", "game"],
                        &["lost", "the", "game"],
                    ])
                {
                    return Ok(ValueExpr::PlayersWhoLostGame);
                }
                const PLAYER_WHO_EVENTS: &[(&[&str], TurnEventKind)] = &[
                    (&["lost", "life", "this", "turn"], TurnEventKind::LifeLost),
                    (
                        &["discarded", "a", "card", "this", "turn"],
                        TurnEventKind::CardDiscarded,
                    ),
                    (
                        &["discarded", "one", "or", "more", "cards", "this", "turn"],
                        TurnEventKind::CardDiscarded,
                    ),
                    (
                        &["drew", "a", "card", "this", "turn"],
                        TurnEventKind::CardDrawn,
                    ),
                ];
                if let Some(event) = eat_table(ts, PLAYER_WHO_EVENTS) {
                    return Ok(ValueExpr::PlayersWhoDidThisTurn {
                        event,
                        opponents_only,
                    });
                }
                if let Ok(cond) = try_parse(ts, super::parse_player_who_condition) {
                    return Ok(ValueExpr::CountPlayersWithCondition {
                        opponents_only,
                        condition: Box::new(cond),
                    });
                }
            } else if !ts.peek_word().is_some_and(|w| {
                matches!(
                    w.to_ascii_lowercase().as_str(),
                    "who"
                        | "whose"
                        | "that"
                        | "with"
                        | "without"
                        | "dealt"
                        | "being"
                        | "you"
                        | "you're"
                        | "it"
                        | "attacking"
                        | "named"
                        | "in"
                        | "other"
                        | "controls"
                        | "control"
                        | "controlling"
                        | "has"
                        | "have"
                        | "eliminated"
                        | "remaining"
                        | "still"
                )
            }) {
                return Ok(if opponents_only {
                    ValueExpr::OpponentsCount
                } else {
                    ValueExpr::Add(
                        Box::new(ValueExpr::OpponentsCount),
                        Box::new(ValueExpr::Const(1)),
                    )
                });
            }
        }
        ts.restore(pcp);
    }
    if let Some(val) = parse_votes_count(ts, "vote") {
        return Ok(val);
    }
    if let Some(val) = parse_distinct_counter_kinds(
        ts,
        &[
            &["kind", "of", "counter", "among"],
            &["kind", "of", "counter", "on"],
        ],
    ) {
        return Ok(val);
    }
    if ts.eat_phrase(&["color", "among"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
    {
        return Ok(ValueExpr::ColorCount(Box::new(SubjectRef::Group(
            Box::new(flt),
        ))));
    }
    const COLOR_ANAPHORA: &[(&[&str], AnaphoraRef)] = &[
        (&["of", "its", "colors"], AnaphoraRef::It),
        (&["of", "that", "spell's", "colors"], AnaphoraRef::ThatSpell),
        (
            &["of", "the", "sacrificed", "creature's", "colors"],
            AnaphoraRef::SacrificedObject,
        ),
        (
            &["of", "the", "sacrificed", "permanent's", "colors"],
            AnaphoraRef::SacrificedObject,
        ),
        (
            &["of", "that", "creature's", "colors"],
            AnaphoraRef::ThatObject,
        ),
        (
            &["of", "that", "permanent's", "colors"],
            AnaphoraRef::ThatObject,
        ),
        (
            &["of", "the", "exiled", "card's", "colors"],
            AnaphoraRef::ThatObject,
        ),
        (
            &["of", "the", "discarded", "card's", "colors"],
            AnaphoraRef::ThatObject,
        ),
    ];
    if let Some(anaph) = eat_table(ts, COLOR_ANAPHORA) {
        return Ok(ValueExpr::ColorCount(Box::new(SubjectRef::Anaphora(anaph))));
    }
    if ts.eat_phrase(&["of", "its", "creature", "types"]) {
        return Ok(ValueExpr::DistinctSubtypesOfSubject(Box::new(
            SubjectRef::Anaphora(AnaphoraRef::It),
        )));
    }
    if ts.eat_phrase(&["of", "their", "creature", "types"]) {
        return Ok(ValueExpr::DistinctSubtypesOfSubject(Box::new(
            SubjectRef::Anaphora(AnaphoraRef::Them),
        )));
    }
    {
        let ccp = ts.checkpoint();
        if ts.eat_word("of")
            && let Ok(subj) = try_parse(ts, parse_subject_ref)
            && ts.eat_word("'s")
            && ts.eat_word("colors")
        {
            return Ok(ValueExpr::ColorCount(Box::new(subj)));
        }
        ts.restore(ccp);
    }
    if ts.eat_phrase(&["card", "in", "your", "hand"]) {
        return Ok(ValueExpr::PlayerStat {
            player: PlayerRef::You,
            stat: PlayerStatKind::CardsInHand,
        });
    }
    {
        let zcp = ts.checkpoint();
        if ts.eat_phrase(&["card", "in"])
            && let Ok(zref) = try_parse(ts, parse_zone_ref)
        {
            return Ok(ValueExpr::Count(Box::new(ObjectFilter {
                any_card: true,
                zones: vec![zref],
                ..Default::default()
            })));
        }
        ts.restore(zcp);
    }

    // `<kind> counter [on <subj> | <player> have/has | removed this way]`
    {
        let cp = ts.checkpoint();
        if let Ok(kind) = try_parse(ts, parse_counter_kind)
            && ts.eat_any_word(&["counter", "counters"])
        {
            if ts.eat_word("on")
                && let Ok(subject) = try_parse(ts, parse_subject_ref)
            {
                return Ok(ValueExpr::CounterCount {
                    subject: Box::new(subject),
                    kind,
                });
            }
            if let Ok(player) = try_parse(ts, parse_player_ref)
                && ts.eat_any_word(&["have", "has"])
            {
                return Ok(ValueExpr::PlayerCounterCount { player, kind });
            }
            if ts.eat_word("among") {
                if ts.eat_phrase(&["players", "and", "permanents"])
                    || ts.eat_phrase(&["permanents", "and", "players"])
                {
                    return Ok(ValueExpr::Add(
                        Box::new(ValueExpr::CounterCount {
                            subject: Box::new(SubjectRef::Player(PlayerRef::EachPlayer)),
                            kind: kind.clone(),
                        }),
                        Box::new(ValueExpr::CounterCount {
                            subject: Box::new(SubjectRef::All(Box::new(ObjectFilter {
                                any_permanent: true,
                                ..Default::default()
                            }))),
                            kind,
                        }),
                    ));
                }
                if let Ok(flt) = try_parse(ts, parse_object_filter) {
                    return Ok(ValueExpr::CounterCount {
                        subject: Box::new(SubjectRef::Group(Box::new(flt))),
                        kind,
                    });
                }
            }
            if let Some(val) = parse_counters_put_this_turn(ts, kind) {
                return Ok(val);
            }
        }
        ts.restore(cp);
    }

    // `time the chosen letter appears in that spell's name` (`Staff of the Letter Magus`)
    {
        let lcp = ts.checkpoint();
        if ts.eat_phrase(&["time", "the", "chosen", "letter", "appears"])
            && ts.eat_phrase(&["in", "that", "spell's", "name"])
        {
            return Ok(ValueExpr::ChosenLetterOccurrencesInSpellName);
        }
        ts.restore(lcp);
    }

    // `result stored on it` / `result stored on ~` (`Goblin Girder Gang`)
    {
        let scp = ts.checkpoint();
        if ts.eat_phrase(&["result", "stored", "on"]) && (ts.eat_word("it") || ts.eat_tilde()) {
            return Ok(ValueExpr::StoredDieResultsOnSource);
        }
        ts.restore(scp);
    }

    // `letter in that word` (`Goblin Cruciverbalist`)
    {
        let wcp = ts.checkpoint();
        if ts.eat_phrase(&["letter", "in", "that", "word"]) {
            return Ok(ValueExpr::LettersInSpelledWord);
        }
        ts.restore(wcp);
    }

    // `Magic game you have lost to one of your opponents since you last won a game against them` (`Gus`)
    {
        let gcp = ts.checkpoint();
        if ts.eat_phrase(&["magic", "game"])
            && matches!(try_parse(ts, parse_player_ref), Ok(PlayerRef::You))
            && ts.eat_phrase(&["have", "lost", "to", "one", "of"])
            && matches!(try_parse(ts, parse_player_ref), Ok(PlayerRef::EachOpponent))
            && parse_since_last_won_against_them(ts)
        {
            return Ok(ValueExpr::GamesLostToOpponentSinceLastWin);
        }
        ts.restore(gcp);
    }

    // `set of three numbers in a row with <counter> counters on them` (`B-I-N-G-O`)
    {
        let bcp = ts.checkpoint();
        if ts.eat_phrase(&["set", "of", "three", "numbers", "in", "a", "row", "with"])
            && let Ok(kind) = try_parse(ts, parse_counter_kind)
            && ts.eat_phrase(&["counters", "on", "them"])
        {
            return Ok(ValueExpr::BingoRowsWithCounter(kind));
        }
        ts.restore(bcp);
    }

    // `card you've revealed this turn` / `card <player> revealed this turn` (`Infernius Spawnington III, Esq.`)
    {
        let rcp = ts.checkpoint();
        if ts.eat_word("card") {
            if ts.eat_phrase(&["you've", "revealed", "this", "turn"]) {
                return Ok(ValueExpr::CardsRevealedThisTurn {
                    player: PlayerRef::You,
                });
            }
            if let Ok(player) = try_parse(ts, parse_player_ref)
                && ts.eat_any_phrase(&[
                    &["revealed", "this", "turn"],
                    &["has", "revealed", "this", "turn"],
                    &["have", "revealed", "this", "turn"],
                ])
            {
                return Ok(ValueExpr::CardsRevealedThisTurn { player });
            }
        }
        ts.restore(rcp);
    }

    // `of <Name>'s folds` (`Octo Opus`)
    {
        let fcp = ts.checkpoint();
        if ts.eat_word("of")
            && let Some(word) = ts.peek_word()
            && let Some(stem) = word.strip_suffix("'s").or_else(|| word.strip_suffix("’s"))
            && !stem.is_empty()
            && stem.chars().next().is_some_and(char::is_uppercase)
        {
            let name = stem.to_string();
            ts.next_word();
            if ts.eat_word("folds") {
                return Ok(ValueExpr::FoldsOnNamedPermanent { name });
            }
        }
        ts.restore(fcp);
    }

    // `<room_item> you can see from your seat` (`Amped Up`, `Mistakes Were Made`, `Questionable Cuisine`)
    if let Some(item) = parse_visible_seat_item(ts) {
        return Ok(ValueExpr::VisibleFromSeatCount { item });
    }

    // `die in its stack` (`Boomstacker`)
    if ts.eat_phrase(&["die", "in", "its", "stack"]) {
        return Ok(ValueExpr::DiceInStack {
            target: Box::new(SubjectRef::SelfObject),
        });
    }

    // `person who has signed it` (`Autograph Book`)
    if ts.eat_phrase(&["person", "who", "has", "signed", "it"]) {
        return Ok(ValueExpr::CountPeopleWhoSigned {
            subject: Box::new(SubjectRef::SelfObject),
        });
    }

    // `ten years you've been alive` (`Avatar of Me`)
    if ts.eat_phrase(&["ten", "years", "you've", "been", "alive"]) {
        return Ok(ValueExpr::PlayerAgeInDecades {
            player: PlayerRef::You,
        });
    }

    // `die you stacked above the fourth` (`Squirrel Stack`)
    if ts.eat_phrase(&["die", "you", "stacked", "above", "the", "fourth"]) {
        return Ok(ValueExpr::DiceStackedAbove {
            player: PlayerRef::You,
            threshold: 4,
        });
    }

    // `person who high-fives you in the next <N> seconds` (`Gimme Five`)
    {
        let hcp = ts.checkpoint();
        if ts.eat_phrase(&["person", "who", "high-fives", "you", "in", "the", "next"])
            && let Some(secs) = ts.next_number(false).and_then(|v| u16::try_from(v).ok())
            && ts.eat_any_word(&["second", "seconds"])
        {
            return Ok(ValueExpr::PeopleWhoHighFived {
                player: PlayerRef::You,
                seconds: secs,
            });
        }
        ts.restore(hcp);
    }

    // `item in its art that's not touching ~, another item, or the card frame` (`Juggletron`)
    if ts.eat_phrase(&["item", "in", "its", "art"])
        && let Some(subject) = parse_untouched_art_item_tail(ts)
    {
        return Ok(ValueExpr::UntouchedItemsInArt {
            subject: Box::new(subject),
        });
    }

    // `<filter> [tails] [beyond the first]` -> Count(flt) [Sub 1]
    let mut flt = parse_object_filter(ts)?;
    eat_counted_filter_tails(ts, &mut flt);
    let flt = match parse_counted_filter_value_tail(ts, flt) {
        Ok(val) => return Ok(val),
        Err(flt) => flt,
    };
    let mut expr = ValueExpr::Count(flt);
    if ts.eat_phrase(&["beyond", "the", "first"]) {
        expr = ValueExpr::Sub(Box::new(expr), Box::new(ValueExpr::Const(1)));
    }
    Ok(expr)
}

fn parse_since_last_won_against_them(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_word("since")
        && matches!(try_parse(ts, parse_player_ref), Ok(PlayerRef::You))
        && ts.eat_phrase(&["last", "won", "a", "game", "against", "them"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

/// Parse `<room_item> you can see from your seat` (singular or plural).
pub(crate) fn parse_visible_seat_item(ts: &mut TokenStream<'_>) -> Option<VisibleSeatItem> {
    let cp = ts.checkpoint();
    let item = if ts.eat_any_phrase(&[
        &["electrical", "socket", "in", "a", "wall", "or", "floor"],
        &["electrical", "sockets", "in", "a", "wall", "or", "floor"],
    ]) {
        VisibleSeatItem::ElectricalSocketInWallOrFloor
    } else if ts.eat_any_phrase(&[&["fire", "extinguisher"], &["fire", "extinguishers"]]) {
        VisibleSeatItem::FireExtinguisher
    } else if ts.eat_any_phrase(&[&["mirrors", "on", "walls"], &["mirror", "on", "a", "wall"]]) {
        VisibleSeatItem::MirrorOnWall
    } else if ts.eat_any_phrase(&[&["trash", "can"], &["trash", "cans"]]) {
        VisibleSeatItem::TrashCan
    } else if ts.eat_any_word(&["door", "doors"]) {
        VisibleSeatItem::Door
    } else {
        ts.restore(cp);
        return None;
    };
    if ts.eat_phrase(&["you", "can", "see", "from", "your", "seat"]) {
        return Some(item);
    }
    ts.restore(cp);
    None
}

fn parse_untouched_art_item_tail(ts: &mut TokenStream<'_>) -> Option<SubjectRef> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["that's", "not", "touching"])
        && let Ok(subject) = try_parse(ts, parse_subject_ref)
        && ts.eat_comma()
        && ts.eat_phrase(&["another", "item"])
        && ts.eat_comma()
        && ts.eat_phrase(&["or", "the", "card", "frame"])
    {
        return Some(subject);
    }
    ts.restore(cp);
    None
}
