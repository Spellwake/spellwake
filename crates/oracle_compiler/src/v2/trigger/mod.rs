//! Strictly-typed [`TriggerSpec`] and [`TriggerEvent`] parser for `v2`.

mod subject_events;

use crate::ast::{CardTypeMask, CombatState, CompareOp, ControllerRelation, StatKind, TurnStepAst};
use crate::v2::condition::parse_condition;
use crate::v2::filter::{
    parse_counter_kind, parse_keyword_kind, parse_object_filter, parse_player_ref,
    parse_subject_ref, parse_zone_dest, parse_zone_ref,
};
use crate::v2::ir::{
    ActivationAbilityCategory, AnaphoraRef, ConditionExpr, ConditionFlag, CounterKind,
    CounterTriggerKind, EventCheckKind, FilterConditionKind, FilterFlags, FilterPredicate,
    GlobalTriggerKind, KeywordKind, LibraryPosition, ManaSymbol, ObjectFilter, ObjectStateKind,
    PlayerConditionKind, PlayerObjectTriggerKind, PlayerRef, PlayerTriggerKind, PriorActionKind,
    StepOwner, StickerKind, SubjectConditionKind, SubjectRef, SubjectTriggerKind, TriggerEvent,
    TriggerSpec, TurnEventKind, ValueExpr, ZoneKind, ZoneOwner,
};
use crate::v2::lexer::TokenKind;
use crate::v2::parser::{Checkpoint, PResult, TokenStream, opt, try_parse};
use crate::v2::value::parse_value_expr;
use crate::vocab::lookup_card_type;

/// Parse a `When ...` / `Whenever ...` / `At the beginning of ...` trigger header (up to the comma
/// before the effect body, including compound triggers and optional `, if <cond>` intervening-if).
pub fn parse_trigger_header(ts: &mut TokenStream<'_>) -> PResult<TriggerSpec> {
    let mut intervening_if: Option<ConditionExpr> = None;
    let mut trigger_time_cond: Option<ConditionExpr> = None;
    let mut events = if ts.eat_any_phrase(&[
        &["at", "the", "beginning", "of"],
        &["at", "the", "start", "of"],
    ]) {
        let (step, owner, step_cond) = parse_step_with_owner_and_cond(ts)?;
        if let Some(c) = step_cond {
            intervening_if = Some(merge_cond(intervening_if, c));
        }
        vec![TriggerEvent::StepBegins { step, owner }]
    } else if ts.eat_phrase(&["at", "the", "end", "of"]) {
        let (step, owner, step_cond) = parse_step_with_owner_and_cond(ts)?;
        if let Some(c) = step_cond {
            intervening_if = Some(merge_cond(intervening_if, c));
        }
        vec![TriggerEvent::StepEnds { step, owner }]
    } else if ts.eat_phrase(&["at", "end", "of", "combat"]) {
        let owner = if ts.eat_word("on") {
            parse_turn_owner(ts).unwrap_or(StepOwner::Each)
        } else {
            StepOwner::Each
        };
        vec![TriggerEvent::StepEnds {
            step: TurnStepAst::EndOfCombat,
            owner,
        }]
    } else if ts.eat_any_word(&["when", "whenever"]) {
        let (evs, extra_cond) = parse_trigger_event_list_with_cond(ts)?;
        if let Some(c) = extra_cond {
            intervening_if = Some(merge_cond(intervening_if, c));
        }
        evs
    } else {
        return Err(ts.err("expected `when`, `whenever`, or `at the beginning of`"));
    };

    // Optional chained `and whenever <event>` / `or whenever <event>` / `or <event>` / `and at the beginning of <step>`
    while eat_chained_trigger(ts, &mut events, &mut intervening_if, true) {}

    if let Some(c) = parse_optional_intervening_if(ts) {
        intervening_if = Some(merge_cond(intervening_if, c));
    }
    loop {
        if ts.eat_any_phrase(&[
            &["this", "way"],
            &["this", "turn"],
            &["this", "combat"],
            &["each", "turn"],
        ]) {
            continue;
        }
        if ts.eat_any_phrase(&[
            &["for", "the", "first", "time", "each", "turn"],
            &["for", "the", "first", "time", "this", "turn"],
            &[
                "for", "the", "first", "time", "during", "each", "of", "your", "turns",
            ],
            &[
                "for", "the", "first", "time", "during", "each", "of", "their", "turns",
            ],
            &["for", "the", "first", "time", "during", "each", "turn"],
        ]) {
            intervening_if = Some(merge_cond(
                intervening_if,
                ConditionExpr::Flag(ConditionFlag::FirstTimeEachTurn),
            ));
            continue;
        }
        {
            let wcp = ts.checkpoint();
            if ts.eat_phrase(&["while", "casting", "a", "spell", "with"])
                && let Ok(kw) = try_parse(ts, parse_keyword_kind)
            {
                intervening_if = Some(merge_cond(
                    intervening_if,
                    ConditionExpr::EventCheck(EventCheckKind::KeywordCostPaid(kw)),
                ));
                continue;
            }
            ts.restore(wcp);
            if ts.eat_any_phrase(&[&["while", "you're", "activating"], &["while", "activating"]])
                && ts.eat_any_word(&["a", "an"])
                && let Ok(kw) = try_parse(ts, parse_keyword_kind)
                && ts.eat_word("ability")
            {
                intervening_if = Some(merge_cond(
                    intervening_if,
                    ConditionExpr::EventCheck(EventCheckKind::KeywordCostPaid(kw)),
                ));
                continue;
            }
            ts.restore(wcp);
        }
        if ts.eat_phrase(&["while", "saddled"]) {
            trigger_time_cond = Some(merge_cond(
                trigger_time_cond,
                ConditionExpr::SubjectState {
                    subject: Box::new(SubjectRef::SelfObject),
                    state: ObjectStateKind::Saddled,
                },
            ));
            continue;
        }
        {
            let wcp = ts.checkpoint();
            if ts.eat_word("while")
                && let Ok(c) = try_parse(ts, parse_condition)
            {
                trigger_time_cond = Some(merge_cond(trigger_time_cond, c));
                continue;
            }
            ts.restore(wcp);
        }
        const DURING_STEPS: &[(&[&str], TurnStepAst)] = &[
            (&["during", "combat"], TurnStepAst::BeginningOfCombat),
            (
                &["during", "the", "declare", "attackers", "step"],
                TurnStepAst::DeclareAttackers,
            ),
            (
                &["during", "your", "declare", "attackers", "step"],
                TurnStepAst::DeclareAttackers,
            ),
            (
                &["during", "the", "declare", "blockers", "step"],
                TurnStepAst::DeclareBlockers,
            ),
            (
                &["during", "the", "combat", "damage", "step"],
                TurnStepAst::CombatDamage,
            ),
            (&["during", "your", "main", "phase"], TurnStepAst::MainPhase),
            (&["during", "your", "untap", "step"], TurnStepAst::UntapStep),
        ];
        if let Some(step) = eat_table(ts, DURING_STEPS) {
            trigger_time_cond = Some(merge_cond(
                trigger_time_cond,
                ConditionExpr::EventCheck(EventCheckKind::DuringStep(step)),
            ));
            continue;
        }
        if ts.eat_any_phrase(&[
            &["during", "your", "turn"],
            &["during", "each", "of", "your", "turns"],
        ]) {
            trigger_time_cond = Some(merge_cond(
                trigger_time_cond,
                ConditionExpr::Flag(ConditionFlag::IsYourTurn),
            ));
            continue;
        }
        if ts.eat_any_phrase(&[
            &["during", "an", "opponent's", "turn"],
            &["during", "each", "opponent's", "turn"],
        ]) {
            trigger_time_cond = Some(merge_cond(
                trigger_time_cond,
                ConditionExpr::Not(Box::new(ConditionExpr::Flag(ConditionFlag::IsYourTurn))),
            ));
            continue;
        }
        if ts.eat_any_phrase(&[
            &["during", "their", "turn"],
            &["during", "each", "of", "their", "turns"],
        ]) {
            trigger_time_cond = Some(merge_cond(
                trigger_time_cond,
                ConditionExpr::Flag(ConditionFlag::IsTheirTurn),
            ));
            continue;
        }
        if eat_chained_trigger(ts, &mut events, &mut intervening_if, false) {
            continue;
        }
        if let Some(c) = parse_optional_intervening_if(ts) {
            intervening_if = Some(merge_cond(intervening_if, c));
            continue;
        }
        break;
    }
    Ok(TriggerSpec {
        events,
        intervening_if,
        trigger_time_cond,
    })
}

fn eat_chained_trigger(
    ts: &mut TokenStream<'_>,
    events: &mut Vec<TriggerEvent>,
    intervening_if: &mut Option<ConditionExpr>,
    allow_at_beginning: bool,
) -> bool {
    let cp = ts.checkpoint();
    let _ = ts.eat_comma();
    if ts.eat_any_word(&["and", "or"])
        && ts.eat_any_word(&["whenever", "when"])
        && let Ok((more, extra_cond)) = try_parse(ts, parse_trigger_event_list_with_cond)
    {
        events.extend(more);
        if let Some(c) = extra_cond {
            *intervening_if = Some(merge_cond(intervening_if.take(), c));
        }
        return true;
    }
    ts.restore(cp);
    if allow_at_beginning {
        let _ = ts.eat_comma();
        if ts.eat_any_word(&["and", "or"])
            && ts.eat_phrase(&["at", "the", "beginning", "of"])
            && let Ok((step, owner, step_cond)) = try_parse(ts, parse_step_with_owner_and_cond)
        {
            events.push(TriggerEvent::StepBegins { step, owner });
            if let Some(c) = step_cond {
                *intervening_if = Some(merge_cond(intervening_if.take(), c));
            }
            return true;
        }
        ts.restore(cp);
    }
    let _ = ts.eat_comma();
    if ts.eat_word("or")
        && !ts.peek_phrase(&["if"])
        && let Ok((more, extra_cond)) = try_parse(ts, parse_trigger_event_list_with_cond)
    {
        events.extend(more);
        if let Some(c) = extra_cond {
            *intervening_if = Some(merge_cond(intervening_if.take(), c));
        }
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_table<T: Copy>(ts: &mut TokenStream<'_>, table: &[(&[&str], T)]) -> Option<T> {
    table
        .iter()
        .find_map(|&(phrase, val)| ts.eat_phrase(phrase).then_some(val))
}

fn parse_turn_owner(ts: &mut TokenStream<'_>) -> Option<StepOwner> {
    const TURN_OWNERS: &[(&[&str], StepOwner)] = &[
        (&["your", "turn"], StepOwner::Your),
        (&["each", "player's", "turn"], StepOwner::EachPlayer),
        (
            &["each", "other", "player's", "turn"],
            StepOwner::EachOtherPlayer,
        ),
        (&["each", "opponent's", "turn"], StepOwner::EachOpponent),
        (&["that", "player's", "turn"], StepOwner::ThatPlayer),
        (
            &["enchanted", "opponent's", "turn"],
            StepOwner::EnchantedController,
        ),
        (
            &["enchanted", "player's", "turn"],
            StepOwner::EnchantedController,
        ),
    ];
    eat_table(ts, TURN_OWNERS)
}

fn merge_cond(prev: Option<ConditionExpr>, next: ConditionExpr) -> ConditionExpr {
    match prev {
        Some(p) => ConditionExpr::And(Box::new(p), Box::new(next)),
        None => next,
    }
}

fn try_eat_with_cards_above_in_graveyard(
    ts: &mut TokenStream<'_>,
    subject: SubjectRef,
    zone_owner: crate::v2::ir::ZoneOwner,
) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();
    if !ts.eat_word("with") {
        return None;
    }
    let min_count = if ts.eat_phrase(&["at", "least"])
        && let Some(n) = ts.next_number(false)
        && n >= 1
    {
        Some(u8::try_from(n).unwrap_or(u8::MAX))
    } else {
        let ncp = ts.checkpoint();
        if let Some(n) = ts.next_number(false)
            && n >= 1
            && ts.eat_phrase(&["or", "more"])
        {
            Some(u8::try_from(n).unwrap_or(u8::MAX))
        } else {
            ts.restore(ncp);
            if ts.eat_any_word(&["a", "an"]) {
                Some(1)
            } else {
                None
            }
        }
    };
    if let Some(min_count) = min_count
        && let Ok(flt) = try_parse(ts, parse_object_filter)
    {
        let directly = ts.eat_word("directly");
        if ts.eat_word("above") && (ts.eat_word("it") || ts.eat_tilde()) {
            return Some(ConditionExpr::SubjectCheck {
                subject: Box::new(subject),
                kind: SubjectConditionKind::CardsAboveInGraveyard {
                    zone_owner,
                    filter: Box::new(flt),
                    min_count,
                    directly,
                },
            });
        }
    }
    ts.restore(cp);
    None
}

fn eat_most_common_color_among(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["the", "most", "common", "color", "among"])
}

fn try_parse_most_common_color_state_trigger(ts: &mut TokenStream<'_>) -> Option<TriggerEvent> {
    let cp = ts.checkpoint();
    if !ts.eat_phrase(&["the", "chosen", "color"]) {
        return None;
    }
    let negated = ts.eat_word("isn't") || ts.eat_phrase(&["is", "not"]);
    let affirmed = !negated && ts.eat_word("is");
    if !(negated || affirmed) || !eat_most_common_color_among(ts) {
        ts.restore(cp);
        return None;
    }
    let Ok(flt) = try_parse(ts, parse_object_filter) else {
        ts.restore(cp);
        return None;
    };
    let has_or_is_tied = ts.eat_any_phrase(&[
        &["or", "is", "tied", "for", "most", "common"],
        &["or", "is", "tied", "for", "the", "most", "common"],
    ]);
    let has_or_tied = !has_or_is_tied
        && ts.eat_any_phrase(&[
            &["or", "tied", "for", "most", "common"],
            &["or", "tied", "for", "the", "most", "common"],
        ]);
    if negated && has_or_is_tied {
        ts.restore(cp);
        return None;
    }
    let tied_ok = has_or_is_tied || has_or_tied;
    let base = ConditionExpr::MostCommonColorMatches {
        filter: Box::new(flt),
        tied_ok,
    };
    let condition = if negated {
        ConditionExpr::Not(Box::new(base))
    } else {
        base
    };
    Some(TriggerEvent::StateTrigger {
        condition: Box::new(condition),
    })
}

pub(super) fn eat_multi_attack_same_target(ts: &mut TokenStream<'_>) -> Option<bool> {
    if ts.eat_any_phrase(&[&["different", "players"], &["different", "opponents"]]) {
        return Some(false);
    }
    if ts.eat_any_phrase(&[
        &["the", "same", "player", "or", "planeswalker"],
        &["the", "same", "player"],
        &["the", "same", "opponent"],
    ]) {
        return Some(true);
    }
    None
}

fn try_eat_for_cards_named(ts: &mut TokenStream<'_>) -> Option<String> {
    let cp = ts.checkpoint();
    if ts.eat_any_phrase(&[&["for", "a", "card", "named"], &["for", "cards", "named"]])
        && let Some(name) = crate::v2::static_ability::cond_ext::parse_card_name_words(ts)
    {
        return Some(name);
    }
    ts.restore(cp);
    None
}

fn parse_optional_intervening_if(ts: &mut TokenStream<'_>) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();
    if ts.eat_comma()
        && ts.eat_word("if")
        && let Ok(mut c) = parse_condition(ts)
    {
        if let ConditionExpr::InZone { subject, zone } = &c
            && zone.zone == ZoneKind::Graveyard
            && let Some(above) =
                try_eat_with_cards_above_in_graveyard(ts, subject.as_ref().clone(), zone.owner)
        {
            c = merge_cond(Some(c), above);
        }
        if let ConditionExpr::PlayerCheck {
            player,
            kind: PlayerConditionKind::GuessedCorrectly,
        } = &c
            && let Some(name) = try_eat_for_cards_named(ts)
        {
            c = ConditionExpr::PlayerGuessedForCardsNamed {
                player: *player,
                name,
            };
        }
        return Some(c);
    }
    ts.restore(cp);
    None
}

fn parse_step_with_owner_and_cond(
    ts: &mut TokenStream<'_>,
) -> PResult<(TurnStepAst, StepOwner, Option<ConditionExpr>)> {
    let mcp = ts.checkpoint();
    if ts.eat_phrase(&["the", "monarch's"]) {
        if let Ok(step) = parse_step_name_after_owner(ts) {
            return Ok((
                step,
                StepOwner::EachPlayer,
                Some(ConditionExpr::PlayerCheck {
                    player: PlayerRef::ActivePlayer,
                    kind: PlayerConditionKind::IsMonarch,
                }),
            ));
        }
        ts.restore(mcp);
    }
    let (step, owner) = parse_step_with_owner(ts)?;
    Ok((step, owner, None))
}

fn parse_step_name_after_owner(ts: &mut TokenStream<'_>) -> PResult<TurnStepAst> {
    let main_qual = if ts.eat_any_word(&["first", "precombat"]) {
        Some(TurnStepAst::PrecombatMain)
    } else if ts.eat_any_word(&["second", "postcombat"]) {
        Some(TurnStepAst::PostcombatMain)
    } else {
        None
    };

    const STEP_NAMES: &[(&[&str], TurnStepAst)] = &[
        (&["upkeep"], TurnStepAst::Upkeep),
        (&["upkeeps"], TurnStepAst::Upkeep),
        (&["end", "step"], TurnStepAst::EndStep),
        (&["end", "steps"], TurnStepAst::EndStep),
        (&["draw", "step"], TurnStepAst::DrawStep),
        (&["draw", "steps"], TurnStepAst::DrawStep),
        (&["untap", "step"], TurnStepAst::UntapStep),
        (&["untap", "steps"], TurnStepAst::UntapStep),
        (&["cleanup", "step"], TurnStepAst::CleanupStep),
        (&["main", "phase"], TurnStepAst::MainPhase),
        (&["main", "phases"], TurnStepAst::MainPhase),
        (&["end", "of", "combat"], TurnStepAst::EndOfCombat),
        (
            &["declare", "attackers", "step"],
            TurnStepAst::DeclareAttackers,
        ),
        (
            &["declare", "blockers", "step"],
            TurnStepAst::DeclareBlockers,
        ),
        (&["combat", "damage", "step"], TurnStepAst::CombatDamage),
        (&["combat", "step"], TurnStepAst::BeginningOfCombat),
        (&["combat"], TurnStepAst::BeginningOfCombat),
        (&["turn"], TurnStepAst::StartOfTurn),
    ];
    let raw_step = eat_table(ts, STEP_NAMES).ok_or_else(|| ts.err("expected turn step name"))?;
    match (main_qual, raw_step) {
        (Some(q), TurnStepAst::MainPhase) => Ok(q),
        (Some(TurnStepAst::PrecombatMain), TurnStepAst::Upkeep) => {
            let _ = ts.eat_phrase(&["each", "turn"]);
            Ok(TurnStepAst::Upkeep)
        }
        (Some(_), _) => Err(ts.err("unexpected main-phase ordinal before non-main step")),
        (None, s) => Ok(s),
    }
}

