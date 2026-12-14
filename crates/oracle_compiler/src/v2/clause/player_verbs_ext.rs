//! Extended player verb frames, voting, choosing, melding, converting, unattaching,
//! reselecting, and manifest/cloak helpers for `v2`.
//!
//! Keeps `clause/player_verbs.rs` well below the 2,500 LOC ceiling while providing strictly-typed
//! compositional parsers for high-fanout MTG effect phrasings.

use crate::ast::{CardTypeMask, ColorMask, PlayerStatKind};
use crate::v2::clause::player_verbs::parse_player_verb_frame;
use crate::v2::condition::parse_condition;
use crate::v2::filter::{
    parse_counter_kind, parse_keyword_list, parse_object_filter, parse_subject_ref, parse_zone_ref,
};
use crate::v2::ir::{
    AnaphoraRef, CharacteristicKind, ChoiceKind, CountSpec, Duration, Effect, EntryModifiers,
    ForEachDomain, LifeOp, ObjectFilter, ObjectMutation, ObjectStateAction, PlayerActionKind,
    PlayerMutation, PlayerRef, PriorActionKind, StaticAbility, SubjectRef, SubjectStaticRule,
    ValueExpr, VoteDomain, ZoneKind, ZoneOpKind, ZoneOwner, ZoneRef,
};
use crate::v2::lexer::TokenKind;
use crate::v2::parser::{PResult, TokenStream, opt, try_parse};
use crate::v2::value::parse_value_expr;
use crate::vocab::lookup_color;

use super::{
    apply_continuous, compile_quoted_face, counted_zone_op, exact_count, move_zone_op, mutate_obj,
    mutate_player, player_action, prompt_choice, simple_zone_dest, simple_zone_op,
    zone_cards_subject,
};

/// Consume an optional capitalized proper name (e.g. `Hanweir, the Writhing Township`,
/// `~, Gaea Incarnate`, `Chittering Host`, `Brisela, Voice of Nightmares`).
pub(super) fn eat_proper_name_words(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    let mut consumed = 0usize;
    while consumed < 8 {
        if ts.eat_tilde() {
            let _ = ts.eat_word("'s");
            consumed += 1;
            let _ = ts.eat_comma();
            continue;
        }
        if let Some(w) = ts.peek_word() {
            let low = w.to_ascii_lowercase();
            let is_cap = w.chars().next().is_some_and(|c| c.is_ascii_uppercase());
            let is_connector = consumed > 0
                && matches!(
                    low.as_str(),
                    "the" | "of" | "to" | "in" | "at" | "on" | "from" | "for" | "and"
                );
            if is_cap || is_connector {
                ts.next_word();
                consumed += 1;
                let ccp = ts.checkpoint();
                if ts.eat_comma() {
                    let next_ok = ts.peek().is_some_and(|t| match t.kind {
                        TokenKind::Tilde => true,
                        TokenKind::Word(nw) => {
                            nw.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                                || nw.eq_ignore_ascii_case("the")
                        }
                        _ => false,
                    });
                    if !next_ok {
                        ts.restore(ccp);
                        break;
                    }
                }
                continue;
            }
        }
        break;
    }
    if consumed == 0 {
        ts.restore(cp);
        false
    } else {
        true
    }
}

