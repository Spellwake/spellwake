//! Strictly-typed compositional parsers for players, keywords, counters, zones,
//! [`ObjectFilter`] (explicit AND `all_types` vs OR `any_types`), and [`SubjectRef`].

use crate::ast::{
    CardTypeMask, ColorArity, ColorMask, CombatState, CompareOp, StatKind, SupertypeMask,
};
use crate::v2::ir::{
    CounterKind, EntryModifiers, FilterFlags, FilterPredicate, LibraryOrder, LibraryPosition,
    ObjectFilter, PlayerRef, StatBound, ValueExpr, ZoneDest, ZoneKind, ZoneOwner, ZoneRef,
};
use crate::v2::ir::{PlayerTargetCount, PlayerTargetFilter, PlayerTargetScope};
use crate::v2::lexer::TokenKind;
use crate::v2::parser::{PResult, TokenStream, try_parse};
use crate::vocab::{lookup_card_type, lookup_color, lookup_supertype};

pub(crate) mod post_modifiers;
mod relatives;
/// Parse a typed player reference.
mod subject;
use post_modifiers::parse_filter_post_modifiers;
pub(crate) use post_modifiers::{
    parse_filter_keyword_list, parse_one_proper_card_name, parse_sticker_kind,
    parse_sticker_predicate_tail,
};

pub(crate) use subject::is_safe_compound_follow;
pub use subject::parse_subject_ref;

pub(super) fn eat_phrase_table<T: Copy>(
    ts: &mut TokenStream<'_>,
    table: &[(&[&str], T)],
) -> Option<T> {
    table
        .iter()
        .find_map(|&(phrase, val)| ts.eat_phrase(phrase).then_some(val))
}

pub(super) fn eat_phrase_groups<T: Copy>(
    ts: &mut TokenStream<'_>,
    groups: &[(&[&[&str]], T)],
) -> Option<T> {
    groups
        .iter()
        .find_map(|&(phrases, val)| ts.eat_any_phrase(phrases).then_some(val))
}

pub(super) fn push_exclude_filter(flt: &mut ObjectFilter, ex: ObjectFilter) {
    flt.predicates.push(FilterPredicate::Exclude(Box::new(
        crate::v2::ir::SubjectRef::Group(Box::new(ex)),
    )));
}

pub(super) fn push_stat_bound(
    flt: &mut ObjectFilter,
    stat: StatKind,
    op: CompareOp,
    value: ValueExpr,
) {
    flt.stat_bounds.push(StatBound {
        stat,
        op,
        value: Box::new(value),
        total: false,
        base: false,
    });
}

pub(super) fn push_stat_bound_with_base(
    flt: &mut ObjectFilter,
    stat: StatKind,
    op: CompareOp,
    value: ValueExpr,
    base: bool,
) {
    flt.stat_bounds.push(StatBound {
        stat,
        op,
        value: Box::new(value),
        total: false,
        base,
    });
}

pub(super) fn push_shares_property(
    flt: &mut ObjectFilter,
    property: crate::v2::ir::SharedProperty,
    reference: crate::v2::ir::SubjectRef,
    negated: bool,
) {
    flt.predicates.push(FilterPredicate::SharesPropertyWith {
        property,
        reference: Box::new(reference),
        negated,
    });
}

const OF_PLAYER_CHOICE_TABLE: &[(&[&str], PlayerRef)] = &[
    (
        &["of", "an", "opponent's", "choice"],
        PlayerRef::AnyOpponent,
    ),
    (
        &["of", "that", "opponent's", "choice"],
        PlayerRef::ThatPlayer,
    ),
    (
        &["of", "each", "opponent's", "choice"],
        PlayerRef::EachOpponent,
    ),
    (&["of", "opponents'", "choice"], PlayerRef::AnyOpponent),
    (
        &["of", "target", "opponent's", "choice"],
        PlayerRef::TargetOpponent,
    ),
    (
        &["of", "target", "player's", "choice"],
        PlayerRef::TargetPlayer,
    ),
    (
        &["of", "defending", "player's", "choice"],
        PlayerRef::DefendingPlayer,
    ),
    (&["of", "that", "player's", "choice"], PlayerRef::ThatPlayer),
    (
        &["of", "the", "chosen", "player's", "choice"],
        PlayerRef::ChosenPlayer,
    ),
    (
        &["of", "its", "controller's", "choice"],
        PlayerRef::ItsController,
    ),
    (&["of", "its", "owner's", "choice"], PlayerRef::ItsOwner),
    (&["of", "their", "choice"], PlayerRef::ThatPlayer),
    (&["of", "your", "choice"], PlayerRef::You),
];

pub(super) fn try_eat_of_player_choice(ts: &mut TokenStream<'_>) -> Option<PlayerRef> {
    eat_phrase_table(ts, OF_PLAYER_CHOICE_TABLE)
}

const PLAYER_REF_HEAD: &[(&[&[&str]], PlayerRef)] = &[
    (
        &[&["target", "opponent", "whose", "turn", "it", "is"]],
        PlayerRef::Targeted {
            scope: PlayerTargetScope::Opponent,
            count: PlayerTargetCount::One,
            filter: PlayerTargetFilter::WhoseTurnItIs,
        },
    ),
    (
        &[&["target", "player", "whose", "turn", "it", "is"]],
        PlayerRef::Targeted {
            scope: PlayerTargetScope::AnyPlayer,
            count: PlayerTargetCount::One,
            filter: PlayerTargetFilter::WhoseTurnItIs,
        },
    ),
    (
        &[&["the", "player", "whose", "turn", "it", "is"]],
        PlayerRef::PlayerWhoseTurnItIs,
    ),
    (
        &[&["the", "other", "chosen", "player"]],
        PlayerRef::OtherChosenPlayer,
    ),
    (
        &[
            &["the", "next", "player", "in", "that", "direction"],
            &["the", "next", "player", "in", "the", "chosen", "direction"],
        ],
        PlayerRef::NextPlayerInChosenDirection,
    ),
    (
        &[&["the", "next", "opponent", "in", "turn", "order"]],
        PlayerRef::NextOpponentInTurnOrder,
    ),
    (&[&["the", "tied", "players"]], PlayerRef::TiedPlayers),
    (
        &[&["each", "defending", "player"]],
        PlayerRef::EachDefendingPlayer,
    ),
    (
        &[&["each", "of", "those", "opponents"]],
        PlayerRef::ThoseOpponents,
    ),
    (
        &[&["each", "of", "those", "players"]],
        PlayerRef::ThosePlayers,
    ),
    (&[&["any", "other", "player"]], PlayerRef::AnyOtherPlayer),
    (
        &[&["you", "and", "another", "target", "player"]],
        PlayerRef::Targeted {
            scope: PlayerTargetScope::AnyPlayer,
            count: PlayerTargetCount::YouAndAnother,
            filter: PlayerTargetFilter::Any,
        },
    ),
    (
        &[&[
            "any", "number", "of", "target", "players", "other", "than", "that", "player",
        ]],
        PlayerRef::Targeted {
            scope: PlayerTargetScope::AnyPlayer,
            count: PlayerTargetCount::AnyNumber,
            filter: PlayerTargetFilter::OtherThanThatPlayer,
        },
    ),
    (
        &[&["any", "number", "of", "target", "players"]],
        PlayerRef::Targeted {
            scope: PlayerTargetScope::AnyPlayer,
            count: PlayerTargetCount::AnyNumber,
            filter: PlayerTargetFilter::Any,
        },
    ),
    (
        &[&["the", "player", "to", "your", "right"]],
        PlayerRef::PlayerToYourRight,
    ),
    (
        &[
            &["the", "opponent", "to", "your", "right"],
            &["the", "nearest", "opponent", "to", "your", "right"],
        ],
        PlayerRef::OpponentToYourRight,
    ),
    (
        &[&["the", "player", "to", "their", "right"]],
        PlayerRef::PlayerToTheirRight,
    ),
    (
        &[&["the", "player", "to", "your", "left"]],
        PlayerRef::PlayerToYourLeft,
    ),
    (
        &[
            &["the", "opponent", "to", "your", "left"],
            &["the", "nearest", "opponent", "to", "your", "left"],
        ],
        PlayerRef::OpponentToYourLeft,
    ),
    (
        &[&["the", "player", "to", "their", "left"]],
        PlayerRef::PlayerToTheirLeft,
    ),
    (
        &[&["the", "high", "bidder"], &["the", "highest", "bidder"]],
        PlayerRef::HighBidder,
    ),
    (
        &[
            &[
                "the", "player", "with", "the", "most", "cards", "in", "hand",
            ],
            &["a", "player", "with", "the", "most", "cards", "in", "hand"],
            &[
                "the", "player", "who", "has", "the", "most", "cards", "in", "hand",
            ],
        ],
        PlayerRef::EachPlayerWithHighest,
    ),
    (
        &[
            &[
                "the", "opponent", "with", "the", "most", "cards", "in", "hand",
            ],
            &[
                "an", "opponent", "with", "the", "most", "cards", "in", "hand",
            ],
            &[
                "the", "opponent", "who", "has", "the", "most", "cards", "in", "hand",
            ],
            &[
                "an", "opponent", "who", "has", "the", "most", "cards", "in", "hand",
            ],
        ],
        PlayerRef::OpponentWithMostCardsInHand,
    ),
    (
        &[
            &["an", "opponent", "with", "the", "most", "life"],
            &["the", "opponent", "with", "the", "most", "life"],
            &["an", "opponent", "who", "has", "the", "most", "life"],
            &["the", "opponent", "who", "has", "the", "most", "life"],
            &["an", "opponent", "with", "the", "highest", "life", "total"],
            &["the", "opponent", "with", "the", "highest", "life", "total"],
            &[
                "an", "opponent", "who", "has", "the", "highest", "life", "total",
            ],
            &[
                "the", "opponent", "who", "has", "the", "highest", "life", "total",
            ],
        ],
        PlayerRef::OpponentWithMostLife,
    ),
    (
        &[
            &["the", "player", "with", "the", "lowest", "life", "total"],
            &["a", "player", "with", "the", "lowest", "life", "total"],
            &[
                "the", "player", "who", "has", "the", "lowest", "life", "total",
            ],
        ],
        PlayerRef::LowestLifePlayer,
    ),
    (
        &[
            &["the", "player", "with", "the", "highest", "life", "total"],
            &[
                "the", "player", "who", "has", "the", "highest", "life", "total",
            ],
            &["the", "player", "with", "the", "most", "life"],
            &["the", "player", "who", "has", "the", "most", "life"],
            &["a", "player", "with", "the", "most", "life"],
        ],
        PlayerRef::HighestLifePlayer,
    ),
    (
        &[
            &[
                "the", "player", "with", "the", "most", "cards", "in", "hand",
            ],
            &[
                "the", "player", "who", "has", "the", "most", "cards", "in", "hand",
            ],
        ],
        PlayerRef::MostObjectsPlayer,
    ),
    (
        &[
            &["each", "of", "its", "controller's", "opponents"],
            &["its", "controller's", "opponents"],
            &[
                "each",
                "of",
                "that",
                "creature's",
                "controller's",
                "opponents",
            ],
            &[
                "each",
                "of",
                "that",
                "permanent's",
                "controller's",
                "opponents",
            ],
        ],
        PlayerRef::ItsControllersOpponents,
    ),
    (
        &[
            &["each", "of", "that", "player's", "opponents"],
            &["each", "of", "that", "opponent's", "opponents"],
            &["each", "of", "their", "opponents"],
            &["that", "player's", "opponents"],
        ],
        PlayerRef::ThatPlayersOpponents,
    ),
    (
        &[&["each", "player", "on", "your", "team"]],
        PlayerRef::EachPlayerOnYourTeam,
    ),
    (
        &[&["each", "of", "that", "player's", "teammates"]],
        PlayerRef::ThatPlayersTeammates,
    ),
    (
        &[&["target", "player's", "team"]],
        PlayerRef::TargetPlayersTeam,
    ),
    (
        &[
            &["each", "of", "your", "teammates"],
            &["your", "teammates"],
            &["each", "teammate"],
        ],
        PlayerRef::EachTeammate,
    ),
    (
        &[&["each", "of", "your", "other", "opponents"]],
        PlayerRef::EachOtherOpponent,
    ),
    (
        &[&["each", "of", "your", "opponents"]],
        PlayerRef::EachOpponent,
    ),
];

const PLAYER_REF_MID: &[(&[&[&str]], PlayerRef)] = &[
    (
        &[
            &["each", "opponent"],
            &["your", "opponents"],
            &["all", "opponents"],
        ],
        PlayerRef::EachOpponent,
    ),
    (
        &[&["each", "player"], &["all", "players"], &["players"]],
        PlayerRef::EachPlayer,
    ),
    (
        &[
            &[
                "that",
                "player",
                "or",
                "that",
                "planeswalker's",
                "controller",
            ],
            &["that", "player", "or", "that", "permanent's", "controller"],
            &[
                "that",
                "opponent",
                "or",
                "that",
                "planeswalker's",
                "controller",
            ],
            &[
                "that",
                "player",
                "or",
                "by",
                "that",
                "planeswalker's",
                "controller",
            ],
            &[
                "target",
                "player",
                "or",
                "that",
                "planeswalker's",
                "controller",
            ],
            &[
                "target",
                "player",
                "or",
                "that",
                "permanent's",
                "controller",
            ],
        ],
        PlayerRef::ThatPlayer,
    ),
    (
        &[
            &["that", "spell", "or", "ability's", "controller"],
            &["that", "spell's", "or", "ability's", "controller"],
        ],
        PlayerRef::ThatSpellController,
    ),
    (
        &[
            &["that", "creature's", "or", "spell's", "controller"],
            &["that", "spell", "or", "permanent's", "controller"],
            &["that", "permanent", "or", "spell's", "controller"],
        ],
        PlayerRef::ItsController,
    ),
];