/// Parse `<owner> <step>` (e.g. `your upkeep`, `combat on your turn`, `each upkeep`, `each end step`, `the end step`).
pub fn parse_step_with_owner(ts: &mut TokenStream<'_>) -> PResult<(TurnStepAst, StepOwner)> {
    // `combat on your turn` / `the first combat phase on your turn` / `combat on each player's turn`
    if ts.eat_any_phrase(&[
        &["the", "first", "combat", "phase", "on"],
        &["combat", "on"],
    ]) {
        let owner =
            parse_turn_owner(ts).ok_or_else(|| ts.err("expected turn owner after `combat on`"))?;
        return Ok((TurnStepAst::BeginningOfCombat, owner));
    }

    // `the first <step> in your next game with <player>` (`Double Cross` cycle)
    // MUST run before `DIRECT_STEPS` which matches bare `the first upkeep`.
    {
        let ng_cp = ts.checkpoint();
        if ts.eat_phrase(&["the", "first"])
            && let Ok(step) = try_parse(ts, parse_step_name_after_owner)
            && ts.eat_phrase(&["in", "your", "next", "game", "with"])
            && let Ok(player) = try_parse(ts, parse_player_ref)
        {
            return Ok((step, StepOwner::FirstInNextGameWith(player)));
        }
        ts.restore(ng_cp);
    }

    const DIRECT_STEPS: &[(&[&str], TurnStepAst, StepOwner)] = &[
        (&["each", "upkeep"], TurnStepAst::Upkeep, StepOwner::Each),
        (
            &["each", "end", "step"],
            TurnStepAst::EndStep,
            StepOwner::Each,
        ),
        (
            &["each", "combat"],
            TurnStepAst::BeginningOfCombat,
            StepOwner::Each,
        ),
        (
            &["each", "postcombat", "main", "phase"],
            TurnStepAst::PostcombatMain,
            StepOwner::Each,
        ),
        (
            &["each", "precombat", "main", "phase"],
            TurnStepAst::PrecombatMain,
            StepOwner::Each,
        ),
        (
            &["each", "first", "main", "phase"],
            TurnStepAst::PrecombatMain,
            StepOwner::Each,
        ),
        (
            &["each", "second", "main", "phase"],
            TurnStepAst::PostcombatMain,
            StepOwner::Each,
        ),
        (
            &["each", "main", "phase"],
            TurnStepAst::MainPhase,
            StepOwner::Each,
        ),
        (
            &["that", "combat", "phase"],
            TurnStepAst::BeginningOfCombat,
            StepOwner::ThatCombat,
        ),
        (
            &["that", "combat"],
            TurnStepAst::BeginningOfCombat,
            StepOwner::ThatCombat,
        ),
        (
            &["the", "first", "upkeep", "of", "the", "game"],
            TurnStepAst::Upkeep,
            StepOwner::FirstOfTheGame,
        ),
        (
            &["the", "first", "upkeep"],
            TurnStepAst::Upkeep,
            StepOwner::Next,
        ),
        (
            &["your", "first", "upkeep"],
            TurnStepAst::Upkeep,
            StepOwner::YourNext,
        ),
        (
            &["your", "first", "main", "phase", "of", "the", "game"],
            TurnStepAst::MainPhase,
            StepOwner::YourNext,
        ),
    ];
    for &(phrase, step, owner) in DIRECT_STEPS {
        if ts.eat_phrase(phrase) {
            return Ok((step, owner));
        }
    }
    const OF_ENCHANTED_CTRL: &[&[&str]] = &[
        &["of", "enchanted", "creature's", "controller"],
        &["of", "enchanted", "land's", "controller"],
        &["of", "enchanted", "permanent's", "controller"],
        &["of", "enchanted", "player"],
    ];
    if ts.eat_phrase(&["the", "draw", "step"]) {
        if ts.eat_any_phrase(OF_ENCHANTED_CTRL) {
            return Ok((TurnStepAst::DrawStep, StepOwner::EnchantedController));
        }
        if ts.eat_phrase(&["of", "each", "other", "player"]) {
            return Ok((TurnStepAst::DrawStep, StepOwner::EachOtherPlayer));
        }
        if ts.eat_phrase(&["of", "each", "opponent"]) {
            return Ok((TurnStepAst::DrawStep, StepOwner::EachOpponent));
        }
        if ts.eat_phrase(&["of", "each", "player"]) {
            return Ok((TurnStepAst::DrawStep, StepOwner::EachPlayer));
        }
        return Ok((TurnStepAst::DrawStep, StepOwner::The));
    }
    if ts.eat_phrase(&["the", "end", "step"]) {
        if ts.eat_phrase(&["on", "your", "next", "turn"]) {
            return Ok((TurnStepAst::EndStep, StepOwner::YourNext));
        }
        if ts.eat_any_phrase(OF_ENCHANTED_CTRL) {
            return Ok((TurnStepAst::EndStep, StepOwner::EnchantedController));
        }
        return Ok((TurnStepAst::EndStep, StepOwner::The));
    }
    if ts.eat_phrase(&["the", "declare", "attackers", "step"]) {
        if ts.eat_phrase(&["on", "your", "next", "turn"]) {
            return Ok((TurnStepAst::DeclareAttackers, StepOwner::YourNext));
        }
        if ts.eat_word("on")
            && let Some(owner) = parse_turn_owner(ts)
        {
            return Ok((TurnStepAst::DeclareAttackers, owner));
        }
        return Ok((TurnStepAst::DeclareAttackers, StepOwner::The));
    }
    if ts.eat_phrase(&["the", "declare", "blockers", "step"]) {
        if ts.eat_phrase(&["on", "your", "next", "turn"]) {
            return Ok((TurnStepAst::DeclareBlockers, StepOwner::YourNext));
        }
        let on_cp = ts.checkpoint();
        if ts.eat_word("on")
            && let Some(owner) = parse_turn_owner(ts)
        {
            return Ok((TurnStepAst::DeclareBlockers, owner));
        }
        ts.restore(on_cp);
        return Ok((TurnStepAst::DeclareBlockers, StepOwner::The));
    }
    if ts.eat_phrase(&["the", "combat", "damage", "step"]) {
        if ts.eat_phrase(&["on", "your", "next", "turn"]) {
            return Ok((TurnStepAst::CombatDamage, StepOwner::YourNext));
        }
        let on_cp = ts.checkpoint();
        if ts.eat_word("on")
            && let Some(owner) = parse_turn_owner(ts)
        {
            return Ok((TurnStepAst::CombatDamage, owner));
        }
        ts.restore(on_cp);
        return Ok((TurnStepAst::CombatDamage, StepOwner::The));
    }
    if ts.eat_phrase(&["the", "next", "combat", "phase"]) {
        if ts.eat_phrase(&["this", "turn"]) {
            return Ok((TurnStepAst::BeginningOfCombat, StepOwner::NextThisTurn));
        }
        return Ok((TurnStepAst::BeginningOfCombat, StepOwner::Next));
    }
    if ts.eat_phrase(&["the", "next", "combat", "this", "turn"]) {
        return Ok((TurnStepAst::BeginningOfCombat, StepOwner::NextThisTurn));
    }
    if ts.eat_phrase(&["the", "upkeep"]) {
        if ts.eat_any_phrase(&[
            &["of", "enchanted", "creature's", "controller"],
            &["of", "enchanted", "land's", "controller"],
            &["of", "enchanted", "permanent's", "controller"],
            &["of", "enchanted", "enchantment's", "controller"],
            &["of", "enchanted", "artifact's", "controller"],
            &["of", "equipped", "creature's", "controller"],
            &["of", "enchanted", "player"],
        ]) {
            return Ok((TurnStepAst::Upkeep, StepOwner::EnchantedController));
        }
        if ts.eat_phrase(&["of", "each", "other", "player"]) {
            return Ok((TurnStepAst::Upkeep, StepOwner::EachOtherPlayer));
        }
        if ts.eat_phrase(&["of", "each", "opponent"]) {
            return Ok((TurnStepAst::Upkeep, StepOwner::EachOpponent));
        }
        if ts.eat_phrase(&["of", "each", "player"]) {
            return Ok((TurnStepAst::Upkeep, StepOwner::EachPlayer));
        }
        if ts.eat_phrase(&["of", "the", "exiled", "card's", "owner"]) {
            return Ok((TurnStepAst::Upkeep, StepOwner::ExiledCardOwner));
        }
        return Ok((TurnStepAst::Upkeep, StepOwner::The));
    }

    let _ = ts.eat_phrase(&["each", "of"]);
    const STEP_OWNERS: &[(&[&str], StepOwner)] = &[
        (&["your", "next"], StepOwner::YourNext),
        (&["that", "player's", "next"], StepOwner::ThatPlayer),
        (&["its", "owner's", "next"], StepOwner::ThatPlayer),
        (&["its", "controller's", "next"], StepOwner::ThatPlayer),
        (&["their", "next"], StepOwner::ThatPlayer),
        (&["this", "turn's", "next"], StepOwner::Next),
        (&["the", "next", "turn's"], StepOwner::NextTurn),
        (&["the", "next"], StepOwner::Next),
        (&["the", "chosen", "player's"], StepOwner::ChosenPlayer),
        (&["that", "turn's"], StepOwner::ThatTurn),
        (&["enchanted", "player's"], StepOwner::EnchantedController),
        (&["enchanted", "opponent's"], StepOwner::EnchantedController),
        (
            &["enchanted", "creature's", "controller's"],
            StepOwner::EnchantedController,
        ),
        (
            &["enchanted", "enchantment's", "controller's"],
            StepOwner::EnchantedController,
        ),
        (&["your", "opponents'"], StepOwner::YourOpponents),
        (&["an", "opponent's"], StepOwner::EachOpponent),
        (&["your"], StepOwner::Your),
        (&["each", "other", "player's"], StepOwner::EachOtherPlayer),
        (&["each", "player's"], StepOwner::EachPlayer),
        (&["each", "opponent's"], StepOwner::EachOpponent),
        (&["that", "player's"], StepOwner::ThatPlayer),
        (&["defending", "player's"], StepOwner::DefendingPlayer),
        (
            &["the", "hydra's"],
            StepOwner::ChallengeDeck(crate::v2::ir::ChallengeDeckPlayer::Hydra),
        ),
        (
            &["the", "horde's"],
            StepOwner::ChallengeDeck(crate::v2::ir::ChallengeDeckPlayer::Horde),
        ),
        (
            &["xenagos's"],
            StepOwner::ChallengeDeck(crate::v2::ir::ChallengeDeckPlayer::Xenagos),
        ),
        (
            &["the", "boss"],
            StepOwner::ChallengeDeck(crate::v2::ir::ChallengeDeckPlayer::Bosses),
        ),
    ];
    {
        let fg_cp = ts.checkpoint();
        if ts.eat_phrase(&["the", "first"])
            && let Ok(step) = try_parse(ts, parse_step_name_after_owner)
        {
            if ts.eat_phrase(&["of", "the", "game"]) {
                return Ok((step, StepOwner::FirstOfTheGame));
            }
            if ts.eat_phrase(&["in", "your", "next", "game", "with"])
                && let Ok(player) = try_parse(ts, parse_player_ref)
            {
                return Ok((step, StepOwner::FirstInNextGameWith(player)));
            }
        }
        ts.restore(fg_cp);
    }
    let owner = eat_table(ts, STEP_OWNERS)
        .ok_or_else(|| ts.err("expected step owner (`your`, `the next`, etc.)"))?;
    let step = parse_step_name_after_owner(ts)?;
    Ok((step, owner))
}

/// Parse one or more trigger events sharing a subject (`When ~ enters or attacks`, `Whenever ~ blocks or becomes blocked`).
pub fn parse_trigger_event_list(ts: &mut TokenStream<'_>) -> PResult<Vec<TriggerEvent>> {
    let (evs, cond) = parse_trigger_event_list_with_cond(ts)?;
    if cond.is_some() {
        return Err(ts.err("trigger event requires intervening condition context"));
    }
    Ok(evs)
}