/// Extended `choose(s)` verb frames delegated from `player_verbs.rs` before generic subject fallback.
pub(super) fn try_parse_choose_ext(
    ts: &mut TokenStream<'_>,
    actor: PlayerRef,
) -> Option<PResult<(Vec<Effect>, ())>> {
    let choose = |kind| Some(Ok((vec![prompt_choice(actor, kind)], ())));

    // 0. `choose(s) to <player_verb_frame>` (`Covenant of Minds`)
    {
        let cp = ts.checkpoint();
        if ts.eat_word("to")
            && let Ok((body, ())) = try_parse(ts, |s| parse_player_verb_frame(s, actor))
        {
            return Some(Ok((body, ())));
        }
        ts.restore(cp);
    }

    // 0a. `choose(s) a kind of counter at random that <subj> doesn't have on it from among <k1>, ..., and <kN>`
    {
        let cp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["a", "kind", "of", "counter", "at", "random", "that"],
            &["a", "counter", "at", "random", "that"],
        ]) && let Ok(subject) = try_parse(ts, parse_subject_ref)
            && ts.eat_any_phrase(&[
                &["doesn't", "have", "on", "it", "from", "among"],
                &["does", "not", "have", "on", "it", "from", "among"],
                &["doesn't", "already", "have", "on", "it", "from", "among"],
            ])
        {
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
            if !kinds.is_empty() {
                return choose(ChoiceKind::ChooseRandomMissingCounter { subject, kinds });
            }
        }
        ts.restore(cp);
    }

    // 0a-2. `choose(s) a counter on <object-subject>` (e.g. Aven Courier)
    {
        let cp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["a", "counter", "on"],
            &["a", "kind", "of", "counter", "on"],
        ]) && let Ok(subject) = try_parse(ts, parse_subject_ref)
            && !matches!(subject, SubjectRef::Compound(_) | SubjectRef::Player(_))
        {
            return choose(ChoiceKind::ChooseCounterOn(subject));
        }
        ts.restore(cp);
    }

    // 0b. `choose(s) <N> abilities from among <kw1>, <kw2>, ..., and <kwN>`
    {
        let cp = ts.checkpoint();
        let count_opt = if ts.eat_any_word(&["a", "an"]) {
            Some(1u8)
        } else {
            ts.next_number(false).and_then(|n| u8::try_from(n).ok())
        };
        if let Some(count) = count_opt
            && ts.eat_any_word(&["abilities", "ability"])
            && ts.eat_phrase(&["from", "among"])
            && let Ok((keywords, _)) = try_parse(ts, parse_keyword_list)
            && !keywords.is_empty()
        {
            return choose(ChoiceKind::ChooseAbilitiesFromList { count, keywords });
        }
        ts.restore(cp);
    }

    // 1. `choose(s) one of (those|the|their|your) piles [at random]`
    {
        let cp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["one", "of", "those", "piles"],
            &["one", "of", "the", "piles"],
            &["one", "of", "their", "piles"],
            &["one", "of", "your", "piles"],
        ]) {
            let _ = ts.eat_phrase(&["at", "random"]);
            return Some(Ok((
                vec![simple_zone_op(
                    actor,
                    ZoneOpKind::ChoosePile,
                    SubjectRef::Anaphora(AnaphoraRef::OnePile),
                    Vec::new(),
                    None,
                )],
                (),
            )));
        }
        ts.restore(cp);
    }

    // 2. `choose(s) one of the top <val> cards of <zone>`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["one", "of", "the", "top"])
            && let Ok(cnt) = try_parse(ts, parse_value_expr)
            && ts.eat_any_word(&["cards", "card"])
            && ts.eat_word("of")
            && let Ok(zref) = try_parse(ts, parse_zone_ref)
        {
            return choose(ChoiceKind::ChooseObject(SubjectRef::Counted {
                filter: Box::new(ObjectFilter {
                    any_card: true,
                    zones: vec![zref],
                    ..Default::default()
                }),
                count: exact_count(cnt),
            }));
        }
        ts.restore(cp);
    }

    // 3. `choose(s) one of (the|those) (exiled|revealed) cards [at random]` / `choose(s) one [of them] [at random]`
    let prior_choice_pred = if ts.eat_any_phrase(&[
        &["one", "of", "the", "exiled", "cards"],
        &["one", "of", "those", "exiled", "cards"],
    ]) {
        Some(crate::v2::ir::FilterPredicate::AffectedByPriorAction(
            crate::v2::ir::PriorActionKind::ExiledThisWay,
        ))
    } else if ts.eat_any_phrase(&[
        &["one", "of", "the", "revealed", "cards"],
        &["one", "of", "those", "revealed", "cards"],
    ]) {
        Some(crate::v2::ir::FilterPredicate::AffectedByPriorAction(
            crate::v2::ir::PriorActionKind::RevealedThisWay,
        ))
    } else if ts.eat_phrase(&["one", "of", "them"]) {
        Some(crate::v2::ir::FilterPredicate::AmongPriorCards)
    } else {
        None
    };
    if let Some(pred) = prior_choice_pred {
        let subj = if ts.eat_phrase(&["at", "random"]) {
            SubjectRef::Counted {
                filter: Box::new(ObjectFilter {
                    any_card: true,
                    flags: crate::v2::ir::FilterFlags::AT_RANDOM,
                    predicates: vec![pred],
                    ..Default::default()
                }),
                count: exact_count(ValueExpr::Const(1)),
            }
        } else {
            SubjectRef::OneOfThem(ValueExpr::Const(1))
        };
        return choose(ChoiceKind::ChooseObject(subj));
    }
    {
        let ocp = ts.checkpoint();
        if ts.eat_word("one")
            && (ts.is_eof()
                || matches!(
                    ts.peek().map(|t| &t.kind),
                    Some(TokenKind::Comma | TokenKind::Period)
                ))
        {
            return choose(ChoiceKind::ChooseObject(SubjectRef::OneOfThem(
                ValueExpr::Const(1),
            )));
        }
        ts.restore(ocp);
    }

    // 5. `choose(s) a [second|third] player to <player_verb_frame>`
    {
        let cp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["a", "second", "player", "to"],
            &["a", "third", "player", "to"],
            &["a", "player", "to"],
        ]) && let Ok((body, ())) =
            try_parse(ts, |s| parse_player_verb_frame(s, PlayerRef::ChosenPlayer))
        {
            return Some(Ok((
                vec![
                    prompt_choice(
                        actor,
                        ChoiceKind::ChooseObject(SubjectRef::Player(PlayerRef::AnyPlayer)),
                    ),
                    Effect::ForEach {
                        over: ForEachDomain::Player(PlayerRef::ChosenPlayer),
                        body,
                    },
                ],
                (),
            )));
        }
        ts.restore(cp);
    }

    // 6. `choose(s) [a kind of] counter [at random] [that ~ doesn't have on it] [on <subj>] [from among <kinds>]`
    {
        let cp = ts.checkpoint();
        if ts.eat_any_phrase(&[&["a", "kind", "of", "counter"], &["a", "counter"]]) {
            let _ = ts.eat_phrase(&["at", "random"]);
            let _ = ts.eat_word("that")
                && ts.eat_tilde()
                && ts.eat_phrase(&["doesn't", "have", "on", "it"]);
            let subj = if ts.eat_word("on") {
                if let Ok(s) = try_parse(ts, parse_subject_ref) {
                    let ocp = ts.checkpoint();
                    if !(ts.eat_word("or") && try_parse(ts, parse_subject_ref).is_ok()) {
                        ts.restore(ocp);
                    }
                    s
                } else {
                    SubjectRef::Anaphora(AnaphoraRef::It)
                }
            } else {
                SubjectRef::Anaphora(AnaphoraRef::It)
            };
            if ts.eat_phrase(&["from", "among"]) {
                while try_parse(ts, parse_counter_kind).is_ok() {
                    let _ = ts.eat_comma();
                    let _ = ts.eat_any_word(&["and", "or"]);
                }
            }
            return choose(ChoiceKind::ChooseObject(subj));
        }
        ts.restore(cp);
    }

    // 6b. `choose(s) a different (opponent | player | <flt> [from among them])` (`Dack Fayden`, `Manifold Insights`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["a", "different"]) {
            if ts.eat_word("opponent") {
                return choose(ChoiceKind::ChooseObject(SubjectRef::Player(
                    PlayerRef::AnotherOpponent,
                )));
            }
            if ts.eat_word("player") {
                return choose(ChoiceKind::ChooseObject(SubjectRef::Player(
                    PlayerRef::AnyOtherPlayer,
                )));
            }
            if let Ok(mut flt) = try_parse(ts, parse_object_filter)
                && !flt.is_empty()
            {
                flt.predicates
                    .push(crate::v2::ir::FilterPredicate::NotAlreadyChosen);
                if ts.eat_phrase(&["from", "among", "them"])
                    || ts.eat_phrase(&["from", "among", "those", "cards"])
                {
                    flt.predicates
                        .push(crate::v2::ir::FilterPredicate::AmongPriorCards);
                }
                return choose(ChoiceKind::ChooseObject(SubjectRef::Group(Box::new(flt))));
            }
        }
        ts.restore(cp);
    }

    // 6c. `choose(s) (one|a) [nonland] card of each color [from it | from among them]` (`Noxious Vapors`)
    {
        let cp = ts.checkpoint();
        if ts.eat_any_word(&["one", "a"]) {
            let nonland = ts.eat_word("nonland");
            if ts.eat_phrase(&["card", "of", "each", "color"]) {
                let mut preds = vec![crate::v2::ir::FilterPredicate::CardOfEachColor { nonland }];
                if ts.eat_phrase(&["from", "among", "them"]) || ts.eat_phrase(&["from", "it"]) {
                    preds.push(crate::v2::ir::FilterPredicate::AmongPriorCards);
                }
                let mut flt = ObjectFilter {
                    any_card: true,
                    predicates: preds,
                    ..Default::default()
                };
                if nonland {
                    flt.forbidden_types = flt.forbidden_types.union(CardTypeMask::LAND);
                }
                return choose(ChoiceKind::ChooseObject(SubjectRef::Group(Box::new(flt))));
            }
        }
        ts.restore(cp);
    }

    // 6d. `choose(s) <flt> one at a time until each <flt2> has been chosen` (`Starlight Spectacular`)
    {
        let cp = ts.checkpoint();
        if let Ok(flt) = try_parse(ts, parse_object_filter)
            && !flt.is_empty()
            && ts.eat_phrase(&["one", "at", "a", "time", "until", "each"])
            && let Ok(flt2) = try_parse(ts, parse_object_filter)
            && !flt2.is_empty()
            && ts.eat_phrase(&["has", "been", "chosen"])
        {
            return Some(Ok((
                vec![mutate_player(
                    actor,
                    PlayerMutation::ChooseCreaturesOneAtATimeUntilAllChosen(Box::new(flt)),
                    Duration::Instant,
                )],
                (),
            )));
        }
        ts.restore(cp);
    }

    // 6e. `choose(s) a number of <flt> equal to <val>` (`Balance`, `Restore Balance`, `Magus of the Balance`, `Balancing Act`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["a", "number", "of"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && !flt.is_empty()
            && ts.eat_phrase(&["equal", "to"])
        {
            let vcp = ts.checkpoint();
            if let Ok(val) = try_parse(ts, parse_value_expr) {
                if matches!(val, ValueExpr::MinPlayerCount { .. }) {
                    return Some(Ok((
                        vec![mutate_player(
                            actor,
                            PlayerMutation::BalanceKeepFewest {
                                filter: Box::new(flt),
                            },
                            Duration::Instant,
                        )],
                        (),
                    )));
                }
                return choose(ChoiceKind::ChooseObject(SubjectRef::Counted {
                    filter: Box::new(flt),
                    count: exact_count(val),
                }));
            }
            ts.restore(vcp);
            if ts.eat_phrase(&["the", "number", "of"])
                && let Ok(ref_flt) = try_parse(ts, parse_object_filter)
                && !ref_flt.is_empty()
                && ts.eat_phrase(&["controlled", "by", "the", "player"])
                && ts.eat_phrase(&["who", "controls", "the", "fewest"])
            {
                return Some(Ok((
                    vec![mutate_player(
                        actor,
                        PlayerMutation::BalanceKeepFewest {
                            filter: Box::new(flt),
                        },
                        Duration::Instant,
                    )],
                    (),
                )));
            }
        }
        ts.restore(cp);
    }

    // 7. `choose(s) a number [...]` / `choose(s) 1, 2, or 3 [at random]`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["a", "number"]) {
            let kind = {
                let gcp = ts.checkpoint();
                if ts.eat_phrase(&["greater", "than"])
                    && let Some(n) = ts.next_number(false)
                {
                    CharacteristicKind::NumberAtLeast(
                        u8::try_from(n.saturating_add(1).max(0)).unwrap_or(1),
                    )
                } else {
                    ts.restore(gcp);
                    let bcp = ts.checkpoint();
                    if ts.eat_word("between")
                        && let Some(lo) = ts.next_number(false)
                        && ts.eat_word("and")
                        && let Some(hi) = ts.next_number(false)
                    {
                        let exclude_previously_chosen = ts
                            .eat_phrase(&["that", "hasn't", "been", "chosen", "yet"])
                            || ts.eat_phrase(&["that", "hasn't", "been", "chosen"]);
                        CharacteristicKind::NumberInRange {
                            min: u8::try_from(lo.max(0)).unwrap_or(0),
                            max: u8::try_from(hi.max(0)).unwrap_or(0),
                            exclude_previously_chosen,
                        }
                    } else {
                        ts.restore(bcp);
                        let ncp = ts.checkpoint();
                        if let Some(n) = ts.next_number(false) {
                            let v = u8::try_from(n.max(0)).unwrap_or(0);
                            if ts.eat_phrase(&["or", "greater"]) {
                                CharacteristicKind::NumberAtLeast(v)
                            } else if ts.eat_phrase(&["or", "less"]) {
                                CharacteristicKind::NumberAtMost(v)
                            } else {
                                ts.restore(ncp);
                                CharacteristicKind::Number
                            }
                        } else {
                            ts.restore(ncp);
                            CharacteristicKind::Number
                        }
                    }
                }
            };
            let _ = ts.eat_phrase(&["that", "hasn't", "been", "chosen"]);
            if !ts.peek_phrase(&["and", "a"]) && !ts.peek_phrase(&["and", "an"]) {
                return choose(ChoiceKind::ChooseCharacteristic(kind));
            }
        }
        ts.restore(cp);
        if let Some(first) = ts.next_number(false)
            && ts.eat_comma()
            && let Some(second) = ts.next_number(false)
        {
            let mut values = vec![first, second];
            while ts.eat_comma() {
                if ts.eat_word("or") {
                    if let Some(last) = ts.next_number(false) {
                        values.push(last);
                    }
                    break;
                }
                if let Some(n) = ts.next_number(false) {
                    values.push(n);
                } else {
                    break;
                }
            }
            let random = ts.eat_phrase(&["at", "random"]);
            let min = values.iter().copied().min().unwrap_or(0);
            let max = values.iter().copied().max().unwrap_or(min);
            return choose(ChoiceKind::ChooseCharacteristic(
                CharacteristicKind::NumberRange { min, max, random },
            ));
        }
        ts.restore(cp);
    }

    // 10. `choose(s) and sacrifice(s) <subj>`
    {
        let cp = ts.checkpoint();
        if ts.eat_any_phrase(&[&["and", "sacrifices"], &["and", "sacrifice"]])
            && let Ok(subject) = try_parse(ts, parse_subject_ref)
        {
            return Some(Ok((
                vec![simple_zone_op(
                    actor,
                    ZoneOpKind::Sacrifice,
                    subject,
                    vec![ZoneRef {
                        zone: ZoneKind::Battlefield,
                        owner: ZoneOwner::Default,
                    }],
                    None,
                )],
                (),
            )));
        }
        ts.restore(cp);
    }

    // 11. `choose(s) exactly <N> <flt>` / `<N> or <M> <flt>` / `up to <val> <flt>` / `the same number of <flt>` / `a party from among <flt>`
    {
        let cp = ts.checkpoint();
        if let Some(min_n) = ts.next_number(false)
            && ts.eat_word("or")
            && let Some(max_n) = ts.next_number(false)
            && min_n <= max_n
            && let Ok(min) = u8::try_from(min_n)
            && let Ok(max) = u8::try_from(max_n)
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && !flt.is_empty()
        {
            return choose(ChoiceKind::ChooseObjectsRange {
                min,
                max,
                filter: Box::new(flt),
            });
        }
        ts.restore(cp);
        if ts.eat_word("exactly")
            && let Ok(count) = try_parse(ts, parse_value_expr)
            && let Ok(flt) = try_parse(ts, parse_object_filter)
        {
            return choose(ChoiceKind::ChooseObject(SubjectRef::Counted {
                filter: Box::new(flt),
                count: exact_count(count),
            }));
        }
        ts.restore(cp);
        if ts.eat_phrase(&["up", "to"])
            && let Ok(count) = try_parse(ts, parse_value_expr)
            && !ts.peek_phrase(&["target"])
            && !ts.peek_phrase(&["other", "target"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && !ts.peek_phrase(&["target"])
        {
            let _ = ts.eat_any_phrase(&[&["from", "it"], &["from", "among", "them"]]);
            return choose(ChoiceKind::ChooseObject(SubjectRef::Counted {
                filter: Box::new(flt),
                count: CountSpec {
                    count,
                    up_to: true,
                    any_number: false,
                },
            }));
        }
        ts.restore(cp);
        if ts.eat_phrase(&["the", "same", "number", "of"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
        {
            return choose(ChoiceKind::ChooseObject(SubjectRef::Counted {
                filter: Box::new(flt),
                count: exact_count(ValueExpr::PriorActionCount(PriorActionKind::ThatMany)),
            }));
        }
        ts.restore(cp);
        if ts.eat_phrase(&["a", "party", "from", "among"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
        {
            return choose(ChoiceKind::ChooseObject(SubjectRef::Group(Box::new(flt))));
        }
        ts.restore(cp);
    }

    // 11b. `choose(s) a land [they control | you control] of each basic land type`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["a", "land"]) {
            let ctrl = if ts.eat_phrase(&["they", "control"]) {
                Some(crate::ast::ControllerRelation::ThatPlayer)
            } else if ts.eat_phrase(&["you", "control"]) {
                Some(crate::ast::ControllerRelation::You)
            } else {
                None
            };
            if ts.eat_word("of") && ts.eat_word("each") && ts.eat_phrase(&["basic", "land", "type"])
            {
                return choose(ChoiceKind::ChooseObject(SubjectRef::All(Box::new(
                    ObjectFilter {
                        any_types: CardTypeMask::LAND,
                        controller: ctrl,
                        predicates: vec![crate::v2::ir::FilterPredicate::HasBasicLandType],
                        ..Default::default()
                    },
                ))));
            }
        }
        ts.restore(cp);
    }

    // 12. `choose(s) from [among] <subj|it|them> <obj1> [, <obj2>, and <objN>]`
    {
        let cp = ts.checkpoint();
        if ts.eat_word("from") {
            let _ = ts.eat_word("among");
            let src_ok =
                ts.eat_any_word(&["it", "them"]) || try_parse(ts, parse_subject_ref).is_ok();
            if src_ok {
                let mut objs = Vec::new();
                if ts.eat_phrase(&["a", "land", "of", "each", "basic", "land", "type"]) {
                    objs.push(SubjectRef::All(Box::new(ObjectFilter {
                        any_types: CardTypeMask::LAND,
                        ..Default::default()
                    })));
                } else {
                    while let Ok(s) = try_parse(ts, parse_subject_ref) {
                        objs.push(s);
                        let sep_cp = ts.checkpoint();
                        let had_comma = ts.eat_comma();
                        let had_and = ts.eat_word("and");
                        if (had_comma || had_and)
                            && !ts.peek_word().is_some_and(|w| {
                                matches!(
                                    w.to_ascii_lowercase().as_str(),
                                    "then" | "sacrifice" | "sacrifices" | "exile" | "exiles"
                                )
                            })
                        {
                            continue;
                        }
                        ts.restore(sep_cp);
                        break;
                    }
                }
                if !objs.is_empty() {
                    let subj = if objs.len() == 1 {
                        objs.remove(0)
                    } else {
                        SubjectRef::Compound(objs)
                    };
                    return choose(ChoiceKind::ChooseObject(subj));
                }
            }
        }
        ts.restore(cp);
    }

    // 13. Multi-object list `choose(s) <obj1>, <obj2> [, ...], and <objN> [from among <subj>]`
    {
        let cp = ts.checkpoint();
        if let Ok(first) = try_parse(ts, parse_subject_ref) {
            let mut items = vec![first];
            loop {
                let sep_cp = ts.checkpoint();
                let had_comma = ts.eat_comma();
                let had_and = ts.eat_word("and");
                if (had_comma || had_and)
                    && !ts.peek_word().is_some_and(|w| {
                        matches!(
                            w.to_ascii_lowercase().as_str(),
                            "then"
                                | "sacrifice"
                                | "sacrifices"
                                | "exile"
                                | "exiles"
                                | "put"
                                | "puts"
                                | "return"
                                | "returns"
                                | "destroy"
                                | "destroys"
                                | "tap"
                                | "taps"
                                | "untap"
                                | "untaps"
                                | "you"
                                | "they"
                                | "that"
                        )
                    })
                    && let Ok(next_s) = try_parse(ts, parse_subject_ref)
                {
                    items.push(next_s);
                    continue;
                }
                ts.restore(sep_cp);
                break;
            }
            if items.len() >= 2 {
                let fcp = ts.checkpoint();
                if !(ts.eat_phrase(&["from", "among"]) && try_parse(ts, parse_subject_ref).is_ok())
                {
                    ts.restore(fcp);
                }
                return choose(ChoiceKind::ChooseObject(SubjectRef::Compound(items)));
            }
        }
        ts.restore(cp);
    }

    // 14. `choose(s) <kw1>, <kw2>, ... or <kwN>`
    {
        let cp = ts.checkpoint();
        if let Ok((kws, _)) = try_parse(ts, parse_keyword_list)
            && kws.len() >= 2
        {
            return choose(ChoiceKind::ChooseKeywordAndGrant {
                subject: SubjectRef::Anaphora(AnaphoraRef::It),
                keywords: kws,
                duration: Duration::UntilEndOfTurn,
            });
        }
        ts.restore(cp);
    }

    // 15. Bare `choose(s) one [at random]`
    {
        let cp = ts.checkpoint();
        if ts.eat_word("one") {
            let _ = ts.eat_phrase(&["at", "random"]);
            if ts.is_eof()
                || matches!(
                    ts.peek().map(|t| &t.kind),
                    Some(TokenKind::Period | TokenKind::Comma)
                )
            {
                return choose(ChoiceKind::ChooseObject(SubjectRef::OneOfThem(
                    ValueExpr::Const(1),
                )));
            }
        }
        ts.restore(cp);
    }

    None
}

/// Extended player-initiated verb frames delegated from `player_verbs.rs` before its final error.
pub(super) fn try_parse_player_verb_ext(
    ts: &mut TokenStream<'_>,
    actor: PlayerRef,
) -> Option<PResult<(Vec<Effect>, ())>> {
    // 3z. `place(s) <subj> anywhere within (their|your) program` (`The Grand Calcutron`)
    {
        let pcp = ts.checkpoint();
        if ts.eat_any_word(&["place", "places"])
            && let Ok(object) = try_parse(ts, parse_subject_ref)
            && ts.eat_phrase(&["anywhere", "within"])
            && ts.eat_any_phrase(&[&["their", "program"], &["your", "program"]])
        {
            return Some(Ok((
                vec![Effect::PlaceInProgram {
                    player: actor,
                    object,
                }],
                (),
            )));
        }
        ts.restore(pcp);
    }

    // 4. `convert(s) <subj>`
    if ts.eat_any_word(&["convert", "converts"]) {
        if let Ok(subject) = try_parse(ts, parse_subject_ref) {
            return Some(Ok((
                vec![mutate_obj(
                    subject,
                    ObjectMutation::StateAction(ObjectStateAction::Transform),
                    Duration::Instant,
                )],
                (),
            )));
        }
        return Some(Err(ts.err("expected subject after `convert`")));
    }

    // 4b. `unattach(es) <subj> [from <host>]` (`Stolen Uniform`, `Disarm`, `Carry Away`, `Fulgent Distraction`, `Akiri`)
    if ts.eat_any_word(&["unattach", "unattaches"]) {
        if let Ok(mut subject) = try_parse(ts, parse_subject_ref) {
            let fcp = ts.checkpoint();
            if ts.eat_word("from") {
                if let Ok(host) = try_parse(ts, parse_subject_ref) {
                    let attached = crate::v2::ir::FilterPredicate::AttachedTo(Box::new(host));
                    let attached_ok = match &mut subject {
                        SubjectRef::All(f)
                        | SubjectRef::Each(f)
                        | SubjectRef::Group(f)
                        | SubjectRef::Counted { filter: f, .. }
                        | SubjectRef::TargetObject { filter: f, .. } => {
                            f.predicates.push(attached);
                            true
                        }
                        _ => false,
                    };
                    if !attached_ok {
                        ts.restore(fcp);
                    }
                } else {
                    ts.restore(fcp);
                }
            }
            return Some(Ok((
                vec![mutate_obj(
                    subject,
                    ObjectMutation::Unattach,
                    Duration::Instant,
                )],
                (),
            )));
        }
        return Some(Err(ts.err("expected subject after `unattach`")));
    }

    // 7. `reselect(s) which player [or permanent] <subj> is attacking` / `reselect(s) (its target | the targets) at random [for <subj>]`
    {
        let cp = ts.checkpoint();
        if ts.eat_any_word(&["reselect", "reselects"]) {
            let retarget = |subj| {
                Some(Ok((
                    vec![mutate_player(
                        actor,
                        PlayerMutation::Retarget {
                            subject: Box::new(subj),
                            new_target: None,
                        },
                        Duration::Instant,
                    )],
                    (),
                )))
            };
            if ts.eat_any_phrase(&[
                &["which", "player", "or", "permanent"],
                &["which", "player"],
            ]) && let Ok(subj) = try_parse(ts, parse_subject_ref)
                && ts.eat_phrase(&["is", "attacking"])
            {
                return retarget(subj);
            }
            ts.restore(cp);
            if ts.eat_any_word(&["reselect", "reselects"])
                && ts.eat_any_phrase(&[
                    &["its", "target", "at", "random"],
                    &["the", "targets", "at", "random"],
                ])
            {
                let subj = if ts.eat_word("for") {
                    let s1 = try_parse(ts, parse_subject_ref)
                        .unwrap_or(SubjectRef::Anaphora(AnaphoraRef::ThatSpell));
                    let acp = ts.checkpoint();
                    if ts.eat_word("and")
                        && let Ok(s2) = try_parse(ts, parse_subject_ref)
                    {
                        SubjectRef::Compound(vec![s1, s2])
                    } else {
                        ts.restore(acp);
                        s1
                    }
                } else {
                    SubjectRef::Anaphora(AnaphoraRef::ThatSpell)
                };
                return Some(Ok((
                    vec![mutate_player(
                        actor,
                        PlayerMutation::RetargetAtRandom {
                            subject: Box::new(subj),
                        },
                        Duration::Instant,
                    )],
                    (),
                )));
            }
        }
        ts.restore(cp);
    }

    // 11. `spend(s) [<color>] mana as though it were mana of any (color|type) [to ...]`
    {
        let cp = ts.checkpoint();
        if ts.eat_any_word(&["spend", "spends"]) {
            if let Some(w) = ts.peek_word()
                && (lookup_color(&w.to_ascii_lowercase()).is_some()
                    || w.eq_ignore_ascii_case("colorless"))
            {
                ts.next_word();
            }
            if ts.eat_phrase(&["mana", "as", "though", "it", "were", "mana", "of", "any"])
                && let Some(action) = if ts.eat_word("type") {
                    Some(PlayerActionKind::SpendManaAsAnyType)
                } else if ts.eat_word("color") {
                    Some(PlayerActionKind::SpendManaAsAnyColor)
                } else {
                    None
                }
            {
                if ts.eat_phrase(&["to", "cast"]) {
                    let _ = ts.eat_any_phrase(&[
                        &["spells", "this", "way"],
                        &["a", "spell", "this", "way"],
                        &["that", "spell"],
                        &["those", "spells"],
                        &["it"],
                        &["them"],
                    ]);
                } else if ts.eat_phrase(&["to", "activate"]) {
                    let _ = ts.eat_any_phrase(&[
                        &["those", "abilities"],
                        &["that", "ability"],
                        &["abilities"],
                    ]);
                } else if ts.eat_phrase(&["to", "pay"]) {
                    let _ = ts.eat_any_phrase(&[
                        &["that", "spell's", "mana", "cost"],
                        &["its", "mana", "cost"],
                    ]);
                }
                return Some(Ok((
                    vec![player_action(actor, action, Duration::UntilEndOfTurn)],
                    (),
                )));
            }
        }
        ts.restore(cp);
    }

    // 12. Generalized `manifest(s)`
    {
        let cp = ts.checkpoint();
        let manifest_op = |subject, from, count| {
            move_zone_op(
                actor,
                subject,
                from,
                simple_zone_dest(ZoneKind::Battlefield, ZoneOwner::Default),
                EntryModifiers {
                    face_down: true,
                    ..EntryModifiers::default()
                },
                count,
            )
        };
        if ts.eat_any_word(&["manifest", "manifests"]) {
            if ts.eat_phrase(&["a", "number", "of", "cards", "from", "the", "top", "of"])
                && let Ok(zref) = try_parse(ts, parse_zone_ref)
                && ts.eat_phrase(&["equal", "to"])
                && let Ok(cnt) = try_parse(ts, parse_value_expr)
            {
                return Some(Ok((
                    vec![manifest_op(
                        zone_cards_subject(zref),
                        vec![zref],
                        Some(exact_count(cnt)),
                    )],
                    (),
                )));
            }
            ts.restore(cp);
            if ts.eat_any_word(&["manifest", "manifests"]) && ts.eat_phrase(&["the", "top"]) {
                let cnt = if ts.eat_word("card") {
                    Some(ValueExpr::Const(1))
                } else if let Ok(v) = try_parse(ts, parse_value_expr)
                    && ts.eat_any_word(&["cards", "card"])
                {
                    Some(v)
                } else {
                    None
                };
                if let Some(count) = cnt
                    && ts.eat_word("of")
                    && let Ok(zref) = try_parse(ts, parse_zone_ref)
                {
                    return Some(Ok((
                        vec![manifest_op(
                            zone_cards_subject(zref),
                            vec![zref],
                            Some(exact_count(count)),
                        )],
                        (),
                    )));
                }
            }
            ts.restore(cp);
            if ts.eat_any_word(&["manifest", "manifests"])
                && let Ok(subj) = try_parse(ts, parse_subject_ref)
            {
                let mut from = Vec::new();
                if ts.eat_word("from")
                    && let Ok(zr) = try_parse(ts, parse_zone_ref)
                {
                    from.push(zr);
                }
                return Some(Ok((vec![manifest_op(subj, from, None)], ())));
            }
        }
        ts.restore(cp);
    }

    // 13. `note(s) a creature type that hasn't been noted for ~`
    {
        let cp = ts.checkpoint();
        if ts.eat_any_word(&["note", "notes"])
            && ts.eat_phrase(&[
                "a", "creature", "type", "that", "hasn't", "been", "noted", "for",
            ])
            && ts.eat_tilde()
        {
            return Some(Ok((
                vec![prompt_choice(
                    actor,
                    ChoiceKind::ChooseCharacteristic(CharacteristicKind::CreatureType),
                )],
                (),
            )));
        }
        ts.restore(cp);
    }

    // 14. `repeat(s) this process ...` / `repeat(s) the following process <val> times`
    {
        let cp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["repeat", "this", "process", "once"],
            &["repeats", "this", "process", "once"],
        ]) && (ts.is_eof()
            || matches!(
                ts.peek().map(|t| &t.kind),
                Some(TokenKind::Period | TokenKind::Comma)
            ))
        {
            return Some(Ok((
                vec![player_action(
                    actor,
                    PlayerActionKind::RepeatProcessOnce,
                    Duration::Instant,
                )],
                (),
            )));
        }
        ts.restore(cp);
        if ts.eat_any_phrase(&[
            &["repeat", "the", "following", "process"],
            &["repeats", "the", "following", "process"],
        ]) && let Ok(count) = try_parse(ts, parse_value_expr)
            && ts.eat_any_word(&["times", "time"])
        {
            return Some(Ok((
                vec![Effect::RepeatProcess {
                    until: None,
                    count: Some(count),
                    any_number: false,
                    for_filters: Vec::new(),
                }],
                (),
            )));
        }
        ts.restore(cp);
        if ts.eat_any_phrase(&[
            &["repeat", "this", "process"],
            &["repeats", "this", "process"],
        ]) {
            if ts.eat_phrase(&["any", "number", "of", "times"])
                || ts.eat_any_phrase(&[
                    &["as", "many", "times", "as", "they", "choose"],
                    &["as", "many", "times", "as", "you", "choose"],
                ])
            {
                return Some(Ok((
                    vec![Effect::RepeatProcess {
                        until: None,
                        count: None,
                        any_number: true,
                        for_filters: Vec::new(),
                    }],
                    (),
                )));
            }
            // `repeat this process except <player> can't choose <flt>` (`Forgotten Lore`, `Shrouded Lore`)
            {
                let ecp = ts.checkpoint();
                if ts.eat_word("except")
                    && let Ok(payer) = try_parse(ts, crate::v2::filter::parse_player_ref)
                    && ts.eat_phrase(&["can't", "choose"])
                    && let Ok(flt) = try_parse(ts, parse_object_filter)
                    && !flt.is_empty()
                {
                    return Some(Ok((
                        vec![Effect::RepeatProcessExceptCantChoose {
                            player: payer,
                            filter: Box::new(flt),
                        }],
                        (),
                    )));
                }
                ts.restore(ecp);
            }
            if ts.eat_word("until") {
                let ucp = ts.checkpoint();
                let cond_opt = if let Ok(c) = try_parse(ts, parse_condition) {
                    Some(c)
                } else {
                    ts.restore(ucp);
                    if ts.eat_phrase(&["the", "tie", "is", "broken"]) {
                        Some(crate::v2::ir::ConditionExpr::Not(Box::new(
                            crate::v2::ir::ConditionExpr::Flag(
                                crate::v2::ir::ConditionFlag::PlayersTiedForFewest,
                            ),
                        )))
                    } else if ts.eat_phrase(&["both", "players'", "coins", "come", "up", "heads"]) {
                        let _ = ts.eat_phrase(&["on", "the", "same", "flip"]);
                        Some(crate::v2::ir::ConditionExpr::Flag(
                            crate::v2::ir::ConditionFlag::BothCoinsHeads,
                        ))
                    } else if ts.eat_phrase(&["all", "cards", "in"])
                        && let Ok(zone) = try_parse(ts, parse_zone_ref)
                        && ts.eat_phrase(&["have", "been", "exiled"])
                    {
                        Some(crate::v2::ir::ConditionExpr::ZoneMetric {
                            zone,
                            kind: crate::v2::ir::ZoneMetricKind::IsEmpty,
                            min_count: 0,
                        })
                    } else {
                        ts.restore(ucp);
                        if let Ok(flt) = try_parse(ts, parse_object_filter)
                            && !flt.is_empty()
                            && ts.eat_word("or")
                            && let Ok(cnt) = try_parse(ts, parse_value_expr)
                            && ts.eat_phrase(&["cards", "have", "been", "put", "into"])
                            && let Ok(zone) = try_parse(ts, parse_zone_ref)
                            && ts.eat_phrase(&["this", "way"])
                        {
                            Some(
                                crate::v2::ir::ConditionExpr::PutIntoZoneUntilFilterOrCount {
                                    filter: Box::new(flt),
                                    max_cards: Box::new(cnt),
                                    zone,
                                },
                            )
                        } else {
                            None
                        }
                    }
                };
                if let Some(cond) = cond_opt {
                    let wcp = ts.checkpoint();
                    if !(ts.eat_comma() && ts.eat_phrase(&["whichever", "comes", "first"])) {
                        ts.restore(wcp);
                    }
                    return Some(Ok((
                        vec![Effect::RepeatProcess {
                            until: Some(cond),
                            count: None,
                            any_number: false,
                            for_filters: Vec::new(),
                        }],
                        (),
                    )));
                }
            }
            if ts.eat_word("for") {
                // `repeat this process for <keyword_list>` (`Kathril`)
                {
                    let kcp = ts.checkpoint();
                    if let Ok((kws, _)) = try_parse(ts, parse_keyword_list)
                        && kws.len() >= 2
                    {
                        return Some(Ok((
                            vec![mutate_player(
                                actor,
                                PlayerMutation::RepeatProcessForKeywords(
                                    kws.into_iter().map(|k| k.kind).collect(),
                                ),
                                Duration::Instant,
                            )],
                            (),
                        )));
                    }
                    ts.restore(kcp);
                }
                let mut for_filters = Vec::new();
                let mut ok = true;
                // First try a list of standalone card-type nouns (`artifacts and creatures`,
                // `lands, artifacts, and creatures`) so `parse_object_filter` does not merge
                // them into a single disjunctive filter.
                {
                    let tcp = ts.checkpoint();
                    let mut type_filters = Vec::new();
                    let mut type_ok = true;
                    loop {
                        let w = ts.peek_word().map(str::to_ascii_lowercase);
                        let ct = match w.as_deref() {
                            Some("land" | "lands") => Some(CardTypeMask::LAND),
                            Some("artifact" | "artifacts") => Some(CardTypeMask::ARTIFACT),
                            Some("creature" | "creatures") => Some(CardTypeMask::CREATURE),
                            Some("enchantment" | "enchantments") => Some(CardTypeMask::ENCHANTMENT),
                            Some("planeswalker" | "planeswalkers") => {
                                Some(CardTypeMask::PLANESWALKER)
                            }
                            Some("battle" | "battles") => Some(CardTypeMask::BATTLE),
                            _ => None,
                        };
                        if let Some(mask) = ct {
                            ts.next_word();
                            type_filters.push(ObjectFilter {
                                any_types: mask,
                                ..Default::default()
                            });
                        } else {
                            type_ok = false;
                            break;
                        }
                        let scp = ts.checkpoint();
                        let had_comma = ts.eat_comma();
                        let had_and = ts.eat_word("and");
                        if !had_comma && !had_and {
                            ts.restore(scp);
                            break;
                        }
                    }
                    if type_ok
                        && !type_filters.is_empty()
                        && (ts.is_eof()
                            || matches!(
                                ts.peek().map(|t| &t.kind),
                                Some(TokenKind::Period | TokenKind::Comma)
                            ))
                    {
                        for_filters = type_filters;
                    } else {
                        ts.restore(tcp);
                        loop {
                            if let Ok(flt) = try_parse(ts, parse_object_filter)
                                && !flt.is_empty()
                            {
                                for_filters.push(flt);
                            } else {
                                ok = false;
                                break;
                            }
                            let scp = ts.checkpoint();
                            let had_comma = ts.eat_comma();
                            let had_and = ts.eat_word("and");
                            if !had_comma && !had_and {
                                ts.restore(scp);
                                break;
                            }
                        }
                    }
                }
                if ok && !for_filters.is_empty() {
                    return Some(Ok((
                        vec![Effect::RepeatProcess {
                            until: None,
                            count: None,
                            any_number: false,
                            for_filters,
                        }],
                        (),
                    )));
                }
                ts.restore(cp);
            } else {
                let ccp = ts.checkpoint();
                if let Ok(count) = try_parse(ts, parse_value_expr) {
                    let _ = ts.eat_word("more");
                    if ts.eat_any_word(&["times", "time"]) {
                        return Some(Ok((
                            vec![Effect::RepeatProcess {
                                until: None,
                                count: Some(count),
                                any_number: false,
                                for_filters: Vec::new(),
                            }],
                            (),
                        )));
                    }
                }
                ts.restore(ccp);
                if ts.is_eof()
                    || matches!(
                        ts.peek().map(|t| &t.kind),
                        Some(TokenKind::Period | TokenKind::Comma)
                    )
                    || ts.peek_word().is_some_and(|w| w.eq_ignore_ascii_case("if"))
                {
                    return Some(Ok((
                        vec![Effect::RepeatProcess {
                            until: None,
                            count: None,
                            any_number: false,
                            for_filters: Vec::new(),
                        }],
                        (),
                    )));
                }
                ts.restore(cp);
            }
        }
        ts.restore(cp);
    }

    // 14b. Voting (`[secretly] vote(s) for <player | colors | object | named choices> [, then those votes are revealed]`)
    {
        let cp = ts.checkpoint();
        let secret = ts.eat_word("secretly");
        if ts.eat_any_word(&["vote", "votes"]) && ts.eat_word("for") {
            let domain_opt = if ts.eat_phrase(&["another", "player"]) {
                Some(VoteDomain::Player { exclude_self: true })
            } else if ts.eat_phrase(&["a", "player"]) {
                Some(VoteDomain::Player {
                    exclude_self: false,
                })
            } else {
                // Color list (`white, blue, black, red, or green` / `<c1> or <c2>`)
                let col_cp = ts.checkpoint();
                let mut mask = ColorMask::EMPTY;
                let mut col_count = 0usize;
                while let Some(w) = ts.peek_word() {
                    if let Some(c) = lookup_color(&w.to_ascii_lowercase()) {
                        ts.next_word();
                        mask = mask.union(c);
                        col_count += 1;
                        let scp = ts.checkpoint();
                        let had_comma = ts.eat_comma();
                        let had_or = ts.eat_word("or");
                        if !had_comma && !had_or {
                            ts.restore(scp);
                            break;
                        }
                    } else {
                        break;
                    }
                }
                if col_count >= 2 {
                    Some(VoteDomain::Colors(mask))
                } else {
                    ts.restore(col_cp);
                    // Object filter (`a creature ...`, `an artifact ...`, `up to one creature`, `a permanent [or player]`)
                    let obj_cp = ts.checkpoint();
                    let up_to_obj = if ts.eat_phrase(&["up", "to"]) {
                        ts.next_number(false).is_some_and(|n| n >= 1)
                    } else {
                        false
                    };
                    let starts_obj = up_to_obj
                        || ts.peek_word().is_some_and(|w| {
                            matches!(
                                w.to_ascii_lowercase().as_str(),
                                "a" | "an" | "another" | "target"
                            )
                        });
                    let obj_domain = if starts_obj
                        && let Ok(flt) = try_parse(ts, parse_object_filter)
                        && !flt.is_empty()
                    {
                        if ts.eat_phrase(&["or", "player"]) || ts.eat_phrase(&["or", "a", "player"])
                        {
                            Some(VoteDomain::ObjectOrPlayer(Box::new(flt)))
                        } else if !ts.peek_word().is_some_and(|w| w.eq_ignore_ascii_case("or")) {
                            Some(VoteDomain::Object(Box::new(flt)))
                        } else {
                            ts.restore(obj_cp);
                            None
                        }
                    } else {
                        ts.restore(obj_cp);
                        None
                    };
                    if obj_domain.is_some() {
                        obj_domain
                    } else {
                        // Named vote choices (`<opt1> or <opt2>`, 1-3 words per option)
                        let mut opts = Vec::new();
                        loop {
                            let mut words = Vec::new();
                            while words.len() < 3 {
                                let Some(w) = ts.peek_word() else {
                                    break;
                                };
                                let low = w.to_ascii_lowercase();
                                if low == "or" || low == "then" {
                                    break;
                                }
                                ts.next_word();
                                words.push(w.to_string());
                            }
                            if words.is_empty() {
                                break;
                            }
                            opts.push(words.join(" "));
                            let scp = ts.checkpoint();
                            let had_comma = ts.eat_comma();
                            if had_comma
                                && ts
                                    .peek_word()
                                    .is_some_and(|w| w.eq_ignore_ascii_case("then"))
                            {
                                ts.restore(scp);
                                break;
                            }
                            let had_or = ts.eat_word("or");
                            if !had_comma && !had_or {
                                ts.restore(scp);
                                break;
                            }
                        }
                        (opts.len() >= 2).then_some(VoteDomain::NamedChoices(opts))
                    }
                }
            };
            if let Some(domain) = domain_opt {
                let rcp = ts.checkpoint();
                let _ = ts.eat_comma();
                if !ts.eat_any_phrase(&[
                    &["then", "those", "votes", "are", "revealed"],
                    &["then", "reveal", "those", "votes"],
                ]) {
                    ts.restore(rcp);
                }
                return Some(Ok((
                    vec![Effect::Vote {
                        voter: actor,
                        secret,
                        domain,
                    }],
                    (),
                )));
            }
        }
        ts.restore(cp);
    }

    // 14c. Secretly choose (`secretly choose(s) <characteristic | number 0 or greater | number list | named options | object> [, then those choices are revealed]`)
    {
        let cp = ts.checkpoint();
        if ts.eat_word("secretly") && ts.eat_any_word(&["choose", "chooses"]) {
            let kind_opt = if ts.eat_phrase(&["a", "number"]) {
                let inner = {
                    let gcp = ts.checkpoint();
                    if ts.eat_phrase(&["greater", "than"])
                        && let Some(n) = ts.next_number(false)
                    {
                        ChoiceKind::ChooseNumberWithMin(
                            u8::try_from(n.saturating_add(1).max(0)).unwrap_or(1),
                        )
                    } else {
                        ts.restore(gcp);
                        let bcp = ts.checkpoint();
                        if ts.eat_word("between")
                            && let Some(lo) = ts.next_number(false)
                            && ts.eat_word("and")
                            && let Some(hi) = ts.next_number(false)
                        {
                            let exclude_previously_chosen = ts
                                .eat_phrase(&["that", "hasn't", "been", "chosen", "yet"])
                                || ts.eat_phrase(&["that", "hasn't", "been", "chosen"]);
                            ChoiceKind::ChooseCharacteristic(CharacteristicKind::NumberInRange {
                                min: u8::try_from(lo.max(0)).unwrap_or(0),
                                max: u8::try_from(hi.max(0)).unwrap_or(0),
                                exclude_previously_chosen,
                            })
                        } else {
                            ts.restore(bcp);
                            let ncp = ts.checkpoint();
                            if let Some(n) = ts.next_number(false) {
                                let v = u8::try_from(n.max(0)).unwrap_or(0);
                                if ts.eat_phrase(&["or", "greater"]) {
                                    ChoiceKind::ChooseCharacteristic(
                                        CharacteristicKind::NumberAtLeast(v),
                                    )
                                } else if ts.eat_phrase(&["or", "less"]) {
                                    ChoiceKind::ChooseCharacteristic(
                                        CharacteristicKind::NumberAtMost(v),
                                    )
                                } else {
                                    ts.restore(ncp);
                                    ChoiceKind::ChooseCharacteristic(CharacteristicKind::Number)
                                }
                            } else {
                                ts.restore(ncp);
                                ChoiceKind::ChooseCharacteristic(CharacteristicKind::Number)
                            }
                        }
                    }
                };
                let _ = ts.eat_phrase(&["that", "hasn't", "been", "chosen"]);
                Some(inner)
            } else if ts.eat_phrase(&["odd", "or", "even"]) {
                Some(ChoiceKind::ChooseCharacteristic(
                    CharacteristicKind::OddOrEven,
                ))
            } else if ts.eat_phrase(&["left", "or", "right"]) {
                Some(ChoiceKind::ChooseCharacteristic(
                    CharacteristicKind::Direction,
                ))
            } else if ts.eat_phrase(&["a", "creature", "card", "name"]) {
                Some(ChoiceKind::ChooseCharacteristic(
                    CharacteristicKind::CreatureCardName,
                ))
            } else if ts.eat_phrase(&["an", "artifact", "card", "name"]) {
                Some(ChoiceKind::ChooseCharacteristic(
                    CharacteristicKind::ArtifactCardName,
                ))
            } else if ts.eat_phrase(&["an", "enchantment", "card", "name"]) {
                Some(ChoiceKind::ChooseCharacteristic(
                    CharacteristicKind::EnchantmentCardName,
                ))
            } else if ts.eat_phrase(&["an", "instant", "or", "sorcery", "card", "name"]) {
                Some(ChoiceKind::ChooseCharacteristic(
                    CharacteristicKind::InstantOrSorceryCardName,
                ))
            } else if ts.eat_phrase(&["a", "land", "card", "name"]) {
                Some(ChoiceKind::ChooseCharacteristic(
                    CharacteristicKind::LandCardName,
                ))
            } else if ts.eat_phrase(&["a", "nonartifact"]) && {
                let _ = ts.eat_comma();
                ts.eat_phrase(&["nonland", "card", "name"])
            } {
                Some(ChoiceKind::ChooseCharacteristic(
                    CharacteristicKind::NonartifactNonlandCardName,
                ))
            } else if ts.eat_phrase(&["a", "nonland", "card", "name"]) {
                Some(ChoiceKind::ChooseCharacteristic(
                    CharacteristicKind::NonlandCardName,
                ))
            } else if ts.eat_phrase(&["a", "permanent", "type"]) {
                Some(ChoiceKind::ChooseCharacteristic(
                    CharacteristicKind::PermanentType,
                ))
            } else if ts.eat_phrase(&["a", "card", "name"]) {
                Some(ChoiceKind::ChooseCharacteristic(
                    CharacteristicKind::CardName,
                ))
            } else if ts.eat_phrase(&["a", "creature", "type"]) {
                Some(ChoiceKind::ChooseCharacteristic(
                    CharacteristicKind::CreatureType,
                ))
            } else if ts.eat_phrase(&["a", "planeswalker", "type"]) {
                Some(ChoiceKind::ChooseCharacteristic(
                    CharacteristicKind::PlaneswalkerType,
                ))
            } else if ts.eat_phrase(&["a", "nonbasic", "land", "type"]) {
                Some(ChoiceKind::ChooseCharacteristic(
                    CharacteristicKind::NonbasicLandType,
                ))
            } else if ts.eat_phrase(&["a", "basic", "land", "type"]) {
                Some(ChoiceKind::ChooseCharacteristic(
                    CharacteristicKind::BasicLandType,
                ))
            } else if ts.eat_phrase(&["a", "land", "type"]) {
                Some(ChoiceKind::ChooseCharacteristic(
                    CharacteristicKind::LandType,
                ))
            } else if ts.eat_phrase(&["a", "card", "type"]) {
                Some(ChoiceKind::ChooseCharacteristic(
                    CharacteristicKind::CardType,
                ))
            } else if ts.eat_phrase(&["a", "color"]) {
                let of_cp = ts.checkpoint();
                if ts.eat_word("of")
                    && let Ok(flt) = try_parse(ts, parse_object_filter)
                    && !flt.is_empty()
                {
                    Some(ChoiceKind::ChooseColorOfFilter(Box::new(flt)))
                } else {
                    ts.restore(of_cp);
                    Some(ChoiceKind::ChooseCharacteristic(CharacteristicKind::Color))
                }
            } else if let Ok(subj) = try_parse(ts, parse_subject_ref) {
                Some(ChoiceKind::ChooseObject(subj))
            } else {
                None
            };
            if let Some(kind) = kind_opt {
                let rcp = ts.checkpoint();
                let _ = ts.eat_comma();
                let reveal_immediately = ts.eat_any_phrase(&[
                    &["then", "those", "choices", "are", "revealed"],
                    &["then", "reveal", "those", "choices"],
                    &["then", "reveal", "them"],
                ]);
                if !reveal_immediately {
                    ts.restore(rcp);
                }
                return Some(Ok((
                    vec![Effect::SecretlyChoose {
                        chooser: actor,
                        kind,
                        reveal_immediately,
                    }],
                    (),
                )));
            }
            // Secretly choose `<N1>, <N2>, or <N3>` (`Expert-Level Safe`) or `<opt1> or <opt2>` (`Prisoner's Dilemma`)
            if let Some(options) = try_parse_secret_named_options(ts) {
                let rcp = ts.checkpoint();
                let _ = ts.eat_comma();
                let reveal = ts.eat_any_phrase(&[
                    &["then", "those", "choices", "are", "revealed"],
                    &["then", "those", "numbers", "are", "revealed"],
                    &["then", "reveal", "those", "choices"],
                    &["then", "reveal", "them"],
                ]);
                if !reveal {
                    ts.restore(rcp);
                }
                let mut out = vec![mutate_player(
                    actor,
                    PlayerMutation::ChooseFromNamedOptions {
                        options,
                        secret: true,
                        unique_not_chosen: false,
                    },
                    Duration::Instant,
                )];
                if reveal {
                    out.push(player_action(
                        actor,
                        PlayerActionKind::RevealChoicesSimultaneously,
                        Duration::Instant,
                    ));
                }
                return Some(Ok((out, ())));
            }
        }
        ts.restore(cp);
    }

    // 14d. Guess (`guess(es) whether <cond> | which number you chose | that card's name`)
    {
        let cp = ts.checkpoint();
        if ts.eat_any_word(&["guess", "guesses"]) {
            if ts.eat_any_phrase(&[
                &["which", "number", "you", "chose"],
                &["which", "number", "they", "chose"],
            ]) {
                return Some(Ok((
                    vec![mutate_player(
                        actor,
                        PlayerMutation::GuessNumberChosen,
                        Duration::Instant,
                    )],
                    (),
                )));
            }
            if ts.eat_phrase(&["that", "card's", "name"]) {
                return Some(Ok((
                    vec![mutate_player(
                        actor,
                        PlayerMutation::GuessCardNameOnDraft {
                            drafter: PlayerRef::ThatPlayer,
                            filter: Box::new(crate::v2::ir::ObjectFilter::default()),
                        },
                        Duration::Instant,
                    )],
                    (),
                )));
            }
            if ts.eat_word("whether") {
                let wcp = ts.checkpoint();
                if let Ok(condition) = try_parse(ts, parse_condition) {
                    return Some(Ok((
                        vec![Effect::Guess {
                            guesser: actor,
                            condition,
                        }],
                        (),
                    )));
                }
                ts.restore(wcp);
                if ts.eat_phrase(&["the", "top", "card", "of"])
                    && let Ok(zone) = try_parse(ts, parse_zone_ref)
                    && ts.eat_phrase(&["is", "the", "chosen", "kind"])
                {
                    return Some(Ok((
                        vec![Effect::Guess {
                            guesser: actor,
                            condition: crate::v2::ir::ConditionExpr::TopCardMatches {
                                zone,
                                filter: Box::new(ObjectFilter {
                                    predicates: vec![crate::v2::ir::FilterPredicate::OfChosenKind],
                                    ..Default::default()
                                }),
                            },
                        }],
                        (),
                    )));
                }
            }
        }
        ts.restore(cp);
    }

    // 14e. Player actions: `activate(s) a mana ability of each land they/you control`,
    // `reorder(s) your/their graveyard at random`, `start(s) the bidding with a bid of <val>`,
    // `top(s) the high bid`, `restart(s) the game [, leaving in exile <filter>]`
    {
        let cp = ts.checkpoint();
        if ts.eat_any_word(&["activate", "activates"])
            && ts.eat_phrase(&["a", "mana", "ability", "of", "each", "land"])
            && ts.eat_any_phrase(&[&["they", "control"], &["you", "control"]])
        {
            return Some(Ok((
                vec![player_action(
                    actor,
                    PlayerActionKind::ForceActivateAllLandManaAbilities,
                    Duration::Instant,
                )],
                (),
            )));
        }
        ts.restore(cp);
        if ts.eat_any_phrase(&[&["does", "the", "same"], &["do", "the", "same"]]) {
            let wcp = ts.checkpoint();
            if ts.eat_phrase(&["with", "the", "top"]) {
                let single = ts.eat_word("card");
                let count_opt = if single {
                    Some(ValueExpr::Const(1))
                } else if let Ok(v) = try_parse(ts, parse_value_expr)
                    && ts.eat_any_word(&["cards", "card"])
                {
                    Some(v)
                } else {
                    None
                };
                if let Some(count) = count_opt
                    && ts.eat_word("of")
                    && let Ok(zr) = try_parse(ts, parse_zone_ref)
                {
                    let subj = if single {
                        SubjectRef::TopCardOf(zr)
                    } else {
                        SubjectRef::Counted {
                            filter: Box::new(ObjectFilter {
                                any_card: true,
                                zones: vec![zr],
                                ..Default::default()
                            }),
                            count: exact_count(count),
                        }
                    };
                    return Some(Ok((
                        vec![mutate_player(
                            actor,
                            PlayerMutation::DoTheSameWith(Box::new(subj)),
                            Duration::Instant,
                        )],
                        (),
                    )));
                }
                ts.restore(wcp);
            } else if ts.eat_word("with")
                && let Ok(subj) = try_parse(ts, parse_subject_ref)
            {
                return Some(Ok((
                    vec![mutate_player(
                        actor,
                        PlayerMutation::DoTheSameWith(Box::new(subj)),
                        Duration::Instant,
                    )],
                    (),
                )));
            } else {
                ts.restore(wcp);
            }
            return Some(Ok((
                vec![player_action(
                    actor,
                    PlayerActionKind::DoTheSame,
                    Duration::Instant,
                )],
                (),
            )));
        }
        ts.restore(cp);
        if ts.eat_any_word(&["reverse", "reverses"])
            && ts.eat_phrase(&["the", "game's", "turn", "order"])
        {
            return Some(Ok((
                vec![player_action(
                    actor,
                    PlayerActionKind::ReverseTurnOrder,
                    Duration::Instant,
                )],
                (),
            )));
        }
        ts.restore(cp);
        if ts.eat_any_word(&["unlock", "unlocks"]) {
            let _ = ts.eat_phrase(&["a", "locked", "door", "of"]);
            if let Ok(subject) = try_parse(ts, parse_subject_ref) {
                return Some(Ok((
                    vec![mutate_obj(
                        subject,
                        ObjectMutation::StateAction(ObjectStateAction::UnlockDoor),
                        Duration::Instant,
                    )],
                    (),
                )));
            }
        }
        ts.restore(cp);
        if ts.eat_any_word(&["reorder", "reorders"])
            && let Ok(zref) = try_parse(ts, parse_zone_ref)
            && zref.zone == ZoneKind::Graveyard
        {
            if ts.eat_phrase(&["at", "random"]) {
                return Some(Ok((
                    vec![Effect::ReorderGraveyard {
                        actor,
                        graveyard: zref,
                        at_random: true,
                    }],
                    (),
                )));
            }
            if ts.eat_any_phrase(&[&["as", "you", "choose"], &["as", "they", "choose"]]) {
                return Some(Ok((
                    vec![Effect::ReorderGraveyard {
                        actor,
                        graveyard: zref,
                        at_random: false,
                    }],
                    (),
                )));
            }
        }
        ts.restore(cp);
        if ts.eat_any_phrase(&[&["start", "the", "bidding"], &["starts", "the", "bidding"]])
            && (ts.eat_phrase(&["with", "a", "bid", "of"]) || ts.eat_word("at"))
        {
            if ts.eat_phrase(&["any", "number"]) {
                return Some(Ok((
                    vec![mutate_player(
                        actor,
                        PlayerMutation::BidLife {
                            target: None,
                            initial_any_number: true,
                        },
                        Duration::Instant,
                    )],
                    (),
                )));
            }
            if let Some(initial_bid) = ts.next_number(false).and_then(|v| u16::try_from(v).ok()) {
                return Some(Ok((
                    vec![Effect::BiddingAction(
                        crate::v2::ir::BiddingActionKind::Start {
                            player: actor,
                            initial_bid,
                        },
                    )],
                    (),
                )));
            }
        }
        ts.restore(cp);
        // `bid(s) life [for control of <subj>]` (`Illicit Auction`, `Pain's Reward`, `Mages' Contest`)
        if ts.eat_any_phrase(&[&["bid", "life"], &["bids", "life"]]) {
            let fcp = ts.checkpoint();
            let target = if ts.eat_phrase(&["for", "control", "of"])
                && let Ok(s) = try_parse(ts, parse_subject_ref)
            {
                Some(Box::new(s))
            } else {
                ts.restore(fcp);
                None
            };
            return Some(Ok((
                vec![mutate_player(
                    actor,
                    PlayerMutation::BidLife {
                        target,
                        initial_any_number: false,
                    },
                    Duration::Instant,
                )],
                (),
            )));
        }
        ts.restore(cp);
        // Inline loyalty delta `+1` / `-2` (`Comet, Stellar Pup`)
        if matches!(
            ts.peek().map(|t| &t.kind),
            Some(TokenKind::Plus | TokenKind::Minus)
        ) {
            let is_plus = matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Plus));
            ts.next_tok();
            let delta = if !is_plus && ts.eat_word("x") {
                Some(crate::v2::ir::LoyaltyDelta::MinusX)
            } else if let Some(n) = ts.next_number(false)
                && let Ok(mag) = i16::try_from(n)
            {
                Some(crate::v2::ir::LoyaltyDelta::Fixed(if is_plus {
                    mag
                } else {
                    -mag
                }))
            } else {
                None
            };
            if let Some(delta) = delta {
                return Some(Ok((
                    vec![mutate_player(
                        actor,
                        PlayerMutation::AdjustLoyaltyInline(delta),
                        Duration::Instant,
                    )],
                    (),
                )));
            }
        }
        ts.restore(cp);
        // `activate(s) ~'s loyalty abilities (two|twice) more times <dur>` (`Comet, Stellar Pup`)
        // OR `activate(s) one of its loyalty abilities once <dur> [as though ...]` (`The Chain Veil`)
        if ts.eat_any_word(&["activate", "activates"]) {
            if let Some(subj) = eat_loyalty_abilities_ref(ts)
                && ts.eat_any_phrase(&[&["two", "more", "times"], &["twice", "more"]])
            {
                let base = Effect::ActivateLoyaltyTwiceThisTurn {
                    subject: Some(subj),
                    additional: true,
                };
                let eff = match super::subject_combat::parse_trailing_duration(ts) {
                    None | Some(Duration::UntilEndOfTurn) => base,
                    Some(duration) => Effect::ScopedDuration {
                        duration,
                        body: vec![base],
                    },
                };
                return Some(Ok((vec![eff], ())));
            }
            ts.restore(cp);
            if ts.eat_any_word(&["activate", "activates"])
                && ts.eat_phrase(&["one", "of"])
                && let Some(subj) = eat_loyalty_abilities_ref(ts)
                && ts.eat_word("once")
            {
                let mut dur = super::subject_combat::parse_trailing_duration(ts)
                    .unwrap_or(Duration::UntilEndOfTurn);
                let as_cp = ts.checkpoint();
                if ts.eat_phrase(&["as", "though"]) {
                    if ts.eat_phrase(&["none", "of"])
                        && let Some(s2) = eat_loyalty_abilities_ref(ts)
                        && s2 == subj
                        && ts.eat_phrase(&["have", "been", "activated"])
                    {
                        if let Some(d2) = super::subject_combat::parse_trailing_duration(ts) {
                            dur = d2;
                        }
                    } else {
                        ts.restore(as_cp);
                    }
                }
                return Some(Ok((
                    vec![mutate_player(
                        actor,
                        PlayerMutation::ActivateLoyaltyAsThoughUnactivated(Box::new(subj)),
                        dur,
                    )],
                    (),
                )));
            }
        }
        ts.restore(cp);
        // `reroll(s) any number of (~'s | its) stored results` (`Centaur of Attention`)
        if ts.eat_any_word(&["reroll", "rerolls"])
            && ts.eat_phrase(&["any", "number", "of"])
            && (ts.eat_word("its") || (ts.eat_tilde() && ts.eat_word("'s")))
            && ts.eat_phrase(&["stored", "results"])
        {
            return Some(Ok((
                vec![player_action(
                    actor,
                    PlayerActionKind::RerollStoredResults,
                    Duration::Instant,
                )],
                (),
            )));
        }
        ts.restore(cp);
        // `hide(s) at least one item` (`Goblin Game`)
        if ts.eat_any_word(&["hide", "hides"]) && ts.eat_phrase(&["at", "least", "one", "item"]) {
            return Some(Ok((
                vec![player_action(
                    actor,
                    PlayerActionKind::HideAtLeastOneItem,
                    Duration::Instant,
                )],
                (),
            )));
        }
        ts.restore(cp);
        // `determine(s) the highest and lowest numbers [revealed this way]` (`Wheel of Misfortune`)
        if ts.eat_any_word(&["determine", "determines"])
            && ts.eat_phrase(&["the", "highest", "and", "lowest", "numbers"])
        {
            let _ = ts.eat_phrase(&["revealed", "this", "way"]);
            return Some(Ok((
                vec![player_action(
                    actor,
                    PlayerActionKind::DetermineHighestAndLowest,
                    Duration::Instant,
                )],
                (),
            )));
        }
        ts.restore(cp);
        // `redistribute(s) any number of [players'] life totals` (`Reverse the Sands`, `You Live Only Because I Will It`)
        if ts.eat_any_word(&["redistribute", "redistributes"])
            && ts.eat_any_phrase(&[
                &["any", "number", "of", "players'", "life", "totals"],
                &["any", "number", "of", "life", "totals"],
            ])
        {
            return Some(Ok((
                vec![mutate_player(
                    actor,
                    PlayerMutation::RedistributeLifeTotals,
                    Duration::Instant,
                )],
                (),
            )));
        }
        ts.restore(cp);
        // `reduce(s) <possessive_player> speed by <val>` (`Spikeshell Harrier`)
        if ts.eat_any_word(&["reduce", "reduces"]) {
            let target_p =
                if ts.eat_phrase(&["that", "opponent's"]) || ts.eat_phrase(&["that", "player's"]) {
                    Some(PlayerRef::ThatPlayer)
                } else if ts.eat_phrase(&["target", "opponent's"]) {
                    Some(PlayerRef::TargetOpponent)
                } else if ts.eat_phrase(&["target", "player's"]) {
                    Some(PlayerRef::TargetPlayer)
                } else if ts.eat_word("your") {
                    Some(PlayerRef::You)
                } else if ts.eat_word("their") {
                    Some(actor)
                } else {
                    None
                };
            if let Some(tp) = target_p
                && ts.eat_phrase(&["speed", "by"])
                && let Ok(amount) = try_parse(ts, parse_value_expr)
            {
                return Some(Ok((
                    vec![mutate_player(
                        tp,
                        PlayerMutation::ReduceSpeed { amount, floor: 0 },
                        Duration::Instant,
                    )],
                    (),
                )));
            }
        }
        ts.restore(cp);
        // `simultaneously untap(s) each <flt1> and tap(s) each <flt2>` (`Sands of Time`)
        // OR `simultaneously sacrifice(s) <s1> and return(s) <s2> <dest>` (`Goblin Welder`)
        if ts.eat_word("simultaneously") {
            let scp = ts.checkpoint();
            if ts.eat_any_word(&["untap", "untaps"])
                && ts.eat_word("each")
                && let Ok(flt1) = try_parse(ts, parse_object_filter)
                && ts.eat_word("and")
                && ts.eat_any_word(&["tap", "taps"])
                && ts.eat_word("each")
                && let Ok(flt2) = try_parse(ts, parse_object_filter)
            {
                return Some(Ok((
                    vec![mutate_obj(
                        SubjectRef::Each(Box::new(flt1)),
                        ObjectMutation::ToggleTapUntapAll(Box::new(flt2)),
                        Duration::Instant,
                    )],
                    (),
                )));
            }
            ts.restore(scp);
            if ts.eat_any_word(&["sacrifice", "sacrifices"])
                && let Ok(sacrifice) = try_parse(ts, parse_subject_ref)
                && ts.eat_word("and")
                && ts.eat_any_word(&["return", "returns"])
                && let Ok(return_card) = try_parse(ts, parse_subject_ref)
                && let Ok((dest, _mods)) = try_parse(ts, crate::v2::filter::parse_zone_dest)
                && dest.zone == ZoneKind::Battlefield
            {
                return Some(Ok((
                    vec![Effect::SimultaneousZoneSwap {
                        player: actor,
                        sacrifice,
                        return_card,
                    }],
                    (),
                )));
            }
        }
        ts.restore(cp);
        // `divide(s) [all] <flt> into a "<l1>" pile and a "<l2>" pile` (`Raging River`)
        if ts.eat_any_word(&["divide", "divides"]) {
            let _ = ts.eat_word("all");
            if let Ok(flt) = try_parse(ts, parse_object_filter)
                && !flt.is_empty()
                && ts.eat_phrase(&["into", "a"])
                && let Some(l1) = ts.next_quoted()
                && ts.eat_phrase(&["pile", "and", "a"])
                && let Some(l2) = ts.next_quoted()
                && ts.eat_word("pile")
            {
                return Some(Ok((
                    vec![mutate_player(
                        actor,
                        PlayerMutation::DivideCreaturesIntoLabeledPiles {
                            filter: Box::new(flt),
                            labels: vec![
                                l1.trim_end_matches('.').to_string(),
                                l2.trim_end_matches('.').to_string(),
                            ],
                        },
                        Duration::Instant,
                    )],
                    (),
                )));
            }
        }
        ts.restore(cp);
        // `count(s) the colors of <subj>` (`Evolving Door`)
        if ts.eat_any_word(&["count", "counts"])
            && ts.eat_phrase(&["the", "colors", "of"])
            && let Ok(subj) = try_parse(ts, parse_subject_ref)
            && !matches!(subj, SubjectRef::Player(_))
        {
            return Some(Ok((
                vec![mutate_player(
                    actor,
                    PlayerMutation::CountColors(Box::new(subj)),
                    Duration::Instant,
                )],
                (),
            )));
        }
        ts.restore(cp);
        if ts.eat_any_phrase(&[
            &["top", "the", "high", "bid"],
            &["tops", "the", "high", "bid"],
        ]) {
            return Some(Ok((
                vec![Effect::BiddingAction(
                    crate::v2::ir::BiddingActionKind::TopHighBid { player: actor },
                )],
                (),
            )));
        }
        ts.restore(cp);
        if ts.eat_any_phrase(&[&["restart", "the", "game"], &["restarts", "the", "game"]]) {
            let lcp = ts.checkpoint();
            let _ = ts.eat_comma();
            let keep_exiled = if ts.eat_phrase(&["leaving", "in", "exile"]) {
                let _ = ts.eat_word("all");
                if let Ok(flt) = try_parse(ts, parse_object_filter) {
                    Some(flt)
                } else {
                    ts.restore(lcp);
                    None
                }
            } else {
                ts.restore(lcp);
                None
            };
            return Some(Ok((vec![Effect::RestartGame { keep_exiled }], ())));
        }
        ts.restore(cp);
    }

    // 15. `note(s) <characteristic | stat on zone change | name of <subj>>`
    {
        let cp = ts.checkpoint();
        if ts.eat_any_word(&["note", "notes"]) {
            if let Some(kind) = parse_note_characteristic(ts) {
                return Some(Ok((
                    vec![mutate_player(
                        actor,
                        PlayerMutation::NoteCharacteristic(kind),
                        Duration::Instant,
                    )],
                    (),
                )));
            }
            ts.restore(cp);
            if ts.eat_any_word(&["note", "notes"])
                && ts.eat_phrase(&["the", "name", "of"])
                && let Ok(s) = try_parse(ts, parse_subject_ref)
            {
                return Some(Ok((
                    vec![prompt_choice(actor, ChoiceKind::ChooseObject(s))],
                    (),
                )));
            }
            ts.restore(cp);
            if ts.eat_any_word(&["note", "notes"]) && ts.eat_word("the") {
                let stat_opt = if ts.eat_word("power") {
                    Some(crate::ast::StatKind::Power)
                } else if ts.eat_word("toughness") {
                    Some(crate::ast::StatKind::Toughness)
                } else if ts.eat_phrase(&["mana", "value"]) {
                    Some(crate::ast::StatKind::ManaValue)
                } else {
                    None
                };
                if let Some(stat) = stat_opt
                    && ts.eat_phrase(&["of", "each", "card"])
                    && ts.eat_any_phrase(&[
                        &["as", "it's", "put", "into"],
                        &["as", "it", "is", "put", "into"],
                    ])
                    && let Ok(zref) = try_parse(ts, parse_zone_ref)
                {
                    return Some(Ok((
                        vec![Effect::NoteStatOnZoneChange { stat, zone: zref }],
                        (),
                    )));
                }
            }
        }
        ts.restore(cp);
    }

    None
}

