//! Extended post-nominal relative clauses, choice qualifiers, exclusions, and
//! stat/characteristic predicates for [`ObjectFilter`].

use crate::ast::{
    CardTypeMask, ColorArity, ColorMask, CombatState, CompareOp, ControllerRelation, StatKind,
};
use crate::v2::ir::{
    AnaphoraRef, FilterFlags, FilterPredicate, ManaSymbol, ObjectFilter, PlayerRef,
    PriorActionKind, SharedProperty, SubjectRef, ValueExpr, ZoneKind,
};
use crate::v2::lexer::TokenKind;
use crate::v2::parser::{PResult, TokenStream, opt, try_parse};
use crate::vocab::lookup_card_type;

use super::post_modifiers::{
    parse_filter_keyword_list, parse_single_stat_kind, parse_stat_comparison,
    try_eat_blocking_combat_relation, try_eat_shares_color_special,
};
use super::{
    eat_phrase_groups, eat_phrase_table, parse_counter_kind, parse_object_filter, parse_player_ref,
    parse_subject_ref, parse_zone_ref, push_exclude_filter, push_shares_property, push_stat_bound,
    try_eat_subtype,
};

fn all_five_colors() -> ColorMask {
    ColorMask::WHITE
        .union(ColorMask::BLUE)
        .union(ColorMask::BLACK)
        .union(ColorMask::RED)
        .union(ColorMask::GREEN)
}

fn color_arity_from_count(n: i32) -> ColorArity {
    if n >= 2 {
        ColorArity::Multicolored
    } else if n == 1 {
        ColorArity::Monocolored
    } else {
        ColorArity::Colorless
    }
}

fn try_parse_min_count_prefix(ts: &mut TokenStream<'_>) -> Option<i32> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["at", "least"])
        && let Some(n) = ts.next_number(false)
        && n >= 1
    {
        return Some(n);
    }
    ts.restore(cp);
    if let Some(n) = ts.next_number(false)
        && n >= 1
        && ts.eat_phrase(&["or", "more"])
    {
        return Some(n);
    }
    ts.restore(cp);
    None
}

fn try_eat_activated_ability_pred(ts: &mut TokenStream<'_>, flt: &mut ObjectFilter) -> bool {
    let cp = ts.checkpoint();
    let _ = ts.eat_any_phrase(&[&["one", "or", "more"], &["an"]]);
    if ts.eat_word("activated") && ts.eat_any_word(&["abilities", "ability"]) {
        let t_cp = ts.checkpoint();
        if ts.eat_word("with")
            && matches!(
                ts.peek().map(|t| &t.kind),
                Some(TokenKind::Mana(ManaSymbol::Tap))
            )
        {
            ts.next_tok();
            if ts.eat_any_phrase(&[
                &["in", "its", "cost"],
                &["in", "their", "cost"],
                &["in", "their", "costs"],
                &["in", "its", "activation", "cost"],
                &["in", "their", "activation", "cost"],
                &["in", "their", "activation", "costs"],
            ]) {
                flt.predicates
                    .push(FilterPredicate::WithTapActivatedAbility);
                return true;
            }
        }
        ts.restore(t_cp);
        let non_mana_only = ts.eat_any_phrase(&[
            &["that", "aren't", "mana", "abilities"],
            &["that", "isn't", "a", "mana", "ability"],
        ]);
        flt.predicates
            .push(FilterPredicate::WithActivatedAbility { non_mana_only });
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_optional_most_votes_tie(ts: &mut TokenStream<'_>) {
    let cp = ts.checkpoint();
    if ts.eat_word("or") {
        let _ = ts.eat_any_word(&["is", "are"]);
        if ts.eat_phrase(&["tied", "for"]) {
            let _ = ts.eat_word("the");
            if ts.eat_phrase(&["most", "votes"]) {
                return;
            }
        }
    }
    ts.restore(cp);
}

fn try_eat_has_most_votes(ts: &mut TokenStream<'_>, flt: &mut ObjectFilter) -> bool {
    if ts.eat_phrase(&["the", "most", "votes"]) {
        eat_optional_most_votes_tie(ts);
        flt.predicates.push(FilterPredicate::HasMostVotes);
        return true;
    }
    false
}

fn try_eat_previously_dealt_damage_by(ts: &mut TokenStream<'_>, flt: &mut ObjectFilter) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["previously", "dealt"]) {
        let combat_only = ts.eat_word("combat");
        if ts.eat_phrase(&["damage", "by"])
            && let Ok(src) = try_parse(ts, parse_subject_ref)
        {
            flt.predicates
                .push(FilterPredicate::PreviouslyDealtDamageBy {
                    source: Box::new(src),
                    combat_only,
                });
            return true;
        }
    }
    ts.restore(cp);
    false
}

fn try_eat_shuffled_this_way(ts: &mut TokenStream<'_>, flt: &mut ObjectFilter) -> bool {
    let cp = ts.checkpoint();
    let _ = ts.eat_any_word(&["you", "they"]);
    if !ts.eat_word("shuffled") {
        ts.restore(cp);
        return false;
    }
    let mut lib_zone = None;
    if ts.eat_word("into") {
        if let Ok(zr) = try_parse(ts, parse_zone_ref)
            && zr.zone == ZoneKind::Library
        {
            lib_zone = Some(zr);
        } else {
            ts.restore(cp);
            return false;
        }
    }
    if ts.eat_phrase(&["this", "way"]) {
        if let Some(zr) = lib_zone {
            flt.zones.push(zr);
        }
        flt.predicates.push(FilterPredicate::AffectedByPriorAction(
            PriorActionKind::ShuffledThisWay,
        ));
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_since_turn_start(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_any_phrase(&[
        &["since", "the", "beginning", "of", "the", "turn"],
        &["since", "the", "beginning", "of", "their", "turn"],
        &["since", "the", "beginning", "of", "your", "turn"],
        &["since", "the", "beginning", "of", "this", "turn"],
    ])
}

fn controller_relation_to_player_ref(ctrl: ControllerRelation) -> PlayerRef {
    match ctrl {
        ControllerRelation::You | ControllerRelation::OwnerYou => PlayerRef::You,
        ControllerRelation::Opponent | ControllerRelation::OwnerOpponent => PlayerRef::AnyOpponent,
        ControllerRelation::Opponents => PlayerRef::EachOpponent,
        ControllerRelation::TargetPlayer => PlayerRef::TargetPlayer,
        ControllerRelation::TargetOpponent => PlayerRef::TargetOpponent,
        ControllerRelation::DefendingPlayer => PlayerRef::DefendingPlayer,
        ControllerRelation::ActivePlayer => PlayerRef::ActivePlayer,
        ControllerRelation::ChosenPlayer => PlayerRef::ChosenPlayer,
        ControllerRelation::NotYou => PlayerRef::EachOtherPlayer,
        ControllerRelation::PlayerToLeft => PlayerRef::PlayerToYourLeft,
        ControllerRelation::PlayerToRight => PlayerRef::PlayerToYourRight,
        ControllerRelation::YourTeam => PlayerRef::EachTeammate,
        ControllerRelation::ItsController => PlayerRef::ItsController,
        ControllerRelation::EnchantedPlayer => PlayerRef::EnchantedPlayer,
        ControllerRelation::ThatPlayer
        | ControllerRelation::OwnerThatPlayer
        | ControllerRelation::ThatPlayerOrPlaneswalkerController
        | ControllerRelation::NextPlayerInDirection => PlayerRef::ThatPlayer,
    }
}

fn try_eat_controlled_continuously(ts: &mut TokenStream<'_>, flt: &mut ObjectFilter) -> bool {
    let cp = ts.checkpoint();
    if let Some(ctrl) = flt.controller
        && flt.flags.contains(FilterFlags::LKI_PAST_TENSE)
        && eat_since_turn_start(ts)
    {
        let player = controller_relation_to_player_ref(ctrl);
        flt.predicates
            .push(FilterPredicate::ControlledContinuouslySinceTurnStart(
                player,
            ));
        return true;
    }
    let contracted_player = if ts.eat_word("you've") {
        Some((PlayerRef::You, ControllerRelation::You))
    } else if ts.eat_word("they've") {
        Some((PlayerRef::ThatPlayer, ControllerRelation::ThatPlayer))
    } else {
        None
    };
    if let Some((player, ctrl)) = contracted_player
        && ts.eat_word("controlled")
    {
        let _ = ts.eat_word("continuously");
        if eat_since_turn_start(ts) {
            if flt.controller.is_none() {
                flt.controller = Some(ctrl);
            }
            flt.predicates
                .push(FilterPredicate::ControlledContinuouslySinceTurnStart(
                    player,
                ));
            return true;
        }
    }
    ts.restore(cp);
    if let Ok(p) = try_parse(ts, parse_player_ref) {
        let negated = ts.eat_any_word(&["hasn't", "haven't", "didn't"]);
        let _ = !negated && ts.eat_any_word(&["has", "have"]);
        let verb_ok = if negated {
            ts.eat_any_word(&["controlled", "control"])
        } else {
            ts.eat_word("controlled")
        };
        if verb_ok {
            let _ = ts.eat_word("continuously");
            if eat_since_turn_start(ts) {
                if flt.controller.is_none() {
                    apply_controller_player_ref(flt, p);
                }
                flt.predicates.push(if negated {
                    FilterPredicate::NotControlledContinuously
                } else {
                    FilterPredicate::ControlledContinuouslySinceTurnStart(p)
                });
                return true;
            }
        }
    }
    ts.restore(cp);
    false
}

fn try_eat_banded_with_self(ts: &mut TokenStream<'_>, flt: &mut ObjectFilter) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["banded", "with"]) && (ts.eat_tilde() || ts.eat_word("it")) {
        flt.predicates.push(FilterPredicate::BandedWithSelf);
        return true;
    }
    ts.restore(cp);
    false
}

fn try_eat_spliced_onto_that_spell(ts: &mut TokenStream<'_>, flt: &mut ObjectFilter) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["spliced", "onto"])
        && (ts.eat_phrase(&["that", "spell"]) || ts.eat_word("it") || ts.eat_tilde())
    {
        flt.predicates.push(FilterPredicate::SplicedOntoThatSpell);
        return true;
    }
    ts.restore(cp);
    false
}

fn try_eat_gained_control_of_this_way(ts: &mut TokenStream<'_>, flt: &mut ObjectFilter) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["gained", "control", "of", "this", "way"]) {
        flt.predicates.push(FilterPredicate::AffectedByPriorAction(
            PriorActionKind::GainedControlThisWay,
        ));
        return true;
    }
    if let Ok(p) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["gained", "control", "of", "this", "way"])
    {
        if flt.controller.is_none() {
            apply_controller_player_ref(flt, p);
        }
        flt.predicates.push(FilterPredicate::AffectedByPriorAction(
            PriorActionKind::GainedControlThisWay,
        ));
        return true;
    }
    ts.restore(cp);
    false
}

fn try_eat_put_into_hand_this_way(ts: &mut TokenStream<'_>, flt: &mut ObjectFilter) -> bool {
    let cp = ts.checkpoint();
    let actor = if ts.eat_word("you") {
        Some(PlayerRef::You)
    } else if ts.eat_any_phrase(&[&["they"], &["that", "player"]]) {
        Some(PlayerRef::ThatPlayer)
    } else {
        None
    };
    if ts.eat_phrase(&["put", "into"])
        && let Ok(zr) = try_parse(ts, parse_zone_ref)
        && zr.zone == ZoneKind::Hand
        && ts.eat_phrase(&["this", "way"])
    {
        flt.zones.push(zr);
        flt.predicates
            .push(FilterPredicate::PutIntoHandThisWay { actor });
        return true;
    }
    ts.restore(cp);
    false
}

fn try_eat_mana_value_other_than_chosen(ts: &mut TokenStream<'_>, flt: &mut ObjectFilter) -> bool {
    let cp = ts.checkpoint();
    let _ = ts.eat_any_word(&["a", "each"]);
    if ts.eat_any_phrase(&[&["mana", "value"], &["mana", "values"]])
        && ts.eat_any_phrase(&[
            &["other", "than", "the", "chosen", "number"],
            &["other", "than", "that", "number"],
        ])
    {
        flt.predicates
            .push(FilterPredicate::ManaValueOtherThanChosen);
        return true;
    }
    ts.restore(cp);
    false
}

fn try_eat_in_commander_color_identity(ts: &mut TokenStream<'_>) -> Option<PlayerRef> {
    eat_phrase_table(
        ts,
        &[
            (
                &["in", "your", "commander's", "color", "identity"],
                PlayerRef::You,
            ),
            (
                &["in", "their", "commander's", "color", "identity"],
                PlayerRef::ThatPlayer,
            ),
            (
                &["in", "that", "player's", "commander's", "color", "identity"],
                PlayerRef::ThatPlayer,
            ),
        ],
    )
}

fn try_eat_already_chosen_for_self(ts: &mut TokenStream<'_>, flt: &mut ObjectFilter) -> bool {
    let cp = ts.checkpoint();
    let negated = ts.eat_word("not");
    if ts.eat_phrase(&["already", "chosen", "for"]) && (ts.eat_tilde() || ts.eat_word("it")) {
        flt.predicates.push(if negated {
            FilterPredicate::NotAlreadyChosen
        } else {
            FilterPredicate::AlreadyChosen
        });
        return true;
    }
    ts.restore(cp);
    false
}

fn try_eat_target_of_spell(ts: &mut TokenStream<'_>, flt: &mut ObjectFilter) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_any_phrase(&[&["it", "targets"], &["that", "spell", "targets"]])
        || (ts.eat_tilde() && ts.eat_word("targets"))
    {
        flt.predicates.push(FilterPredicate::TargetOfSpell);
        return true;
    }
    ts.restore(cp);
    false
}

pub(super) fn try_eat_mana_value_parity(ts: &mut TokenStream<'_>, flt: &mut ObjectFilter) -> bool {
    let cp = ts.checkpoint();
    let _ = ts.eat_word("an");
    let odd = if ts.eat_word("odd") {
        Some(true)
    } else if ts.eat_word("even") {
        Some(false)
    } else {
        None
    };
    if let Some(odd) = odd
        && ts.eat_word("mana")
        && ts.eat_any_word(&["value", "values"])
    {
        flt.predicates
            .push(FilterPredicate::ManaValueParity { odd });
        return true;
    }
    ts.restore(cp);
    false
}

fn try_eat_min_type_or_counter_pred(ts: &mut TokenStream<'_>, flt: &mut ObjectFilter) -> bool {
    let cp = ts.checkpoint();
    if let Some(n) = try_parse_min_count_prefix(ts) {
        if ts.eat_phrase(&["card", "types"]) {
            flt.predicates.push(FilterPredicate::MinCardTypes(
                u8::try_from(n).unwrap_or(u8::MAX),
            ));
            return true;
        }
        if ts.eat_phrase(&["creature", "types"]) {
            flt.predicates.push(FilterPredicate::MinCreatureTypes(
                u8::try_from(n).unwrap_or(u8::MAX),
            ));
            return true;
        }
        let kind = opt(ts, parse_counter_kind);
        if ts.eat_any_word(&["counters", "counter"]) {
            let _ = ts.eat_any_phrase(&[&["on", "it"], &["on", "them"]]);
            flt.predicates.push(FilterPredicate::MinCounters {
                kind,
                count: u16::try_from(n).unwrap_or(u16::MAX),
            });
            return true;
        }
    }
    ts.restore(cp);
    false
}

