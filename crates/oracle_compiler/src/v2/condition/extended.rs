//! Extended compositional [`ConditionExpr`] grammar families for `v2`.

use crate::ast::{
    CardTypeMask, CompareOp, ControllerRelation, PlayerStatKind, StatKind, TurnStepAst,
};
use crate::v2::filter::{
    parse_keyword_kind, parse_object_filter, parse_player_ref, parse_subject_ref, parse_zone_ref,
};
use crate::v2::ir::{
    AggregateOp, AnaphoraRef, ConditionExpr, ConditionFlag, EventCheckKind, FilterConditionKind,
    FilterFlags, FilterPredicate, ManaSymbol, ObjectFilter, ObjectStateKind, PlayerConditionKind,
    PlayerRef, PriorActionKind, SharedProperty, SubjectConditionKind, SubjectRef, TurnEventKind,
    ValueExpr, ZoneKind, ZoneMetricKind, ZoneOwner, ZoneRef,
};
use crate::v2::lexer::TokenKind;
use crate::v2::parser::{PResult, TokenStream, try_parse};
use crate::v2::value::parse_value_expr;

use super::{
    at_cond_boundary, cmp_cond, eat_optional_counter_kind, eat_prefix_cmp_op, eat_stat_kind,
    eat_suffix_cmp_op, eat_table, eat_was_cast_target, not_cond, obj_stat_val, player_check,
    player_stat_val, prior_event, to_min_u16,
};