fn eat_loyalty_abilities_ref(ts: &mut TokenStream<'_>) -> Option<SubjectRef> {
    let cp = ts.checkpoint();
    let subj = if ts.eat_word("its") {
        Some(SubjectRef::Anaphora(AnaphoraRef::It))
    } else if ts.eat_tilde() && ts.eat_word("'s") {
        Some(SubjectRef::SelfObject)
    } else {
        None
    };
    if let Some(s) = subj
        && ts.eat_any_phrase(&[&["loyalty", "abilities"], &["loyalty", "ability"]])
    {
        return Some(s);
    }
    ts.restore(cp);
    None
}

fn parse_note_characteristic(ts: &mut TokenStream<'_>) -> Option<crate::v2::ir::NoteKind> {
    use crate::v2::ir::NoteKind;
    let cp = ts.checkpoint();
    if ts.eat_any_phrase(&[&["your", "life", "total"], &["their", "life", "total"]]) {
        return Some(NoteKind::LifeTotal);
    }
    if ts.eat_phrase(&["its", "creature", "types"]) {
        return Some(NoteKind::CreatureTypes);
    }
    if ts.eat_phrase(&["its", "name"]) {
        return Some(NoteKind::CardName);
    }
    if ts.eat_phrase(&["the", "player", "who", "passed", "it", "to", "you"]) {
        return Some(NoteKind::PlayerWhoPassed);
    }
    let kind_opt = if ts.eat_phrase(&["the", "number", "and", "kind", "of", "counters"]) {
        Some(NoteKind::NumberAndKindOfCounters)
    } else if ts.eat_phrase(&["the", "type", "and", "amount", "of", "mana"]) {
        Some(NoteKind::ManaTypeAndAmountSpent)
    } else if ts.eat_phrase(&["the", "type", "of", "mana"]) {
        Some(NoteKind::ManaTypeSpent)
    } else if ts.eat_phrase(&["one", "of", "its", "creature", "types"]) {
        Some(NoteKind::UnnotedCreatureType)
    } else {
        None
    };
    let Some(kind) = kind_opt else {
        ts.restore(cp);
        return None;
    };
    match kind {
        NoteKind::NumberAndKindOfCounters => {
            if ts.eat_phrase(&["that", "were", "on"])
                && let Ok(s) = try_parse(ts, parse_subject_ref)
                && !matches!(s, SubjectRef::Player(_))
            {
                return Some(kind);
            }
        }
        NoteKind::ManaTypeSpent | NoteKind::ManaTypeAndAmountSpent => {
            if ts.eat_phrase(&["spent", "to", "pay"])
                && ts.eat_any_phrase(&[
                    &["this", "activation", "cost"],
                    &["that", "cost"],
                    &["its", "mana", "cost"],
                ])
            {
                return Some(kind);
            }
        }
        NoteKind::UnnotedCreatureType => {
            if ts.eat_phrase(&["that", "hasn't", "been", "noted", "for"])
                && eat_proper_name_words(ts)
            {
                return Some(kind);
            }
        }
        _ => return Some(kind),
    }
    ts.restore(cp);
    None
}