/// Try to consume one extended post-nominal modifier or relative clause on `flt`.
/// Every speculative branch checkpoints and restores on failure to preserve zero regressions.
pub(super) fn try_parse_extended_post_modifier(
    ts: &mut TokenStream<'_>,
    flt: &mut ObjectFilter,
) -> PResult<bool> {
    // 1. Past-tense LKI controller/owner clauses & additional ownership/control forms
    const PAST_CTRL: &[(&[&[&str]], ControllerRelation)] = &[
        (&[&["you", "controlled"]], ControllerRelation::You),
        (&[&["you", "didn't", "control"]], ControllerRelation::NotYou),
        (
            &[
                &["your", "opponents", "controlled"],
                &["opponents", "controlled"],
            ],
            ControllerRelation::Opponents,
        ),
        (
            &[&["an", "opponent", "controlled"]],
            ControllerRelation::Opponent,
        ),
        (
            &[
                &["that", "player", "controlled"],
                &["that", "opponent", "controlled"],
            ],
            ControllerRelation::ThatPlayer,
        ),
        (
            &[
                &["enchanted", "player", "controlled"],
                &["enchanted", "opponent", "controlled"],
            ],
            ControllerRelation::EnchantedPlayer,
        ),
    ];
    if let Some(ctrl) = eat_phrase_groups(ts, PAST_CTRL) {
        flt.controller = Some(ctrl);
        flt.flags = flt.flags.union(FilterFlags::LKI_PAST_TENSE);
        return Ok(true);
    }
    if ts.eat_phrase(&["your", "opponents", "own"]) {
        flt.owner = Some(ControllerRelation::OwnerOpponent);
        return Ok(true);
    }
    const PAST_OWNER: &[(&[&[&str]], ControllerRelation)] = &[
        (&[&["you", "owned"]], ControllerRelation::OwnerYou),
        (
            &[&["they", "owned"], &["that", "player", "owned"]],
            ControllerRelation::OwnerThatPlayer,
        ),
        (
            &[
                &["enchanted", "player", "owned"],
                &["enchanted", "opponent", "owned"],
            ],
            ControllerRelation::EnchantedPlayer,
        ),
    ];
    if let Some(owner) = eat_phrase_groups(ts, PAST_OWNER) {
        flt.owner = Some(owner);
        flt.flags = flt.flags.union(FilterFlags::LKI_PAST_TENSE);
        return Ok(true);
    }
    if ts.eat_phrase(&["or", "control"]) && flt.owner == Some(ControllerRelation::OwnerYou) {
        flt.controller = Some(ControllerRelation::You);
        return Ok(true);
    }
    if ts.eat_phrase(&["and", "control"]) && flt.owner == Some(ControllerRelation::OwnerYou) {
        flt.controller = Some(ControllerRelation::You);
        flt.predicates
            .push(FilterPredicate::OwnedAndControlledByYou);
        return Ok(true);
    }
    {
        let dcp = ts.checkpoint();
        if ts.eat_phrase(&["you", "drafted"])
            && ts.eat_word("that")
            && ts.eat_any_word(&["isn't", "aren't"])
            && ts.eat_phrase(&["in", "your", "deck"])
        {
            flt.predicates.push(FilterPredicate::DraftedNotInDeck);
            return Ok(true);
        }
        ts.restore(dcp);
    }
    const CTRL_REL_1: &[(&[&[&str]], ControllerRelation)] = &[
        (
            &[&[
                "that",
                "opponent",
                "or",
                "that",
                "planeswalker's",
                "controller",
                "controls",
            ]],
            ControllerRelation::ThatPlayerOrPlaneswalkerController,
        ),
        (
            &[&["that", "player", "casts"], &["they", "cast"]],
            ControllerRelation::ThatPlayer,
        ),
        (
            &[
                &["enchanted", "player", "casts"],
                &["enchanted", "opponent", "casts"],
                &["enchanted", "player", "plays"],
                &["played", "by", "enchanted", "player"],
                &["played", "by", "enchanted", "opponent"],
            ],
            ControllerRelation::EnchantedPlayer,
        ),
        (
            &[&["a", "player", "casts"]],
            ControllerRelation::ActivePlayer,
        ),
        (&[&["you", "already", "control"]], ControllerRelation::You),
    ];
    if ts.eat_phrase(&["players", "cast"]) {
        // Any player's cast spells: leave `flt.controller = None` (distinct from ActivePlayer).
        return Ok(true);
    }
    if let Some(ctrl) = eat_phrase_groups(ts, CTRL_REL_1) {
        flt.controller = Some(ctrl);
        return Ok(true);
    }
    if ts.eat_phrase(&["you", "neither", "own", "nor", "control"]) {
        flt.controller = Some(ControllerRelation::NotYou);
        flt.owner = Some(ControllerRelation::NotYou);
        return Ok(true);
    }
    if ts.eat_any_phrase(&[
        &["they", "don't", "control"],
        &["that", "player", "doesn't", "control"],
    ]) {
        flt.controller = Some(ControllerRelation::NotYou);
        return Ok(true);
    }
    if ts.eat_any_phrase(&[
        &["they", "don't", "own"],
        &["that", "player", "doesn't", "own"],
    ]) {
        flt.owner = Some(ControllerRelation::NotYou);
        return Ok(true);
    }
    const CTRL_REL_2: &[(&[&[&str]], ControllerRelation)] = &[
        (
            &[
                &["they", "protect"],
                &["that", "player", "protects"],
                &["an", "opponent", "protects"],
                &["your", "opponents", "protect"],
            ],
            ControllerRelation::Opponent,
        ),
        (&[&["you", "protect"]], ControllerRelation::You),
        (
            &[
                &["that", "one", "of", "your", "opponents", "controls"],
                &["each", "opponent", "controls"],
                &["the", "other", "controls"],
            ],
            ControllerRelation::Opponent,
        ),
        (
            &[
                &["a", "player", "controls"],
                &["each", "player", "controls"],
                &["the", "monarch", "controls"],
                &["that", "creature's", "controller", "controls"],
                &["that", "permanent's", "controller", "controls"],
            ],
            ControllerRelation::ThatPlayer,
        ),
        (
            &[
                &["the", "opponent", "to", "your", "left", "controls"],
                &["the", "player", "to", "your", "left", "controls"],
            ],
            ControllerRelation::PlayerToLeft,
        ),
        (
            &[
                &["the", "opponent", "to", "your", "right", "controls"],
                &["the", "player", "to", "your", "right", "controls"],
            ],
            ControllerRelation::PlayerToRight,
        ),
    ];
    if let Some(ctrl) = eat_phrase_groups(ts, CTRL_REL_2) {
        flt.controller = Some(ctrl);
        return Ok(true);
    }
    if ts.eat_any_phrase(&[
        &["that", "player", "has", "drawn", "this", "turn"],
        &["they", "drew", "this", "turn"],
        &["that", "player", "drew", "this", "turn"],
    ]) {
        if flt.owner.is_none() {
            flt.owner = Some(ControllerRelation::OwnerThatPlayer);
        }
        flt.predicates.push(FilterPredicate::DrawnThisTurn);
        return Ok(true);
    }
    if ts.eat_any_phrase(&[
        &["an", "opponent", "has", "drawn", "this", "turn"],
        &["an", "opponent", "drew", "this", "turn"],
    ]) {
        if flt.owner.is_none() {
            flt.owner = Some(ControllerRelation::OwnerOpponent);
        }
        flt.predicates.push(FilterPredicate::DrawnThisTurn);
        return Ok(true);
    }
    // Reduced relative clause: `(you | they | that player | your opponent | an opponent | that opponent) chose`
    const PLAYER_CHOSE: &[(&[&str], PlayerRef)] = &[
        (&["your", "opponent", "chose"], PlayerRef::AnyOpponent),
        (&["an", "opponent", "chose"], PlayerRef::AnyOpponent),
        (&["that", "opponent", "chose"], PlayerRef::ThatPlayer),
        (&["that", "player", "chose"], PlayerRef::ThatPlayer),
        (&["they", "chose"], PlayerRef::ThatPlayer),
        (&["you", "chose"], PlayerRef::You),
    ];
    if let Some(chooser) = eat_phrase_table(ts, PLAYER_CHOSE) {
        flt.predicates.push(FilterPredicate::AffectedByPriorAction(
            PriorActionKind::ChosenThisWay,
        ));
        flt.predicates
            .push(FilterPredicate::OfChosenPlayer(chooser));
        return Ok(true);
    }
    if ts.eat_any_phrase(&[
        &["they", "discarded", "this", "way"],
        &["you", "discarded", "this", "way"],
    ]) {
        flt.predicates.push(FilterPredicate::AffectedByPriorAction(
            PriorActionKind::DiscardedThisWay,
        ));
        return Ok(true);
    }
    if ts.eat_phrase(&["revealed", "by", "the", "other", "player"]) {
        flt.predicates
            .push(FilterPredicate::RevealedBy(PlayerRef::OtherChosenPlayer));
        return Ok(true);
    }
    if ts.eat_any_phrase(&[
        &["they", "revealed", "this", "way"],
        &["you", "revealed", "this", "way"],
        &["they", "revealed"],
        &["you", "revealed"],
        &["revealed", "by", "an", "opponent"],
    ]) {
        flt.predicates.push(FilterPredicate::AffectedByPriorAction(
            PriorActionKind::RevealedThisWay,
        ));
        return Ok(true);
    }
    if ts.eat_phrase(&["they", "exiled", "with"]) && (ts.eat_tilde() || ts.eat_word("it")) {
        if ts.eat_phrase(&["this", "turn"]) {
            flt.flags = flt.flags.union(FilterFlags::ENTERED_THIS_TURN);
        }
        flt.flags = flt.flags.union(FilterFlags::EXILED_WITH_SELF);
        return Ok(true);
    }
    if ts.eat_phrase(&["they", "exiled"]) {
        flt.predicates.push(FilterPredicate::AffectedByPriorAction(
            PriorActionKind::ExiledThisWay,
        ));
        flt.flags = flt.flags.union(FilterFlags::EXILED_BY_ACTING_PLAYER);
        return Ok(true);
    }
    const CTRL_BY_PHRASES: &[(&[&[&str]], ControllerRelation)] = &[
        (
            &[&[
                "controlled",
                "by",
                "the",
                "next",
                "player",
                "in",
                "the",
                "chosen",
                "direction",
            ]],
            ControllerRelation::NextPlayerInDirection,
        ),
        (
            &[
                &["controlled", "by", "the", "player", "to", "their", "right"],
                &["controlled", "by", "the", "player", "to", "your", "right"],
            ],
            ControllerRelation::PlayerToRight,
        ),
        (
            &[
                &["controlled", "by", "the", "player", "to", "their", "left"],
                &["controlled", "by", "the", "player", "to", "your", "left"],
            ],
            ControllerRelation::PlayerToLeft,
        ),
        (
            &[&[
                "controlled",
                "by",
                "that",
                "player",
                "or",
                "by",
                "that",
                "planeswalker's",
                "controller",
            ]],
            ControllerRelation::ThatPlayerOrPlaneswalkerController,
        ),
    ];
    if let Some(ctrl) = eat_phrase_groups(ts, CTRL_BY_PHRASES) {
        flt.controller = Some(ctrl);
        return Ok(true);
    }
    {
        let ccp = ts.checkpoint();
        if ts.eat_phrase(&["controlled", "by"]) {
            if ts.eat_phrase(&["opponents", "who"])
                && let Ok(cond) = try_parse(ts, super::subject::parse_extended_player_who_condition)
            {
                flt.controller = Some(ControllerRelation::Opponents);
                flt.predicates
                    .push(FilterPredicate::ControlledByPlayerMatching(Box::new(cond)));
                return Ok(true);
            }
            ts.restore(ccp);
        }
        if ts.eat_phrase(&["controlled", "by"])
            && let Ok(p) = try_parse(ts, parse_player_ref)
        {
            let is_opp = matches!(
                p,
                PlayerRef::AnyOpponent
                    | PlayerRef::EachOpponent
                    | PlayerRef::EachOtherOpponent
                    | PlayerRef::TargetOpponent
                    | PlayerRef::AnotherOpponent
            );
            if ts.eat_word("who") {
                if let Ok(cond) = try_parse(ts, super::subject::parse_extended_player_who_condition)
                {
                    if is_opp {
                        apply_controller_player_ref(flt, p);
                    } else {
                        flt.predicates
                            .push(FilterPredicate::ControlledByPlayerRef(p));
                    }
                    flt.predicates
                        .push(FilterPredicate::ControlledByPlayerMatching(Box::new(cond)));
                    return Ok(true);
                }
            } else if ts.eat_phrase(&["dealt", "combat", "damage", "by"])
                && let Some(pred) = super::subject::try_eat_dealt_combat_damage_by_count_tail(ts)
            {
                if is_opp {
                    apply_controller_player_ref(flt, p);
                } else {
                    flt.predicates
                        .push(FilterPredicate::ControlledByPlayerRef(p));
                }
                let cond = crate::v2::ir::ConditionExpr::SubjectMatches {
                    subject: Box::new(SubjectRef::Player(PlayerRef::ThatPlayer)),
                    filter: Box::new(ObjectFilter {
                        predicates: vec![pred],
                        ..Default::default()
                    }),
                };
                flt.predicates
                    .push(FilterPredicate::ControlledByPlayerMatching(Box::new(cond)));
                return Ok(true);
            } else if let Some(cond) = super::subject::try_eat_attacking_player_cond(ts) {
                if is_opp {
                    apply_controller_player_ref(flt, p);
                } else {
                    flt.predicates
                        .push(FilterPredicate::ControlledByPlayerRef(p));
                }
                flt.predicates
                    .push(FilterPredicate::ControlledByPlayerMatching(Box::new(cond)));
                return Ok(true);
            } else {
                apply_controller_player_ref(flt, p);
                return Ok(true);
            }
        }
        ts.restore(ccp);
        if ts.eat_phrase(&["owned", "by"])
            && let Ok(p) = try_parse(ts, parse_player_ref)
        {
            flt.owner = Some(player_ref_to_owner(p));
            return Ok(true);
        }
        ts.restore(ccp);
        if ts.eat_tilde() && ts.eat_word("haunts") {
            flt.predicates.push(FilterPredicate::AttachedTo(Box::new(
                SubjectRef::SelfObject,
            )));
            return Ok(true);
        }
        ts.restore(ccp);
    }

    // 2. Choice and category qualifiers
    if ts.eat_any_phrase(&[
        &["of", "the", "chosen", "color", "and", "type"],
        &["of", "the", "chosen", "color", "and", "creature", "type"],
    ]) {
        flt.predicates.push(FilterPredicate::OfChosenColor);
        flt.predicates.push(FilterPredicate::OfChosenCreatureType);
        return Ok(true);
    }
    if ts.eat_any_phrase(&[
        &["of", "the", "color", "of", "your", "choice"],
        &["of", "the", "last", "chosen", "color"],
    ]) {
        flt.predicates.push(FilterPredicate::OfChosenColor);
        return Ok(true);
    }
    if ts.eat_phrase(&["of", "the", "chosen", "kind"]) {
        flt.predicates.push(FilterPredicate::OfChosenCreatureType);
        return Ok(true);
    }
    if ts.eat_any_phrase(&[
        &["of", "the", "other", "type"],
        &["of", "a", "type", "chosen", "this", "way"],
    ]) {
        flt.predicates.push(FilterPredicate::OfChosenCreatureType);
        return Ok(true);
    }
    // `of each of the sacrificed creature's colors` / `of each of that creature's colors`
    {
        let ccp = ts.checkpoint();
        const POSS_COLOR_REFS: &[(&[&str], AnaphoraRef)] = &[
            (
                &["the", "sacrificed", "creature's"],
                AnaphoraRef::SacrificedObject,
            ),
            (
                &["the", "sacrificed", "permanent's"],
                AnaphoraRef::SacrificedObject,
            ),
            (&["that", "creature's"], AnaphoraRef::ThatCreature),
            (&["that", "permanent's"], AnaphoraRef::ThatPermanent),
            (&["its"], AnaphoraRef::It),
        ];
        if ts.eat_phrase(&["of", "each", "of"])
            && let Some(anaph) = eat_phrase_table(ts, POSS_COLOR_REFS)
            && ts.eat_any_word(&["colors", "color"])
        {
            push_shares_property(
                flt,
                SharedProperty::Color,
                SubjectRef::Anaphora(anaph),
                false,
            );
            return Ok(true);
        }
        ts.restore(ccp);
    }

    // 3. Prior-action / craft / pile / created / zone participles
    const EXT_PRIOR_ACTION: &[(&[&[&str]], PriorActionKind)] = &[
        (&[&["chosen", "this", "way"]], PriorActionKind::ThatMany),
        (
            &[
                &["returned", "to", "your", "hand", "this", "way"],
                &["returned", "to", "its", "owner's", "hand", "this", "way"],
                &["returned", "to", "their", "owners'", "hands", "this", "way"],
                &["put", "onto", "the", "battlefield", "this", "way"],
            ],
            PriorActionKind::ReturnedThisWay,
        ),
        (
            &[
                &["sacrificed", "as", "it", "entered"],
                &["devoured", "this", "way"],
            ],
            PriorActionKind::SacrificedThisWay,
        ),
        (
            &[&["cast", "before", "that", "spell", "this", "turn"]],
            PriorActionKind::CastThisWay,
        ),
    ];
    if let Some(kind) = eat_phrase_groups(ts, EXT_PRIOR_ACTION) {
        flt.predicates
            .push(FilterPredicate::AffectedByPriorAction(kind));
        return Ok(true);
    }
    {
        let cf_cp = ts.checkpoint();
        if ts.eat_phrase(&["cast", "from"])
            && let Ok(zr) = try_parse(ts, parse_zone_ref)
        {
            flt.zones.push(zr);
            return Ok(true);
        }
        ts.restore(cf_cp);
    }
    if ts.eat_phrase(&["dealt", "damage", "this", "turn"]) {
        flt.flags = flt.flags.union(FilterFlags::DEALT_DAMAGE_THIS_TURN);
        return Ok(true);
    }
    if try_eat_previously_dealt_damage_by(ts, flt) {
        return Ok(true);
    }
    if try_eat_controlled_continuously(ts, flt) {
        return Ok(true);
    }
    if ts.eat_phrase(&["phased", "out", "this", "way"]) {
        flt.predicates.push(FilterPredicate::AffectedByPriorAction(
            PriorActionKind::PhasedOutThisWay,
        ));
        return Ok(true);
    }
    if try_eat_gained_control_of_this_way(ts, flt)
        || try_eat_put_into_hand_this_way(ts, flt)
        || try_eat_banded_with_self(ts, flt)
    {
        return Ok(true);
    }
    if try_eat_shuffled_this_way(ts, flt) {
        return Ok(true);
    }
    if ts.eat_phrase(&["activated", "this", "turn"]) {
        flt.predicates.push(FilterPredicate::ActivatedThisTurn);
        return Ok(true);
    }
    {
        let pcp = ts.checkpoint();
        if ts.eat_phrase(&["put", "onto", "the", "battlefield", "with"])
            && (ts.eat_tilde() || ts.eat_word("it"))
        {
            flt.predicates
                .push(FilterPredicate::PutOntoBattlefieldWithSelf);
            return Ok(true);
        }
        ts.restore(pcp);
    }
    if try_eat_already_chosen_for_self(ts, flt) {
        return Ok(true);
    }
    if try_eat_mana_value_other_than_chosen(ts, flt) {
        return Ok(true);
    }
    {
        let bb_cp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["blocking", "or", "being", "blocked", "by"],
            &["blocking", "or", "blocked", "by"],
            &["being", "blocked", "by", "or", "blocking"],
            &["blocked", "by", "or", "blocking"],
        ]) && ts.eat_tilde()
        {
            flt.combat = Some(CombatState::BlockingOrBlockedBySelf);
            return Ok(true);
        }
        ts.restore(bb_cp);
    }
    if (flt.any_card
        || flt.any_permanent
        || !flt.any_types.is_empty()
        || !flt.all_types.is_empty()
        || !flt.subtypes.is_empty())
        && ts.eat_phrase(&["in", "it"])
    {
        flt.predicates.push(FilterPredicate::AmongPriorCards);
        return Ok(true);
    }
    {
        let top_cp = ts.checkpoint();
        if ts.eat_phrase(&["from", "the", "top", "of"])
            && let Ok(zr) = try_parse(ts, parse_zone_ref)
        {
            flt.zones.push(zr);
            return Ok(true);
        }
        ts.restore(top_cp);
    }
    // `from among <object_filter>`
    {
        let fa_cp = ts.checkpoint();
        if ts.eat_phrase(&["from", "among"])
            && !ts.peek_phrase(&["the", "cards"])
            && !ts.peek_phrase(&["cards", "revealed"])
            && !ts.peek_phrase(&["cards", "exiled"])
            && !ts.peek_phrase(&["cards", "you", "exiled"])
            && !ts.peek_phrase(&["cards", "you", "own", "outside", "the", "game"])
            && !ts.peek_phrase(&["cards", "outside", "the", "game"])
            && !ts.peek_phrase(&["them"])
            && let Ok(src_flt) = try_parse(ts, parse_object_filter)
        {
            let has_uncopied = !src_flt.all_types.is_empty()
                || !src_flt.any_types.is_empty()
                || !src_flt.subtypes.is_empty()
                || !src_flt.forbidden_subtypes.is_empty()
                || !src_flt.required_supertypes.is_empty()
                || !src_flt.forbidden_supertypes.is_empty()
                || !src_flt.any_colors.is_empty()
                || !src_flt.forbidden_colors.is_empty()
                || src_flt.color_arity.is_some()
                || !src_flt.stat_bounds.is_empty()
                || src_flt.tapped.is_some()
                || src_flt.token.is_some()
                || src_flt.combat.is_some()
                || !src_flt.required_keywords.is_empty()
                || !src_flt.forbidden_keywords.is_empty()
                || (src_flt.any_permanent && (flt.any_card || flt.any_spell || flt.is_ability))
                || src_flt.any_card
                || src_flt.any_spell
                || src_flt.is_ability
                || (src_flt.controller.is_some()
                    && flt.controller.is_some()
                    && flt.controller != src_flt.controller)
                || (src_flt.owner.is_some() && flt.owner.is_some() && flt.owner != src_flt.owner);
            let is_permanent_pool = !has_uncopied && src_flt.any_permanent;
            if has_uncopied {
                flt.predicates.push(FilterPredicate::AnyOf(vec![src_flt]));
            } else {
                flt.zones.extend(src_flt.zones);
                flt.flags = flt.flags.union(src_flt.flags);
                flt.forbidden_types = flt.forbidden_types.union(src_flt.forbidden_types);
                if flt.controller.is_none() {
                    flt.controller = src_flt.controller;
                }
                if flt.owner.is_none() {
                    flt.owner = src_flt.owner;
                }
                flt.predicates.extend(src_flt.predicates);
            }
            if !is_permanent_pool {
                flt.predicates.push(FilterPredicate::AmongPriorCards);
            }
            return Ok(true);
        }
        ts.restore(fa_cp);
    }
    if ts.eat_any_phrase(&[
        &["in", "the", "pile", "of", "that", "player's", "choice"],
        &["in", "the", "pile", "of", "an", "opponent's", "choice"],
    ]) {
        flt.predicates.push(FilterPredicate::InChosenPile);
        return Ok(true);
    }
    if ts.eat_phrase(&["created", "with"]) && (ts.eat_tilde() || ts.eat_word("it")) {
        flt.predicates.push(FilterPredicate::AffectedByPriorAction(
            PriorActionKind::CreatedThisWay,
        ));
        return Ok(true);
    }
    {
        let ccp = ts.checkpoint();
        if ts.eat_phrase(&["used", "to", "craft"]) && (ts.eat_tilde() || ts.eat_word("it")) {
            flt.predicates.push(FilterPredicate::UsedToCraft);
            return Ok(true);
        }
        ts.restore(ccp);
    }
    {
        let cr_cp = ts.checkpoint();
        if ts.eat_phrase(&["crewed", "by"])
            && let Ok(subj) = try_parse(ts, parse_subject_ref)
        {
            let _ = ts.eat_phrase(&["this", "turn"]);
            flt.predicates
                .push(FilterPredicate::CrewedBy(Box::new(subj)));
            return Ok(true);
        }
        ts.restore(cr_cp);
    }
    if ts.eat_any_phrase(&[
        &["turned", "face", "up", "this", "turn"],
        &["turned", "face-up", "this", "turn"],
    ]) {
        flt.predicates
            .push(FilterPredicate::WasTurnedFaceUpThisTurn);
        return Ok(true);
    }
    if ts.eat_phrase(&["cast", "this", "turn"]) {
        flt.predicates.push(FilterPredicate::CastThisTurn);
        return Ok(true);
    }
    if ts.eat_phrase(&["milled", "this", "turn"]) {
        flt.predicates.push(FilterPredicate::MilledThisTurn);
        return Ok(true);
    }
    if try_eat_spliced_onto_that_spell(ts, flt) {
        return Ok(true);
    }
    if ts.eat_phrase(&["exiled", "by", "an", "ability", "you", "controlled"]) {
        flt.predicates
            .push(FilterPredicate::ExiledBySourceYouControlled {
                include_spells: false,
            });
        return Ok(true);
    }
    if ts.eat_phrase(&[
        "exiled",
        "by",
        "a",
        "spell",
        "or",
        "ability",
        "you",
        "controlled",
    ]) {
        flt.predicates
            .push(FilterPredicate::ExiledBySourceYouControlled {
                include_spells: true,
            });
        return Ok(true);
    }
    if ts.eat_any_phrase(&[
        &["in", "the", "chosen", "piles"],
        &["in", "the", "chosen", "pile"],
    ]) {
        flt.predicates.push(FilterPredicate::InChosenPile);
        return Ok(true);
    }
    if ts.eat_any_phrase(&[
        &["in", "the", "other", "piles"],
        &["in", "the", "other", "pile"],
    ]) {
        push_exclude_filter(
            flt,
            ObjectFilter {
                predicates: vec![FilterPredicate::InChosenPile],
                ..Default::default()
            },
        );
        return Ok(true);
    }
    // `among <object_filter>` domain scoping for `with different names/powers among <flt>`
    if flt.flags.contains(FilterFlags::DIFFERENT_NAMES)
        || flt.flags.contains(FilterFlags::DIFFERENT_POWERS)
    {
        let acp = ts.checkpoint();
        if ts.eat_word("among")
            && let Ok(scope) = try_parse(ts, parse_object_filter)
        {
            flt.predicates.push(FilterPredicate::AnyOf(vec![scope]));
            return Ok(true);
        }
        ts.restore(acp);
    }

    // 4. `[,] except [for] <subject/filter>` (strictly guarded against CopyException and CantBeBlockedExceptBy)
    {
        let ecp = ts.checkpoint();
        let had_comma = ts.eat_comma();
        if ts.eat_word("except") {
            let had_for = ts.eat_word("for");
            if had_for {
                if ts.eat_tilde() {
                    flt.flags = flt.flags.union(FilterFlags::EXCLUDE_SELF);
                    return Ok(true);
                }
                if let Ok(excl) = try_parse(ts, parse_object_filter) {
                    push_exclude_filter(flt, excl);
                    return Ok(true);
                }
                if let Ok(excl_subj) = try_parse(ts, parse_subject_ref) {
                    flt.predicates
                        .push(FilterPredicate::Exclude(Box::new(excl_subj)));
                    return Ok(true);
                }
            } else if !had_comma {
                if ts.eat_phrase(&["those", "that"]) {
                    let mut ex_flt = ObjectFilter::default();
                    if try_parse_that_relative(ts, &mut ex_flt)? {
                        push_exclude_filter(flt, ex_flt);
                        return Ok(true);
                    }
                }
                let blocked_starter = ts.peek_word().is_some_and(|w| {
                    matches!(
                        w.to_ascii_lowercase().as_str(),
                        "it" | "it's"
                            | "its"
                            | "they"
                            | "they're"
                            | "their"
                            | "that"
                            | "those"
                            | "by"
                            | "during"
                            | "as"
                            | "to"
                            | "if"
                            | "when"
                    )
                });
                if !blocked_starter {
                    if ts.eat_phrase(&["mana", "abilities"]) {
                        flt.predicates.push(FilterPredicate::NotManaAbility);
                        return Ok(true);
                    }
                    if let Ok(excl) = try_parse(ts, parse_object_filter) {
                        push_exclude_filter(flt, excl);
                        return Ok(true);
                    }
                }
            }
        }
        ts.restore(ecp);
    }

    // 5. Extended `without` clauses (`without {X} in its/their mana cost(s)`, `without mana abilities`)
    {
        let wcp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["without", "mana", "abilities"],
            &["without", "a", "mana", "ability"],
        ]) {
            flt.predicates.push(FilterPredicate::NotManaAbility);
            return Ok(true);
        }
        ts.restore(wcp);
        if ts.eat_word("without")
            && matches!(
                ts.peek().map(|t| &t.kind),
                Some(TokenKind::Mana(ManaSymbol::VariableX))
            )
        {
            ts.next_tok();
            if ts.eat_any_phrase(&[
                &["in", "its", "mana", "cost"],
                &["in", "its", "mana", "costs"],
                &["in", "their", "mana", "cost"],
                &["in", "their", "mana", "costs"],
            ]) {
                push_exclude_filter(
                    flt,
                    ObjectFilter {
                        flags: FilterFlags::HAS_X_IN_MANA_COST,
                        ..Default::default()
                    },
                );
                return Ok(true);
            }
        }
        ts.restore(wcp);
        if ts.eat_word("without")
            && matches!(
                ts.peek().map(|t| &t.kind),
                Some(TokenKind::Mana(ManaSymbol::Tap))
            )
        {
            ts.next_tok();
            if ts.eat_any_phrase(&[
                &["in", "its", "activation", "cost"],
                &["in", "its", "activation", "costs"],
                &["in", "their", "activation", "cost"],
                &["in", "their", "activation", "costs"],
            ]) {
                flt.predicates
                    .push(FilterPredicate::WithoutTapInActivationCost);
                return Ok(true);
            }
        }
        ts.restore(wcp);
        if ts.eat_word("without") {
            let _ = ts.eat_word("a");
            if ts.eat_any_phrase(&[
                &["mana", "value", "of", "the", "chosen", "quality"],
                &["mana", "values", "of", "the", "chosen", "quality"],
            ]) {
                push_exclude_filter(
                    flt,
                    ObjectFilter {
                        predicates: vec![FilterPredicate::ManaValueOfChosenQuality],
                        ..Default::default()
                    },
                );
                return Ok(true);
            }
        }
        ts.restore(wcp);
    }

    // 6-7. Extended `[and|each] with` / `and has/have <stat> <cmp>` / `which has/have the same name as ...` / `<subj> (can|could) (enchant|target)` / `that's` / `that` clauses
    {
        let aw_cp = ts.checkpoint();
        if ts.eat_any_phrase(&[&["and", "with"], &["each", "with"]])
            && try_parse_extended_with_body(ts, flt)?
        {
            return Ok(true);
        }
        ts.restore(aw_cp);
    }
    {
        let ah_cp = ts.checkpoint();
        if ts.eat_word("and")
            && ts.eat_any_word(&["has", "have"])
            && let Some(stat) = parse_single_stat_kind(ts)
            && let Ok((op, val)) = try_parse(ts, parse_stat_comparison)
        {
            push_stat_bound(flt, stat, op, val);
            return Ok(true);
        }
        ts.restore(ah_cp);
    }
    {
        let wcp = ts.checkpoint();
        let _ = ts.eat_comma();
        if ts.eat_any_phrase(&[
            &["which", "have", "the", "same", "name", "as"],
            &["which", "has", "the", "same", "name", "as"],
            &["that", "have", "the", "same", "name", "as"],
            &["that", "has", "the", "same", "name", "as"],
        ]) {
            if ts.eat_phrase(&["the", "chosen", "land"]) {
                push_shares_property(
                    flt,
                    SharedProperty::Name,
                    SubjectRef::Anaphora(AnaphoraRef::ThatLand),
                    false,
                );
                return Ok(true);
            }
            if let Ok(ref_subj) = try_parse(ts, parse_subject_ref) {
                push_shares_property(flt, SharedProperty::Name, ref_subj, false);
                return Ok(true);
            }
        }
        ts.restore(wcp);
    }
    // Reduced object-gap relative `<subj> (can|could) (enchant|target|be attached to)` MUST run before
    // `REL_DISPATCH` so `that spell could target` keeps `that spell` as `Anaphora(ThatSpell)`.
    {
        let rel_cp = ts.checkpoint();
        if let Ok(subj) = try_parse(ts, parse_subject_ref)
            && ts.eat_any_word(&["can", "could"])
        {
            if ts.eat_word("enchant") {
                flt.predicates
                    .push(FilterPredicate::CanBeEnchantedBy(Box::new(subj)));
                return Ok(true);
            }
            if ts.eat_word("target") {
                flt.predicates
                    .push(FilterPredicate::CouldBeTargetedBy(Box::new(subj)));
                return Ok(true);
            }
            if ts.eat_phrase(&["be", "attached", "to"]) {
                flt.predicates
                    .push(FilterPredicate::CanBeEnchantedBy(Box::new(subj)));
                return Ok(true);
            }
        }
        ts.restore(rel_cp);
    }
    {
        let dcp = ts.checkpoint();
        if (ts.eat_word("it") || ts.eat_tilde())
            && ts.eat_phrase(&["has", "dealt", "damage", "to"])
            && ts.eat_phrase(&["this", "game"])
        {
            flt.predicates
                .push(FilterPredicate::DealtDamageBySelfThisGame);
            return Ok(true);
        }
        ts.restore(dcp);
    }
    if try_eat_target_of_spell(ts, flt) {
        return Ok(true);
    }
    type RelParser = fn(&mut TokenStream<'_>, &mut ObjectFilter) -> PResult<bool>;
    const REL_DISPATCH: &[(&str, RelParser)] = &[
        ("with", try_parse_extended_with_body),
        ("that's", try_parse_thats_predicate),
        ("that", try_parse_that_relative),
    ];
    for &(lead, parser) in REL_DISPATCH {
        if ts.peek_word().is_some_and(|w| w.eq_ignore_ascii_case(lead)) {
            let cp = ts.checkpoint();
            ts.eat_word(lead);
            if parser(ts, flt)? {
                return Ok(true);
            }
            ts.restore(cp);
        }
    }

    // 8. `whose ...` clauses
    if try_eat_whose_mana_cost_payable_by_spent_x(ts, flt) {
        return Ok(true);
    }
    {
        let wcp = ts.checkpoint();
        if ts.eat_phrase(&["whose", "controller"])
            && let Ok(cond) = try_parse(ts, super::subject::parse_extended_player_who_condition)
        {
            flt.predicates
                .push(FilterPredicate::ControlledByPlayerMatching(Box::new(cond)));
            return Ok(true);
        }
        ts.restore(wcp);
        if ts.eat_any_phrase(&[
            &["whose", "mana", "value", "is"],
            &["whose", "mana", "values", "are"],
        ]) {
            if ts.eat_word("odd") {
                flt.predicates
                    .push(FilterPredicate::ManaValueParity { odd: true });
                return Ok(true);
            }
            if ts.eat_word("even") {
                flt.predicates
                    .push(FilterPredicate::ManaValueParity { odd: false });
                return Ok(true);
            }
            if ts.eat_phrase(&["of", "the", "chosen", "quality"]) {
                flt.predicates
                    .push(FilterPredicate::ManaValueOfChosenQuality);
                return Ok(true);
            }
            if ts.eat_any_phrase(&[
                &["other", "than", "the", "chosen", "number"],
                &["other", "than", "that", "number"],
            ]) {
                flt.predicates
                    .push(FilterPredicate::ManaValueOtherThanChosen);
                return Ok(true);
            }
        }
        ts.restore(wcp);
    }
    if ts.eat_phrase(&["whose", "coin", "comes", "up"]) && ts.eat_any_word(&["heads", "tails"]) {
        flt.predicates.push(FilterPredicate::AffectedByPriorAction(
            PriorActionKind::DieRollResult,
        ));
        return Ok(true);
    }
    if ts.eat_phrase(&["whose", "power", "and", "toughness", "aren't", "equal"]) {
        let mut eq_pt = ObjectFilter::default();
        push_stat_bound(
            &mut eq_pt,
            StatKind::Power,
            CompareOp::Eq,
            ValueExpr::ObjectStat {
                subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::It)),
                stat: StatKind::Toughness,
            },
        );
        push_exclude_filter(flt, eq_pt);
        return Ok(true);
    }
    if ts.eat_phrase(&["whose", "power", "and", "toughness", "are", "equal"]) {
        push_stat_bound(
            flt,
            StatKind::Power,
            CompareOp::Eq,
            ValueExpr::ObjectStat {
                subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::It)),
                stat: StatKind::Toughness,
            },
        );
        return Ok(true);
    }

    // 9. Trailing `and/or <object_filter>` union after post-modifiers (`creatures with power 2 or less and/or Walls`)
    //    and `or of <object_filter>` for spell/ability filters (`spells that can target only Walls or of abilities that can target only Walls`).
    {
        let ucp = ts.checkpoint();
        if (flt.any_spell || flt.is_ability)
            && ts.eat_phrase(&["or", "of"])
            && let Ok(other) = try_parse(ts, parse_object_filter)
        {
            let first = std::mem::take(flt);
            flt.predicates
                .push(FilterPredicate::AnyOf(vec![first, other]));
            return Ok(true);
        }
        ts.restore(ucp);
        if ts.eat_word("and/or")
            && !ts.peek_word().is_some_and(|w| {
                matches!(
                    w.to_ascii_lowercase().as_str(),
                    "player" | "players" | "opponent" | "opponents" | "target" | "a" | "an"
                )
            })
            && let Ok(other) = try_parse(ts, parse_object_filter)
        {
            flt.predicates.push(FilterPredicate::AnyOf(vec![other]));
            return Ok(true);
        }
        ts.restore(ucp);
    }
    // 10. 3+-item strictly-disjunctive Oxford list `, a/an <flt2>, [...,] or a/an <fltN>`
    // (`a Doctor card, a card with doctor's companion, or a Vehicle card`).
    // STRICTLY requires `or` (NEVER `and` or `and/or`, preserving `Kaalia`/`Harper Recruiter` in `subject.rs`).
    {
        let ocp = ts.checkpoint();
        let mut extras: Vec<ObjectFilter> = Vec::new();
        let mut saw_or = false;
        loop {
            let icp = ts.checkpoint();
            if !ts.eat_comma() {
                ts.restore(icp);
                break;
            }
            let had_or = ts.eat_word("or");
            if ts
                .peek_word()
                .is_some_and(|w| w.eq_ignore_ascii_case("a") || w.eq_ignore_ascii_case("an"))
                && let Ok(mut next_flt) = try_parse(ts, parse_object_filter)
            {
                if had_or {
                    saw_or = true;
                    extras.push(next_flt);
                    break;
                }
                if matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Comma)) {
                    extras.push(next_flt);
                    continue;
                }
                if next_flt.predicates.len() == 1
                    && matches!(next_flt.predicates.first(), Some(FilterPredicate::AnyOf(_)))
                {
                    let tail = next_flt.predicates.pop();
                    if next_flt == ObjectFilter::default()
                        && let Some(FilterPredicate::AnyOf(tail)) = tail
                    {
                        extras.extend(tail);
                        saw_or = true;
                        break;
                    }
                }
            }
            ts.restore(icp);
            break;
        }
        if saw_or && extras.len() >= 2 {
            let first = std::mem::take(flt);
            let mut all = Vec::with_capacity(1 + extras.len());
            all.push(first);
            all.extend(extras);
            flt.predicates.push(FilterPredicate::AnyOf(all));
            return Ok(true);
        }
        ts.restore(ocp);
    }

    Ok(false)
}

