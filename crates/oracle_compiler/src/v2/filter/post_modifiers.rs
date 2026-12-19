//! Post-nominal modifiers for [`ObjectFilter`] (controller, owner, zone, stat bounds,
//! counter predicates, keywords, relative clauses).

use crate::ast::{
    CardTypeMask, ColorArity, ColorMask, CombatState, CompareOp, ControllerRelation, StatKind,
    SupertypeMask,
};
use crate::v2::ir::{
    AnaphoraRef, CharacteristicKind, FilterFlags, FilterPredicate, ObjectFilter, PlayerRef,
    PriorActionKind, SharedProperty, StatBound, StickerKind, SubjectRef, ValueExpr, ZoneKind,
    ZoneOwner, ZoneRef,
};
use crate::v2::lexer::TokenKind;
use crate::v2::parser::{PResult, TokenStream, opt, try_parse};
use crate::v2::value::parse_value_expr;
use crate::vocab::{Vocabulary, lookup_card_type, lookup_color, lookup_supertype};

use super::{
    eat_phrase_table, lookup_subtype_at, parse_counter_kind, parse_keyword_list,
    parse_keyword_spec, parse_object_filter, parse_player_ref, parse_subject_ref, parse_zone_ref,
    push_exclude_filter, push_shares_property, push_stat_bound, push_stat_bound_with_base,
    try_eat_subtype,
};

/// Parse a keyword list inside a filter, also supporting `[,] and/or <keyword>`
/// (e.g. `flying, first strike, and/or lifelink`).
pub(crate) fn parse_filter_keyword_list(
    ts: &mut TokenStream<'_>,
) -> PResult<(Vec<crate::v2::ir::KeywordSpec>, bool)> {
    let (mut kws, mut is_or) = parse_keyword_list(ts)?;
    loop {
        let cp = ts.checkpoint();
        let _ = ts.eat_comma();
        if ts.eat_word("and/or")
            && let Ok(next_kw) = try_parse(ts, parse_keyword_spec)
        {
            is_or = true;
            kws.push(next_kw);
            continue;
        }
        ts.restore(cp);
        break;
    }
    Ok((kws, is_or))
}

const CTRL_EARLY: &[(&[&str], ControllerRelation)] = &[
    (&["you", "don't", "control"], ControllerRelation::NotYou),
    (&["your", "team", "controls"], ControllerRelation::You),
    (
        &["the", "active", "player", "controls"],
        ControllerRelation::ActivePlayer,
    ),
    (
        &["active", "player", "controls"],
        ControllerRelation::ActivePlayer,
    ),
    (
        &["the", "defending", "player", "controls"],
        ControllerRelation::DefendingPlayer,
    ),
    (
        &["those", "opponents", "control"],
        ControllerRelation::Opponent,
    ),
    (
        &["that", "opponent", "controls"],
        ControllerRelation::Opponent,
    ),
    (
        &["defending", "player", "controls"],
        ControllerRelation::DefendingPlayer,
    ),
    (
        &["enchanted", "player", "controls"],
        ControllerRelation::EnchantedPlayer,
    ),
    (
        &["enchanted", "opponent", "controls"],
        ControllerRelation::EnchantedPlayer,
    ),
    (
        &["under", "enchanted", "player's", "control"],
        ControllerRelation::EnchantedPlayer,
    ),
    (
        &["under", "enchanted", "opponent's", "control"],
        ControllerRelation::EnchantedPlayer,
    ),
];

const COMBAT_PHRASES: &[(&[&str], CombatState)] = &[
    (&["that", "blocked", "this", "turn"], CombatState::Blocking),
    (
        &["that", "blocked", "this", "combat"],
        CombatState::Blocking,
    ),
    (
        &["it", "blocked", "this", "combat"],
        CombatState::BlockedBySelf,
    ),
    (
        &["it", "blocked", "this", "turn"],
        CombatState::BlockedBySelf,
    ),
    (
        &["that", "was", "blocked", "by", "it", "this", "combat"],
        CombatState::BlockedBySelf,
    ),
    (
        &["that", "attacked", "this", "combat"],
        CombatState::Attacking,
    ),
];

const PRIOR_ACTION_MID: &[(&[&str], PriorActionKind)] = &[
    (
        &["returned", "this", "way"],
        PriorActionKind::ReturnedThisWay,
    ),
    (
        &["sacrificed", "this", "way"],
        PriorActionKind::SacrificedThisWay,
    ),
    (
        &["revealed", "this", "way"],
        PriorActionKind::RevealedThisWay,
    ),
];

const CTRL_PLAYER_REF_MID: &[(&[&str], PlayerRef)] = &[
    (
        &["one", "of", "their", "opponents", "controls"],
        PlayerRef::ThatPlayersOpponents,
    ),
    (
        &["one", "of", "that", "player's", "opponents", "controls"],
        PlayerRef::ThatPlayersOpponents,
    ),
    (
        &["each", "of", "their", "opponents", "controls"],
        PlayerRef::ThatPlayersOpponents,
    ),
    (
        &["their", "opponents", "control"],
        PlayerRef::ThatPlayersOpponents,
    ),
    (
        &["that", "player's", "opponents", "control"],
        PlayerRef::ThatPlayersOpponents,
    ),
    (
        &["another", "opponent", "controls"],
        PlayerRef::AnotherOpponent,
    ),
];

const CTRL_MID: &[(&[&str], ControllerRelation)] = &[
    (
        &["one", "of", "your", "opponents", "controls"],
        ControllerRelation::Opponents,
    ),
    (
        &["each", "of", "your", "opponents", "controls"],
        ControllerRelation::Opponents,
    ),
    (
        &["your", "opponents", "control"],
        ControllerRelation::Opponents,
    ),
    (&["opponents", "control"], ControllerRelation::Opponents),
    (
        &["each", "opponent", "controls"],
        ControllerRelation::Opponents,
    ),
    (
        &["another", "player", "controls"],
        ControllerRelation::NotYou,
    ),
    (&["other", "players", "control"], ControllerRelation::NotYou),
    (
        &["each", "other", "player", "controls"],
        ControllerRelation::NotYou,
    ),
    (
        &["an", "opponent", "controls"],
        ControllerRelation::Opponent,
    ),
    (
        &["another", "target", "player", "controls"],
        ControllerRelation::TargetPlayer,
    ),
    (
        &["another", "target", "opponent", "controls"],
        ControllerRelation::TargetOpponent,
    ),
    (
        &["target", "player", "controls"],
        ControllerRelation::TargetPlayer,
    ),
    (
        &["target", "opponent", "controls"],
        ControllerRelation::TargetOpponent,
    ),
    (&["they", "control"], ControllerRelation::ThatPlayer),
    (
        &["those", "players", "control"],
        ControllerRelation::ThatPlayer,
    ),
    (
        &["that", "player", "controls"],
        ControllerRelation::ThatPlayer,
    ),
    (
        &["the", "chosen", "player", "controls"],
        ControllerRelation::ThatPlayer,
    ),
    (
        &[
            "that",
            "player",
            "or",
            "that",
            "planeswalker's",
            "controller",
            "controls",
        ],
        ControllerRelation::ThatPlayer,
    ),
];

const THAT_FLAG_TAIL: &[(&[&str], FilterFlags)] = &[
    (&["are", "equipped"], FilterFlags::EQUIPPED),
    (&["is", "equipped"], FilterFlags::EQUIPPED),
    (&["are", "enchanted"], FilterFlags::ENCHANTED),
    (&["is", "enchanted"], FilterFlags::ENCHANTED),
    (
        &["aren't", "on", "the", "battlefield"],
        FilterFlags::NOT_ON_BATTLEFIELD,
    ),
    (
        &["isn't", "on", "the", "battlefield"],
        FilterFlags::NOT_ON_BATTLEFIELD,
    ),
];

const SHARES_WITH_PROPS: &[(&[&str], SharedProperty)] = &[
    (
        &["shares", "a", "creature", "type", "with"],
        SharedProperty::CreatureType,
    ),
    (
        &["share", "a", "creature", "type", "with"],
        SharedProperty::CreatureType,
    ),
    (
        &["shares", "a", "land", "type", "with"],
        SharedProperty::LandType,
    ),
    (
        &["share", "a", "land", "type", "with"],
        SharedProperty::LandType,
    ),
];

const SHARE_SELF_PROPS: &[(&[&str], SharedProperty)] = &[
    (&["share", "a", "land", "type"], SharedProperty::LandType),
    (&["share", "a", "color"], SharedProperty::Color),
    (
        &["share", "a", "creature", "type"],
        SharedProperty::CreatureType,
    ),
];

const PRIOR_ACTION_TAIL: &[(&[&str], PriorActionKind)] = &[
    (
        &["they", "exiled", "this", "way"],
        PriorActionKind::ExiledThisWay,
    ),
    (
        &["you", "exiled", "this", "way"],
        PriorActionKind::ExiledThisWay,
    ),
    (
        &["that", "player", "exiled", "this", "way"],
        PriorActionKind::ExiledThisWay,
    ),
    (
        &["you", "sacrificed", "this", "way"],
        PriorActionKind::SacrificedThisWay,
    ),
    (
        &["they", "sacrificed", "this", "way"],
        PriorActionKind::SacrificedThisWay,
    ),
    (
        &["that", "player", "sacrificed", "this", "way"],
        PriorActionKind::SacrificedThisWay,
    ),
    (
        &["you", "milled", "this", "way"],
        PriorActionKind::MilledThisWay,
    ),
    (
        &["that", "player", "discarded", "this", "way"],
        PriorActionKind::DiscardedThisWay,
    ),
    (
        &["that", "player", "revealed", "this", "way"],
        PriorActionKind::RevealedThisWay,
    ),
    (
        &["you", "cast", "this", "way"],
        PriorActionKind::CastThisWay,
    ),
    (
        &["they", "cast", "this", "way"],
        PriorActionKind::CastThisWay,
    ),
    (
        &["that", "player", "cast", "this", "way"],
        PriorActionKind::CastThisWay,
    ),
    (
        &["you", "returned", "this", "way"],
        PriorActionKind::ReturnedThisWay,
    ),
    (
        &["they", "returned", "this", "way"],
        PriorActionKind::ReturnedThisWay,
    ),
    (
        &["that", "player", "returned", "this", "way"],
        PriorActionKind::ReturnedThisWay,
    ),
    (&["exiled", "this", "way"], PriorActionKind::ExiledThisWay),
    (
        &["revealed", "this", "way"],
        PriorActionKind::RevealedThisWay,
    ),
    (
        &["destroyed", "this", "way"],
        PriorActionKind::DestroyedThisWay,
    ),
    (&["milled", "this", "way"], PriorActionKind::MilledThisWay),
    (
        &["discarded", "this", "way"],
        PriorActionKind::DiscardedThisWay,
    ),
    (
        &["sacrificed", "this", "way"],
        PriorActionKind::SacrificedThisWay,
    ),
    (&["tapped", "this", "way"], PriorActionKind::TappedThisWay),
    (
        &["returned", "this", "way"],
        PriorActionKind::ReturnedThisWay,
    ),
    (&["created", "this", "way"], PriorActionKind::CreatedThisWay),
    (&["cast", "this", "way"], PriorActionKind::CastThisWay),
    (
        &["not", "chosen", "by", "any", "player", "this", "way"],
        PriorActionKind::NotChosenThisWay,
    ),
    (
        &["not", "chosen", "by", "a", "player", "this", "way"],
        PriorActionKind::NotChosenThisWay,
    ),
    (
        &["not", "chosen", "this", "way"],
        PriorActionKind::NotChosenThisWay,
    ),
    (&["chosen", "this", "way"], PriorActionKind::ChosenThisWay),
    (
        &["countered", "this", "way"],
        PriorActionKind::CounteredThisWay,
    ),
    (
        &["phased", "out", "this", "way"],
        PriorActionKind::PhasedOutThisWay,
    ),
    (
        &["gained", "control", "of", "this", "way"],
        PriorActionKind::GainedControlThisWay,
    ),
];

/// Parse post-nominal `blocking [or [being] blocked by] (~|<subj>)`,
/// `[being] blocked by [or blocking] (~|<subj>)` combat relations on `flt`.
pub(super) fn try_eat_blocking_combat_relation(
    ts: &mut TokenStream<'_>,
    flt: &mut ObjectFilter,
) -> bool {
    {
        let bcp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["blocking", "or", "being", "blocked", "by"],
            &["blocking", "or", "blocked", "by"],
            &["being", "blocked", "by", "or", "blocking"],
            &["blocked", "by", "or", "blocking"],
        ]) && ts.eat_tilde()
        {
            flt.combat = Some(CombatState::BlockingOrBlockedBySelf);
            return true;
        }
        ts.restore(bcp);
    }
    {
        let bcp = ts.checkpoint();
        if let Some(combat) = eat_phrase_table(
            ts,
            &[
                (&["blocking"], CombatState::BlockingSelf),
                (&["being", "blocked", "by"], CombatState::BlockedBySelf),
                (&["blocked", "by"], CombatState::BlockedBySelf),
            ],
        ) && ts.eat_tilde()
        {
            flt.combat = Some(combat);
            return true;
        }
        ts.restore(bcp);
    }
    {
        let bcp = ts.checkpoint();
        if let Some(combat) = eat_phrase_table(
            ts,
            &[
                (
                    &["blocking", "or", "being", "blocked", "by"],
                    CombatState::BlockingOrBlockedBy,
                ),
                (
                    &["blocking", "or", "blocked", "by"],
                    CombatState::BlockingOrBlockedBy,
                ),
                (
                    &["being", "blocked", "by", "or", "blocking"],
                    CombatState::BlockingOrBlockedBy,
                ),
                (
                    &["blocked", "by", "or", "blocking"],
                    CombatState::BlockingOrBlockedBy,
                ),
                (&["blocking"], CombatState::Blocking),
                (&["being", "blocked", "by"], CombatState::Blocked),
                (&["blocked", "by"], CombatState::Blocked),
            ],
        ) && (combat != CombatState::Blocking
            || !ts.peek_word().is_some_and(|w| w.eq_ignore_ascii_case("or")))
            && let Ok(ref_subj) = try_parse(ts, parse_subject_ref)
        {
            flt.combat = Some(combat);
            flt.predicates
                .push(FilterPredicate::TargetsSubject(Box::new(ref_subj)));
            return true;
        }
        ts.restore(bcp);
    }
    false
}