fn parse_trigger_event_list_with_cond(
    ts: &mut TokenStream<'_>,
) -> PResult<(Vec<TriggerEvent>, Option<ConditionExpr>)> {
    let state_fallback_cp = ts.checkpoint();

    // `~'s (echo [cost] | cumulative upkeep [cost]) is paid`
    {
        let kcp = ts.checkpoint();
        if ts.eat_tilde() && ts.eat_word("'s") {
            let kw = if ts.eat_word("echo") {
                let _ = ts.eat_word("cost");
                Some(KeywordKind::Echo)
            } else if ts.eat_phrase(&["cumulative", "upkeep"]) {
                let _ = ts.eat_word("cost");
                Some(KeywordKind::CumulativeUpkeep)
            } else {
                None
            };
            if let Some(keyword) = kw
                && ts.eat_phrase(&["is", "paid"])
            {
                return Ok((vec![TriggerEvent::KeywordCostPaid { keyword }], None));
            }
        }
        ts.restore(kcp);
    }

    // `one of the enchanted creatures dies` (`Soulmates`)
    if ts.eat_phrase(&["one", "of", "the", "enchanted", "creatures", "dies"]) {
        return Ok((
            vec![TriggerEvent::ZoneChange {
                from: Some(ZoneKind::Battlefield),
                exclude_from: None,
                to: Some(ZoneKind::Graveyard),
                subject: SubjectRef::Anaphora(AnaphoraRef::OneOfEnchantedObjects),
                by_controller_spell_or_ability: false,
                entered_tapped: None,
            }],
            None,
        ));
    }

    // `a hat sticker is put on <subject>` (`Haberthrasher`)
    {
        let hcp = ts.checkpoint();
        if ts.eat_phrase(&["a", "hat", "sticker", "is", "put", "on"])
            && let Ok(subject) = try_parse(ts, parse_subject_ref)
        {
            return Ok((vec![TriggerEvent::PutHatStickerOn { subject }], None));
        }
        ts.restore(hcp);
    }

    // `the <counter> counter moves from "<pos>"` (`Baron Von Count`)
    {
        let ccp = ts.checkpoint();
        if ts.eat_word("the")
            && let Some(cname) = ts.next_word()
            && ts.eat_phrase(&["counter", "moves", "from"])
            && let Some(TokenKind::Quoted(raw_pos)) = ts.peek().map(|t| &t.kind).cloned()
        {
            let _ = ts.next_tok();
            let position = raw_pos.trim_end_matches([',', '.']).to_owned();
            if !position.is_empty() {
                return Ok((
                    vec![TriggerEvent::CounterMovesFromPosition {
                        counter_type: cname.to_ascii_lowercase(),
                        position,
                    }],
                    None,
                ));
            }
        }
        ts.restore(ccp);
    }

    // `<player>'s <counter>[!] counter hits "<pos>"` (`Water Gun Balloon Game`)
    {
        let pcp = ts.checkpoint();
        let player = if ts.eat_phrase(&["a", "player's"]) {
            Some(PlayerRef::AnyPlayer)
        } else if ts.eat_word("your") {
            Some(PlayerRef::You)
        } else if ts.eat_phrase(&["an", "opponent's"]) {
            Some(PlayerRef::AnyOpponent)
        } else {
            None
        };
        if let Some(player) = player
            && let Some(cname) = ts.next_word()
        {
            let mut counter_type = cname.to_ascii_lowercase();
            if matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Bang)) {
                let _ = ts.next_tok();
                counter_type.push('!');
            }
            if ts.eat_phrase(&["counter", "hits"])
                && let Some(TokenKind::Quoted(raw_pos)) = ts.peek().map(|t| &t.kind).cloned()
            {
                let _ = ts.next_tok();
                let position = raw_pos.trim_end_matches([',', '.']).to_owned();
                if !position.is_empty() {
                    return Ok((
                        vec![TriggerEvent::PlayerCounterHitsPosition {
                            player,
                            counter_type,
                            position,
                        }],
                        None,
                    ));
                }
            }
        }
        ts.restore(pcp);
    }

    // `it's turned face up` (`Flavor Disaster`)
    if ts.eat_phrase(&["it's", "turned", "face", "up"]) {
        return Ok((
            vec![TriggerEvent::SubjectState {
                subject: SubjectRef::Anaphora(AnaphoraRef::It),
                event: SubjectTriggerKind::TurnedFaceUp,
            }],
            None,
        ));
    }

    // `you complete one of the following objectives` (`Map to Lorthos's Temple`)
    {
        let ocp = ts.checkpoint();
        if ts.eat_phrase(&[
            "you",
            "complete",
            "one",
            "of",
            "the",
            "following",
            "objectives",
        ]) {
            return Ok((
                vec![TriggerEvent::CompleteChecklistObjective {
                    player: PlayerRef::You,
                }],
                None,
            ));
        }
        ts.restore(ocp);
    }

    // `a player guesses the noted word or all of its letters` (`Hangman`)
    {
        let hcp = ts.checkpoint();
        if matches!(try_parse(ts, parse_player_ref), Ok(PlayerRef::AnyPlayer))
            && ts.eat_phrase(&["guesses", "the", "noted", "word"])
            && ts.eat_phrase(&["or", "all", "of", "its", "letters"])
        {
            return Ok((vec![TriggerEvent::PlayerGuessesNotedWordOrAllLetters], None));
        }
        ts.restore(hcp);
    }

    // `a player plays a spell that counters a spell that has been played or a player plays a spell that comes into play with counters` (`Ambiguity`)
    {
        let acp = ts.checkpoint();
        if matches!(try_parse(ts, parse_player_ref), Ok(PlayerRef::AnyPlayer))
            && ts.eat_phrase(&["plays", "a"])
            && let Ok(sp1) = try_parse(ts, parse_object_filter)
            && sp1.any_spell
            && ts.eat_phrase(&["that", "counters", "a"])
            && let Ok(sp2) = try_parse(ts, parse_object_filter)
            && sp2.any_spell
            && ts.eat_phrase(&["that", "has", "been", "played", "or"])
            && matches!(try_parse(ts, parse_player_ref), Ok(PlayerRef::AnyPlayer))
            && ts.eat_phrase(&["plays", "a"])
            && let Ok(sp3) = try_parse(ts, parse_object_filter)
            && sp3.any_spell
            && ts.eat_phrase(&["that", "comes", "into", "play", "with", "counters"])
        {
            return Ok((vec![TriggerEvent::AmbiguitySpellPlayed], None));
        }
        ts.restore(acp);
    }

    // Physical dexterity / touch / balance / posture triggers (`Hazmat Suit (Used)`, `Vile Bile`,
    // `Gluetius Maximus`, `Handcuffs`, `Charm School`, `Volrath's Motion Sensor`, `Working Stiff`, `Boomstacker`)
    {
        let pcp = ts.checkpoint();
        if ts.eat_phrase(&["a", "player's", "skin", "or", "fingernail", "touches"])
            && let Ok(target) = try_parse(ts, parse_subject_ref)
        {
            return Ok((
                vec![TriggerEvent::PhysicalTouch {
                    actor: PlayerRef::AnyPlayer,
                    body_part: crate::v2::ir::PhysicalBodyPart::SkinOrFingernail,
                    target: Box::new(target),
                    negated: false,
                }],
                None,
            ));
        }
        ts.restore(pcp);
        if ts.eat_phrase(&["the", "chosen", "finger", "isn't", "touching"])
            && let Ok(target) = try_parse(ts, parse_subject_ref)
        {
            return Ok((
                vec![TriggerEvent::PhysicalTouch {
                    actor: PlayerRef::You,
                    body_part: crate::v2::ir::PhysicalBodyPart::ChosenFinger,
                    target: Box::new(target),
                    negated: true,
                }],
                None,
            ));
        }
        ts.restore(pcp);
        if ts.eat_phrase(&["the", "chosen", "player's", "hands"])
            && ts.eat_phrase(&["aren't", "touching", "each", "other"])
        {
            return Ok((
                vec![TriggerEvent::PhysicalTouch {
                    actor: PlayerRef::ChosenPlayer,
                    body_part: crate::v2::ir::PhysicalBodyPart::HandsEachOther,
                    target: Box::new(SubjectRef::SelfObject),
                    negated: true,
                }],
                None,
            ));
        }
        ts.restore(pcp);
        if ts.eat_tilde() && ts.eat_phrase(&["falls", "off", "your", "head"]) {
            return Ok((
                vec![TriggerEvent::PhysicalBalanceLost {
                    subject: crate::v2::ir::PhysicalBalanceSubject::SelfOffHead,
                }],
                None,
            ));
        }
        ts.restore(pcp);
        if ts.eat_tilde() && ts.eat_phrase(&["falls", "off", "the", "chosen", "hand"]) {
            return Ok((
                vec![TriggerEvent::PhysicalBalanceLost {
                    subject: crate::v2::ir::PhysicalBalanceSubject::SelfOffChosenHand,
                }],
                None,
            ));
        }
        ts.restore(pcp);
        if ts.eat_phrase(&["the", "stack", "falls"]) {
            return Ok((
                vec![TriggerEvent::PhysicalBalanceLost {
                    subject: crate::v2::ir::PhysicalBalanceSubject::DiceStack,
                }],
                None,
            ));
        }
        ts.restore(pcp);
        if ts.eat_phrase(&[
            "a", "balanced", "card", "falls", "or", "touches", "another", "balanced", "card",
        ]) {
            return Ok((
                vec![TriggerEvent::PhysicalBalanceLost {
                    subject:
                        crate::v2::ir::PhysicalBalanceSubject::BalancedCardFallsOrTouchesAnother,
                }],
                None,
            ));
        }
        ts.restore(pcp);
        if let Ok(player) = try_parse(ts, parse_player_ref)
            && ts.eat_phrase(&["create", "a", "token"])
            && eat_or_put_counter_or_sticker_on(ts)
            && let Ok(another_perm) = try_parse(ts, parse_object_filter)
        {
            return Ok((
                vec![
                    TriggerEvent::PlayerObjectEvent {
                        player,
                        kind: crate::v2::ir::PlayerObjectTriggerKind::CreatesTokens,
                        filter: None,
                    },
                    TriggerEvent::CounterPlaced {
                        subject: SubjectRef::Group(Box::new(another_perm.clone())),
                        kind: None,
                        by_controller_only: player == PlayerRef::You,
                    },
                    TriggerEvent::PutStickerOn {
                        player,
                        kind: StickerKind::Any,
                        subject: SubjectRef::Group(Box::new(another_perm)),
                    },
                ],
                None,
            ));
        }
        ts.restore(pcp);
        if ts.eat_phrase(&["you", "bend", "an", "elbow"]) {
            return Ok((
                vec![TriggerEvent::PhysicalPostureBroken {
                    player: PlayerRef::You,
                    action: crate::v2::ir::PhysicalPostureBreak::BendElbow,
                }],
                None,
            ));
        }
        ts.restore(pcp);
    }

    // `the names of <N> or more <flt> begin with the same letter` (`Bloodletter`)
    {
        let bcp = ts.checkpoint();
        if ts.eat_phrase(&["the", "names", "of"])
            && let Some(n) = ts.next_number(false)
            && let Ok(min_count) = u8::try_from(n.max(2))
            && ts.eat_phrase(&["or", "more"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && !flt.is_empty()
            && ts.eat_phrase(&["begin", "with", "the", "same", "letter"])
        {
            return Ok((
                vec![TriggerEvent::PermanentsShareStartingLetter {
                    min_count,
                    filter: Box::new(flt),
                }],
                None,
            ));
        }
        ts.restore(bcp);
    }

    // `a <N> is rolled [on a six-sided die]` (`Chicken à la King`)
    {
        let dcp = ts.checkpoint();
        if ts.eat_any_word(&["a", "an"])
            && let Some(value) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
            && ts.eat_phrase(&["is", "rolled"])
        {
            let sides = if ts.eat_phrase(&["on", "a", "six-sided", "die"]) {
                Some(6)
            } else {
                None
            };
            return Ok((vec![TriggerEvent::DieRolledValue { value, sides }], None));
        }
        ts.restore(dcp);
    }

    // `<player> augment(s), enchant(s), or mutate(s) <flt>` (`Surgeon General Commander`)
    {
        let acp = ts.checkpoint();
        if let Ok(player) = try_parse(ts, parse_player_ref)
            && ts.eat_any_word(&["augment", "augments"])
            && ts.eat_comma()
            && ts.eat_any_word(&["enchant", "enchants"])
            && ts.eat_comma()
            && ts.eat_word("or")
            && ts.eat_any_word(&["mutate", "mutates"])
            && let Ok(filter) = try_parse(ts, parse_object_filter)
        {
            return Ok((
                vec![TriggerEvent::PlayerAugmentsEnchantsOrMutates { player, filter }],
                None,
            ));
        }
        ts.restore(acp);
    }

    // State trigger: `~'s (power|toughness) is <N> [or greater|or more|or less|or fewer]`
    {
        let pcp = ts.checkpoint();
        if ts.eat_tilde() && ts.eat_word("'s") {
            let stat = if ts.eat_word("power") {
                Some(StatKind::Power)
            } else if ts.eat_word("toughness") {
                Some(StatKind::Toughness)
            } else {
                None
            };
            if let Some(stat) = stat
                && ts.eat_word("is")
                && let Some(n) = ts.next_number(false)
            {
                let op = if ts.eat_any_phrase(&[&["or", "greater"], &["or", "more"]]) {
                    CompareOp::Ge
                } else if ts.eat_any_phrase(&[&["or", "less"], &["or", "fewer"]]) {
                    CompareOp::Le
                } else {
                    CompareOp::Eq
                };
                return Ok((
                    vec![TriggerEvent::StateTrigger {
                        condition: Box::new(ConditionExpr::Compare {
                            lhs: Box::new(ValueExpr::ObjectStat {
                                subject: Box::new(SubjectRef::SelfObject),
                                stat,
                            }),
                            op,
                            rhs: Box::new(ValueExpr::Const(n)),
                        }),
                    }],
                    None,
                ));
            }
        }
        ts.restore(pcp);
    }

    if let Some(ev) = try_parse_most_common_color_state_trigger(ts) {
        return Ok((vec![ev], None));
    }

    // `the final chapter ability of <saga> (resolves|triggers)`
    {
        let scp = ts.checkpoint();
        if ts.eat_phrase(&["the", "final", "chapter", "ability", "of"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && flt.subtypes.iter().any(|s| s.eq_ignore_ascii_case("saga"))
            && ts.eat_any_word(&["resolves", "triggers"])
        {
            let player = match flt.controller {
                Some(ControllerRelation::You) => Some(PlayerRef::You),
                Some(ControllerRelation::Opponent | ControllerRelation::Opponents) => {
                    Some(PlayerRef::AnyOpponent)
                }
                None => Some(PlayerRef::AnyPlayer),
                _ => None,
            };
            if let Some(player) = player {
                return Ok((
                    vec![TriggerEvent::PlayerAction {
                        player,
                        action: PlayerTriggerKind::SagaFinalChapterResolved,
                    }],
                    None,
                ));
            }
        }
        ts.restore(scp);
    }

    // `a land's ability causes <player> to add one or more mana [of the chosen color]`
    {
        let lcp = ts.checkpoint();
        if ts.eat_phrase(&["a", "land's", "ability", "causes"])
            && let Ok(player) = try_parse(ts, parse_player_ref)
            && ts.eat_phrase(&["to", "add", "one", "or", "more", "mana"])
        {
            let chosen_color_only = ts.eat_phrase(&["of", "the", "chosen", "color"]);
            return Ok((
                vec![TriggerEvent::LandAbilityAddsMana {
                    player,
                    chosen_color_only,
                }],
                None,
            ));
        }
        ts.restore(lcp);
    }

    // `a player other than ~'s owner controls it`
    {
        let ocp = ts.checkpoint();
        if ts.eat_phrase(&["a", "player", "other", "than"])
            && ts.eat_tilde()
            && ts.eat_phrase(&["'s", "owner", "controls", "it"])
        {
            return Ok((
                vec![TriggerEvent::LoseControl {
                    player: PlayerRef::AnyPlayer,
                    subject: SubjectRef::SelfObject,
                }],
                None,
            ));
        }
        ts.restore(ocp);
    }
    {
        let rcp = ts.checkpoint();
        if ts.eat_phrase(&["one", "or", "more"]) {
            let kind = opt(ts, parse_counter_kind).unwrap_or(CounterKind::Any);
            if (ts.eat_word("counters") || ts.eat_word("counter"))
                && ts.eat_phrase(&["are", "removed", "from"])
                && let Ok(subject) = try_parse(ts, parse_subject_ref)
            {
                return Ok((
                    vec![TriggerEvent::CounterEvent {
                        subject,
                        kind,
                        event: CounterTriggerKind::Removed {
                            while_exiled: false,
                            last_counter: false,
                        },
                    }],
                    None,
                ));
            }
        }
        ts.restore(rcp);
    }

    // `an ability of (<equipped creature> | <flt>) is activated`
    {
        let acp = ts.checkpoint();
        if ts.eat_phrase(&["an", "ability", "of"]) {
            let source_cond = if ts.eat_phrase(&["equipped", "creature"]) {
                Some(ConditionExpr::SubjectMatches {
                    subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::EquippedCreature)),
                    filter: Box::new(ObjectFilter {
                        any_types: CardTypeMask::CREATURE,
                        ..Default::default()
                    }),
                })
            } else if ts.eat_phrase(&["enchanted", "creature"]) {
                Some(ConditionExpr::SubjectMatches {
                    subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::EnchantedCreature)),
                    filter: Box::new(ObjectFilter {
                        any_types: CardTypeMask::CREATURE,
                        ..Default::default()
                    }),
                })
            } else if let Ok(flt) = try_parse(ts, parse_object_filter) {
                Some(ConditionExpr::SubjectMatches {
                    subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::ThatPermanent)),
                    filter: Box::new(flt),
                })
            } else {
                None
            };
            if let Some(cond) = source_cond
                && ts.eat_phrase(&["is", "activated"])
            {
                return Ok((
                    vec![TriggerEvent::AbilityActivated {
                        player: PlayerRef::AnyPlayer,
                        non_mana_only: false,
                        has_x_mana_in_cost: false,
                    }],
                    Some(cond),
                ));
            }
        }
        ts.restore(acp);
    }

    // `a mana ability of (~ | <flt>) resolves`
    // Per CR 605.3b, activated mana abilities resolve immediately upon activation.
    {
        let mcp = ts.checkpoint();
        if ts.eat_phrase(&["a", "mana", "ability", "of"]) {
            let source_cond = if ts.eat_tilde() {
                Some(ConditionExpr::SubjectMatches {
                    subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::ThatPermanent)),
                    filter: Box::new(ObjectFilter {
                        predicates: vec![FilterPredicate::NamedSelf],
                        ..Default::default()
                    }),
                })
            } else if ts.peek_word().is_some_and(|w| {
                w.eq_ignore_ascii_case("equipped") || w.eq_ignore_ascii_case("enchanted")
            }) {
                None
            } else if let Ok(flt) = try_parse(ts, parse_object_filter) {
                Some(ConditionExpr::SubjectMatches {
                    subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::ThatPermanent)),
                    filter: Box::new(flt),
                })
            } else {
                None
            };
            if let Some(cond) = source_cond
                && ts.eat_word("resolves")
            {
                let mana_only = ConditionExpr::Not(Box::new(ConditionExpr::Flag(
                    ConditionFlag::IsNotManaAbility,
                )));
                return Ok((
                    vec![TriggerEvent::AbilityActivated {
                        player: PlayerRef::AnyPlayer,
                        non_mana_only: false,
                        has_x_mana_in_cost: false,
                    }],
                    Some(merge_cond(Some(cond), mana_only)),
                ));
            }
        }
        ts.restore(mcp);
    }

    // Player-initiated events (`<player> casts ...`, `<player> sacrifices ...`, `<player> draws ...`, `you cycle ~`, etc.)
    {
        let cp = ts.checkpoint();
        let (player_opt, is_one_or_more_player) =
            if ts.eat_phrase(&["one", "or", "more", "players"]) {
                (Some(PlayerRef::EachPlayer), true)
            } else if ts.eat_phrase(&["one", "or", "more", "of", "your", "opponents"])
                || ts.eat_phrase(&["one", "or", "more", "opponents"])
            {
                (Some(PlayerRef::EachOpponent), true)
            } else {
                (try_parse(ts, parse_player_ref).ok(), false)
            };
        if let Some(player) = player_opt
            && let Some((mut evs, mut player_cond)) =
                try_parse_player_trigger_event_with_cond(ts, player)?
        {
            if is_one_or_more_player {
                for ev in &mut evs {
                    if let TriggerEvent::LifeChanged { one_or_more, .. } = ev {
                        *one_or_more = true;
                    }
                }
            }
            // Support Oxford-comma and `or`-chained shared-player multi-clause trigger lists:
            // e.g. `Whenever an opponent attacks you with two or more creatures, draws their second card each turn, or casts their second spell each turn, ...`
            // Require either an explicit `or` (with the chained list ending before the trigger-header `,`)
            // or a comma-separated list closed by `, or <event>,` so we never swallow the effect body.
            let list_cp = ts.checkpoint();
            let mut extra = Vec::new();
            let mut extra_cond: Option<ConditionExpr> = None;
            let mut saw_or = false;
            loop {
                let step_cp = ts.checkpoint();
                let had_comma = ts.eat_comma();
                let had_or = ts.eat_word("or");
                if !had_comma && !had_or {
                    ts.restore(step_cp);
                    break;
                }
                if had_comma
                    && !had_or
                    && ts
                        .peek_word()
                        .is_some_and(|w| w.eq_ignore_ascii_case("then"))
                {
                    ts.restore(step_cp);
                    break;
                }
                if let Ok(Some((more, more_cond))) =
                    try_parse(ts, |s| try_parse_player_trigger_event_with_cond(s, player))
                {
                    extra.extend(more);
                    if let Some(mc) = more_cond {
                        extra_cond = Some(merge_cond(extra_cond, mc));
                    }
                    if had_or {
                        saw_or = true;
                        break;
                    }
                    continue;
                }
                ts.restore(step_cp);
                break;
            }
            if saw_or
                && !extra.is_empty()
                && (matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Comma))
                    || ts.peek_phrase(&["this", "turn"])
                    || ts.peek_phrase(&["this", "combat"])
                    || ts.peek_phrase(&["each", "turn"]))
            {
                evs.extend(extra);
                if let Some(ec) = extra_cond {
                    player_cond = Some(merge_cond(player_cond, ec));
                }
            } else {
                ts.restore(list_cp);
            }
            return Ok((evs, player_cond));
        }
        ts.restore(cp);
    }

    // `the <ordinal> [<flt>] spell of a turn is cast` (`Nullstone Gargoyle`, `Erayo`)
    {
        let ocp = ts.checkpoint();
        if ts.eat_word("the")
            && let Some(nth) = eat_ordinal(ts)
            && let Ok(mut flt) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["of", "a", "turn", "is", "cast"])
        {
            flt.predicates
                .push(FilterPredicate::NthSpellCastThisTurn(nth));
            return Ok((
                vec![TriggerEvent::SpellCast {
                    caster: PlayerRef::AnyPlayer,
                    spell: Some(flt),
                    from_outside_hand: false,
                }],
                None,
            ));
        }
        ts.restore(ocp);
    }

    // `the <ordinal> <kind> counter is put on <subj>`
    {
        let ocp = ts.checkpoint();
        if ts.eat_word("the")
            && let Some(nth) = eat_ordinal(ts)
            && let Ok(kind) = try_parse(ts, parse_counter_kind)
            && ts.eat_phrase(&["counter", "is", "put", "on"])
            && let Ok(subject) = try_parse(ts, parse_subject_ref)
        {
            return Ok((
                vec![TriggerEvent::CounterEvent {
                    subject,
                    kind,
                    event: CounterTriggerKind::NthPut { nth },
                }],
                None,
            ));
        }
        ts.restore(ocp);
    }

    // `there are no creatures on the battlefield`
    if ts.eat_phrase(&[
        "there",
        "are",
        "no",
        "creatures",
        "on",
        "the",
        "battlefield",
    ]) || ts.eat_phrase(&["no", "creatures", "are", "on", "the", "battlefield"])
    {
        return Ok((
            vec![TriggerEvent::Global(
                GlobalTriggerKind::NoCreaturesOnBattlefield,
            )],
            None,
        ));
    }

    // `there are <N>[,<N2>] or more <kind> counters on <subj>`
    {
        let ncp = ts.checkpoint();
        if ts.eat_phrase(&["there", "are"])
            && let Some(mut n) = ts.next_number(false)
        {
            let comma_cp = ts.checkpoint();
            if ts.eat_comma() {
                if let Some(lo) = ts.next_number(false) {
                    n = n.saturating_mul(1000).saturating_add(lo);
                } else {
                    ts.restore(comma_cp);
                }
            }
            if ts.eat_phrase(&["or", "more"])
                && let Ok(kind) = try_parse(ts, parse_counter_kind)
                && (ts.eat_word("counters") || ts.eat_word("counter"))
                && ts.eat_word("on")
                && let Ok(subject) = try_parse(ts, parse_subject_ref)
            {
                return Ok((
                    vec![TriggerEvent::CounterEvent {
                        subject,
                        kind,
                        event: CounterTriggerKind::Threshold {
                            min_count: u16::try_from(n.max(1)).unwrap_or(u16::MAX),
                        },
                    }],
                    None,
                ));
            }
        }
        ts.restore(ncp);
    }

    // `[a/an | the last | ] <kind> counter(s) is/are removed from <subj> [while it's exiled]`
    {
        let rcp = ts.checkpoint();
        let last_counter = ts.eat_phrase(&["the", "last"]);
        if !last_counter {
            let _ = ts.eat_phrase(&["one", "or", "more"]) || ts.eat_word("a") || ts.eat_word("an");
        }
        if let Ok(kind) = try_parse(ts, parse_counter_kind)
            && (ts.eat_word("counter") || ts.eat_word("counters"))
            && (ts.eat_phrase(&["is", "removed", "from"])
                || ts.eat_phrase(&["are", "removed", "from"]))
            && let Ok(subject) = try_parse(ts, parse_subject_ref)
        {
            let while_exiled = ts.eat_phrase(&["while", "it's", "exiled"]);
            return Ok((
                vec![TriggerEvent::CounterEvent {
                    subject,
                    kind,
                    event: CounterTriggerKind::Removed {
                        while_exiled,
                        last_counter,
                    },
                }],
                None,
            ));
        }
        ts.restore(rcp);
    }

    // `[one or more | a | an] [<kind>] counter(s) is/are put on <subj>`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["one", "or", "more"]) || ts.eat_word("a") || ts.eat_word("an") {
            let kind = opt(ts, parse_counter_kind);
            if (ts.eat_word("counters") || ts.eat_word("counter"))
                && (ts.eat_phrase(&["are", "put", "on"]) || ts.eat_phrase(&["is", "put", "on"]))
            {
                let _ = ts.eat_phrase(&["one", "or", "more"]);
                let subject = parse_subject_ref(ts)?;
                return Ok((
                    vec![TriggerEvent::CounterPlaced {
                        subject,
                        kind,
                        by_controller_only: false,
                    }],
                    None,
                ));
            }
        }
        ts.restore(cp);
    }

    // `the Ring tempts you`
    if ts.eat_phrase(&["the", "ring", "tempts", "you"]) {
        return Ok((
            vec![TriggerEvent::Global(GlobalTriggerKind::RingTemptsYou)],
            None,
        ));
    }

    // `chaos ensues` (Planechase)
    if ts.eat_phrase(&["chaos", "ensues"]) {
        return Ok((
            vec![TriggerEvent::Global(GlobalTriggerKind::ChaosEnsues)],
            None,
        ));
    }

    // `<opponent-controlled spell or ability> causes you to discard <subj>`,
    // `<cause_flt> causes <player> to (gain|lose) life`,
    // `<cause_flt> causes <subj> to be put into <zone> [from <zone2>]`
    {
        let fcp = ts.checkpoint();
        if let Ok(cause) = try_parse(ts, parse_object_filter) {
            let after_cause = ts.checkpoint();
            if cause.any_spell
                && cause.is_ability
                && cause.controller == Some(ControllerRelation::Opponent)
                && ts.eat_phrase(&["causes", "you", "to", "discard"])
                && let Ok(subject) = try_parse(ts, parse_subject_ref)
            {
                return Ok((
                    vec![TriggerEvent::ForcedDiscard {
                        player: PlayerRef::You,
                        subject,
                    }],
                    None,
                ));
            }
            ts.restore(after_cause);
            if ts.eat_word("causes") {
                let inner_cp = ts.checkpoint();
                if let Ok(player) = try_parse(ts, parse_player_ref)
                    && ts.eat_word("to")
                {
                    let gained_opt = if ts.eat_phrase(&["gain", "life"]) {
                        Some(true)
                    } else if ts.eat_phrase(&["lose", "life"]) {
                        Some(false)
                    } else {
                        None
                    };
                    if let Some(gained) = gained_opt {
                        let source_cond = ConditionExpr::SubjectMatches {
                            subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::ThatSource)),
                            filter: Box::new(cause),
                        };
                        return Ok((
                            vec![TriggerEvent::LifeChanged {
                                player,
                                gained,
                                exact_amount: None,
                                one_or_more: false,
                            }],
                            Some(source_cond),
                        ));
                    }
                }
                ts.restore(inner_cp);
                if let Ok(mut subject) = try_parse(ts, parse_subject_ref)
                    && ts.eat_phrase(&["to", "be", "put", "into"])
                    && let Ok(z) = try_parse(ts, parse_zone_ref)
                {
                    let dest_owner_ok = if z.zone == ZoneKind::Graveyard {
                        let req_owner = match z.owner {
                            ZoneOwner::You => Some(Some(ControllerRelation::OwnerYou)),
                            ZoneOwner::Opponent
                            | ZoneOwner::Opponents
                            | ZoneOwner::SingleOpponent => {
                                Some(Some(ControllerRelation::OwnerOpponent))
                            }
                            ZoneOwner::ThatPlayer => {
                                Some(Some(ControllerRelation::OwnerThatPlayer))
                            }
                            ZoneOwner::Any
                            | ZoneOwner::SinglePlayer
                            | ZoneOwner::All
                            | ZoneOwner::Default
                            | ZoneOwner::ItsOwner
                            | ZoneOwner::TheirOwners
                            | ZoneOwner::ItsController
                            | ZoneOwner::TheirControllers
                            | ZoneOwner::EachPlayer => Some(None),
                            ZoneOwner::TargetOpponent
                            | ZoneOwner::TargetPlayer
                            | ZoneOwner::DefendingPlayer
                            | ZoneOwner::ThatCreatureOwner
                            | ZoneOwner::ThoseOpponents
                            | ZoneOwner::ThosePlayers
                            | ZoneOwner::EnchantedPlayer
                            | ZoneOwner::TargetPlayers(_)
                            | ZoneOwner::TargetOpponents(_)
                            | ZoneOwner::UpToOneTargetOpponent
                            | ZoneOwner::ChallengeDeck(_)
                            | ZoneOwner::PlayerToRight
                            | ZoneOwner::PlayerToLeft
                            | ZoneOwner::SelfOwnersOpponent
                            | ZoneOwner::HandContainingSelf => None,
                        };
                        match req_owner {
                            Some(None) => true,
                            Some(Some(owner_rel)) => match &mut subject {
                                SubjectRef::Group(flt)
                                | SubjectRef::All(flt)
                                | SubjectRef::Each(flt)
                                | SubjectRef::Counted { filter: flt, .. } => {
                                    if flt.owner.is_none() {
                                        flt.owner = Some(owner_rel);
                                        true
                                    } else {
                                        flt.owner == Some(owner_rel)
                                    }
                                }
                                _ => false,
                            },
                            None => false,
                        }
                    } else {
                        matches!(
                            z.owner,
                            ZoneOwner::Default
                                | ZoneOwner::Any
                                | ZoneOwner::All
                                | ZoneOwner::ItsOwner
                                | ZoneOwner::TheirOwners
                                | ZoneOwner::ItsController
                                | ZoneOwner::TheirControllers
                                | ZoneOwner::EachPlayer
                        )
                    };
                    let from_opt = {
                        let from_cp = ts.checkpoint();
                        if ts.eat_word("from") {
                            match try_parse(ts, parse_zone_ref) {
                                Ok(zf)
                                    if zf.zone == ZoneKind::Battlefield
                                        || zf.owner == ZoneOwner::Default =>
                                {
                                    Some(Some(zf.zone))
                                }
                                _ => {
                                    ts.restore(from_cp);
                                    None
                                }
                            }
                        } else {
                            Some(None)
                        }
                    };
                    if dest_owner_ok && let Some(from) = from_opt {
                        let source_cond = ConditionExpr::SubjectMatches {
                            subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::ThatSource)),
                            filter: Box::new(cause),
                        };
                        return Ok((
                            vec![TriggerEvent::ZoneChange {
                                from,
                                exclude_from: None,
                                to: Some(z.zone),
                                subject,
                                by_controller_spell_or_ability: false,
                                entered_tapped: None,
                            }],
                            Some(source_cond),
                        ));
                    }
                }
            }
        }
        ts.restore(fcp);
    }

    // `damage that would be dealt to <subject> is prevented`
    {
        let dcp = ts.checkpoint();
        if ts.eat_phrase(&["damage", "that", "would", "be", "dealt", "to"])
            && let Ok(target) = try_parse(ts, parse_subject_ref)
            && ts.eat_phrase(&["is", "prevented"])
        {
            return Ok((vec![TriggerEvent::DamagePrevented { target }], None));
        }
        ts.restore(dcp);
    }

    // `you're attacked` (modern Oracle contraction for `you are attacked`)
    if ts.eat_phrase(&["you're", "attacked"]) {
        return Ok((
            vec![TriggerEvent::PlayerAction {
                player: PlayerRef::You,
                action: PlayerTriggerKind::IsAttacked,
            }],
            None,
        ));
    }
    // `the chosen hand isn't behind its owner's back` (`Farewell to Arms`)
    if ts.eat_phrase(&[
        "the", "chosen", "hand", "isn't", "behind", "its", "owner's", "back",
    ]) {
        return Ok((
            vec![TriggerEvent::ChosenBodyPartPositionLost {
                part: crate::v2::ir::BodyPartKind::Hand,
                position: crate::v2::ir::PhysicalBodyPosition::BehindOwnersBack,
            }],
            None,
        ));
    }
    // `damage is dealt to ~` (`The Fallen Apart`)
    {
        let dcp = ts.checkpoint();
        if ts.eat_phrase(&["damage", "is", "dealt", "to"]) && ts.eat_tilde() {
            return Ok((
                vec![TriggerEvent::DealtDamage {
                    subject: SubjectRef::SelfObject,
                    combat_only: false,
                }],
                None,
            ));
        }
        ts.restore(dcp);
    }
    // `you're dealt [combat] damage` / `[combat] damage is dealt to you`
    const DEALT_TO_YOU: &[(&[&str], bool)] = &[
        (&["combat", "damage", "is", "dealt", "to", "you"], true),
        (&["damage", "is", "dealt", "to", "you"], false),
    ];
    if let Some(combat_only) = eat_table(ts, DEALT_TO_YOU) {
        let subj = if ts.eat_any_phrase(&[
            &["or", "a", "planeswalker", "you", "control"],
            &["and/or", "a", "planeswalker", "you", "control"],
        ]) {
            SubjectRef::Compound(vec![
                SubjectRef::Player(PlayerRef::You),
                SubjectRef::Group(Box::new(ObjectFilter {
                    any_types: CardTypeMask::PLANESWALKER,
                    controller: Some(ControllerRelation::You),
                    ..Default::default()
                })),
            ])
        } else {
            SubjectRef::Player(PlayerRef::You)
        };
        return Ok((
            vec![TriggerEvent::DealtDamage {
                subject: subj,
                combat_only,
            }],
            None,
        ));
    }
    if ts.eat_phrase(&[
        "damage", "is", "dealt", "to", "one", "of", "the", "chosen", "players",
    ]) {
        return Ok((
            vec![TriggerEvent::DealtDamage {
                subject: SubjectRef::Player(PlayerRef::ChosenPlayer),
                combat_only: false,
            }],
            None,
        ));
    }
    if ts.eat_any_phrase(&[&["you're", "dealt"], &["you", "are", "dealt"]]) {
        let combat_only = ts.eat_word("combat");
        if ts.eat_word("damage") {
            return Ok((
                vec![TriggerEvent::DealtDamage {
                    subject: SubjectRef::Player(PlayerRef::You),
                    combat_only,
                }],
                None,
            ));
        }
    }

    // `one or more opponents [each] lose [exactly <N>] life`
    {
        let ocp = ts.checkpoint();
        if ts.eat_phrase(&["one", "or", "more", "opponents"]) {
            let _ = ts.eat_word("each");
            if ts.eat_word("lose") {
                let exact_amount = if ts.eat_word("exactly")
                    && let Some(n) = ts.next_number(false)
                    && let Ok(n16) = u16::try_from(n)
                {
                    Some(n16)
                } else {
                    None
                };
                if ts.eat_word("life") {
                    return Ok((
                        vec![TriggerEvent::LifeChanged {
                            player: PlayerRef::EachOpponent,
                            gained: false,
                            exact_amount,
                            one_or_more: true,
                        }],
                        None,
                    ));
                }
            }
        }
        ts.restore(ocp);
    }

    // `a spell or ability causes (<player> | its controller) to shuffle (their|your) library`
    {
        let scp = ts.checkpoint();
        if ts.eat_phrase(&["a", "spell", "or", "ability", "causes"]) {
            let player_opt = if ts.eat_phrase(&["its", "controller"]) {
                Some(PlayerRef::AnyPlayer)
            } else {
                try_parse(ts, parse_player_ref).ok()
            };
            if let Some(player) = player_opt
                && (ts.eat_phrase(&["to", "shuffle", "their", "library"])
                    || ts.eat_phrase(&["to", "shuffle", "your", "library"]))
            {
                return Ok((vec![TriggerEvent::PlayerShufflesLibrary { player }], None));
            }
        }
        ts.restore(scp);
    }

    // `a spell or ability [you control | an opponent controls] counters a spell`
    {
        let ccp = ts.checkpoint();
        if ts.eat_phrase(&["a", "spell", "or", "ability"]) {
            let player = if ts.eat_phrase(&["you", "control"]) {
                PlayerRef::You
            } else if ts.eat_phrase(&["an", "opponent", "controls"]) {
                PlayerRef::AnyOpponent
            } else {
                PlayerRef::AnyPlayer
            };
            if ts.eat_phrase(&["counters", "a", "spell"]) {
                return Ok((
                    vec![TriggerEvent::PlayerAction {
                        player,
                        action: PlayerTriggerKind::CountersSpell,
                    }],
                    None,
                ));
            }
        }
        ts.restore(ccp);
    }

    // `a spell or ability you control exiles one or more permanents from the battlefield`
    {
        let ecp = ts.checkpoint();
        if ts.eat_phrase(&["a", "spell", "or", "ability", "you", "control", "exiles"])
            && {
                let _ = ts.eat_phrase(&["one", "or", "more"]);
                true
            }
            && let Ok(mut subject) = try_parse(ts, parse_subject_ref)
        {
            let mut from = if ts.eat_word("from") {
                try_parse(ts, parse_zone_ref).ok().map(|z| z.zone)
            } else {
                None
            };
            if from.is_none()
                && let SubjectRef::Group(ref mut flt) = subject
                && flt.zones.len() == 1
                && flt.zones[0].zone == ZoneKind::Battlefield
            {
                from = Some(ZoneKind::Battlefield);
                flt.zones.clear();
            }
            return Ok((
                vec![TriggerEvent::ZoneChange {
                    from,
                    exclude_from: None,
                    to: Some(ZoneKind::Exile),
                    subject,
                    by_controller_spell_or_ability: true,
                    entered_tapped: None,
                }],
                None,
            ));
        }
        ts.restore(ecp);
    }

    // `a spell or ability you control causes [one or more] <subject> to be exiled [from <zone_ref>]`
    {
        let ecp = ts.checkpoint();
        if ts.eat_phrase(&["a", "spell", "or", "ability", "you", "control", "causes"]) {
            let is_one_or_more = ts.eat_phrase(&["one", "or", "more"]);
            if let Ok(mut subject) = try_parse(ts, parse_subject_ref)
                && ts.eat_phrase(&["to", "be", "exiled"])
            {
                subject = apply_trigger_subject_grouping(subject, is_one_or_more);
                let mut valid = true;
                let mut from = None;
                if ts.eat_word("from") {
                    if let Ok(z) = try_parse(ts, parse_zone_ref) {
                        from = Some(z.zone);
                        let required_owner = match z.owner {
                            ZoneOwner::Default | ZoneOwner::Any | ZoneOwner::All => None,
                            ZoneOwner::You => Some(ControllerRelation::You),
                            ZoneOwner::Opponent | ZoneOwner::Opponents => {
                                Some(ControllerRelation::Opponent)
                            }
                            _ => {
                                valid = false;
                                None
                            }
                        };
                        if let Some(req_owner) = required_owner {
                            match &mut subject {
                                SubjectRef::Group(flt)
                                | SubjectRef::All(flt)
                                | SubjectRef::Each(flt)
                                | SubjectRef::Counted { filter: flt, .. } => {
                                    if flt.owner.is_some_and(|prev| prev != req_owner) {
                                        valid = false;
                                    } else {
                                        flt.owner = Some(req_owner);
                                    }
                                }
                                _ => valid = false,
                            }
                        }
                    } else {
                        valid = false;
                    }
                }
                if valid {
                    return Ok((
                        vec![TriggerEvent::ZoneChange {
                            from,
                            exclude_from: None,
                            to: Some(ZoneKind::Exile),
                            subject,
                            by_controller_spell_or_ability: true,
                            entered_tapped: None,
                        }],
                        None,
                    ));
                }
            }
        }
        ts.restore(ecp);
    }

    // `a spell or ability you control causes <player> to lose [exactly <N>] life`
    {
        let lcp = ts.checkpoint();
        if ts.eat_phrase(&["a", "spell", "or", "ability", "you", "control", "causes"])
            && let Ok(player) = try_parse(ts, parse_player_ref)
            && ts.eat_phrase(&["to", "lose"])
        {
            let exact_amount = if ts.eat_word("exactly") {
                match ts.next_number(false).and_then(|n| u16::try_from(n).ok()) {
                    Some(n) if n >= 1 => Some(Some(n)),
                    _ => None,
                }
            } else {
                Some(None)
            };
            if let Some(exact_amount) = exact_amount
                && ts.eat_word("life")
            {
                return Ok((
                    vec![TriggerEvent::LifeLossFromControllerSpellOrAbility {
                        player,
                        exact_amount,
                    }],
                    None,
                ));
            }
        }
        ts.restore(lcp);
    }

    // `you and/or at least one permanent you control becomes the target of <flt>`
    {
        let lcp = ts.checkpoint();
        if ts.eat_phrase(&["you", "and/or", "at", "least", "one"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && (ts.eat_phrase(&["becomes", "the", "target", "of"])
                || ts.eat_phrase(&["become", "the", "target", "of"]))
            && let Ok(source) = try_parse(ts, parse_object_filter)
        {
            return Ok((
                vec![TriggerEvent::BecomesTarget {
                    subject: SubjectRef::Compound(vec![
                        SubjectRef::Player(PlayerRef::You),
                        SubjectRef::Group(Box::new(flt)),
                    ]),
                    source,
                }],
                None,
            ));
        }
        ts.restore(lcp);
    }

    // `day becomes night or night becomes day` / `it becomes day` / `it becomes night`
    if ts.eat_any_phrase(&[
        &["day", "becomes", "night", "or", "night", "becomes", "day"],
        &["day", "becomes", "night"],
        &["night", "becomes", "day"],
        &["it", "becomes", "day"],
        &["it", "becomes", "night"],
    ]) {
        return Ok((
            vec![TriggerEvent::Global(GlobalTriggerKind::DayNightChanged)],
            None,
        ));
    }

    // `a/an [another] [noncreature] [color] source [you control] deals [combat] damage [to <tgt>]`
    {
        let cp = ts.checkpoint();
        let started_another = ts.eat_word("another");
        if started_another || ts.eat_word("a") || ts.eat_word("an") {
            let mut src_flt = ObjectFilter::default();
            if started_another || ts.eat_word("another") {
                src_flt.flags = src_flt.flags.union(FilterFlags::EXCLUDE_SELF);
            }
            if ts.eat_word("noncreature") {
                src_flt.forbidden_types = src_flt
                    .forbidden_types
                    .union(crate::ast::CardTypeMask::CREATURE);
            }
            if let Some(w) = ts.peek_word()
                && let Some(c) = crate::vocab::lookup_color(&w.to_ascii_lowercase())
            {
                ts.next_word();
                src_flt.any_colors = src_flt.any_colors.union(c);
            }
            if ts.eat_word("source") {
                if ts.eat_phrase(&["you", "control"]) {
                    src_flt.controller = Some(crate::ast::ControllerRelation::You);
                } else if ts.eat_phrase(&["an", "opponent", "controls"]) {
                    src_flt.controller = Some(crate::ast::ControllerRelation::Opponent);
                }
                if ts.eat_phrase(&["other", "than"]) && ts.eat_tilde() {
                    src_flt.flags = src_flt.flags.union(FilterFlags::EXCLUDE_SELF);
                }
                let (combat_only, noncombat_only, threshold) = if ts.eat_word("deals") {
                    let thr = {
                        let tcp = ts.checkpoint();
                        if ts.eat_word("exactly")
                            && let Some(n) = ts.next_number(false)
                            && let Ok(u) = u16::try_from(n)
                            && u >= 1
                        {
                            Some((true, u))
                        } else {
                            ts.restore(tcp);
                            if let Some(n) = ts.next_number(false)
                                && let Ok(u) = u16::try_from(n)
                                && u >= 1
                                && ts.eat_phrase(&["or", "more"])
                            {
                                Some((false, u))
                            } else {
                                ts.restore(tcp);
                                None
                            }
                        }
                    };
                    let is_combat = ts.eat_word("combat");
                    let is_noncombat = !is_combat && ts.eat_word("noncombat");
                    if ts.eat_word("damage") {
                        (Some(is_combat), is_noncombat, thr)
                    } else {
                        (None, false, None)
                    }
                } else {
                    (None, false, None)
                };
                if let Some(combat_only) = combat_only {
                    let target = if ts.eat_word("to") {
                        let _ = ts.eat_phrase(&["one", "or", "more", "of"])
                            || ts.eat_phrase(&["one", "or", "more"]);
                        if ts.eat_phrase(&["permanents", "and/or", "players"])
                            || ts.eat_word("players")
                        {
                            Some(SubjectRef::Player(PlayerRef::EachPlayer))
                        } else {
                            Some(parse_subject_ref(ts)?)
                        }
                    } else {
                        None
                    };
                    let eq_cond = {
                        let eq_cp = ts.checkpoint();
                        if ts.eat_phrase(&["equal", "to"])
                            && let Ok(val) = try_parse(ts, parse_value_expr)
                        {
                            Some(ConditionExpr::Compare {
                                lhs: Box::new(ValueExpr::PriorActionCount(
                                    PriorActionKind::DealtDamageThisWay,
                                )),
                                op: CompareOp::Eq,
                                rhs: Box::new(val),
                            })
                        } else {
                            ts.restore(eq_cp);
                            None
                        }
                    };
                    let ev = if let Some((exact, amount)) = threshold {
                        TriggerEvent::DealsThresholdDamage {
                            combat_only,
                            noncombat_only,
                            source: Some(SubjectRef::Each(Box::new(src_flt))),
                            target,
                            exact,
                            amount,
                        }
                    } else {
                        TriggerEvent::DealsDamage {
                            combat_only,
                            noncombat_only,
                            source: Some(SubjectRef::Group(Box::new(src_flt))),
                            target,
                        }
                    };
                    return Ok((vec![ev], eq_cond));
                }
            }
        }
        ts.restore(cp);
    }

    // `<N> or more <flt> attack[s] [<defender> | different players | the same player]`
    {
        let acp = ts.checkpoint();
        if let Some(n) = ts.next_number(false)
            && n >= 2
            && ts.eat_phrase(&["or", "more"])
            && let Ok(mut flt) = try_parse(ts, parse_object_filter)
            && ts.eat_any_word(&["attack", "attacks"])
        {
            let min_count = u8::try_from(n).unwrap_or(u8::MAX);
            if ts.eat_phrase(&["in", "a", "band"]) {
                return Ok((
                    vec![TriggerEvent::AttackInBand {
                        filter: flt,
                        min_count: u16::from(min_count),
                    }],
                    None,
                ));
            }
            if let Some(same_target) = eat_multi_attack_same_target(ts) {
                return Ok((
                    vec![TriggerEvent::MultiAttackTargetRelation {
                        filter: flt,
                        min_count,
                        same_target,
                    }],
                    None,
                ));
            }
            let defender = if !matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Comma)) {
                try_parse(ts, parse_player_ref).ok()
            } else {
                None
            };
            let player = match flt.controller {
                Some(ControllerRelation::You) => {
                    flt.controller = None;
                    PlayerRef::You
                }
                Some(ControllerRelation::Opponent | ControllerRelation::Opponents) => {
                    flt.controller = None;
                    PlayerRef::AnyOpponent
                }
                _ => PlayerRef::AnyPlayer,
            };
            return Ok((
                vec![TriggerEvent::PlayerAttacksWith {
                    player,
                    defender,
                    filter: flt,
                    min_count,
                }],
                None,
            ));
        }
        ts.restore(acp);
    }

    // `~ and (at least <N> [other] (creatures | <flt>) | another creature) attack [different players | the same player]`
    {
        let cp = ts.checkpoint();
        if let Ok(subject) = try_parse(ts, parse_subject_ref) {
            let min_opt = if ts.eat_phrase(&["and", "at", "least"])
                && let Some(n) = ts.next_number(false)
            {
                let _ = ts.eat_word("other");
                Some((u8::try_from(n).unwrap_or(1), false))
            } else if ts.eat_phrase(&["and", "another"]) {
                Some((2, true))
            } else {
                None
            };
            if let Some((min_count, is_another)) = min_opt {
                let bcp = ts.checkpoint();
                if ts.eat_any_word(&["creatures", "creature"])
                    && ts.eat_any_word(&["attack", "attacks"])
                {
                    if let Some(same_target) = eat_multi_attack_same_target(ts) {
                        let min_others = if is_another { 1 } else { min_count };
                        return Ok((
                            vec![TriggerEvent::SubjectAndOthersAttackRelation {
                                subject,
                                filter: ObjectFilter {
                                    any_types: CardTypeMask::CREATURE,
                                    ..Default::default()
                                },
                                min_others,
                                same_target,
                            }],
                            None,
                        ));
                    }
                    return Ok((
                        vec![TriggerEvent::AttacksWithOthers {
                            subject: Some(subject),
                            min_count,
                        }],
                        None,
                    ));
                }
                ts.restore(bcp);
                if let Ok(mut flt) = try_parse(ts, parse_object_filter)
                    && ts.eat_any_word(&["attack", "attacks"])
                {
                    if let Some(same_target) = eat_multi_attack_same_target(ts) {
                        let min_others = if is_another { 1 } else { min_count };
                        return Ok((
                            vec![TriggerEvent::SubjectAndOthersAttackRelation {
                                subject,
                                filter: flt,
                                min_others,
                                same_target,
                            }],
                            None,
                        ));
                    }
                    flt.combat = Some(CombatState::Attacking);
                    flt.flags = flt.flags.union(FilterFlags::EXCLUDE_SELF);
                    let extra = ConditionExpr::Controls {
                        player: PlayerRef::You,
                        filter: Box::new(flt),
                        min_count: u16::from(min_count),
                    };
                    return Ok((
                        vec![TriggerEvent::AttacksWithOthers {
                            subject: Some(subject),
                            min_count,
                        }],
                        Some(extra),
                    ));
                }
            }
        }
        ts.restore(cp);
    }

    // Subject-initiated events: support `one or more <flt>`, `fortified land`, compound `or`/`and/or` subjects,
    // comma-separated subject lists (`a Swamp, Mountain, black permanent, or red permanent`), and post-subject qualifiers.
    let is_one_or_more = ts.eat_phrase(&["one", "or", "more"]);
    let first_subj_res = if ts.eat_phrase(&["fortified", "land"]) {
        Ok(SubjectRef::Anaphora(AnaphoraRef::EnchantedPermanent))
    } else {
        parse_subject_ref(ts)
    };
    let first_subj = match first_subj_res {
        Ok(s) => apply_trigger_subject_grouping(s, is_one_or_more),
        Err(err) => {
            if let Some(state_ev) = try_parse_state_trigger_fallback(ts, state_fallback_cp) {
                return Ok((vec![state_ev], None));
            }
            return Err(err);
        }
    };
    let mut subject = {
        let cp = ts.checkpoint();
        let mut parts = vec![first_subj.clone()];
        // Comma-separated subject list ending in `, or <flt>`
        let mut list_ok = false;
        loop {
            let lcp = ts.checkpoint();
            if ts.eat_comma() {
                if ts.eat_word("or") {
                    let part_one_or_more = is_one_or_more || ts.eat_phrase(&["one", "or", "more"]);
                    if let Ok(last_s) = try_parse(ts, parse_subject_ref) {
                        parts.push(apply_trigger_subject_grouping(last_s, part_one_or_more));
                        list_ok = true;
                        break;
                    }
                    ts.restore(lcp);
                    break;
                }
                let part_one_or_more = is_one_or_more || ts.eat_phrase(&["one", "or", "more"]);
                if let Ok(next_s) = try_parse(ts, parse_subject_ref) {
                    parts.push(apply_trigger_subject_grouping(next_s, part_one_or_more));
                    continue;
                }
                ts.restore(lcp);
                break;
            }
            break;
        }
        if list_ok {
            SubjectRef::Compound(parts)
        } else {
            ts.restore(cp);
            if ts.eat_word("or") || ts.eat_word("and/or") {
                if matches!(first_subj, SubjectRef::SelfObject)
                    && (ts.eat_phrase(&["a", "creature", "it's", "paired", "with"])
                        || ts.eat_phrase(&["the", "creature", "it's", "paired", "with"]))
                {
                    SubjectRef::BothPairedCreatures
                } else {
                    let other_one_or_more = is_one_or_more || ts.eat_phrase(&["one", "or", "more"]);
                    if let Ok(other_subj) = try_parse(ts, parse_subject_ref) {
                        SubjectRef::Compound(vec![
                            first_subj,
                            apply_trigger_subject_grouping(other_subj, other_one_or_more),
                        ])
                    } else {
                        ts.restore(cp);
                        first_subj
                    }
                }
            } else {
                ts.restore(cp);
                first_subj
            }
        }
    };

    // Support player-qualified subjects like `the opponent who controls an artifact named ...`
    // followed by a player-initiated trigger verb (e.g. `draws a card`, `gains life`).
    if let SubjectRef::PlayerWhoControls {
        player,
        ref filter,
        min_count,
    } = subject
    {
        let pcp = ts.checkpoint();
        if let Ok(Some((evs, player_cond))) =
            try_parse(ts, |s| try_parse_player_trigger_event_with_cond(s, player))
        {
            let ctrl_cond = ConditionExpr::Controls {
                player: PlayerRef::ThatPlayer,
                filter: filter.clone(),
                min_count,
            };
            let merged = Some(merge_cond(player_cond, ctrl_cond));
            return Ok((evs, merged));
        }
        ts.restore(pcp);
    }

    let post_cond = subject_events::eat_subject_post_qualifiers(ts, &mut subject);

    let (first_ev, verb_cond) =
        match subject_events::parse_subject_trigger_verb(ts, subject.clone()) {
            Ok(pair) => pair,
            Err(err) => {
                if let Some(state_ev) = try_parse_state_trigger_fallback(ts, state_fallback_cp) {
                    return Ok((vec![state_ev], None));
                }
                return Err(err);
            }
        };
    let has_first_verb_cond = verb_cond.is_some();
    let cond = match (post_cond, verb_cond) {
        (Some(p), Some(v)) => Some(merge_cond(Some(p), v)),
        (Some(p), None) => Some(p),
        (None, v) => v,
    };
    let mut events = first_ev;

    // Optional Oxford-comma shared-subject trigger verb list ending in `, or <verb>`
    // (e.g. `Whenever ~ attacks, blocks, or becomes the target of a spell, ...`)
    {
        let list_cp = ts.checkpoint();
        let mut extra = Vec::new();
        let mut saw_or = false;
        let mut leaked_cond = false;
        loop {
            let step_cp = ts.checkpoint();
            if !ts.eat_comma() {
                break;
            }
            let had_or = ts.eat_word("or");
            if !had_or
                && ts
                    .peek_word()
                    .is_some_and(|w| w.eq_ignore_ascii_case("then") || w.eq_ignore_ascii_case("if"))
            {
                ts.restore(step_cp);
                break;
            }
            if let Ok((more_evs, more_cond)) = try_parse(ts, |s| {
                subject_events::parse_subject_trigger_verb(s, subject.clone())
            }) {
                if more_cond.is_some() || has_first_verb_cond {
                    leaked_cond = true;
                }
                extra.extend(more_evs);
                if had_or {
                    saw_or = true;
                    break;
                }
                continue;
            }
            ts.restore(step_cp);
            break;
        }
        if saw_or && !extra.is_empty() {
            if leaked_cond {
                return Err(
                    ts.err("per-verb trigger condition cannot leak across `or`-list events")
                );
            }
            events.extend(extra);
        } else {
            ts.restore(list_cp);
        }
    }

    // Optional compound trigger verbs sharing the same subject (`enters or attacks`, `enters or the creature it haunts dies`, `attacks or blocks`, `blocks or becomes blocked by ...`)
    loop {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["or", "the", "creature", "it", "haunts", "dies"]) {
            if has_first_verb_cond {
                return Err(
                    ts.err("per-verb trigger condition cannot leak across `or`-list events")
                );
            }
            events.push(TriggerEvent::SubjectState {
                subject: subject.clone(),
                event: SubjectTriggerKind::DiesOrHauntedDies,
            });
            continue;
        }
        ts.restore(cp);
        if ts.eat_word("or")
            && let Ok((next_evs, next_cond)) = try_parse(ts, |s| {
                subject_events::parse_subject_trigger_verb(s, subject.clone())
            })
        {
            if next_cond.is_some() || has_first_verb_cond {
                return Err(
                    ts.err("per-verb trigger condition cannot leak across `or`-list events")
                );
            }
            // Share trailing object in `blocks or becomes blocked by <target>` across both verbs.
            if let Some(TriggerEvent::BecomesBlocked {
                by: Some(by_subj), ..
            }) = next_evs.first()
                && let Some(TriggerEvent::Blocks {
                    blocked: prev_blocked @ None,
                    ..
                }) = events.last_mut()
            {
                *prev_blocked = Some(by_subj.clone());
            }
            events.extend(next_evs);
            continue;
        }
        ts.restore(cp);
        break;
    }

    Ok((events, cond))
}

