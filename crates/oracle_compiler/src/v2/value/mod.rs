//! Strictly-typed recursive [`ValueExpr`] parser for `v2`.

mod for_each;
use crate::ast::{
    CardTypeMask, ColorMask, CombatState, CompareOp, ControllerRelation, PlayerStatKind, Rounding,
    StatKind,
};
use crate::v2::filter::{
    parse_counter_kind, parse_keyword_list, parse_object_filter, parse_one_proper_card_name,
    parse_player_ref, parse_subject_ref, parse_zone_ref,
};
use crate::v2::ir::{
    AggregateOp, AnaphoraRef, ConditionExpr, CounterKind, FilterFlags, FilterPredicate, ManaSymbol,
    ObjectFilter, PlayerConditionKind, PlayerRef, PriorActionKind, SubjectRef, TargetCount,
    TurnEventKind, ValueExpr, VarName, ZoneKind, ZoneOwner, ZoneRef,
};
use crate::v2::lexer::TokenKind;
use crate::v2::parser::{PResult, TokenStream, try_parse};
pub use for_each::parse_for_each_expr;

fn eat_table<T: Copy>(ts: &mut TokenStream<'_>, table: &[(&[&str], T)]) -> Option<T> {
    table
        .iter()
        .find_map(|&(phrase, val)| ts.eat_phrase(phrase).then_some(val))
}

pub(super) fn eat_possessive_player(ts: &mut TokenStream<'_>) -> Option<PlayerRef> {
    const TABLE: &[(&[&str], PlayerRef)] = &[
        (&["your"], PlayerRef::You),
        (&["their"], PlayerRef::ThatPlayer),
        (&["the", "player's"], PlayerRef::ThatPlayer),
        (&["that", "player's"], PlayerRef::ThatPlayer),
        (&["that", "opponent's"], PlayerRef::ThatPlayer),
        (&["target", "player's"], PlayerRef::TargetPlayer),
        (&["target", "opponent's"], PlayerRef::TargetOpponent),
        (&["each", "player's"], PlayerRef::EachPlayer),
        (&["each", "opponent's"], PlayerRef::EachOpponent),
        (&["defending", "player's"], PlayerRef::DefendingPlayer),
        (&["its", "controller's"], PlayerRef::ItsController),
        (&["its", "owner's"], PlayerRef::ItsOwner),
        (&["a", "player's"], PlayerRef::AnyPlayer),
        (&["an", "opponent's"], PlayerRef::AnyOpponent),
    ];
    eat_table(ts, TABLE)
}

pub(super) fn parse_possessive_subject(ts: &mut TokenStream<'_>) -> Option<SubjectRef> {
    let cp = ts.checkpoint();
    if ts.eat_word("its") {
        return Some(SubjectRef::Anaphora(AnaphoraRef::It));
    }
    if ts.eat_tilde() && ts.eat_word("'s") {
        return Some(SubjectRef::SelfObject);
    }
    ts.restore(cp);
    const ANAPHORA_POSS: &[(&[&str], AnaphoraRef)] = &[
        (&["that", "spell's"], AnaphoraRef::ThatSpell),
        (&["this", "spell's"], AnaphoraRef::ThatSpell),
        (&["the", "spell's"], AnaphoraRef::ThatSpell),
        (&["that", "card's"], AnaphoraRef::ThatCard),
        (&["the", "card's"], AnaphoraRef::ThatCard),
        (&["that", "creature's"], AnaphoraRef::ThatCreature),
        (&["the", "creature's"], AnaphoraRef::ThatCreature),
        (&["that", "permanent's"], AnaphoraRef::ThatPermanent),
        (&["the", "permanent's"], AnaphoraRef::ThatPermanent),
        (&["the", "exiled", "card's"], AnaphoraRef::ExiledObject),
        (&["that", "exiled", "card's"], AnaphoraRef::ExiledObject),
        (&["the", "revealed", "card's"], AnaphoraRef::RevealedCard),
        (&["that", "revealed", "card's"], AnaphoraRef::RevealedCard),
        (
            &["the", "discarded", "card's"],
            AnaphoraRef::DiscardedObject,
        ),
        (
            &["the", "sacrificed", "creature's"],
            AnaphoraRef::SacrificedObject,
        ),
        (
            &["the", "sacrificed", "permanent's"],
            AnaphoraRef::SacrificedObject,
        ),
        (
            &["the", "destroyed", "creature's"],
            AnaphoraRef::DestroyedObject,
        ),
        (
            &["the", "destroyed", "permanent's"],
            AnaphoraRef::DestroyedObject,
        ),
        (&["enchanted", "creature's"], AnaphoraRef::EnchantedCreature),
        (
            &["enchanted", "permanent's"],
            AnaphoraRef::EnchantedPermanent,
        ),
        (&["equipped", "creature's"], AnaphoraRef::EquippedCreature),
        (&["the", "chosen", "card's"], AnaphoraRef::ThatObject),
        (&["the", "chosen", "creature's"], AnaphoraRef::ThatObject),
        (&["the", "chosen", "permanent's"], AnaphoraRef::ThatObject),
    ];
    if let Some(anaph) = eat_table(ts, ANAPHORA_POSS) {
        return Some(SubjectRef::Anaphora(anaph));
    }
    if ts.eat_word("target") {
        let nonland = ts.eat_word("nonland");
        let flt_opt = if ts.eat_word("permanent's") {
            Some(ObjectFilter {
                any_permanent: true,
                ..Default::default()
            })
        } else if ts.eat_word("creature's") {
            Some(ObjectFilter {
                any_types: CardTypeMask::CREATURE,
                ..Default::default()
            })
        } else if ts.eat_word("spell's") {
            Some(ObjectFilter {
                any_spell: true,
                ..Default::default()
            })
        } else if ts.eat_word("card's") {
            Some(ObjectFilter {
                any_card: true,
                ..Default::default()
            })
        } else if ts.eat_word("artifact's") {
            Some(ObjectFilter {
                any_types: CardTypeMask::ARTIFACT,
                ..Default::default()
            })
        } else if ts.eat_word("enchantment's") {
            Some(ObjectFilter {
                any_types: CardTypeMask::ENCHANTMENT,
                ..Default::default()
            })
        } else {
            None
        };
        if let Some(mut flt) = flt_opt {
            if nonland {
                flt.forbidden_types = CardTypeMask::LAND;
            }
            return Some(SubjectRef::TargetObject {
                filter: Box::new(flt),
                count: TargetCount::Exact(1),
                another: false,
            });
        }
    }
    ts.restore(cp);
    if let Ok(subj) = try_parse(ts, parse_subject_ref)
        && ts.eat_word("'s")
    {
        return Some(subj);
    }
    ts.restore(cp);
    None
}

pub(super) fn parse_color_chroma(ts: &mut TokenStream<'_>, symbol_word: &str) -> Option<ValueExpr> {
    let cp = ts.checkpoint();
    let w = ts.peek_word()?;
    let color = crate::vocab::lookup_color(&w.to_ascii_lowercase())?;
    ts.next_word();
    if !(ts.eat_word("mana") && ts.eat_word(symbol_word) && ts.eat_word("in")) {
        ts.restore(cp);
        return None;
    }
    let icp = ts.checkpoint();
    if ts.eat_phrase(&["the", "mana", "costs", "of"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
    {
        if flt.any_permanent
            && flt.controller == Some(ControllerRelation::You)
            && flt.zones.is_empty()
            && flt.predicates.is_empty()
            && flt.any_types.is_empty()
            && flt.forbidden_types.is_empty()
        {
            return Some(ValueExpr::Devotion(color));
        }
        if flt.any_card && flt.zones.len() == 1 {
            return Some(ValueExpr::ChromaInZone {
                color,
                filter: Box::new(flt),
            });
        }
        return Some(ValueExpr::ChromaInManaCost {
            color,
            subject: Box::new(SubjectRef::Group(Box::new(flt))),
        });
    }
    ts.restore(icp);
    if (ts.eat_phrase(&["the", "mana", "cost", "of"])
        || ts.eat_phrase(&["the", "mana", "costs", "of"]))
        && let Ok(subject) = try_parse(ts, parse_subject_ref)
    {
        return Some(ValueExpr::ChromaInManaCost {
            color,
            subject: Box::new(subject),
        });
    }
    ts.restore(icp);
    if let Some(subject) = if ts.eat_word("their") {
        Some(SubjectRef::Anaphora(AnaphoraRef::Them))
    } else if ts.eat_any_phrase(&[
        &["those", "cards'"],
        &["these", "cards'"],
        &["the", "revealed", "cards'"],
        &["the", "exiled", "cards'"],
        &["the", "discarded", "cards'"],
    ]) {
        Some(SubjectRef::Anaphora(AnaphoraRef::ThoseCards))
    } else if ts.eat_any_phrase(&[&["those", "creatures'"], &["those", "permanents'"]]) {
        Some(SubjectRef::Anaphora(AnaphoraRef::ThosePermanents))
    } else {
        parse_possessive_subject(ts)
    } {
        if ts.eat_any_phrase(&[&["mana", "cost"], &["mana", "costs"]]) {
            return Some(ValueExpr::ChromaInManaCost {
                color,
                subject: Box::new(subject),
            });
        }
        if ts.eat_any_phrase(&[&["activation", "cost"], &["activation", "costs"]]) {
            return Some(ValueExpr::ChromaInActivationCosts {
                color,
                subject: Box::new(subject),
            });
        }
    }
    ts.restore(cp);
    None
}

pub(super) fn parse_counters_put_this_turn(
    ts: &mut TokenStream<'_>,
    kind: CounterKind,
) -> Option<ValueExpr> {
    let cp = ts.checkpoint();
    let actor = eat_turn_event_actor(ts);
    if ts.eat_phrase(&["put", "on"]) {
        let _ = ts.eat_any_word(&["a", "an"]);
        if let Ok(mut flt) = try_parse(ts, parse_object_filter) {
            if ts.eat_phrase(&["under", "your", "control"]) {
                flt.controller = Some(ControllerRelation::You);
            } else if ts.eat_any_phrase(&[
                &["under", "their", "control"],
                &["under", "that", "player's", "control"],
            ]) {
                flt.controller = Some(ControllerRelation::ThatPlayer);
            } else if ts.eat_phrase(&["under", "an", "opponent's", "control"]) {
                flt.controller = Some(ControllerRelation::Opponent);
            } else if ts.eat_phrase(&["under", "your", "opponents'", "control"]) {
                flt.controller = Some(ControllerRelation::Opponents);
            }
            if ts.eat_phrase(&["this", "turn"]) {
                return Some(ValueExpr::CountersPutThisTurn {
                    player: actor,
                    kind,
                    filter: Box::new(flt),
                });
            }
        }
    }
    ts.restore(cp);
    None
}

pub(super) fn parse_ring_tempted_count(ts: &mut TokenStream<'_>, unit: &str) -> Option<ValueExpr> {
    let cp = ts.checkpoint();
    if ts.eat_word(unit) && ts.eat_phrase(&["the", "ring", "has", "tempted"]) {
        let player = if ts.eat_word("them") {
            Some(PlayerRef::ThatPlayer)
        } else {
            try_parse(ts, parse_player_ref).ok()
        };
        if let Some(player) = player {
            let _ = ts.eat_phrase(&["this", "game"]);
            return Some(ValueExpr::RingTemptedCount(player));
        }
    }
    ts.restore(cp);
    None
}

pub(super) fn parse_modes_chosen_count(ts: &mut TokenStream<'_>, unit: &str) -> Option<ValueExpr> {
    let cp = ts.checkpoint();
    if ts.eat_word(unit)
        && let Some(_actor) = eat_turn_event_actor(ts)
        && ts.eat_phrase(&["chose", "a", "mode", "for"])
    {
        let subj = if ts.eat_tilde() || ts.eat_phrase(&["this", "spell"]) {
            Some(SubjectRef::SelfObject)
        } else if ts.eat_phrase(&["that", "spell"]) {
            Some(SubjectRef::Anaphora(AnaphoraRef::ThatSpell))
        } else if ts.eat_word("it") {
            Some(SubjectRef::Anaphora(AnaphoraRef::It))
        } else {
            None
        };
        if let Some(subj) = subj {
            return Some(ValueExpr::ModesChosenCount(Box::new(subj)));
        }
    }
    ts.restore(cp);
    None
}

pub(super) fn parse_coins_heads_count(
    ts: &mut TokenStream<'_>,
    coin_word: &str,
) -> Option<ValueExpr> {
    let cp = ts.checkpoint();
    if ts.eat_word(coin_word) {
        let _ = ts.eat_phrase(&["flipped", "this", "way"]);
        if ts.eat_any_phrase(&[
            &["that", "came", "up", "heads"],
            &["that", "comes", "up", "heads"],
            &["that", "come", "up", "heads"],
        ]) {
            return Some(ValueExpr::CoinsHeadsCount);
        }
    }
    ts.restore(cp);
    None
}

pub(super) fn parse_votes_count(ts: &mut TokenStream<'_>, vote_word: &str) -> Option<ValueExpr> {
    let cp = ts.checkpoint();
    if ts.eat_word(vote_word)
        && let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_word("received")
    {
        return Some(ValueExpr::VotesCount {
            option_name: None,
            for_player: Some(player),
        });
    }
    ts.restore(cp);
    let mut label_words: Vec<&str> = Vec::new();
    while label_words.len() < 3 {
        let Some(w) = ts.peek_word() else {
            break;
        };
        let low = w.to_ascii_lowercase();
        if low == vote_word || low == "vote" || low == "votes" {
            break;
        }
        if low.ends_with("'s")
            || low.ends_with('\'')
            || matches!(
                low.as_str(),
                "who"
                    | "whose"
                    | "that"
                    | "didn't"
                    | "don't"
                    | "doesn't"
                    | "player"
                    | "players"
                    | "opponent"
                    | "opponents"
                    | "you"
                    | "they"
                    | "may"
                    | "can"
                    | "must"
                    | "additional"
                    | "extra"
                    | "total"
                    | "more"
                    | "fewer"
                    | "other"
                    | "another"
                    | "different"
                    | "your"
                    | "their"
                    | "its"
                    | "his"
                    | "her"
                    | "a"
                    | "an"
                    | "the"
                    | "this"
                    | "these"
                    | "those"
                    | "each"
                    | "every"
                    | "any"
                    | "all"
                    | "no"
                    | "not"
                    | "one"
                    | "two"
                    | "three"
                    | "four"
                    | "five"
                    | "x"
                    | "first"
                    | "second"
                    | "next"
                    | "last"
                    | "same"
                    | "single"
                    | "secret"
                    | "new"
                    | "most"
                    | "least"
                    | "fewest"
                    | "highest"
                    | "lowest"
                    | "greatest"
            )
        {
            ts.restore(cp);
            return None;
        }
        label_words.push(w);
        ts.next_word();
    }
    if !label_words.is_empty() && ts.eat_word(vote_word) {
        return Some(ValueExpr::VotesCount {
            option_name: Some(label_words.join(" ")),
            for_player: None,
        });
    }
    ts.restore(cp);
    None
}

pub(super) fn parse_mana_spent_on_x(
    ts: &mut TokenStream<'_>,
    sym: &ManaSymbol,
) -> Option<ValueExpr> {
    let cp = ts.checkpoint();
    if ts.eat_word("spent")
        && (ts.eat_word("on") || ts.eat_phrase(&["to", "pay", "for"]))
        && (ts.eat_word("x") || ts.next_mana() == Some(ManaSymbol::VariableX))
    {
        return Some(ValueExpr::ManaSymbolSpentOnX(sym.clone()));
    }
    ts.restore(cp);
    None
}

fn mana_symbol_to_color(sym: &ManaSymbol) -> Option<ColorMask> {
    match sym {
        ManaSymbol::White => Some(ColorMask::WHITE),
        ManaSymbol::Blue => Some(ColorMask::BLUE),
        ManaSymbol::Black => Some(ColorMask::BLACK),
        ManaSymbol::Red => Some(ColorMask::RED),
        ManaSymbol::Green => Some(ColorMask::GREEN),
        _ => None,
    }
}

pub(super) fn parse_mana_colors_spent_this_way(ts: &mut TokenStream<'_>) -> Option<ValueExpr> {
    let cp = ts.checkpoint();
    let first = ts.next_mana()?;
    let Some(mut mask) = mana_symbol_to_color(&first) else {
        ts.restore(cp);
        return None;
    };
    loop {
        let sep_cp = ts.checkpoint();
        let had_comma = ts.eat_comma();
        let had_or = ts.eat_any_word(&["or", "and/or"]);
        if (had_comma || had_or)
            && let Some(sym) = ts.next_mana()
            && let Some(c) = mana_symbol_to_color(&sym)
        {
            mask = mask.union(c);
            continue;
        }
        ts.restore(sep_cp);
        break;
    }
    if ts.eat_phrase(&["spent", "this", "way"]) {
        return Some(ValueExpr::ManaColorsSpentThisWay(mask));
    }
    ts.restore(cp);
    None
}

pub(super) fn parse_unspent_mana_count(ts: &mut TokenStream<'_>) -> Option<ValueExpr> {
    let cp = ts.checkpoint();
    if !ts.eat_word("unspent") {
        return None;
    }
    let color = if let Some(w) = ts.peek_word()
        && let Some(c) = crate::vocab::lookup_color(&w.to_ascii_lowercase())
    {
        ts.next_word();
        Some(c)
    } else {
        None
    };
    if ts.eat_word("mana") {
        let player = if ts.eat_phrase(&["you", "have"]) {
            Some(PlayerRef::You)
        } else if ts.eat_phrase(&["they", "have"]) || ts.eat_phrase(&["that", "player", "has"]) {
            Some(PlayerRef::ThatPlayer)
        } else {
            None
        };
        if let Some(player) = player {
            return Some(ValueExpr::UnspentManaCount { player, color });
        }
    }
    ts.restore(cp);
    None
}

pub(super) fn parse_times_attacked_this_turn(
    ts: &mut TokenStream<'_>,
    unit: &str,
) -> Option<ValueExpr> {
    let cp = ts.checkpoint();
    if ts.eat_word(unit)
        && let Ok(subj) = try_parse(ts, parse_subject_ref)
        && ts.eat_any_phrase(&[
            &["has", "attacked", "this", "turn"],
            &["have", "attacked", "this", "turn"],
            &["attacked", "this", "turn"],
        ])
    {
        return Some(ValueExpr::TimesAttackedThisTurn(Box::new(subj)));
    }
    ts.restore(cp);
    None
}

pub(super) fn parse_matching_chosen_colors(
    ts: &mut TokenStream<'_>,
    prefix: &[&str],
) -> Option<ValueExpr> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(prefix) {
        let subj = if ts.eat_tilde() || ts.eat_phrase(&["this", "spell"]) {
            Some(SubjectRef::SelfObject)
        } else if ts.eat_word("it") {
            Some(SubjectRef::Anaphora(AnaphoraRef::It))
        } else if ts.eat_word("they") {
            Some(SubjectRef::Anaphora(AnaphoraRef::Them))
        } else if ts.eat_phrase(&["that", "spell"]) {
            Some(SubjectRef::Anaphora(AnaphoraRef::ThatSpell))
        } else if ts.eat_phrase(&["that", "permanent"]) {
            Some(SubjectRef::Anaphora(AnaphoraRef::ThatPermanent))
        } else if ts.eat_phrase(&["that", "creature"]) {
            Some(SubjectRef::Anaphora(AnaphoraRef::ThatCreature))
        } else {
            None
        };
        if let Some(subj) = subj
            && ts.eat_any_word(&["is", "are"])
        {
            return Some(ValueExpr::MatchingChosenColorsCount(Box::new(subj)));
        }
    }
    ts.restore(cp);
    None
}

pub(super) fn parse_keyword_numeric_value(
    ts: &mut TokenStream<'_>,
    point_word: &str,
) -> Option<ValueExpr> {
    let cp = ts.checkpoint();
    if ts.eat_word(point_word)
        && ts.eat_word("of")
        && let Ok(kw) = try_parse(ts, crate::v2::keywords::parse_keyword_kind)
    {
        let subj = if ts.eat_tilde() {
            Some(SubjectRef::SelfObject)
        } else if ts.eat_word("it") {
            Some(SubjectRef::Anaphora(AnaphoraRef::It))
        } else if ts.eat_phrase(&["that", "creature"]) {
            Some(SubjectRef::Anaphora(AnaphoraRef::ThatCreature))
        } else if ts.eat_phrase(&["that", "permanent"]) {
            Some(SubjectRef::Anaphora(AnaphoraRef::ThatPermanent))
        } else if ts.eat_phrase(&["equipped", "creature"]) {
            Some(SubjectRef::Anaphora(AnaphoraRef::EquippedCreature))
        } else if ts.eat_phrase(&["enchanted", "creature"]) {
            Some(SubjectRef::Anaphora(AnaphoraRef::EnchantedCreature))
        } else {
            None
        };
        if let Some(subject) = subj
            && ts.eat_any_word(&["has", "have"])
        {
            return Some(ValueExpr::KeywordNumericValue {
                subject: Box::new(subject),
                keyword: kw,
            });
        }
    }
    ts.restore(cp);
    None
}

pub(super) fn parse_creatures_left_bf_this_turn(
    ts: &mut TokenStream<'_>,
    creature_word: &str,
) -> Option<ValueExpr> {
    let cp = ts.checkpoint();
    if ts.eat_word(creature_word)
        && ts.eat_phrase(&["that", "left", "the", "battlefield"])
        && ts.eat_word("under")
        && let Some(player) = eat_possessive_player(ts)
        && ts.eat_phrase(&["control", "this", "turn"])
    {
        return Some(ValueExpr::CreaturesLeftBattlefieldThisTurn(player));
    }
    ts.restore(cp);
    None
}

pub(super) fn eat_subtype_category_word(ts: &mut TokenStream<'_>) -> Option<Option<CardTypeMask>> {
    let w = ts.peek_word()?;
    let cat = match w.to_ascii_lowercase().as_str() {
        "planeswalker" => Some(CardTypeMask::PLANESWALKER),
        "creature" => Some(CardTypeMask::CREATURE),
        "land" => Some(CardTypeMask::LAND),
        "artifact" => Some(CardTypeMask::ARTIFACT),
        "enchantment" => Some(CardTypeMask::ENCHANTMENT),
        "battle" => Some(CardTypeMask::BATTLE),
        "spell" => Some(CardTypeMask::INSTANT.union(CardTypeMask::SORCERY)),
        "kindred" | "tribal" => Some(CardTypeMask::KINDRED),
        _ => return None,
    };
    ts.next_word();
    Some(cat)
}

pub(super) fn parse_distinct_counter_kinds(
    ts: &mut TokenStream<'_>,
    phrases: &[&[&str]],
) -> Option<ValueExpr> {
    let cp = ts.checkpoint();
    let _ = ts.eat_word("different");
    if ts.eat_any_phrase(phrases) {
        if let Ok(flt) = try_parse(ts, parse_object_filter) {
            return Some(ValueExpr::DistinctCounterKinds(Box::new(flt)));
        }
        if let Ok(subj) = try_parse(ts, parse_subject_ref) {
            return Some(ValueExpr::DistinctCounterKindsOfSubject(Box::new(subj)));
        }
    }
    ts.restore(cp);
    None
}

fn eat_under_opponents_control(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_any_phrase(&[
        &["under", "your", "opponents'", "control"],
        &["under", "opponents'", "control"],
        &["under", "an", "opponent's", "control"],
    ])
}

fn controller_to_player(ctrl: ControllerRelation) -> Option<PlayerRef> {
    match ctrl {
        ControllerRelation::You => Some(PlayerRef::You),
        ControllerRelation::ThatPlayer => Some(PlayerRef::ThatPlayer),
        ControllerRelation::Opponent => Some(PlayerRef::AnyOpponent),
        ControllerRelation::Opponents => Some(PlayerRef::EachOpponent),
        ControllerRelation::TargetPlayer => Some(PlayerRef::TargetPlayer),
        ControllerRelation::TargetOpponent => Some(PlayerRef::TargetOpponent),
        ControllerRelation::DefendingPlayer => Some(PlayerRef::DefendingPlayer),
        ControllerRelation::ActivePlayer => Some(PlayerRef::ActivePlayer),
        ControllerRelation::ItsController => Some(PlayerRef::ItsController),
        ControllerRelation::ChosenPlayer => Some(PlayerRef::ChosenPlayer),
        _ => None,
    }
}

pub(super) fn parse_times_descended(ts: &mut TokenStream<'_>, unit: &str) -> Option<ValueExpr> {
    let cp = ts.checkpoint();
    if ts.eat_word(unit)
        && let Some(player) = eat_turn_event_actor(ts)
        && ts.eat_phrase(&["descended", "this", "turn"])
    {
        return Some(ValueExpr::TimesDescendedThisTurn(player));
    }
    ts.restore(cp);
    None
}

pub(super) fn parse_cards_put_into_graveyard_this_turn(
    ts: &mut TokenStream<'_>,
    card_word: &str,
) -> Option<ValueExpr> {
    let cp = ts.checkpoint();
    if !ts.eat_word(card_word) {
        return None;
    }
    let _ = ts.eat_any_phrase(&[&["that", "were"], &["that", "was"]]);
    if !ts.eat_phrase(&["put", "into"]) {
        ts.restore(cp);
        return None;
    }
    let Ok(gy) = try_parse(ts, parse_zone_ref) else {
        ts.restore(cp);
        return None;
    };
    if gy.zone != ZoneKind::Graveyard {
        ts.restore(cp);
        return None;
    }
    let zone_owner = gy.owner;
    let mut from: Option<ZoneKind> = None;
    let mut second_from: Option<ZoneKind> = None;
    let mut exclude_from: Option<ZoneKind> = None;
    if ts.eat_word("from") {
        if ts.eat_word("anywhere") {
            let ecp = ts.checkpoint();
            if ts.eat_phrase(&["other", "than"])
                && let Ok(ex_zone) = try_parse(ts, parse_zone_ref)
            {
                exclude_from = Some(ex_zone.zone);
            } else {
                ts.restore(ecp);
            }
        } else if let Ok(src_zone) = try_parse(ts, parse_zone_ref) {
            from = Some(src_zone.zone);
            let ocp = ts.checkpoint();
            if ts.eat_word("or") {
                let _ = ts.eat_word("from");
                if let Ok(src_zone2) = try_parse(ts, parse_zone_ref) {
                    second_from = Some(src_zone2.zone);
                } else {
                    ts.restore(ocp);
                }
            }
        } else {
            ts.restore(cp);
            return None;
        }
    }
    if !ts.eat_phrase(&["this", "turn"]) {
        ts.restore(cp);
        return None;
    }
    let first = ValueExpr::CardsPutIntoGraveyardThisTurn {
        zone_owner,
        from,
        exclude_from,
    };
    if let Some(z2) = second_from {
        Some(ValueExpr::Add(
            Box::new(first),
            Box::new(ValueExpr::CardsPutIntoGraveyardThisTurn {
                zone_owner,
                from: Some(z2),
                exclude_from: None,
            }),
        ))
    } else {
        Some(first)
    }
}

pub(super) fn parse_counted_filter_value_tail(
    ts: &mut TokenStream<'_>,
    mut flt: ObjectFilter,
) -> Result<ValueExpr, Box<ObjectFilter>> {
    let cp = ts.checkpoint();
    if ts.eat_any_phrase(&[&["that", "were", "exiled"], &["that", "was", "exiled"]])
        && eat_under_opponents_control(ts)
        && ts.eat_phrase(&["this", "turn"])
    {
        return Ok(ValueExpr::ExiledUnderOpponentsControlThisTurn(Box::new(
            flt,
        )));
    }
    ts.restore(cp);
    if ts.eat_phrase(&["controlled", "by"]) {
        let opp_only = if ts.eat_any_phrase(&[&["the", "opponent"], &["an", "opponent"]]) {
            Some(true)
        } else if ts.eat_any_phrase(&[&["the", "player"], &["a", "player"]]) {
            Some(false)
        } else {
            None
        };
        if let Some(opponents_only) = opp_only
            && ts.eat_phrase(&["who", "controls", "the"])
        {
            if ts.eat_word("fewest") {
                return Ok(ValueExpr::MinPlayerCount {
                    filter: Box::new(flt),
                    opponents_only,
                });
            }
            if ts.eat_word("most") {
                return Ok(ValueExpr::MaxPlayerCount {
                    filter: Box::new(flt),
                    opponents_only,
                });
            }
        }
    }
    ts.restore(cp);
    // `<filter> <player> controls in excess of the number [of <filter>] you control`
    if ts.eat_phrase(&["in", "excess", "of", "the", "number"]) {
        let your_filter = if ts.eat_phrase(&["you", "control"]) {
            let mut yf = flt.clone();
            yf.controller = Some(ControllerRelation::You);
            Some(yf)
        } else if ts.eat_word("of")
            && let Ok(your_flt) = try_parse(ts, parse_object_filter)
            && your_flt.controller == Some(ControllerRelation::You)
        {
            Some(your_flt)
        } else {
            None
        };
        if let Some(your_flt) = your_filter {
            let player = flt
                .controller
                .take()
                .and_then(controller_to_player)
                .unwrap_or(PlayerRef::ThatPlayer);
            return Ok(ValueExpr::ExcessOverYourCount {
                player,
                filter: Box::new(flt),
                your_filter: Box::new(your_flt),
            });
        }
    }
    ts.restore(cp);
    // `<filter> (it | ~ | that spell) targets`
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
        if flt.is_empty() {
            return Ok(ValueExpr::TargetCount);
        }
        return Ok(ValueExpr::TargetsMatchingCount {
            spell: Box::new(spell),
            filter: Box::new(flt),
        });
    }
    ts.restore(cp);
    let is_bare_card_or_permanent = |f: &ObjectFilter| {
        let mut stripped = f.clone();
        stripped.any_card = false;
        stripped.any_permanent = false;
        (f.any_card || f.any_permanent) && stripped.is_empty()
    };
    // `<filter> [<player>] shuffled into <library> this way`
    let shuffler = eat_turn_event_actor(ts);
    if is_bare_card_or_permanent(&flt)
        && matches!(shuffler, None | Some(PlayerRef::You))
        && ts.eat_phrase(&["shuffled", "into"])
        && let Ok(zref) = try_parse(ts, parse_zone_ref)
        && zref.zone == ZoneKind::Library
        && matches!(
            zref.owner,
            ZoneOwner::Default
                | ZoneOwner::You
                | ZoneOwner::ItsOwner
                | ZoneOwner::TheirOwners
                | ZoneOwner::Any
        )
        && ts.eat_phrase(&["this", "way"])
    {
        return Ok(ValueExpr::PriorActionCount(
            PriorActionKind::ShuffledThisWay,
        ));
    }
    ts.restore(cp);
    // `<filter> <player> gained control of this way`
    if is_bare_card_or_permanent(&flt)
        && let Some(actor) = eat_turn_event_actor(ts)
        && actor == PlayerRef::You
        && ts.eat_phrase(&["gained", "control", "of", "this", "way"])
    {
        return Ok(ValueExpr::PriorActionCount(
            PriorActionKind::GainedControlThisWay,
        ));
    }
    ts.restore(cp);
    // `[<filter>] token(s) <player> [have/has] created this turn`
    if flt.token == Some(true)
        && let Some(player) = eat_turn_event_actor(ts)
        && ts.eat_phrase(&["created", "this", "turn"])
    {
        let bare_token = ObjectFilter {
            token: Some(true),
            ..Default::default()
        };
        let filter = if flt == bare_token {
            None
        } else {
            Some(Box::new(flt))
        };
        return Ok(ValueExpr::TokensCreatedThisTurn { player, filter });
    }
    ts.restore(cp);
    // `<filter> <player> [have/has] sacrificed this turn`
    if let Some(player) = eat_turn_event_actor(ts)
        && ts.eat_phrase(&["sacrificed", "this", "turn"])
    {
        return Ok(ValueExpr::PermanentsSacrificedThisTurn {
            player,
            filter: Box::new(flt),
        });
    }
    ts.restore(cp);
    if let Some(player) = eat_turn_event_actor(ts)
        && ts.eat_phrase(&["cast", "this", "turn"])
    {
        return Ok(ValueExpr::SpellsCastByPlayerThisTurn {
            player,
            filter: Box::new(flt),
        });
    }
    ts.restore(cp);
    Err(Box::new(flt))
}

