//! Extended zone-operation and counter-movement verb helpers for `v2`.
//!
//! Keeps `clause/zone_verbs.rs` well below the 2,500 LOC ceiling while adding strictly-typed
//! parsers for `put the rest/all/those/top ...`, `put <subj> <dest1> or <dest2>`,
//! `sacrifice half the <flt>`, `move all/any number of counters ... onto a second target ...`,
//! `exile the bottom/top ...`, and `return the top <flt> of <zone>`.

use crate::ast::Rounding;
use crate::v2::filter::{
    parse_counter_kind, parse_keyword_list, parse_object_filter, parse_subject_ref,
    parse_zone_dest, parse_zone_ref,
};
use crate::v2::ir::{
    AnaphoraRef, ChoiceKind, CountSpec, CounterKind, Duration, Effect, EntryModifiers,
    FilterPredicate, ObjectFilter, ObjectMutation, PlayerRef, PriorActionKind, Replacement,
    SubjectRef, TargetCount, ValueExpr, ZoneDest, ZoneKind, ZoneOpKind, ZoneOwner, ZoneRef,
};
use crate::v2::parser::{PResult, TokenStream, try_parse};
use crate::v2::value::parse_value_expr;

use super::{
    all_zone_cards_subject, apply_replacement, counted_zone_op, eat_rounding, exact_count,
    exile_zone_op, move_zone_op, mutate_obj, prompt_choice, shuffled_zone_dest, simple_zone_dest,
    simple_zone_op, zone_cards_subject,
};

/// Mark a `"those <flt>"` or `"<flt> from among them"` filter as drawn from the prior
/// action's card set whenever it does not already carry a prior-action predicate or
/// explicit zone/controller anchor.
fn mark_among_prior_cards(flt: &mut ObjectFilter) {
    let has_prior = flt.predicates.iter().any(|p| {
        matches!(
            p,
            FilterPredicate::AmongPriorCards | FilterPredicate::AffectedByPriorAction(_)
        )
    });
    if !has_prior && flt.zones.is_empty() && flt.controller.is_none() {
        flt.predicates.push(FilterPredicate::AmongPriorCards);
    }
}

/// Parse trailing `under <owner> control` qualifiers that `parse_zone_dest` may leave unconsumed.
pub(super) fn parse_trailing_under_control(ts: &mut TokenStream<'_>, dest: &mut ZoneDest) {
    const TABLE: &[(&[&str], ZoneOwner)] = &[
        (&["under", "their", "control"], ZoneOwner::ThatPlayer),
        (
            &["under", "that", "player's", "control"],
            ZoneOwner::ThatPlayer,
        ),
        (
            &["under", "an", "opponent's", "control"],
            ZoneOwner::Opponent,
        ),
        (
            &["under", "target", "player's", "control"],
            ZoneOwner::TargetPlayer,
        ),
        (
            &["under", "target", "opponent's", "control"],
            ZoneOwner::TargetOpponent,
        ),
        (
            &["under", "the", "control", "of", "that", "card's", "owner"],
            ZoneOwner::ItsOwner,
        ),
        (&["under", "its", "owner's", "control"], ZoneOwner::ItsOwner),
        (
            &["under", "their", "owners'", "control"],
            ZoneOwner::TheirOwners,
        ),
        (&["under", "your", "control"], ZoneOwner::You),
    ];
    if let Some(owner) = TABLE
        .iter()
        .find_map(|&(phrase, owner)| ts.eat_phrase(phrase).then_some(owner))
    {
        dest.under_control = Some(owner);
    }
}

/// Parse a single constant-count trailing `with <N> [additional] <kind> counter(s) on it/them`
/// entry modifier after a `return` or `put` onto the battlefield when `modifiers.with_counter` is
/// not yet set. Dynamic counts (e.g., `X`, `a number of ... equal to ...`) and multi-counter entry
/// replacements are intentionally left unconsumed so they fail closed rather than downgrading an
/// entry replacement effect into a post-ETB `PutCounters` mutation.
pub(super) fn parse_trailing_with_counters(
    ts: &mut TokenStream<'_>,
    modifiers: &mut EntryModifiers,
) {
    let cp = ts.checkpoint();
    let prev = modifiers.with_counter.clone();
    let mut extra = Vec::new();
    parse_trailing_with_counters_ext(
        ts,
        &SubjectRef::Anaphora(AnaphoraRef::It),
        modifiers,
        &mut extra,
    );
    if !extra.is_empty() {
        modifiers.with_counter = prev;
        ts.restore(cp);
    }
}

/// Parse trailing `with <val> [additional] <kind> counter(s) [and a <kw> counter] on it/them`
/// entry modifiers after a `return` or `put` onto the battlefield.
pub(super) fn parse_trailing_with_counters_ext(
    ts: &mut TokenStream<'_>,
    subject: &SubjectRef,
    modifiers: &mut EntryModifiers,
    extra: &mut Vec<Effect>,
) {
    let cp = ts.checkpoint();
    if !ts.eat_word("with") {
        return;
    }
    // `with the noted number and kind of counters on (it|them)` (`Tawnos's Coffin`)
    if ts.eat_phrase(&["the", "noted", "number", "and", "kind", "of", "counters"])
        && ts.eat_any_phrase(&[&["on", "it"], &["on", "them"]])
    {
        extra.push(mutate_obj(
            subject.clone(),
            ObjectMutation::EnterWithNotedCounters,
            Duration::Instant,
        ));
        return;
    }
    // `with a number of [additional] <kind> counters on (it|them) equal to (that result | <val>)` (`Grave Endeavor`)
    {
        let ncp = ts.checkpoint();
        if ts.eat_phrase(&["a", "number", "of"]) {
            let additional = ts.eat_word("additional");
            if let Ok(kind) = try_parse(ts, parse_counter_kind)
                && ts.eat_any_word(&["counters", "counter"])
                && ts.eat_any_phrase(&[&["on", "it"], &["on", "them"]])
                && ts.eat_phrase(&["equal", "to"])
            {
                let count_opt = if ts.eat_phrase(&["that", "result"]) {
                    Some(ValueExpr::PriorActionCount(PriorActionKind::DieRollResult))
                } else {
                    try_parse(ts, parse_value_expr).ok()
                };
                if let Some(count) = count_opt {
                    extra.push(apply_replacement(
                        Replacement::EntersWithCounters {
                            subject: Some(subject.clone()),
                            kind,
                            count,
                            additional,
                        },
                        Duration::Instant,
                    ));
                    return;
                }
            }
        }
        ts.restore(ncp);
    }
    let mut pairs: Vec<(ValueExpr, CounterKind, bool, bool)> = Vec::new();
    loop {
        let icp = ts.checkpoint();
        if !pairs.is_empty() && !ts.eat_word("and") {
            ts.restore(icp);
            break;
        }
        let mut additional = false;
        let mut fewer = false;
        let count_opt = if ts.eat_phrase(&["an", "additional"]) {
            additional = true;
            Some(ValueExpr::Const(1))
        } else if ts.eat_any_word(&["a", "an", "another"]) {
            Some(ValueExpr::Const(1))
        } else if let Ok(v) = try_parse(ts, parse_value_expr) {
            if ts.eat_word("additional") {
                additional = true;
            } else if ts.eat_word("fewer") {
                fewer = true;
            }
            Some(v)
        } else {
            None
        };
        if let Some(cnt) = count_opt
            && let Ok(kind) = try_parse(ts, parse_counter_kind)
            && ts.eat_any_word(&["counters", "counter"])
        {
            pairs.push((cnt, kind, additional, fewer));
            continue;
        }
        ts.restore(icp);
        break;
    }
    if !pairs.is_empty() && ts.eat_any_phrase(&[&["on", "it"], &["on", "them"]]) {
        for (cnt, kind, additional, fewer) in pairs {
            if fewer {
                extra.push(apply_replacement(
                    Replacement::EntersWithFewerCounters {
                        subject: Some(subject.clone()),
                        kind,
                        count: cnt,
                    },
                    Duration::Instant,
                ));
            } else if modifiers.with_counter.is_none()
                && !additional
                && let ValueExpr::Const(n) = cnt
                && n >= 1
                && let Ok(u) = u16::try_from(n)
            {
                modifiers.with_counter = Some((kind, u));
            } else {
                extra.push(apply_replacement(
                    Replacement::EntersWithCounters {
                        subject: Some(subject.clone()),
                        kind: kind.clone(),
                        count: cnt,
                        additional,
                    },
                    Duration::Instant,
                ));
            }
        }
        return;
    }
    ts.restore(cp);
}

pub(super) struct TrailingBattlefieldMods {
    pub(super) defending: Option<PlayerRef>,
    pub(super) or_planeswalker_or_battle: bool,
    pub(super) blocked: Option<SubjectRef>,
    pub(super) extra: Vec<Effect>,
}

/// Parse trailing battlefield entry modifiers (`tapped and attacking [defending]`,
/// `blocking <subj>`, `with <val> [additional] <kind> counters on it`, `and gains <kws> [dur]`).
pub(super) fn parse_trailing_battlefield_mods(
    ts: &mut TokenStream<'_>,
    subject: &SubjectRef,
    dest: &mut ZoneDest,
    modifiers: &mut EntryModifiers,
) -> TrailingBattlefieldMods {
    let mut extra = Vec::new();
    let mut defending = None;
    let mut or_planeswalker_or_battle = false;
    let mut blocked = None;
    if dest.zone != ZoneKind::Battlefield {
        return TrailingBattlefieldMods {
            defending,
            or_planeswalker_or_battle,
            blocked,
            extra,
        };
    }
    parse_trailing_under_control(ts, dest);
    if ts.eat_phrase(&["tapped", "and", "attacking"]) {
        modifiers.tapped = true;
        modifiers.attacking = true;
    } else if ts.eat_phrase(&["and", "attacking"]) || ts.eat_word("attacking") {
        modifiers.attacking = true;
    } else if ts.eat_phrase(&["and", "tapped"]) || ts.eat_word("tapped") {
        modifiers.tapped = true;
    }
    if modifiers.attacking {
        let (def, opb) = super::subject_verbs::parse_optional_defending_player(ts);
        defending = def;
        or_planeswalker_or_battle = opb;
    } else if ts.eat_word("blocking") {
        let bcp = ts.checkpoint();
        if let Ok(b) = try_parse(ts, parse_subject_ref) {
            blocked = Some(b);
        } else {
            ts.restore(bcp);
        }
    }
    parse_trailing_under_control(ts, dest);
    // Optional `attached to <subj>` (`Tawnos's Coffin`, `Takklemaggot`)
    {
        let acp = ts.checkpoint();
        if ts.eat_phrase(&["attached", "to"])
            && let Ok(host) = try_parse(ts, parse_subject_ref)
        {
            modifiers.attached_to = Some(Box::new(host));
        } else {
            ts.restore(acp);
        }
    }
    // Optional `as a non-Aura enchantment` (`Takklemaggot`)
    if ts.eat_phrase(&["as", "a", "non-aura", "enchantment"]) {
        extra.push(mutate_obj(
            subject.clone(),
            ObjectMutation::EnterAsNonAuraEnchantment,
            Duration::Permanent,
        ));
    }
    parse_trailing_with_counters_ext(ts, subject, modifiers, &mut extra);
    {
        let acp = ts.checkpoint();
        if ts.eat_phrase(&["and", "a"]) || ts.eat_phrase(&["and", "an"]) {
            if let Ok(kind) = try_parse(ts, parse_counter_kind)
                && ts.eat_any_word(&["counter", "counters"])
                && ts.eat_any_phrase(&[&["on", "it"], &["on", "them"]])
            {
                extra.push(apply_replacement(
                    Replacement::EntersWithCounters {
                        subject: Some(subject.clone()),
                        kind: kind.clone(),
                        count: ValueExpr::Const(1),
                        additional: false,
                    },
                    Duration::Instant,
                ));
            } else {
                ts.restore(acp);
            }
        }
    }
    {
        let gcp = ts.checkpoint();
        let _ = ts.eat_comma();
        if ts.eat_any_phrase(&[&["and", "gains"], &["and", "gain"]])
            && let Ok((kws, _)) = try_parse(ts, parse_keyword_list)
            && !kws.is_empty()
        {
            let dur = super::subject_combat::parse_trailing_duration(ts)
                .unwrap_or(Duration::UntilEndOfTurn);
            extra.push(mutate_obj(
                subject.clone(),
                ObjectMutation::GrantKeywords(kws),
                dur,
            ));
        } else {
            ts.restore(gcp);
        }
    }
    TrailingBattlefieldMods {
        defending,
        or_planeswalker_or_battle,
        blocked,
        extra,
    }
}