fn try_eat_counter_kind_on(ts: &mut TokenStream<'_>, flt: &mut ObjectFilter) -> bool {
    let cp = ts.checkpoint();
    if let Ok(ck) = try_parse(ts, parse_counter_kind)
        && ts.eat_any_word(&["counters", "counter"])
    {
        let _ = ts.eat_any_phrase(&[&["on", "them"], &["on", "it"]]);
        flt.flags = flt.flags.union(FilterFlags::WITH_ANY_COUNTER);
        flt.predicates.push(FilterPredicate::HasCounterKind(ck));
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_mana_spent_ref(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    let _ = ts.eat_word("the");
    if !ts.eat_phrase(&["mana", "spent"]) {
        ts.restore(cp);
        return false;
    }
    if ts.eat_any_phrase(&[
        &["on", "this", "activation", "cost"],
        &["to", "activate", "this", "ability"],
    ]) {
        return true;
    }
    if ts.eat_phrase(&["to", "cast"])
        && (ts.eat_word("it") || ts.eat_tilde() || ts.eat_phrase(&["this", "spell"]))
    {
        return true;
    }
    ts.restore(cp);
    false
}

pub(super) fn try_eat_shares_color_special(
    ts: &mut TokenStream<'_>,
    flt: &mut ObjectFilter,
) -> bool {
    if eat_mana_spent_ref(ts) {
        flt.predicates
            .push(FilterPredicate::SharesColorWithManaSpent);
        return true;
    }
    if ts.eat_any_phrase(&[
        &["the", "spell", "most", "recently", "cast", "this", "turn"],
        &["the", "most", "recently", "cast", "spell", "this", "turn"],
        &["the", "spell", "most", "recently", "cast"],
    ]) {
        flt.predicates
            .push(FilterPredicate::SharesColorWithMostRecentSpell);
        return true;
    }
    if ts.eat_any_phrase(&[
        &["the", "mana", "that", "land", "produced"],
        &["the", "mana", "it", "produced"],
        &["the", "mana", "produced", "this", "way"],
    ]) {
        flt.predicates
            .push(FilterPredicate::SharesColorWithManaProduced);
        return true;
    }
    false
}

pub(super) fn try_eat_attacking_same_target(
    ts: &mut TokenStream<'_>,
    flt: &mut ObjectFilter,
) -> bool {
    let cp = ts.checkpoint();
    let opponents_only = if ts.eat_phrase(&["the", "same", "player"]) {
        let tcp = ts.checkpoint();
        if !(ts.eat_comma()
            && ts.eat_word("planeswalker")
            && ts.eat_comma()
            && ts.eat_phrase(&["or", "battle"]))
        {
            ts.restore(tcp);
            let _ = ts.eat_any_phrase(&[&["or", "planeswalker"], &["or", "battle"]]);
        }
        Some(false)
    } else if ts.eat_phrase(&["the", "same", "opponent"]) {
        Some(true)
    } else {
        None
    };
    if let Some(opponents_only) = opponents_only {
        let mut reference = SubjectRef::SelfObject;
        let acp = ts.checkpoint();
        if ts.eat_word("as") {
            if ts.eat_tilde() || ts.eat_phrase(&["this", "creature"]) {
                reference = SubjectRef::SelfObject;
            } else if ts.eat_word("it") {
                reference = SubjectRef::Anaphora(AnaphoraRef::It);
            } else if ts.eat_phrase(&["that", "creature"]) {
                reference = SubjectRef::Anaphora(AnaphoraRef::ThatCreature);
            } else if ts.eat_phrase(&["equipped", "creature"]) {
                reference = SubjectRef::Anaphora(AnaphoraRef::EquippedCreature);
            } else if ts.eat_phrase(&["enchanted", "creature"]) {
                reference = SubjectRef::Anaphora(AnaphoraRef::EnchantedCreature);
            } else {
                ts.restore(acp);
            }
        }
        flt.combat = Some(CombatState::Attacking);
        flt.predicates.push(FilterPredicate::AttackingSameTargetAs {
            reference: Box::new(reference),
            opponents_only,
        });
        return true;
    }
    ts.restore(cp);
    false
}

fn try_eat_dealt_damage_by(ts: &mut TokenStream<'_>, flt: &mut ObjectFilter) -> bool {
    let cp = ts.checkpoint();
    if !ts.eat_word("dealt") {
        return false;
    }
    let combat_only = ts.eat_word("combat");
    if !ts.eat_word("damage") {
        ts.restore(cp);
        return false;
    }
    let turn_before = ts.eat_phrase(&["this", "turn"]);
    if ts.eat_word("by") {
        let source = if ts.eat_tilde() {
            ObjectFilter {
                predicates: vec![FilterPredicate::NamedSelf],
                ..Default::default()
            }
        } else if let Ok(src) = try_parse(ts, parse_object_filter) {
            src
        } else {
            ts.restore(cp);
            return false;
        };
        let turn_after = !turn_before && ts.eat_phrase(&["this", "turn"]);
        let this_turn = turn_before || turn_after;
        if this_turn {
            flt.flags = flt.flags.union(FilterFlags::DEALT_DAMAGE_THIS_TURN);
        }
        flt.predicates.push(FilterPredicate::DealtDamageBy {
            source: Box::new(source),
            combat_only,
            this_turn,
        });
        return true;
    }
    ts.restore(cp);
    false
}

fn is_type_color_subtype_word(w: &str, vocab: &Vocabulary) -> bool {
    let nl = w.to_ascii_lowercase();
    lookup_color(&nl).is_some()
        || lookup_supertype(&nl).is_some()
        || lookup_card_type(&nl).is_some()
        || vocab.lookup_subtype(&nl).is_some()
}

fn try_eat_type_color_subtype_conjunct(ts: &mut TokenStream<'_>, flt: &mut ObjectFilter) -> bool {
    let mut subs = Vec::new();
    let mut ctypes = Vec::new();
    let mut added_colors = ColorMask::EMPTY;
    let mut added_supers = SupertypeMask::EMPTY;
    let mut saw_or = false;
    while let Some(w) = ts.peek_word() {
        let low = w.to_ascii_lowercase();
        if let Some(sub) = try_eat_subtype(ts) {
            subs.push(sub);
        } else if let Some(ct) = lookup_card_type(&low) {
            ts.next_word();
            ctypes.push(ct);
        } else if let Some(st) = lookup_supertype(&low) {
            ts.next_word();
            added_supers = added_supers.union(st);
        } else if let Some(col) = lookup_color(&low) {
            ts.next_word();
            added_colors = added_colors.union(col);
        } else {
            break;
        }
        let sep_cp = ts.checkpoint();
        let had_comma = ts.eat_comma();
        if ts.eat_any_word(&["or", "and/or"]) {
            let _ = ts.eat_any_word(&["a", "an"]);
            if lookup_subtype_at(ts, 0).is_some()
                || ts
                    .peek_word()
                    .is_some_and(|nw| is_type_color_subtype_word(nw, ts.vocab))
            {
                saw_or = true;
                continue;
            }
            ts.restore(sep_cp);
            break;
        }
        if had_comma
            && (lookup_subtype_at(ts, 0).is_some()
                || ts
                    .peek_word()
                    .is_some_and(|nw| is_type_color_subtype_word(nw, ts.vocab)))
        {
            continue;
        }
        ts.restore(sep_cp);
        break;
    }
    if subs.is_empty() && ctypes.is_empty() && added_colors.is_empty() && added_supers.is_empty() {
        return false;
    }
    if saw_or && subs.len() >= 2 {
        flt.subtypes_match_any = true;
    }
    flt.subtypes.extend(subs);
    flt.any_colors = flt.any_colors.union(added_colors);
    flt.required_supertypes = flt.required_supertypes.union(added_supers);
    for ct in ctypes {
        if saw_or {
            flt.any_types = flt.any_types.union(ct);
        } else {
            flt.all_types = flt.all_types.union(ct);
        }
    }
    true
}

pub(crate) fn parse_filter_post_modifiers(
    ts: &mut TokenStream<'_>,
    flt: &mut ObjectFilter,
) -> PResult<()> {
    loop {
        if ts.eat_any_phrase(&[
            &["exiled", "from", "their", "hand", "this", "way"],
            &["exiled", "from", "your", "hand", "this", "way"],
            &["exiled", "from", "that", "player's", "hand", "this", "way"],
        ]) {
            flt.predicates.push(FilterPredicate::AffectedByPriorAction(
                PriorActionKind::ExiledThisWay,
            ));
            flt.zones.push(ZoneRef {
                zone: ZoneKind::Hand,
                owner: ZoneOwner::ThatPlayer,
            });
            continue;
        }
        {
            let ncp = ts.checkpoint();
            if ts.eat_any_phrase(&[&["that", "doesn't", "have"], &["that", "don't", "have"]])
                && ts.eat_any_word(&["a", "an"])
                && let Ok(ck) = try_parse(ts, parse_counter_kind)
                && ts.eat_any_word(&["counter", "counters"])
                && ts.eat_any_phrase(&[&["on", "it"], &["on", "them"]])
            {
                push_exclude_filter(
                    flt,
                    ObjectFilter {
                        predicates: vec![FilterPredicate::HasCounterKind(ck)],
                        ..Default::default()
                    },
                );
                continue;
            }
            ts.restore(ncp);
        }
        // `except for <type/subtype/token list>`
        {
            let exc_cp = ts.checkpoint();
            if ts.eat_phrase(&["except", "for"]) {
                let mut items: Vec<ObjectFilter> = Vec::new();
                loop {
                    let _ = ts.eat_any_word(&["a", "an"]);
                    let mut item = ObjectFilter::default();
                    if ts.eat_any_word(&["tokens", "token"]) {
                        item.token = Some(true);
                    } else if let Some(sub) = try_eat_subtype(ts) {
                        item.subtypes.push(sub);
                    } else if let Some(w) = ts.peek_word() {
                        let low = w.to_ascii_lowercase();
                        if let Some(ct) = lookup_card_type(&low) {
                            ts.next_word();
                            item.any_types = ct;
                        } else {
                            break;
                        }
                    } else {
                        break;
                    }
                    parse_filter_post_modifiers(ts, &mut item)?;
                    items.push(item);
                    let sep_cp = ts.checkpoint();
                    let had_comma = ts.eat_comma();
                    let had_conj = ts.eat_any_word(&["and", "or", "and/or"]);
                    if !had_comma && !had_conj {
                        ts.restore(sep_cp);
                        break;
                    }
                }
                if !items.is_empty() {
                    for ex_flt in items {
                        push_exclude_filter(flt, ex_flt);
                    }
                    continue;
                }
            }
            ts.restore(exc_cp);
        }
        if ts.eat_any_phrase(&[
            &["that", "was", "exiled", "with"],
            &["that", "were", "exiled", "with"],
        ]) && ts.eat_tilde()
        {
            flt.flags = flt.flags.union(FilterFlags::EXILED_WITH_SELF);
            continue;
        }
        {
            let nd_cp = ts.checkpoint();
            if ts.eat_phrase(&["that", "didn't"]) {
                if ts.eat_phrase(&["attack", "or", "enter"]) {
                    let _ = ts.eat_phrase(&["the", "battlefield"]);
                    if ts.eat_phrase(&["this", "turn"]) {
                        push_exclude_filter(
                            flt,
                            ObjectFilter {
                                flags: FilterFlags::ATTACKED_THIS_TURN,
                                ..Default::default()
                            },
                        );
                        push_exclude_filter(
                            flt,
                            ObjectFilter {
                                flags: FilterFlags::ENTERED_THIS_TURN,
                                ..Default::default()
                            },
                        );
                        continue;
                    }
                } else if ts.eat_word("enter") {
                    let _ = ts.eat_phrase(&["the", "battlefield"]);
                    if ts.eat_phrase(&["this", "turn"]) {
                        push_exclude_filter(
                            flt,
                            ObjectFilter {
                                flags: FilterFlags::ENTERED_THIS_TURN,
                                ..Default::default()
                            },
                        );
                        continue;
                    }
                } else if ts.eat_phrase(&["attack", "or", "block", "this", "turn"]) {
                    push_exclude_filter(
                        flt,
                        ObjectFilter {
                            predicates: vec![FilterPredicate::AttackedOrBlockedThisTurn],
                            ..Default::default()
                        },
                    );
                    continue;
                } else if ts.eat_phrase(&["attack", "this", "turn"]) {
                    push_exclude_filter(
                        flt,
                        ObjectFilter {
                            flags: FilterFlags::ATTACKED_THIS_TURN,
                            ..Default::default()
                        },
                    );
                    continue;
                } else if ts.eat_word("attack")
                    && ts.eat_comma()
                    && ts.eat_phrase(&["except", "for"])
                    && let Ok(exc_flt) = try_parse(ts, parse_object_filter)
                    && exc_flt
                        .predicates
                        .iter()
                        .any(|p| matches!(p, FilterPredicate::NotControlledContinuously))
                {
                    flt.predicates
                        .push(FilterPredicate::DidntAttackExceptSummoningSick);
                    continue;
                }
            }
            ts.restore(nd_cp);
        }
        // `with <kw> abilities`
        {
            let kw_cp = ts.checkpoint();
            if ts.eat_word("with")
                && let Ok(kw) = try_parse(ts, crate::v2::filter::parse_keyword_kind)
                && ts.eat_any_word(&["abilities", "ability"])
            {
                flt.predicates.push(FilterPredicate::HasNamedAbility(kw));
                continue;
            }
            ts.restore(kw_cp);
        }
        // Controller / owner clauses
        if let Some(ctrl) = eat_phrase_table(ts, CTRL_EARLY) {
            flt.controller = Some(ctrl);
            continue;
        }
        if ts.eat_any_phrase(&[
            &["that's", "enchanted", "or", "equipped"],
            &["that", "is", "enchanted", "or", "equipped"],
            &["that", "are", "enchanted", "or", "equipped"],
            &["that's", "equipped", "or", "enchanted"],
            &["that", "are", "equipped", "or", "enchanted"],
        ]) {
            flt.predicates.push(FilterPredicate::AnyOf(vec![
                ObjectFilter {
                    flags: FilterFlags::ENCHANTED,
                    ..Default::default()
                },
                ObjectFilter {
                    flags: FilterFlags::EQUIPPED,
                    ..Default::default()
                },
            ]));
            continue;
        }
        {
            let ecp = ts.checkpoint();
            if ts.eat_any_phrase(&[
                &["that", "are", "enchanted", "by"],
                &["that", "is", "enchanted", "by"],
                &["that's", "enchanted", "by"],
                &["enchanted", "by"],
            ]) && let Ok(aura_flt) = try_parse(ts, parse_object_filter)
            {
                flt.flags = flt.flags.union(FilterFlags::ENCHANTED);
                flt.predicates
                    .push(FilterPredicate::AttachedTo(Box::new(SubjectRef::Group(
                        Box::new(aura_flt),
                    ))));
                continue;
            }
            ts.restore(ecp);
        }
        if ts.eat_any_phrase(&[&["on", "the", "battlefield"], &["in", "play"]]) {
            flt.zones.push(ZoneRef {
                zone: ZoneKind::Battlefield,
                owner: ZoneOwner::Default,
            });
            if ts.eat_phrase(&["or", "in", "the", "command", "zone"]) {
                flt.zones.push(ZoneRef {
                    zone: ZoneKind::CommandZone,
                    owner: ZoneOwner::Default,
                });
            }
            continue;
        }
        if ts.eat_any_phrase(&[&["you", "exiled"], &["you've", "exiled"]]) {
            flt.predicates.push(FilterPredicate::AffectedByPriorAction(
                PriorActionKind::ExiledThisWay,
            ));
            continue;
        }
        if ts.eat_phrase(&["at", "the", "beginning", "of", "this", "turn"]) {
            flt.flags = flt.flags.union(FilterFlags::LKI_PAST_TENSE);
            continue;
        }
        {
            let acp = ts.checkpoint();
            if ts.eat_word("attacking") {
                if ts.eat_word("alone") {
                    flt.combat = Some(CombatState::Attacking);
                    flt.predicates.push(FilterPredicate::AttackingAlone);
                    continue;
                }
                if try_eat_attacking_same_target(ts, flt) {
                    continue;
                }
                if let Ok(tgt) = try_parse(ts, parse_subject_ref) {
                    flt.combat = Some(CombatState::Attacking);
                    flt.predicates
                        .push(FilterPredicate::AttackingTarget(Box::new(tgt)));
                    continue;
                }
            }
            ts.restore(acp);
        }
        if ts.eat_any_phrase(&[
            &["you've", "cast", "before", "it", "this", "turn"],
            &["you", "cast", "before", "it", "this", "turn"],
        ]) {
            flt.controller = Some(ControllerRelation::You);
            flt.predicates
                .push(FilterPredicate::CastBeforeThisTurn(PlayerRef::You));
            continue;
        }
        if ts.eat_any_phrase(&[
            &["they've", "cast", "before", "it", "this", "turn"],
            &["they", "cast", "before", "it", "this", "turn"],
        ]) {
            flt.controller = Some(ControllerRelation::ThatPlayer);
            flt.predicates
                .push(FilterPredicate::CastBeforeThisTurn(PlayerRef::ThatPlayer));
            continue;
        }
        if ts.eat_phrase(&["you've", "cast", "this", "turn"]) {
            flt.controller = Some(ControllerRelation::You);
            flt.predicates
                .push(FilterPredicate::CastByPlayerThisTurn(PlayerRef::You));
            continue;
        }
        if ts.eat_any_phrase(&[
            &["you've", "drawn", "this", "turn"],
            &["you", "drew", "this", "turn"],
        ]) {
            flt.predicates.push(FilterPredicate::DrawnThisTurn);
            continue;
        }
        if ts.eat_any_phrase(&[
            &["you've", "discarded", "this", "turn"],
            &["you", "discarded", "this", "turn"],
        ]) {
            flt.predicates.push(FilterPredicate::AffectedByPriorAction(
                PriorActionKind::DiscardedThisWay,
            ));
            continue;
        }
        if ts.eat_any_phrase(&[
            &["you've", "surveilled", "this", "turn"],
            &["you", "surveilled", "this", "turn"],
        ]) {
            flt.predicates
                .push(FilterPredicate::SurveilledThisTurn(PlayerRef::You));
            continue;
        }
        if ts.eat_any_phrase(&[
            &["they've", "surveilled", "this", "turn"],
            &["they", "surveilled", "this", "turn"],
        ]) {
            flt.predicates
                .push(FilterPredicate::SurveilledThisTurn(PlayerRef::ThatPlayer));
            continue;
        }
        if try_eat_blocking_combat_relation(ts, flt) {
            continue;
        }
        if ts.eat_any_phrase(&[&["chosen", "at", "random"], &["at", "random"]]) {
            flt.flags = flt.flags.union(FilterFlags::AT_RANDOM);
            continue;
        }
        // `[with | that has/have | that doesn't/don't have] the same <prop1> [(or | and/or) [the] [same] <prop2>] [as <subj>]`
        {
            let scp = ts.checkpoint();
            let neg_same = ts.eat_any_phrase(&[
                &["that", "doesn't", "have", "the", "same"],
                &["that", "don't", "have", "the", "same"],
            ]);
            let pos_same = !neg_same
                && ts.eat_any_phrase(&[
                    &["with", "the", "same"],
                    &["that", "has", "the", "same"],
                    &["that", "have", "the", "same"],
                ]);
            if neg_same || pos_same {
                const SAME_PROPS: &[(&[&str], SharedProperty)] = &[
                    (&["name"], SharedProperty::Name),
                    (&["mana", "value"], SharedProperty::ManaValue),
                    (&["power"], SharedProperty::Power),
                    (&["toughness"], SharedProperty::Toughness),
                ];
                if let Some(property) = eat_phrase_table(ts, SAME_PROPS) {
                    let second_prop = {
                        let ccp = ts.checkpoint();
                        if ts.eat_any_word(&["and/or", "or"]) {
                            let _ = ts.eat_word("the");
                            let _ = ts.eat_word("same");
                            if let Some(p2) = eat_phrase_table(ts, SAME_PROPS) {
                                Some(p2)
                            } else {
                                ts.restore(ccp);
                                None
                            }
                        } else {
                            None
                        }
                    };
                    let reference = if ts.eat_word("as") {
                        try_parse(ts, parse_subject_ref).ok()
                    } else {
                        Some(SubjectRef::Anaphora(AnaphoraRef::It))
                    };
                    if let Some(reference) = reference {
                        if let Some(prop2) = second_prop {
                            if neg_same {
                                push_shares_property(flt, property, reference.clone(), true);
                                push_shares_property(flt, prop2, reference, true);
                            } else {
                                let mut f1 = ObjectFilter::default();
                                push_shares_property(&mut f1, property, reference.clone(), false);
                                let mut f2 = ObjectFilter::default();
                                push_shares_property(&mut f2, prop2, reference, false);
                                flt.predicates.push(FilterPredicate::AnyOf(vec![f1, f2]));
                            }
                        } else {
                            push_shares_property(flt, property, reference, neg_same);
                        }
                        continue;
                    }
                }
            }
            ts.restore(scp);
        }
        if ts.eat_phrase(&["with", "that", "spell's", "mana", "value"]) {
            push_stat_bound(
                flt,
                StatKind::ManaValue,
                CompareOp::Eq,
                ValueExpr::ObjectStat {
                    subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::ThatSpell)),
                    stat: StatKind::ManaValue,
                },
            );
            continue;
        }
        if ts.eat_phrase(&["with", "another", "aura", "attached", "to", "it"]) {
            flt.flags = flt.flags.union(FilterFlags::ENCHANTED);
            continue;
        }
        if ts.eat_any_phrase(&[
            &["from", "among", "cards", "revealed", "this", "way"],
            &["from", "among", "cards", "exiled", "this", "way"],
            &["from", "among", "those", "exiled", "cards"],
            &["from", "among", "those", "cards"],
            &["from", "among", "them"],
        ]) {
            flt.predicates.push(FilterPredicate::AmongPriorCards);
            continue;
        }
        if ts.eat_any_phrase(&[
            &["that", "player", "milled", "this", "way"],
            &["they", "milled", "this", "way"],
        ]) {
            flt.predicates.push(FilterPredicate::AffectedByPriorAction(
                PriorActionKind::MilledThisWay,
            ));
            continue;
        }
        // `from [a/an] <source filter>`
        {
            let fcp = ts.checkpoint();
            if ts.eat_word("from")
                && try_parse(ts, parse_zone_ref).is_err()
                && !ts.peek_phrase(&["among"])
                && !ts.peek_phrase(&["anywhere"])
                && let Ok(src_flt) = try_parse(ts, parse_object_filter)
                && (src_flt.any_permanent
                    || !src_flt.any_colors.is_empty()
                    || !src_flt.forbidden_colors.is_empty()
                    || !src_flt.any_types.is_empty()
                    || !src_flt.all_types.is_empty()
                    || !src_flt.forbidden_types.is_empty()
                    || src_flt.color_arity.is_some())
            {
                flt.predicates
                    .push(FilterPredicate::FromSource(Box::new(src_flt)));
                continue;
            }
            ts.restore(fcp);
        }
        {
            let bcp = ts.checkpoint();
            if ts.eat_any_phrase(&[
                &["that", "blocked", "or", "was", "blocked", "this", "turn"],
                &["that", "blocked", "or", "were", "blocked", "this", "turn"],
            ]) {
                flt.predicates
                    .push(FilterPredicate::BlockedOrWasBlockedThisTurn {
                        by: None,
                        only_by: None,
                        negated_other_blocker: false,
                    });
                continue;
            }
            if ts.eat_any_phrase(&[
                &["that", "blocked", "or", "was", "blocked", "by"],
                &["that", "blocked", "or", "were", "blocked", "by"],
            ]) {
                if ts.eat_tilde() {
                    if ts.eat_phrase(&["this", "turn"]) {
                        flt.predicates
                            .push(FilterPredicate::BlockedOrWasBlockedThisTurn {
                                by: Some(Box::new(ObjectFilter {
                                    predicates: vec![FilterPredicate::NamedSelf],
                                    ..Default::default()
                                })),
                                only_by: None,
                                negated_other_blocker: false,
                            });
                        continue;
                    }
                    let _ = ts.eat_phrase(&["this", "combat"]);
                    flt.combat = Some(CombatState::BlockingOrBlockedBySelf);
                    continue;
                }
                let fcp = ts.checkpoint();
                if let Ok(by_flt) = try_parse(ts, parse_object_filter)
                    && ts.eat_phrase(&["this", "turn"])
                {
                    flt.predicates
                        .push(FilterPredicate::BlockedOrWasBlockedThisTurn {
                            by: Some(Box::new(by_flt)),
                            only_by: None,
                            negated_other_blocker: false,
                        });
                    continue;
                }
                ts.restore(fcp);
                if let Ok(ref_subj) = try_parse(ts, parse_subject_ref) {
                    if ts.eat_phrase(&["this", "turn"]) {
                        flt.predicates
                            .push(FilterPredicate::BlockedOrWasBlockedThisTurn {
                                by: Some(Box::new(ObjectFilter {
                                    predicates: vec![FilterPredicate::TargetsSubject(Box::new(
                                        ref_subj,
                                    ))],
                                    ..Default::default()
                                })),
                                only_by: None,
                                negated_other_blocker: false,
                            });
                        continue;
                    }
                    let _ = ts.eat_phrase(&["this", "combat"]);
                    flt.combat = Some(CombatState::BlockingOrBlockedBy);
                    flt.predicates
                        .push(FilterPredicate::TargetsSubject(Box::new(ref_subj)));
                    continue;
                }
            }
            ts.restore(bcp);
        }
        if let Some(combat) = eat_phrase_table(ts, COMBAT_PHRASES) {
            flt.combat = Some(combat);
            continue;
        }
        if ts.eat_phrase(&["goaded", "this", "way"]) {
            flt.flags = flt.flags.union(FilterFlags::GOADED);
            flt.predicates.push(FilterPredicate::AffectedByPriorAction(
                PriorActionKind::GoadedThisWay,
            ));
            continue;
        }
        if ts.eat_any_phrase(&[
            &["from", "anywhere", "other", "than", "your", "hand"],
            &["from", "anywhere", "other", "than", "their", "hand"],
        ]) {
            flt.predicates.push(FilterPredicate::FromOutsideHand);
            continue;
        }
        if ts.eat_any_phrase(&[
            &["that's", "one", "or", "more", "colors"],
            &["that", "are", "one", "or", "more", "colors"],
        ]) {
            flt.color_arity = Some(ColorArity::Colored);
            continue;
        }
        if ts.eat_phrase(&["of", "that", "type"]) {
            flt.predicates.push(FilterPredicate::OfChosenCreatureType);
            continue;
        }
        if ts.eat_phrase(&["of", "that", "color"]) {
            flt.predicates.push(FilterPredicate::OfThatColor);
            continue;
        }
        if ts.eat_phrase(&["you", "both", "own", "and", "control"]) {
            flt.controller = Some(ControllerRelation::You);
            flt.owner = Some(ControllerRelation::OwnerYou);
            flt.predicates
                .push(FilterPredicate::OwnedAndControlledByYou);
            continue;
        }
        if ts.eat_any_phrase(&[
            &["you", "own", "that", "your", "opponents", "control"],
            &["you", "own", "that", "an", "opponent", "controls"],
        ]) {
            flt.owner = Some(ControllerRelation::OwnerYou);
            flt.controller = Some(ControllerRelation::Opponents);
            continue;
        }
        if ts.eat_any_phrase(&[
            &["controlled", "by", "the", "same", "opponent"],
            &["controlled", "by", "the", "same", "player"],
        ]) {
            flt.predicates.push(FilterPredicate::SameController);
            continue;
        }
        if ts.eat_any_phrase(&[
            &["controlled", "by", "different", "players"],
            &["controlled", "by", "different", "opponents"],
        ]) {
            flt.predicates
                .push(FilterPredicate::ControlledByDifferentPlayers);
            continue;
        }
        {
            let lc_cp = ts.checkpoint();
            if ts.eat_any_phrase(&[
                &["controlled", "by", "players", "who", "last", "chose"],
                &["controlled", "by", "a", "player", "who", "last", "chose"],
                &["controlled", "by", "each", "player", "who", "last", "chose"],
            ]) && let Some(opt) = super::parse_named_choice_option_words(ts)
            {
                flt.predicates
                    .push(FilterPredicate::ControlledByPlayerWhoLastChose(opt));
                continue;
            }
            ts.restore(lc_cp);
        }
        if ts.eat_phrase(&["not", "on", "the", "battlefield"]) {
            flt.predicates
                .push(FilterPredicate::NotInZone(ZoneKind::Battlefield));
            continue;
        }
        if ts.eat_phrase(&["the", "bosses", "control"]) {
            flt.predicates.push(FilterPredicate::ControlledByPlayerRef(
                PlayerRef::ChallengeDeck(crate::v2::ir::ChallengeDeckPlayer::Bosses),
            ));
            continue;
        }
        if ts.eat_phrase(&["the", "heroes", "control"]) {
            flt.predicates.push(FilterPredicate::ControlledByPlayerRef(
                PlayerRef::ChallengeDeck(crate::v2::ir::ChallengeDeckPlayer::Heroes),
            ));
            continue;
        }
        if ts.eat_phrase(&["you", "each", "control"]) {
            flt.controller = Some(ControllerRelation::You);
            flt.predicates.push(FilterPredicate::ControlledByPlayerRef(
                PlayerRef::EachPlayer,
            ));
            continue;
        }
        if ts.eat_phrase(&["you", "control"]) {
            flt.controller = Some(ControllerRelation::You);
            if ts.eat_phrase(&["but", "don't", "own"]) {
                flt.owner = Some(ControllerRelation::Opponent);
            }
            continue;
        }
        if ts.eat_phrase(&["you", "cast"]) {
            flt.controller = Some(ControllerRelation::You);
            if !flt.any_spell && ts.eat_phrase(&["this", "turn"]) {
                flt.predicates
                    .push(FilterPredicate::CastByPlayerThisTurn(PlayerRef::You));
            } else if ts.peek_phrase(&["this", "turn"])
                && ts.peek_n(2).is_some_and(|t| {
                    matches!(
                        t.kind,
                        TokenKind::Word(w)
                            if w.eq_ignore_ascii_case("that") || w.eq_ignore_ascii_case("of")
                    )
                })
            {
                ts.eat_phrase(&["this", "turn"]);
                flt.predicates
                    .push(FilterPredicate::CastByPlayerThisTurn(PlayerRef::You));
            }
            if ts.eat_phrase(&["but", "don't", "own"]) {
                flt.owner = Some(ControllerRelation::Opponent);
            }
            continue;
        }
        if !flt.any_spell
            && let Some((ctrl, player)) = eat_phrase_table(
                ts,
                &[
                    (
                        &["they", "cast", "this", "turn"],
                        (ControllerRelation::ThatPlayer, PlayerRef::ThatPlayer),
                    ),
                    (
                        &["that", "player", "cast", "this", "turn"],
                        (ControllerRelation::ThatPlayer, PlayerRef::ThatPlayer),
                    ),
                    (
                        &["an", "opponent", "cast", "this", "turn"],
                        (ControllerRelation::Opponent, PlayerRef::AnyOpponent),
                    ),
                    (
                        &["your", "opponents", "cast", "this", "turn"],
                        (ControllerRelation::Opponents, PlayerRef::EachOpponent),
                    ),
                ],
            )
        {
            flt.controller = Some(ctrl);
            flt.predicates
                .push(FilterPredicate::CastByPlayerThisTurn(player));
            continue;
        }
        {
            let ocp = ts.checkpoint();
            if ts.eat_phrase(&["other", "than"]) {
                if ts.eat_tilde() {
                    flt.flags = flt.flags.union(FilterFlags::EXCLUDE_SELF);
                    let conj_cp = ts.checkpoint();
                    if ts.eat_any_word(&["and", "or"])
                        && let Ok(excl_subj2) = try_parse(ts, parse_subject_ref)
                    {
                        flt.predicates
                            .push(FilterPredicate::Exclude(Box::new(excl_subj2)));
                    } else {
                        ts.restore(conj_cp);
                    }
                    continue;
                }
                let blocked_zone_or_ordinal = ts.peek_phrase(&["the", "first"])
                    || ts.peek_phrase(&["your", "first"])
                    || ts.peek_phrase(&["the", "battlefield"])
                    || ts.peek_phrase(&["your", "hand"])
                    || ts.peek_phrase(&["their", "hand"])
                    || ts.peek_phrase(&["a", "basic", "land", "card", "name"])
                    || ts
                        .peek_word()
                        .is_some_and(|w| w.eq_ignore_ascii_case("exile"));
                if !blocked_zone_or_ordinal {
                    let attached_anaphora = if ts.eat_phrase(&["enchanted", "creature"]) {
                        Some(crate::v2::ir::AnaphoraRef::EnchantedCreature)
                    } else if ts.eat_phrase(&["enchanted", "permanent"]) {
                        Some(crate::v2::ir::AnaphoraRef::EnchantedPermanent)
                    } else if ts.eat_phrase(&["equipped", "creature"]) {
                        Some(crate::v2::ir::AnaphoraRef::EquippedCreature)
                    } else {
                        None
                    };
                    if let Some(ana) = attached_anaphora {
                        flt.predicates.push(FilterPredicate::Exclude(Box::new(
                            SubjectRef::Anaphora(ana),
                        )));
                        continue;
                    }
                    if let Ok(excl) = try_parse(ts, parse_object_filter) {
                        push_exclude_filter(flt, excl);
                        let or_cp = ts.checkpoint();
                        if ts.eat_word("or") && ts.eat_tilde() {
                            flt.flags = flt.flags.union(FilterFlags::EXCLUDE_SELF);
                        } else {
                            ts.restore(or_cp);
                        }
                        continue;
                    }
                    if let Ok(excl_subj) = try_parse(ts, parse_subject_ref) {
                        flt.predicates
                            .push(FilterPredicate::Exclude(Box::new(excl_subj)));
                        let or_cp = ts.checkpoint();
                        if ts.eat_word("or") {
                            if ts.eat_tilde() {
                                flt.flags = flt.flags.union(FilterFlags::EXCLUDE_SELF);
                            } else if let Ok(excl_subj2) = try_parse(ts, parse_subject_ref) {
                                flt.predicates
                                    .push(FilterPredicate::Exclude(Box::new(excl_subj2)));
                            } else {
                                ts.restore(or_cp);
                            }
                        }
                        continue;
                    }
                }
            }
            ts.restore(ocp);
        }
        {
            let ncp = ts.checkpoint();
            if ts.eat_phrase(&["not", "named"]) {
                if ts.eat_tilde() {
                    flt.flags = flt.flags.union(FilterFlags::EXCLUDE_SELF);
                    continue;
                }
                if let Some(names) = parse_proper_card_names(ts) {
                    for name in names {
                        push_exclude_filter(
                            flt,
                            ObjectFilter {
                                predicates: vec![FilterPredicate::Named(name)],
                                ..Default::default()
                            },
                        );
                    }
                    continue;
                }
            }
            ts.restore(ncp);
        }
        if ts
            .peek_word()
            .is_some_and(|w| w.eq_ignore_ascii_case("named"))
        {
            let ncp = ts.checkpoint();
            ts.eat_word("named");
            if ts.eat_tilde() {
                flt.predicates.push(FilterPredicate::NamedSelf);
                continue;
            }
            if let Some(names) = parse_proper_card_names(ts) {
                for name in names {
                    flt.predicates.push(FilterPredicate::Named(name));
                }
                continue;
            }
            ts.restore(ncp);
        }
        if ts.eat_any_phrase(&[
            &["dealt", "damage", "this", "way"],
            &["dealt", "combat", "damage", "this", "way"],
        ]) {
            flt.predicates.push(FilterPredicate::AffectedByPriorAction(
                PriorActionKind::DealtDamageThisWay,
            ));
            continue;
        }
        {
            let dd_cp = ts.checkpoint();
            if ts.eat_phrase(&["dealt", "damage"]) {
                let _ = ts.eat_phrase(&["this", "turn"]);
                if ts.eat_word("by") && ts.eat_tilde() {
                    let _ = ts.eat_phrase(&["this", "turn"]);
                    flt.flags = flt.flags.union(FilterFlags::DEALT_DAMAGE_THIS_TURN);
                    flt.predicates
                        .push(FilterPredicate::DealtDamageBySelfThisTurn);
                    continue;
                }
            }
            ts.restore(dd_cp);
        }
        if try_eat_dealt_damage_by(ts, flt) {
            continue;
        }
        {
            let dt_cp = ts.checkpoint();
            if ts.eat_word("dealt") {
                let combat_only = ts.eat_word("combat");
                if ts.eat_phrase(&["damage", "to"])
                    && let Ok(player) = try_parse(ts, parse_player_ref)
                    && ts.eat_phrase(&["this", "turn"])
                {
                    flt.predicates.push(FilterPredicate::DealtDamageToPlayer {
                        player,
                        combat_only,
                    });
                    continue;
                }
            }
            ts.restore(dt_cp);
        }
        if ts.eat_any_phrase(&[
            &["played", "by", "your", "opponents"],
            &["played", "by", "opponents"],
        ]) {
            flt.controller = Some(ControllerRelation::Opponents);
            continue;
        }
        if ts.eat_phrase(&["played", "by", "an", "opponent"]) {
            flt.controller = Some(ControllerRelation::Opponent);
            continue;
        }
        if ts.eat_any_phrase(&[&["your", "opponents", "cast"], &["opponents", "cast"]]) {
            flt.controller = Some(ControllerRelation::Opponents);
            continue;
        }
        if ts.eat_phrase(&["an", "opponent", "casts"]) {
            flt.controller = Some(ControllerRelation::Opponent);
            continue;
        }
        if ts.eat_any_phrase(&[
            &["you", "control", "but", "don't", "own"],
            &["you", "cast", "but", "don't", "own"],
        ]) {
            flt.controller = Some(ControllerRelation::You);
            flt.owner = Some(ControllerRelation::NotYou);
            continue;
        }
        if ts.eat_phrase(&["you", "own", "but", "don't", "control"]) {
            flt.owner = Some(ControllerRelation::OwnerYou);
            flt.controller = Some(ControllerRelation::NotYou);
            continue;
        }
        if ts.eat_phrase(&["but", "don't", "own"]) {
            flt.owner = Some(ControllerRelation::NotYou);
            continue;
        }
        if ts.eat_phrase(&["you", "had", "enter"]) {
            let _ = ts.eat_phrase(&["the", "battlefield"]);
            if ts.eat_phrase(&["under", "your", "control", "this", "turn"]) {
                flt.controller = Some(ControllerRelation::You);
                flt.flags = flt.flags.union(FilterFlags::ENTERED_THIS_TURN);
                continue;
            }
        }
        if ts.eat_phrase(&["that", "weren't", "cast", "from", "your", "hand"])
            || ts.eat_phrase(&["that", "wasn't", "cast", "from", "your", "hand"])
            || ts.eat_phrase(&["that", "weren't", "cast", "from", "their", "hand"])
            || ts.eat_phrase(&["that", "wasn't", "cast", "from", "their", "hand"])
            || ts.eat_phrase(&["that", "wasn't", "cast", "from", "its", "owner's", "hand"])
            || ts.eat_phrase(&[
                "that", "weren't", "cast", "from", "their", "owners'", "hands",
            ])
        {
            flt.predicates.push(FilterPredicate::NotCastFromHand);
            continue;
        }
        if ts.eat_phrase(&["that", "weren't", "cast"]) || ts.eat_phrase(&["that", "wasn't", "cast"])
        {
            let _ = ts.eat_phrase(&["this", "way"]);
            flt.predicates
                .push(FilterPredicate::Exclude(Box::new(SubjectRef::Group(
                    Box::new(ObjectFilter {
                        predicates: vec![FilterPredicate::AffectedByPriorAction(
                            PriorActionKind::CastThisWay,
                        )],
                        ..Default::default()
                    }),
                ))));
            continue;
        }
        if let Some(owner) = eat_phrase_table(
            ts,
            &[
                (&["you", "don't", "own"], ControllerRelation::NotYou),
                (&["you", "own"], ControllerRelation::OwnerYou),
                (&["another", "player", "owns"], ControllerRelation::NotYou),
                (&["an", "opponent", "owns"], ControllerRelation::Opponent),
                (&["opponents", "own"], ControllerRelation::Opponent),
                (
                    &["target", "player", "owns"],
                    ControllerRelation::TargetPlayer,
                ),
                (
                    &["target", "opponent", "owns"],
                    ControllerRelation::TargetOpponent,
                ),
                (
                    &["enchanted", "player", "owns"],
                    ControllerRelation::EnchantedPlayer,
                ),
                (
                    &["enchanted", "opponent", "owns"],
                    ControllerRelation::EnchantedPlayer,
                ),
            ],
        ) {
            flt.owner = Some(owner);
            continue;
        }
        if ts.eat_phrase(&["you", "controlled", "as", "you", "cast"]) && ts.eat_tilde() {
            flt.controller = Some(ControllerRelation::You);
            continue;
        }
        if (ts.eat_phrase(&["as", "you", "cast"]) && ts.eat_tilde())
            || ts.eat_phrase(&["as", "you", "activate", "this", "ability"])
        {
            continue;
        }
        if let Some(kind) = eat_phrase_table(ts, PRIOR_ACTION_MID) {
            flt.predicates
                .push(FilterPredicate::AffectedByPriorAction(kind));
            continue;
        }
        {
            let acp = ts.checkpoint();
            if ts.eat_comma()
                && ts.eat_phrase(&["activated", "ability"])
                && ts.eat_comma()
                && ts.eat_phrase(&["or", "triggered", "ability"])
            {
                flt.is_ability = true;
                continue;
            }
            ts.restore(acp);
        }
        {
            let pcp = ts.checkpoint();
            let actor = if ts.eat_word("you") {
                Some(PlayerRef::You)
            } else if ts.eat_any_phrase(&[&["they"], &["that", "player"]]) {
                Some(PlayerRef::ThatPlayer)
            } else {
                None
            };
            if ts.eat_phrase(&["put", "into"])
                && let Ok(zr) = try_parse(ts, parse_zone_ref)
            {
                if ts.eat_phrase(&["this", "way"]) {
                    flt.zones.push(zr);
                    if zr.zone == ZoneKind::Hand {
                        flt.predicates
                            .push(FilterPredicate::PutIntoHandThisWay { actor });
                    } else {
                        flt.predicates.push(FilterPredicate::AffectedByPriorAction(
                            PriorActionKind::ReturnedThisWay,
                        ));
                    }
                    continue;
                }
                if ts.eat_phrase(&["from", "the", "battlefield", "this", "turn"]) {
                    flt.zones.push(zr);
                    flt.flags = flt.flags.union(FilterFlags::DIED_THIS_TURN);
                    continue;
                }
            }
            ts.restore(pcp);
        }
        {
            let scp = ts.checkpoint();
            if ts.eat_phrase(&["with", "the", "same", "name", "as"])
                && let Ok(ref_subj) = try_parse(ts, parse_subject_ref)
            {
                push_shares_property(flt, SharedProperty::Name, ref_subj, false);
                continue;
            }
            ts.restore(scp);
        }
        if ts.eat_any_phrase(&[&["they", "own"], &["that", "player", "owns"]]) {
            flt.owner = Some(ControllerRelation::OwnerThatPlayer);
            continue;
        }
        if let Some(player) = eat_phrase_table(ts, CTRL_PLAYER_REF_MID) {
            flt.predicates
                .push(FilterPredicate::ControlledByPlayerRef(player));
            continue;
        }
        if let Some(ctrl) = eat_phrase_table(ts, CTRL_MID) {
            flt.controller = Some(ctrl);
            continue;
        }
        if ts.eat_phrase(&["they", "controlled"]) {
            flt.controller = Some(ControllerRelation::ThatPlayer);
            flt.flags = flt.flags.union(FilterFlags::LKI_PAST_TENSE);
            continue;
        }
        if ts.eat_any_phrase(&[&["of", "each", "card", "type"]]) {
            push_shares_property(
                flt,
                SharedProperty::CardType,
                SubjectRef::Each(Box::default()),
                true,
            );
            continue;
        }
        if ts.eat_any_phrase(&[&["of", "each", "permanent", "type"]]) {
            push_shares_property(
                flt,
                SharedProperty::PermanentType,
                SubjectRef::Each(Box::default()),
                true,
            );
            continue;
        }
        if flt.any_card && ts.eat_phrase(&["of", "each", "color"]) {
            flt.predicates.push(FilterPredicate::CardOfEachColor {
                nonland: (flt.forbidden_types.0 & CardTypeMask::LAND.0) != 0,
            });
            continue;
        }
        if ts.eat_phrase(&["of", "the", "chosen", "color"])
            || ts.eat_any_phrase(&[
                &[
                    "that", "is", "one", "or", "more", "of", "the", "chosen", "colors",
                ],
                &[
                    "that's", "one", "or", "more", "of", "the", "chosen", "colors",
                ],
            ])
        {
            flt.predicates.push(FilterPredicate::OfChosenColor);
            continue;
        }
        if ts.eat_phrase(&["of", "the", "first", "chosen", "type"]) {
            flt.predicates.push(FilterPredicate::WithFirstChosenType);
            continue;
        }
        {
            let ncp = ts.checkpoint();
            if ts.eat_any_phrase(&[
                &["of", "a", "type", "you", "noted"],
                &["of", "a", "creature", "type", "you", "noted"],
                &["of", "the", "type", "you", "noted"],
                &["of", "a", "type", "noted"],
            ]) {
                let for_cards_named = parse_for_cards_named(ts);
                flt.predicates.push(FilterPredicate::OfNotedCharacteristic {
                    kind: CharacteristicKind::CreatureType,
                    for_cards_named,
                });
                continue;
            }
            ts.restore(ncp);
        }
        if ts.eat_any_phrase(&[
            &["of", "the", "creature", "type", "of", "your", "choice"],
            &["of", "the", "creature", "type", "you", "chose"],
            &["of", "the", "chosen", "creature", "type"],
        ]) {
            flt.predicates.push(FilterPredicate::OfChosenCreatureType);
            continue;
        }
        if ts.eat_any_phrase(&[
            &["of", "the", "type", "you", "chose"],
            &["of", "a", "type", "you", "chose"],
            &["of", "the", "chosen", "type"],
        ]) {
            let is_planeswalker_only = ((flt.all_types.0 | flt.any_types.0)
                & crate::ast::CardTypeMask::PLANESWALKER.0)
                != 0
                && ((flt.all_types.0 | flt.any_types.0) & crate::ast::CardTypeMask::CREATURE.0)
                    == 0;
            flt.predicates.push(if is_planeswalker_only {
                FilterPredicate::OfChosenPlaneswalkerType
            } else {
                FilterPredicate::OfChosenCreatureType
            });
            continue;
        }
        if ts.eat_phrase(&["type", "you", "chose"]) {
            flt.predicates.push(FilterPredicate::OfChosenCreatureType);
            continue;
        }
        if ts.eat_any_phrase(&[
            &["in", "the", "sector", "of", "your", "choice"],
            &["in", "a", "sector", "of", "your", "choice"],
        ]) {
            flt.predicates.push(FilterPredicate::InSectorOfChoice);
            continue;
        }
        if ts.eat_phrase(&["in", "the", "same", "sector"]) {
            flt.predicates.push(FilterPredicate::InSameSector);
            continue;
        }
        if ts.eat_phrase(&["in", "each", "sector"]) {
            flt.predicates.push(FilterPredicate::InEachSector);
            continue;
        }
        if ts.eat_any_phrase(&[
            &["in", "a", "pile", "with", "the", "chosen", "label"],
            &["in", "the", "pile", "with", "the", "chosen", "label"],
        ]) {
            flt.predicates.push(FilterPredicate::InPileWithChosenLabel);
            continue;
        }
        // `that share(s) a card type with the top card of a library` (`Skybreen`)
        {
            let scp = ts.checkpoint();
            if ts.eat_any_phrase(&[
                &["that", "share", "a", "card", "type", "with"],
                &["that", "shares", "a", "card", "type", "with"],
            ]) && let Ok(subj) = try_parse(ts, parse_subject_ref)
            {
                flt.predicates
                    .push(FilterPredicate::SharesAnyCardTypeWith(Box::new(subj)));
                continue;
            }
            ts.restore(scp);
        }
        if ts.eat_any_phrase(&[
            &["for", "which", "they", "were", "chosen"],
            &["for", "which", "that", "player", "was", "chosen"],
        ]) {
            flt.predicates.push(FilterPredicate::ChosenForOpponent);
            continue;
        }
        {
            let ecp = ts.checkpoint();
            if ts.eat_any_phrase(&[
                &["you", "exiled", "with", "cards", "named"],
                &["exiled", "with", "cards", "named"],
            ]) && let Some(name) = parse_one_proper_card_name(ts)
            {
                flt.predicates
                    .push(FilterPredicate::ExiledWithCardsNamed(name));
                continue;
            }
            ts.restore(ecp);
        }
        if ts.eat_any_phrase(&[
            &["in", "the", "pile", "of", "their", "choice"],
            &["in", "the", "pile", "of", "your", "choice"],
            &["in", "their", "chosen", "pile"],
            &["in", "your", "chosen", "pile"],
            &["in", "that", "player's", "chosen", "pile"],
        ]) {
            flt.predicates.push(FilterPredicate::InChosenPile);
            continue;
        }
        if ts.eat_phrase(&["drawn", "this", "turn"]) {
            flt.predicates.push(FilterPredicate::DrawnThisTurn);
            continue;
        }
        if let Some(p) = super::try_eat_of_player_choice(ts) {
            flt.predicates.push(FilterPredicate::OfPlayerChoice(p));
            continue;
        }
        {
            let ew_cp = ts.checkpoint();
            if ts.eat_phrase(&["exiled", "with"]) {
                if ts.eat_tilde() || ts.eat_word("it") {
                    flt.flags = flt.flags.union(FilterFlags::EXILED_WITH_SELF);
                    continue;
                }
                if let Some(name) = parse_one_proper_card_name(ts) {
                    flt.predicates
                        .push(FilterPredicate::ExiledWithCardsNamed(name));
                    continue;
                }
            }
            ts.restore(ew_cp);
        }
        {
            let acp = ts.checkpoint();
            if ts.eat_phrase(&["assimilated", "with"]) && (ts.eat_tilde() || ts.eat_word("it")) {
                flt.predicates.push(FilterPredicate::AssimilatedWithSelf);
                continue;
            }
            ts.restore(acp);
        }
        if ts.eat_any_phrase(&[
            &["from", "among", "the", "cards", "milled", "this", "way"],
            &["from", "among", "the", "cards", "exiled", "this", "way"],
            &["from", "among", "the", "cards", "revealed", "this", "way"],
            &["from", "among", "cards", "milled", "this", "way"],
            &["from", "among", "cards", "discarded", "this", "way"],
            &["among", "the", "cards", "milled", "this", "way"],
            &["among", "the", "cards", "exiled", "this", "way"],
            &["among", "the", "cards", "revealed", "this", "way"],
            &["from", "among", "them"],
            &["from", "among", "those", "cards"],
            &["from", "among", "those", "milled", "cards"],
            &["from", "among", "those", "revealed", "cards"],
            &["from", "among", "the", "milled", "cards"],
            &["from", "among", "the", "exiled", "cards"],
            &["from", "among", "the", "revealed", "cards"],
            &["from", "among", "the", "discarded", "cards"],
            &["from", "among", "the", "copies"],
            &["among", "the", "milled", "cards"],
            &["among", "the", "exiled", "cards"],
            &["among", "the", "revealed", "cards"],
            &["among", "them"],
            &["from", "it"],
            &["among", "those", "cards"],
        ]) {
            flt.predicates.push(FilterPredicate::AmongPriorCards);
            continue;
        }
        if flt.controller.is_none() {
            let ex_cp = ts.checkpoint();
            if ts.eat_any_phrase(&[
                &["from", "among", "cards", "exiled", "with"],
                &["among", "cards", "exiled", "with"],
            ]) && (ts.eat_tilde() || ts.eat_word("it"))
            {
                flt.flags = flt.flags.union(FilterFlags::EXILED_WITH_SELF);
                if ts.eat_phrase(&["this", "turn"]) {
                    flt.flags = flt.flags.union(FilterFlags::ENTERED_THIS_TURN);
                }
                continue;
            }
            ts.restore(ex_cp);
        }

        // Attached-to relative clause
        if ts.eat_any_phrase(&[&["that's", "attached", "to"], &["attached", "to"]]) {
            let host = parse_subject_ref(ts)?;
            flt.predicates
                .push(FilterPredicate::AttachedTo(Box::new(host)));
            continue;
        }

        // `with a ½ on it` (`Fraction Jackson`)
        {
            let hcp = ts.checkpoint();
            if ts.eat_phrase(&["with", "a"])
                && ts.next_half_number() == Some(1)
                && ts.eat_phrase(&["on", "it"])
            {
                flt.predicates.push(FilterPredicate::HasHalfFraction);
                continue;
            }
            ts.restore(hcp);
        }

        // `with flavor text` / `without flavor text`
        if ts.eat_phrase(&["with", "flavor", "text"]) {
            flt.predicates.push(FilterPredicate::HasFlavorText(true));
            continue;
        }
        if ts.eat_phrase(&["without", "flavor", "text"]) {
            flt.predicates.push(FilterPredicate::HasFlavorText(false));
            continue;
        }
        // `with art by the chosen artist` / `with art by that artist` / `with art by the artist of your choice`
        if ts.eat_any_phrase(&[
            &["with", "art", "by", "the", "chosen", "artist"],
            &["with", "art", "by", "that", "artist"],
        ]) {
            flt.predicates
                .push(FilterPredicate::HasArtBy(crate::v2::ir::ArtistSpec::Chosen));
            continue;
        }
        if ts.eat_phrase(&["with", "art", "by", "the", "artist", "of", "your", "choice"]) {
            flt.predicates.push(FilterPredicate::HasArtBy(
                crate::v2::ir::ArtistSpec::OfYourChoice,
            ));
            continue;
        }
        if ts.eat_phrase(&["with", "the", "same", "artist"]) {
            flt.predicates.push(FilterPredicate::ShareAnArtist);
            if ts.eat_phrase(&["and", "different", "names"]) {
                flt.flags = flt.flags.union(FilterFlags::DIFFERENT_NAMES);
            }
            continue;
        }
        // `with the chosen border` / `with the chosen rarity` / `with the chosen watermark` / `with a watermark`
        if ts.eat_phrase(&["with", "the", "chosen", "border"]) {
            flt.predicates.push(FilterPredicate::HasChosenBorder);
            continue;
        }
        if ts.eat_phrase(&["with", "the", "chosen", "rarity"]) {
            flt.predicates.push(FilterPredicate::HasChosenRarity);
            continue;
        }
        if ts.eat_phrase(&[
            "with",
            "a",
            "collector",
            "number",
            "of",
            "the",
            "chosen",
            "value",
        ]) {
            flt.predicates
                .push(FilterPredicate::CollectorNumberEqualsChosenValue);
            continue;
        }
        if ts.eat_phrase(&["with", "the", "chosen", "watermark"]) {
            flt.predicates.push(FilterPredicate::HasWatermark(
                crate::v2::ir::WatermarkSpec::Chosen,
            ));
            continue;
        }
        if ts.eat_phrase(&["with", "a", "watermark"]) || ts.eat_phrase(&["with", "watermarks"]) {
            flt.predicates.push(FilterPredicate::HasWatermark(
                crate::v2::ir::WatermarkSpec::Any,
            ));
            continue;
        }
        if ts.eat_phrase(&["without", "reminder", "text"]) {
            flt.predicates.push(FilterPredicate::WithoutReminderText);
            continue;
        }
        if ts.eat_any_phrase(&[
            &["whose", "name", "starts", "with", "the", "chosen", "letter"],
            &["whose", "name", "begins", "with", "the", "chosen", "letter"],
        ]) {
            flt.predicates
                .push(FilterPredicate::NameStartsWithChosenLetter);
            continue;
        }
        if ts.eat_phrase(&[
            "that", "has", "the", "chosen", "letter", "in", "its", "name",
        ]) || ts.eat_phrase(&[
            "that", "have", "the", "chosen", "letter", "in", "their", "name",
        ]) {
            flt.predicates
                .push(FilterPredicate::NameContainsChosenLetter);
            continue;
        }
        if ts.eat_phrase(&["that", "are", "rare", "or", "mythic", "rare"]) {
            flt.predicates.push(FilterPredicate::HasRarity(vec![
                crate::v2::ir::CardRarity::Rare,
                crate::v2::ir::CardRarity::MythicRare,
            ]));
            continue;
        }
        {
            let mcp = ts.checkpoint();
            if ts.eat_phrase(&["with", "the", "most", "lines", "of", "text"])
                && eat_in_possessive_text_box(ts)
            {
                flt.predicates.push(FilterPredicate::MostLinesInTextBox);
                continue;
            }
            ts.restore(mcp);
        }
        {
            let acp = ts.checkpoint();
            if ts.eat_phrase(&["with", "the", "first", "name", "alphabetically", "among"])
                && let Ok(among) = try_parse(ts, parse_object_filter)
                && !among.is_empty()
            {
                flt.predicates
                    .push(FilterPredicate::FirstAlphabeticallyAmong(Box::new(among)));
                continue;
            }
            ts.restore(acp);
        }
        {
            let lcp = ts.checkpoint();
            if ts.eat_phrase(&["with", "the", "lowest", "collector", "number", "among"])
                && let Ok(among) = try_parse(ts, parse_object_filter)
                && !among.is_empty()
            {
                flt.predicates
                    .push(FilterPredicate::LowestCollectorNumberAmong(Box::new(among)));
                continue;
            }
            ts.restore(lcp);
        }
        {
            let rcp = ts.checkpoint();
            if ts.eat_any_phrase(&[&["that", "refer", "to"], &["that", "refers", "to"]])
                && let Ok(target) = try_parse(ts, parse_object_filter)
                && !target.is_empty()
                && ts.eat_any_phrase(&[
                    &["in", "their", "rules", "text"],
                    &["in", "its", "rules", "text"],
                ])
            {
                flt.predicates
                    .push(FilterPredicate::RefersToInRulesText(Box::new(target)));
                continue;
            }
            ts.restore(rcp);
        }
        if ts.eat_any_phrase(&[
            &[
                "with", "the", "chosen", "word", "in", "their", "text", "box",
            ],
            &["with", "the", "chosen", "word", "in", "its", "text", "box"],
        ]) {
            flt.predicates.push(FilterPredicate::HasChosenWordInTextBox);
            continue;
        }
        if ts.eat_phrase(&["with", "the", "longest", "name"]) {
            flt.predicates.push(FilterPredicate::LongestNameAmong);
            continue;
        }
        if ts.eat_any_phrase(&[
            &["facing", "left", "in", "its", "art"],
            &["facing", "left", "in", "their", "art"],
        ]) {
            flt.predicates.push(FilterPredicate::FacingInArt(
                crate::v2::ir::ArtFacingDirection::Left,
            ));
            continue;
        }
        if ts.eat_any_phrase(&[
            &["facing", "right", "in", "its", "art"],
            &["facing", "right", "in", "their", "art"],
        ]) {
            flt.predicates.push(FilterPredicate::FacingInArt(
                crate::v2::ir::ArtFacingDirection::Right,
            ));
            continue;
        }
        {
            let acp = ts.checkpoint();
            if ts.eat_phrase(&["to", "the", "left", "and", "right", "of"])
                && let Ok(reference) = try_parse(ts, parse_subject_ref)
            {
                flt.predicates
                    .push(FilterPredicate::AdjacentTo(Box::new(reference)));
                continue;
            }
            ts.restore(acp);
        }
        // `on the other side of the volcano` (`Problematic Volcano`)
        if ts.eat_phrase(&["on", "the", "other", "side", "of", "the", "volcano"]) {
            flt.predicates.push(FilterPredicate::OnOtherSideOfSource);
            continue;
        }
        // `with an odd/even number of words in its name` (`Oddly Uneven`)
        {
            let wcp = ts.checkpoint();
            if ts.eat_phrase(&["with", "an", "odd", "number", "of", "words"])
                && ts.eat_any_phrase(&[&["in", "its", "name"], &["in", "their", "name"]])
            {
                flt.predicates
                    .push(FilterPredicate::NameWordCountParity { odd: true });
                continue;
            }
            ts.restore(wcp);
            if ts.eat_phrase(&["with", "an", "even", "number", "of", "words"])
                && ts.eat_any_phrase(&[&["in", "its", "name"], &["in", "their", "name"]])
            {
                flt.predicates
                    .push(FilterPredicate::NameWordCountParity { odd: false });
                continue;
            }
            ts.restore(wcp);
        }
        // `whose name begins with a letter in the chosen range` (`Main Event Horizon`)
        {
            let lcp = ts.checkpoint();
            if ts.eat_phrase(&["whose", "name", "begins", "with"]) {
                if ts.eat_phrase(&["a", "letter", "in", "the", "chosen", "range"]) {
                    flt.predicates
                        .push(FilterPredicate::NameBeginsWithLetterInChosenRange);
                    continue;
                }
                if ts.eat_phrase(&["the", "same", "letter", "as", "the", "exiled", "card"]) {
                    flt.predicates
                        .push(FilterPredicate::NameBeginsWithSameLetterAsExiled);
                    continue;
                }
            }
            ts.restore(lcp);
        }
        // `with that set's expansion symbol` (`World-Bottling Kit`)
        if ts.eat_phrase(&["with", "that", "set's", "expansion", "symbol"]) {
            flt.predicates
                .push(FilterPredicate::HasChosenSetExpansionSymbol);
            continue;
        }
        // `with the chosen object in its art` (`Ignacio of Myra's Marvels`)
        if ts.eat_any_phrase(&[
            &["with", "the", "chosen", "object", "in", "its", "art"],
            &["with", "the", "chosen", "object", "in", "their", "art"],
        ]) {
            flt.predicates.push(FilterPredicate::ChosenObjectInArt);
            continue;
        }
        // `that doesn't have the same art as a permanent you control` (`Park Map`)
        {
            let art_cp = ts.checkpoint();
            if ts.eat_phrase(&["that", "doesn't", "have", "the", "same", "art", "as"])
                && let Ok(other_flt) = try_parse(ts, parse_object_filter)
                && other_flt
                    == (ObjectFilter {
                        any_permanent: true,
                        controller: Some(crate::ast::ControllerRelation::You),
                        ..Default::default()
                    })
            {
                flt.predicates
                    .push(FilterPredicate::DoesNotShareArtWithControlledPermanent);
                continue;
            }
            ts.restore(art_cp);
        }
        // `with the chosen character in its name, flavor text, or art` (`Vorthos, Steward of Myth`)
        {
            let ch_cp = ts.checkpoint();
            if ts.eat_phrase(&["with", "the", "chosen", "character", "in"])
                && ts.eat_any_word(&["its", "their"])
                && parse_name_flavor_or_art_list(ts)
            {
                flt.predicates
                    .push(FilterPredicate::ChosenCharacterInNameFlavorOrArt);
                continue;
            }
            ts.restore(ch_cp);
        }
        // `that [each] have/has a hat [and/or <stat> <cmp>]`, `wearing hats in their art`,
        // `with a hat`, `without a hat` (`Goblin Haberdasher`, `T.A.P.P.E.R.`, `Park Re-Entry`, `Goblin Girder Gang`)
        {
            let hat_cp = ts.checkpoint();
            if ts.eat_any_phrase(&[
                &["that", "each", "have", "a", "hat"],
                &["that", "has", "a", "hat"],
                &["that", "have", "a", "hat"],
                &["wearing", "hats", "in", "their", "art"],
                &["wearing", "a", "hat", "in", "its", "art"],
                &["with", "a", "hat"],
            ]) {
                if ts.eat_word("and/or") {
                    if let Some((stat, base)) = parse_single_stat_kind_with_base(ts)
                        && let Ok((op, value)) = try_parse(ts, parse_stat_comparison)
                    {
                        flt.predicates.push(FilterPredicate::AnyOfFilters(vec![
                            ObjectFilter {
                                predicates: vec![FilterPredicate::HasHat { negated: false }],
                                ..Default::default()
                            },
                            ObjectFilter {
                                stat_bounds: vec![StatBound {
                                    stat,
                                    op,
                                    value: Box::new(value),
                                    total: false,
                                    base,
                                }],
                                ..Default::default()
                            },
                        ]));
                        continue;
                    }
                    ts.restore(hat_cp);
                } else {
                    flt.predicates
                        .push(FilterPredicate::HasHat { negated: false });
                    continue;
                }
            }
            ts.restore(hat_cp);
        }
        if ts.eat_phrase(&["without", "a", "hat"]) {
            flt.predicates
                .push(FilterPredicate::HasHat { negated: true });
            continue;
        }
        // `with <N> or more legs` (`Jermane, Pride of the Circus`)
        {
            let leg_cp = ts.checkpoint();
            if ts.eat_word("with")
                && let Some(n) = ts.next_number(false)
                && let Ok(count) = u32::try_from(n)
                && count > 0
                && ts.eat_phrase(&["or", "more", "legs"])
            {
                flt.predicates.push(FilterPredicate::HasLegsAtLeast(count));
                continue;
            }
            ts.restore(leg_cp);
        }
        // `whose name begins with either of the chosen letters` (`Leading Performance`)
        if ts.eat_phrase(&[
            "whose", "name", "begins", "with", "either", "of", "the", "chosen", "letters",
        ]) {
            flt.predicates
                .push(FilterPredicate::NameBeginsWithEitherChosenLetter);
            continue;
        }
        // `with an identical mana cost` (`Killer Cosplay`)
        if ts.eat_phrase(&["with", "an", "identical", "mana", "cost"]) {
            flt.predicates
                .push(FilterPredicate::IdenticalManaCostToAttached);
            continue;
        }
        // `currently legal in the <Format> format` (`Standard Procedure`)
        {
            let fmt_cp = ts.checkpoint();
            if ts.eat_phrase(&["currently", "legal", "in", "the"])
                && let Some(fmt) = ts.next_word()
                && ts.eat_word("format")
            {
                flt.predicates
                    .push(FilterPredicate::CurrentlyLegalInFormat(fmt.to_owned()));
                continue;
            }
            ts.restore(fmt_cp);
        }
        // `in the winning deck of the latest <Event>` (`Metagamer`)
        {
            let ev_cp = ts.checkpoint();
            if ts.eat_phrase(&["in", "the", "winning", "deck", "of", "the", "latest"]) {
                let mut words = Vec::new();
                while let Some(w) = ts.peek_word() {
                    if w.chars().next().is_some_and(char::is_uppercase) {
                        words.push(w.to_owned());
                        let _ = ts.next_tok();
                    } else {
                        break;
                    }
                }
                if !words.is_empty() {
                    flt.predicates
                        .push(FilterPredicate::InWinningDeckOfEvent(words.join(" ")));
                    continue;
                }
            }
            ts.restore(ev_cp);
        }
        // `with the indicated numeral in its mana cost, text box, power, or toughness` (`Baron Von Count`)
        {
            let num_cp = ts.checkpoint();
            if ts.eat_phrase(&["with", "the", "indicated", "numeral", "in", "its"])
                && parse_numeral_characteristic_list(ts)
            {
                flt.predicates
                    .push(FilterPredicate::IndicatedNumeralInCharacteristics);
                continue;
            }
            ts.restore(num_cp);
        }
        // `of a type showing on ~` (`Bucket List`)
        {
            let show_cp = ts.checkpoint();
            if ts.eat_phrase(&["of", "a", "type", "showing", "on"]) && ts.eat_tilde() {
                flt.predicates.push(FilterPredicate::OfTypeShowingOnSource);
                continue;
            }
            ts.restore(show_cp);
        }
        // `stuck together to form it` / `stuck together to form ~` (`S.N.O.T.`)
        {
            let st_cp = ts.checkpoint();
            if ts.eat_phrase(&["stuck", "together", "to", "form"])
                && (ts.eat_word("it") || ts.eat_tilde())
            {
                flt.predicates
                    .push(FilterPredicate::StuckTogetherFormingSelf);
                continue;
            }
            ts.restore(st_cp);
        }
        // `in any game you can see from your seat` (`Ass Whuppin'`)
        {
            let vis_cp = ts.checkpoint();
            if ts.eat_phrase(&[
                "in", "any", "game", "you", "can", "see", "from", "your", "seat",
            ]) {
                flt.predicates
                    .push(FilterPredicate::InAnyGameVisibleFromSeat);
                continue;
            }
            ts.restore(vis_cp);
        }
        // `with __________` (`Inspirational Antelope`)
        {
            let blank_cp = ts.checkpoint();
            if ts.eat_word("with") && ts.eat_blank_line() {
                flt.predicates
                    .push(FilterPredicate::WithChosenKeywordOrAbilityWord);
                continue;
            }
            ts.restore(blank_cp);
        }
        // `with the chosen item in its art` (`Scavenger Hunt`)
        {
            let art_cp = ts.checkpoint();
            if ts.eat_phrase(&["with", "the", "chosen", "item", "in", "its", "art"]) {
                flt.predicates.push(FilterPredicate::WithChosenItemInArt);
                continue;
            }
            ts.restore(art_cp);
        }
        // `with a tail` / `with any part of its head higher than the bar` (`Fluttershy`, `Bar Entry`)
        {
            let feat_cp = ts.checkpoint();
            if ts.eat_phrase(&["with", "a", "tail"]) {
                flt.predicates.push(FilterPredicate::HasArtFeature(
                    crate::v2::ir::ArtFeature::Tail,
                ));
                continue;
            }
            if ts.eat_phrase(&["with", "any", "part", "of", "its", "head"])
                && eat_higher_than_bar_tail(ts)
            {
                flt.predicates.push(FilterPredicate::HasArtFeature(
                    crate::v2::ir::ArtFeature::HeadHigherThanBar,
                ));
                continue;
            }
            ts.restore(feat_cp);
        }
        // `that doesn't share a color with clothing worn by its controller` (`Prismatic Wardrobe`)
        {
            let cloth_cp = ts.checkpoint();
            if ts.eat_phrase(&["that", "doesn't", "share", "a", "color", "with"])
                && eat_controller_clothing_tail(ts)
            {
                flt.predicates
                    .push(FilterPredicate::DoesNotShareColorWithControllerClothing);
                continue;
            }
            ts.restore(cloth_cp);
        }
        // `cast by players wearing at least one item of women's clothing` (`Ladies' Knight`)
        {
            let wear_cp = ts.checkpoint();
            if ts.eat_phrase(&["cast", "by", "players", "wearing", "at", "least"])
                && let Some(n) = ts.next_number(false)
                && let Ok(min_items) = u32::try_from(n)
                && ts.eat_any_word(&["item", "items"])
                && ts.eat_phrase(&["of", "women's", "clothing"])
            {
                flt.predicates.push(FilterPredicate::CastByPlayerWearing {
                    clothing: crate::v2::ir::ClothingKind::WomensClothing,
                    min_items,
                });
                continue;
            }
            ts.restore(wear_cp);
        }
        // Physical touch/land predicates (`Chaos Orb`, `Falling Star`, `Chaos Confetti`, `Slaying Mantis`, `Cramped Bunker`)
        {
            let touch_cp = ts.checkpoint();
            if ts.eat_phrase(&["that", "isn't", "touching"])
                && let Ok(source) = try_parse(ts, parse_subject_ref)
            {
                flt.predicates.push(FilterPredicate::TouchedBy {
                    source: Box::new(source),
                    negated: true,
                    as_entered: false,
                });
                continue;
            }
            ts.restore(touch_cp);
            if ts.eat_phrase(&["that", "a", "piece", "touches"]) {
                flt.predicates.push(FilterPredicate::TouchedBy {
                    source: Box::new(SubjectRef::SelfObject),
                    negated: false,
                    as_entered: false,
                });
                continue;
            }
            if ts.eat_phrase(&["that", "die", "is", "touching"]) {
                flt.predicates.push(FilterPredicate::TouchedByPhysicalDie);
                continue;
            }
            if ts.eat_phrase(&["that", "card", "is", "touching"]) {
                flt.predicates.push(FilterPredicate::TouchedByThrownCard);
                continue;
            }
            if ts.eat_phrase(&["completely", "covered", "by", "those", "cards"]) {
                flt.predicates
                    .push(FilterPredicate::CompletelyCoveredByDroppedCards);
                continue;
            }
            ts.restore(touch_cp);
            if ts.eat_phrase(&["that", "it", "touched", "as", "it", "entered"])
                || ts.eat_phrase(&["it", "touched", "as", "it", "entered"])
            {
                flt.predicates.push(FilterPredicate::TouchedBy {
                    source: Box::new(SubjectRef::SelfObject),
                    negated: false,
                    as_entered: true,
                });
                continue;
            }
            ts.restore(touch_cp);
            if ts.eat_any_phrase(&[
                &["that", "it", "touches"],
                &["it", "touches"],
                &["it", "lands", "on"],
            ]) {
                flt.predicates.push(FilterPredicate::TouchedBy {
                    source: Box::new(SubjectRef::SelfObject),
                    negated: false,
                    as_entered: false,
                });
                continue;
            }
            ts.restore(touch_cp);
        }
        {
            let fcp = ts.checkpoint();
            if ts.eat_any_phrase(&[&["that", "has"], &["that", "have"]])
                && ts.eat_phrase(&["the", "chosen", "letter"])
                && ts.eat_phrase(&["in", "the"])
                && ts
                    .peek_word()
                    .is_some_and(|w| w.eq_ignore_ascii_case("first"))
            {
                ts.next_word();
                if ts.eat_phrase(&["word", "of"])
                    && ts.eat_any_word(&["its", "their"])
                    && ts.eat_word("name")
                {
                    flt.predicates
                        .push(FilterPredicate::ChosenLetterInFirstWordOfName);
                    continue;
                }
            }
            ts.restore(fcp);
        }
        {
            let wcp = ts.checkpoint();
            if ts.eat_any_phrase(&[
                &[
                    "that", "shares", "a", "complete", "word", "in", "its", "name", "with",
                ],
                &[
                    "that", "share", "a", "complete", "word", "in", "their", "name", "with",
                ],
            ]) {
                let _ = ts.eat_phrase(&["the", "name", "of"]);
                if let Ok(other) = try_parse(ts, crate::v2::filter::parse_subject_ref) {
                    flt.predicates
                        .push(FilterPredicate::SharesCompleteWordInNameWith(Box::new(
                            other,
                        )));
                    continue;
                }
            }
            ts.restore(wcp);
        }
        if ts.eat_phrase(&["target", "player's", "team", "controls"]) {
            flt.predicates.push(FilterPredicate::ControlledByPlayerRef(
                PlayerRef::TargetPlayersTeam,
            ));
            continue;
        }
        // `, emblem, or gameplay tracker` (`Naturalize 2`)
        {
            let ncp = ts.checkpoint();
            if ts.eat_comma()
                && ts.eat_word("emblem")
                && ts.eat_comma()
                && ts.eat_phrase(&["or", "gameplay", "tracker"])
            {
                flt.predicates
                    .push(FilterPredicate::OrEmblemOrGameplayTracker);
                continue;
            }
            ts.restore(ncp);
        }
        // `with a/an <Faction Name> watermark`
        {
            let wcp = ts.checkpoint();
            if ts.eat_word("with") && ts.eat_any_word(&["a", "an"]) {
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
                    flt.predicates.push(FilterPredicate::HasWatermark(
                        crate::v2::ir::WatermarkSpec::Named(parts.join(" ")),
                    ));
                    continue;
                }
            }
            ts.restore(wcp);
        }
        // `that CHOICE <slot>` (`Convention Maro`)
        {
            let ccp = ts.checkpoint();
            if ts.eat_phrase(&["that", "choice"])
                && let Some(w) = ts.peek_word()
                && w.len() == 1
                && let Some(ch) = w.chars().next()
                && ch.is_ascii_uppercase()
            {
                ts.next_word();
                flt.predicates
                    .push(FilterPredicate::MatchesDeckChoiceSlot(ch));
                continue;
            }
            ts.restore(ccp);
        }
        // `with (fewer|more) letters in its name` (`Stone-Cold Basilisk`)
        {
            let lcp = ts.checkpoint();
            if ts.eat_word("with") {
                let op = if ts.eat_word("fewer") {
                    Some(CompareOp::Lt)
                } else if ts.eat_word("more") {
                    Some(CompareOp::Gt)
                } else {
                    None
                };
                if let Some(op) = op
                    && ts.eat_phrase(&["letters", "in", "its", "name"])
                {
                    flt.predicates
                        .push(FilterPredicate::NameLetterCountCompare {
                            op,
                            reference: Box::new(SubjectRef::SelfObject),
                        });
                    continue;
                }
            }
            ts.restore(lcp);
        }
        // `with [exactly] <val|the chosen number of> word(s) in its name` / `with reminder text` / `with a <N>-word name` / `with the chosen number of lines of flavor text`
        {
            let wcp = ts.checkpoint();
            if ts.eat_word("with") {
                let after_with = ts.checkpoint();
                let exact = ts.eat_word("exactly");
                let count = if ts.eat_phrase(&["the", "chosen", "number", "of"]) {
                    Some(ValueExpr::ChosenNumber)
                } else {
                    try_parse(ts, parse_value_expr).ok()
                };
                if let Some(count) = count {
                    let or_more = !exact && ts.eat_phrase(&["or", "more"]);
                    if (exact || or_more || matches!(count, ValueExpr::ChosenNumber))
                        && ts.eat_any_word(&["word", "words"])
                        && ts.eat_phrase(&["in", "its", "name"])
                    {
                        flt.predicates.push(FilterPredicate::WordsInNameCount {
                            count: Box::new(count),
                            exact: !or_more,
                        });
                        continue;
                    }
                    if !or_more
                        && ts.eat_any_word(&["word", "words"])
                        && ts.eat_phrase(&["in", "its", "name"])
                    {
                        flt.predicates.push(FilterPredicate::WordsInNameCount {
                            count: Box::new(count),
                            exact,
                        });
                        continue;
                    }
                }
                ts.restore(after_with);
                // `with reminder text` (`Duh`)
                if ts.eat_phrase(&["reminder", "text"]) {
                    flt.predicates.push(FilterPredicate::HasReminderText);
                    continue;
                }
                ts.restore(after_with);
                // `with a two-word name` (`Double Header`)
                if ts.eat_word("a")
                    && let Some(w) = ts.next_word()
                    && let Some(prefix) = w.strip_suffix("-word")
                    && let Some(n) = match prefix.to_ascii_lowercase().as_str() {
                        "one" => Some(1),
                        "two" => Some(2),
                        "three" => Some(3),
                        "four" => Some(4),
                        "five" => Some(5),
                        _ => prefix.parse::<i32>().ok(),
                    }
                    && ts.eat_word("name")
                {
                    flt.predicates.push(FilterPredicate::WordsInNameCount {
                        count: Box::new(ValueExpr::Const(n)),
                        exact: true,
                    });
                    continue;
                }
                ts.restore(after_with);
                // `with the chosen number of lines of flavor text` (`Hardy of Myra's Marvels`)
                if ts.eat_phrase(&[
                    "the", "chosen", "number", "of", "lines", "of", "flavor", "text",
                ]) {
                    flt.predicates
                        .push(FilterPredicate::FlavorTextLinesCount(Box::new(
                            ValueExpr::ChosenNumber,
                        )));
                    continue;
                }
            }
            ts.restore(wcp);
        }
        // `from outside the game` followed by a relative clause (`Spike, Tournament Grinder`)
        {
            let ocp = ts.checkpoint();
            if ts.eat_phrase(&["from", "outside", "the", "game"])
                && ts
                    .peek_word()
                    .is_some_and(|w| w.eq_ignore_ascii_case("that"))
            {
                flt.zones.push(crate::v2::ir::ZoneRef {
                    zone: crate::v2::ir::ZoneKind::OutsideTheGame,
                    owner: crate::v2::ir::ZoneOwner::Default,
                });
                let rcp = ts.checkpoint();
                if ts.eat_word("that") && parse_banned_or_restricted_clause(ts) {
                    flt.predicates
                        .push(FilterPredicate::BannedOrRestrictedInConstructed);
                } else {
                    ts.restore(rcp);
                }
                continue;
            }
            ts.restore(ocp);
        }
        // `with a/an <feature> in its art` (`Acornelia, Fashionable Filcher`, `Pinkie Pie`)
        {
            let acp = ts.checkpoint();
            if ts.eat_word("with") && ts.eat_any_word(&["a", "an"]) {
                let mut words = Vec::new();
                while words.len() < 3 {
                    if ts.peek_word().is_some_and(|w| w.eq_ignore_ascii_case("in")) {
                        break;
                    }
                    if let Some(w) = ts.peek_word() {
                        if w.eq_ignore_ascii_case("and")
                            || w.eq_ignore_ascii_case("or")
                            || w.eq_ignore_ascii_case("not")
                        {
                            words.clear();
                            break;
                        }
                        words.push(w.to_ascii_lowercase());
                        ts.next_tok();
                    } else {
                        break;
                    }
                }
                if !words.is_empty() && ts.eat_phrase(&["in", "its", "art"]) {
                    flt.predicates
                        .push(FilterPredicate::HasInArt(words.join(" ")));
                    continue;
                }
            }
            ts.restore(acp);
        }
        // `on top of a library` (`Yet Another Aether Vortex`: indefinite `a library` only so
        // `Put <obj> on top of your/their/its owner's library` keeps its zone destination intact)
        if ts.eat_phrase(&["on", "top", "of", "a", "library"]) {
            flt.zones.push(ZoneRef {
                zone: ZoneKind::Library,
                owner: ZoneOwner::Default,
            });
            flt.predicates.push(FilterPredicate::OnTopOfLibrary);
            continue;
        }
        // `with the chosen word in its <text fields>` (`Bicycle Elemental`: `name, type line, and/or rules text`)
        {
            let wcp = ts.checkpoint();
            if ts.eat_phrase(&["with", "the", "chosen", "word", "in", "its"]) {
                let mut name = false;
                let mut type_line = false;
                let mut rules_text = false;
                let mut fields = 0u8;
                loop {
                    let fcp = ts.checkpoint();
                    if fields > 0 {
                        let had_comma = ts.eat_comma();
                        let had_conj = ts.eat_any_word(&["and/or", "or", "and"]);
                        if !had_comma && !had_conj {
                            ts.restore(fcp);
                            break;
                        }
                    }
                    if ts.eat_word("name") {
                        name = true;
                        fields += 1;
                        continue;
                    }
                    if ts.eat_phrase(&["type", "line"]) {
                        type_line = true;
                        fields += 1;
                        continue;
                    }
                    if ts.eat_phrase(&["rules", "text"]) {
                        rules_text = true;
                        fields += 1;
                        continue;
                    }
                    ts.restore(fcp);
                    break;
                }
                if fields > 0 {
                    flt.predicates.push(FilterPredicate::HasChosenWordInText {
                        name,
                        type_line,
                        rules_text,
                    });
                    continue;
                }
            }
            ts.restore(wcp);
        }

        // `without a/an [<kind>] counter(s) on it`
        {
            let wcp = ts.checkpoint();
            if ts.eat_word("without") {
                let _ = ts.eat_any_word(&["a", "an"]);
                let ck = opt(ts, parse_counter_kind);
                if ts.eat_any_word(&["counter", "counters"])
                    && ts.eat_any_phrase(&[&["on", "it"], &["on", "them"]])
                {
                    if let Some(kind) = ck {
                        push_exclude_filter(
                            flt,
                            ObjectFilter {
                                predicates: vec![FilterPredicate::HasCounterKind(kind)],
                                ..Default::default()
                            },
                        );
                    } else {
                        flt.flags = flt.flags.union(FilterFlags::WITHOUT_COUNTERS);
                    }
                    continue;
                }
            }
            ts.restore(wcp);
        }
        // `from anywhere other than their/your hand(s)`
        if ts.eat_any_phrase(&[
            &["from", "anywhere", "other", "than", "their", "hands"],
            &["from", "anywhere", "other", "than", "their", "hand"],
            &["from", "anywhere", "other", "than", "your", "hand"],
        ]) {
            flt.predicates.push(FilterPredicate::FromOutsideHand);
            continue;
        }
        {
            let zcp = ts.checkpoint();
            if ts.eat_phrase(&["in", "any", "zone", "other", "than", "the", "battlefield"]) {
                if ts.eat_phrase(&["or", "the", "stack"]) {
                    flt.predicates
                        .push(FilterPredicate::NotOnBattlefieldOrStack);
                    continue;
                }
                flt.flags = flt.flags.union(FilterFlags::NOT_ON_BATTLEFIELD);
                continue;
            }
            ts.restore(zcp);
        }
        // `without <kw>` (e.g. `creature without flying`) -- MUST checkpoint so `without paying its mana cost` is never eaten!
        {
            let wcp = ts.checkpoint();
            if ts.eat_word("without")
                && let Ok((kws, _)) = try_parse(ts, parse_filter_keyword_list)
            {
                flt.forbidden_keywords
                    .extend(kws.into_iter().map(|k| k.kind));
                continue;
            }
            ts.restore(wcp);
        }

        // Stat bounds & `with different names` & `with <kw>` & `with <counter>` (supports optional `each with ...` and `and with ...`)
        if ts.peek_word().is_some_and(|w| {
            w.eq_ignore_ascii_case("with")
                || w.eq_ignore_ascii_case("each")
                || (w.eq_ignore_ascii_case("and")
                    && ts.peek_n(1).is_some_and(|t| {
                        matches!(t.kind, TokenKind::Word(nw) if nw.eq_ignore_ascii_case("with"))
                    }))
        }) {
            let cp = ts.checkpoint();
            let had_and = ts.eat_word("and");
            let _ = !had_and && ts.eat_word("each");
            if !ts.eat_word("with") {
                ts.restore(cp);
                break;
            }
            {
                let rcp = ts.checkpoint();
                if let Some(op) = eat_phrase_table(
                    ts,
                    &[
                        (&["equal", "or", "lesser"], CompareOp::Le),
                        (&["equal", "or", "greater"], CompareOp::Ge),
                        (&["lesser"], CompareOp::Lt),
                        (&["greater"], CompareOp::Gt),
                    ],
                ) && let Some(stat) = parse_single_stat_kind(ts)
                {
                    if ts.eat_word("than") {
                        if let Ok(ref_subj) = try_parse(ts, parse_subject_ref) {
                            push_stat_bound(
                                flt,
                                stat,
                                op,
                                ValueExpr::ObjectStat {
                                    subject: Box::new(ref_subj),
                                    stat,
                                },
                            );
                            continue;
                        }
                        ts.restore(rcp);
                    } else if stat == StatKind::ManaValue
                        && matches!(op, CompareOp::Lt | CompareOp::Le)
                    {
                        flt.predicates.push(FilterPredicate::LesserManaValue {
                            or_equal: op == CompareOp::Le,
                        });
                        continue;
                    } else {
                        ts.restore(rcp);
                    }
                } else {
                    ts.restore(rcp);
                }
            }
            {
                let ncp = ts.checkpoint();
                let _ = ts.eat_phrase(&["the", "word"]);
                if let Some(quoted) = ts.next_quoted() {
                    let substr = quoted.trim();
                    if !substr.is_empty()
                        && ts.eat_any_phrase(&[
                            &["in", "its", "name"],
                            &["in", "their", "names"],
                            &["in", "their", "name"],
                        ])
                    {
                        flt.predicates
                            .push(FilterPredicate::NameContains(substr.to_owned()));
                        continue;
                    }
                }
                ts.restore(ncp);
            }
            if ts.eat_phrase(&["one", "of", "the", "chosen", "names"]) {
                flt.predicates.push(FilterPredicate::HasOneOfChosenNames);
                continue;
            }
            if ts.eat_phrase(&["the", "other", "chosen", "name"]) {
                flt.predicates.push(FilterPredicate::HasOtherChosenName);
                continue;
            }
            if ts.eat_any_phrase(&[
                &["the", "chosen", "names"],
                &["the", "chosen", "name"],
                &["a", "chosen", "name"],
                &["that", "name"],
            ]) || (ts.eat_any_phrase(&[
                &["a", "name", "chosen", "for"],
                &["the", "name", "chosen", "for"],
            ]) && (ts.eat_tilde() || ts.eat_word("it")))
            {
                flt.predicates.push(FilterPredicate::OfChosenName);
                continue;
            }
            if ts.eat_phrase(&["different", "controllers"]) {
                flt.predicates
                    .push(FilterPredicate::ControlledByDifferentPlayers);
                continue;
            }
            if let Some(flag) = eat_phrase_table(
                ts,
                &[
                    (&["different", "names"], FilterFlags::DIFFERENT_NAMES),
                    (&["different", "powers"], FilterFlags::DIFFERENT_POWERS),
                ],
            ) {
                flt.flags = flt.flags.union(flag);
                continue;
            }
            if ts.eat_phrase(&["different", "mana", "values"]) {
                push_shares_property(
                    flt,
                    SharedProperty::ManaValue,
                    SubjectRef::Each(Box::default()),
                    true,
                );
                continue;
            }
            if ts.eat_phrase(&["no", "abilities"]) {
                flt.predicates
                    .push(FilterPredicate::Exclude(Box::new(SubjectRef::Each(
                        Box::new(ObjectFilter {
                            is_ability: true,
                            ..Default::default()
                        }),
                    ))));
                continue;
            }
            if ts.eat_any_phrase(&[&["one", "or", "more", "abilities"], &["abilities"]]) {
                flt.predicates
                    .push(FilterPredicate::Exclude(Box::new(SubjectRef::Each(
                        Box::new(ObjectFilter {
                            predicates: vec![FilterPredicate::Exclude(Box::new(SubjectRef::Each(
                                Box::new(ObjectFilter {
                                    is_ability: true,
                                    ..Default::default()
                                }),
                            )))],
                            ..Default::default()
                        }),
                    ))));
                continue;
            }
            if matches!(
                ts.peek().map(|t| &t.kind),
                Some(TokenKind::Mana(crate::v2::ir::ManaSymbol::VariableX))
            ) {
                let xcp = ts.checkpoint();
                ts.next_tok();
                if ts.eat_any_phrase(&[
                    &["in", "its", "mana", "cost"],
                    &["in", "its", "mana", "costs"],
                    &["in", "their", "mana", "cost"],
                    &["in", "their", "mana", "costs"],
                ]) {
                    flt.flags = flt.flags.union(FilterFlags::HAS_X_IN_MANA_COST);
                    continue;
                }
                ts.restore(xcp);
            }
            if ts.eat_word("its")
                && let Some(mc) = ts.eat_mana_cost()
                && ts.eat_word("kicker")
            {
                flt.predicates.push(FilterPredicate::KickedWith(mc));
                continue;
            }
            if ts.eat_phrase(&["the", "same", "name", "as"]) {
                if ts.eat_phrase(&["one", "of", "the", "exiled", "cards"]) {
                    push_shares_property(
                        flt,
                        SharedProperty::Name,
                        SubjectRef::Anaphora(AnaphoraRef::TheExiledCard),
                        false,
                    );
                    continue;
                }
                if let Ok(ref_subj) = try_parse(ts, parse_subject_ref) {
                    push_shares_property(flt, SharedProperty::Name, ref_subj, false);
                    continue;
                }
            }
            if ts.eat_phrase(&["the", "same", "name"]) {
                push_shares_property(flt, SharedProperty::Name, SubjectRef::SelfObject, false);
                continue;
            }
            if ts.eat_phrase(&["the", "same", "controller"]) {
                flt.predicates.push(FilterPredicate::SameController);
                continue;
            }
            if ts.eat_phrase(&["the", "same", "mana", "value"]) {
                let ref_subj = if ts.eat_word("as") {
                    try_parse(ts, parse_subject_ref).unwrap_or(SubjectRef::SelfObject)
                } else {
                    SubjectRef::SelfObject
                };
                push_shares_property(flt, SharedProperty::ManaValue, ref_subj, false);
                continue;
            }
            if let Some(op) = eat_phrase_table(
                ts,
                &[
                    (&["greater", "power"], CompareOp::Gt),
                    (&["lesser", "power"], CompareOp::Lt),
                ],
            ) {
                push_stat_bound(
                    flt,
                    StatKind::Power,
                    op,
                    ValueExpr::ObjectStat {
                        subject: Box::new(SubjectRef::SelfObject),
                        stat: StatKind::Power,
                    },
                );
                continue;
            }
            if let Some(is_greatest) = eat_phrase_table(
                ts,
                &[(&["the", "greatest"], true), (&["the", "least"], false)],
            ) && let Some(stat) = parse_single_stat_kind(ts)
            {
                if is_greatest
                    && ts.eat_any_phrase(&[
                        &["or", "tied", "for", "the", "greatest"],
                        &["or", "tied", "for", "greatest"],
                    ])
                {
                    let _ = parse_single_stat_kind(ts);
                }
                let scope = Box::new(if ts.eat_word("among") {
                    try_parse(ts, parse_object_filter).unwrap_or_default()
                } else {
                    ObjectFilter::default()
                });
                flt.predicates.push(if is_greatest {
                    FilterPredicate::GreatestStat { stat, scope }
                } else {
                    FilterPredicate::LeastStat { stat, scope }
                });
                continue;
            }
            {
                let ecp = ts.checkpoint();
                if ts.eat_phrase(&["a", "name", "originally", "printed", "in", "the"])
                    && let Some(exp) = parse_one_proper_card_name(ts)
                    && ts.eat_word("expansion")
                {
                    flt.predicates
                        .push(FilterPredicate::OriginallyPrintedInExpansion(exp));
                    continue;
                }
                ts.restore(ecp);
            }
            {
                let ncp = ts.checkpoint();
                if ts.eat_phrase(&["the", "noted", "name"]) {
                    flt.predicates.push(FilterPredicate::OfNotedCharacteristic {
                        kind: CharacteristicKind::CardName,
                        for_cards_named: None,
                    });
                    continue;
                }
                if ts.eat_any_phrase(&[
                    &["a", "name", "you", "noted"],
                    &["a", "name", "noted"],
                    &["the", "name", "you", "noted"],
                ]) {
                    let for_cards_named = parse_for_cards_named(ts);
                    flt.predicates.push(FilterPredicate::OfNotedCharacteristic {
                        kind: CharacteristicKind::CardName,
                        for_cards_named,
                    });
                    continue;
                }
                ts.restore(ncp);
            }
            if ts.eat_phrase(&["the", "noted", "number", "and", "kind", "of", "counters"]) {
                let _ = ts.eat_any_phrase(&[&["on", "it"], &["on", "them"]]);
                flt.predicates.push(FilterPredicate::WithNotedCounters);
                continue;
            }
            {
                let ccp = ts.checkpoint();
                if ts.eat_phrase(&["cards", "named"])
                    && let Some(name) = parse_one_proper_card_name(ts)
                {
                    flt.predicates
                        .push(FilterPredicate::ExiledWithCardsNamed(name));
                    continue;
                }
                ts.restore(ccp);
            }
            if ts.eat_phrase(&["the", "most", "votes"]) {
                let _ = ts.eat_any_phrase(&[
                    &["or", "tied", "for", "the", "most", "votes"],
                    &["or", "tied", "for", "most", "votes"],
                    &["or", "is", "tied", "for", "the", "most", "votes"],
                    &["or", "is", "tied", "for", "most", "votes"],
                    &["or", "are", "tied", "for", "the", "most", "votes"],
                    &["or", "are", "tied", "for", "most", "votes"],
                ]);
                flt.predicates.push(FilterPredicate::HasMostVotes);
                continue;
            }
            {
                let vcp = ts.checkpoint();
                if let Some(n) = ts.next_number(false)
                    && n >= 1
                    && ts.eat_phrase(&["or", "more", "votes"])
                {
                    flt.predicates.push(FilterPredicate::WithVotesAtLeast(
                        u8::try_from(n).unwrap_or(u8::MAX),
                    ));
                    continue;
                }
                ts.restore(vcp);
            }
            {
                let mcp = ts.checkpoint();
                if ts.eat_phrase(&["mana", "value", "equal", "to", "the", "number"]) {
                    let valid_follow = ts.is_eof()
                        || matches!(
                            ts.peek().map(|t| &t.kind),
                            Some(TokenKind::Period | TokenKind::Comma | TokenKind::Semicolon)
                        )
                        || ts.peek_word().is_some_and(|w| {
                            w.eq_ignore_ascii_case("and") || w.eq_ignore_ascii_case("or")
                        });
                    if valid_follow {
                        flt.predicates
                            .push(FilterPredicate::ManaValueEqualToChosenNumber);
                        continue;
                    }
                    ts.restore(mcp);
                }
            }
            if ts.eat_any_phrase(&[
                &["mana", "value", "of", "that", "quality"],
                &["mana", "value", "of", "the", "chosen", "quality"],
            ]) {
                flt.predicates
                    .push(FilterPredicate::ManaValueOfChosenQuality);
                continue;
            }
            if ts.eat_any_phrase(&[
                &["power", "of", "that", "quality"],
                &["power", "of", "the", "chosen", "quality"],
            ]) {
                flt.predicates.push(FilterPredicate::PowerOfChosenQuality);
                continue;
            }
            {
                let scp = ts.checkpoint();
                if ts.eat_any_word(&["a", "an"]) {
                    let kind = parse_sticker_kind(ts);
                    if ts.eat_word("sticker") {
                        let pred = parse_sticker_predicate_tail(ts, kind);
                        if kind == StickerKind::Name
                            && matches!(
                                pred,
                                FilterPredicate::WithSticker {
                                    min_letters: None,
                                    max_letters: None,
                                    starts_with_chosen_letter: false,
                                    max_ticket_cost: None,
                                    ..
                                }
                            )
                        {
                            flt.predicates.push(FilterPredicate::HasNameSticker);
                        } else {
                            flt.predicates.push(pred);
                        }
                        continue;
                    }
                }
                ts.restore(scp);
            }
            if ts.eat_phrase(&["a", "basic", "land", "type"]) {
                flt.predicates.push(FilterPredicate::HasBasicLandType);
                continue;
            }
            if ts.eat_any_phrase(&[&["a", "mana", "ability"], &["mana", "abilities"]]) {
                flt.predicates.push(FilterPredicate::HasManaAbility);
                continue;
            }
            {
                let abcp = ts.checkpoint();
                if ts.eat_any_word(&["a", "an"])
                    && let Ok(kw) = try_parse(ts, crate::v2::keywords::parse_keyword_kind)
                    && ts.eat_word("ability")
                {
                    flt.predicates.push(FilterPredicate::HasNamedAbility(kw));
                    continue;
                }
                ts.restore(abcp);
            }
            if ts.eat_phrase(&["a", "single", "target"]) {
                flt.flags = flt.flags.union(FilterFlags::SINGLE_TARGET);
                continue;
            }
            if ts.eat_any_phrase(&[
                &["one", "or", "more", "targets"],
                &["at", "least", "one", "target"],
            ]) {
                flt.predicates
                    .push(FilterPredicate::TargetsSubject(Box::new(
                        SubjectRef::AnyTarget,
                    )));
                continue;
            }
            // `with no [<kind>] counter(s) on it/them` (e.g. Heartless Act) — must run before
            // `try_eat_counter_kind_on` so `"no"` is not parsed as a named counter kind.
            {
                let ncp = ts.checkpoint();
                if ts.eat_word("no") {
                    let ck = opt(ts, parse_counter_kind);
                    if ts.eat_any_word(&["counter", "counters"]) {
                        let _ = ts.eat_any_phrase(&[&["on", "it"], &["on", "them"]]);
                        if let Some(kind) = ck {
                            push_exclude_filter(
                                flt,
                                ObjectFilter {
                                    predicates: vec![FilterPredicate::HasCounterKind(kind)],
                                    ..Default::default()
                                },
                            );
                        } else {
                            flt.flags = flt.flags.union(FilterFlags::WITHOUT_COUNTERS);
                        }
                        continue;
                    }
                }
                ts.restore(ncp);
            }
            // `with counters on them/it` / `with <kind> counters on them/it` (bare plural without article!)
            {
                let ccp = ts.checkpoint();
                if ts.eat_word("counters") && ts.eat_any_phrase(&[&["on", "them"], &["on", "it"]]) {
                    flt.flags = flt.flags.union(FilterFlags::WITH_ANY_COUNTER);
                    continue;
                }
                ts.restore(ccp);
                if try_eat_counter_kind_on(ts, flt) {
                    continue;
                }
            }
            // `with a [kind] counter on it` / `with one or more [kind] counters on it` / `with any kind of counter on it`
            if ts.eat_any_phrase(&[
                &["any", "kind", "of"],
                &["one", "or", "more"],
                &["a"],
                &["an"],
            ]) {
                if ts.eat_any_word(&["counter", "counters"]) {
                    let _ = ts.eat_any_phrase(&[&["on", "it"], &["on", "them"]]);
                    flt.flags = flt.flags.union(FilterFlags::WITH_ANY_COUNTER);
                    continue;
                }
                if try_eat_counter_kind_on(ts, flt) {
                    continue;
                }
                ts.restore(cp);
                let _ = ts.eat_word("and");
                let _ = ts.eat_word("each");
                ts.eat_word("with");
            }
            if super::relatives::try_eat_mana_value_parity(ts, flt) {
                continue;
            }
            if ts.eat_phrase(&["mana", "cost"]) {
                let mut costs = Vec::new();
                if let Some(first_mc) = ts.eat_mana_cost() {
                    costs.push(first_mc);
                    while ts.eat_word("or") {
                        if let Some(next_mc) = ts.eat_mana_cost() {
                            costs.push(next_mc);
                        } else {
                            break;
                        }
                    }
                    flt.predicates.push(FilterPredicate::ManaCostIn(costs));
                    continue;
                }
            }
            // `with [base] power and toughness <P>/<T>`
            let is_base_pt = ts.eat_phrase(&["base", "power", "and", "toughness"]);
            if (is_base_pt || ts.eat_phrase(&["power", "and", "toughness"]))
                && let Some((p, t)) = ts.next_base_pt()
            {
                push_stat_bound_with_base(
                    flt,
                    StatKind::Power,
                    CompareOp::Eq,
                    ValueExpr::Const(p),
                    is_base_pt,
                );
                push_stat_bound_with_base(
                    flt,
                    StatKind::Toughness,
                    CompareOp::Eq,
                    ValueExpr::Const(t),
                    is_base_pt,
                );
                continue;
            }
            // `with total mana value <cmp> <val>` (preserve aggregate total semantics)
            if ts.eat_phrase(&["total", "mana", "value"])
                && let Ok((op, val)) = try_parse(ts, parse_stat_comparison)
            {
                flt.stat_bounds.push(StatBound {
                    stat: StatKind::ManaValue,
                    op,
                    value: Box::new(val),
                    total: true,
                    base: false,
                });
                continue;
            }
            // `with <stat1>[, <stat2>][,] [or <stat3>] <cmp> <val>`
            if let Some((first_stat, first_base)) = parse_single_stat_kind_with_base(ts) {
                let mut stats = vec![(first_stat, first_base)];
                loop {
                    let scp = ts.checkpoint();
                    let had_comma = ts.eat_comma();
                    let had_or = ts.eat_word("or");
                    if (had_comma || had_or)
                        && let Some((next_stat, next_base)) = parse_single_stat_kind_with_base(ts)
                    {
                        // "base power or toughness" distributes "base" across both stats.
                        let effective_base = next_base
                            || (first_base
                                && matches!(next_stat, StatKind::Power | StatKind::Toughness));
                        stats.push((next_stat, effective_base));
                        continue;
                    }
                    ts.restore(scp);
                    break;
                }
                if let Ok((op, mut val)) = try_parse(ts, parse_stat_comparison) {
                    if matches!(val, ValueExpr::PriorActionCount(_))
                        && ts.eat_phrase(&["of", "excess", "damage"])
                    {
                        val = ValueExpr::PriorActionCount(PriorActionKind::ExcessDamageThisWay);
                    }
                    if stats.len() == 1 {
                        let (stat0, base0) = stats[0];
                        // Support disjunctive stat equality lists (`with mana value 1 or 2`, `2 or 3`, `4 or 5`, `1, 2, or 3`)
                        if op == CompareOp::Eq
                            && let Some(extra_vals) = try_eat_or_stat_numbers(ts)
                        {
                            let mut branches = Vec::with_capacity(1 + extra_vals.len());
                            branches.push(ObjectFilter {
                                stat_bounds: vec![StatBound {
                                    stat: stat0,
                                    op: CompareOp::Eq,
                                    value: Box::new(val),
                                    total: false,
                                    base: base0,
                                }],
                                ..Default::default()
                            });
                            for n in extra_vals {
                                branches.push(ObjectFilter {
                                    stat_bounds: vec![StatBound {
                                        stat: stat0,
                                        op: CompareOp::Eq,
                                        value: Box::new(ValueExpr::Const(n)),
                                        total: false,
                                        base: base0,
                                    }],
                                    ..Default::default()
                                });
                            }
                            flt.predicates.push(FilterPredicate::AnyOf(branches));
                            continue;
                        }
                        push_stat_bound_with_base(flt, stat0, op, val, base0);
                    } else {
                        let branches = stats
                            .into_iter()
                            .map(|(stat, base)| ObjectFilter {
                                stat_bounds: vec![StatBound {
                                    stat,
                                    op,
                                    value: Box::new(val.clone()),
                                    total: false,
                                    base,
                                }],
                                ..Default::default()
                            })
                            .collect();
                        flt.predicates.push(FilterPredicate::AnyOf(branches));
                    }
                    continue;
                }
            }
            // `with flying` / `with flying or reach` / `with flying, first strike, and/or lifelink`
            if let Ok((kws, is_or)) = try_parse(ts, parse_filter_keyword_list) {
                if is_or && kws.len() >= 2 {
                    flt.keywords_match_any = true;
                }
                flt.required_keywords
                    .extend(kws.into_iter().map(|k| k.kind));
                continue;
            }
            ts.restore(cp);
        }

        // Relative clauses starting with `that's` (`that's a Food or a Golem`, `that's both red and white`)
        if ts
            .peek_word()
            .is_some_and(|w| w.eq_ignore_ascii_case("that's"))
        {
            let cp = ts.checkpoint();
            ts.eat_word("that's");
            if ts.eat_phrase(&["exactly", "that", "many", "colors", "plus"])
                && ts.next_number(false) == Some(1)
            {
                flt.predicates.push(FilterPredicate::ExactColorsPlusOne);
                continue;
            }
            if ts.eat_phrase(&["one", "or", "more", "of", "the", "colors"]) {
                let _ = ts.eat_word("chosen");
                if let Some(name) = parse_for_cards_named(ts) {
                    flt.predicates
                        .push(FilterPredicate::DraftColorsForCardsNamed(name));
                    continue;
                }
            }
            ts.restore(cp);
            ts.eat_word("that's");
            if ts.eat_word("both") {
                let mut colors = ColorMask::EMPTY;
                if let Some(w1) = ts.peek_word()
                    && let Some(c1) = lookup_color(&w1.to_ascii_lowercase())
                {
                    ts.next_word();
                    colors = colors.union(c1);
                    if ts.eat_word("and")
                        && let Some(w2) = ts.peek_word()
                        && let Some(c2) = lookup_color(&w2.to_ascii_lowercase())
                    {
                        ts.next_word();
                        colors = colors.union(c2);
                        flt.any_colors = flt.any_colors.union(colors);
                        flt.flags = flt.flags.union(FilterFlags::BOTH_COLORS);
                        continue;
                    }
                }
                ts.restore(cp);
            } else {
                let _ = ts.eat_any_word(&["a", "an"]);
                if try_eat_type_color_subtype_conjunct(ts, flt) {
                    continue;
                }
                ts.restore(cp);
            }
        }

        // Relative clauses starting with `[or] that`
        if ts
            .peek_word()
            .is_some_and(|w| w.eq_ignore_ascii_case("that"))
            || ts.peek_phrase(&["or", "that"])
        {
            let cp = ts.checkpoint();
            let _ = ts.eat_word("or");
            ts.eat_word("that");
            if ts.eat_any_phrase(&[&["has", "a"], &["has", "an"]])
                && try_eat_counter_kind_on(ts, flt)
            {
                continue;
            }
            if ts.eat_any_phrase(&[
                &["isn't", "a", "mana", "ability"],
                &["aren't", "mana", "abilities"],
            ]) {
                flt.predicates.push(FilterPredicate::NotManaAbility);
                continue;
            }
            if ts.eat_any_phrase(&[&["isn't", "legendary"], &["aren't", "legendary"]]) {
                flt.forbidden_supertypes = flt.forbidden_supertypes.union(SupertypeMask::LEGENDARY);
                continue;
            }
            {
                let neg_cp = ts.checkpoint();
                if ts.eat_any_phrase(&[&["isn't", "a"], &["isn't", "an"], &["isn't"], &["aren't"]])
                {
                    let mut f_subs = Vec::new();
                    let mut f_types = CardTypeMask::EMPTY;
                    while let Some(w) = ts.peek_word() {
                        let low = w.to_ascii_lowercase();
                        if let Some(sub) = try_eat_subtype(ts) {
                            f_subs.push(sub);
                        } else if let Some(ct) = lookup_card_type(&low) {
                            ts.next_word();
                            f_types = f_types.union(ct);
                        } else {
                            break;
                        }
                        let _ = ts.eat_comma();
                        if ts.eat_any_word(&["or", "and/or"]) {
                            let _ = ts.eat_any_word(&["a", "an"]);
                        }
                    }
                    if !f_subs.is_empty() || !f_types.is_empty() {
                        flt.forbidden_subtypes.extend(f_subs);
                        flt.forbidden_types = flt.forbidden_types.union(f_types);
                        continue;
                    }
                }
                ts.restore(neg_cp);
            }
            if ts.eat_any_phrase(&[
                &["were", "exiled", "this", "way"],
                &["was", "exiled", "this", "way"],
            ]) {
                flt.predicates.push(FilterPredicate::AffectedByPriorAction(
                    PriorActionKind::ExiledThisWay,
                ));
                continue;
            }
            if ts.eat_any_phrase(&[
                &["weren't", "cast", "this", "way"],
                &["wasn't", "cast", "this", "way"],
            ]) {
                push_exclude_filter(
                    flt,
                    ObjectFilter {
                        predicates: vec![FilterPredicate::AffectedByPriorAction(
                            PriorActionKind::CastThisWay,
                        )],
                        ..Default::default()
                    },
                );
                continue;
            }
            {
                let ddb_cp = ts.checkpoint();
                if ts.eat_any_phrase(&[&["was"], &["were"], &["has", "been"], &["have", "been"]])
                    && try_eat_dealt_damage_by(ts, flt)
                {
                    continue;
                }
                ts.restore(ddb_cp);
            }
            if ts.eat_any_phrase(&[
                &["was", "dealt", "damage", "this", "turn"],
                &["were", "dealt", "damage", "this", "turn"],
                &["has", "been", "dealt", "damage", "this", "turn"],
                &["have", "been", "dealt", "damage", "this", "turn"],
            ]) {
                flt.flags = flt.flags.union(FilterFlags::DEALT_DAMAGE_THIS_TURN);
                continue;
            }
            if ts.eat_any_phrase(&[
                &["dealt", "combat", "damage", "this", "turn"],
                &["has", "dealt", "combat", "damage", "this", "turn"],
                &["have", "dealt", "combat", "damage", "this", "turn"],
            ]) {
                flt.predicates
                    .push(FilterPredicate::DealtCombatDamageThisTurn);
                continue;
            }
            if ts.eat_any_phrase(&[
                &["dealt", "damage", "this", "turn"],
                &["has", "dealt", "damage", "this", "turn"],
                &["have", "dealt", "damage", "this", "turn"],
            ]) {
                flt.flags = flt.flags.union(FilterFlags::DEALT_DAMAGE_THIS_TURN);
                continue;
            }
            {
                let dd_cp = ts.checkpoint();
                let _ = ts.eat_any_word(&["has", "have"]);
                if ts.eat_word("dealt") {
                    let combat_only = ts.eat_word("combat");
                    if ts.eat_phrase(&["damage", "to"])
                        && let Ok(player) = try_parse(ts, parse_player_ref)
                    {
                        if ts.eat_phrase(&["this", "turn"]) {
                            flt.predicates.push(FilterPredicate::DealtDamageToPlayer {
                                player,
                                combat_only,
                            });
                            continue;
                        }
                        if ts.eat_phrase(&["this", "combat"]) {
                            flt.predicates
                                .push(FilterPredicate::DealtDamageToPlayerThisCombat {
                                    player,
                                    combat_only,
                                });
                            continue;
                        }
                    }
                }
                ts.restore(dd_cp);
            }
            if ts.eat_any_phrase(&[
                &["each", "have", "a", "different", "mana", "value"],
                &["have", "different", "mana", "values"],
            ]) {
                push_shares_property(
                    flt,
                    SharedProperty::ManaValue,
                    SubjectRef::Each(Box::default()),
                    true,
                );
                if let Ok((op, val)) = try_parse(ts, parse_stat_comparison) {
                    push_stat_bound(flt, StatKind::ManaValue, op, val);
                }
                continue;
            }
            if ts.eat_any_phrase(&[
                &["entered", "the", "battlefield", "this", "turn"],
                &["entered", "this", "turn"],
            ]) {
                flt.flags = flt.flags.union(FilterFlags::ENTERED_THIS_TURN);
                continue;
            }
            if ts.eat_phrase(&["died", "under", "your", "control", "this", "turn"]) {
                flt.flags = flt.flags.union(FilterFlags::DIED_THIS_TURN);
                flt.controller = Some(ControllerRelation::You);
                continue;
            }
            if ts.eat_any_phrase(&[
                &["died", "this", "turn"],
                &[
                    "were",
                    "put",
                    "there",
                    "from",
                    "the",
                    "battlefield",
                    "this",
                    "turn",
                ],
                &[
                    "was",
                    "put",
                    "there",
                    "from",
                    "the",
                    "battlefield",
                    "this",
                    "turn",
                ],
            ]) {
                flt.flags = flt.flags.union(FilterFlags::DIED_THIS_TURN);
                continue;
            }
            {
                let pcp = ts.checkpoint();
                if ts.eat_any_word(&["was", "were"])
                    && ts.eat_phrase(&["put", "into"])
                    && let Ok(zr) = try_parse(ts, parse_zone_ref)
                    && ts.eat_phrase(&["from", "the", "battlefield", "this", "turn"])
                {
                    flt.zones.push(zr);
                    flt.flags = flt.flags.union(FilterFlags::DIED_THIS_TURN);
                    continue;
                }
                ts.restore(pcp);
            }
            if ts.eat_any_phrase(&[
                &["was", "put", "there", "this", "turn"],
                &["were", "put", "there", "this", "turn"],
                &["was", "put", "there", "from", "anywhere", "this", "turn"],
                &["were", "put", "there", "from", "anywhere", "this", "turn"],
                &[
                    "was", "put", "there", "from", "your", "library", "this", "turn",
                ],
                &[
                    "were", "put", "there", "from", "your", "library", "this", "turn",
                ],
                &[
                    "was", "put", "there", "from", "their", "library", "this", "turn",
                ],
                &[
                    "were", "put", "there", "from", "their", "library", "this", "turn",
                ],
                &[
                    "was", "put", "there", "from", "a", "library", "this", "turn",
                ],
                &[
                    "were", "put", "there", "from", "a", "library", "this", "turn",
                ],
                &["was", "put", "there", "from", "libraries", "this", "turn"],
                &["were", "put", "there", "from", "libraries", "this", "turn"],
            ]) {
                flt.flags = flt
                    .flags
                    .union(FilterFlags::DIED_THIS_TURN)
                    .union(FilterFlags::NOT_ON_BATTLEFIELD);
                continue;
            }
            {
                let dcp = ts.checkpoint();
                if ts.eat_any_word(&["was", "were"])
                    && ts.eat_phrase(&["discarded", "or", "put", "there"])
                    && ts.eat_phrase(&["from", "a", "library", "this", "turn"])
                {
                    flt.flags = flt
                        .flags
                        .union(FilterFlags::DIED_THIS_TURN)
                        .union(FilterFlags::NOT_ON_BATTLEFIELD);
                    continue;
                }
                ts.restore(dcp);
            }
            {
                let pcp = ts.checkpoint();
                if ts.eat_any_word(&["was", "were"])
                    && ts.eat_word("put")
                    && ts.eat_word("there")
                    && ts.eat_word("from")
                    && ts.eat_word("anywhere")
                    && ts.eat_word("other")
                    && ts.eat_word("than")
                    && let Ok(excluded_zone) = try_parse(ts, parse_zone_ref)
                    && ts.eat_word("this")
                    && ts.eat_word("turn")
                {
                    flt.predicates
                        .push(FilterPredicate::Exclude(Box::new(SubjectRef::Group(
                            Box::new(ObjectFilter {
                                zones: vec![excluded_zone],
                                flags: FilterFlags::DIED_THIS_TURN,
                                ..Default::default()
                            }),
                        ))));
                    continue;
                }
                ts.restore(pcp);
            }
            if ts.eat_phrase(&["attacked", "or", "blocked", "this", "turn"]) {
                flt.predicates
                    .push(FilterPredicate::AttackedOrBlockedThisTurn);
                continue;
            }
            if ts.eat_phrase(&["attacked", "or", "blocked", "this", "combat"]) {
                flt.predicates.push(FilterPredicate::AnyOf(vec![
                    ObjectFilter {
                        predicates: vec![FilterPredicate::AttackedThisCombat],
                        ..Default::default()
                    },
                    ObjectFilter {
                        combat: Some(CombatState::Blocking),
                        ..Default::default()
                    },
                ]));
                continue;
            }
            if ts.eat_phrase(&["attacked", "this", "combat"]) {
                flt.predicates.push(FilterPredicate::AttackedThisCombat);
                continue;
            }
            if ts.eat_phrase(&["attacked", "you", "this", "turn"]) {
                flt.flags = flt.flags.union(FilterFlags::ATTACKED_THIS_TURN);
                flt.predicates
                    .push(FilterPredicate::AttackedPlayerThisTurn(PlayerRef::You));
                continue;
            }
            if let Some(flag) = eat_phrase_table(
                ts,
                &[
                    (
                        &["attacked", "this", "turn"],
                        FilterFlags::ATTACKED_THIS_TURN,
                    ),
                    (&["has", "an", "adventure"], FilterFlags::HAS_ADVENTURE),
                    (&["have", "an", "adventure"], FilterFlags::HAS_ADVENTURE),
                ],
            ) {
                flt.flags = flt.flags.union(flag);
                continue;
            }
            if let Some(flag) = eat_phrase_table(ts, THAT_FLAG_TAIL) {
                flt.flags = flt.flags.union(flag);
                continue;
            }
            {
                let kwcp = ts.checkpoint();
                if ts.eat_any_word(&["has", "have"]) {
                    if let Ok((kws, is_or)) = try_parse(ts, parse_filter_keyword_list) {
                        if is_or && kws.len() >= 2 {
                            flt.keywords_match_any = true;
                        }
                        flt.required_keywords
                            .extend(kws.into_iter().map(|k| k.kind));
                        continue;
                    }
                    if let Some(stat) = parse_single_stat_kind(ts)
                        && let Ok((op, val)) = try_parse(ts, parse_stat_comparison)
                    {
                        push_stat_bound(flt, stat, op, val);
                        continue;
                    }
                }
                ts.restore(kwcp);
            }
            {
                let tcp = ts.checkpoint();
                let is_singular_target = ts.eat_word("target");
                if is_singular_target || ts.eat_word("targets") {
                    if ts.eat_any_phrase(&[&["only", "a", "single"], &["only"]]) {
                        flt.flags = flt.flags.union(FilterFlags::SINGLE_TARGET);
                    } else {
                        let _ = ts.eat_phrase(&["one", "or", "more"]);
                    }
                    if let Ok(tgt) = try_parse(ts, parse_subject_ref) {
                        // Guard against stealing `that target Wall blocked this turn` from `relatives.rs`!
                        if is_singular_target
                            && (ts.peek_phrase(&["blocked", "this", "turn"])
                                || ts.peek_phrase(&["blocked", "this", "combat"]))
                        {
                            ts.restore(tcp);
                        } else {
                            flt.predicates
                                .push(FilterPredicate::TargetsSubject(Box::new(tgt)));
                            continue;
                        }
                    } else {
                        ts.restore(tcp);
                    }
                }
            }
            if try_eat_that_disjunctive_predicates(ts, flt) {
                continue;
            }
            if ts.eat_any_phrase(&[&["is", "a"], &["is", "an"], &["is"], &["are"]])
                && try_eat_type_color_subtype_conjunct(ts, flt)
            {
                continue;
            }
            {
                let sc_cp = ts.checkpoint();
                if let Some(property) = eat_phrase_table(
                    ts,
                    &[
                        (&["share", "a", "card", "type"], SharedProperty::CardType),
                        (
                            &["share", "a", "permanent", "type"],
                            SharedProperty::PermanentType,
                        ),
                    ],
                ) && !ts
                    .peek_word()
                    .is_some_and(|w| w.eq_ignore_ascii_case("with"))
                {
                    push_shares_property(flt, property, SubjectRef::SelfObject, false);
                    continue;
                }
                ts.restore(sc_cp);
            }
            if ts.eat_any_phrase(&[
                &["has", "the", "same", "name", "as"],
                &["have", "the", "same", "name", "as"],
            ]) && let Ok(ref_subj) = try_parse(ts, parse_subject_ref)
            {
                push_shares_property(flt, SharedProperty::Name, ref_subj, false);
                continue;
            }
            if ts.eat_any_phrase(&[
                &["shares", "a", "color", "or", "mana", "value", "with"],
                &["share", "a", "color", "or", "mana", "value", "with"],
            ]) && let Ok(ref_subj) = try_parse(ts, parse_subject_ref)
            {
                let mut f_col = ObjectFilter::default();
                push_shares_property(&mut f_col, SharedProperty::Color, ref_subj.clone(), false);
                let mut f_mv = ObjectFilter::default();
                push_shares_property(&mut f_mv, SharedProperty::ManaValue, ref_subj, false);
                flt.predicates
                    .push(FilterPredicate::AnyOf(vec![f_col, f_mv]));
                continue;
            }
            if ts.eat_any_phrase(&[
                &["shares", "a", "color", "with"],
                &["share", "a", "color", "with"],
            ]) {
                if try_eat_shares_color_special(ts, flt) {
                    continue;
                }
                if let Ok(ref_subj) = try_parse(ts, parse_subject_ref) {
                    push_shares_property(flt, SharedProperty::Color, ref_subj, false);
                    continue;
                }
            }
            if ts.eat_any_phrase(&[
                &["shares", "one", "of", "those", "types", "with"],
                &["share", "one", "of", "those", "types", "with"],
            ]) && let Ok(ref_subj) = try_parse(ts, parse_subject_ref)
            {
                flt.predicates
                    .push(FilterPredicate::SharesChosenTypeWith(Box::new(ref_subj)));
                continue;
            }
            if ts.eat_any_phrase(&[
                &["shares", "at", "least", "one", "card", "type", "with"],
                &["share", "at", "least", "one", "card", "type", "with"],
                &["shares", "a", "card", "type", "with"],
                &["share", "a", "card", "type", "with"],
            ]) && let Ok(ref_subj) = try_parse(ts, parse_subject_ref)
            {
                flt.predicates
                    .push(FilterPredicate::SharesAnyCardTypeWith(Box::new(ref_subj)));
                continue;
            }
            if ts.eat_any_phrase(&[
                &["share", "all", "of", "their", "card", "types"],
                &["share", "all", "their", "card", "types"],
                &["shares", "all", "of", "its", "card", "types"],
                &["shares", "all", "its", "card", "types"],
            ]) {
                flt.predicates.push(FilterPredicate::SharesAllCardTypes);
                continue;
            }
            if let Some(property) = eat_phrase_table(ts, SHARES_WITH_PROPS)
                && let Ok(ref_subj) = try_parse(ts, parse_subject_ref)
            {
                push_shares_property(flt, property, ref_subj, false);
                continue;
            }
            if let Some(property) = eat_phrase_table(ts, SHARE_SELF_PROPS) {
                push_shares_property(flt, property, SubjectRef::SelfObject, false);
                continue;
            }
            ts.restore(cp);
        }

        // `or (could|can) produce <mana>` (`target land that is snow or could produce {C}`)
        {
            let ocp = ts.checkpoint();
            if ts.eat_word("or")
                && ts.eat_any_word(&["could", "can"])
                && ts.eat_word("produce")
                && let Some(sym) = ts.next_mana()
            {
                flt.predicates
                    .push(FilterPredicate::OrCouldProduceMana(sym));
                continue;
            }
            ts.restore(ocp);
        }

        // Trailing prior-action participles
        if ts.eat_phrase(&["they", "exiled", "this", "way"])
            || ts.eat_phrase(&["that", "player", "exiled", "this", "way"])
        {
            flt.predicates.push(FilterPredicate::AffectedByPriorAction(
                PriorActionKind::ExiledThisWay,
            ));
            flt.flags = flt.flags.union(FilterFlags::EXILED_BY_ACTING_PLAYER);
            continue;
        }
        if let Some(kind) = eat_phrase_table(ts, PRIOR_ACTION_TAIL) {
            flt.predicates
                .push(FilterPredicate::AffectedByPriorAction(kind));
            continue;
        }
        // `tapped this turn to pay for (its | ~'s) abilities`
        {
            let tcp = ts.checkpoint();
            if ts.eat_phrase(&["tapped", "this", "turn", "to", "pay", "for"]) {
                let subj = if ts.eat_word("its") {
                    Some(SubjectRef::Anaphora(AnaphoraRef::It))
                } else if ts.eat_tilde() && ts.eat_word("'s") {
                    Some(SubjectRef::SelfObject)
                } else {
                    None
                };
                if let Some(subj) = subj
                    && ts.eat_any_word(&["abilities", "ability"])
                {
                    flt.predicates
                        .push(FilterPredicate::TappedToPayForAbilitiesThisTurn(Box::new(
                            subj,
                        )));
                    continue;
                }
            }
            ts.restore(tcp);
        }
        // `tapped to pay (~'s | this spell's | its) additional cost`
        {
            let tcp = ts.checkpoint();
            if ts.eat_phrase(&["tapped", "to", "pay"])
                && ((ts.eat_tilde() && ts.eat_word("'s"))
                    || ts.eat_phrase(&["this", "spell's"])
                    || ts.eat_word("its"))
                && ts.eat_phrase(&["additional", "cost"])
            {
                flt.predicates.push(FilterPredicate::AffectedByPriorAction(
                    PriorActionKind::TappedThisWay,
                ));
                continue;
            }
            ts.restore(tcp);
        }

        {
            let tb_cp = ts.checkpoint();
            if ts.eat_any_phrase(&[&["it's", "blocking"], &["it", "was", "blocking"]]) {
                flt.combat = Some(CombatState::Blocked);
                flt.predicates
                    .push(FilterPredicate::BlockedByTarget(Box::new(
                        SubjectRef::Anaphora(AnaphoraRef::It),
                    )));
                continue;
            }
            if ts.eat_tilde() && ts.eat_any_phrase(&[&["is", "blocking"], &["was", "blocking"]]) {
                flt.combat = Some(CombatState::BlockedBySelf);
                flt.predicates
                    .push(FilterPredicate::BlockedByTarget(Box::new(
                        SubjectRef::SelfObject,
                    )));
                continue;
            }
            ts.restore(tb_cp);
        }
        {
            let acp = ts.checkpoint();
            if ts.eat_any_phrase(&[
                &["that's", "attacking"],
                &["that", "is", "attacking"],
                &["that", "are", "attacking"],
            ]) {
                if ts.eat_word("alone") {
                    flt.combat = Some(CombatState::Attacking);
                    flt.predicates.push(FilterPredicate::AttackingAlone);
                    continue;
                }
                if try_eat_attacking_same_target(ts, flt) {
                    continue;
                }
                if let Ok(tgt) = try_parse(ts, parse_subject_ref) {
                    flt.combat = Some(CombatState::Attacking);
                    flt.predicates
                        .push(FilterPredicate::AttackingTarget(Box::new(tgt)));
                    continue;
                }
            }
            ts.restore(acp);
        }
        {
            let ta_cp = ts.checkpoint();
            if ts.eat_phrase(&["it's", "attacking"])
                || (ts.eat_tilde() && ts.eat_phrase(&["is", "attacking"]))
            {
                flt.combat = Some(CombatState::Attacking);
                continue;
            }
            ts.restore(ta_cp);
        }
        if ts.eat_phrase(&["it", "devoured"]) {
            flt.predicates.push(FilterPredicate::AffectedByPriorAction(
                PriorActionKind::SacrificedThisWay,
            ));
            continue;
        }
        if ts.eat_phrase(&["chosen", "at", "random"]) {
            flt.flags = flt.flags.union(FilterFlags::AT_RANDOM);
            continue;
        }
        {
            let dcp = ts.checkpoint();
            if ts.eat_any_phrase(&[
                &["that", "were", "put", "into", "graveyards"],
                &["that", "was", "put", "into", "a", "graveyard"],
            ]) && ts.eat_phrase(&["from", "the", "battlefield", "this", "turn"])
            {
                flt.flags = flt.flags.union(FilterFlags::DIED_THIS_TURN);
                continue;
            }
            ts.restore(dcp);
        }
        if ts.eat_phrase(&["a", "player", "discarded", "this", "way"]) {
            flt.predicates.push(FilterPredicate::AffectedByPriorAction(
                PriorActionKind::DiscardedThisWay,
            ));
            continue;
        }
        if ts.eat_any_phrase(&[
            &["its", "controller", "controls"],
            &["their", "controller", "controls"],
        ]) {
            flt.controller = Some(ControllerRelation::ThatPlayer);
            continue;
        }
        if ts.eat_any_phrase(&[
            &["its", "owner", "controls"],
            &["their", "owner", "controls"],
            &["their", "owners", "control"],
        ]) {
            flt.controller = Some(ControllerRelation::OwnerThatPlayer);
            continue;
        }
        if ts.eat_any_phrase(&[
            &["that's", "attacking", "or", "blocking"],
            &["that", "are", "attacking", "or", "blocking"],
        ]) {
            flt.combat = Some(CombatState::AttackingOrBlocking);
            continue;
        }
        if ts.eat_any_phrase(&[
            &["that", "has", "an", "adventure"],
            &["that", "have", "an", "adventure"],
        ]) {
            flt.flags = flt.flags.union(FilterFlags::HAS_ADVENTURE);
            continue;
        }
        // `[from] among cards you own [exiled with ~ | in exile]`
        {
            let acp = ts.checkpoint();
            let _ = ts.eat_word("from");
            if ts.eat_phrase(&["among", "cards", "you", "own"]) {
                if ts.eat_phrase(&["exiled", "with"]) && ts.eat_tilde() {
                    flt.flags = flt.flags.union(FilterFlags::EXILED_WITH_SELF);
                    continue;
                }
                if ts.eat_phrase(&["in", "exile"]) {
                    flt.zones.push(ZoneRef {
                        zone: ZoneKind::Exile,
                        owner: ZoneOwner::You,
                    });
                    flt.owner = Some(ControllerRelation::OwnerYou);
                    continue;
                }
            }
            ts.restore(acp);
        }

        // Zone source clauses (`from your graveyard`, `from exile and from your graveyard`,
        // `from your graveyard, hand, or library`, `in your graveyard`)
        if ts
            .peek_word()
            .is_some_and(|w| w.eq_ignore_ascii_case("from") || w.eq_ignore_ascii_case("in"))
        {
            let cp = ts.checkpoint();
            let prep = ts.next_word().expect("peeked").to_ascii_lowercase();
            {
                let hcp = ts.checkpoint();
                const OF_ZONES: &[(&[&str], ZoneKind)] = &[
                    (&["the", "hand", "of"], ZoneKind::Hand),
                    (&["the", "graveyard", "of"], ZoneKind::Graveyard),
                    (&["the", "library", "of"], ZoneKind::Library),
                ];
                if let Some(zone) = eat_phrase_table(ts, OF_ZONES)
                    && ts.eat_phrase(&["the", "player", "who", "controlled"])
                    && let Ok(controlled) = try_parse(ts, parse_subject_ref)
                    && !matches!(controlled, SubjectRef::Player(_))
                    && ts.eat_phrase(&["the", "last", "time", "it"])
                    && ts.eat_phrase(&["became", "blocked", "by"])
                    && let Ok(blocker) = try_parse(ts, parse_subject_ref)
                    && !matches!(blocker, SubjectRef::Player(_))
                {
                    flt.zones.push(ZoneRef {
                        zone,
                        owner: ZoneOwner::ThatPlayer,
                    });
                    flt.predicates
                        .push(FilterPredicate::HistoricalBlockerZoneOwner {
                            controlled: Box::new(controlled),
                            blocker: Box::new(blocker),
                        });
                    continue;
                }
                ts.restore(hcp);
            }
            // Do not steal `from <src> onto <dst>` when inside `MoveCounters`
            if let Ok(zref) = try_parse(ts, parse_zone_ref) {
                flt.zones.push(zref);
                // Multi-zone conjunction (`and from <z2>`, `or from <z2>`, `, hand, or graveyard`, `and exile`)
                loop {
                    let m_cp = ts.checkpoint();
                    let had_comma = ts.eat_comma();
                    let had_conj = ts.eat_any_word(&["and", "or", "and/or"]);
                    if had_conj || had_comma {
                        let had_prep = ts.eat_word(&prep) || ts.eat_any_word(&["from", "in"]);
                        if had_conj
                            && had_prep
                            && ts.eat_phrase(&["among", "cards", "you", "own", "in", "exile"])
                        {
                            flt.zones.push(ZoneRef {
                                zone: ZoneKind::Exile,
                                owner: ZoneOwner::You,
                            });
                            flt.owner = Some(ControllerRelation::OwnerYou);
                            continue;
                        }
                        if let Ok(mut z2) = try_parse(ts, parse_zone_ref) {
                            let is_exile_verb = !had_prep
                                && z2.zone == ZoneKind::Exile
                                && ts.peek().is_some_and(|t| match t.kind {
                                    TokenKind::Tilde => true,
                                    TokenKind::Word(w) => matches!(
                                        w.to_ascii_lowercase().as_str(),
                                        "it" | "them"
                                            | "that"
                                            | "those"
                                            | "this"
                                            | "these"
                                            | "all"
                                            | "each"
                                            | "target"
                                            | "a"
                                            | "an"
                                            | "the"
                                            | "your"
                                            | "their"
                                    ),
                                    _ => false,
                                });
                            if !is_exile_verb {
                                if z2.owner == ZoneOwner::Default
                                    && matches!(
                                        z2.zone,
                                        ZoneKind::Graveyard | ZoneKind::Hand | ZoneKind::Library
                                    )
                                {
                                    z2.owner = zref.owner;
                                }
                                if had_conj
                                    || matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Comma))
                                    || ts.peek_word().is_some_and(|w| {
                                        w.eq_ignore_ascii_case("and")
                                            || w.eq_ignore_ascii_case("or")
                                            || w.eq_ignore_ascii_case("and/or")
                                    })
                                {
                                    flt.zones.push(z2);
                                    continue;
                                }
                            }
                        }
                    }
                    ts.restore(m_cp);
                    break;
                }
                continue;
            }
            ts.restore(cp);
        }

        if super::relatives::try_parse_extended_post_modifier(ts, flt)? {
            continue;
        }

        break;
    }
    Ok(())
}