/// Parse `there is / there are ...` existential and threshold conditions.
pub(super) fn parse_there_are_condition(ts: &mut TokenStream<'_>) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["there", "is", "no", "monarch"]) {
        return Some(not_cond(player_check(
            PlayerRef::EachPlayer,
            PlayerConditionKind::IsMonarch,
        )));
    }
    if ts.eat_any_phrase(&[&["there", "is"], &["there", "are"]]) {
        if ts.eat_phrase(&["a", "prime", "number", "of"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
        {
            return Some(ConditionExpr::ValueIsPrime(Box::new(ValueExpr::Count(
                Box::new(flt),
            ))));
        }
        if ts.eat_any_word(&["a", "an"]) {
            let odd_opt = if ts.eat_word("even") {
                Some(false)
            } else if ts.eat_word("odd") {
                Some(true)
            } else {
                None
            };
            if let Some(odd) = odd_opt
                && ts.eat_phrase(&["number", "of"])
            {
                let kcp = ts.checkpoint();
                if let Some(kind) = eat_optional_counter_kind(ts)
                    && ts.eat_word("on")
                    && let Ok(subject) = try_parse(ts, parse_subject_ref)
                {
                    return Some(ConditionExpr::ValueParity {
                        expr: Box::new(ValueExpr::CounterCount {
                            subject: Box::new(subject),
                            kind,
                        }),
                        odd,
                    });
                }
                ts.restore(kcp);
                if let Ok(flt) = try_parse(ts, parse_object_filter) {
                    return Some(ConditionExpr::ValueParity {
                        expr: Box::new(ValueExpr::Count(Box::new(flt))),
                        odd,
                    });
                }
            }
        }
    }
    ts.restore(cp);
    if ts.eat_any_phrase(&[&["there", "is"], &["there", "are"]])
        && let Ok(mut f1) = try_parse(ts, parse_object_filter)
        && ts.eat_word("and")
        && let Ok(mut f2) = try_parse(ts, parse_object_filter)
    {
        let zone = if let Some(z) = f2.zones.pop() {
            Some(z)
        } else if ts.eat_word("in") {
            try_parse(ts, parse_zone_ref).ok()
        } else {
            None
        };
        if let Some(zone) = zone {
            let z1 = f1.zones.pop().unwrap_or(zone);
            return Some(ConditionExpr::And(
                Box::new(ConditionExpr::ZoneHasCount {
                    filter: Box::new(f1),
                    zone: z1,
                    min_count: 1,
                }),
                Box::new(ConditionExpr::ZoneHasCount {
                    filter: Box::new(f2),
                    zone,
                    min_count: 1,
                }),
            ));
        }
    }
    ts.restore(cp);
    if ts.eat_any_phrase(&[&["there", "is", "exactly"], &["there", "are", "exactly"]]) {
        if let Some(n) = ts.next_number(false) {
            let kcp = ts.checkpoint();
            if let Some(kind) = eat_optional_counter_kind(ts)
                && ts.eat_word("on")
                && let Ok(subject) = try_parse(ts, parse_subject_ref)
            {
                return Some(cmp_cond(
                    ValueExpr::CounterCount {
                        subject: Box::new(subject),
                        kind,
                    },
                    CompareOp::Eq,
                    ValueExpr::Const(n),
                ));
            }
            ts.restore(kcp);
            if let Ok(mut flt) = try_parse(ts, parse_object_filter) {
                if flt.zones.is_empty()
                    && ts.eat_word("in")
                    && let Ok(zone) = try_parse(ts, parse_zone_ref)
                {
                    flt.zones.push(zone);
                }
                return Some(cmp_cond(
                    ValueExpr::Count(Box::new(flt)),
                    CompareOp::Eq,
                    ValueExpr::Const(n),
                ));
            }
        }
        ts.restore(cp);
    }
    if ts.eat_phrase(&["there", "are", "fewer", "than"])
        && let Some(n) = ts.next_number(false)
        && let Ok(mut flt) = try_parse(ts, parse_object_filter)
    {
        if flt.zones.is_empty()
            && ts.eat_word("in")
            && let Ok(zone) = try_parse(ts, parse_zone_ref)
        {
            flt.zones.push(zone);
        }
        return Some(cmp_cond(
            ValueExpr::Count(Box::new(flt)),
            CompareOp::Lt,
            ValueExpr::Const(n),
        ));
    }
    ts.restore(cp);
    if ts.eat_any_phrase(&[&["there", "are"], &["there", "were"]]) {
        let _ = ts.eat_phrase(&["at", "least"]);
        let min_count = ts
            .next_number(false)
            .and_then(|n| u16::try_from(n).ok())
            .unwrap_or(1);
        let _ = ts.eat_phrase(&["or", "more"]);
        if ts.eat_any_phrase(&[
            &["card", "types", "among", "the", "sacrificed", "permanents"],
            &["card", "types", "among", "the", "sacrificed", "creatures"],
        ]) {
            return Some(cmp_cond(
                ValueExpr::DistinctCardTypesAmong(Box::new(ObjectFilter {
                    any_permanent: true,
                    predicates: vec![FilterPredicate::AffectedByPriorAction(
                        PriorActionKind::SacrificedThisWay,
                    )],
                    ..Default::default()
                })),
                CompareOp::Ge,
                ValueExpr::Const(i32::from(min_count)),
            ));
        }
        if ts.eat_any_phrase(&[
            &["card", "types", "among", "cards", "exiled", "with"],
            &["permanent", "types", "among", "cards", "exiled", "with"],
        ]) && (ts.eat_tilde() || ts.eat_word("it"))
        {
            return Some(cmp_cond(
                ValueExpr::DistinctCardTypesAmong(Box::new(ObjectFilter {
                    any_card: true,
                    flags: FilterFlags::EXILED_WITH_SELF,
                    ..Default::default()
                })),
                CompareOp::Ge,
                ValueExpr::Const(i32::from(min_count)),
            ));
        }
        if ts.eat_any_phrase(&[
            &["card", "types", "among", "cards", "in"],
            &["permanent", "types", "among", "cards", "in"],
        ]) && let Ok(zone) = try_parse(ts, parse_zone_ref)
        {
            return Some(ConditionExpr::ZoneMetric {
                zone,
                kind: ZoneMetricKind::DistinctCardTypes,
                min_count: u16::from(u8::try_from(min_count).unwrap_or(4)),
            });
        }
        if ts.eat_phrase(&["card", "types", "among"])
            && let Ok(mut flt) = try_parse(ts, parse_object_filter)
        {
            let domain = if matches!(flt.predicates.last(), Some(FilterPredicate::AnyOf(v)) if v.len() == 1)
                && let Some(FilterPredicate::AnyOf(mut v)) = flt.predicates.pop()
            {
                let flt2 = v.remove(0);
                ObjectFilter {
                    predicates: vec![FilterPredicate::AnyOf(vec![flt, flt2])],
                    ..Default::default()
                }
            } else {
                let acp = ts.checkpoint();
                if ts.eat_any_word(&["and/or", "and"])
                    && let Ok(flt2) = try_parse(ts, parse_object_filter)
                {
                    ObjectFilter {
                        predicates: vec![FilterPredicate::AnyOf(vec![flt, flt2])],
                        ..Default::default()
                    }
                } else {
                    ts.restore(acp);
                    flt
                }
            };
            return Some(cmp_cond(
                ValueExpr::DistinctCardTypesAmong(Box::new(domain)),
                CompareOp::Ge,
                ValueExpr::Const(i32::from(min_count)),
            ));
        }
        if ts.eat_phrase(&["basic", "land", "types", "among", "lands"])
            && let Ok(player) = try_parse(ts, parse_player_ref)
            && ts.eat_any_word(&["control", "controls"])
        {
            return Some(cmp_cond(
                ValueExpr::DomainCount(player),
                CompareOp::Ge,
                ValueExpr::Const(i32::from(min_count)),
            ));
        }
        if ts.eat_phrase(&["mana", "values", "among", "cards", "in"])
            && let Ok(zone) = try_parse(ts, parse_zone_ref)
        {
            return Some(cmp_cond(
                ValueExpr::DistinctManaValues(zone),
                CompareOp::Ge,
                ValueExpr::Const(i32::from(min_count)),
            ));
        }
        {
            let dcp = ts.checkpoint();
            if ts.eat_phrase(&["different", "kinds", "of", "counters", "among"])
                && let Ok(flt) = try_parse(ts, parse_object_filter)
            {
                return Some(cmp_cond(
                    ValueExpr::DistinctCounterKinds(Box::new(flt)),
                    CompareOp::Ge,
                    ValueExpr::Const(i32::from(min_count)),
                ));
            }
            ts.restore(dcp);
        }
        // `there are <N> or more [different names among] unlocked doors (among|of) Rooms <player> control(s)`
        {
            let rcp = ts.checkpoint();
            let different_names = ts.eat_any_phrase(&[
                &["different", "names", "among", "unlocked", "doors", "of"],
                &["different", "names", "among", "unlocked", "doors", "among"],
                &["different", "names", "among", "unlocked", "door", "of"],
            ]);
            let matched = different_names
                || ts.eat_any_phrase(&[
                    &["unlocked", "doors", "among"],
                    &["unlocked", "door", "among"],
                ]);
            if matched
                && ts.eat_any_word(&["rooms", "room"])
                && let Ok(ctrl) = try_parse(ts, parse_player_ref)
                && matches!(
                    ctrl,
                    PlayerRef::You
                        | PlayerRef::ThatPlayer
                        | PlayerRef::AnyOpponent
                        | PlayerRef::AnyPlayer
                )
                && ts.eat_any_word(&["control", "controls"])
            {
                return Some(ConditionExpr::UnlockedDoorsAtLeast {
                    player: ctrl,
                    min_count: u8::try_from(min_count.max(1)).unwrap_or(1),
                    different_names,
                });
            }
            ts.restore(rcp);
        }
        // `there are <N> or more [<kind>] counters (on <subj> | among <flt>)`
        {
            let ccp = ts.checkpoint();
            if let Some(kind) = eat_optional_counter_kind(ts) {
                if ts.eat_word("on")
                    && let Ok(subject) = try_parse(ts, parse_subject_ref)
                {
                    return Some(cmp_cond(
                        ValueExpr::CounterCount {
                            subject: Box::new(subject),
                            kind,
                        },
                        CompareOp::Ge,
                        ValueExpr::Const(i32::from(min_count)),
                    ));
                }
                if ts.eat_word("among")
                    && let Ok(flt) = try_parse(ts, parse_object_filter)
                {
                    return Some(cmp_cond(
                        ValueExpr::CounterCount {
                            subject: Box::new(SubjectRef::All(Box::new(flt))),
                            kind,
                        },
                        CompareOp::Ge,
                        ValueExpr::Const(i32::from(min_count)),
                    ));
                }
            }
            ts.restore(ccp);
        }
        if let Ok(mut flt) = try_parse(ts, parse_object_filter) {
            {
                let acp = ts.checkpoint();
                let directly = ts.eat_word("directly");
                if ts.eat_word("above")
                    && let Some(subj) = if ts.eat_tilde() {
                        Some(SubjectRef::SelfObject)
                    } else if ts.eat_word("it") {
                        Some(SubjectRef::Anaphora(AnaphoraRef::It))
                    } else {
                        None
                    }
                {
                    let gcp = ts.checkpoint();
                    let zone_owner = if ts.eat_word("in")
                        && let Ok(z) = try_parse(ts, parse_zone_ref)
                        && z.zone == ZoneKind::Graveyard
                    {
                        z.owner
                    } else {
                        ts.restore(gcp);
                        ZoneOwner::Default
                    };
                    return Some(ConditionExpr::SubjectCheck {
                        subject: Box::new(subj),
                        kind: SubjectConditionKind::CardsAboveInGraveyard {
                            zone_owner,
                            filter: Box::new(flt),
                            min_count: u8::try_from(min_count.max(1)).unwrap_or(1),
                            directly,
                        },
                    });
                }
                ts.restore(acp);
            }
            let _ = ts.eat_word("total");
            let zone = if let Some(z) = flt.zones.pop() {
                Some(z)
            } else if ts.eat_word("in") {
                try_parse(ts, parse_zone_ref).ok()
            } else {
                None
            };
            if let Some(zone) = zone {
                return Some(ConditionExpr::ZoneHasCount {
                    filter: Box::new(flt),
                    zone,
                    min_count,
                });
            }
            return Some(cmp_cond(
                ValueExpr::Count(Box::new(flt)),
                CompareOp::Ge,
                ValueExpr::Const(i32::from(min_count)),
            ));
        }
    }
    ts.restore(cp);
    None
}

/// Parse extended compositional condition families (called as fallback after core/player/subject rules).
pub(super) fn parse_extended_condition(ts: &mut TokenStream<'_>) -> PResult<ConditionExpr> {
    // Turn / phase / step checks
    if ts.eat_any_phrase(&[
        &["it", "isn't", "your", "turn"],
        &["it's", "an", "opponent's", "turn"],
    ]) {
        return Ok(not_cond(ConditionExpr::Flag(ConditionFlag::IsYourTurn)));
    }
    const STEP_CHECKS: &[(&[&str], TurnStepAst, bool)] = &[
        (
            &["it's", "your", "precombat", "main", "phase"],
            TurnStepAst::PrecombatMain,
            false,
        ),
        (
            &["it's", "your", "postcombat", "main", "phase"],
            TurnStepAst::PostcombatMain,
            false,
        ),
        (
            &["it's", "your", "main", "phase"],
            TurnStepAst::MainPhase,
            false,
        ),
        (
            &["it", "isn't", "your", "main", "phase"],
            TurnStepAst::MainPhase,
            true,
        ),
        (
            &["it's", "not", "your", "main", "phase"],
            TurnStepAst::MainPhase,
            true,
        ),
        (&["it's", "your", "upkeep"], TurnStepAst::Upkeep, false),
        (
            &["it's", "your", "draw", "step"],
            TurnStepAst::DrawStep,
            false,
        ),
        (
            &["it's", "your", "end", "step"],
            TurnStepAst::EndStep,
            false,
        ),
    ];
    for &(phrase, step, neg) in STEP_CHECKS {
        if ts.eat_phrase(phrase) {
            let base = ConditionExpr::And(
                Box::new(ConditionExpr::Flag(ConditionFlag::IsYourTurn)),
                Box::new(ConditionExpr::EventCheck(EventCheckKind::DuringStep(step))),
            );
            return Ok(if neg { not_cond(base) } else { base });
        }
    }

    // Meld ownership + control check: `you both own and control (~ and <flt> | <subj>)`
    {
        let mcp = ts.checkpoint();
        if ts.eat_phrase(&["you", "both", "own", "and", "control"]) {
            let t_cp = ts.checkpoint();
            if ts.eat_tilde()
                && ts.eat_word("and")
                && let Ok(mut flt) = try_parse(ts, parse_object_filter)
            {
                // Consume optional lowercase-prefix apostrophe title fragment (e.g., `x'Y...`)
                if let Some(w) = ts.peek_word()
                    && let Some((_, tail)) = w.split_once('\'')
                    && tail.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                {
                    ts.next_word();
                }
                flt.predicates
                    .push(FilterPredicate::OwnedAndControlledByYou);
                return Ok(ConditionExpr::And(
                    Box::new(ConditionExpr::SubjectMatches {
                        subject: Box::new(SubjectRef::SelfObject),
                        filter: Box::new(ObjectFilter {
                            controller: Some(ControllerRelation::You),
                            owner: Some(ControllerRelation::OwnerYou),
                            predicates: vec![FilterPredicate::OwnedAndControlledByYou],
                            ..Default::default()
                        }),
                    }),
                    Box::new(ConditionExpr::Controls {
                        player: PlayerRef::You,
                        filter: Box::new(flt),
                        min_count: 1,
                    }),
                ));
            }
            ts.restore(t_cp);
            if let Ok(subj) = try_parse(ts, parse_subject_ref)
                && at_cond_boundary(ts)
            {
                return Ok(ConditionExpr::And(
                    Box::new(ConditionExpr::ControlsSubject {
                        player: PlayerRef::You,
                        subject: Box::new(subj.clone()),
                    }),
                    Box::new(ConditionExpr::SubjectMatches {
                        subject: Box::new(subj),
                        filter: Box::new(ObjectFilter {
                            owner: Some(ControllerRelation::OwnerYou),
                            predicates: vec![FilterPredicate::OwnedAndControlledByYou],
                            ..Default::default()
                        }),
                    }),
                ));
            }
        }
        ts.restore(mcp);
    }

    // Cards exiled with source: `<N> or more cards have been exiled with ~`
    {
        let ecp = ts.checkpoint();
        if let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["or", "more", "cards", "have", "been", "exiled", "with"])
            && (ts.eat_tilde() || ts.eat_word("it"))
        {
            return Ok(cmp_cond(
                ValueExpr::Count(Box::new(ObjectFilter {
                    any_card: true,
                    flags: FilterFlags::EXILED_WITH_SELF,
                    ..Default::default()
                })),
                CompareOp::Ge,
                ValueExpr::Const(n),
            ));
        }
        ts.restore(ecp);
    }

    // Monarch checks
    if ts.eat_any_phrase(&[
        &["you're", "not", "the", "monarch"],
        &["you", "aren't", "the", "monarch"],
    ]) {
        return Ok(not_cond(player_check(
            PlayerRef::You,
            PlayerConditionKind::IsMonarch,
        )));
    }
    if ts.eat_any_phrase(&[
        &["they're", "not", "the", "monarch"],
        &["they", "aren't", "the", "monarch"],
    ]) {
        return Ok(not_cond(player_check(
            PlayerRef::ThatPlayer,
            PlayerConditionKind::IsMonarch,
        )));
    }
    if ts.eat_phrase(&["you're", "the", "monarch"]) {
        return Ok(player_check(PlayerRef::You, PlayerConditionKind::IsMonarch));
    }
    if ts.eat_phrase(&["they're", "the", "monarch"]) {
        return Ok(player_check(
            PlayerRef::ThatPlayer,
            PlayerConditionKind::IsMonarch,
        ));
    }
    {
        let pcp = ts.checkpoint();
        if let Ok(player) = try_parse(ts, parse_player_ref) {
            if ts.eat_any_phrase(&[&["is", "the", "monarch"], &["are", "the", "monarch"]]) {
                return Ok(player_check(player, PlayerConditionKind::IsMonarch));
            }
            if ts.eat_any_phrase(&[&["is", "poisoned"], &["are", "poisoned"]]) {
                return Ok(player_check(player, PlayerConditionKind::Poisoned));
            }
        }
        ts.restore(pcp);
    }

    // Mana spent comparisons
    {
        let mcp = ts.checkpoint();
        if ts.eat_phrase(&["another", "player", "spent", "mana", "to", "cast"])
            && eat_was_cast_target(ts)
        {
            return Ok(ConditionExpr::Flag(
                ConditionFlag::AnotherPlayerSpentManaToCast,
            ));
        }
        ts.restore(mcp);
        if ts.eat_phrase(&["the", "amount", "of", "mana", "spent", "to", "cast"])
            && let Ok(subj) = try_parse(ts, parse_subject_ref)
            && ts.eat_phrase(&["was", "less", "than", "its", "mana", "value"])
        {
            return Ok(cmp_cond(
                ValueExpr::ManaPaidThisWay,
                CompareOp::Lt,
                obj_stat_val(subj, StatKind::ManaValue),
            ));
        }
        ts.restore(mcp);
        if ts.eat_phrase(&["no", "mana", "was", "spent", "to", "cast"])
            && let Ok(subj) = try_parse(ts, parse_subject_ref)
        {
            return Ok(ConditionExpr::SubjectCheck {
                subject: Box::new(subj),
                kind: SubjectConditionKind::NotCastOrNoManaSpent,
            });
        }
        ts.restore(mcp);
        if ts.eat_phrase(&["at", "least"])
            && let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["mana", "was", "spent", "to", "cast"])
            && eat_was_cast_target(ts)
        {
            return Ok(cmp_cond(
                ValueExpr::ManaPaidThisWay,
                CompareOp::Ge,
                ValueExpr::Const(n),
            ));
        }
        ts.restore(mcp);
        if let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["or", "more", "mana", "from"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["was", "spent", "to", "cast"])
            && eat_was_cast_target(ts)
        {
            return Ok(cmp_cond(
                ValueExpr::ManaSpentFromFilter(Box::new(flt)),
                CompareOp::Ge,
                ValueExpr::Const(n),
            ));
        }
        ts.restore(mcp);
        if let Some(mc) = ts.eat_mana_cost()
            && ts.eat_phrase(&["wasn't", "spent", "to", "cast"])
            && eat_was_cast_target(ts)
        {
            return Ok(not_cond(ConditionExpr::EventCheck(
                EventCheckKind::ManaCostSpent(mc),
            )));
        }
        ts.restore(mcp);
        if ts.eat_phrase(&["mana", "from"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && ts.eat_any_phrase(&[
                &["was", "spent", "to", "activate", "this", "ability"],
                &["was", "spent", "to", "cast", "it", "or", "activate", "it"],
            ])
        {
            return Ok(ConditionExpr::FilterCheck {
                filter: Box::new(flt),
                kind: FilterConditionKind::ManaSpentFrom,
                value: 1,
            });
        }
        ts.restore(mcp);
    }

    // Energy paid this way
    {
        let ecp = ts.checkpoint();
        let _ = ts.eat_phrase(&["you", "paid"]);
        if let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["or", "more"])
            && matches!(
                ts.peek().map(|t| &t.kind),
                Some(TokenKind::Mana(ManaSymbol::Energy))
            )
        {
            ts.next_tok();
            if ts.eat_any_phrase(&[&["this", "way"], &["was", "paid", "this", "way"]]) {
                return Ok(cmp_cond(
                    ValueExpr::PriorActionCount(PriorActionKind::EnergyPaidThisWay),
                    CompareOp::Ge,
                    ValueExpr::Const(n),
                ));
            }
        }
        ts.restore(ecp);
    }

    // Energy paid or lost this turn (`you've paid or lost <N> or more {E} this turn`)
    {
        let ecp = ts.checkpoint();
        if eat_you_have_or_past(ts)
            && ts.eat_any_phrase(&[&["paid", "or", "lost"], &["lost", "or", "paid"]])
        {
            let at_least = ts.eat_phrase(&["at", "least"]);
            if let Some(n) = ts.next_number(false) {
                let op = if !at_least && ts.eat_any_phrase(&[&["or", "fewer"], &["or", "less"]]) {
                    CompareOp::Le
                } else {
                    if !at_least {
                        let _ = ts.eat_phrase(&["or", "more"]);
                    }
                    CompareOp::Ge
                };
                if matches!(
                    ts.peek().map(|t| &t.kind),
                    Some(TokenKind::Mana(ManaSymbol::Energy))
                ) {
                    ts.next_tok();
                    if ts.eat_phrase(&["this", "turn"]) {
                        return Ok(cmp_cond(
                            ValueExpr::EnergyTurnCount {
                                player: PlayerRef::You,
                                paid: true,
                                lost: true,
                            },
                            op,
                            ValueExpr::Const(n),
                        ));
                    }
                }
            }
        }
        ts.restore(ecp);
    }

    // Possessive stat comparisons
    {
        let scp = ts.checkpoint();
        const POSS_ANAPHORA: &[(&[&str], AnaphoraRef)] = &[
            (&["its"], AnaphoraRef::It),
            (&["his"], AnaphoraRef::It),
            (&["her"], AnaphoraRef::It),
            (&["the", "card's"], AnaphoraRef::ThatCard),
            (&["the", "discovered", "card's"], AnaphoraRef::ThatCard),
            (&["the", "revealed", "card's"], AnaphoraRef::ThatCard),
            (
                &["the", "sacrificed", "creature's"],
                AnaphoraRef::SacrificedObject,
            ),
            (
                &["the", "sacrificed", "permanent's"],
                AnaphoraRef::SacrificedObject,
            ),
            (&["that", "creature's"], AnaphoraRef::ThatCreature),
            (&["that", "card's"], AnaphoraRef::ThatCard),
            (&["that", "spell's"], AnaphoraRef::ThatSpell),
        ];
        if let Some(anaph) = eat_table(ts, POSS_ANAPHORA)
            && let Some(stat) = eat_stat_kind(ts)
            && ts.eat_any_word(&["is", "was"])
        {
            if stat == StatKind::Power && ts.eat_word("negative") && at_cond_boundary(ts) {
                return Ok(ConditionExpr::HasNegativePower(Box::new(
                    SubjectRef::Anaphora(anaph),
                )));
            }
            if stat == StatKind::Power
                && ts.eat_phrase(&["different", "from", "its", "base"])
                && eat_stat_kind(ts) == Some(StatKind::Power)
            {
                return Ok(ConditionExpr::SubjectCheck {
                    subject: Box::new(SubjectRef::Anaphora(anaph)),
                    kind: SubjectConditionKind::StatDifferentFromBase(StatKind::Power),
                });
            }
            let prefix_op = eat_prefix_cmp_op(ts, true, true);
            if let Ok(rhs) = try_parse(ts, parse_value_expr) {
                let op = prefix_op.unwrap_or_else(|| eat_suffix_cmp_op(ts, true, true));
                return Ok(cmp_cond(
                    obj_stat_val(SubjectRef::Anaphora(anaph), stat),
                    op,
                    rhs,
                ));
            }
        }
        ts.restore(scp);
        // `(~'s | <subj>'s) power (is|was) negative`
        {
            let neg_subj = if ts.eat_tilde() && ts.eat_word("'s") {
                Some(SubjectRef::SelfObject)
            } else if ts.eat_phrase(&["that", "permanent's"]) {
                Some(SubjectRef::Anaphora(AnaphoraRef::ThatPermanent))
            } else if ts.eat_phrase(&["enchanted", "creature's"]) {
                Some(SubjectRef::Anaphora(AnaphoraRef::EnchantedCreature))
            } else if ts.eat_phrase(&["equipped", "creature's"]) {
                Some(SubjectRef::Anaphora(AnaphoraRef::EquippedCreature))
            } else if let Ok(s) = try_parse(ts, parse_subject_ref)
                && ts.eat_word("'s")
            {
                Some(s)
            } else {
                None
            };
            if let Some(subj) = neg_subj
                && ts.eat_word("power")
                && ts.eat_any_word(&["is", "was"])
                && ts.eat_word("negative")
                && at_cond_boundary(ts)
            {
                return Ok(ConditionExpr::HasNegativePower(Box::new(subj)));
            }
        }
        ts.restore(scp);
    }

    // Creature / permanent death & damage-dealt turn checks
    {
        let dcp = ts.checkpoint();
        if ts.eat_phrase(&["no", "creatures", "died", "this", "turn"]) {
            return Ok(not_cond(ConditionExpr::PlayerTurnEvent {
                player: PlayerRef::AnyPlayer,
                event: TurnEventKind::CreatureDied,
                filter: None,
                min_count: 1,
            }));
        }
        if let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&[
                "or",
                "more",
                "creatures",
                "died",
                "under",
                "your",
                "control",
                "this",
                "turn",
            ])
        {
            return Ok(ConditionExpr::PlayerTurnEvent {
                player: PlayerRef::You,
                event: TurnEventKind::CreatureDied,
                filter: None,
                min_count: to_min_u16(n),
            });
        }
        ts.restore(dcp);
        if let Ok(flt) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&[
                "died",
                "under",
                "an",
                "opponent's",
                "control",
                "this",
                "turn",
            ])
        {
            return Ok(ConditionExpr::PlayerTurnEvent {
                player: PlayerRef::AnyOpponent,
                event: TurnEventKind::CreatureDied,
                filter: Some(Box::new(flt)),
                min_count: 1,
            });
        }
        ts.restore(dcp);
    }

    // Player / subject dealt damage this turn
    {
        let dmg_cp = ts.checkpoint();
        if let Ok(player) = try_parse(ts, parse_player_ref)
            && ts.eat_any_phrase(&[&["was", "dealt"], &["were", "dealt"]])
            && let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["or", "more", "damage", "this", "turn"])
        {
            return Ok(cmp_cond(
                ValueExpr::DamageDealtToPlayerThisTurn(player),
                CompareOp::Ge,
                ValueExpr::Const(n),
            ));
        }
        ts.restore(dmg_cp);
        let is_tilde = ts.eat_tilde();
        if (is_tilde || ts.eat_word("it")) && ts.eat_phrase(&["was", "dealt"]) {
            let combat_only = ts.eat_word("combat");
            if ts.eat_phrase(&["damage", "this", "turn"]) {
                return Ok(ConditionExpr::SubjectCheck {
                    subject: Box::new(if is_tilde {
                        SubjectRef::SelfObject
                    } else {
                        SubjectRef::Anaphora(AnaphoraRef::It)
                    }),
                    kind: SubjectConditionKind::DealtDamageThisTurn {
                        combat_only,
                        to_opponent_only: false,
                    },
                });
            }
        }
        ts.restore(dmg_cp);
    }

    // `you played a land this turn` / `you've cast both a <flt1> and a <flt2> this turn`
    {
        let lcp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["you", "played", "a", "land", "this", "turn"],
            &["you've", "played", "a", "land", "this", "turn"],
        ]) && at_cond_boundary(ts)
        {
            return Ok(player_check(
                PlayerRef::You,
                PlayerConditionKind::PlayedLandThisTurn,
            ));
        }
        ts.restore(lcp);
    }
    {
        let ccp = ts.checkpoint();
        if ts.eat_any_phrase(&[&["you've", "cast", "both"], &["you", "cast", "both"]])
            && let Ok(f1) = try_parse(ts, parse_object_filter)
            && ts.eat_word("and")
            && let Ok(f2) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["this", "turn"])
        {
            return Ok(ConditionExpr::And(
                Box::new(ConditionExpr::PlayerTurnEvent {
                    player: PlayerRef::You,
                    event: TurnEventKind::SpellCast,
                    filter: Some(Box::new(f1)),
                    min_count: 1,
                }),
                Box::new(ConditionExpr::PlayerTurnEvent {
                    player: PlayerRef::You,
                    event: TurnEventKind::SpellCast,
                    filter: Some(Box::new(f2)),
                    min_count: 1,
                }),
            ));
        }
        ts.restore(ccp);
    }

    // Hand size / hand contents / comparative control & life
    if ts.eat_phrase(&["you", "have", "a", "card", "in", "hand"]) {
        return Ok(cmp_cond(
            player_stat_val(PlayerRef::You, PlayerStatKind::CardsInHand),
            CompareOp::Ge,
            ValueExpr::Const(1),
        ));
    }
    {
        let hcp = ts.checkpoint();
        if ts.eat_phrase(&["you", "have", "no"])
            && let Ok(mut flt) = try_parse(ts, parse_object_filter)
        {
            let had_hand_zone = flt.zones.iter().any(|z| {
                z.zone == ZoneKind::Hand && matches!(z.owner, ZoneOwner::You | ZoneOwner::Default)
            });
            if had_hand_zone {
                flt.zones.retain(|z| {
                    !(z.zone == ZoneKind::Hand
                        && matches!(z.owner, ZoneOwner::You | ZoneOwner::Default))
                });
            }
            if had_hand_zone || ts.eat_any_phrase(&[&["in", "your", "hand"], &["in", "hand"]]) {
                return Ok(not_cond(ConditionExpr::ZoneHasCount {
                    filter: Box::new(flt),
                    zone: ZoneRef {
                        zone: ZoneKind::Hand,
                        owner: ZoneOwner::You,
                    },
                    min_count: 1,
                }));
            }
        }
        ts.restore(hcp);
        if let Ok(player) = try_parse(ts, parse_player_ref) {
            let p_after = ts.checkpoint();
            if ts.eat_any_phrase(&[&["has", "at", "least"], &["have", "at", "least"]])
                && let Some(n) = ts.next_number(false)
                && ts.eat_word("more")
            {
                let stat_opt =
                    if ts.eat_any_phrase(&[&["cards", "in", "hand"], &["card", "in", "hand"]]) {
                        Some(PlayerStatKind::CardsInHand)
                    } else if ts.eat_word("life") {
                        Some(PlayerStatKind::LifeTotal)
                    } else {
                        None
                    };
                if let Some(stat) = stat_opt
                    && ts.eat_word("than")
                    && let Ok(other) = try_parse(ts, parse_player_ref)
                {
                    let _ = ts.eat_any_word(&["do", "does"]);
                    return Ok(cmp_cond(
                        player_stat_val(player, stat),
                        CompareOp::Ge,
                        ValueExpr::Add(
                            Box::new(player_stat_val(other, stat)),
                            Box::new(ValueExpr::Const(n)),
                        ),
                    ));
                }
            }
            ts.restore(p_after);
            if ts.eat_any_phrase(&[&["has", "more", "than"], &["have", "more", "than"]])
                && let Some(n) = ts.next_number(false)
                && ts.eat_any_phrase(&[&["cards", "in", "hand"], &["card", "in", "hand"]])
            {
                return Ok(cmp_cond(
                    player_stat_val(player, PlayerStatKind::CardsInHand),
                    CompareOp::Gt,
                    ValueExpr::Const(n),
                ));
            }
            ts.restore(p_after);
            if ts.eat_any_phrase(&[
                &[
                    "has", "more", "cards", "in", "hand", "than", "each", "other", "player",
                ],
                &[
                    "have", "more", "cards", "in", "hand", "than", "each", "other", "player",
                ],
            ]) {
                return Ok(cmp_cond(
                    player_stat_val(player, PlayerStatKind::CardsInHand),
                    CompareOp::Gt,
                    player_stat_val(PlayerRef::EachOtherPlayer, PlayerStatKind::CardsInHand),
                ));
            }
            ts.restore(p_after);
            if ts.eat_any_phrase(&[&["control", "fewer"], &["controls", "fewer"]])
                && let Ok(filter) = try_parse(ts, parse_object_filter)
                && ts.eat_word("than")
                && let Ok(other) = try_parse(ts, parse_player_ref)
            {
                return Ok(ConditionExpr::ControlsMoreThan {
                    player: other,
                    other: player,
                    filter: Box::new(filter),
                });
            }
            ts.restore(p_after);
            if ts.eat_any_phrase(&[
                &["has", "less", "life", "than"],
                &["have", "less", "life", "than"],
            ]) && let Ok(other) = try_parse(ts, parse_player_ref)
            {
                return Ok(cmp_cond(
                    player_stat_val(player, PlayerStatKind::LifeTotal),
                    CompareOp::Lt,
                    player_stat_val(other, PlayerStatKind::LifeTotal),
                ));
            }
        }
        ts.restore(hcp);
    }

    // Cast / keyword cost / not-cast-from-hand
    {
        let ccp = ts.checkpoint();
        if (ts.eat_tilde() || ts.eat_word("it"))
            && ts.eat_phrase(&["wasn't", "cast", "from", "your", "hand"])
        {
            return Ok(not_cond(ConditionExpr::Flag(
                ConditionFlag::WasCastFromHand,
            )));
        }
        ts.restore(ccp);
    }
    {
        let kcp = ts.checkpoint();
        if ts.eat_any_word(&["his", "her"])
            && let Ok(kw) = try_parse(ts, parse_keyword_kind)
            && ts.eat_phrase(&["cost", "was", "paid"])
        {
            let _ = ts.eat_phrase(&["this", "turn"]);
            return Ok(ConditionExpr::EventCheck(EventCheckKind::KeywordCostPaid(
                kw,
            )));
        }
        ts.restore(kcp);
        if ts.eat_phrase(&["they", "were", "cast", "using"])
            && let Ok(kw) = try_parse(ts, parse_keyword_kind)
        {
            let _ = ts.eat_word("cost");
            return Ok(ConditionExpr::EventCheck(EventCheckKind::KeywordCostPaid(
                kw,
            )));
        }
        ts.restore(kcp);
    }

    // `any of those cards remain(s) exiled` / `any of those cards shares a <prop> with <subj>`
    if ts.eat_any_phrase(&[
        &["any", "of", "those", "cards", "remain", "exiled"],
        &["any", "of", "them", "remain", "exiled"],
    ]) {
        return Ok(ConditionExpr::SubjectCheck {
            subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::Them)),
            kind: SubjectConditionKind::RemainsExiled,
        });
    }
    {
        let acp = ts.checkpoint();
        const SHARE_PROPS: &[(&[&str], SharedProperty)] = &[
            (&["card", "type"], SharedProperty::CardType),
            (&["creature", "type"], SharedProperty::CreatureType),
            (&["color"], SharedProperty::Color),
        ];
        if ts.eat_phrase(&["any", "of", "those", "cards", "shares", "a"])
            && let Some(kind) = eat_table(ts, SHARE_PROPS)
            && ts.eat_word("with")
            && let Ok(other) = try_parse(ts, parse_subject_ref)
        {
            return Ok(ConditionExpr::SharesTypeWith {
                subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::ThoseCards)),
                other: Box::new(other),
                kind,
            });
        }
        ts.restore(acp);
    }

    // `there's another <flt> on the battlefield`
    {
        let tcp = ts.checkpoint();
        if ts.eat_phrase(&["there's", "another"])
            && let Ok(mut flt) = try_parse(ts, parse_object_filter)
            && (ts.eat_phrase(&["on", "the", "battlefield"])
                || flt.zones.iter().any(|z| z.zone == ZoneKind::Battlefield))
        {
            flt.flags = flt.flags.union(FilterFlags::EXCLUDE_SELF);
            return Ok(ConditionExpr::ZoneHasCount {
                filter: Box::new(flt),
                zone: ZoneRef {
                    zone: ZoneKind::Battlefield,
                    owner: ZoneOwner::Default,
                },
                min_count: 1,
            });
        }
        ts.restore(tcp);
    }

    // `no <flt> were revealed/removed/discarded this way` / `fewer than <N> <flt> were discarded this way`
    {
        let ncp = ts.checkpoint();
        if ts.eat_word("no") {
            if ts.eat_phrase(&["counters", "were", "removed", "this", "way"]) {
                return Ok(not_cond(prior_event(
                    PriorActionKind::CountersRemovedThisWay,
                )));
            }
            const NO_PRIOR_ACTS: &[(&[&str], PriorActionKind)] = &[
                (
                    &["revealed", "this", "way"],
                    PriorActionKind::RevealedThisWay,
                ),
                (
                    &["discarded", "this", "way"],
                    PriorActionKind::DiscardedThisWay,
                ),
                (&["exiled", "this", "way"], PriorActionKind::ExiledThisWay),
                (
                    &["destroyed", "this", "way"],
                    PriorActionKind::DestroyedThisWay,
                ),
            ];
            if let Ok(flt) = try_parse(ts, parse_object_filter)
                && ts.eat_any_word(&["were", "was"])
                && let Some(action) = eat_table(ts, NO_PRIOR_ACTS)
            {
                return Ok(not_cond(ConditionExpr::PriorActionMatched {
                    action,
                    filter: Box::new(flt),
                }));
            }
        }
        ts.restore(ncp);
        if ts.eat_phrase(&["fewer", "than"])
            && let Some(n) = ts.next_number(false)
            && let Ok(mut flt) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["were", "discarded", "this", "way"])
        {
            flt.predicates.push(FilterPredicate::AffectedByPriorAction(
                PriorActionKind::DiscardedThisWay,
            ));
            return Ok(cmp_cond(
                ValueExpr::Count(Box::new(flt)),
                CompareOp::Lt,
                ValueExpr::Const(n),
            ));
        }
        ts.restore(ncp);
    }

    // `<player> [didn't] <verb> [no | <count_cmp>] <flt> [<zone_dest>] this way`
    {
        let pcp = ts.checkpoint();
        const PLAYER_PRIOR_VERBS: &[(&[&str], PriorActionKind)] = &[
            (&["discard"], PriorActionKind::DiscardedThisWay),
            (&["discards"], PriorActionKind::DiscardedThisWay),
            (&["discarded"], PriorActionKind::DiscardedThisWay),
            (&["return"], PriorActionKind::ReturnedThisWay),
            (&["returns"], PriorActionKind::ReturnedThisWay),
            (&["returned"], PriorActionKind::ReturnedThisWay),
            (&["reveal"], PriorActionKind::RevealedThisWay),
            (&["reveals"], PriorActionKind::RevealedThisWay),
            (&["revealed"], PriorActionKind::RevealedThisWay),
            (&["sacrifice"], PriorActionKind::SacrificedThisWay),
            (&["sacrifices"], PriorActionKind::SacrificedThisWay),
            (&["sacrificed"], PriorActionKind::SacrificedThisWay),
            (&["mill"], PriorActionKind::MilledThisWay),
            (&["mills"], PriorActionKind::MilledThisWay),
            (&["milled"], PriorActionKind::MilledThisWay),
            (&["draw"], PriorActionKind::DrawnThisWay),
            (&["draws"], PriorActionKind::DrawnThisWay),
            (&["drew"], PriorActionKind::DrawnThisWay),
            (&["exile"], PriorActionKind::ExiledThisWay),
            (&["exiles"], PriorActionKind::ExiledThisWay),
            (&["exiled"], PriorActionKind::ExiledThisWay),
            (&["destroy"], PriorActionKind::DestroyedThisWay),
            (&["destroys"], PriorActionKind::DestroyedThisWay),
            (&["destroyed"], PriorActionKind::DestroyedThisWay),
            (&["tap"], PriorActionKind::TappedThisWay),
            (&["taps"], PriorActionKind::TappedThisWay),
            (&["tapped"], PriorActionKind::TappedThisWay),
            (&["create"], PriorActionKind::CreatedThisWay),
            (&["creates"], PriorActionKind::CreatedThisWay),
            (&["created"], PriorActionKind::CreatedThisWay),
            (&["cast"], PriorActionKind::CastThisWay),
            (&["casts"], PriorActionKind::CastThisWay),
            (&["choose"], PriorActionKind::ChosenThisWay),
            (&["chooses"], PriorActionKind::ChosenThisWay),
            (&["chose"], PriorActionKind::ChosenThisWay),
            (
                &["gain", "control", "of"],
                PriorActionKind::GainedControlThisWay,
            ),
            (
                &["gains", "control", "of"],
                PriorActionKind::GainedControlThisWay,
            ),
            (
                &["gained", "control", "of"],
                PriorActionKind::GainedControlThisWay,
            ),
        ];
        if let Ok(player) = try_parse(ts, parse_player_ref) {
            let neg = ts.eat_any_word(&["didn't", "don't", "doesn't"]);
            if let Some(action) = eat_table(ts, PLAYER_PRIOR_VERBS) {
                let is_no = ts.eat_word("no");
                let count_cmp = if is_no {
                    None
                } else {
                    super::extended_extra::parse_counted_prefix(ts)
                };
                if let Ok(mut flt) = try_parse(ts, parse_object_filter) {
                    let dest_opt = crate::v2::parser::opt(ts, crate::v2::filter::parse_zone_dest);
                    if let Some((dest, _)) = dest_opt
                        && flt.zones.is_empty()
                    {
                        flt.zones.push(ZoneRef {
                            zone: dest.zone,
                            owner: dest.owner,
                        });
                    }
                    if ts.eat_phrase(&["this", "way"]) {
                        if neg
                            && action == PriorActionKind::DiscardedThisWay
                            && let Some((op @ (CompareOp::Eq | CompareOp::Ge), n)) = count_cmp
                        {
                            return Ok(ConditionExpr::DidntDiscardCountThisWay {
                                player,
                                filter: Box::new(flt),
                                op,
                                count: to_min_u16(n),
                            });
                        }
                        if let Some((op, n)) = count_cmp
                            && !(op == CompareOp::Ge && n == 1)
                        {
                            flt.predicates
                                .push(FilterPredicate::AffectedByPriorAction(action));
                            let base =
                                cmp_cond(ValueExpr::Count(Box::new(flt)), op, ValueExpr::Const(n));
                            return Ok(if neg { not_cond(base) } else { base });
                        }
                        let base = ConditionExpr::PriorActionMatched {
                            action,
                            filter: Box::new(flt),
                        };
                        return Ok(if neg || is_no { not_cond(base) } else { base });
                    }
                }
            }
        }
        ts.restore(pcp);
    }

    // `<subj | flt> dies / destroyed / returned / sacrificed this way` / `<subj> is on the stack / has a single target`
    {
        let wcp = ts.checkpoint();
        if let Ok(flt) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["dies", "this", "way"])
        {
            return Ok(ConditionExpr::PriorActionMatched {
                action: PriorActionKind::DestroyedThisWay,
                filter: Box::new(flt),
            });
        }
        ts.restore(wcp);
        if let Ok(subj) = try_parse(ts, parse_subject_ref) {
            const SUBJ_PRIOR_EVENTS: &[(&[&str], PriorActionKind)] = &[
                (
                    &["is", "destroyed", "this", "way"],
                    PriorActionKind::DestroyedThisWay,
                ),
                (
                    &["was", "destroyed", "this", "way"],
                    PriorActionKind::DestroyedThisWay,
                ),
                (
                    &[
                        "is", "returned", "to", "its", "owner's", "hand", "this", "way",
                    ],
                    PriorActionKind::ReturnedThisWay,
                ),
                (
                    &["is", "returned", "to", "your", "hand", "this", "way"],
                    PriorActionKind::ReturnedThisWay,
                ),
                (&["was", "sacrificed"], PriorActionKind::SacrificedThisWay),
            ];
            if let Some(kind) = eat_table(ts, SUBJ_PRIOR_EVENTS) {
                return Ok(prior_event(kind));
            }
            if ts.eat_phrase(&["is", "on", "the", "stack"]) {
                return Ok(ConditionExpr::InZone {
                    subject: Box::new(subj),
                    zone: ZoneRef {
                        zone: ZoneKind::Stack,
                        owner: ZoneOwner::Default,
                    },
                });
            }
            if ts.eat_phrase(&["has", "a", "single", "target"]) {
                return Ok(ConditionExpr::SubjectMatches {
                    subject: Box::new(subj),
                    filter: Box::new(ObjectFilter {
                        flags: FilterFlags::SINGLE_TARGET,
                        ..Default::default()
                    }),
                });
            }
        }
        ts.restore(wcp);
    }

    // `(<flt> | those creatures | those permanents | those cards) have total <stat> <N> (or greater | or more | or less | or fewer)`
    {
        let tcp = ts.checkpoint();
        let flt_opt = if ts.eat_phrase(&["those", "creatures"]) {
            Some(ObjectFilter {
                any_types: CardTypeMask::CREATURE,
                predicates: vec![FilterPredicate::AmongPriorCards],
                ..Default::default()
            })
        } else if ts.eat_phrase(&["those", "permanents"]) {
            Some(ObjectFilter {
                any_permanent: true,
                predicates: vec![FilterPredicate::AmongPriorCards],
                ..Default::default()
            })
        } else if ts.eat_phrase(&["those", "cards"]) {
            Some(ObjectFilter {
                any_card: true,
                predicates: vec![FilterPredicate::AmongPriorCards],
                ..Default::default()
            })
        } else {
            try_parse(ts, parse_object_filter).ok()
        };
        if let Some(flt) = flt_opt
            && ts.eat_any_phrase(&[&["have", "total"], &["has", "total"]])
            && let Some(stat) = eat_stat_kind(ts)
            && let Some(n) = ts.next_number(false)
        {
            let op = eat_suffix_cmp_op(ts, true, true);
            return Ok(cmp_cond(
                ValueExpr::AggregateStat {
                    op: AggregateOp::Sum,
                    stat,
                    filter: Box::new(flt),
                },
                op,
                ValueExpr::Const(n),
            ));
        }
        ts.restore(tcp);
    }

    if let Some(cond) = parse_pillar5_ring_and_subject_conditions(ts) {
        return Ok(cond);
    }
    if let Some(cond) = parse_pillar5_flag_and_vote_conditions(ts) {
        return Ok(cond);
    }
    if let Some(cond) = parse_wave2_flag_conditions(ts) {
        return Ok(cond);
    }
    if let Some(cond) = parse_wave3_flag_conditions(ts) {
        return Ok(cond);
    }

    super::extended_extra::parse_extended_extra(ts)
}