/// Parse extended `put(s)` clauses before general `put <subj> <dest>` dispatch.
pub(super) fn try_parse_put_ext(
    ts: &mut TokenStream<'_>,
    actor: PlayerRef,
) -> Option<PResult<(Vec<Effect>, ())>> {
    // 0a. `put(s) the last cards <player> looked at this way on top [in any order]` (`Lim-Dûl's Vault`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["the", "last", "cards"])
            && let Ok(looker) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && ts.eat_phrase(&["looked", "at", "this", "way", "on", "top"])
        {
            let _ = ts.eat_phrase(&["in", "any", "order"]);
            return Some(Ok((
                vec![super::mutate_player(
                    looker,
                    crate::v2::ir::PlayerMutation::PutLastLookedCardsOnTopInAnyOrder,
                    Duration::Instant,
                )],
                (),
            )));
        }
        ts.restore(cp);
    }

    // 0b. `put(s) enchanted creature card <dest> [battlefield mods]` (`Dance of the Dead`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["enchanted", "creature", "card"])
            && let Ok((mut dest, mut modifiers)) = try_parse(ts, parse_zone_dest)
        {
            let subject = SubjectRef::Anaphora(AnaphoraRef::EnchantedCreature);
            let bf = parse_trailing_battlefield_mods(ts, &subject, &mut dest, &mut modifiers);
            let mut out = vec![move_zone_op(
                actor,
                subject,
                Vec::new(),
                dest,
                modifiers,
                None,
            )];
            out.extend(bf.extra);
            return Some(Ok((out, ())));
        }
        ts.restore(cp);
    }

    // 0. `put(s) your/their choice of a counter from among <k1>, <k2>, ..., and <kN> on <subj>`
    {
        let cp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["your", "choice", "of", "a", "counter", "from", "among"],
            &["their", "choice", "of", "a", "counter", "from", "among"],
            &["a", "counter", "from", "among"],
        ]) {
            let mut kinds = Vec::new();
            while let Ok(k) = try_parse(ts, parse_counter_kind) {
                kinds.push(k);
                let scp = ts.checkpoint();
                let had_comma = ts.eat_comma();
                let had_conj = ts.eat_any_word(&["and", "or"]);
                if !had_comma && !had_conj {
                    ts.restore(scp);
                    break;
                }
            }
            if !kinds.is_empty()
                && ts.eat_any_word(&["on", "onto"])
                && let Ok(subject) = try_parse(ts, parse_subject_ref)
            {
                return Some(Ok((
                    vec![prompt_choice(
                        actor,
                        ChoiceKind::ChooseCounterFromList { subject, kinds },
                    )],
                    (),
                )));
            }
        }
        ts.restore(cp);
    }

    // 1. `put(s) those counters on <subj>`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["those", "counters", "on"])
            && let Ok(to) = try_parse(ts, parse_subject_ref)
        {
            return Some(Ok((
                vec![mutate_obj(
                    SubjectRef::SelfObject,
                    ObjectMutation::MoveCounters {
                        from: Box::new(SubjectRef::SelfObject),
                        to: Box::new(to),
                        kind: CounterKind::Any,
                        count: Some(ValueExpr::PriorActionCount(PriorActionKind::ThatMany)),
                        any_number: false,
                    },
                    Duration::Instant,
                )],
                (),
            )));
        }
        ts.restore(cp);
    }

    // 2. `put(s) that number of <kind> counters on <subj>`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["that", "number", "of"])
            && let Ok(kind) = try_parse(ts, parse_counter_kind)
            && ts.eat_any_word(&["counters", "counter"])
            && ts.eat_word("on")
            && let Ok(subject) = try_parse(ts, parse_subject_ref)
        {
            return Some(Ok((
                vec![mutate_obj(
                    subject,
                    ObjectMutation::PutCounters {
                        kind,
                        count: ValueExpr::PriorActionCount(PriorActionKind::ThatMany),
                    },
                    Duration::Instant,
                )],
                (),
            )));
        }
        ts.restore(cp);
    }

    // 3. `put(s) the rest of [the [exiled|revealed] | those [exiled|revealed]] cards [revealed/exiled this way] <dest>`
    //    and `put(s) the other cards (exiled|revealed) this way <dest>`
    {
        let cp = ts.checkpoint();
        let matched_rest = (ts.eat_phrase(&["the", "rest", "of"])
            && ts.eat_any_phrase(&[
                &["the", "cards", "revealed", "this", "way"],
                &["the", "cards", "exiled", "this", "way"],
                &["the", "revealed", "cards"],
                &["the", "exiled", "cards"],
                &["those", "revealed", "cards"],
                &["those", "exiled", "cards"],
                &["those", "cards"],
            ]))
            || ts.eat_any_phrase(&[
                &["the", "other", "cards", "exiled", "this", "way"],
                &["the", "other", "cards", "revealed", "this", "way"],
            ]);
        if matched_rest && let Ok((mut dest, modifiers)) = try_parse(ts, parse_zone_dest) {
            parse_trailing_under_control(ts, &mut dest);
            return Some(Ok((
                vec![move_zone_op(
                    actor,
                    SubjectRef::Anaphora(AnaphoraRef::TheRest),
                    Vec::new(),
                    dest,
                    modifiers,
                    None,
                )],
                (),
            )));
        }
        ts.restore(cp);
    }

    // 4. `put(s) all the [revealed | nonland | land] cards ... <dest> [and the rest <dest2>]`
    {
        let cp = ts.checkpoint();
        if ts.eat_word("all") {
            let _ = ts.eat_word("the");
            let mut from = Vec::new();
            let subj_opt = if ts.eat_phrase(&["cards", "revealed", "this", "way"])
                && ts.eat_word("that")
                && ts.eat_phrase(&["weren't", "put"])
                && ts.eat_word("onto")
                && ts.eat_phrase(&["the", "battlefield"])
            {
                Some(SubjectRef::Anaphora(AnaphoraRef::TheRest))
            } else if ts.eat_phrase(&["revealed", "cards", "not", "cast", "this", "way"]) {
                Some(SubjectRef::All(Box::new(ObjectFilter {
                    any_card: true,
                    predicates: vec![FilterPredicate::AffectedByPriorAction(
                        PriorActionKind::RevealedThisWay,
                    )],
                    ..Default::default()
                })))
            } else if ts.eat_any_phrase(&[
                &["cards", "from", "the", "pile", "of", "your", "choice"],
                &["cards", "from", "the", "pile", "of", "their", "choice"],
            ]) {
                Some(SubjectRef::Anaphora(AnaphoraRef::OnePile))
            } else if ts.eat_phrase(&["nonland", "cards", "chosen", "this", "way"]) {
                Some(SubjectRef::All(Box::new(ObjectFilter {
                    any_card: true,
                    forbidden_types: crate::ast::CardTypeMask::LAND,
                    ..Default::default()
                })))
            } else if ts.eat_phrase(&["land", "cards", "chosen", "this", "way"]) {
                Some(SubjectRef::All(Box::new(ObjectFilter {
                    any_types: crate::ast::CardTypeMask::LAND,
                    ..Default::default()
                })))
            } else if ts.eat_phrase(&["cards", "from"])
                && let Ok(zr) = try_parse(ts, parse_zone_ref)
            {
                from.push(zr);
                Some(all_zone_cards_subject(zr))
            } else {
                None
            };
            if let Some(subject) = subj_opt
                && let Ok((mut dest, modifiers)) = try_parse(ts, parse_zone_dest)
            {
                parse_trailing_under_control(ts, &mut dest);
                let mut out = vec![move_zone_op(actor, subject, from, dest, modifiers, None)];
                append_optional_and_the_rest(ts, actor, &mut out);
                return Some(Ok((out, ())));
            }
        }
        ts.restore(cp);
    }

    // 5. `put(s) those <flt> <dest> [and the rest <dest2>]`
    {
        let cp = ts.checkpoint();
        if ts.eat_word("those")
            && let Ok(mut flt) = try_parse(ts, parse_object_filter)
            && let Ok((mut dest, modifiers)) = try_parse(ts, parse_zone_dest)
        {
            parse_trailing_under_control(ts, &mut dest);
            let subj = if flt
                == (ObjectFilter {
                    any_card: true,
                    ..Default::default()
                }) {
                SubjectRef::Anaphora(AnaphoraRef::ThoseCards)
            } else if flt
                == (ObjectFilter {
                    any_types: crate::ast::CardTypeMask::CREATURE,
                    ..Default::default()
                })
            {
                SubjectRef::Anaphora(AnaphoraRef::ThoseCreatures)
            } else if flt
                == (ObjectFilter {
                    any_permanent: true,
                    ..Default::default()
                })
            {
                SubjectRef::Anaphora(AnaphoraRef::ThosePermanents)
            } else {
                mark_among_prior_cards(&mut flt);
                SubjectRef::All(Box::new(flt))
            };
            let mut out = vec![move_zone_op(actor, subj, Vec::new(), dest, modifiers, None)];
            append_optional_and_the_rest(ts, actor, &mut out);
            return Some(Ok((out, ())));
        }
        ts.restore(cp);
    }

    // 6. `put(s) the top <flt> of <zone> <dest>` AND `put(s) the top <val> cards of <zone> <dest>`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["the", "top"]) {
            let num_cp = ts.checkpoint();
            if let Ok(cnt) = try_parse(ts, parse_value_expr)
                && ts.eat_any_word(&["cards", "card"])
                && ts.eat_word("of")
                && let Ok(zr) = try_parse(ts, parse_zone_ref)
                && let Ok((mut dest, modifiers)) = try_parse(ts, parse_zone_dest)
            {
                parse_trailing_under_control(ts, &mut dest);
                return Some(Ok((
                    vec![move_zone_op(
                        actor,
                        zone_cards_subject(zr),
                        vec![zr],
                        dest,
                        modifiers,
                        Some(exact_count(cnt)),
                    )],
                    (),
                )));
            }
            ts.restore(num_cp);
            if let Ok(flt) = try_parse(ts, parse_object_filter)
                && ts.eat_word("of")
                && let Ok(zr) = try_parse(ts, parse_zone_ref)
                && let Ok((mut dest, modifiers)) = try_parse(ts, parse_zone_dest)
            {
                parse_trailing_under_control(ts, &mut dest);
                return Some(Ok((
                    vec![move_zone_op(
                        actor,
                        SubjectRef::Group(Box::new(flt)),
                        vec![zr],
                        dest,
                        modifiers,
                        Some(exact_count(ValueExpr::Const(1))),
                    )],
                    (),
                )));
            }
        }
        ts.restore(cp);
    }

    // 7. `put(s) [the cards in] that pile <dest> [and (the other [pile] | the rest) <dest2>]`
    {
        let cp = ts.checkpoint();
        if ts.eat_any_phrase(&[&["the", "cards", "in", "that", "pile"], &["that", "pile"]])
            && let Ok((mut d1, m1)) = try_parse(ts, parse_zone_dest)
        {
            parse_trailing_under_control(ts, &mut d1);
            let mut out = vec![move_zone_op(
                actor,
                SubjectRef::Anaphora(AnaphoraRef::OnePile),
                Vec::new(),
                d1,
                m1,
                None,
            )];
            let ocp = ts.checkpoint();
            if ts.eat_any_phrase(&[
                &["and", "the", "other", "pile"],
                &["and", "the", "other"],
                &["and", "the", "rest"],
            ]) && let Ok((mut d2, m2)) = try_parse(ts, parse_zone_dest)
            {
                parse_trailing_under_control(ts, &mut d2);
                out.push(move_zone_op(
                    actor,
                    SubjectRef::Anaphora(AnaphoraRef::OtherPile),
                    Vec::new(),
                    d2,
                    m2,
                    None,
                ));
            } else {
                ts.restore(ocp);
            }
            return Some(Ok((out, ())));
        }
        ts.restore(cp);
    }

    // 8. `put(s) a card from the chosen pile <dest>`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["a", "card", "from", "the", "chosen", "pile"])
            && let Ok((mut dest, modifiers)) = try_parse(ts, parse_zone_dest)
        {
            parse_trailing_under_control(ts, &mut dest);
            return Some(Ok((
                vec![move_zone_op(
                    actor,
                    SubjectRef::Anaphora(AnaphoraRef::OnePile),
                    Vec::new(),
                    dest,
                    modifiers,
                    Some(exact_count(ValueExpr::Const(1))),
                )],
                (),
            )));
        }
        ts.restore(cp);
    }

    // 9. `put(s) the same number (and kind of counters | of each kind of counter) on <subj>`
    {
        let cp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &[
                "the", "same", "number", "and", "kind", "of", "counters", "on",
            ],
            &[
                "the", "same", "number", "of", "each", "kind", "of", "counter", "on",
            ],
        ]) && let Ok(subject) = try_parse(ts, parse_subject_ref)
        {
            return Some(Ok((
                vec![mutate_obj(
                    subject,
                    ObjectMutation::PutCounters {
                        kind: CounterKind::Any,
                        count: ValueExpr::PriorActionCount(PriorActionKind::ThatMany),
                    },
                    Duration::Instant,
                )],
                (),
            )));
        }
        ts.restore(cp);
    }

    // 10. Extended counter-placement `put(s)` forms
    {
        let cp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["an", "additional", "counter", "of", "that", "kind", "on"],
            &["a", "counter", "of", "that", "kind", "on"],
        ]) {
            let subj = if ts.eat_any_phrase(&[
                &["either", "of", "those", "tokens"],
                &["either", "of", "them"],
            ]) {
                SubjectRef::Anaphora(AnaphoraRef::Them)
            } else if let Ok(s) = try_parse(ts, parse_subject_ref) {
                s
            } else {
                ts.restore(cp);
                return None;
            };
            return Some(Ok((
                vec![mutate_obj(
                    subj,
                    ObjectMutation::PutCounters {
                        kind: CounterKind::Any,
                        count: ValueExpr::Const(1),
                    },
                    Duration::Instant,
                )],
                (),
            )));
        }
        ts.restore(cp);
        if ts.eat_any_phrase(&[&["your", "choice", "of"], &["their", "choice", "of"]])
            && ts.eat_any_word(&["a", "an"])
            && let Ok(k1) = try_parse(ts, parse_counter_kind)
            && ts.eat_phrase(&["counter", "or", "a", "counter", "of", "that", "kind", "on"])
            && let Ok(subject) = try_parse(ts, parse_subject_ref)
        {
            return Some(Ok((
                vec![prompt_choice(
                    actor,
                    ChoiceKind::ChooseBranch(vec![
                        vec![mutate_obj(
                            subject.clone(),
                            ObjectMutation::PutCounters {
                                kind: k1,
                                count: ValueExpr::Const(1),
                            },
                            Duration::Instant,
                        )],
                        vec![mutate_obj(
                            subject,
                            ObjectMutation::PutCounters {
                                kind: CounterKind::Any,
                                count: ValueExpr::Const(1),
                            },
                            Duration::Instant,
                        )],
                    ]),
                )],
                (),
            )));
        }
        ts.restore(cp);
        if ts.eat_phrase(&[
            "one", "of", "each", "of", "those", "kinds", "of", "counters", "on",
        ]) && let Ok(subject) = try_parse(ts, parse_subject_ref)
        {
            return Some(Ok((
                vec![mutate_obj(
                    subject,
                    ObjectMutation::PutCounters {
                        kind: CounterKind::Any,
                        count: ValueExpr::Const(1),
                    },
                    Duration::Instant,
                )],
                (),
            )));
        }
        ts.restore(cp);
        if ts.eat_phrase(&["an", "additional"])
            && let Ok(kind) = try_parse(ts, parse_counter_kind)
            && ts.eat_any_word(&["counter", "counters"])
            && ts.eat_word("on")
            && let Ok(subject) = try_parse(ts, parse_subject_ref)
        {
            return Some(Ok((
                vec![mutate_obj(
                    subject,
                    ObjectMutation::PutCounters {
                        kind,
                        count: ValueExpr::Const(1),
                    },
                    Duration::Instant,
                )],
                (),
            )));
        }
        ts.restore(cp);
        if ts.eat_phrase(&["up", "to"])
            && let Ok(count) = try_parse(ts, parse_value_expr)
            && let Ok(kind) = try_parse(ts, parse_counter_kind)
            && ts.eat_any_word(&["counters", "counter"])
            && ts.eat_word("on")
            && let Ok(subject) = try_parse(ts, parse_subject_ref)
        {
            return Some(Ok((
                vec![mutate_obj(
                    subject,
                    ObjectMutation::PutUpToCounters { kind, count },
                    Duration::Instant,
                )],
                (),
            )));
        }
        ts.restore(cp);
        if let Ok(kind) = try_parse(ts, parse_counter_kind)
            && ts.eat_any_word(&["counters", "counter"])
            && ts.eat_word("on")
            && let Ok(subject) = try_parse(ts, parse_subject_ref)
            && ts.eat_phrase(&["equal", "to"])
            && let Ok(count) = try_parse(ts, parse_value_expr)
        {
            return Some(Ok((
                vec![mutate_obj(
                    subject,
                    ObjectMutation::PutCounters { kind, count },
                    Duration::Instant,
                )],
                (),
            )));
        }
        ts.restore(cp);
        if ts.eat_phrase(&["that", "many"])
            && let Ok(k1) = try_parse(ts, parse_counter_kind)
            && ts.eat_phrase(&["counters", "or"])
            && let Ok(k2) = try_parse(ts, parse_counter_kind)
            && ts.eat_phrase(&["counters", "on"])
            && let is_indef_singular = matches!(ts.peek_word(), Some("a" | "an"))
            && let Ok(raw_subject) = try_parse(ts, parse_subject_ref)
        {
            let subject = match raw_subject {
                SubjectRef::Group(flt) if is_indef_singular => SubjectRef::Counted {
                    filter: flt,
                    count: CountSpec {
                        count: ValueExpr::Const(1),
                        up_to: false,
                        any_number: false,
                    },
                },
                other => other,
            };
            let cnt = ValueExpr::PriorActionCount(PriorActionKind::ThatMany);
            return Some(Ok((
                vec![prompt_choice(
                    actor,
                    ChoiceKind::ChooseBranch(vec![
                        vec![mutate_obj(
                            subject.clone(),
                            ObjectMutation::PutCounters {
                                kind: k1,
                                count: cnt.clone(),
                            },
                            Duration::Instant,
                        )],
                        vec![mutate_obj(
                            subject,
                            ObjectMutation::PutCounters {
                                kind: k2,
                                count: cnt,
                            },
                            Duration::Instant,
                        )],
                    ]),
                )],
                (),
            )));
        }
        ts.restore(cp);
        if ts.eat_any_word(&["a", "an"])
            && let Ok(first_k) = try_parse(ts, parse_counter_kind)
        {
            if ts.eat_phrase(&["counter", "on", "either", "of", "them"]) {
                return Some(Ok((
                    vec![mutate_obj(
                        SubjectRef::Anaphora(AnaphoraRef::Them),
                        ObjectMutation::PutCounters {
                            kind: first_k,
                            count: ValueExpr::Const(1),
                        },
                        Duration::Instant,
                    )],
                    (),
                )));
            }
            let mut kinds = vec![first_k];
            while ts.eat_comma() || ts.eat_word("or") {
                let _ = ts.eat_word("or");
                if let Ok(k) = try_parse(ts, parse_counter_kind) {
                    kinds.push(k);
                } else {
                    break;
                }
            }
            if kinds.len() >= 2
                && ts.eat_any_word(&["counter", "counters"])
                && ts.eat_word("on")
                && let Ok(subject) = try_parse(ts, parse_subject_ref)
            {
                let branches = kinds
                    .into_iter()
                    .map(|kind| {
                        vec![mutate_obj(
                            subject.clone(),
                            ObjectMutation::PutCounters {
                                kind,
                                count: ValueExpr::Const(1),
                            },
                            Duration::Instant,
                        )]
                    })
                    .collect();
                return Some(Ok((
                    vec![prompt_choice(actor, ChoiceKind::ChooseBranch(branches))],
                    (),
                )));
            }
        }
        ts.restore(cp);
        if (ts.eat_tilde() && ts.eat_word("'s")) || ts.eat_word("its") {
            let kind = try_parse(ts, parse_counter_kind).unwrap_or(CounterKind::Any);
            if ts.eat_any_word(&["counters", "counter"])
                && ts.eat_word("on")
                && let Ok(to) = try_parse(ts, parse_subject_ref)
            {
                return Some(Ok((
                    vec![mutate_obj(
                        SubjectRef::SelfObject,
                        ObjectMutation::MoveCounters {
                            from: Box::new(SubjectRef::SelfObject),
                            to: Box::new(to),
                            kind,
                            count: None,
                            any_number: false,
                        },
                        Duration::Instant,
                    )],
                    (),
                )));
            }
        }
        ts.restore(cp);
    }

    // 11. `put(s) (up to <val> | a power and toughness) [name|ability|art] sticker(s) on <subj>`
    {
        let cp = ts.checkpoint();
        if (ts.eat_phrase(&["a", "power", "and", "toughness", "sticker", "on"])
            || (ts.eat_phrase(&["up", "to"])
                && ts.next_number(false).is_some()
                && ts.eat_any_phrase(&[
                    &["name", "stickers", "on"],
                    &["ability", "stickers", "on"],
                    &["art", "stickers", "on"],
                    &["stickers", "on"],
                ])))
            && let Ok(subject) = try_parse(ts, parse_subject_ref)
        {
            return Some(Ok((
                vec![mutate_obj(
                    subject,
                    ObjectMutation::StateAction(crate::v2::ir::ObjectStateAction::PutSticker),
                    Duration::Permanent,
                )],
                (),
            )));
        }
        ts.restore(cp);
        if ts.eat_phrase(&["one", "of", "those", "cards", "with"]) {
            let matched = (ts.eat_phrase(&["mana", "value"])
                && ts.next_number(false).is_some()
                && ts.eat_phrase(&["or", "less"]))
                || ts.eat_phrase(&["that", "name"]);
            if matched && let Ok((mut dest, modifiers)) = try_parse(ts, parse_zone_dest) {
                parse_trailing_under_control(ts, &mut dest);
                let _ = ts.eat_phrase(&["instead", "of", "putting", "it", "into", "your", "hand"]);
                return Some(Ok((
                    vec![move_zone_op(
                        actor,
                        SubjectRef::OneOfThem(ValueExpr::Const(1)),
                        Vec::new(),
                        dest,
                        modifiers,
                        None,
                    )],
                    (),
                )));
            }
        }
        ts.restore(cp);
    }

    // 12. Destination-first `put(s) onto the battlefield [...] <subj>`
    {
        let cp = ts.checkpoint();
        if ts.peek_phrase(&["onto", "the", "battlefield"])
            && let Ok((mut dest, modifiers)) = try_parse(ts, parse_zone_dest)
        {
            parse_trailing_under_control(ts, &mut dest);
            let _ = ts.eat_phrase(&["any", "number", "of"]);
            if let Ok(subject) = try_parse(ts, parse_subject_ref) {
                let from = super::parse_from_zone_list(ts).unwrap_or_default();
                return Some(Ok((
                    vec![move_zone_op(actor, subject, from, dest, modifiers, None)],
                    (),
                )));
            }
        }
        ts.restore(cp);
    }

    // 13. `put(s) any number of (them | those <flt> | <flt> [from among them]) <dest> [and the rest <dest2>]`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["any", "number", "of"]) {
            let subj_opt = if ts.eat_word("them") {
                Some(SubjectRef::Anaphora(AnaphoraRef::Them))
            } else if ts.eat_word("those")
                && let Ok(mut flt) = try_parse(ts, parse_object_filter)
            {
                mark_among_prior_cards(&mut flt);
                Some(SubjectRef::Group(Box::new(flt)))
            } else if let Ok(mut flt) = try_parse(ts, parse_object_filter) {
                if ts.eat_phrase(&["from", "among", "them"]) {
                    mark_among_prior_cards(&mut flt);
                }
                Some(SubjectRef::Group(Box::new(flt)))
            } else {
                None
            };
            if let Some(subject) = subj_opt
                && let Ok((mut dest, modifiers)) = try_parse(ts, parse_zone_dest)
            {
                parse_trailing_under_control(ts, &mut dest);
                let mut out = vec![move_zone_op(
                    actor,
                    subject,
                    Vec::new(),
                    dest,
                    modifiers,
                    Some(CountSpec {
                        count: ValueExpr::Const(0),
                        up_to: false,
                        any_number: true,
                    }),
                )];
                append_optional_and_the_rest(ts, actor, &mut out);
                return Some(Ok((out, ())));
            }
        }
        ts.restore(cp);
    }

    // 13b. `put(s) up to <val> of (them | those <flt>) <dest> [and the rest <dest2>]`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["up", "to"])
            && let Ok(count) = try_parse(ts, parse_value_expr)
            && ts.eat_word("of")
        {
            let subj_opt = if ts.eat_word("them") {
                Some(SubjectRef::Anaphora(AnaphoraRef::Them))
            } else if ts.eat_word("those")
                && let Ok(mut flt) = try_parse(ts, parse_object_filter)
            {
                mark_among_prior_cards(&mut flt);
                Some(SubjectRef::Group(Box::new(flt)))
            } else {
                None
            };
            if let Some(subject) = subj_opt
                && let Ok((mut dest, modifiers)) = try_parse(ts, parse_zone_dest)
            {
                parse_trailing_under_control(ts, &mut dest);
                let mut out = vec![move_zone_op(
                    actor,
                    subject,
                    Vec::new(),
                    dest,
                    modifiers,
                    Some(CountSpec {
                        count,
                        up_to: true,
                        any_number: false,
                    }),
                )];
                append_optional_and_the_rest(ts, actor, &mut out);
                return Some(Ok((out, ())));
            }
        }
        ts.restore(cp);
    }

    // 14. `put(s) <val> cards from (among them | the top of <zone>) <dest> [and the rest <dest2>]`
    {
        let cp = ts.checkpoint();
        if let Ok(count) = try_parse(ts, parse_value_expr)
            && ts.eat_any_word(&["cards", "card"])
        {
            let mut from = Vec::new();
            let src_ok = if ts.eat_phrase(&["from", "among", "them"]) {
                true
            } else if ts.eat_phrase(&["from", "the", "top", "of"])
                && let Ok(zr) = try_parse(ts, parse_zone_ref)
            {
                from.push(zr);
                true
            } else {
                false
            };
            if src_ok && let Ok((mut dest, modifiers)) = try_parse(ts, parse_zone_dest) {
                parse_trailing_under_control(ts, &mut dest);
                let mut out = vec![move_zone_op(
                    actor,
                    SubjectRef::Anaphora(AnaphoraRef::Them),
                    from,
                    dest,
                    modifiers,
                    Some(exact_count(count)),
                )];
                append_optional_and_the_rest(ts, actor, &mut out);
                return Some(Ok((out, ())));
            }
        }
        ts.restore(cp);
    }

    // 15. `put(s) (the exiled cards not cast this way | ... | the bottom card of <zone>) <dest>`
    {
        let cp = ts.checkpoint();
        let from = Vec::new();
        let subj_opt = if ts.eat_any_phrase(&[
            &["the", "exiled", "cards", "not", "cast", "this", "way"],
            &["the", "revealed", "cards", "not", "cast", "this", "way"],
            &["the", "cards", "you", "revealed", "this", "way"],
            &["any", "of", "those", "cards", "you", "didn't", "play"],
            &["both", "cards"],
        ]) {
            Some(SubjectRef::Anaphora(AnaphoraRef::Them))
        } else if ts.eat_phrase(&["the", "last", "chosen", "card"]) {
            Some(SubjectRef::Anaphora(AnaphoraRef::ThatCard))
        } else if ts.eat_phrase(&["the", "bottom", "card", "of"])
            && let Ok(zr) = try_parse(ts, parse_zone_ref)
        {
            Some(SubjectRef::BottomCardOf(zr))
        } else {
            None
        };
        if let Some(subject) = subj_opt
            && let Ok((mut dest, modifiers)) = try_parse(ts, parse_zone_dest)
        {
            parse_trailing_under_control(ts, &mut dest);
            return Some(Ok((
                vec![move_zone_op(actor, subject, from, dest, modifiers, None)],
                (),
            )));
        }
        ts.restore(cp);
    }

    // 16. `put(s) one back and the rest <dest>` / `put(s) it back on top of <zone>` / `put(s) one of the chosen cards <d1>, ...`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["one", "back"]) {
            let mut out = vec![simple_zone_op(
                actor,
                ZoneOpKind::Move,
                SubjectRef::OneOfThem(ValueExpr::Const(1)),
                Vec::new(),
                Some(ZoneDest {
                    zone: ZoneKind::Library,
                    owner: ZoneOwner::Default,
                    library_position: Some(crate::v2::ir::LibraryPosition::Top),
                    library_order: None,
                    under_control: None,
                }),
            )];
            append_optional_and_the_rest(ts, actor, &mut out);
            return Some(Ok((out, ())));
        }
        ts.restore(cp);
        if ts.eat_phrase(&["it", "back", "on", "top", "of"])
            && let Ok(zr) = try_parse(ts, parse_zone_ref)
        {
            return Some(Ok((
                vec![simple_zone_op(
                    actor,
                    ZoneOpKind::Move,
                    SubjectRef::Anaphora(AnaphoraRef::It),
                    Vec::new(),
                    Some(ZoneDest {
                        zone: zr.zone,
                        owner: zr.owner,
                        library_position: Some(crate::v2::ir::LibraryPosition::Top),
                        library_order: None,
                        under_control: None,
                    }),
                )],
                (),
            )));
        }
        ts.restore(cp);
        if ts.eat_phrase(&["one", "of", "the", "chosen", "cards"])
            && let Ok((d1, m1)) = try_parse(ts, parse_zone_dest)
            && ts.eat_comma()
            && ts.eat_phrase(&["the", "other", "chosen", "cards"])
            && let Ok((d2, m2)) = try_parse(ts, parse_zone_dest)
            && ts.eat_comma()
        {
            let mut out = vec![
                move_zone_op(
                    actor,
                    SubjectRef::OneOfThem(ValueExpr::Const(1)),
                    Vec::new(),
                    d1,
                    m1,
                    None,
                ),
                move_zone_op(
                    actor,
                    SubjectRef::Anaphora(AnaphoraRef::Them),
                    Vec::new(),
                    d2,
                    m2,
                    None,
                ),
            ];
            append_optional_and_the_rest(ts, actor, &mut out);
            return Some(Ok((out, ())));
        }
        ts.restore(cp);
        // `put(s) one of (those cards | them) <d1>, one <d2>, and one <d3>` (`Moment of Truth`, `Telling Time`)
        if ts.eat_any_phrase(&[&["one", "of", "those", "cards"], &["one", "of", "them"]])
            && let Ok((mut d1, m1)) = try_parse(ts, parse_zone_dest)
            && ts.eat_comma()
            && ts.eat_word("one")
            && let Ok((mut d2, m2)) = try_parse(ts, parse_zone_dest)
            && ts.eat_comma()
            && ts.eat_phrase(&["and", "one"])
            && let Ok((mut d3, m3)) = try_parse(ts, parse_zone_dest)
        {
            parse_trailing_under_control(ts, &mut d1);
            parse_trailing_under_control(ts, &mut d2);
            parse_trailing_under_control(ts, &mut d3);
            return Some(Ok((
                vec![
                    move_zone_op(
                        actor,
                        SubjectRef::OneOfThem(ValueExpr::Const(1)),
                        Vec::new(),
                        d1,
                        m1,
                        None,
                    ),
                    move_zone_op(
                        actor,
                        SubjectRef::OneOfThem(ValueExpr::Const(1)),
                        Vec::new(),
                        d2,
                        m2,
                        None,
                    ),
                    move_zone_op(
                        actor,
                        SubjectRef::OneOfThem(ValueExpr::Const(1)),
                        Vec::new(),
                        d3,
                        m3,
                        None,
                    ),
                ],
                (),
            )));
        }
        ts.restore(cp);
        // `put(s) all of (them | those cards) with (that | the chosen) name <dest>` (`Desperate Research`, `Wood Sage`)
        if ts.eat_any_phrase(&[
            &["all", "of", "them", "with", "that", "name"],
            &["all", "of", "them", "with", "the", "chosen", "name"],
            &["all", "of", "those", "cards", "with", "that", "name"],
            &[
                "all", "of", "those", "cards", "with", "the", "chosen", "name",
            ],
        ]) && let Ok((mut dest, modifiers)) = try_parse(ts, parse_zone_dest)
        {
            parse_trailing_under_control(ts, &mut dest);
            let mut out = vec![move_zone_op(
                actor,
                SubjectRef::All(Box::new(ObjectFilter {
                    any_card: true,
                    predicates: vec![
                        FilterPredicate::OfChosenName,
                        FilterPredicate::AmongPriorCards,
                    ],
                    ..Default::default()
                })),
                Vec::new(),
                dest,
                modifiers,
                None,
            )];
            append_optional_and_the_rest(ts, actor, &mut out);
            return Some(Ok((out, ())));
        }
        ts.restore(cp);
        // `put(s) <subj> [into <zone>] (second|third|...|tenth) from the top [of <zone>]` (`Long-Term Plans`, `Gandalf`, `Approach of the Second Sun`)
        if let Ok(subject) = try_parse(ts, parse_subject_ref) {
            let leading_owner = {
                let zcp = ts.checkpoint();
                if ts.eat_word("into")
                    && let Ok(zr) = try_parse(ts, parse_zone_ref)
                    && zr.zone == ZoneKind::Library
                {
                    Some(zr.owner)
                } else {
                    ts.restore(zcp);
                    None
                }
            };
            let pos_opt = if ts.eat_word("second") {
                Some(2u16)
            } else if ts.eat_word("third") {
                Some(3u16)
            } else if ts.eat_word("fourth") {
                Some(4u16)
            } else if ts.eat_word("fifth") {
                Some(5u16)
            } else if ts.eat_word("sixth") {
                Some(6u16)
            } else if ts.eat_word("seventh") {
                Some(7u16)
            } else if ts.eat_word("eighth") {
                Some(8u16)
            } else if ts.eat_word("ninth") {
                Some(9u16)
            } else if ts.eat_word("tenth") {
                Some(10u16)
            } else {
                None
            };
            if let Some(n) = pos_opt
                && ts.eat_phrase(&["from", "the", "top"])
            {
                let mut owner = if let Some(o) = leading_owner {
                    o
                } else if ts.eat_word("of")
                    && let Ok(zr) = try_parse(ts, parse_zone_ref)
                {
                    zr.owner
                } else {
                    ZoneOwner::Default
                };
                if ts.eat_phrase(&["or", "on", "the", "bottom"]) {
                    if owner == ZoneOwner::Default
                        && ts.eat_word("of")
                        && let Ok(zr) = try_parse(ts, parse_zone_ref)
                    {
                        owner = zr.owner;
                    }
                    let top_eff = simple_zone_op(
                        actor,
                        ZoneOpKind::Move,
                        subject.clone(),
                        Vec::new(),
                        Some(ZoneDest {
                            zone: ZoneKind::Library,
                            owner,
                            library_position: Some(crate::v2::ir::LibraryPosition::FromTop(n)),
                            library_order: None,
                            under_control: None,
                        }),
                    );
                    let bottom_eff = simple_zone_op(
                        actor,
                        ZoneOpKind::Move,
                        subject,
                        Vec::new(),
                        Some(ZoneDest {
                            zone: ZoneKind::Library,
                            owner,
                            library_position: Some(crate::v2::ir::LibraryPosition::Bottom),
                            library_order: None,
                            under_control: None,
                        }),
                    );
                    return Some(Ok((
                        vec![prompt_choice(
                            actor,
                            ChoiceKind::ChooseBranch(vec![vec![top_eff], vec![bottom_eff]]),
                        )],
                        (),
                    )));
                }
                let first_eff = simple_zone_op(
                    actor,
                    ZoneOpKind::Move,
                    subject.clone(),
                    Vec::new(),
                    Some(ZoneDest {
                        zone: ZoneKind::Library,
                        owner,
                        library_position: Some(crate::v2::ir::LibraryPosition::FromTop(n)),
                        library_order: None,
                        under_control: None,
                    }),
                );
                return Some(Ok((
                    maybe_wrap_put_or_dest(ts, actor, first_eff, &subject, &[], &None),
                    (),
                )));
            }
        }
        ts.restore(cp);
        // `put(s) that <subtype> card <dest>` (`Auratouched Mage`)
        if ts.eat_word("that")
            && let Some(w) = ts.peek_word()
            && ts.vocab.lookup_subtype(&w.to_ascii_lowercase()).is_some()
        {
            ts.next_word();
            if ts.eat_word("card")
                && let Ok((mut dest, modifiers)) = try_parse(ts, parse_zone_dest)
            {
                parse_trailing_under_control(ts, &mut dest);
                return Some(Ok((
                    vec![move_zone_op(
                        actor,
                        SubjectRef::Anaphora(AnaphoraRef::ThatCard),
                        Vec::new(),
                        dest,
                        modifiers,
                        None,
                    )],
                    (),
                )));
            }
        }
        ts.restore(cp);
        // `put(s) the other <dest>` (`Sinister Waltz`)
        if ts.eat_phrase(&["the", "other"])
            && let Ok((mut dest, modifiers)) = try_parse(ts, parse_zone_dest)
        {
            parse_trailing_under_control(ts, &mut dest);
            return Some(Ok((
                vec![move_zone_op(
                    actor,
                    SubjectRef::Anaphora(AnaphoraRef::TheRest),
                    Vec::new(),
                    dest,
                    modifiers,
                    None,
                )],
                (),
            )));
        }
        ts.restore(cp);
    }

    None
}