fn parse_max_or_min_number_of(ts: &mut TokenStream<'_>, op: AggregateOp) -> Option<ValueExpr> {
    let cp = ts.checkpoint();
    if op == AggregateOp::Max && ts.eat_word("cards") {
        let ccp = ts.checkpoint();
        if let Some(PlayerRef::AnyOpponent) = eat_turn_event_actor(ts)
            && ts.eat_any_phrase(&[&["drawn", "this", "turn"], &["drew", "this", "turn"]])
        {
            return Some(ValueExpr::MaxOpponentEventThisTurn {
                event: TurnEventKind::CardDrawn,
            });
        }
        ts.restore(ccp);
        if let Ok(_player) = try_parse(ts, parse_player_ref)
            && ts.eat_phrase(&["discarded", "this", "way"])
        {
            return Some(ValueExpr::PriorActionCount(
                PriorActionKind::DiscardedThisWay,
            ));
        }
        ts.restore(cp);
    }
    if let Ok(mut flt) = try_parse(ts, parse_object_filter) {
        if op == AggregateOp::Max
            && ts.eat_any_phrase(&[
                &["that", "have", "a", "creature", "type", "in", "common"],
                &["that", "share", "a", "creature", "type"],
            ])
        {
            return Some(ValueExpr::MaxSharedCreatureTypeCount(Box::new(flt)));
        }
        let opp_only = if ts.eat_phrase(&["a", "player", "controls"]) {
            Some(false)
        } else if ts.eat_phrase(&["an", "opponent", "controls"]) {
            Some(true)
        } else if flt.controller == Some(ControllerRelation::Opponent) {
            flt.controller = None;
            Some(true)
        } else if flt.controller == Some(ControllerRelation::ThatPlayer) {
            flt.controller = None;
            Some(false)
        } else {
            None
        };
        if let Some(opponents_only) = opp_only {
            return Some(if op == AggregateOp::Max {
                ValueExpr::MaxPlayerCount {
                    filter: Box::new(flt),
                    opponents_only,
                }
            } else {
                ValueExpr::MinPlayerCount {
                    filter: Box::new(flt),
                    opponents_only,
                }
            });
        }
    }
    ts.restore(cp);
    None
}