fn try_parse_secret_named_options(ts: &mut TokenStream<'_>) -> Option<Vec<String>> {
    let cp = ts.checkpoint();
    // 1. Numeric list: `1, 2, or 3` (`Expert-Level Safe`)
    if let Some(first_n) = ts.next_number(false) {
        let mut opts = vec![first_n.to_string()];
        let mut saw_or = false;
        loop {
            let lcp = ts.checkpoint();
            let had_comma = ts.eat_comma();
            let had_or = ts.eat_word("or");
            if (had_comma || had_or)
                && let Some(next_n) = ts.next_number(false)
            {
                saw_or |= had_or;
                opts.push(next_n.to_string());
                continue;
            }
            ts.restore(lcp);
            break;
        }
        if opts.len() >= 2 && saw_or {
            return Some(opts);
        }
        ts.restore(cp);
    }
    // 2. Named word options: binary/multi-choice named labels (e.g. `silence or betray`)
    let mut opts = Vec::new();
    let mut saw_or = false;
    loop {
        let mut words = Vec::new();
        while words.len() < 2
            && let Some(w) = ts.peek_word()
        {
            if w.eq_ignore_ascii_case("or")
                || w.eq_ignore_ascii_case("and")
                || w.eq_ignore_ascii_case("then")
            {
                break;
            }
            ts.next_word();
            words.push(w.to_ascii_lowercase());
        }
        if words.is_empty() {
            break;
        }
        opts.push(words.join(" "));
        let lcp = ts.checkpoint();
        let had_comma = ts.eat_comma();
        let had_or = ts.eat_word("or");
        if had_or {
            saw_or = true;
            continue;
        }
        if had_comma
            && !ts
                .peek_word()
                .is_some_and(|w| w.eq_ignore_ascii_case("then"))
        {
            continue;
        }
        ts.restore(lcp);
        break;
    }
    if opts.len() >= 2 && saw_or {
        return Some(opts);
    }
    ts.restore(cp);
    None
}