/// Consume optional `and the rest <dest>` after a `put` move effect.
pub(super) fn append_optional_and_the_rest(
    ts: &mut TokenStream<'_>,
    actor: PlayerRef,
    out: &mut Vec<Effect>,
) {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["and", "the", "rest"]) {
        if let Ok((mut d2, m2)) = try_parse(ts, parse_zone_dest) {
            parse_trailing_under_control(ts, &mut d2);
            out.push(move_zone_op(
                actor,
                SubjectRef::Anaphora(AnaphoraRef::TheRest),
                Vec::new(),
                d2,
                m2,
                None,
            ));
            return;
        }
        let lib_pos = if ts.eat_phrase(&["on", "top", "of", "the", "library"]) {
            Some(crate::v2::ir::LibraryPosition::Top)
        } else if ts.eat_phrase(&["on", "the", "bottom", "of", "the", "library"]) {
            Some(crate::v2::ir::LibraryPosition::Bottom)
        } else {
            None
        };
        if let Some(pos) = lib_pos {
            let order = if ts.eat_phrase(&["in", "any", "order"]) {
                Some(crate::v2::ir::LibraryOrder::AnyOrder)
            } else if ts.eat_phrase(&["in", "a", "random", "order"]) {
                Some(crate::v2::ir::LibraryOrder::RandomOrder)
            } else {
                None
            };
            out.push(move_zone_op(
                actor,
                SubjectRef::Anaphora(AnaphoraRef::TheRest),
                Vec::new(),
                ZoneDest {
                    zone: ZoneKind::Library,
                    owner: ZoneOwner::ItsOwner,
                    library_position: Some(pos),
                    library_order: order,
                    under_control: None,
                },
                EntryModifiers::default(),
                None,
            ));
            return;
        }
    }
    ts.restore(cp);
}