fn parse_pillar5_ring_and_subject_conditions(ts: &mut TokenStream<'_>) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();
    // `the Ring has[n't] tempted <player> [<N> or more times | at least <N> times | twice | once] [this game]`
    if ts.eat_phrase(&["the", "ring"]) {
        let neg = ts.eat_phrase(&["hasn't", "tempted"]);
        let pos = !neg && ts.eat_phrase(&["has", "tempted"]);
        if (neg || pos)
            && let Ok(player) = try_parse(ts, parse_player_ref)
        {
            let at_least = ts.eat_phrase(&["at", "least"]);
            let count_opt = if let Some(n) = ts.next_number(false) {
                if !at_least {
                    let _ = ts.eat_phrase(&["or", "more"]);
                }
                if ts.eat_any_word(&["times", "time"]) {
                    Some(u8::try_from(n.max(1)).unwrap_or(1))
                } else {
                    None
                }
            } else if ts.eat_word("twice") {
                let _ = ts.eat_phrase(&["or", "more"]);
                Some(2)
            } else if ts.eat_word("once") {
                let _ = ts.eat_phrase(&["or", "more"]);
                Some(1)
            } else if ts.peek_phrase(&["this", "game"]) || at_cond_boundary(ts) {
                Some(1)
            } else {
                None
            };
            if let Some(min_count) = count_opt {
                let _ = ts.eat_phrase(&["this", "game"]);
                let base = ConditionExpr::RingTemptedAtLeast { player, min_count };
                return Some(if neg { not_cond(base) } else { base });
            }
        }
    }
    ts.restore(cp);

    // `you (chose|choose) <flt> as (your|their|a) Ring-bearer`
    if ts.eat_word("you")
        && ts.eat_any_word(&["chose", "choose"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && ts.eat_word("as")
        && ts.eat_any_word(&["your", "their", "a"])
        && ts.eat_word("ring-bearer")
    {
        return Some(ConditionExpr::And(
            Box::new(ConditionExpr::SubjectMatches {
                subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::ThatCreature)),
                filter: Box::new(flt),
            }),
            Box::new(ConditionExpr::SubjectState {
                subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::ThatCreature)),
                state: ObjectStateKind::RingBearer,
            }),
        ));
    }
    ts.restore(cp);

    // `<filter> crewed <subject> this turn`
    if let Ok(flt) = try_parse(ts, parse_object_filter)
        && ts.eat_word("crewed")
        && let Ok(subj) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["this", "turn"])
    {
        return Some(ConditionExpr::SubjectCheck {
            subject: Box::new(subj),
            kind: SubjectConditionKind::CrewedByFilter(Box::new(flt)),
        });
    }
    ts.restore(cp);

    // `<filter> [you cast] [this turn] (was|were|wasn't|weren't) countered [by a spell or ability <player> controlled]`
    if let Ok(mut flt) = try_parse(ts, parse_object_filter) {
        if ts.eat_phrase(&["you", "cast"]) {
            flt.controller = Some(ControllerRelation::You);
        }
        let this_turn = ts.eat_phrase(&["this", "turn"]);
        let neg = ts.eat_any_phrase(&[&["wasn't", "countered"], &["weren't", "countered"]]);
        let pos = !neg && ts.eat_any_phrase(&[&["was", "countered"], &["were", "countered"]]);
        if neg || pos {
            let by_controller = super::player_subject::parse_countered_by_tail(ts);
            if at_cond_boundary(ts) {
                let base = ConditionExpr::SubjectCheck {
                    subject: Box::new(SubjectRef::Group(Box::new(flt))),
                    kind: SubjectConditionKind::WasCastSpellCountered {
                        by_controller,
                        this_turn,
                    },
                };
                return Some(if neg { not_cond(base) } else { base });
            }
        }
    }
    ts.restore(cp);

    None
}

