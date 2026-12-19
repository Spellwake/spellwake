//! Strictly-typed [`Cost`] and cost-list parser for `v2`.

use crate::v2::filter::{
    parse_counter_kind, parse_filter_keyword_list, parse_object_filter, parse_subject_ref,
    parse_zone_ref,
};
use crate::v2::ir::{
    AnaphoraRef, CharacteristicKind, Cost, FilterFlags, FilterPredicate, ManaSymbol, ObjectFilter,
    PlayerRef, SubjectRef, TargetCount, ValueExpr, VarName,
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
    Ok(vec![parse_cost_or_alt(ts)?])
}

fn wrap_any_number_of_times(ts: &mut TokenStream<'_>, cost: Cost) -> Cost {
    if ts.eat_phrase(&["any", "number", "of", "times"]) {
        return Cost::PayCostAnyNumberOfTimes(Box::new(cost));
    }
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["up", "to"])
        && let Some(n) = ts.next_number(false)
        && n >= 1
        && ts.eat_any_word(&["times", "time"])
    {
        return Cost::PayCostUpToTimes {
            cost: Box::new(cost),
            max: u8::try_from(n).unwrap_or(u8::MAX),
        };
    }
    ts.restore(cp);
    cost
}

fn eat_die_sides(ts: &mut TokenStream<'_>) -> Option<u8> {
    let w = ts.peek_word()?;
    let low = w.to_ascii_lowercase();
    let rest = low.strip_prefix('d')?;
    let digits = rest.strip_suffix('s').unwrap_or(rest);
    let sides = digits.parse::<u8>().ok()?;
    if sides >= 2 {
        ts.next_word();
        Some(sides)
    } else {
        None
    }
}

fn try_parse_possessive_mana_cost_subject(ts: &mut TokenStream<'_>) -> Option<SubjectRef> {
    let cp = ts.checkpoint();
    let subj = if ts.eat_word("its") {
        Some(SubjectRef::Anaphora(AnaphoraRef::It))
    } else if ts.eat_tilde() && ts.eat_word("'s") {
        Some(SubjectRef::SelfObject)
    } else if ts.eat_phrase(&["enchanted", "creature's"]) {
        Some(SubjectRef::Anaphora(AnaphoraRef::EnchantedCreature))
    } else if ts.eat_phrase(&["enchanted", "permanent's"]) {
        Some(SubjectRef::Anaphora(AnaphoraRef::EnchantedPermanent))
    } else if ts.eat_phrase(&["equipped", "creature's"]) {
        Some(SubjectRef::Anaphora(AnaphoraRef::EquippedCreature))
    } else if ts.eat_phrase(&["that", "creature", "card's"]) || ts.eat_phrase(&["that", "card's"]) {
        Some(SubjectRef::Anaphora(AnaphoraRef::ThatCard))
    } else if ts.eat_phrase(&["that", "creature's"]) {
        Some(SubjectRef::Anaphora(AnaphoraRef::ThatCreature))
    } else if ts.eat_phrase(&["that", "permanent's"]) {
        Some(SubjectRef::Anaphora(AnaphoraRef::ThatPermanent))
    } else if ts.eat_phrase(&["that", "spell's"]) {
        Some(SubjectRef::Anaphora(AnaphoraRef::ThatSpell))
    } else if ts.eat_phrase(&["the", "exiled", "card's"])
        || ts.eat_phrase(&["that", "exiled", "card's"])
    {
        Some(SubjectRef::Anaphora(AnaphoraRef::TheExiledCard))
    } else if ts.eat_phrase(&["the", "chosen", "card's"])
        || ts.eat_phrase(&["the", "chosen", "creature's"])
        || ts.eat_phrase(&["the", "chosen", "permanent's"])
    {
        Some(SubjectRef::Anaphora(AnaphoraRef::ChosenObject))
    } else if ts.eat_word("enchanted")
        && let Some(w) = ts.peek_word()
        && let Some(stem) = w.strip_suffix("'s")
        && let Some(ct) = crate::vocab::lookup_card_type(&stem.to_ascii_lowercase())
    {
        ts.next_word();
        Some(SubjectRef::Group(Box::new(ObjectFilter {
            any_types: ct,
            flags: FilterFlags::ENCHANTED,
            ..Default::default()
        })))
    } else if ts.eat_word("target")
        && let Some(w) = ts.peek_word()
        && let Some(stem) = w.strip_suffix("'s")
        && let Some(ct) = crate::vocab::lookup_card_type(&stem.to_ascii_lowercase())
    {
        ts.next_word();
        Some(SubjectRef::TargetObject {
            filter: Box::new(ObjectFilter {
                any_types: ct,
                ..Default::default()
            }),
            count: TargetCount::Exact(1),
            another: false,
        })
    } else {
        None
    };
    if let Some(subject) = subj
        && ts.eat_phrase(&["mana", "cost"])
    {
        return Some(subject);
    }
    ts.restore(cp);
    None
}