/// Wrap `put <subj> <dest1> or <dest2>` into a binary choice when `or <dest2>` immediately follows.
pub(super) fn maybe_wrap_put_or_dest(
    ts: &mut TokenStream<'_>,
    actor: PlayerRef,
    first_eff: Effect,
    subject: &SubjectRef,
    from: &[ZoneRef],
    put_count: &Option<CountSpec>,
) -> Vec<Effect> {
    let cp = ts.checkpoint();
    if ts.eat_word("or") {
        let _ = ts.eat_word("both");
        if let Ok((mut d2, m2)) = try_parse(ts, parse_zone_dest) {
            parse_trailing_under_control(ts, &mut d2);
            let second_eff = move_zone_op(
                actor,
                subject.clone(),
                from.to_vec(),
                d2,
                m2,
                put_count.clone(),
            );
            let mut out = vec![prompt_choice(
                actor,
                ChoiceKind::ChooseBranch(vec![vec![first_eff], vec![second_eff]]),
            )];
            append_optional_and_the_rest(ts, actor, &mut out);
            return out;
        }
    }
    ts.restore(cp);
    vec![first_eff]
}

/// Parse fractional sacrifice (`half / a third / a tenth of the <flt> [of their/your choice] [, rounded up/down]`)
/// and exclusion sacrifice (`all but <val> <flt> [of their/your choice]` / `all <flt> except [for] <val>`).
pub(super) fn try_parse_sacrifice_half(
    ts: &mut TokenStream<'_>,
    actor: PlayerRef,
) -> Option<PResult<(Vec<Effect>, ())>> {
    let cp = ts.checkpoint();
    let denom = if ts.eat_any_phrase(&[
        &["half", "the"],
        &["half", "of", "the"],
        &["a", "half", "of", "the"],
    ]) {
        Some(2)
    } else if ts.eat_phrase(&["a", "third", "of", "the"]) {
        Some(3)
    } else if ts.eat_phrase(&["a", "tenth", "of", "the"]) {
        Some(10)
    } else {
        None
    };
    if let Some(denom) = denom
        && let Ok(flt) = try_parse(ts, parse_object_filter)
    {
        let _ = ts.eat_any_phrase(&[&["of", "their", "choice"], &["of", "your", "choice"]]);
        let rounding = eat_rounding(ts, Rounding::Down);
        let count = ValueExpr::Div {
            expr: Box::new(ValueExpr::Count(Box::new(flt.clone()))),
            denom,
            rounding,
        };
        return Some(Ok((
            vec![counted_zone_op(
                actor,
                ZoneOpKind::Sacrifice,
                SubjectRef::Group(Box::new(flt)),
                vec![ZoneRef {
                    zone: ZoneKind::Battlefield,
                    owner: ZoneOwner::Default,
                }],
                None,
                Some(exact_count(count)),
            )],
            (),
        )));
    }
    ts.restore(cp);

    let parse_keep_val = |s: &mut TokenStream<'_>| -> Option<ValueExpr> {
        if s.eat_phrase(&["that", "many"]) {
            Some(ValueExpr::PriorActionCount(PriorActionKind::ThatMany))
        } else {
            try_parse(s, parse_value_expr).ok()
        }
    };
    let mk_all_but_sac = |mut flt: ObjectFilter, keep: ValueExpr| {
        // `parse_object_filter` may eagerly attach `OfPlayerChoice` from a trailing
        // `of their/your choice` phrase; strip it because the `PromptChoice` below
        // already models the actor's choice, and scope unspecified controllers to `actor`
        // since a player can only sacrifice permanents they control (CR 701.17a).
        flt.predicates
            .retain(|p| !matches!(p, FilterPredicate::OfPlayerChoice(_)));
        if flt.controller.is_none() {
            flt.controller = match actor {
                PlayerRef::You => Some(crate::ast::ControllerRelation::You),
                PlayerRef::ThatPlayer => Some(crate::ast::ControllerRelation::ThatPlayer),
                PlayerRef::TargetPlayer => Some(crate::ast::ControllerRelation::TargetPlayer),
                PlayerRef::TargetOpponent => Some(crate::ast::ControllerRelation::TargetOpponent),
                PlayerRef::DefendingPlayer => Some(crate::ast::ControllerRelation::DefendingPlayer),
                PlayerRef::EnchantedPlayer => Some(crate::ast::ControllerRelation::EnchantedPlayer),
                PlayerRef::ActivePlayer => Some(crate::ast::ControllerRelation::ActivePlayer),
                _ => None,
            };
        }
        let chosen_flt = ObjectFilter {
            any_permanent: true,
            predicates: vec![FilterPredicate::AffectedByPriorAction(
                PriorActionKind::ChosenThisWay,
            )],
            ..Default::default()
        };
        vec![
            prompt_choice(
                actor,
                ChoiceKind::ChooseObject(SubjectRef::Counted {
                    filter: Box::new(flt.clone()),
                    count: exact_count(keep),
                }),
            ),
            Effect::ZoneOp {
                actor,
                op: ZoneOpKind::Sacrifice,
                subject: SubjectRef::All(Box::new(flt)),
                from: vec![ZoneRef {
                    zone: ZoneKind::Battlefield,
                    owner: ZoneOwner::Default,
                }],
                to: None,
                modifiers: EntryModifiers::default(),
                except: Some(Box::new(SubjectRef::All(Box::new(chosen_flt)))),
                count: None,
            },
        ]
    };

    // `sacrifice(s) all but <val> <flt> [of their/your choice]` (`Choice of Damnations`)
    if ts.eat_phrase(&["all", "but"])
        && let Some(keep) = parse_keep_val(ts)
        && let Ok(flt) = try_parse(ts, parse_object_filter)
    {
        let _ = ts.eat_any_phrase(&[&["of", "their", "choice"], &["of", "your", "choice"]]);
        return Some(Ok((mk_all_but_sac(flt, keep), ())));
    }
    ts.restore(cp);

    // `sacrifice(s) all <flt> except [for] <val> [of their/your choice]` (`Keldon Firebombers`)
    if ts.eat_word("all")
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && ts.eat_word("except")
    {
        let _ = ts.eat_word("for");
        if let Some(keep) = parse_keep_val(ts) {
            let _ = ts.eat_any_phrase(&[&["of", "their", "choice"], &["of", "your", "choice"]]);
            return Some(Ok((mk_all_but_sac(flt, keep), ())));
        }
    }
    ts.restore(cp);
    None
}