fn eat_face_down_under_your_control(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["face", "down"]) && ts.eat_phrase(&["under", "your", "control"]) {
        return true;
    }
    ts.restore(cp);
    if ts.eat_phrase(&["under", "your", "control"]) && ts.eat_phrase(&["face", "down"]) {
        return true;
    }
    ts.restore(cp);
    false
}

fn is_bare_permanent_filter(flt: &ObjectFilter) -> bool {
    flt.any_permanent
        && flt.all_types.is_empty()
        && flt.any_types.is_empty()
        && flt.forbidden_types.is_empty()
        && flt.required_supertypes.is_empty()
        && flt.forbidden_supertypes.is_empty()
        && flt.subtypes.is_empty()
        && flt.forbidden_subtypes.is_empty()
        && flt.any_colors.is_empty()
        && flt.forbidden_colors.is_empty()
        && flt.color_arity.is_none()
        && flt.controller.is_none()
        && flt.owner.is_none()
        && flt.zones.is_empty()
        && flt.combat.is_none()
        && flt.tapped.is_none()
        && flt.token.is_none()
        && flt.required_keywords.is_empty()
        && flt.forbidden_keywords.is_empty()
        && flt.stat_bounds.is_empty()
        && flt.flags.is_empty()
        && flt.predicates.is_empty()
}