const PLAYER_REF_TAIL: &[(&[&[&str]], PlayerRef)] = &[
    (&[&["target", "opponent"]], PlayerRef::TargetOpponent),
    (&[&["target", "player"]], PlayerRef::TargetPlayer),
    (
        &[
            &["an", "opponent", "of", "your", "choice"],
            &["an", "opponent"],
            &["any", "opponent"],
            &["one", "of", "your", "opponents"],
        ],
        PlayerRef::AnyOpponent,
    ),
    (
        &[
            &["a", "player", "of", "your", "choice"],
            &["a", "player"],
            &["any", "player"],
        ],
        PlayerRef::AnyPlayer,
    ),
    (
        &[
            &["that", "attacking", "player"],
            &["that", "player"],
            &["that", "opponent"],
            &["the", "player"],
            &["those", "players"],
            &["they"],
        ],
        PlayerRef::ThatPlayer,
    ),
    (
        &[&["the", "defending", "player"], &["defending", "player"]],
        PlayerRef::DefendingPlayer,
    ),
    (
        &[&["the", "active", "player"], &["active", "player"]],
        PlayerRef::ActivePlayer,
    ),
    (
        &[&["the", "attacking", "player"], &["attacking", "player"]],
        PlayerRef::AttackingPlayer,
    ),
    (&[&["the", "voter"]], PlayerRef::TheVoter),
    (&[&["the", "first", "player"]], PlayerRef::FirstPlayer),
    (&[&["the", "second", "player"]], PlayerRef::SecondPlayer),
    (&[&["the", "starting", "player"]], PlayerRef::StartingPlayer),
    (&[&["the", "monarch"]], PlayerRef::Monarch),
    (
        &[
            &["enchanted", "player"],
            &["enchanted", "opponent"],
            &["enchanted", "creature's", "controller"],
            &["enchanted", "permanent's", "controller"],
            &["enchanted", "land's", "controller"],
            &["enchanted", "artifact's", "controller"],
            &["equipped", "creature's", "controller"],
        ],
        PlayerRef::EnchantedPlayer,
    ),
    (
        &[
            &["that", "creature's", "controller"],
            &["that", "permanent's", "controller"],
            &["the", "creature's", "controller"],
            &["the", "permanent's", "controller"],
            &["that", "land's", "controller"],
            &["that", "artifact's", "controller"],
            &["that", "source's", "controller"],
            &["the", "source's", "controller"],
            &["that", "source's", "owner"],
            &["the", "source's", "owner"],
            &["the", "exiled", "card's", "owner"],
            &["the", "exiled", "card's", "controller"],
            &["that", "card's", "owner"],
            &["that", "creature's", "owner"],
            &["target", "creature's", "controller"],
            &["target", "artifact", "creature's", "controller"],
            &["target", "permanent's", "controller"],
            &["target", "creature's", "owner"],
            &["target", "permanent's", "owner"],
            &["target", "nonland", "permanent's", "owner"],
            &["target", "spell's", "controller"],
        ],
        PlayerRef::ItsController,
    ),
];

pub fn parse_player_ref(ts: &mut TokenStream<'_>) -> PResult<PlayerRef> {
    if let Some(p) = try_parse_ungame_player_ref(ts) {
        return Ok(p);
    }
    if ts.eat_phrase(&["stoned", "players"]) {
        return Ok(PlayerRef::StonedPlayers);
    }
    if let Some(p) = eat_phrase_groups(ts, PLAYER_REF_HEAD) {
        if p == PlayerRef::HighestLifePlayer {
            let _ = ts.eat_any_phrase(&[
                &["or", "tied", "for", "the", "most", "life"],
                &["or", "tied", "for", "most", "life"],
                &["among", "players"],
            ]);
        } else if p == PlayerRef::OpponentWithMostLife {
            let _ = ts.eat_any_phrase(&[
                &["or", "tied", "for", "the", "most", "life"],
                &["or", "tied", "for", "most", "life"],
                &["among", "your", "opponents"],
                &["among", "opponents"],
            ]);
        } else if p == PlayerRef::OpponentWithMostCardsInHand {
            let _ = ts.eat_any_phrase(&[&["among", "your", "opponents"], &["among", "opponents"]]);
        }
        return Ok(p);
    }
    if ts.eat_any_phrase(&[
        &[
            "each", "player", "who", "searched", "their", "library", "this", "way",
        ],
        &[
            "each", "player", "who", "searched", "a", "library", "this", "way",
        ],
    ]) {
        return Ok(PlayerRef::SearchedLibraryPlayer);
    }
    if ts.eat_phrase(&["your", "team"]) {
        return Ok(PlayerRef::YourTeam);
    }
    if ts.eat_phrase(&["the", "winner"]) {
        return Ok(PlayerRef::SubgameWinner);
    }
    if ts.eat_any_phrase(&[
        &["each", "player", "who", "doesn't", "win", "the", "subgame"],
        &["each", "player", "who", "didn't", "win", "the", "subgame"],
    ]) {
        return Ok(PlayerRef::EachSubgameNonWinner);
    }
    if ts.eat_any_phrase(&[
        &["a", "player", "who", "didn't", "win", "the", "subgame"],
        &["a", "player", "who", "doesn't", "win", "the", "subgame"],
    ]) {
        return Ok(PlayerRef::SubgameNonWinner);
    }
    if ts.eat_phrase(&["the", "hydra"]) {
        return Ok(PlayerRef::ChallengeDeck(
            crate::v2::ir::ChallengeDeckPlayer::Hydra,
        ));
    }
    if ts.eat_phrase(&["the", "horde"]) {
        return Ok(PlayerRef::ChallengeDeck(
            crate::v2::ir::ChallengeDeckPlayer::Horde,
        ));
    }
    if ts.eat_any_phrase(&[&["the", "boss", "team"], &["the", "bosses"]]) {
        return Ok(PlayerRef::ChallengeDeck(
            crate::v2::ir::ChallengeDeckPlayer::Bosses,
        ));
    }
    if ts.eat_phrase(&["the", "heroes"]) {
        return Ok(PlayerRef::ChallengeDeck(
            crate::v2::ir::ChallengeDeckPlayer::Heroes,
        ));
    }
    if ts.eat_phrase(&["each", "hero"]) {
        return Ok(PlayerRef::ChallengeDeck(
            crate::v2::ir::ChallengeDeckPlayer::EachHero,
        ));
    }
    {
        let xcp = ts.checkpoint();
        if ts.eat_word("xenagos") {
            if !ts
                .peek_word()
                .is_some_and(|w| w.eq_ignore_ascii_case("ascended"))
            {
                return Ok(PlayerRef::ChallengeDeck(
                    crate::v2::ir::ChallengeDeckPlayer::Xenagos,
                ));
            }
            ts.restore(xcp);
        }
    }
    if ts.eat_phrase(&["another", "opponent"]) {
        return Ok(PlayerRef::AnotherOpponent);
    }
    if ts.eat_any_phrase(&[&["each", "other", "opponent"], &["other", "opponents"]]) {
        return Ok(PlayerRef::EachOtherOpponent);
    }
    if ts.eat_any_phrase(&[
        &["each", "other", "player"],
        &["another", "player"],
        &["other", "players"],
        &["each", "player", "other", "than", "you"],
        &["any", "player", "other", "than", "you"],
        &["a", "player", "other", "than", "you"],
    ]) {
        return Ok(PlayerRef::EachOtherPlayer);
    }
    if let Some(p) = eat_phrase_groups(ts, PLAYER_REF_MID) {
        return Ok(p);
    }
    if ts.eat_any_phrase(&[
        &["the", "player", "who", "exiled", "it"],
        &["the", "player", "who", "exiled", "that", "card"],
    ]) {
        return Ok(PlayerRef::ExilerOfIt);
    }
    if ts.eat_phrase(&["a", "person", "outside", "the", "game"]) {
        return Ok(PlayerRef::PersonOutsideTheGame);
    }
    if ts.eat_any_phrase(&[&["the", "chosen", "person"], &["that", "person"]]) {
        return Ok(PlayerRef::ChosenPersonOutsideTheGame);
    }
    if ts.eat_any_phrase(&[
        &["the", "last", "chosen", "player"],
        &["the", "chosen", "player"],
        &["the", "player", "you", "chose"],
        &["the", "opponent", "you", "chose"],
    ]) {
        return Ok(PlayerRef::ChosenPlayer);
    }
    if let Some(poss_p) = try_parse_possessive_object_player_ref(ts) {
        return Ok(poss_p);
    }
    if let Some(p) = eat_phrase_groups(ts, PLAYER_REF_TAIL) {
        return Ok(p);
    }
    {
        let t_cp = ts.checkpoint();
        if ts.eat_word("target") && try_parse(ts, parse_object_filter).is_ok() && ts.eat_word("'s")
        {
            if ts.eat_word("owner") {
                return Ok(PlayerRef::ItsOwner);
            }
            if ts.eat_word("controller") {
                return Ok(PlayerRef::ItsController);
            }
        }
        ts.restore(t_cp);
    }
    {
        let ocp = ts.checkpoint();
        if (ts.eat_tilde() && ts.eat_word("'s"))
            || ts.eat_phrase(&["granting", "source's"])
            || ts.eat_phrase(&["granting", "source", "'s"])
        {
            if ts.eat_word("owner") {
                return Ok(PlayerRef::ItsOwner);
            }
            if ts.eat_word("controller") {
                return Ok(PlayerRef::ItsController);
            }
        }
        ts.restore(ocp);
    }
    if ts.eat_phrase(&["that", "spell's", "controller"]) {
        return Ok(PlayerRef::ThatSpellController);
    }
    if ts.eat_phrase(&["the", "player", "with", "the", "lowest", "result"]) {
        return Ok(PlayerRef::PlayerWithLowestDieResult);
    }
    if ts.eat_any_phrase(&[&["the", "controller", "of"], &["the", "controllers", "of"]]) {
        let _ = try_parse(ts, parse_subject_ref);
        return Ok(PlayerRef::ItsController);
    }
    if ts.eat_any_phrase(&[
        &["its", "controller"],
        &["their", "controller"],
        &["their", "controllers"],
    ]) {
        return Ok(PlayerRef::ItsController);
    }
    if ts.eat_any_phrase(&[&["the", "owner", "of"], &["the", "owners", "of"]]) {
        let _ = try_parse(ts, parse_subject_ref);
        return Ok(PlayerRef::ItsOwner);
    }
    if ts.eat_any_phrase(&[&["its", "owner"], &["their", "owner"], &["their", "owners"]]) {
        return Ok(PlayerRef::ItsOwner);
    }
    if ts.eat_word("you") {
        return Ok(PlayerRef::You);
    }
    Err(ts.err("expected player reference"))
}

/// Match possessive object-owner/controller forms where the lexer fuses `'s` or `'` onto the noun
/// (e.g. `target artifact or creature's owner`, `the Wall's controller`, `those permanents' owners`).
fn try_parse_possessive_object_player_ref(ts: &mut TokenStream<'_>) -> Option<PlayerRef> {
    let cp = ts.checkpoint();
    let is_attached_host = ts.eat_word("enchanted") || ts.eat_word("equipped");
    if !(is_attached_host
        || ts.eat_word("target")
        || ts.eat_word("that")
        || ts.eat_word("those")
        || ts.eat_word("the"))
    {
        return None;
    }
    // Scan up to 6 object-noun/modifier words until we hit a possessive noun (`...'s` or `...'`)
    for _ in 0..6 {
        let Some(w) = ts.peek_word() else {
            break;
        };
        let low = w.to_ascii_lowercase();
        if let Some(stem) = low.strip_suffix("'s").or_else(|| low.strip_suffix('\'')) {
            let is_obj_noun = lookup_card_type(stem).is_some()
                || ts.vocab.lookup_subtype(stem).is_some()
                || matches!(
                    stem,
                    "permanent"
                        | "permanents"
                        | "spell"
                        | "spells"
                        | "ability"
                        | "abilities"
                        | "card"
                        | "cards"
                        | "source"
                        | "sources"
                        | "token"
                        | "tokens"
                        | "object"
                        | "objects"
                );
            if is_obj_noun {
                ts.next_word();
                if ts.eat_any_word(&["owner", "owners"]) {
                    return Some(PlayerRef::ItsOwner);
                }
                if ts.eat_any_word(&["controller", "controllers"]) {
                    return Some(if is_attached_host {
                        PlayerRef::EnchantedPlayer
                    } else if matches!(stem, "spell" | "spells") {
                        PlayerRef::ThatSpellController
                    } else {
                        PlayerRef::ItsController
                    });
                }
                break;
            }
            // Handle `that creature's or spell's controller`
            ts.restore(cp);
            return None;
        }
        if let Some((_, len)) = lookup_subtype_at(ts, 0)
            && len == 2
        {
            ts.next_word();
            ts.next_word();
            continue;
        }
        if is_filter_modifier_word(w, ts.vocab)
            || matches!(
                low.as_str(),
                "or" | "and/or"
                    | "permanent"
                    | "permanents"
                    | "card"
                    | "cards"
                    | "spell"
                    | "spells"
                    | "ability"
                    | "abilities"
                    | "source"
                    | "sources"
                    | "token"
                    | "tokens"
                    | "exiled"
                    | "sacrificed"
                    | "destroyed"
                    | "discarded"
                    | "revealed"
                    | "chosen"
            )
        {
            ts.next_word();
            continue;
        }
        break;
    }
    ts.restore(cp);
    None
}

pub use crate::v2::keywords::{parse_keyword_kind, parse_keyword_list, parse_keyword_spec};