fn parse_proper_card_names(ts: &mut TokenStream<'_>) -> Option<Vec<String>> {
    let mut names = vec![parse_one_proper_card_name(ts)?];
    let next_name = |ts: &mut TokenStream<'_>| {
        if ts.eat_tilde() {
            Some("~".to_string())
        } else {
            parse_one_proper_card_name(ts)
        }
    };
    loop {
        let cp = ts.checkpoint();
        let had_comma = ts.eat_comma();
        let had_conj = ts.eat_any_word(&["or", "and"]);
        if had_conj {
            if let Some(next) = next_name(ts) {
                names.push(next);
                continue;
            }
        } else if had_comma {
            // Only consume a bare comma in a 3+ element Oxford list (must be followed by another `,` or `and`/`or`).
            if let Some(next) = next_name(ts)
                && (matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Comma))
                    || ts.peek_word().is_some_and(|w| {
                        w.eq_ignore_ascii_case("and") || w.eq_ignore_ascii_case("or")
                    }))
            {
                names.push(next);
                continue;
            }
        }
        ts.restore(cp);
        break;
    }
    Some(names)
}

pub(crate) fn parse_sticker_kind(ts: &mut TokenStream<'_>) -> StickerKind {
    if ts.eat_word("name") {
        StickerKind::Name
    } else if ts.eat_word("art") {
        StickerKind::Art
    } else if ts.eat_word("ability") {
        StickerKind::Ability
    } else if ts.eat_phrase(&["power", "and", "toughness"]) {
        StickerKind::PowerToughness
    } else {
        StickerKind::Any
    }
}