fn eat_opponent_with_most_cards_in_hand(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_any_phrase(&[&["the", "opponent"], &["an", "opponent"]])
        && ts.eat_any_phrase(&[&["with", "the", "most"], &["who", "has", "the", "most"]])
        && ts.eat_any_phrase(&[&["cards", "in", "hand"], &["cards", "in", "their", "hand"]])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_opponent_with_most_life(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_any_phrase(&[&["an", "opponent"], &["the", "opponent"]])
        && ts.eat_any_phrase(&[&["with", "the"], &["who", "has", "the"]])
        && ts.eat_any_phrase(&[&["most", "life"], &["highest", "life", "total"]])
    {
        let _ = ts.eat_any_phrase(&[
            &["or", "tied", "for", "the", "most", "life"],
            &["or", "tied", "for", "most", "life"],
        ]);
        return true;
    }
    ts.restore(cp);
    false
}

pub(super) fn parse_commander_cast_count(
    ts: &mut TokenStream<'_>,
    unit: &str,
) -> Option<ValueExpr> {
    let cp = ts.checkpoint();
    if !ts.eat_word(unit) {
        ts.restore(cp);
        return None;
    }
    let icp = ts.checkpoint();
    if ts.eat_phrase(&["it's", "been", "cast"])
        && ts.eat_phrase(&["from", "the", "command", "zone", "this", "game"])
    {
        return Some(ValueExpr::CommanderCastCount(PlayerRef::You));
    }
    ts.restore(icp);
    if let Some(player) = eat_turn_event_actor(ts)
        && ts.eat_word("cast")
        && (ts.eat_tilde()
            || (ts.eat_any_word(&["your", "their", "a"]) && ts.eat_word("commander")))
        && ts.eat_phrase(&["from", "the", "command", "zone", "this", "game"])
    {
        return Some(ValueExpr::CommanderCastCount(player));
    }
    ts.restore(cp);
    None
}

fn parse_stat_word(ts: &mut TokenStream<'_>) -> Option<StatKind> {
    if ts.eat_any_phrase(&[&["mana", "value"], &["converted", "mana", "cost"]]) {
        Some(StatKind::ManaValue)
    } else if ts.eat_word("power") {
        Some(StatKind::Power)
    } else if ts.eat_word("toughness") {
        Some(StatKind::Toughness)
    } else {
        None
    }
}

fn obj_stat(subject: SubjectRef, stat: StatKind) -> ValueExpr {
    ValueExpr::ObjectStat {
        subject: Box::new(subject),
        stat,
    }
}

fn player_stat(player: PlayerRef, stat: PlayerStatKind) -> ValueExpr {
    ValueExpr::PlayerStat { player, stat }
}

fn turn_event(event: TurnEventKind, player: Option<PlayerRef>) -> ValueExpr {
    ValueExpr::EventCountThisTurn {
        event,
        player,
        exclude_first: false,
    }
}

fn eat_min_count_prefix(ts: &mut TokenStream<'_>) -> Option<u16> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["at", "least"])
        && let Some(n) = ts.next_number(false)
    {
        return Some(u16::try_from(n.max(1)).unwrap_or(1));
    }
    ts.restore(cp);
    if let Some(n) = ts.next_number(false)
        && ts.eat_phrase(&["or", "more"])
    {
        return Some(u16::try_from(n.max(1)).unwrap_or(1));
    }
    ts.restore(cp);
    if ts.eat_any_word(&["a", "an"]) {
        return Some(1);
    }
    ts.restore(cp);
    None
}

/// Parse the relative-clause predicate after `opponent(s) who ` or `player(s) who `.
pub(crate) fn parse_player_who_condition(ts: &mut TokenStream<'_>) -> PResult<ConditionExpr> {
    let p = PlayerRef::ThatPlayer;
    {
        let cp = ts.checkpoint();
        if ts.eat_any_word(&["controls", "control"]) {
            if ts.eat_phrase(&["at", "least"])
                && let Some(n) = ts.next_number(false)
                && ts.eat_word("more")
                && let Ok(flt) = try_parse(ts, parse_object_filter)
                && ts.eat_phrase(&["than", "you"])
            {
                let mut their_flt = flt.clone();
                their_flt.controller = Some(ControllerRelation::ThatPlayer);
                let mut your_flt = flt;
                your_flt.controller = Some(ControllerRelation::You);
                return Ok(ConditionExpr::Compare {
                    lhs: Box::new(ValueExpr::Count(Box::new(their_flt))),
                    op: CompareOp::Ge,
                    rhs: Box::new(ValueExpr::Add(
                        Box::new(ValueExpr::Count(Box::new(your_flt))),
                        Box::new(ValueExpr::Const(n)),
                    )),
                });
            }
            ts.restore(cp);
            if ts.eat_any_word(&["controls", "control"])
                && ts.eat_word("more")
                && let Ok(flt) = try_parse(ts, parse_object_filter)
                && ts.eat_phrase(&["than", "you"])
            {
                return Ok(ConditionExpr::ControlsMoreThan {
                    player: p,
                    other: PlayerRef::You,
                    filter: Box::new(flt),
                });
            }
            ts.restore(cp);
            if ts.eat_any_word(&["controls", "control"])
                && ts.eat_word("fewer")
                && let Ok(flt) = try_parse(ts, parse_object_filter)
                && ts.eat_phrase(&["than", "you"])
            {
                return Ok(ConditionExpr::ControlsMoreThan {
                    player: PlayerRef::You,
                    other: p,
                    filter: Box::new(flt),
                });
            }
            ts.restore(cp);
            if ts.eat_any_word(&["controls", "control"]) {
                let min_count = eat_min_count_prefix(ts).unwrap_or(1);
                let _ = ts.eat_phrase(&["of", "those"]);
                if let Ok(flt) = try_parse(ts, parse_object_filter) {
                    return Ok(ConditionExpr::Controls {
                        player: p,
                        filter: Box::new(flt),
                        min_count,
                    });
                }
            }
        }
        ts.restore(cp);
    }
    {
        let cp = ts.checkpoint();
        if ts.eat_any_word(&["has", "have"]) {
            if ts.eat_any_phrase(&[
                &["more", "cards", "in", "hand", "than", "you"],
                &["more", "cards", "in", "their", "hand", "than", "you"],
            ]) {
                return Ok(ConditionExpr::Compare {
                    lhs: Box::new(player_stat(p, PlayerStatKind::CardsInHand)),
                    op: CompareOp::Gt,
                    rhs: Box::new(player_stat(PlayerRef::You, PlayerStatKind::CardsInHand)),
                });
            }
            if ts.eat_any_phrase(&[
                &["fewer", "cards", "in", "hand", "than", "you"],
                &["fewer", "cards", "in", "their", "hand", "than", "you"],
            ]) {
                return Ok(ConditionExpr::Compare {
                    lhs: Box::new(player_stat(p, PlayerStatKind::CardsInHand)),
                    op: CompareOp::Lt,
                    rhs: Box::new(player_stat(PlayerRef::You, PlayerStatKind::CardsInHand)),
                });
            }
            if ts.eat_phrase(&["more", "life", "than", "you"]) {
                return Ok(ConditionExpr::Compare {
                    lhs: Box::new(player_stat(p, PlayerStatKind::LifeTotal)),
                    op: CompareOp::Gt,
                    rhs: Box::new(player_stat(PlayerRef::You, PlayerStatKind::LifeTotal)),
                });
            }
            if ts.eat_phrase(&["less", "life", "than", "you"]) {
                return Ok(ConditionExpr::Compare {
                    lhs: Box::new(player_stat(p, PlayerStatKind::LifeTotal)),
                    op: CompareOp::Lt,
                    rhs: Box::new(player_stat(PlayerRef::You, PlayerStatKind::LifeTotal)),
                });
            }
            {
                let fcp = ts.checkpoint();
                if let Some(n) = ts.next_number(false)
                    && ts.eat_word("or")
                {
                    let op = if ts.eat_any_word(&["fewer", "less"]) {
                        Some(CompareOp::Le)
                    } else if ts.eat_any_word(&["more", "greater"]) {
                        Some(CompareOp::Ge)
                    } else {
                        None
                    };
                    if let Some(op) = op {
                        if ts.eat_phrase(&["cards", "in"]) {
                            let _ = ts.eat_word("their");
                            if ts.eat_word("hand") {
                                return Ok(ConditionExpr::Compare {
                                    lhs: Box::new(player_stat(p, PlayerStatKind::CardsInHand)),
                                    op,
                                    rhs: Box::new(ValueExpr::Const(n)),
                                });
                            }
                        } else if ts.eat_word("life") {
                            return Ok(ConditionExpr::Compare {
                                lhs: Box::new(player_stat(p, PlayerStatKind::LifeTotal)),
                                op,
                                rhs: Box::new(ValueExpr::Const(n)),
                            });
                        }
                    }
                }
                ts.restore(fcp);
            }
            let min_count = eat_min_count_prefix(ts).unwrap_or(1);
            if let Ok(kind) = try_parse(ts, parse_counter_kind)
                && ts.eat_any_word(&["counters", "counter"])
            {
                let acp = ts.checkpoint();
                if !(ts.eat_phrase(&["as", "you", "cast"]) && ts.eat_tilde()) {
                    ts.restore(acp);
                }
                return Ok(ConditionExpr::PlayerHasCounters {
                    player: p,
                    kind,
                    min_count,
                });
            }
        }
        ts.restore(cp);
    }
    if ts.eat_any_phrase(&[&["is", "poisoned"], &["are", "poisoned"]]) {
        return Ok(ConditionExpr::PlayerCheck {
            player: p,
            kind: PlayerConditionKind::Poisoned,
        });
    }
    {
        let cp = ts.checkpoint();
        if ts.eat_word("drew") {
            let min_count = eat_min_count_prefix(ts).unwrap_or(1);
            if ts.eat_any_word(&["cards", "card"])
                && (ts.eat_phrase(&["this", "turn"]) || ts.eat_phrase(&["this", "way"]))
            {
                return Ok(ConditionExpr::PlayerTurnEvent {
                    player: p,
                    event: TurnEventKind::CardDrawn,
                    filter: None,
                    min_count,
                });
            }
        }
        ts.restore(cp);
    }
    {
        let cp = ts.checkpoint();
        let negated =
            ts.eat_phrase(&["didn't", "discard"]) || ts.eat_phrase(&["did", "not", "discard"]);
        if negated || ts.eat_word("discarded") {
            let min_count = eat_min_count_prefix(ts)
                .or_else(|| {
                    ts.next_number(false)
                        .and_then(|n| u16::try_from(n.max(1)).ok())
                })
                .unwrap_or(1);
            let bare_cp = ts.checkpoint();
            if ts.eat_any_word(&["cards", "card"]) && ts.eat_phrase(&["this", "turn"]) {
                let cond = ConditionExpr::PlayerTurnEvent {
                    player: p,
                    event: TurnEventKind::CardDiscarded,
                    filter: None,
                    min_count,
                };
                return Ok(if negated {
                    ConditionExpr::Not(Box::new(cond))
                } else {
                    cond
                });
            }
            ts.restore(bare_cp);
            if let Ok(flt) = try_parse(ts, parse_object_filter)
                && ts.eat_phrase(&["this", "turn"])
            {
                let cond = ConditionExpr::PlayerTurnEvent {
                    player: p,
                    event: TurnEventKind::CardDiscarded,
                    filter: Some(Box::new(flt)),
                    min_count,
                };
                return Ok(if negated {
                    ConditionExpr::Not(Box::new(cond))
                } else {
                    cond
                });
            }
        }
        ts.restore(cp);
    }
    {
        let cp = ts.checkpoint();
        if ts.eat_word("lost") {
            let min_count = eat_min_count_prefix(ts).unwrap_or(1);
            if ts.eat_phrase(&["life", "this", "turn"]) {
                return Ok(ConditionExpr::PlayerTurnEvent {
                    player: p,
                    event: TurnEventKind::LifeLost,
                    filter: None,
                    min_count,
                });
            }
        }
        ts.restore(cp);
    }
    {
        let cp = ts.checkpoint();
        if ts.eat_word("gained") {
            let min_count = eat_min_count_prefix(ts).unwrap_or(1);
            if ts.eat_phrase(&["life", "this", "turn"]) {
                return Ok(ConditionExpr::PlayerTurnEvent {
                    player: p,
                    event: TurnEventKind::LifeGained,
                    filter: None,
                    min_count,
                });
            }
        }
        ts.restore(cp);
    }
    {
        let cp = ts.checkpoint();
        if ts.eat_word("cast") {
            let min_count = eat_min_count_prefix(ts).unwrap_or(1);
            if let Ok(flt) = try_parse(ts, parse_object_filter)
                && ts.eat_phrase(&["this", "turn"])
            {
                return Ok(ConditionExpr::PlayerTurnEvent {
                    player: p,
                    event: TurnEventKind::SpellCast,
                    filter: Some(Box::new(flt)),
                    min_count,
                });
            }
        }
        ts.restore(cp);
    }
    {
        let cp = ts.checkpoint();
        if ts.eat_word("had") {
            let min_count = eat_min_count_prefix(ts).unwrap_or(1);
            if let Ok(flt) = try_parse(ts, parse_object_filter)
                && ts.eat_word("enter")
            {
                let _ = ts.eat_phrase(&["the", "battlefield"]);
                let _ = ts.eat_phrase(&["under", "their", "control"]);
                if ts.eat_phrase(&["this", "turn"]) {
                    return Ok(ConditionExpr::PermanentEnteredThisTurn {
                        filter: Box::new(flt),
                        controller: p,
                        min_count,
                    });
                }
            }
        }
        ts.restore(cp);
    }
    {
        let cp = ts.checkpoint();
        if ts.eat_any_phrase(&[&["was", "dealt"], &["were", "dealt"]]) {
            let combat_only = ts.eat_word("combat");
            if ts.eat_word("damage") {
                if ts.eat_word("by") && try_parse(ts, parse_subject_ref).is_ok() {
                    let ocp = ts.checkpoint();
                    if ts.eat_word("or") && try_parse(ts, parse_subject_ref).is_err() {
                        ts.restore(ocp);
                    }
                }
                if ts.eat_phrase(&["this", "turn"]) {
                    return Ok(ConditionExpr::PlayerCheck {
                        player: p,
                        kind: PlayerConditionKind::DealtDamageThisTurn { combat_only },
                    });
                }
            }
        }
        ts.restore(cp);
    }
    {
        let cp = ts.checkpoint();
        if ts.eat_word("controlled") {
            let _ = ts.eat_any_word(&["a", "an"]);
            if let Ok(mut flt) = try_parse(ts, parse_object_filter) {
                flt.controller = Some(ControllerRelation::ThatPlayer);
                if ts.eat_phrase(&["returned", "this", "way"]) {
                    return Ok(ConditionExpr::PriorActionMatched {
                        action: PriorActionKind::ReturnedThisWay,
                        filter: Box::new(flt),
                    });
                }
                if let Some(action) = flt.predicates.iter().find_map(|pred| match pred {
                    FilterPredicate::AffectedByPriorAction(kind) => Some(*kind),
                    _ => None,
                }) {
                    return Ok(ConditionExpr::PriorActionMatched {
                        action,
                        filter: Box::new(flt),
                    });
                }
            }
        }
        ts.restore(cp);
    }
    {
        let cp = ts.checkpoint();
        if ts.eat_any_word(&["searches", "searched"])
            && ts.eat_word("a")
            && ts.eat_word("library")
            && ts.eat_phrase(&["this", "way"])
        {
            return Ok(ConditionExpr::EventCheck(
                crate::v2::ir::EventCheckKind::PriorObjectEvent(PriorActionKind::SearchedThisWay),
            ));
        }
        ts.restore(cp);
    }
    {
        let cp = ts.checkpoint();
        if ts.eat_word("copied")
            && ts.eat_any_word(&["the", "that"])
            && ts.eat_word("spell")
            && ts.eat_phrase(&["this", "way"])
        {
            return Ok(ConditionExpr::EventCheck(
                crate::v2::ir::EventCheckKind::PriorObjectEvent(PriorActionKind::ThatMany),
            ));
        }
        ts.restore(cp);
    }
    {
        let cp = ts.checkpoint();
        if ts.eat_word("investigated") && ts.eat_phrase(&["this", "way"]) {
            return Ok(ConditionExpr::EventCheck(
                crate::v2::ir::EventCheckKind::PriorObjectEvent(PriorActionKind::ThatMany),
            ));
        }
        ts.restore(cp);
    }
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["voted", "for", "a", "choice", "you"]) {
            let pred = if ts.eat_phrase(&["voted", "for"]) {
                Some(FilterPredicate::VotedSameChoiceAsYou)
            } else if ts.eat_phrase(&["didn't", "vote", "for"])
                || ts.eat_phrase(&["did", "not", "vote", "for"])
            {
                Some(FilterPredicate::VotedDifferentChoiceFromYou)
            } else {
                None
            };
            if let Some(pred) = pred {
                return Ok(ConditionExpr::SubjectMatches {
                    subject: Box::new(SubjectRef::Player(p)),
                    filter: Box::new(ObjectFilter {
                        predicates: vec![pred],
                        ..Default::default()
                    }),
                });
            }
        }
        ts.restore(cp);
    }
    Err(ts.err("expected player condition after `who`"))
}

fn eat_cmp_op_prefix(ts: &mut TokenStream<'_>) -> Option<CompareOp> {
    const TABLE: &[(&[&str], CompareOp)] = &[
        (&["greater", "than", "or", "equal", "to"], CompareOp::Ge),
        (&["less", "than", "or", "equal", "to"], CompareOp::Le),
        (&["greater", "than"], CompareOp::Gt),
        (&["more", "than"], CompareOp::Gt),
        (&["less", "than"], CompareOp::Lt),
        (&["at", "least"], CompareOp::Ge),
        (&["at", "most"], CompareOp::Le),
        (&["equal", "to"], CompareOp::Eq),
    ];
    eat_table(ts, TABLE)
}

/// Parse the relative-clause predicate after `(opponent|player)(s) whose `.
pub(super) fn parse_player_whose_condition(ts: &mut TokenStream<'_>) -> PResult<ConditionExpr> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["life", "total", "is"]) {
        let half_cp = ts.checkpoint();
        if let Some(op) = eat_cmp_op_prefix(ts) {
            if matches!(op, CompareOp::Le | CompareOp::Lt) {
                let h_cp = ts.checkpoint();
                if ts.eat_word("half") {
                    let _ = ts.eat_word("of");
                    if let Some(_player) = eat_possessive_player(ts)
                        && ts.eat_phrase(&["starting", "life", "total"])
                    {
                        let kind = if op == CompareOp::Le {
                            PlayerConditionKind::LifeAtMostHalfStarting
                        } else {
                            PlayerConditionKind::LifeLessThanHalfStarting
                        };
                        return Ok(ConditionExpr::PlayerCheck {
                            player: PlayerRef::ThatPlayer,
                            kind,
                        });
                    }
                }
                ts.restore(h_cp);
            }
            if let Ok(rhs) = try_parse(ts, parse_value_expr) {
                return Ok(ConditionExpr::Compare {
                    lhs: Box::new(player_stat(
                        PlayerRef::ThatPlayer,
                        PlayerStatKind::LifeTotal,
                    )),
                    op,
                    rhs: Box::new(rhs),
                });
            }
        }
        ts.restore(half_cp);
        if let Ok(rhs) = try_parse(ts, parse_value_expr) {
            let op = if ts.eat_phrase(&["or", "less"]) || ts.eat_phrase(&["or", "fewer"]) {
                CompareOp::Le
            } else if ts.eat_phrase(&["or", "greater"]) || ts.eat_phrase(&["or", "more"]) {
                CompareOp::Ge
            } else {
                CompareOp::Eq
            };
            return Ok(ConditionExpr::Compare {
                lhs: Box::new(player_stat(
                    PlayerRef::ThatPlayer,
                    PlayerStatKind::LifeTotal,
                )),
                op,
                rhs: Box::new(rhs),
            });
        }
    }
    ts.restore(cp);
    Err(ts.err("expected player condition after `whose`"))
}

/// Parse the predicate after `graveyard(s) with ` into a per-player condition.
pub(super) fn parse_graveyard_with_condition(ts: &mut TokenStream<'_>) -> PResult<ConditionExpr> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["no", "cards"]) {
        let _ = ts.eat_any_phrase(&[&["in", "it"], &["in", "them"]]);
        return Ok(ConditionExpr::Compare {
            lhs: Box::new(player_stat(
                PlayerRef::ThatPlayer,
                PlayerStatKind::CardsInGraveyard,
            )),
            op: CompareOp::Eq,
            rhs: Box::new(ValueExpr::Const(0)),
        });
    }
    if ts.eat_phrase(&["at", "least"])
        && let Some(n) = ts.next_number(false)
        && ts.eat_any_word(&["cards", "card"])
    {
        let _ = ts.eat_any_phrase(&[&["in", "it"], &["in", "them"]]);
        return Ok(ConditionExpr::Compare {
            lhs: Box::new(player_stat(
                PlayerRef::ThatPlayer,
                PlayerStatKind::CardsInGraveyard,
            )),
            op: CompareOp::Ge,
            rhs: Box::new(ValueExpr::Const(n)),
        });
    }
    ts.restore(cp);
    if ts.eat_phrase(&["at", "most"])
        && let Some(n) = ts.next_number(false)
        && ts.eat_any_word(&["cards", "card"])
    {
        let _ = ts.eat_any_phrase(&[&["in", "it"], &["in", "them"]]);
        return Ok(ConditionExpr::Compare {
            lhs: Box::new(player_stat(
                PlayerRef::ThatPlayer,
                PlayerStatKind::CardsInGraveyard,
            )),
            op: CompareOp::Le,
            rhs: Box::new(ValueExpr::Const(n)),
        });
    }
    ts.restore(cp);
    if let Some(n) = ts.next_number(false)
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
            && ts.eat_any_word(&["cards", "card"])
        {
            let _ = ts.eat_any_phrase(&[&["in", "it"], &["in", "them"]]);
            return Ok(ConditionExpr::Compare {
                lhs: Box::new(player_stat(
                    PlayerRef::ThatPlayer,
                    PlayerStatKind::CardsInGraveyard,
                )),
                op,
                rhs: Box::new(ValueExpr::Const(n)),
            });
        }
    }
    ts.restore(cp);
    if ts.eat_any_word(&["a", "an"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
    {
        let _ = ts.eat_any_phrase(&[&["in", "it"], &["in", "them"]]);
        return Ok(ConditionExpr::ZoneHasCount {
            filter: Box::new(flt),
            zone: ZoneRef {
                zone: ZoneKind::Graveyard,
                owner: ZoneOwner::ThatPlayer,
            },
            min_count: 1,
        });
    }
    ts.restore(cp);
    Err(ts.err("expected graveyard condition after `with`"))
}

fn parse_proper_card_name(ts: &mut TokenStream<'_>) -> Option<String> {
    const CONNECTORS: &[&str] = &[
        "of", "the", "in", "and", "to", "from", "for", "on", "at", "by", "with", "a", "an",
        "against",
    ];
    let mut parts: Vec<&str> = Vec::new();
    while let Some(w) = ts.peek_word() {
        let starts_upper = w.chars().next().is_some_and(char::is_uppercase);
        if starts_upper {
            parts.push(w);
            ts.next_word();
            continue;
        }
        if !parts.is_empty()
            && CONNECTORS.iter().any(|c| w.eq_ignore_ascii_case(c))
            && matches!(
                ts.peek_n(1).map(|t| &t.kind),
                Some(TokenKind::Word(next))
                    if next.chars().next().is_some_and(char::is_uppercase)
            )
        {
            parts.push(w);
            ts.next_word();
            continue;
        }
        break;
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" "))
    }
}

fn parse_that_are_branch(ts: &mut TokenStream<'_>) -> Option<ObjectFilter> {
    let cp = ts.checkpoint();
    if ts.eat_any_phrase(&[&["have", "an", "adventure"], &["has", "an", "adventure"]]) {
        return Some(ObjectFilter {
            flags: FilterFlags::HAS_ADVENTURE,
            ..Default::default()
        });
    }
    let _ = ts.eat_any_word(&["are", "is"]);
    if ts.eat_word("named") {
        if ts.eat_tilde() {
            return Some(ObjectFilter {
                predicates: vec![FilterPredicate::NamedSelf],
                ..Default::default()
            });
        }
        if let Some(name) = parse_proper_card_name(ts) {
            return Some(ObjectFilter {
                predicates: vec![FilterPredicate::Named(name)],
                ..Default::default()
            });
        }
        ts.restore(cp);
        return None;
    }
    if let Some(w) = ts.peek_word() {
        let low = w.to_ascii_lowercase();
        if let Some(ct) = crate::vocab::lookup_card_type(&low) {
            ts.next_word();
            let _ = ts.eat_any_word(&["cards", "card"]);
            return Some(ObjectFilter {
                any_types: ct,
                ..Default::default()
            });
        }
        let subtype = ts
            .vocab
            .lookup_subtype(&low)
            .or_else(|| {
                low.strip_suffix('s')
                    .and_then(|s| ts.vocab.lookup_subtype(s))
            })
            .or_else(|| {
                low.strip_suffix("es")
                    .and_then(|s| ts.vocab.lookup_subtype(s))
            })
            .map(str::to_string);
        if let Some(sub) = subtype {
            ts.next_word();
            let _ = ts.eat_any_word(&["cards", "card"]);
            return Some(ObjectFilter {
                subtypes: vec![sub],
                ..Default::default()
            });
        }
    }
    ts.restore(cp);
    None
}

/// Consume a trailing disjunctive relative clause on a counted filter:
/// `that are instant cards, [are] sorcery cards, and/or have an Adventure`
/// or `that are Oozes or are named <Name>` — including when `parse_object_filter`
/// already consumed the leading `that are <type/subtype>` branch.
pub(super) fn eat_that_are_disjunction(ts: &mut TokenStream<'_>, flt: &mut ObjectFilter) {
    let cp = ts.checkpoint();
    if ts.eat_word("that") {
        let Some(first) = parse_that_are_branch(ts) else {
            ts.restore(cp);
            return;
        };
        let mut branches = vec![first];
        loop {
            let sep_cp = ts.checkpoint();
            let had_comma = ts.eat_comma();
            let had_conj = ts.eat_any_word(&["or", "and/or"]);
            if !(had_comma || had_conj) {
                break;
            }
            if let Some(next_branch) = parse_that_are_branch(ts) {
                branches.push(next_branch);
            } else {
                ts.restore(sep_cp);
                break;
            }
        }
        flt.predicates.push(FilterPredicate::AnyOf(branches));
        return;
    }

    // Continuation when `parse_object_filter` already consumed `that are <type/subtype>`
    // (leaving e.g. `cards, [are] sorcery cards, and/or have an Adventure` or `or are named <Name>`).
    let has_extracted_branch =
        !flt.any_types.is_empty() || !flt.all_types.is_empty() || !flt.subtypes.is_empty();
    if !has_extracted_branch {
        return;
    }
    if !flt.any_types.is_empty() || !flt.all_types.is_empty() {
        let _ = ts.eat_any_word(&["cards", "card"]);
    }
    let mut extra_branches = Vec::new();
    loop {
        let sep_cp = ts.checkpoint();
        let had_comma = ts.eat_comma();
        let had_conj = ts.eat_any_word(&["or", "and/or"]);
        if !(had_comma || had_conj) {
            break;
        }
        if let Some(next_branch) = parse_that_are_branch(ts) {
            extra_branches.push(next_branch);
        } else {
            ts.restore(sep_cp);
            break;
        }
    }
    if extra_branches.is_empty() {
        ts.restore(cp);
        return;
    }
    let extras_are_subtypes_or_names = extra_branches.iter().all(|b| {
        b.any_types.is_empty()
            && b.all_types.is_empty()
            && (!b.subtypes.is_empty()
                || b.predicates
                    .iter()
                    .any(|p| matches!(p, FilterPredicate::Named(_) | FilterPredicate::NamedSelf)))
    });
    let first_branch = if !flt.subtypes.is_empty() && extras_are_subtypes_or_names {
        let subtypes_match_any = flt.subtypes_match_any;
        flt.subtypes_match_any = false;
        ObjectFilter {
            subtypes: std::mem::take(&mut flt.subtypes),
            subtypes_match_any,
            ..Default::default()
        }
    } else {
        let first = ObjectFilter {
            all_types: flt.all_types,
            any_types: flt.any_types,
            subtypes: std::mem::take(&mut flt.subtypes),
            subtypes_match_any: flt.subtypes_match_any,
            ..Default::default()
        };
        flt.all_types = CardTypeMask::EMPTY;
        flt.any_types = CardTypeMask::EMPTY;
        flt.subtypes_match_any = false;
        first
    };
    let mut branches = Vec::with_capacity(1 + extra_branches.len());
    branches.push(first_branch);
    branches.extend(extra_branches);
    flt.predicates.push(FilterPredicate::AnyOf(branches));
}