/// Parse a typed [`CounterKind`] (strictly rejects articles `"a"`/`"an"` as counter kinds!).
pub fn parse_counter_kind(ts: &mut TokenStream<'_>) -> PResult<CounterKind> {
    if let Some((dx, dy)) = ts.next_pt_mod() {
        return match (dx, dy) {
            (crate::v2::ir::PtDelta::Fixed(1), crate::v2::ir::PtDelta::Fixed(1)) => {
                Ok(CounterKind::PlusOnePlusOne)
            }
            (crate::v2::ir::PtDelta::Fixed(-1), crate::v2::ir::PtDelta::Fixed(-1)) => {
                Ok(CounterKind::MinusOneMinusOne)
            }
            (crate::v2::ir::PtDelta::Fixed(p), crate::v2::ir::PtDelta::Fixed(t)) => Ok(
                CounterKind::Pt(i8::try_from(p).unwrap_or(0), i8::try_from(t).unwrap_or(0)),
            ),
            _ => Err(ts.err("unsupported P/T counter kind")),
        };
    }
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["base", "power"])
        && let Some(n) = ts.next_number(false).and_then(|v| i16::try_from(v).ok())
    {
        return Ok(CounterKind::BasePower(n));
    }
    ts.restore(cp);
    if ts.eat_phrase(&["base", "toughness"])
        && let Some(n) = ts.next_number(false).and_then(|v| i16::try_from(v).ok())
    {
        return Ok(CounterKind::BaseToughness(n));
    }
    ts.restore(cp);
    if let Ok(kw) = try_parse(ts, parse_keyword_kind) {
        // Non-CR-122.1b playtest/un-set keywords must not shadow named counters
        // (e.g. `Dawn of a New Age` uses `hope` counters, not `KeywordKind::Hope`).
        if !matches!(
            kw,
            crate::v2::ir::KeywordKind::Hope
                | crate::v2::ir::KeywordKind::Bank
                | crate::v2::ir::KeywordKind::Tasty
                | crate::v2::ir::KeywordKind::Spark
                | crate::v2::ir::KeywordKind::Upgrade
                | crate::v2::ir::KeywordKind::Nimble
                | crate::v2::ir::KeywordKind::Positioning
                | crate::v2::ir::KeywordKind::Aggressive
                | crate::v2::ir::KeywordKind::Forbidden
                | crate::v2::ir::KeywordKind::Daunt
                | crate::v2::ir::KeywordKind::Tantrum
                | crate::v2::ir::KeywordKind::Teach
                | crate::v2::ir::KeywordKind::Reflect
                | crate::v2::ir::KeywordKind::Motivate
                | crate::v2::ir::KeywordKind::Shackle
                | crate::v2::ir::KeywordKind::Planet
                | crate::v2::ir::KeywordKind::BuddyList
        ) {
            return Ok(CounterKind::StunOrKeyword(kw));
        }
        ts.restore(cp);
    }
    let Some(w) = ts.next_word() else {
        return Err(ts.err("expected counter kind"));
    };
    let low = w.to_ascii_lowercase();
    if matches!(
        low.as_str(),
        "a" | "an" | "the" | "counter" | "counters" | "on" | "from" | "of"
    ) {
        ts.restore(cp);
        return Err(ts.err("article or preposition cannot be a counter kind"));
    }
    let kind = match low.as_str() {
        "loyalty" => CounterKind::Loyalty,
        "time" => CounterKind::Time,
        "energy" => CounterKind::Energy,
        "poison" => CounterKind::Poison,
        "experience" => CounterKind::Experience,
        "finality" => CounterKind::Finality,
        "stun" => CounterKind::Stun,
        "charge" => CounterKind::Charge,
        "spore" => CounterKind::Spore,
        "slumber" => CounterKind::Slumber,
        "lore" => CounterKind::Lore,
        "shield" => CounterKind::Shield,
        "oil" => CounterKind::Oil,
        other => CounterKind::Named(other.to_string()),
    };
    Ok(kind)
}

/// Parse a typed [`ZoneRef`] (e.g. `your graveyard`, `exile`, `the command zone`, `all hands`).
pub fn parse_zone_ref(ts: &mut TokenStream<'_>) -> PResult<ZoneRef> {
    const FIXED_ZONES: &[(&[&[&str]], ZoneKind)] = &[
        (&[&["exile"]], ZoneKind::Exile),
        (
            &[&["the", "battlefield"], &["battlefield"]],
            ZoneKind::Battlefield,
        ),
        (
            &[&["the", "command", "zone"], &["command", "zone"]],
            ZoneKind::CommandZone,
        ),
        (&[&["the", "stack"], &["stack"]], ZoneKind::Stack),
        (&[&["the", "ante"], &["ante"]], ZoneKind::Ante),
        (&[&["sideboard"]], ZoneKind::Sideboard),
        (&[&["outside", "the", "game"]], ZoneKind::OutsideTheGame),
        (
            &[&[
                "the",
                "absolutely-removed-from-the-freaking-game-forever",
                "zone",
            ]],
            ZoneKind::AbsolutelyRemovedFromTheFreakingGameForever,
        ),
        (
            &[
                &["among", "the", "exiled", "cards"],
                &["among", "those", "exiled", "cards"],
            ],
            ZoneKind::Exile,
        ),
    ];
    if let Some(zone) = eat_phrase_groups(ts, FIXED_ZONES) {
        return Ok(ZoneRef {
            zone,
            owner: ZoneOwner::Default,
        });
    }
    // `~'s owner's opponent's hand` (`X`)
    {
        let zcp = ts.checkpoint();
        if ts.eat_tilde()
            && ts.eat_phrase(&["'s", "owner's", "opponent's"])
            && ts.eat_any_word(&["hand", "hands"])
        {
            return Ok(ZoneRef {
                zone: ZoneKind::Hand,
                owner: ZoneOwner::SelfOwnersOpponent,
            });
        }
        ts.restore(zcp);
    }
    // `the hand ~ is in` (`X`)
    {
        let zcp = ts.checkpoint();
        if ts.eat_phrase(&["the", "hand"]) && ts.eat_tilde() && ts.eat_phrase(&["is", "in"]) {
            return Ok(ZoneRef {
                zone: ZoneKind::Hand,
                owner: ZoneOwner::HandContainingSelf,
            });
        }
        ts.restore(zcp);
    }
    // `the hand/graveyard/library of <player>`
    {
        let zcp = ts.checkpoint();
        const OF_ZONES: &[(&[&str], ZoneKind)] = &[
            (&["the", "hand", "of"], ZoneKind::Hand),
            (&["the", "graveyard", "of"], ZoneKind::Graveyard),
            (&["the", "library", "of"], ZoneKind::Library),
        ];
        if let Some(zone) = eat_phrase_table(ts, OF_ZONES)
            && let Ok(player) = try_parse(ts, parse_player_ref)
        {
            let owner = match player {
                PlayerRef::You => Some(ZoneOwner::You),
                PlayerRef::ThatPlayer | PlayerRef::ChosenPlayer => Some(ZoneOwner::ThatPlayer),
                PlayerRef::TargetPlayer => Some(ZoneOwner::TargetPlayer),
                PlayerRef::TargetOpponent => Some(ZoneOwner::TargetOpponent),
                PlayerRef::AnyOpponent => Some(ZoneOwner::Opponent),
                PlayerRef::DefendingPlayer => Some(ZoneOwner::DefendingPlayer),
                PlayerRef::EnchantedPlayer => Some(ZoneOwner::EnchantedPlayer),
                PlayerRef::EachOpponent | PlayerRef::EachOtherOpponent => {
                    Some(ZoneOwner::Opponents)
                }
                PlayerRef::EachPlayer => Some(ZoneOwner::EachPlayer),
                PlayerRef::AnyPlayer => Some(ZoneOwner::Any),
                PlayerRef::ItsOwner => Some(ZoneOwner::ItsOwner),
                PlayerRef::ItsController => Some(ZoneOwner::ItsController),
                PlayerRef::ChallengeDeck(c) => Some(ZoneOwner::ChallengeDeck(c)),
                _ => None,
            };
            if let Some(owner) = owner {
                return Ok(ZoneRef { zone, owner });
            }
        }
        ts.restore(zcp);
    }

    let cp = ts.checkpoint();
    // Longest-prefix match FIRST so `your opponents'` isn't shadowed by `your`
    // and `their owners'` / `their owner's` isn't shadowed by `their`!
    const ZONE_OWNERS: &[(&[&[&str]], ZoneOwner)] = &[
        (
            &[
                &["each", "of", "those", "opponents'"],
                &["your", "opponents'"],
                &["opponents'"],
                &["other", "players'"],
                &["each", "other", "player's"],
            ],
            ZoneOwner::Opponents,
        ),
        (
            &[&["their", "owners'"], &["their", "owner's"]],
            ZoneOwner::TheirOwners,
        ),
        (
            &[&["their", "controllers'"], &["their", "controller's"]],
            ZoneOwner::TheirControllers,
        ),
        (
            &[
                &["that", "creature's", "owner's"],
                &["that", "permanent's", "owner's"],
                &["that", "card's", "owner's"],
                &["its", "owner's"],
                &["her", "owner's"],
                &["his", "owner's"],
            ],
            ZoneOwner::ItsOwner,
        ),
        (
            &[
                &["its", "controller's"],
                &["her", "controller's"],
                &["his", "controller's"],
                &["that", "creature's", "controller's"],
                &["that", "spell's", "controller's"],
                &["that", "permanent's", "controller's"],
            ],
            ZoneOwner::ItsController,
        ),
        (
            &[&["up", "to", "one", "target", "opponent's"]],
            ZoneOwner::UpToOneTargetOpponent,
        ),
        (&[&["target", "opponent's"]], ZoneOwner::TargetOpponent),
        (&[&["target", "player's"]], ZoneOwner::TargetPlayer),
        (
            &[&["the", "hydra's"]],
            ZoneOwner::ChallengeDeck(crate::v2::ir::ChallengeDeckPlayer::Hydra),
        ),
        (
            &[&["the", "horde's"]],
            ZoneOwner::ChallengeDeck(crate::v2::ir::ChallengeDeckPlayer::Horde),
        ),
        (
            &[&["xenagos's"]],
            ZoneOwner::ChallengeDeck(crate::v2::ir::ChallengeDeckPlayer::Xenagos),
        ),
        (
            &[
                &["the", "boss", "team's"],
                &["the", "bosses'"],
                &["the", "boss"],
            ],
            ZoneOwner::ChallengeDeck(crate::v2::ir::ChallengeDeckPlayer::Bosses),
        ),
        (
            &[&["the", "heroes'"]],
            ZoneOwner::ChallengeDeck(crate::v2::ir::ChallengeDeckPlayer::Heroes),
        ),
        (
            &[
                &["that", "player's"],
                &["the", "chosen", "player's"],
                &["their"],
                &["its"],
            ],
            ZoneOwner::ThatPlayer,
        ),
        (&[&["enchanted", "player's"]], ZoneOwner::EnchantedPlayer),
        (&[&["defending", "player's"]], ZoneOwner::DefendingPlayer),
        (&[&["a", "single", "opponent's"]], ZoneOwner::SingleOpponent),
        (
            &[
                &["an", "opponent's"],
                &["each", "opponent's"],
                &["that", "opponent's"],
            ],
            ZoneOwner::Opponent,
        ),
        (&[&["each", "player's"], &["each"]], ZoneOwner::EachPlayer),
        (&[&["your", "team's"], &["your"]], ZoneOwner::You),
        (&[&["all"]], ZoneOwner::All),
        (
            &[&["a", "single", "player's"], &["a", "single"]],
            ZoneOwner::SinglePlayer,
        ),
        (
            &[
                &["a", "player's"],
                &["any", "player's"],
                &["another", "player's"],
                &["any"],
                &["a"],
                &["that"],
            ],
            ZoneOwner::Any,
        ),
    ];
    let mut owner = eat_phrase_groups(ts, ZONE_OWNERS).unwrap_or(ZoneOwner::Default);

    let _ = ts.eat_word("opening");
    let zone = if ts.eat_word("graveyard") {
        ZoneKind::Graveyard
    } else if ts.eat_word("graveyards") {
        if owner == ZoneOwner::Default {
            owner = ZoneOwner::Any;
        }
        ZoneKind::Graveyard
    } else if ts.eat_any_word(&["hand", "hands"]) {
        ZoneKind::Hand
    } else if ts.eat_any_phrase(&[&["library"], &["libraries"], &["starting", "deck"]]) {
        ZoneKind::Library
    } else if ts.eat_phrase(&["planar", "deck"]) {
        ZoneKind::PlanarDeck
    } else if ts.eat_phrase(&["card", "pool"]) {
        ZoneKind::DraftPool
    } else if ts.eat_any_phrase(&[&["booster", "pack"], &["booster", "packs"]]) {
        ZoneKind::BoosterPack
    } else if ts.eat_phrase(&["command", "zone"]) {
        ZoneKind::CommandZone
    } else if ts.eat_any_word(&["sideboard", "sideboards"]) {
        ZoneKind::Sideboard
    } else if ts.eat_any_word(&["program", "programs"]) {
        ZoneKind::Program
    } else {
        ts.restore(cp);
        return Err(ts.err("expected zone name"));
    };
    Ok(ZoneRef { zone, owner })
}

fn library_dest(
    owner: ZoneOwner,
    library_position: LibraryPosition,
    library_order: Option<LibraryOrder>,
) -> ZoneDest {
    ZoneDest {
        zone: ZoneKind::Library,
        owner,
        library_position: Some(library_position),
        library_order,
        under_control: None,
    }
}

fn positioned_zone_dest(
    zone: ZoneKind,
    owner: ZoneOwner,
    library_position: LibraryPosition,
    library_order: Option<LibraryOrder>,
) -> ZoneDest {
    ZoneDest {
        zone,
        owner,
        library_position: Some(library_position),
        library_order,
        under_control: None,
    }
}