pub(crate) fn parse_sticker_predicate_tail(
    ts: &mut TokenStream<'_>,
    kind: StickerKind,
) -> FilterPredicate {
    let mut min_letters = None;
    let mut max_letters = None;
    let mut starts_with_chosen_letter = false;
    let mut max_ticket_cost = None;
    loop {
        if ts.eat_any_phrase(&[&["on", "it"], &["on", "them"]]) {
            continue;
        }
        if ts.eat_phrase(&["that", "begins", "with", "the", "chosen", "letter"]) {
            starts_with_chosen_letter = true;
            continue;
        }
        let wcp = ts.checkpoint();
        if ts.eat_word("with") {
            if ts.eat_phrase(&["ticket", "cost"])
                && let Ok(val) = try_parse(ts, parse_value_expr)
                && ts.eat_phrase(&["or", "less"])
            {
                max_ticket_cost = Some(Box::new(val));
                continue;
            }
            ts.restore(wcp);
            ts.eat_word("with");
            if let Some(n) = ts.next_number(false)
                && n >= 1
            {
                let n_u8 = u8::try_from(n).unwrap_or(u8::MAX);
                if ts.eat_phrase(&["or", "more", "letters"]) {
                    min_letters = Some(n_u8);
                    continue;
                }
                if ts.eat_phrase(&["or", "fewer", "letters"]) {
                    max_letters = Some(n_u8);
                    continue;
                }
            }
            ts.restore(wcp);
        }
        break;
    }
    FilterPredicate::WithSticker {
        kind,
        min_letters,
        max_letters,
        starts_with_chosen_letter,
        max_ticket_cost,
    }
}