/// Parse extended `move(s)` counter clauses.
pub(super) fn try_parse_move_ext(ts: &mut TokenStream<'_>) -> Option<PResult<(Vec<Effect>, ())>> {
    let cp = ts.checkpoint();
    // `move a counter of each kind not on <t1> from <from> onto|to <t2>` (`Goldberry`)
    if ts.eat_phrase(&["a", "counter", "of", "each", "kind", "not", "on"])
        && let Ok(t1) = try_parse(ts, parse_subject_ref)
        && ts.eat_word("from")
        && let Ok(from) = try_parse(ts, parse_subject_ref)
        && ts.eat_any_word(&["onto", "to"])
        && let Ok(t2) = try_parse(ts, parse_subject_ref)
    {
        let (target, not_on) = if matches!(t2, SubjectRef::Anaphora(AnaphoraRef::It)) || t1 == t2 {
            (t1, None)
        } else {
            (t2, Some(Box::new(t1)))
        };
        return Some(Ok((
            vec![mutate_obj(
                target,
                ObjectMutation::MoveCounterOfEachMissingKind {
                    from: Box::new(from),
                    not_on,
                },
                Duration::Instant,
            )],
            (),
        )));
    }
    ts.restore(cp);
    // `move one or more counters from <from> onto|to <to>` (`Goldberry`)
    if ts.eat_phrase(&["one", "or", "more", "counters", "from"])
        && let Ok(from) = try_parse(ts, parse_subject_ref)
        && ts.eat_any_word(&["onto", "to"])
        && let Ok(to) = try_parse(ts, parse_subject_ref)
    {
        return Some(Ok((
            vec![mutate_obj(
                from.clone(),
                ObjectMutation::MoveAnyNumberCounters {
                    from: Box::new(from),
                    to: Box::new(to),
                    min_count: 1,
                },
                Duration::Instant,
            )],
            (),
        )));
    }
    ts.restore(cp);
    let (count, any_number) = if ts.eat_phrase(&["any", "number", "of"]) {
        (None, true)
    } else if ts.eat_word("all") {
        (None, false)
    } else if ts.eat_any_word(&["a", "an"]) {
        (Some(ValueExpr::Const(1)), false)
    } else if let Ok(v) = try_parse(ts, parse_value_expr) {
        (Some(v), false)
    } else {
        ts.restore(cp);
        return None;
    };
    let kind = if ts.eat_any_word(&["counter", "counters"]) {
        CounterKind::Any
    } else if let Ok(ck) = try_parse(ts, parse_counter_kind)
        && ts.eat_any_word(&["counter", "counters"])
    {
        ck
    } else {
        ts.restore(cp);
        return None;
    };
    if !ts.eat_word("from") {
        ts.restore(cp);
        return None;
    }
    let _ = ts.eat_word("among");
    let Ok(from) = try_parse(ts, parse_subject_ref) else {
        ts.restore(cp);
        return None;
    };
    if !ts.eat_any_word(&["onto", "to"]) {
        ts.restore(cp);
        return None;
    }
    let to = if ts.eat_phrase(&["a", "second", "target"]) {
        let Ok(flt) = try_parse(ts, parse_object_filter) else {
            ts.restore(cp);
            return None;
        };
        SubjectRef::TargetObject {
            filter: Box::new(flt),
            count: TargetCount::Exact(1),
            another: true,
        }
    } else if let Ok(dst) = try_parse(ts, parse_subject_ref) {
        dst
    } else {
        ts.restore(cp);
        return None;
    };
    Some(Ok((
        vec![mutate_obj(
            from.clone(),
            ObjectMutation::MoveCounters {
                from: Box::new(from),
                to: Box::new(to),
                kind,
                count,
                any_number,
            },
            Duration::Instant,
        )],
        (),
    )))
}