/// Parse a typed zone destination (`into your hand`, `onto the battlefield tapped under their owners' control`,
/// `on the bottom of your library in a random order`, etc.) along with entry modifiers.
pub fn parse_zone_dest(ts: &mut TokenStream<'_>) -> PResult<(ZoneDest, EntryModifiers)> {
    let cp = ts.checkpoint();
    // Optional `back` + preposition: to / into / onto / on / in
    let _ = ts.eat_word("back");
    let _ = ts.eat_any_word(&["to", "into", "onto", "on", "in"]);

    let mut modifiers = EntryModifiers::default();

    // Library position destinations: `their/its owner's choice of the top or bottom of <lib>`, `the top of <lib>`, `the bottom of <lib>`
    if ts.eat_any_phrase(&[
        &["their", "choice", "of", "the", "top", "or", "bottom", "of"],
        &["your", "choice", "of", "the", "top", "or", "bottom", "of"],
        &["the", "top", "or", "bottom", "of"],
    ]) && let Ok(zref) = try_parse(ts, parse_zone_ref)
        && zref.zone == ZoneKind::Library
    {
        return Ok((
            library_dest(zref.owner, LibraryPosition::TopOrBottom, None),
            modifiers,
        ));
    }
    if ts.eat_any_phrase(&[&["the", "top", "of"], &["top", "of"]]) {
        let zref = parse_zone_ref(ts)?;
        if !matches!(zref.zone, ZoneKind::Library | ZoneKind::PlanarDeck) {
            ts.restore(cp);
            return Err(ts.err("expected library after `top of`"));
        }
        if ts.eat_any_phrase(&[&["or", "on", "the", "bottom"], &["or", "bottom"]]) {
            return Ok((
                positioned_zone_dest(zref.zone, zref.owner, LibraryPosition::TopOrBottom, None),
                modifiers,
            ));
        }
        let order = parse_library_order(ts);
        return Ok((
            positioned_zone_dest(zref.zone, zref.owner, LibraryPosition::Top, order),
            modifiers,
        ));
    }
    if ts.eat_any_phrase(&[&["the", "bottom", "of"], &["bottom", "of"]]) {
        let zref = parse_zone_ref(ts)?;
        if !matches!(zref.zone, ZoneKind::Library | ZoneKind::PlanarDeck) {
            ts.restore(cp);
            return Err(ts.err("expected library after `bottom of`"));
        }
        let order = parse_library_order(ts);
        return Ok((
            positioned_zone_dest(zref.zone, zref.owner, LibraryPosition::Bottom, order),
            modifiers,
        ));
    }
    if ts.eat_phrase(&["the", "bottom"]) {
        let order = parse_library_order(ts);
        return Ok((
            library_dest(ZoneOwner::Default, LibraryPosition::Bottom, order),
            modifiers,
        ));
    }

    let zref = parse_zone_ref(ts)?;
    let mut under_control = None;
    let mut library_position = None;
    if zref.zone == ZoneKind::Library {
        const FROM_TOP: &[(&[&str], u16)] = &[
            (&["second", "from", "the", "top"], 2),
            (&["third", "from", "the", "top"], 3),
            (&["fourth", "from", "the", "top"], 4),
        ];
        if let Some(depth) = eat_phrase_table(ts, FROM_TOP) {
            library_position = Some(LibraryPosition::FromTop(depth));
        } else {
            let jb_cp = ts.checkpoint();
            if ts.eat_phrase(&["just", "beneath", "the", "top"])
                && let Ok(ValueExpr::Const(n)) = try_parse(ts, crate::v2::value::parse_value_expr)
                && n >= 1
                && ts.eat_any_word(&["cards", "card"])
                && ts.eat_word("of")
                && try_parse(ts, parse_zone_ref).is_ok()
            {
                let d = u16::try_from(n.saturating_add(1)).unwrap_or(2);
                library_position = Some(LibraryPosition::FromTop(d));
            } else {
                ts.restore(jb_cp);
            }
        }
        if library_position.is_some()
            && ts.eat_any_phrase(&[
                &["or", "on", "the", "bottom"],
                &["or", "on", "the", "bottom", "of", "their", "library"],
                &[
                    "or", "on", "the", "bottom", "of", "its", "owner's", "library",
                ],
            ])
        {
            library_position = Some(LibraryPosition::TopOrBottom);
        }
    }

    const UNDER_CONTROL: &[(&[&[&str]], ZoneOwner)] = &[
        (&[&["under", "your", "control"]], ZoneOwner::You),
        (
            &[
                &["under", "their", "owners'", "control"],
                &["under", "their", "owner's", "control"],
            ],
            ZoneOwner::TheirOwners,
        ),
        (
            &[
                &["under", "their", "controllers'", "control"],
                &["under", "their", "controller's", "control"],
            ],
            ZoneOwner::TheirControllers,
        ),
        (
            &[&["under", "its", "owner's", "control"]],
            ZoneOwner::ItsOwner,
        ),
        (
            &[&["under", "its", "controller's", "control"]],
            ZoneOwner::ItsController,
        ),
        (
            &[&[
                "under",
                "the",
                "control",
                "of",
                "that",
                "creature's",
                "owner",
            ]],
            ZoneOwner::ThatCreatureOwner,
        ),
        (
            &[
                &["under", "that", "player's", "control"],
                &["under", "their", "control"],
            ],
            ZoneOwner::ThatPlayer,
        ),
        (
            &[&["under", "the", "boss", "team's", "control"]],
            ZoneOwner::ChallengeDeck(crate::v2::ir::ChallengeDeckPlayer::Bosses),
        ),
        (
            &[
                &["under", "an", "opponent's", "control"],
                &["under", "that", "opponent's", "control"],
            ],
            ZoneOwner::Opponent,
        ),
        (
            &[&["under", "target", "opponent's", "control"]],
            ZoneOwner::TargetOpponent,
        ),
        (
            &[&["under", "target", "player's", "control"]],
            ZoneOwner::TargetPlayer,
        ),
        (
            &[&["under", "defending", "player's", "control"]],
            ZoneOwner::DefendingPlayer,
        ),
    ];

    // Parse trailing battlefield/exile modifiers in any order
    loop {
        if ts.eat_any_phrase(&[&["and", "tapped"], &["tapped"]]) {
            modifiers.tapped = true;
            continue;
        }
        if ts.eat_any_phrase(&[&["and", "attacking"], &["attacking"]]) {
            modifiers.attacking = true;
            continue;
        }
        if ts.eat_any_phrase(&[&["face", "down"], &["face-down"]]) {
            modifiers.face_down = true;
            continue;
        }
        if ts.eat_any_phrase(&[&["face", "up"], &["face-up"]]) {
            modifiers.face_down = false;
            continue;
        }
        if ts.eat_phrase(&["attached", "to"])
            && let Ok(host) = try_parse(ts, parse_subject_ref)
        {
            modifiers.attached_to = Some(Box::new(host));
            continue;
        }
        if ts.eat_any_phrase(&[&["and", "transformed"], &["transformed"]]) {
            modifiers.transformed = true;
            continue;
        }
        if ts.eat_phrase(&["combined", "into", "one", "creature"]) {
            modifiers.combined_into_one = true;
            continue;
        }
        if ts.eat_phrase(&["as", "shields"]) {
            modifiers.as_shields = true;
            continue;
        }
        if let Some(owner) = eat_phrase_groups(ts, UNDER_CONTROL) {
            under_control = Some(owner);
            continue;
        }
        if ts
            .peek_word()
            .is_some_and(|w| w.eq_ignore_ascii_case("with"))
        {
            let wcp = ts.checkpoint();
            ts.eat_word("with");
            if let Some(cnt) = ts.next_number(true)
                && cnt >= 1
            {
                let _ = ts.eat_word("additional");
                if let Ok(ck) = try_parse(ts, parse_counter_kind)
                    && (ts.eat_word("counter") || ts.eat_word("counters"))
                {
                    let _ = ts.eat_phrase(&["on", "it"]) || ts.eat_phrase(&["on", "them"]);
                    modifiers.with_counter = Some((ck, u16::try_from(cnt).unwrap_or(1)));
                    continue;
                }
            }
            ts.restore(wcp);
        }
        break;
    }

    Ok((
        ZoneDest {
            zone: zref.zone,
            owner: zref.owner,
            library_position,
            library_order: None,
            under_control,
        },
        modifiers,
    ))
}

fn parse_library_order(ts: &mut TokenStream<'_>) -> Option<LibraryOrder> {
    if ts.eat_phrase(&["in", "a", "random", "order"]) || ts.eat_phrase(&["in", "random", "order"]) {
        Some(LibraryOrder::RandomOrder)
    } else if ts.eat_phrase(&["in", "any", "order"]) {
        Some(LibraryOrder::AnyOrder)
    } else {
        None
    }
}

fn has_filter_head(
    flt: &ObjectFilter,
    card_types_seen: &[CardTypeMask],
    saw_subtype: bool,
) -> bool {
    flt.any_permanent
        || flt.any_card
        || flt.any_spell
        || flt.is_ability
        || !card_types_seen.is_empty()
        || saw_subtype
}

fn simple_filter_flag(low: &str) -> Option<FilterFlags> {
    match low {
        "another" | "non-~" => Some(FilterFlags::EXCLUDE_SELF),
        "kicked" => Some(FilterFlags::KICKED),
        "goaded" => Some(FilterFlags::GOADED),
        "suspected" => Some(FilterFlags::SUSPECTED),
        "warped" => Some(FilterFlags::WARPED),
        "suspended" => Some(FilterFlags::SUSPENDED),
        "stickered" => Some(FilterFlags::STICKERED),
        "renowned" => Some(FilterFlags::RENOWNED),
        "adventure" => Some(FilterFlags::HAS_ADVENTURE),
        "modified" => Some(FilterFlags::MODIFIED),
        "transformed" => Some(FilterFlags::TRANSFORMED),
        "equipped" => Some(FilterFlags::EQUIPPED),
        "face-down" => Some(FilterFlags::FACE_DOWN),
        "face-up" => Some(FilterFlags::FACE_UP),
        "commander" | "commanders" => Some(FilterFlags::IS_COMMANDER),
        "noncommander" => Some(FilterFlags::NOT_COMMANDER),
        _ => None,
    }
}

fn forbidden_type_word(low: &str) -> Option<CardTypeMask> {
    match low {
        "nonland" => Some(CardTypeMask::LAND),
        "noncreature" => Some(CardTypeMask::CREATURE),
        "nonartifact" => Some(CardTypeMask::ARTIFACT),
        "nonenchantment" => Some(CardTypeMask::ENCHANTMENT),
        "nonplaneswalker" => Some(CardTypeMask::PLANESWALKER),
        "nonbattle" => Some(CardTypeMask::BATTLE),
        "noninstant" => Some(CardTypeMask::INSTANT),
        "nonsorcery" => Some(CardTypeMask::SORCERY),
        "nonkindred" => Some(CardTypeMask::KINDRED),
        _ => None,
    }
}

fn forbidden_supertype_word(low: &str) -> Option<SupertypeMask> {
    match low {
        "nonbasic" => Some(SupertypeMask::BASIC),
        "nonlegendary" => Some(SupertypeMask::LEGENDARY),
        "nonsnow" => Some(SupertypeMask::SNOW),
        _ => None,
    }
}

fn forbidden_color_word(low: &str) -> Option<ColorMask> {
    match low {
        "nonwhite" => Some(ColorMask::WHITE),
        "nonblue" => Some(ColorMask::BLUE),
        "nonblack" => Some(ColorMask::BLACK),
        "nonred" => Some(ColorMask::RED),
        "nongreen" => Some(ColorMask::GREEN),
        _ => None,
    }
}

fn color_arity_word(low: &str) -> Option<ColorArity> {
    match low {
        "colorless" => Some(ColorArity::Colorless),
        "colored" => Some(ColorArity::Colored),
        "multicolored" => Some(ColorArity::Multicolored),
        "monocolored" => Some(ColorArity::Monocolored),
        _ => None,
    }
}

/// Strictly-typed noun-phrase [`ObjectFilter`] parser with explicit `all_types` (AND) vs
/// `any_types` (OR), typed stat bounds, `"power or toughness"` disjunction, `"differently named"`,
/// controller/owner, multi-zone sources, and relational relative clauses.
pub fn parse_object_filter(ts: &mut TokenStream<'_>) -> PResult<ObjectFilter> {
    parse_object_filter_opts(ts, true)
}

pub(super) fn parse_object_filter_branch(ts: &mut TokenStream<'_>) -> PResult<ObjectFilter> {
    parse_object_filter_opts(ts, false)
}