/// Extended `get(s)` player frames (`get an emblem with "..." and "..."`).
pub(super) fn try_parse_get_ext(
    ts: &mut TokenStream<'_>,
    actor: PlayerRef,
) -> Option<PResult<(Vec<Effect>, ())>> {
    // Multi-ability emblem: `get(s) an emblem with "..." and "..."`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["an", "emblem", "with"])
            && let Some(q1) = ts.next_quoted()
            && ts.eat_word("and")
            && let Some(q2) = ts.next_quoted()
        {
            let combined = format!("{q1}\n{q2}");
            if let Ok(emblem_face) = compile_quoted_face(ts, "Emblem", "Emblem", &combined) {
                return Some(Ok((
                    vec![mutate_player(
                        actor,
                        PlayerMutation::CreateEmblem(Box::new(emblem_face)),
                        Duration::Permanent,
                    )],
                    (),
                )));
            }
        }
        ts.restore(cp);
    }

    None
}

/// Extended `double(s)` frames: `double <player>'s life total` and `double the number of each kind of counter you have`.
pub(super) fn try_parse_double_ext(
    ts: &mut TokenStream<'_>,
    actor: PlayerRef,
) -> Option<PResult<(Vec<Effect>, ())>> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["the", "value", "of", "x"]) {
        return Some(Ok((
            vec![player_action(
                actor,
                PlayerActionKind::DoubleVariableX,
                Duration::Instant,
            )],
            (),
        )));
    }
    if ts.eat_phrase(&["the", "life", "stakes", "with", "each", "flip"]) {
        return Some(Ok((
            vec![player_action(
                actor,
                PlayerActionKind::DoubleLifeStakesWithEachFlip,
                Duration::Instant,
            )],
            (),
        )));
    }
    const LIFE_OWNER_TABLE: &[(&[&str], Option<PlayerRef>)] = &[
        (&["your", "life", "total"], None),
        (&["their", "life", "total"], None),
        (&["that", "player's", "life", "total"], None),
        (
            &["target", "player's", "life", "total"],
            Some(PlayerRef::TargetPlayer),
        ),
        (
            &["target", "opponent's", "life", "total"],
            Some(PlayerRef::TargetOpponent),
        ),
        (
            &["each", "player's", "life", "total"],
            Some(PlayerRef::EachPlayer),
        ),
        (
            &["each", "opponent's", "life", "total"],
            Some(PlayerRef::EachOpponent),
        ),
        (
            &["its", "controller's", "life", "total"],
            Some(PlayerRef::ItsController),
        ),
        (
            &["enchanted", "player's", "life", "total"],
            Some(PlayerRef::EnchantedPlayer),
        ),
        (
            &["defending", "player's", "life", "total"],
            Some(PlayerRef::DefendingPlayer),
        ),
    ];
    if let Some(target_opt) = LIFE_OWNER_TABLE
        .iter()
        .find_map(|&(phrase, p)| ts.eat_phrase(phrase).then_some(p))
    {
        let player = target_opt.unwrap_or(actor);
        let life = ValueExpr::PlayerStat {
            player,
            stat: PlayerStatKind::LifeTotal,
        };
        return Some(Ok((
            vec![Effect::AdjustLife {
                player,
                amount: ValueExpr::Add(Box::new(life.clone()), Box::new(life)),
                op: LifeOp::Set,
            }],
            (),
        )));
    }
    if ts.eat_phrase(&["the", "amount", "of", "each", "type"])
        && ts.eat_phrase(&["of", "unspent", "mana"])
        && let Ok(owner) = try_parse(ts, crate::v2::filter::parse_player_ref)
        && ts.eat_any_word(&["have", "has"])
    {
        return Some(Ok((
            vec![player_action(
                owner,
                PlayerActionKind::DoubleAllUnspentMana,
                Duration::Instant,
            )],
            (),
        )));
    }
    ts.restore(cp);
    if ts.eat_phrase(&["the", "number", "of", "each", "kind", "of", "counter"])
        && ts.eat_any_phrase(&[&["you", "have"], &["they", "have"]])
    {
        return Some(Ok((
            vec![mutate_obj(
                SubjectRef::Player(actor),
                ObjectMutation::DoubleCounters { kind: None },
                Duration::Instant,
            )],
            (),
        )));
    }
    ts.restore(cp);
    None
}