fn try_parse_player_trigger_event_with_cond(
    ts: &mut TokenStream<'_>,
    player: PlayerRef,
) -> PResult<Option<(Vec<TriggerEvent>, Option<ConditionExpr>)>> {
    // `<player> casts a spell without asking your permission while casting it` (`Common Courtesy`)
    {
        let ccp = ts.checkpoint();
        if ts.eat_any_word(&["cast", "casts"])
            && ts.eat_phrase(&["a", "spell"])
            && eat_without_asking_permission_tail(ts)
            && matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Comma))
        {
            return Ok(Some((
                vec![TriggerEvent::CastSpellWithoutPermission { caster: player }],
                None,
            )));
        }
        ts.restore(ccp);
    }

    // Cast triggers with optional spell-cast qualifiers (mana produced by ~, targets, other than first spell).
    {
        let ccp = ts.checkpoint();
        if !ts.peek_phrase(&["cast", "or", "copy"])
            && !ts.peek_phrase(&["casts", "or", "copies"])
            && !ts.peek_phrase(&["cast", "or", "cycle"])
            && !ts.peek_phrase(&["casts", "or", "cycles"])
            && (ts.eat_word("cast") || ts.eat_word("casts"))
        {
            return parse_player_cast_trigger(ts, player).map(Some);
        }
        ts.restore(ccp);
    }

    // `<player> doesn't/don't pay ~'s cumulative upkeep [cost]` (`Heart of Bogardan`, `Thought Lash`)
    {
        let ccp = ts.checkpoint();
        if ts.eat_any_phrase(&[&["doesn't", "pay"], &["don't", "pay"]])
            && ts.eat_tilde()
            && ts.eat_word("'s")
            && ts.eat_phrase(&["cumulative", "upkeep"])
        {
            let _ = ts.eat_word("cost");
            return Ok(Some((
                vec![TriggerEvent::StateTrigger {
                    condition: Box::new(ConditionExpr::Not(Box::new(ConditionExpr::EventCheck(
                        EventCheckKind::KeywordCostPaid(KeywordKind::CumulativeUpkeep),
                    )))),
                }],
                None,
            )));
        }
        ts.restore(ccp);
    }

    // `<player> roll(s) a <N> [or higher] [on a die]` (`Mr. House`, `Monoxa`, `Ground Pounder`, `Chittering Doom`, `Steel Squirrel`, `Willing Test Subject`)
    {
        let rcp = ts.checkpoint();
        if ts.eat_any_word(&["roll", "rolls"])
            && ts.eat_word("a")
            && let Some(v) = ts.next_number(false).and_then(|n| u8::try_from(n).ok())
        {
            let or_higher =
                ts.eat_any_phrase(&[&["or", "higher"], &["or", "more"], &["or", "greater"]]);
            let on_die = ts.eat_phrase(&["on", "a", "die"]);
            if or_higher || on_die {
                return Ok(Some((
                    vec![TriggerEvent::RolledDie {
                        player,
                        value: v,
                        at_least: or_higher,
                    }],
                    None,
                )));
            }
        }
        ts.restore(rcp);
    }

    // `<player> kick(s) a spell` (`Saproling Infestation`)
    {
        let kcp = ts.checkpoint();
        if ts.eat_any_word(&["kick", "kicks"]) && ts.eat_phrase(&["a", "spell"]) {
            return Ok(Some((
                vec![TriggerEvent::SpellCast {
                    caster: player,
                    spell: Some(ObjectFilter {
                        any_spell: true,
                        flags: FilterFlags::KICKED,
                        ..Default::default()
                    }),
                    from_outside_hand: false,
                }],
                None,
            )));
        }
        ts.restore(kcp);
    }

    // `<player> attack(s) [<defender>] with exactly <N> <flt>`
    {
        let acp = ts.checkpoint();
        if ts.eat_any_word(&["attack", "attacks"]) {
            let defender = if !ts
                .peek_word()
                .is_some_and(|w| w.eq_ignore_ascii_case("with"))
            {
                try_parse(ts, parse_player_ref).ok()
            } else {
                None
            };
            if ts.eat_phrase(&["with", "exactly"])
                && let Some(n) = ts.next_number(false)
                && n >= 1
                && let Ok(filter) = try_parse(ts, parse_object_filter)
            {
                let mut exact_flt = filter.clone();
                exact_flt.combat = Some(CombatState::Attacking);
                if exact_flt.controller.is_none() {
                    exact_flt.controller = match player {
                        PlayerRef::You => Some(ControllerRelation::You),
                        PlayerRef::YourTeam => Some(ControllerRelation::YourTeam),
                        PlayerRef::AnyOpponent | PlayerRef::EachOpponent => {
                            Some(ControllerRelation::Opponent)
                        }
                        _ => None,
                    };
                }
                let exact_cond = ConditionExpr::Compare {
                    lhs: Box::new(ValueExpr::Count(Box::new(exact_flt))),
                    op: CompareOp::Eq,
                    rhs: Box::new(ValueExpr::Const(n)),
                };
                return Ok(Some((
                    vec![TriggerEvent::PlayerAttacksWith {
                        player,
                        defender,
                        filter,
                        min_count: u8::try_from(n).unwrap_or(1),
                    }],
                    Some(exact_cond),
                )));
            }
        }
        ts.restore(acp);
    }

    // `<player> draw(s) a card except the first one (they|you) draw in each of (their|your) draw steps`
    {
        let dcp = ts.checkpoint();
        if ts.eat_any_word(&["draw", "draws"])
            && ts.eat_phrase(&["a", "card"])
            && (ts.eat_phrase(&["except", "the", "first", "one", "they", "draw"])
                || ts.eat_phrase(&["except", "the", "first", "one", "you", "draw"]))
            && (ts.eat_phrase(&["in", "each", "of", "their", "draw", "steps"])
                || ts.eat_phrase(&["in", "each", "of", "your", "draw", "steps"]))
        {
            let except_cond = ConditionExpr::Not(Box::new(ConditionExpr::And(
                Box::new(ConditionExpr::Flag(ConditionFlag::FirstTimeEachTurn)),
                Box::new(ConditionExpr::EventCheck(EventCheckKind::DuringStep(
                    TurnStepAst::DrawStep,
                ))),
            )));
            return Ok(Some((
                vec![TriggerEvent::PlayerAction {
                    player,
                    action: PlayerTriggerKind::CardDrawn,
                }],
                Some(except_cond),
            )));
        }
        ts.restore(dcp);
    }

    // `<player> draw(s) a card with the chosen name` (`Booby Trap`)
    {
        let dcp = ts.checkpoint();
        if ts.eat_any_word(&["draw", "draws"])
            && ts.eat_phrase(&["a", "card", "with", "the", "chosen", "name"])
        {
            return Ok(Some((
                vec![TriggerEvent::PlayerAction {
                    player,
                    action: PlayerTriggerKind::CardDrawn,
                }],
                Some(ConditionExpr::SubjectCheck {
                    subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::ThatCard)),
                    kind: SubjectConditionKind::HasChosenName,
                }),
            )));
        }
        ts.restore(dcp);
    }

    // `<player> activate(s) ...` (loyalty, keyword category, without {T}, possessive, or general ability)
    if let Some(res) = try_parse_player_activate_trigger(ts, player) {
        return Ok(Some(res));
    }

    let Some(mut evs) = try_parse_player_trigger_event(ts, player)? else {
        return Ok(None);
    };
    // Chain Oxford-comma / `or`-separated player trigger actions sharing the same player subject
    // (e.g. `Whenever you discard one or more cards at random, select one or more targets at
    // random, choose one or more modes at random, flip one or more coins, or roll one or more
    // dice, ...`). Require:
    // - bare `or` only for a 2-item list (`chained.is_empty()`)
    // - `, or` to terminate a 3+ item Oxford-comma list (`!chained.is_empty()`)
    // - a trigger-body separator (`,` or `if`) after the final item (never `.`)
    // so a normal `, <effect1> or <effect2>.` body is never misread as chained trigger events.
    {
        let chain_start = ts.checkpoint();
        let mut chained = Vec::new();
        let mut saw_or = false;
        loop {
            let item_cp = ts.checkpoint();
            let had_comma = ts.eat_comma();
            let had_or = ts.eat_word("or");
            let valid_sep = if chained.is_empty() {
                had_comma || had_or
            } else {
                had_comma
            };
            if !valid_sep {
                ts.restore(item_cp);
                break;
            }
            if let Ok(Some(more)) = try_parse_player_trigger_event(ts, player) {
                if had_or {
                    saw_or = true;
                }
                chained.extend(more);
                if had_or {
                    break;
                }
            } else {
                ts.restore(item_cp);
                break;
            }
        }
        let has_trigger_continuation = {
            let cont_cp = ts.checkpoint();
            let ok = ts.eat_comma() || ts.peek_word() == Some("if");
            ts.restore(cont_cp);
            ok
        };
        if saw_or && has_trigger_continuation {
            evs.extend(chained);
        } else {
            ts.restore(chain_start);
        }
    }
    Ok(Some((evs, None)))
}

