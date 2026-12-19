//! Strictly-typed recursive [`ConditionExpr`] parser for `v2`.

use crate::ast::{
    CardTypeMask, ColorArity, CombatState, CompareOp, ControllerRelation, PlayerStatKind, StatKind,
};
use crate::v2::filter::{
    parse_counter_kind, parse_keyword_kind, parse_object_filter, parse_player_ref,
    parse_subject_ref, parse_zone_ref,
};
use crate::v2::ir::{
    AggregateOp, AnaphoraRef, ConditionExpr, ConditionFlag, CounterKind, EventCheckKind,
    FilterConditionKind, FilterFlags, FilterPredicate, KeywordKind, ObjectFilter, ObjectStateKind,
    PlayerConditionKind, PlayerRef, PriorActionKind, SharedProperty, SubjectConditionKind,
    SubjectRef, TurnEventKind, ValueExpr, ZoneKind, ZoneMetricKind, ZoneOwner, ZoneRef,
};
use crate::v2::parser::{PResult, TokenStream, try_parse};
use crate::v2::value::parse_value_expr;
use crate::vocab::lookup_color;

/// Parse a strictly-typed boolean [`ConditionExpr`].
mod extended;
mod extended_extra;
mod player_subject;

pub(super) fn eat_table<T: Copy>(ts: &mut TokenStream<'_>, table: &[(&[&str], T)]) -> Option<T> {
    table
        .iter()
        .find_map(|&(phrase, val)| ts.eat_phrase(phrase).then_some(val))
}

pub(super) fn cmp_cond(lhs: ValueExpr, op: CompareOp, rhs: ValueExpr) -> ConditionExpr {
    ConditionExpr::Compare {
        lhs: Box::new(lhs),
        op,
        rhs: Box::new(rhs),
    }
}

pub(super) fn not_cond(inner: ConditionExpr) -> ConditionExpr {
    ConditionExpr::Not(Box::new(inner))
}

pub(super) fn player_check(player: PlayerRef, kind: PlayerConditionKind) -> ConditionExpr {
    ConditionExpr::PlayerCheck { player, kind }
}

pub(super) fn player_stat_val(player: PlayerRef, stat: PlayerStatKind) -> ValueExpr {
    ValueExpr::PlayerStat { player, stat }
}

pub(super) fn obj_stat_val(subject: SubjectRef, stat: StatKind) -> ValueExpr {
    ValueExpr::ObjectStat {
        subject: Box::new(subject),
        stat,
    }
}

pub(super) fn prior_event(kind: PriorActionKind) -> ConditionExpr {
    ConditionExpr::EventCheck(EventCheckKind::PriorObjectEvent(kind))
}

pub(super) fn to_min_u16(n: i32) -> u16 {
    u16::try_from(n.max(1)).unwrap_or(1)
}

pub(super) fn eat_stat_kind(ts: &mut TokenStream<'_>) -> Option<StatKind> {
    if ts.eat_phrase(&["mana", "value"]) {
        Some(StatKind::ManaValue)
    } else if ts.eat_word("power") {
        Some(StatKind::Power)
    } else if ts.eat_word("toughness") {
        Some(StatKind::Toughness)
    } else {
        None
    }
}

pub(super) fn eat_optional_counter_kind(ts: &mut TokenStream<'_>) -> Option<CounterKind> {
    if ts.eat_any_word(&["counter", "counters"]) {
        Some(CounterKind::Any)
    } else if let Ok(ck) = try_parse(ts, parse_counter_kind)
        && ts.eat_any_word(&["counter", "counters"])
    {
        Some(ck)
    } else {
        None
    }
}

pub(super) fn eat_was_cast_target(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_word("it") || ts.eat_tilde() || ts.eat_phrase(&["this", "spell"])
}

pub(super) fn eat_prefix_cmp_op(
    ts: &mut TokenStream<'_>,
    allow_eq: bool,
    allow_exactly: bool,
) -> Option<CompareOp> {
    if ts.eat_any_phrase(&[
        &["less", "than", "or", "equal", "to"],
        &["equal", "to", "or", "less", "than"],
    ]) {
        Some(CompareOp::Le)
    } else if ts.eat_any_phrase(&[
        &["greater", "than", "or", "equal", "to"],
        &["equal", "to", "or", "greater", "than"],
    ]) {
        Some(CompareOp::Ge)
    } else if ts.eat_phrase(&["less", "than"]) {
        Some(CompareOp::Lt)
    } else if ts.eat_phrase(&["greater", "than"]) {
        Some(CompareOp::Gt)
    } else if (allow_exactly && ts.eat_word("exactly"))
        || (allow_eq && ts.eat_phrase(&["equal", "to"]))
    {
        Some(CompareOp::Eq)
    } else {
        None
    }
}

pub(super) fn eat_suffix_cmp_op(
    ts: &mut TokenStream<'_>,
    allow_more: bool,
    allow_fewer: bool,
) -> CompareOp {
    if ts.eat_phrase(&["or", "less"]) || (allow_fewer && ts.eat_phrase(&["or", "fewer"])) {
        CompareOp::Le
    } else if ts.eat_phrase(&["or", "greater"]) || (allow_more && ts.eat_phrase(&["or", "more"])) {
        CompareOp::Ge
    } else {
        CompareOp::Eq
    }
}

pub(super) fn parse_cond_player_ref(ts: &mut TokenStream<'_>) -> PResult<PlayerRef> {
    if ts.eat_any_phrase(&[&["another", "opponent"], &["other", "opponents"]]) {
        return Ok(PlayerRef::EachOtherOpponent);
    }
    parse_player_ref(ts)
}

pub fn parse_condition(ts: &mut TokenStream<'_>) -> PResult<ConditionExpr> {
    parse_condition_inner(ts, true)
}

/// Parse a boolean [`ConditionExpr`] without crossing a comma boundary (`, and` / `, or`).
/// Used inside comma-separated lists like `except ... if <cond>, and it isn't legendary`
/// (`Spark Double`) so trailing list items are not swallowed as conjuncts of the `if` clause.
pub fn parse_condition_no_comma(ts: &mut TokenStream<'_>) -> PResult<ConditionExpr> {
    parse_condition_inner(ts, false)
}

fn parse_condition_inner(ts: &mut TokenStream<'_>, allow_comma: bool) -> PResult<ConditionExpr> {
    let mut cond = parse_condition_atom(ts)?;
    loop {
        let cp = ts.checkpoint();
        let had_comma = allow_comma && ts.eat_comma();
        if ts.eat_word("and") {
            let _ = ts.eat_word("if");
            if let Ok(rhs) = try_parse(ts, parse_condition_atom) {
                cond = ConditionExpr::And(Box::new(cond), Box::new(rhs));
                continue;
            }
            if let Some(rhs) =
                extended_extra::try_parse_elided_and_rhs(ts, extract_condition_player(&cond))
            {
                cond = ConditionExpr::And(Box::new(cond), Box::new(rhs));
                continue;
            }
            // Elided negated keyword on second conjunct (`that creature has haste and ~ doesn't`)
            if let ConditionExpr::HasKeyword { keyword, .. } = &cond {
                let kw = *keyword;
                let kcp = ts.checkpoint();
                if let Ok(subj2) = try_parse(ts, parse_subject_ref)
                    && ts.eat_any_word(&["doesn't", "don't"])
                    && at_cond_boundary(ts)
                {
                    cond = ConditionExpr::And(
                        Box::new(cond),
                        Box::new(not_cond(ConditionExpr::HasKeyword {
                            subject: Box::new(subj2),
                            keyword: kw,
                        })),
                    );
                    continue;
                }
                ts.restore(kcp);
            }
            ts.restore(cp);
            break;
        }
        if ts.eat_word("or") {
            let _ = ts.eat_word("if");
            if let Ok(rhs) = try_parse(ts, parse_condition_atom) {
                cond = ConditionExpr::Or(Box::new(cond), Box::new(rhs));
                continue;
            }
            // Elided subject keyword disjunction (`it's a host or has augment`, `it's an artifact or has flying`)
            let lhs_subj = match &cond {
                ConditionExpr::SubjectMatches { subject, .. }
                | ConditionExpr::HasKeyword { subject, .. } => Some((**subject).clone()),
                _ => None,
            };
            if let Some(subj) = lhs_subj {
                let kcp = ts.checkpoint();
                let neg = ts.eat_any_phrase(&[&["doesn't", "have"], &["don't", "have"]]);
                let pos = !neg && ts.eat_any_word(&["has", "have"]);
                if (pos || neg)
                    && let Ok(kw) = try_parse(ts, crate::v2::keywords::parse_keyword_kind)
                    && at_cond_boundary(ts)
                {
                    let rhs = ConditionExpr::HasKeyword {
                        subject: Box::new(subj),
                        keyword: kw,
                    };
                    let rhs = if neg { not_cond(rhs) } else { rhs };
                    cond = ConditionExpr::Or(Box::new(cond), Box::new(rhs));
                    continue;
                }
                ts.restore(kcp);
            }
            if let Some(rhs) =
                extended_extra::try_parse_elided_or_rhs(ts, extract_condition_player(&cond))
            {
                cond = ConditionExpr::Or(Box::new(cond), Box::new(rhs));
                continue;
            }
            ts.restore(cp);
            break;
        }
        // 3+-way Oxford comma-separated `and` / `or` list: `A, B[, ...], (and|or) [if] C`
        if had_comma {
            let mut mids = Vec::new();
            let mut final_rhs: Option<(ConditionExpr, bool)> = None;
            while let Ok(mid) = try_parse(ts, parse_condition_atom) {
                if !ts.eat_comma() {
                    break;
                }
                mids.push(mid);
                let is_and = ts.eat_word("and");
                let is_or = !is_and && ts.eat_word("or");
                if is_and || is_or {
                    let _ = ts.eat_word("if");
                    if let Ok(last) = try_parse(ts, parse_condition_atom)
                        && at_cond_boundary(ts)
                    {
                        final_rhs = Some((last, is_or));
                    }
                    break;
                }
            }
            if let Some((last, is_or)) = final_rhs {
                let combine = |a: ConditionExpr, b: ConditionExpr| {
                    if is_or {
                        ConditionExpr::Or(Box::new(a), Box::new(b))
                    } else {
                        ConditionExpr::And(Box::new(a), Box::new(b))
                    }
                };
                for mid in mids {
                    cond = combine(cond, mid);
                }
                cond = combine(cond, last);
                continue;
            }
        }
        ts.restore(cp);
        break;
    }
    Ok(cond)
}

