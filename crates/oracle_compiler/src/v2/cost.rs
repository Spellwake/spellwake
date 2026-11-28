//! Strictly-typed [`Cost`] and cost-list parser for `v2`.

use crate::v2::filter::{
    parse_counter_kind, parse_keyword_list, parse_object_filter, parse_subject_ref, parse_zone_ref,
};
use crate::v2::ir::{
    Cost, FilterPredicate, ManaSymbol, ObjectFilter, PlayerRef, SubjectRef, ValueExpr, VarName,
};
use crate::v2::lexer::TokenKind;
use crate::v2::parser::{PResult, TokenStream, opt, try_parse};
use crate::v2::value::parse_value_expr;

/// Parse a comma- or `and`-separated list of activation/additional costs (e.g. `{2}, {T}, Sacrifice ~`,
/// or `Sacrifice a white creature, a blue creature, and a black creature`,
/// or `reveal a Dinosaur card from your hand or pay {1}`).
pub fn parse_cost_list(ts: &mut TokenStream<'_>) -> PResult<Vec<Cost>> {
    let mut costs = parse_cost_entry(ts)?;
    loop {
        let cp = ts.checkpoint();
        let has_sep = if ts.eat_comma() {
            let _ = ts.eat_word("and");
            true
        } else {
            ts.eat_word("and") || ts.eat_word("and/or")
        };
        if !has_sep {
            ts.restore(cp);
            break;
        }
        if let Ok(next) = try_parse(ts, parse_cost_entry) {
            costs.extend(next);
            continue;
        }
        // Conjoined mana + life cost (`Pay {B} and 1 life`)
        if matches!(
            costs.last(),
            Some(Cost::Mana(_) | Cost::ScaledMana { .. } | Cost::PayLife(_))
        ) {
            let lcp = ts.checkpoint();
            if let Ok(amt) = try_parse(ts, parse_value_expr)
                && ts.eat_word("life")
            {
                let amt = if let Some(scale) = opt(ts, crate::v2::value::parse_for_each_expr) {
                    ValueExpr::Mul(Box::new(amt), Box::new(scale))
                } else {
                    amt
                };
                costs.push(Cost::PayLife(amt));
                continue;
            }
            ts.restore(lcp);
        }
        // Conjoined sacrifice/exile/discard targets (`Sacrifice a Swamp and a Forest`,
        // `Exile two cards from your graveyard and ~`, `Discard an Island card and another card`)
        if matches!(
            costs.last(),
            Some(
                Cost::Sacrifice { .. }
                    | Cost::SacrificeSelf
                    | Cost::Exile { .. }
                    | Cost::ExileSelf
                    | Cost::Discard { .. }
            )
        ) {
            let is_exile = matches!(costs.last(), Some(Cost::Exile { .. } | Cost::ExileSelf));
            let discard_random = match costs.last() {
                Some(Cost::Discard { random, .. }) => Some(*random),
                _ => None,
            };
            let scp = ts.checkpoint();
            if discard_random.is_none() && (ts.eat_tilde() || ts.eat_word("it")) {
                costs.push(if is_exile {
                    Cost::ExileSelf
                } else {
                    Cost::SacrificeSelf
                });
                continue;
            }
            let count = if ts.eat_word("all")
                || ts.eat_phrase(&["any", "number", "of"])
                || ts.eat_phrase(&["one", "or", "more"])
            {
                ValueExpr::Var(crate::v2::ir::VarName::X)
            } else if let Some(n) = ts.next_number(true) {
                ValueExpr::Const(n)
            } else if ts.eat_word("x") {
                ValueExpr::Var(crate::v2::ir::VarName::X)
            } else {
                ValueExpr::Const(1)
            };
            if let Ok(filter) = try_parse(ts, parse_object_filter) {
                costs.push(if let Some(random) = discard_random {
                    Cost::Discard {
                        count,
                        filter: Some(filter),
                        random,
                    }
                } else if is_exile {
                    Cost::Exile {
                        count,
                        filter,
                        from: Vec::new(),
                    }
                } else {
                    Cost::Sacrifice { count, filter }
                });
                continue;
            }
            ts.restore(scp);
        }
        ts.restore(cp);
        break;
    }
    Ok(costs)
}