fn eat_activation_ability_category(ts: &mut TokenStream<'_>) -> Option<ActivationAbilityCategory> {
    const CATEGORIES: &[(&[&str], ActivationAbilityCategory)] = &[
        (&["power-up"], ActivationAbilityCategory::PowerUp),
        (&["power", "up"], ActivationAbilityCategory::PowerUp),
        (&["outlast"], ActivationAbilityCategory::Outlast),
        (&["eternalize"], ActivationAbilityCategory::Eternalize),
        (&["embalm"], ActivationAbilityCategory::Embalm),
        (&["ninjutsu"], ActivationAbilityCategory::Ninjutsu),
        (&["equip"], ActivationAbilityCategory::Equip),
        (&["cycling"], ActivationAbilityCategory::Cycling),
        (&["boast"], ActivationAbilityCategory::Boast),
        (&["exhaust"], ActivationAbilityCategory::Exhaust),
        (&["unearth"], ActivationAbilityCategory::Unearth),
        (&["encore"], ActivationAbilityCategory::Encore),
        (&["plot"], ActivationAbilityCategory::Plot),
        (&["warp"], ActivationAbilityCategory::Warp),
        (&["bestow"], ActivationAbilityCategory::Bestow),
    ];
    eat_table(ts, CATEGORIES)
}

fn eat_without_tap_in_activation_cost(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_word("without")
        && matches!(
            ts.peek().map(|t| &t.kind),
            Some(TokenKind::Mana(ManaSymbol::Tap))
        )
    {
        ts.next_tok();
        if ts.eat_phrase(&["in", "its", "activation", "cost"]) {
            return true;
        }
    }
    ts.restore(cp);
    false
}

fn try_parse_player_activate_trigger(
    ts: &mut TokenStream<'_>,
    player: PlayerRef,
) -> Option<(Vec<TriggerEvent>, Option<ConditionExpr>)> {
    let acp = ts.checkpoint();
    if !ts.eat_any_word(&["activate", "activates"]) {
        return None;
    }

    // `activate(s) a loyalty ability [of <subject>]`
    if ts.eat_phrase(&["a", "loyalty", "ability"]) {
        if ts.eat_word("of") {
            if let Ok(subject) = try_parse(ts, parse_subject_ref) {
                return Some((
                    vec![TriggerEvent::ActivateLoyaltyAbilityOf { player, subject }],
                    None,
                ));
            }
            ts.restore(acp);
            return None;
        }
        return Some((
            vec![TriggerEvent::PlayerAction {
                player,
                action: PlayerTriggerKind::LoyaltyAbilityActivated,
            }],
            None,
        ));
    }

    // `activate(s) ~'s <category> ability` (e.g. `activate ~'s outlast ability`)
    {
        let scp = ts.checkpoint();
        if ts.eat_tilde()
            && ts.eat_word("'s")
            && let Some(category) = eat_activation_ability_category(ts)
            && ts.eat_word("ability")
        {
            return Some((
                vec![TriggerEvent::ActivateKeywordAbility {
                    player,
                    category,
                    source: Some(SubjectRef::SelfObject),
                }],
                None,
            ));
        }
        ts.restore(scp);
    }

    // `activate(s) (a|an) <cat1> [or <cat2> ...] ability`
    {
        let kcp = ts.checkpoint();
        if ts.eat_any_word(&["a", "an"])
            && let Some(cat1) = eat_activation_ability_category(ts)
        {
            let mut cats = vec![cat1];
            loop {
                let ocp = ts.checkpoint();
                if ts.eat_word("or")
                    && let Some(next_cat) = eat_activation_ability_category(ts)
                {
                    cats.push(next_cat);
                    continue;
                }
                ts.restore(ocp);
                break;
            }
            if ts.eat_word("ability") {
                let evs = cats
                    .into_iter()
                    .map(|category| TriggerEvent::ActivateKeywordAbility {
                        player,
                        category,
                        source: None,
                    })
                    .collect();
                return Some((evs, None));
            }
        }
        ts.restore(kcp);
    }

    // Possessive `(a|an) <type>'s ability [without {T} in its activation cost]`
    {
        let pcp = ts.checkpoint();
        if ts.eat_any_word(&["a", "an"])
            && let Some(w) = ts.peek_word()
            && let Some(stem) = w.strip_suffix("'s")
        {
            let stem_low = stem.to_ascii_lowercase();
            let flt_opt = if stem_low == "permanent" {
                Some(ObjectFilter {
                    any_permanent: true,
                    ..Default::default()
                })
            } else if let Some(ct) = lookup_card_type(&stem_low) {
                Some(ObjectFilter {
                    any_types: ct,
                    ..Default::default()
                })
            } else {
                ts.vocab.lookup_subtype(&stem_low).map(|sub| ObjectFilter {
                    subtypes: vec![sub.to_string()],
                    ..Default::default()
                })
            };
            if let Some(flt) = flt_opt {
                ts.next_word();
                if ts.eat_word("ability") {
                    if eat_without_tap_in_activation_cost(ts) {
                        return Some((
                            vec![TriggerEvent::ActivateAbilityWithoutTap {
                                player,
                                subject: SubjectRef::Group(Box::new(flt)),
                            }],
                            None,
                        ));
                    }
                    let source_cond = Some(ConditionExpr::SubjectMatches {
                        subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::ThatPermanent)),
                        filter: Box::new(flt),
                    });
                    return Some((
                        vec![TriggerEvent::AbilityActivated {
                            player,
                            non_mana_only: false,
                            has_x_mana_in_cost: false,
                        }],
                        source_cond,
                    ));
                }
            }
        }
        ts.restore(pcp);
    }

    // `an ability of <subject> without {T} in its activation cost`
    {
        let wcp = ts.checkpoint();
        if ts.eat_phrase(&["an", "ability", "of"])
            && let Ok(mut subject) = try_parse(ts, parse_subject_ref)
        {
            let absorbed_without_tap = match &mut subject {
                SubjectRef::Group(flt)
                | SubjectRef::All(flt)
                | SubjectRef::Each(flt)
                | SubjectRef::Counted { filter: flt, .. } => {
                    let before = flt.predicates.len();
                    flt.predicates
                        .retain(|p| !matches!(p, FilterPredicate::WithoutTapInActivationCost));
                    flt.predicates.len() < before
                }
                _ => false,
            };
            if absorbed_without_tap || eat_without_tap_in_activation_cost(ts) {
                return Some((
                    vec![TriggerEvent::ActivateAbilityWithoutTap { player, subject }],
                    None,
                ));
            }
            let wt_cp = ts.checkpoint();
            if ts.eat_word("with")
                && matches!(
                    ts.peek().map(|t| &t.kind),
                    Some(TokenKind::Mana(ManaSymbol::Tap))
                )
            {
                ts.next_tok();
                if ts.eat_phrase(&["in", "its", "activation", "cost"]) {
                    let non_mana_only = ts.eat_phrase(&["that", "isn't", "a", "mana", "ability"]);
                    return Some((
                        vec![TriggerEvent::ActivateAbilityWithTap {
                            player,
                            subject,
                            non_mana_only,
                        }],
                        None,
                    ));
                }
            }
            ts.restore(wt_cp);
        }
        ts.restore(wcp);
    }

    // `an ability [of <flt>] [that isn't a mana ability] [that targets ...]`
    if ts.eat_phrase(&["an", "ability"]) {
        let mut source_cond = None;
        if ts.eat_word("of") {
            if !ts.peek_word().is_some_and(|w| {
                w.eq_ignore_ascii_case("enchanted") || w.eq_ignore_ascii_case("equipped")
            }) && let Ok(flt) = try_parse(ts, parse_object_filter)
            {
                source_cond = Some(ConditionExpr::SubjectMatches {
                    subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::ThatPermanent)),
                    filter: Box::new(flt),
                });
            } else {
                ts.restore(acp);
                return None;
            }
        }
        let xcp = ts.checkpoint();
        let has_x_mana_in_cost = ts.eat_word("with")
            && ts.eat_mana_cost().is_some_and(|mc| {
                mc.symbols.len() == 1
                    && matches!(mc.symbols[0], crate::v2::ir::ManaSymbol::VariableX)
            })
            && ts.eat_phrase(&["in", "its", "activation", "cost"]);
        if !has_x_mana_in_cost {
            ts.restore(xcp);
        }
        let non_mana_only = ts.eat_phrase(&["that", "isn't", "a", "mana", "ability"]);
        let ctrl_rel = match player {
            PlayerRef::You => Some(ControllerRelation::You),
            PlayerRef::AnyOpponent | PlayerRef::EachOpponent => Some(ControllerRelation::Opponent),
            _ => None,
        };
        if ts.eat_phrase(&["that", "targets", "only"]) && ts.eat_tilde() {
            if has_x_mana_in_cost {
                ts.restore(acp);
                return None;
            }
            let mut source = ObjectFilter {
                is_ability: true,
                controller: ctrl_rel,
                ..Default::default()
            };
            if non_mana_only {
                source.predicates.push(FilterPredicate::NotManaAbility);
            }
            return Some((vec![TriggerEvent::TargetsOnlySelf { source }], source_cond));
        }
        if ts.eat_phrase(&["that", "targets"]) {
            let mut source = ObjectFilter {
                is_ability: true,
                controller: ctrl_rel,
                ..Default::default()
            };
            if non_mana_only {
                source.predicates.push(FilterPredicate::NotManaAbility);
            }
            if ts.eat_phrase(&["a", "creature", "or", "player"]) {
                if has_x_mana_in_cost {
                    ts.restore(acp);
                    return None;
                }
                return Some((
                    vec![TriggerEvent::BecomesTarget {
                        subject: SubjectRef::Compound(vec![
                            SubjectRef::Group(Box::new(ObjectFilter {
                                any_types: CardTypeMask::CREATURE,
                                ..Default::default()
                            })),
                            SubjectRef::Player(PlayerRef::AnyPlayer),
                        ]),
                        source,
                    }],
                    source_cond,
                ));
            }
            if let Ok(tgt_flt) = try_parse(ts, parse_object_filter) {
                let tgt_cond = ConditionExpr::TargetsFilter {
                    subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::ThatSource)),
                    filter: Box::new(tgt_flt),
                };
                source_cond = Some(match source_cond {
                    Some(prev) => merge_cond(Some(prev), tgt_cond),
                    None => tgt_cond,
                });
            } else {
                ts.restore(acp);
                return None;
            }
        }
        return Some((
            vec![TriggerEvent::AbilityActivated {
                player,
                non_mana_only,
                has_x_mana_in_cost,
            }],
            source_cond,
        ));
    }

    ts.restore(acp);
    None
}

fn try_eat_scry_to_bottom(ts: &mut TokenStream<'_>) -> Option<(bool, Option<Box<ObjectFilter>>)> {
    let cp = ts.checkpoint();
    if ts.eat_any_word(&["choose", "chooses"]) && ts.eat_phrase(&["to", "put"]) {
        let batch = ts.eat_phrase(&["one", "or", "more"]);
        if let Ok(flt) = try_parse(ts, parse_object_filter)
            && (flt.any_card || !flt.is_empty())
            && let Ok((dest, _)) = try_parse(ts, parse_zone_dest)
            && dest.zone == ZoneKind::Library
            && dest.library_position == Some(LibraryPosition::Bottom)
            && ts.eat_phrase(&["while", "scrying"])
        {
            let plain_card = flt
                == ObjectFilter {
                    any_card: true,
                    ..Default::default()
                };
            let filter = (!plain_card).then(|| Box::new(flt));
            return Some((batch, filter));
        }
    }
    ts.restore(cp);
    None
}

fn eat_bend_element_verbs(ts: &mut TokenStream<'_>) -> Vec<PlayerTriggerKind> {
    let bend_kind = |w: &str| match w.to_ascii_lowercase().as_str() {
        "waterbend" | "waterbends" => Some(PlayerTriggerKind::Waterbend),
        "earthbend" | "earthbends" => Some(PlayerTriggerKind::Earthbend),
        "firebend" | "firebends" => Some(PlayerTriggerKind::Firebend),
        "airbend" | "airbends" => Some(PlayerTriggerKind::Airbend),
        _ => None,
    };
    let Some(first) = ts.peek_word().and_then(bend_kind) else {
        return Vec::new();
    };
    ts.next_word();
    let mut kinds = vec![first];
    loop {
        let step_cp = ts.checkpoint();
        let had_comma = ts.eat_comma();
        let had_or = ts.eat_word("or");
        if (had_comma || had_or)
            && let Some(next_kind) = ts.peek_word().and_then(bend_kind)
        {
            ts.next_word();
            kinds.push(next_kind);
            if had_or {
                break;
            }
            continue;
        }
        ts.restore(step_cp);
        break;
    }
    kinds
}