fn parse_object_filter_opts(
    ts: &mut TokenStream<'_>,
    allow_comma_or: bool,
) -> PResult<ObjectFilter> {
    let start_cp = ts.checkpoint();
    let mut flt = ObjectFilter::default();

    // Optional leading articles / `another` / `other` / `differently named`
    let _ = ts.eat_any_word(&["a", "an", "the"]);
    // Support self-named planeswalker subtype filter (`a ~ planeswalker`)
    {
        let pcp = ts.checkpoint();
        if ts.eat_tilde() && ts.eat_any_word(&["planeswalker", "planeswalkers"]) {
            flt.any_types = flt.any_types.union(CardTypeMask::PLANESWALKER);
            flt.predicates.push(FilterPredicate::NamedSelf);
            parse_filter_post_modifiers(ts, &mut flt)?;
            return Ok(flt);
        }
        ts.restore(pcp);
    }
    if ts.eat_any_phrase(&[&["your", "commanders"], &["your", "commander"]]) {
        flt.any_permanent = true;
        flt.controller = Some(crate::ast::ControllerRelation::You);
        flt.flags = flt.flags.union(FilterFlags::IS_COMMANDER);
        parse_filter_post_modifiers(ts, &mut flt)?;
        return Ok(flt);
    }
    if ts.eat_any_word(&["other", "another"]) {
        flt.flags = flt.flags.union(FilterFlags::EXCLUDE_SELF);
    }
    if ts.eat_phrase(&["differently", "named"]) {
        flt.flags = flt.flags.union(FilterFlags::DIFFERENT_NAMES);
    }

    // Track card types + subtypes per disjunctive branch so mixed type+subtype disjunctions
    // (e.g. `instant, sorcery, and/or Tamiyo planeswalker cards`) never AND-require a branch-local
    // subtype across sibling branches.
    #[derive(Default)]
    struct TypeSubtypeBranch {
        card_types: Vec<CardTypeMask>,
        subtypes: Vec<String>,
        required_supertypes: SupertypeMask,
        forbidden_supertypes: SupertypeMask,
    }
    let mut card_types_seen: Vec<CardTypeMask> = Vec::new();
    let mut saw_subtype = false;
    let mut ts_branches: Vec<TypeSubtypeBranch> = Vec::new();
    let mut cur_branch = TypeSubtypeBranch::default();
    let flush_branch = |branches: &mut Vec<TypeSubtypeBranch>, cur: &mut TypeSubtypeBranch| {
        if !cur.card_types.is_empty()
            || !cur.subtypes.is_empty()
            || !cur.required_supertypes.is_empty()
            || !cur.forbidden_supertypes.is_empty()
        {
            branches.push(std::mem::take(cur));
        }
    };

    let loop_start = ts.pos;
    loop {
        let cp = ts.checkpoint();
        // Handle `non-~` (tokenized as `Word("non")`, `Minus`, `Tilde`, e.g. `non-~ creatures`)
        if ts.eat_word("non") && matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Minus)) && {
            ts.next_tok();
            ts.eat_tilde()
        } {
            flt.flags = flt.flags.union(FilterFlags::EXCLUDE_SELF);
            continue;
        }
        ts.restore(cp);
        // Handle `differently named` anywhere in modifier list
        if ts.eat_phrase(&["differently", "named"]) {
            flt.flags = flt.flags.union(FilterFlags::DIFFERENT_NAMES);
            continue;
        }
        // Handle comma between pre-nominal modifiers like `nonwhite, nonartifact` or `nonartifact, nonred`.
        // NEVER eat a leading comma before any modifier has been parsed, nor once a head noun/type/subtype has been parsed.
        if ts.pos > loop_start && ts.eat_comma() {
            if !has_filter_head(&flt, &card_types_seen, saw_subtype)
                && cur_branch.required_supertypes.is_empty()
                && (ts.peek_word().is_some_and(|w| is_filter_modifier_word(w, ts.vocab))
                    || (ts.peek_word().is_some_and(|w| {
                        w.eq_ignore_ascii_case("or") || w.eq_ignore_ascii_case("and/or")
                    }) && ts.peek_n(1).is_some_and(|t| {
                        matches!(t.kind, TokenKind::Word(nw) if is_filter_modifier_word(nw, ts.vocab))
                    })))
            {
                continue;
            }
            // Allow Oxford comma after a positive supertype in a disjunctive list
            // (e.g. `basic, Sphere, or Locus land`), flushing the supertype into its own branch
            // so it is never AND-merged onto sibling subtype branches.
            if allow_comma_or
                && !has_filter_head(&flt, &card_types_seen, saw_subtype)
                && !cur_branch.required_supertypes.is_empty()
                && (lookup_subtype_at(ts, 0).is_some()
                    || ts.peek_word().is_some_and(|w| {
                        let low = w.to_ascii_lowercase();
                        lookup_supertype(&low).is_some() || lookup_card_type(&low).is_some()
                    })
                    || (ts.peek_word().is_some_and(|w| {
                        w.eq_ignore_ascii_case("or") || w.eq_ignore_ascii_case("and/or")
                    }) && ts.peek_n(1).is_some_and(|t| {
                        matches!(t.kind, TokenKind::Word(nw) if is_filter_modifier_word(nw, ts.vocab))
                    })))
            {
                flush_branch(&mut ts_branches, &mut cur_branch);
                continue;
            }
            // Allow Oxford comma in spell/ability lists (`instant spell, sorcery spell, activated ability, or triggered ability`, `spell, ability, or Attraction visit`)
            if allow_comma_or
                && (flt.any_spell || flt.is_ability)
                && (ts.peek_word().is_some_and(|w| {
                    let low = w.to_ascii_lowercase();
                    matches!(low.as_str(), "activated" | "triggered" | "ability" | "abilities")
                        || (lookup_card_type(&low).is_some()
                            && ts.peek_n(1).is_some_and(|t| {
                                matches!(t.kind, TokenKind::Word(nw) if nw.eq_ignore_ascii_case("spell") || nw.eq_ignore_ascii_case("spells"))
                            }))
                }) || (ts.peek_word().is_some_and(|w| {
                    w.eq_ignore_ascii_case("or") || w.eq_ignore_ascii_case("and/or")
                }) && ts.peek_n(1).is_some_and(|t| {
                    matches!(t.kind, TokenKind::Word(nw) if {
                        let nl = nw.to_ascii_lowercase();
                        matches!(nl.as_str(), "activated" | "triggered" | "ability" | "abilities" | "attraction")
                            || lookup_card_type(&nl).is_some()
                    })
                })))
            {
                flush_branch(&mut ts_branches, &mut cur_branch);
                continue;
            }
            // Allow Oxford comma inside card-type + subtype lists (`artifact, creature, or enchantment`, `artifacts, enchantments, and/or tokens`)
            if allow_comma_or && !card_types_seen.is_empty() {
                let is_and_or = ts
                    .peek_word()
                    .is_some_and(|w| w.eq_ignore_ascii_case("and/or"));
                if ts.peek_word().is_some_and(|w| {
                    w.eq_ignore_ascii_case("or") || w.eq_ignore_ascii_case("and/or")
                }) && ts.peek_n(1).is_some_and(|t| {
                    matches!(t.kind, TokenKind::Word(nw) if {
                        let nl = nw.to_ascii_lowercase();
                        is_filter_modifier_word(nw, ts.vocab)
                            || (!is_and_or && matches!(nl.as_str(), "a" | "an"))
                            || matches!(
                                nl.as_str(),
                                "token"
                                    | "tokens"
                                    | "card"
                                    | "cards"
                                    | "spell"
                                    | "spells"
                                    | "permanent"
                                    | "permanents"
                                    | "ability"
                                    | "abilities"
                                    | "activated"
                                    | "triggered"
                            )
                    })
                }) {
                    flush_branch(&mut ts_branches, &mut cur_branch);
                    continue;
                }
                if ts
                    .peek_word()
                    .is_some_and(|w| w.eq_ignore_ascii_case("and"))
                    && ts.peek_n(1).is_some_and(|t| {
                        matches!(t.kind, TokenKind::Word(nw) if {
                            let nl = nw.to_ascii_lowercase();
                            lookup_color(&nl).is_some()
                                || lookup_card_type(&nl).is_some()
                                || ts.vocab.lookup_subtype(&nl).is_some()
                        })
                    })
                {
                    flush_branch(&mut ts_branches, &mut cur_branch);
                    continue;
                }
                if ts.peek_word().is_some_and(|w| {
                    lookup_card_type(&w.to_ascii_lowercase()).is_some()
                        || ts.vocab.lookup_subtype(&w.to_ascii_lowercase()).is_some()
                }) && matches!(ts.peek_n(1).map(|t| &t.kind), Some(TokenKind::Comma))
                {
                    flush_branch(&mut ts_branches, &mut cur_branch);
                    continue;
                }
            }
            // Allow Oxford comma inside subtype lists (`Elf, Warrior, or Tyvar`, `Knight, Aura, Equipment, or legendary artifact`)
            if allow_comma_or && saw_subtype {
                if ts.peek_word().is_some_and(|w| {
                    w.eq_ignore_ascii_case("or") || w.eq_ignore_ascii_case("and/or")
                }) && ts.peek_n(1).is_some_and(|t| {
                    matches!(t.kind, TokenKind::Word(nw) if {
                        let nl = nw.to_ascii_lowercase();
                        is_filter_modifier_word(nw, ts.vocab)
                            || matches!(
                                nl.as_str(),
                                "token"
                                    | "tokens"
                                    | "card"
                                    | "cards"
                                    | "spell"
                                    | "spells"
                                    | "permanent"
                                    | "permanents"
                            )
                    })
                }) {
                    flush_branch(&mut ts_branches, &mut cur_branch);
                    continue;
                }
                if ts
                    .peek_word()
                    .is_some_and(|w| w.eq_ignore_ascii_case("and"))
                    && ts.peek_n(1).is_some_and(|t| {
                        matches!(t.kind, TokenKind::Word(nw) if {
                            let nl = nw.to_ascii_lowercase();
                            lookup_color(&nl).is_some()
                                || lookup_card_type(&nl).is_some()
                                || ts.vocab.lookup_subtype(&nl).is_some()
                        })
                    })
                {
                    flush_branch(&mut ts_branches, &mut cur_branch);
                    continue;
                }
                if ts
                    .peek_word()
                    .is_some_and(|w| lookup_card_type(&w.to_ascii_lowercase()).is_some())
                    && matches!(
                        ts.peek_n(1).map(|t| &t.kind),
                        Some(TokenKind::Comma)
                            | Some(TokenKind::Word("and"))
                            | Some(TokenKind::Word("or"))
                    )
                {
                    flush_branch(&mut ts_branches, &mut cur_branch);
                    continue;
                }
                if ts
                    .peek_word()
                    .is_some_and(|w| ts.vocab.lookup_subtype(&w.to_ascii_lowercase()).is_some())
                    && matches!(ts.peek_n(1).map(|t| &t.kind), Some(TokenKind::Comma))
                {
                    flush_branch(&mut ts_branches, &mut cur_branch);
                    continue;
                }
            }
            ts.restore(cp);
            break;
        }
        // `<P>/<T>` adjective before noun (`Target 1/1 creature`, `target 2/2 artifact creature`)
        if let Some(TokenKind::BasePt(p, t)) = ts.peek().map(|tok| &tok.kind)
            && !flt.any_permanent
            && !flt.any_card
            && !flt.any_spell
            && card_types_seen.is_empty()
        {
            let (p, t) = (*p, *t);
            ts.next_tok();
            push_stat_bound(
                &mut flt,
                StatKind::Power,
                CompareOp::Eq,
                ValueExpr::Const(p),
            );
            push_stat_bound(
                &mut flt,
                StatKind::Toughness,
                CompareOp::Eq,
                ValueExpr::Const(t),
            );
            continue;
        }
        let Some(word) = ts.peek_word() else {
            break;
        };
        let low = word.to_ascii_lowercase();

        // Conjunctions inside noun phrase (`blue or red`, `artifact or creature`, `spell or ability`, `attacking or blocking`)
        if matches!(low.as_str(), "or" | "and/or") {
            let is_and_or = low == "and/or";
            let next_ok = lookup_subtype_at(ts, 1).is_some()
                || ts.peek_n(1).is_some_and(|t| match t.kind {
                    TokenKind::Word(nw) => {
                        let nl = nw.to_ascii_lowercase();
                        is_filter_modifier_word(nw, ts.vocab)
                            || (!is_and_or && matches!(nl.as_str(), "a" | "an"))
                            || matches!(
                                nl.as_str(),
                                "activated"
                                    | "triggered"
                                    | "ability"
                                    | "abilities"
                                    | "permanent"
                                    | "permanents"
                                    | "card"
                                    | "cards"
                                    | "token"
                                    | "tokens"
                                    | "spell"
                                    | "spells"
                                    | "goaded"
                                    | "suspected"
                                    | "warped"
                                    | "suspended"
                                    | "kicked"
                            )
                    }
                    _ => false,
                });
            if next_ok {
                // Guard against eating `or a <noun> <verb>` where `or` joins two condition clauses
                // (e.g. `you control a land creature or a land entered the battlefield under your control this turn`)!
                let is_verb_tok = |tok: Option<&crate::v2::lexer::Token<'_>>| {
                    tok.is_some_and(|t| {
                        matches!(
                            t.kind,
                            TokenKind::Word(v)
                                if matches!(
                                    v.to_ascii_lowercase().as_str(),
                                    "entered"
                                        | "enters"
                                        | "enter"
                                        | "died"
                                        | "dies"
                                        | "die"
                                        | "left"
                                        | "leaves"
                                        | "was"
                                        | "were"
                                        | "is"
                                        | "are"
                                        | "has"
                                        | "have"
                                        | "attacked"
                                        | "cast"
                                )
                        )
                    })
                };
                let is_cond_clause = matches!(
                    ts.peek_n(1).map(|t| &t.kind),
                    Some(TokenKind::Word(w)) if w.eq_ignore_ascii_case("a") || w.eq_ignore_ascii_case("an")
                ) && (is_verb_tok(ts.peek_n(3))
                    || (ts.peek_n(3).is_some_and(|t| {
                        matches!(t.kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("you"))
                    }) && ts.peek_n(4).is_some_and(|t| {
                        matches!(t.kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("control"))
                    }) && ts.peek_n(5).is_some_and(|t| {
                        matches!(
                            t.kind,
                            TokenKind::Word(w)
                                if matches!(
                                    w.to_ascii_lowercase().as_str(),
                                    "enters" | "enter" | "dies" | "die" | "leaves"
                                )
                        )
                    })));
                if is_cond_clause {
                    break;
                }
                // Do not collapse `<subtype/type> card or [a/an] card with/without/that ...`
                // into a single branch -- doing so would AND the right branch's post-modifiers
                // onto the left branch (e.g. `Assassin card or card with freerunning`).
                let already_has_head = flt.any_card || flt.any_permanent || flt.any_spell;
                if already_has_head {
                    let rhs_off = if matches!(
                        ts.peek_n(1).map(|t| &t.kind),
                        Some(TokenKind::Word(w))
                            if w.eq_ignore_ascii_case("a") || w.eq_ignore_ascii_case("an")
                    ) {
                        2
                    } else {
                        1
                    };
                    let rhs_is_generic_head = matches!(
                        ts.peek_n(rhs_off).map(|t| &t.kind),
                        Some(TokenKind::Word(w))
                            if matches!(
                                w.to_ascii_lowercase().as_str(),
                                "card"
                                    | "cards"
                                    | "permanent"
                                    | "permanents"
                                    | "spell"
                                    | "spells"
                            )
                    );
                    let rhs_has_post_mod = matches!(
                        ts.peek_n(rhs_off + 1).map(|t| &t.kind),
                        Some(TokenKind::Word(w))
                            if matches!(
                                w.to_ascii_lowercase().as_str(),
                                "with" | "without" | "that"
                            )
                    );
                    if rhs_is_generic_head && rhs_has_post_mod {
                        break;
                    }
                }
                ts.next_word();
                let _ = ts.eat_any_word(&["a", "an"]);
                flush_branch(&mut ts_branches, &mut cur_branch);
                continue;
            }
            break;
        }
        if low == "and" {
            // Allow `activated and triggered abilities`
            if flt.is_ability
                && ts.peek_n(1).is_some_and(|t| {
                    matches!(t.kind, TokenKind::Word(nw) if nw.eq_ignore_ascii_case("triggered") || nw.eq_ignore_ascii_case("activated"))
                })
            {
                ts.next_word();
                continue;
            }
            // Allow `spell and ability` / `spells and abilities`
            if flt.any_spell
                && ts.peek_n(1).is_some_and(|t| {
                    matches!(t.kind, TokenKind::Word(nw) if nw.eq_ignore_ascii_case("ability") || nw.eq_ignore_ascii_case("abilities"))
                })
            {
                ts.next_word();
                ts.next_word();
                flt.is_ability = true;
                continue;
            }
            // Only consume `and` inside a noun phrase if immediately followed by a color, card type
            // ("instant and sorcery spells"), or subtype ("Vampires and Zombies"), NOT a verb!
            let next_ok = lookup_subtype_at(ts, 1).is_some()
                || ts.peek_n(1).is_some_and(|t| match t.kind {
                    TokenKind::Word(nw) => {
                        let nl = nw.to_ascii_lowercase();
                        lookup_color(&nl).is_some()
                            || lookup_card_type(&nl).is_some()
                            || ts.vocab.lookup_subtype(&nl).is_some()
                    }
                    _ => false,
                });
            // Guard against `"spells and ..."` or `"enchanted creatures and enchantment creatures"`
            // where `and` joins two distinct noun phrases rather than sharing branch flags/types.
            let already_has_head =
                flt.any_permanent || flt.any_card || flt.any_spell || flt.is_ability;
            let has_scoped_flag_head =
                !cur_branch.card_types.is_empty() && flt.flags.contains(FilterFlags::ENCHANTED);
            if next_ok && !already_has_head && !has_scoped_flag_head {
                ts.next_word();
                flush_branch(&mut ts_branches, &mut cur_branch);
                continue;
            }
            break;
        }

        // Core noun & adjective tokens
        match low.as_str() {
            "other" => {
                // Leave `other than <subj>` for `parse_filter_post_modifiers`!
                if ts.peek_n(1).is_some_and(
                    |t| matches!(t.kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("than")),
                ) {
                    break;
                }
                ts.next_word();
                flt.flags = flt.flags.union(FilterFlags::EXCLUDE_SELF);
            }
            "sea"
                if ts.peek_n(1).is_some_and(|t| {
                    matches!(t.kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("monster") || w.eq_ignore_ascii_case("monsters"))
                }) =>
            {
                ts.next_word();
                ts.next_word();
                const SEA_MONSTERS: [&str; 5] =
                    ["Kraken", "Leviathan", "Octopus", "Serpent", "Whale"];
                for (idx, sub) in SEA_MONSTERS.iter().enumerate() {
                    cur_branch.subtypes.push((*sub).to_owned());
                    if idx + 1 < SEA_MONSTERS.len() {
                        flush_branch(&mut ts_branches, &mut cur_branch);
                    }
                }
                saw_subtype = true;
            }
            "combined" => {
                if has_filter_head(&flt, &card_types_seen, saw_subtype) {
                    break;
                }
                ts.next_word();
                flt.predicates.push(FilterPredicate::IsCombined);
            }
            "silver-bordered" => {
                if has_filter_head(&flt, &card_types_seen, saw_subtype) {
                    break;
                }
                ts.next_word();
                let border = if ts.eat_phrase(&["or", "acorn"]) {
                    crate::v2::ir::CardBorder::SilverOrAcorn
                } else {
                    crate::v2::ir::CardBorder::Silver
                };
                flt.predicates.push(FilterPredicate::HasBorder(border));
            }
            "black-bordered" => {
                if has_filter_head(&flt, &card_types_seen, saw_subtype) {
                    break;
                }
                ts.next_word();
                flt.predicates
                    .push(FilterPredicate::HasBorder(crate::v2::ir::CardBorder::Black));
            }
            "white-bordered" => {
                if has_filter_head(&flt, &card_types_seen, saw_subtype) {
                    break;
                }
                ts.next_word();
                flt.predicates
                    .push(FilterPredicate::HasBorder(crate::v2::ir::CardBorder::White));
            }
            "wordy" => {
                if has_filter_head(&flt, &card_types_seen, saw_subtype) {
                    break;
                }
                ts.next_word();
                flt.predicates.push(FilterPredicate::IsWordy);
            }
            "common" => {
                if has_filter_head(&flt, &card_types_seen, saw_subtype) {
                    break;
                }
                ts.next_word();
                flt.predicates
                    .push(FilterPredicate::HasRarity(vec![crate::v2::ir::CardRarity::Common]));
            }
            "hosted" => {
                if has_filter_head(&flt, &card_types_seen, saw_subtype) {
                    break;
                }
                ts.next_word();
                flt.predicates.push(FilterPredicate::IsHosted);
            }
            "haunted" => {
                if has_filter_head(&flt, &card_types_seen, saw_subtype) {
                    break;
                }
                ts.next_word();
                flt.predicates.push(FilterPredicate::IsHaunted);
            }
            "small" | "medium" | "large" => {
                if has_filter_head(&flt, &card_types_seen, saw_subtype) {
                    break;
                }
                let cat = match low.as_str() {
                    "small" => crate::v2::ir::CreatureSizeCategory::Small,
                    "medium" => crate::v2::ir::CreatureSizeCategory::Medium,
                    _ => crate::v2::ir::CreatureSizeCategory::Large,
                };
                ts.next_word();
                flt.predicates.push(FilterPredicate::CreatureSize(cat));
            }
            "adjacent" => {
                if has_filter_head(&flt, &card_types_seen, saw_subtype) {
                    break;
                }
                // Only consume `adjacent` when followed by a creature noun + `to the left and right of`.
                let adj_cp = ts.checkpoint();
                ts.next_word();
                if ts.eat_any_word(&["creature", "creatures", "permanent", "permanents"])
                    && ts.peek_phrase(&["to", "the", "left", "and", "right", "of"])
                {
                    ts.restore(adj_cp);
                    ts.next_word();
                } else {
                    ts.restore(adj_cp);
                    break;
                }
            }
            "alliterative" => {
                if has_filter_head(&flt, &card_types_seen, saw_subtype) {
                    break;
                }
                ts.next_word();
                flt.predicates.push(FilterPredicate::Alliterative);
            }
            "premium" => {
                if has_filter_head(&flt, &card_types_seen, saw_subtype) {
                    break;
                }
                ts.next_word();
                flt.predicates.push(FilterPredicate::Premium);
            }
            "hot" => {
                if has_filter_head(&flt, &card_types_seen, saw_subtype) {
                    break;
                }
                ts.next_word();
                flt.predicates.push(FilterPredicate::HotArt);
            }
            "exiled" => {
                // Leave post-nominal `cards exiled this way` / `cards exiled with ~` for `parse_filter_post_modifiers`.
                if has_filter_head(&flt, &card_types_seen, saw_subtype) {
                    break;
                }
                ts.next_word();
                flt.predicates.push(FilterPredicate::AffectedByPriorAction(
                    crate::v2::ir::PriorActionKind::ExiledThisWay,
                ));
            }
            "milled" | "discarded" | "sacrificed" | "revealed" | "destroyed" | "returned" => {
                if has_filter_head(&flt, &card_types_seen, saw_subtype) {
                    break;
                }
                let kind = match low.as_str() {
                    "milled" => crate::v2::ir::PriorActionKind::MilledThisWay,
                    "discarded" => crate::v2::ir::PriorActionKind::DiscardedThisWay,
                    "sacrificed" => crate::v2::ir::PriorActionKind::SacrificedThisWay,
                    "revealed" => crate::v2::ir::PriorActionKind::RevealedThisWay,
                    "destroyed" => crate::v2::ir::PriorActionKind::DestroyedThisWay,
                    _ => crate::v2::ir::PriorActionKind::ReturnedThisWay,
                };
                ts.next_word();
                flt.predicates
                    .push(FilterPredicate::AffectedByPriorAction(kind));
            }
            "permanent" | "permanents" | "source" | "sources" => {
                if ts.eat_phrase(&["permanent", "spell"]) || ts.eat_phrase(&["permanent", "spells"])
                {
                    flt.any_spell = true;
                    flt.forbidden_types = flt
                        .forbidden_types
                        .union(CardTypeMask::INSTANT)
                        .union(CardTypeMask::SORCERY);
                } else {
                    let is_source_word = matches!(word, "source" | "sources");
                    ts.next_word();
                    flt.any_permanent = true;
                    if is_source_word {
                        flt.is_source = true;
                    }
                }
            }
            "card" | "cards" => {
                ts.next_word();
                if ts.eat_phrase(&["or", "token"])
                    || ts.eat_phrase(&["or", "tokens"])
                    || ts.eat_phrase(&["and/or", "token"])
                    || ts.eat_phrase(&["and/or", "tokens"])
                {
                    // "a card or token" / "cards or tokens" matches both cards and tokens (e.g. Rest in Peace).
                    flt.any_card = true;
                    flt.any_card_or_token = true;
                    flt.token = None;
                } else {
                    flt.any_card = true;
                }
            }
            "spell" | "spells" => {
                ts.next_word();
                flt.any_spell = true;
                if allow_comma_or
                    && card_types_seen.is_empty()
                    && !saw_subtype
                    && !flt.any_permanent
                    && !flt.is_ability
                    && let Some(disj) = try_parse_spell_or_permanent_disjunction(ts, &flt)
                {
                    return Ok(disj);
                }
            }
            "ability" | "abilities" => {
                ts.next_word();
                flt.is_ability = true;
            }
            "attraction"
                if (flt.any_spell || flt.is_ability)
                    && ts
                        .peek_n(1)
                        .is_some_and(|t| matches!(t.kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("visit") || w.eq_ignore_ascii_case("visits"))) =>
            {
                ts.next_word();
                ts.next_word();
                flt.predicates.push(FilterPredicate::OrAttractionVisit);
            }
            "activated" => {
                ts.next_word();
                flt.is_ability = true;
                flt.is_triggered_ability = false;
            }
            "triggered" => {
                ts.next_word();
                if !flt.is_ability {
                    flt.is_triggered_ability = true;
                }
                flt.is_ability = true;
            }
            "token" | "tokens" => {
                ts.next_word();
                flt.token = Some(true);
            }
            "nontoken" => {
                ts.next_word();
                flt.token = Some(false);
            }
            "tapped" => {
                // Leave `tapped this way`, `tapped to pay ...`, and `tapped this turn to pay ...` for `parse_filter_post_modifiers`!
                if ts.peek_phrase(&["tapped", "this", "way"])
                    || (has_filter_head(&flt, &card_types_seen, saw_subtype)
                        && (ts.peek_phrase(&["tapped", "to", "pay"])
                            || ts.peek_phrase(&["tapped", "this", "turn"])))
                {
                    break;
                }
                ts.next_word();
                flt.tapped = Some(true);
            }
            "untapped" | "nontapped" => {
                ts.next_word();
                flt.tapped = Some(false);
            }
            "attacking" => {
                // Leave post-nominal `attacking <player>` for `parse_filter_post_modifiers`!
                if has_filter_head(&flt, &card_types_seen, saw_subtype) {
                    break;
                }
                ts.next_word();
                flt.combat = Some(if flt.combat == Some(CombatState::Blocking) {
                    CombatState::AttackingOrBlocking
                } else {
                    CombatState::Attacking
                });
            }
            "blocking" => {
                // Leave post-nominal `blocking <subj>` / `blocking or blocked by <subj>` for `parse_filter_post_modifiers`!
                if has_filter_head(&flt, &card_types_seen, saw_subtype) {
                    break;
                }
                ts.next_word();
                flt.combat = Some(if flt.combat == Some(CombatState::Attacking) {
                    CombatState::AttackingOrBlocking
                } else {
                    CombatState::Blocking
                });
            }
            "blocked" => {
                if has_filter_head(&flt, &card_types_seen, saw_subtype) {
                    break;
                }
                ts.next_word();
                flt.combat = Some(CombatState::Blocked);
            }
            "unblocked" => {
                ts.next_word();
                flt.combat = Some(CombatState::Unblocked);
            }
            "last" => {
                let next_is_obj = ts.peek_n(1).is_some_and(|t| {
                    matches!(t.kind, TokenKind::Word(nw) if {
                        let nl = nw.to_ascii_lowercase();
                        is_filter_modifier_word(nw, ts.vocab)
                            || matches!(nl.as_str(), "card" | "cards" | "spell" | "spells" | "permanent" | "permanents")
                    })
                });
                if !has_filter_head(&flt, &card_types_seen, saw_subtype) && next_is_obj {
                    ts.next_word();
                    flt.flags = flt.flags.union(FilterFlags::LKI_PAST_TENSE);
                } else {
                    break;
                }
            }
            "enchanted" => {
                // Leave `a creature enchanted player/opponent controls` for `parse_filter_post_modifiers`!
                if has_filter_head(&flt, &card_types_seen, saw_subtype)
                    && ts.peek_n(1).is_some_and(|t| {
                        matches!(
                            t.kind,
                            TokenKind::Word(w)
                                if w.eq_ignore_ascii_case("player")
                                    || w.eq_ignore_ascii_case("opponent")
                                    || w.eq_ignore_ascii_case("player's")
                                    || w.eq_ignore_ascii_case("opponent's")
                        )
                    })
                {
                    break;
                }
                ts.next_word();
                flt.flags = flt.flags.union(FilterFlags::ENCHANTED);
            }
            "nonlands" => {
                ts.next_word();
                flt.forbidden_types = flt.forbidden_types.union(CardTypeMask::LAND);
                flt.any_permanent = true;
            }
            "nonattacking" => {
                ts.next_word();
                flt.combat = Some(CombatState::NotAttacking);
            }
            "nonblocking" => {
                ts.next_word();
                push_exclude_filter(
                    &mut flt,
                    ObjectFilter {
                        combat: Some(CombatState::Blocking),
                        ..Default::default()
                    },
                );
            }
            "modal" => {
                if has_filter_head(&flt, &card_types_seen, saw_subtype) {
                    break;
                }
                ts.next_word();
                flt.predicates.push(FilterPredicate::Modal);
            }
            "daybound" => {
                if has_filter_head(&flt, &card_types_seen, saw_subtype) {
                    break;
                }
                ts.next_word();
                flt.required_keywords
                    .push(crate::v2::ir::KeywordKind::Daybound);
            }
            "nightbound" => {
                if has_filter_head(&flt, &card_types_seen, saw_subtype) {
                    break;
                }
                ts.next_word();
                flt.required_keywords
                    .push(crate::v2::ir::KeywordKind::Nightbound);
            }
            "double-faced" => {
                ts.next_word();
                flt.predicates.push(FilterPredicate::DoubleFaced);
            }
            "prepared" => {
                if has_filter_head(&flt, &card_types_seen, saw_subtype) {
                    break;
                }
                ts.next_word();
                flt.predicates.push(FilterPredicate::Prepared);
            }
            "foretold" => {
                if has_filter_head(&flt, &card_types_seen, saw_subtype) {
                    break;
                }
                ts.next_word();
                flt.predicates.push(FilterPredicate::Foretold);
            }
            "plotted" => {
                if has_filter_head(&flt, &card_types_seen, saw_subtype) {
                    break;
                }
                ts.next_word();
                flt.predicates.push(FilterPredicate::Plotted);
            }
            "another" => {
                // Leave post-nominal `another player controls` / `another opponent controls` / `another player owns`
                // for `parse_filter_post_modifiers`!
                if has_filter_head(&flt, &card_types_seen, saw_subtype) {
                    break;
                }
                ts.next_word();
                flt.flags = flt.flags.union(FilterFlags::EXCLUDE_SELF);
            }
            "saddled" => {
                ts.next_word();
                flt.predicates.push(FilterPredicate::IsSaddled);
            }
            _ => {
                if let Some(flag) = simple_filter_flag(&low) {
                    ts.next_word();
                    // Disjunctive flag lists (`goaded and/or suspected`) must emit `AnyOf`
                    // rather than unioning both bits into `flt.flags` (which requires all bits).
                    let mut disj_flags = vec![flag];
                    loop {
                        let cp = ts.checkpoint();
                        let _ = ts.eat_comma();
                        if ts.eat_any_word(&["or", "and/or"])
                            && let Some(nw) = ts.peek_word()
                            && let Some(next_flag) = simple_filter_flag(&nw.to_ascii_lowercase())
                        {
                            ts.next_word();
                            disj_flags.push(next_flag);
                            continue;
                        }
                        ts.restore(cp);
                        break;
                    }
                    if disj_flags.len() > 1 {
                        flt.predicates.push(FilterPredicate::AnyOf(
                            disj_flags
                                .into_iter()
                                .map(|f| ObjectFilter {
                                    flags: f,
                                    ..ObjectFilter::default()
                                })
                                .collect(),
                        ));
                    } else {
                        flt.flags = flt.flags.union(flag);
                    }
                } else if let Some(arity) = color_arity_word(&low) {
                    ts.next_word();
                    flt.color_arity = Some(arity);
                } else if let Some(ft) = forbidden_type_word(&low) {
                    ts.next_word();
                    flt.forbidden_types = flt.forbidden_types.union(ft);
                } else if let Some(fs) = forbidden_supertype_word(&low) {
                    ts.next_word();
                    cur_branch.forbidden_supertypes = cur_branch.forbidden_supertypes.union(fs);
                } else if let Some(fc) = forbidden_color_word(&low) {
                    ts.next_word();
                    flt.forbidden_colors = flt.forbidden_colors.union(fc);
                } else if let Some(c) = lookup_color(&low) {
                    ts.next_word();
                    flt.any_colors = flt.any_colors.union(c);
                    // Support comma/or color lists (`red, white, or black creature card`)
                    loop {
                        let ccp = ts.checkpoint();
                        let had_comma = ts.eat_comma();
                        let had_conj = ts.eat_any_word(&["or", "and/or"]);
                        if (had_comma || had_conj)
                            && let Some(nw) = ts.peek_word()
                            && let Some(nc) = lookup_color(&nw.to_ascii_lowercase())
                        {
                            ts.next_word();
                            flt.any_colors = flt.any_colors.union(nc);
                            continue;
                        }
                        ts.restore(ccp);
                        break;
                    }
                } else if let Some(st) = lookup_supertype(&low) {
                    ts.next_word();
                    cur_branch.required_supertypes = cur_branch.required_supertypes.union(st);
                } else if let Some(ct) = lookup_card_type(&low) {
                    ts.next_word();
                    card_types_seen.push(ct);
                    cur_branch.card_types.push(ct);
                } else if let Some(rest) = low.strip_prefix("non-")
                    && let Some(sub) = lookup_non_subtype_at(ts, rest)
                {
                    let (sub, len) = sub;
                    for _ in 0..len {
                        ts.next_word();
                    }
                    flt.forbidden_subtypes.push(sub);
                } else if let Some(sub) = try_eat_subtype(ts) {
                    saw_subtype = true;
                    cur_branch.subtypes.push(sub);
                } else {
                    break;
                }
            }
        }
    }

    flush_branch(&mut ts_branches, &mut cur_branch);

    // Lift a leading supertype shared across a disjunction (`legendary artifact or creature`,
    // `basic Plains or Island`), while keeping standalone supertype branches (`basic, Sphere, or Locus land`)
    // and non-leading branch supertypes (`Knight, Aura, Equipment, or legendary artifact`) branch-local.
    if ts_branches.len() >= 2
        && !ts_branches[0].required_supertypes.is_empty()
        && (!ts_branches[0].card_types.is_empty() || !ts_branches[0].subtypes.is_empty())
        && ts_branches[1..]
            .iter()
            .all(|b| b.required_supertypes.is_empty())
    {
        flt.required_supertypes = flt
            .required_supertypes
            .union(ts_branches[0].required_supertypes);
        ts_branches[0].required_supertypes = SupertypeMask::default();
    }
    if ts_branches.len() >= 2
        && !ts_branches[0].forbidden_supertypes.is_empty()
        && (!ts_branches[0].card_types.is_empty() || !ts_branches[0].subtypes.is_empty())
        && ts_branches[1..]
            .iter()
            .all(|b| b.forbidden_supertypes.is_empty() && b.required_supertypes.is_empty())
    {
        flt.forbidden_supertypes = flt
            .forbidden_supertypes
            .union(ts_branches[0].forbidden_supertypes);
        ts_branches[0].forbidden_supertypes = SupertypeMask::default();
    }

    // Finalize explicit `all_types` (AND) vs `any_types` (OR), keeping mixed type+subtype
    // disjunctions (e.g. `instant, sorcery, and/or Tamiyo planeswalker cards`) scoped to
    // their own `AnyOf` branches rather than AND-requiring branch-local subtypes across all types.
    match ts_branches.as_slice() {
        [] => {}
        [single] => {
            if single.card_types.len() >= 2 {
                for &ct in &single.card_types {
                    flt.all_types = flt.all_types.union(ct);
                }
            } else {
                for &ct in &single.card_types {
                    flt.any_types = flt.any_types.union(ct);
                }
            }
            flt.required_supertypes = flt.required_supertypes.union(single.required_supertypes);
            flt.forbidden_supertypes = flt.forbidden_supertypes.union(single.forbidden_supertypes);
            flt.subtypes.extend(single.subtypes.iter().cloned());
        }
        many => {
            let all_pure_single_types = many.iter().all(|b| {
                b.subtypes.is_empty()
                    && b.required_supertypes.is_empty()
                    && b.forbidden_supertypes.is_empty()
                    && b.card_types.len() <= 1
            });
            let shared_head_subtypes = many.iter().all(|b| {
                b.subtypes.len() == 1
                    && b.required_supertypes.is_empty()
                    && b.forbidden_supertypes.is_empty()
            }) && many[..many.len() - 1]
                .iter()
                .all(|b| b.card_types.is_empty());
            if all_pure_single_types {
                for b in many {
                    for &ct in &b.card_types {
                        flt.any_types = flt.any_types.union(ct);
                    }
                }
            } else if shared_head_subtypes {
                for b in many {
                    flt.subtypes.extend(b.subtypes.iter().cloned());
                }
                if flt.subtypes.len() >= 2 {
                    flt.subtypes_match_any = true;
                }
                if let Some(last) = many.last() {
                    if last.card_types.len() >= 2 {
                        for &ct in &last.card_types {
                            flt.all_types = flt.all_types.union(ct);
                        }
                    } else {
                        for &ct in &last.card_types {
                            flt.any_types = flt.any_types.union(ct);
                        }
                    }
                }
            } else {
                // Propagate trailing shared head card type when earlier branches are pure
                // supertype/subtype modifiers (e.g. `basic, Sphere, or Locus land` ->
                // `AnyOf([Basic Land, Sphere Land, Locus Land])`), without leaking a standalone
                // final card type onto standalone subtype branches (`Knight, Aura, Equipment, or legendary artifact`).
                let shared_head_types: Option<Vec<CardTypeMask>> = many.last().and_then(|last| {
                    let earlier = &many[..many.len() - 1];
                    let earlier_have_no_types = earlier.iter().all(|b| b.card_types.is_empty());
                    let last_has_modifier_head = !last.card_types.is_empty()
                        && (!last.subtypes.is_empty()
                            || earlier.iter().all(|b| b.subtypes.is_empty()));
                    (earlier_have_no_types && last_has_modifier_head)
                        .then(|| last.card_types.clone())
                });
                let branch_filters = ts_branches
                    .into_iter()
                    .map(|b| {
                        let mut bf = ObjectFilter::default();
                        let cts = if b.card_types.is_empty() {
                            shared_head_types.as_deref().unwrap_or(&[])
                        } else {
                            b.card_types.as_slice()
                        };
                        if cts.len() >= 2 {
                            for &ct in cts {
                                bf.all_types = bf.all_types.union(ct);
                            }
                        } else {
                            for &ct in cts {
                                bf.any_types = bf.any_types.union(ct);
                            }
                        }
                        bf.required_supertypes = b.required_supertypes;
                        bf.forbidden_supertypes = b.forbidden_supertypes;
                        bf.subtypes = b.subtypes;
                        bf
                    })
                    .collect();
                flt.predicates.push(FilterPredicate::AnyOf(branch_filters));
            }
        }
    }

    if flt.is_empty() {
        ts.restore(start_cp);
        return Err(ts.err("expected object filter noun phrase"));
    }

    // Parse trailing post-nominal modifiers in any order (controller, owner, zone, stat bounds,
    // counter predicates, keywords, relative clauses).
    parse_filter_post_modifiers(ts, &mut flt)?;

    // Two-branch disjunctive filter where the right side starts a new generic head noun with its
    // own post-modifiers (e.g. `Assassin card or card with freerunning from your graveyard`).
    if allow_comma_or && let Some(disj) = try_parse_generic_head_disjunction(ts, &mut flt) {
        return Ok(disj);
    }

    // Heterogeneous 3+-branch Oxford disjunctive list: `<flt1>, <flt2>[, ...], or <fltN>`
    // (e.g. `artifact, non-Aura enchantment, or land`, `enchantment, tapped artifact, or tapped creature`,
    // `Forest, green enchantment, or green planeswalker`) without flattening branch-specific modifiers.
    if allow_comma_or {
        let ox_cp = ts.checkpoint();
        let mut branches = Vec::new();
        let mut saw_or = false;
        loop {
            let icp = ts.checkpoint();
            if !ts.eat_comma() {
                ts.restore(icp);
                break;
            }
            if ts.eat_word("or") {
                if !branches.is_empty()
                    && let Ok(last_branch) = try_parse(ts, parse_object_filter_branch)
                {
                    branches.push(last_branch);
                    saw_or = true;
                    break;
                }
                ts.restore(icp);
                break;
            }
            if !ts
                .peek_word()
                .is_some_and(|w| w.eq_ignore_ascii_case("and") || w.eq_ignore_ascii_case("and/or"))
                && let Ok(mid_branch) = try_parse(ts, parse_object_filter_branch)
                && matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Comma))
            {
                branches.push(mid_branch);
                continue;
            }
            ts.restore(icp);
            break;
        }
        if saw_or && branches.len() >= 2 {
            let mut outer_flags = FilterFlags::EMPTY;
            if flt.flags.contains(FilterFlags::EXCLUDE_SELF) {
                flt.flags = FilterFlags(flt.flags.0 & !FilterFlags::EXCLUDE_SELF.0);
                outer_flags = outer_flags.union(FilterFlags::EXCLUDE_SELF);
            }
            let mut all_branches = Vec::with_capacity(1 + branches.len());
            all_branches.push(flt);
            all_branches.extend(branches);
            if let Some((last, earlier)) = all_branches.split_last_mut() {
                if let Some(ctrl) = last.controller
                    && earlier.iter().all(|b| b.controller.is_none())
                {
                    for b in earlier.iter_mut() {
                        b.controller = Some(ctrl);
                    }
                }
                if let Some(owner) = last.owner
                    && earlier.iter().all(|b| b.owner.is_none())
                {
                    for b in earlier.iter_mut() {
                        b.owner = Some(owner);
                    }
                }
                if !last.zones.is_empty() && earlier.iter().all(|b| b.zones.is_empty()) {
                    for b in earlier.iter_mut() {
                        b.zones.clone_from(&last.zones);
                    }
                }
            }
            return Ok(ObjectFilter {
                flags: outer_flags,
                predicates: vec![FilterPredicate::AnyOf(all_branches)],
                ..Default::default()
            });
        }
        ts.restore(ox_cp);
    }

    Ok(flt)
}

