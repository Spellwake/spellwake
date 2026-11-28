//! Compositional `for each ...` / `for every ...` [`ValueExpr`] parser for `v2`.

use crate::ast::{CompareOp, ControllerRelation, PlayerStatKind, Rounding};
use crate::v2::filter::{
    parse_counter_kind, parse_object_filter, parse_player_ref, parse_subject_ref, parse_zone_ref,
};
use crate::v2::ir::{
    AnaphoraRef, ConditionExpr, CounterKind, FilterFlags, FilterPredicate, KeywordKind, ManaSymbol,
    ObjectFilter, PlayerConditionKind, PlayerRef, PriorActionKind, SubjectRef, TurnEventKind,
    ValueExpr, ZoneKind, ZoneOwner, ZoneRef,
};
use crate::v2::lexer::TokenKind;
use crate::v2::parser::{PResult, TokenStream, try_parse};

use super::{
    eat_counted_filter_tails, eat_domain_lands_player, eat_table, eat_turn_event_actor,
    parse_attacked_player_condition, parse_graveyard_with_condition, parse_player_whose_condition,
    player_stat, turn_event,
};

/// Parse the expression following `for each ` or `for every ` into a typed [`ValueExpr`].
pub fn parse_for_each_expr(ts: &mut TokenStream<'_>) -> PResult<ValueExpr> {
    // `for every <N> <filter>` -> Div { expr: Count(flt), denom: N, rounding: Down }
    if ts.eat_phrase(&["for", "every"]) {
        let denom = ts
            .next_number(false)
            .ok_or_else(|| ts.err("expected divisor after `for every`"))?;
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
        if ts.eat_phrase(&["and", "each"])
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
    // `spell <player> [have/has] cast [from anywhere other than your/their hand] this turn [from anywhere other than your/their hand] [other than the first]`
    {
        let cp = ts.checkpoint();
        if ts.eat_word("spell") {
            let player = eat_turn_event_actor(ts);
            let outside_hand_filter = |p: Option<PlayerRef>| {
                let controller = match p {
                    Some(PlayerRef::You) => Some(ControllerRelation::You),
                    Some(PlayerRef::ThatPlayer) => Some(ControllerRelation::ThatPlayer),
                    Some(PlayerRef::AnyOpponent | PlayerRef::EachOpponent) => {
                        Some(ControllerRelation::Opponent)
                    }
                    _ => None,
                };
                ValueExpr::Count(Box::new(ObjectFilter {
                    any_spell: true,
                    controller,
                    predicates: vec![
                        FilterPredicate::FromOutsideHand,
                        FilterPredicate::AffectedByPriorAction(PriorActionKind::CastThisWay),
                    ],
                    ..Default::default()
                }))
            };
            if ts.eat_phrase(&["cast", "this", "turn"]) {
                let oh_cp = ts.checkpoint();
                if ts.eat_phrase(&["from", "anywhere", "other", "than"])
                    && ts.eat_any_word(&["your", "their"])
                    && ts.eat_any_word(&["hand", "hands"])
                {
                    return Ok(outside_hand_filter(player));
                }
                ts.restore(oh_cp);
                let exclude_first = ts.eat_phrase(&["other", "than", "the", "first"]);
                return Ok(ValueExpr::EventCountThisTurn {
                    event: TurnEventKind::SpellCast,
                    player,
                    exclude_first,
                });
            }
            if ts.eat_word("cast")
                && ts.eat_phrase(&["from", "anywhere", "other", "than"])
                && ts.eat_any_word(&["your", "their"])
                && ts.eat_any_word(&["hand", "hands"])
                && ts.eat_phrase(&["this", "turn"])
            {
                return Ok(outside_hand_filter(player));
            }
        }
        ts.restore(cp);
    }

    // `mana from <filter> [that was] spent to (cast <subj> | activate this ability)`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["mana", "from"]) {
            let flt = parse_object_filter(ts)?;
            let _ = ts.eat_phrase(&["that", "was"]);
            if (ts.eat_phrase(&["spent", "to", "cast"])
                && (ts.eat_tilde() || ts.eat_word("it") || ts.eat_word("them")))
                || ts.eat_phrase(&["spent", "to", "activate", "this", "ability"])
            {
                return Ok(ValueExpr::ManaSpentFromFilter(Box::new(flt)));
            }
        }
        ts.restore(cp);
    }

    // `time you've cast your/a commander / it's been cast from the command zone this game`
    if {
        let ccp = ts.checkpoint();
        let ok = ts.eat_phrase(&["time", "you've", "cast"])
            && ts.eat_any_word(&["your", "a"])
            && ts.eat_phrase(&[
                "commander",
                "from",
                "the",
                "command",
                "zone",
                "this",
                "game",
            ]);
        if !ok {
            ts.restore(ccp);
        }
        ok
    } || super::eat_cast_from_command_zone(ts, "time")
    {
        return Ok(ValueExpr::CommanderCastCount(PlayerRef::You));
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
        }
        ts.restore(ccp);
    }

    // `target beyond the first` / `color of mana spent to cast ~` / `opponent you have` / `of its colors` / `card in your hand`
    if ts.eat_phrase(&["target", "beyond", "the", "first"]) {
        return Ok(ValueExpr::TargetsBeyondFirst);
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
    {
        let dev_cp = ts.checkpoint();
        if let Some(w) = ts.peek_word()
            && let Some(c) = crate::vocab::lookup_color(&w.to_ascii_lowercase())
        {
            ts.next_word();
            if ts.eat_phrase(&["mana", "symbol", "in", "the", "mana", "costs", "of"])
                && let Ok(flt) = try_parse(ts, parse_object_filter)
                && flt.any_permanent
                && flt.controller == Some(ControllerRelation::You)
                && flt.zones.is_empty()
                && flt.predicates.is_empty()
                && flt.any_types.is_empty()
                && flt.forbidden_types.is_empty()
            {
                return Ok(ValueExpr::Devotion(c));
            }
        }
        ts.restore(dev_cp);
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
    if matches!(
        ts.peek().map(|t| &t.kind),
        Some(TokenKind::Mana(ManaSymbol::Energy))
    ) {
        let ecp = ts.checkpoint();
        ts.next_tok();
        if ts.eat_phrase(&["paid", "this", "way"]) {
            return Ok(ValueExpr::PriorActionCount(
                PriorActionKind::EnergyPaidThisWay,
            ));
        }
        ts.restore(ecp);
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
    // `for each [coin] flip [you win|won|lose|lost]` / `for each coin that (comes|came) up (heads|tails)`
    {
        let fcp = ts.checkpoint();
        if ts.eat_word("coin") {
            if ts.eat_word("that")
                && ts.eat_any_word(&["comes", "came"])
                && ts.eat_word("up")
                && ts.eat_any_word(&["heads", "tails"])
            {
                return Ok(ValueExpr::PriorActionCount(PriorActionKind::ThatMany));
            }
            if ts.eat_word("flip") {
                let ycp = ts.checkpoint();
                if ts.eat_word("you") && !ts.eat_any_word(&["win", "won", "lose", "lost"]) {
                    ts.restore(ycp);
                }
                return Ok(ValueExpr::PriorActionCount(PriorActionKind::ThatMany));
            }
        }
        ts.restore(fcp);
        if ts.eat_word("flip") {
            let ycp = ts.checkpoint();
            if ts.eat_word("you") && !ts.eat_any_word(&["win", "won", "lose", "lost"]) {
                ts.restore(ycp);
            }
            return Ok(ValueExpr::PriorActionCount(PriorActionKind::ThatMany));
        }
        ts.restore(fcp);
    }
    // `for each (one|permanent|creature|card) <player> gained control of this way`
    {
        let gcp = ts.checkpoint();
        if ts.eat_any_word(&["one", "permanent", "creature", "card"])
            && try_parse(ts, parse_player_ref).is_ok()
            && ts.eat_phrase(&["gained", "control", "of", "this", "way"])
        {
            return Ok(ValueExpr::PriorActionCount(PriorActionKind::ThatMany));
        }
        ts.restore(gcp);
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
        let _ = try_parse(ts, parse_counter_kind).ok();
        if ts.eat_any_phrase(&[
            &["counter", "removed", "this", "way"],
            &["counters", "removed", "this", "way"],
        ]) {
            return Ok(ValueExpr::PriorActionCount(
                PriorActionKind::CountersRemovedThisWay,
            ));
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
                    ts.restore(dcp);
                    let _ = ts.eat_word("noncombat");
                    let _ = ts.eat_phrase(&["damage", "dealt", "to"]);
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
                        let _ = ts.eat_phrase(&["this", "way"]);
                        return Ok(ValueExpr::PriorActionCount(
                            PriorActionKind::DealtDamageThisWay,
                        ));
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
            if let Some(cond) = parse_attacked_player_condition(ts) {
                return Ok(ValueExpr::CountPlayersWithCondition {
                    opponents_only,
                    condition: Box::new(cond),
                });
            }
            {
                let dcp = ts.checkpoint();
                let _ = ts.eat_any_phrase(&[&["who", "was"], &["that", "was"]]);
                if ts.eat_word("dealt") {
                    let combat_only = ts.eat_word("combat");
                    if ts.eat_word("damage") {
                        let _ = ts.eat_any_phrase(&[&["this", "turn"], &["this", "way"]]);
                        return Ok(ValueExpr::CountPlayersWithCondition {
                            opponents_only,
                            condition: Box::new(ConditionExpr::PlayerCheck {
                                player: PlayerRef::ThatPlayer,
                                kind: PlayerConditionKind::DealtDamageThisTurn { combat_only },
                            }),
                        });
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
    {
        let kcp = ts.checkpoint();
        if ts.eat_phrase(&["kind", "of", "counter", "among"])
            || ts.eat_phrase(&["kind", "of", "counter", "on"])
        {
            if let Ok(flt) = try_parse(ts, parse_object_filter) {
                return Ok(ValueExpr::DistinctCounterKinds(Box::new(flt)));
            }
            if ts.eat_tilde()
                || ts.eat_any_phrase(&[
                    &["it"],
                    &["them"],
                    &["that", "creature"],
                    &["that", "permanent"],
                    &["target", "creature"],
                    &["target", "permanent"],
                ])
            {
                return Ok(ValueExpr::DistinctCounterKinds(Box::default()));
            }
        }
        ts.restore(kcp);
    }
    if ts.eat_phrase(&["color", "among"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
    {
        return Ok(ValueExpr::ColorCount(Box::new(SubjectRef::Group(
            Box::new(flt),
        ))));
    }
    if matches!(
        ts.peek().map(|t| &t.kind),
        Some(TokenKind::Mana(ManaSymbol::Snow))
    ) {
        let scp = ts.checkpoint();
        ts.next_tok();
        if ts.eat_phrase(&["spent", "to", "cast"]) && (ts.eat_tilde() || ts.eat_word("it")) {
            return Ok(ValueExpr::SnowManaSpent);
        }
        ts.restore(scp);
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
        }
        ts.restore(cp);
    }

    // `[foretold] <filter> [tails] [beyond the first]` -> Count(flt) [Sub 1]
    let fcp = ts.checkpoint();
    let foretold = ts.eat_word("foretold");
    let mut flt = match parse_object_filter(ts) {
        Ok(f) => f,
        Err(e) => {
            ts.restore(fcp);
            return Err(e);
        }
    };
    if foretold {
        flt.required_keywords.push(KeywordKind::Foretell);
        flt.flags = flt.flags.union(FilterFlags::FACE_DOWN);
    }
    eat_counted_filter_tails(ts, &mut flt);
    let mut expr = ValueExpr::Count(Box::new(flt));
    if ts.eat_phrase(&["beyond", "the", "first"]) {
        expr = ValueExpr::Sub(Box::new(expr), Box::new(ValueExpr::Const(1)));
    }
    Ok(expr)
}