fn parse_cost_entry(ts: &mut TokenStream<'_>) -> PResult<Vec<Cost>> {
    // Counted behold cost (`behold two creatures of that type` -> N copies of `Cost::Behold`)
    let cp = ts.checkpoint();
    if (ts.eat_word("behold") || ts.eat_word("beholding"))
        && let Some(n) = ts.next_number(false)
        && (2..=10).contains(&n)
        && let Ok(filter) = try_parse(ts, parse_object_filter)
    {
        return Ok(vec![Cost::Behold(filter); usize::try_from(n).unwrap_or(1)]);
    }
    ts.restore(cp);
    Ok(vec![parse_cost_or_alt(ts)?])
}

fn parse_cost_or_alt(ts: &mut TokenStream<'_>) -> PResult<Cost> {
    let first = parse_cost_atom(ts)?;
    let cp = ts.checkpoint();
    if ts.eat_word("or")
        && let Ok(alt) = try_parse(ts, parse_cost_atom)
    {
        return Ok(Cost::Or(Box::new(first), Box::new(alt)));
    }
    ts.restore(cp);
    // 3+-way Oxford-comma disjunction: `a, b, or c`
    let mut extra = Vec::new();
    let mut saw_or = false;
    loop {
        let step_cp = ts.checkpoint();
        if ts.eat_comma() {
            if ts.eat_word("or") {
                if let Ok(last_alt) = try_parse(ts, parse_cost_atom) {
                    extra.push(last_alt);
                    saw_or = true;
                    break;
                }
                ts.restore(step_cp);
                break;
            }
            if let Ok(next_alt) = try_parse(ts, parse_cost_atom) {
                extra.push(next_alt);
                continue;
            }
        }
        ts.restore(step_cp);
        break;
    }
    if saw_or && extra.len() >= 2 {
        let mut iter = extra.into_iter().rev();
        if let Some(mut acc) = iter.next() {
            for item in iter {
                acc = Cost::Or(Box::new(item), Box::new(acc));
            }
            return Ok(Cost::Or(Box::new(first), Box::new(acc)));
        }
    }
    ts.restore(cp);
    Ok(first)
}