/// Look up a one-word, two-word (e.g. `Time Lord` / `Time Lords`), plural hyphenated
/// (e.g. `Ring-bearers`), or capitalized plural subtype starting at `offset` tokens ahead of the cursor.
pub(super) fn lookup_subtype_at(ts: &TokenStream<'_>, offset: usize) -> Option<(String, usize)> {
    let TokenKind::Word(w1) = ts.peek_n(offset)?.kind else {
        return None;
    };
    let low1 = w1.to_ascii_lowercase();
    if let Some(TokenKind::Word(w2)) = ts.peek_n(offset + 1).map(|t| &t.kind) {
        let two = format!("{low1} {}", w2.to_ascii_lowercase());
        if let Some(sub) = ts.vocab.lookup_subtype(&two) {
            return Some((sub.to_string(), 2));
        }
    }
    if let Some(sub) = ts.vocab.lookup_subtype(&low1) {
        return Some((sub.to_string(), 1));
    }
    if (low1.contains('-') || w1.chars().next().is_some_and(char::is_uppercase))
        && let Some(stem) = low1.strip_suffix('s')
        && stem.len() >= 3
        && let Some(sub) = ts.vocab.lookup_subtype(stem)
    {
        return Some((sub.to_string(), 1));
    }
    None
}

fn lookup_non_subtype_at(ts: &TokenStream<'_>, rest: &str) -> Option<(String, usize)> {
    if let Some(TokenKind::Word(w2)) = ts.peek_n(1).map(|t| &t.kind) {
        let two = format!("{rest} {}", w2.to_ascii_lowercase());
        if let Some(sub) = ts.vocab.lookup_subtype(&two) {
            return Some((sub.to_string(), 2));
        }
    }
    ts.vocab
        .lookup_subtype(rest)
        .map(|sub| (sub.to_string(), 1))
}