/// Parse extended `exile(s)` clauses before general `exile <subj>` dispatch.
pub(super) fn try_parse_exile_ext(
    ts: &mut TokenStream<'_>,
    actor: PlayerRef,
) -> Option<PResult<(Vec<Effect>, ())>> {
    // 1. `exile(s) the bottom card of <zone> [face down]`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["the", "bottom", "card", "of"])
            && let Ok(zref) = try_parse(ts, parse_zone_ref)
        {
            let face_down = ts.eat_phrase(&["face", "down"]);
            return Some(Ok((
                vec![exile_zone_op(
                    actor,
                    zone_cards_subject(zref),
                    vec![zref],
                    face_down,
                    None,
                    Some(exact_count(ValueExpr::Const(1))),
                )],
                (),
            )));
        }
        ts.restore(cp);
    }

    // 1a2. `exile(s) (that many | <val>) card(s) from the bottom of <zone> [face down]` (`The Temporal Anchor`)
    {
        let cp = ts.checkpoint();
        let cnt_opt = if ts.eat_phrase(&["that", "many"]) {
            Some(ValueExpr::PriorActionCount(PriorActionKind::ThatMany))
        } else {
            try_parse(ts, parse_value_expr).ok()
        };
        if let Some(count) = cnt_opt
            && ts.eat_any_word(&["cards", "card"])
            && ts.eat_phrase(&["from", "the", "bottom", "of"])
            && let Ok(zref) = try_parse(ts, parse_zone_ref)
        {
            let face_down = ts.eat_phrase(&["face", "down"]);
            if face_down {
                return Some(Ok((
                    vec![exile_zone_op(
                        actor,
                        zone_cards_subject(zref),
                        vec![zref],
                        true,
                        None,
                        Some(exact_count(count)),
                    )],
                    (),
                )));
            }
            return Some(Ok((
                vec![Effect::ExileFromLibraryPosition {
                    actor,
                    zone: zref,
                    position: crate::v2::ir::LibraryPosition::Bottom,
                    count: exact_count(count),
                }],
                (),
            )));
        }
        ts.restore(cp);
    }

    // 1a3. `exile(s) the top [<val>] card(s) of each of those (opponents'|players') libraries` (`Breeches`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["the", "top"]) {
            let cnt_opt = if ts.eat_word("card") {
                Some(ValueExpr::Const(1))
            } else if let Ok(v) = try_parse(ts, parse_value_expr)
                && ts.eat_any_word(&["cards", "card"])
            {
                Some(v)
            } else {
                None
            };
            if let Some(count) = cnt_opt {
                if ts.eat_phrase(&["of", "each", "of", "those"]) {
                    let zowner = if ts.eat_phrase(&["opponents'", "libraries"]) {
                        Some(ZoneOwner::ThoseOpponents)
                    } else if ts.eat_phrase(&["players'", "libraries"]) {
                        Some(ZoneOwner::ThosePlayers)
                    } else {
                        None
                    };
                    if let Some(owner) = zowner {
                        let zone = ZoneRef {
                            zone: ZoneKind::Library,
                            owner,
                        };
                        return Some(Ok((
                            vec![Effect::ExileFromLibraryPosition {
                                actor,
                                zone,
                                position: crate::v2::ir::LibraryPosition::Top,
                                count: exact_count(count),
                            }],
                            (),
                        )));
                    }
                } else if ts.eat_word("of")
                    && let Some(n) = ts.next_number(false)
                    && n >= 1
                    && let Ok(n_u8) = u8::try_from(n)
                    && ts.eat_word("target")
                {
                    let zowner = if ts.eat_phrase(&["opponents'", "libraries"]) {
                        Some(ZoneOwner::TargetOpponents(n_u8))
                    } else if ts.eat_phrase(&["players'", "libraries"]) {
                        Some(ZoneOwner::TargetPlayers(n_u8))
                    } else {
                        None
                    };
                    if let Some(owner) = zowner {
                        let zone = ZoneRef {
                            zone: ZoneKind::Library,
                            owner,
                        };
                        return Some(Ok((
                            vec![Effect::ExileFromLibraryPosition {
                                actor,
                                zone,
                                position: crate::v2::ir::LibraryPosition::Top,
                                count: exact_count(count),
                            }],
                            (),
                        )));
                    }
                }
            }
        }
        ts.restore(cp);
    }

    // 1b. `exile(s) one [of them] face down` (`Clone Shell`, `Vivien, Champion of the Wilds`)
    {
        let cp = ts.checkpoint();
        if ts.eat_word("one") {
            let _ = ts.eat_phrase(&["of", "them"]);
            if ts.eat_phrase(&["face", "down"])
                && !ts
                    .peek_word()
                    .is_some_and(|w| w.eq_ignore_ascii_case("with"))
            {
                return Some(Ok((
                    vec![exile_zone_op(
                        actor,
                        SubjectRef::OneOfThem(ValueExpr::Const(1)),
                        Vec::new(),
                        true,
                        None,
                        Some(exact_count(ValueExpr::Const(1))),
                    )],
                    (),
                )));
            }
        }
        ts.restore(cp);
    }

    // 1b2. `exile(s) <val> of them at random` (`Orcish Librarian`)
    {
        let cp = ts.checkpoint();
        if let Ok(val) = try_parse(ts, parse_value_expr)
            && ts.eat_phrase(&["of", "them", "at", "random"])
        {
            return Some(Ok((
                vec![exile_zone_op(
                    actor,
                    SubjectRef::Counted {
                        filter: Box::new(ObjectFilter {
                            any_card: true,
                            flags: crate::v2::ir::FilterFlags::AT_RANDOM,
                            predicates: vec![crate::v2::ir::FilterPredicate::AmongPriorCards],
                            ..Default::default()
                        }),
                        count: exact_count(val.clone()),
                    },
                    Vec::new(),
                    false,
                    None,
                    Some(exact_count(val)),
                )],
                (),
            )));
        }
        ts.restore(cp);
    }

    // 1c. `exile(s) all cards from all opponents' hands and graveyards` (`Ashiok, Nightmare Weaver`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["all", "cards", "from", "all", "opponents'", "hands"])
            && ts.eat_phrase(&["and", "graveyards"])
        {
            let hand_z = ZoneRef {
                zone: ZoneKind::Hand,
                owner: ZoneOwner::Opponents,
            };
            let gy_z = ZoneRef {
                zone: ZoneKind::Graveyard,
                owner: ZoneOwner::Opponents,
            };
            return Some(Ok((
                vec![exile_zone_op(
                    actor,
                    SubjectRef::All(Box::new(ObjectFilter {
                        any_card: true,
                        zones: vec![hand_z, gy_z],
                        ..Default::default()
                    })),
                    vec![hand_z, gy_z],
                    false,
                    None,
                    None,
                )],
                (),
            )));
        }
        ts.restore(cp);
    }

    // 2. `exile(s) the top [<val>] card(s)` WITHOUT `of <lib>` (defaults to actor's library)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["the", "top"]) {
            let cnt_opt = if ts.eat_word("card") {
                Some(ValueExpr::Const(1))
            } else if let Ok(n) = try_parse(ts, parse_value_expr)
                && ts.eat_any_word(&["cards", "card"])
            {
                Some(n)
            } else {
                None
            };
            if let Some(count) = cnt_opt
                && !ts.peek_word().is_some_and(|w| w.eq_ignore_ascii_case("of"))
            {
                let zref = ZoneRef {
                    zone: ZoneKind::Library,
                    owner: ZoneOwner::Default,
                };
                let face_down = ts.eat_phrase(&["face", "down"]);
                return Some(Ok((
                    vec![exile_zone_op(
                        actor,
                        zone_cards_subject(zref),
                        vec![zref],
                        face_down,
                        None,
                        Some(exact_count(count)),
                    )],
                    (),
                )));
            }
        }
        ts.restore(cp);
    }

    // 3. `exile(s) cards from [the top of] <zone> equal to <val>` OR `exile(s) cards equal to <val> from [the top of] <zone>`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["cards", "equal", "to"])
            && let Ok(count) = try_parse(ts, parse_value_expr)
            && ts.eat_word("from")
        {
            let _ = ts.eat_phrase(&["the", "top", "of"]);
            if let Ok(zref) = try_parse(ts, parse_zone_ref) {
                let face_down = ts.eat_phrase(&["face", "down"]);
                return Some(Ok((
                    vec![exile_zone_op(
                        actor,
                        zone_cards_subject(zref),
                        vec![zref],
                        face_down,
                        None,
                        Some(exact_count(count)),
                    )],
                    (),
                )));
            }
        }
        ts.restore(cp);
        if ts.eat_phrase(&["cards", "from"]) {
            let _ = ts.eat_phrase(&["the", "top", "of"]);
            if let Ok(zref) = try_parse(ts, parse_zone_ref)
                && ts.eat_phrase(&["equal", "to"])
                && let Ok(count) = try_parse(ts, parse_value_expr)
            {
                return Some(Ok((
                    vec![exile_zone_op(
                        actor,
                        zone_cards_subject(zref),
                        vec![zref],
                        false,
                        None,
                        Some(exact_count(count)),
                    )],
                    (),
                )));
            }
        }
        ts.restore(cp);
    }

    // 4. `exile(s) (the pile of an opponent's/your/their choice | one of those/the piles)`
    {
        let cp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["the", "pile", "of", "an", "opponent's", "choice"],
            &["the", "pile", "of", "your", "choice"],
            &["the", "pile", "of", "their", "choice"],
            &["one", "of", "those", "piles"],
            &["one", "of", "the", "piles"],
        ]) {
            return Some(Ok((
                vec![exile_zone_op(
                    actor,
                    SubjectRef::Anaphora(AnaphoraRef::OnePile),
                    Vec::new(),
                    false,
                    None,
                    None,
                )],
                (),
            )));
        }
        ts.restore(cp);
    }

    // 5. `exile(s) the top half of their/your library [, rounded up/down]`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["the", "top", "half", "of"])
            && let Ok(zref) = try_parse(ts, parse_zone_ref)
        {
            let rounding = eat_rounding(ts, Rounding::Up);
            let count = ValueExpr::Div {
                expr: Box::new(ValueExpr::PlayerStat {
                    player: actor,
                    stat: crate::ast::PlayerStatKind::CardsInLibrary,
                }),
                denom: 2,
                rounding,
            };
            return Some(Ok((
                vec![exile_zone_op(
                    actor,
                    zone_cards_subject(zref),
                    vec![zref],
                    false,
                    None,
                    Some(exact_count(count)),
                )],
                (),
            )));
        }
        ts.restore(cp);
    }

    // 6. `exile(s) the top <N> <flt> of <zone>`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["the", "top"])
            && let Ok(count) = try_parse(ts, parse_value_expr)
            && !ts
                .peek_word()
                .is_some_and(|w| w.eq_ignore_ascii_case("card") || w.eq_ignore_ascii_case("cards"))
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && ts.eat_word("of")
            && let Ok(zref) = try_parse(ts, parse_zone_ref)
        {
            return Some(Ok((
                vec![exile_zone_op(
                    actor,
                    SubjectRef::Group(Box::new(flt)),
                    vec![zref],
                    false,
                    None,
                    Some(exact_count(count)),
                )],
                (),
            )));
        }
        ts.restore(cp);
    }

    // 8. `exile(s) <val> cards from the top` (without `of <lib>`)
    {
        let cp = ts.checkpoint();
        if let Ok(count) = try_parse(ts, parse_value_expr)
            && ts.eat_any_word(&["cards", "card"])
            && ts.eat_phrase(&["from", "the", "top"])
            && !ts.peek_word().is_some_and(|w| w.eq_ignore_ascii_case("of"))
        {
            let zr = ZoneRef {
                zone: ZoneKind::Library,
                owner: ZoneOwner::Default,
            };
            return Some(Ok((
                vec![exile_zone_op(
                    actor,
                    zone_cards_subject(zr),
                    vec![zr],
                    false,
                    None,
                    Some(exact_count(count)),
                )],
                (),
            )));
        }
        ts.restore(cp);
    }

    // 8b. `exile(s) all but the bottom (<val> cards | card) of <zone> [face down]`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["all", "but", "the", "bottom"]) {
            let keep_opt = if ts.eat_word("card") {
                Some(ValueExpr::Const(1))
            } else if let Ok(v) = try_parse(ts, parse_value_expr)
                && ts.eat_any_word(&["cards", "card"])
            {
                Some(v)
            } else {
                None
            };
            if let Some(keep_count) = keep_opt
                && ts.eat_word("of")
                && let Ok(zref) = try_parse(ts, parse_zone_ref)
                && zref.zone == ZoneKind::Library
            {
                let face_down = ts.eat_phrase(&["face", "down"]);
                let player_opt = match zref.owner {
                    ZoneOwner::You => Some(PlayerRef::You),
                    ZoneOwner::TargetPlayer => Some(PlayerRef::TargetPlayer),
                    ZoneOwner::TargetOpponent => Some(PlayerRef::TargetOpponent),
                    ZoneOwner::ThatPlayer => Some(if actor != PlayerRef::You {
                        actor
                    } else {
                        PlayerRef::ThatPlayer
                    }),
                    ZoneOwner::Opponent | ZoneOwner::SingleOpponent => Some(PlayerRef::AnyOpponent),
                    ZoneOwner::Opponents => Some(PlayerRef::EachOpponent),
                    ZoneOwner::DefendingPlayer => Some(PlayerRef::DefendingPlayer),
                    ZoneOwner::EachPlayer => Some(PlayerRef::EachPlayer),
                    ZoneOwner::ItsOwner => Some(PlayerRef::ItsOwner),
                    ZoneOwner::ItsController => Some(PlayerRef::ItsController),
                    ZoneOwner::ThoseOpponents => Some(PlayerRef::ThoseOpponents),
                    ZoneOwner::ThosePlayers => Some(PlayerRef::ThosePlayers),
                    ZoneOwner::EnchantedPlayer => Some(PlayerRef::EnchantedPlayer),
                    ZoneOwner::ChallengeDeck(c) => Some(PlayerRef::ChallengeDeck(c)),
                    ZoneOwner::Default
                    | ZoneOwner::Any
                    | ZoneOwner::SinglePlayer
                    | ZoneOwner::All
                    | ZoneOwner::TheirOwners
                    | ZoneOwner::TheirControllers
                    | ZoneOwner::ThatCreatureOwner
                    | ZoneOwner::TargetPlayers(_)
                    | ZoneOwner::TargetOpponents(_)
                    | ZoneOwner::UpToOneTargetOpponent
                    | ZoneOwner::PlayerToRight
                    | ZoneOwner::PlayerToLeft
                    | ZoneOwner::SelfOwnersOpponent
                    | ZoneOwner::HandContainingSelf => None,
                };
                if let Some(player) = player_opt {
                    return Some(Ok((
                        vec![Effect::ExileAllButBottom {
                            player,
                            keep_count,
                            face_down,
                        }],
                        (),
                    )));
                }
            }
        }
        ts.restore(cp);
    }

    None
}

/// Consume optional trailing `in [a|another] face-down/face-up pile [and the rest in a face-up pile]` on `exile`.
pub(super) fn eat_exile_pile_suffix(ts: &mut TokenStream<'_>) -> bool {
    if ts.eat_any_phrase(&[
        &["in", "a", "face-down", "pile"],
        &["in", "another", "face-down", "pile"],
        &["in", "a", "face-up", "pile"],
    ]) {
        let _ = ts.eat_any_phrase(&[
            &["and", "the", "rest", "in", "a", "face-up", "pile"],
            &["and", "the", "rest", "in", "a", "face-down", "pile"],
        ]);
        return true;
    }
    false
}

/// Consume optional trailing `and the top [<val>] card(s) of <zone>` on `exile` or `reveal`.
pub(super) fn try_eat_and_top_cards(ts: &mut TokenStream<'_>) -> Option<(ZoneRef, ValueExpr)> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["and", "the", "top"]) {
        let count = if ts.eat_word("card") {
            Some(ValueExpr::Const(1))
        } else if let Ok(v) = try_parse(ts, parse_value_expr)
            && ts.eat_any_word(&["cards", "card"])
        {
            Some(v)
        } else {
            None
        };
        if let Some(cnt) = count
            && ts.eat_word("of")
            && let Ok(zr) = try_parse(ts, parse_zone_ref)
        {
            return Some((zr, cnt));
        }
    }
    ts.restore(cp);
    None
}