fn try_parse_extended_with_body(ts: &mut TokenStream<'_>, flt: &mut ObjectFilter) -> PResult<bool> {
    // `with <stat> <op> (<possessive_subj> [base] <stat> | <subj>)`
    {
        const COMP_OPS: &[(&[&str], CompareOp)] = &[
            (&["equal", "to", "or", "greater", "than"], CompareOp::Ge),
            (&["equal", "to", "or", "less", "than"], CompareOp::Le),
            (&["greater", "than", "or", "equal", "to"], CompareOp::Ge),
            (&["less", "than", "or", "equal", "to"], CompareOp::Le),
            (&["greater", "than"], CompareOp::Gt),
            (&["less", "than"], CompareOp::Lt),
            (&["equal", "to"], CompareOp::Eq),
        ];
        const POSS_ANAPH: &[(&[&[&str]], AnaphoraRef)] = &[
            (
                &[
                    &["the", "enchanted", "creature's"],
                    &["enchanted", "creature's"],
                ],
                AnaphoraRef::EnchantedCreature,
            ),
            (
                &[
                    &["the", "enchanted", "permanent's"],
                    &["enchanted", "permanent's"],
                ],
                AnaphoraRef::EnchantedPermanent,
            ),
            (
                &[
                    &["the", "equipped", "creature's"],
                    &["equipped", "creature's"],
                ],
                AnaphoraRef::EquippedCreature,
            ),
            (
                &[
                    &["the", "exploited", "creature's"],
                    &["the", "sacrificed", "creature's"],
                    &["the", "sacrificed", "permanent's"],
                ],
                AnaphoraRef::SacrificedObject,
            ),
            (
                &[
                    &["the", "exiled", "card's"],
                    &["the", "exiled", "creature's"],
                ],
                AnaphoraRef::ExiledObject,
            ),
            (
                &[&["the", "discarded", "card's"]],
                AnaphoraRef::DiscardedObject,
            ),
            (
                &[&["the", "destroyed", "creature's"]],
                AnaphoraRef::DestroyedObject,
            ),
            (&[&["the", "revealed", "card's"]], AnaphoraRef::RevealedCard),
            (
                &[
                    &["the", "chosen", "creature's"],
                    &["the", "chosen", "permanent's"],
                    &["the", "chosen", "card's"],
                ],
                AnaphoraRef::SameTarget,
            ),
            (&[&["that", "spell's"]], AnaphoraRef::ThatSpell),
            (
                &[
                    &["that", "creature's"],
                    &["that", "permanent's"],
                    &["its"],
                    &["their"],
                ],
                AnaphoraRef::ThatCreature,
            ),
        ];
        let bcp = ts.checkpoint();
        if let Some(stat) = parse_single_stat_kind(ts)
            && let Some(op) = eat_phrase_table(ts, COMP_OPS)
        {
            if ts.eat_any_phrase(&[&["the", "chosen", "number"], &["that", "number"]]) {
                push_stat_bound(flt, stat, op, ValueExpr::Var(crate::v2::ir::VarName::X));
                return Ok(true);
            }
            let subj_opt = if let Some(anaph) = eat_phrase_groups(ts, POSS_ANAPH) {
                Some(SubjectRef::Anaphora(anaph))
            } else if ts.eat_tilde() && ts.eat_word("'s") {
                Some(SubjectRef::SelfObject)
            } else {
                None
            };
            if let Some(subj) = subj_opt {
                let rhs_stat = parse_single_stat_kind(ts).unwrap_or(stat);
                push_stat_bound(
                    flt,
                    stat,
                    op,
                    ValueExpr::ObjectStat {
                        subject: Box::new(subj),
                        stat: rhs_stat,
                    },
                );
                return Ok(true);
            }
            // Bare subject comparison (`with mana value less than or equal to that Aura`)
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
                return Ok(true);
            }
        }
        ts.restore(bcp);
    }
    // `with lesser mana value than <subj>`
    {
        let lcp = ts.checkpoint();
        if ts.eat_phrase(&["lesser", "mana", "value", "than"])
            && let Ok(ref_subj) = try_parse(ts, parse_subject_ref)
        {
            push_stat_bound(
                flt,
                StatKind::ManaValue,
                CompareOp::Lt,
                ValueExpr::ObjectStat {
                    subject: Box::new(ref_subj),
                    stat: StatKind::ManaValue,
                },
            );
            return Ok(true);
        }
        ts.restore(lcp);
    }
    // `with equal power/toughness/mana value`
    {
        let ecp = ts.checkpoint();
        if ts.eat_word("equal")
            && let Some(stat) = parse_single_stat_kind(ts)
        {
            push_stat_bound(
                flt,
                stat,
                CompareOp::Eq,
                ValueExpr::ObjectStat {
                    subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::It)),
                    stat,
                },
            );
            return Ok(true);
        }
        ts.restore(ecp);
    }
    type RelStatBoundEntry = (
        &'static [&'static [&'static str]],
        (StatKind, CompareOp, bool),
    );
    const REL_STAT_BOUNDS: &[RelStatBoundEntry] = &[
        (
            &[&["equal", "or", "lesser", "power"]],
            (StatKind::Power, CompareOp::Le, true),
        ),
        (
            &[&["equal", "or", "lesser", "toughness"]],
            (StatKind::Toughness, CompareOp::Le, true),
        ),
        (
            &[&["lesser", "toughness"]],
            (StatKind::Toughness, CompareOp::Lt, true),
        ),
        (
            &[&["greater", "mana", "value"]],
            (StatKind::ManaValue, CompareOp::Gt, false),
        ),
        (
            &[&["equal", "or", "greater", "mana", "value"]],
            (StatKind::ManaValue, CompareOp::Ge, false),
        ),
        (
            &[&["equal", "or", "greater", "power"]],
            (StatKind::Power, CompareOp::Ge, true),
        ),
    ];
    if let Some((stat, op, is_self)) = eat_phrase_groups(ts, REL_STAT_BOUNDS) {
        let subject = if is_self {
            SubjectRef::SelfObject
        } else {
            SubjectRef::Anaphora(AnaphoraRef::It)
        };
        push_stat_bound(
            flt,
            stat,
            op,
            ValueExpr::ObjectStat {
                subject: Box::new(subject),
                stat,
            },
        );
        return Ok(true);
    }
    if ts.eat_phrase(&["a", "mana", "cost", "that", "contains"])
        && matches!(
            ts.peek().map(|t| &t.kind),
            Some(TokenKind::Mana(ManaSymbol::VariableX))
        )
    {
        ts.next_tok();
        flt.flags = flt.flags.union(FilterFlags::HAS_X_IN_MANA_COST);
        return Ok(true);
    }
    {
        let ncp = ts.checkpoint();
        if ts.eat_word("no") {
            let ck = opt(ts, parse_counter_kind);
            if ts.eat_any_word(&["counters", "counter"])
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
                return Ok(true);
            }
        }
        ts.restore(ncp);
    }
    let extremum = if ts.eat_phrase(&["the", "lowest"]) {
        Some(false)
    } else if ts.eat_phrase(&["the", "highest"]) {
        Some(true)
    } else {
        None
    };
    if let Some(is_highest) = extremum
        && let Some(stat) = parse_single_stat_kind(ts)
    {
        let tied = if is_highest {
            ts.eat_any_phrase(&[
                &["or", "tied", "for", "the", "highest"],
                &["or", "tied", "for", "highest"],
            ])
        } else {
            ts.eat_any_phrase(&[
                &["or", "tied", "for", "the", "lowest"],
                &["or", "tied", "for", "lowest"],
            ])
        };
        if tied {
            let _ = parse_single_stat_kind(ts);
        }
        let scope = Box::new(if ts.eat_word("among") {
            try_parse(ts, parse_object_filter).unwrap_or_default()
        } else {
            ObjectFilter::default()
        });
        flt.predicates.push(if is_highest {
            FilterPredicate::GreatestStat { stat, scope }
        } else {
            FilterPredicate::LeastStat { stat, scope }
        });
        return Ok(true);
    }
    if ts.eat_phrase(&["a", "different", "name", "than"])
        && let Ok(ref_subj) = try_parse(ts, parse_subject_ref)
    {
        push_shares_property(flt, SharedProperty::Name, ref_subj, true);
        return Ok(true);
    }
    if ts.eat_phrase(&["those", "names"]) {
        flt.predicates.push(FilterPredicate::OfChosenName);
        return Ok(true);
    }
    {
        let ccp = ts.checkpoint();
        let _ = ts.eat_word("exactly");
        if let Some(n) = ts.next_number(false)
            && ts.eat_any_word(&["colors", "color"])
        {
            flt.color_arity = Some(color_arity_from_count(n));
            return Ok(true);
        }
        ts.restore(ccp);
    }
    // `with a/an <filter> attached to it/them` (note: `parse_object_filter` may already have consumed `attached to it/them`)
    {
        let acp = ts.checkpoint();
        if ts
            .peek_word()
            .is_some_and(|w| w.eq_ignore_ascii_case("a") || w.eq_ignore_ascii_case("an"))
            && let Ok(mut att) = try_parse(ts, parse_object_filter)
            && (att.predicates.iter().any(|p| {
                matches!(
                    p,
                    FilterPredicate::AttachedTo(subj)
                        if matches!(
                            subj.as_ref(),
                            SubjectRef::Anaphora(AnaphoraRef::It | AnaphoraRef::Them)
                        )
                )
            }) || ts.eat_any_phrase(&[&["attached", "to", "it"], &["attached", "to", "them"]]))
        {
            att.predicates.retain(|p| {
                !matches!(
                    p,
                    FilterPredicate::AttachedTo(subj)
                        if matches!(
                            subj.as_ref(),
                            SubjectRef::Anaphora(AnaphoraRef::It | AnaphoraRef::Them)
                        )
                )
            });
            flt.predicates
                .push(FilterPredicate::HasAttached(Box::new(att)));
            return Ok(true);
        }
        ts.restore(acp);
    }
    // `with the same total power and toughness [as <subj>]` (`Wild Pair`)
    // Algebraically: `power + toughness == ref.power + ref.toughness` <=> `power == (ref.power + ref.toughness) - it.toughness`
    {
        let wpcp = ts.checkpoint();
        if ts.eat_phrase(&["the", "same", "total", "power", "and", "toughness"]) {
            let ref_subj = if ts.eat_word("as") {
                try_parse(ts, parse_subject_ref).ok()
            } else {
                Some(SubjectRef::Anaphora(AnaphoraRef::ThatCreature))
            };
            if let Some(ref_subj) = ref_subj {
                let ref_total = ValueExpr::Add(
                    Box::new(ValueExpr::ObjectStat {
                        subject: Box::new(ref_subj.clone()),
                        stat: StatKind::Power,
                    }),
                    Box::new(ValueExpr::ObjectStat {
                        subject: Box::new(ref_subj),
                        stat: StatKind::Toughness,
                    }),
                );
                push_stat_bound(
                    flt,
                    StatKind::Power,
                    CompareOp::Eq,
                    ValueExpr::Sub(
                        Box::new(ref_total),
                        Box::new(ValueExpr::ObjectStat {
                            subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::It)),
                            stat: StatKind::Toughness,
                        }),
                    ),
                );
                return Ok(true);
            }
        }
        ts.restore(wpcp);
    }
    // `with total power and toughness <cmp>` (`Cut Down`)
    {
        let ptcp = ts.checkpoint();
        if ts.eat_phrase(&["total", "power", "and", "toughness"])
            && let Ok((op, val)) = try_parse(ts, parse_stat_comparison)
        {
            push_stat_bound(
                flt,
                StatKind::Power,
                op,
                ValueExpr::Sub(
                    Box::new(val),
                    Box::new(ValueExpr::ObjectStat {
                        subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::It)),
                        stat: StatKind::Toughness,
                    }),
                ),
            );
            return Ok(true);
        }
        ts.restore(ptcp);
    }
    // `with total power <cmp>` / `with total toughness <cmp>` (`Mossbridge Troll`, `Slaughter the Strong`)
    {
        let tpcp = ts.checkpoint();
        let total_stat = if ts.eat_phrase(&["total", "power"]) {
            Some(StatKind::Power)
        } else if ts.eat_phrase(&["total", "toughness"]) {
            Some(StatKind::Toughness)
        } else {
            None
        };
        if let Some(stat) = total_stat
            && let Ok((op, val)) = try_parse(ts, parse_stat_comparison)
        {
            push_stat_bound(
                flt,
                stat,
                op,
                ValueExpr::Add(
                    Box::new(val),
                    Box::new(ValueExpr::AggregateStat {
                        op: crate::v2::ir::AggregateOp::Sum,
                        stat,
                        filter: Box::new(ObjectFilter::default()),
                    }),
                ),
            );
            return Ok(true);
        }
        ts.restore(tpcp);
    }
    // `with <N> or more [<color>|colored] mana symbols among their mana costs / in its mana cost`
    {
        let mcp = ts.checkpoint();
        if let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["or", "more"])
        {
            let color_mask = if let Some(w) = ts.peek_word()
                && let Some(cm) = crate::vocab::lookup_color(&w.to_ascii_lowercase())
            {
                ts.next_word();
                cm
            } else {
                let _ = ts.eat_word("colored");
                crate::ast::ColorMask::WHITE
                    .union(crate::ast::ColorMask::BLUE)
                    .union(crate::ast::ColorMask::BLACK)
                    .union(crate::ast::ColorMask::RED)
                    .union(crate::ast::ColorMask::GREEN)
            };
            if ts.eat_word("mana") && ts.eat_any_word(&["symbols", "symbol"]) {
                if ts.eat_phrase(&["in", "its", "mana", "cost"]) {
                    push_stat_bound(
                        flt,
                        StatKind::ManaValue,
                        CompareOp::Ge,
                        ValueExpr::Add(
                            Box::new(ValueExpr::Const(n)),
                            Box::new(ValueExpr::Devotion(color_mask)),
                        ),
                    );
                    return Ok(true);
                }
                if ts.eat_any_phrase(&[
                    &["among", "their", "mana", "costs"],
                    &["in", "their", "mana", "costs"],
                ]) {
                    push_stat_bound(
                        flt,
                        StatKind::ManaValue,
                        CompareOp::Ge,
                        ValueExpr::Add(
                            Box::new(ValueExpr::Devotion(color_mask)),
                            Box::new(ValueExpr::Const(n)),
                        ),
                    );
                    return Ok(true);
                }
            }
        }
        ts.restore(mcp);
    }
    // `with <N> or more card types among them`
    {
        let ctcp = ts.checkpoint();
        if let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["or", "more"])
            && ts.eat_phrase(&["card", "types", "among", "them"])
        {
            push_stat_bound(
                flt,
                StatKind::ManaValue,
                CompareOp::Ge,
                ValueExpr::Add(
                    Box::new(ValueExpr::DistinctCardTypesAmong(Box::default())),
                    Box::new(ValueExpr::Const(n)),
                ),
            );
            return Ok(true);
        }
        ts.restore(ctcp);
    }
    if try_eat_mana_value_parity(ts, flt) {
        return Ok(true);
    }
    {
        let qcp = ts.checkpoint();
        let _ = ts.eat_word("a");
        if ts.eat_any_phrase(&[
            &["mana", "value", "of", "the", "chosen", "quality"],
            &["mana", "values", "of", "the", "chosen", "quality"],
        ]) {
            flt.predicates
                .push(FilterPredicate::ManaValueOfChosenQuality);
            return Ok(true);
        }
        ts.restore(qcp);
    }
    if try_eat_mana_value_other_than_chosen(ts, flt) {
        return Ok(true);
    }
    if try_eat_has_most_votes(ts, flt) {
        return Ok(true);
    }
    if try_eat_activated_ability_pred(ts, flt) {
        return Ok(true);
    }
    if try_eat_min_type_or_counter_pred(ts, flt) {
        return Ok(true);
    }
    // `with (a/an | <N> or more | at least <N>) <filter> [directly] above (it|them)`
    {
        let acp = ts.checkpoint();
        let min_count = if let Some(n) = try_parse_min_count_prefix(ts) {
            Some(u8::try_from(n).unwrap_or(u8::MAX))
        } else if ts.eat_any_word(&["a", "an"]) {
            Some(1)
        } else {
            None
        };
        if let Some(min_count) = min_count
            && let Ok(above_flt) = try_parse(ts, parse_object_filter)
        {
            let directly = ts.eat_word("directly");
            if ts.eat_any_phrase(&[&["above", "it"], &["above", "them"]]) {
                flt.predicates.push(FilterPredicate::CardsAboveInGraveyard {
                    filter: Box::new(above_flt),
                    min_count,
                    directly,
                });
                return Ok(true);
            }
        }
        ts.restore(acp);
    }
    Ok(false)
}