/// Consume a one-word, two-word, or plural hyphenated subtype from `ts`.
pub(super) fn try_eat_subtype(ts: &mut TokenStream<'_>) -> Option<String> {
    let (sub, len) = lookup_subtype_at(ts, 0)?;
    for _ in 0..len {
        ts.next_word();
    }
    Some(sub)
}

fn is_filter_modifier_word(w: &str, vocab: &crate::vocab::Vocabulary) -> bool {
    let low = w.to_ascii_lowercase();
    lookup_color(&low).is_some()
        || lookup_card_type(&low).is_some()
        || lookup_supertype(&low).is_some()
        || vocab.lookup_subtype(&low).is_some()
        || ((low.contains('-') || w.chars().next().is_some_and(char::is_uppercase))
            && low
                .strip_suffix('s')
                .is_some_and(|stem| stem.len() >= 3 && vocab.lookup_subtype(stem).is_some()))
        || low
            .strip_prefix("non-")
            .is_some_and(|rest| vocab.lookup_subtype(rest).is_some())
        || matches!(
            low.as_str(),
            "nonwhite"
                | "nonblue"
                | "nonblack"
                | "nonred"
                | "nongreen"
                | "nonland"
                | "nonlands"
                | "noncreature"
                | "nonartifact"
                | "nonenchantment"
                | "nonplaneswalker"
                | "nonbattle"
                | "noninstant"
                | "nonsorcery"
                | "nonkindred"
                | "combined"
                | "nonbasic"
                | "nonlegendary"
                | "nonsnow"
                | "nontoken"
                | "noncommander"
                | "nonattacking"
                | "nonblocking"
                | "tapped"
                | "untapped"
                | "nontapped"
                | "attacking"
                | "blocking"
                | "blocked"
                | "unblocked"
                | "modified"
                | "transformed"
                | "equipped"
                | "enchanted"
                | "face-down"
                | "face-up"
                | "modal"
                | "double-faced"
                | "prepared"
                | "foretold"
                | "plotted"
                | "colorless"
                | "colored"
                | "multicolored"
                | "monocolored"
        )
}