fn parse_for_cards_named(ts: &mut TokenStream<'_>) -> Option<String> {
    let cp = ts.checkpoint();
    if ts.eat_any_phrase(&[
        &["for", "cards", "named"],
        &["as", "you", "drafted", "cards", "named"],
    ]) && let Some(name) = parse_one_proper_card_name(ts)
    {
        return Some(name);
    }
    ts.restore(cp);
    None
}

pub(crate) fn parse_one_proper_card_name(ts: &mut TokenStream<'_>) -> Option<String> {
    let start_cp = ts.checkpoint();
    let mut parts: Vec<String> = Vec::new();
    let mut saw_title_comma = false;
    while parts.len() < 8 {
        if let Some(w) = ts.peek_word() {
            if parts.last().is_some_and(|p| p.ends_with('.'))
                && matches!(
                    w,
                    "If" | "When" | "Whenever" | "At" | "Then" | "Otherwise" | "As"
                )
            {
                break;
            }
            let has_upper = w.chars().any(|c| c.is_ascii_uppercase());
            if has_upper {
                parts.push(w.to_string());
                ts.next_word();
                continue;
            }
            // Lowercase connector inside a proper card name (`of`, `the`, `in`, `to`, `from`, `at`, `on`, `for`, `a`, `an`, `by`),
            // including two-word connectors like `of the <Capitalized>` and `of ~`.
            if !parts.is_empty()
                && matches!(
                    w,
                    "of" | "the" | "in" | "to" | "from" | "at" | "on" | "for" | "a" | "an" | "by"
                )
            {
                if w == "from"
                    && ts.peek_n(2).is_some_and(|t| {
                        matches!(
                            t.kind,
                            TokenKind::Word(zw)
                                if zw.eq_ignore_ascii_case("graveyard")
                                    || zw.eq_ignore_ascii_case("hand")
                                    || zw.eq_ignore_ascii_case("library")
                                    || zw.eq_ignore_ascii_case("exile")
                        )
                    })
                {
                    break;
                }
                let next_is_upper_or_tilde = ts.peek_n(1).is_some_and(|t| match t.kind {
                    TokenKind::Word(nw) => {
                        nw.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                    }
                    TokenKind::Tilde => true,
                    _ => false,
                });
                let next_is_article_then_upper = ts.peek_n(1).is_some_and(|t| {
                    matches!(t.kind, TokenKind::Word(nw) if matches!(nw, "the" | "a" | "an"))
                }) && ts.peek_n(2).is_some_and(|t| {
                    matches!(t.kind, TokenKind::Word(nw) if nw.chars().next().is_some_and(|c| c.is_ascii_uppercase()))
                });
                if next_is_upper_or_tilde || next_is_article_then_upper {
                    parts.push(w.to_string());
                    ts.next_word();
                    if matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Tilde)) {
                        ts.next_tok();
                        parts.push("~".to_string());
                    }
                    continue;
                }
            }
            break;
        }
        // Possessive `'s` after a proper name (tokenized as `<Name>` + `'s` + `<Word>`)
        if !parts.is_empty() && ts.eat_word("'s") {
            if let Some(last) = parts.last_mut() {
                last.push_str("'s");
            }
            continue;
        }
        // Legendary title comma (e.g. `<Name>, <Epithet>`):
        // ONLY consume comma if we haven't already seen a title comma AND next token is a capitalized word
        // (or `the <Capitalized>`) that is NOT a sentence/clause starter verb!
        if !parts.is_empty() && !saw_title_comma {
            let ccp = ts.checkpoint();
            if ts.eat_comma() {
                let next_is_title = ts.peek_word().is_some_and(|nw| {
                    let is_upper = nw.chars().next().is_some_and(|c| c.is_ascii_uppercase());
                    let is_clause_verb = matches!(
                        nw,
                        "Put" | "Reveal" | "Exile" | "Draw" | "If" | "Then" | "Shuffle"
                            | "Sacrifice" | "Target" | "Destroy" | "Return" | "You" | "Each"
                            | "When" | "Whenever" | "At" | "Create" | "Choose" | "Discard"
                            | "Counter" | "Tap" | "Untap"
                    );
                    (is_upper && !is_clause_verb)
                        || (nw == "the"
                            && ts.peek_n(1).is_some_and(|t| {
                                matches!(t.kind, TokenKind::Word(w2) if w2.chars().next().is_some_and(|c| c.is_ascii_uppercase()))
                            }))
                });
                if next_is_title {
                    saw_title_comma = true;
                    if let Some(last) = parts.last_mut() {
                        last.push(',');
                    }
                    continue;
                }
            }
            ts.restore(ccp);
        }
        break;
    }
    if parts.is_empty() {
        ts.restore(start_cp);
        None
    } else {
        Some(parts.join(" "))
    }
}