fn try_eat_characteristic_kind(ts: &mut TokenStream<'_>) -> Option<CharacteristicKind> {
    const TABLE: &[(&[&str], CharacteristicKind)] = &[
        (
            &["a", "nonbasic", "land", "card", "name"],
            CharacteristicKind::NonbasicLandCardName,
        ),
        (
            &["a", "nonland", "card", "name"],
            CharacteristicKind::NonlandCardName,
        ),
        (
            &["an", "instant", "or", "sorcery", "card", "name"],
            CharacteristicKind::InstantOrSorceryCardName,
        ),
        (
            &["an", "artifact", "card", "name"],
            CharacteristicKind::ArtifactCardName,
        ),
        (
            &["an", "enchantment", "card", "name"],
            CharacteristicKind::EnchantmentCardName,
        ),
        (
            &["a", "land", "card", "name"],
            CharacteristicKind::LandCardName,
        ),
        (
            &["a", "creature", "card", "name"],
            CharacteristicKind::CreatureCardName,
        ),
        (&["a", "card", "name"], CharacteristicKind::CardName),
        (
            &["a", "basic", "land", "type"],
            CharacteristicKind::BasicLandType,
        ),
        (
            &["a", "nonbasic", "land", "type"],
            CharacteristicKind::NonbasicLandType,
        ),
        (
            &["two", "basic", "land", "types"],
            CharacteristicKind::BasicLandTypes(2),
        ),
        (&["a", "creature", "type"], CharacteristicKind::CreatureType),
        (
            &["a", "planeswalker", "type"],
            CharacteristicKind::PlaneswalkerType,
        ),
        (
            &["a", "permanent", "type"],
            CharacteristicKind::PermanentType,
        ),
        (&["a", "card", "type"], CharacteristicKind::CardType),
        (&["a", "land", "type"], CharacteristicKind::LandType),
        (&["a", "color", "word"], CharacteristicKind::ColorWord),
        (&["a", "color"], CharacteristicKind::Color),
        (&["a", "number"], CharacteristicKind::Number),
        (&["odd", "or", "even"], CharacteristicKind::OddOrEven),
        (&["even", "or", "odd"], CharacteristicKind::OddOrEven),
        (&["left", "or", "right"], CharacteristicKind::Direction),
    ];
    TABLE
        .iter()
        .find_map(|&(phrase, kind)| ts.eat_phrase(phrase).then_some(kind))
}