/// Parse a canonical MTG named choice option label (e.g. `green anchor`, `red waterfall`,
/// `khans`, `dragons`, `self`, `others`) from an explicit allowlist so arbitrary prose fails closed.
pub(crate) fn parse_named_choice_option_words(ts: &mut TokenStream<'_>) -> Option<String> {
    const CANONICAL_NAMED_OPTIONS: &[(&[&str], &str)] = &[
        (&["green", "anchor"], "green anchor"),
        (&["red", "waterfall"], "red waterfall"),
        (&["khans"], "khans"),
        (&["dragons"], "dragons"),
        (&["self"], "self"),
        (&["others"], "others"),
        (&["friends"], "friends"),
        (&["foes"], "foes"),
        (&["friend"], "friend"),
        (&["foe"], "foe"),
        (&["war"], "war"),
        (&["peace"], "peace"),
        (&["abzan"], "abzan"),
        (&["jeskai"], "jeskai"),
        (&["sultai"], "sultai"),
        (&["mardu"], "mardu"),
        (&["temur"], "temur"),
        (&["land"], "land"),
        (&["nonland"], "nonland"),
    ];
    for &(phrase, canonical) in CANONICAL_NAMED_OPTIONS {
        if ts.eat_phrase(phrase) {
            return Some(canonical.to_owned());
        }
    }
    None
}

fn try_parse_ungame_player_ref(ts: &mut TokenStream<'_>) -> Option<PlayerRef> {
    let cp = ts.checkpoint();
    let targeted = if ts.eat_phrase(&["target", "player"]) {
        true
    } else if ts.eat_phrase(&["each", "player"]) {
        false
    } else {
        return None;
    };
    if !ts.eat_phrase(&["in", "an", "un-game"]) {
        ts.restore(cp);
        return None;
    }
    let qualifier = if ts.eat_phrase(&["you", "can", "see", "from", "your", "seat"]) {
        crate::v2::ir::UnGamePlayerQualifier::VisibleFromSeat
    } else if ts.eat_phrase(&["who", "can", "hear", "you"]) {
        crate::v2::ir::UnGamePlayerQualifier::CanHearYou
    } else if ts.eat_phrase(&["who", "high-fives", "you"]) {
        crate::v2::ir::UnGamePlayerQualifier::HighFivedYou
    } else {
        ts.restore(cp);
        return None;
    };
    Some(PlayerRef::UnGamePlayer {
        targeted,
        qualifier,
    })
}

/// Handle `"spell or creature"` / `"spell or artifact"` (where `"spell"` precedes
/// `"or <permanent-type>"` without a trailing `"spell"`) as a true `AnyOf` disjunction
/// rather than merging the permanent type onto the spell filter.
#[inline(never)]
fn try_parse_spell_or_permanent_disjunction(
    ts: &mut TokenStream<'_>,
    flt: &ObjectFilter,
) -> Option<ObjectFilter> {
    if !ts.peek_word().is_some_and(|w| w.eq_ignore_ascii_case("or")) {
        return None;
    }
    let or_cp = ts.checkpoint();
    ts.next_word();
    let _ = ts.eat_any_word(&["a", "an"]);
    let next_is_spell_or_ability = ts.peek_word().is_some_and(|w| {
        let l = w.to_ascii_lowercase();
        matches!(
            l.as_str(),
            "spell" | "spells" | "ability" | "abilities" | "activated" | "triggered"
        )
    });
    if !next_is_spell_or_ability
        && let Ok(rhs) = try_parse(ts, parse_object_filter_branch)
        && !rhs.any_spell
        && !rhs.is_ability
        && (rhs.any_permanent
            || !rhs.any_types.is_empty()
            || !rhs.all_types.is_empty()
            || !rhs.subtypes.is_empty())
        && !ts.peek_word().is_some_and(|w| {
            matches!(
                w.to_ascii_lowercase().as_str(),
                "enter"
                    | "enters"
                    | "die"
                    | "dies"
                    | "leave"
                    | "leaves"
                    | "become"
                    | "becomes"
                    | "attack"
                    | "attacks"
                    | "block"
                    | "blocks"
                    | "deal"
                    | "deals"
                    | "is"
                    | "are"
                    | "cast"
                    | "casts"
                    | "play"
                    | "plays"
                    | "turn"
                    | "turns"
                    | "trigger"
                    | "triggers"
                    | "target"
                    | "targets"
                    | "gain"
                    | "gains"
                    | "lose"
                    | "loses"
                    | "has"
                    | "have"
                    | "would"
            )
        })
    {
        let mut spell_branch = flt.clone();
        let mut rhs_branch = rhs;
        if let Some(ctrl) = rhs_branch.controller
            && spell_branch.controller.is_none()
        {
            spell_branch.controller = Some(ctrl);
        }
        if let Some(owner) = rhs_branch.owner
            && spell_branch.owner.is_none()
        {
            spell_branch.owner = Some(owner);
        }
        let mut outer_preds = Vec::new();
        rhs_branch.predicates.retain(|p| match p {
            FilterPredicate::AmongPriorCards => {
                outer_preds.push(p.clone());
                false
            }
            _ => true,
        });
        outer_preds.push(FilterPredicate::AnyOf(vec![spell_branch, rhs_branch]));
        return Some(ObjectFilter {
            predicates: outer_preds,
            ..Default::default()
        });
    }
    ts.restore(or_cp);
    None
}

/// Two-branch disjunctive filter where the right side starts a new generic head noun with its
/// own post-modifiers (e.g. `Assassin card or card with freerunning from your graveyard`).
#[inline(never)]
fn try_parse_generic_head_disjunction(
    ts: &mut TokenStream<'_>,
    flt: &mut ObjectFilter,
) -> Option<ObjectFilter> {
    if !ts
        .peek_word()
        .is_some_and(|w| w.eq_ignore_ascii_case("or") || w.eq_ignore_ascii_case("and/or"))
    {
        return None;
    }
    let rhs_off = if matches!(
        ts.peek_n(1).map(|t| &t.kind),
        Some(TokenKind::Word(w)) if w.eq_ignore_ascii_case("a") || w.eq_ignore_ascii_case("an")
    ) {
        2
    } else {
        1
    };
    let rhs_is_generic_head = matches!(
        ts.peek_n(rhs_off).map(|t| &t.kind),
        Some(TokenKind::Word(w))
            if matches!(
                w.to_ascii_lowercase().as_str(),
                "card" | "cards" | "permanent" | "permanents" | "spell" | "spells"
            )
    );
    let rhs_has_post_mod = matches!(
        ts.peek_n(rhs_off + 1).map(|t| &t.kind),
        Some(TokenKind::Word(w))
            if matches!(w.to_ascii_lowercase().as_str(), "with" | "without" | "that")
    );
    if !(rhs_is_generic_head && rhs_has_post_mod) {
        return None;
    }
    let or_cp = ts.checkpoint();
    ts.next_word();
    let _ = ts.eat_any_word(&["a", "an"]);
    if let Ok(mut rhs) = try_parse(ts, parse_object_filter_branch) {
        let mut lhs = std::mem::take(flt);
        let mut outer_flags = FilterFlags::EMPTY;
        if lhs.flags.contains(FilterFlags::EXCLUDE_SELF) {
            lhs.flags = FilterFlags(lhs.flags.0 & !FilterFlags::EXCLUDE_SELF.0);
            outer_flags = outer_flags.union(FilterFlags::EXCLUDE_SELF);
        }
        if let Some(ctrl) = rhs.controller
            && lhs.controller.is_none()
        {
            lhs.controller = Some(ctrl);
        }
        if let Some(owner) = rhs.owner
            && lhs.owner.is_none()
        {
            lhs.owner = Some(owner);
        }
        let shared_zones = if !rhs.zones.is_empty() && lhs.zones.is_empty() {
            lhs.zones.clone_from(&rhs.zones);
            rhs.zones.clone()
        } else if lhs.zones == rhs.zones {
            lhs.zones.clone()
        } else {
            Vec::new()
        };
        let mut outer_preds = Vec::new();
        rhs.predicates.retain(|p| match p {
            FilterPredicate::AmongPriorCards => {
                outer_preds.push(p.clone());
                false
            }
            FilterPredicate::AffectedByPriorAction(_)
                if !lhs
                    .predicates
                    .iter()
                    .any(|fp| matches!(fp, FilterPredicate::AffectedByPriorAction(_))) =>
            {
                outer_preds.push(p.clone());
                false
            }
            _ => true,
        });
        outer_preds.push(FilterPredicate::AnyOf(vec![lhs, rhs]));
        return Some(ObjectFilter {
            flags: outer_flags,
            zones: shared_zones,
            predicates: outer_preds,
            ..Default::default()
        });
    }
    ts.restore(or_cp);
    None
}