/// Extended `have` frames delegated from `player_verbs.rs`.
pub(super) fn try_parse_have_ext(
    ts: &mut TokenStream<'_>,
    actor: PlayerRef,
) -> Option<PResult<(Vec<Effect>, ())>> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["the", "value", "of", "x", "become"])
        && let Some(n) = ts.next_number(false).and_then(|v| u32::try_from(v).ok())
    {
        return Some(Ok((
            vec![player_action(
                actor,
                PlayerActionKind::SetVariableX(n),
                Duration::Instant,
            )],
            (),
        )));
    }
    ts.restore(cp);
    if ts.eat_phrase(&["any", "number", "of", "them", "phase", "out"]) {
        return Some(Ok((
            vec![mutate_obj(
                SubjectRef::Anaphora(AnaphoraRef::Them),
                ObjectMutation::StateAction(ObjectStateAction::PhaseOut),
                Duration::Instant,
            )],
            (),
        )));
    }
    if let Ok(subject) = try_parse(ts, parse_subject_ref) {
        if ts.eat_word("assign")
            && ts.eat_any_word(&["its", "their"])
            && ts.eat_phrase(&["combat", "damage", "this", "turn"])
            && ts.eat_phrase(&["as", "though"])
            && ts.eat_any_word(&["it", "they"])
            && ts.eat_phrase(&["weren't", "blocked"])
        {
            return Some(Ok((
                vec![apply_continuous(
                    StaticAbility::SubjectRule {
                        subject,
                        rule: SubjectStaticRule::AssignDamageAsUnblocked,
                        condition: None,
                    },
                    Duration::UntilEndOfTurn,
                )],
                (),
            )));
        }
        if ts.eat_word("block")
            && let Ok(atk) = try_parse(ts, parse_subject_ref)
        {
            let _ = ts.eat_any_phrase(&[
                &["this", "turn", "if", "able"],
                &["this", "combat", "if", "able"],
                &["if", "able"],
            ]);
            return Some(Ok((
                vec![mutate_obj(
                    subject,
                    ObjectMutation::MustBlockThisTurn(Some(Box::new(atk))),
                    Duration::UntilEndOfCombat,
                )],
                (),
            )));
        }
    }
    ts.restore(cp);
    let _ = actor;
    None
}