fn try_parse_thats_predicate(ts: &mut TokenStream<'_>, flt: &mut ObjectFilter) -> PResult<bool> {
    if ts.peek_phrase(&["blocking", "exactly", "one", "of"]) {
        return Ok(false);
    }
    if try_eat_blocking_combat_relation(ts, flt) {
        return Ok(true);
    }
    {
        let ccp = ts.checkpoint();
        if ts.eat_phrase(&["attacking", "alone"]) {
            flt.combat = Some(CombatState::Attacking);
            flt.predicates.push(FilterPredicate::AttackingAlone);
            return Ok(true);
        }
        if ts.eat_word("attacking") {
            if super::post_modifiers::try_eat_attacking_same_target(ts, flt) {
                return Ok(true);
            }
            if let Ok(tgt) = try_parse(ts, parse_subject_ref) {
                flt.combat = Some(CombatState::Attacking);
                flt.predicates
                    .push(FilterPredicate::AttackingTarget(Box::new(tgt)));
                return Ok(true);
            }
        }
        ts.restore(ccp);
    }
    if try_eat_banded_with_self(ts, flt) {
        return Ok(true);
    }
    if ts.eat_phrase(&["tapped", "and", "attacking"]) {
        flt.tapped = Some(true);
        flt.combat = Some(CombatState::Attacking);
        return Ok(true);
    }
    const BARE_COMBAT: &[(&[&str], CombatState)] = &[
        (
            &["attacking", "or", "blocking"],
            CombatState::AttackingOrBlocking,
        ),
        (
            &["blocking", "or", "attacking"],
            CombatState::AttackingOrBlocking,
        ),
        (&["attacking"], CombatState::Attacking),
        (&["blocking"], CombatState::Blocking),
        (&["blocked"], CombatState::Blocked),
        (&["unblocked"], CombatState::Unblocked),
    ];
    if let Some(combat) = eat_phrase_table(ts, BARE_COMBAT) {
        flt.combat = Some(combat);
        return Ok(true);
    }
    if let Some(flag) = eat_phrase_table(
        ts,
        &[
            (&["enchanted", "by"], FilterFlags::ENCHANTED),
            (&["equipped", "by"], FilterFlags::EQUIPPED),
        ],
    ) && let Ok(att_flt) = try_parse(ts, parse_object_filter)
    {
        flt.flags = flt.flags.union(flag);
        flt.predicates
            .push(FilterPredicate::AttachedTo(Box::new(SubjectRef::Group(
                Box::new(att_flt),
            ))));
        return Ok(true);
    }
    if ts.eat_word("exactly")
        && let Some(n) = ts.next_number(false)
        && ts.eat_any_word(&["colors", "color"])
    {
        flt.color_arity = Some(color_arity_from_count(n));
        return Ok(true);
    }
    if ts.eat_phrase(&["still", "exiled"]) {
        flt.predicates.push(FilterPredicate::AffectedByPriorAction(
            PriorActionKind::ExiledThisWay,
        ));
        return Ok(true);
    }
    const NTH_SPELL: &[(&[&str], u8)] = &[
        (&["the", "first", "spell", "cast", "this", "turn"], 1),
        (&["the", "second", "spell", "cast", "this", "turn"], 2),
        (&["the", "third", "spell", "cast", "this", "turn"], 3),
    ];
    if let Some(n) = eat_phrase_table(ts, NTH_SPELL) {
        flt.predicates
            .push(FilterPredicate::NthSpellCastThisTurn(n));
        return Ok(true);
    }
    // `that's a token or a <subtype/type>`
    {
        let tcp = ts.checkpoint();
        if ts.eat_phrase(&["a", "token", "or"]) {
            let _ = ts.eat_any_word(&["a", "an"]);
            if let Ok(other) = try_parse(ts, parse_object_filter) {
                flt.predicates.push(FilterPredicate::AnyOf(vec![
                    ObjectFilter {
                        token: Some(true),
                        ..Default::default()
                    },
                    other,
                ]));
                return Ok(true);
            }
        }
        ts.restore(tcp);
    }
    // `that's not a commander` / `that's no longer an Equipment` / `that's not <flt>`
    if ts.eat_any_phrase(&[&["not"], &["no", "longer"]]) {
        if ts.eat_word("exactly")
            && let Some(n) = ts.next_number(false)
            && n >= 0
            && ts.eat_any_word(&["colors", "color"])
        {
            flt.predicates.push(FilterPredicate::NotExactColorCount(
                u8::try_from(n).unwrap_or(u8::MAX),
            ));
            return Ok(true);
        }
        if let Some(p) = try_eat_in_commander_color_identity(ts) {
            flt.predicates
                .push(FilterPredicate::ColorNotInCommanderIdentity(p));
            return Ok(true);
        }
        let _ = ts.eat_any_word(&["a", "an"]);
        if ts.eat_word("commander") {
            flt.flags = flt.flags.union(FilterFlags::NOT_COMMANDER);
            return Ok(true);
        }
        if let Some(sub) = try_eat_subtype(ts) {
            flt.forbidden_subtypes.push(sub);
            return Ok(true);
        }
        if let Some(w) = ts.peek_word() {
            let low = w.to_ascii_lowercase();
            if let Some(st) = crate::vocab::lookup_supertype(&low) {
                ts.next_word();
                flt.forbidden_supertypes = flt.forbidden_supertypes.union(st);
                return Ok(true);
            }
            if let Some(ct) = lookup_card_type(&low) {
                ts.next_word();
                flt.forbidden_types = flt.forbidden_types.union(ct);
                return Ok(true);
            }
        }
    }
    try_parse_be_adjective(ts, flt)
}