fn parse_condition_atom(ts: &mut TokenStream<'_>) -> PResult<ConditionExpr> {
    // Turn / cast / kicker checks
    const TURN_FLAGS: &[(&[&str], ConditionFlag, bool)] = &[
        (
            &[
                "it's", "the", "first", "combat", "phase", "of", "the", "turn",
            ],
            ConditionFlag::IsFirstCombatPhase,
            false,
        ),
        (
            &[
                "it's", "the", "first", "combat", "phase", "of", "your", "turn",
            ],
            ConditionFlag::IsFirstCombatPhase,
            false,
        ),
        (
            &["it's", "the", "first", "end", "step", "of", "the", "turn"],
            ConditionFlag::IsFirstEndStepOfTurn,
            false,
        ),
        (
            &["it's", "your", "combat", "phase"],
            ConditionFlag::IsYourCombatPhase,
            false,
        ),
        (
            &["it's", "a", "combat", "phase"],
            ConditionFlag::IsCombatPhase,
            false,
        ),
        (
            &["it's", "a", "main", "phase"],
            ConditionFlag::IsMainPhase,
            false,
        ),
        (&["it's", "your", "turn"], ConditionFlag::IsYourTurn, false),
        (
            &["it's", "their", "turn"],
            ConditionFlag::IsTheirTurn,
            false,
        ),
        (
            &["it's", "that", "player's", "turn"],
            ConditionFlag::IsTheirTurn,
            false,
        ),
        (
            &["it's", "that", "opponent's", "turn"],
            ConditionFlag::IsTheirTurn,
            false,
        ),
        (&["it's", "night"], ConditionFlag::IsNight, false),
        (&["it's", "day"], ConditionFlag::IsDay, false),
        (&["it's", "not", "night"], ConditionFlag::IsNight, true),
        (&["it", "isn't", "night"], ConditionFlag::IsNight, true),
        (&["it's", "not", "day"], ConditionFlag::IsDay, true),
        (&["it", "isn't", "day"], ConditionFlag::IsDay, true),
        (
            &["it's", "not", "your", "turn"],
            ConditionFlag::IsYourTurn,
            true,
        ),
        (
            &["it's", "not", "their", "turn"],
            ConditionFlag::IsNotTheirTurn,
            false,
        ),
        (
            &["it", "isn't", "their", "turn"],
            ConditionFlag::IsNotTheirTurn,
            false,
        ),
        (
            &["it's", "not", "that", "player's", "turn"],
            ConditionFlag::IsNotTheirTurn,
            false,
        ),
        (
            &["it", "isn't", "that", "player's", "turn"],
            ConditionFlag::IsNotTheirTurn,
            false,
        ),
        (
            &["it's", "not", "that", "opponent's", "turn"],
            ConditionFlag::IsNotTheirTurn,
            false,
        ),
        (
            &["it", "isn't", "that", "opponent's", "turn"],
            ConditionFlag::IsNotTheirTurn,
            false,
        ),
    ];
    for &(phrase, flag, neg) in TURN_FLAGS {
        if ts.eat_phrase(phrase) {
            let base = ConditionExpr::Flag(flag);
            return Ok(if neg { not_cond(base) } else { base });
        }
    }
    // `it had [a/an/one or more] [<kind>] counter(s) on it`
    {
        let hcp = ts.checkpoint();
        if (ts.eat_word("it") || ts.eat_tilde())
            && ts.eat_word("had")
            && ts.eat_any_phrase(&[&["one", "or", "more"], &["a"], &["an"]])
            && let Some(kind) = eat_optional_counter_kind(ts)
            && ts.eat_phrase(&["on", "it"])
        {
            return Ok(cmp_cond(
                ValueExpr::CounterCount {
                    subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::It)),
                    kind,
                },
                CompareOp::Ge,
                ValueExpr::Const(1),
            ));
        }
        ts.restore(hcp);
    }
    // `a/an <flt> is on the battlefield`
    {
        let bf_cp = ts.checkpoint();
        if ts.eat_any_word(&["a", "an"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["is", "on", "the", "battlefield"])
        {
            return Ok(ConditionExpr::Controls {
                player: PlayerRef::EachPlayer,
                filter: Box::new(flt),
                min_count: 1,
            });
        }
        ts.restore(bf_cp);
    }
    // `~ isn't on the battlefield`
    {
        let bcp = ts.checkpoint();
        if (ts.eat_tilde() || ts.eat_word("it"))
            && ts.eat_phrase(&["isn't", "on", "the", "battlefield"])
        {
            return Ok(ConditionExpr::SubjectMatches {
                subject: Box::new(SubjectRef::SelfObject),
                filter: Box::new(ObjectFilter {
                    flags: FilterFlags::NOT_ON_BATTLEFIELD,
                    ..Default::default()
                }),
            });
        }
        ts.restore(bcp);
    }
    // `defending player is poisoned / the monarch`
    if ts.eat_phrase(&["defending", "player", "is", "poisoned"]) {
        return Ok(player_check(
            PlayerRef::DefendingPlayer,
            PlayerConditionKind::Poisoned,
        ));
    }
    if ts.eat_phrase(&["defending", "player", "is", "the", "monarch"]) {
        return Ok(player_check(
            PlayerRef::DefendingPlayer,
            PlayerConditionKind::IsMonarch,
        ));
    }
    // `a library has <N> or fewer cards in it`
    {
        let lcp = ts.checkpoint();
        if ts.eat_phrase(&["a", "library", "has"])
            && let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["or", "fewer", "cards", "in", "it"])
        {
            return Ok(ConditionExpr::LibraryHasAtMost {
                count: u16::try_from(n.max(0)).unwrap_or(u16::MAX),
            });
        }
        ts.restore(lcp);
    }
    // `excess damage was dealt [to <subj>] this way`
    {
        let ecp = ts.checkpoint();
        if ts.eat_phrase(&["excess", "damage", "was", "dealt"]) {
            let ok = if ts.eat_word("to") {
                try_parse(ts, parse_subject_ref).is_ok()
            } else {
                true
            };
            if ok && ts.eat_phrase(&["this", "way"]) {
                return Ok(ConditionExpr::DealtExcessDamageThisWay);
            }
        }
        ts.restore(ecp);
    }
    // Composable multi-part conditions
    {
        let wcp = ts.checkpoint();
        // `<player> (have|has) any <counter> counter(s)` (`Radiation`)
        if let Ok(player) = try_parse(ts, parse_player_ref)
            && ts.eat_any_word(&["have", "has"])
            && ts.eat_word("any")
            && let Some(counter) = eat_optional_counter_kind(ts)
        {
            return Ok(ConditionExpr::PlayerHasCounters {
                player,
                kind: counter,
                min_count: 1,
            });
        }
        ts.restore(wcp);
        // `~ is exiled` (`Q, Stacking the Deck`) -- never shadow `~ is exiled with ...`!
        if ts.eat_tilde()
            && ts.eat_phrase(&["is", "exiled"])
            && !ts
                .peek_word()
                .is_some_and(|w| w.eq_ignore_ascii_case("with"))
        {
            return Ok(ConditionExpr::SubjectMatches {
                subject: Box::new(SubjectRef::SelfObject),
                filter: Box::new(ObjectFilter {
                    zones: vec![ZoneRef {
                        zone: ZoneKind::Exile,
                        owner: ZoneOwner::Default,
                    }],
                    ..Default::default()
                }),
            });
        }
        ts.restore(wcp);
        // `you've been dealt <N> or more damage this turn` (`Nothing Can Stop Me Now`)
        if ts.eat_phrase(&["you've", "been", "dealt"])
            && let Some(n) = ts.next_number(true)
            && ts.eat_phrase(&["or", "more", "damage", "this", "turn"])
        {
            return Ok(ConditionExpr::Compare {
                lhs: Box::new(ValueExpr::DamageDealtToPlayerThisTurn(PlayerRef::You)),
                op: CompareOp::Ge,
                rhs: Box::new(ValueExpr::Const(n)),
            });
        }
        ts.restore(wcp);
    }
    {
        let fcp = ts.checkpoint();
        if (ts.eat_tilde() || ts.eat_word("it")) && ts.eat_word("was") {
            if ts.eat_word("foretold") {
                return Ok(ConditionExpr::EventCheck(EventCheckKind::KeywordCostPaid(
                    KeywordKind::Foretell,
                )));
            }
            if ts.eat_any_phrase(&[
                &["cast", "from", "anywhere", "other", "than", "your", "hand"],
                &[
                    "cast", "from", "anywhere", "other", "than", "its", "owner's", "hand",
                ],
            ]) {
                return Ok(not_cond(ConditionExpr::Flag(
                    ConditionFlag::WasCastFromHand,
                )));
            }
        }
        ts.restore(fcp);
    }
    if let Some(top_cond) = try_parse_top_card_condition(ts) {
        return Ok(top_cond);
    }
    {
        let lcp = ts.checkpoint();
        if ts.eat_phrase(&["your", "life", "total", "is"])
            && let Some(op) = eat_prefix_cmp_op(ts, false, false)
        {
            if matches!(op, CompareOp::Le | CompareOp::Lt)
                && ts.eat_word("half")
                && ts.eat_phrase(&["your", "starting", "life", "total"])
            {
                let kind = if op == CompareOp::Lt {
                    PlayerConditionKind::LifeLessThanHalfStarting
                } else {
                    PlayerConditionKind::LifeAtMostHalfStarting
                };
                return Ok(player_check(PlayerRef::You, kind));
            }
            if ts.eat_phrase(&["your", "starting", "life", "total"]) {
                let base = match op {
                    CompareOp::Ge => Some((0, false)),
                    CompareOp::Gt => Some((1, false)),
                    CompareOp::Lt => Some((0, true)),
                    CompareOp::Le | CompareOp::Eq => None,
                };
                if let Some((margin, neg)) = base {
                    let cond = player_check(
                        PlayerRef::You,
                        PlayerConditionKind::LifeAboveStarting { margin },
                    );
                    return Ok(if neg { not_cond(cond) } else { cond });
                }
            }
        }
        ts.restore(lcp);
        if let Ok(p) = try_parse(ts, parse_player_ref)
            && ts.eat_any_word(&["has", "have"])
            && let Some(op) = eat_prefix_cmp_op(ts, false, false)
            && matches!(op, CompareOp::Le | CompareOp::Lt)
            && ts.eat_word("half")
            && ts.eat_any_phrase(&[
                &["their", "starting", "life", "total"],
                &["your", "starting", "life", "total"],
            ])
        {
            let kind = if op == CompareOp::Lt {
                PlayerConditionKind::LifeLessThanHalfStarting
            } else {
                PlayerConditionKind::LifeAtMostHalfStarting
            };
            return Ok(player_check(p, kind));
        }
        ts.restore(lcp);
    }
    {
        let hcp = ts.checkpoint();
        if let Ok(player) = try_parse(ts, parse_player_ref)
            && ts.eat_phrase(&["has", "more", "cards", "in", "hand", "than", "you"])
        {
            return Ok(cmp_cond(
                player_stat_val(player, PlayerStatKind::CardsInHand),
                CompareOp::Gt,
                player_stat_val(PlayerRef::You, PlayerStatKind::CardsInHand),
            ));
        }
        ts.restore(hcp);
    }
    {
        let icp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["it", "isn't", "attacking", "or", "blocking"],
            &["it's", "not", "attacking", "or", "blocking"],
        ]) {
            return Ok(not_cond(ConditionExpr::Or(
                Box::new(ConditionExpr::SubjectState {
                    subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::It)),
                    state: ObjectStateKind::Attacking,
                }),
                Box::new(ConditionExpr::SubjectState {
                    subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::It)),
                    state: ObjectStateKind::Blocking,
                }),
            )));
        }
        if let Ok(subj) = try_parse(ts, parse_subject_ref) {
            if ts.eat_word("is")
                && let Some((p, t)) = ts.next_base_pt()
            {
                return Ok(ConditionExpr::And(
                    Box::new(cmp_cond(
                        obj_stat_val(subj.clone(), StatKind::Power),
                        CompareOp::Eq,
                        ValueExpr::Const(p),
                    )),
                    Box::new(cmp_cond(
                        obj_stat_val(subj, StatKind::Toughness),
                        CompareOp::Eq,
                        ValueExpr::Const(t),
                    )),
                ));
            }
            if ts.eat_phrase(&["has", "greater", "power", "than"])
                && let Ok(other) = try_parse(ts, parse_subject_ref)
            {
                return Ok(ConditionExpr::HasGreaterStatThan {
                    subject: Box::new(subj),
                    other: Box::new(other),
                    stat: Some(StatKind::Power),
                });
            }
        }
        ts.restore(icp);
    }
    const YOU_HAVE_FLAGS: &[(&[&str], ConditionFlag)] = &[
        (
            &["you", "have", "the", "city's", "blessing"],
            ConditionFlag::HasCitysBlessing,
        ),
        (
            &["you", "have", "the", "initiative"],
            ConditionFlag::HasInitiative,
        ),
        (
            &["you", "have", "an", "enduring", "story"],
            ConditionFlag::HasEnduringStory,
        ),
    ];
    if let Some(flag) = eat_table(ts, YOU_HAVE_FLAGS) {
        return Ok(ConditionExpr::Flag(flag));
    }
    if ts.eat_phrase(&["you", "don't", "have", "the", "city's", "blessing"]) {
        return Ok(not_cond(ConditionExpr::Flag(
            ConditionFlag::HasCitysBlessing,
        )));
    }
    if ts.eat_any_phrase(&[
        &["you", "didn't", "go", "first", "this", "game"],
        &["you", "weren't", "the", "starting", "player"],
    ]) {
        return Ok(not_cond(ConditionExpr::Flag(
            ConditionFlag::WasStartingPlayer,
        )));
    }
    if ts.eat_any_phrase(&[
        &["you", "went", "first", "this", "game"],
        &["you", "were", "the", "starting", "player"],
    ]) {
        return Ok(ConditionExpr::Flag(ConditionFlag::WasStartingPlayer));
    }
    // `the total of those results is equal to any other total <player> have rolled this turn for this ability`
    {
        let rcp = ts.checkpoint();
        if ts.eat_phrase(&["the", "total", "of", "those", "results"])
            && ts.eat_word("is")
            && matches!(eat_prefix_cmp_op(ts, true, false), Some(CompareOp::Eq))
            && ts.eat_phrase(&["any", "other", "total"])
            && try_parse(ts, parse_player_ref).is_ok()
            && ts.eat_phrase(&["have", "rolled", "this", "turn", "for", "this", "ability"])
        {
            return Ok(ConditionExpr::Flag(
                ConditionFlag::DieRollTotalMatchesEarlierRollThisTurn,
            ));
        }
        ts.restore(rcp);
    }
    // Commander Bounty variant (`OTJ`): `<bounty target as the turn began> was dealt combat damage this turn`
    {
        let bcp = ts.checkpoint();
        let bounty_target = if ts.eat_phrase(&["the", "nearest", "opponent", "to", "your"]) {
            let dir = if ts.eat_word("left") {
                Some(crate::v2::ir::BountyTargetKind::NearestOpponentLeft)
            } else if ts.eat_word("right") {
                Some(crate::v2::ir::BountyTargetKind::NearestOpponentRight)
            } else {
                None
            };
            dir.filter(|_| ts.eat_phrase(&["as", "the", "turn", "began"]))
        } else if ts.eat_phrase(&["the", "player", "with", "the", "most"]) {
            let metric =
                if ts.eat_word("life") && ts.eat_phrase(&["or", "tied", "for", "most", "life"]) {
                    Some(crate::v2::ir::BountyTargetKind::MostLifeOrTied)
                } else if ts.eat_phrase(&["cards", "in", "hand"])
                    && ts.eat_phrase(&["or", "tied", "for", "most", "cards"])
                {
                    Some(crate::v2::ir::BountyTargetKind::MostCardsInHandOrTied)
                } else {
                    None
                };
            metric.filter(|_| ts.eat_phrase(&["as", "the", "turn", "began"]))
        } else {
            None
        };
        if let Some(target) = bounty_target
            && ts.eat_phrase(&["was", "dealt", "combat", "damage", "this", "turn"])
        {
            return Ok(ConditionExpr::BountyTargetDealtCombatDamageThisTurn(target));
        }
        ts.restore(bcp);
    }
    {
        let acp = ts.checkpoint();
        if ts.eat_any_word(&["a", "an"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && !flt.is_empty()
        {
            let saw_you_ctrl = ts.eat_phrase(&["you", "controlled"])
                || flt.controller == Some(crate::ast::ControllerRelation::You);
            if saw_you_ctrl && ts.eat_phrase(&["attacked", "alone", "this", "turn"]) {
                return Ok(ConditionExpr::ControlledCreatureAttackedAloneThisTurn {
                    player: PlayerRef::You,
                    filter: Box::new(flt),
                });
            }
        }
        ts.restore(acp);
    }
    // `<subj>'s art is by <Artist Name>` (`Very Cryptic Command`: `If that card's art is by Wayne England`)
    {
        let acp = ts.checkpoint();
        let subj = if ts.eat_phrase(&["that", "card's", "art", "is", "by"]) {
            Some(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::ThatCard))
        } else if ts.eat_phrase(&["its", "art", "is", "by"]) {
            Some(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It))
        } else {
            None
        };
        if let Some(subj) = subj {
            let mut parts = Vec::new();
            while parts.len() < 5 {
                if let Some(w) = ts.peek_word()
                    && w.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                {
                    parts.push(w.to_string());
                    ts.next_tok();
                } else {
                    break;
                }
            }
            if !parts.is_empty() {
                return Ok(ConditionExpr::ObjectArtBy {
                    subject: Box::new(subj),
                    artist: crate::v2::ir::ArtistSpec::Named(parts.join(" ")),
                });
            }
        }
        ts.restore(acp);
    }
    // `<subj> has a/an <Faction Name> watermark` (`S.N.E.A.K. Dispatcher`: `If it has an Agents of S.N.E.A.K. watermark`)
    {
        let wcp = ts.checkpoint();
        if let Ok(subj) = try_parse(ts, parse_subject_ref)
            && ts.eat_word("has")
            && ts.eat_any_word(&["a", "an"])
        {
            if ts.eat_word("watermark") {
                return Ok(ConditionExpr::ObjectHasWatermark {
                    subject: Box::new(subj),
                    watermark: crate::v2::ir::WatermarkSpec::Any,
                });
            }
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
            if !parts.is_empty() && ts.eat_word("watermark") {
                return Ok(ConditionExpr::ObjectHasWatermark {
                    subject: Box::new(subj),
                    watermark: crate::v2::ir::WatermarkSpec::Named(parts.join(" ")),
                });
            }
        }
        ts.restore(wcp);
    }
    // `<player> control(s) <val> different creatures from the above list` (`Auspicious Aquarium`)
    {
        let ccp = ts.checkpoint();
        if let Ok(player) = try_parse(ts, parse_player_ref)
            && ts.eat_any_word(&["control", "controls"])
            && let Ok(count) = try_parse(ts, parse_value_expr)
            && ts.eat_phrase(&["different", "creatures", "from", "the", "above", "list"])
        {
            return Ok(ConditionExpr::ControlDistinctCreaturesFromList { player, count });
        }
        ts.restore(ccp);
    }
    {
        let hcp = ts.checkpoint();
        if ts.eat_phrase(&[
            "you", "have", "more", "cards", "in", "hand", "than", "each", "opponent",
        ]) {
            return Ok(cmp_cond(
                player_stat_val(PlayerRef::You, PlayerStatKind::CardsInHand),
                CompareOp::Gt,
                player_stat_val(PlayerRef::EachOpponent, PlayerStatKind::CardsInHand),
            ));
        }
        if ts.eat_phrase(&["you", "have", "fewer", "than"])
            && let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["cards", "in", "hand"])
        {
            return Ok(cmp_cond(
                player_stat_val(PlayerRef::You, PlayerStatKind::CardsInHand),
                CompareOp::Lt,
                ValueExpr::Const(n),
            ));
        }
        if ts.eat_phrase(&["you", "have", "exactly"])
            && let Some(n1) = ts.next_number(false)
        {
            let n2 = if ts.eat_word("or") {
                ts.next_number(false)
            } else {
                None
            };
            if ts.eat_any_phrase(&[&["cards", "in", "hand"], &["card", "in", "hand"]]) {
                let c1 = cmp_cond(
                    player_stat_val(PlayerRef::You, PlayerStatKind::CardsInHand),
                    CompareOp::Eq,
                    ValueExpr::Const(n1),
                );
                if let Some(m) = n2 {
                    let c2 = cmp_cond(
                        player_stat_val(PlayerRef::You, PlayerStatKind::CardsInHand),
                        CompareOp::Eq,
                        ValueExpr::Const(m),
                    );
                    return Ok(ConditionExpr::Or(Box::new(c1), Box::new(c2)));
                }
                return Ok(c1);
            }
        }
        ts.restore(hcp);
    }
    {
        let pcp = ts.checkpoint();
        if ts.eat_word("you")
            && ts.eat_any_word(&["haven't", "didn't"])
            && ts.eat_any_word(&["cast", "played"])
            && let Some(anaphora) = if ts.eat_any_phrase(&[&["the", "card"], &["that", "card"]]) {
                Some(AnaphoraRef::ThatCard)
            } else if ts.eat_phrase(&["that", "spell"]) {
                Some(AnaphoraRef::ThatSpell)
            } else if ts.eat_word("it") {
                Some(AnaphoraRef::It)
            } else if ts.eat_word("them") {
                Some(AnaphoraRef::Them)
            } else {
                None
            }
            && at_cond_boundary(ts)
        {
            return Ok(not_cond(ConditionExpr::SubjectCheck {
                subject: Box::new(SubjectRef::Anaphora(anaphora)),
                kind: SubjectConditionKind::WasCast,
            }));
        }
        ts.restore(pcp);
        if let Ok(player) = try_parse(ts, parse_player_ref)
            && player != PlayerRef::You
            && ts.eat_any_word(&["hasn't", "haven't", "didn't", "doesn't", "don't"])
            && let Some(land_allowed) = if ts.eat_any_word(&["played", "play"]) {
                Some(true)
            } else if ts.eat_word("cast") {
                Some(false)
            } else {
                None
            }
            && ts.eat_any_phrase(&[&["the", "card"], &["that", "card"], &["it"], &["them"]])
        {
            let _ = ts.eat_phrase(&["this", "way"]);
            if at_cond_boundary(ts) {
                return Ok(not_cond(player_check(
                    player,
                    PlayerConditionKind::PlayedOrCastThisWay { land_allowed },
                )));
            }
        }
        ts.restore(pcp);
        if ts.eat_phrase(&["that", "creature's", "power", "is"]) {
            if ts.eat_phrase(&["greater", "than"])
                && let Ok(other) = try_parse(ts, parse_subject_ref)
            {
                let _ = ts.eat_word("'s");
                let _ = ts.eat_any_word(&["power", "toughness"]);
                return Ok(ConditionExpr::HasGreaterStatThan {
                    subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::ThatCreature)),
                    other: Box::new(other),
                    stat: Some(StatKind::Power),
                });
            }
            if let Ok(rhs) = try_parse(ts, parse_value_expr) {
                let op = eat_suffix_cmp_op(ts, false, false);
                return Ok(cmp_cond(
                    obj_stat_val(
                        SubjectRef::Anaphora(AnaphoraRef::ThatCreature),
                        StatKind::Power,
                    ),
                    op,
                    rhs,
                ));
            }
        }
        ts.restore(pcp);
        if ts.eat_phrase(&[
            "that", "creature", "wasn't", "dealt", "damage", "this", "turn",
        ]) {
            return Ok(not_cond(ConditionExpr::SubjectCheck {
                subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::ThatCreature)),
                kind: SubjectConditionKind::DealtDamageThisTurn {
                    combat_only: false,
                    to_opponent_only: false,
                },
            }));
        }
        ts.restore(pcp);
        if let Ok(flt) = try_parse(ts, parse_object_filter) {
            const FLT_THIS_WAY: &[(&[&str], PriorActionKind)] = &[
                (
                    &["is", "dealt", "damage", "this", "way"],
                    PriorActionKind::DealtDamageThisWay,
                ),
                (
                    &["was", "dealt", "damage", "this", "way"],
                    PriorActionKind::DealtDamageThisWay,
                ),
                (
                    &["is", "put", "into", "exile", "this", "way"],
                    PriorActionKind::ExiledThisWay,
                ),
            ];
            if let Some(action) = eat_table(ts, FLT_THIS_WAY) {
                return Ok(ConditionExpr::PriorActionMatched {
                    action,
                    filter: Box::new(flt),
                });
            }
        }
        ts.restore(pcp);
        if ts.eat_phrase(&[
            "you", "cast", "it", "from", "anywhere", "other", "than", "your", "hand",
        ]) {
            let it = SubjectRef::Anaphora(AnaphoraRef::It);
            return Ok(ConditionExpr::And(
                Box::new(ConditionExpr::SubjectCheck {
                    subject: Box::new(it.clone()),
                    kind: SubjectConditionKind::WasCast,
                }),
                Box::new(not_cond(ConditionExpr::CastFromZone {
                    subject: Box::new(it),
                    zone: ZoneRef {
                        zone: ZoneKind::Hand,
                        owner: ZoneOwner::You,
                    },
                })),
            ));
        }
        ts.restore(pcp);
        if ts.eat_any_phrase(&[&["it's", "attacking"], &["it", "is", "attacking"]])
            && let Ok(p) = try_parse(ts, parse_player_ref)
        {
            let ocp = ts.checkpoint();
            if ts.eat_any_word(&["or", "and/or"])
                && let Ok(flt) = try_parse(ts, parse_object_filter)
                && at_cond_boundary(ts)
            {
                return Ok(ConditionExpr::SubjectMatches {
                    subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::It)),
                    filter: Box::new(ObjectFilter {
                        combat: Some(CombatState::Attacking),
                        predicates: vec![FilterPredicate::AttackingTarget(Box::new(
                            SubjectRef::Compound(vec![
                                SubjectRef::Player(p),
                                SubjectRef::Group(Box::new(flt)),
                            ]),
                        ))],
                        ..Default::default()
                    }),
                });
            }
            ts.restore(ocp);
            return Ok(ConditionExpr::SubjectMatches {
                subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::It)),
                filter: Box::new(ObjectFilter {
                    combat: Some(CombatState::Attacking),
                    predicates: vec![FilterPredicate::AttackedPlayerThisTurn(p)],
                    ..Default::default()
                }),
            });
        }
        ts.restore(pcp);
        if ts.eat_phrase(&["you", "cast"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["this", "way"])
        {
            return Ok(ConditionExpr::PriorActionMatched {
                action: PriorActionKind::CastThisWay,
                filter: Box::new(flt),
            });
        }
        ts.restore(pcp);
        if ts.eat_any_phrase(&[&["you", "discard"], &["you", "discarded"]])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["this", "way"])
        {
            return Ok(ConditionExpr::PriorActionMatched {
                action: PriorActionKind::DiscardedThisWay,
                filter: Box::new(flt),
            });
        }
        ts.restore(pcp);
        if ts.eat_word("damage") {
            let src_flt = if ts.eat_word("from") {
                try_parse(ts, parse_object_filter).ok()
            } else {
                None
            };
            if ts.eat_phrase(&["is", "prevented", "this", "way"]) {
                return Ok(ConditionExpr::PriorActionMatched {
                    action: PriorActionKind::DamagePreventedThisWay,
                    filter: Box::new(src_flt.unwrap_or_default()),
                });
            }
        }
        ts.restore(pcp);
        if let Ok(player) = try_parse(ts, parse_player_ref)
            && ts.eat_any_phrase(&[
                &["didn't", "cast"],
                &["haven't", "cast"],
                &["hasn't", "cast"],
            ])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["this", "turn"])
        {
            return Ok(not_cond(ConditionExpr::PlayerTurnEvent {
                player,
                event: TurnEventKind::SpellCast,
                filter: Some(Box::new(flt)),
                min_count: 1,
            }));
        }
        ts.restore(pcp);
    }
    {
        let lcp = ts.checkpoint();
        if ts.eat_phrase(&["you", "have", "at", "least"])
            && let Some(margin) = ts.next_number(false)
            && ts.eat_phrase(&["life", "more", "than", "your", "starting", "life", "total"])
        {
            return Ok(player_check(
                PlayerRef::You,
                PlayerConditionKind::LifeAboveStarting { margin },
            ));
        }
        ts.restore(lcp);
        if ts.eat_phrase(&[
            "an", "opponent", "has", "more", "cards", "in", "hand", "than", "you",
        ]) {
            return Ok(cmp_cond(
                player_stat_val(PlayerRef::AnyOpponent, PlayerStatKind::CardsInHand),
                CompareOp::Gt,
                player_stat_val(PlayerRef::You, PlayerStatKind::CardsInHand),
            ));
        }
        ts.restore(lcp);
        if ts.eat_phrase(&["an", "opponent", "controls", "at", "least"])
            && let Some(margin) = ts.next_number(false)
            && ts.eat_word("more")
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["than", "you"])
        {
            return Ok(ConditionExpr::FilterCheck {
                filter: Box::new(flt),
                kind: FilterConditionKind::OpponentControlsMoreBy,
                value: to_min_u16(margin),
            });
        }
        ts.restore(lcp);
        if ts.eat_phrase(&["mana", "from"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["was", "spent", "to", "cast"])
            && eat_was_cast_target(ts)
        {
            let _ = ts.eat_phrase(&["or", "activate", "it"]);
            return Ok(ConditionExpr::FilterCheck {
                filter: Box::new(flt),
                kind: FilterConditionKind::ManaSpentFrom,
                value: 1,
            });
        }
        ts.restore(lcp);
        // `its / that spell's / that creature's / that card's <stat> is/was <val> [or less|or greater]`
        {
            const POSS_SUBJS: &[(&[&str], AnaphoraRef)] = &[
                (&["its"], AnaphoraRef::It),
                (&["that", "spell's"], AnaphoraRef::ThatSpell),
                (&["that", "creature's"], AnaphoraRef::ThatCreature),
                (&["that", "card's"], AnaphoraRef::ThatCard),
                (&["that", "permanent's"], AnaphoraRef::ThatPermanent),
            ];
            if let Some(anaph) = eat_table(ts, POSS_SUBJS)
                && let Some(stat) = eat_stat_kind(ts)
                && ts.eat_any_word(&["was", "is"])
                && let Ok(val) = try_parse(ts, parse_value_expr)
            {
                let op = eat_suffix_cmp_op(ts, true, false);
                return Ok(cmp_cond(
                    obj_stat_val(SubjectRef::Anaphora(anaph), stat),
                    op,
                    val,
                ));
            }
        }
        ts.restore(lcp);
        // `you don't/didn't cast/play that card this way`
        if ts.eat_any_phrase(&[
            &["you", "don't", "cast"],
            &["you", "didn't", "cast"],
            &["you", "don't", "play"],
            &["you", "didn't", "play"],
        ]) && ts.eat_any_phrase(&[
            &["that", "card", "this", "way"],
            &["it", "this", "way"],
            &["a", "card", "this", "way"],
        ]) {
            return Ok(not_cond(prior_event(PriorActionKind::CastThisWay)));
        }
        ts.restore(lcp);
        // `you revealed <flt> but didn't put it onto the battlefield` (`The Maelstrom`, etc.)
        if ts.eat_phrase(&["you", "revealed"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && !flt.is_empty()
            && ts.eat_phrase(&["but", "didn't", "put", "it", "onto", "the", "battlefield"])
        {
            return Ok(ConditionExpr::And(
                Box::new(ConditionExpr::PriorActionMatched {
                    action: PriorActionKind::RevealedThisWay,
                    filter: Box::new(flt),
                }),
                Box::new(ConditionExpr::Flag(
                    ConditionFlag::NotPutOntoBattlefieldWithThisAbility,
                )),
            ));
        }
        ts.restore(lcp);
        // `you sacrificed/exiled/discarded/returned <flt> this way`
        const YOU_PRIOR_ACTS: &[(&[&str], PriorActionKind)] = &[
            (&["sacrificed"], PriorActionKind::SacrificedThisWay),
            (&["exiled"], PriorActionKind::ExiledThisWay),
            (&["discarded"], PriorActionKind::DiscardedThisWay),
            (&["returned"], PriorActionKind::ReturnedThisWay),
            (&["return"], PriorActionKind::ReturnedThisWay),
        ];
        if ts.eat_word("you")
            && let Some(action) = eat_table(ts, YOU_PRIOR_ACTS)
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["this", "way"])
        {
            return Ok(ConditionExpr::PriorActionMatched {
                action,
                filter: Box::new(flt),
            });
        }
        ts.restore(lcp);
        if ts.eat_phrase(&["there", "are", "cards", "exiled", "with"])
            && (ts.eat_word("it") || ts.eat_tilde())
        {
            return Ok(ConditionExpr::Flag(ConditionFlag::CardsExiledWithSelf));
        }
        ts.restore(lcp);
        if ts.eat_phrase(&["there", "are"])
            && let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["or", "more", "counters", "among"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
        {
            return Ok(ConditionExpr::FilterCheck {
                filter: Box::new(flt),
                kind: FilterConditionKind::CountersAmong,
                value: to_min_u16(n),
            });
        }
        ts.restore(lcp);
        if ts.eat_phrase(&["no", "cards", "are", "in"])
            && let Ok(zone) = try_parse(ts, parse_zone_ref)
        {
            return Ok(ConditionExpr::ZoneMetric {
                zone,
                kind: ZoneMetricKind::IsEmpty,
                min_count: 0,
            });
        }
        ts.restore(lcp);
        if ts.eat_phrase(&["no", "creatures", "attacked", "this", "turn"]) {
            return Ok(ConditionExpr::Flag(
                ConditionFlag::NoCreaturesAttackedThisTurn,
            ));
        }
        ts.restore(lcp);
        if ts.eat_phrase(&[
            "no",
            "permanents",
            "left",
            "the",
            "battlefield",
            "this",
            "turn",
        ]) {
            return Ok(not_cond(ConditionExpr::Flag(
                ConditionFlag::PermanentLeftThisTurn,
            )));
        }
        ts.restore(lcp);
        if ts.eat_phrase(&["no", "opponent", "has", "more", "life", "than"])
            && let Ok(p) = try_parse(ts, parse_player_ref)
        {
            return Ok(player_check(
                p,
                PlayerConditionKind::NoOpponentHasMoreLifeThan,
            ));
        }
        ts.restore(lcp);
        if ts.eat_phrase(&["no", "creatures", "are", "on", "the", "battlefield"]) {
            return Ok(ConditionExpr::Flag(ConditionFlag::NoCreaturesOnBattlefield));
        }
        ts.restore(lcp);
        if ts.eat_phrase(&["no", "other", "creatures", "are", "attacking"])
            && let Ok(p) = try_parse(ts, parse_player_ref)
        {
            return Ok(player_check(
                p,
                PlayerConditionKind::NoOtherCreaturesAttacking,
            ));
        }
        ts.restore(lcp);
        if ts.eat_phrase(&["no", "other", "creature", "has", "greater", "power"]) {
            return Ok(ConditionExpr::Flag(
                ConditionFlag::NoOtherCreatureHasGreaterPower,
            ));
        }
        ts.restore(lcp);
        const YOU_DIDNT_CHECKS: &[(&[&str], PlayerConditionKind)] = &[
            (
                &[
                    "you", "didn't", "attack", "with", "a", "creature", "this", "turn",
                ],
                PlayerConditionKind::AttackedThisTurn,
            ),
            (
                &["you", "didn't", "play", "a", "land", "this", "turn"],
                PlayerConditionKind::PlayedLandThisTurn,
            ),
            (
                &[
                    "you", "didn't", "play", "a", "card", "from", "exile", "this", "turn",
                ],
                PlayerConditionKind::PlayedFromExileThisTurn,
            ),
            (
                &["you", "didn't", "lose", "life", "this", "turn"],
                PlayerConditionKind::LostLifeThisTurn,
            ),
        ];
        if let Some(kind) = eat_table(ts, YOU_DIDNT_CHECKS) {
            return Ok(not_cond(player_check(PlayerRef::You, kind)));
        }
        ts.restore(lcp);
        if ts.eat_phrase(&["it's", "a", "spell", "with", "lesser", "mana", "value"]) {
            return Ok(ConditionExpr::Flag(ConditionFlag::LesserManaValueSpell));
        }
        ts.restore(lcp);
        // `~'s / its <keyword> cost was paid` / `<subj> was cast for its <keyword> cost`
        if ((ts.eat_tilde() && ts.eat_word("'s")) || ts.eat_word("its"))
            && let Ok(kw) = try_parse(ts, parse_keyword_kind)
            && ts.eat_phrase(&["cost", "was", "paid"])
        {
            return Ok(ConditionExpr::EventCheck(EventCheckKind::KeywordCostPaid(
                kw,
            )));
        }
        ts.restore(lcp);
        if (ts.eat_tilde()
            || ts.eat_any_phrase(&[&["that", "creature"], &["this", "spell"], &["it"]]))
            && ts.eat_any_phrase(&[&["was", "cast", "for", "its"], &["was", "cast", "using"]])
            && let Ok(kw) = try_parse(ts, parse_keyword_kind)
        {
            let _ = ts.eat_word("cost");
            return Ok(ConditionExpr::EventCheck(EventCheckKind::KeywordCostPaid(
                kw,
            )));
        }
        ts.restore(lcp);
        if ts.eat_any_phrase(&[&["there's", "a"], &["there's", "an"]])
            && let Ok(mut flt) = try_parse(ts, parse_object_filter)
            && let Some(zone) = flt.zones.pop()
        {
            return Ok(ConditionExpr::ZoneHasCount {
                filter: Box::new(flt),
                zone,
                min_count: 1,
            });
        }
        ts.restore(lcp);
        if ts.eat_any_phrase(&[&["you", "sacrificed"], &["you've", "sacrificed"]]) {
            let _ = ts.eat_any_phrase(&[&["one", "or", "more"], &["a"], &["an"]]);
            if let Ok(flt) = try_parse(ts, parse_object_filter)
                && ts.eat_phrase(&["this", "turn"])
            {
                return Ok(ConditionExpr::SacrificedPermanentThisTurn {
                    player: PlayerRef::You,
                    filter: Box::new(flt),
                });
            }
        }
        ts.restore(lcp);
        // `[no | at least <N> | <N> or more | a | an] <flt> (is|are|was|were) attached to <subj>`
        {
            let neg_att = ts.eat_word("no");
            let min_att = if neg_att {
                Some(1u16)
            } else if ts.eat_phrase(&["at", "least"])
                && let Some(n) = ts.next_number(false)
            {
                Some(to_min_u16(n))
            } else if let Some(n) = ts.next_number(false)
                && ts.eat_phrase(&["or", "more"])
            {
                Some(to_min_u16(n))
            } else if ts.eat_any_word(&["a", "an"]) {
                Some(1u16)
            } else {
                None
            };
            if let Some(min_count) = min_att
                && let Ok(flt) = try_parse(ts, parse_object_filter)
                && ts.eat_any_word(&["is", "are", "was", "were"])
                && ts.eat_phrase(&["attached", "to"])
                && let Ok(subj) = try_parse(ts, parse_subject_ref)
            {
                let base = ConditionExpr::AttachedCount {
                    subject: Box::new(subj),
                    filter: Box::new(flt),
                    min_count,
                };
                return Ok(if neg_att { not_cond(base) } else { base });
            }
        }
        ts.restore(lcp);
        if let Some(w) = ts.peek_word()
            && let Some(c) = crate::vocab::lookup_color(&w.to_ascii_lowercase())
        {
            ts.next_word();
            if ts.eat_phrase(&[
                "is",
                "the",
                "most",
                "common",
                "color",
                "among",
                "all",
                "permanents",
            ]) {
                let _ = ts.eat_phrase(&["or", "is", "tied", "for", "most", "common"]);
                return Ok(ConditionExpr::EventCheck(EventCheckKind::MostCommonColor(
                    c,
                )));
            }
        }
        ts.restore(lcp);
        if let Ok(p) = try_parse(ts, parse_player_ref)
            && ts.eat_phrase(&["controls", "the", "most", "creatures"])
        {
            let _ = ts.eat_phrase(&["or", "is", "tied", "for", "the", "most"]);
            return Ok(player_check(p, PlayerConditionKind::ControlsMostCreatures));
        }
        ts.restore(lcp);
        let is_tilde = ts.eat_tilde();
        if (is_tilde || ts.eat_word("it"))
            && ts.eat_phrase(&["attacked", "a", "battle", "this", "turn"])
        {
            return Ok(ConditionExpr::SubjectCheck {
                subject: Box::new(if is_tilde {
                    SubjectRef::SelfObject
                } else {
                    SubjectRef::Anaphora(AnaphoraRef::It)
                }),
                kind: SubjectConditionKind::AttackedBattleThisTurn,
            });
        }
        ts.restore(lcp);
        if ts.eat_phrase(&[
            "an", "instant", "card", "and", "a", "sorcery", "card", "are", "in",
        ]) && let Ok(zone) = try_parse(ts, parse_zone_ref)
        {
            return Ok(ConditionExpr::And(
                Box::new(ConditionExpr::ZoneHasCount {
                    filter: Box::new(ObjectFilter {
                        any_types: CardTypeMask::INSTANT,
                        any_card: true,
                        ..Default::default()
                    }),
                    zone,
                    min_count: 1,
                }),
                Box::new(ConditionExpr::ZoneHasCount {
                    filter: Box::new(ObjectFilter {
                        any_types: CardTypeMask::SORCERY,
                        any_card: true,
                        ..Default::default()
                    }),
                    zone,
                    min_count: 1,
                }),
            ));
        }
        ts.restore(lcp);
        if ts.eat_phrase(&["a", "creature", "died", "this", "turn"]) {
            return Ok(ConditionExpr::PlayerTurnEvent {
                player: PlayerRef::AnyPlayer,
                event: TurnEventKind::CreatureDied,
                filter: None,
                min_count: 1,
            });
        }
        ts.restore(lcp);
    }
    const YOU_PLAYER_CHECKS: &[(&[&str], PlayerConditionKind, bool)] = &[
        (
            &["you've", "been", "attacked", "this", "step"],
            PlayerConditionKind::AttackedThisStep,
            false,
        ),
        (
            &["you", "were", "attacked", "this", "step"],
            PlayerConditionKind::AttackedThisStep,
            false,
        ),
        (
            &["you", "attacked", "this", "turn"],
            PlayerConditionKind::AttackedThisTurn,
            false,
        ),
        (
            &["you're", "the", "monarch"],
            PlayerConditionKind::IsMonarch,
            false,
        ),
        (
            &["you", "are", "the", "monarch"],
            PlayerConditionKind::IsMonarch,
            false,
        ),
        (
            &["you", "have", "a", "full", "party"],
            PlayerConditionKind::HasFullParty,
            false,
        ),
        (
            &["you've", "completed", "a", "dungeon"],
            PlayerConditionKind::CompletedDungeon,
            false,
        ),
        (
            &["you", "have", "completed", "a", "dungeon"],
            PlayerConditionKind::CompletedDungeon,
            false,
        ),
        (
            &["you", "descended", "this", "turn"],
            PlayerConditionKind::DescendedThisTurn,
            false,
        ),
        (
            &["you've", "surveilled", "this", "turn"],
            PlayerConditionKind::SurveilledThisTurn,
            false,
        ),
        (
            &["you", "have", "surveilled", "this", "turn"],
            PlayerConditionKind::SurveilledThisTurn,
            false,
        ),
        (
            &["you", "surveilled", "this", "turn"],
            PlayerConditionKind::SurveilledThisTurn,
            false,
        ),
    ];
    for &(phrase, kind, neg) in YOU_PLAYER_CHECKS {
        if ts.eat_phrase(phrase) {
            let base = player_check(PlayerRef::You, kind);
            return Ok(if neg { not_cond(base) } else { base });
        }
    }
    {
        let hcp = ts.checkpoint();
        if let Ok(player) = try_parse(ts, parse_player_ref)
            && ts.eat_any_word(&["haven't", "hasn't"])
            && ts.eat_phrase(&["cast", "a", "spell", "from"])
            && let Ok(zref) = try_parse(ts, parse_zone_ref)
            && zref.zone == ZoneKind::Hand
            && ts.eat_phrase(&["this", "turn"])
        {
            return Ok(not_cond(player_check(
                player,
                PlayerConditionKind::CastSpellFromHandThisTurn,
            )));
        }
        ts.restore(hcp);
    }
    if ts.eat_any_phrase(&[
        &["you", "control", "your", "commander"],
        &["you", "control", "a", "commander"],
    ]) {
        return Ok(player_check(
            PlayerRef::You,
            PlayerConditionKind::ControlsCommander,
        ));
    }
    if ts.eat_phrase(&["tribute", "wasn't", "paid"]) {
        return Ok(ConditionExpr::Flag(ConditionFlag::TributeNotPaid));
    }
    if ts.eat_phrase(&[
        "two", "or", "more", "players", "have", "lost", "the", "game",
    ]) {
        return Ok(ConditionExpr::EventCheck(EventCheckKind::PlayersLostGame(
            2,
        )));
    }
    // `this is / it's the <ord> [or <ord>] time ...`
    {
        let rcp = ts.checkpoint();
        if let Some(first_cond) = try_parse_first_time_condition(ts) {
            return Ok(first_cond);
        }
        ts.restore(rcp);
        const RES_ORDS: &[(&[&str], u8)] = &[
            (&["first"], 1),
            (&["second"], 2),
            (&["third"], 3),
            (&["fourth"], 4),
            (&["fifth"], 5),
            (&["sixth"], 6),
        ];
        if ts.eat_any_phrase(&[&["this", "is", "the"], &["it's", "the"]])
            && let Some(n1) = eat_table(ts, RES_ORDS)
        {
            let n2 = if ts.eat_word("or") {
                eat_table(ts, RES_ORDS)
            } else {
                None
            };
            if ts.eat_phrase(&["time", "this", "ability", "has", "resolved", "this", "turn"]) {
                let c1 = ConditionExpr::EventCheck(EventCheckKind::ResolutionCountThisTurn(n1));
                if let Some(m) = n2 {
                    let c2 = ConditionExpr::EventCheck(EventCheckKind::ResolutionCountThisTurn(m));
                    return Ok(ConditionExpr::Or(Box::new(c1), Box::new(c2)));
                }
                return Ok(c1);
            }
        }
        ts.restore(rcp);
        if ts.eat_phrase(&["it's", "the"])
            && let Some(n) = eat_table(ts, RES_ORDS)
            && ts.eat_word("time")
            && at_cond_boundary(ts)
        {
            return Ok(ConditionExpr::EventCheck(
                EventCheckKind::ResolutionCountThisTurn(n),
            ));
        }
        ts.restore(rcp);
    }
    {
        let acp = ts.checkpoint();
        if ts.eat_tilde() && ts.eat_phrase(&["'s", "additional", "cost", "was", "paid"]) {
            return Ok(ConditionExpr::Flag(ConditionFlag::AdditionalCostPaid));
        }
        ts.restore(acp);
        if ts.eat_tilde() && ts.eat_phrase(&["was", "cast", "using", "teamwork"]) {
            return Ok(ConditionExpr::Flag(ConditionFlag::CastUsingTeamwork));
        }
        ts.restore(acp);
    }
    {
        let gcp = ts.checkpoint();
        if ts.eat_phrase(&["it", "shares", "a", "creature", "type", "with"])
            && let Ok(other) = try_parse(ts, parse_subject_ref)
        {
            return Ok(ConditionExpr::SharesTypeWith {
                subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::It)),
                other: Box::new(other),
                kind: SharedProperty::CreatureType,
            });
        }
        ts.restore(gcp);
        if ts.eat_phrase(&["it", "has", "greater", "power", "or", "toughness", "than"])
            && let Ok(other) = try_parse(ts, parse_subject_ref)
        {
            return Ok(ConditionExpr::HasGreaterStatThan {
                subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::It)),
                other: Box::new(other),
                stat: None,
            });
        }
        ts.restore(gcp);
    }
    // `there are no [more] <kind> counters on <subj>`
    {
        let ncp = ts.checkpoint();
        if ts.eat_phrase(&["there", "are", "no"]) {
            let _ = ts.eat_word("more");
            if let Ok(kind) = try_parse(ts, parse_counter_kind)
                && ts.eat_any_word(&["counters", "counter"])
                && ts.eat_word("on")
                && let Ok(subject) = try_parse(ts, parse_subject_ref)
            {
                return Ok(cmp_cond(
                    ValueExpr::CounterCount {
                        subject: Box::new(subject),
                        kind,
                    },
                    CompareOp::Eq,
                    ValueExpr::Const(0),
                ));
            }
        }
        ts.restore(ncp);
    }
    {
        let wcp = ts.checkpoint();
        if let Some(coin_cond) = try_parse_coin_flip_condition(ts) {
            return Ok(coin_cond);
        }
        ts.restore(wcp);
    }
    if ts.eat_any_phrase(&[
        &["you", "search", "your", "library", "this", "way"],
        &[
            "that", "player", "searches", "their", "library", "this", "way",
        ],
        &["they", "search", "their", "library", "this", "way"],
    ]) {
        return Ok(prior_event(PriorActionKind::SearchedThisWay));
    }
    if ts.eat_phrase(&["no", "spells", "were", "cast", "last", "turn"]) {
        return Ok(ConditionExpr::EventCheck(
            EventCheckKind::SpellsCastLastTurn {
                op: CompareOp::Eq,
                count: 0,
            },
        ));
    }
    if ts.eat_any_phrase(&[
        &[
            "two", "or", "more", "spells", "were", "cast", "last", "turn",
        ],
        &[
            "a", "player", "cast", "two", "or", "more", "spells", "last", "turn",
        ],
    ]) {
        return Ok(ConditionExpr::EventCheck(
            EventCheckKind::SpellsCastLastTurn {
                op: CompareOp::Ge,
                count: 2,
            },
        ));
    }
    {
        let mcp = ts.checkpoint();
        if ts.eat_phrase(&["at", "least"])
            && let Some(n) = ts.next_number(false)
        {
            let n_u8 = u8::try_from(n.max(1)).unwrap_or(1);
            if ts.eat_phrase(&["colorless", "mana", "was", "spent", "to", "cast"])
                && eat_was_cast_target(ts)
                && (1..=20).contains(&n)
            {
                return Ok(ConditionExpr::EventCheck(EventCheckKind::ManaCostSpent(
                    crate::v2::ir::ManaCost {
                        symbols: vec![crate::v2::ir::ManaSymbol::Colorless; usize::from(n_u8)],
                    },
                )));
            }
            if ts.eat_phrase(&["mana", "of", "the", "same", "color", "was", "spent"])
                && ts.eat_phrase(&["to", "cast"])
                && eat_was_cast_target(ts)
            {
                use crate::ast::ColorMask;
                let colors = [
                    ColorMask::WHITE,
                    ColorMask::BLUE,
                    ColorMask::BLACK,
                    ColorMask::RED,
                    ColorMask::GREEN,
                ];
                let mut iter = colors
                    .into_iter()
                    .map(|color| ConditionExpr::ColoredManaSpent {
                        color,
                        min_count: n_u8,
                    });
                if let Some(first) = iter.next() {
                    let expr = iter.fold(first, |acc, c| {
                        ConditionExpr::Or(Box::new(acc), Box::new(c))
                    });
                    return Ok(expr);
                }
            }
            if let Some(w) = ts.peek_word()
                && let Some(color) = crate::vocab::lookup_color(&w.to_ascii_lowercase())
            {
                ts.next_word();
                if ts.eat_phrase(&["mana", "was", "spent", "to", "cast"]) && eat_was_cast_target(ts)
                {
                    return Ok(ConditionExpr::ColoredManaSpent {
                        color,
                        min_count: n_u8,
                    });
                }
            }
            ts.restore(mcp);
            if ts.eat_phrase(&["at", "least"])
                && let Ok(val) = try_parse(ts, parse_value_expr)
                && ts.eat_phrase(&["mana", "was", "spent", "to", "cast"])
                && eat_was_cast_target(ts)
            {
                return Ok(cmp_cond(ValueExpr::ManaPaidThisWay, CompareOp::Ge, val));
            }
        }
        ts.restore(mcp);
    }
    if ts.eat_phrase(&["no", "mana", "was", "spent", "to", "cast", "it"]) {
        return Ok(ConditionExpr::SubjectCheck {
            subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::It)),
            kind: SubjectConditionKind::NotCastOrNoManaSpent,
        });
    }
    const POISONED_PLAYERS: &[(&[&str], PlayerRef)] = &[
        (
            &["an", "opponent", "is", "poisoned"],
            PlayerRef::AnyOpponent,
        ),
        (&["a", "player", "is", "poisoned"], PlayerRef::AnyPlayer),
        (&["you", "are", "poisoned"], PlayerRef::You),
        (&["you're", "poisoned"], PlayerRef::You),
    ];
    if let Some(player) = eat_table(ts, POISONED_PLAYERS) {
        return Ok(player_check(player, PlayerConditionKind::Poisoned));
    }
    // Revolt: `a [nonland] permanent [you controlled] left the battlefield [under your control] this turn`
    {
        let rcp = ts.checkpoint();
        if ts.eat_word("a") {
            let _ = ts.eat_word("nonland");
            if ts.eat_word("permanent") {
                let _ = ts.eat_phrase(&["you", "controlled"]);
                if ts.eat_phrase(&["left", "the", "battlefield"]) {
                    let _ = ts.eat_phrase(&["under", "your", "control"]);
                    if ts.eat_phrase(&["this", "turn"]) {
                        return Ok(ConditionExpr::Flag(ConditionFlag::PermanentLeftThisTurn));
                    }
                }
            }
        }
        ts.restore(rcp);
    }
    if ts.eat_phrase(&["a", "spell", "was", "warped", "this", "turn"]) {
        return Ok(ConditionExpr::Flag(ConditionFlag::SpellWarpedThisTurn));
    }
    // Cast timing: `you cast (~ | this spell | it) during your main phase` / `any time a sorcery couldn't [have been] cast`
    {
        let ccp = ts.checkpoint();
        if ts.eat_phrase(&["you", "cast"])
            && (ts.eat_tilde() || ts.eat_phrase(&["this", "spell"]) || ts.eat_word("it"))
        {
            if ts.eat_any_phrase(&[
                &["during", "your", "main", "phase"],
                &["during", "a", "main", "phase"],
            ]) {
                return Ok(ConditionExpr::Flag(ConditionFlag::CastDuringYourMainPhase));
            }
            if ts.eat_any_phrase(&[
                &[
                    "any", "time", "a", "sorcery", "couldn't", "have", "been", "cast",
                ],
                &["any", "time", "a", "sorcery", "couldn't", "be", "cast"],
            ]) {
                return Ok(ConditionExpr::Flag(ConditionFlag::CastAsInstantOnly));
            }
        }
        ts.restore(ccp);
    }
    // `[<N> or more | a | an | another] <flt> entered [the battlefield] [under your/an opponent's/their control] this turn`
    {
        let ecp = ts.checkpoint();
        let mut exclude_self = false;
        let min_opt = if let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["or", "more"])
        {
            Some(to_min_u16(n))
        } else if ts.eat_word("another") {
            exclude_self = true;
            Some(1u16)
        } else if ts.eat_any_word(&["a", "an"]) {
            Some(1u16)
        } else {
            None
        };
        if let Some(min_count) = min_opt
            && let Ok(mut flt) = try_parse(ts, parse_object_filter)
            && ts.eat_any_phrase(&[&["entered", "the", "battlefield"], &["entered"]])
        {
            if exclude_self {
                flt.flags = flt.flags.union(FilterFlags::EXCLUDE_SELF);
            }
            let controller = if ts.eat_phrase(&["under", "your", "control"]) {
                PlayerRef::You
            } else if ts.eat_phrase(&["under", "an", "opponent's", "control"]) {
                PlayerRef::AnyOpponent
            } else if ts.eat_phrase(&["under", "their", "control"]) {
                PlayerRef::ThatPlayer
            } else {
                PlayerRef::EachPlayer
            };
            if ts.eat_phrase(&["this", "turn"]) {
                return Ok(ConditionExpr::PermanentEnteredThisTurn {
                    filter: Box::new(flt),
                    controller,
                    min_count,
                });
            }
        }
        ts.restore(ecp);
    }
    // `you own <flt> in <z1>, [in <z2>, ...] and (in <zN> | on the battlefield)`
    {
        let hcp = ts.checkpoint();
        if ts.eat_phrase(&["you", "own"])
            && let Ok(mut flt) = try_parse(ts, parse_object_filter)
            && flt.zones.len() >= 2
        {
            let mut zones = std::mem::take(&mut flt.zones);
            let _ = ts.eat_comma();
            let mut matched_and_tail = false;
            if ts.eat_word("and") {
                if ts.eat_phrase(&["on", "the", "battlefield"]) {
                    zones.push(ZoneRef {
                        zone: ZoneKind::Battlefield,
                        owner: ZoneOwner::Any,
                    });
                    matched_and_tail = true;
                } else if ts.eat_word("in")
                    && let Ok(z) = try_parse(ts, parse_zone_ref)
                {
                    zones.push(z);
                    matched_and_tail = true;
                }
            }
            if matched_and_tail {
                flt.owner = Some(ControllerRelation::OwnerYou);
                let mut iter = zones.into_iter().map(|mut z| {
                    if z.zone == ZoneKind::Exile && z.owner == ZoneOwner::Default {
                        z.owner = ZoneOwner::Any;
                    }
                    let mut branch_flt = flt.clone();
                    if z.zone == ZoneKind::Battlefield {
                        z.owner = ZoneOwner::Any;
                        branch_flt.any_card = false;
                        branch_flt.any_permanent = true;
                        branch_flt.token = Some(false);
                    }
                    ConditionExpr::ZoneHasCount {
                        filter: Box::new(branch_flt),
                        zone: z,
                        min_count: 1,
                    }
                });
                if let Some(first) = iter.next() {
                    let combined = iter.fold(first, |acc, item| {
                        ConditionExpr::And(Box::new(acc), Box::new(item))
                    });
                    return Ok(combined);
                }
            }
        }
        ts.restore(hcp);
    }
    // `you don't/didn't put (it | them | that card | the card | the revealed card | a card) <zone_dest> [this way]`
    {
        let cp = ts.checkpoint();
        if ts.eat_any_phrase(&[&["you", "don't", "put"], &["you", "didn't", "put"]])
            && ts.eat_any_phrase(&[
                &["the", "revealed", "card"],
                &["the", "card"],
                &["that", "card"],
                &["a", "card"],
                &["it"],
                &["them"],
            ])
            && let Ok((dest, mods)) = try_parse(ts, crate::v2::filter::parse_zone_dest)
            && mods == crate::v2::ir::EntryModifiers::default()
            && dest.library_position.is_none()
            && dest.library_order.is_none()
            && dest.under_control.is_none()
            && matches!(
                dest.owner,
                ZoneOwner::Default | ZoneOwner::Any | ZoneOwner::You | ZoneOwner::ItsOwner
            )
        {
            let _ = ts.eat_phrase(&["this", "way"]);
            return Ok(ConditionExpr::EventCheck(EventCheckKind::DidntPutInZone(
                dest.zone,
            )));
        }
        ts.restore(cp);
    }
    // `<zone> has <N> or more cards in it`
    {
        let cp = ts.checkpoint();
        if let Ok(zone) = try_parse(ts, parse_zone_ref)
            && ts.eat_word("has")
            && let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["or", "more", "cards", "in", "it"])
        {
            return Ok(ConditionExpr::ZoneHasCount {
                filter: Box::new(ObjectFilter {
                    any_card: true,
                    ..Default::default()
                }),
                zone,
                min_count: to_min_u16(n),
            });
        }
        ts.restore(cp);
    }
    if ts.eat_phrase(&["evidence", "was", "collected"]) {
        return Ok(ConditionExpr::Flag(ConditionFlag::EvidenceWasCollected));
    }
    if ts.eat_phrase(&["evidence", "wasn't", "collected"]) {
        return Ok(not_cond(ConditionExpr::Flag(
            ConditionFlag::EvidenceWasCollected,
        )));
    }
    if ts.eat_any_phrase(&[
        &["you", "controlled", "that", "permanent"],
        &["you", "controlled", "that", "creature"],
        &["you", "controlled", "that", "artifact"],
        &["you", "controlled", "that", "enchantment"],
        &["you", "controlled", "that", "land"],
        &["you", "controlled", "that", "planeswalker"],
        &["you", "controlled", "it"],
    ]) {
        return Ok(ConditionExpr::Flag(
            ConditionFlag::ControlledTargetPermanent,
        ));
    }
    if ts.eat_any_phrase(&[
        &["you", "didn't", "control", "that", "permanent"],
        &["you", "didn't", "control", "that", "creature"],
        &["you", "didn't", "control", "that", "artifact"],
        &["you", "didn't", "control", "it"],
    ]) {
        return Ok(not_cond(ConditionExpr::Flag(
            ConditionFlag::ControlledTargetPermanent,
        )));
    }
    // `you revealed <flt1> or (controlled | chose) <flt2> as you cast (~ | this spell | it)`
    // and `you controlled <flt> as you cast (~ | this spell | it)`
    {
        let ccp = ts.checkpoint();
        if ts.eat_phrase(&["you", "revealed"])
            && let Ok(flt1) = try_parse(ts, parse_object_filter)
            && ts.eat_word("or")
        {
            let is_chose = ts.eat_word("chose");
            let is_ctrl = !is_chose && ts.eat_word("controlled");
            if (is_chose || is_ctrl)
                && let Ok(flt2) = try_parse(ts, parse_object_filter)
                && ts.eat_phrase(&["as", "you", "cast"])
                && eat_was_cast_target(ts)
            {
                let lhs = ConditionExpr::PriorActionMatched {
                    action: PriorActionKind::RevealedThisWay,
                    filter: Box::new(flt1),
                };
                let rhs = if is_chose {
                    ConditionExpr::PriorActionMatched {
                        action: PriorActionKind::ChosenThisWay,
                        filter: Box::new(flt2),
                    }
                } else {
                    ConditionExpr::Controls {
                        player: PlayerRef::You,
                        filter: Box::new(flt2),
                        min_count: 1,
                    }
                };
                return Ok(ConditionExpr::Or(Box::new(lhs), Box::new(rhs)));
            }
        }
        ts.restore(ccp);
        if ts.eat_phrase(&["you", "controlled"]) {
            let min_count = if ts.eat_phrase(&["at", "least"])
                && let Some(n) = ts.next_number(false)
            {
                to_min_u16(n)
            } else if let Some(n) = ts.next_number(false)
                && ts.eat_phrase(&["or", "more"])
            {
                to_min_u16(n)
            } else {
                1
            };
            if let Ok(flt) = try_parse(ts, parse_object_filter)
                && ((ts.eat_phrase(&["as", "you", "cast"]) && eat_was_cast_target(ts))
                    || ts.eat_any_phrase(&[
                        &["as", "you", "activated", "this", "ability"],
                        &["as", "you", "activated", "it"],
                    ])
                    || at_cond_boundary(ts))
            {
                return Ok(ConditionExpr::Controls {
                    player: PlayerRef::You,
                    filter: Box::new(flt),
                    min_count,
                });
            }
        }
        ts.restore(ccp);
    }
    // `during any turn <player> attacked with (<N> or more creatures | ~ | <flt>)`
    {
        let dcp = ts.checkpoint();
        if ts.eat_phrase(&["during", "any", "turn"])
            && let Ok(player) = try_parse(ts, parse_player_ref)
            && ts.eat_phrase(&["attacked", "with"])
        {
            if let Some(n) = ts.next_number(false)
                && ts.eat_phrase(&["or", "more"])
                && ts.eat_any_word(&["creatures", "creature"])
            {
                return Ok(player_check(
                    player,
                    PlayerConditionKind::AttackedWithCount {
                        min_count: to_min_u16(n),
                    },
                ));
            }
            if ts.eat_tilde() {
                return Ok(ConditionExpr::SubjectCheck {
                    subject: Box::new(SubjectRef::SelfObject),
                    kind: SubjectConditionKind::AttackedThisTurn,
                });
            }
            if let Ok(mut flt) = try_parse(ts, parse_object_filter) {
                flt.flags = flt.flags.union(FilterFlags::ATTACKED_THIS_TURN);
                return Ok(ConditionExpr::Controls {
                    player,
                    filter: Box::new(flt),
                    min_count: 1,
                });
            }
        }
        ts.restore(dcp);
    }
    // `(one or more of them | they | <subj>) entered [from <zone>] or (was|were) cast from <zone>`
    // and `(one or more of them | they | <subj>) (was|were) cast from <zone>` / `you cast <subj> from <zone>`
    {
        let gcp = ts.checkpoint();
        let subj_opt = if ts.eat_phrase(&["one", "or", "more", "of", "them"]) || ts.eat_word("they")
        {
            Some(SubjectRef::Anaphora(AnaphoraRef::Them))
        } else if ts.eat_phrase(&["this", "spell"]) {
            Some(SubjectRef::SelfObject)
        } else {
            try_parse(ts, parse_subject_ref).ok()
        };
        if let Some(subj) = subj_opt {
            let after_subj = ts.checkpoint();
            if ts.eat_any_phrase(&[&["entered", "the", "battlefield"], &["entered"]]) {
                if ts.eat_word("from")
                    && let Ok(z1) = try_parse(ts, parse_zone_ref)
                {
                    let entered_cond = ConditionExpr::PermanentEnteredThisTurn {
                        filter: Box::new(ObjectFilter {
                            zones: vec![z1],
                            ..Default::default()
                        }),
                        controller: PlayerRef::EachPlayer,
                        min_count: 1,
                    };
                    let or_cp = ts.checkpoint();
                    if ts.eat_any_phrase(&[
                        &["or", "was", "cast", "from"],
                        &["or", "were", "cast", "from"],
                    ]) && let Ok(z2) = try_parse(ts, parse_zone_ref)
                    {
                        return Ok(ConditionExpr::Or(
                            Box::new(entered_cond),
                            Box::new(ConditionExpr::CastFromZone {
                                subject: Box::new(subj),
                                zone: z2,
                            }),
                        ));
                    }
                    ts.restore(or_cp);
                    if ts.eat_phrase(&["or", "you", "cast"])
                        && let Ok(cast_subj) = try_parse(ts, parse_subject_ref)
                        && ts.eat_word("from")
                        && let Ok(z2) = try_parse(ts, parse_zone_ref)
                    {
                        return Ok(ConditionExpr::Or(
                            Box::new(entered_cond),
                            Box::new(ConditionExpr::CastFromZone {
                                subject: Box::new(cast_subj),
                                zone: z2,
                            }),
                        ));
                    }
                    ts.restore(or_cp);
                    return Ok(entered_cond);
                }
                if ts.eat_any_phrase(&[
                    &["or", "was", "cast", "from"],
                    &["or", "were", "cast", "from"],
                ]) && let Ok(zone) = try_parse(ts, parse_zone_ref)
                {
                    let entered_cond = ConditionExpr::PermanentEnteredThisTurn {
                        filter: Box::new(ObjectFilter {
                            zones: vec![zone],
                            ..Default::default()
                        }),
                        controller: PlayerRef::EachPlayer,
                        min_count: 1,
                    };
                    return Ok(ConditionExpr::Or(
                        Box::new(entered_cond),
                        Box::new(ConditionExpr::CastFromZone {
                            subject: Box::new(subj),
                            zone,
                        }),
                    ));
                }
            }
            ts.restore(after_subj);
            if ts.eat_any_phrase(&[&["was", "cast", "from"], &["were", "cast", "from"]])
                && let Ok(zone) = try_parse(ts, parse_zone_ref)
            {
                return Ok(ConditionExpr::CastFromZone {
                    subject: Box::new(subj),
                    zone,
                });
            }
        }
        ts.restore(gcp);
    }
    if ts.eat_phrase(&["the", "gift", "was", "promised"]) {
        return Ok(ConditionExpr::Flag(ConditionFlag::GiftWasPromised));
    }
    if ts.eat_phrase(&["the", "gift", "wasn't", "promised"]) {
        return Ok(not_cond(ConditionExpr::Flag(
            ConditionFlag::GiftWasPromised,
        )));
    }
    if ts.eat_phrase(&["a", "player", "is", "dealt", "damage", "this", "way"]) {
        return Ok(ConditionExpr::PlayerCheck {
            player: PlayerRef::AnyPlayer,
            kind: PlayerConditionKind::DealtDamageThisWay,
        });
    }
    if ts.eat_phrase(&["an", "opponent", "is", "dealt", "damage", "this", "way"]) {
        return Ok(ConditionExpr::PlayerCheck {
            player: PlayerRef::AnyOpponent,
            kind: PlayerConditionKind::DealtDamageThisWay,
        });
    }
    // `at least one permanent or player was dealt exactly <N> of that damage`
    {
        let dcp = ts.checkpoint();
        if ts.eat_phrase(&[
            "at",
            "least",
            "one",
            "permanent",
            "or",
            "player",
            "was",
            "dealt",
            "exactly",
        ]) && let Some(amount) = ts.next_number(false).and_then(|n| u32::try_from(n).ok())
            && ts.eat_phrase(&["of", "that", "damage"])
        {
            return Ok(ConditionExpr::DamageEventRecipientDealtExact { amount });
        }
        ts.restore(dcp);
    }
    // `it's on the battlefield [or in <zone>]` / `~ is on the battlefield [or in <zone>]`
    {
        let bcp = ts.checkpoint();
        let subj_opt = if ts.eat_phrase(&["it's", "on", "the", "battlefield"]) {
            Some(SubjectRef::Anaphora(AnaphoraRef::It))
        } else if ts.eat_tilde() && ts.eat_phrase(&["is", "on", "the", "battlefield"]) {
            Some(SubjectRef::SelfObject)
        } else {
            None
        };
        if let Some(subj) = subj_opt {
            let base = ConditionExpr::InZone {
                subject: Box::new(subj.clone()),
                zone: ZoneRef {
                    zone: ZoneKind::Battlefield,
                    owner: ZoneOwner::Default,
                },
            };
            let ocp = ts.checkpoint();
            if ts.eat_phrase(&["or", "in"])
                && let Ok(zone2) = try_parse(ts, parse_zone_ref)
            {
                return Ok(ConditionExpr::Or(
                    Box::new(base),
                    Box::new(ConditionExpr::InZone {
                        subject: Box::new(subj),
                        zone: zone2,
                    }),
                ));
            }
            ts.restore(ocp);
            return Ok(base);
        }
        ts.restore(bcp);
    }
    // `it escaped` / `~ escaped`
    {
        let ecp = ts.checkpoint();
        if (ts.eat_word("it") || ts.eat_tilde()) && ts.eat_word("escaped") {
            return Ok(ConditionExpr::EventCheck(EventCheckKind::KeywordCostPaid(
                KeywordKind::Escape,
            )));
        }
        ts.restore(ecp);
    }
    // `<zone> has no cards in it`
    {
        let zcp = ts.checkpoint();
        if let Ok(zone) = try_parse(ts, parse_zone_ref)
            && ts.eat_phrase(&["has", "no", "cards", "in", "it"])
        {
            return Ok(ConditionExpr::ZoneMetric {
                zone,
                kind: ZoneMetricKind::IsEmpty,
                min_count: 0,
            });
        }
        ts.restore(zcp);
    }
    // `it / ~ attacked this turn`
    {
        let acp = ts.checkpoint();
        let is_tilde = ts.eat_tilde();
        if (is_tilde || ts.eat_word("it")) && ts.eat_phrase(&["attacked", "this", "turn"]) {
            return Ok(ConditionExpr::SubjectCheck {
                subject: Box::new(if is_tilde {
                    SubjectRef::SelfObject
                } else {
                    SubjectRef::Anaphora(AnaphoraRef::It)
                }),
                kind: SubjectConditionKind::AttackedThisTurn,
            });
        }
        ts.restore(acp);
    }
    if ts.eat_any_phrase(&[
        &[
            "an",
            "opponent",
            "has",
            "been",
            "dealt",
            "noncombat",
            "damage",
            "this",
            "turn",
        ],
        &[
            "an",
            "opponent",
            "was",
            "dealt",
            "noncombat",
            "damage",
            "this",
            "turn",
        ],
    ]) {
        return Ok(cmp_cond(
            ValueExpr::DamageDealtToOpponentsThisTurn {
                noncombat_only: true,
            },
            CompareOp::Ge,
            ValueExpr::Const(1),
        ));
    }
    {
        let dcp = ts.checkpoint();
        if let Ok(flt) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["died", "under", "your", "control", "this", "turn"])
        {
            return Ok(ConditionExpr::PlayerTurnEvent {
                player: PlayerRef::You,
                event: TurnEventKind::CreatureDied,
                filter: Some(Box::new(flt)),
                min_count: 1,
            });
        }
        ts.restore(dcp);
    }
    // `<subj> has [a/an | <N> or more] [<kind>] counter(s) on it`
    {
        let hcp = ts.checkpoint();
        let is_tilde = ts.eat_tilde();
        if (is_tilde || ts.eat_word("it")) && ts.eat_word("has") {
            let min_n = if ts.eat_any_word(&["a", "an"]) {
                Some(1i32)
            } else if let Some(n) = ts.next_number(false)
                && ts.eat_phrase(&["or", "more"])
            {
                Some(n)
            } else {
                None
            };
            if let Some(n) = min_n
                && let Some(kind) = eat_optional_counter_kind(ts)
                && ts.eat_phrase(&["on", "it"])
            {
                return Ok(cmp_cond(
                    ValueExpr::CounterCount {
                        subject: Box::new(if is_tilde {
                            SubjectRef::SelfObject
                        } else {
                            SubjectRef::Anaphora(AnaphoraRef::It)
                        }),
                        kind,
                    },
                    CompareOp::Ge,
                    ValueExpr::Const(n),
                ));
            }
        }
        ts.restore(hcp);
    }
    if ts.eat_any_phrase(&[
        &["it", "was", "bargained"],
        &["this", "spell", "was", "bargained"],
    ]) {
        return Ok(ConditionExpr::Flag(ConditionFlag::WasBargained));
    }
    if ts.eat_any_phrase(&[
        &["no", "colored", "mana", "was", "spent", "to", "cast", "it"],
        &[
            "no", "colored", "mana", "was", "spent", "to", "cast", "this", "spell",
        ],
    ]) {
        return Ok(ConditionExpr::Flag(ConditionFlag::ManaSpentNoColor));
    }
    {
        let cp = ts.checkpoint();
        if ts.eat_tilde() && ts.eat_phrase(&["was", "bargained"]) {
            return Ok(ConditionExpr::Flag(ConditionFlag::WasBargained));
        }
        ts.restore(cp);
    }
    // `[at least one | one or more] <flt> was/is milled/exiled/discarded/destroyed/revealed/sacrificed/returned [<zone_dest>] this way`
    {
        let cp = ts.checkpoint();
        let _ = ts.eat_any_phrase(&[&["at", "least", "one"], &["one", "or", "more"]]);
        if let Ok(mut flt) = try_parse(ts, parse_object_filter)
            && ts.eat_any_word(&["was", "were", "is", "are"])
            && let Some((action, dest_zone)) = extended_extra::eat_passive_prior_action_this_way(ts)
        {
            if let Some(z) = dest_zone
                && flt.zones.is_empty()
            {
                flt.zones.push(z);
            }
            return Ok(ConditionExpr::PriorActionMatched {
                action,
                filter: Box::new(flt),
            });
        }
        ts.restore(cp);
    }
    if ts.eat_phrase(&["it", "emerged"]) {
        return Ok(ConditionExpr::Flag(ConditionFlag::ItEmerged));
    }
    if ts.eat_any_phrase(&[
        &["it", "was", "kicked"],
        &["that", "spell", "was", "kicked"],
    ]) {
        if ts.eat_word("twice") {
            let op = eat_suffix_cmp_op(ts, true, false);
            return Ok(cmp_cond(ValueExpr::TimesKicked, op, ValueExpr::Const(2)));
        }
        {
            let kcp = ts.checkpoint();
            if let Some(n) = ts.next_number(false) {
                let op = eat_suffix_cmp_op(ts, true, true);
                if ts.eat_any_word(&["times", "time"]) {
                    return Ok(cmp_cond(ValueExpr::TimesKicked, op, ValueExpr::Const(n)));
                }
            }
            ts.restore(kcp);
        }
        if ts.eat_phrase(&["with", "its"])
            && let Some(mc) = ts.eat_mana_cost()
            && ts.eat_word("kicker")
        {
            return Ok(ConditionExpr::EventCheck(EventCheckKind::KickedWith(mc)));
        }
        return Ok(ConditionExpr::Flag(ConditionFlag::WasKicked));
    }
    {
        let cp = ts.checkpoint();
        if ts.eat_any_phrase(&[&["you", "cast", "it"], &["you", "cast", "them"]])
            || (ts.eat_phrase(&["you", "cast"]) && ts.eat_tilde())
        {
            if ts.eat_phrase(&["this", "way"]) {
                return Ok(prior_event(PriorActionKind::CastThisWay));
            }
            if ts.eat_phrase(&["from", "your", "hand"]) {
                return Ok(ConditionExpr::Flag(ConditionFlag::WasCastFromHand));
            }
            if ts.eat_word("from")
                && let Ok(zone) = try_parse(ts, parse_zone_ref)
            {
                return Ok(ConditionExpr::CastFromZone {
                    subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::It)),
                    zone,
                });
            }
            if at_cond_boundary(ts) {
                return Ok(ConditionExpr::Flag(ConditionFlag::YouCastIt));
            }
        }
        ts.restore(cp);
        if ts.eat_phrase(&["you", "cast"])
            && let Ok(subj) = try_parse(ts, parse_subject_ref)
            && ts.eat_word("from")
            && let Ok(zone) = try_parse(ts, parse_zone_ref)
        {
            return Ok(ConditionExpr::CastFromZone {
                subject: Box::new(subj),
                zone,
            });
        }
        ts.restore(cp);
    }
    if ts.eat_phrase(&[
        "a",
        "permanent",
        "left",
        "the",
        "battlefield",
        "this",
        "turn",
    ]) {
        return Ok(ConditionExpr::Flag(ConditionFlag::PermanentLeftThisTurn));
    }
    if ts.eat_phrase(&["that", "creature", "dies", "this", "way"]) {
        return Ok(prior_event(PriorActionKind::DestroyedThisWay));
    }
    if ts.eat_phrase(&[
        "a", "player", "other", "than", "you", "lost", "life", "this", "turn",
    ]) {
        return Ok(player_check(
            PlayerRef::EachOtherPlayer,
            PlayerConditionKind::LostLifeThisTurn,
        ));
    }
    // `an opponent had <a/an/N [or more]> <flt> enter [the battlefield] under their control this turn`
    {
        let ocp = ts.checkpoint();
        if ts.eat_phrase(&["an", "opponent", "had"]) {
            let min_count = if ts.eat_any_word(&["a", "an"]) {
                1u16
            } else if let Some(n) = ts.next_number(false) {
                let _ = ts.eat_phrase(&["or", "more"]);
                to_min_u16(n)
            } else {
                1u16
            };
            if let Ok(flt) = try_parse(ts, parse_object_filter)
                && ts.eat_any_phrase(&[
                    &[
                        "enter",
                        "the",
                        "battlefield",
                        "under",
                        "their",
                        "control",
                        "this",
                        "turn",
                    ],
                    &["enter", "under", "their", "control", "this", "turn"],
                ])
            {
                return Ok(ConditionExpr::PermanentEnteredThisTurn {
                    filter: Box::new(flt),
                    controller: PlayerRef::AnyOpponent,
                    min_count,
                });
            }
        }
        ts.restore(ocp);
    }
    // `an opponent (has drawn | drew) <N> or more cards this turn`
    {
        let dcp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["an", "opponent", "has", "drawn"],
            &["an", "opponent", "drew"],
        ]) && let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["or", "more", "cards", "this", "turn"])
        {
            return Ok(ConditionExpr::PlayerTurnEvent {
                player: PlayerRef::AnyOpponent,
                event: TurnEventKind::CardDrawn,
                filter: None,
                min_count: to_min_u16(n),
            });
        }
        ts.restore(dcp);
    }
    // `exactly <N> <flt> is/are attacking`
    {
        let ecp = ts.checkpoint();
        if ts.eat_word("exactly")
            && let Some(n) = ts.next_number(false)
            && let Ok(mut flt) = try_parse(ts, parse_object_filter)
            && ts.eat_any_phrase(&[&["is", "attacking"], &["are", "attacking"]])
        {
            flt.combat = Some(CombatState::Attacking);
            return Ok(cmp_cond(
                ValueExpr::Count(Box::new(flt)),
                CompareOp::Eq,
                ValueExpr::Const(n),
            ));
        }
        ts.restore(ecp);
    }
    // `it shares a color / creature type with <flt>`
    {
        let scp = ts.checkpoint();
        if (ts.eat_word("it") || ts.eat_tilde()) && ts.eat_phrase(&["shares", "a"]) {
            const PROPS: &[(&[&str], SharedProperty)] = &[
                (&["color"], SharedProperty::Color),
                (&["creature", "type"], SharedProperty::CreatureType),
                (&["card", "type"], SharedProperty::CardType),
            ];
            if let Some(kind) = eat_table(ts, PROPS)
                && ts.eat_word("with")
                && let Ok(other) = try_parse(ts, parse_subject_ref)
            {
                return Ok(ConditionExpr::SharesTypeWith {
                    subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::It)),
                    other: Box::new(other),
                    kind,
                });
            }
        }
        ts.restore(scp);
    }
    // `~ is the only <flt> in <zone>`
    {
        let ncp = ts.checkpoint();
        let is_tilde = ts.eat_tilde();
        if (is_tilde || ts.eat_word("it"))
            && ts.eat_phrase(&["is", "the", "only"])
            && let Ok(mut flt) = try_parse(ts, parse_object_filter)
        {
            if flt.zones.is_empty()
                && ts.eat_word("in")
                && let Ok(zref) = try_parse(ts, parse_zone_ref)
            {
                flt.zones.push(zref);
            }
            if let Some(&zone) = flt.zones.first() {
                let subj = if is_tilde {
                    SubjectRef::SelfObject
                } else {
                    SubjectRef::Anaphora(AnaphoraRef::It)
                };
                return Ok(ConditionExpr::And(
                    Box::new(ConditionExpr::InZone {
                        subject: Box::new(subj),
                        zone,
                    }),
                    Box::new(cmp_cond(
                        ValueExpr::Count(Box::new(flt)),
                        CompareOp::Eq,
                        ValueExpr::Const(1),
                    )),
                ));
            }
        }
        ts.restore(ncp);
    }

    if ts.eat_any_phrase(&[
        &[
            "a", "creature", "died", "under", "your", "control", "this", "turn",
        ],
        &["a", "creature", "you", "controlled", "died", "this", "turn"],
    ]) {
        return Ok(ConditionExpr::PlayerTurnEvent {
            player: PlayerRef::You,
            event: TurnEventKind::CreatureDied,
            filter: None,
            min_count: 1,
        });
    }
    if ts.eat_phrase(&["a", "creature", "died", "this", "turn"]) {
        return Ok(ConditionExpr::PlayerTurnEvent {
            player: PlayerRef::AnyPlayer,
            event: TurnEventKind::CreatureDied,
            filter: None,
            min_count: 1,
        });
    }
    // `<flt> [not named (<Name> | ~)] died this turn` (e.g. `another creature died this turn`, `a creature not named Ebondeath, Dracolich died this turn`)
    {
        let dcp = ts.checkpoint();
        if let Ok(mut flt) = try_parse(ts, parse_object_filter) {
            let ncp = ts.checkpoint();
            if ts.eat_phrase(&["not", "named"]) {
                if ts.eat_tilde() {
                    flt.flags = flt.flags.union(FilterFlags::EXCLUDE_SELF);
                } else {
                    let mut name_parts: Vec<&str> = Vec::new();
                    while !ts.is_eof() && !ts.peek_phrase(&["died", "this", "turn"]) {
                        if let Some(w) = ts.next_word() {
                            name_parts.push(w);
                        } else if ts.eat_comma() {
                            name_parts.push(",");
                        } else {
                            break;
                        }
                        if name_parts.len() > 8 {
                            break;
                        }
                    }
                    if !name_parts.is_empty() && ts.peek_phrase(&["died", "this", "turn"]) {
                        let raw = name_parts.join(" ").replace(" ,", ",");
                        flt.predicates
                            .push(FilterPredicate::Exclude(Box::new(SubjectRef::Group(
                                Box::new(ObjectFilter {
                                    predicates: vec![FilterPredicate::Named(raw)],
                                    ..Default::default()
                                }),
                            ))));
                    } else {
                        ts.restore(ncp);
                    }
                }
            }
            if ts.eat_phrase(&["died", "this", "turn"])
                || (flt.flags.contains(FilterFlags::DEALT_DAMAGE_THIS_TURN) && ts.eat_word("died"))
            {
                return Ok(ConditionExpr::PlayerTurnEvent {
                    player: PlayerRef::EachPlayer,
                    event: TurnEventKind::CreatureDied,
                    filter: Some(Box::new(flt)),
                    min_count: 1,
                });
            }
        }
        ts.restore(dcp);
    }
    {
        let cp = ts.checkpoint();
        if ts.eat_tilde() && ts.eat_phrase(&["was", "kicked"]) {
            if ts.eat_word("twice") {
                let op = eat_suffix_cmp_op(ts, true, false);
                return Ok(cmp_cond(ValueExpr::TimesKicked, op, ValueExpr::Const(2)));
            }
            {
                let kcp = ts.checkpoint();
                if let Some(n) = ts.next_number(false) {
                    let op = eat_suffix_cmp_op(ts, true, true);
                    if ts.eat_any_word(&["times", "time"]) {
                        return Ok(cmp_cond(ValueExpr::TimesKicked, op, ValueExpr::Const(n)));
                    }
                }
                ts.restore(kcp);
            }
            if ts.eat_phrase(&["with", "its"])
                && let Some(mc) = ts.eat_mana_cost()
                && ts.eat_word("kicker")
            {
                return Ok(ConditionExpr::EventCheck(EventCheckKind::KickedWith(mc)));
            }
            return Ok(ConditionExpr::Flag(ConditionFlag::WasKicked));
        }
        ts.restore(cp);
    }
    // `{M} was spent to cast it/~`
    {
        let mscp = ts.checkpoint();
        if let Some(mc) = ts.eat_mana_cost()
            && ts.eat_phrase(&["was", "spent", "to", "cast"])
            && eat_was_cast_target(ts)
        {
            return Ok(ConditionExpr::EventCheck(EventCheckKind::ManaCostSpent(mc)));
        }
        ts.restore(mscp);
    }
    // `creatures you control have total power <N> or greater`
    {
        let fcp = ts.checkpoint();
        if ts.eat_phrase(&["creatures", "you", "control", "have", "total", "power"])
            && let Some(n) = ts.next_number(false)
            && ts.eat_any_phrase(&[&["or", "greater"], &["or", "more"]])
        {
            return Ok(cmp_cond(
                ValueExpr::AggregateStat {
                    op: AggregateOp::Sum,
                    stat: StatKind::Power,
                    filter: Box::new(ObjectFilter {
                        any_types: CardTypeMask::CREATURE,
                        controller: Some(ControllerRelation::You),
                        ..Default::default()
                    }),
                },
                CompareOp::Ge,
                ValueExpr::Const(n),
            ));
        }
        ts.restore(fcp);
    }
    // `<N> or more <flt> are in <zone>`
    {
        let zcp = ts.checkpoint();
        if let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["or", "more"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["are", "in"])
            && let Ok(zone) = try_parse(ts, parse_zone_ref)
        {
            return Ok(ConditionExpr::ZoneHasCount {
                filter: Box::new(flt),
                zone,
                min_count: to_min_u16(n),
            });
        }
        ts.restore(zcp);
    }
    // `<N> or more of those creatures are attacking [<player> [and/or planeswalkers you control]]`
    {
        let acp = ts.checkpoint();
        if let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["or", "more", "of", "those"])
            && ts.eat_any_word(&["creatures", "creature"])
            && ts.eat_phrase(&["are", "attacking"])
        {
            let mut flt = ObjectFilter {
                any_types: CardTypeMask::CREATURE,
                combat: Some(CombatState::Attacking),
                ..Default::default()
            };
            let pcp = ts.checkpoint();
            if let Ok(defender) = try_parse(ts, parse_player_ref) {
                if ts.eat_phrase(&["and/or", "planeswalkers", "you", "control"]) {
                    flt.predicates
                        .push(FilterPredicate::TargetsSubject(Box::new(
                            SubjectRef::Compound(vec![
                                SubjectRef::Player(defender),
                                SubjectRef::Group(Box::new(ObjectFilter {
                                    any_types: CardTypeMask::PLANESWALKER,
                                    controller: Some(ControllerRelation::You),
                                    ..Default::default()
                                })),
                            ]),
                        )));
                } else if !ts.peek_word().is_some_and(|w| {
                    w.eq_ignore_ascii_case("and/or") || w.eq_ignore_ascii_case("or")
                }) {
                    flt.predicates
                        .push(FilterPredicate::AttackedPlayerThisTurn(defender));
                } else {
                    ts.restore(pcp);
                }
            }
            return Ok(cmp_cond(
                ValueExpr::Count(Box::new(flt)),
                CompareOp::Ge,
                ValueExpr::Const(n),
            ));
        }
        ts.restore(acp);
    }
    // `<N> or more creatures are attacking`
    {
        let acp = ts.checkpoint();
        if let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["or", "more"])
            && let Ok(mut flt) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["are", "attacking"])
        {
            flt.combat = Some(CombatState::Attacking);
            return Ok(cmp_cond(
                ValueExpr::Count(Box::new(flt)),
                CompareOp::Ge,
                ValueExpr::Const(n),
            ));
        }
        ts.restore(acp);
    }
    // `<N> or more creatures died this turn`
    {
        let dcp = ts.checkpoint();
        if let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["or", "more"])
            && ts.eat_any_word(&["creatures", "permanents"])
            && ts.eat_phrase(&["died", "this", "turn"])
        {
            return Ok(ConditionExpr::PlayerTurnEvent {
                player: PlayerRef::EachPlayer,
                event: TurnEventKind::CreatureDied,
                filter: None,
                min_count: to_min_u16(n),
            });
        }
        ts.restore(dcp);
    }
    // `<N> or more creatures attacked this turn`
    {
        let acp = ts.checkpoint();
        if let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["or", "more", "creatures", "attacked", "this", "turn"])
        {
            return Ok(player_check(
                PlayerRef::EachPlayer,
                PlayerConditionKind::AttackedWithCount {
                    min_count: to_min_u16(n),
                },
            ));
        }
        ts.restore(acp);
    }

    {
        let gcp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["one", "or", "more", "cards", "left"],
            &["a", "card", "left"],
        ]) && let Ok(zref) = try_parse(ts, parse_zone_ref)
            && zref.zone == ZoneKind::Graveyard
            && ts.eat_phrase(&["this", "turn"])
            && let Some(player) = zone_owner_to_player(zref.owner)
        {
            return Ok(player_check(
                player,
                PlayerConditionKind::CardsLeftGraveyardThisTurn,
            ));
        }
        ts.restore(gcp);
        if ts.eat_phrase(&["a", "creature", "left", "the", "battlefield", "under"]) {
            let ctrl = if ts.eat_phrase(&["your", "control"]) {
                Some(PlayerRef::You)
            } else if ts.eat_phrase(&["their", "control"])
                || ts.eat_phrase(&["that", "player's", "control"])
            {
                Some(PlayerRef::ThatPlayer)
            } else if ts.eat_phrase(&["an", "opponent's", "control"]) {
                Some(PlayerRef::AnyOpponent)
            } else {
                None
            };
            if let Some(player) = ctrl
                && ts.eat_phrase(&["this", "turn"])
            {
                return Ok(ConditionExpr::CreatureLeftBattlefieldUnderControlThisTurn(
                    player,
                ));
            }
        }
        ts.restore(gcp);
        if ts.eat_any_word(&["a", "an"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && flt.any_card
            && ts.eat_word("left")
            && let Ok(zref) = try_parse(ts, parse_zone_ref)
            && zref.zone == ZoneKind::Graveyard
            && ts.eat_phrase(&["this", "turn"])
            && let Some(player) = zone_owner_to_player(zref.owner)
        {
            let bare_card = ObjectFilter {
                any_card: true,
                ..Default::default()
            };
            if flt == bare_card {
                return Ok(ConditionExpr::CardsLeftGraveyardThisTurn {
                    player,
                    min_count: 1,
                });
            }
            return Ok(ConditionExpr::FilteredCardsLeftGraveyardThisTurn {
                player,
                filter: Box::new(flt),
                min_count: 1,
            });
        }
        ts.restore(gcp);
        let at_least = ts.eat_phrase(&["at", "least"]);
        if let Some(n) = ts.next_number(false)
            && (at_least || ts.eat_phrase(&["or", "more"]))
            && ts.eat_any_word(&["cards", "card"])
            && ts.eat_word("left")
            && let Ok(zref) = try_parse(ts, parse_zone_ref)
            && zref.zone == ZoneKind::Graveyard
            && ts.eat_phrase(&["this", "turn"])
            && let Some(player) = zone_owner_to_player(zref.owner)
        {
            return Ok(ConditionExpr::CardsLeftGraveyardThisTurn {
                player,
                min_count: to_min_u16(n),
            });
        }
        ts.restore(gcp);
    }
    {
        let lcp = ts.checkpoint();
        if let Ok(flt) = try_parse(ts, parse_object_filter)
            && flt.any_types == CardTypeMask::LAND
            && flt.forbidden_types.is_empty()
            && flt.subtypes.is_empty()
            && flt.predicates.is_empty()
            && ts.eat_word("entered")
        {
            let _ = ts.eat_phrase(&["the", "battlefield"]);
            let your_ctrl = flt.controller == Some(ControllerRelation::You)
                || (flt.controller.is_none() && ts.eat_phrase(&["under", "your", "control"]));
            if your_ctrl && ts.eat_phrase(&["this", "turn"]) {
                return Ok(player_check(
                    PlayerRef::You,
                    PlayerConditionKind::LandEnteredThisTurn,
                ));
            }
        }
        ts.restore(lcp);
    }
    // `<N> or more mana was spent to cast <subj>`
    {
        let m2cp = ts.checkpoint();
        if let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["or", "more", "mana", "was", "spent", "to", "cast"])
            && try_parse(ts, parse_subject_ref).is_ok()
        {
            return Ok(cmp_cond(
                ValueExpr::ManaPaidThisWay,
                CompareOp::Ge,
                ValueExpr::Const(n),
            ));
        }
        ts.restore(m2cp);
    }
    // `<N> or more damage was dealt to <subj> this turn`
    {
        let dmg_cp = ts.checkpoint();
        if let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["or", "more", "damage", "was", "dealt", "to"])
            && let Ok(subject) = try_parse(ts, parse_subject_ref)
            && ts.eat_phrase(&["this", "turn"])
        {
            return Ok(ConditionExpr::SubjectCheck {
                subject: Box::new(subject),
                kind: SubjectConditionKind::DamageDealtThisTurn {
                    min_damage: to_min_u16(n),
                },
            });
        }
        ts.restore(dmg_cp);
    }
    // `there is a/an <flt> in <zone>`
    {
        let ticp = ts.checkpoint();
        if ts.eat_phrase(&["there", "is"])
            && let Ok(mut flt) = try_parse(ts, parse_object_filter)
        {
            let zone = if let Some(z) = flt.zones.pop() {
                Some(z)
            } else if ts.eat_word("in") {
                try_parse(ts, parse_zone_ref).ok()
            } else {
                None
            };
            if let Some(zone) = zone {
                return Ok(ConditionExpr::ZoneHasCount {
                    filter: Box::new(flt),
                    zone,
                    min_count: 1,
                });
            }
        }
        ts.restore(ticp);
    }
    // Delegated `there is / there are ...` existential and threshold conditions
    if let Some(cond) = extended::parse_there_are_condition(ts) {
        return Ok(cond);
    }

    // `your life total is <N> or less/more`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["your", "life", "total", "is"])
            && let Ok(val) = try_parse(ts, parse_value_expr)
        {
            let op = eat_suffix_cmp_op(ts, true, false);
            return Ok(cmp_cond(
                player_stat_val(PlayerRef::You, PlayerStatKind::LifeTotal),
                op,
                val,
            ));
        }
        ts.restore(cp);
    }

    if ts.eat_any_phrase(&[
        &["you've", "lost", "life", "this", "turn"],
        &["you", "lost", "life", "this", "turn"],
    ]) {
        return Ok(player_check(
            PlayerRef::You,
            PlayerConditionKind::LostLifeThisTurn,
        ));
    }
    {
        let lcp = ts.checkpoint();
        if ts.eat_tilde() && ts.eat_phrase(&["attacked", "this", "turn"]) {
            return Ok(ConditionExpr::SubjectCheck {
                subject: Box::new(SubjectRef::SelfObject),
                kind: SubjectConditionKind::AttackedThisTurn,
            });
        }
        ts.restore(lcp);
    }
    // `~ is still on the battlefield`
    {
        let scp = ts.checkpoint();
        if ts.eat_tilde() && ts.eat_phrase(&["is", "still", "on", "the", "battlefield"]) {
            return Ok(ConditionExpr::SubjectMatches {
                subject: Box::new(SubjectRef::SelfObject),
                filter: Box::new(ObjectFilter {
                    any_permanent: true,
                    ..Default::default()
                }),
            });
        }
        ts.restore(scp);
    }

    // `(its | ~'s | that spell's | the spell's) mana cost contains {M}`
    {
        let mcp = ts.checkpoint();
        let subj_opt = if ts.eat_word("its") {
            Some(SubjectRef::Anaphora(AnaphoraRef::It))
        } else if ts.eat_tilde() && ts.eat_word("'s") {
            Some(SubjectRef::SelfObject)
        } else if ts.eat_any_phrase(&[&["that", "spell's"], &["the", "spell's"]]) {
            Some(SubjectRef::Anaphora(AnaphoraRef::ThatSpell))
        } else {
            None
        };
        if let Some(subj) = subj_opt
            && ts.eat_phrase(&["mana", "cost"])
            && ts.eat_word("contains")
            && let Some(sym) = ts.next_mana()
        {
            return Ok(ConditionExpr::ManaCostContains {
                subject: Box::new(subj),
                symbol: sym,
            });
        }
        ts.restore(mcp);
    }

    player_subject::parse_player_or_subject_condition(ts)
}