#[allow(clippy::too_many_lines)]
fn try_parse_player_trigger_event(
    ts: &mut TokenStream<'_>,
    player: PlayerRef,
) -> PResult<Option<Vec<TriggerEvent>>> {
    if ts.eat_phrase(&["cast", "or", "copy"]) || ts.eat_phrase(&["casts", "or", "copies"]) {
        let spell = opt(ts, parse_object_filter);
        return Ok(Some(vec![
            TriggerEvent::SpellCast {
                caster: player,
                spell: spell.clone(),
                from_outside_hand: false,
            },
            TriggerEvent::SpellCopied {
                caster: player,
                spell,
            },
        ]));
    }
    if ts.eat_word("copy") || ts.eat_word("copies") {
        let spell = opt(ts, parse_object_filter);
        return Ok(Some(vec![TriggerEvent::SpellCopied {
            caster: player,
            spell,
        }]));
    }
    if (ts.eat_phrase(&["cast", "or", "cycle"]) || ts.eat_phrase(&["casts", "or", "cycles"]))
        && ts.eat_tilde()
    {
        return Ok(Some(vec![
            TriggerEvent::SpellCast {
                caster: player,
                spell: None,
                from_outside_hand: false,
            },
            TriggerEvent::Cycled {
                player,
                self_card: true,
            },
        ]));
    }
    if ts.eat_word("sacrifice") || ts.eat_word("sacrifices") {
        let one_or_more = ts.eat_phrase(&["one", "or", "more"]);
        let first = parse_subject_ref(ts)?;
        let ocp = ts.checkpoint();
        if (ts.eat_phrase(&["or", "discards"]) || ts.eat_phrase(&["or", "discard"]))
            && let Ok(flt) = try_parse(ts, parse_object_filter)
        {
            return Ok(Some(vec![
                TriggerEvent::PermanentSacrificed {
                    player,
                    subject: first,
                    one_or_more,
                },
                TriggerEvent::PlayerObjectEvent {
                    player,
                    kind: PlayerObjectTriggerKind::CardDiscarded,
                    filter: Some(flt),
                },
            ]));
        }
        ts.restore(ocp);
        let subject = if (ts.eat_word("or") || ts.eat_word("and/or"))
            && let Ok(other) = try_parse(ts, parse_subject_ref)
        {
            SubjectRef::Compound(vec![first, other])
        } else {
            ts.restore(ocp);
            first
        };
        return Ok(Some(vec![TriggerEvent::PermanentSacrificed {
            player,
            subject,
            one_or_more,
        }]));
    }
    if (ts.eat_phrase(&["cycle", "or", "discard"]) || ts.eat_phrase(&["cycles", "or", "discards"]))
        && (ts.eat_phrase(&["a", "card"])
            || ts.eat_phrase(&["another", "card"])
            || ts.eat_phrase(&["one", "or", "more", "cards"]))
    {
        return Ok(Some(vec![
            TriggerEvent::Cycled {
                player,
                self_card: false,
            },
            TriggerEvent::PlayerAction {
                player,
                action: PlayerTriggerKind::CardDiscarded,
            },
        ]));
    }
    if ts.eat_word("attack") || ts.eat_word("attacks") {
        let acp = ts.checkpoint();
        // `<player> attacks [<defender> [or [a] planeswalker [they/you control]]] with [at least] <N> [or more] <flt>`
        {
            let wcp = ts.checkpoint();
            let (defender, attacked_pw_only) = if !ts
                .peek_word()
                .is_some_and(|w| w.eq_ignore_ascii_case("with"))
            {
                if ts.eat_any_phrase(&[
                    &["one", "or", "more", "of", "your", "opponents"],
                    &["another", "one", "of", "your", "opponents"],
                    &["one", "of", "your", "opponents"],
                ]) {
                    (Some(PlayerRef::AnyOpponent), false)
                } else if ts.eat_any_phrase(&[
                    &["a", "planeswalker", "you", "control"],
                    &["one", "or", "more", "planeswalkers", "you", "control"],
                ]) {
                    (Some(PlayerRef::You), true)
                } else {
                    (try_parse(ts, parse_player_ref).ok(), false)
                }
            } else {
                (None, false)
            };
            let or_planeswalker = attacked_pw_only
                || (defender.is_some()
                    && ts.eat_any_phrase(&[
                        &["or", "a", "planeswalker", "they", "control"],
                        &["or", "a", "planeswalker", "you", "control"],
                        &[
                            "and/or",
                            "one",
                            "or",
                            "more",
                            "planeswalkers",
                            "you",
                            "control",
                        ],
                        &["or", "one", "or", "more", "planeswalkers", "you", "control"],
                        &["or", "a", "planeswalker"],
                        &["or", "planeswalker"],
                    ]));
            if ts.eat_word("with") {
                if !or_planeswalker {
                    let mw_cp = ts.checkpoint();
                    if ts.eat_tilde()
                        && (ts.eat_word("and/or") || ts.eat_word("and"))
                        && let Ok(filter) = try_parse(ts, parse_object_filter)
                    {
                        return Ok(Some(vec![TriggerEvent::PlayerAttacksWith {
                            player,
                            defender,
                            filter,
                            min_count: 2,
                        }]));
                    }
                    ts.restore(mw_cp);
                }
                let _ = ts.eat_phrase(&["at", "least"]);
                let min_count = ts
                    .next_number(false)
                    .and_then(|n| u8::try_from(n).ok())
                    .unwrap_or(1);
                let _ = ts.eat_phrase(&["or", "more"]);
                if let Ok(mut filter) = try_parse(ts, parse_object_filter) {
                    if or_planeswalker && min_count == 1 {
                        if filter.controller.is_none() {
                            filter.controller = match player {
                                PlayerRef::You => Some(ControllerRelation::You),
                                PlayerRef::AnyOpponent | PlayerRef::EachOpponent => {
                                    Some(ControllerRelation::Opponent)
                                }
                                _ => None,
                            };
                        }
                        return Ok(Some(vec![TriggerEvent::Attacks {
                            subject: Some(SubjectRef::Group(Box::new(filter))),
                            player: defender,
                            or_planeswalker: true,
                        }]));
                    }
                    if !or_planeswalker {
                        return Ok(Some(vec![TriggerEvent::PlayerAttacksWith {
                            player,
                            defender,
                            filter,
                            min_count,
                        }]));
                    }
                }
            }
            ts.restore(wcp);
        }
        if ts.eat_any_phrase(&[
            &["one", "or", "more", "of", "your", "opponents"],
            &["another", "one", "of", "your", "opponents"],
            &["one", "of", "your", "opponents"],
        ]) && !ts.peek_word().is_some_and(|w| {
            w.eq_ignore_ascii_case("with")
                || w.eq_ignore_ascii_case("who")
                || w.eq_ignore_ascii_case("and/or")
                || w.eq_ignore_ascii_case("or")
        }) {
            return Ok(Some(vec![TriggerEvent::Attacks {
                subject: Some(SubjectRef::Player(PlayerRef::AnyOpponent)),
                player: Some(player),
                or_planeswalker: false,
            }]));
        }
        ts.restore(acp);
        if ts.eat_phrase(&["the", "player", "who", "has", "the", "initiative"]) {
            return Ok(Some(vec![TriggerEvent::Attacks {
                subject: Some(SubjectRef::Player(PlayerRef::AnyPlayer)),
                player: Some(player),
                or_planeswalker: false,
            }]));
        }
        ts.restore(acp);
        if ts.eat_any_phrase(&[
            &["one", "or", "more", "planeswalkers", "you", "control"],
            &["a", "planeswalker", "you", "control"],
        ]) {
            return Ok(Some(vec![TriggerEvent::Attacks {
                subject: Some(SubjectRef::Player(PlayerRef::You)),
                player: Some(player),
                or_planeswalker: true,
            }]));
        }
        ts.restore(acp);
        if let Ok(def_p) = try_parse(ts, parse_player_ref) {
            let or_pw = ts.eat_any_phrase(&[
                &[
                    "and/or",
                    "one",
                    "or",
                    "more",
                    "planeswalkers",
                    "you",
                    "control",
                ],
                &["or", "one", "or", "more", "planeswalkers", "you", "control"],
                &["or", "a", "planeswalker", "you", "control"],
                &["and/or", "a", "planeswalker", "you", "control"],
                &["or", "a", "planeswalker", "they", "control"],
                &["and/or", "a", "planeswalker", "they", "control"],
            ]);
            if or_pw
                || !ts.peek_word().is_some_and(|w| {
                    w.eq_ignore_ascii_case("with")
                        || w.eq_ignore_ascii_case("who")
                        || w.eq_ignore_ascii_case("and/or")
                })
            {
                return Ok(Some(vec![TriggerEvent::Attacks {
                    subject: Some(SubjectRef::Player(def_p)),
                    player: Some(player),
                    or_planeswalker: or_pw,
                }]));
            }
        }
        ts.restore(acp);
        if !matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Comma))
            && !ts
                .peek_word()
                .is_some_and(|w| w.eq_ignore_ascii_case("with"))
            && let Ok(first_tgt) = try_parse(ts, parse_subject_ref)
            && !ts.peek_word().is_some_and(|w| {
                w.eq_ignore_ascii_case("with")
                    || w.eq_ignore_ascii_case("who")
                    || w.eq_ignore_ascii_case("and/or")
                    || w.eq_ignore_ascii_case("or")
            })
        {
            return Ok(Some(vec![TriggerEvent::Attacks {
                subject: Some(first_tgt),
                player: Some(player),
                or_planeswalker: false,
            }]));
        }
        ts.restore(acp);
        return Ok(Some(vec![TriggerEvent::Attacks {
            subject: None,
            player: Some(player),
            or_planeswalker: false,
        }]));
    }
    // `pay life` / `pay this cost <N> or more times` / `pay ~'s (echo [cost] | cumulative upkeep [cost])`
    {
        let pcp = ts.checkpoint();
        if ts.eat_word("pay") || ts.eat_word("pays") {
            if ts.eat_word("life") {
                return Ok(Some(vec![TriggerEvent::LifeChanged {
                    player,
                    gained: false,
                    exact_amount: None,
                    one_or_more: false,
                }]));
            }
            if ts.eat_phrase(&["this", "cost"])
                && let Some(n) = ts.next_number(false)
                && n >= 1
                && ts.eat_phrase(&["or", "more"])
                && ts.eat_any_word(&["times", "time"])
            {
                return Ok(Some(vec![TriggerEvent::PayOptionalCostTimes {
                    player,
                    min_times: u8::try_from(n).unwrap_or(u8::MAX),
                }]));
            }
            if ts.eat_tilde() && ts.eat_word("'s") {
                let kw = if ts.eat_word("echo") {
                    let _ = ts.eat_word("cost");
                    Some(KeywordKind::Echo)
                } else if ts.eat_phrase(&["cumulative", "upkeep"]) {
                    let _ = ts.eat_word("cost");
                    Some(KeywordKind::CumulativeUpkeep)
                } else {
                    None
                };
                if let Some(keyword) = kw {
                    return Ok(Some(vec![TriggerEvent::KeywordCostPaid { keyword }]));
                }
            }
        }
        ts.restore(pcp);
    }
    // Die roll triggers
    {
        let rcp = ts.checkpoint();
        if ts.eat_any_word(&["roll", "rolls"])
            && ts.eat_phrase(&["a", "die's", "highest", "natural", "result"])
        {
            return Ok(Some(vec![TriggerEvent::PlayerAction {
                player,
                action: PlayerTriggerKind::RollHighestDieResult,
            }]));
        }
        ts.restore(rcp);
        if ts.eat_any_word(&["roll", "rolls"])
            && ts.eat_any_word(&["your", "their"])
            && let Some(nth) = eat_ordinal(ts)
            && ts.eat_word("die")
            && ts.eat_any_phrase(&[&["each", "turn"], &["in", "a", "turn"], &["this", "turn"]])
        {
            return Ok(Some(vec![TriggerEvent::PlayerAction {
                player,
                action: PlayerTriggerKind::RollNthDie(nth),
            }]));
        }
        ts.restore(rcp);
        if (ts.eat_word("roll") || ts.eat_word("rolls"))
            && ts.eat_phrase(&["one", "or", "more", "dice"])
        {
            return Ok(Some(vec![TriggerEvent::PlayerAction {
                player,
                action: PlayerTriggerKind::RollOneOrMoreDice,
            }]));
        }
        ts.restore(rcp);
        if (ts.eat_word("roll") || ts.eat_word("rolls")) && ts.eat_phrase(&["a", "die"]) {
            return Ok(Some(vec![TriggerEvent::RolledDie {
                player,
                value: 0,
                at_least: false,
            }]));
        }
        ts.restore(rcp);
        if (ts.eat_word("roll") || ts.eat_word("rolls"))
            && ts.eat_word("a")
            && let Some(v) = ts.next_number(false).and_then(|n| u8::try_from(n).ok())
        {
            let mut evs = vec![TriggerEvent::RolledDie {
                player,
                value: v,
                at_least: false,
            }];
            while ts.eat_word("or") {
                if let Some(v2) = ts.next_number(false).and_then(|n| u8::try_from(n).ok()) {
                    evs.push(TriggerEvent::RolledDie {
                        player,
                        value: v2,
                        at_least: false,
                    });
                } else {
                    break;
                }
            }
            return Ok(Some(evs));
        }
        ts.restore(rcp);
    }
    const PLAYER_ACTION_1: &[(&[&str], PlayerTriggerKind)] = &[
        (
            &["become", "the", "monarch"],
            PlayerTriggerKind::BecomesMonarch,
        ),
        (
            &["becomes", "the", "monarch"],
            PlayerTriggerKind::BecomesMonarch,
        ),
        (&["win", "a", "clash"], PlayerTriggerKind::WinClash),
        (&["wins", "a", "clash"], PlayerTriggerKind::WinClash),
        (&["clash", "and", "win"], PlayerTriggerKind::WinClash),
        (&["clashes", "and", "wins"], PlayerTriggerKind::WinClash),
        (&["clash"], PlayerTriggerKind::Clashes),
        (&["clashes"], PlayerTriggerKind::Clashes),
        (&["proliferate"], PlayerTriggerKind::Proliferates),
        (&["proliferates"], PlayerTriggerKind::Proliferates),
        (&["foretell", "a", "card"], PlayerTriggerKind::ForetellsCard),
        (
            &["foretells", "a", "card"],
            PlayerTriggerKind::ForetellsCard,
        ),
        (&["discover"], PlayerTriggerKind::Discovers),
        (&["discovers"], PlayerTriggerKind::Discovers),
        (
            &["activate", "a", "boast", "ability"],
            PlayerTriggerKind::ActivatesBoast,
        ),
        (
            &["activates", "a", "boast", "ability"],
            PlayerTriggerKind::ActivatesBoast,
        ),
        (
            &["discard", "one", "or", "more", "cards", "at", "random"],
            PlayerTriggerKind::DiscardAtRandom,
        ),
        (
            &["discards", "one", "or", "more", "cards", "at", "random"],
            PlayerTriggerKind::DiscardAtRandom,
        ),
        (
            &["select", "one", "or", "more", "targets", "at", "random"],
            PlayerTriggerKind::SelectTargetsAtRandom,
        ),
        (
            &["selects", "one", "or", "more", "targets", "at", "random"],
            PlayerTriggerKind::SelectTargetsAtRandom,
        ),
        (
            &["choose", "one", "or", "more", "modes", "at", "random"],
            PlayerTriggerKind::ChooseModesAtRandom,
        ),
        (
            &["chooses", "one", "or", "more", "modes", "at", "random"],
            PlayerTriggerKind::ChooseModesAtRandom,
        ),
        (
            &["flip", "one", "or", "more", "coins"],
            PlayerTriggerKind::FlipOneOrMoreCoins,
        ),
        (
            &["flips", "one", "or", "more", "coins"],
            PlayerTriggerKind::FlipOneOrMoreCoins,
        ),
        (
            &["win", "a", "coin", "flip"],
            PlayerTriggerKind::WinCoinFlip,
        ),
        (
            &["wins", "a", "coin", "flip"],
            PlayerTriggerKind::WinCoinFlip,
        ),
        (&["win", "the", "flip"], PlayerTriggerKind::WinCoinFlip),
        (&["wins", "the", "flip"], PlayerTriggerKind::WinCoinFlip),
        (
            &["lose", "a", "coin", "flip"],
            PlayerTriggerKind::LoseCoinFlip,
        ),
        (
            &["loses", "a", "coin", "flip"],
            PlayerTriggerKind::LoseCoinFlip,
        ),
        (&["lose", "the", "flip"], PlayerTriggerKind::LoseCoinFlip),
        (&["loses", "the", "flip"], PlayerTriggerKind::LoseCoinFlip),
        (&["is", "attacked"], PlayerTriggerKind::IsAttacked),
        (&["are", "attacked"], PlayerTriggerKind::IsAttacked),
        (&["counter", "a", "spell"], PlayerTriggerKind::CountersSpell),
        (
            &["counters", "a", "spell"],
            PlayerTriggerKind::CountersSpell,
        ),
        (
            &["saddle", "a", "mount", "or", "crew", "a", "vehicle"],
            PlayerTriggerKind::SaddlesOrCrews,
        ),
        (
            &["saddles", "a", "mount", "or", "crews", "a", "vehicle"],
            PlayerTriggerKind::SaddlesOrCrews,
        ),
    ];
    if let Some(action) = eat_table(ts, PLAYER_ACTION_1) {
        return Ok(Some(vec![TriggerEvent::PlayerAction { player, action }]));
    }
    // `becomes/become the target of <flt>` (`Imprison This Insolent Wretch`)
    {
        let tcp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["becomes", "the", "target", "of"],
            &["become", "the", "target", "of"],
        ]) && let Ok(source) = try_parse(ts, parse_object_filter)
        {
            return Ok(Some(vec![TriggerEvent::BecomesTarget {
                subject: SubjectRef::Player(player),
                source,
            }]));
        }
        ts.restore(tcp);
    }
    {
        let dcp = ts.checkpoint();
        if ts.eat_any_phrase(&[&["is", "dealt"], &["are", "dealt"]]) {
            let combat_only = ts.eat_word("combat");
            let noncombat_only = !combat_only && ts.eat_word("noncombat");
            if ts.eat_word("damage") {
                let by_cp = ts.checkpoint();
                if ts.eat_word("by") {
                    let is_one_or_more_1 = ts.eat_phrase(&["one", "or", "more"]);
                    if let Ok(src1) = try_parse(ts, parse_subject_ref) {
                        let mut source = apply_trigger_subject_grouping(src1, is_one_or_more_1);
                        let ocp = ts.checkpoint();
                        if ts.eat_phrase(&["or", "by"]) {
                            let is_one_or_more_2 = ts.eat_phrase(&["one", "or", "more"]);
                            if let Ok(src2) = try_parse(ts, parse_subject_ref) {
                                source = SubjectRef::Compound(vec![
                                    source,
                                    apply_trigger_subject_grouping(src2, is_one_or_more_2),
                                ]);
                            } else {
                                ts.restore(ocp);
                            }
                        } else {
                            ts.restore(ocp);
                        }
                        return Ok(Some(vec![TriggerEvent::DealsDamage {
                            combat_only,
                            noncombat_only,
                            source: Some(source),
                            target: Some(SubjectRef::Player(player)),
                        }]));
                    }
                    ts.restore(by_cp);
                }
                if noncombat_only {
                    return Ok(Some(vec![TriggerEvent::DealsDamage {
                        combat_only: false,
                        noncombat_only: true,
                        source: None,
                        target: Some(SubjectRef::Player(player)),
                    }]));
                }
                return Ok(Some(vec![TriggerEvent::DealtDamage {
                    subject: SubjectRef::Player(player),
                    combat_only,
                }]));
            }
        }
        ts.restore(dcp);
    }
    {
        let lcp = ts.checkpoint();
        if ts.eat_any_word(&["remove", "removes"])
            && ts.eat_phrase(&["the", "last"])
            && let Ok(kind) = try_parse(ts, parse_counter_kind)
            && ts.eat_any_word(&["counter", "counters"])
            && ts.eat_word("from")
            && let Ok(subject) = try_parse(ts, parse_subject_ref)
        {
            return Ok(Some(vec![TriggerEvent::LastCounterRemoved {
                subject,
                kind,
            }]));
        }
        ts.restore(lcp);
        if ts.eat_any_word(&["remove", "removes"])
            && ts.eat_any_phrase(&[&["a"], &["an"], &["one", "or", "more"]])
        {
            let kind = opt(ts, parse_counter_kind).unwrap_or(CounterKind::Any);
            if ts.eat_any_word(&["counter", "counters"])
                && ts.eat_word("from")
                && let Ok(subject) = try_parse(ts, parse_subject_ref)
            {
                let while_exiled = ts.eat_phrase(&["while", "it's", "exiled"]);
                return Ok(Some(vec![TriggerEvent::CounterEvent {
                    subject,
                    kind,
                    event: CounterTriggerKind::Removed {
                        while_exiled,
                        last_counter: false,
                    },
                }]));
            }
        }
        ts.restore(lcp);
    }
    {
        let fcp = ts.checkpoint();
        if ts.eat_any_word(&["turn", "turns"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["face", "up"])
        {
            return Ok(Some(vec![TriggerEvent::SubjectState {
                subject: SubjectRef::Group(Box::new(flt)),
                event: SubjectTriggerKind::TurnedFaceUp,
            }]));
        }
        ts.restore(fcp);
    }
    {
        let ucp = ts.checkpoint();
        if ts.eat_any_word(&["untap", "untaps"]) {
            let is_one_or_more = ts.eat_phrase(&["one", "or", "more"]);
            if let Ok(flt) = try_parse(ts, parse_object_filter) {
                return Ok(Some(vec![TriggerEvent::SubjectState {
                    subject: apply_trigger_subject_grouping(
                        SubjectRef::Group(Box::new(flt)),
                        is_one_or_more,
                    ),
                    event: SubjectTriggerKind::BecomesUntapped,
                }]));
            }
        }
        ts.restore(ucp);
    }
    const PLAYER_ACTION_2: &[(&[&str], PlayerTriggerKind)] = &[
        (&["scry", "or", "surveil"], PlayerTriggerKind::ScryOrSurveil),
        (
            &["scries", "or", "surveils"],
            PlayerTriggerKind::ScryOrSurveil,
        ),
        (&["scry"], PlayerTriggerKind::Scry),
        (&["scries"], PlayerTriggerKind::Scry),
        (&["surveil"], PlayerTriggerKind::Surveil),
        (&["surveils"], PlayerTriggerKind::Surveil),
        (
            &["create", "or", "sacrifice", "a", "token"],
            PlayerTriggerKind::CreateOrSacrificeToken,
        ),
        (
            &["creates", "or", "sacrifices", "a", "token"],
            PlayerTriggerKind::CreateOrSacrificeToken,
        ),
    ];
    if let Some(action) = eat_table(ts, PLAYER_ACTION_2) {
        return Ok(Some(vec![TriggerEvent::PlayerAction { player, action }]));
    }
    {
        let ccp = ts.checkpoint();
        if ts.eat_word("create") || ts.eat_word("creates") {
            let _ = ts.eat_phrase(&["one", "or", "more"]) || ts.eat_word("a") || ts.eat_word("an");
            if let Ok(flt) = try_parse(ts, parse_object_filter)
                && flt.token == Some(true)
            {
                return Ok(Some(vec![TriggerEvent::PlayerObjectEvent {
                    player,
                    kind: PlayerObjectTriggerKind::CreatesTokens,
                    filter: Some(flt),
                }]));
            }
        }
        ts.restore(ccp);
    }
    {
        let ecp = ts.checkpoint();
        if (ts.eat_word("activate") || ts.eat_word("activates"))
            && ts.eat_phrase(&["an", "exhaust", "ability"])
        {
            return Ok(Some(vec![TriggerEvent::PlayerAction {
                player,
                action: PlayerTriggerKind::ActivateExhaust,
            }]));
        }
        ts.restore(ecp);
    }
    {
        let gcp = ts.checkpoint();
        if (ts.eat_word("get") || ts.eat_word("gets"))
            && ts.eat_phrase(&["one", "or", "more"])
            && matches!(
                ts.peek().map(|t| &t.kind),
                Some(TokenKind::Mana(ManaSymbol::Energy))
            )
        {
            ts.next_tok();
            return Ok(Some(vec![TriggerEvent::CounterPlaced {
                subject: SubjectRef::Player(player),
                kind: Some(CounterKind::Energy),
                by_controller_only: false,
            }]));
        }
        ts.restore(gcp);
    }
    if ts.eat_phrase(&["gain", "or", "lose", "life"])
        || ts.eat_phrase(&["gains", "or", "loses", "life"])
    {
        return Ok(Some(vec![
            TriggerEvent::LifeChanged {
                player,
                gained: true,
                exact_amount: None,
                one_or_more: false,
            },
            TriggerEvent::LifeChanged {
                player,
                gained: false,
                exact_amount: None,
                one_or_more: false,
            },
        ]));
    }
    if ts.eat_phrase(&["lose", "the", "game"]) || ts.eat_phrase(&["loses", "the", "game"]) {
        return Ok(Some(vec![TriggerEvent::PlayerAction {
            player,
            action: PlayerTriggerKind::LosesGame,
        }]));
    }
    {
        let tap_cp = ts.checkpoint();
        if (ts.eat_word("tap") || ts.eat_word("taps"))
            && ts.eat_tilde()
            && ts.eat_phrase(&["for", "mana"])
        {
            return Ok(Some(vec![TriggerEvent::PlayerObjectEvent {
                player,
                kind: PlayerObjectTriggerKind::TappedForMana,
                filter: None,
            }]));
        }
        ts.restore(tap_cp);
    }
    {
        let tap_cp = ts.checkpoint();
        if (ts.eat_word("tap") || ts.eat_word("taps"))
            && {
                let _ = ts.eat_phrase(&["one", "or", "more"]);
                true
            }
            && let Ok(mut filter) = try_parse(ts, parse_object_filter)
        {
            if ts.eat_phrase(&["for", "mana"]) {
                if ts.eat_phrase(&["of", "the", "chosen", "color"]) {
                    filter.predicates.push(FilterPredicate::OfChosenColor);
                }
                return Ok(Some(vec![TriggerEvent::PlayerObjectEvent {
                    player,
                    kind: PlayerObjectTriggerKind::TappedForMana,
                    filter: Some(filter),
                }]));
            }
            if ts.eat_word("for") && ts.eat_mana_cost().is_some() {
                return Ok(Some(vec![TriggerEvent::PlayerObjectEvent {
                    player,
                    kind: PlayerObjectTriggerKind::TappedForMana,
                    filter: Some(filter),
                }]));
            }
            if matches!(
                filter.controller,
                Some(ControllerRelation::Opponent | ControllerRelation::Opponents)
            ) {
                return Ok(Some(vec![TriggerEvent::PlayerObjectEvent {
                    player,
                    kind: PlayerObjectTriggerKind::TapOpponentCreature,
                    filter: Some(filter),
                }]));
            }
            if matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Comma)) {
                return Ok(Some(vec![TriggerEvent::PlayerTapsPermanent {
                    player,
                    filter: Box::new(filter),
                }]));
            }
        }
        ts.restore(tap_cp);
    }
    // `<player> speak(s) [in your normal voice | in non-rhyming sentences]` / `<player> say(s) the chosen word`
    {
        let sp_cp = ts.checkpoint();
        if ts.eat_any_word(&["speak", "speaks"]) {
            let filter = if ts.eat_phrase(&["in", "your", "normal", "voice"])
                || ts.eat_phrase(&["in", "their", "normal", "voice"])
            {
                crate::v2::ir::SpeechFilter::InNormalVoice
            } else if ts.eat_phrase(&["in", "non-rhyming", "sentences"]) {
                crate::v2::ir::SpeechFilter::InNonRhymingSentences
            } else {
                crate::v2::ir::SpeechFilter::Any
            };
            if matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Comma)) {
                return Ok(Some(vec![TriggerEvent::PlayerSpeaks { player, filter }]));
            }
        }
        ts.restore(sp_cp);
        if ts.eat_any_word(&["say", "says"])
            && ts.eat_phrase(&["the", "chosen", "word"])
            && matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Comma))
        {
            return Ok(Some(vec![TriggerEvent::PlayerSpeaks {
                player,
                filter: crate::v2::ir::SpeechFilter::ChosenWord,
            }]));
        }
        ts.restore(sp_cp);
        if ts.eat_any_word(&["say", "says"])
            && let Some(q) = ts.next_quoted()
            && q.eq_ignore_ascii_case("sorry")
            && ts.eat_phrase(&["at", "any", "other", "time"])
            && matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Comma))
        {
            return Ok(Some(vec![TriggerEvent::PlayerSpeaks {
                player,
                filter: crate::v2::ir::SpeechFilter::WordSorryAtOtherTime,
            }]));
        }
        ts.restore(sp_cp);
        if ts.eat_any_word(&["ask", "asks"])
            && ts.eat_phrase(&["you", "permission"])
            && eat_to_cast_spell_and_refuse_tail(ts)
            && matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Comma))
        {
            return Ok(Some(vec![TriggerEvent::PermissionRefusedForSpell {
                caster: player,
            }]));
        }
        ts.restore(sp_cp);
        if ts.eat_any_word(&["read", "reads"])
            && ts.eat_tilde()
            && matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Comma))
        {
            return Ok(Some(vec![TriggerEvent::ReadsSource { player }]));
        }
        ts.restore(sp_cp);
    }
    if ts.eat_word("cycle") || ts.eat_word("cycles") {
        if ts.eat_tilde() {
            if (ts.eat_phrase(&["or", "cycle"]) || ts.eat_phrase(&["or", "cycles"]))
                && ts.eat_phrase(&["another", "card"])
            {
                return Ok(Some(vec![
                    TriggerEvent::Cycled {
                        player,
                        self_card: true,
                    },
                    TriggerEvent::Cycled {
                        player,
                        self_card: false,
                    },
                ]));
            }
            return Ok(Some(vec![TriggerEvent::Cycled {
                player,
                self_card: true,
            }]));
        }
        if ts.eat_phrase(&["a", "card"]) || ts.eat_phrase(&["another", "card"]) {
            return Ok(Some(vec![TriggerEvent::Cycled {
                player,
                self_card: false,
            }]));
        }
    }
    if ts.eat_any_word(&["draw", "draws"]) {
        {
            let dcp = ts.checkpoint();
            if ts.eat_any_word(&["your", "their"])
                && let Some(nth) = eat_ordinal(ts)
            {
                let nth2 = {
                    let ocp = ts.checkpoint();
                    if ts.eat_word("or")
                        && let Some(n2) = eat_ordinal(ts)
                    {
                        Some(n2)
                    } else {
                        ts.restore(ocp);
                        None
                    }
                };
                if ts.eat_word("card")
                    && (ts.eat_any_phrase(&[
                        &["each", "turn"],
                        &["in", "a", "turn"],
                        &["during", "each", "of", "your", "draw", "steps"],
                        &["during", "each", "of", "their", "draw", "steps"],
                    ]) || ts.peek_phrase(&["during", "their", "turn"])
                        || ts.peek_phrase(&["during", "your", "turn"])
                        || ts.peek_phrase(&["during", "each", "of", "their", "turns"])
                        || ts.peek_phrase(&["during", "each", "of", "your", "turns"]))
                {
                    let mut evs = vec![TriggerEvent::NthCardDrawn { player, nth }];
                    if let Some(n2) = nth2 {
                        evs.push(TriggerEvent::NthCardDrawn { player, nth: n2 });
                    }
                    return Ok(Some(evs));
                }
            }
            ts.restore(dcp);
        }
        if ts.eat_any_phrase(&[&["one", "or", "more", "cards"], &["a", "card"], &["cards"]]) {
            return Ok(Some(vec![TriggerEvent::PlayerAction {
                player,
                action: PlayerTriggerKind::CardDrawn,
            }]));
        }
        if let Ok(flt) = try_parse(ts, parse_object_filter) {
            return Ok(Some(vec![TriggerEvent::PlayerObjectEvent {
                player,
                kind: PlayerObjectTriggerKind::CardDrawn,
                filter: Some(flt),
            }]));
        }
    }
    if ts.eat_any_word(&["discard", "discards"]) {
        let first_ev = if ts.eat_phrase(&["one", "or", "more", "cards"]) {
            Some(TriggerEvent::PlayerAction {
                player,
                action: PlayerTriggerKind::OneOrMoreCardsDiscarded,
            })
        } else if ts.eat_tilde() || ts.eat_any_phrase(&[&["a", "card"], &["cards"]]) {
            Some(TriggerEvent::PlayerAction {
                player,
                action: PlayerTriggerKind::CardDiscarded,
            })
        } else {
            let _ = ts.eat_phrase(&["one", "or", "more"]);
            try_parse(ts, parse_object_filter)
                .ok()
                .map(|filter| TriggerEvent::PlayerObjectEvent {
                    player,
                    kind: PlayerObjectTriggerKind::CardDiscarded,
                    filter: Some(filter),
                })
        };
        if let Some(ev1) = first_ev {
            let mcp = ts.checkpoint();
            if ts.eat_any_phrase(&[&["or", "mills"], &["or", "mill"]]) {
                let _ = ts.eat_phrase(&["one", "or", "more"]);
                let filter = opt(ts, parse_object_filter);
                return Ok(Some(vec![
                    ev1,
                    TriggerEvent::PlayerObjectEvent {
                        player,
                        kind: PlayerObjectTriggerKind::MillsCard,
                        filter,
                    },
                ]));
            }
            ts.restore(mcp);
            return Ok(Some(vec![ev1]));
        }
    }
    if ts.eat_any_phrase(&[&["gain", "life"], &["gains", "life"]]) {
        return Ok(Some(vec![TriggerEvent::LifeChanged {
            player,
            gained: true,
            exact_amount: None,
            one_or_more: false,
        }]));
    }
    if ts.eat_any_phrase(&[&["lose", "control", "of"], &["loses", "control", "of"]])
        && let Ok(subject) = try_parse(ts, parse_subject_ref)
    {
        return Ok(Some(vec![TriggerEvent::LoseControl { player, subject }]));
    }
    {
        let gcp = ts.checkpoint();
        if ts.eat_any_phrase(&[&["gain", "control", "of"], &["gains", "control", "of"]]) {
            let icp = ts.checkpoint();
            if ts.eat_tilde() && ts.eat_phrase(&["from", "another", "player"]) {
                return Ok(Some(vec![TriggerEvent::PlayerAction {
                    player,
                    action: PlayerTriggerKind::GainsControlOfSelf,
                }]));
            }
            ts.restore(icp);
            if let Ok(subject) = try_parse(ts, parse_subject_ref)
                && ts.eat_phrase(&["from", "you"])
            {
                return Ok(Some(vec![TriggerEvent::LoseControl {
                    player: PlayerRef::You,
                    subject,
                }]));
            }
        }
        ts.restore(gcp);
    }
    if ts.eat_any_word(&["expend", "expends"])
        && let Some(amt) = ts.next_number(false).and_then(|n| u8::try_from(n).ok())
    {
        return Ok(Some(vec![TriggerEvent::Expend {
            player,
            amount: amt,
        }]));
    }
    if ts.eat_any_phrase(&[&["lose", "life"], &["loses", "life"]]) {
        return Ok(Some(vec![TriggerEvent::LifeChanged {
            player,
            gained: false,
            exact_amount: None,
            one_or_more: false,
        }]));
    }
    if ts.eat_any_word(&["play", "plays"]) {
        if ts.eat_phrase(&["a", "land"]) {
            let land_from_exile = ts.eat_phrase(&["from", "exile"]);
            let land_not_hand = !land_from_exile
                && ts.eat_any_phrase(&[
                    &["from", "anywhere", "other", "than", "your", "hand"],
                    &["from", "anywhere", "other", "than", "their", "hand"],
                ]);
            let make_land_event = |from_exile: bool, not_hand: bool| {
                if from_exile {
                    TriggerEvent::PlayerObjectEvent {
                        player,
                        kind: PlayerObjectTriggerKind::CardPlayed,
                        filter: Some(ObjectFilter {
                            any_types: CardTypeMask::LAND,
                            zones: vec![crate::v2::ir::ZoneRef {
                                owner: ZoneOwner::Default,
                                zone: ZoneKind::Exile,
                            }],
                            ..Default::default()
                        }),
                    }
                } else if not_hand {
                    TriggerEvent::PlayerObjectEvent {
                        player,
                        kind: PlayerObjectTriggerKind::CardPlayed,
                        filter: Some(ObjectFilter {
                            any_types: CardTypeMask::LAND,
                            predicates: vec![FilterPredicate::NotInZone(ZoneKind::Hand)],
                            ..Default::default()
                        }),
                    }
                } else {
                    TriggerEvent::PlayerAction {
                        player,
                        action: PlayerTriggerKind::LandPlayed,
                    }
                }
            };
            if ts.eat_any_phrase(&[
                &["or", "cast", "a", "spell"],
                &["or", "casts", "a", "spell"],
            ]) {
                let exiled_self_cp = ts.checkpoint();
                if ts.eat_phrase(&["from", "among", "cards", "exiled", "with"]) && ts.eat_tilde() {
                    let land_flt = ObjectFilter {
                        any_types: CardTypeMask::LAND,
                        flags: crate::v2::ir::FilterFlags::EXILED_WITH_SELF,
                        ..Default::default()
                    };
                    let spell_flt = ObjectFilter {
                        flags: crate::v2::ir::FilterFlags::EXILED_WITH_SELF,
                        ..Default::default()
                    };
                    return Ok(Some(vec![
                        TriggerEvent::PlayerObjectEvent {
                            player,
                            kind: PlayerObjectTriggerKind::CardPlayed,
                            filter: Some(land_flt),
                        },
                        TriggerEvent::SpellCast {
                            caster: player,
                            spell: Some(spell_flt),
                            from_outside_hand: true,
                        },
                    ]));
                }
                ts.restore(exiled_self_cp);
                let spell_from_exile = ts.eat_phrase(&["from", "exile"]);
                let spell_not_hand = !spell_from_exile
                    && ts.eat_any_phrase(&[
                        &["from", "anywhere", "other", "than", "your", "hand"],
                        &["from", "anywhere", "other", "than", "their", "hand"],
                    ]);
                let eff_land_exile = land_from_exile || (!land_not_hand && spell_from_exile);
                let eff_land_not_hand = land_not_hand || (!land_from_exile && spell_not_hand);
                let eff_spell_exile = spell_from_exile || (!spell_not_hand && land_from_exile);
                let eff_spell_not_hand = spell_not_hand || (!spell_from_exile && land_not_hand);
                let spell_event = if eff_spell_exile {
                    TriggerEvent::SpellCast {
                        caster: player,
                        spell: Some(ObjectFilter {
                            zones: vec![crate::v2::ir::ZoneRef {
                                owner: ZoneOwner::Default,
                                zone: ZoneKind::Exile,
                            }],
                            ..Default::default()
                        }),
                        from_outside_hand: false,
                    }
                } else {
                    TriggerEvent::SpellCast {
                        caster: player,
                        spell: None,
                        from_outside_hand: eff_spell_not_hand,
                    }
                };
                return Ok(Some(vec![
                    make_land_event(eff_land_exile, eff_land_not_hand),
                    spell_event,
                ]));
            }
            return Ok(Some(vec![make_land_event(land_from_exile, land_not_hand)]));
        }
        let _ = ts.eat_any_word(&["a", "an"]);
        if let Ok(filter) = try_parse(ts, parse_object_filter) {
            let mut evs = vec![TriggerEvent::PlayerObjectEvent {
                player,
                kind: PlayerObjectTriggerKind::CardPlayed,
                filter: Some(filter),
            }];
            let ccp = ts.checkpoint();
            if ts.eat_any_phrase(&[&["or", "cast"], &["or", "casts"]]) {
                let spell = opt(ts, parse_object_filter);
                evs.push(TriggerEvent::SpellCast {
                    caster: player,
                    spell,
                    from_outside_hand: false,
                });
            } else {
                ts.restore(ccp);
            }
            return Ok(Some(evs));
        }
    }
    if ts.eat_any_word(&["exert", "exerts"])
        && (ts.eat_phrase(&["a", "creature"]) || ts.eat_tilde())
    {
        return Ok(Some(vec![TriggerEvent::PlayerAction {
            player,
            action: PlayerTriggerKind::ExertsCreature,
        }]));
    }
    const PLAYER_ACTION_3: &[(&[&str], PlayerTriggerKind)] = &[
        (
            &["complete", "a", "dungeon"],
            PlayerTriggerKind::CompletesDungeon,
        ),
        (
            &["completes", "a", "dungeon"],
            PlayerTriggerKind::CompletesDungeon,
        ),
        (
            &["shuffle", "their", "library"],
            PlayerTriggerKind::ShufflesLibrary,
        ),
        (
            &["shuffle", "your", "library"],
            PlayerTriggerKind::ShufflesLibrary,
        ),
        (
            &["shuffles", "their", "library"],
            PlayerTriggerKind::ShufflesLibrary,
        ),
        (
            &["shuffles", "your", "library"],
            PlayerTriggerKind::ShufflesLibrary,
        ),
        (
            &["search", "their", "library"],
            PlayerTriggerKind::SearchesLibrary,
        ),
        (
            &["search", "your", "library"],
            PlayerTriggerKind::SearchesLibrary,
        ),
        (
            &["search", "a", "library"],
            PlayerTriggerKind::SearchesLibrary,
        ),
        (
            &["searches", "their", "library"],
            PlayerTriggerKind::SearchesLibrary,
        ),
        (
            &["searches", "your", "library"],
            PlayerTriggerKind::SearchesLibrary,
        ),
        (
            &["searches", "a", "library"],
            PlayerTriggerKind::SearchesLibrary,
        ),
        (&["finish", "voting"], PlayerTriggerKind::FinishesVoting),
        (&["finishes", "voting"], PlayerTriggerKind::FinishesVoting),
        (&["forage"], PlayerTriggerKind::Forages),
        (&["forages"], PlayerTriggerKind::Forages),
        (
            &["investigate", "for", "the", "first", "time", "each", "turn"],
            PlayerTriggerKind::InvestigatesFirstTime,
        ),
        (
            &[
                "investigates",
                "for",
                "the",
                "first",
                "time",
                "each",
                "turn",
            ],
            PlayerTriggerKind::InvestigatesFirstTime,
        ),
        (&["manifest", "dread"], PlayerTriggerKind::ManifestDread),
        (&["manifests", "dread"], PlayerTriggerKind::ManifestDread),
        (&["give", "a", "gift"], PlayerTriggerKind::GiveGift),
        (&["gives", "a", "gift"], PlayerTriggerKind::GiveGift),
        (&["collect", "evidence"], PlayerTriggerKind::CollectEvidence),
        (
            &["collects", "evidence"],
            PlayerTriggerKind::CollectEvidence,
        ),
        (&["solve", "a", "case"], PlayerTriggerKind::SolveCase),
        (&["solves", "a", "case"], PlayerTriggerKind::SolveCase),
        (
            &["choose", "a", "creature", "as", "your", "ring-bearer"],
            PlayerTriggerKind::ChooseRingBearer,
        ),
        (
            &["chooses", "a", "creature", "as", "your", "ring-bearer"],
            PlayerTriggerKind::ChooseRingBearer,
        ),
        (
            &["choose", "a", "creature", "as", "their", "ring-bearer"],
            PlayerTriggerKind::ChooseRingBearer,
        ),
        (
            &["chooses", "a", "creature", "as", "their", "ring-bearer"],
            PlayerTriggerKind::ChooseRingBearer,
        ),
        (
            &["choose", "one", "or", "more", "targets"],
            PlayerTriggerKind::ChooseTargets,
        ),
        (
            &["chooses", "one", "or", "more", "targets"],
            PlayerTriggerKind::ChooseTargets,
        ),
        (
            &["open", "an", "attraction"],
            PlayerTriggerKind::OpenAttraction,
        ),
        (
            &["opens", "an", "attraction"],
            PlayerTriggerKind::OpenAttraction,
        ),
        (
            &["open", "one", "or", "more", "attractions"],
            PlayerTriggerKind::OpenAttraction,
        ),
        (
            &["opens", "one", "or", "more", "attractions"],
            PlayerTriggerKind::OpenAttraction,
        ),
        (
            &["claim", "the", "prize", "of", "an", "attraction"],
            PlayerTriggerKind::ClaimAttractionPrize,
        ),
        (
            &["claims", "the", "prize", "of", "an", "attraction"],
            PlayerTriggerKind::ClaimAttractionPrize,
        ),
        (
            &["roll", "to", "visit", "your", "attractions"],
            PlayerTriggerKind::RollToVisitAttractions,
        ),
        (
            &["rolls", "to", "visit", "their", "attractions"],
            PlayerTriggerKind::RollToVisitAttractions,
        ),
        (
            &["roll", "to", "visit", "their", "attractions"],
            PlayerTriggerKind::RollToVisitAttractions,
        ),
        (
            &["rolls", "to", "visit", "your", "attractions"],
            PlayerTriggerKind::RollToVisitAttractions,
        ),
        (&["place", "a", "sticker"], PlayerTriggerKind::PlaceSticker),
        (&["places", "a", "sticker"], PlayerTriggerKind::PlaceSticker),
        (
            &["take", "the", "initiative"],
            PlayerTriggerKind::TakeInitiative,
        ),
        (
            &["takes", "the", "initiative"],
            PlayerTriggerKind::TakeInitiative,
        ),
        (
            &["place", "one", "or", "more", "stickers"],
            PlayerTriggerKind::PlaceSticker,
        ),
        (
            &["places", "one", "or", "more", "stickers"],
            PlayerTriggerKind::PlaceSticker,
        ),
    ];
    if let Some(action) = eat_table(ts, PLAYER_ACTION_3) {
        return Ok(Some(vec![TriggerEvent::PlayerAction { player, action }]));
    }
    // Planechase (`planeswalk(s) to ~` / `planeswalk(s) away from ~` / `planeswalk(s) here` /
    // `planeswalk(s)` / `encounter(s) ~` / `roll(s) [a blank on] the planar die`),
    // Archenemy (`set(s) ~ in motion`), and Star Trek (`face(s) a dilemma`)
    {
        let pcp = ts.checkpoint();
        if ts.eat_any_word(&["planeswalk", "planeswalks"]) {
            if (ts.eat_word("to") && ts.eat_tilde()) || ts.eat_word("here") {
                return Ok(Some(vec![TriggerEvent::PlayerAction {
                    player,
                    action: PlayerTriggerKind::PlaneswalkToSelf,
                }]));
            }
            if ts.eat_phrase(&["away", "from"]) && ts.eat_tilde() {
                return Ok(Some(vec![TriggerEvent::PlayerAction {
                    player,
                    action: PlayerTriggerKind::PlaneswalkAwayFromSelf,
                }]));
            }
            return Ok(Some(vec![TriggerEvent::PlayerAction {
                player,
                action: PlayerTriggerKind::Planeswalks,
            }]));
        }
        ts.restore(pcp);
        if ts.eat_any_word(&["encounter", "encounters"]) && ts.eat_tilde() {
            return Ok(Some(vec![TriggerEvent::PlayerAction {
                player,
                action: PlayerTriggerKind::EncounterSelf,
            }]));
        }
        ts.restore(pcp);
        if ts.eat_any_word(&["roll", "rolls"]) {
            if ts.eat_phrase(&["a", "blank", "on", "the", "planar", "die"]) {
                return Ok(Some(vec![TriggerEvent::PlayerAction {
                    player,
                    action: PlayerTriggerKind::RollPlanarDieBlank,
                }]));
            }
            if ts.eat_phrase(&["the", "planar", "die"]) {
                return Ok(Some(vec![TriggerEvent::PlayerAction {
                    player,
                    action: PlayerTriggerKind::RollPlanarDie,
                }]));
            }
        }
        ts.restore(pcp);
        if ts.eat_any_word(&["set", "sets"]) {
            if ts.eat_tilde() && ts.eat_phrase(&["in", "motion"]) {
                return Ok(Some(vec![TriggerEvent::PlayerAction {
                    player,
                    action: PlayerTriggerKind::SetSelfInMotion,
                }]));
            }
            if ts.eat_phrase(&["a", "non-ongoing", "scheme", "in", "motion"]) {
                return Ok(Some(vec![TriggerEvent::PlayerAction {
                    player,
                    action: PlayerTriggerKind::SetSchemeInMotion {
                        non_ongoing_only: true,
                    },
                }]));
            }
            if ts.eat_phrase(&["a", "scheme", "in", "motion"]) {
                return Ok(Some(vec![TriggerEvent::PlayerAction {
                    player,
                    action: PlayerTriggerKind::SetSchemeInMotion {
                        non_ongoing_only: false,
                    },
                }]));
            }
        }
        ts.restore(pcp);
        if ts.eat_any_word(&["face", "faces"]) && ts.eat_phrase(&["a", "dilemma"]) {
            return Ok(Some(vec![TriggerEvent::PlayerAction {
                player,
                action: PlayerTriggerKind::FaceDilemma,
            }]));
        }
        ts.restore(pcp);
        if ts.eat_any_word(&["crank", "cranks"]) {
            if ts.eat_tilde() || ts.eat_phrase(&["this", "contraption"]) {
                return Ok(Some(vec![TriggerEvent::PlayerAction {
                    player,
                    action: PlayerTriggerKind::CrankSelf,
                }]));
            }
            if ts.eat_phrase(&["a", "contraption"]) {
                return Ok(Some(vec![TriggerEvent::PlayerAction {
                    player,
                    action: PlayerTriggerKind::CrankContraption,
                }]));
            }
            if ts.eat_phrase(&["one", "or", "more", "contraptions"]) {
                return Ok(Some(vec![TriggerEvent::PlayerAction {
                    player,
                    action: PlayerTriggerKind::CrankOneOrMoreContraptions,
                }]));
            }
        }
        ts.restore(pcp);
        if ts.eat_any_word(&["assemble", "assembles"])
            && ts.eat_any_phrase(&[
                &["a", "contraption"],
                &["one", "or", "more", "contraptions"],
            ])
        {
            return Ok(Some(vec![TriggerEvent::PlayerAction {
                player,
                action: PlayerTriggerKind::AssembleContraption,
            }]));
        }
        ts.restore(pcp);
    }
    // `visit(s) an Attraction` vs `visit(s) <subject>`
    {
        let vcp = ts.checkpoint();
        if ts.eat_any_word(&["visit", "visits"]) {
            if ts.eat_any_phrase(&[&["an", "attraction"], &["one", "or", "more", "attractions"]]) {
                return Ok(Some(vec![TriggerEvent::PlayerAction {
                    player,
                    action: PlayerTriggerKind::VisitAttraction,
                }]));
            }
            if let Ok(subject) = try_parse(ts, parse_subject_ref) {
                return Ok(Some(vec![TriggerEvent::VisitSubject { player, subject }]));
            }
        }
        ts.restore(vcp);
    }
    if let Some((batch, filter)) = try_eat_scry_to_bottom(ts) {
        return Ok(Some(vec![TriggerEvent::ScryToBottom {
            player,
            batch,
            filter,
        }]));
    }
    let bend_kinds = eat_bend_element_verbs(ts);
    if !bend_kinds.is_empty() {
        return Ok(Some(
            bend_kinds
                .into_iter()
                .map(|action| TriggerEvent::PlayerAction { player, action })
                .collect(),
        ));
    }
    if ts.eat_any_word(&["mill", "mills"]) {
        let _ = ts.eat_phrase(&["one", "or", "more"]);
        let filter = opt(ts, parse_object_filter);
        return Ok(Some(vec![TriggerEvent::PlayerObjectEvent {
            player,
            kind: PlayerObjectTriggerKind::MillsCard,
            filter,
        }]));
    }
    if ts.eat_any_word(&["create", "creates"])
        && ts.eat_phrase(&["one", "or", "more"])
        && let Ok(filter) = try_parse(ts, parse_object_filter)
    {
        return Ok(Some(vec![TriggerEvent::PlayerObjectEvent {
            player,
            kind: PlayerObjectTriggerKind::CreatesTokens,
            filter: Some(filter),
        }]));
    }
    if ts.eat_any_word(&["commit", "commits"]) && ts.eat_phrase(&["a", "crime"]) {
        return Ok(Some(vec![TriggerEvent::PlayerAction {
            player,
            action: PlayerTriggerKind::CommitCrime,
        }]));
    }
    if ts.eat_any_word(&["unlock", "unlocks"]) && ts.eat_phrase(&["this", "door"]) {
        return Ok(Some(vec![TriggerEvent::UnlockDoor {
            player,
            fully_unlocked: false,
        }]));
    }
    if ts.eat_any_phrase(&[&["fully", "unlock"], &["fully", "unlocks"]])
        && ts.eat_phrase(&["a", "room"])
    {
        return Ok(Some(vec![TriggerEvent::UnlockDoor {
            player,
            fully_unlocked: true,
        }]));
    }
    // State trigger: `<player> control(s) no <flt>` / `don't control <flt>`
    {
        let ccp = ts.checkpoint();
        if (ts.eat_any_word(&["control", "controls"]) && ts.eat_word("no"))
            || ts.eat_any_phrase(&[&["don't", "control"], &["doesn't", "control"]])
        {
            let _ = ts.eat_any_word(&["a", "an"]);
            if let Ok(filter) = try_parse(ts, parse_object_filter) {
                if ts.eat_phrase(&["and", "have", "no", "cards", "in", "hand"]) {
                    let no_perms = ConditionExpr::Not(Box::new(ConditionExpr::Controls {
                        player,
                        filter: Box::new(filter),
                        min_count: 1,
                    }));
                    let empty_hand = ConditionExpr::Not(Box::new(ConditionExpr::ZoneHasCount {
                        zone: crate::v2::ir::ZoneRef {
                            zone: ZoneKind::Hand,
                            owner: if player == PlayerRef::You {
                                ZoneOwner::You
                            } else {
                                ZoneOwner::ThatPlayer
                            },
                        },
                        filter: Box::new(ObjectFilter {
                            any_card: true,
                            ..Default::default()
                        }),
                        min_count: 1,
                    }));
                    return Ok(Some(vec![TriggerEvent::StateTrigger {
                        condition: Box::new(ConditionExpr::And(
                            Box::new(no_perms),
                            Box::new(empty_hand),
                        )),
                    }]));
                }
                return Ok(Some(vec![TriggerEvent::PlayerObjectEvent {
                    player,
                    kind: PlayerObjectTriggerKind::ControlNo,
                    filter: Some(filter),
                }]));
            }
        }
        ts.restore(ccp);
    }
    {
        let put_cp = ts.checkpoint();
        if ts.eat_any_word(&["put", "puts"]) {
            let pcp = ts.checkpoint();
            if ts.eat_any_phrase(&[&["one", "or", "more"], &["a"], &["an"]]) {
                let kind = opt(ts, parse_counter_kind);
                if ts.eat_any_word(&["counters", "counter"]) && ts.eat_word("on") {
                    let _ = ts.eat_phrase(&["one", "or", "more"]);
                    let subject = parse_subject_ref(ts)?;
                    return Ok(Some(vec![TriggerEvent::CounterPlaced {
                        subject,
                        kind,
                        by_controller_only: player == PlayerRef::You,
                    }]));
                }
            }
            ts.restore(pcp);
            if ts.eat_any_phrase(&[&["one", "or", "more"], &["a"], &["an"]]) {
                let kind = if ts.eat_word("name") {
                    StickerKind::Name
                } else if ts.eat_word("art") {
                    StickerKind::Art
                } else if ts.eat_word("ability") {
                    StickerKind::Ability
                } else if ts.eat_phrase(&["power", "and", "toughness"]) {
                    StickerKind::PowerToughness
                } else {
                    StickerKind::Any
                };
                if ts.eat_any_word(&["sticker", "stickers"])
                    && ts.eat_word("on")
                    && let Ok(subject) = try_parse(ts, parse_subject_ref)
                {
                    return Ok(Some(vec![TriggerEvent::PutStickerOn {
                        player,
                        kind,
                        subject,
                    }]));
                }
            }
            ts.restore(pcp);
            let _ = ts.eat_phrase(&["one", "or", "more"]);
            if let Ok(subject) = try_parse(ts, parse_subject_ref)
                && ts.eat_phrase(&["onto", "the", "battlefield"])
            {
                return Ok(Some(vec![TriggerEvent::ZoneChange {
                    from: None,
                    exclude_from: None,
                    to: Some(ZoneKind::Battlefield),
                    subject,
                    by_controller_spell_or_ability: false,
                    entered_tapped: None,
                }]));
            }
        }
        ts.restore(put_cp);
    }
    // `<player> exile(s) <subj> [from <zone>] [this way]`
    {
        let ecp = ts.checkpoint();
        if ts.eat_any_word(&["exile", "exiles"]) {
            let _ = ts.eat_phrase(&["one", "or", "more"]);
            if let Ok(subject) = try_parse(ts, parse_subject_ref) {
                let from = if ts.eat_word("from") {
                    try_parse(ts, parse_zone_ref).ok().map(|z| z.zone)
                } else {
                    None
                };
                let _ = ts.eat_phrase(&["this", "way"]);
                return Ok(Some(vec![TriggerEvent::ZoneChange {
                    from,
                    exclude_from: None,
                    to: Some(ZoneKind::Exile),
                    subject,
                    by_controller_spell_or_ability: false,
                    entered_tapped: None,
                }]));
            }
        }
        ts.restore(ecp);
    }
    Ok(None)
}