fn try_parse_be_adjective(ts: &mut TokenStream<'_>, flt: &mut ObjectFilter) -> PResult<bool> {
    if ts.eat_word("tapped") {
        flt.tapped = Some(true);
        return Ok(true);
    }
    if ts.eat_word("untapped") {
        flt.tapped = Some(false);
        return Ok(true);
    }
    const BE_FLAGS: &[(&[&str], FilterFlags)] = &[
        (&["modified"], FilterFlags::MODIFIED),
        (&["face-down"], FilterFlags::FACE_DOWN),
        (&["face", "down"], FilterFlags::FACE_DOWN),
        (&["face-up"], FilterFlags::FACE_UP),
        (&["face", "up"], FilterFlags::FACE_UP),
    ];
    if let Some(flag) = eat_phrase_table(ts, BE_FLAGS) {
        flt.flags = flt.flags.union(flag);
        return Ok(true);
    }
    const BE_ARITIES: &[(&[&str], ColorArity)] = &[
        (&["colorless"], ColorArity::Colorless),
        (&["multicolored"], ColorArity::Multicolored),
        (&["monocolored"], ColorArity::Monocolored),
    ];
    if let Some(arity) = eat_phrase_table(ts, BE_ARITIES) {
        flt.color_arity = Some(arity);
        return Ok(true);
    }
    if ts.eat_word("nonland") {
        flt.forbidden_types = flt.forbidden_types.union(CardTypeMask::LAND);
        return Ok(true);
    }
    if ts.eat_word("nontoken") {
        flt.token = Some(false);
        return Ok(true);
    }
    if ts.eat_phrase(&["all", "colors"]) {
        flt.any_colors = flt.any_colors.union(all_five_colors());
        flt.flags = flt.flags.union(FilterFlags::BOTH_COLORS);
        return Ok(true);
    }
    if ts.eat_phrase(&["every", "basic", "land", "type"]) {
        flt.predicates.push(FilterPredicate::HasBasicLandType);
        return Ok(true);
    }
    if ts.eat_word("double-faced") {
        flt.predicates.push(FilterPredicate::DoubleFaced);
        return Ok(true);
    }
    if ts.eat_word("prepared") {
        flt.predicates.push(FilterPredicate::Prepared);
        return Ok(true);
    }
    if ts.eat_word("foretold") {
        flt.predicates.push(FilterPredicate::Foretold);
        return Ok(true);
    }
    if ts.eat_word("plotted") {
        flt.predicates.push(FilterPredicate::Plotted);
        return Ok(true);
    }
    Ok(false)
}