fn zone_owner_to_player(owner: ZoneOwner) -> Option<PlayerRef> {
    match owner {
        ZoneOwner::You => Some(PlayerRef::You),
        ZoneOwner::Opponent | ZoneOwner::Opponents => Some(PlayerRef::AnyOpponent),
        ZoneOwner::ThatPlayer => Some(PlayerRef::ThatPlayer),
        ZoneOwner::Any | ZoneOwner::Default => Some(PlayerRef::AnyPlayer),
        ZoneOwner::DefendingPlayer => Some(PlayerRef::DefendingPlayer),
        ZoneOwner::TargetOpponent => Some(PlayerRef::TargetOpponent),
        ZoneOwner::TargetPlayer => Some(PlayerRef::TargetPlayer),
        ZoneOwner::EachPlayer | ZoneOwner::All => Some(PlayerRef::EachPlayer),
        ZoneOwner::EnchantedPlayer => Some(PlayerRef::EnchantedPlayer),
        _ => None,
    }
}

fn extract_condition_player(cond: &ConditionExpr) -> Option<PlayerRef> {
    match cond {
        ConditionExpr::PlayerTurnEvent { player, .. }
        | ConditionExpr::SacrificedPermanentThisTurn { player, .. }
        | ConditionExpr::SacrificedCountThisTurn { player, .. }
        | ConditionExpr::CardsLeftGraveyardThisTurn { player, .. }
        | ConditionExpr::FilteredCardsLeftGraveyardThisTurn { player, .. }
        | ConditionExpr::PlayerCheck { player, .. }
        | ConditionExpr::Controls { player, .. }
        | ConditionExpr::ControlsSubject { player, .. }
        | ConditionExpr::PlayerHasCounters { player, .. }
        | ConditionExpr::PlayerPaysCost { player, .. }
        | ConditionExpr::AttackedWithFilterThisTurn { player, .. }
        | ConditionExpr::RingTemptedAtLeast { player, .. }
        | ConditionExpr::PermanentEnteredThisTurn {
            controller: player, ..
        }
        | ConditionExpr::DieRollExtremeResult { player, .. }
        | ConditionExpr::UnlockedDoorsAtLeast { player, .. }
        | ConditionExpr::PutCountersOnObjectsThisWay { player, .. }
        | ConditionExpr::PutCountersCountThisWay { player, .. }
        | ConditionExpr::ControlDistinctCreaturesFromList { player, .. }
        | ConditionExpr::PutObjectsIntoZoneThisWay { player, .. }
        | ConditionExpr::PlayerPutCardIntoZoneThisWay { player, .. }
        | ConditionExpr::DidntDiscardCountThisWay { player, .. }
        | ConditionExpr::CastSpellOrPutPermanentLastTurn { player, .. }
        | ConditionExpr::PlayerChoseOption { player, .. } => Some(*player),
        ConditionExpr::SubjectMatches { subject, .. } => match subject.as_ref() {
            SubjectRef::Player(p) => Some(*p),
            _ => None,
        },
        ConditionExpr::Or(lhs, rhs) | ConditionExpr::And(lhs, rhs) => {
            let lp = extract_condition_player(lhs)?;
            let rp = extract_condition_player(rhs)?;
            (lp == rp).then_some(lp)
        }
        _ => None,
    }
}