const FROM_OUTSIDE_HAND: &[&[&str]] = &[
    &["from", "anywhere", "other", "than", "their", "hand"],
    &["from", "anywhere", "other", "than", "your", "hand"],
];

fn parse_player_cast_trigger(
    ts: &mut TokenStream<'_>,
    player: PlayerRef,
) -> PResult<(Vec<TriggerEvent>, Option<ConditionExpr>)> {
    if ts.eat_phrase(&["that", "spell"]) {
        let from_outside_hand = ts.eat_any_phrase(FROM_OUTSIDE_HAND);
        let spell = ObjectFilter {
            any_spell: true,
            predicates: vec![FilterPredicate::AmongPriorCards],
            ..Default::default()
        };
        return Ok((
            vec![TriggerEvent::SpellCast {
                caster: player,
                spell: Some(spell),
                from_outside_hand,
            }],
            None,
        ));
    }
    if ts.eat_tilde() || ts.eat_phrase(&["this", "spell"]) || ts.eat_word("it") {
        let mut from_outside_hand = ts.eat_any_phrase(FROM_OUTSIDE_HAND);
        let mut extra_cond = None;
        if !from_outside_hand {
            let zcp = ts.checkpoint();
            if ts.eat_phrase(&["from", "anywhere", "other", "than"])
                && let Ok(zone) = try_parse(ts, parse_zone_ref)
            {
                let or_cp = ts.checkpoint();
                if ts.eat_word("or") && try_parse(ts, parse_zone_ref).is_ok() {
                    ts.restore(zcp);
                } else {
                    ts.restore(or_cp);
                    if zone.zone == ZoneKind::Hand {
                        from_outside_hand = true;
                    } else {
                        extra_cond =
                            Some(ConditionExpr::Not(Box::new(ConditionExpr::CastFromZone {
                                subject: Box::new(SubjectRef::SelfObject),
                                zone,
                            })));
                    }
                }
            } else {
                ts.restore(zcp);
                if ts.eat_word("from")
                    && let Ok(zone) = try_parse(ts, parse_zone_ref)
                {
                    if zone.zone == ZoneKind::Hand {
                        extra_cond = Some(ConditionExpr::Flag(ConditionFlag::WasCastFromHand));
                    } else {
                        extra_cond = Some(ConditionExpr::CastFromZone {
                            subject: Box::new(SubjectRef::SelfObject),
                            zone,
                        });
                    }
                } else {
                    ts.restore(zcp);
                }
            }
        }
        if ts.eat_phrase(&["or", "cycle"]) && ts.eat_tilde() {
            return Ok((
                vec![
                    TriggerEvent::SpellCast {
                        caster: player,
                        spell: None,
                        from_outside_hand,
                    },
                    TriggerEvent::Cycled {
                        player,
                        self_card: true,
                    },
                ],
                extra_cond,
            ));
        }
        return Ok((
            vec![TriggerEvent::SpellCast {
                caster: player,
                spell: None,
                from_outside_hand,
            }],
            extra_cond,
        ));
    }
    // `your/their <ordinal> [<flt>] spell each turn` -> FilterPredicate::NthSpellCastThisTurn(nth)
    let nth_cast = {
        let ncp = ts.checkpoint();
        if ts.eat_any_word(&["your", "their"])
            && let Some(nth) = eat_ordinal(ts)
        {
            Some((nth, ncp))
        } else {
            ts.restore(ncp);
            None
        }
    };
    // Guard against `casts a spell or <other event>` where `parse_object_filter` would swallow `or a creature`
    let simple_spell_before_or = nth_cast.is_none() && {
        let scp = ts.checkpoint();
        if ts.eat_phrase(&["a", "spell"])
            && ts.peek_word().is_some_and(|w| w.eq_ignore_ascii_case("or"))
            && !ts.peek_phrase(&["or", "activate"])
            && !ts.peek_phrase(&["or", "activates"])
            && !ts.peek_phrase(&["or", "copy"])
            && !ts.peek_phrase(&["or", "copies"])
        {
            let after_spell = ts.checkpoint();
            let _ = ts.eat_word("or");
            let is_other_event = try_parse(ts, parse_trigger_event_list_with_cond).is_ok();
            ts.restore(after_spell);
            if is_other_event {
                true
            } else {
                ts.restore(scp);
                false
            }
        } else {
            ts.restore(scp);
            false
        }
    };
    let mut spell = if simple_spell_before_or {
        Some(ObjectFilter {
            any_spell: true,
            ..Default::default()
        })
    } else if let Some(flt) = opt(ts, parse_object_filter) {
        Some(flt)
    } else if ts.eat_phrase(&["a", "spell"]) || (nth_cast.is_some() && ts.eat_word("spell")) {
        Some(ObjectFilter {
            any_spell: true,
            ..Default::default()
        })
    } else {
        None
    };
    let mut extra_cond: Option<ConditionExpr> = None;
    if ts.eat_phrase(&["using", "teamwork"]) {
        extra_cond = Some(merge_cond(
            extra_cond,
            ConditionExpr::Flag(ConditionFlag::CastUsingTeamwork),
        ));
    }
    if ts.eat_phrase(&["using", "mana", "produced", "by"]) && (ts.eat_tilde() || ts.eat_word("it"))
    {
        extra_cond = Some(merge_cond(
            extra_cond,
            ConditionExpr::FilterCheck {
                filter: Box::new(ObjectFilter {
                    predicates: vec![FilterPredicate::NamedSelf],
                    ..Default::default()
                }),
                kind: FilterConditionKind::ManaSpentFrom,
                value: 1,
            },
        ));
    }
    if ts.eat_phrase(&["with", "one", "or", "more", "targets"]) {
        extra_cond = Some(merge_cond(
            extra_cond,
            ConditionExpr::TargetsFilter {
                subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::ThatSpell)),
                filter: Box::new(ObjectFilter::default()),
            },
        ));
    }
    {
        let mcp = ts.checkpoint();
        if ts.eat_word("with")
            && let Some(symbol) = ts.next_mana()
            && ts.eat_phrase(&["in", "its", "mana", "cost"])
        {
            extra_cond = Some(merge_cond(
                extra_cond,
                ConditionExpr::ManaCostContains {
                    subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::ThatSpell)),
                    symbol,
                },
            ));
        } else {
            ts.restore(mcp);
        }
    }
    // `other than (the|your|their) first [<inner_flt>] spell [(you|they|that player) cast(s)] (each|that) turn`
    {
        let ocp = ts.checkpoint();
        if ts.eat_phrase(&["other", "than"])
            && ts.eat_any_word(&["the", "your", "their"])
            && ts.eat_word("first")
        {
            let inner_flt = if ts.eat_word("spell") {
                None
            } else if let Ok(flt) = try_parse(ts, parse_object_filter) {
                Some(Box::new(flt))
            } else {
                None
            };
            let _ = ts.eat_any_phrase(&[
                &["they", "cast"],
                &["you", "cast"],
                &["that", "player", "casts"],
            ]);
            if ts.eat_any_phrase(&[&["each", "turn"], &["that", "turn"]]) {
                extra_cond = Some(merge_cond(
                    extra_cond,
                    ConditionExpr::PlayerTurnEvent {
                        player,
                        event: TurnEventKind::SpellCast,
                        filter: inner_flt,
                        min_count: 2,
                    },
                ));
            } else {
                ts.restore(ocp);
            }
        } else {
            ts.restore(ocp);
        }
    }
    let from_outside_hand = spell
        .as_ref()
        .is_some_and(|s| s.predicates.contains(&FilterPredicate::FromOutsideHand))
        || ts.eat_any_phrase(FROM_OUTSIDE_HAND);
    let ate_your_turn = ts.eat_any_phrase(&[
        &["during", "each", "of", "your", "turns"],
        &["during", "your", "turn"],
    ]);
    let ate_opp_turn = !ate_your_turn
        && ts.eat_any_phrase(&[
            &["during", "each", "opponent's", "turn"],
            &["during", "an", "opponent's", "turn"],
        ]);
    let ate_their_turn = !ate_your_turn
        && !ate_opp_turn
        && ts.eat_any_phrase(&[
            &["during", "each", "of", "their", "turns"],
            &["during", "their", "turn"],
        ]);
    let ate_each_turn = ate_your_turn
        || ate_opp_turn
        || ate_their_turn
        || ts.eat_any_phrase(&[
            &["each", "turn"],
            &["in", "a", "turn"],
            &["during", "each", "turn"],
        ]);
    if ate_your_turn {
        extra_cond = Some(merge_cond(
            extra_cond,
            ConditionExpr::Flag(ConditionFlag::IsYourTurn),
        ));
    } else if ate_opp_turn {
        extra_cond = Some(merge_cond(
            extra_cond,
            ConditionExpr::Not(Box::new(ConditionExpr::Flag(ConditionFlag::IsYourTurn))),
        ));
    } else if ate_their_turn {
        extra_cond = Some(merge_cond(
            extra_cond,
            ConditionExpr::Flag(ConditionFlag::IsTheirTurn),
        ));
    }
    // Support trailing `other than your/their first [<inner_flt>] spell ... (each|that) turn` after `during your turn`
    {
        let ocp = ts.checkpoint();
        if ts.eat_phrase(&["other", "than"])
            && ts.eat_any_word(&["the", "your", "their"])
            && ts.eat_word("first")
        {
            let inner_flt = if ts.eat_word("spell") {
                None
            } else if let Ok(flt) = try_parse(ts, parse_object_filter) {
                Some(Box::new(flt))
            } else {
                None
            };
            let _ = ts.eat_any_phrase(&[
                &["they", "cast"],
                &["you", "cast"],
                &["that", "player", "casts"],
            ]);
            if ts.eat_any_phrase(&[&["each", "turn"], &["that", "turn"]]) {
                extra_cond = Some(merge_cond(
                    extra_cond,
                    ConditionExpr::PlayerTurnEvent {
                        player,
                        event: TurnEventKind::SpellCast,
                        filter: inner_flt,
                        min_count: 2,
                    },
                ));
            } else {
                ts.restore(ocp);
            }
        } else {
            ts.restore(ocp);
        }
    }
    if let Some((nth, ncp)) = nth_cast {
        if ate_each_turn && let Some(ref mut flt) = spell {
            flt.predicates
                .push(FilterPredicate::NthSpellCastThisTurn(nth));
        } else {
            ts.restore(ncp);
            return Err(ts.err("expected `each turn` after ordinal spell cast trigger"));
        }
    }
    let mut evs = vec![TriggerEvent::SpellCast {
        caster: player,
        spell: spell.clone(),
        from_outside_hand,
    }];
    let mut includes_ability = false;
    {
        let bcp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["or", "copies", "a", "spell"],
            &["or", "copy", "a", "spell"],
        ]) {
            evs.push(TriggerEvent::SpellCopied {
                caster: player,
                spell: None,
            });
        } else if ts.eat_any_phrase(&[
            &["or", "activate", "an", "ability"],
            &["or", "activates", "an", "ability"],
        ]) {
            if ts.peek_word().is_some_and(|w| {
                matches!(w.to_ascii_lowercase().as_str(), "of" | "without" | "with")
            }) || (ts
                .peek_word()
                .is_some_and(|w| w.eq_ignore_ascii_case("that"))
                && !ts.peek_phrase(&["that", "targets", "only"]))
            {
                ts.restore(bcp);
            } else {
                includes_ability = true;
                evs.push(TriggerEvent::AbilityActivated {
                    player,
                    non_mana_only: false,
                    has_x_mana_in_cost: false,
                });
            }
        } else {
            ts.restore(bcp);
        }
    }
    if ts.eat_phrase(&["that", "targets", "only"]) && ts.eat_tilde() {
        let mut src = spell.unwrap_or_else(|| ObjectFilter {
            any_spell: true,
            ..Default::default()
        });
        if includes_ability {
            src.is_ability = true;
        }
        if src.controller.is_none() {
            src.controller = match player {
                PlayerRef::You => Some(ControllerRelation::You),
                PlayerRef::AnyOpponent | PlayerRef::EachOpponent => {
                    Some(ControllerRelation::Opponent)
                }
                _ => None,
            };
        }
        return Ok((
            vec![TriggerEvent::TargetsOnlySelf { source: src }],
            extra_cond,
        ));
    }
    Ok((evs, extra_cond))
}