/// Consume trailing relative/turn/prior-action clauses on a counted [`ObjectFilter`]
/// shared by `the number of <flt>` and `for each <flt>`.
pub(super) fn eat_counted_filter_tails(ts: &mut TokenStream<'_>, flt: &mut ObjectFilter) {
    eat_that_are_disjunction(ts, flt);
    if ts.eat_phrase(&["attacking", "them"]) {
        flt.combat = Some(CombatState::Attacking);
        flt.predicates.push(FilterPredicate::AttackedPlayerThisTurn(
            PlayerRef::ThatPlayer,
        ));
    }
    if ts.eat_any_phrase(&[
        &[
            "that",
            "entered",
            "the",
            "battlefield",
            "under",
            "your",
            "control",
            "this",
            "turn",
        ],
        &[
            "that", "entered", "under", "your", "control", "this", "turn",
        ],
    ]) {
        flt.flags = flt.flags.union(FilterFlags::ENTERED_THIS_TURN);
        flt.controller = Some(ControllerRelation::You);
    }
    if ts.eat_phrase(&["that", "died", "under", "your", "control", "this", "turn"]) {
        flt.flags = flt.flags.union(FilterFlags::DIED_THIS_TURN);
        flt.controller = Some(ControllerRelation::You);
    } else if ts.eat_phrase(&["that", "died", "this", "turn"]) {
        flt.flags = flt.flags.union(FilterFlags::DIED_THIS_TURN);
    }
    if ts.eat_phrase(&["countered", "this", "way"]) {
        flt.predicates.push(FilterPredicate::AffectedByPriorAction(
            PriorActionKind::CounteredThisWay,
        ));
    }
    if ts.eat_phrase(&["goaded", "this", "way"])
        || (flt.flags.contains(FilterFlags::GOADED) && ts.eat_phrase(&["this", "way"]))
    {
        flt.flags = flt.flags.union(FilterFlags::GOADED);
        flt.predicates.push(FilterPredicate::AffectedByPriorAction(
            PriorActionKind::GoadedThisWay,
        ));
    }
    if ts.eat_any_phrase(&[
        &["that", "phased", "out", "this", "way"],
        &["phased", "out", "this", "way"],
    ]) {
        flt.predicates.push(FilterPredicate::AffectedByPriorAction(
            PriorActionKind::PhasedOutThisWay,
        ));
    }
    {
        let hcp = ts.checkpoint();
        let actor = eat_turn_event_actor(ts);
        if ts.eat_phrase(&["put", "into"])
            && let Ok(zref) = try_parse(ts, parse_zone_ref)
            && zref.zone == ZoneKind::Hand
            && ts.eat_phrase(&["this", "way"])
        {
            flt.zones.push(zref);
            flt.predicates
                .push(FilterPredicate::PutIntoHandThisWay { actor });
        } else {
            ts.restore(hcp);
        }
    }
}

/// Parse `<player> [have/has]` before a past-participle turn-event verb (`drawn`, `discarded`, `cast`).
pub(super) fn eat_turn_event_actor(ts: &mut TokenStream<'_>) -> Option<PlayerRef> {
    let cp = ts.checkpoint();
    if ts.eat_word("you've") || ts.eat_phrase(&["you", "have"]) || ts.eat_word("you") {
        return Some(PlayerRef::You);
    }
    if ts.eat_word("they've")
        || ts.eat_phrase(&["they", "have"])
        || ts.eat_word("they")
        || ts.eat_phrase(&["that", "player", "has"])
        || ts.eat_phrase(&["that", "player"])
    {
        return Some(PlayerRef::ThatPlayer);
    }
    if ts.eat_phrase(&["a", "player", "has"]) {
        return Some(PlayerRef::AnyPlayer);
    }
    if ts.eat_phrase(&["an", "opponent", "has"]) || ts.eat_phrase(&["an", "opponent"]) {
        return Some(PlayerRef::AnyOpponent);
    }
    if let Ok(player) = try_parse(ts, parse_player_ref) {
        let _ = ts.eat_any_word(&["have", "has"]);
        return Some(player);
    }
    ts.restore(cp);
    None
}

/// Parse `among lands <player> control(s)` for Domain count expressions.
pub(super) fn eat_domain_lands_player(ts: &mut TokenStream<'_>) -> Option<PlayerRef> {
    const TABLE: &[(&[&str], PlayerRef)] = &[
        (&["among", "lands", "you", "control"], PlayerRef::You),
        (
            &["among", "lands", "they", "control"],
            PlayerRef::ThatPlayer,
        ),
        (
            &["among", "lands", "that", "player", "controls"],
            PlayerRef::ThatPlayer,
        ),
        (
            &["among", "lands", "target", "player", "controls"],
            PlayerRef::TargetPlayer,
        ),
        (
            &["among", "lands", "target", "opponent", "controls"],
            PlayerRef::TargetOpponent,
        ),
        (
            &["among", "lands", "defending", "player", "controls"],
            PlayerRef::DefendingPlayer,
        ),
        (
            &["among", "lands", "its", "controller", "controls"],
            PlayerRef::ItsController,
        ),
    ];
    eat_table(ts, TABLE)
}

fn parse_stat_subject_one(ts: &mut TokenStream<'_>) -> Option<SubjectRef> {
    // Pick the longer parse between `parse_subject_ref` and `(the|all|that) + parse_object_filter`
    // so `the toughness of the card returned this way` does not stop after `the card`.
    let best_cp = ts.checkpoint();
    let subj_res = try_parse(ts, parse_subject_ref).ok();
    let subj_pos = ts.pos;
    let subj_end_cp = ts.checkpoint();
    ts.restore(best_cp);
    let flt_res = if ts.eat_any_word(&["the", "all", "that"]) {
        try_parse(ts, parse_object_filter).ok().map(|mut flt| {
            let tcp = ts.checkpoint();
            if (ts.eat_word("it") || ts.eat_tilde()) && ts.eat_word("targets") {
                flt.predicates.push(FilterPredicate::TargetOfSpell);
            } else {
                ts.restore(tcp);
            }
            flt
        })
    } else {
        None
    };
    let flt_pos = ts.pos;
    if let Some(flt) = flt_res
        && flt_pos > subj_pos
    {
        Some(SubjectRef::Group(Box::new(flt)))
    } else if let Some(subject) = subj_res {
        ts.restore(subj_end_cp);
        Some(subject)
    } else {
        ts.restore(best_cp);
        None
    }
}

fn parse_damage_source_filter(ts: &mut TokenStream<'_>) -> Option<ObjectFilter> {
    let cp = ts.checkpoint();
    let had_prior =
        ts.eat_any_phrase(&[&["one", "of", "those"], &["one", "of", "the"], &["those"]]);
    if !had_prior {
        let _ = ts.eat_any_word(&["a", "an", "the", "that"]);
    }
    if let Ok(mut src) = try_parse(ts, parse_object_filter) {
        if had_prior
            && !src
                .predicates
                .iter()
                .any(|p| matches!(p, FilterPredicate::AmongPriorCards))
        {
            src.predicates.push(FilterPredicate::AmongPriorCards);
        }
        return Some(src);
    }
    ts.restore(cp);
    None
}

/// Parse a strictly-typed dynamic numeric [`ValueExpr`] (supports infix `plus` / `minus` / `in excess of`).
pub fn parse_value_expr(ts: &mut TokenStream<'_>) -> PResult<ValueExpr> {
    let mut lhs = parse_value_atom(ts)?;
    loop {
        if ts.eat_word("plus") {
            let rhs = parse_value_atom(ts)?;
            lhs = ValueExpr::Add(Box::new(lhs), Box::new(rhs));
            continue;
        }
        if ts.eat_word("minus") || ts.eat_phrase(&["in", "excess", "of"]) {
            let rhs = parse_value_atom(ts)?;
            lhs = ValueExpr::Sub(Box::new(lhs), Box::new(rhs));
            continue;
        }
        {
            let mcp = ts.checkpoint();
            if ts.eat_word("or") {
                let _ = ts.eat_word("to");
                if let Ok(rhs) = try_parse(ts, parse_value_atom) {
                    let _ = ts.eat_comma();
                    if ts.eat_any_phrase(&[
                        &["whichever", "is", "smaller"],
                        &["whichever", "is", "less"],
                    ]) {
                        lhs = ValueExpr::Min(Box::new(lhs), Box::new(rhs));
                        continue;
                    }
                }
            }
            ts.restore(mcp);
        }
        {
            let ccp = ts.checkpoint();
            let _ = ts.eat_comma();
            if ts.eat_phrase(&["but", "not", "more"]) {
                let _ = ts.eat_word("life");
                if ts.eat_word("than")
                    && let Ok(first_cap) = try_parse(ts, parse_value_atom)
                {
                    let mut caps = vec![first_cap];
                    loop {
                        let sep_cp = ts.checkpoint();
                        let had_comma = ts.eat_comma();
                        let had_or = ts.eat_word("or");
                        if (had_comma || had_or)
                            && let Ok(next_cap) = try_parse(ts, parse_value_atom)
                        {
                            caps.push(next_cap);
                            continue;
                        }
                        ts.restore(sep_cp);
                        break;
                    }
                    lhs = ValueExpr::CappedBy {
                        expr: Box::new(lhs),
                        caps,
                    };
                    continue;
                }
            }
            ts.restore(ccp);
        }
        break;
    }
    Ok(lhs)
}

fn eat_wave9_possessive_subject(ts: &mut TokenStream<'_>) -> Option<SubjectRef> {
    let cp = ts.checkpoint();
    if ts.eat_word("its") {
        return Some(SubjectRef::Anaphora(AnaphoraRef::It));
    }
    if ts.eat_tilde() && ts.eat_word("'s") {
        return Some(SubjectRef::SelfObject);
    }
    if ts.eat_phrase(&["that", "spell's"]) {
        return Some(SubjectRef::Anaphora(AnaphoraRef::ThatSpell));
    }
    if ts.eat_phrase(&["that", "creature's"]) {
        return Some(SubjectRef::Anaphora(AnaphoraRef::ThatCreature));
    }
    if ts.eat_phrase(&["that", "permanent's"]) {
        return Some(SubjectRef::Anaphora(AnaphoraRef::ThatPermanent));
    }
    if ts.eat_phrase(&["the", "sacrificed", "creature's"]) {
        return Some(SubjectRef::Anaphora(AnaphoraRef::SacrificedObject));
    }
    if ts.eat_any_phrase(&[
        &["the", "returned", "creature's"],
        &["the", "returned", "permanent's"],
        &["the", "returned", "card's"],
    ]) {
        return Some(SubjectRef::Anaphora(AnaphoraRef::ReturnedObject));
    }
    ts.restore(cp);
    None
}