fn eat_or_turned_permanent_face_up(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_word("or")
        && ts.eat_phrase(&["you", "turned"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && is_bare_permanent_filter(&flt)
        && ts.eat_phrase(&["face", "up", "this", "turn"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_from_outside_hand(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["from", "anywhere", "other", "than"])
        && ts.eat_any_phrase(&[&["your", "hand"], &["their", "hand"]])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_you_have_or_past(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_word("you've") || ts.eat_phrase(&["you", "have"]) || ts.eat_word("you")
}

fn eat_or_activated_in_graveyard(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["or", "activated", "an", "ability", "of"])
        && ts.eat_phrase(&["a", "card", "in"])
        && let Ok(z) = try_parse(ts, parse_zone_ref)
        && z.zone == ZoneKind::Graveyard
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_was_spent_to_cast_target(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["was", "spent", "to", "cast"]) && eat_was_cast_target(ts) {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_has_the_initiative(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["has", "the", "initiative"])
}

fn eat_with_this_ability_this_turn(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["with", "this", "ability", "this", "turn"])
}

fn try_parse_vote_outcome(ts: &mut TokenStream<'_>) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();
    let mut words: Vec<&str> = Vec::with_capacity(3);
    for _ in 0..3 {
        let Some(w) = ts.next_word() else {
            break;
        };
        words.push(w);
        if ts.eat_any_phrase(&[
            &["gets", "more", "votes"],
            &["got", "more", "votes"],
            &["gets", "the", "most", "votes"],
            &["got", "the", "most", "votes"],
        ]) {
            let tied_wins = ts.eat_any_phrase(&[
                &["or", "the", "vote", "is", "tied"],
                &["or", "if", "the", "vote", "is", "tied"],
                &["or", "is", "tied", "for", "most", "votes"],
            ]);
            return Some(ConditionExpr::VoteOutcome {
                option_name: words.join(" "),
                tied_wins,
            });
        }
    }
    ts.restore(cp);
    None
}

fn parse_pillar5_flag_and_vote_conditions(ts: &mut TokenStream<'_>) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();

    // `your opponent guessed right/wrong`
    if ts.eat_phrase(&["your", "opponent"]) && ts.eat_any_word(&["guessed", "guess", "guesses"]) {
        if ts.eat_any_word(&["right", "correctly"]) {
            return Some(player_check(
                PlayerRef::AnyOpponent,
                PlayerConditionKind::GuessedCorrectly,
            ));
        }
        if ts.eat_any_word(&["wrong", "incorrectly"]) {
            return Some(not_cond(player_check(
                PlayerRef::AnyOpponent,
                PlayerConditionKind::GuessedCorrectly,
            )));
        }
    }
    ts.restore(cp);

    // Bare relative-clause player predicates (`received no votes`, `didn't choose the lowest number`,
    // `controls more permanents than each other player`)
    if ts.eat_any_phrase(&[&["received", "no", "votes"], &["got", "no", "votes"]]) {
        return Some(player_check(
            PlayerRef::ThatPlayer,
            PlayerConditionKind::ReceivedNoVotes,
        ));
    }
    if ts.eat_phrase(&["didn't", "choose", "the", "lowest", "number"]) {
        return Some(not_cond(player_check(
            PlayerRef::ThatPlayer,
            PlayerConditionKind::ChoseLowestNumber,
        )));
    }
    if ts.eat_phrase(&["chose", "the", "lowest", "number"]) {
        return Some(player_check(
            PlayerRef::ThatPlayer,
            PlayerConditionKind::ChoseLowestNumber,
        ));
    }
    if ts.eat_any_phrase(&[
        &["controls", "more", "permanents"],
        &["control", "more", "permanents"],
    ]) && ts.eat_phrase(&["than", "each", "other", "player"])
    {
        return Some(player_check(
            PlayerRef::ThatPlayer,
            PlayerConditionKind::ControlsMorePermanentsThanEachOther,
        ));
    }
    ts.restore(cp);

    // `you or a player you're attacking has the initiative`
    if ts.eat_phrase(&["you", "or", "a", "player"])
        && ts.eat_phrase(&["you're", "attacking"])
        && eat_has_the_initiative(ts)
    {
        return Some(player_check(
            PlayerRef::You,
            PlayerConditionKind::HasInitiativeOrAttackingHasInitiative,
        ));
    }
    ts.restore(cp);

    // `life was paid to activate (it | this ability)`
    if ts.eat_phrase(&["life", "was", "paid", "to", "activate"])
        && ts.eat_any_phrase(&[&["it"], &["this", "ability"]])
    {
        return Some(ConditionExpr::Flag(ConditionFlag::LifePaidToActivate));
    }
    ts.restore(cp);

    // `{S} of any of that spell's colors was spent to cast (it | ~ | this spell)`
    if matches!(
        ts.peek().map(|t| &t.kind),
        Some(TokenKind::Mana(ManaSymbol::Snow))
    ) {
        ts.next_tok();
        if ts.eat_phrase(&["of", "any", "of", "that", "spell's", "colors"])
            && eat_was_spent_to_cast_target(ts)
        {
            return Some(ConditionExpr::Flag(
                ConditionFlag::SnowManaOfSpellColorSpent,
            ));
        }
    }
    ts.restore(cp);

    // `you haven't added mana with this ability this turn`
    if ts.eat_phrase(&["you", "haven't", "added", "mana"]) && eat_with_this_ability_this_turn(ts) {
        return Some(ConditionExpr::Flag(
            ConditionFlag::HaventAddedManaWithThisAbility,
        ));
    }
    ts.restore(cp);

    // `it wasn't put onto the battlefield with this ability`
    if ts.eat_phrase(&["it", "wasn't", "put", "onto", "the", "battlefield"])
        && ts.eat_phrase(&["with", "this", "ability"])
    {
        return Some(ConditionExpr::Flag(
            ConditionFlag::NotPutOntoBattlefieldWithThisAbility,
        ));
    }
    ts.restore(cp);

    // `you haven't activated an exhaust ability this turn`
    if ts.eat_phrase(&["you", "haven't", "activated"])
        && ts.eat_phrase(&["an", "exhaust", "ability", "this", "turn"])
    {
        return Some(ConditionExpr::Flag(
            ConditionFlag::HaventActivatedExhaustThisTurn,
        ));
    }
    ts.restore(cp);

    // `you've scried or surveilled this turn`
    if eat_you_have_or_past(ts) && ts.eat_phrase(&["scried", "or", "surveilled", "this", "turn"]) {
        return Some(ConditionExpr::Flag(
            ConditionFlag::ScriedOrSurveilledThisTurn,
        ));
    }
    ts.restore(cp);

    // `you've played a land or cast a spell [this turn] from anywhere other than your hand [this turn]`
    if eat_you_have_or_past(ts)
        && ts.eat_phrase(&["played", "a", "land", "or", "cast", "a", "spell"])
    {
        let before_turn = ts.eat_phrase(&["this", "turn"]);
        if eat_from_outside_hand(ts) {
            let after_turn = ts.eat_phrase(&["this", "turn"]);
            if before_turn || after_turn {
                return Some(ConditionExpr::Flag(
                    ConditionFlag::PlayedOrCastOutsideHandThisTurn,
                ));
            }
        }
    }
    ts.restore(cp);

    // `you've cast a spell from <graveyard> or activated an ability of a card in <graveyard> this turn`
    if eat_you_have_or_past(ts)
        && ts.eat_phrase(&["cast", "a", "spell", "from"])
        && let Ok(z) = try_parse(ts, parse_zone_ref)
        && z.zone == ZoneKind::Graveyard
        && eat_or_activated_in_graveyard(ts)
        && ts.eat_phrase(&["this", "turn"])
    {
        return Some(ConditionExpr::Flag(
            ConditionFlag::CastOrActivatedFromGraveyardThisTurn,
        ));
    }
    ts.restore(cp);

    // `a permanent entered [the battlefield] face down under your control this turn [or you turned a permanent face up this turn]`
    if let Ok(flt) = try_parse(ts, parse_object_filter)
        && is_bare_permanent_filter(&flt)
        && ts.eat_word("entered")
    {
        let _ = ts.eat_phrase(&["the", "battlefield"]);
        if eat_face_down_under_your_control(ts) && ts.eat_phrase(&["this", "turn"]) {
            let entered = ConditionExpr::Flag(ConditionFlag::PermanentEnteredFaceDownThisTurn);
            if eat_or_turned_permanent_face_up(ts) {
                return Some(ConditionExpr::Or(
                    Box::new(entered),
                    Box::new(ConditionExpr::Flag(
                        ConditionFlag::TurnedPermanentFaceUpThisTurn,
                    )),
                ));
            }
            return Some(entered);
        }
    }
    ts.restore(cp);

    // `<label> gets more votes [or the vote is tied]`
    if let Some(vote_cond) = try_parse_vote_outcome(ts) {
        return Some(vote_cond);
    }

    None
}

fn eat_activate_target(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_any_phrase(&[&["this", "ability"], &["that", "ability"], &["it"]])
}

fn eat_was_dealt_damage_this_turn(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_any_phrase(&[
        &["was", "dealt"],
        &["were", "dealt"],
        &["has", "been", "dealt"],
        &["have", "been", "dealt"],
    ]) && ts.eat_phrase(&["damage", "this", "turn"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_under_your_control_last_turn(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["under", "your", "control"]) && ts.eat_phrase(&["last", "turn"]) {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_named_self_or_same_name(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_word("named") && ts.eat_tilde() {
        return true;
    }
    ts.restore(cp);
    ts.eat_phrase(&["with", "the", "same", "name"])
}

fn parse_wave2_flag_conditions(ts: &mut TokenStream<'_>) -> Option<ConditionExpr> {
    parse_wave2_flag_conditions_a(ts)
        .or_else(|| parse_wave2_flag_conditions_b(ts))
        .or_else(|| parse_wave2_flag_conditions_c(ts))
}

fn parse_wave2_flag_conditions_a(ts: &mut TokenStream<'_>) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();

    // `no (one|player) puts a card onto the battlefield [this way]`
    if ts.eat_any_phrase(&[&["no", "one"], &["no", "player"]])
        && ts.eat_any_word(&["puts", "put"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && flt.any_card
        && let Ok((dest, _)) = try_parse(ts, crate::v2::filter::parse_zone_dest)
        && dest.zone == ZoneKind::Battlefield
    {
        let _ = ts.eat_phrase(&["this", "way"]);
        return Some(ConditionExpr::Flag(
            ConditionFlag::NoOnePutCardOntoBattlefield,
        ));
    }
    ts.restore(cp);

    // `(one or more | a) <perm_flt> (were|was) sacrificed to activate (it | this ability)`
    if ts.eat_any_phrase(&[&["one", "or", "more"], &["a"]])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && (flt.any_permanent || !flt.any_types.is_empty() || !flt.all_types.is_empty())
        && ts.eat_any_word(&["were", "was"])
        && ts.eat_phrase(&["sacrificed", "to", "activate"])
        && eat_activate_target(ts)
    {
        return Some(ConditionExpr::SacrificedFilterToActivate(Box::new(flt)));
    }
    ts.restore(cp);

    // `(one|none) of (their|your) opponents / no opponent was dealt damage this turn`
    if ts.eat_phrase(&["one", "of", "their", "opponents"]) && eat_was_dealt_damage_this_turn(ts) {
        return Some(ConditionExpr::OpponentsOfPlayerDealtDamageThisTurn {
            player: PlayerRef::ThatPlayer,
            none: false,
        });
    }
    ts.restore(cp);
    if ts.eat_phrase(&["one", "of", "your", "opponents"]) && eat_was_dealt_damage_this_turn(ts) {
        return Some(ConditionExpr::OpponentsOfPlayerDealtDamageThisTurn {
            player: PlayerRef::You,
            none: false,
        });
    }
    ts.restore(cp);
    if ts.eat_phrase(&["none", "of", "their", "opponents"]) && eat_was_dealt_damage_this_turn(ts) {
        return Some(ConditionExpr::OpponentsOfPlayerDealtDamageThisTurn {
            player: PlayerRef::ThatPlayer,
            none: true,
        });
    }
    ts.restore(cp);
    if ts.eat_any_phrase(&[&["none", "of", "your", "opponents"], &["no", "opponent"]])
        && eat_was_dealt_damage_this_turn(ts)
    {
        return Some(ConditionExpr::OpponentsOfPlayerDealtDamageThisTurn {
            player: PlayerRef::You,
            none: true,
        });
    }
    ts.restore(cp);

    // `(~ | this spell | it) (is|was|isn't|wasn't) the first spell you've cast this game`
    {
        let neg = ts.eat_phrase(&["it's", "not"])
            || (eat_was_cast_target(ts)
                && ts.eat_any_phrase(&[&["isn't"], &["is", "not"], &["wasn't"], &["was", "not"]]));
        let pos = !neg
            && (ts.eat_word("it's")
                || (eat_was_cast_target(ts) && ts.eat_any_word(&["is", "was"])));
        if (neg || pos) && super::player_subject::eat_the_first_spell_this_game(ts) {
            let base = ConditionExpr::Flag(ConditionFlag::IsFirstSpellCastThisGame);
            return Some(if neg { not_cond(base) } else { base });
        }
        ts.restore(cp);
    }

    None
}

fn parse_wave2_flag_conditions_b(ts: &mut TokenStream<'_>) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();

    // `you're [not] the starting player` / `you (are not|aren't|are) the starting player`
    {
        let neg = ts.eat_any_phrase(&[
            &["you're", "not"],
            &["you", "are", "not"],
            &["you", "aren't"],
        ]);
        let pos = !neg && ts.eat_any_phrase(&[&["you're"], &["you", "are"]]);
        if (neg || pos) && ts.eat_phrase(&["the", "starting", "player"]) {
            let base = ConditionExpr::Flag(ConditionFlag::NotStartingPlayer);
            return Some(if neg { base } else { not_cond(base) });
        }
        ts.restore(cp);
    }

    // Conspiracy (`Worldknit`): `every card in your card pool started the game in your library or in the command zone`
    if ts.eat_phrase(&["every", "card", "in"])
        && matches!(
            try_parse(ts, parse_zone_ref),
            Ok(ZoneRef {
                zone: ZoneKind::DraftPool,
                owner: ZoneOwner::You,
            })
        )
        && ts.eat_phrase(&["started", "the", "game", "in"])
        && matches!(
            try_parse(ts, parse_zone_ref),
            Ok(ZoneRef {
                zone: ZoneKind::Library,
                owner: ZoneOwner::You,
            })
        )
        && ts.eat_phrase(&["or", "in"])
        && matches!(
            try_parse(ts, parse_zone_ref),
            Ok(ZoneRef {
                zone: ZoneKind::CommandZone,
                ..
            })
        )
    {
        return Some(ConditionExpr::Flag(
            ConditionFlag::EveryCardInPoolStartedInLibraryOrCommandZone,
        ));
    }
    ts.restore(cp);

    // Dice doubles (`If both results are the same`)
    if ts.eat_phrase(&["both", "results", "are", "the", "same"]) {
        return Some(ConditionExpr::Flag(ConditionFlag::RolledDoubles));
    }
    ts.restore(cp);

    // `"<Card Name>" is in <zone>` (`if "The Ignoble Serpent" is in your command zone`)
    if let Some(quoted_name) = ts.next_quoted() {
        let neg = ts.eat_phrase(&["isn't", "in"]) || ts.eat_phrase(&["is", "not", "in"]);
        let pos = !neg && ts.eat_phrase(&["is", "in"]);
        if (pos || neg)
            && let Ok(zone) = try_parse(ts, parse_zone_ref)
        {
            let cond = ConditionExpr::ZoneHasCount {
                filter: Box::new(ObjectFilter {
                    predicates: vec![FilterPredicate::Named(quoted_name.to_owned())],
                    ..Default::default()
                }),
                zone,
                min_count: 1,
            };
            return Some(if neg { not_cond(cond) } else { cond });
        }
    }
    ts.restore(cp);

    // `(one or more | a | no) cards were put into exile [from anywhere] this turn`
    {
        let neg = ts.eat_word("no");
        let pos = !neg && ts.eat_any_phrase(&[&["one", "or", "more"], &["a"]]);
        if (neg || pos)
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && flt.any_card
            && ts.eat_any_word(&["were", "was"])
            && ts.eat_phrase(&["put", "into"])
            && let Ok(z) = try_parse(ts, parse_zone_ref)
            && z.zone == ZoneKind::Exile
        {
            let _ = ts.eat_phrase(&["from", "anywhere"]);
            if ts.eat_phrase(&["this", "turn"]) {
                let base = ConditionExpr::Flag(ConditionFlag::CardsPutIntoExileThisTurn);
                return Some(if neg { not_cond(base) } else { base });
            }
        }
        ts.restore(cp);
    }

    // `(another | a) creature entered [the battlefield] under your control last turn`
    if let Ok(flt) = try_parse(ts, parse_object_filter)
        && (flt.any_types.0 & CardTypeMask::CREATURE.0) != 0
        && ts.eat_word("entered")
    {
        let _ = ts.eat_phrase(&["the", "battlefield"]);
        if eat_under_your_control_last_turn(ts) {
            return Some(ConditionExpr::EnteredUnderYourControlLastTurn(Box::new(
                flt,
            )));
        }
    }
    ts.restore(cp);

    // `all [of the] cards exiled this way have been chosen`
    if ts.eat_word("all") {
        let _ = ts.eat_phrase(&["of", "the"]);
        if let Ok(flt) = try_parse(ts, parse_object_filter)
            && flt.any_card
            && (flt
                .predicates
                .contains(&FilterPredicate::AffectedByPriorAction(
                    PriorActionKind::ExiledThisWay,
                ))
                || flt.flags.contains(FilterFlags::EXILED_WITH_SELF))
            && ts.eat_phrase(&["have", "been", "chosen"])
        {
            return Some(ConditionExpr::Flag(ConditionFlag::AllExiledCardsChosen));
        }
        ts.restore(cp);
    }

    None
}

fn parse_wave2_flag_conditions_c(ts: &mut TokenStream<'_>) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();

    // `any of those results (was|is) <N> (or higher | or greater | or more)`
    if ts.eat_any_phrase(&[
        &["any", "of", "those", "results"],
        &["any", "of", "those", "result"],
    ]) && ts.eat_any_word(&["was", "is", "were"])
        && let Some(n) = ts.next_number(false)
    {
        let op = if ts.eat_any_phrase(&[&["or", "higher"], &["or", "greater"], &["or", "more"]]) {
            CompareOp::Ge
        } else if ts.eat_any_phrase(&[&["or", "lower"], &["or", "less"], &["or", "fewer"]]) {
            CompareOp::Le
        } else {
            CompareOp::Eq
        };
        if at_cond_boundary(ts) {
            return Some(player_check(
                PlayerRef::You,
                PlayerConditionKind::RolledDieResult {
                    op,
                    value: u8::try_from(n.max(1)).unwrap_or(1),
                },
            ));
        }
    }
    ts.restore(cp);

    // `<player> (exile|exiles|exiled) two cards with the same name`
    if let Ok(player) = try_parse(ts, parse_player_ref)
        && matches!(
            player,
            PlayerRef::You | PlayerRef::ThatPlayer | PlayerRef::AnyOpponent | PlayerRef::AnyPlayer
        )
        && ts.eat_any_word(&["exile", "exiles", "exiled"])
        && ts.next_number(false) == Some(2)
        && ts.eat_phrase(&["cards", "with", "the", "same", "name"])
    {
        return Some(player_check(
            player,
            PlayerConditionKind::ExiledTwoCardsWithSameName,
        ));
    }
    ts.restore(cp);

    // `two cards with the same name (are|were) exiled [this way]`
    if ts.next_number(false) == Some(2)
        && ts.eat_phrase(&["cards", "with", "the", "same", "name"])
        && ts.eat_any_word(&["are", "were"])
        && ts.eat_word("exiled")
    {
        let _ = ts.eat_phrase(&["this", "way"]);
        return Some(player_check(
            PlayerRef::AnyPlayer,
            PlayerConditionKind::ExiledTwoCardsWithSameName,
        ));
    }
    ts.restore(cp);

    // `there is an unlocked door among Rooms <player> control(s)`
    if ts.eat_phrase(&["there", "is", "an"])
        && ts.eat_phrase(&["unlocked", "door", "among"])
        && ts.eat_any_word(&["rooms", "room"])
        && let Ok(ctrl) = try_parse(ts, parse_player_ref)
        && matches!(
            ctrl,
            PlayerRef::You | PlayerRef::ThatPlayer | PlayerRef::AnyOpponent | PlayerRef::AnyPlayer
        )
        && ts.eat_any_word(&["control", "controls"])
    {
        return Some(ConditionExpr::UnlockedDoorsAtLeast {
            player: ctrl,
            min_count: 1,
            different_names: false,
        });
    }
    ts.restore(cp);

    // `you've cast another spell (named ~ | named <CardName> | with the same name) this game`
    if eat_you_have_or_past(ts) && ts.eat_phrase(&["cast", "another", "spell"]) {
        if eat_named_self_or_same_name(ts) && ts.eat_phrase(&["this", "game"]) {
            return Some(ConditionExpr::Flag(
                ConditionFlag::CastAnotherSpellWithSameNameThisGame,
            ));
        }
        let ncp = ts.checkpoint();
        if ts.eat_word("named") {
            let mut title = Vec::new();
            while !ts.peek_phrase(&["this", "game"])
                && !ts.is_eof()
                && title.len() < 8
                && let Some(w) = ts.peek_word()
                && !matches!(w, "," | ".")
            {
                title.push(w);
                ts.next_tok();
            }
            if !title.is_empty() && ts.eat_phrase(&["this", "game"]) {
                return Some(ConditionExpr::CastAnotherSpellNamedThisGame(
                    title.join(" "),
                ));
            }
        }
        ts.restore(ncp);
    }
    ts.restore(cp);

    // `either [one] is a color the other isn't`
    if ts.eat_any_phrase(&[&["either", "one"], &["either"]])
        && ts.eat_phrase(&["is", "a", "color"])
        && ts.eat_phrase(&["the", "other", "isn't"])
    {
        return Some(ConditionExpr::EitherColorOtherIsnt);
    }
    ts.restore(cp);

    None
}

fn parse_ordinal(ts: &mut TokenStream<'_>) -> Option<u8> {
    if ts.eat_word("first") {
        Some(1)
    } else if ts.eat_word("second") {
        Some(2)
    } else if ts.eat_word("third") {
        Some(3)
    } else {
        None
    }
}

fn eat_possessive_last_turn(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_any_phrase(&[&["your", "last", "turn"], &["their", "last", "turn"]])
}

fn eat_chosen_name_phrase(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["the", "chosen", "name"]) {
        return true;
    }
    if ts.eat_phrase(&["the", "name"])
        && let Ok(_chooser) = try_parse(ts, parse_player_ref)
        && ts.eat_word("chose")
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_wave3_flag_conditions(ts: &mut TokenStream<'_>) -> Option<ConditionExpr> {
    parse_wave3_flag_conditions_a(ts).or_else(|| parse_wave3_flag_conditions_b(ts))
}

fn parse_wave3_flag_conditions_a(ts: &mut TokenStream<'_>) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();

    // `it's your first, second, or third turn of the game`
    if ts.eat_any_phrase(&[&["it's"], &["it", "is"]])
        && let Some(player) = if ts.eat_word("your") {
            Some(PlayerRef::You)
        } else if ts.eat_word("their") {
            Some(PlayerRef::ThatPlayer)
        } else {
            None
        }
        && let Some(first) = parse_ordinal(ts)
    {
        let mut ordinals = vec![first];
        loop {
            let ocp = ts.checkpoint();
            let _ = ts.eat_comma();
            let _ = ts.eat_word("or");
            if let Some(next_ord) = parse_ordinal(ts) {
                ordinals.push(next_ord);
                continue;
            }
            ts.restore(ocp);
            break;
        }
        if ordinals == [1, 2, 3] && ts.eat_phrase(&["turn", "of", "the", "game"]) {
            return Some(player_check(
                player,
                PlayerConditionKind::WithinFirstThreeTurns,
            ));
        }
    }
    ts.restore(cp);

    // `all creatures defending player controls block (it|~)`
    if ts.eat_word("all")
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && (flt.any_types.0 & CardTypeMask::CREATURE.0) != 0
        && flt.controller == Some(ControllerRelation::DefendingPlayer)
        && ts.eat_word("block")
        && (ts.eat_tilde() || ts.eat_word("it"))
    {
        return Some(ConditionExpr::Flag(
            ConditionFlag::AllDefendingCreaturesBlockSelf,
        ));
    }
    ts.restore(cp);

    // `you've done all four this turn`
    if eat_you_have_or_past(ts) && ts.eat_phrase(&["done", "all", "four", "this", "turn"]) {
        return Some(ConditionExpr::Flag(
            ConditionFlag::BentAllFourElementsThisTurn,
        ));
    }
    ts.restore(cp);

    // `a permanent was put into / returned to your hand from the battlefield this turn`
    if let Ok(flt) = try_parse(ts, parse_object_filter)
        && (flt.any_permanent || !flt.any_types.is_empty())
        && ts.eat_any_word(&["was", "were"])
        && (ts.eat_phrase(&["put", "into"]) || ts.eat_phrase(&["returned", "to"]))
        && let Ok(dest) = try_parse(ts, parse_zone_ref)
        && dest.zone == ZoneKind::Hand
        && ts.eat_word("from")
        && let Ok(src) = try_parse(ts, parse_zone_ref)
        && src.zone == ZoneKind::Battlefield
        && ts.eat_phrase(&["this", "turn"])
    {
        return Some(ConditionExpr::ReturnedToHandFromBattlefieldThisTurn {
            filter: Box::new(flt),
            hand_owner: dest.owner,
        });
    }
    ts.restore(cp);

    // `you've activated a loyalty ability this turn`
    if eat_you_have_or_past(ts)
        && ts.eat_phrase(&["activated", "a", "loyalty", "ability"])
        && ts.eat_phrase(&["this", "turn"])
    {
        return Some(ConditionExpr::Flag(
            ConditionFlag::ActivatedLoyaltyAbilityThisTurn,
        ));
    }
    ts.restore(cp);

    // `you're the defending player`
    if ts.eat_any_phrase(&[&["you're"], &["you", "are"]])
        && let Ok(PlayerRef::DefendingPlayer) = try_parse(ts, parse_player_ref)
    {
        return Some(ConditionExpr::Flag(ConditionFlag::IsDefendingPlayer));
    }
    ts.restore(cp);

    // `you were the monarch as the turn began`
    if let Ok(PlayerRef::You) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["were", "the", "monarch"])
        && ts.eat_any_phrase(&[
            &["as", "the", "turn", "began"],
            &["as", "this", "turn", "began"],
        ])
    {
        return Some(ConditionExpr::Flag(ConditionFlag::WasMonarchAtTurnStart));
    }
    ts.restore(cp);

    None
}

fn parse_wave3_flag_conditions_b(ts: &mut TokenStream<'_>) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();

    // `you haven't been dealt combat damage since your last turn`
    if let Ok(PlayerRef::You) = try_parse(ts, parse_player_ref)
        && ts.eat_any_phrase(&[&["haven't", "been", "dealt"], &["hasn't", "been", "dealt"]])
        && ts.eat_phrase(&["combat", "damage", "since"])
        && eat_possessive_last_turn(ts)
    {
        return Some(ConditionExpr::Flag(
            ConditionFlag::NotDealtCombatDamageSinceLastTurn,
        ));
    }
    ts.restore(cp);

    // `you've been dealt damage by two or more creatures this turn`
    if eat_you_have_or_past(ts)
        && ts.eat_phrase(&["been", "dealt", "damage", "by"])
        && let Some(n) = ts.next_number(false)
        && n >= 2
        && ts.eat_phrase(&["or", "more"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && (flt.any_types.0 & CardTypeMask::CREATURE.0) != 0
        && ts.eat_phrase(&["this", "turn"])
    {
        return Some(ConditionExpr::DealtDamageByFilterCountThisTurn {
            filter: Box::new(flt),
            min_count: to_min_u16(n),
        });
    }
    ts.restore(cp);

    // `(~|it) started the turn untapped`
    if (ts.eat_tilde() || ts.eat_word("it"))
        && ts.eat_phrase(&["started", "the", "turn", "untapped"])
    {
        return Some(ConditionExpr::Flag(ConditionFlag::StartedTurnUntapped));
    }
    ts.restore(cp);

    // `it wasn't the first land you played this turn`
    if ts.eat_phrase(&["it", "wasn't", "the"])
        && parse_ordinal(ts) == Some(1)
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && (flt.any_types.0 & CardTypeMask::LAND.0) != 0
        && let Ok(PlayerRef::You) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["played", "this", "turn"])
    {
        return Some(not_cond(ConditionExpr::FirstLandPlayedFilterThisTurn(
            Box::new(flt),
        )));
    }
    ts.restore(cp);

    // `one or more players being attacked are poisoned`
    if ts.eat_any_phrase(&[&["one", "or", "more"], &["a"]])
        && ts.eat_any_word(&["players", "player"])
        && ts.eat_phrase(&["being", "attacked"])
        && ts.eat_any_word(&["are", "is"])
        && ts.eat_word("poisoned")
    {
        return Some(ConditionExpr::Flag(ConditionFlag::AttackedPlayerIsPoisoned));
    }
    ts.restore(cp);

    // `you attacked with exactly one other creature this combat`
    if let Ok(PlayerRef::You) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["attacked", "with", "exactly"])
        && ts.next_number(false) == Some(1)
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && flt.flags.contains(FilterFlags::EXCLUDE_SELF)
        && (flt.any_types.0 & CardTypeMask::CREATURE.0) != 0
    {
        let this_combat = ts.eat_phrase(&["this", "combat"]);
        let this_turn = !this_combat && ts.eat_phrase(&["this", "turn"]);
        if this_combat || this_turn {
            return Some(ConditionExpr::AttackedWithExactlyOneOther {
                filter: Box::new(flt),
                this_combat,
            });
        }
    }
    ts.restore(cp);

    // `a <filter> under your control was destroyed this turn by a spell or ability <player> controlled`
    if let Ok(mut flt) = try_parse(ts, parse_object_filter)
        && (flt.any_permanent || !flt.any_types.is_empty())
    {
        let has_ctrl = if flt.controller == Some(ControllerRelation::You) {
            true
        } else if ts.eat_phrase(&["under", "your", "control"]) {
            flt.controller = Some(ControllerRelation::You);
            true
        } else {
            false
        };
        if has_ctrl
            && ts.eat_any_word(&["was", "were"])
            && ts.eat_phrase(&["destroyed", "this", "turn"])
            && let Some(by) = super::player_subject::parse_countered_by_tail(ts)
        {
            return Some(ConditionExpr::PermanentDestroyedByControllerThisTurn {
                filter: Box::new(flt),
                by,
            });
        }
    }
    ts.restore(cp);

    // `the card <player> revealed (has|doesn't have) (the name <player> chose | the chosen name)`
    if ts.eat_phrase(&["the", "card"])
        && let Ok(_revealer) = try_parse(ts, parse_player_ref)
        && ts.eat_word("revealed")
    {
        let neg = ts.eat_any_phrase(&[&["doesn't", "have"], &["don't", "have"]]);
        let pos = !neg && ts.eat_any_word(&["has", "have"]);
        if (neg || pos) && eat_chosen_name_phrase(ts) {
            let base = ConditionExpr::SubjectCheck {
                subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::RevealedCard)),
                kind: SubjectConditionKind::HasChosenName,
            };
            return Some(if neg { not_cond(base) } else { base });
        }
    }
    ts.restore(cp);

    None
}