fn try_parse_first_time_condition(ts: &mut TokenStream<'_>) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();
    if !ts.eat_any_phrase(&[
        &["it's", "the", "first", "time"],
        &["this", "is", "the", "first", "time"],
    ]) {
        return None;
    }
    let after_head = ts.checkpoint();
    let _ = ts.eat_any_phrase(&[&["one", "or", "more"], &["a"], &["an"]]);
    if let Some(kind) = eat_optional_counter_kind(ts)
        && ts.eat_any_phrase(&[
            &["have", "been", "put", "on"],
            &["has", "been", "put", "on"],
            &["were", "put", "on"],
            &["was", "put", "on"],
        ])
        && let Ok(subj) = try_parse(ts, parse_subject_ref)
        && !matches!(subj, SubjectRef::Player(_))
        && ts.eat_phrase(&["this", "turn"])
    {
        let kind_opt = (kind != CounterKind::Any).then_some(kind);
        return Some(ConditionExpr::SubjectCheck {
            subject: Box::new(subj),
            kind: SubjectConditionKind::FirstTimeCountersPutThisTurn(kind_opt),
        });
    }
    ts.restore(after_head);
    if let Ok(subj) = try_parse(ts, parse_subject_ref)
        && !matches!(subj, SubjectRef::Player(_))
        && ts.eat_any_phrase(&[
            &["has", "become", "tapped"],
            &["becomes", "tapped"],
            &["became", "tapped"],
        ])
        && ts.eat_phrase(&["this", "turn"])
    {
        return Some(ConditionExpr::SubjectCheck {
            subject: Box::new(subj),
            kind: SubjectConditionKind::FirstTimeTappedThisTurn,
        });
    }
    ts.restore(cp);
    None
}