fn try_parse_state_trigger_fallback(
    ts: &mut TokenStream<'_>,
    cp: Checkpoint,
) -> Option<TriggerEvent> {
    let err_cp = ts.checkpoint();
    ts.restore(cp);
    if let Ok(mut cond) = parse_condition(ts) {
        if ts.eat_phrase(&["and", "have", "no", "cards", "in", "hand"]) {
            let empty_hand = ConditionExpr::Not(Box::new(ConditionExpr::ZoneHasCount {
                zone: crate::v2::ir::ZoneRef {
                    zone: ZoneKind::Hand,
                    owner: ZoneOwner::You,
                },
                filter: Box::new(ObjectFilter {
                    any_card: true,
                    ..Default::default()
                }),
                min_count: 1,
            }));
            cond = ConditionExpr::And(Box::new(cond), Box::new(empty_hand));
        }
        if matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Comma))
            && is_state_trigger_condition(&cond)
        {
            return Some(TriggerEvent::StateTrigger {
                condition: Box::new(cond),
            });
        }
    }
    ts.restore(err_cp);
    None
}

fn is_state_trigger_condition(cond: &ConditionExpr) -> bool {
    match cond {
        ConditionExpr::Controls { .. }
        | ConditionExpr::ControlsSubject { .. }
        | ConditionExpr::ControlsMoreThan { .. }
        | ConditionExpr::Compare { .. }
        | ConditionExpr::ZoneHasCount { .. }
        | ConditionExpr::ZoneMetric { .. }
        | ConditionExpr::LibraryHasAtMost { .. }
        | ConditionExpr::InZone { .. }
        | ConditionExpr::HasKeyword { .. }
        | ConditionExpr::SubjectState { .. }
        | ConditionExpr::SubjectMatches { .. }
        | ConditionExpr::SubjectAttachedTo { .. }
        | ConditionExpr::AttachedCount { .. }
        | ConditionExpr::HasGreaterStatThan { .. }
        | ConditionExpr::PlayerHasCounters { .. }
        | ConditionExpr::MostCommonColorMatches { .. } => true,
        ConditionExpr::PlayerCheck { kind, .. } => matches!(
            kind,
            PlayerConditionKind::ControlsCommander
                | PlayerConditionKind::IsMonarch
                | PlayerConditionKind::HasFullParty
                | PlayerConditionKind::Poisoned
                | PlayerConditionKind::NoOpponentHasMoreLifeThan
                | PlayerConditionKind::ControlsMostCreatures
                | PlayerConditionKind::LifeAboveStarting { .. }
                | PlayerConditionKind::LifeAtMostHalfStarting
        ),
        ConditionExpr::SubjectCheck { kind, .. } => matches!(
            kind,
            SubjectConditionKind::HasCounters(_)
                | SubjectConditionKind::HasChosenName
                | SubjectConditionKind::InCommandZoneOrBattlefield
                | SubjectConditionKind::CardsAboveInGraveyard { .. }
        ),
        ConditionExpr::Flag(flag) => matches!(
            flag,
            ConditionFlag::NoCreaturesOnBattlefield
                | ConditionFlag::NoOtherCreatureHasGreaterPower
                | ConditionFlag::ControlsSelf
                | ConditionFlag::IsDay
                | ConditionFlag::IsNight
                | ConditionFlag::HasCitysBlessing
                | ConditionFlag::HasInitiative
                | ConditionFlag::IsYourTurn
                | ConditionFlag::IsTheirTurn
                | ConditionFlag::IsNotTheirTurn
                | ConditionFlag::CardsExiledWithSelf
        ),
        ConditionExpr::Not(inner) => is_state_trigger_condition(inner),
        ConditionExpr::And(a, b) | ConditionExpr::Or(a, b) => {
            is_state_trigger_condition(a) && is_state_trigger_condition(b)
        }
        _ => false,
    }
}

pub(super) fn eat_ordinal(ts: &mut TokenStream<'_>) -> Option<u8> {
    let w = ts.peek_word()?.to_ascii_lowercase();
    let val = match w.as_str() {
        "first" => 1,
        "second" => 2,
        "third" => 3,
        "fourth" => 4,
        "fifth" => 5,
        "sixth" => 6,
        "seventh" => 7,
        "eighth" => 8,
        "ninth" => 9,
        "tenth" => 10,
        "eleventh" => 11,
        "twelfth" => 12,
        "thirteenth" => 13,
        "fourteenth" => 14,
        "fifteenth" => 15,
        "sixteenth" => 16,
        "seventeenth" => 17,
        "eighteenth" => 18,
        "nineteenth" => 19,
        "twentieth" => 20,
        _ => return None,
    };
    ts.next_word();
    Some(val)
}

fn eat_or_put_counter_or_sticker_on(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["or", "put", "a", "counter", "or", "a", "sticker", "on"]) {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_without_asking_permission_tail(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["without", "asking", "your", "permission"])
        && ts.eat_phrase(&["while", "casting", "it"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_to_cast_spell_and_refuse_tail(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["to", "cast", "a", "spell"]) && ts.eat_phrase(&["and", "you", "refuse"]) {
        return true;
    }
    ts.restore(cp);
    false
}

/// CR 603.4: When a trigger body begins with a leading `if <cond>, <effect>` that was not already
/// consumed by `parse_optional_intervening_if` (e.g. specialized sentence-level conditions in
/// `sentence_ext.rs` such as `if this creature dealt damage to an opponent this turn`), and the
/// parsed body consists of a single `BranchCondition` with empty `else_body` (plus optional
/// trailing `Effect::Restriction` markers), hoist `condition` into `trigger.intervening_if`.
///
/// Trailing `if` clauses (where the body does NOT begin with `if`, e.g. `draw a card if ...`)
/// are NOT intervening-if clauses under CR 603.4 and remain body-level `BranchCondition`.
pub(crate) fn hoist_leading_intervening_if(
    trigger: &mut TriggerSpec,
    body: &mut Vec<crate::v2::ir::Effect>,
    body_starts_with_if: bool,
) {
    if !body_starts_with_if {
        return;
    }
    let non_restriction_count = body
        .iter()
        .filter(|e| !matches!(e, crate::v2::ir::Effect::Restriction(_)))
        .count();
    if non_restriction_count != 1 {
        return;
    }
    let Some(idx) = body
        .iter()
        .position(|e| !matches!(e, crate::v2::ir::Effect::Restriction(_)))
    else {
        return;
    };
    let should_hoist = matches!(
        &body[idx],
        crate::v2::ir::Effect::BranchCondition {
            then_body,
            else_body,
            ..
        } if else_body.is_empty() && !then_body.is_empty()
    );
    if !should_hoist {
        return;
    }
    let crate::v2::ir::Effect::BranchCondition {
        condition,
        then_body,
        ..
    } = body.remove(idx)
    else {
        unreachable!();
    };
    trigger.intervening_if = Some(match trigger.intervening_if.take() {
        Some(existing) => ConditionExpr::And(Box::new(existing), Box::new(condition)),
        None => condition,
    });
    for (offset, eff) in then_body.into_iter().enumerate() {
        body.insert(idx + offset, eff);
    }
}

/// Normalize a trigger-event subject to reflect CR 603.2c batching (`one or more` -> `Group`,
/// singular/individual -> `Each`) so lowering distinguishes batched triggers from per-object ones.
pub(super) fn apply_trigger_subject_grouping(
    subject: SubjectRef,
    is_one_or_more: bool,
) -> SubjectRef {
    match subject {
        SubjectRef::Group(f) => {
            if is_one_or_more {
                SubjectRef::Group(f)
            } else {
                SubjectRef::Each(f)
            }
        }
        SubjectRef::All(f) | SubjectRef::Each(f) if is_one_or_more => SubjectRef::Group(f),
        SubjectRef::Compound(parts) => SubjectRef::Compound(
            parts
                .into_iter()
                .map(|p| apply_trigger_subject_grouping(p, is_one_or_more))
                .collect(),
        ),
        SubjectRef::CompoundChoice { items, and_or } => SubjectRef::CompoundChoice {
            items: items
                .into_iter()
                .map(|p| apply_trigger_subject_grouping(p, is_one_or_more))
                .collect(),
            and_or,
        },
        other => other,
    }
}