fn parse_cost_or_alt(ts: &mut TokenStream<'_>) -> PResult<Cost> {
    let first = parse_cost_atom_inner(ts)?;
    let cp = ts.checkpoint();
    if ts.eat_word("or")
        && let Ok(alt) = try_parse(ts, parse_cost_atom_inner)
    {
        return Ok(wrap_any_number_of_times(
            ts,
            Cost::Or(Box::new(first), Box::new(alt)),
        ));
    }
    ts.restore(cp);
    // 3+-way Oxford-comma disjunction: `a, b, or c`
    let mut extra = Vec::new();
    let mut saw_or = false;
    loop {
        let step_cp = ts.checkpoint();
        if ts.eat_comma() {
            if ts.eat_word("or") {
                if let Ok(last_alt) = try_parse(ts, parse_cost_atom_inner) {
                    extra.push(last_alt);
                    saw_or = true;
                    break;
                }
                ts.restore(step_cp);
                break;
            }
            if let Ok(next_alt) = try_parse(ts, parse_cost_atom_inner) {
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
            return Ok(wrap_any_number_of_times(
                ts,
                Cost::Or(Box::new(first), Box::new(acc)),
            ));
        }
    }
    ts.restore(cp);
    Ok(wrap_any_number_of_times(ts, first))
}

/// Parse one strictly-typed [`Cost`] atom (including optional trailing `any number of times`).
pub fn parse_cost_atom(ts: &mut TokenStream<'_>) -> PResult<Cost> {
    let cost = parse_cost_atom_inner(ts)?;
    Ok(wrap_any_number_of_times(ts, cost))
}

fn parse_cost_atom_inner(ts: &mut TokenStream<'_>) -> PResult<Cost> {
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
        if let Some(scale) = crate::v2::parser::opt(ts, crate::v2::value::parse_for_each_expr) {
            return Ok(Cost::ScaledMana { base: mana, scale });
        }
        return Ok(Cost::Mana(mana));
    }

    if ts.eat_phrase(&["skip", "your", "next", "turn"]) {
        return Ok(Cost::SkipNextTurn);
    }

    // `Pay <val> life` / `Pay {E}...` / `Pay <mana> [for each <expr>]` (including gerund `paying ...` after `by`)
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
        let mut acorn = 0i32;
        while matches!(
            ts.peek().map(|t| &t.kind),
            Some(TokenKind::Mana(ManaSymbol::Acorn))
        ) {
            ts.next_tok();
            acorn += 1;
        }
        if acorn > 0 {
            return Ok(Cost::PayAcorn(ValueExpr::Const(acorn)));
        }
        if let Some(mana) = ts.eat_mana_cost() {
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
        // `Pay <subject>'s mana cost [reduced by <mana>]`
        if let Some(subject) = try_parse_possessive_mana_cost_subject(ts) {
            let rcp = ts.checkpoint();
            let reduction = if ts.eat_phrase(&["reduced", "by"])
                && let Some(mc) = ts.eat_mana_cost()
            {
                Some(mc)
            } else {
                ts.restore(rcp);
                None
            };
            return Ok(Cost::PayObjectManaCost { subject, reduction });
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
        if matches!(
            ts.peek().map(|t| &t.kind),
            Some(TokenKind::Mana(ManaSymbol::Acorn))
        ) {
            ts.next_tok();
            return Ok(Cost::PayAcorn(amt));
        }
        return Err(ts.err("expected `life`, energy, acorn, or mana after `pay`"));
    }

    // `Behold [a/an | <N> | X] <flt>` (including gerund `beholding ...` after `by`)
    if ts.eat_word("behold") || ts.eat_word("beholding") {
        let count = if let Some(n) = ts.next_number(false) {
            Some(ValueExpr::Const(n))
        } else if ts.eat_word("x") {
            Some(ValueExpr::Var(VarName::X))
        } else {
            None
        };
        let filter = parse_object_filter(ts)?;
        return Ok(match count {
            Some(count) => Cost::BeholdCount { count, filter },
            None => Cost::Behold(filter),
        });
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
        if ts.eat_phrase(&["granting", "source"]) {
            return Ok(Cost::ExileGrantingSource);
        }
        if ts.eat_tilde() || ts.eat_word("it") {
            let from_zone = if ts.eat_word("from") {
                try_parse(ts, parse_zone_ref).ok()
            } else {
                None
            };
            if from_zone.is_some_and(|z| z.zone == crate::v2::ir::ZoneKind::Graveyard) {
                return Ok(Cost::ExileSelfFromGraveyard);
            }
            if from_zone.is_some_and(|z| z.zone == crate::v2::ir::ZoneKind::Hand) {
                return Ok(Cost::ExileSelfFromHand);
            }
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
            let m_count = if let Some(n) = ts.next_number(false) {
                ValueExpr::Const(n)
            } else if ts.eat_word("x") {
                ValueExpr::Var(VarName::X)
            } else {
                ValueExpr::Const(1)
            };
            if let Ok(filter) = try_parse(ts, parse_object_filter)
                && ts.eat_word("of")
                && let Ok(zone) = try_parse(ts, parse_zone_ref)
            {
                return Ok(Cost::ExileTopMatching {
                    zone,
                    filter,
                    count: m_count,
                });
            }
            ts.restore(t_cp);
            return Err(ts.err("expected `card(s) of <zone>` after `exile the top`"));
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
        let mut all = false;
        let count = if ts.eat_word("all") {
            let _ = ts.eat_word("the");
            all = true;
            ValueExpr::Const(0)
        } else if ts.eat_phrase(&["any", "number", "of"]) || ts.eat_phrase(&["one", "or", "more"]) {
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
            let from_among = ts.eat_word("among");
            let is_singular_article = !from_among
                && ts.peek_word().is_some_and(|w| {
                    w.eq_ignore_ascii_case("a")
                        || w.eq_ignore_ascii_case("an")
                        || w.eq_ignore_ascii_case("one")
                });
            let subject = if ts.eat_tilde() {
                None
            } else {
                let first = parse_subject_ref(ts)?;
                let first = match first {
                    SubjectRef::Group(flt) if is_singular_article => SubjectRef::Counted {
                        filter: flt,
                        count: crate::v2::ir::CountSpec {
                            count: ValueExpr::Const(1),
                            up_to: false,
                            any_number: false,
                        },
                    },
                    other => other,
                };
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
                all,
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
        if (ts.eat_tilde() || ts.eat_phrase(&["this", "card"]))
            && ts.eat_word("from")
            && let Ok(from_zone) = try_parse(ts, parse_zone_ref)
            && from_zone.zone == crate::v2::ir::ZoneKind::Graveyard
            && let Ok((dest, _)) = try_parse(ts, crate::v2::filter::parse_zone_dest)
        {
            return Ok(Cost::PutSelfFromGraveyard { dest });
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

    // `Roll a d<N>` / `Roll <N> d<M>` (including gerund `rolling ...`)
    {
        let rcp = ts.checkpoint();
        if ts.eat_word("roll") || ts.eat_word("rolling") {
            let count = if ts.eat_word("a") || ts.eat_word("an") {
                Some(1u8)
            } else {
                ts.next_number(false).and_then(|n| u8::try_from(n).ok())
            };
            if let Some(count) = count
                && count >= 1
                && let Some(sides) = eat_die_sides(ts)
            {
                return Ok(Cost::RollDie { sides, count });
            }
        }
        ts.restore(rcp);
    }

    // `Choose <characteristic>` OR `Choose <keywords>` OR `Choose <colors>` OR `Choose <letter-ranges>` OR `Choose <subj1> [or <subj2>]`
    if ts.eat_word("choose") || ts.eat_word("choosing") {
        // `choose A through M or N through Z` (`Main Event Horizon`)
        {
            let rcp = ts.checkpoint();
            let mut ranges = Vec::new();
            let mut pending_sep = None;
            loop {
                let item_cp = ts.checkpoint();
                if let Some(a_w) = ts.next_word()
                    && a_w.len() == 1
                    && a_w.bytes().all(|b| b.is_ascii_alphabetic())
                    && ts.eat_word("through")
                    && let Some(b_w) = ts.next_word()
                    && b_w.len() == 1
                    && b_w.bytes().all(|b| b.is_ascii_alphabetic())
                {
                    let a = a_w.as_bytes()[0].to_ascii_uppercase() as char;
                    let b = b_w.as_bytes()[0].to_ascii_uppercase() as char;
                    ranges.push((a, b));
                    let sep_cp = ts.checkpoint();
                    if ts.eat_word("or") {
                        pending_sep = Some(sep_cp);
                        continue;
                    }
                    ts.restore(sep_cp);
                    break;
                }
                ts.restore(item_cp);
                if let Some(sep_cp) = pending_sep {
                    ts.restore(sep_cp);
                }
                break;
            }
            if ranges.len() >= 2 {
                return Ok(Cost::ChooseLetterRange { ranges });
            }
            ts.restore(rcp);
        }
        if let Some(kind) = try_eat_characteristic_kind(ts) {
            return Ok(Cost::ChooseCharacteristic(kind));
        }
        if let Ok((kws, is_or)) = try_parse(ts, parse_filter_keyword_list)
            && (is_or || kws.len() == 1)
        {
            return Ok(Cost::ChooseKeyword(
                kws.into_iter().map(|k| k.kind).collect(),
            ));
        }
        {
            let col_cp = ts.checkpoint();
            let mut col_count = 0usize;
            let mut mask = crate::ast::ColorMask::EMPTY;
            while let Some(w) = ts.peek_word() {
                let Some(c) = crate::vocab::lookup_color(&w.to_ascii_lowercase()) else {
                    break;
                };
                ts.next_word();
                mask = mask.union(c);
                col_count += 1;
                let sep_cp = ts.checkpoint();
                let had_comma = ts.eat_comma();
                let had_or = ts.eat_word("or");
                let next_is_color = ts.peek_word().is_some_and(|nw| {
                    crate::vocab::lookup_color(&nw.to_ascii_lowercase()).is_some()
                });
                if (!had_comma && !had_or) || !next_is_color {
                    ts.restore(sep_cp);
                    break;
                }
            }
            let followed_by_noun = ts.peek_word().is_some_and(|w| {
                let low = w.to_ascii_lowercase();
                crate::vocab::lookup_card_type(&low).is_some()
                    || ts.vocab.lookup_subtype(&low).is_some()
                    || matches!(
                        low.as_str(),
                        "permanent"
                            | "permanents"
                            | "card"
                            | "cards"
                            | "spell"
                            | "spells"
                            | "source"
                            | "sources"
                            | "token"
                            | "tokens"
                            | "object"
                            | "objects"
                    )
            });
            if col_count >= 2 && !followed_by_noun {
                return Ok(Cost::ChooseColorFrom(mask));
            }
            ts.restore(col_cp);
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

    // `Uninstall a <N> from ~` (`Socketed Sprocketer`)
    {
        let ucp = ts.checkpoint();
        if ts.eat_phrase(&["uninstall", "a"])
            && let Some(n) = ts.next_number(false)
            && let Ok(value) = u8::try_from(n)
            && value > 0
            && ts.eat_word("from")
            && ts.eat_tilde()
        {
            return Ok(Cost::UninstallDieResult { value });
        }
        ts.restore(ucp);
    }

    // `Mark one of ~'s unmarked nodes` (`Gold Mine`)
    {
        let mcp = ts.checkpoint();
        if ts.eat_phrase(&["mark", "one", "of"])
            && ts.eat_tilde()
            && ts.eat_phrase(&["'s", "unmarked", "nodes"])
        {
            return Ok(Cost::MarkUnmarkedNodeOfSelf);
        }
        ts.restore(mcp);
    }

    // `Throw <subj> into the air at least <N> feet above your head [while seated]` (`Clay Pigeon`)
    {
        let tcp = ts.checkpoint();
        if ts.eat_word("throw")
            && let Ok(object) = try_parse(ts, parse_subject_ref)
            && ts.eat_phrase(&["into", "the", "air", "at", "least"])
            && let Some(n) = ts.next_number(false)
            && let Ok(min_height_feet) = u32::try_from(n)
            && ts.eat_any_word(&["feet", "foot"])
            && ts.eat_phrase(&["above", "your", "head"])
        {
            let while_seated = ts.eat_phrase(&["while", "seated"]);
            return Ok(Cost::ThrowIntoAir {
                object: Box::new(object),
                min_height_feet,
                while_seated,
            });
        }
        ts.restore(tcp);
    }

    // Vocal/spoken action cost (`Magic Word`, `Infernal Spawn of Evil`, `Moniker Mage`, `Bad Ass`, `I'm Rubber, You're Glue`)
    if let Some(spec) = parse_vocal_action_spec(ts) {
        return Ok(Cost::VocalAction(spec));
    }

    // `Gobble <val>` (`Pie-Eating Contest`)
    {
        let gcp = ts.checkpoint();
        if ts.eat_word("gobble")
            && let Ok(amount) = try_parse(ts, parse_value_expr)
        {
            return Ok(Cost::Gobble(amount));
        }
        ts.restore(gcp);
    }

    // Physical/social tabletop activation costs (`Collector Protector`, `Knight of the Hokey Pokey`,
    // `Mesa Chicken`, `Pietra, Crafter of Clowns`, `Urza's Contact Lenses`).
    if let Some(action) = parse_physical_cost_action(ts) {
        return Ok(Cost::PhysicalTabletopAction(action));
    }

    Err(ts.err("expected cost atom"))
}

fn parse_physical_cost_action(
    ts: &mut TokenStream<'_>,
) -> Option<crate::v2::ir::PhysicalCostAction> {
    use crate::v2::ir::PhysicalCostAction;
    let cp = ts.checkpoint();
    if ts.eat_word("give")
        && matches!(
            try_parse(ts, crate::v2::filter::parse_player_ref),
            Ok(crate::v2::ir::PlayerRef::AnyOpponent)
        )
        && eat_nonland_outside_card_owned(ts)
    {
        return Some(PhysicalCostAction::GiveOpponentNonlandOutsideCard);
    }
    ts.restore(cp);
    if ts.eat_phrase(&["do", "the", "hokey", "pokey"]) {
        return Some(PhysicalCostAction::DoTheHokeyPokey);
    }
    ts.restore(cp);
    if ts.eat_phrase(&["stand", "up"]) {
        return Some(PhysicalCostAction::StandUp);
    }
    ts.restore(cp);
    if ts.eat_phrase(&["flap", "your", "arms"]) {
        return Some(PhysicalCostAction::FlapYourArms);
    }
    ts.restore(cp);
    if ts.eat_phrase(&["cluck", "like", "a", "chicken"]) {
        return Some(PhysicalCostAction::CluckLikeAChicken);
    }
    ts.restore(cp);
    if ts.eat_phrase(&["tell", "a", "joke"]) && eat_untold_this_game_to_bystander(ts) {
        return Some(PhysicalCostAction::TellUniqueJokeToBystander);
    }
    ts.restore(cp);
    if ts.eat_phrase(&["clap", "your", "hands", "twice"]) {
        return Some(PhysicalCostAction::ClapHandsTwice);
    }
    ts.restore(cp);
    None
}

fn eat_nonland_outside_card_owned(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["a", "nonland", "card", "you", "own"])
        && ts.eat_phrase(&["from", "outside", "the", "game"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_untold_this_game_to_bystander(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["you", "haven't", "told", "this", "game"])
        && ts.eat_word("to")
        && (matches!(
            try_parse(ts, crate::v2::filter::parse_player_ref),
            Ok(crate::v2::ir::PlayerRef::PersonOutsideTheGame)
        ) || ts.eat_phrase(&["someone", "outside", "the", "game"]))
    {
        return true;
    }
    ts.restore(cp);
    false
}

/// Parse a structured vocal/spoken action shared by costs, effects, and `unless` clauses.
pub(crate) fn parse_vocal_action_spec(
    ts: &mut TokenStream<'_>,
) -> Option<crate::v2::ir::VocalActionSpec> {
    use crate::v2::ir::{PlayerRef, SubjectRef, VocalActionSpec, VocalManner};
    let cp = ts.checkpoint();

    if ts.eat_any_word(&["say", "says"]) {
        if let Some(phrase) = ts.next_quoted() {
            let manner = if ts.eat_word("quickly") {
                Some(VocalManner::Quickly)
            } else if ts.eat_phrase(&["in", "a", "robot", "voice"]) {
                Some(VocalManner::InARobotVoice)
            } else {
                None
            };
            return Some(VocalActionSpec::SayPhrase {
                phrase: phrase.to_string(),
                manner,
            });
        }
        if ts.eat_phrase(&["the", "chosen", "word"]) {
            return Some(VocalActionSpec::SayChosenWord { whispered: false });
        }
        if ts.eat_phrase(&["the", "chosen", "sentence"]) {
            return Some(VocalActionSpec::SayChosenSentence);
        }
        if ts.eat_phrase(&["its", "flavor", "text"]) {
            return Some(VocalActionSpec::SayFlavorText {
                subject: Box::new(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It)),
            });
        }
        if ts.eat_phrase(&["your", "middle", "name"]) {
            return Some(VocalActionSpec::SayMiddleName {
                of_player: PlayerRef::You,
            });
        }
        if ts.eat_phrase(&["an", "opponent's", "middle", "name"]) {
            return Some(VocalActionSpec::SayMiddleName {
                of_player: PlayerRef::AnyOpponent,
            });
        }
        ts.restore(cp);
        return None;
    }

    if ts.eat_any_word(&["whisper", "whispers"]) && ts.eat_phrase(&["the", "chosen", "word"]) {
        return Some(VocalActionSpec::SayChosenWord { whispered: true });
    }
    ts.restore(cp);

    if ts.eat_any_word(&["scream", "screams"])
        && let Some(phrase) = ts.next_quoted()
        && (ts.eat_phrase(&["at", "the", "top", "of", "your", "lungs"])
            || ts.eat_phrase(&["at", "the", "top", "of", "their", "lungs"]))
    {
        return Some(VocalActionSpec::ScreamPhrase {
            phrase: phrase.to_string(),
        });
    }
    ts.restore(cp);

    if ts.eat_any_word(&["growl", "growls"]) {
        return Some(VocalActionSpec::Growl);
    }
    ts.restore(cp);

    if ts.eat_any_word(&["apologize", "apologizes"]) {
        return Some(VocalActionSpec::Apologize);
    }
    ts.restore(cp);

    if ts.eat_any_word(&["compliment", "compliments"])
        && let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
    {
        let on_game_play = ts.eat_phrase(&["on", "their", "game", "play"]);
        return Some(VocalActionSpec::Compliment {
            player,
            on_game_play,
        });
    }
    ts.restore(cp);

    if ts.eat_any_word(&["insult", "insults"])
        && let Ok(subject) = try_parse(ts, crate::v2::filter::parse_subject_ref)
    {
        return Some(VocalActionSpec::Insult {
            subject: Box::new(subject),
        });
    }
    ts.restore(cp);

    None
}