fn try_eat_or_stat_numbers(ts: &mut TokenStream<'_>) -> Option<Vec<i32>> {
    let start_cp = ts.checkpoint();
    let mut nums = Vec::new();
    let mut saw_or = false;
    loop {
        let icp = ts.checkpoint();
        let had_comma = ts.eat_comma();
        let had_or = ts.eat_word("or");
        if !had_comma && !had_or {
            ts.restore(icp);
            break;
        }
        let Some(n) = ts.next_number(false) else {
            ts.restore(icp);
            break;
        };
        // Guard against consuming `<N> <noun>` in an adjacent clause (e.g. `or 2 life`, `or 3 damage`).
        if ts.peek_word().is_some_and(|w| {
            matches!(
                w.to_ascii_lowercase().as_str(),
                "damage"
                    | "life"
                    | "mana"
                    | "card"
                    | "cards"
                    | "counter"
                    | "counters"
                    | "creature"
                    | "creatures"
                    | "token"
                    | "tokens"
                    | "permanent"
                    | "permanents"
                    | "land"
                    | "lands"
                    | "player"
                    | "players"
                    | "opponent"
                    | "opponents"
                    | "target"
                    | "targets"
                    | "less"
                    | "greater"
                    | "more"
                    | "fewer"
            )
        }) {
            ts.restore(icp);
            break;
        }
        nums.push(n);
        if had_or {
            saw_or = true;
            break;
        }
    }
    if saw_or && !nums.is_empty() {
        Some(nums)
    } else {
        ts.restore(start_cp);
        None
    }
}