/// Extended `roll(s)` helper.
pub(super) fn try_parse_roll_ext(
    ts: &mut TokenStream<'_>,
    actor: PlayerRef,
) -> Option<PResult<(Vec<Effect>, ())>> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["the", "planar", "die"]) {
        return Some(Ok((
            vec![player_action(
                actor,
                PlayerActionKind::RollPlanarDie,
                Duration::Instant,
            )],
            (),
        )));
    }
    if ts.eat_any_phrase(&[
        &["to", "visit", "your", "attractions"],
        &["to", "visit", "their", "attractions"],
    ]) {
        return Some(Ok((
            vec![player_action(
                actor,
                PlayerActionKind::RollToVisitAttractions,
                Duration::Instant,
            )],
            (),
        )));
    }
    if ts.eat_word("again") {
        return Some(Ok((
            vec![player_action(
                actor,
                PlayerActionKind::RollAgain,
                Duration::Instant,
            )],
            (),
        )));
    }
    if ts.eat_phrase(&["that", "many", "dice"]) {
        let count = if ts.eat_word("plus")
            && let Ok(add) = try_parse(ts, parse_value_expr)
        {
            ValueExpr::Add(
                Box::new(ValueExpr::PriorActionCount(
                    crate::v2::ir::PriorActionKind::ThatMany,
                )),
                Box::new(add),
            )
        } else {
            ValueExpr::PriorActionCount(crate::v2::ir::PriorActionKind::ThatMany)
        };
        return Some(Ok((
            vec![Effect::RollPriorDie {
                player: actor,
                count,
            }],
            (),
        )));
    }
    let mut count_expr = if ts.eat_any_word(&["a", "an"]) {
        ValueExpr::Const(1)
    } else if let Ok(v) = try_parse(ts, parse_value_expr) {
        v
    } else {
        ts.restore(cp);
        return None;
    };
    let Some(sides) = eat_die_spec(ts) else {
        ts.restore(cp);
        return None;
    };
    if ts.eat_word("twice") {
        count_expr = match count_expr {
            ValueExpr::Const(n) => ValueExpr::Const(n.saturating_mul(2)),
            other => ValueExpr::Mul(Box::new(other), Box::new(ValueExpr::Const(2))),
        };
    }
    // `plus an additional <die_spec> <for_each>` (`Mr. House`)
    {
        let pcp = ts.checkpoint();
        if ts.eat_phrase(&["plus", "an", "additional"])
            && let Some(extra_sides) = eat_die_spec(ts)
            && extra_sides == sides
        {
            let bonus_opt = opt(ts, crate::v2::value::parse_for_each_expr).or_else(|| {
                let fcp = ts.checkpoint();
                if ts.eat_phrase(&["for", "each", "mana", "from"])
                    && let Ok(flt) = try_parse(ts, parse_object_filter)
                    && !flt.is_empty()
                {
                    let _ = ts.eat_phrase(&["spent", "to", "activate", "this", "ability"]);
                    return Some(ValueExpr::ManaSpentFromFilter(Box::new(flt)));
                }
                ts.restore(fcp);
                None
            });
            if let Some(bonus) = bonus_opt {
                count_expr = ValueExpr::Add(Box::new(count_expr), Box::new(bonus));
            } else {
                ts.restore(pcp);
            }
        } else {
            ts.restore(pcp);
        }
    }
    // Optional `for each <expr>` (`Iron Mastiff`)
    if let Some(fe) = opt(ts, crate::v2::value::parse_for_each_expr) {
        count_expr = if count_expr == ValueExpr::Const(1) {
            fe
        } else {
            ValueExpr::Mul(Box::new(count_expr), Box::new(fe))
        };
    }
    if ts.eat_phrase(&["and", "add"])
        && let Ok(add) = try_parse(ts, parse_value_expr)
    {
        return Some(Ok((
            vec![Effect::RollDieAdd {
                player: actor,
                sides,
                count: count_expr,
                add,
            }],
            (),
        )));
    }
    if ts.eat_phrase(&["and", "subtract"])
        && let Ok(sub) = try_parse(ts, parse_value_expr)
    {
        return Some(Ok((
            vec![mutate_player(
                actor,
                PlayerMutation::RollDieAndIgnore {
                    sides,
                    count: count_expr,
                    keep_highest_only: false,
                    ignore_lowest: false,
                    subtract: Some(Box::new(sub)),
                },
                Duration::Instant,
            )],
            (),
        )));
    }
    if ts.eat_any_phrase(&[
        &["and", "ignore", "the", "lower", "roll"],
        &["and", "ignore", "the", "lowest", "roll"],
    ]) {
        return Some(Ok((
            vec![mutate_player(
                actor,
                PlayerMutation::RollDieAndIgnore {
                    sides,
                    count: count_expr,
                    keep_highest_only: false,
                    ignore_lowest: true,
                    subtract: None,
                },
                Duration::Instant,
            )],
            (),
        )));
    }
    if ts.eat_phrase(&["and", "ignore", "all", "but", "the", "highest", "roll"]) {
        return Some(Ok((
            vec![mutate_player(
                actor,
                PlayerMutation::RollDieAndIgnore {
                    sides,
                    count: count_expr,
                    keep_highest_only: true,
                    ignore_lowest: false,
                    subtract: None,
                },
                Duration::Instant,
            )],
            (),
        )));
    }
    {
        let scp = ts.checkpoint();
        if ts.eat_phrase(&["and", "store", "those", "results", "on"])
            && let Ok(target) = try_parse(ts, parse_subject_ref)
        {
            return Some(Ok((
                vec![mutate_player(
                    actor,
                    PlayerMutation::RollDieAndStore {
                        sides,
                        count: count_expr,
                        target: Box::new(target),
                    },
                    Duration::Instant,
                )],
                (),
            )));
        }
        ts.restore(scp);
    }
    let mut out = if let ValueExpr::Const(c) = count_expr {
        vec![mutate_player(
            actor,
            PlayerMutation::RollDie {
                sides,
                count: u8::try_from(c.max(1)).unwrap_or(1),
            },
            Duration::Instant,
        )]
    } else {
        vec![Effect::ForEach {
            over: ForEachDomain::Count(count_expr),
            body: vec![mutate_player(
                actor,
                PlayerMutation::RollDie { sides, count: 1 },
                Duration::Instant,
            )],
        }]
    };
    if ts.eat_phrase(&["and", "choose", "one", "result"]) {
        out.push(prompt_choice(
            actor,
            ChoiceKind::ChooseCharacteristic(CharacteristicKind::Number),
        ));
    }
    Some(Ok((out, ())))
}

fn eat_die_spec(ts: &mut TokenStream<'_>) -> Option<u8> {
    const DIE_WORDS: &[(&[&str], u8)] = &[
        (&["four-sided", "die"], 4),
        (&["four-sided", "dice"], 4),
        (&["six-sided", "die"], 6),
        (&["six-sided", "dice"], 6),
        (&["eight-sided", "die"], 8),
        (&["eight-sided", "dice"], 8),
        (&["ten-sided", "die"], 10),
        (&["ten-sided", "dice"], 10),
        (&["twelve-sided", "die"], 12),
        (&["twelve-sided", "dice"], 12),
        (&["twenty-sided", "die"], 20),
        (&["twenty-sided", "dice"], 20),
    ];
    if let Some(s) = DIE_WORDS
        .iter()
        .find_map(|&(p, s)| ts.eat_phrase(p).then_some(s))
    {
        return Some(s);
    }
    // Numeric `<N>-sided die|dice` (`"Name Sticker" Goblin`: `roll a 20-sided die`)
    {
        let ncp = ts.checkpoint();
        if let Some(n) = ts.next_number(false)
            && matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Minus))
        {
            ts.next_tok();
            if ts.eat_word("sided")
                && ts.eat_any_word(&["die", "dice"])
                && let Ok(s) = u8::try_from(n)
            {
                return Some(s);
            }
        }
        ts.restore(ncp);
    }
    if let Some(w) = ts.peek_word()
        && let Some(s) = w
            .strip_prefix('d')
            .or_else(|| w.strip_prefix('D'))
            .and_then(|rest| rest.parse::<u8>().ok())
    {
        ts.next_word();
        return Some(s);
    }
    None
}

/// Extended `from ...` zone/collection tail for `cast` and `play`.
/// Returns `Some((zone_opt, top_only))` when matched.
pub(super) fn eat_extended_cast_source(
    ts: &mut TokenStream<'_>,
) -> Option<(Option<ZoneRef>, bool)> {
    let cp = ts.checkpoint();
    if ts.eat_any_phrase(&[
        &["among", "cards", "exiled", "this", "way"],
        &["among", "the", "exiled", "cards"],
    ]) {
        return Some((
            Some(ZoneRef {
                zone: ZoneKind::Exile,
                owner: ZoneOwner::Default,
            }),
            false,
        ));
    }
    if ts.eat_any_phrase(&[
        &["among", "those", "cards"],
        &["one", "of", "those", "piles"],
        &["the", "other", "pile"],
    ]) {
        return Some((None, false));
    }
    if ts.eat_phrase(&["outside", "the", "game"]) {
        return Some((
            Some(ZoneRef {
                zone: ZoneKind::OutsideTheGame,
                owner: ZoneOwner::Default,
            }),
            false,
        ));
    }
    if ts.eat_phrase(&["the", "top", "of"])
        && let Ok(zr) = try_parse(ts, parse_zone_ref)
    {
        return Some((Some(zr), true));
    }
    ts.restore(cp);
    None
}