/// Parse one strictly-typed [`Cost`] atom.
pub fn parse_cost_atom(ts: &mut TokenStream<'_>) -> PResult<Cost> {
    if matches!(
        ts.peek().map(|t| &t.kind),
        Some(TokenKind::Mana(ManaSymbol::Tap))
    ) {
        ts.next_tok();
        return Ok(Cost::TapSelf);
    }
    if matches!(
        ts.peek().map(|t| &t.kind),
        Some(TokenKind::Mana(ManaSymbol::Untap))
    ) {
        ts.next_tok();
        return Ok(Cost::UntapSelf);
    }
    if let Some(mana) = ts.eat_mana_cost() {
        if ts.eat_phrase(&["any", "number", "of", "times"]) {
            return Ok(Cost::ScaledMana {
                base: mana,
                scale: ValueExpr::Var(VarName::X),
            });
        }
        if let Some(scale) = crate::v2::parser::opt(ts, crate::v2::value::parse_for_each_expr) {
            return Ok(Cost::ScaledMana { base: mana, scale });
        }
        return Ok(Cost::Mana(mana));
    }

    // `Pay <val> life` / `Pay {E}...` / `Pay <mana> [any number of times | for each <expr>]` (including gerund `paying ...` after `by`)
    if ts.eat_word("pay") || ts.eat_word("paying") {
        let mut energy = 0i32;
        while matches!(
            ts.peek().map(|t| &t.kind),
            Some(TokenKind::Mana(ManaSymbol::Energy))
        ) {
            ts.next_tok();
            energy += 1;
        }
        if energy > 0 {
            return Ok(Cost::PayEnergy(ValueExpr::Const(energy)));
        }
        if let Some(mana) = ts.eat_mana_cost() {
            if ts.eat_phrase(&["any", "number", "of", "times"]) {
                return Ok(Cost::ScaledMana {
                    base: mana,
                    scale: ValueExpr::Var(VarName::X),
                });
            }
            if let Some(scale) = crate::v2::parser::opt(ts, crate::v2::value::parse_for_each_expr) {
                return Ok(Cost::ScaledMana { base: mana, scale });
            }
            return Ok(Cost::Mana(mana));
        }
        if ts.eat_phrase(&["any", "amount", "of", "life"]) {
            return Ok(Cost::PayAnyAmountLife);
        }
        if ts.eat_phrase(&["any", "amount", "of", "mana"]) {
            return Ok(Cost::PayAnyAmountMana);
        }
        // `Pay six {C}`
        {
            let mcp = ts.checkpoint();
            if let Some(n) = ts.next_number(false)
                && let Some(mana) = ts.eat_mana_cost()
            {
                return Ok(Cost::ScaledMana {
                    base: mana,
                    scale: ValueExpr::Const(n),
                });
            }
            ts.restore(mcp);
        }
        if ts.eat_phrase(&["life", "equal", "to"]) {
            let amt = parse_value_expr(ts)?;
            return Ok(Cost::PayLife(amt));
        }
        if ts
            .peek_word()
            .is_some_and(|w| w.eq_ignore_ascii_case("half"))
            && let Ok(amt) = try_parse(ts, parse_value_expr)
        {
            let _ = ts.eat_word("life");
            return Ok(Cost::PayLife(amt));
        }
        let amt = parse_value_expr(ts)?;
        if ts.eat_word("life") {
            let final_amt = if let Some(scale) = opt(ts, crate::v2::value::parse_for_each_expr) {
                ValueExpr::Mul(Box::new(amt), Box::new(scale))
            } else {
                amt
            };
            return Ok(Cost::PayLife(final_amt));
        }
        if matches!(
            ts.peek().map(|t| &t.kind),
            Some(TokenKind::Mana(ManaSymbol::Energy))
        ) {
            ts.next_tok();
            return Ok(Cost::PayEnergy(amt));
        }
        return Err(ts.err("expected `life`, energy, or mana after `pay`"));
    }

    // `Behold a/an <flt>` (including gerund `beholding ...` after `by`)
    if ts.eat_word("behold") || ts.eat_word("beholding") {
        let filter = parse_object_filter(ts)?;
        return Ok(Cost::Behold(filter));
    }

    // `Sacrifice ~` / `Sacrifice it` / `Sacrifice [up to] [all | any number of | one or more | N] <filter> [or <filter2>]`
    if ts.eat_word("sacrifice") || ts.eat_word("sacrificing") {
        if ts.eat_tilde() || ts.eat_word("it") {
            return Ok(Cost::SacrificeSelf);
        }
        let _ = ts.eat_phrase(&["up", "to"]);
        let count = if ts.eat_word("all")
            || ts.eat_phrase(&["any", "number", "of"])
            || ts.eat_phrase(&["one", "or", "more"])
        {
            ValueExpr::Var(VarName::X)
        } else if let Some(n) = ts.next_number(true) {
            ValueExpr::Const(n)
        } else if ts.eat_word("x") {
            ValueExpr::Var(VarName::X)
        } else {
            ValueExpr::Const(1)
        };
        let mut filter = parse_object_filter(ts)?;
        // Support `Sacrifice a Food or another creature`
        let ocp = ts.checkpoint();
        if ts.eat_word("or") {
            let _ = ts.eat_word("a") || ts.eat_word("an");
            if let Ok(other) = try_parse(ts, parse_object_filter) {
                filter = ObjectFilter {
                    predicates: vec![FilterPredicate::AnyOf(vec![filter, other])],
                    ..Default::default()
                };
            } else {
                ts.restore(ocp);
            }
        }
        return Ok(Cost::Sacrifice { count, filter });
    }

    // `Forage`
    if ts.eat_word("forage") {
        return Ok(Cost::Forage);
    }

    // `Get <N> <kind> counter(s)` (`Ward - Get five poison counters.`)
    {
        let gcp = ts.checkpoint();
        if ts.eat_word("get") {
            let count = if let Some(n) = ts.next_number(true) {
                ValueExpr::Const(n)
            } else if ts.eat_word("x") {
                ValueExpr::Var(VarName::X)
            } else {
                ValueExpr::Const(1)
            };
            if let Ok(kind) = try_parse(ts, parse_counter_kind)
                && (ts.eat_word("counter") || ts.eat_word("counters"))
            {
                return Ok(Cost::PutCounters {
                    kind,
                    count,
                    subject: SubjectRef::Player(PlayerRef::You),
                });
            }
        }
        ts.restore(gcp);
    }

    // `Unattach ~` / `Unattach an Equipment from ~`
    if ts.eat_word("unattach") {
        if ts.eat_tilde() {
            return Ok(Cost::UnattachSelf);
        }
        if ts.eat_phrase(&["an", "equipment", "from"]) && ts.eat_tilde() {
            return Ok(Cost::UnattachEquipment);
        }
        return Err(ts.err("expected `~` or `an Equipment from ~` after `unattach`"));
    }

    // `Blight <val>`
    if ts.eat_word("blight") {
        let amt = parse_value_expr(ts)?;
        return Ok(Cost::Blight(amt));
    }

    // `Waterbend {M}`
    if ts.eat_word("waterbend")
        && let Some(mc) = ts.eat_mana_cost()
    {
        return Ok(Cost::Waterbend(mc));
    }

    // `Exert ~`
    if ts.eat_word("exert") && ts.eat_tilde() {
        return Ok(Cost::ExertSelf);
    }

    // `Collect evidence <N>`
    if ts.eat_phrase(&["collect", "evidence"]) {
        let amt = parse_value_expr(ts)?;
        return Ok(Cost::CollectEvidence(amt));
    }

    // `Exile ~` / `Exile the top [N] card(s) of <zone>` / `Exile <N> <filter> [from <zone>]` (including gerund `exiling ...` after `by`)
    if ts.eat_word("exile") || ts.eat_word("exiling") {
        if ts.eat_tilde() || ts.eat_word("it") {
            let _ = ts.eat_word("from") && try_parse(ts, parse_zone_ref).is_ok();
            return Ok(Cost::ExileSelf);
        }
        if ts.eat_phrase(&["the", "top"]) {
            let t_cp = ts.checkpoint();
            let count = if ts.eat_word("card") {
                Some(ValueExpr::Const(1))
            } else if let Ok(n) = try_parse(ts, parse_value_expr)
                && (ts.eat_word("cards") || ts.eat_word("card"))
            {
                Some(n)
            } else {
                None
            };
            if let Some(count) = count
                && ts.eat_word("of")
                && let Ok(zone) = try_parse(ts, parse_zone_ref)
            {
                return Ok(Cost::ExileTop { zone, count });
            }
            ts.restore(t_cp);
            // `the top <N> <filter> of <zone>` (e.g. `the top three black cards of your graveyard`)
            if let Some(n) = ts.next_number(false)
                && let Ok(filter) = try_parse(ts, parse_object_filter)
                && ts.eat_word("of")
                && let Ok(zone) = try_parse(ts, parse_zone_ref)
            {
                return Ok(Cost::Exile {
                    count: ValueExpr::Const(n),
                    filter,
                    from: vec![zone],
                });
            }
            ts.restore(t_cp);
            if let Ok(filter) = try_parse(ts, parse_object_filter)
                && ts.eat_word("of")
                && let Ok(zone) = try_parse(ts, parse_zone_ref)
            {
                return Ok(Cost::Exile {
                    count: ValueExpr::Const(1),
                    filter,
                    from: vec![zone],
                });
            }
            ts.restore(t_cp);
        }
        let _ = ts.eat_phrase(&["up", "to"]);
        let mut count =
            if ts.eat_phrase(&["any", "number", "of"]) || ts.eat_phrase(&["one", "or", "more"]) {
                ValueExpr::Var(VarName::X)
            } else if let Some(n) = ts.next_number(true) {
                ValueExpr::Const(n)
            } else if ts.eat_word("x") {
                ValueExpr::Var(VarName::X)
            } else {
                ValueExpr::Const(1)
            };
        let filter = parse_object_filter(ts)?;
        let mut from = Vec::new();
        if ts.eat_word("from") {
            from.push(parse_zone_ref(ts)?);
        }
        if ts.eat_phrase(&["equal", "to"]) {
            count = parse_value_expr(ts)?;
        }
        let _ = ts.eat_phrase(&["face", "up"]);
        return Ok(Cost::Exile {
            count,
            filter,
            from,
        });
    }

    // `Untap <N> [tapped] <filter>` (including gerund `untapping ...` after `by`)
    if ts.eat_word("untap") || ts.eat_word("untapping") {
        if ts.eat_tilde() {
            return Ok(Cost::UntapSelf);
        }
        let count =
            if ts.eat_phrase(&["any", "number", "of"]) || ts.eat_phrase(&["one", "or", "more"]) {
                ValueExpr::Var(crate::v2::ir::VarName::X)
            } else if let Some(n) = ts.next_number(true) {
                ValueExpr::Const(n)
            } else if ts.eat_word("x") {
                ValueExpr::Var(crate::v2::ir::VarName::X)
            } else {
                ValueExpr::Const(1)
            };
        let filter = parse_object_filter(ts)?;
        return Ok(Cost::UntapTapped { count, filter });
    }

    // `Tap ~` / `Tap <N> untapped <filter>` (including gerund `tapping ...` after `by`)
    if ts.eat_word("tap") || ts.eat_word("tapping") {
        if ts.eat_tilde() {
            return Ok(Cost::TapSelf);
        }
        let count =
            if ts.eat_phrase(&["any", "number", "of"]) || ts.eat_phrase(&["one", "or", "more"]) {
                ValueExpr::Var(crate::v2::ir::VarName::X)
            } else if let Some(n) = ts.next_number(true) {
                ValueExpr::Const(n)
            } else if ts.eat_word("x") {
                ValueExpr::Var(crate::v2::ir::VarName::X)
            } else {
                ValueExpr::Const(1)
            };
        let filter = parse_object_filter(ts)?;
        return Ok(Cost::TapUntapped { count, filter });
    }

    // `Return <subj> to its owner's hand` (including gerund `returning ...` after `by`)
    if ts.eat_word("return") || ts.eat_word("returning") {
        let subject = {
            let xcp = ts.checkpoint();
            if ts.eat_word("x")
                && let Ok(flt) = try_parse(ts, parse_object_filter)
            {
                SubjectRef::Counted {
                    filter: Box::new(flt),
                    count: crate::v2::ir::CountSpec {
                        count: ValueExpr::Var(VarName::X),
                        up_to: false,
                        any_number: false,
                    },
                }
            } else {
                ts.restore(xcp);
                parse_subject_ref(ts)?
            }
        };
        if ts.eat_phrase(&["to", "its", "owner's", "hand"])
            || ts.eat_phrase(&["to", "their", "owners'", "hands"])
            || ts.eat_phrase(&["to", "their", "owner's", "hand"])
            || ts.eat_phrase(&["to", "your", "hand"])
        {
            return Ok(Cost::ReturnToHand { subject });
        }
        return Err(ts.err("expected `to its owner's hand` in return cost"));
    }

    // `Discard your hand` / `Discard ~` / `Discard <N> <filter> [at random]`
    if ts.eat_word("discard") || ts.eat_word("discarding") {
        if ts.eat_phrase(&["your", "hand"]) {
            return Ok(Cost::DiscardHand);
        }
        if ts.eat_tilde() {
            return Ok(Cost::Discard {
                count: ValueExpr::Const(1),
                filter: Some(ObjectFilter {
                    any_card: true,
                    ..Default::default()
                }),
                random: false,
            });
        }
        let count =
            if ts.eat_phrase(&["any", "number", "of"]) || ts.eat_phrase(&["one", "or", "more"]) {
                ValueExpr::Var(crate::v2::ir::VarName::X)
            } else if let Some(n) = ts.next_number(true) {
                ValueExpr::Const(n)
            } else if ts.eat_word("x") {
                ValueExpr::Var(crate::v2::ir::VarName::X)
            } else {
                ValueExpr::Const(1)
            };
        let dcp = ts.checkpoint();
        let filter = if (ts.eat_word("card") || ts.eat_word("cards"))
            && !ts.peek_word().is_some_and(|w| {
                let l = w.to_ascii_lowercase();
                ["with", "that", "from", "you", "named", "in", "whose"].contains(&l.as_str())
            }) {
            None
        } else {
            ts.restore(dcp);
            Some(parse_object_filter(ts)?)
        };
        let random = ts.eat_phrase(&["at", "random"]);
        return Ok(Cost::Discard {
            count,
            filter,
            random,
        });
    }

    // `Remove <N | all | any number of | one or more> [<kind>] counter(s) from [among] <subj>`
    if ts.eat_word("remove") || ts.eat_word("removing") {
        let count = if ts.eat_word("all")
            || ts.eat_phrase(&["any", "number", "of"])
            || ts.eat_phrase(&["one", "or", "more"])
        {
            ValueExpr::Var(crate::v2::ir::VarName::X)
        } else if let Some(n) = ts.next_number(true) {
            ValueExpr::Const(n)
        } else if ts.eat_word("x") {
            ValueExpr::Var(crate::v2::ir::VarName::X)
        } else {
            ValueExpr::Const(1)
        };
        let kind = if ts.eat_word("counter") || ts.eat_word("counters") {
            crate::v2::ir::CounterKind::Any
        } else {
            let ck = parse_counter_kind(ts)?;
            if !(ts.eat_word("counter") || ts.eat_word("counters")) {
                return Err(ts.err("expected `counter(s)` in remove-counter cost"));
            }
            ck
        };
        // Optional `or a/an <kind2> counter`
        let mut kind2_opt = None;
        {
            let ocp = ts.checkpoint();
            if ts.eat_word("or") {
                let _ = ts.eat_word("a") || ts.eat_word("an");
                if let Ok(ck2) = try_parse(ts, parse_counter_kind)
                    && (ts.eat_word("counter") || ts.eat_word("counters"))
                {
                    kind2_opt = Some(ck2);
                } else {
                    ts.restore(ocp);
                }
            }
        }
        if ts.eat_word("from") {
            let _ = ts.eat_word("among");
            let subject = if ts.eat_tilde() {
                None
            } else {
                let first = parse_subject_ref(ts)?;
                let or_cp = ts.checkpoint();
                if ts.eat_word("or")
                    && let Ok(second) = try_parse(ts, parse_subject_ref)
                {
                    Some(SubjectRef::Compound(vec![first, second]))
                } else {
                    ts.restore(or_cp);
                    Some(first)
                }
            };
            if let Some(kind2) = kind2_opt {
                return Ok(Cost::RemoveEitherCounter {
                    kind1: kind,
                    kind2,
                    subject,
                });
            }
            return Ok(Cost::RemoveCounters {
                kind,
                count,
                subject,
            });
        }
        return Err(ts.err("expected `from <subj>` in remove-counter cost"));
    }

    // `Put <N> <kind> counter(s) on <subj>` OR `Put <subj> <dest>` (including gerund `putting ...`)
    if ts.eat_word("put") || ts.eat_word("putting") {
        let pcp = ts.checkpoint();
        let count = if let Some(n) = ts.next_number(true) {
            ValueExpr::Const(n)
        } else if ts.eat_word("x") {
            ValueExpr::Var(crate::v2::ir::VarName::X)
        } else {
            ValueExpr::Const(1)
        };
        if let Ok(kind) = try_parse(ts, parse_counter_kind)
            && (ts.eat_word("counter") || ts.eat_word("counters"))
            && ts.eat_word("on")
            && let Ok(subject) = try_parse(ts, parse_subject_ref)
        {
            return Ok(Cost::PutCounters {
                kind,
                count,
                subject,
            });
        }
        ts.restore(pcp);
        if let Ok(subject) = try_parse(ts, parse_subject_ref)
            && let Ok((dest, _)) = try_parse(ts, crate::v2::filter::parse_zone_dest)
        {
            return Ok(Cost::PutZone { subject, dest });
        }
        return Err(ts.err("expected `counter(s) on <subj>` or zone move in put cost"));
    }

    // `Mill <N> card(s)` (including gerund `milling ...`)
    if ts.eat_word("mill") || ts.eat_word("milling") {
        let count = if let Some(n) = ts.next_number(true) {
            ValueExpr::Const(n)
        } else {
            parse_value_expr(ts)?
        };
        if ts.eat_word("card") || ts.eat_word("cards") {
            return Ok(Cost::Mill(count));
        }
        return Err(ts.err("expected `card(s)` after `mill` in cost"));
    }

    // `Reveal the player you chose` / `Reveal ~ from your hand` / `Reveal your hand` / `Reveal <N> <filter> from your hand` (including gerund `revealing ...`)
    if ts.eat_word("reveal") || ts.eat_word("revealing") {
        if ts.eat_phrase(&["the", "player", "you", "chose"]) {
            return Ok(Cost::RevealChosenPlayer);
        }
        if ts.eat_phrase(&["your", "hand"]) {
            return Ok(Cost::RevealFromHand {
                count: ValueExpr::Var(VarName::X),
                filter: ObjectFilter {
                    any_card: true,
                    ..Default::default()
                },
            });
        }
        if ts.eat_tilde() {
            let _ = ts.eat_phrase(&["from", "your", "hand"]);
            return Ok(Cost::RevealFromHand {
                count: ValueExpr::Const(1),
                filter: ObjectFilter {
                    any_card: true,
                    ..Default::default()
                },
            });
        }
        let count = if let Some(n) = ts.next_number(true) {
            ValueExpr::Const(n)
        } else if ts.eat_word("x") {
            ValueExpr::Var(VarName::X)
        } else {
            ValueExpr::Const(1)
        };
        let filter = parse_object_filter(ts)?;
        let _ = ts.eat_phrase(&["from", "your", "hand"]);
        return Ok(Cost::RevealFromHand { count, filter });
    }

    // `Choose a creature type` OR `Choose <keywords>` OR `Choose <subj1> [or <subj2>]`
    if ts.eat_word("choose") {
        if ts.eat_phrase(&["a", "creature", "type"]) {
            let flt = ObjectFilter {
                predicates: vec![FilterPredicate::OfChosenCreatureType],
                ..Default::default()
            };
            return Ok(Cost::ChooseObject(SubjectRef::Group(Box::new(flt))));
        }
        if let Ok((kws, is_or)) = try_parse(ts, parse_keyword_list) {
            let flt = ObjectFilter {
                required_keywords: kws.into_iter().map(|k| k.kind).collect(),
                keywords_match_any: is_or,
                ..Default::default()
            };
            return Ok(Cost::ChooseObject(SubjectRef::Group(Box::new(flt))));
        }
        let first = parse_subject_ref(ts)?;
        let cp = ts.checkpoint();
        if ts.eat_word("or")
            && let Ok(second) = try_parse(ts, parse_subject_ref)
        {
            return Ok(Cost::ChooseObject(SubjectRef::Compound(vec![
                first, second,
            ])));
        }
        ts.restore(cp);
        return Ok(Cost::ChooseObject(first));
    }

    Err(ts.err("expected cost atom"))
}