fn try_parse_coin_flip_condition(ts: &mut TokenStream<'_>) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();
    if ts.eat_word("you") {
        if ts.eat_any_word(&["win", "won"]) {
            if ts.eat_any_phrase(&[
                &["all", "the", "flips"],
                &["all", "of", "the", "flips"],
                &["all", "flips"],
            ]) {
                return Some(ConditionExpr::Flag(ConditionFlag::WonAllCoinFlips));
            }
            let ncp = ts.checkpoint();
            if let Some(n) = ts.next_number(false) {
                let op = eat_suffix_cmp_op(ts, true, true);
                if ts.eat_any_word(&["flips", "flip"]) {
                    let _ = ts.eat_phrase(&["this", "way"]);
                    return Some(player_check(
                        PlayerRef::You,
                        PlayerConditionKind::WonCoinFlips {
                            op,
                            count: u8::try_from(n.max(1)).unwrap_or(1),
                        },
                    ));
                }
            }
            ts.restore(ncp);
            if ts.eat_any_phrase(&[&["the", "flip"], &["a", "flip"]]) || at_cond_boundary(ts) {
                return Some(player_check(
                    PlayerRef::You,
                    PlayerConditionKind::WonCoinFlip,
                ));
            }
        }
        if ts.eat_any_word(&["lose", "lost"])
            && (ts.eat_any_phrase(&[&["the", "flip"], &["a", "flip"]]) || at_cond_boundary(ts))
        {
            return Some(player_check(
                PlayerRef::You,
                PlayerConditionKind::LostCoinFlip,
            ));
        }
        ts.restore(cp);
    }
    if let Ok(player) = try_parse(ts, parse_player_ref)
        && player != PlayerRef::You
    {
        if ts.eat_any_word(&["win", "wins", "won"])
            && ts.eat_any_phrase(&[&["the", "flip"], &["a", "flip"]])
        {
            return Some(player_check(player, PlayerConditionKind::WonCoinFlip));
        }
        if ts.eat_any_word(&["lose", "loses", "lost"])
            && ts.eat_any_phrase(&[&["the", "flip"], &["a", "flip"]])
        {
            return Some(player_check(player, PlayerConditionKind::LostCoinFlip));
        }
    }
    ts.restore(cp);
    let _ = ts.eat_any_phrase(&[&["the", "coin"], &["it"]]);
    if ts.eat_any_phrase(&[&["comes", "up"], &["came", "up"]]) {
        if ts.eat_word("heads") {
            return Some(ConditionExpr::Flag(ConditionFlag::CoinCameUpHeads));
        }
        if ts.eat_word("tails") {
            return Some(not_cond(ConditionExpr::Flag(
                ConditionFlag::CoinCameUpHeads,
            )));
        }
    }
    ts.restore(cp);
    None
}