fn try_parse_that_relative(ts: &mut TokenStream<'_>, flt: &mut ObjectFilter) -> PResult<bool> {
    // `that (is|are) attacking/blocking <subj>` and `that (is|are) <adj>`
    if ts.eat_any_word(&["is", "are"]) {
        return try_parse_thats_predicate(ts, flt);
    }
    // `that (isn't|aren't) ...`
    if ts.eat_any_word(&["isn't", "aren't"]) {
        if let Some(p) = try_eat_in_commander_color_identity(ts) {
            flt.predicates
                .push(FilterPredicate::ColorNotInCommanderIdentity(p));
            return Ok(true);
        }
        if ts.eat_any_phrase(&[
            &["of", "a", "type", "chosen", "this", "way"],
            &["of", "the", "chosen", "creature", "type"],
            &["of", "the", "chosen", "type"],
        ]) {
            push_exclude_filter(
                flt,
                ObjectFilter {
                    predicates: vec![FilterPredicate::OfChosenCreatureType],
                    ..Default::default()
                },
            );
            return Ok(true);
        }
        if ts.eat_phrase(&["the", "target", "of"])
            && let Ok(src) = try_parse(ts, parse_object_filter)
        {
            flt.predicates
                .push(FilterPredicate::NotTargetedBy(Box::new(src)));
            return Ok(true);
        }
        if ts.eat_phrase(&["of", "the", "chosen", "color"]) {
            push_exclude_filter(
                flt,
                ObjectFilter {
                    predicates: vec![FilterPredicate::OfChosenColor],
                    ..Default::default()
                },
            );
            return Ok(true);
        }
        if ts.eat_any_phrase(&[&["a", "commander"], &["commanders"], &["commander"]]) {
            flt.flags = flt.flags.union(FilterFlags::NOT_COMMANDER);
            return Ok(true);
        }
        if let Some(flag) = eat_phrase_table(
            ts,
            &[
                (&["enchanted"], FilterFlags::ENCHANTED),
                (&["equipped"], FilterFlags::EQUIPPED),
            ],
        ) {
            push_exclude_filter(
                flt,
                ObjectFilter {
                    flags: flag,
                    ..Default::default()
                },
            );
            return Ok(true);
        }
        if ts.eat_word("tapped") {
            flt.tapped = Some(false);
            return Ok(true);
        }
        if ts.eat_word("untapped") {
            flt.tapped = Some(true);
            return Ok(true);
        }
        if ts.eat_word("modified") {
            push_exclude_filter(
                flt,
                ObjectFilter {
                    flags: FilterFlags::MODIFIED,
                    ..Default::default()
                },
            );
            return Ok(true);
        }
        if ts.eat_word("colorless") {
            push_exclude_filter(
                flt,
                ObjectFilter {
                    color_arity: Some(ColorArity::Colorless),
                    ..Default::default()
                },
            );
            return Ok(true);
        }
        if ts.eat_any_phrase(&[&["a", "token"], &["tokens"]]) {
            flt.token = Some(false);
            return Ok(true);
        }
        if let Some(w) = ts.peek_word()
            && let Some(st) = crate::vocab::lookup_supertype(&w.to_ascii_lowercase())
        {
            ts.next_word();
            flt.forbidden_supertypes = flt.forbidden_supertypes.union(st);
            return Ok(true);
        }
        if ts.eat_phrase(&["all", "colors"]) {
            push_exclude_filter(
                flt,
                ObjectFilter {
                    any_colors: all_five_colors(),
                    flags: FilterFlags::BOTH_COLORS,
                    ..Default::default()
                },
            );
            return Ok(true);
        }
        if ts.eat_word("exactly")
            && let Some(n) = ts.next_number(false)
            && n >= 0
            && ts.eat_any_word(&["colors", "color"])
        {
            flt.predicates.push(FilterPredicate::NotExactColorCount(
                u8::try_from(n).unwrap_or(u8::MAX),
            ));
            return Ok(true);
        }
        return Ok(false);
    }

    // `that shares? a <property> with <subj>` (also reachable via `except those that ...`)
    {
        let scp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["shares", "a", "color", "with"],
            &["share", "a", "color", "with"],
        ]) {
            if try_eat_shares_color_special(ts, flt) {
                return Ok(true);
            }
            if let Ok(ref_subj) = try_parse(ts, parse_subject_ref) {
                push_shares_property(flt, SharedProperty::Color, ref_subj, false);
                return Ok(true);
            }
        }
        ts.restore(scp);
        if ts.eat_any_phrase(&[
            &["shares", "one", "of", "those", "types", "with"],
            &["share", "one", "of", "those", "types", "with"],
        ]) && let Ok(ref_subj) = try_parse(ts, parse_subject_ref)
        {
            flt.predicates
                .push(FilterPredicate::SharesChosenTypeWith(Box::new(ref_subj)));
            return Ok(true);
        }
        ts.restore(scp);
        if ts.eat_any_phrase(&[
            &["shares", "at", "least", "one", "card", "type", "with"],
            &["share", "at", "least", "one", "card", "type", "with"],
            &["shares", "a", "card", "type", "with"],
            &["share", "a", "card", "type", "with"],
        ]) && let Ok(ref_subj) = try_parse(ts, parse_subject_ref)
        {
            flt.predicates
                .push(FilterPredicate::SharesAnyCardTypeWith(Box::new(ref_subj)));
            return Ok(true);
        }
        ts.restore(scp);
        if ts.eat_any_phrase(&[
            &["share", "all", "of", "their", "card", "types"],
            &["share", "all", "their", "card", "types"],
            &["shares", "all", "of", "its", "card", "types"],
            &["shares", "all", "its", "card", "types"],
        ]) {
            flt.predicates.push(FilterPredicate::SharesAllCardTypes);
            return Ok(true);
        }
        ts.restore(scp);
        if ts.eat_any_phrase(&[&["share", "an", "artist"], &["shares", "an", "artist"]])
            && !ts
                .peek_word()
                .is_some_and(|w| w.eq_ignore_ascii_case("with"))
        {
            flt.predicates.push(FilterPredicate::ShareAnArtist);
            return Ok(true);
        }
        ts.restore(scp);
    }
    const THAT_SHARES_WITH: &[(&[&[&str]], SharedProperty)] = &[
        (
            &[
                &["shares", "a", "creature", "type", "with"],
                &["share", "a", "creature", "type", "with"],
            ],
            SharedProperty::CreatureType,
        ),
        (
            &[
                &["shares", "a", "land", "type", "with"],
                &["share", "a", "land", "type", "with"],
            ],
            SharedProperty::LandType,
        ),
        (
            &[
                &["shares", "a", "permanent", "type", "with"],
                &["share", "a", "permanent", "type", "with"],
            ],
            SharedProperty::PermanentType,
        ),
        (
            &[
                &["shares", "an", "artist", "with"],
                &["share", "an", "artist", "with"],
            ],
            SharedProperty::Artist,
        ),
        (
            &[
                &["shares", "a", "watermark", "with"],
                &["share", "a", "watermark", "with"],
            ],
            SharedProperty::Watermark,
        ),
    ];
    {
        let scp = ts.checkpoint();
        if let Some(property) = eat_phrase_groups(ts, THAT_SHARES_WITH)
            && let Ok(ref_subj) = try_parse(ts, parse_subject_ref)
        {
            push_shares_property(flt, property, ref_subj, false);
            return Ok(true);
        }
        ts.restore(scp);
    }

    // `that <controller/owner clause>` (e.g. `each land they own that you control`)
    const THAT_CTRL_PLAYER_REF: &[(&[&[&str]], PlayerRef)] = &[
        (
            &[
                &["one", "of", "their", "opponents", "controls"],
                &["one", "of", "that", "player's", "opponents", "controls"],
                &["their", "opponents", "control"],
                &["that", "player's", "opponents", "control"],
            ],
            PlayerRef::ThatPlayersOpponents,
        ),
        (
            &[&["another", "opponent", "controls"]],
            PlayerRef::AnotherOpponent,
        ),
    ];
    if let Some(player) = eat_phrase_groups(ts, THAT_CTRL_PLAYER_REF) {
        flt.predicates
            .push(FilterPredicate::ControlledByPlayerRef(player));
        return Ok(true);
    }
    const THAT_CTRL: &[(&[&[&str]], ControllerRelation)] = &[
        (&[&["you", "don't", "control"]], ControllerRelation::NotYou),
        (&[&["you", "control"]], ControllerRelation::You),
        (
            &[
                &["one", "of", "your", "opponents", "controls"],
                &["your", "opponents", "control"],
                &["opponents", "control"],
            ],
            ControllerRelation::Opponents,
        ),
        (
            &[
                &["another", "target", "player", "controls"],
                &["target", "player", "controls"],
            ],
            ControllerRelation::TargetPlayer,
        ),
        (
            &[
                &["another", "target", "opponent", "controls"],
                &["target", "opponent", "controls"],
            ],
            ControllerRelation::TargetOpponent,
        ),
        (
            &[
                &["another", "player", "controls"],
                &["other", "players", "control"],
                &["each", "other", "player", "controls"],
            ],
            ControllerRelation::NotYou,
        ),
        (
            &[&["an", "opponent", "controls"]],
            ControllerRelation::Opponent,
        ),
        (
            &[&["the", "active", "player", "controls"]],
            ControllerRelation::ActivePlayer,
        ),
        (
            &[&["they", "control"], &["that", "player", "controls"]],
            ControllerRelation::ThatPlayer,
        ),
        (
            &[
                &["enchanted", "player", "controls"],
                &["enchanted", "opponent", "controls"],
            ],
            ControllerRelation::EnchantedPlayer,
        ),
    ];
    if let Some(ctrl) = eat_phrase_groups(ts, THAT_CTRL) {
        flt.controller = Some(ctrl);
        return Ok(true);
    }
    const THAT_OWNER: &[(&[&[&str]], ControllerRelation)] = &[
        (&[&["you", "own"]], ControllerRelation::OwnerYou),
        (
            &[&["they", "own"], &["that", "player", "owns"]],
            ControllerRelation::OwnerThatPlayer,
        ),
        (
            &[
                &["enchanted", "player", "owns"],
                &["enchanted", "opponent", "owns"],
            ],
            ControllerRelation::EnchantedPlayer,
        ),
    ];
    if let Some(owner) = eat_phrase_groups(ts, THAT_OWNER) {
        flt.owner = Some(owner);
        return Ok(true);
    }
    if try_eat_controlled_continuously(ts, flt) {
        return Ok(true);
    }
    if ts.eat_phrase(&["phased", "out", "this", "way"]) {
        flt.predicates.push(FilterPredicate::AffectedByPriorAction(
            PriorActionKind::PhasedOutThisWay,
        ));
        return Ok(true);
    }
    if try_eat_gained_control_of_this_way(ts, flt)
        || try_eat_put_into_hand_this_way(ts, flt)
        || try_eat_banded_with_self(ts, flt)
    {
        return Ok(true);
    }
    if try_eat_target_of_spell(ts, flt) {
        return Ok(true);
    }
    {
        let ccp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["hasn't", "already", "been", "chosen", "for"],
            &["haven't", "already", "been", "chosen", "for"],
            &["hasn't", "been", "chosen", "for"],
            &["haven't", "been", "chosen", "for"],
            &["wasn't", "already", "chosen", "for"],
            &["weren't", "already", "chosen", "for"],
            &["wasn't", "chosen", "for"],
            &["weren't", "chosen", "for"],
        ]) && (ts.eat_tilde() || ts.eat_word("it"))
        {
            flt.predicates.push(FilterPredicate::NotAlreadyChosen);
            return Ok(true);
        }
        ts.restore(ccp);
    }
    if let Some((ctrl, player)) = eat_phrase_table(
        ts,
        &[
            (
                &["you", "cast", "this", "turn"],
                (ControllerRelation::You, PlayerRef::You),
            ),
            (
                &["you've", "cast", "this", "turn"],
                (ControllerRelation::You, PlayerRef::You),
            ),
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
    ) {
        flt.controller = Some(ctrl);
        flt.predicates
            .push(FilterPredicate::CastByPlayerThisTurn(player));
        return Ok(true);
    }
    if ts.eat_any_phrase(&[
        &["you've", "surveilled", "this", "turn"],
        &["you", "surveilled", "this", "turn"],
    ]) {
        flt.predicates
            .push(FilterPredicate::SurveilledThisTurn(PlayerRef::You));
        return Ok(true);
    }
    if ts.eat_any_phrase(&[
        &["they've", "surveilled", "this", "turn"],
        &["they", "surveilled", "this", "turn"],
    ]) {
        flt.predicates
            .push(FilterPredicate::SurveilledThisTurn(PlayerRef::ThatPlayer));
        return Ok(true);
    }
    if ts.eat_phrase(&["attacked", "or", "blocked", "this", "turn"]) {
        flt.predicates
            .push(FilterPredicate::AttackedOrBlockedThisTurn);
        return Ok(true);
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
        return Ok(true);
    }
    if ts.eat_phrase(&["attacked", "this", "combat"]) {
        flt.predicates.push(FilterPredicate::AttackedThisCombat);
        return Ok(true);
    }
    {
        let acp = ts.checkpoint();
        if ts.eat_phrase(&["attacked", "last", "turn"]) {
            flt.predicates.push(FilterPredicate::AttackedLastTurn(None));
            return Ok(true);
        }
        if ts.eat_phrase(&["attacked", "during"])
            && let Some(p) = eat_phrase_table(
                ts,
                &[
                    (
                        &["their", "controller's", "last", "turn"],
                        PlayerRef::ItsController,
                    ),
                    (
                        &["its", "controller's", "last", "turn"],
                        PlayerRef::ItsController,
                    ),
                    (&["that", "player's", "last", "turn"], PlayerRef::ThatPlayer),
                    (&["your", "last", "turn"], PlayerRef::You),
                    (&["their", "last", "turn"], PlayerRef::ThatPlayer),
                ],
            )
        {
            flt.predicates
                .push(FilterPredicate::AttackedLastTurn(Some(p)));
            return Ok(true);
        }
        ts.restore(acp);
    }

    // `that (wasn't | weren't | hasn't been | haven't been) chosen this way [by any player]`
    if ts.eat_any_phrase(&[
        &["wasn't", "chosen", "this", "way"],
        &["weren't", "chosen", "this", "way"],
        &["hasn't", "been", "chosen", "this", "way"],
        &["haven't", "been", "chosen", "this", "way"],
    ]) {
        let _ = ts.eat_phrase(&["by", "any", "player"]);
        flt.predicates.push(FilterPredicate::AffectedByPriorAction(
            PriorActionKind::NotChosenThisWay,
        ));
        return Ok(true);
    }
    if ts.eat_any_phrase(&[
        &["has", "been", "chosen", "this", "way"],
        &["have", "been", "chosen", "this", "way"],
    ]) {
        flt.predicates.push(FilterPredicate::AffectedByPriorAction(
            PriorActionKind::ChosenThisWay,
        ));
        return Ok(true);
    }
    {
        let pcp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["hasn't", "been", "phased", "out", "with"],
            &["haven't", "been", "phased", "out", "with"],
        ]) && (ts.eat_tilde()
            || ts.eat_word("it")
            || ts.eat_phrase(&["this", "Attraction"])
            || ts.eat_phrase(&["this", "permanent"]))
        {
            flt.predicates.push(FilterPredicate::NotPhasedOutWithSelf);
            return Ok(true);
        }
        ts.restore(pcp);
    }
    if ts.eat_any_phrase(&[
        &["hasn't", "been", "chosen"],
        &["haven't", "been", "chosen"],
    ]) {
        flt.predicates.push(FilterPredicate::NotAlreadyChosen);
        return Ok(true);
    }
    if ts.eat_phrase(&["opponent", "is", "attacking"]) {
        flt.predicates
            .push(FilterPredicate::AttackingSameTargetAsOpponent);
        return Ok(true);
    }
    if ts.eat_phrase(&["became", "a", "creature", "this", "way"]) {
        flt.predicates.push(FilterPredicate::AffectedByPriorAction(
            PriorActionKind::BecameCreatureThisWay,
        ));
        return Ok(true);
    }
    if ts.eat_phrase(&["can", "block", "additional", "creatures"]) {
        flt.predicates
            .push(FilterPredicate::CanBlockAdditionalCreatures);
        return Ok(true);
    }
    {
        let ncp = ts.checkpoint();
        if (ts.eat_tilde() || ts.eat_word("it"))
            && ts.eat_phrase(&["didn't", "attack", "during"])
            && ts.eat_any_phrase(&[&["your", "last", "combat"], &["their", "last", "combat"]])
        {
            flt.predicates
                .push(FilterPredicate::NotAttackedBySelfLastCombat);
            return Ok(true);
        }
        ts.restore(ncp);
    }
    {
        let ccp = ts.checkpoint();
        if let Ok(player) = try_parse(ts, parse_player_ref)
            && ts.eat_phrase(&["cycled", "or", "discarded", "this", "turn"])
        {
            flt.predicates
                .push(FilterPredicate::CycledOrDiscardedThisTurn(player));
            return Ok(true);
        }
        ts.restore(ccp);
    }
    if try_eat_counter_put_not_removed_with_self(ts, flt) || try_eat_caused_guess_or_pile(ts, flt) {
        return Ok(true);
    }

    // `that (doesn't|don't) ...`
    if ts.eat_any_word(&["doesn't", "don't"]) {
        if ts.eat_phrase(&["have", "the", "same", "name", "as"])
            && let Ok(ref_subj) = try_parse(ts, parse_subject_ref)
        {
            push_shares_property(flt, SharedProperty::Name, ref_subj, true);
            return Ok(true);
        }
        if ts.eat_any_phrase(&[&["share", "a"], &["share", "an"]]) {
            const SHARED_PROPS: &[(&[&str], SharedProperty)] = &[
                (&["land", "type"], SharedProperty::LandType),
                (&["creature", "type"], SharedProperty::CreatureType),
                (&["card", "type"], SharedProperty::CardType),
                (&["permanent", "type"], SharedProperty::PermanentType),
                (&["color"], SharedProperty::Color),
            ];
            if let Some(property) = eat_phrase_table(ts, SHARED_PROPS)
                && ts.eat_word("with")
                && let Ok(ref_subj) = try_parse(ts, parse_subject_ref)
            {
                push_shares_property(flt, property, ref_subj, true);
                return Ok(true);
            }
        }
        if ts.eat_phrase(&["have", "a", "name"]) {
            push_exclude_filter(
                flt,
                ObjectFilter {
                    predicates: vec![FilterPredicate::Named(String::new())],
                    ..Default::default()
                },
            );
            return Ok(true);
        }
        if ts.eat_word("have")
            && let Ok((kws, _)) = try_parse(ts, parse_filter_keyword_list)
        {
            flt.forbidden_keywords
                .extend(kws.into_iter().map(|k| k.kind));
            return Ok(true);
        }
        return Ok(false);
    }

    // `that crewed (it|~|<subj>) this turn` (`Mindlink Mech`, `Subterranean Schooner`, `Getaway Car`)
    {
        let ccp = ts.checkpoint();
        if ts.eat_word("crewed")
            && (ts.eat_word("it") || ts.eat_tilde() || try_parse(ts, parse_subject_ref).is_ok())
            && ts.eat_phrase(&["this", "turn"])
        {
            flt.predicates.push(FilterPredicate::AffectedByPriorAction(
                PriorActionKind::TappedThisWay,
            ));
            return Ok(true);
        }
        ts.restore(ccp);
    }

    if ts.eat_any_phrase(&[
        &["share", "no", "creature", "types"],
        &["shares", "no", "creature", "types"],
    ]) {
        push_shares_property(
            flt,
            SharedProperty::CreatureType,
            SubjectRef::SelfObject,
            true,
        );
        return Ok(true);
    }
    if ts.eat_any_phrase(&[&["share", "no", "colors"], &["shares", "no", "colors"]]) {
        push_shares_property(flt, SharedProperty::Color, SubjectRef::SelfObject, true);
        return Ok(true);
    }

    // `that each have ...` / `that have different names|powers`
    if ts.eat_phrase(&["each", "have"]) {
        if ts.eat_phrase(&["a", "basic", "land", "type"]) {
            flt.predicates.push(FilterPredicate::HasBasicLandType);
            return Ok(true);
        }
        if ts.eat_phrase(&["different", "names"]) {
            flt.flags = flt.flags.union(FilterFlags::DIFFERENT_NAMES);
            return Ok(true);
        }
        if let Some(stat) = parse_single_stat_kind(ts) {
            let (op, val) = parse_stat_comparison(ts)?;
            push_stat_bound(flt, stat, op, val);
            return Ok(true);
        }
        return Ok(false);
    }
    if ts.eat_phrase(&["have", "different", "names"]) {
        flt.flags = flt.flags.union(FilterFlags::DIFFERENT_NAMES);
        return Ok(true);
    }
    if ts.eat_phrase(&["have", "different", "powers"]) {
        flt.flags = flt.flags.union(FilterFlags::DIFFERENT_POWERS);
        return Ok(true);
    }

    // `that (wasn't | weren't) put (there | onto the battlefield) this combat`
    // and `that (wasn't | weren't) put onto the battlefield with this ability this turn`
    {
        let ncp = ts.checkpoint();
        if ts.eat_any_word(&["wasn't", "weren't"]) && ts.eat_word("put") {
            if (ts.eat_word("there") || ts.eat_phrase(&["onto", "the", "battlefield"]))
                && ts.eat_phrase(&["this", "combat"])
            {
                flt.predicates.push(FilterPredicate::NotPutThereThisCombat);
                return Ok(true);
            }
            ts.restore(ncp);
            if ts.eat_any_word(&["wasn't", "weren't"])
                && ts.eat_phrase(&[
                    "put",
                    "onto",
                    "the",
                    "battlefield",
                    "with",
                    "this",
                    "ability",
                    "this",
                    "turn",
                ])
            {
                flt.predicates
                    .push(FilterPredicate::NotPutOntoBattlefieldWithThisAbilityThisTurn);
                return Ok(true);
            }
        }
        ts.restore(ncp);
    }

    // `that (was|were) ...` past-tense relative predicates
    if ts.eat_any_word(&["was", "were"]) {
        if try_eat_previously_dealt_damage_by(ts, flt) {
            return Ok(true);
        }
        if ts.eat_phrase(&["activated", "this", "turn"]) {
            flt.predicates.push(FilterPredicate::ActivatedThisTurn);
            return Ok(true);
        }
        {
            let pcp = ts.checkpoint();
            if ts.eat_phrase(&["put", "onto", "the", "battlefield", "with"])
                && (ts.eat_tilde() || ts.eat_word("it"))
            {
                flt.predicates
                    .push(FilterPredicate::PutOntoBattlefieldWithSelf);
                return Ok(true);
            }
            ts.restore(pcp);
        }
        if try_eat_already_chosen_for_self(ts, flt) {
            return Ok(true);
        }
        if try_eat_shuffled_this_way(ts, flt) {
            return Ok(true);
        }
        if ts.eat_any_phrase(&[
            &["turned", "face", "up", "this", "turn"],
            &["turned", "face-up", "this", "turn"],
        ]) {
            flt.predicates
                .push(FilterPredicate::WasTurnedFaceUpThisTurn);
            return Ok(true);
        }
        if ts.eat_phrase(&["cast", "this", "turn"]) {
            flt.predicates.push(FilterPredicate::CastThisTurn);
            return Ok(true);
        }
        if ts.eat_phrase(&["milled", "this", "turn"]) {
            flt.predicates.push(FilterPredicate::MilledThisTurn);
            return Ok(true);
        }
        if try_eat_spliced_onto_that_spell(ts, flt) {
            return Ok(true);
        }
        if ts.eat_phrase(&["crewed", "by"])
            && let Ok(subj) = try_parse(ts, parse_subject_ref)
        {
            let _ = ts.eat_phrase(&["this", "turn"]);
            flt.predicates
                .push(FilterPredicate::CrewedBy(Box::new(subj)));
            return Ok(true);
        }
        if ts.eat_phrase(&["used", "to", "craft"]) && (ts.eat_tilde() || ts.eat_word("it")) {
            flt.predicates.push(FilterPredicate::UsedToCraft);
            return Ok(true);
        }
        if ts.eat_phrase(&["exiled", "by", "an", "ability", "you", "controlled"]) {
            flt.predicates
                .push(FilterPredicate::ExiledBySourceYouControlled {
                    include_spells: false,
                });
            return Ok(true);
        }
        if ts.eat_phrase(&[
            "exiled",
            "by",
            "a",
            "spell",
            "or",
            "ability",
            "you",
            "controlled",
        ]) {
            flt.predicates
                .push(FilterPredicate::ExiledBySourceYouControlled {
                    include_spells: true,
                });
            return Ok(true);
        }
        if ts.eat_phrase(&["attached", "to"])
            && let Ok(host) = try_parse(ts, parse_subject_ref)
        {
            flt.predicates
                .push(FilterPredicate::AttachedTo(Box::new(host)));
            return Ok(true);
        }
        if ts.eat_phrase(&["put", "into"])
            && let Ok(zr) = try_parse(ts, parse_zone_ref)
            && ts.eat_phrase(&["this", "way"])
        {
            flt.zones.push(zr);
            if zr.zone == ZoneKind::Hand {
                flt.predicates
                    .push(FilterPredicate::PutIntoHandThisWay { actor: None });
            } else {
                flt.predicates.push(FilterPredicate::AffectedByPriorAction(
                    PriorActionKind::DestroyedThisWay,
                ));
            }
            return Ok(true);
        }
        if ts.eat_phrase(&["discarded", "this", "way"]) {
            flt.predicates.push(FilterPredicate::AffectedByPriorAction(
                PriorActionKind::DiscardedThisWay,
            ));
            return Ok(true);
        }
        if ts.eat_phrase(&["blocked", "by"])
            && let Ok(blocker) = try_parse(ts, parse_subject_ref)
        {
            let this_turn = ts.eat_phrase(&["this", "turn"]);
            if !this_turn {
                let _ = ts.eat_phrase(&["this", "combat"]);
                flt.combat = Some(CombatState::Blocked);
            }
            flt.predicates
                .push(FilterPredicate::BlockedByTarget(Box::new(blocker)));
            return Ok(true);
        }
        const WAS_PRIOR_ACTIONS: &[(&[&[&str]], PriorActionKind)] = &[
            (
                &[&["exiled", "this", "way"]],
                PriorActionKind::ExiledThisWay,
            ),
            (
                &[&["returned", "this", "way"]],
                PriorActionKind::ReturnedThisWay,
            ),
            (
                &[&["tapped", "this", "way"]],
                PriorActionKind::TappedThisWay,
            ),
            (
                &[&["destroyed", "this", "way"]],
                PriorActionKind::DestroyedThisWay,
            ),
            (
                &[&["sacrificed", "this", "way"]],
                PriorActionKind::SacrificedThisWay,
            ),
            (
                &[&["revealed", "this", "way"]],
                PriorActionKind::RevealedThisWay,
            ),
            (&[&["cast", "this", "way"]], PriorActionKind::CastThisWay),
            (
                &[&["created", "this", "way"]],
                PriorActionKind::CreatedThisWay,
            ),
            (&[&["chosen", "this", "way"]], PriorActionKind::ThatMany),
            (
                &[&["milled", "this", "way"]],
                PriorActionKind::MilledThisWay,
            ),
            (
                &[&["goaded", "this", "way"]],
                PriorActionKind::GoadedThisWay,
            ),
            (
                &[&["countered", "this", "way"]],
                PriorActionKind::CounteredThisWay,
            ),
            (
                &[&["phased", "out", "this", "way"]],
                PriorActionKind::PhasedOutThisWay,
            ),
            (
                &[
                    &["dealt", "damage", "this", "way"],
                    &["dealt", "combat", "damage", "this", "way"],
                ],
                PriorActionKind::DealtDamageThisWay,
            ),
        ];
        if let Some(kind) = eat_phrase_groups(ts, WAS_PRIOR_ACTIONS) {
            flt.predicates
                .push(FilterPredicate::AffectedByPriorAction(kind));
            return Ok(true);
        }
        return Ok(false);
    }

    // `that had [become blocked by only ... | counter(s) put on it/them (this turn | this way)]`
    if ts.eat_word("had") {
        let bcp = ts.checkpoint();
        if ts.eat_phrase(&["become", "blocked", "by", "only"])
            && let Ok(subj) = try_parse(ts, parse_subject_ref)
            && matches!(
                subj,
                SubjectRef::SelfObject
                    | SubjectRef::Anaphora(AnaphoraRef::ThatCreature | AnaphoraRef::It)
            )
        {
            let this_combat = ts.eat_phrase(&["this", "combat"]);
            if !this_combat {
                let _ = ts.eat_phrase(&["this", "turn"]);
            }
            let blocker = ObjectFilter {
                predicates: vec![FilterPredicate::Exclude(Box::new(subj.clone()))],
                ..Default::default()
            };
            flt.predicates
                .push(FilterPredicate::BlockedByTarget(Box::new(subj)));
            flt.predicates.push(FilterPredicate::NotBlockedByOther {
                blocker: Box::new(blocker),
                this_combat,
            });
            return Ok(true);
        }
        ts.restore(bcp);
        let _ = ts.eat_any_phrase(&[&["one", "or", "more"], &["a"], &["an"]]);
        let ck = opt(ts, parse_counter_kind);
        if ts.eat_any_word(&["counter", "counters"]) {
            if ts.eat_any_phrase(&[
                &["put", "on", "them", "this", "turn"],
                &["put", "on", "it", "this", "turn"],
            ]) {
                flt.predicates
                    .push(FilterPredicate::PutCountersOnThisTurn { by: None, kind: ck });
                return Ok(true);
            }
            if ts.eat_any_phrase(&[
                &["put", "on", "them", "this", "way"],
                &["put", "on", "it", "this", "way"],
            ]) {
                flt.flags = flt.flags.union(FilterFlags::WITH_ANY_COUNTER);
                if let Some(kind) = ck {
                    flt.predicates.push(FilterPredicate::HasCounterKind(kind));
                }
                return Ok(true);
            }
        }
        return Ok(false);
    }
    {
        let hcp = ts.checkpoint();
        if ts.eat_phrase(&["hadn't", "become", "blocked", "by"])
            && let Ok(blocker_flt) = try_parse(ts, parse_object_filter)
        {
            let this_combat = ts.eat_phrase(&["this", "combat"]);
            if !this_combat {
                let _ = ts.eat_phrase(&["this", "turn"]);
            }
            flt.predicates.push(FilterPredicate::NotBlockedByOther {
                blocker: Box::new(blocker_flt),
                this_combat,
            });
            return Ok(true);
        }
        ts.restore(hcp);
    }
    // `that (you've|you|they've|they) put [one or more|a|an] [<kind>] counter(s) on this turn`
    {
        let pcp = ts.checkpoint();
        let actor = if ts.eat_any_word(&["you've", "you"]) {
            Some(PlayerRef::You)
        } else if ts.eat_any_word(&["they've", "they"]) {
            Some(PlayerRef::ThatPlayer)
        } else {
            None
        };
        if let Some(actor) = actor
            && ts.eat_word("put")
        {
            let _ = ts.eat_any_phrase(&[&["one", "or", "more"], &["a"], &["an"]]);
            let ck = opt(ts, parse_counter_kind);
            if ts.eat_any_word(&["counters", "counter"]) && ts.eat_phrase(&["on", "this", "turn"]) {
                flt.predicates.push(FilterPredicate::PutCountersOnThisTurn {
                    by: Some(actor),
                    kind: ck,
                });
                return Ok(true);
            }
        }
        ts.restore(pcp);
    }
    if ts.eat_word("convoked")
        && (ts.eat_word("it") || ts.eat_tilde() || ts.eat_phrase(&["this", "spell"]))
    {
        let _ = ts.eat_phrase(&["this", "turn"]);
        flt.predicates.push(FilterPredicate::ConvokedSelf);
        return Ok(true);
    }
    if ts.eat_word("saddled") && (ts.eat_word("it") || ts.eat_tilde()) {
        let _ = ts.eat_phrase(&["this", "turn"]);
        flt.predicates.push(FilterPredicate::SaddledSelfThisTurn);
        return Ok(true);
    }
    if ts.eat_phrase(&["fought", "this", "turn"]) {
        flt.predicates.push(FilterPredicate::FoughtThisTurn);
        return Ok(true);
    }
    if ts.eat_any_word(&["got", "received"]) && try_eat_has_most_votes(ts, flt) {
        return Ok(true);
    }
    {
        let mcp = ts.checkpoint();
        if ts.eat_any_word(&["could", "can"]) && ts.eat_word("produce") {
            if ts.eat_phrase(&["any", "type", "of", "mana"])
                && let Ok(subj) = try_parse(ts, parse_subject_ref)
                && ts.eat_any_word(&["could", "can"])
                && ts.eat_word("produce")
            {
                flt.predicates
                    .push(FilterPredicate::CouldProduceAnyManaOf(Box::new(subj)));
                return Ok(true);
            }
            if let Some(sym) = ts.next_mana() {
                flt.predicates.push(FilterPredicate::CouldProduceMana(sym));
                return Ok(true);
            }
        }
        ts.restore(mcp);
    }
    // `that (has|have) ...`
    if ts.eat_any_word(&["has", "have"]) {
        if ts.eat_phrase(&["been", "cast", "this", "turn"]) {
            flt.predicates.push(FilterPredicate::CastThisTurn);
            return Ok(true);
        }
        if ts.eat_phrase(&["been", "milled", "this", "turn"]) {
            flt.predicates.push(FilterPredicate::MilledThisTurn);
            return Ok(true);
        }
        if try_eat_banded_with_self(ts, flt) {
            return Ok(true);
        }
        if ts.eat_phrase(&["been", "activated", "this", "turn"]) {
            flt.predicates.push(FilterPredicate::ActivatedThisTurn);
            return Ok(true);
        }
        {
            let bcp = ts.checkpoint();
            if ts.eat_word("been") && try_eat_previously_dealt_damage_by(ts, flt) {
                return Ok(true);
            }
            ts.restore(bcp);
        }
        {
            let ccp = ts.checkpoint();
            let negated = ts.eat_word("not");
            if ts.eat_phrase(&["already", "been", "chosen", "for"])
                && (ts.eat_tilde() || ts.eat_word("it"))
            {
                flt.predicates.push(if negated {
                    FilterPredicate::NotAlreadyChosen
                } else {
                    FilterPredicate::AlreadyChosen
                });
                return Ok(true);
            }
            ts.restore(ccp);
        }
        if try_eat_mana_value_other_than_chosen(ts, flt) {
            return Ok(true);
        }
        if try_eat_mana_value_parity(ts, flt) {
            return Ok(true);
        }
        if try_eat_has_most_votes(ts, flt) {
            return Ok(true);
        }
        if try_eat_activated_ability_pred(ts, flt) {
            return Ok(true);
        }
        if try_eat_min_type_or_counter_pred(ts, flt) {
            return Ok(true);
        }
        if let Some(stat) = parse_single_stat_kind(ts)
            && let Ok((op, val)) = try_parse(ts, parse_stat_comparison)
        {
            push_stat_bound(flt, stat, op, val);
            return Ok(true);
        }
        if let Ok(ck) = try_parse(ts, parse_counter_kind)
            && ts.eat_any_word(&["counters", "counter"])
            && ts.eat_any_phrase(&[&["on", "them"], &["on", "it"]])
        {
            flt.flags = flt.flags.union(FilterFlags::WITH_ANY_COUNTER);
            flt.predicates.push(FilterPredicate::HasCounterKind(ck));
            return Ok(true);
        }
        return Ok(false);
    }
    if ts.eat_word("blocked")
        && (ts.eat_tilde() || ts.eat_word("it"))
        && ts.eat_any_phrase(&[&["this", "turn"], &["this", "combat"]])
    {
        flt.combat = Some(CombatState::BlockingSelf);
        return Ok(true);
    }
    if ts.eat_phrase(&["died", "this", "way"]) {
        flt.flags = flt.flags.union(FilterFlags::DIED_THIS_TURN);
        return Ok(true);
    }
    if ts.eat_any_phrase(&[
        &["targets", "a", "single", "player"],
        &["target", "a", "single", "player"],
    ]) {
        flt.predicates.push(FilterPredicate::TargetsSinglePlayer);
        return Ok(true);
    }
    if ts.eat_phrase(&["can", "target", "only"])
        && let Ok(tgt) = try_parse(ts, parse_object_filter)
    {
        flt.flags = flt.flags.union(FilterFlags::SINGLE_TARGET);
        flt.predicates
            .push(FilterPredicate::TargetsSubject(Box::new(
                SubjectRef::Group(Box::new(tgt)),
            )));
        return Ok(true);
    }
    {
        let ccp = ts.checkpoint();
        if ts.eat_any_word(&["can", "could"]) {
            if ts.eat_word("enchant")
                && let Ok(subj) = try_parse(ts, parse_subject_ref)
            {
                flt.predicates
                    .push(FilterPredicate::CanEnchant(Box::new(subj)));
                return Ok(true);
            }
            ts.restore(ccp);
            if ts.eat_any_word(&["can", "could"])
                && ts.eat_word("target")
                && let Ok(subj) = try_parse(ts, parse_subject_ref)
            {
                flt.predicates
                    .push(FilterPredicate::CouldTarget(Box::new(subj)));
                return Ok(true);
            }
        }
        ts.restore(ccp);
    }
    {
        let rcp = ts.checkpoint();
        if let Ok(subj) = try_parse(ts, parse_subject_ref) {
            if ts.eat_any_word(&["can", "could"]) {
                if ts.eat_word("enchant") {
                    flt.predicates
                        .push(FilterPredicate::CanBeEnchantedBy(Box::new(subj)));
                    return Ok(true);
                }
                if ts.eat_word("target") {
                    flt.predicates
                        .push(FilterPredicate::CouldBeTargetedBy(Box::new(subj)));
                    return Ok(true);
                }
                if ts.eat_phrase(&["be", "attached", "to"]) {
                    flt.predicates
                        .push(FilterPredicate::CanBeEnchantedBy(Box::new(subj)));
                    return Ok(true);
                }
            }
            if ts.eat_word("blocked")
                && ts.eat_any_phrase(&[&["this", "turn"], &["this", "combat"]])
            {
                flt.predicates
                    .push(FilterPredicate::BlockedBySubjectThisTurn(Box::new(subj)));
                return Ok(true);
            }
        }
        ts.restore(rcp);
    }
    // `that shares at least one creature type with <subj>`
    if ts.eat_any_phrase(&[
        &["shares", "at", "least", "one", "creature", "type", "with"],
        &["share", "at", "least", "one", "creature", "type", "with"],
    ]) && let Ok(ref_subj) = try_parse(ts, parse_subject_ref)
    {
        push_shares_property(flt, SharedProperty::CreatureType, ref_subj, false);
        return Ok(true);
    }
    if ts.eat_phrase(&["couldn't", "attack"]) {
        flt.predicates.push(FilterPredicate::CouldNotAttack);
        return Ok(true);
    }
    // `that entered [the battlefield] (since <owner> last turn ended | under <owner> control this turn)`
    if ts.eat_word("entered") {
        let _ = ts.eat_phrase(&["the", "battlefield"]);
        if let Some(p) = eat_phrase_table(
            ts,
            &[
                (&["since", "your", "last", "turn", "ended"], PlayerRef::You),
                (
                    &["since", "their", "last", "turn", "ended"],
                    PlayerRef::ThatPlayer,
                ),
                (
                    &["since", "that", "player's", "last", "turn", "ended"],
                    PlayerRef::ThatPlayer,
                ),
            ],
        ) {
            flt.predicates
                .push(FilterPredicate::EnteredSinceLastTurnEnded(p));
            return Ok(true);
        }
        const ENTERED_UNDER: &[(&[&[&str]], ControllerRelation)] = &[
            (
                &[&["under", "your", "control", "this", "turn"]],
                ControllerRelation::You,
            ),
            (
                &[
                    &["under", "an", "opponent's", "control", "this", "turn"],
                    &["under", "your", "opponents'", "control", "this", "turn"],
                ],
                ControllerRelation::Opponent,
            ),
            (
                &[
                    &["under", "their", "control", "this", "turn"],
                    &["under", "that", "player's", "control", "this", "turn"],
                ],
                ControllerRelation::ThatPlayer,
            ),
            (
                &[
                    &["under", "enchanted", "player's", "control", "this", "turn"],
                    &[
                        "under",
                        "enchanted",
                        "opponent's",
                        "control",
                        "this",
                        "turn",
                    ],
                ],
                ControllerRelation::EnchantedPlayer,
            ),
        ];
        if let Some(ctrl) = eat_phrase_groups(ts, ENTERED_UNDER) {
            flt.controller = Some(ctrl);
            flt.flags = flt.flags.union(FilterFlags::ENTERED_THIS_TURN);
            return Ok(true);
        }
    }
    Ok(false)
}