/// Parse extended `discard(s)` clauses.
pub(super) fn try_parse_discard_ext(
    ts: &mut TokenStream<'_>,
    actor: PlayerRef,
) -> Option<PResult<(Vec<Effect>, ())>> {
    let default_hand = || {
        vec![ZoneRef {
            zone: ZoneKind::Hand,
            owner: ZoneOwner::Default,
        }]
    };
    let disc_op = ZoneOpKind::Discard {
        hand: false,
        random: false,
    };
    // 0. `discard(s) a total of <val> <flt>` (`Event: Krang's Stratagem`)
    {
        let tcp = ts.checkpoint();
        if ts.eat_phrase(&["a", "total", "of"])
            && let Ok(count) = try_parse(ts, parse_value_expr)
            && let Ok(flt) = try_parse(ts, parse_object_filter)
        {
            let random = ts.eat_phrase(&["at", "random"]);
            return Some(Ok((
                vec![counted_zone_op(
                    actor,
                    ZoneOpKind::DiscardTotal { random },
                    SubjectRef::Group(Box::new(flt)),
                    default_hand(),
                    None,
                    Some(CountSpec {
                        count,
                        up_to: false,
                        any_number: false,
                    }),
                )],
                (),
            )));
        }
        ts.restore(tcp);
    }
    // 1. `discard(s) (half | a third of) the cards in their/your hand [, rounded up/down]`
    {
        let cp = ts.checkpoint();
        let denom = if ts.eat_phrase(&["half", "the", "cards", "in"]) {
            Some(2)
        } else if ts.eat_phrase(&["a", "third", "of", "the", "cards", "in"]) {
            Some(3)
        } else {
            None
        };
        if let Some(d) = denom
            && ts.eat_any_phrase(&[&["their", "hand"], &["your", "hand"]])
        {
            let rounding = eat_rounding(ts, Rounding::Up);
            let count = ValueExpr::Div {
                expr: Box::new(ValueExpr::PlayerStat {
                    player: actor,
                    stat: crate::ast::PlayerStatKind::CardsInHand,
                }),
                denom: d,
                rounding,
            };
            return Some(Ok((
                vec![counted_zone_op(
                    actor,
                    disc_op,
                    SubjectRef::Player(actor),
                    default_hand(),
                    None,
                    Some(exact_count(count)),
                )],
                (),
            )));
        }
        ts.restore(cp);
    }

    // 2. `discard(s) one or more <flt>`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["one", "or", "more"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
        {
            return Some(Ok((
                vec![counted_zone_op(
                    actor,
                    disc_op,
                    SubjectRef::Group(Box::new(flt)),
                    default_hand(),
                    None,
                    Some(CountSpec {
                        count: ValueExpr::Const(1),
                        up_to: false,
                        any_number: true,
                    }),
                )],
                (),
            )));
        }
        ts.restore(cp);
    }

    // 3. `discard(s) cards equal to <val>`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["cards", "equal", "to"])
            && let Ok(count) = try_parse(ts, parse_value_expr)
        {
            return Some(Ok((
                vec![counted_zone_op(
                    actor,
                    disc_op,
                    SubjectRef::Player(actor),
                    default_hand(),
                    None,
                    Some(exact_count(count)),
                )],
                (),
            )));
        }
        ts.restore(cp);
    }

    // 4. `discard(s) all other <flt>` (`Noxious Vapors`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["all", "other"])
            && let Ok(mut flt) = try_parse(ts, parse_object_filter)
        {
            if flt.zones.is_empty() {
                flt.zones.push(ZoneRef {
                    zone: ZoneKind::Hand,
                    owner: ZoneOwner::ThatPlayer,
                });
            }
            flt.predicates.push(FilterPredicate::AffectedByPriorAction(
                PriorActionKind::NotChosenThisWay,
            ));
            return Some(Ok((
                vec![simple_zone_op(
                    actor,
                    disc_op,
                    SubjectRef::All(Box::new(flt)),
                    default_hand(),
                    None,
                )],
                (),
            )));
        }
        ts.restore(cp);
    }

    None
}
pub(super) fn try_parse_return_ext(
    ts: &mut TokenStream<'_>,
    actor: PlayerRef,
) -> Option<PResult<(Vec<Effect>, ())>> {
    // 0. `return(s) enchanted creature card <dest> [battlefield mods]` (`Animate Dead`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["enchanted", "creature", "card"])
            && let Ok((mut dest, mut modifiers)) = try_parse(ts, parse_zone_dest)
        {
            let subject = SubjectRef::Anaphora(AnaphoraRef::EnchantedCreature);
            let bf = parse_trailing_battlefield_mods(ts, &subject, &mut dest, &mut modifiers);
            let mut out = vec![move_zone_op(
                actor,
                subject,
                Vec::new(),
                dest,
                modifiers,
                None,
            )];
            out.extend(bf.extra);
            return Some(Ok((out, ())));
        }
        ts.restore(cp);
    }

    // 1. `return(s) the top <flt> of <zone> to <dest>`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["the", "top"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && ts.eat_word("of")
            && let Ok(zr) = try_parse(ts, parse_zone_ref)
            && let Ok((mut dest, modifiers)) = try_parse(ts, parse_zone_dest)
        {
            parse_trailing_under_control(ts, &mut dest);
            return Some(Ok((
                vec![move_zone_op(
                    actor,
                    SubjectRef::Group(Box::new(flt)),
                    vec![zr],
                    dest,
                    modifiers,
                    Some(exact_count(ValueExpr::Const(1))),
                )],
                (),
            )));
        }
        ts.restore(cp);
    }

    // 2. `return(s) half the <flt> <dest> [, rounded up/down]`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["half", "the"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && let Ok((mut dest, modifiers)) = try_parse(ts, parse_zone_dest)
        {
            parse_trailing_under_control(ts, &mut dest);
            let rounding = eat_rounding(ts, Rounding::Up);
            let count = ValueExpr::Div {
                expr: Box::new(ValueExpr::Count(Box::new(flt.clone()))),
                denom: 2,
                rounding,
            };
            return Some(Ok((
                vec![move_zone_op(
                    actor,
                    SubjectRef::Group(Box::new(flt)),
                    Vec::new(),
                    dest,
                    modifiers,
                    Some(exact_count(count)),
                )],
                (),
            )));
        }
        ts.restore(cp);
    }

    // 3. `return(s) <subj> under your control [with a <kind> counter on it]`
    {
        let cp = ts.checkpoint();
        if let Ok(subject) = try_parse(ts, parse_subject_ref)
            && ts.eat_phrase(&["under", "your", "control"])
        {
            let mut modifiers = EntryModifiers::default();
            if ts.eat_word("with")
                && ts.eat_any_word(&["a", "an"])
                && let Ok(ck) = try_parse(ts, parse_counter_kind)
                && ts.eat_any_word(&["counter", "counters"])
                && ts.eat_phrase(&["on", "it"])
            {
                modifiers.with_counter = Some((ck, 1));
            }
            return Some(Ok((
                vec![move_zone_op(
                    actor,
                    subject,
                    Vec::new(),
                    ZoneDest {
                        zone: ZoneKind::Battlefield,
                        owner: ZoneOwner::You,
                        library_position: None,
                        library_order: None,
                        under_control: Some(ZoneOwner::You),
                    },
                    modifiers,
                    None,
                )],
                (),
            )));
        }
        ts.restore(cp);
    }

    // 3b. `return(s) one of those cards [from <zone>] <dest>` (`Goblin Scrapdelver`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["one", "of", "those", "cards"]) {
            let from = super::parse_from_zone_list(ts).unwrap_or_default();
            if let Ok((mut dest, modifiers)) = try_parse(ts, parse_zone_dest) {
                parse_trailing_under_control(ts, &mut dest);
                return Some(Ok((
                    vec![move_zone_op(
                        actor,
                        SubjectRef::OneOfThem(ValueExpr::Const(1)),
                        from,
                        dest,
                        modifiers,
                        None,
                    )],
                    (),
                )));
            }
        }
        ts.restore(cp);
    }

    // 4. `return(s) (each chosen <flt> | one of those <flt>) <dest>`
    {
        let cp = ts.checkpoint();
        let subj_opt = if ts.eat_phrase(&["each", "chosen"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
        {
            Some(SubjectRef::Each(Box::new(flt)))
        } else if ts.eat_phrase(&["one", "of", "those"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
        {
            Some(SubjectRef::Group(Box::new(flt)))
        } else {
            None
        };
        if let Some(subject) = subj_opt
            && let Ok((mut dest, modifiers)) = try_parse(ts, parse_zone_dest)
        {
            parse_trailing_under_control(ts, &mut dest);
            return Some(Ok((
                vec![move_zone_op(
                    actor,
                    subject,
                    Vec::new(),
                    dest,
                    modifiers,
                    None,
                )],
                (),
            )));
        }
        ts.restore(cp);
    }

    // 5. `return(s) all <flt> [from <zone>] that weren't/wasn't put there this way <dest>` (`Bringer of the Last Gift`)
    {
        let cp = ts.checkpoint();
        if ts.eat_word("all")
            && let Ok(mut flt) = try_parse(ts, parse_object_filter)
        {
            let from = super::parse_from_zone_list(ts).unwrap_or_default();
            if ts.eat_any_phrase(&[
                &["that", "weren't", "put", "there", "this", "way"],
                &["that", "wasn't", "put", "there", "this", "way"],
            ]) && let Ok((mut dest, modifiers)) = try_parse(ts, parse_zone_dest)
            {
                parse_trailing_under_control(ts, &mut dest);
                for &z in &from {
                    if !flt.zones.contains(&z) {
                        flt.zones.push(z);
                    }
                }
                let except_flt = ObjectFilter {
                    any_card: true,
                    predicates: vec![FilterPredicate::AffectedByPriorAction(
                        PriorActionKind::SacrificedThisWay,
                    )],
                    ..Default::default()
                };
                return Some(Ok((
                    vec![Effect::ZoneOp {
                        actor,
                        op: ZoneOpKind::Move,
                        subject: SubjectRef::All(Box::new(flt)),
                        from,
                        to: Some(dest),
                        modifiers,
                        except: Some(Box::new(SubjectRef::All(Box::new(except_flt)))),
                        count: None,
                    }],
                    (),
                )));
            }
        }
        ts.restore(cp);
    }

    // 6. `return(s) one of the/those exiled cards (they/you own) <dest>` (`Dimensional Breach`)
    {
        let cp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["one", "of", "the", "exiled", "cards"],
            &["one", "of", "those", "exiled", "cards"],
        ]) {
            let owner_rel = if ts.eat_phrase(&["they", "own"]) {
                Some(crate::ast::ControllerRelation::OwnerThatPlayer)
            } else if ts.eat_phrase(&["you", "own"]) {
                Some(crate::ast::ControllerRelation::OwnerYou)
            } else {
                None
            };
            if let Ok((mut dest, modifiers)) = try_parse(ts, parse_zone_dest) {
                parse_trailing_under_control(ts, &mut dest);
                let exile_z = ZoneRef {
                    zone: ZoneKind::Exile,
                    owner: ZoneOwner::Default,
                };
                let flt = ObjectFilter {
                    any_card: true,
                    owner: owner_rel,
                    zones: vec![exile_z],
                    predicates: vec![FilterPredicate::AffectedByPriorAction(
                        PriorActionKind::ExiledThisWay,
                    )],
                    ..Default::default()
                };
                return Some(Ok((
                    vec![move_zone_op(
                        actor,
                        SubjectRef::Counted {
                            filter: Box::new(flt),
                            count: exact_count(ValueExpr::Const(1)),
                        },
                        vec![exile_z],
                        dest,
                        modifiers,
                        None,
                    )],
                    (),
                )));
            }
        }
        ts.restore(cp);
    }

    // 7. `return(s) <val> of them [at random] <dest>` (`Sinister Waltz`)
    {
        let cp = ts.checkpoint();
        if let Ok(cnt) = try_parse(ts, parse_value_expr)
            && ts.eat_phrase(&["of", "them"])
        {
            let at_random = ts.eat_phrase(&["at", "random"]);
            if let Ok((mut dest, modifiers)) = try_parse(ts, parse_zone_dest) {
                parse_trailing_under_control(ts, &mut dest);
                let flags = if at_random {
                    crate::v2::ir::FilterFlags::AT_RANDOM
                } else {
                    crate::v2::ir::FilterFlags::EMPTY
                };
                let flt = ObjectFilter {
                    any_card: true,
                    flags,
                    predicates: vec![FilterPredicate::AffectedByPriorAction(
                        PriorActionKind::ChosenThisWay,
                    )],
                    ..Default::default()
                };
                return Some(Ok((
                    vec![move_zone_op(
                        actor,
                        SubjectRef::Counted {
                            filter: Box::new(flt),
                            count: exact_count(cnt),
                        },
                        Vec::new(),
                        dest,
                        modifiers,
                        None,
                    )],
                    (),
                )));
            }
        }
        ts.restore(cp);
    }

    // 8. `return(s) the first card <dest>` (`Lifeline`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["the", "first", "card"])
            && let Ok((mut dest, modifiers)) = try_parse(ts, parse_zone_dest)
        {
            parse_trailing_under_control(ts, &mut dest);
            return Some(Ok((
                vec![move_zone_op(
                    actor,
                    SubjectRef::Anaphora(AnaphoraRef::ThatCard),
                    Vec::new(),
                    dest,
                    modifiers,
                    None,
                )],
                (),
            )));
        }
        ts.restore(cp);
    }

    None
}
pub(super) fn try_parse_shuffle_ext(
    ts: &mut TokenStream<'_>,
    actor: PlayerRef,
) -> Option<PResult<(Vec<Effect>, ())>> {
    let cp = ts.checkpoint();
    if ts.eat_any_phrase(&[&["their", "hand"], &["your", "hand"]])
        && ts.eat_comma()
        && {
            let _ = ts.eat_any_word(&["your", "their"]);
            ts.eat_word("graveyard")
        }
        && ts.eat_comma()
        && ts.eat_word("and")
        && let Ok(subj) = try_parse(ts, parse_subject_ref)
        && ts.eat_word("into")
        && let Ok(zref) = try_parse(ts, parse_zone_ref)
    {
        let hand_z = ZoneRef {
            zone: ZoneKind::Hand,
            owner: zref.owner,
        };
        let gy_z = ZoneRef {
            zone: ZoneKind::Graveyard,
            owner: zref.owner,
        };
        let compound = SubjectRef::Compound(vec![
            all_zone_cards_subject(hand_z),
            all_zone_cards_subject(gy_z),
            subj,
        ]);
        let wrap_each = matches!(actor, PlayerRef::EachPlayer | PlayerRef::EachOpponent);
        let eff = simple_zone_op(
            if wrap_each {
                PlayerRef::ThatPlayer
            } else {
                actor
            },
            ZoneOpKind::Shuffle,
            compound,
            Vec::new(),
            Some(shuffled_zone_dest(zref.zone, zref.owner)),
        );
        let out = if wrap_each {
            vec![Effect::ForEach {
                over: crate::v2::ir::ForEachDomain::Player(actor),
                body: vec![eff],
            }]
        } else {
            vec![eff]
        };
        return Some(Ok((out, ())));
    }
    ts.restore(cp);
    if ts.eat_phrase(&["that", "pile"]) {
        return Some(Ok((
            vec![simple_zone_op(
                actor,
                ZoneOpKind::Shuffle,
                SubjectRef::Anaphora(AnaphoraRef::OnePile),
                Vec::new(),
                None,
            )],
            (),
        )));
    }
    if ts.eat_phrase(&["the", "rest", "of", "that", "pile", "into"])
        && let Ok(zref) = try_parse(ts, parse_zone_ref)
    {
        return Some(Ok((
            vec![simple_zone_op(
                actor,
                ZoneOpKind::Shuffle,
                SubjectRef::Anaphora(AnaphoraRef::TheRest),
                Vec::new(),
                Some(shuffled_zone_dest(zref.zone, zref.owner)),
            )],
            (),
        )));
    }
    ts.restore(cp);
    None
}