fn parse_value_atom(ts: &mut TokenStream<'_>) -> PResult<ValueExpr> {
    if ts.eat_word("π") {
        return Ok(ValueExpr::Pi);
    }
    // `the current hour, using the twelve-hour system` (`Elvish House Party`)
    {
        let hcp = ts.checkpoint();
        if ts.eat_phrase(&["the", "current", "hour"])
            && ts.eat_comma()
            && ts.eat_phrase(&["using", "the", "twelve-hour", "system"])
        {
            return Ok(ValueExpr::CurrentHourTwelveHour);
        }
        ts.restore(hcp);
    }
    // `your age` / `their age` / `<possessive player>'s age` (`Granny's Payback`)
    {
        let acp = ts.checkpoint();
        let age_player = if ts.eat_phrase(&["your", "age"]) {
            Some(PlayerRef::You)
        } else if ts.eat_phrase(&["their", "age"]) || ts.eat_phrase(&["that", "player's", "age"]) {
            Some(PlayerRef::ThatPlayer)
        } else if ts.eat_phrase(&["target", "player's", "age"]) {
            Some(PlayerRef::TargetPlayer)
        } else if ts.eat_phrase(&["target", "opponent's", "age"]) {
            Some(PlayerRef::TargetOpponent)
        } else if ts.eat_phrase(&["an", "opponent's", "age"]) {
            Some(PlayerRef::AnyOpponent)
        } else {
            None
        };
        if let Some(player) = age_player {
            return Ok(ValueExpr::PlayerAge { player });
        }
        ts.restore(acp);
    }
    // `your height in feet` / `your American shoe size` (`Avatar of Me`)
    if ts.eat_phrase(&["your", "height", "in", "feet"]) {
        return Ok(ValueExpr::PlayerHeightInFeet {
            player: PlayerRef::You,
            round_to_nearest_half: false,
        });
    }
    if ts.eat_phrase(&["your", "american", "shoe", "size"]) {
        return Ok(ValueExpr::PlayerAmericanShoeSize {
            player: PlayerRef::You,
            round_to_nearest_half: false,
        });
    }
    // `the square of <value_expr>` (`S.N.O.T.`)
    {
        let sq_cp = ts.checkpoint();
        if ts.eat_phrase(&["the", "square", "of"])
            && let Ok(inner) = try_parse(ts, parse_value_expr)
        {
            return Ok(ValueExpr::Squared(Box::new(inner)));
        }
        ts.restore(sq_cp);
    }
    // `a number in <subj>'s text box` (`Pygmy Giant`)
    {
        let ncp = ts.checkpoint();
        if ts.eat_phrase(&["a", "number", "in"])
            && let Some(subj) = eat_wave9_possessive_subject(ts)
            && ts.eat_phrase(&["text", "box"])
        {
            return Ok(ValueExpr::NumberInTextBox(Box::new(subj)));
        }
        ts.restore(ncp);
    }
    // `double that damage/amount`
    if ts.eat_phrase(&["double", "that", "damage"]) || ts.eat_phrase(&["double", "that", "amount"])
    {
        return Ok(ValueExpr::Mul(
            Box::new(ValueExpr::Const(2)),
            Box::new(ValueExpr::PriorActionCount(
                PriorActionKind::DealtDamageThisWay,
            )),
        ));
    }
    // `twice <expr>` / `<N> times <expr>` / `(half | a third of | a tenth of) <expr> [, rounded up/down]`
    if ts.eat_word("twice") {
        let rhs = parse_value_expr(ts)?;
        return Ok(ValueExpr::Mul(Box::new(ValueExpr::Const(2)), Box::new(rhs)));
    }
    let frac_cp = ts.checkpoint();
    let frac_denom = if ts.eat_word("half") {
        let _ = ts.eat_word("of");
        Some(2)
    } else if ts.eat_phrase(&["a", "third", "of"]) {
        Some(3)
    } else if ts.eat_phrase(&["a", "tenth", "of"]) {
        Some(10)
    } else {
        None
    };
    if let Some(denom) = frac_denom {
        if denom == 2 {
            let sl_cp = ts.checkpoint();
            if let Some(player) = eat_possessive_player(ts)
                && ts.eat_phrase(&["starting", "life", "total"])
            {
                let rounding = if ts.eat_rounded_modifier() == Some(true) {
                    Rounding::Up
                } else {
                    Rounding::Down
                };
                return Ok(ValueExpr::HalfStartingLifeTotal { player, rounding });
            }
            ts.restore(sl_cp);
        }
        const HALF_LIFE_PLAYERS: &[(&[&str], PlayerRef)] = &[
            (&["your", "life", "total"], PlayerRef::You),
            (&["your", "life"], PlayerRef::You),
            (&["their", "life", "total"], PlayerRef::ThatPlayer),
            (&["their", "life"], PlayerRef::ThatPlayer),
            (
                &["that", "player's", "life", "total"],
                PlayerRef::ThatPlayer,
            ),
            (&["that", "player's", "life"], PlayerRef::ThatPlayer),
            (
                &["target", "player's", "life", "total"],
                PlayerRef::TargetPlayer,
            ),
            (&["target", "player's", "life"], PlayerRef::TargetPlayer),
            (
                &["target", "opponent's", "life", "total"],
                PlayerRef::TargetOpponent,
            ),
            (&["target", "opponent's", "life"], PlayerRef::TargetOpponent),
        ];
        let hcp = ts.checkpoint();
        let expr = if let Some(p) = eat_table(ts, HALF_LIFE_PLAYERS) {
            player_stat(p, PlayerStatKind::LifeTotal)
        } else {
            ts.restore(hcp);
            match parse_value_expr(ts) {
                Ok(v) => v,
                Err(e) => {
                    ts.restore(frac_cp);
                    return Err(e);
                }
            }
        };
        let rounding = match ts.eat_rounded_modifier() {
            Some(true) => Rounding::Up,
            Some(false) => Rounding::Down,
            None => {
                if denom == 2 {
                    let _ = ts.eat_comma();
                }
                Rounding::Down
            }
        };
        return Ok(ValueExpr::Div {
            expr: Box::new(expr),
            denom,
            rounding,
        });
    }
    {
        let cp = ts.checkpoint();
        if let Some(n) = ts.next_number(false)
            && ts.eat_word("times")
            && let Ok(rhs) = try_parse(ts, parse_value_expr)
        {
            return Ok(ValueExpr::Mul(Box::new(ValueExpr::Const(n)), Box::new(rhs)));
        }
        ts.restore(cp);
    }
    // `the [amount of] excess damage dealt this way` / `that [amount of] excess damage` / `the excess`
    {
        let ecp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["that", "amount", "of", "excess", "damage"],
            &["that", "excess", "damage"],
        ]) {
            return Ok(ValueExpr::PriorActionCount(
                PriorActionKind::ExcessDamageThisWay,
            ));
        }
        if ts.eat_any_phrase(&[
            &["the", "amount", "of", "excess", "damage", "dealt"],
            &["the", "excess", "damage", "dealt"],
        ]) {
            let _ = ts.eat_any_phrase(&[
                &["to", "that", "creature"],
                &["to", "that", "permanent"],
                &["to", "it"],
                &["to", "them"],
            ]);
            if ts.eat_phrase(&["this", "way"]) {
                return Ok(ValueExpr::PriorActionCount(
                    PriorActionKind::ExcessDamageThisWay,
                ));
            }
        }
        if ts.eat_phrase(&["the", "excess"])
            && !ts
                .peek_word()
                .is_some_and(|w| w.eq_ignore_ascii_case("damage"))
        {
            return Ok(ValueExpr::PriorActionCount(
                PriorActionKind::ExcessDamageThisWay,
            ));
        }
        ts.restore(ecp);
    }
    // `the power/toughness of the creature that died` (checked BEFORE generic `the <stat> of <subj>`)
    if ts.eat_phrase(&["the", "power", "of", "the", "creature", "that", "died"]) {
        return Ok(obj_stat(
            SubjectRef::Anaphora(AnaphoraRef::ThatCreature),
            StatKind::Power,
        ));
    }
    if ts.eat_phrase(&["the", "toughness", "of", "the", "creature", "that", "died"]) {
        return Ok(obj_stat(
            SubjectRef::Anaphora(AnaphoraRef::ThatCreature),
            StatKind::Toughness,
        ));
    }
    // `those stickers' total <stat>` (`Ambassador Blorpityblorpboop`)
    {
        let scp = ts.checkpoint();
        if ts.eat_phrase(&["those", "stickers'", "total"])
            && let Some(stat) = parse_stat_word(ts)
        {
            return Ok(ValueExpr::StickerStatTotal {
                filter: Box::new(ObjectFilter {
                    predicates: vec![FilterPredicate::AmongPriorCards],
                    ..Default::default()
                }),
                stat,
            });
        }
        ts.restore(scp);
    }
    // `the [total] mana value/power/toughness of <subj | flt | [all] stickers on <flt>>`
    {
        let ocp = ts.checkpoint();
        if ts.eat_word("the") {
            let is_total = ts.eat_word("total");
            if let Some(stat) = parse_stat_word(ts)
                && ts.eat_word("of")
            {
                if is_total {
                    let st_cp = ts.checkpoint();
                    let _ = ts.eat_word("all");
                    if ts.eat_phrase(&["stickers", "on"])
                        && let Ok(flt) = try_parse(ts, parse_object_filter)
                    {
                        return Ok(ValueExpr::StickerStatTotal {
                            filter: Box::new(flt),
                            stat,
                        });
                    }
                    ts.restore(st_cp);
                }
                if !is_total && let Some(first_subj) = parse_stat_subject_one(ts) {
                    let or_cp = ts.checkpoint();
                    if ts.eat_word("or") {
                        if let Some(second_subj) = parse_stat_subject_one(ts)
                            && !matches!(
                                second_subj,
                                SubjectRef::Player(_)
                                    | SubjectRef::TargetPlayer { .. }
                                    | SubjectRef::PlayerWithCondition { .. }
                                    | SubjectRef::PlayerWhoControls { .. }
                                    | SubjectRef::PlayerOtherThanController { .. }
                                    | SubjectRef::PlayersDealtCombatDamageBy { .. }
                            )
                            && !ts.peek_word().is_some_and(|w| w == "'s")
                            && crate::v2::filter::is_safe_compound_follow(ts)
                        {
                            return Ok(obj_stat(
                                SubjectRef::Compound(vec![first_subj, second_subj]),
                                stat,
                            ));
                        }
                        ts.restore(or_cp);
                    }
                    return Ok(obj_stat(first_subj, stat));
                }
                let is_those = ts.eat_word("those");
                if !is_those {
                    let _ = ts.eat_any_word(&["all", "the"]);
                }
                if let Ok(mut flt) = try_parse(ts, parse_object_filter) {
                    if ts.eat_phrase(&["sacrificed", "this", "way"]) {
                        flt.predicates.push(FilterPredicate::AffectedByPriorAction(
                            PriorActionKind::SacrificedThisWay,
                        ));
                    } else if ts.eat_phrase(&["exiled", "this", "way"]) {
                        flt.predicates.push(FilterPredicate::AffectedByPriorAction(
                            PriorActionKind::ExiledThisWay,
                        ));
                    } else if ts.eat_phrase(&["goaded", "this", "way"])
                        || (flt.flags.contains(FilterFlags::GOADED)
                            && ts.eat_phrase(&["this", "way"]))
                    {
                        flt.flags = flt.flags.union(FilterFlags::GOADED);
                        flt.predicates.push(FilterPredicate::AffectedByPriorAction(
                            PriorActionKind::GoadedThisWay,
                        ));
                    } else if ts.eat_tilde() && ts.eat_word("targets") {
                        flt.predicates.push(FilterPredicate::TargetOfSpell);
                    }
                    if flt.flags.contains(FilterFlags::GOADED) {
                        for pred in &mut flt.predicates {
                            if matches!(
                                pred,
                                FilterPredicate::AffectedByPriorAction(PriorActionKind::ThatMany)
                            ) {
                                *pred = FilterPredicate::AffectedByPriorAction(
                                    PriorActionKind::GoadedThisWay,
                                );
                            }
                        }
                    }
                    if is_those
                        && flt.zones.is_empty()
                        && flt.controller.is_none()
                        && !flt.predicates.iter().any(|p| {
                            matches!(
                                p,
                                FilterPredicate::AmongPriorCards
                                    | FilterPredicate::AffectedByPriorAction(_)
                            )
                        })
                    {
                        flt.predicates.push(FilterPredicate::AmongPriorCards);
                    }
                    return Ok(ValueExpr::AggregateStat {
                        op: AggregateOp::Sum,
                        stat,
                        filter: Box::new(flt),
                    });
                }
            }
        }
        ts.restore(ocp);
    }
    if ts.eat_any_phrase(&[
        &["the", "damage", "prevented", "this", "way"],
        &["the", "amount", "of", "damage", "prevented", "this", "way"],
    ]) {
        return Ok(ValueExpr::PriorActionCount(
            PriorActionKind::DamagePreventedThisWay,
        ));
    }
    {
        let lcp = ts.checkpoint();
        if ts.eat_phrase(&["the", "life", "paid", "as"])
            && (ts.eat_tilde() || ts.eat_word("it"))
            && ts.eat_word("entered")
        {
            return Ok(ValueExpr::PriorActionCount(
                PriorActionKind::LifePaidAsEntered,
            ));
        }
        ts.restore(lcp);
        if ts.eat_phrase(&["the", "life", "you", "lost", "when"])
            && let Ok(subj) = try_parse(ts, parse_subject_ref)
            && ts.eat_word("entered")
        {
            return Ok(ValueExpr::LifeLostWhenEntered(Box::new(subj)));
        }
        ts.restore(lcp);
        if ts.eat_phrase(&["the", "last", "noted", "life", "total"]) {
            let fcp = ts.checkpoint();
            if ts.eat_word("for") && !(ts.eat_tilde() || ts.eat_word("it")) {
                ts.restore(fcp);
            }
            return Ok(ValueExpr::LastNotedLifeTotal);
        }
        ts.restore(lcp);
    }
    if ts.eat_phrase(&["the", "damage", "dealt", "this", "way"])
        || (!ts.peek_phrase(&["the", "damage", "dealt", "to"])
            && !ts.peek_phrase(&["the", "damage", "dealt", "by"])
            && ts.eat_phrase(&["the", "damage", "dealt"]))
        || (!ts.peek_phrase(&["the", "damage", "dealt"])
            && !ts.peek_phrase(&["the", "damage", "already"])
            && !ts.peek_phrase(&["the", "damage", "prevented"])
            && ts.eat_phrase(&["the", "damage"]))
    {
        return Ok(ValueExpr::PriorActionCount(
            PriorActionKind::DealtDamageThisWay,
        ));
    }
    if ts.eat_phrase(&[
        "the", "total", "life", "lost", "by", "all", "players", "this", "turn",
    ]) {
        return Ok(turn_event(
            TurnEventKind::LifeLost,
            Some(PlayerRef::EachPlayer),
        ));
    }
    {
        let lcp = ts.checkpoint();
        if ts.eat_phrase(&["the", "total", "amount", "of", "life"])
            && ts.eat_phrase(&["your", "opponents"])
            && {
                let _ = ts.eat_word("have");
                ts.eat_phrase(&["lost", "this", "turn"])
            }
        {
            return Ok(turn_event(
                TurnEventKind::LifeLost,
                Some(PlayerRef::EachOpponent),
            ));
        }
        ts.restore(lcp);
        if ts.eat_phrase(&["the", "total", "life", "lost", "by"])
            && ts.eat_phrase(&["your", "opponents", "this", "turn"])
        {
            return Ok(turn_event(
                TurnEventKind::LifeLost,
                Some(PlayerRef::EachOpponent),
            ));
        }
        ts.restore(lcp);
        if ts.eat_any_phrase(&[
            &["the", "total", "amount", "of", "life"],
            &["the", "amount", "of", "life"],
            &["the", "total", "life"],
        ]) && let Ok(player) = try_parse(ts, parse_player_ref)
        {
            let _ = ts.eat_any_word(&["has", "have"]);
            if ts.eat_phrase(&["lost", "this", "turn"]) {
                return Ok(turn_event(TurnEventKind::LifeLost, Some(player)));
            }
        }
        ts.restore(lcp);
    }
    const SPEED_TABLE: &[(&[&str], PlayerRef)] = &[
        (&["your", "speed"], PlayerRef::You),
        (
            &["each", "other", "player's", "speed"],
            PlayerRef::EachOtherPlayer,
        ),
        (&["that", "player's", "speed"], PlayerRef::ThatPlayer),
        (&["that", "opponent's", "speed"], PlayerRef::ThatPlayer),
        (&["their", "speed"], PlayerRef::ThatPlayer),
    ];
    if let Some(player) = eat_table(ts, SPEED_TABLE) {
        return Ok(ValueExpr::Speed(player));
    }
    {
        let dcp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["the", "total", "amount", "of"],
            &["the", "amount", "of"],
            &["the"],
        ]) {
            let noncombat_only = ts.eat_word("noncombat");
            if ts.eat_phrase(&["damage", "dealt", "to"])
                && ts.eat_phrase(&["your", "opponents", "this", "turn"])
                && !ts.peek_word().is_some_and(|w| w.eq_ignore_ascii_case("by"))
            {
                return Ok(ValueExpr::DamageDealtToOpponentsThisTurn { noncombat_only });
            }
        }
        ts.restore(dcp);
    }
    {
        let mcp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["the", "total", "amount", "of", "mana"],
            &["the", "amount", "of", "mana"],
        ]) {
            if ts.eat_phrase(&["paid", "this", "way"]) {
                return Ok(ValueExpr::ManaPaidThisWay);
            }
            if ts.eat_phrase(&["lost", "this", "way"]) {
                return Ok(ValueExpr::PriorActionCount(
                    PriorActionKind::ManaLostThisWay,
                ));
            }
            if let Ok(actor) = try_parse(ts, parse_player_ref) {
                if ts.eat_phrase(&["paid", "this", "way"]) {
                    return Ok(if actor == PlayerRef::You {
                        ValueExpr::PriorActionCount(PriorActionKind::ManaPaidThisWayPrior)
                    } else {
                        ValueExpr::ManaByPlayerThisWay {
                            player: actor,
                            lost: false,
                        }
                    });
                }
                if ts.eat_phrase(&["lost", "this", "way"]) {
                    return Ok(if actor == PlayerRef::You {
                        ValueExpr::PriorActionCount(PriorActionKind::ManaLostThisWay)
                    } else {
                        ValueExpr::ManaByPlayerThisWay {
                            player: actor,
                            lost: true,
                        }
                    });
                }
            }
            if let Ok(subj) = try_parse(ts, parse_subject_ref)
                && ts.eat_word("produced")
            {
                return Ok(ValueExpr::ManaProducedBySubject(Box::new(subj)));
            }
        }
        ts.restore(mcp);
    }

    // `the planeswalker's loyalty before the damage was dealt` (`Soul Burn`, `Drain Life`)
    {
        let pcp = ts.checkpoint();
        if ts.eat_phrase(&["the", "planeswalker's", "loyalty"])
            && ts.eat_phrase(&["before", "the", "damage", "was", "dealt"])
        {
            return Ok(ValueExpr::LoyaltyBeforeDamage(Box::new(
                SubjectRef::Anaphora(AnaphoraRef::ThatPermanent),
            )));
        }
        ts.restore(pcp);
    }
    // `<poss> starting life total` / `<poss> life total [as the turn began | before the damage was dealt]` / `<poss> Ring-bearer's power`
    {
        let lcp = ts.checkpoint();
        if let Some(player) = eat_possessive_player(ts) {
            if ts.eat_phrase(&["starting", "life", "total"]) {
                return Ok(ValueExpr::StartingLifeTotal(player));
            }
            if ts.eat_phrase(&["life", "total"]) {
                if ts.eat_phrase(&["as", "the", "turn", "began"]) {
                    return Ok(ValueExpr::LifeTotalAtTurnStart(player));
                }
                if ts.eat_phrase(&["before", "the", "damage", "was", "dealt"]) {
                    return Ok(ValueExpr::LifeTotalBeforeDamage(Box::new(
                        SubjectRef::Player(player),
                    )));
                }
                return Ok(player_stat(player, PlayerStatKind::LifeTotal));
            }
            if ts.eat_phrase(&["ring-bearer's", "power"]) {
                return Ok(ValueExpr::RingBearerPower(player));
            }
        }
        ts.restore(lcp);
    }
    {
        let dev_cp = ts.checkpoint();
        if ts.eat_phrase(&["your", "devotion", "to"]) {
            if ts.eat_any_phrase(&[
                &["that", "color"],
                &["the", "chosen", "color"],
                &["each", "chosen", "color"],
            ]) {
                return Ok(ValueExpr::DevotionToChosenColor);
            }
            if ts.eat_word("colorless") {
                return Ok(ValueExpr::Devotion(ColorMask::EMPTY));
            }
            let mut mask = ColorMask::EMPTY;
            loop {
                if let Some(w) = ts.peek_word()
                    && let Some(c) = crate::vocab::lookup_color(&w.to_ascii_lowercase())
                {
                    ts.next_word();
                    mask = mask.union(c);
                    let sep_cp = ts.checkpoint();
                    let _ = ts.eat_comma();
                    let _ = ts.eat_word("and");
                    if ts.peek_word().is_some_and(|nw| {
                        crate::vocab::lookup_color(&nw.to_ascii_lowercase()).is_some()
                    }) {
                        continue;
                    }
                    ts.restore(sep_cp);
                }
                break;
            }
            if !mask.is_empty() {
                return Ok(ValueExpr::Devotion(mask));
            }
        }
        ts.restore(dev_cp);
    }

    // `the amount of <mana_sym> spent on X` / `unspent [<color>] mana you have` / `{E} paid this way` / `life <player> gained/lost this turn` / `damage dealt this way`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["the", "amount", "of"]) {
            if let Some(val) = parse_unspent_mana_count(ts) {
                return Ok(val);
            }
            if let Some(val) = parse_mana_colors_spent_this_way(ts) {
                return Ok(val);
            }
            {
                let m_cp = ts.checkpoint();
                if let Some(sym) = ts.next_mana() {
                    if let Some(val) = parse_mana_spent_on_x(ts, &sym) {
                        return Ok(val);
                    }
                    if sym == ManaSymbol::Snow
                        && ts.eat_phrase(&["spent", "to", "cast"])
                        && (ts.eat_tilde() || ts.eat_word("it"))
                    {
                        return Ok(ValueExpr::SnowManaSpent);
                    }
                    if sym == ManaSymbol::Energy {
                        if ts.eat_phrase(&["paid", "this", "way"]) {
                            return Ok(ValueExpr::PriorActionCount(
                                PriorActionKind::EnergyPaidThisWay,
                            ));
                        }
                        let e_cp = ts.checkpoint();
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
                        ts.restore(e_cp);
                        if let Ok(player) = try_parse(ts, parse_player_ref)
                            && ts.eat_any_word(&["have", "has"])
                        {
                            return Ok(ValueExpr::PlayerCounterCount {
                                player,
                                kind: CounterKind::Energy,
                            });
                        }
                    }
                }
                ts.restore(m_cp);
            }
            const LIFE_GAINED_TURN: &[(&[&str], PlayerRef)] = &[
                (&["life", "you", "gained", "this", "turn"], PlayerRef::You),
                (
                    &["life", "you've", "gained", "this", "turn"],
                    PlayerRef::You,
                ),
                (
                    &["life", "they", "gained", "this", "turn"],
                    PlayerRef::ThatPlayer,
                ),
                (
                    &["life", "they've", "gained", "this", "turn"],
                    PlayerRef::ThatPlayer,
                ),
                (
                    &["life", "that", "player", "gained", "this", "turn"],
                    PlayerRef::ThatPlayer,
                ),
            ];
            if let Some(player) = eat_table(ts, LIFE_GAINED_TURN) {
                return Ok(turn_event(TurnEventKind::LifeGained, Some(player)));
            }
            const LIFE_LOST_TURN: &[(&[&str], PlayerRef)] = &[
                (&["life", "you", "lost", "this", "turn"], PlayerRef::You),
                (&["life", "you've", "lost", "this", "turn"], PlayerRef::You),
                (
                    &["life", "they", "lost", "this", "turn"],
                    PlayerRef::ThatPlayer,
                ),
                (
                    &["life", "they've", "lost", "this", "turn"],
                    PlayerRef::ThatPlayer,
                ),
                (
                    &["life", "that", "player", "lost", "this", "turn"],
                    PlayerRef::ThatPlayer,
                ),
                (
                    &["life", "your", "opponents", "lost", "this", "turn"],
                    PlayerRef::EachOpponent,
                ),
            ];
            if let Some(player) = eat_table(ts, LIFE_LOST_TURN) {
                return Ok(turn_event(TurnEventKind::LifeLost, Some(player)));
            }
            if ts.eat_any_phrase(&[
                &["life", "you", "gained"],
                &["life", "gained", "this", "way"],
                &["life", "that", "player", "gained"],
                &["life", "they", "gained"],
            ]) {
                return Ok(ValueExpr::PriorActionCount(
                    PriorActionKind::LifeGainedThisWay,
                ));
            }
            if ts.eat_any_phrase(&[
                &["life", "lost", "this", "way"],
                &["life", "you", "lost"],
                &["life", "they", "lost"],
                &["life", "that", "player", "lost"],
            ]) {
                return Ok(ValueExpr::PriorActionCount(
                    PriorActionKind::LifeLostThisWay,
                ));
            }
            {
                let gcp = ts.checkpoint();
                if ts.eat_phrase(&["generic", "mana", "in"]) {
                    let icp = ts.checkpoint();
                    if let Some(subj) = parse_possessive_subject(ts)
                        && ts.eat_phrase(&["mana", "cost"])
                    {
                        return Ok(ValueExpr::GenericManaInCost(Box::new(subj)));
                    }
                    ts.restore(icp);
                    if ts.eat_phrase(&["the", "mana", "cost", "of"])
                        && let Ok(subj) = try_parse(ts, parse_subject_ref)
                    {
                        return Ok(ValueExpr::GenericManaInCost(Box::new(subj)));
                    }
                }
                ts.restore(gcp);
            }
            if ts.eat_phrase(&["mana", "spent", "to", "cast"])
                && try_parse(ts, parse_subject_ref).is_ok()
            {
                return Ok(ValueExpr::ManaPaidThisWay);
            }
            if ts.eat_phrase(&["damage", "dealt", "this", "way"])
                || (!ts.peek_phrase(&["damage", "dealt", "to"])
                    && ts.eat_phrase(&["damage", "dealt"]))
            {
                return Ok(ValueExpr::PriorActionCount(
                    PriorActionKind::DealtDamageThisWay,
                ));
            }
        }
        ts.restore(cp);
    }

    // `the greatest/highest/least/lowest/fewest <stat|life total|number of ...>`
    {
        let cp = ts.checkpoint();
        let agg = if ts.eat_any_phrase(&[&["the", "greatest"], &["the", "highest"]]) {
            Some(AggregateOp::Max)
        } else if ts.eat_any_phrase(&[&["the", "least"], &["the", "lowest"], &["the", "fewest"]]) {
            Some(AggregateOp::Min)
        } else {
            None
        };
        if let Some(op) = agg {
            if op == AggregateOp::Max {
                let ncp = ts.checkpoint();
                if ts.eat_phrase(&["number", "noted", "for"])
                    && (ts.eat_word("it") || ts.eat_tilde())
                    && ts.eat_phrase(&["this", "turn"])
                {
                    return Ok(ValueExpr::GreatestNotedNumber);
                }
                ts.restore(ncp);
                if ts.eat_word("number") {
                    let _ = ts.eat_word("you");
                    if ts.eat_phrase(&["noted", "for", "cards", "named"])
                        && let Some(name) = parse_one_proper_card_name(ts)
                    {
                        return Ok(ValueExpr::HighestNotedNumberForCardsNamed(name));
                    }
                }
                ts.restore(ncp);
                if ts.eat_phrase(&["number", "of", "stored", "results", "on"])
                    && let Ok(subj) = try_parse(ts, parse_subject_ref)
                    && ts.eat_phrase(&["of", "the", "same", "value"])
                {
                    return Ok(ValueExpr::GreatestStoredResultsOfSameValue(Box::new(subj)));
                }
                ts.restore(ncp);
                if ts.eat_phrase(&["number", "of"])
                    && let Ok(flt) = try_parse(ts, parse_object_filter)
                    && !flt.is_empty()
                    && ts.eat_phrase(&["from", "different", "sources"])
                    && ts.eat_phrase(&["that", "were", "on"])
                    && let Ok(z) = try_parse(ts, crate::v2::filter::parse_zone_ref)
                    && z.zone == ZoneKind::Stack
                    && ts.eat_phrase(&["simultaneously", "that", "turn"])
                {
                    return Ok(ValueExpr::MaxSimultaneousDistinctStackSourcesThisTurn(
                        Box::new(flt),
                    ));
                }
                ts.restore(ncp);
                let dm_cp = ts.checkpoint();
                if ts.eat_phrase(&["amount", "of", "damage", "dealt"])
                    && ts.eat_word("by")
                    && let Ok(src_flt) = try_parse(ts, parse_object_filter)
                    && !src_flt.is_empty()
                    && ts.eat_word("to")
                    && let Ok(tgt_flt) = try_parse(ts, parse_object_filter)
                {
                    let includes_player =
                        ts.eat_phrase(&["or", "player"]) || ts.eat_phrase(&["or", "a", "player"]);
                    if (tgt_flt.any_permanent || includes_player)
                        && ts.eat_phrase(&["this", "turn"])
                    {
                        return Ok(ValueExpr::MaxDamageDealtBySingleSourceThisTurn {
                            source: Box::new(src_flt),
                            target: Box::new(tgt_flt),
                            include_players: includes_player,
                        });
                    }
                }
                ts.restore(dm_cp);
            }
            if ts.eat_any_phrase(&[
                &["life", "total", "among", "all", "players"],
                &["life", "total", "among", "players"],
            ]) {
                return Ok(if op == AggregateOp::Max {
                    ValueExpr::HighestLifeTotal
                } else {
                    player_stat(PlayerRef::LowestLifePlayer, PlayerStatKind::LifeTotal)
                });
            }
            if ts.eat_any_phrase(&[
                &["life", "total", "among", "your", "opponents"],
                &["life", "total", "among", "opponents"],
            ]) {
                return Ok(if op == AggregateOp::Max {
                    ValueExpr::HighestOpponentLife
                } else {
                    ValueExpr::LowestOpponentLife
                });
            }
            if ts.eat_phrase(&["number", "of"])
                && let Some(val) = parse_max_or_min_number_of(ts, op)
            {
                return Ok(val);
            }
            {
                let ncp = ts.checkpoint();
                if ts.eat_word("number")
                    && !ts.peek_word().is_some_and(|w| {
                        matches!(
                            w.to_ascii_lowercase().as_str(),
                            "of" | "noted" | "you" | "they"
                        )
                    })
                {
                    return Ok(ValueExpr::ExtremeChosenNumber(op));
                }
                ts.restore(ncp);
            }
            let stat = if ts.eat_phrase(&["mana", "value"]) {
                Some(StatKind::ManaValue)
            } else if ts.eat_word("power") {
                Some(StatKind::Power)
            } else if ts.eat_word("toughness") {
                Some(StatKind::Toughness)
            } else {
                None
            };
            if let Some(stat) = stat
                && ts.eat_any_word(&["among", "of"])
            {
                if ts.eat_word("them") {
                    return Ok(ValueExpr::AggregateStat {
                        op,
                        stat,
                        filter: Box::new(ObjectFilter {
                            any_permanent: true,
                            predicates: vec![FilterPredicate::AmongPriorCards],
                            ..Default::default()
                        }),
                    });
                }
                let _ = ts.eat_any_word(&["those", "the", "a", "an"]);
                const PRIOR_PRE_ADJ: &[(&str, PriorActionKind)] = &[
                    ("milled", PriorActionKind::MilledThisWay),
                    ("exiled", PriorActionKind::ExiledThisWay),
                    ("discarded", PriorActionKind::DiscardedThisWay),
                    ("sacrificed", PriorActionKind::SacrificedThisWay),
                    ("revealed", PriorActionKind::RevealedThisWay),
                    ("destroyed", PriorActionKind::DestroyedThisWay),
                ];
                let prior_adj = PRIOR_PRE_ADJ
                    .iter()
                    .find_map(|&(w, kind)| ts.eat_word(w).then_some(kind));
                if let Ok(mut flt) = try_parse(ts, parse_object_filter) {
                    if let Some(kind) = prior_adj {
                        flt.predicates
                            .push(FilterPredicate::AffectedByPriorAction(kind));
                    }
                    let zcp = ts.checkpoint();
                    if ts.eat_word("on")
                        && ts.eat_phrase(&["the", "battlefield"])
                        && ts.eat_word("or")
                        && ts.eat_word("in")
                        && let Ok(other_zone) = try_parse(ts, parse_zone_ref)
                    {
                        flt.zones.push(ZoneRef {
                            zone: ZoneKind::Battlefield,
                            owner: ZoneOwner::Any,
                        });
                        flt.zones.push(other_zone);
                    } else {
                        ts.restore(zcp);
                    }
                    let acp = ts.checkpoint();
                    if ts.eat_word("and")
                        && let Ok(other) = try_parse(ts, parse_object_filter)
                    {
                        flt = ObjectFilter {
                            predicates: vec![FilterPredicate::AnyOf(vec![flt, other])],
                            ..Default::default()
                        };
                    } else {
                        ts.restore(acp);
                    }
                    let _ = (ts.eat_phrase(&["as", "you", "cast"]) && ts.eat_tilde())
                        || ts.eat_phrase(&["as", "you", "activate", "this", "ability"]);
                    return Ok(ValueExpr::AggregateStat {
                        op,
                        stat,
                        filter: Box::new(flt),
                    });
                }
            }
        }
        ts.restore(cp);
    }

    // `their total power/toughness/mana value` (anaphoric sum over prior-action objects)
    {
        let tot_cp = ts.checkpoint();
        if ts.eat_phrase(&["their", "total"])
            && let Some(stat) = parse_stat_word(ts)
        {
            return Ok(ValueExpr::AggregateStat {
                op: AggregateOp::Sum,
                stat,
                filter: Box::new(ObjectFilter {
                    predicates: vec![FilterPredicate::AmongPriorCards],
                    ..Default::default()
                }),
            });
        }
        ts.restore(tot_cp);
    }

    // `the total power/toughness/mana value of [all | the | those] [sacrificed/discarded/exiled/milled/revealed/destroyed] <filter>`
    {
        let tot_cp = ts.checkpoint();
        if ts.eat_phrase(&["the", "total"])
            && let Some(stat) = parse_stat_word(ts)
            && ts.eat_word("of")
        {
            let is_those = ts.eat_word("those");
            if !is_those {
                let _ = ts.eat_any_word(&["all", "the"]);
            }
            const TOTAL_PRIOR_ADJ: &[(&str, PriorActionKind)] = &[
                ("sacrificed", PriorActionKind::SacrificedThisWay),
                ("discarded", PriorActionKind::DiscardedThisWay),
                ("exiled", PriorActionKind::ExiledThisWay),
                ("milled", PriorActionKind::MilledThisWay),
                ("revealed", PriorActionKind::RevealedThisWay),
                ("destroyed", PriorActionKind::DestroyedThisWay),
            ];
            let prior_adj = TOTAL_PRIOR_ADJ
                .iter()
                .find_map(|&(w, kind)| ts.eat_word(w).then_some(kind));
            if let Ok(mut flt) = try_parse(ts, parse_object_filter) {
                if ts.eat_phrase(&["goaded", "this", "way"])
                    || (flt.flags.contains(FilterFlags::GOADED) && ts.eat_phrase(&["this", "way"]))
                {
                    flt.flags = flt.flags.union(FilterFlags::GOADED);
                    flt.predicates.push(FilterPredicate::AffectedByPriorAction(
                        PriorActionKind::GoadedThisWay,
                    ));
                }
                if let Some(kind) = prior_adj {
                    flt.predicates
                        .push(FilterPredicate::AffectedByPriorAction(kind));
                } else if is_those
                    && flt.zones.is_empty()
                    && flt.controller.is_none()
                    && !flt.predicates.iter().any(|p| {
                        matches!(
                            p,
                            FilterPredicate::AmongPriorCards
                                | FilterPredicate::AffectedByPriorAction(_)
                        )
                    })
                {
                    flt.predicates.push(FilterPredicate::AmongPriorCards);
                }
                return Ok(ValueExpr::AggregateStat {
                    op: AggregateOp::Sum,
                    stat,
                    filter: Box::new(flt),
                });
            }
        }
        ts.restore(tot_cp);
    }
    if ts.eat_any_phrase(&[
        &[
            "the",
            "number",
            "of",
            "colors",
            "in",
            "your",
            "commanders'",
            "color",
            "identity",
        ],
        &[
            "the",
            "number",
            "of",
            "colors",
            "in",
            "your",
            "commander's",
            "color",
            "identity",
        ],
    ]) {
        return Ok(ValueExpr::ColorCount(Box::new(SubjectRef::Group(
            Box::new(ObjectFilter {
                flags: FilterFlags::IS_COMMANDER,
                owner: Some(ControllerRelation::OwnerYou),
                ..Default::default()
            }),
        ))));
    }
    if ts.eat_phrase(&["your", "commander's", "mana", "value"]) {
        return Ok(ValueExpr::ObjectStat {
            subject: Box::new(SubjectRef::Group(Box::new(ObjectFilter {
                flags: FilterFlags::IS_COMMANDER,
                owner: Some(ControllerRelation::OwnerYou),
                ..Default::default()
            }))),
            stat: StatKind::ManaValue,
        });
    }
    if ts.eat_phrase(&["the", "amassed", "army's", "power"]) {
        return Ok(obj_stat(
            SubjectRef::Anaphora(AnaphoraRef::ThatCreature),
            StatKind::Power,
        ));
    }
    // `the life <player> lost/gained this turn`
    {
        let lcp = ts.checkpoint();
        if ts.eat_any_phrase(&[&["the", "life"], &["the", "amount", "of", "life"]]) {
            let p_opt = if ts.eat_word("you've") {
                Some(PlayerRef::You)
            } else if ts.eat_word("they've") {
                Some(PlayerRef::ThatPlayer)
            } else {
                try_parse(ts, parse_player_ref).ok()
            };
            if let Some(player) = p_opt {
                if ts.eat_phrase(&["lost", "this", "turn"]) {
                    return Ok(turn_event(TurnEventKind::LifeLost, Some(player)));
                }
                if ts.eat_phrase(&["gained", "this", "turn"]) {
                    return Ok(turn_event(TurnEventKind::LifeGained, Some(player)));
                }
            }
        }
        ts.restore(lcp);
    }
    // `the life total of <player_ref>` (covers `an opponent with the most life`, `a player with the most life`, `target player`, etc.)
    {
        let hcp = ts.checkpoint();
        if ts.eat_phrase(&["the", "life", "total", "of"]) {
            if eat_opponent_with_most_life(ts) {
                return Ok(player_stat(
                    PlayerRef::OpponentWithMostLife,
                    PlayerStatKind::LifeTotal,
                ));
            }
            if let Ok(player) = try_parse(ts, parse_player_ref) {
                return Ok(if player == PlayerRef::HighestLifePlayer {
                    ValueExpr::HighestLifeTotal
                } else {
                    player_stat(player, PlayerStatKind::LifeTotal)
                });
            }
        }
        ts.restore(hcp);
    }
    // `[the] [total] [amount of] damage [currently] marked on <subject>`
    {
        let mcp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["the", "total", "amount", "of", "damage"],
            &["the", "amount", "of", "damage"],
            &["amount", "of", "damage"],
            &["the", "damage"],
            &["damage"],
        ]) {
            let _ = ts.eat_word("currently");
            if ts.eat_phrase(&["marked", "on"])
                && let Ok(target) = try_parse(ts, parse_subject_ref)
            {
                return Ok(ValueExpr::DamageMarkedOn(Box::new(target)));
            }
        }
        ts.restore(mcp);
    }
    // `the amount of damage <subj> dealt [to <tgt>]`
    {
        let dcp = ts.checkpoint();
        if ts.eat_phrase(&["the", "amount", "of", "damage"])
            && (ts.eat_any_phrase(&[&["those", "creatures"], &["that", "creature"], &["it"]])
                || ts.eat_tilde())
            && ts.eat_word("dealt")
        {
            if ts.eat_word("to") {
                let _ = try_parse(ts, parse_subject_ref);
            }
            return Ok(ValueExpr::PriorActionCount(
                PriorActionKind::DealtDamageThisWay,
            ));
        }
        ts.restore(dcp);
    }
    // `the [total] [amount of] damage [already] dealt to <player|subject> ([so far] this turn [by <filter>] | by <filter> [so far] this turn)`
    {
        let dcp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["the", "total", "amount", "of", "damage"],
            &["the", "amount", "of", "damage"],
            &["the", "damage"],
        ]) {
            let _ = ts.eat_word("already");
            if ts.eat_phrase(&["dealt", "to"]) {
                let tgt_cp = ts.checkpoint();
                if let Ok(player) = try_parse(ts, parse_player_ref) {
                    let tail_cp = ts.checkpoint();
                    let _ = ts.eat_phrase(&["so", "far"]);
                    if ts.eat_phrase(&["this", "turn"]) {
                        let bcp = ts.checkpoint();
                        if ts.eat_word("by")
                            && let Some(src) = parse_damage_source_filter(ts)
                        {
                            return Ok(ValueExpr::DamageDealtToSubjectThisTurn {
                                target: Box::new(SubjectRef::Player(player)),
                                source: Some(Box::new(src)),
                            });
                        }
                        ts.restore(bcp);
                        return Ok(ValueExpr::DamageDealtToPlayerThisTurn(player));
                    }
                    ts.restore(tail_cp);
                    if ts.eat_word("by")
                        && let Some(src) = parse_damage_source_filter(ts)
                    {
                        let _ = ts.eat_phrase(&["so", "far"]);
                        if ts.eat_phrase(&["this", "turn"]) {
                            return Ok(ValueExpr::DamageDealtToSubjectThisTurn {
                                target: Box::new(SubjectRef::Player(player)),
                                source: Some(Box::new(src)),
                            });
                        }
                    }
                }
                ts.restore(tgt_cp);
                if let Ok(target) = try_parse(ts, parse_subject_ref) {
                    let tail_cp = ts.checkpoint();
                    let _ = ts.eat_phrase(&["so", "far"]);
                    if ts.eat_phrase(&["this", "turn"]) {
                        let bcp = ts.checkpoint();
                        let source = if ts.eat_word("by")
                            && let Some(src) = parse_damage_source_filter(ts)
                        {
                            Some(Box::new(src))
                        } else {
                            ts.restore(bcp);
                            None
                        };
                        return Ok(ValueExpr::DamageDealtToSubjectThisTurn {
                            target: Box::new(target),
                            source,
                        });
                    }
                    ts.restore(tail_cp);
                    if ts.eat_word("by")
                        && let Some(src) = parse_damage_source_filter(ts)
                    {
                        let _ = ts.eat_phrase(&["so", "far"]);
                        if ts.eat_phrase(&["this", "turn"]) {
                            return Ok(ValueExpr::DamageDealtToSubjectThisTurn {
                                target: Box::new(target),
                                source: Some(Box::new(src)),
                            });
                        }
                    }
                }
            } else if ts.eat_phrase(&["dealt", "by"]) {
                let single_source = ts.peek_phrase(&["one", "of", "those"])
                    || ts.peek_phrase(&["one", "of", "the"]);
                if let Some(src) = parse_damage_source_filter(ts) {
                    let _ = ts.eat_phrase(&["so", "far"]);
                    if ts.eat_phrase(&["this", "turn"]) {
                        return Ok(ValueExpr::DamageDealtBySourceThisTurn {
                            source: Box::new(src),
                            single_source,
                        });
                    }
                }
            }
        }
        ts.restore(dcp);
    }
    // `the difference between <subj>'s power and [its] toughness` OR `the difference between <val1> and <val2>`
    {
        let diff_cp = ts.checkpoint();
        if ts.eat_phrase(&["the", "difference", "between"]) {
            if ts.eat_phrase(&["those", "results"]) {
                return Ok(ValueExpr::DifferenceBetween(
                    Box::new(ValueExpr::DieRollResultIndex(1)),
                    Box::new(ValueExpr::DieRollResultIndex(2)),
                ));
            }
            let inner_cp = ts.checkpoint();
            let subj_opt = if ts.eat_phrase(&["that", "creature's"]) {
                Some(SubjectRef::Anaphora(AnaphoraRef::ThatCreature))
            } else if ts.eat_phrase(&["target", "creature's"]) {
                Some(SubjectRef::TargetObject {
                    filter: Box::new(crate::v2::ir::ObjectFilter {
                        any_types: crate::ast::CardTypeMask::CREATURE,
                        ..Default::default()
                    }),
                    count: crate::v2::ir::TargetCount::Exact(1),
                    another: false,
                })
            } else if ts.eat_word("its") {
                Some(SubjectRef::Anaphora(AnaphoraRef::It))
            } else if let Ok(s) = try_parse(ts, parse_subject_ref)
                && ts.eat_word("'s")
            {
                Some(s)
            } else {
                None
            };
            if let Some(subj) = subj_opt
                && ts.eat_word("power")
                && ts.eat_word("and")
            {
                let _ = ts.eat_word("its");
                if ts.eat_word("toughness") {
                    return Ok(ValueExpr::StatDifference(Box::new(subj)));
                }
            }
            ts.restore(inner_cp);
            if ts.eat_any_phrase(&[
                &["the", "chosen", "creatures'", "powers"],
                &["those", "creatures'", "powers"],
            ]) {
                let s = obj_stat(
                    SubjectRef::Anaphora(AnaphoraRef::ThoseCreatures),
                    StatKind::Power,
                );
                return Ok(ValueExpr::DifferenceBetween(
                    Box::new(s.clone()),
                    Box::new(s),
                ));
            }
            if ts.eat_any_phrase(&[
                &["the", "chosen", "creatures'", "toughnesses"],
                &["those", "creatures'", "toughnesses"],
            ]) {
                let s = obj_stat(
                    SubjectRef::Anaphora(AnaphoraRef::ThoseCreatures),
                    StatKind::Toughness,
                );
                return Ok(ValueExpr::DifferenceBetween(
                    Box::new(s.clone()),
                    Box::new(s),
                ));
            }
            if ts.eat_any_phrase(&[
                &["those", "players'", "life", "totals"],
                &["the", "chosen", "players'", "life", "totals"],
            ]) {
                let s = player_stat(PlayerRef::ThatPlayer, PlayerStatKind::LifeTotal);
                return Ok(ValueExpr::DifferenceBetween(
                    Box::new(s.clone()),
                    Box::new(s),
                ));
            }
            if let Ok(v1) = try_parse(ts, parse_value_expr)
                && ts.eat_word("and")
                && let Ok(v2) = try_parse(ts, parse_value_expr)
            {
                return Ok(ValueExpr::DifferenceBetween(Box::new(v1), Box::new(v2)));
            }
        }
        ts.restore(diff_cp);
    }

    if ts.eat_any_phrase(&[&["that", "amount"], &["that", "damage"]]) {
        return Ok(ValueExpr::PriorActionCount(
            PriorActionKind::DealtDamageThisWay,
        ));
    }
    const DEFINITE_STAT_PHRASES: &[(&[&str], AnaphoraRef, StatKind)] = &[
        (
            &["the", "spell's", "mana", "value"],
            AnaphoraRef::ThatSpell,
            StatKind::ManaValue,
        ),
        (
            &["the", "milled", "card's", "mana", "value"],
            AnaphoraRef::ThatCard,
            StatKind::ManaValue,
        ),
        (
            &["the", "discarded", "card's", "mana", "value"],
            AnaphoraRef::ThatCard,
            StatKind::ManaValue,
        ),
        (
            &["the", "exiled", "card's", "mana", "value"],
            AnaphoraRef::ThatCard,
            StatKind::ManaValue,
        ),
        (
            &["the", "creature's", "power"],
            AnaphoraRef::ThatCreature,
            StatKind::Power,
        ),
        (
            &["the", "creature's", "toughness"],
            AnaphoraRef::ThatCreature,
            StatKind::Toughness,
        ),
    ];
    for &(phrase, anaph, stat) in DEFINITE_STAT_PHRASES {
        if ts.eat_phrase(phrase) {
            return Ok(obj_stat(SubjectRef::Anaphora(anaph), stat));
        }
    }
    // `[the total | the] number of ...`
    if ts.eat_any_phrase(&[&["the", "total", "number", "of"], &["the", "number", "of"]]) {
        // `the number of CHOICE <slot>` (`Convention Maro`)
        {
            let ccp = ts.checkpoint();
            if ts.eat_word("choice")
                && let Some(w) = ts.peek_word()
                && w.len() == 1
                && let Some(ch) = w.chars().next()
                && ch.is_ascii_uppercase()
            {
                ts.next_word();
                return Ok(ValueExpr::DeckChoiceSlotCount(ch));
            }
            ts.restore(ccp);
        }
        // `the number of <room_item> you can see from your seat` (`Now You See Me . . .`, `Super-Duper Lost`)
        if let Some(item) = for_each::parse_visible_seat_item(ts) {
            return Ok(ValueExpr::VisibleFromSeatCount { item });
        }
        // `the number of those people who applauded` (`Carnival Barker`)
        if ts.eat_phrase(&["those", "people", "who", "applauded"]) {
            return Ok(ValueExpr::OutsidePeopleWhoApplauded);
        }
        // `the number of lines of rules text of <subj>` (`Alexander Clamilton`)
        {
            let lcp = ts.checkpoint();
            if ts.eat_phrase(&["lines", "of", "rules", "text", "of"])
                && let Ok(subj) = try_parse(ts, parse_subject_ref)
            {
                return Ok(ValueExpr::LinesOfRulesText(Box::new(subj)));
            }
            ts.restore(lcp);
        }
        // `the number of turns you've taken this game` (`Control Win Condition`)
        {
            let tcp = ts.checkpoint();
            if ts.eat_word("turns") {
                if ts.eat_phrase(&["you've", "taken", "this", "game"]) {
                    return Ok(ValueExpr::TurnsTakenThisGame(PlayerRef::You));
                }
                if let Ok(p) = try_parse(ts, parse_player_ref)
                    && ts.eat_any_phrase(&[
                        &["have", "taken", "this", "game"],
                        &["has", "taken", "this", "game"],
                    ])
                {
                    return Ok(ValueExpr::TurnsTakenThisGame(p));
                }
            }
            ts.restore(tcp);
        }
        // `the number of words in the name with the most words among <flt>` (`Busted!`)
        {
            let wcp = ts.checkpoint();
            if ts.eat_phrase(&[
                "words", "in", "the", "name", "with", "the", "most", "words", "among",
            ]) && let Ok(flt) = try_parse(ts, parse_object_filter)
                && !flt.is_empty()
            {
                return Ok(ValueExpr::MaxWordsInNameAmong(Box::new(flt)));
            }
            ts.restore(wcp);
        }
        // `the number of different subtypes other than creature types among cards in <zone>` (`Subgoyf`)
        {
            let scp = ts.checkpoint();
            if ts.eat_phrase(&[
                "different",
                "subtypes",
                "other",
                "than",
                "creature",
                "types",
                "among",
                "cards",
                "in",
            ]) && let Ok(zone) = try_parse(ts, parse_zone_ref)
            {
                return Ok(ValueExpr::DistinctNonCreatureSubtypesInZone(zone));
            }
            ts.restore(scp);
        }
        // `the number of words in <subj>'s name` (`How Is This a Par Three?!`)
        {
            let wcp = ts.checkpoint();
            if ts.eat_phrase(&["words", "in"])
                && let Some(subj) = eat_wave9_possessive_subject(ts)
                && ts.eat_word("name")
            {
                return Ok(ValueExpr::WordsInName(Box::new(subj)));
            }
            ts.restore(wcp);
        }
        // `the number of times a capital letter appears in <subj>'s rules text` (`capital offense`)
        {
            let ccp = ts.checkpoint();
            if ts.eat_phrase(&["times", "a", "capital", "letter", "appears", "in"])
                && let Some(subj) = eat_wave9_possessive_subject(ts)
                && ts.eat_phrase(&["rules", "text"])
            {
                return Ok(ValueExpr::CapitalLettersInRulesText(Box::new(subj)));
            }
            ts.restore(ccp);
        }
        // `the number of times the letter of your choice appears in <subj>'s name` (`When Fluffy Bunnies Attack`)
        {
            let lcp = ts.checkpoint();
            if ts.eat_phrase(&[
                "times", "the", "letter", "of", "your", "choice", "appears", "in",
            ]) && let Some(subj) = eat_wave9_possessive_subject(ts)
                && ts.eat_word("name")
            {
                return Ok(ValueExpr::LetterCountInName(Box::new(subj)));
            }
            ts.restore(lcp);
        }
        // `the number of punctuation marks in <subj>'s text box` (`Punctuate`)
        {
            let pcp = ts.checkpoint();
            if ts.eat_phrase(&["punctuation", "marks", "in"])
                && let Some(subj) = eat_wave9_possessive_subject(ts)
                && ts.eat_phrase(&["text", "box"])
            {
                return Ok(ValueExpr::PunctuationMarksInTextBox(Box::new(subj)));
            }
            ts.restore(pcp);
        }
        // `the number of <Faction> watermarks among <flt>` (`Knight of the Widget`)
        {
            let wcp = ts.checkpoint();
            let mut parts = Vec::new();
            while parts.len() < 6 {
                if ts
                    .peek_word()
                    .is_some_and(|w| w.eq_ignore_ascii_case("watermarks"))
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
                && ts.eat_phrase(&["watermarks", "among"])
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
        {
            let acp = ts.checkpoint();
            let is_opp = if ts.eat_phrase(&["your", "opponents"]) || ts.eat_word("opponents") {
                Some(true)
            } else if ts.eat_word("players") {
                Some(false)
            } else {
                None
            };
            if let Some(opponents_only) = is_opp
                && ts.eat_word("whose")
                && let Ok(cond) = try_parse(ts, parse_player_whose_condition)
            {
                return Ok(ValueExpr::CountPlayersWithCondition {
                    opponents_only,
                    condition: Box::new(cond),
                });
            }
            ts.restore(acp);
        }
        {
            let gcp = ts.checkpoint();
            if ts.eat_phrase(&["graveyards", "with"])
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
            let dcp = ts.checkpoint();
            if ts.eat_phrase(&["unlocked", "doors", "among"])
                && let Ok(flt) = try_parse(ts, parse_object_filter)
            {
                return Ok(ValueExpr::Count(Box::new(flt)));
            }
            ts.restore(dcp);
        }
        {
            let rcp = ts.checkpoint();
            if ts.eat_phrase(&["times", "this", "ability"])
                && ts.eat_word("has")
                && ts.eat_phrase(&["resolved", "this", "turn"])
            {
                return Ok(ValueExpr::PriorActionCount(
                    PriorActionKind::AbilityResolutionsThisTurn,
                ));
            }
            ts.restore(rcp);
        }
        if ts.eat_phrase(&["creatures", "that", "died", "this", "way"]) {
            return Ok(ValueExpr::Count(Box::new(ObjectFilter {
                any_types: CardTypeMask::CREATURE,
                predicates: vec![FilterPredicate::AffectedByPriorAction(
                    PriorActionKind::DestroyedThisWay,
                )],
                ..Default::default()
            })));
        }
        if let Some(val) = parse_coins_heads_count(ts, "coins") {
            return Ok(val);
        }
        {
            let fcp = ts.checkpoint();
            if (ts.eat_phrase(&["coin", "flips"]) || ts.eat_word("flips")) && ts.eat_word("you") {
                if ts.eat_any_word(&["win", "won"]) {
                    return Ok(ValueExpr::CoinsHeadsCount);
                }
                if ts.eat_any_word(&["lose", "lost"]) {
                    return Ok(ValueExpr::CoinsTailsCount);
                }
            }
            ts.restore(fcp);
        }
        {
            let tcp = ts.checkpoint();
            if ts.eat_word("coins") {
                let _ = ts.eat_phrase(&["flipped", "this", "way"]);
                if ts.eat_any_phrase(&[
                    &["that", "came", "up", "tails"],
                    &["that", "comes", "up", "tails"],
                    &["that", "come", "up", "tails"],
                ]) {
                    return Ok(ValueExpr::CoinsTailsCount);
                }
            }
            ts.restore(tcp);
        }
        if let Some(val) = parse_modes_chosen_count(ts, "times") {
            return Ok(val);
        }
        if let Some(val) = parse_ring_tempted_count(ts, "times") {
            return Ok(val);
        }
        if ts.eat_phrase(&["different", "results"]) {
            return Ok(ValueExpr::DieRollDistinctResults);
        }
        if ts.eat_phrase(&["those", "card", "types"]) {
            return Ok(ValueExpr::ThoseCardTypesCount);
        }
        if ts.eat_any_phrase(&[
            &["unique", "vowels", "on", "that", "name", "sticker"],
            &["unique", "vowels", "on", "that", "sticker"],
        ]) {
            return Ok(ValueExpr::UniqueVowelsOnSticker);
        }
        // `the number of <ch>'s in name stickers on <subj>` (`_____ Balls of Fire`, `Make a _____ Splash`)
        {
            let lcp = ts.checkpoint();
            let letter_opt = if let Some(w) = ts.peek_word() {
                let bytes = w.as_bytes();
                if bytes.len() == 3
                    && bytes[0].is_ascii_alphabetic()
                    && bytes[1] == b'\''
                    && bytes[2].eq_ignore_ascii_case(&b's')
                {
                    let ch = (bytes[0] as char).to_ascii_uppercase();
                    ts.next_word();
                    Some(ch)
                } else if bytes.len() == 1 && bytes[0].is_ascii_alphabetic() {
                    let ch = (bytes[0] as char).to_ascii_uppercase();
                    ts.next_word();
                    if ts.eat_word("'s") { Some(ch) } else { None }
                } else {
                    None
                }
            } else {
                None
            };
            if let Some(letter) = letter_opt
                && ts.eat_phrase(&["in", "name", "stickers", "on"])
                && let Ok(subject) = try_parse(ts, parse_subject_ref)
            {
                return Ok(ValueExpr::LetterCountInNameStickers {
                    subject: Box::new(subject),
                    letter,
                });
            }
            ts.restore(lcp);
        }
        // `the number of cards [you] removed from the draft with cards named <Name>` (`Cogwork Grinder`)
        {
            let dcp = ts.checkpoint();
            if ts.eat_word("cards") {
                let _ = ts.eat_word("you");
                if ts.eat_phrase(&["removed", "from", "the", "draft"])
                    && ts.eat_phrase(&["with", "cards", "named"])
                    && let Some(name) = parse_one_proper_card_name(ts)
                {
                    return Ok(ValueExpr::CardsRemovedFromDraftWithCardsNamed(name));
                }
            }
            ts.restore(dcp);
        }
        // `the number of items <player> revealed` (`Goblin Game`)
        {
            let icp = ts.checkpoint();
            if ts.eat_word("items")
                && let Ok(player) = try_parse(ts, parse_player_ref)
                && ts.eat_word("revealed")
            {
                return Ok(ValueExpr::ItemsRevealed(player));
            }
            ts.restore(icp);
        }
        if let Some(val) = parse_commander_cast_count(ts, "times") {
            return Ok(val);
        }
        if let Some(val) = parse_times_descended(ts, "times") {
            return Ok(val);
        }
        if let Some(val) = parse_times_attacked_this_turn(ts, "times") {
            return Ok(val);
        }
        if let Some(val) = parse_matching_chosen_colors(ts, &["chosen", "colors"])
            .or_else(|| parse_matching_chosen_colors(ts, &["the", "chosen", "colors"]))
        {
            return Ok(val);
        }
        if let Some(val) = parse_keyword_numeric_value(ts, "points") {
            return Ok(val);
        }
        if let Some(val) = parse_creatures_left_bf_this_turn(ts, "creatures") {
            return Ok(val);
        }
        if let Some(val) = parse_unspent_mana_count(ts) {
            return Ok(val);
        }
        if ts.eat_phrase(&["creatures", "in", "your", "party"]) {
            return Ok(ValueExpr::PartySize(PlayerRef::You));
        }
        if let Some(val) = parse_color_chroma(ts, "symbols") {
            return Ok(val);
        }
        if ts.eat_phrase(&["counters", "removed", "this", "way"]) {
            return Ok(ValueExpr::PriorActionCount(
                PriorActionKind::CountersRemovedThisWay,
            ));
        }
        {
            let acp = ts.checkpoint();
            if ts.eat_phrase(&["counters", "among"]) {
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
            ts.restore(acp);
        }
        if ts.eat_phrase(&["different", "mana", "values", "among", "cards", "in"])
            && let Ok(zref) = try_parse(ts, parse_zone_ref)
        {
            return Ok(ValueExpr::DistinctManaValues(zref));
        }
        {
            let mv_cp = ts.checkpoint();
            if ts.eat_phrase(&["different", "mana", "values", "among"])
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
            if ts.eat_phrase(&["different", "mana", "costs", "among"])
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
            if ts.eat_phrase(&["different", "powers", "among"])
                && let Ok(mut flt) = try_parse(ts, parse_object_filter)
            {
                flt.flags = flt.flags.union(FilterFlags::DIFFERENT_POWERS);
                return Ok(ValueExpr::Count(Box::new(flt)));
            }
            ts.restore(dp_cp);
        }
        if ts.eat_phrase(&["cards", "in", "all", "players'", "hands"]) {
            return Ok(ValueExpr::Count(Box::new(ObjectFilter {
                any_card: true,
                zones: vec![ZoneRef {
                    zone: ZoneKind::Hand,
                    owner: ZoneOwner::All,
                }],
                ..Default::default()
            })));
        }
        {
            let cp_cp = ts.checkpoint();
            let _ = ts.eat_word("different");
            if ts.eat_phrase(&["color", "pairs", "among"])
                && let Ok(mut flt) = try_parse(ts, parse_object_filter)
            {
                if ts.eat_phrase(&["that", "are", "exactly", "two", "colors"]) {
                    flt.predicates.push(FilterPredicate::ExactColorCount(2));
                }
                return Ok(ValueExpr::DistinctColorPairsAmong(Box::new(flt)));
            }
            ts.restore(cp_cp);
        }
        if ts.eat_phrase(&["colors", "among"]) {
            if let Ok(mut flt) = try_parse(ts, parse_object_filter) {
                let acp = ts.checkpoint();
                if ts.eat_word("and")
                    && let Ok(other) = try_parse(ts, parse_object_filter)
                {
                    flt = ObjectFilter {
                        predicates: vec![FilterPredicate::AnyOf(vec![flt, other])],
                        ..Default::default()
                    };
                } else {
                    ts.restore(acp);
                }
                return Ok(ValueExpr::ColorCount(Box::new(SubjectRef::Group(
                    Box::new(flt),
                ))));
            }
            if let Ok(subj) = try_parse(ts, parse_subject_ref) {
                return Ok(ValueExpr::ColorCount(Box::new(subj)));
            }
        }
        {
            let c2cp = ts.checkpoint();
            if ts.eat_word("colors")
                && let Ok(subj) = try_parse(ts, parse_subject_ref)
                && ts.eat_any_word(&["is", "are", "was", "were"])
            {
                return Ok(ValueExpr::ColorCount(Box::new(subj)));
            }
            ts.restore(c2cp);
        }
        {
            let kcp = ts.checkpoint();
            if ts.eat_word("times")
                && (ts.eat_tilde() || ts.eat_word("it") || ts.eat_phrase(&["that", "spell"]))
            {
                if ts.eat_phrase(&["was", "kicked"]) {
                    return Ok(ValueExpr::TimesKicked);
                }
                if ts.eat_phrase(&["has", "mutated"]) {
                    return Ok(ValueExpr::MutatedCount);
                }
            }
            ts.restore(kcp);
        }
        // `the number of [different] kinds of counters (among|on) (<flt> | <subj>)`
        if let Some(val) = parse_distinct_counter_kinds(
            ts,
            &[
                &["kinds", "of", "counters", "among"],
                &["kinds", "of", "counters", "on"],
            ],
        ) {
            return Ok(val);
        }
        // `the number of <counter_kind> counters among <flt|players|players and permanents>`
        {
            let kcp = ts.checkpoint();
            if let Ok(kind) = try_parse(ts, parse_counter_kind)
                && ts.eat_any_word(&["counters", "counter"])
                && ts.eat_word("among")
            {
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
                if ts.eat_word("players") || ts.eat_phrase(&["all", "players"]) {
                    return Ok(ValueExpr::CounterCount {
                        subject: Box::new(SubjectRef::Player(PlayerRef::EachPlayer)),
                        kind,
                    });
                }
                if let Ok(flt) = try_parse(ts, parse_object_filter) {
                    return Ok(ValueExpr::CounterCount {
                        subject: Box::new(SubjectRef::All(Box::new(flt))),
                        kind,
                    });
                }
            }
            ts.restore(kcp);
        }
        // `the number of abilities from among <kw_list> (that <filter> (have|has) | [found] among <filter>)`
        {
            let kw_cp = ts.checkpoint();
            if ts.eat_phrase(&["abilities", "from", "among"])
                && let Ok((kws, _)) = try_parse(ts, parse_keyword_list)
            {
                let fcp = ts.checkpoint();
                if ts.eat_word("that")
                    && let Ok(flt) = try_parse(ts, parse_object_filter)
                    && ts.eat_any_word(&["have", "has"])
                {
                    return Ok(ValueExpr::KeywordsAmongListCount {
                        filter: Box::new(flt),
                        keywords: kws.into_iter().map(|k| k.kind).collect(),
                    });
                }
                ts.restore(fcp);
                if (ts.eat_phrase(&["found", "among"]) || ts.eat_word("among"))
                    && let Ok(flt) = try_parse(ts, parse_object_filter)
                {
                    return Ok(ValueExpr::KeywordsAmongListCount {
                        filter: Box::new(flt),
                        keywords: kws.into_iter().map(|k| k.kind).collect(),
                    });
                }
            }
            ts.restore(kw_cp);
        }
        // `the number of spells <player> [have/has] cast [from anywhere other than <poss> hand] this turn`
        {
            let scp = ts.checkpoint();
            if ts.eat_word("spells") {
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
                        return Ok(turn_event(TurnEventKind::SpellCast, player));
                    }
                }
            }
            ts.restore(scp);
        }
        // `the number of counters on <subj>` / `the number of counters it had on it`
        {
            let bcp = ts.checkpoint();
            if ts.eat_any_word(&["counters", "counter"]) {
                if ts.eat_phrase(&["it", "had", "on", "it"]) {
                    return Ok(ValueExpr::CounterCount {
                        subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::It)),
                        kind: CounterKind::Any,
                    });
                }
                if ts.eat_word("on")
                    && let Ok(subject) = try_parse(ts, parse_subject_ref)
                {
                    return Ok(ValueExpr::CounterCount {
                        subject: Box::new(subject),
                        kind: CounterKind::Any,
                    });
                }
                if let Some(val) = parse_counters_put_this_turn(ts, CounterKind::Any) {
                    return Ok(val);
                }
            }
            ts.restore(bcp);
        }
        if ts.eat_phrase(&["colors", "of", "mana", "spent", "to", "cast"])
            && (ts.eat_tilde() || ts.eat_word("it"))
        {
            return Ok(ValueExpr::ColorsOfManaSpent);
        }
        if ts.eat_phrase(&["creatures", "that", "convoked"]) && ts.eat_tilde() {
            return Ok(ValueExpr::ConvokedCount);
        }
        if ts.eat_phrase(&["attractions", "you've", "visited", "this", "turn"]) {
            return Ok(ValueExpr::VisitedAttractionsThisTurn);
        }
        if ts.eat_phrase(&["opponents", "you", "have"]) {
            return Ok(ValueExpr::OpponentsCount);
        }
        if ts.eat_any_phrase(&[
            &["players", "who", "have", "lost", "the", "game"],
            &["players", "who", "lost", "the", "game"],
        ]) {
            return Ok(ValueExpr::PlayersWhoLostGame);
        }
        {
            let pcp = ts.checkpoint();
            let opp_only =
                if ts.eat_any_phrase(&[&["your", "opponents", "who"], &["opponents", "who"]]) {
                    Some(true)
                } else if ts.eat_phrase(&["players", "who"]) {
                    Some(false)
                } else {
                    None
                };
            if let Some(opponents_only) = opp_only
                && let Ok(cond) = try_parse(ts, parse_player_who_condition)
            {
                return Ok(ValueExpr::CountPlayersWithCondition {
                    opponents_only,
                    condition: Box::new(cond),
                });
            }
            ts.restore(pcp);
        }
        // `the number of [your] opponents/players [that/who were] dealt [combat] damage (this turn | [this way])`
        // `the number of [your] opponents with <N> or more cards in hand`
        {
            let dcp = ts.checkpoint();
            let _ = ts.eat_word("your");
            let opp_only = if ts.eat_word("opponents") {
                Some(true)
            } else if ts.eat_word("players") {
                Some(false)
            } else {
                None
            };
            if let Some(opponents_only) = opp_only {
                let bcp = ts.checkpoint();
                if ts.eat_phrase(&["being", "attacked"]) {
                    return Ok(ValueExpr::PlayersBeingAttackedCount { opponents_only });
                }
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
                    if ts.eat_phrase(&["attacked", "this", "turn"]) {
                        return Ok(ValueExpr::PlayersAttackedThisTurn {
                            attacker: actor,
                            opponents_only,
                        });
                    }
                }
                ts.restore(bcp);
                let _ = ts.eat_any_phrase(&[&["that", "were"], &["who", "were"]]);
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
                        && ts.eat_phrase(&["damage", "this", "way"])
                        && !ts.peek_word().is_some_and(|w| {
                            w.eq_ignore_ascii_case("by") || w.eq_ignore_ascii_case("this")
                        })
                    {
                        return Ok(ValueExpr::OpponentsDealtDamageThisWay { combat_only });
                    }
                }
                ts.restore(bcp);
                if ts.eat_word("with")
                    && let Some(n) = ts.next_number(false)
                    && ts.eat_phrase(&["or", "more", "cards", "in", "hand"])
                {
                    return Ok(ValueExpr::CountPlayersWithCondition {
                        opponents_only,
                        condition: Box::new(ConditionExpr::Compare {
                            lhs: Box::new(player_stat(
                                PlayerRef::ThatPlayer,
                                PlayerStatKind::CardsInHand,
                            )),
                            op: CompareOp::Ge,
                            rhs: Box::new(ValueExpr::Const(n)),
                        }),
                    });
                }
                ts.restore(bcp);
                let _ = ts.eat_phrase(&["in", "the", "game"]);
                if !ts.peek_word().is_some_and(|w| {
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
            ts.restore(dcp);
        }
        {
            let hcp = ts.checkpoint();
            if ts.eat_phrase(&["cards", "in", "the", "hand", "of"]) {
                if eat_opponent_with_most_cards_in_hand(ts) {
                    return Ok(player_stat(
                        PlayerRef::OpponentWithMostCardsInHand,
                        PlayerStatKind::CardsInHand,
                    ));
                }
                if let Ok(player) = try_parse(ts, parse_player_ref) {
                    return Ok(player_stat(player, PlayerStatKind::CardsInHand));
                }
            }
            ts.restore(hcp);
        }
        {
            let hcp = ts.checkpoint();
            if ts.eat_phrase(&["cards", "in"])
                && let Some(player) = eat_possessive_player(ts)
                && ts.eat_word("hand")
            {
                return Ok(player_stat(player, PlayerStatKind::CardsInHand));
            }
            ts.restore(hcp);
        }
        if let Some(val) = parse_cards_put_into_graveyard_this_turn(ts, "cards") {
            return Ok(val);
        }
        {
            let dcp = ts.checkpoint();
            if ts.eat_word("cards") {
                if ts.eat_any_phrase(&[
                    &["drawn", "this", "way"],
                    &["they", "drew", "this", "way"],
                    &["you", "drew", "this", "way"],
                    &["that", "player", "drew", "this", "way"],
                ]) {
                    return Ok(ValueExpr::PriorActionCount(PriorActionKind::ThatMany));
                }
                if let Some(player) = eat_turn_event_actor(ts) {
                    if ts.eat_phrase(&["drawn", "this", "turn"]) {
                        return Ok(turn_event(TurnEventKind::CardDrawn, Some(player)));
                    }
                    if ts.eat_phrase(&["discarded", "this", "turn"]) {
                        return Ok(turn_event(TurnEventKind::CardDiscarded, Some(player)));
                    }
                    if ts.eat_word("discarded") {
                        let _ = ts.eat_phrase(&["this", "way"]);
                        return Ok(ValueExpr::PlayerPriorActionCount {
                            player,
                            action: PriorActionKind::DiscardedThisWay,
                        });
                    }
                }
            }
            ts.restore(dcp);
        }
        if ts.eat_phrase(&["cards", "looked", "at", "while", "scrying", "this", "way"]) {
            return Ok(ValueExpr::PriorActionCount(
                PriorActionKind::LookedAtScryingThisWay,
            ));
        }
        {
            let rcp = ts.checkpoint();
            if ts.eat_phrase(&["cards", "revealed"]) {
                let _ = ts.eat_phrase(&["this", "way"]);
                if ts.is_eof()
                    || matches!(
                        ts.peek().map(|t| &t.kind),
                        Some(TokenKind::Period | TokenKind::Comma | TokenKind::Semicolon)
                    )
                {
                    return Ok(ValueExpr::PriorActionCount(
                        PriorActionKind::RevealedThisWay,
                    ));
                }
            }
            ts.restore(rcp);
        }
        {
            let dcp = ts.checkpoint();
            if ts.eat_phrase(&["basic", "land", "types"])
                && let Some(player) = eat_domain_lands_player(ts)
            {
                return Ok(ValueExpr::DomainCount(player));
            }
            ts.restore(dcp);
        }
        if ts.eat_any_phrase(&[
            &["card", "types", "among", "cards", "in"],
            &["permanent", "types", "among", "cards", "in"],
        ]) {
            let zone = parse_zone_ref(ts)?;
            return Ok(ValueExpr::DistinctCardTypes(zone));
        }
        {
            let ctcp = ts.checkpoint();
            let _ = ts.eat_word("different");
            if ts.eat_phrase(&["card", "types", "among"]) {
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
                    return Ok(ValueExpr::DistinctCardTypesAmong(Box::new(domain)));
                }
            }
            ts.restore(ctcp);
        }
        {
            let ctcp = ts.checkpoint();
            if ts.eat_phrase(&["card", "types"])
                && let Ok(flt) = try_parse(ts, parse_object_filter)
                && ts.eat_any_word(&["has", "have"])
            {
                return Ok(ValueExpr::DistinctCardTypesAmong(Box::new(flt)));
            }
            ts.restore(ctcp);
        }
        // `the number of [different] <subtype_kind> types among <filter>`
        {
            let st_cp = ts.checkpoint();
            let _ = ts.eat_word("different");
            if let Some(category) = eat_subtype_category_word(ts)
                && ts.eat_phrase(&["types", "among"])
                && let Ok(flt) = try_parse(ts, parse_object_filter)
            {
                return Ok(ValueExpr::DistinctSubtypesAmong {
                    filter: Box::new(flt),
                    category,
                });
            }
            ts.restore(st_cp);
        }
        // `the number of supertypes, card types, and subtypes <subject> has`
        {
            let tt_cp = ts.checkpoint();
            if ts.eat_word("supertypes")
                && ts.eat_comma()
                && ts.eat_phrase(&["card", "types"])
                && ts.eat_comma()
                && ts.eat_phrase(&["and", "subtypes"])
                && let Ok(subj) = try_parse(ts, parse_subject_ref)
                && ts.eat_any_word(&["has", "have"])
            {
                return Ok(ValueExpr::TotalTypesAndSubtypes(Box::new(subj)));
            }
            ts.restore(tt_cp);
        }
        // `the number of [differently named] dungeons <player> completed [this game]`
        {
            let dg_cp = ts.checkpoint();
            let distinct = ts.eat_phrase(&["differently", "named"]);
            if ts.eat_word("dungeons")
                && let Some(player) = eat_turn_event_actor(ts)
                && ts.eat_word("completed")
            {
                let _ = ts.eat_phrase(&["this", "game"]);
                return Ok(ValueExpr::DungeonsCompleted { player, distinct });
            }
            ts.restore(dg_cp);
        }
        // `the number of <kind> counters on <subj>` / `the number of <kind> counters <player> have/has` / `removed this way`
        {
            let ccp = ts.checkpoint();
            if let Ok(kind) = try_parse(ts, parse_counter_kind)
                && ts.eat_any_word(&["counters", "counter"])
            {
                if ts.eat_phrase(&["removed", "this", "way"]) {
                    return Ok(ValueExpr::PriorActionCount(
                        PriorActionKind::CountersRemovedThisWay,
                    ));
                }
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
                if let Some(val) = parse_counters_put_this_turn(ts, kind) {
                    return Ok(val);
                }
            }
            ts.restore(ccp);
        }
        if let Some(val) = parse_votes_count(ts, "votes") {
            return Ok(val);
        }
        let mut flt = parse_object_filter(ts)?;
        eat_counted_filter_tails(ts, &mut flt);
        let flt = match parse_counted_filter_value_tail(ts, flt) {
            Ok(val) => return Ok(val),
            Err(flt) => *flt,
        };
        // Optional trailing `at that time` / `as you cast ~` / `as this ability resolves`
        let _ = ts.eat_any_phrase(&[
            &["at", "that", "time"],
            &["as", "this", "ability", "resolves"],
        ]) || (ts.eat_phrase(&["as", "you", "cast"]) && ts.eat_tilde());
        return Ok(ValueExpr::Count(Box::new(flt)));
    }

    // `the [tapped/sacrificed/exiled/...] <noun>'s <power|toughness|mana value>`
    {
        let cp = ts.checkpoint();
        if ts.eat_any_word(&["the", "that"]) {
            let anaph = if ts.eat_word("sacrificed") {
                AnaphoraRef::SacrificedObject
            } else if ts.eat_word("exiled") {
                AnaphoraRef::ExiledObject
            } else if ts.eat_word("destroyed") {
                AnaphoraRef::DestroyedObject
            } else if ts.eat_word("discarded") {
                AnaphoraRef::DiscardedObject
            } else if ts.eat_word("revealed") {
                AnaphoraRef::RevealedCard
            } else {
                let _ = ts.eat_any_word(&[
                    "tapped",
                    "attacking",
                    "blocking",
                    "blocked",
                    "unblocked",
                    "chosen",
                ]);
                AnaphoraRef::ThatObject
            };
            let _ = ts.eat_any_word(&["creature", "nonland", "instant", "sorcery"]);
            if let Some(noun) = ts.peek_word()
                && noun.ends_with("'s")
            {
                ts.next_word();
                if let Some(stat) = parse_stat_word(ts) {
                    return Ok(obj_stat(SubjectRef::Anaphora(anaph), stat));
                }
            }
        }
        ts.restore(cp);
    }

    // `its/their base power` / `its/their base toughness`
    const BASE_STAT_TABLE: &[(&[&str], StatKind)] = &[
        (&["its", "base", "power"], StatKind::Power),
        (&["their", "base", "power"], StatKind::Power),
        (&["its", "base", "toughness"], StatKind::Toughness),
        (&["their", "base", "toughness"], StatKind::Toughness),
    ];
    if let Some(stat) = eat_table(ts, BASE_STAT_TABLE) {
        return Ok(obj_stat(SubjectRef::Anaphora(AnaphoraRef::It), stat));
    }

    // `~'s power` / `~'s toughness` / `~'s loyalty` / `that creature's power` / `that creature's toughness`
    {
        let cp = ts.checkpoint();
        if ts.eat_tilde() {
            let _ = ts.eat_word("'s");
            let self_stat = if ts.eat_word("power") {
                Some(obj_stat(SubjectRef::SelfObject, StatKind::Power))
            } else if ts.eat_word("toughness") {
                Some(obj_stat(SubjectRef::SelfObject, StatKind::Toughness))
            } else if ts.eat_word("loyalty") {
                Some(ValueExpr::CounterCount {
                    subject: Box::new(SubjectRef::SelfObject),
                    kind: CounterKind::Loyalty,
                })
            } else if ts.eat_word("intensity") {
                Some(ValueExpr::ObjectIntensity(Box::new(SubjectRef::SelfObject)))
            } else {
                None
            };
            if let Some(val) = self_stat {
                let tcp = ts.checkpoint();
                if !ts.eat_phrase(&["as", "this", "ability", "resolves"])
                    && !(ts.eat_phrase(&["as", "you", "cast"]) && ts.eat_tilde())
                {
                    ts.restore(tcp);
                }
                return Ok(val);
            }
        }
        ts.restore(cp);
    }
    const ANAPHORA_STAT_TABLE: &[(&[&str], AnaphoraRef, StatKind)] = &[
        (
            &["equipped", "creature's", "power"],
            AnaphoraRef::EquippedCreature,
            StatKind::Power,
        ),
        (
            &["enchanted", "creature's", "power"],
            AnaphoraRef::EnchantedCreature,
            StatKind::Power,
        ),
        (
            &["equipped", "creature's", "toughness"],
            AnaphoraRef::EquippedCreature,
            StatKind::Toughness,
        ),
        (
            &["enchanted", "creature's", "toughness"],
            AnaphoraRef::EnchantedCreature,
            StatKind::Toughness,
        ),
        (
            &["equipped", "creature's", "mana", "value"],
            AnaphoraRef::EquippedCreature,
            StatKind::ManaValue,
        ),
        (
            &["enchanted", "creature's", "mana", "value"],
            AnaphoraRef::EnchantedCreature,
            StatKind::ManaValue,
        ),
        (
            &["enchanted", "permanent's", "mana", "value"],
            AnaphoraRef::EnchantedPermanent,
            StatKind::ManaValue,
        ),
        (
            &["that", "creature's", "power"],
            AnaphoraRef::ThatCreature,
            StatKind::Power,
        ),
        (
            &["that", "creature", "card's", "power"],
            AnaphoraRef::ThatCreature,
            StatKind::Power,
        ),
        (
            &["that", "permanent's", "power"],
            AnaphoraRef::ThatCreature,
            StatKind::Power,
        ),
        (
            &["that", "spell's", "power"],
            AnaphoraRef::ThatCreature,
            StatKind::Power,
        ),
        (
            &["that", "card's", "power"],
            AnaphoraRef::ThatCreature,
            StatKind::Power,
        ),
        (
            &["that", "creature's", "toughness"],
            AnaphoraRef::ThatCreature,
            StatKind::Toughness,
        ),
        (
            &["that", "creature", "card's", "toughness"],
            AnaphoraRef::ThatCreature,
            StatKind::Toughness,
        ),
        (
            &["that", "permanent's", "toughness"],
            AnaphoraRef::ThatCreature,
            StatKind::Toughness,
        ),
        (
            &["that", "spell's", "toughness"],
            AnaphoraRef::ThatCreature,
            StatKind::Toughness,
        ),
        (
            &["that", "card's", "toughness"],
            AnaphoraRef::ThatCreature,
            StatKind::Toughness,
        ),
        (
            &["that", "card's", "mana", "value"],
            AnaphoraRef::ThatCard,
            StatKind::ManaValue,
        ),
        (
            &["that", "nonland", "card's", "mana", "value"],
            AnaphoraRef::ThatCard,
            StatKind::ManaValue,
        ),
        (
            &["that", "creature", "card's", "mana", "value"],
            AnaphoraRef::ThatCard,
            StatKind::ManaValue,
        ),
        (
            &["that", "spell's", "mana", "value"],
            AnaphoraRef::ThatCard,
            StatKind::ManaValue,
        ),
        (
            &["that", "creature's", "mana", "value"],
            AnaphoraRef::ThatCard,
            StatKind::ManaValue,
        ),
        (
            &["that", "permanent's", "mana", "value"],
            AnaphoraRef::ThatCard,
            StatKind::ManaValue,
        ),
        (
            &["that", "enchantment's", "mana", "value"],
            AnaphoraRef::ThatCard,
            StatKind::ManaValue,
        ),
        (
            &["that", "artifact's", "mana", "value"],
            AnaphoraRef::ThatCard,
            StatKind::ManaValue,
        ),
        (
            &["that", "planeswalker's", "mana", "value"],
            AnaphoraRef::ThatCard,
            StatKind::ManaValue,
        ),
        (
            &["that", "saga's", "mana", "value"],
            AnaphoraRef::ThatCard,
            StatKind::ManaValue,
        ),
    ];
    for &(phrase, anaph, stat) in ANAPHORA_STAT_TABLE {
        if ts.eat_phrase(phrase) {
            return Ok(obj_stat(SubjectRef::Anaphora(anaph), stat));
        }
    }
    // `target [nonland] <noun>'s mana value/power/toughness`
    {
        let tcp = ts.checkpoint();
        if ts.eat_word("target") {
            let nonland = ts.eat_word("nonland");
            let mut flt_opt = if ts.eat_word("permanent's") {
                Some(ObjectFilter {
                    any_permanent: true,
                    ..Default::default()
                })
            } else if ts.eat_word("creature's") {
                Some(ObjectFilter {
                    any_types: CardTypeMask::CREATURE,
                    ..Default::default()
                })
            } else if ts.eat_word("spell's") {
                Some(ObjectFilter {
                    any_spell: true,
                    ..Default::default()
                })
            } else if ts.eat_word("artifact's") {
                Some(ObjectFilter {
                    any_types: CardTypeMask::ARTIFACT,
                    ..Default::default()
                })
            } else if ts.eat_word("enchantment's") {
                Some(ObjectFilter {
                    any_types: CardTypeMask::ENCHANTMENT,
                    ..Default::default()
                })
            } else if ts.eat_word("card's") {
                Some(ObjectFilter {
                    any_card: true,
                    ..Default::default()
                })
            } else {
                None
            };
            if let Some(ref mut flt) = flt_opt
                && let Some(stat) = parse_stat_word(ts)
            {
                if nonland {
                    flt.forbidden_types = CardTypeMask::LAND;
                }
                return Ok(obj_stat(
                    SubjectRef::TargetObject {
                        filter: Box::new(flt.clone()),
                        count: TargetCount::Exact(1),
                        another: false,
                    },
                    stat,
                ));
            }
        }
        ts.restore(tcp);
    }

    // `(its | ~'s | that creature's | ...) [total] <keyword> value`
    {
        let kcp = ts.checkpoint();
        let subj = if ts.eat_word("its") {
            Some(SubjectRef::Anaphora(AnaphoraRef::It))
        } else if ts.eat_tilde() && ts.eat_word("'s") {
            Some(SubjectRef::SelfObject)
        } else if ts.eat_any_phrase(&[&["that", "creature's"], &["the", "creature's"]]) {
            Some(SubjectRef::Anaphora(AnaphoraRef::ThatCreature))
        } else if ts.eat_phrase(&["equipped", "creature's"]) {
            Some(SubjectRef::Anaphora(AnaphoraRef::EquippedCreature))
        } else if ts.eat_phrase(&["enchanted", "creature's"]) {
            Some(SubjectRef::Anaphora(AnaphoraRef::EnchantedCreature))
        } else {
            None
        };
        if let Some(subject) = subj {
            let _ = ts.eat_word("total");
            if let Ok(kw) = try_parse(ts, crate::v2::keywords::parse_keyword_kind)
                && ts.eat_word("value")
            {
                return Ok(ValueExpr::KeywordNumericValue {
                    subject: Box::new(subject),
                    keyword: kw,
                });
            }
        }
        ts.restore(kcp);
    }

    // `its mana value` / `its power` / `its toughness` / `its loyalty` / `its intensity` / `his/her power/toughness`
    if ts.eat_phrase(&["its", "loyalty"]) {
        return Ok(ValueExpr::CounterCount {
            subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::It)),
            kind: CounterKind::Loyalty,
        });
    }
    if ts.eat_phrase(&["its", "intensity"]) {
        return Ok(ValueExpr::ObjectIntensity(Box::new(SubjectRef::Anaphora(
            AnaphoraRef::It,
        ))));
    }
    if ts.eat_phrase(&["that", "creature's", "intensity"]) {
        return Ok(ValueExpr::ObjectIntensity(Box::new(SubjectRef::Anaphora(
            AnaphoraRef::ThatCreature,
        ))));
    }
    if ts.eat_phrase(&["that", "card's", "intensity"]) {
        return Ok(ValueExpr::ObjectIntensity(Box::new(SubjectRef::Anaphora(
            AnaphoraRef::ThatCard,
        ))));
    }
    if ts.eat_phrase(&["that", "permanent's", "intensity"]) {
        return Ok(ValueExpr::ObjectIntensity(Box::new(SubjectRef::Anaphora(
            AnaphoraRef::ThatPermanent,
        ))));
    }
    if ts.eat_phrase(&["that", "spell's", "intensity"]) {
        return Ok(ValueExpr::ObjectIntensity(Box::new(SubjectRef::Anaphora(
            AnaphoraRef::ThatSpell,
        ))));
    }
    const PRONOUN_STAT_TABLE: &[(&[&str], StatKind)] = &[
        (&["its", "mana", "value"], StatKind::ManaValue),
        (&["its", "converted", "mana", "cost"], StatKind::ManaValue),
        (&["its", "power"], StatKind::Power),
        (&["his", "power"], StatKind::Power),
        (&["her", "power"], StatKind::Power),
        (&["its", "toughness"], StatKind::Toughness),
        (&["his", "toughness"], StatKind::Toughness),
        (&["her", "toughness"], StatKind::Toughness),
        (&["their", "toughness"], StatKind::Toughness),
        (&["their", "power"], StatKind::Power),
    ];
    if let Some(stat) = eat_table(ts, PRONOUN_STAT_TABLE) {
        return Ok(obj_stat(SubjectRef::Anaphora(AnaphoraRef::It), stat));
    }
    if ts.eat_phrase(&["that", "mana", "value"]) {
        return Ok(obj_stat(
            SubjectRef::Anaphora(AnaphoraRef::ThatObject),
            StatKind::ManaValue,
        ));
    }
    if ts.eat_phrase(&["that", "power"]) {
        return Ok(obj_stat(
            SubjectRef::Anaphora(AnaphoraRef::ThatCreature),
            StatKind::Power,
        ));
    }
    if ts.eat_phrase(&["that", "toughness"]) {
        return Ok(obj_stat(
            SubjectRef::Anaphora(AnaphoraRef::ThatCreature),
            StatKind::Toughness,
        ));
    }

    if ts.eat_phrase(&["the", "life", "lost", "this", "way"]) {
        return Ok(ValueExpr::PriorActionCount(
            PriorActionKind::LifeLostThisWay,
        ));
    }
    if ts.eat_phrase(&["the", "life", "gained", "this", "way"]) {
        return Ok(ValueExpr::PriorActionCount(
            PriorActionKind::LifeGainedThisWay,
        ));
    }
    if ts.eat_any_phrase(&[&["the", "difference"], &["that", "difference"]])
        && !ts
            .peek_word()
            .is_some_and(|w| w.eq_ignore_ascii_case("between"))
    {
        return Ok(ValueExpr::PriorDifference);
    }
    if ts.eat_any_phrase(&[&["the", "high", "bid"], &["the", "highest", "bid"]]) {
        return Ok(ValueExpr::HighBid);
    }
    if ts.eat_phrase(&["the", "first", "result"]) {
        return Ok(ValueExpr::DieRollResultIndex(1));
    }
    if ts.eat_phrase(&["the", "second", "result"]) {
        return Ok(ValueExpr::DieRollResultIndex(2));
    }
    if ts.eat_phrase(&["the", "result", "of", "a", "six-sided", "die", "roll"]) {
        return Ok(ValueExpr::FreshDieRoll { sides: 6 });
    }
    if ts.eat_any_phrase(&[
        &["the", "total", "of", "those", "results"],
        &["the", "result"],
        &["that", "result"],
        &["the", "other", "result"],
    ]) {
        return Ok(ValueExpr::PriorActionCount(PriorActionKind::DieRollResult));
    }
    {
        let gcp = ts.checkpoint();
        if ts.eat_phrase(&["the", "number"])
            && let Ok(player) = try_parse(ts, parse_player_ref)
            && ts.eat_word("guessed")
        {
            return Ok(ValueExpr::NumberGuessed(player));
        }
        ts.restore(gcp);
    }
    if ts.eat_any_phrase(&[
        &["the", "last", "chosen", "number"],
        &["the", "chosen", "number"],
    ]) || (!ts.peek_phrase(&["that", "number", "of"]) && ts.eat_phrase(&["that", "number"]))
    {
        return Ok(ValueExpr::Var(VarName::X));
    }
    {
        let ncp = ts.checkpoint();
        if ts.eat_phrase(&["the", "number"]) {
            let valid_follow = ts.is_eof()
                || matches!(
                    ts.peek().map(|t| &t.kind),
                    Some(TokenKind::Period | TokenKind::Comma | TokenKind::Semicolon)
                )
                || ts
                    .peek_word()
                    .is_some_and(|w| w.eq_ignore_ascii_case("and") || w.eq_ignore_ascii_case("or"));
            if valid_follow {
                return Ok(ValueExpr::Var(VarName::X));
            }
            ts.restore(ncp);
        }
    }
    if ts.eat_phrase(&["their", "total", "power"]) {
        return Ok(obj_stat(
            SubjectRef::Anaphora(AnaphoraRef::Them),
            StatKind::Power,
        ));
    }
    if ts.eat_phrase(&["their", "total", "toughness"]) {
        return Ok(obj_stat(
            SubjectRef::Anaphora(AnaphoraRef::Them),
            StatKind::Toughness,
        ));
    }
    if ts.eat_any_phrase(&[
        &["their", "total", "mana", "value"],
        &["those", "cards'", "total", "mana", "value"],
    ]) {
        return Ok(obj_stat(
            SubjectRef::Anaphora(AnaphoraRef::Them),
            StatKind::ManaValue,
        ));
    }
    // `the amount of mana they/that player paid` (`Tax Taker`)
    if ts.eat_any_phrase(&[
        &["the", "amount", "of", "mana", "they", "paid"],
        &["the", "amount", "of", "mana", "that", "player", "paid"],
    ]) {
        return Ok(ValueExpr::ManaPaidForTax);
    }

    // `that many` / `that much`
    if ts.eat_any_phrase(&[&["that", "many"], &["that", "much"]]) {
        return Ok(ValueExpr::PriorActionCount(PriorActionKind::ThatMany));
    }

    // `X`
    if ts.eat_word("x") {
        return Ok(ValueExpr::Var(VarName::X));
    }

    // Fractional half-integer literal (`½`, `2½`, `3½`, `19½`) or `one and one-half`
    if let Some(h) = ts.next_half_number() {
        return Ok(ValueExpr::HalfUnits(h));
    }
    if ts.eat_phrase(&["one", "and", "one-half"]) {
        return Ok(ValueExpr::HalfUnits(3));
    }

    // Constant integer or number word (with optional `ˣ` exponent or `plus <val>`)
    if let Some(n) = ts.next_number(false) {
        if ts.eat_word("ˣ") {
            return Ok(ValueExpr::Pow {
                base: n,
                exp: Box::new(ValueExpr::Var(VarName::X)),
            });
        }
        let pcp = ts.checkpoint();
        if ts.eat_word("plus")
            && let Ok(rhs) = try_parse(ts, parse_value_expr)
        {
            return Ok(ValueExpr::Add(Box::new(ValueExpr::Const(n)), Box::new(rhs)));
        }
        ts.restore(pcp);
        return Ok(ValueExpr::Const(n));
    }

    Err(ts.err("expected numeric value expression"))
}