/// Parse disjunctive `that (are|is) <type> cards, [are] <type> cards, and/or have an Adventure`
/// relative predicate lists (`Candlekeep Inspiration`, `Frantic Firebolt`).
fn try_eat_that_disjunctive_predicates(ts: &mut TokenStream<'_>, flt: &mut ObjectFilter) -> bool {
    let start_cp = ts.checkpoint();
    let mut branches: Vec<ObjectFilter> = Vec::new();
    let mut saw_disj = false;
    loop {
        let icp = ts.checkpoint();
        if !branches.is_empty() {
            let had_comma = ts.eat_comma();
            let had_disj = ts.eat_any_word(&["and/or", "or"]);
            if !had_comma && !had_disj {
                ts.restore(icp);
                break;
            }
            if had_disj {
                saw_disj = true;
            }
        }
        let had_be = ts.eat_any_word(&["are", "is"]);
        if branches.is_empty() && !had_be {
            ts.restore(start_cp);
            return false;
        }
        if !had_be
            && ts.eat_any_phrase(&[&["have", "an", "adventure"], &["has", "an", "adventure"]])
        {
            branches.push(ObjectFilter {
                flags: FilterFlags::HAS_ADVENTURE,
                ..Default::default()
            });
            continue;
        }
        let _ = ts.eat_any_word(&["a", "an"]);
        if let Some(w) = ts.peek_word()
            && let Some(ct) = lookup_card_type(&w.to_ascii_lowercase())
        {
            ts.next_word();
            let is_card = ts.eat_any_word(&["cards", "card"]);
            let is_spell = !is_card && ts.eat_any_word(&["spells", "spell"]);
            if is_card || is_spell {
                branches.push(ObjectFilter {
                    any_types: ct,
                    any_card: is_card,
                    any_spell: is_spell,
                    ..Default::default()
                });
                continue;
            }
        }
        ts.restore(icp);
        break;
    }
    if saw_disj && branches.len() >= 2 {
        flt.predicates.push(FilterPredicate::AnyOf(branches));
        true
    } else {
        ts.restore(start_cp);
        false
    }
}