/// Parse extended `separate(s)` pile specs (`into <N> [face-down] piles`).
pub(super) fn try_parse_separate_piles_ext(
    ts: &mut TokenStream<'_>,
    actor: PlayerRef,
    subject: SubjectRef,
) -> Option<PResult<(Vec<Effect>, ())>> {
    let cp = ts.checkpoint();
    if ts.eat_word("into")
        && let Some(n) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
    {
        let face_down = ts.eat_word("face-down");
        if ts.eat_any_word(&["piles", "pile"]) {
            return Some(Ok((
                vec![simple_zone_op(
                    actor,
                    ZoneOpKind::SeparateIntoPiles {
                        pile_count: n,
                        face_down_piles: if face_down { n } else { 0 },
                    },
                    subject,
                    Vec::new(),
                    None,
                )],
                (),
            )));
        }
    }
    ts.restore(cp);
    None
}

/// Append an optional `and the top <N> card(s) of <zone>` effect onto an `exile` output list.
pub(super) fn push_extra_top_exile(
    out: &mut Vec<Effect>,
    actor: PlayerRef,
    face_down: bool,
    extra: Option<(ZoneRef, ValueExpr)>,
) {
    if let Some((zr, cnt)) = extra {
        out.push(exile_zone_op(
            actor,
            zone_cards_subject(zr),
            vec![zr],
            face_down,
            None,
            Some(exact_count(cnt)),
        ));
    }
}

/// Append an optional `and the top <N> card(s) of <zone>` effect onto a `reveal` output list.
pub(super) fn push_extra_top_reveal(
    out: &mut Vec<Effect>,
    actor: PlayerRef,
    extra: Option<(ZoneRef, ValueExpr)>,
) {
    if let Some((zr, cnt)) = extra {
        out.push(counted_zone_op(
            actor,
            ZoneOpKind::LookTop { reveal: true },
            SubjectRef::Player(actor),
            vec![zr],
            None,
            Some(exact_count(cnt)),
        ));
    }
}

/// Parse extended `look(s) at` clauses (`the cards in the other pile`, `the cards in each pile`).
pub(super) fn try_parse_look_ext(
    ts: &mut TokenStream<'_>,
    actor: PlayerRef,
) -> Option<PResult<(Vec<Effect>, ())>> {
    let cp = ts.checkpoint();
    if ts.eat_any_phrase(&[
        &["the", "cards", "in", "the", "other", "pile"],
        &["the", "cards", "in", "each", "pile"],
    ]) {
        return Some(Ok((
            vec![simple_zone_op(
                actor,
                ZoneOpKind::LookAt,
                SubjectRef::Anaphora(AnaphoraRef::OtherPile),
                Vec::new(),
                None,
            )],
            (),
        )));
    }
    ts.restore(cp);
    None
}

/// Extended `draw(s)` clauses.
pub(super) fn try_parse_draw_ext(
    ts: &mut TokenStream<'_>,
    actor: PlayerRef,
) -> Option<PResult<(Vec<Effect>, ())>> {
    let cp = ts.checkpoint();
    if ts.eat_any_phrase(&[
        &["cards", "and", "lose", "life", "equal", "to"],
        &["cards", "and", "loses", "life", "equal", "to"],
    ]) && let Ok(val) = try_parse(ts, parse_value_expr)
    {
        return Some(Ok((
            vec![
                counted_zone_op(
                    actor,
                    ZoneOpKind::Draw,
                    SubjectRef::Player(actor),
                    vec![ZoneRef {
                        zone: ZoneKind::Library,
                        owner: ZoneOwner::Default,
                    }],
                    Some(simple_zone_dest(ZoneKind::Hand, ZoneOwner::Default)),
                    Some(exact_count(val.clone())),
                ),
                Effect::AdjustLife {
                    player: actor,
                    amount: val,
                    op: crate::v2::ir::LifeOp::Lose,
                },
            ],
            (),
        )));
    }
    ts.restore(cp);
    let (count, up_to) = if ts.eat_phrase(&["up", "to"])
        && let Ok(v) = try_parse(ts, parse_value_expr)
        && ts.eat_any_word(&["cards", "card"])
    {
        (v, true)
    } else if ts.eat_phrase(&["another", "card"]) {
        (ValueExpr::Const(1), false)
    } else if ts.eat_any_phrase(&[
        &[
            "as",
            "many",
            "cards",
            "as",
            "they",
            "discarded",
            "this",
            "way",
        ],
        &[
            "as",
            "many",
            "cards",
            "as",
            "you",
            "discarded",
            "this",
            "way",
        ],
    ]) {
        (
            ValueExpr::PriorActionCount(PriorActionKind::DiscardedThisWay),
            false,
        )
    } else {
        ts.restore(cp);
        return None;
    };
    Some(Ok((
        vec![counted_zone_op(
            actor,
            ZoneOpKind::Draw,
            SubjectRef::Player(actor),
            vec![ZoneRef {
                zone: ZoneKind::Library,
                owner: ZoneOwner::Default,
            }],
            Some(simple_zone_dest(ZoneKind::Hand, ZoneOwner::Default)),
            Some(CountSpec {
                count,
                up_to,
                any_number: false,
            }),
        )],
        (),
    )))
}

/// Extended `reveal(s)` clauses.
pub(super) fn try_parse_reveal_ext(
    ts: &mut TokenStream<'_>,
    actor: PlayerRef,
) -> Option<PResult<(Vec<Effect>, ())>> {
    let cp = ts.checkpoint();
    // `reveal(s) it and place(s) it anywhere within (their|your) program` (`The Grand Calcutron`)
    if ts.eat_phrase(&["it", "and"])
        && ts.eat_any_word(&["place", "places"])
        && ts.eat_phrase(&["it", "anywhere", "within"])
        && ts.eat_any_phrase(&[&["their", "program"], &["your", "program"]])
    {
        return Some(Ok((
            vec![
                super::simple_zone_op(
                    actor,
                    ZoneOpKind::Reveal,
                    SubjectRef::Anaphora(AnaphoraRef::It),
                    Vec::new(),
                    None,
                ),
                Effect::PlaceInProgram {
                    player: actor,
                    object: SubjectRef::Anaphora(AnaphoraRef::It),
                },
            ],
            (),
        )));
    }
    ts.restore(cp);
    // `reveal(s) the number (you|they) chose` (`The Toymaker's Trap`)
    if ts.eat_any_phrase(&[
        &["the", "number", "you", "chose"],
        &["the", "number", "they", "chose"],
    ]) {
        return Some(Ok((
            vec![super::player_action(
                actor,
                crate::v2::ir::PlayerActionKind::RevealChoicesSimultaneously,
                Duration::Instant,
            )],
            (),
        )));
    }
    // `reveal(s) (them | those numbers | those choices) simultaneously [and <rest>]` (`Goblin Game`, `Wheel of Misfortune`)
    if ts.eat_any_phrase(&[&["them"], &["those", "numbers"], &["those", "choices"]])
        && ts.eat_word("simultaneously")
    {
        let mut out = vec![super::player_action(
            actor,
            crate::v2::ir::PlayerActionKind::RevealChoicesSimultaneously,
            Duration::Instant,
        )];
        let acp = ts.checkpoint();
        if ts.eat_word("and")
            && let Ok((extra, ())) = try_parse(ts, |s| {
                super::player_verbs::parse_player_verb_frame(s, actor)
            })
        {
            out.extend(extra);
        } else {
            ts.restore(acp);
        }
        return Some(Ok((out, ())));
    }
    ts.restore(cp);
    // `reveal(s) exactly <val> <flt> [from <zone>]` (`Extrapolate the Impossible`)
    if ts.eat_word("exactly")
        && let Ok(count) = try_parse(ts, parse_value_expr)
        && let Ok(flt) = try_parse(ts, parse_object_filter)
    {
        let from = super::parse_from_zone_list(ts).unwrap_or_default();
        return Some(Ok((
            vec![counted_zone_op(
                actor,
                ZoneOpKind::Reveal,
                SubjectRef::Group(Box::new(flt)),
                from,
                None,
                Some(CountSpec {
                    count,
                    up_to: false,
                    any_number: false,
                }),
            )],
            (),
        )));
    }
    ts.restore(cp);
    // `reveal(s) their/your chosen card(s)` (`Stronghold Gambit`)
    {
        let chosen_owner = if ts
            .eat_any_phrase(&[&["their", "chosen", "card"], &["their", "chosen", "cards"]])
        {
            Some((
                crate::ast::ControllerRelation::OwnerThatPlayer,
                ZoneOwner::ThatPlayer,
            ))
        } else if ts.eat_any_phrase(&[&["your", "chosen", "card"], &["your", "chosen", "cards"]]) {
            Some((crate::ast::ControllerRelation::OwnerYou, ZoneOwner::You))
        } else {
            None
        };
        if let Some((owner_rel, z_owner)) = chosen_owner {
            let hand_z = ZoneRef {
                zone: ZoneKind::Hand,
                owner: z_owner,
            };
            let flt = ObjectFilter {
                any_card: true,
                owner: Some(owner_rel),
                zones: vec![hand_z],
                predicates: vec![FilterPredicate::AffectedByPriorAction(
                    PriorActionKind::ChosenThisWay,
                )],
                ..Default::default()
            };
            return Some(Ok((
                vec![simple_zone_op(
                    actor,
                    ZoneOpKind::Reveal,
                    SubjectRef::All(Box::new(flt)),
                    vec![hand_z],
                    None,
                )],
                (),
            )));
        }
    }
    ts.restore(cp);
    if let Ok(zr) = try_parse(ts, parse_zone_ref)
        && zr.zone == ZoneKind::Library
    {
        return Some(Ok((
            vec![simple_zone_op(
                actor,
                ZoneOpKind::Reveal,
                SubjectRef::Player(actor),
                vec![zr],
                None,
            )],
            (),
        )));
    }
    ts.restore(cp);
    if let Ok(count) = try_parse(ts, parse_value_expr)
        && ts.eat_any_word(&["cards", "card"])
    {
        let top = ts.eat_phrase(&["from", "the", "top", "of"]);
        let rand = !top && ts.eat_phrase(&["at", "random", "from"]);
        if (top || rand)
            && let Ok(zr) = try_parse(ts, parse_zone_ref)
        {
            return Some(Ok((
                vec![counted_zone_op(
                    actor,
                    if top {
                        ZoneOpKind::LookTop { reveal: true }
                    } else {
                        ZoneOpKind::Reveal
                    },
                    SubjectRef::Player(actor),
                    vec![zr],
                    None,
                    Some(exact_count(count)),
                )],
                (),
            )));
        }
    }
    ts.restore(cp);
    None
}

/// Extended `search <zone> for a number of <flt> (less than or equal to | equal to) <val>`
/// and `search <zone> for a land card of each basic land type`.
pub(super) fn try_parse_search_for_ext(
    ts: &mut TokenStream<'_>,
    actor: PlayerRef,
    libs: &[ZoneRef],
) -> Option<PResult<(Vec<Effect>, ())>> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["a", "land", "card", "of"])
        && ts.eat_word("each")
        && ts.eat_phrase(&["basic", "land", "type"])
    {
        let flt = ObjectFilter {
            any_types: crate::ast::CardTypeMask::LAND,
            predicates: vec![FilterPredicate::HasBasicLandType],
            ..Default::default()
        };
        return Some(Ok((
            vec![counted_zone_op(
                actor,
                ZoneOpKind::SearchLibrary {
                    reveal: false,
                    shuffle: false,
                    exact: false,
                },
                SubjectRef::Group(Box::new(flt)),
                libs.to_vec(),
                None,
                Some(CountSpec {
                    count: ValueExpr::Const(5),
                    up_to: true,
                    any_number: false,
                }),
            )],
            (),
        )));
    }
    ts.restore(cp);
    if ts.eat_phrase(&["a", "number", "of"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
    {
        let up_to = ts.eat_phrase(&["less", "than", "or", "equal", "to"]);
        let eq = !up_to && ts.eat_phrase(&["equal", "to"]);
        if up_to || eq {
            let Ok(count) = try_parse(ts, parse_value_expr) else {
                ts.restore(cp);
                return None;
            };
            return Some(Ok((
                vec![counted_zone_op(
                    actor,
                    ZoneOpKind::SearchLibrary {
                        reveal: false,
                        shuffle: false,
                        exact: false,
                    },
                    SubjectRef::Group(Box::new(flt)),
                    libs.to_vec(),
                    None,
                    Some(CountSpec {
                        count,
                        up_to,
                        any_number: false,
                    }),
                )],
                (),
            )));
        }
    }
    ts.restore(cp);
    None
}