fn try_parse_top_card_condition(ts: &mut TokenStream<'_>) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();
    if !ts.eat_phrase(&["the", "top", "card", "of"]) {
        return None;
    }
    let Ok(zone) = try_parse(ts, parse_zone_ref) else {
        ts.restore(cp);
        return None;
    };
    let negated = if ts.eat_word("is") {
        ts.eat_word("not")
    } else if ts.eat_word("isn't") {
        true
    } else {
        ts.restore(cp);
        return None;
    };
    let flt = if let Ok(f) = try_parse(ts, parse_object_filter) {
        f
    } else if ts.eat_word("colorless") {
        ObjectFilter {
            color_arity: Some(ColorArity::Colorless),
            any_card: true,
            ..Default::default()
        }
    } else if ts.eat_word("multicolored") {
        ObjectFilter {
            color_arity: Some(ColorArity::Multicolored),
            any_card: true,
            ..Default::default()
        }
    } else if let Some(color) = ts
        .peek_word()
        .map(str::to_ascii_lowercase)
        .as_deref()
        .and_then(lookup_color)
    {
        let _ = ts.next_tok();
        ObjectFilter {
            any_colors: color,
            any_card: true,
            ..Default::default()
        }
    } else {
        ts.restore(cp);
        return None;
    };
    let cond = ConditionExpr::TopCardMatches {
        zone,
        filter: Box::new(flt),
    };
    Some(if negated { not_cond(cond) } else { cond })
}

pub(super) fn at_cond_boundary(ts: &TokenStream<'_>) -> bool {
    matches!(
        ts.peek().map(|t| &t.kind),
        None | Some(crate::v2::lexer::TokenKind::Comma | crate::v2::lexer::TokenKind::Period)
    ) || ts
        .peek_word()
        .is_some_and(|w| w.eq_ignore_ascii_case("and") || w.eq_ignore_ascii_case("or"))
}