pub(super) fn parse_single_stat_kind_with_base(
    ts: &mut TokenStream<'_>,
) -> Option<(StatKind, bool)> {
    const STATS: &[(&[&str], (StatKind, bool))] = &[
        (&["mana", "value"], (StatKind::ManaValue, false)),
        (&["converted", "mana", "cost"], (StatKind::ManaValue, false)),
        (&["total", "mana", "value"], (StatKind::ManaValue, false)),
        (&["base", "power"], (StatKind::Power, true)),
        (&["power"], (StatKind::Power, false)),
        (&["base", "toughness"], (StatKind::Toughness, true)),
        (&["toughness"], (StatKind::Toughness, false)),
        (&["loyalty"], (StatKind::Loyalty, false)),
    ];
    eat_phrase_table(ts, STATS)
}

pub(super) fn parse_single_stat_kind(ts: &mut TokenStream<'_>) -> Option<StatKind> {
    parse_single_stat_kind_with_base(ts).map(|(stat, _)| stat)
}

pub(super) fn parse_stat_comparison(ts: &mut TokenStream<'_>) -> PResult<(CompareOp, ValueExpr)> {
    const OPS: &[(&[&str], CompareOp)] = &[
        (&["equal", "to", "or", "greater", "than"], CompareOp::Ge),
        (&["equal", "to", "or", "less", "than"], CompareOp::Le),
        (&["less", "than", "or", "equal", "to"], CompareOp::Le),
        (&["greater", "than", "or", "equal", "to"], CompareOp::Ge),
        (&["equal", "to"], CompareOp::Eq),
        (&["less", "than"], CompareOp::Lt),
        (&["greater", "than"], CompareOp::Gt),
    ];
    if let Some(op) = eat_phrase_table(ts, OPS) {
        return Ok((op, parse_value_expr(ts)?));
    }
    let val = parse_value_expr(ts)?;
    if ts.eat_phrase(&["or", "less"]) {
        Ok((CompareOp::Le, val))
    } else if ts.eat_phrase(&["or", "greater"]) {
        Ok((CompareOp::Ge, val))
    } else {
        Ok((CompareOp::Eq, val))
    }
}

fn parse_numeral_characteristic_list(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    let mut saw_mc = false;
    let mut saw_tb = false;
    let mut saw_pow = false;
    let mut saw_tgh = false;
    let mut pending_sep: Option<crate::v2::parser::Checkpoint> = None;
    loop {
        if ts.eat_phrase(&["mana", "cost"]) {
            saw_mc = true;
        } else if ts.eat_phrase(&["text", "box"]) {
            saw_tb = true;
        } else if ts.eat_word("power") {
            saw_pow = true;
        } else if ts.eat_word("toughness") {
            saw_tgh = true;
        } else {
            break;
        }
        let sep_cp = ts.checkpoint();
        let had_comma = ts.eat_comma();
        let had_or = ts.eat_word("or");
        if !had_comma && !had_or {
            ts.restore(sep_cp);
            pending_sep = None;
            break;
        }
        pending_sep = Some(sep_cp);
    }
    if let Some(sep_cp) = pending_sep {
        ts.restore(sep_cp);
    }
    if saw_mc && saw_tb && saw_pow && saw_tgh {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_banned_or_restricted_clause(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["has", "been", "banned", "or", "restricted"])
        && ts.eat_phrase(&["in", "a", "constructed", "format"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_in_possessive_text_box(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_word("in") && ts.eat_any_word(&["its", "their"]) && ts.eat_phrase(&["text", "box"]) {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_name_flavor_or_art_list(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    let mut saw_name = false;
    let mut saw_flavor = false;
    let mut saw_art = false;
    let mut pending_sep = None;
    loop {
        if ts.eat_word("name") {
            saw_name = true;
        } else if ts.eat_phrase(&["flavor", "text"]) {
            saw_flavor = true;
        } else if ts.eat_word("art") {
            saw_art = true;
        } else {
            if let Some(sep_cp) = pending_sep {
                ts.restore(sep_cp);
            }
            break;
        }
        let sep_cp = ts.checkpoint();
        let had_comma = ts.eat_comma();
        let had_or = ts.eat_word("or");
        if !had_comma && !had_or {
            ts.restore(sep_cp);
            break;
        }
        pending_sep = Some(sep_cp);
    }
    if saw_name && saw_flavor && saw_art {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_higher_than_bar_tail(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["higher", "than", "the", "bar"]) {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_controller_clothing_tail(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["clothing", "worn", "by", "its", "controller"]) {
        return true;
    }
    ts.restore(cp);
    false
}