fn apply_controller_player_ref(flt: &mut ObjectFilter, p: PlayerRef) {
    let direct = match p {
        PlayerRef::You => Some(ControllerRelation::You),
        PlayerRef::TargetOpponent => Some(ControllerRelation::TargetOpponent),
        PlayerRef::TargetPlayer => Some(ControllerRelation::TargetPlayer),
        PlayerRef::EachOpponent | PlayerRef::EachOtherOpponent => {
            Some(ControllerRelation::Opponents)
        }
        PlayerRef::EachTeammate => Some(ControllerRelation::YourTeam),
        PlayerRef::AnyOpponent => Some(ControllerRelation::Opponent),
        PlayerRef::DefendingPlayer => Some(ControllerRelation::DefendingPlayer),
        PlayerRef::ActivePlayer => Some(ControllerRelation::ActivePlayer),
        PlayerRef::ChosenPlayer => Some(ControllerRelation::ChosenPlayer),
        PlayerRef::EnchantedPlayer => Some(ControllerRelation::EnchantedPlayer),
        PlayerRef::EachOtherPlayer => Some(ControllerRelation::NotYou),
        PlayerRef::PlayerToYourLeft => Some(ControllerRelation::PlayerToLeft),
        PlayerRef::PlayerToYourRight => Some(ControllerRelation::PlayerToRight),
        PlayerRef::ThatPlayer => Some(ControllerRelation::ThatPlayer),
        _ => None,
    };
    if let Some(ctrl) = direct {
        flt.controller = Some(ctrl);
    } else {
        flt.predicates
            .push(FilterPredicate::ControlledByPlayerRef(p));
    }
}