/// Parse `play/cast <subj> ...` trailing `for as long as ...` and `mana of any type/color` riders.
pub(super) fn parse_trailing_play_mana_rider(
    ts: &mut TokenStream<'_>,
    actor: PlayerRef,
    dur: Duration,
    out: &mut Vec<Effect>,
) {
    let cp = ts.checkpoint();
    let _ = ts.eat_comma();
    if ts.eat_word("and") {
        let eat_cast_obj = |s: &mut TokenStream<'_>| {
            s.eat_any_phrase(&[
                &["a", "spell", "this", "way"],
                &["spells", "this", "way"],
                &["that", "spell"],
                &["those", "spells"],
                &["that", "card"],
                &["those", "cards"],
                &["it"],
                &["them"],
            ])
        };
        let after_and = ts.checkpoint();
        if let Ok(sub_actor) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && matches!(sub_actor, PlayerRef::You | PlayerRef::ThatPlayer)
            && ts.eat_word("may")
            && ts.eat_word("spend")
            && ts.eat_phrase(&["mana", "as", "though", "it", "were", "mana", "of", "any"])
            && let Some(action) = if ts.eat_word("type") {
                Some(PlayerActionKind::SpendManaAsAnyType)
            } else if ts.eat_word("color") {
                Some(PlayerActionKind::SpendManaAsAnyColor)
            } else {
                None
            }
            && ts.eat_phrase(&["to", "cast"])
            && eat_cast_obj(ts)
        {
            out.push(player_action(actor, action, dur));
            return;
        }
        ts.restore(after_and);
        if ts.eat_phrase(&["mana", "of", "any"])
            && let Some(action) = if ts.eat_word("type") {
                Some(PlayerActionKind::SpendManaAsAnyType)
            } else if ts.eat_word("color") {
                Some(PlayerActionKind::SpendManaAsAnyColor)
            } else {
                None
            }
            && ts.eat_phrase(&["can", "be", "spent", "to", "cast"])
            && eat_cast_obj(ts)
        {
            out.push(player_action(actor, action, dur));
            return;
        }
        ts.restore(after_and);
        let _ = ts.eat_any_word(&["you", "they"]);
        let _ = ts.eat_word("may");
        if let Some(Ok((effs, ()))) = try_parse_player_verb_ext(ts, actor) {
            out.extend(effs);
            return;
        }
    }
    ts.restore(cp);
}

/// Parse `gain(s) life and draw(s) cards equal to <val>` tail.
pub(super) fn parse_gain_life_and_draw_tail(
    ts: &mut TokenStream<'_>,
    actor: PlayerRef,
) -> PResult<(Vec<Effect>, ())> {
    let val = parse_value_expr(ts)?;
    Ok((
        vec![
            Effect::AdjustLife {
                player: actor,
                amount: val.clone(),
                op: LifeOp::Gain,
            },
            counted_zone_op(
                actor,
                ZoneOpKind::Draw,
                SubjectRef::Player(actor),
                vec![ZoneRef {
                    zone: ZoneKind::Library,
                    owner: ZoneOwner::Default,
                }],
                Some(simple_zone_dest(ZoneKind::Hand, ZoneOwner::Default)),
                Some(exact_count(val)),
            ),
        ],
        (),
    ))
}

/// Extended `play(s)` clauses (`play [up to] <N|X|an> additional land(s)` and `play lands and cast spells from ...`).
pub(super) fn try_parse_play_ext(
    ts: &mut TokenStream<'_>,
    actor: PlayerRef,
) -> Option<PResult<(Vec<Effect>, ())>> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["an", "additional", "land"]) {
        let dur =
            super::subject_combat::parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
        return Some(Ok((
            vec![mutate_player(
                actor,
                PlayerMutation::AdditionalLandPlay(1),
                dur,
            )],
            (),
        )));
    }
    let _up_to = ts.eat_phrase(&["up", "to"]);
    let land_n = ts
        .next_number(false)
        .map(|n| u8::try_from(n.max(1)).unwrap_or(1))
        .or_else(|| ts.eat_word("x").then_some(0u8));
    if let Some(n) = land_n
        && ts.eat_any_phrase(&[&["additional", "lands"], &["additional", "land"]])
    {
        let dur =
            super::subject_combat::parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
        return Some(Ok((
            vec![mutate_player(
                actor,
                PlayerMutation::AdditionalLandPlay(n),
                dur,
            )],
            (),
        )));
    }
    ts.restore(cp);
    // `play a land or cast a spell from <zone>` (`X`: `You may play a land or cast a spell from the hand ~ is in.`)
    if ts.eat_phrase(&["a", "land", "or", "cast", "a", "spell", "from"])
        && let Ok(zone) = try_parse(ts, parse_zone_ref)
    {
        let dur = super::subject_combat::parse_trailing_duration(ts).unwrap_or(Duration::Instant);
        return Some(Ok((
            vec![apply_continuous(
                StaticAbility::ZoneCastPermission {
                    player: actor,
                    filter: None,
                    subject: None,
                    zone: Some(zone),
                    mode: crate::v2::ir::CastPermissionMode::PlayFromZone {
                        top_only: false,
                        lands: true,
                        spells: true,
                    },
                    condition: None,
                },
                dur,
            )],
            (),
        )));
    }
    ts.restore(cp);
    if ts.eat_phrase(&["lands", "and", "cast", "spells", "from"]) {
        if ts.eat_any_phrase(&[
            &["one", "of", "those", "piles"],
            &["one", "of", "the", "piles"],
        ]) {
            let free = ts.eat_any_phrase(&[
                &["without", "paying", "their", "mana", "costs"],
                &["without", "paying", "its", "mana", "cost"],
            ]);
            let dur =
                super::subject_combat::parse_trailing_duration(ts).unwrap_or(Duration::Instant);
            return Some(Ok((
                vec![mutate_player(
                    actor,
                    PlayerMutation::GrantPlayPermission {
                        cast_only: false,
                        subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::OnePile)),
                        free,
                    },
                    dur,
                )],
                (),
            )));
        }
        let from_exiled_this_way = ts.eat_any_phrase(&[
            &["among", "cards", "exiled", "this", "way"],
            &["among", "the", "exiled", "cards"],
        ]);
        let from_those_cards = !from_exiled_this_way && ts.eat_phrase(&["among", "those", "cards"]);
        if from_exiled_this_way || from_those_cards {
            let eat_free = |s: &mut TokenStream<'_>| {
                s.eat_any_phrase(&[
                    &["without", "paying", "their", "mana", "costs"],
                    &["without", "paying", "its", "mana", "cost"],
                ])
            };
            let mut free = eat_free(ts);
            let dur =
                super::subject_combat::parse_trailing_duration(ts).unwrap_or(Duration::Instant);
            free |= eat_free(ts);
            let mut flt = ObjectFilter {
                any_card: true,
                ..ObjectFilter::default()
            };
            flt.predicates
                .push(crate::v2::ir::FilterPredicate::AmongPriorCards);
            if from_exiled_this_way {
                flt.predicates
                    .push(crate::v2::ir::FilterPredicate::AffectedByPriorAction(
                        crate::v2::ir::PriorActionKind::ExiledThisWay,
                    ));
            }
            let mut out = vec![mutate_player(
                actor,
                PlayerMutation::GrantPlayPermission {
                    cast_only: false,
                    subject: Box::new(SubjectRef::Counted {
                        filter: Box::new(flt),
                        count: crate::v2::ir::CountSpec {
                            count: ValueExpr::Const(0),
                            up_to: false,
                            any_number: true,
                        },
                    }),
                    free,
                },
                dur.clone(),
            )];
            parse_trailing_play_mana_rider(ts, actor, dur, &mut out);
            return Some(Ok((out, ())));
        }
        let mut top_only = ts.eat_phrase(&["the", "top", "of"]);
        let zone_opt = if let Some((z, ext_top)) = eat_extended_cast_source(ts) {
            top_only |= ext_top;
            Some(z)
        } else {
            try_parse(ts, parse_zone_ref).ok().map(Some)
        };
        if let Some(zone) = zone_opt {
            let eat_free = |s: &mut TokenStream<'_>| {
                s.eat_any_phrase(&[
                    &["without", "paying", "their", "mana", "costs"],
                    &["without", "paying", "its", "mana", "cost"],
                ])
            };
            let _ = eat_free(ts);
            let dur = super::subject_combat::parse_trailing_duration(ts)
                .unwrap_or(Duration::UntilEndOfTurn);
            let _ = eat_free(ts);
            // `as though those cards were in <zone>` (`Shaman's Trance`)
            {
                let as_cp = ts.checkpoint();
                if ts.eat_phrase(&["as", "though", "those", "cards", "were", "in"])
                    && let Ok(as_zone) = try_parse(ts, parse_zone_ref)
                    && as_zone.zone == ZoneKind::Graveyard
                {
                    return Some(Ok((
                        vec![mutate_player(
                            actor,
                            PlayerMutation::PlayFromOtherGraveyardsAsOwn,
                            dur,
                        )],
                        (),
                    )));
                }
                ts.restore(as_cp);
            }
            return Some(Ok((
                vec![apply_continuous(
                    StaticAbility::ZoneCastPermission {
                        player: actor,
                        filter: None,
                        subject: None,
                        zone,
                        mode: crate::v2::ir::CastPermissionMode::PlayFromZone {
                            top_only,
                            lands: true,
                            spells: true,
                        },
                        condition: None,
                    },
                    dur,
                )],
                (),
            )));
        }
    }
    ts.restore(cp);
    None
}

/// Extended `flip(s)` coin clauses (`flip a coin [N times | until ...]`, `flip <val> coins`).
pub(super) fn try_parse_flip_ext(
    ts: &mut TokenStream<'_>,
    actor: PlayerRef,
) -> Option<PResult<(Vec<Effect>, ())>> {
    let cp = ts.checkpoint();
    if !ts.eat_any_word(&["flip", "flips"]) {
        return None;
    }
    let flip = player_action(actor, PlayerActionKind::FlipCoin, Duration::Instant);
    if ts.eat_phrase(&["a", "coin"]) {
        let _ = opt(ts, |s| {
            let v = s
                .next_number(false)
                .map(ValueExpr::Const)
                .map_or_else(|| parse_value_expr(s), Ok)?;
            if s.eat_word("times") {
                Ok(v)
            } else {
                Err(s.err("expected times"))
            }
        });
        let _ = ts.eat_word("or");
        if ts.eat_any_phrase(&[
            &["until", "you", "lose", "a", "flip"],
            &["until", "they", "lose", "a", "flip"],
        ]) {
            let _ = ts.eat_phrase(&["or", "choose", "to", "stop", "flipping"]);
            let wcp = ts.checkpoint();
            if !(ts.eat_comma() && ts.eat_phrase(&["whichever", "comes", "first"])) {
                ts.restore(wcp);
            }
            return Some(Ok((
                vec![Effect::Unless {
                    body: vec![flip],
                    payer: None,
                    cost: None,
                    condition: Some(crate::v2::ir::ConditionExpr::Not(Box::new(
                        crate::v2::ir::ConditionExpr::Flag(
                            crate::v2::ir::ConditionFlag::WonCoinFlip,
                        ),
                    ))),
                }],
                (),
            )));
        }
        return Some(Ok((vec![flip], ())));
    }
    if let Ok(cnt) = try_parse(ts, parse_value_expr)
        && ts.eat_word("coins")
    {
        return Some(Ok((
            vec![Effect::ForEach {
                over: ForEachDomain::Count(cnt),
                body: vec![flip],
            }],
            (),
        )));
    }
    ts.restore(cp);
    None
}

/// Parse `for each other <flt> [, <flt> ...] [, and/or player | or player] (that|the) spell [or ability] could target`.
pub(super) fn try_eat_copy_for_each_other_filter(
    ts: &mut TokenStream<'_>,
) -> Option<(ObjectFilter, bool)> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["for", "each", "other"])
        && let Ok(first_flt) = try_parse(ts, parse_object_filter)
        && !first_flt.is_empty()
    {
        let mut alts = vec![first_flt];
        let mut include_players = false;
        loop {
            let lcp = ts.checkpoint();
            let ate_comma = ts.eat_comma();
            if ts.eat_any_phrase(&[&["and/or", "player"], &["or", "player"], &["and", "player"]]) {
                include_players = true;
                break;
            }
            if ate_comma {
                let _ = ts.eat_any_word(&["or", "and/or"]);
                if let Ok(next_flt) = try_parse(ts, parse_object_filter)
                    && !next_flt.is_empty()
                {
                    alts.push(next_flt);
                    continue;
                }
            }
            ts.restore(lcp);
            break;
        }
        let flt = if alts.len() == 1 {
            alts.pop().unwrap_or_default()
        } else {
            ObjectFilter {
                predicates: vec![crate::v2::ir::FilterPredicate::AnyOfFilters(alts)],
                ..Default::default()
            }
        };
        let has_pred_could_target = flt.predicates.iter().any(|p| {
            matches!(
                p,
                crate::v2::ir::FilterPredicate::CouldBeTargetedBy(_)
                    | crate::v2::ir::FilterPredicate::CouldTarget(_)
            )
        });
        if has_pred_could_target
            || ts.eat_any_phrase(&[
                &["that", "spell", "or", "ability", "could", "target"],
                &["the", "spell", "or", "ability", "could", "target"],
                &["that", "spell", "could", "target"],
                &["the", "spell", "could", "target"],
                &["that", "ability", "could", "target"],
                &["it", "could", "target"],
            ])
        {
            return Some((flt, include_players));
        }
    }
    ts.restore(cp);
    None
}