fn eat_optional_portion_qualifier(ts: &mut TokenStream<'_>) {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["some", "amount", "of"]) {
        let _ = ts.eat_comma();
        if ts.eat_phrase(&["or", "all", "of"]) {
            let _ = ts.eat_comma();
            return;
        }
    }
    ts.restore(cp);
}

fn try_eat_whose_mana_cost_payable_by_spent_x(
    ts: &mut TokenStream<'_>,
    flt: &mut ObjectFilter,
) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["whose", "mana", "cost"]) && ts.eat_phrase(&["could", "be", "paid", "by"]) {
        eat_optional_portion_qualifier(ts);
        if ts.eat_phrase(&["the", "mana"])
            && let Ok(payer) = try_parse(ts, parse_player_ref)
            && payer == PlayerRef::You
            && ts.eat_phrase(&["spent", "on"])
            && matches!(ts.next_mana(), Some(ManaSymbol::VariableX))
        {
            flt.predicates
                .push(FilterPredicate::ManaCostPayableBySpentX);
            return true;
        }
    }
    ts.restore(cp);
    false
}

fn try_eat_counter_put_not_removed_with_self(
    ts: &mut TokenStream<'_>,
    flt: &mut ObjectFilter,
) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_any_word(&["a", "an"])
        && let Ok(ck1) = try_parse(ts, parse_counter_kind)
        && ts.eat_word("counter")
        && ts.eat_phrase(&["was", "put", "onto", "with"])
        && (ts.eat_tilde() || ts.eat_word("it"))
        && ts.eat_phrase(&["but", "that"])
        && ts.eat_any_word(&["a", "an"])
        && let Ok(ck2) = try_parse(ts, parse_counter_kind)
        && ck1 == ck2
        && ts.eat_word("counter")
        && ts.eat_any_phrase(&[
            &["has", "not", "been", "removed"],
            &["hasn't", "been", "removed"],
        ])
        && ts.eat_phrase(&["from", "with"])
        && (ts.eat_tilde() || ts.eat_word("it"))
    {
        flt.predicates
            .push(FilterPredicate::CounterPutNotRemovedWithSelf(ck1));
        return true;
    }
    ts.restore(cp);
    false
}

fn try_eat_caused_guess_or_pile(ts: &mut TokenStream<'_>, flt: &mut ObjectFilter) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_word("caused") {
        let actor = if ts.eat_phrase(&["one", "or", "more", "players"])
            || ts.eat_phrase(&["a", "player"])
        {
            Some(PlayerRef::AnyPlayer)
        } else {
            try_parse(ts, parse_player_ref).ok()
        };
        if let Some(actor) = actor
            && ts.eat_any_phrase(&[
                &["to", "roll", "that", "die"],
                &["to", "roll", "a", "die"],
                &["to", "roll", "one", "or", "more", "dice"],
            ])
        {
            flt.predicates
                .push(FilterPredicate::CausedDieRoll { roller: actor });
            return true;
        }
        if let Some(actor) = actor
            && matches!(
                actor,
                PlayerRef::AnyPlayer
                    | PlayerRef::EachPlayer
                    | PlayerRef::AnyOpponent
                    | PlayerRef::EachOpponent
                    | PlayerRef::TargetPlayer
                    | PlayerRef::TargetOpponent
                    | PlayerRef::You
                    | PlayerRef::ThatPlayer
            )
            && ts.eat_phrase(&["to", "guess", "or"])
            && {
                let _ = ts.eat_word("to");
                ts.eat_word("group")
            }
            && let Ok(grouped) = try_parse(ts, parse_object_filter)
            && !grouped.is_empty()
            && ts.eat_phrase(&["into", "a", "pile"])
        {
            let _ = ts.eat_phrase(&["this", "turn"]);
            flt.predicates
                .push(FilterPredicate::CausedGuessOrPileThisTurn);
            return true;
        }
    }
    ts.restore(cp);
    false
}

fn player_ref_to_owner(p: PlayerRef) -> ControllerRelation {
    match p {
        PlayerRef::You => ControllerRelation::OwnerYou,
        PlayerRef::EachOpponent
        | PlayerRef::EachOtherOpponent
        | PlayerRef::AnyOpponent
        | PlayerRef::TargetOpponent => ControllerRelation::OwnerOpponent,
        PlayerRef::EnchantedPlayer => ControllerRelation::EnchantedPlayer,
        PlayerRef::EachOtherPlayer => ControllerRelation::NotYou,
        _ => ControllerRelation::OwnerThatPlayer,
    }
}
