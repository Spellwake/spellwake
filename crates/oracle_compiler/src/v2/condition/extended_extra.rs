//! Additional compositional [`ConditionExpr`] grammar families for `v2`.

use crate::ast::{
    CardTypeMask, ColorArity, CombatState, CompareOp, ControllerRelation, PlayerStatKind, StatKind,
};
use crate::v2::filter::{
    parse_counter_kind, parse_object_filter, parse_one_proper_card_name, parse_player_ref,
    parse_sticker_kind, parse_subject_ref, parse_zone_ref,
};
use crate::v2::ir::{
    AggregateOp, AnaphoraRef, ConditionExpr, ConditionFlag, Cost, CounterKind, DungeonName,
    EventCheckKind, FilterFlags, FilterPredicate, KeywordKind, ManaSymbol, ObjectFilter,
    ObjectStateKind, PlayerConditionKind, PlayerRef, PriorActionKind, SharedProperty,
    SubjectConditionKind, SubjectRef, TurnEventKind, ValueExpr, VarName, ZoneKind, ZoneOwner,
    ZoneRef,
};
use crate::v2::lexer::TokenKind;
use crate::v2::parser::{PResult, TokenStream, opt, try_parse};
use crate::v2::value::parse_value_expr;
use crate::vocab::lookup_color;

use super::{
    at_cond_boundary, cmp_cond, eat_optional_counter_kind, eat_prefix_cmp_op, eat_stat_kind,
    eat_suffix_cmp_op, eat_table, not_cond, obj_stat_val, player_check, player_stat_val,
    prior_event, to_min_u16,
};

/// Parse elided right-hand conjuncts following `and` in compound conditions.
pub(super) fn try_parse_elided_and_rhs(
    ts: &mut TokenStream<'_>,
    lhs_player: Option<PlayerRef>,
) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["have", "no", "cards", "in", "hand"]) {
        return Some(cmp_cond(
            player_stat_val(PlayerRef::You, PlayerStatKind::CardsInHand),
            CompareOp::Eq,
            ValueExpr::Const(0),
        ));
    }
    if ts.eat_any_phrase(&[&["don't", "control"], &["doesn't", "control"]])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && !flt.is_empty()
    {
        return Some(ConditionExpr::Not(Box::new(ConditionExpr::Controls {
            player: lhs_player.unwrap_or(PlayerRef::You),
            filter: Box::new(flt),
            min_count: 1,
        })));
    }
    ts.restore(cp);
    if ts.eat_any_phrase(&[
        &["haven't", "begun", "an", "extra", "turn", "this", "game"],
        &["hasn't", "begun", "an", "extra", "turn", "this", "game"],
    ]) {
        return Some(ConditionExpr::Not(Box::new(ConditionExpr::PlayerCheck {
            player: lhs_player.unwrap_or(PlayerRef::You),
            kind: crate::v2::ir::PlayerConditionKind::HasBegunExtraTurnThisGame,
        })));
    }
    ts.restore(cp);
    if ts.eat_any_word(&["has", "have"])
        && let Some(n) = ts.next_number(false)
    {
        let op = eat_suffix_cmp_op(ts, true, true);
        if ts.eat_any_phrase(&[&["cards", "in", "hand"], &["card", "in", "hand"]]) {
            return Some(cmp_cond(
                player_stat_val(
                    lhs_player.unwrap_or(PlayerRef::ThatPlayer),
                    PlayerStatKind::CardsInHand,
                ),
                op,
                ValueExpr::Const(n),
            ));
        }
    }
    ts.restore(cp);
    if let Some(player) = lhs_player {
        let neg = ts.eat_any_word(&["don't", "doesn't", "didn't"])
            || ts.eat_any_phrase(&[&["do", "not"], &["does", "not"], &["did", "not"]]);
        if let Some((cost, scale)) = try_parse_player_cost_clause(ts) {
            let base = ConditionExpr::PlayerPaysCost {
                player,
                cost: Box::new(cost),
                scale: scale.map(Box::new),
            };
            return Some(if neg { not_cond(base) } else { base });
        }
    }
    ts.restore(cp);
    None
}

/// Parse elided right-hand disjuncts following `or` in compound conditions.
pub(super) fn try_parse_elided_or_rhs(
    ts: &mut TokenStream<'_>,
    lhs_player: Option<PlayerRef>,
) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();
    if ts.eat_word("returned")
        && let Ok(mut flt) = try_parse(ts, parse_object_filter)
    {
        let zcp = ts.checkpoint();
        let dest_ok = if let Ok((dest, mods)) = try_parse(ts, crate::v2::filter::parse_zone_dest) {
            if mods == crate::v2::ir::EntryModifiers::default()
                && dest.library_position.is_none()
                && dest.library_order.is_none()
                && dest.under_control.is_none()
            {
                flt.zones.push(ZoneRef {
                    zone: dest.zone,
                    owner: dest.owner,
                });
                true
            } else {
                ts.restore(zcp);
                false
            }
        } else {
            true
        };
        if dest_ok && ts.eat_phrase(&["this", "way"]) {
            return Some(ConditionExpr::PriorActionMatched {
                action: PriorActionKind::ReturnedThisWay,
                filter: Box::new(flt),
            });
        }
    }
    ts.restore(cp);
    if let Some(player) = lhs_player {
        if ts.eat_word("cast")
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["this", "turn"])
        {
            return Some(ConditionExpr::PlayerTurnEvent {
                player,
                event: TurnEventKind::SpellCast,
                filter: Some(Box::new(flt)),
                min_count: 1,
            });
        }
        ts.restore(cp);
        if ts.eat_word("sacrificed")
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["this", "turn"])
        {
            return Some(ConditionExpr::SacrificedPermanentThisTurn {
                player,
                filter: Box::new(flt),
            });
        }
        ts.restore(cp);
    }
    None
}

/// Parse passive prior-action participle followed by optional zone destination and `this way`.
pub(super) fn eat_passive_prior_action_this_way(
    ts: &mut TokenStream<'_>,
) -> Option<(PriorActionKind, Option<ZoneRef>)> {
    let cp = ts.checkpoint();
    const PASSIVE_VERBS: &[(&[&str], PriorActionKind)] = &[
        (&["milled"], PriorActionKind::MilledThisWay),
        (&["exiled"], PriorActionKind::ExiledThisWay),
        (&["discarded"], PriorActionKind::DiscardedThisWay),
        (&["destroyed"], PriorActionKind::DestroyedThisWay),
        (&["revealed"], PriorActionKind::RevealedThisWay),
        (&["sacrificed"], PriorActionKind::SacrificedThisWay),
        (&["returned"], PriorActionKind::ReturnedThisWay),
        (&["tapped"], PriorActionKind::TappedThisWay),
        (&["created"], PriorActionKind::CreatedThisWay),
        (&["cast"], PriorActionKind::CastThisWay),
        (&["chosen"], PriorActionKind::ChosenThisWay),
    ];
    let action = eat_table(ts, PASSIVE_VERBS)?;
    let dest_zone = if action == PriorActionKind::ReturnedThisWay {
        crate::v2::parser::opt(ts, crate::v2::filter::parse_zone_dest).map(|(dest, _)| ZoneRef {
            zone: dest.zone,
            owner: dest.owner,
        })
    } else {
        None
    };
    if ts.eat_phrase(&["this", "way"]) {
        return Some((action, dest_zone));
    }
    ts.restore(cp);
    None
}

/// Parse a numeric comparison prefix (`at least N`, `fewer than N`, `exactly N`, `N or more`, `N or fewer`, `N or less`, `N`).
pub(super) fn parse_counted_prefix(ts: &mut TokenStream<'_>) -> Option<(CompareOp, i32)> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["fewer", "than"])
        && let Some(n) = ts.next_number(false)
    {
        return Some((CompareOp::Lt, n));
    }
    ts.restore(cp);
    if ts.eat_phrase(&["at", "least"])
        && let Some(n) = ts.next_number(false)
    {
        return Some((CompareOp::Ge, n));
    }
    ts.restore(cp);
    if ts.eat_word("exactly")
        && let Some(n) = ts.next_number(false)
    {
        return Some((CompareOp::Eq, n));
    }
    ts.restore(cp);
    if let Some(n) = ts.next_number(false) {
        let op = eat_suffix_cmp_op(ts, true, true);
        return Some((op, n));
    }
    ts.restore(cp);
    None
}

/// Parse bare color or color-arity adjective (`colorless`, `multicolored`, `red [or black]`).
pub(super) fn parse_color_or_arity_filter(ts: &mut TokenStream<'_>) -> Option<ObjectFilter> {
    let cp = ts.checkpoint();
    if ts.eat_word("colorless") {
        return Some(ObjectFilter {
            color_arity: Some(ColorArity::Colorless),
            ..Default::default()
        });
    }
    if ts.eat_word("colored") {
        return Some(ObjectFilter {
            color_arity: Some(ColorArity::Colored),
            ..Default::default()
        });
    }
    if ts.eat_word("multicolored") {
        return Some(ObjectFilter {
            color_arity: Some(ColorArity::Multicolored),
            ..Default::default()
        });
    }
    if ts.eat_word("monocolored") {
        return Some(ObjectFilter {
            color_arity: Some(ColorArity::Monocolored),
            ..Default::default()
        });
    }
    if let Some(w) = ts.peek_word()
        && let Some(mut mask) = lookup_color(&w.to_ascii_lowercase())
    {
        ts.next_word();
        loop {
            let ocp = ts.checkpoint();
            let had_comma = ts.eat_comma();
            let had_or = ts.eat_any_word(&["or", "and/or"]);
            if (had_comma || had_or)
                && let Some(nw) = ts.peek_word()
                && let Some(nc) = lookup_color(&nw.to_ascii_lowercase())
            {
                ts.next_word();
                mask = mask.union(nc);
                continue;
            }
            ts.restore(ocp);
            break;
        }
        return Some(ObjectFilter {
            any_colors: mask,
            ..Default::default()
        });
    }
    ts.restore(cp);
    None
}

/// Parse `the <ordinal> <spell_flt> [, the <ordinal> <spell_flt>, or ...] <player> ['ve/has] cast this turn`.
pub(super) fn parse_nth_spell_tail(
    ts: &mut TokenStream<'_>,
    subj: SubjectRef,
    negated: bool,
) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();
    const ORDINALS: &[(&[&str], u8)] = &[
        (&["first"], 1),
        (&["second"], 2),
        (&["third"], 3),
        (&["fourth"], 4),
        (&["fifth"], 5),
    ];
    let mut items: Vec<(u8, ObjectFilter)> = Vec::new();
    loop {
        if !ts.eat_word("the") {
            break;
        }
        let Some(ord) = eat_table(ts, ORDINALS) else {
            ts.restore(cp);
            return None;
        };
        let Ok(flt) = try_parse(ts, parse_object_filter) else {
            ts.restore(cp);
            return None;
        };
        if !flt.any_spell {
            ts.restore(cp);
            return None;
        }
        items.push((ord, flt));
        let sep_cp = ts.checkpoint();
        let had_comma = ts.eat_comma();
        let had_or = ts.eat_word("or");
        if (had_comma || had_or)
            && ts
                .peek_word()
                .is_some_and(|w| w.eq_ignore_ascii_case("the"))
        {
            continue;
        }
        ts.restore(sep_cp);
        break;
    }
    if items.is_empty() {
        ts.restore(cp);
        return None;
    }
    // `parse_object_filter` eagerly consumes trailing `you've cast this turn` (setting controller +
    // `AffectedByPriorAction(CastThisWay)`) or `you cast` (setting controller). Handle both cleanly!
    let mut consumed_this_turn = false;
    let caster_ctrl = if let Some((_, last_flt)) = items.last_mut()
        && last_flt.controller.is_some()
        && matches!(
            last_flt.predicates.last(),
            Some(
                FilterPredicate::AffectedByPriorAction(PriorActionKind::CastThisWay)
                    | FilterPredicate::CastByPlayerThisTurn(PlayerRef::You)
            )
        )
        && at_cond_boundary(ts)
    {
        last_flt.predicates.pop();
        consumed_this_turn = true;
        last_flt.controller
    } else if ts.eat_any_phrase(&[&["you've", "cast"], &["you", "cast"]]) {
        Some(ControllerRelation::You)
    } else if ts.eat_any_phrase(&[&["they've", "cast"], &["they", "cast"]]) {
        Some(ControllerRelation::ThatPlayer)
    } else if let Ok(p) = try_parse(ts, parse_player_ref)
        && ts.eat_any_phrase(&[&["has", "cast"], &["have", "cast"], &["cast"]])
    {
        match p {
            PlayerRef::You => Some(ControllerRelation::You),
            PlayerRef::AnyOpponent | PlayerRef::EachOpponent => Some(ControllerRelation::Opponent),
            PlayerRef::ThatPlayer => Some(ControllerRelation::ThatPlayer),
            PlayerRef::EnchantedPlayer => Some(ControllerRelation::EnchantedPlayer),
            _ => None,
        }
    } else if let Some((_, last_flt)) = items.last()
        && last_flt.controller.is_some()
    {
        last_flt.controller
    } else {
        ts.restore(cp);
        return None;
    };
    if !consumed_this_turn && !ts.eat_phrase(&["this", "turn"]) {
        ts.restore(cp);
        return None;
    }
    let mut expr_opt: Option<ConditionExpr> = None;
    for (ord, mut flt) in items {
        if flt.controller.is_none() {
            flt.controller = caster_ctrl;
        }
        flt.predicates
            .push(FilterPredicate::NthSpellCastThisTurn(ord));
        let item_cond = ConditionExpr::SubjectMatches {
            subject: Box::new(subj.clone()),
            filter: Box::new(flt),
        };
        expr_opt = Some(match expr_opt {
            None => item_cond,
            Some(prev) => ConditionExpr::Or(Box::new(prev), Box::new(item_cond)),
        });
    }
    let base = expr_opt?;
    Some(if negated { not_cond(base) } else { base })
}

#[allow(clippy::too_many_lines)]
pub(super) fn parse_extended_extra(ts: &mut TokenStream<'_>) -> PResult<ConditionExpr> {
    // 1. Life-rank, exact hand-size disjunction, and prior-action checks
    {
        let lcp = ts.checkpoint();
        if ts.eat_phrase(&["you", "have", "the", "most", "life"])
            && ts.eat_any_phrase(&[
                &["or", "are", "tied", "for", "the", "most", "life"],
                &["or", "are", "tied", "for", "most", "life"],
            ])
        {
            return Ok(player_check(
                PlayerRef::You,
                PlayerConditionKind::NoOpponentHasMoreLifeThan,
            ));
        }
        ts.restore(lcp);
    }
    {
        let hcp = ts.checkpoint();
        if ts.eat_phrase(&["they", "have", "exactly"])
            && let Some(n1) = ts.next_number(false)
            && ts.eat_phrase(&["or", "exactly"])
            && let Some(n2) = ts.next_number(false)
            && ts.eat_phrase(&["cards", "in", "hand"])
        {
            return Ok(ConditionExpr::Or(
                Box::new(cmp_cond(
                    player_stat_val(PlayerRef::ThatPlayer, PlayerStatKind::CardsInHand),
                    CompareOp::Eq,
                    ValueExpr::Const(n1),
                )),
                Box::new(cmp_cond(
                    player_stat_val(PlayerRef::ThatPlayer, PlayerStatKind::CardsInHand),
                    CompareOp::Eq,
                    ValueExpr::Const(n2),
                )),
            ));
        }
        ts.restore(hcp);
    }

    // 2. Additional-cost and colored-mana-spent conditions
    if ts.eat_any_phrase(&[
        &["her", "additional", "cost", "was", "paid"],
        &["his", "additional", "cost", "was", "paid"],
        &["its", "additional", "cost", "was", "paid"],
        &["the", "additional", "cost", "was", "paid"],
        &["an", "additional", "cost", "was", "paid"],
    ]) {
        return Ok(ConditionExpr::Flag(ConditionFlag::AdditionalCostPaid));
    }
    if ts.eat_any_phrase(&[
        &["her", "additional", "cost", "wasn't", "paid"],
        &["his", "additional", "cost", "wasn't", "paid"],
        &["its", "additional", "cost", "wasn't", "paid"],
        &["the", "additional", "cost", "wasn't", "paid"],
        &["an", "additional", "cost", "wasn't", "paid"],
    ]) {
        return Ok(not_cond(ConditionExpr::Flag(
            ConditionFlag::AdditionalCostPaid,
        )));
    }
    {
        let ccp = ts.checkpoint();
        let exact = ts.eat_word("exactly");
        if let Some(n) = ts.next_number(false) {
            let or_more = !exact && ts.eat_phrase(&["or", "more"]);
            if (exact || or_more)
                && ts.eat_phrase(&["colors", "of", "mana", "were", "spent", "to"])
                && ts.eat_any_phrase(&[&["activate", "this", "ability"], &["cast", "it"]])
            {
                return Ok(cmp_cond(
                    ValueExpr::ColorsOfManaSpent,
                    if exact { CompareOp::Eq } else { CompareOp::Ge },
                    ValueExpr::Const(n),
                ));
            }
        }
        ts.restore(ccp);
    }

    // 3. Damage-source and group-state checks
    {
        let ccp = ts.checkpoint();
        if ts.eat_phrase(&["any", "of", "that", "damage", "was", "dealt", "by"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
        {
            return Ok(ConditionExpr::PriorActionMatched {
                action: PriorActionKind::DealtDamageThisWay,
                filter: Box::new(flt),
            });
        }
        ts.restore(ccp);
    }
    if ts.eat_phrase(&["any", "of", "them", "are", "suspected"]) {
        return Ok(ConditionExpr::SubjectMatches {
            subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::Them)),
            filter: Box::new(ObjectFilter {
                flags: FilterFlags::SUSPECTED,
                ..Default::default()
            }),
        });
    }
    if ts.eat_phrase(&[
        "the", "last", "card", "exiled", "isn't", "a", "land", "card",
    ]) {
        return Ok(not_cond(ConditionExpr::SubjectMatches {
            subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::TheExiledCard)),
            filter: Box::new(ObjectFilter {
                any_types: CardTypeMask::LAND,
                ..Default::default()
            }),
        }));
    }
    {
        let hcp = ts.checkpoint();
        if ts.eat_phrase(&["that", "permanent", "or", "card", "has"])
            && ts.eat_any_word(&["a", "an"])
            && let Ok(ck) = try_parse(ts, parse_counter_kind)
            && ts.eat_phrase(&["counter", "on", "it"])
        {
            return Ok(ConditionExpr::SubjectCheck {
                subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::ThatPermanent)),
                kind: SubjectConditionKind::HasCounters(Some(ck)),
            });
        }
        ts.restore(hcp);
        if ts.eat_phrase(&["the", "exploited", "creature", "had", "power"])
            && let Some(n) = ts.next_number(false)
            && ts.eat_any_phrase(&[&["or", "greater"], &["or", "more"]])
        {
            return Ok(cmp_cond(
                obj_stat_val(
                    SubjectRef::Anaphora(AnaphoraRef::SacrificedObject),
                    StatKind::Power,
                ),
                CompareOp::Ge,
                ValueExpr::Const(n),
            ));
        }
        ts.restore(hcp);
    }

    // 4. Subject-headed and compositional predicates
    if ts.eat_phrase(&["you", "revealed", "it", "this", "way"]) {
        return Ok(prior_event(PriorActionKind::RevealedThisWay));
    }
    {
        let cp = ts.checkpoint();
        if let Ok(subj) = try_parse(ts, parse_subject_ref) {
            if ts.eat_phrase(&["blocked", "or", "was", "blocked", "by"])
                && let Ok(other) = try_parse(ts, parse_object_filter)
                && ts.eat_phrase(&["this", "turn"])
            {
                return Ok(ConditionExpr::SubjectCombatWith {
                    subject: Box::new(subj),
                    other: Box::new(other),
                });
            }
            if ts.eat_any_phrase(&[&["was", "all", "colors"], &["is", "all", "colors"]]) {
                return Ok(cmp_cond(
                    ValueExpr::ColorCount(Box::new(subj)),
                    CompareOp::Ge,
                    ValueExpr::Const(5),
                ));
            }
            if ts.eat_any_phrase(&[
                &["is", "the", "chosen", "type"],
                &["was", "the", "chosen", "type"],
            ]) {
                return Ok(ConditionExpr::SubjectMatches {
                    subject: Box::new(subj),
                    filter: Box::new(ObjectFilter {
                        predicates: vec![FilterPredicate::OfChosenCreatureType],
                        ..Default::default()
                    }),
                });
            }
        }
        ts.restore(cp);
        // `<flt1> or <flt2> (was|were|is|are) (destroyed|exiled) this way`
        if let Ok(f1) = try_parse(ts, parse_object_filter)
            && ts.eat_word("or")
            && let Ok(f2) = try_parse(ts, parse_object_filter)
            && ts.eat_any_word(&["was", "were", "is", "are"])
        {
            const OR_ACTS: &[(&[&str], PriorActionKind)] = &[
                (
                    &["destroyed", "this", "way"],
                    PriorActionKind::DestroyedThisWay,
                ),
                (&["exiled", "this", "way"], PriorActionKind::ExiledThisWay),
            ];
            if let Some(action) = eat_table(ts, OR_ACTS) {
                return Ok(ConditionExpr::PriorActionMatched {
                    action,
                    filter: Box::new(ObjectFilter {
                        predicates: vec![FilterPredicate::AnyOf(vec![f1, f2])],
                        ..Default::default()
                    }),
                });
            }
        }
        ts.restore(cp);
        // `<N> or more <flt> (were|was) returned this way`
        if let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["or", "more"])
            && let Ok(mut flt) = try_parse(ts, parse_object_filter)
            && ts.eat_any_word(&["were", "was"])
            && ts.eat_phrase(&["returned", "this", "way"])
        {
            flt.predicates.push(FilterPredicate::AffectedByPriorAction(
                PriorActionKind::ReturnedThisWay,
            ));
            return Ok(cmp_cond(
                ValueExpr::Count(Box::new(flt)),
                CompareOp::Ge,
                ValueExpr::Const(n),
            ));
        }
        ts.restore(cp);
        // `you searched for <flt> [that doesn't have (that|the chosen) name]`
        if ts.eat_phrase(&["you", "searched", "for"])
            && let Ok(mut flt) = try_parse(ts, parse_object_filter)
        {
            if ts.eat_any_phrase(&[
                &["that", "doesn't", "have", "that", "name"],
                &["that", "doesn't", "have", "the", "chosen", "name"],
            ]) {
                flt.predicates
                    .push(FilterPredicate::Exclude(Box::new(SubjectRef::Group(
                        Box::new(ObjectFilter {
                            predicates: vec![FilterPredicate::OfChosenName],
                            ..Default::default()
                        }),
                    ))));
            }
            return Ok(ConditionExpr::PriorActionMatched {
                action: PriorActionKind::SearchedThisWay,
                filter: Box::new(flt),
            });
        }
        ts.restore(cp);
        // `you've cast <flt1> and <flt2> this turn`
        if ts.eat_any_phrase(&[&["you've", "cast"], &["you", "cast"]])
            && let Ok(f1) = try_parse(ts, parse_object_filter)
            && ts.eat_word("and")
            && let Ok(f2) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["this", "turn"])
        {
            return Ok(ConditionExpr::And(
                Box::new(ConditionExpr::PlayerTurnEvent {
                    player: PlayerRef::You,
                    event: TurnEventKind::SpellCast,
                    filter: Some(Box::new(f1)),
                    min_count: 1,
                }),
                Box::new(ConditionExpr::PlayerTurnEvent {
                    player: PlayerRef::You,
                    event: TurnEventKind::SpellCast,
                    filter: Some(Box::new(f2)),
                    min_count: 1,
                }),
            ));
        }
        ts.restore(cp);
        // `<player> controls more <flt> than each other player` / `has more life than each other player`
        if let Ok(player) = try_parse(ts, parse_player_ref) {
            let p_after = ts.checkpoint();
            if ts.eat_any_phrase(&[&["controls", "more"], &["control", "more"]])
                && let Ok(flt) = try_parse(ts, parse_object_filter)
                && ts.eat_phrase(&["than", "each", "other", "player"])
            {
                return Ok(ConditionExpr::ControlsMoreThan {
                    player,
                    other: PlayerRef::EachOtherPlayer,
                    filter: Box::new(flt),
                });
            }
            ts.restore(p_after);
            if ts.eat_any_phrase(&[
                &["has", "more", "life", "than", "each", "other", "player"],
                &["have", "more", "life", "than", "each", "other", "player"],
            ]) {
                return Ok(cmp_cond(
                    player_stat_val(player, PlayerStatKind::LifeTotal),
                    CompareOp::Gt,
                    player_stat_val(PlayerRef::EachOtherPlayer, PlayerStatKind::LifeTotal),
                ));
            }
        }
        ts.restore(cp);
        // `<N> or more <flt> have (a|an) <kind> counter on them`
        if let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["or", "more"])
            && let Ok(mut flt) = try_parse(ts, parse_object_filter)
            && ts.eat_any_word(&["have", "has"])
            && ts.eat_any_word(&["a", "an"])
            && let Ok(kind) = try_parse(ts, parse_counter_kind)
            && ts.eat_any_word(&["counter", "counters"])
            && ts.eat_any_phrase(&[&["on", "them"], &["on", "it"]])
        {
            flt.predicates.push(FilterPredicate::HasCounterKind(kind));
            return Ok(cmp_cond(
                ValueExpr::Count(Box::new(flt)),
                CompareOp::Ge,
                ValueExpr::Const(n),
            ));
        }
        ts.restore(cp);
        // `a creature card was put into your graveyard [from anywhere] this turn`
        if ts.eat_phrase(&["a", "creature", "card", "was", "put", "into"])
            && let Ok(z) = try_parse(ts, parse_zone_ref)
            && z.zone == ZoneKind::Graveyard
            && z.owner == ZoneOwner::You
        {
            let _ = ts.eat_phrase(&["from", "anywhere"]);
            if ts.eat_phrase(&["this", "turn"]) {
                return Ok(ConditionExpr::Flag(
                    ConditionFlag::CreatureCardPutIntoGraveyardThisTurn,
                ));
            }
        }
        ts.restore(cp);
        // `you revealed <f1> or (controlled|chose) <f2> as you cast ~`
        if ts.eat_phrase(&["you", "revealed"])
            && let Ok(f1) = try_parse(ts, parse_object_filter)
            && ts.eat_word("or")
        {
            let is_chose = ts.eat_word("chose");
            if (is_chose || ts.eat_word("controlled"))
                && let Ok(f2) = try_parse(ts, parse_object_filter)
            {
                let _ = ts.eat_phrase(&["as", "you", "cast"]) && ts.eat_tilde();
                let rhs = if is_chose {
                    ConditionExpr::PriorActionMatched {
                        action: PriorActionKind::ChosenThisWay,
                        filter: Box::new(f2),
                    }
                } else {
                    ConditionExpr::Controls {
                        player: PlayerRef::You,
                        filter: Box::new(f2),
                        min_count: 1,
                    }
                };
                return Ok(ConditionExpr::Or(
                    Box::new(ConditionExpr::PriorActionMatched {
                        action: PriorActionKind::RevealedThisWay,
                        filter: Box::new(f1),
                    }),
                    Box::new(rhs),
                ));
            }
        }
        ts.restore(cp);
        // `the {M} cost was paid`
        if ts.eat_word("the")
            && let Some(mc) = ts.eat_mana_cost()
            && ts.eat_phrase(&["cost", "was", "paid"])
        {
            return Ok(ConditionExpr::EventCheck(EventCheckKind::ManaCostSpent(mc)));
        }
        ts.restore(cp);
        // `<player> control(s) exactly <N> <flt>`
        if let Ok(player) = try_parse(ts, parse_player_ref)
            && ts.eat_any_word(&["control", "controls"])
            && ts.eat_word("exactly")
            && let Some(n) = ts.next_number(false)
            && let Ok(mut flt) = try_parse(ts, parse_object_filter)
        {
            if flt.controller.is_none() {
                flt.controller = match player {
                    PlayerRef::You => Some(ControllerRelation::You),
                    PlayerRef::AnyOpponent | PlayerRef::EachOpponent => {
                        Some(ControllerRelation::Opponent)
                    }
                    PlayerRef::ThatPlayer => Some(ControllerRelation::ThatPlayer),
                    PlayerRef::EnchantedPlayer => Some(ControllerRelation::EnchantedPlayer),
                    _ => None,
                };
            }
            return Ok(cmp_cond(
                ValueExpr::Count(Box::new(flt)),
                CompareOp::Eq,
                ValueExpr::Const(n),
            ));
        }
        ts.restore(cp);
        // `a/an <flt> was put into <graveyard> from the battlefield this turn`
        if ts.eat_any_word(&["a", "an"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["was", "put", "into"])
            && let Ok(z) = try_parse(ts, parse_zone_ref)
            && z.zone == ZoneKind::Graveyard
            && ts.eat_phrase(&["from", "the", "battlefield", "this", "turn"])
        {
            return Ok(ConditionExpr::PlayerTurnEvent {
                player: PlayerRef::AnyPlayer,
                event: TurnEventKind::CreatureDied,
                filter: Some(Box::new(flt)),
                min_count: 1,
            });
        }
        ts.restore(cp);
        // `your team controls <flt>` / `your team gained life this turn`
        if ts.eat_phrase(&["your", "team", "controls"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
        {
            return Ok(ConditionExpr::Controls {
                player: PlayerRef::You,
                filter: Box::new(flt),
                min_count: 1,
            });
        }
        ts.restore(cp);
        if ts.eat_phrase(&["your", "team", "gained", "life", "this", "turn"]) {
            return Ok(ConditionExpr::PlayerTurnEvent {
                player: PlayerRef::You,
                event: TurnEventKind::LifeGained,
                filter: None,
                min_count: 1,
            });
        }
        ts.restore(cp);
        // `it entered [the battlefield] under your control`
        if ts.eat_phrase(&["it", "entered"]) {
            let _ = ts.eat_phrase(&["the", "battlefield"]);
            if ts.eat_phrase(&["under", "your", "control"]) {
                return Ok(ConditionExpr::And(
                    Box::new(ConditionExpr::SubjectCheck {
                        subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::It)),
                        kind: SubjectConditionKind::EnteredThisTurn,
                    }),
                    Box::new(ConditionExpr::ControlsSubject {
                        player: PlayerRef::You,
                        subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::It)),
                    }),
                ));
            }
        }
        ts.restore(cp);
        // `you return(ed) [<N> or more] <flt> [to <zone>] this way`
        if ts.eat_any_phrase(&[&["you", "return"], &["you", "returned"]]) {
            let min_n = if let Some(n) = ts.next_number(false)
                && ts.eat_phrase(&["or", "more"])
            {
                Some(n)
            } else {
                None
            };
            if let Ok(mut flt) = try_parse(ts, parse_object_filter) {
                let _ = crate::v2::parser::opt(ts, crate::v2::filter::parse_zone_dest);
                if ts.eat_phrase(&["this", "way"]) {
                    if let Some(n) = min_n {
                        flt.predicates.push(FilterPredicate::AffectedByPriorAction(
                            PriorActionKind::ReturnedThisWay,
                        ));
                        return Ok(cmp_cond(
                            ValueExpr::Count(Box::new(flt)),
                            CompareOp::Ge,
                            ValueExpr::Const(n),
                        ));
                    }
                    return Ok(ConditionExpr::PriorActionMatched {
                        action: PriorActionKind::ReturnedThisWay,
                        filter: Box::new(flt),
                    });
                }
            }
        }
        ts.restore(cp);
        // `you're attacking <N> or more opponents`
        if ts.eat_phrase(&["you're", "attacking"])
            && let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["or", "more", "opponents"])
        {
            return Ok(cmp_cond(
                ValueExpr::CountPlayersWithCondition {
                    opponents_only: true,
                    condition: Box::new(ConditionExpr::Controls {
                        player: PlayerRef::You,
                        filter: Box::new(ObjectFilter {
                            any_types: CardTypeMask::CREATURE,
                            combat: Some(crate::ast::CombatState::Attacking),
                            ..Default::default()
                        }),
                        min_count: 1,
                    }),
                },
                CompareOp::Ge,
                ValueExpr::Const(n),
            ));
        }
        ts.restore(cp);
        // `you won` (clash / coin flip)
        if ts.eat_phrase(&["you", "won"]) {
            let _ = ts.eat_any_phrase(&[&["the", "clash"], &["the", "flip"]]);
            return Ok(ConditionExpr::Flag(ConditionFlag::WonCoinFlip));
        }
        ts.restore(cp);
        // `it devoured a creature`
        if (ts.eat_word("it") || ts.eat_tilde()) && ts.eat_phrase(&["devoured", "a", "creature"]) {
            return Ok(ConditionExpr::EventCheck(EventCheckKind::KeywordCostPaid(
                KeywordKind::Devour,
            )));
        }
        ts.restore(cp);
        // `~ or another <flt> entered [the battlefield] under your control this turn`
        if ts.eat_tilde()
            && ts.eat_phrase(&["or", "another"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && ts.eat_word("entered")
        {
            let _ = ts.eat_phrase(&["the", "battlefield"]);
            if ts.eat_phrase(&["under", "your", "control", "this", "turn"]) {
                return Ok(ConditionExpr::PermanentEnteredThisTurn {
                    filter: Box::new(flt),
                    controller: PlayerRef::You,
                    min_count: 1,
                });
            }
        }
        ts.restore(cp);
        // `you've sacrificed <flt> this turn` / `you sacrificed <flt> this turn`
        if ts.eat_any_phrase(&[&["you've", "sacrificed"], &["you", "sacrificed"]])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["this", "turn"])
        {
            return Ok(ConditionExpr::SacrificedPermanentThisTurn {
                player: PlayerRef::You,
                filter: Box::new(flt),
            });
        }
        ts.restore(cp);
        // `<player>'s life total is less than [or equal to] half their/your starting life total`
        {
            let player_opt = if ts.eat_phrase(&["a", "player's"]) {
                Some(PlayerRef::AnyPlayer)
            } else if ts.eat_phrase(&["that", "player's"]) || ts.eat_word("their") {
                Some(PlayerRef::ThatPlayer)
            } else if ts.eat_phrase(&["an", "opponent's"]) {
                Some(PlayerRef::AnyOpponent)
            } else if ts.eat_phrase(&["each", "opponent's"]) {
                Some(PlayerRef::EachOpponent)
            } else if ts.eat_phrase(&["target", "opponent's"]) {
                Some(PlayerRef::TargetOpponent)
            } else if ts.eat_phrase(&["target", "player's"]) {
                Some(PlayerRef::TargetPlayer)
            } else if ts.eat_phrase(&["defending", "player's"]) {
                Some(PlayerRef::DefendingPlayer)
            } else if ts.eat_any_phrase(&[&["enchanted", "player's"], &["enchanted", "opponent's"]])
            {
                Some(PlayerRef::EnchantedPlayer)
            } else if ts.eat_word("your") {
                Some(PlayerRef::You)
            } else {
                None
            };
            if let Some(player) = player_opt
                && ts.eat_phrase(&["life", "total", "is"])
                && let Some(op) = super::eat_prefix_cmp_op(ts, false, false)
                && matches!(op, CompareOp::Le | CompareOp::Lt)
                && ts.eat_word("half")
                && ts.eat_any_word(&["their", "your"])
                && ts.eat_phrase(&["starting", "life", "total"])
            {
                let kind = if op == CompareOp::Lt {
                    PlayerConditionKind::LifeLessThanHalfStarting
                } else {
                    PlayerConditionKind::LifeAtMostHalfStarting
                };
                return Ok(ConditionExpr::PlayerCheck { player, kind });
            }
        }
        ts.restore(cp);
    }

    if let Some(cond) = parse_pillar5_complex_conditions(ts) {
        return Ok(cond);
    }
    if let Some(cond) = parse_wave2_complex_conditions(ts) {
        return Ok(cond);
    }
    if let Some(cond) = parse_counted_prior_action_condition(ts) {
        return Ok(cond);
    }
    if let Some(cond) = parse_life_and_damage_this_way_condition(ts) {
        return Ok(cond);
    }
    if let Some(cond) = parse_die_roll_condition(ts) {
        return Ok(cond);
    }
    if let Some(cond) = parse_combat_and_source_damage_condition(ts) {
        return Ok(cond);
    }
    if let Some(cond) = parse_stat_and_relational_extra_condition(ts) {
        return Ok(cond);
    }
    if let Some(cond) = parse_player_pays_cost_condition(ts) {
        return Ok(cond);
    }

    Err(ts.err("expected boolean condition expression"))
}

/// Parse counted passive prior-action conditions (`eight or more cards were returned to your hand this way`,
/// `two or more cards are exiled this way`)
/// and counted reveal conditions (`you reveal three cards with different names`).
fn parse_counted_prior_action_condition(ts: &mut TokenStream<'_>) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();
    if let Some((op, n)) = parse_counted_prefix(ts)
        && let Ok(mut flt) = try_parse(ts, parse_object_filter)
        && ts.eat_any_word(&["was", "were", "is", "are"])
        && let Some((action, dest_zone)) = eat_passive_prior_action_this_way(ts)
    {
        if let Some(z) = dest_zone
            && flt.zones.is_empty()
        {
            flt.zones.push(z);
        }
        flt.predicates
            .push(FilterPredicate::AffectedByPriorAction(action));
        return Some(cmp_cond(
            ValueExpr::Count(Box::new(flt)),
            op,
            ValueExpr::Const(n),
        ));
    }
    ts.restore(cp);

    // `you reveal(ed) <count_cmp> <flt>` (e.g. `you reveal three cards with different names`)
    if ts.eat_word("you")
        && ts.eat_any_word(&["reveal", "revealed"])
        && let Some((op, n)) = parse_counted_prefix(ts)
        && let Ok(mut flt) = try_parse(ts, parse_object_filter)
        && at_cond_boundary(ts)
    {
        flt.predicates.push(FilterPredicate::AffectedByPriorAction(
            PriorActionKind::RevealedThisWay,
        ));
        return Some(cmp_cond(
            ValueExpr::Count(Box::new(flt)),
            op,
            ValueExpr::Const(n),
        ));
    }
    ts.restore(cp);
    None
}

/// Parse life-lost/gained-this-way and excess damage-this-way conditions.
fn parse_life_and_damage_this_way_condition(ts: &mut TokenStream<'_>) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["no", "life"]) && ts.eat_any_word(&["is", "was"]) {
        if ts.eat_phrase(&["lost", "this", "way"]) {
            return Some(not_cond(prior_event(PriorActionKind::LifeLostThisWay)));
        }
        if ts.eat_phrase(&["gained", "this", "way"]) {
            return Some(not_cond(prior_event(PriorActionKind::LifeGainedThisWay)));
        }
    }
    ts.restore(cp);

    if ts.eat_word("you") {
        let neg = ts.eat_any_word(&["didn't", "don't"]);
        let kind_opt = if ts.eat_any_word(&["lost", "lose"]) {
            Some(PriorActionKind::LifeLostThisWay)
        } else if ts.eat_any_word(&["gained", "gain"]) {
            Some(PriorActionKind::LifeGainedThisWay)
        } else {
            None
        };
        if let Some(kind) = kind_opt {
            let _ = ts.eat_word("any");
            let count_cmp = if neg { None } else { parse_counted_prefix(ts) };
            if ts.eat_phrase(&["life", "this", "way"]) {
                if let Some((op, n)) = count_cmp {
                    return Some(cmp_cond(
                        ValueExpr::PriorActionCount(kind),
                        op,
                        ValueExpr::Const(n),
                    ));
                }
                let base = prior_event(kind);
                return Some(if neg { not_cond(base) } else { base });
            }
        }
    }
    ts.restore(cp);

    // `<flt> [the opponent controls] (is|was) dealt excess damage this way`
    if let Ok(mut flt) = try_parse(ts, parse_object_filter) {
        if ts.eat_phrase(&["the", "opponent", "controls"]) {
            flt.controller = Some(ControllerRelation::Opponent);
        }
        if ts.eat_any_word(&["is", "was"])
            && ts.eat_phrase(&["dealt", "excess", "damage", "this", "way"])
        {
            return Some(ConditionExpr::PriorActionMatched {
                action: PriorActionKind::ExcessDamageThisWay,
                filter: Box::new(flt),
            });
        }
    }
    ts.restore(cp);
    None
}

/// Parse die-roll result threshold conditions (`the roll was 4 or higher`, `you rolled 6 or higher`).
fn parse_die_roll_condition(ts: &mut TokenStream<'_>) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();
    let matched_head = ts.eat_any_phrase(&[
        &["the", "roll", "was"],
        &["the", "roll", "is"],
        &["the", "result", "was"],
        &["the", "result", "is"],
        &["that", "result", "was"],
        &["that", "result", "is"],
    ]) || (ts.eat_any_phrase(&[&["you", "rolled"], &["you", "roll"]]) && {
        let _ = ts.eat_any_word(&["a", "an"]);
        true
    });
    if matched_head {
        if let Some(n) = ts.next_number(false) {
            let op = if ts.eat_any_phrase(&[&["or", "higher"], &["or", "greater"], &["or", "more"]])
            {
                CompareOp::Ge
            } else if ts.eat_any_phrase(&[&["or", "lower"], &["or", "less"], &["or", "fewer"]]) {
                CompareOp::Le
            } else {
                CompareOp::Eq
            };
            if at_cond_boundary(ts) {
                return Some(cmp_cond(
                    ValueExpr::PriorActionCount(PriorActionKind::DieRollResult),
                    op,
                    ValueExpr::Const(n),
                ));
            }
        } else {
            let cmp_op = if ts.eat_phrase(&["equal", "to", "or", "greater", "than"]) {
                Some(CompareOp::Ge)
            } else if ts.eat_phrase(&["equal", "to", "or", "less", "than"]) {
                Some(CompareOp::Le)
            } else if ts.eat_phrase(&["greater", "than"]) {
                Some(CompareOp::Gt)
            } else if ts.eat_phrase(&["less", "than"]) {
                Some(CompareOp::Lt)
            } else if ts.eat_phrase(&["equal", "to"]) {
                Some(CompareOp::Eq)
            } else {
                None
            };
            if let Some(op) = cmp_op {
                let rhs_cp = ts.checkpoint();
                let rhs = if ts.eat_tilde() && {
                    let _ = ts.eat_word("'s");
                    ts.eat_phrase(&["mana", "value"])
                } {
                    Some(ValueExpr::ObjectStat {
                        subject: Box::new(SubjectRef::SelfObject),
                        stat: StatKind::ManaValue,
                    })
                } else {
                    ts.restore(rhs_cp);
                    try_parse(ts, crate::v2::value::parse_value_expr).ok()
                };
                if let Some(rhs) = rhs
                    && at_cond_boundary(ts)
                {
                    return Some(cmp_cond(
                        ValueExpr::PriorActionCount(PriorActionKind::DieRollResult),
                        op,
                        rhs,
                    ));
                }
            }
        }
    }
    ts.restore(cp);

    // `(one or more opponents | one or more players | <player>) (had|has|have) the (highest|lowest) result [or tied for ...]`
    let player_opt = if ts.eat_phrase(&["one", "or", "more", "opponents"]) {
        Some(PlayerRef::AnyOpponent)
    } else if ts.eat_phrase(&["one", "or", "more", "players"]) {
        Some(PlayerRef::AnyPlayer)
    } else if let Ok(player) = try_parse(ts, parse_player_ref)
        && matches!(
            player,
            PlayerRef::You
                | PlayerRef::AnyOpponent
                | PlayerRef::EachOpponent
                | PlayerRef::ThatPlayer
                | PlayerRef::AnyPlayer
        )
    {
        Some(player)
    } else {
        None
    };
    if let Some(player) = player_opt
        && ts.eat_any_word(&["had", "has", "have"])
        && let Some(highest) = if ts.eat_phrase(&["the", "highest", "result"]) {
            Some(true)
        } else if ts.eat_phrase(&["the", "lowest", "result"]) {
            Some(false)
        } else {
            None
        }
    {
        let tied_ok = if highest {
            ts.eat_any_phrase(&[
                &["or", "tied", "for", "the", "highest", "result"],
                &["or", "tied", "for", "the", "highest"],
                &["or", "tied", "for", "highest"],
            ])
        } else {
            ts.eat_any_phrase(&[
                &["or", "tied", "for", "the", "lowest", "result"],
                &["or", "tied", "for", "the", "lowest"],
                &["or", "tied", "for", "lowest"],
            ])
        };
        if at_cond_boundary(ts) {
            return Some(ConditionExpr::DieRollExtremeResult {
                player,
                highest,
                tied_ok,
            });
        }
    }
    ts.restore(cp);
    None
}

/// Parse compound combat attack/block conditions and source-damage turn checks.
fn parse_combat_and_source_damage_condition(ts: &mut TokenStream<'_>) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();

    // `none of them (were|was) cast [or no mana was spent to cast them]`
    if ts.eat_phrase(&["none", "of", "them"])
        && ts.eat_any_word(&["were", "was"])
        && ts.eat_word("cast")
    {
        if ts.eat_phrase(&["or", "no", "mana", "was", "spent"])
            && ts.eat_phrase(&["to", "cast", "them"])
        {
            return Some(ConditionExpr::SubjectCheck {
                subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::Them)),
                kind: SubjectConditionKind::NotCastOrNoManaSpent,
            });
        }
        return Some(not_cond(ConditionExpr::SubjectCheck {
            subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::Them)),
            kind: SubjectConditionKind::WasCast,
        }));
    }
    ts.restore(cp);

    // `none of those creatures attacked <player>`
    if ts.eat_phrase(&["none", "of", "those", "creatures", "attacked"])
        && let Ok(defender) = try_parse(ts, parse_player_ref)
    {
        return Some(not_cond(cmp_cond(
            ValueExpr::Count(Box::new(ObjectFilter {
                any_types: CardTypeMask::CREATURE,
                flags: FilterFlags::ATTACKED_THIS_TURN,
                predicates: vec![
                    FilterPredicate::AmongPriorCards,
                    FilterPredicate::AttackedPlayerThisTurn(defender),
                ],
                ..Default::default()
            })),
            CompareOp::Ge,
            ValueExpr::Const(1),
        )));
    }
    ts.restore(cp);

    // `you've been dealt [combat] damage this turn` / `you haven't been dealt [combat] damage this turn`
    {
        let neg = ts.eat_phrase(&["you", "haven't", "been", "dealt"]);
        let pos = !neg && ts.eat_phrase(&["you've", "been", "dealt"]);
        if neg || pos {
            let combat_only = ts.eat_word("combat");
            if ts.eat_phrase(&["damage", "this", "turn"]) {
                let base = player_check(
                    PlayerRef::You,
                    PlayerConditionKind::DealtDamageThisTurn { combat_only },
                );
                return Some(if neg { not_cond(base) } else { base });
            }
        }
        ts.restore(cp);
    }

    // `an opponent (was|has been) dealt 1 or more noncombat damage this turn`
    if ts.eat_phrase(&["an", "opponent"])
        && ts.eat_any_phrase(&[&["was", "dealt"], &["has", "been", "dealt"]])
        && let Some(1) = ts.next_number(false)
        && ts.eat_phrase(&["or", "more", "noncombat", "damage", "this", "turn"])
    {
        return Some(cmp_cond(
            ValueExpr::DamageDealtToOpponentsThisTurn {
                noncombat_only: true,
            },
            CompareOp::Ge,
            ValueExpr::Const(1),
        ));
    }
    ts.restore(cp);

    // `<flt1> and <flt2> attacked (this turn | this combat)`
    if let Ok(mut f1) = try_parse(ts, parse_object_filter)
        && ts.eat_word("and")
        && let Ok(mut f2) = try_parse(ts, parse_object_filter)
    {
        if ts.eat_phrase(&["attacked", "this", "combat"]) {
            return Some(ConditionExpr::BothFiltersAttackedThisCombat(
                Box::new(f1),
                Box::new(f2),
            ));
        }
        if ts.eat_phrase(&["attacked", "this", "turn"]) {
            f1.flags = f1.flags.union(FilterFlags::ATTACKED_THIS_TURN);
            f2.flags = f2.flags.union(FilterFlags::ATTACKED_THIS_TURN);
            return Some(ConditionExpr::And(
                Box::new(cmp_cond(
                    ValueExpr::Count(Box::new(f1)),
                    CompareOp::Ge,
                    ValueExpr::Const(1),
                )),
                Box::new(cmp_cond(
                    ValueExpr::Count(Box::new(f2)),
                    CompareOp::Ge,
                    ValueExpr::Const(1),
                )),
            ));
        }
    }
    ts.restore(cp);

    // `<subj> and <flt> (are|were) (attacking|blocking)` (e.g. `~ and a creature named X are attacking`)
    if let Ok(subj) = try_parse(ts, parse_subject_ref)
        && ts.eat_word("and")
        && let Ok(mut flt) = try_parse(ts, parse_object_filter)
        && ts.eat_any_word(&["are", "were"])
    {
        let combat_pair = if ts.eat_word("attacking") {
            Some((ObjectStateKind::Attacking, CombatState::Attacking))
        } else if ts.eat_word("blocking") {
            Some((ObjectStateKind::Blocking, CombatState::Blocking))
        } else {
            None
        };
        if let Some((obj_state, flt_combat)) = combat_pair
            && at_cond_boundary(ts)
        {
            flt.combat = Some(flt_combat);
            return Some(ConditionExpr::And(
                Box::new(ConditionExpr::SubjectState {
                    subject: Box::new(subj),
                    state: obj_state,
                }),
                Box::new(cmp_cond(
                    ValueExpr::Count(Box::new(flt)),
                    CompareOp::Ge,
                    ValueExpr::Const(1),
                )),
            ));
        }
    }
    ts.restore(cp);

    // `[no | at least <N> | <N> or more | a | an] <flt> (is|are) blocking <subj>`
    {
        let neg = ts.eat_word("no");
        let (op, n) = if neg {
            (CompareOp::Ge, 1)
        } else if let Some(pair) = parse_counted_prefix(ts) {
            pair
        } else {
            (CompareOp::Ge, 1)
        };
        if let Ok(mut flt) = try_parse(ts, parse_object_filter)
            && ts.eat_any_word(&["is", "are"])
            && ts.eat_word("blocking")
            && (ts.eat_tilde() || ts.eat_word("it"))
        {
            flt.combat = Some(CombatState::BlockingSelf);
            let base = cmp_cond(ValueExpr::Count(Box::new(flt)), op, ValueExpr::Const(n));
            return Some(if neg { not_cond(base) } else { base });
        }
        ts.restore(cp);
    }

    // `[at least <N> | <N> or more | a | an] <flt> [also] (attack|attacks|block|blocks)` (static attack/block conditions)
    {
        let (op, n) = parse_counted_prefix(ts).unwrap_or((CompareOp::Ge, 1));
        if let Ok(mut flt) = try_parse(ts, parse_object_filter) {
            let also = ts.eat_word("also");
            let combat_opt = if ts.eat_any_word(&["attack", "attacks"]) {
                Some(CombatState::Attacking)
            } else if ts.eat_any_word(&["block", "blocks"]) {
                Some(CombatState::Blocking)
            } else {
                None
            };
            if let Some(combat) = combat_opt
                && at_cond_boundary(ts)
            {
                if also {
                    flt.flags = flt.flags.union(FilterFlags::EXCLUDE_SELF);
                }
                flt.combat = Some(combat);
                return Some(cmp_cond(
                    ValueExpr::Count(Box::new(flt)),
                    op,
                    ValueExpr::Const(n),
                ));
            }
        }
        ts.restore(cp);
    }

    None
}

/// Parse additional relational, extreme-stat, and cast-from-outside-hand conditions.
fn parse_stat_and_relational_extra_condition(ts: &mut TokenStream<'_>) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();

    // `(its | ~'s | that creature's | that permanent's) <stat> is <cmp> each other <flt>'s <stat>`
    {
        let subj_opt = if ts.eat_word("its") {
            Some(SubjectRef::Anaphora(AnaphoraRef::It))
        } else if ts.eat_tilde() && ts.eat_word("'s") {
            Some(SubjectRef::SelfObject)
        } else if ts.eat_phrase(&["that", "creature's"]) {
            Some(SubjectRef::Anaphora(AnaphoraRef::ThatCreature))
        } else if ts.eat_phrase(&["that", "permanent's"]) {
            Some(SubjectRef::Anaphora(AnaphoraRef::ThatPermanent))
        } else {
            None
        };
        if let Some(subj) = subj_opt
            && let Some(stat) = eat_stat_kind(ts)
            && ts.eat_any_word(&["is", "was"])
            && let Some(op) = eat_prefix_cmp_op(ts, false, false)
            && let Some(agg_op) = match op {
                CompareOp::Gt | CompareOp::Ge => Some(AggregateOp::Max),
                CompareOp::Lt | CompareOp::Le => Some(AggregateOp::Min),
                CompareOp::Eq => None,
            }
            && ts.eat_phrase(&["each", "other"])
        {
            let other_flt = if ts.eat_word("creature's") {
                Some(ObjectFilter {
                    any_types: CardTypeMask::CREATURE,
                    ..Default::default()
                })
            } else if ts.eat_word("permanent's") {
                Some(ObjectFilter {
                    any_permanent: true,
                    ..Default::default()
                })
            } else {
                None
            };
            if let Some(mut flt) = other_flt
                && let Some(rhs_stat) = eat_stat_kind(ts)
            {
                if subj == SubjectRef::SelfObject {
                    flt.flags = FilterFlags::EXCLUDE_SELF;
                } else {
                    flt.predicates
                        .push(FilterPredicate::Exclude(Box::new(subj.clone())));
                }
                return Some(cmp_cond(
                    obj_stat_val(subj, stat),
                    op,
                    ValueExpr::AggregateStat {
                        op: agg_op,
                        stat: rhs_stat,
                        filter: Box::new(flt),
                    },
                ));
            }
        }
        ts.restore(cp);
    }

    // `you discarded the card with the (greatest|least) <stat> among those cards or tied for (greatest|least)`
    if ts.eat_phrase(&["you", "discarded", "the", "card", "with", "the"]) {
        let greatest_opt = if ts.eat_word("greatest") {
            Some(true)
        } else if ts.eat_word("least") {
            Some(false)
        } else {
            None
        };
        if let Some(greatest) = greatest_opt
            && let Some(stat) = eat_stat_kind(ts)
            && ts.eat_phrase(&["among", "those", "cards", "or", "tied", "for"])
        {
            let _ = ts.eat_word("the");
            if (greatest && ts.eat_word("greatest")) || (!greatest && ts.eat_word("least")) {
                return Some(ConditionExpr::EventCheck(
                    EventCheckKind::TiedForExtremeStat { stat, greatest },
                ));
            }
        }
    }
    ts.restore(cp);

    // `the two (spells|cards|creatures|permanents) have the same <prop>`
    if ts.eat_phrase(&["the", "two"]) {
        let pair_opt = if ts.eat_word("spells") {
            Some((AnaphoraRef::ThatCard, AnaphoraRef::ThatSpell))
        } else if ts.eat_word("cards") {
            Some((AnaphoraRef::ThatCard, AnaphoraRef::It))
        } else if ts.eat_word("creatures") {
            Some((AnaphoraRef::ThatCreature, AnaphoraRef::It))
        } else if ts.eat_word("permanents") {
            Some((AnaphoraRef::ThatPermanent, AnaphoraRef::It))
        } else {
            None
        };
        const SAME_PROPS: &[(&[&str], SharedProperty)] = &[
            (&["mana", "value"], SharedProperty::ManaValue),
            (&["power"], SharedProperty::Power),
            (&["toughness"], SharedProperty::Toughness),
            (&["color"], SharedProperty::Color),
            (&["name"], SharedProperty::Name),
            (&["card", "type"], SharedProperty::CardType),
            (&["creature", "type"], SharedProperty::CreatureType),
        ];
        if let Some((a1, a2)) = pair_opt
            && ts.eat_phrase(&["have", "the", "same"])
            && let Some(kind) = eat_table(ts, SAME_PROPS)
        {
            return Some(ConditionExpr::SharesTypeWith {
                subject: Box::new(SubjectRef::Anaphora(a1)),
                other: Box::new(SubjectRef::Anaphora(a2)),
                kind,
            });
        }
    }
    ts.restore(cp);

    // `that target is [not] (<flt> | <subj>)`
    if ts.eat_phrase(&["that", "target"]) {
        let neg = ts.eat_any_phrase(&[&["isn't"], &["is", "not"]]);
        let pos = !neg && ts.eat_word("is");
        if neg || pos {
            let tcp = ts.checkpoint();
            if let Ok(flt) = try_parse(ts, parse_object_filter)
                && at_cond_boundary(ts)
            {
                let base = ConditionExpr::SubjectMatches {
                    subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::SameTarget)),
                    filter: Box::new(flt),
                };
                return Some(if neg { not_cond(base) } else { base });
            }
            ts.restore(tcp);
            if let Ok(target_subj) = try_parse(ts, parse_subject_ref)
                && at_cond_boundary(ts)
            {
                let base = ConditionExpr::SubjectMatches {
                    subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::ThatSpell)),
                    filter: Box::new(ObjectFilter {
                        predicates: vec![FilterPredicate::TargetsSubject(Box::new(target_subj))],
                        ..Default::default()
                    }),
                };
                return Some(if neg { not_cond(base) } else { base });
            }
        }
    }
    ts.restore(cp);

    // `(you've cast | <player> [has] cast) <flt> [this turn] from anywhere other than (your|their) hand [this turn]`
    {
        let player_opt = if ts.eat_phrase(&["you've", "cast"]) {
            Some(PlayerRef::You)
        } else if let Ok(p) = try_parse(ts, parse_player_ref)
            && ts.eat_any_phrase(&[&["has", "cast"], &["have", "cast"], &["cast"]])
        {
            Some(p)
        } else {
            None
        };
        if let Some(player) = player_opt
            && let Ok(mut flt) = try_parse(ts, parse_object_filter)
        {
            let had_turn_before = ts.eat_phrase(&["this", "turn"]);
            if ts.eat_phrase(&["from", "anywhere", "other", "than"])
                && ts.eat_any_phrase(&[&["your", "hand"], &["their", "hand"]])
            {
                let had_turn_after = ts.eat_phrase(&["this", "turn"]);
                if had_turn_before || had_turn_after {
                    flt.predicates.push(FilterPredicate::FromOutsideHand);
                    return Some(ConditionExpr::PlayerTurnEvent {
                        player,
                        event: TurnEventKind::SpellCast,
                        filter: Some(Box::new(flt)),
                        min_count: 1,
                    });
                }
            }
        }
        ts.restore(cp);
    }

    None
}

pub(super) fn parse_proper_title(ts: &mut TokenStream<'_>) -> Option<String> {
    const CONNECTORS: &[&str] = &[
        "of", "the", "in", "to", "from", "for", "on", "at", "by", "a", "an",
    ];
    let mut parts: Vec<&str> = Vec::new();
    while let Some(w) = ts.peek_word() {
        let starts_upper = w.chars().next().is_some_and(char::is_uppercase);
        if starts_upper {
            parts.push(w);
            ts.next_word();
            continue;
        }
        if !parts.is_empty() && CONNECTORS.iter().any(|c| w.eq_ignore_ascii_case(c)) {
            let next_is_upper = matches!(
                ts.peek_n(1).map(|t| &t.kind),
                Some(TokenKind::Word(next))
                    if next.chars().next().is_some_and(char::is_uppercase)
            );
            let next2_is_upper = matches!(
                ts.peek_n(1).map(|t| &t.kind),
                Some(TokenKind::Word(mid))
                    if CONNECTORS.iter().any(|c| mid.eq_ignore_ascii_case(c))
            ) && matches!(
                ts.peek_n(2).map(|t| &t.kind),
                Some(TokenKind::Word(next2))
                    if next2.chars().next().is_some_and(char::is_uppercase)
            );
            if next_is_upper || next2_is_upper {
                parts.push(w);
                ts.next_word();
                continue;
            }
        }
        break;
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" "))
    }
}

/// Parse Stage 4B Pillar 5 compositional conditions (shared milled cards, sources dealt damage,
/// cards put into graveyards, counted prior put-onto-battlefield, named dungeon completion).
fn parse_pillar5_complex_conditions(ts: &mut TokenStream<'_>) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();

    // `two [or more] [nonland] cards that (share <prop> | have the same <prop>) (were|are) milled this way`
    if ts.next_number(false) == Some(2) {
        let _ = ts.eat_phrase(&["or", "more"]);
        let nonland_only = ts.eat_word("nonland");
        if ts.eat_phrase(&["cards", "that"]) {
            const SHARED_PROPS: &[(&[&str], SharedProperty)] = &[
                (&["share", "a", "color"], SharedProperty::Color),
                (&["share", "a", "card", "type"], SharedProperty::CardType),
                (
                    &["share", "a", "permanent", "type"],
                    SharedProperty::PermanentType,
                ),
                (
                    &["share", "a", "creature", "type"],
                    SharedProperty::CreatureType,
                ),
                (&["share", "a", "land", "type"], SharedProperty::LandType),
                (&["share", "a", "name"], SharedProperty::Name),
                (&["share", "a", "mana", "value"], SharedProperty::ManaValue),
                (&["have", "the", "same", "color"], SharedProperty::Color),
                (
                    &["have", "the", "same", "card", "type"],
                    SharedProperty::CardType,
                ),
                (
                    &["have", "the", "same", "mana", "value"],
                    SharedProperty::ManaValue,
                ),
                (&["have", "the", "same", "name"], SharedProperty::Name),
                (&["have", "the", "same", "power"], SharedProperty::Power),
                (
                    &["have", "the", "same", "toughness"],
                    SharedProperty::Toughness,
                ),
            ];
            if let Some(property) = eat_table(ts, SHARED_PROPS)
                && ts.eat_any_phrase(&[
                    &["were", "milled", "this", "way"],
                    &["are", "milled", "this", "way"],
                ])
            {
                return Some(ConditionExpr::TwoCardsSharedPropertyMilled {
                    property,
                    nonland_only,
                });
            }
        }
    }
    ts.restore(cp);

    // `[at least] <N> [or more] sources <player> controlled dealt damage this turn`
    {
        let at_least = ts.eat_phrase(&["at", "least"]);
        let min_opt = if let Some(n) = ts.next_number(false) {
            if !at_least {
                let _ = ts.eat_phrase(&["or", "more"]);
            }
            Some(to_min_u16(n))
        } else if !at_least && ts.eat_any_word(&["a", "an"]) {
            Some(1)
        } else {
            None
        };
        if let Some(min_count) = min_opt
            && ts.eat_any_word(&["sources", "source"])
            && let Ok(controller) = try_parse(ts, parse_player_ref)
            && ts.eat_any_word(&["controlled", "control", "controls"])
            && ts.eat_phrase(&["dealt", "damage", "this", "turn"])
        {
            return Some(ConditionExpr::SourcesDealtDamageThisTurn {
                controller,
                min_count,
            });
        }
        ts.restore(cp);
    }

    // `[at least] <N> [or more] <filter> were put into <graveyard_zone> [from anywhere [other than the battlefield]] this turn`
    {
        let at_least = ts.eat_phrase(&["at", "least"]);
        let min_opt = if let Some(n) = ts.next_number(false) {
            if !at_least {
                let _ = ts.eat_phrase(&["or", "more"]);
            }
            Some(n)
        } else if !at_least && ts.eat_any_word(&["a", "an"]) {
            Some(1)
        } else {
            None
        };
        if let Some(n) = min_opt
            && let Ok(mut flt) = try_parse(ts, parse_object_filter)
            && ts.eat_any_phrase(&[&["were", "put", "into"], &["was", "put", "into"]])
            && let Ok(z) = try_parse(ts, parse_zone_ref)
            && z.zone == ZoneKind::Graveyard
        {
            if ts.eat_phrase(&["from", "anywhere", "other", "than"])
                && let Ok(excl) = try_parse(ts, parse_zone_ref)
                && excl.zone == ZoneKind::Battlefield
                && ts.eat_phrase(&["this", "turn"])
            {
                return Some(ConditionExpr::CardsPutIntoGraveyardExcludingBattlefield {
                    filter: Box::new(flt),
                    zone: z,
                    min_count: to_min_u16(n),
                });
            }
            let _ = ts.eat_phrase(&["from", "anywhere"]);
            if ts.eat_phrase(&["this", "turn"]) {
                let _ = ts.eat_phrase(&["from", "anywhere"]);
                if !matches!(
                    z.owner,
                    ZoneOwner::Default | ZoneOwner::Any | ZoneOwner::All
                ) {
                    flt.zones.push(z);
                }
                return Some(ConditionExpr::CardsPutIntoGraveyardsThisTurn {
                    filter: Box::new(flt),
                    min_count: to_min_u16(n),
                });
            }
        }
        ts.restore(cp);
    }

    // `<player> put <count_cmp> <filter> (onto the battlefield [tapped] | into your/their hand) this way`
    if let Ok(player) = try_parse(ts, parse_player_ref)
        && matches!(
            player,
            PlayerRef::You | PlayerRef::ThatPlayer | PlayerRef::AnyOpponent | PlayerRef::AnyPlayer
        )
        && ts.eat_any_word(&["put", "puts"])
        && let Some((op, n)) = parse_counted_prefix(ts)
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && !flt.is_empty()
    {
        let dest_and_tapped = if ts.eat_phrase(&["onto", "the", "battlefield"]) {
            let tapped = ts.eat_word("tapped");
            Some((ZoneKind::Battlefield, tapped))
        } else if ts.eat_any_phrase(&[&["into", "your", "hand"], &["into", "their", "hand"]]) {
            Some((ZoneKind::Hand, false))
        } else {
            None
        };
        if let Some((dest, tapped)) = dest_and_tapped
            && ts.eat_phrase(&["this", "way"])
        {
            return Some(ConditionExpr::PutObjectsIntoZoneThisWay {
                player,
                filter: Box::new(flt),
                dest,
                tapped,
                op,
                count: to_min_u16(n),
            });
        }
    }
    ts.restore(cp);

    // `you (haven't | have not | 've | have | ) completed [the] <Dungeon Name>`
    {
        let neg = ts.eat_any_phrase(&[
            &["you", "haven't", "completed"],
            &["you", "have", "not", "completed"],
        ]);
        let pos = !neg
            && ts.eat_any_phrase(&[
                &["you've", "completed"],
                &["you", "have", "completed"],
                &["you", "completed"],
            ]);
        if neg || pos {
            if ts.eat_phrase(&["a", "dungeon"]) && at_cond_boundary(ts) {
                let base = player_check(PlayerRef::You, PlayerConditionKind::CompletedDungeon);
                return Some(if neg { not_cond(base) } else { base });
            }
            let _ = ts.eat_word("the");
            if let Some(name) = parse_proper_title(ts)
                && at_cond_boundary(ts)
                && let Some(dungeon) = lookup_dungeon_name(&name)
            {
                let base = ConditionExpr::CompletedNamedDungeon(dungeon);
                return Some(if neg { not_cond(base) } else { base });
            }
        }
        ts.restore(cp);
    }

    None
}

fn eat_different_mv_action(ts: &mut TokenStream<'_>) -> Option<PriorActionKind> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["exiled", "with"]) && (ts.eat_tilde() || ts.eat_word("it")) {
        return Some(PriorActionKind::ExiledThisWay);
    }
    ts.restore(cp);
    const ACTS: &[(&[&str], PriorActionKind)] = &[
        (
            &["revealed", "this", "way"],
            PriorActionKind::RevealedThisWay,
        ),
        (&["exiled", "this", "way"], PriorActionKind::ExiledThisWay),
        (&["milled", "this", "way"], PriorActionKind::MilledThisWay),
        (
            &["discarded", "this", "way"],
            PriorActionKind::DiscardedThisWay,
        ),
    ];
    eat_table(ts, ACTS)
}

fn eat_most_common_color_among(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["the", "most", "common", "color", "among"])
}

fn eat_most_common_tie_clause(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    let _ = ts.eat_comma();
    if ts.eat_any_phrase(&[
        &["or", "is", "tied", "for", "the", "most", "common"],
        &["or", "is", "tied", "for", "most", "common"],
        &["or", "tied", "for", "the", "most", "common"],
        &["or", "tied", "for", "most", "common"],
    ]) {
        return true;
    }
    if ts.eat_any_word(&["but", "and"])
        && ts.eat_any_phrase(&[
            &["isn't", "tied", "for", "the", "most", "common"],
            &["isn't", "tied", "for", "most", "common"],
            &["is", "not", "tied", "for", "the", "most", "common"],
            &["is", "not", "tied", "for", "most", "common"],
            &["not", "tied", "for", "the", "most", "common"],
            &["not", "tied", "for", "most", "common"],
        ])
    {
        return false;
    }
    ts.restore(cp);
    false
}

pub(super) fn lookup_dungeon_name(name: &str) -> Option<DungeonName> {
    match name.to_ascii_lowercase().as_str() {
        "dungeon of the mad mage" => Some(DungeonName::DungeonOfTheMadMage),
        "lost mine of phandelver" => Some(DungeonName::LostMineOfPhandelver),
        "tomb of annihilation" => Some(DungeonName::TombOfAnnihilation),
        "undercity" => Some(DungeonName::Undercity),
        _ => None,
    }
}

fn apply_controller_player(flt: &mut ObjectFilter, p: PlayerRef) {
    match p {
        PlayerRef::You => flt.controller = Some(ControllerRelation::You),
        PlayerRef::AnyOpponent => flt.controller = Some(ControllerRelation::Opponent),
        PlayerRef::EachOpponent => flt.controller = Some(ControllerRelation::Opponents),
        PlayerRef::ThatPlayer => flt.controller = Some(ControllerRelation::ThatPlayer),
        PlayerRef::DefendingPlayer => flt.controller = Some(ControllerRelation::DefendingPlayer),
        PlayerRef::TargetPlayer => flt.controller = Some(ControllerRelation::TargetPlayer),
        PlayerRef::TargetOpponent => flt.controller = Some(ControllerRelation::TargetOpponent),
        PlayerRef::ActivePlayer => flt.controller = Some(ControllerRelation::ActivePlayer),
        other => flt
            .predicates
            .push(FilterPredicate::ControlledByPlayerRef(other)),
    }
}

fn eat_under_player_control(ts: &mut TokenStream<'_>) -> Option<PlayerRef> {
    const UNDER_CTRL: &[(&[&str], PlayerRef)] = &[
        (&["under", "your", "control"], PlayerRef::You),
        (&["under", "their", "control"], PlayerRef::ThatPlayer),
        (
            &["under", "that", "player's", "control"],
            PlayerRef::ThatPlayer,
        ),
        (
            &["under", "an", "opponent's", "control"],
            PlayerRef::AnyOpponent,
        ),
        (
            &["under", "that", "opponent's", "control"],
            PlayerRef::ThatPlayer,
        ),
        (
            &["under", "each", "opponent's", "control"],
            PlayerRef::EachOpponent,
        ),
        (
            &["under", "target", "player's", "control"],
            PlayerRef::TargetPlayer,
        ),
        (
            &["under", "target", "opponent's", "control"],
            PlayerRef::TargetOpponent,
        ),
    ];
    eat_table(ts, UNDER_CTRL)
}

fn try_parse_most_common_color_matches(ts: &mut TokenStream<'_>) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();
    if !ts.eat_phrase(&["the", "chosen", "color"]) {
        return None;
    }
    let neg = ts.eat_any_phrase(&[&["isn't"], &["is", "not"]]);
    let pos = !neg && ts.eat_word("is");
    if !(neg || pos) || !eat_most_common_color_among(ts) {
        ts.restore(cp);
        return None;
    }
    let flt_opt = if ts.eat_phrase(&["all", "nontoken", "permanents"]) {
        let mut flt = ObjectFilter {
            any_permanent: true,
            token: Some(false),
            ..Default::default()
        };
        let pcp = ts.checkpoint();
        if let Ok(p) = try_parse(ts, parse_player_ref)
            && ts.eat_any_word(&["control", "controls"])
        {
            apply_controller_player(&mut flt, p);
        } else {
            ts.restore(pcp);
        }
        Some(flt)
    } else if ts.eat_phrase(&["all", "permanents"]) {
        let mut flt = ObjectFilter {
            any_permanent: true,
            ..Default::default()
        };
        let pcp = ts.checkpoint();
        if let Ok(p) = try_parse(ts, parse_player_ref)
            && ts.eat_any_word(&["control", "controls"])
        {
            apply_controller_player(&mut flt, p);
        } else {
            ts.restore(pcp);
        }
        Some(flt)
    } else if let Ok(mut flt) = try_parse(ts, parse_object_filter) {
        if flt.controller.is_none() {
            let pcp = ts.checkpoint();
            if let Ok(p) = try_parse(ts, parse_player_ref)
                && ts.eat_any_word(&["control", "controls"])
            {
                apply_controller_player(&mut flt, p);
            } else {
                ts.restore(pcp);
            }
        }
        Some(flt)
    } else {
        None
    };
    let Some(filter) = flt_opt else {
        ts.restore(cp);
        return None;
    };
    let tied_ok = eat_most_common_tie_clause(ts);
    let base = ConditionExpr::MostCommonColorMatches {
        filter: Box::new(filter),
        tied_ok,
    };
    Some(if neg { not_cond(base) } else { base })
}

fn parse_wave2_complex_conditions(ts: &mut TokenStream<'_>) -> Option<ConditionExpr> {
    parse_wave2_damage_and_mv_conditions(ts)
        .or_else(|| parse_wave2_zone_and_entry_conditions(ts))
        .or_else(|| parse_wave2_counter_and_put_conditions(ts))
        .or_else(|| parse_stage4c_conditions(ts))
}

fn parse_wave2_damage_and_mv_conditions(ts: &mut TokenStream<'_>) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();

    // `[there are] cards with (at least <N> | <N> or more) different mana values [are|were] (revealed this way | exiled with ~ | exiled this way)`
    {
        let _ = ts.eat_phrase(&["there", "are"]);
        if ts.eat_phrase(&["cards", "with"]) {
            let at_least = ts.eat_phrase(&["at", "least"]);
            if let Some(n) = ts.next_number(false)
                && (at_least || ts.eat_phrase(&["or", "more"]))
                && ts.eat_phrase(&["different", "mana", "values"])
            {
                let _ = ts.eat_any_word(&["are", "were"]);
                if let Some(action) = eat_different_mv_action(ts) {
                    return Some(ConditionExpr::CardsWithDifferentManaValues {
                        action,
                        min_count: u8::try_from(n.max(1)).unwrap_or(1),
                    });
                }
            }
        }
        ts.restore(cp);
    }

    // Passive: `<target> (was|were|has been|have been | wasn't|...) dealt [combat] damage by <source_flt> this turn`
    if let Ok(target) = try_parse(ts, parse_subject_ref) {
        let neg = ts.eat_any_phrase(&[
            &["wasn't", "dealt"],
            &["weren't", "dealt"],
            &["hasn't", "been", "dealt"],
            &["haven't", "been", "dealt"],
        ]);
        let pos = !neg
            && ts.eat_any_phrase(&[
                &["was", "dealt"],
                &["were", "dealt"],
                &["has", "been", "dealt"],
                &["have", "been", "dealt"],
            ]);
        if neg || pos {
            let combat_only = ts.eat_word("combat");
            if ts.eat_phrase(&["damage", "by"])
                && let Ok(source) = try_parse(ts, parse_object_filter)
                && ts.eat_phrase(&["this", "turn"])
            {
                let base = ConditionExpr::DealtDamageByAnyOf {
                    target: Box::new(target),
                    source: Box::new(source),
                    combat_only,
                };
                return Some(if neg { not_cond(base) } else { base });
            }
        }
    }
    ts.restore(cp);

    // Active: `<source_flt> (dealt | has dealt | didn't deal | ...) [combat] damage to <target> this turn`
    if let Ok(source) = try_parse(ts, parse_object_filter) {
        let neg = ts.eat_any_phrase(&[
            &["didn't", "deal"],
            &["hasn't", "dealt"],
            &["haven't", "dealt"],
        ]);
        let pos = !neg && ts.eat_any_phrase(&[&["dealt"], &["has", "dealt"], &["have", "dealt"]]);
        if neg || pos {
            let combat_only = ts.eat_word("combat");
            if ts.eat_phrase(&["damage", "to"])
                && let Ok(target) = try_parse(ts, parse_subject_ref)
                && ts.eat_phrase(&["this", "turn"])
            {
                let base = ConditionExpr::DealtDamageByAnyOf {
                    target: Box::new(target),
                    source: Box::new(source),
                    combat_only,
                };
                return Some(if neg { not_cond(base) } else { base });
            }
        }
    }
    ts.restore(cp);

    None
}

fn parse_wave2_zone_and_entry_conditions(ts: &mut TokenStream<'_>) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();

    // `([at least] <N> [or more] | a | an) <flt> (are|is) [directly] above (~|it) [in <graveyard>]`
    {
        let at_least = ts.eat_phrase(&["at", "least"]);
        let min_opt = if let Some(n) = ts.next_number(false) {
            if !at_least {
                let _ = ts.eat_phrase(&["or", "more"]);
            }
            Some(u8::try_from(n.max(1)).unwrap_or(1))
        } else if !at_least && ts.eat_any_word(&["a", "an"]) {
            Some(1)
        } else {
            None
        };
        if let Some(min_count) = min_opt
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && ts.eat_any_word(&["are", "is"])
        {
            let directly = ts.eat_word("directly");
            if ts.eat_word("above")
                && let Some(subj) = if ts.eat_tilde() {
                    Some(SubjectRef::SelfObject)
                } else if ts.eat_word("it") {
                    Some(SubjectRef::Anaphora(AnaphoraRef::It))
                } else {
                    None
                }
            {
                let gcp = ts.checkpoint();
                let zone_owner = if ts.eat_word("in")
                    && let Ok(z) = try_parse(ts, parse_zone_ref)
                    && z.zone == ZoneKind::Graveyard
                {
                    z.owner
                } else {
                    ts.restore(gcp);
                    ZoneOwner::Default
                };
                return Some(ConditionExpr::SubjectCheck {
                    subject: Box::new(subj),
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
    }

    // `<flt> (enters [the battlefield] | is/are/was/were put onto the battlefield) this way`
    if let Ok(flt) = try_parse(ts, parse_object_filter) {
        let entered = if ts.eat_any_word(&["enters", "enter", "entered"]) {
            let _ = ts.eat_phrase(&["the", "battlefield"]);
            true
        } else if ts.eat_any_word(&["is", "are", "was", "were"]) {
            ts.eat_phrase(&["put", "onto", "the", "battlefield"])
        } else {
            false
        };
        if entered && ts.eat_phrase(&["this", "way"]) {
            return Some(ConditionExpr::SubjectEntersThisWay(Box::new(flt)));
        }
    }
    ts.restore(cp);

    // `the chosen color is[n't] the most common color among ... [or is tied for most common]`
    if let Some(cond) = try_parse_most_common_color_matches(ts) {
        return Some(cond);
    }
    ts.restore(cp);

    None
}

fn parse_wave2_counter_and_put_conditions(ts: &mut TokenStream<'_>) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();

    // `(one or more | a | an) <counter> counter(s) (was|were) (put|placed) on (<perm_flt> [under <poss> control] | ~ | it | <subj>) this turn`
    if ts.eat_any_phrase(&[&["one", "or", "more"], &["a"], &["an"]])
        && let Some(kind) = eat_optional_counter_kind(ts)
        && ts.eat_any_word(&["was", "were"])
        && ts.eat_any_word(&["put", "placed"])
        && ts.eat_word("on")
    {
        let subj_opt = if ts.eat_tilde() {
            Some(SubjectRef::SelfObject)
        } else if ts.eat_word("it") {
            Some(SubjectRef::Anaphora(AnaphoraRef::It))
        } else {
            let fcp = ts.checkpoint();
            if let Ok(mut flt) = try_parse(ts, parse_object_filter)
                && (flt.any_permanent || !flt.any_types.is_empty())
            {
                if flt.controller.is_none()
                    && let Some(p) = eat_under_player_control(ts)
                {
                    apply_controller_player(&mut flt, p);
                }
                Some(SubjectRef::Group(Box::new(flt)))
            } else {
                ts.restore(fcp);
                try_parse(ts, parse_subject_ref).ok()
            }
        };
        if let Some(subject) = subj_opt
            && ts.eat_phrase(&["this", "turn"])
        {
            return Some(ConditionExpr::CounterPutOnPermanentThisTurn {
                kind,
                subject: Box::new(subject),
            });
        }
    }
    ts.restore(cp);

    // `(one or more | a | an) [<counter>] counter(s) (was|were) removed from (<flt> [under <poss> control] | ~ | it) this turn`
    if ts.eat_any_phrase(&[&["one", "or", "more"], &["a"], &["an"]])
        && let Some(raw_kind) = eat_optional_counter_kind(ts)
        && ts.eat_any_word(&["was", "were"])
        && ts.eat_phrase(&["removed", "from"])
    {
        let subj_opt = if ts.eat_tilde() {
            Some(SubjectRef::SelfObject)
        } else if ts.eat_word("it") {
            Some(SubjectRef::Anaphora(AnaphoraRef::It))
        } else if let Ok(mut flt) = try_parse(ts, parse_object_filter)
            && (flt.any_permanent || !flt.any_types.is_empty())
        {
            if flt.controller.is_none()
                && let Some(p) = eat_under_player_control(ts)
            {
                apply_controller_player(&mut flt, p);
            }
            Some(SubjectRef::Group(Box::new(flt)))
        } else {
            None
        };
        if let Some(subj) = subj_opt
            && ts.eat_phrase(&["this", "turn"])
        {
            let kind = match raw_kind {
                CounterKind::Any => None,
                other => Some(other),
            };
            return Some(ConditionExpr::CounterRemovedThisTurn {
                kind,
                subject: Box::new(subj),
            });
        }
    }
    ts.restore(cp);

    // `<player> (put|puts) [<counter>] counter(s) on [at least | exactly | fewer than] <N> [or more | or fewer | or less] <flt> this way`
    if let Ok(player) = try_parse(ts, parse_player_ref)
        && matches!(
            player,
            PlayerRef::You | PlayerRef::ThatPlayer | PlayerRef::AnyOpponent | PlayerRef::AnyPlayer
        )
        && ts.eat_any_word(&["put", "puts"])
    {
        let _ = ts.eat_any_phrase(&[&["one", "or", "more"], &["a"], &["an"]]);
        if let Some(raw_kind) = eat_optional_counter_kind(ts)
            && ts.eat_word("on")
        {
            let prefix_op = if ts.eat_phrase(&["at", "least"]) {
                Some(CompareOp::Ge)
            } else if ts.eat_phrase(&["fewer", "than"]) {
                Some(CompareOp::Lt)
            } else if ts.eat_phrase(&["more", "than"]) {
                Some(CompareOp::Gt)
            } else if ts.eat_word("exactly") {
                Some(CompareOp::Eq)
            } else {
                None
            };
            if let Some(n) = ts.next_number(false) {
                let op = prefix_op.unwrap_or_else(|| {
                    if ts.eat_any_phrase(&[&["or", "fewer"], &["or", "less"]]) {
                        CompareOp::Le
                    } else if ts.eat_phrase(&["or", "more"]) {
                        CompareOp::Ge
                    } else {
                        CompareOp::Eq
                    }
                });
                if let Ok(flt) = try_parse(ts, parse_object_filter)
                    && !flt.is_empty()
                    && ts.eat_phrase(&["this", "way"])
                {
                    let kind = (raw_kind != CounterKind::Any).then_some(raw_kind);
                    return Some(ConditionExpr::PutCountersOnObjectsThisWay {
                        player,
                        kind,
                        filter: Box::new(flt),
                        op,
                        count: to_min_u16(n),
                    });
                }
            }
        }
    }
    ts.restore(cp);

    // `<player> put(s) (a <card_flt> | that card | the card | it) <zone_dest> [this way]`
    if let Ok(player) = try_parse(ts, parse_player_ref)
        && matches!(
            player,
            PlayerRef::You | PlayerRef::ThatPlayer | PlayerRef::AnyOpponent | PlayerRef::AnyPlayer
        )
        && ts.eat_any_word(&["put", "puts"])
    {
        let subj_opt = if ts.eat_any_phrase(&[&["that", "card"], &["the", "card"]]) {
            Some(SubjectRef::Anaphora(AnaphoraRef::ThatCard))
        } else if ts.eat_word("it") {
            Some(SubjectRef::Anaphora(AnaphoraRef::It))
        } else if let Ok(flt) = try_parse(ts, parse_object_filter)
            && flt.any_card
        {
            Some(SubjectRef::Group(Box::new(flt)))
        } else {
            None
        };
        if let Some(subject) = subj_opt
            && let Ok((dest, _)) = try_parse(ts, crate::v2::filter::parse_zone_dest)
        {
            let _ = ts.eat_phrase(&["this", "way"]);
            if at_cond_boundary(ts) {
                return Some(ConditionExpr::PlayerPutCardIntoZoneThisWay {
                    player,
                    subject: Box::new(subject),
                    dest,
                });
            }
        }
    }
    ts.restore(cp);

    None
}

fn parse_player_pays_cost_condition(ts: &mut TokenStream<'_>) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();
    // `no (one|player) (pays|pay|paid) (life|mana)`
    if ts.eat_any_phrase(&[&["no", "one"], &["no", "player"]])
        && ts.eat_any_word(&["pays", "pay", "paid"])
    {
        let cost_opt = if ts.eat_word("life") {
            Some(Cost::PayAnyAmountLife)
        } else if ts.eat_word("mana") {
            Some(Cost::PayAnyAmountMana)
        } else {
            None
        };
        if let Some(cost) = cost_opt
            && at_cond_boundary(ts)
        {
            return Some(not_cond(ConditionExpr::PlayerPaysCost {
                player: PlayerRef::AnyPlayer,
                cost: Box::new(cost),
                scale: None,
            }));
        }
    }
    ts.restore(cp);
    if let Ok(player) = try_parse(ts, parse_player_ref) {
        let neg = ts.eat_any_word(&["don't", "doesn't", "didn't"])
            || ts.eat_any_phrase(&[&["do", "not"], &["does", "not"], &["did", "not"]]);
        if let Some((cost, scale)) = try_parse_player_cost_clause(ts) {
            let base = ConditionExpr::PlayerPaysCost {
                player,
                cost: Box::new(cost),
                scale: scale.map(Box::new),
            };
            return Some(if neg { not_cond(base) } else { base });
        }
    }
    ts.restore(cp);
    None
}

fn try_parse_player_cost_clause(ts: &mut TokenStream<'_>) -> Option<(Cost, Option<ValueExpr>)> {
    let cp = ts.checkpoint();
    let mut cost = try_parse_player_cost_atom(ts)?;
    let mut scale = opt(ts, crate::v2::value::parse_for_each_expr);
    if scale.is_none()
        && let Cost::ScaledMana { base, scale: sc } = cost
    {
        cost = Cost::Mana(base);
        scale = Some(sc);
    }
    let ocp = ts.checkpoint();
    if ts.eat_word("or")
        && let Some(alt_cost) = try_parse_player_cost_atom(ts)
    {
        if let Some(sc) = scale.take() {
            if let Cost::Mana(base) = cost {
                cost = Cost::ScaledMana { base, scale: sc };
            } else {
                ts.restore(cp);
                return None;
            }
        }
        let alt_scale = opt(ts, crate::v2::value::parse_for_each_expr);
        let alt_final = match (alt_cost, alt_scale) {
            (Cost::Mana(base2), Some(sc2)) => Cost::ScaledMana {
                base: base2,
                scale: sc2,
            },
            (_, Some(_)) => {
                ts.restore(cp);
                return None;
            }
            (other, None) => other,
        };
        cost = Cost::Or(Box::new(cost), Box::new(alt_final));
    } else {
        ts.restore(ocp);
    }
    if at_cond_boundary(ts) {
        return Some((cost, scale));
    }
    ts.restore(cp);
    None
}

fn eat_cost_count(ts: &mut TokenStream<'_>) -> Option<ValueExpr> {
    if ts
        .peek_word()
        .is_some_and(|w| w.eq_ignore_ascii_case("all"))
        || ts.peek_phrase(&["any", "number", "of"])
        || ts.peek_phrase(&["one", "or", "more"])
        || ts.peek_phrase(&["up", "to"])
    {
        return None;
    }
    if let Some(n) = ts.next_number(true) {
        Some(ValueExpr::Const(n))
    } else if ts.eat_word("x") {
        Some(ValueExpr::Var(VarName::X))
    } else {
        Some(ValueExpr::Const(1))
    }
}

fn try_parse_pay_object_mana_cost(ts: &mut TokenStream<'_>) -> Option<Cost> {
    let cp = ts.checkpoint();
    const POSS_MANA_SUBJS: &[(&[&str], AnaphoraRef)] = &[
        (&["its"], AnaphoraRef::It),
        (&["that", "spell's"], AnaphoraRef::ThatSpell),
        (&["that", "card's"], AnaphoraRef::ThatCard),
        (&["that", "creature's"], AnaphoraRef::ThatCreature),
        (&["that", "permanent's"], AnaphoraRef::ThatPermanent),
    ];
    let subject = if let Some(anaph) = eat_table(ts, POSS_MANA_SUBJS) {
        if !ts.eat_phrase(&["mana", "cost"]) {
            ts.restore(cp);
            return None;
        }
        SubjectRef::Anaphora(anaph)
    } else if ts.eat_tilde() && ts.eat_phrase(&["'s", "mana", "cost"]) {
        SubjectRef::SelfObject
    } else if ts.eat_phrase(&["the", "mana", "cost", "of"])
        && let Ok(subj) = try_parse(ts, parse_subject_ref)
    {
        subj
    } else {
        ts.restore(cp);
        return None;
    };
    let reduction = if ts.eat_phrase(&["reduced", "by"]) {
        let Some(mc) = ts.eat_mana_cost() else {
            ts.restore(cp);
            return None;
        };
        Some(mc)
    } else {
        None
    };
    Some(Cost::PayObjectManaCost { subject, reduction })
}

fn try_parse_player_cost_atom(ts: &mut TokenStream<'_>) -> Option<Cost> {
    let cp = ts.checkpoint();

    if ts.eat_any_word(&["pay", "pays"]) {
        if let Some(obj_cost) = try_parse_pay_object_mana_cost(ts) {
            return Some(obj_cost);
        }
        let _ = ts.eat_phrase(&["an", "additional"]);
        let mut energy = 0i32;
        while matches!(
            ts.peek().map(|t| &t.kind),
            Some(TokenKind::Mana(ManaSymbol::Energy))
        ) {
            ts.next_tok();
            energy += 1;
        }
        if energy > 0 {
            return Some(Cost::PayEnergy(ValueExpr::Const(energy)));
        }
        if let Some(mana) = ts.eat_mana_cost() {
            return Some(Cost::Mana(mana));
        }
        if ts.eat_phrase(&["any", "amount", "of", "life"]) {
            return Some(Cost::PayAnyAmountLife);
        }
        if ts.eat_phrase(&["any", "amount", "of", "mana"]) {
            return Some(Cost::PayAnyAmountMana);
        }
        {
            let mcp = ts.checkpoint();
            if let Some(n) = ts.next_number(false)
                && let Some(mana) = ts.eat_mana_cost()
            {
                return Some(Cost::ScaledMana {
                    base: mana,
                    scale: ValueExpr::Const(n),
                });
            }
            ts.restore(mcp);
        }
        if ts.eat_phrase(&["life", "equal", "to"])
            && let Ok(amt) = try_parse(ts, parse_value_expr)
        {
            return Some(Cost::PayLife(amt));
        }
        if let Ok(amt) = try_parse(ts, parse_value_expr) {
            if ts.eat_word("life") {
                return Some(Cost::PayLife(amt));
            }
            if matches!(
                ts.peek().map(|t| &t.kind),
                Some(TokenKind::Mana(ManaSymbol::Energy))
            ) {
                ts.next_tok();
                return Some(Cost::PayEnergy(amt));
            }
        }
        ts.restore(cp);
        return None;
    }

    if ts.eat_any_word(&["sacrifice", "sacrifices"]) {
        if ts.eat_tilde() || ts.eat_word("it") {
            return Some(Cost::SacrificeSelf);
        }
        let Some(count) = eat_cost_count(ts) else {
            ts.restore(cp);
            return None;
        };
        if let Ok(mut filter) = try_parse(ts, parse_object_filter) {
            let ocp = ts.checkpoint();
            if ts.eat_word("or") {
                let _ = ts.eat_any_word(&["a", "an"]);
                if let Ok(other) = try_parse(ts, parse_object_filter) {
                    filter = ObjectFilter {
                        predicates: vec![FilterPredicate::AnyOf(vec![filter, other])],
                        ..Default::default()
                    };
                } else {
                    ts.restore(ocp);
                }
            }
            return Some(Cost::Sacrifice { count, filter });
        }
        ts.restore(cp);
        return None;
    }

    if ts.eat_any_word(&["discard", "discards"]) {
        if ts.eat_any_phrase(&[&["your", "hand"], &["their", "hand"]]) {
            return Some(Cost::DiscardHand);
        }
        if ts.eat_tilde() {
            return Some(Cost::DiscardSelf);
        }
        let Some(count) = eat_cost_count(ts) else {
            ts.restore(cp);
            return None;
        };
        let dcp = ts.checkpoint();
        let filter = if ts.eat_any_word(&["card", "cards"])
            && !ts.peek_word().is_some_and(|w| {
                matches!(
                    w.to_ascii_lowercase().as_str(),
                    "with" | "that" | "from" | "you" | "named" | "in" | "whose"
                )
            }) {
            None
        } else {
            ts.restore(dcp);
            match try_parse(ts, parse_object_filter) {
                Ok(f) => Some(f),
                Err(_) => {
                    ts.restore(cp);
                    return None;
                }
            }
        };
        let random = ts.eat_phrase(&["at", "random"]);
        return Some(Cost::Discard {
            count,
            filter,
            random,
        });
    }

    if ts.eat_any_word(&["tap", "taps"]) {
        if ts.eat_tilde() {
            return Some(Cost::TapSelf);
        }
        let Some(count) = eat_cost_count(ts) else {
            ts.restore(cp);
            return None;
        };
        if let Ok(mut filter) = try_parse(ts, parse_object_filter) {
            let ncp = ts.checkpoint();
            if ts.eat_phrase(&["not", "declared", "as"]) {
                let excl_opt = if ts.eat_any_phrase(&[
                    &["an", "attacker", "or", "a", "blocker"],
                    &["an", "attacker", "or", "blocker"],
                ]) {
                    Some(ObjectFilter {
                        any_types: CardTypeMask::CREATURE,
                        combat: Some(CombatState::AttackingOrBlocking),
                        ..Default::default()
                    })
                } else if ts.eat_phrase(&["an", "attacker"]) {
                    Some(ObjectFilter {
                        any_types: CardTypeMask::CREATURE,
                        combat: Some(CombatState::Attacking),
                        ..Default::default()
                    })
                } else if ts.eat_phrase(&["a", "blocker"]) {
                    Some(ObjectFilter {
                        any_types: CardTypeMask::CREATURE,
                        combat: Some(CombatState::Blocking),
                        ..Default::default()
                    })
                } else {
                    try_parse(ts, parse_object_filter).ok()
                };
                if let Some(excl_flt) = excl_opt {
                    let _ = ts.eat_any_phrase(&[&["this", "combat"], &["this", "turn"]]);
                    filter
                        .predicates
                        .push(FilterPredicate::Exclude(Box::new(SubjectRef::Group(
                            Box::new(excl_flt),
                        ))));
                } else {
                    ts.restore(ncp);
                }
            }
            return Some(Cost::TapUntapped { count, filter });
        }
        ts.restore(cp);
        return None;
    }

    if ts.eat_any_word(&["untap", "untaps"]) {
        if ts.eat_tilde() {
            return Some(Cost::UntapSelf);
        }
        let Some(count) = eat_cost_count(ts) else {
            ts.restore(cp);
            return None;
        };
        if let Ok(filter) = try_parse(ts, parse_object_filter) {
            return Some(Cost::UntapTapped { count, filter });
        }
        ts.restore(cp);
        return None;
    }

    if ts.eat_any_word(&["exile", "exiles"]) {
        if ts.eat_tilde() {
            return Some(Cost::ExileSelf);
        }
        if ts.eat_phrase(&["the", "top"]) {
            let count = if ts.eat_word("card") {
                Some(ValueExpr::Const(1))
            } else if let Ok(n) = try_parse(ts, parse_value_expr)
                && ts.eat_any_word(&["cards", "card"])
            {
                Some(n)
            } else {
                None
            };
            if let Some(count) = count
                && ts.eat_word("of")
                && let Ok(zone) = try_parse(ts, parse_zone_ref)
            {
                return Some(Cost::ExileTop { zone, count });
            }
            ts.restore(cp);
            return None;
        }
        let Some(count) = eat_cost_count(ts) else {
            ts.restore(cp);
            return None;
        };
        if let Ok(filter) = try_parse(ts, parse_object_filter) {
            let mut from = Vec::new();
            if ts.eat_word("from")
                && let Ok(z) = try_parse(ts, parse_zone_ref)
            {
                from.push(z);
            }
            let _ = ts.eat_phrase(&["face", "up"]);
            return Some(Cost::Exile {
                count,
                filter,
                from,
            });
        }
        ts.restore(cp);
        return None;
    }

    if ts.eat_any_word(&["return", "returns"])
        && let Ok(subject) = try_parse(ts, parse_subject_ref)
        && ts.eat_any_phrase(&[
            &["to", "its", "owner's", "hand"],
            &["to", "their", "owners'", "hands"],
            &["to", "their", "owner's", "hand"],
            &["to", "your", "hand"],
            &["to", "their", "hand"],
        ])
    {
        return Some(Cost::ReturnToHand { subject });
    }
    ts.restore(cp);

    if ts.eat_any_word(&["remove", "removes"]) {
        let Some(count) = eat_cost_count(ts) else {
            ts.restore(cp);
            return None;
        };
        let kind = if ts.eat_any_word(&["counter", "counters"]) {
            Some(CounterKind::Any)
        } else if let Ok(ck) = try_parse(ts, parse_counter_kind)
            && ts.eat_any_word(&["counter", "counters"])
        {
            Some(ck)
        } else {
            None
        };
        if let Some(kind) = kind
            && ts.eat_word("from")
        {
            let _ = ts.eat_word("among");
            let subject = if ts.eat_tilde() {
                Some(None)
            } else {
                try_parse(ts, parse_subject_ref).ok().map(Some)
            };
            if let Some(subject) = subject {
                return Some(Cost::RemoveCounters {
                    kind,
                    count,
                    subject,
                    all: false,
                });
            }
        }
        ts.restore(cp);
        return None;
    }

    if ts.eat_any_word(&["mill", "mills"]) {
        let count = if let Some(n) = ts.next_number(true) {
            Some(ValueExpr::Const(n))
        } else {
            try_parse(ts, parse_value_expr).ok()
        };
        if let Some(count) = count
            && ts.eat_any_word(&["card", "cards"])
        {
            return Some(Cost::Mill(count));
        }
        ts.restore(cp);
        return None;
    }

    if ts.eat_any_word(&["reveal", "reveals"]) {
        if ts.eat_any_phrase(&[&["your", "hand"], &["their", "hand"]]) {
            return Some(Cost::RevealFromHand {
                count: ValueExpr::Var(VarName::X),
                filter: ObjectFilter {
                    any_card: true,
                    ..Default::default()
                },
            });
        }
        let Some(count) = eat_cost_count(ts) else {
            ts.restore(cp);
            return None;
        };
        if let Ok(filter) = try_parse(ts, parse_object_filter) {
            let _ = ts.eat_any_phrase(&[&["from", "your", "hand"], &["from", "their", "hand"]]);
            return Some(Cost::RevealFromHand { count, filter });
        }
        ts.restore(cp);
        return None;
    }

    if ts.eat_any_word(&["put", "puts"]) {
        let Some(count) = eat_cost_count(ts) else {
            ts.restore(cp);
            return None;
        };
        if let Ok(kind) = try_parse(ts, parse_counter_kind)
            && ts.eat_any_word(&["counter", "counters"])
            && ts.eat_word("on")
            && let Ok(subject) = try_parse(ts, parse_subject_ref)
        {
            return Some(Cost::PutCounters {
                kind,
                count,
                subject,
            });
        }
        ts.restore(cp);
        return None;
    }

    if ts.eat_any_phrase(&[&["collect", "evidence"], &["collects", "evidence"]])
        && let Ok(amt) = try_parse(ts, parse_value_expr)
    {
        return Some(Cost::CollectEvidence(amt));
    }
    ts.restore(cp);

    if ts.eat_any_word(&["forage", "forages"]) {
        return Some(Cost::Forage);
    }
    if ts.eat_any_word(&["blight", "blights"])
        && let Ok(amt) = try_parse(ts, parse_value_expr)
    {
        return Some(Cost::Blight(amt));
    }
    ts.restore(cp);

    if ts.eat_any_word(&["exert", "exerts"]) && ts.eat_tilde() {
        return Some(Cost::ExertSelf);
    }
    ts.restore(cp);

    if ts.eat_any_word(&["waterbend", "waterbends"])
        && let Some(mc) = ts.eat_mana_cost()
    {
        return Some(Cost::Waterbend(mc));
    }
    ts.restore(cp);

    if ts.eat_any_word(&["behold", "beholds"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
    {
        return Some(Cost::Behold(flt));
    }
    ts.restore(cp);

    None
}

fn parse_stage4c_conditions(ts: &mut TokenStream<'_>) -> Option<ConditionExpr> {
    parse_stage4c_flags(ts)
        .or_else(|| parse_stage4c_player_conditions(ts))
        .or_else(|| parse_stage4c_subject_conditions(ts))
}

fn eat_spell_or_ability_cost_ref(ts: &mut TokenStream<'_>) -> Option<AnaphoraRef> {
    if ts.eat_phrase(&["that", "spell's", "mana", "cost"]) {
        Some(AnaphoraRef::ThatSpell)
    } else if ts.eat_phrase(&["that", "ability's", "activation", "cost"]) {
        Some(AnaphoraRef::ThatObject)
    } else {
        None
    }
}

fn parse_stage4c_flags(ts: &mut TokenStream<'_>) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();
    const DIRECT_FLAGS: &[(&[&str], ConditionFlag)] = &[
        (
            &["both", "players'", "coins", "come", "up", "heads"],
            ConditionFlag::BothCoinsHeads,
        ),
        (
            &["both", "coins", "come", "up", "heads"],
            ConditionFlag::BothCoinsHeads,
        ),
        (
            &["both", "players'", "coins", "come", "up", "tails"],
            ConditionFlag::BothCoinsTails,
        ),
        (
            &["both", "coins", "come", "up", "tails"],
            ConditionFlag::BothCoinsTails,
        ),
        (&["you", "win", "the", "bidding"], ConditionFlag::WonBidding),
        (&["you", "won", "the", "bidding"], ConditionFlag::WonBidding),
        (&["they", "match"], ConditionFlag::ChoicesMatch),
        (
            &["no", "creature", "got", "votes"],
            ConditionFlag::NoCreatureGotVotes,
        ),
        (
            &["no", "creatures", "got", "votes"],
            ConditionFlag::NoCreatureGotVotes,
        ),
        (
            &["both", "targets", "are", "still", "legal"],
            ConditionFlag::BothTargetsStillLegal,
        ),
        (
            &["a", "player", "does", "either"],
            ConditionFlag::PlayerDoesEither,
        ),
        (
            &["you", "are", "one", "of", "those", "players"],
            ConditionFlag::YouAreOneOfThosePlayers,
        ),
        (
            &["you're", "one", "of", "those", "players"],
            ConditionFlag::YouAreOneOfThosePlayers,
        ),
        (
            &["that", "player", "is", "you"],
            ConditionFlag::ThatPlayerIsYou,
        ),
    ];
    if let Some(flag) = eat_table(ts, DIRECT_FLAGS) {
        if matches!(
            flag,
            ConditionFlag::BothCoinsHeads | ConditionFlag::BothCoinsTails
        ) {
            let _ = ts.eat_phrase(&["on", "the", "same", "flip"]);
        } else if flag == ConditionFlag::BothTargetsStillLegal {
            let _ = ts.eat_any_phrase(&[
                &["as", "this", "ability", "resolves"],
                &["as", "this", "spell", "resolves"],
            ]);
        }
        return Some(ConditionExpr::Flag(flag));
    }
    ts.restore(cp);

    // Numeric-headed Stage 4C tie / count flags (`two or more ...`, `two creatures ...`)
    if let Some(n) = ts.next_number(false)
        && n == 2
    {
        if ts.eat_phrase(&["or", "more"]) {
            if ts.eat_phrase(&["of", "those", "cards", "have", "the", "same", "name"]) {
                return Some(ConditionExpr::Flag(ConditionFlag::TwoOrMoreExiledSameName));
            }
            if ts.eat_phrase(&["players", "are", "tied", "for"]) {
                let _ = ts.eat_word("the");
                if ts.eat_word("fewest") {
                    return Some(ConditionExpr::Flag(ConditionFlag::PlayersTiedForFewest));
                }
            }
            if ts.eat_phrase(&["cards", "are", "tied", "for"]) {
                let _ = ts.eat_word("the");
                if ts.eat_word("greatest") {
                    return Some(ConditionExpr::Flag(ConditionFlag::CardsTiedForGreatest));
                }
            }
            if ts.eat_phrase(&["players'", "cards", "are", "tied", "for"]) {
                let _ = ts.eat_word("the");
                if ts.eat_word("greatest") {
                    return Some(ConditionExpr::Flag(
                        ConditionFlag::TwoOrMorePlayersTiedForGreatest,
                    ));
                }
            }
        } else if ts.eat_phrase(&["creatures", "are", "put", "onto", "the", "battlefield"])
            && ts.eat_phrase(&["this", "way"])
        {
            return Some(ConditionExpr::Flag(
                ConditionFlag::TwoCreaturesPutOntoBattlefieldThisWay,
            ));
        }
    }
    ts.restore(cp);

    if (ts.eat_tilde() || ts.eat_phrase(&["this", "card"]) || ts.eat_word("it"))
        && ts.eat_phrase(&["is", "face", "up", "during", "the", "draft"])
    {
        return Some(ConditionExpr::Flag(ConditionFlag::FaceUpDuringDraft));
    }
    ts.restore(cp);

    if (ts.eat_tilde() || ts.eat_word("it")) && ts.eat_phrase(&["was", "embalmed"]) {
        return Some(ConditionExpr::Flag(ConditionFlag::WasEmbalmed));
    }
    ts.restore(cp);

    // `that spell's mana cost or that ability's activation cost contains {X}`
    if let Some(c1) = eat_spell_or_ability_cost_ref(ts)
        && ts.eat_word("or")
        && let Some(c2) = eat_spell_or_ability_cost_ref(ts)
        && c1 != c2
        && ts.eat_word("contains")
        && matches!(ts.next_mana(), Some(ManaSymbol::VariableX))
    {
        return Some(ConditionExpr::Flag(ConditionFlag::SpellOrAbilityHasXInCost));
    }
    ts.restore(cp);

    // `<player> can't (choose|sacrifice) (<player>|<flt>) [this way]`
    if let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_word("can't")
    {
        let sacrifice = if ts.eat_word("sacrifice") {
            Some(true)
        } else if ts.eat_word("choose") {
            Some(false)
        } else {
            None
        };
        if let Some(sacrifice) = sacrifice {
            let tcp = ts.checkpoint();
            let subject = if let Ok(p) = try_parse(ts, parse_player_ref)
                && matches!(
                    p,
                    PlayerRef::AnyPlayer
                        | PlayerRef::AnyOpponent
                        | PlayerRef::TargetPlayer
                        | PlayerRef::TargetOpponent
                        | PlayerRef::EachOpponent
                        | PlayerRef::EachPlayer
                ) {
                Some(SubjectRef::Player(p))
            } else {
                ts.restore(tcp);
                if let Ok(flt) = try_parse(ts, parse_object_filter)
                    && !flt.is_empty()
                {
                    Some(SubjectRef::Group(Box::new(flt)))
                } else {
                    None
                }
            };
            if let Some(subject) = subject {
                let _ = ts.eat_phrase(&["this", "way"]);
                return Some(ConditionExpr::CantPerformAction {
                    player,
                    sacrifice,
                    subject: Box::new(subject),
                });
            }
        }
    }
    ts.restore(cp);

    // `you didn't activate a loyalty ability [of a planeswalker] this turn` (`The Chain Veil`)
    if ts.eat_phrase(&["you", "didn't", "activate", "a", "loyalty", "ability"]) {
        let _ = ts.eat_phrase(&["of", "a", "planeswalker"]);
        if ts.eat_phrase(&["this", "turn"]) {
            return Some(not_cond(ConditionExpr::Flag(
                ConditionFlag::ActivatedLoyaltyAbilityThisTurn,
            )));
        }
    }
    ts.restore(cp);

    // `you (don't|didn't) reveal it` (`Omnath, Locus of All`)
    if ts.eat_any_phrase(&[
        &["you", "don't", "reveal", "it"],
        &["you", "didn't", "reveal", "it"],
    ]) {
        return Some(not_cond(prior_event(PriorActionKind::RevealedThisWay)));
    }
    ts.restore(cp);

    None
}

fn parse_stage4c_player_conditions(ts: &mut TokenStream<'_>) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();

    // `each opponent chose <option>` (`Prisoner's Dilemma`)
    if ts.eat_phrase(&["each", "opponent", "chose"])
        && let Some(opt_word) = ts.peek_word()
        && opt_word.chars().all(|c| c.is_ascii_alphabetic())
    {
        let opt_name = opt_word.to_ascii_lowercase();
        ts.next_word();
        if at_cond_boundary(ts) {
            return Some(ConditionExpr::EachOpponentChoseOption(opt_name));
        }
    }
    ts.restore(cp);

    // `<poss_player> library contains exactly the chosen number of <flt>` (`Mindblaze`)
    {
        let owner_opt = if ts.eat_phrase(&["that", "player's", "library"])
            || ts.eat_phrase(&["their", "library"])
        {
            Some(PlayerRef::ThatPlayer)
        } else if ts.eat_phrase(&["your", "library"]) {
            Some(PlayerRef::You)
        } else if ts.eat_phrase(&["target", "player's", "library"]) {
            Some(PlayerRef::TargetPlayer)
        } else if ts.eat_phrase(&["target", "opponent's", "library"]) {
            Some(PlayerRef::TargetOpponent)
        } else {
            None
        };
        if let Some(player) = owner_opt
            && ts.eat_phrase(&["contains", "exactly", "the", "chosen", "number", "of"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
        {
            return Some(ConditionExpr::LibraryContainsExactChosenCount {
                player,
                filter: Box::new(flt),
            });
        }
    }
    ts.restore(cp);

    // General `<player> ...` Stage 4C conditions
    if let Ok(player) = try_parse(ts, parse_player_ref) {
        let after_p = ts.checkpoint();

        // `<player> (rolled|roll) <N> exactly <M> times` (`Luck Bobblehead`)
        if ts.eat_any_word(&["rolled", "roll"])
            && let Some(val_n) = ts.next_number(false)
            && ts.eat_word("exactly")
            && let Some(cnt_n) = ts.next_number(false)
            && ts.eat_any_word(&["times", "time"])
            && let (Ok(value), Ok(exact_count)) = (u8::try_from(val_n), u8::try_from(cnt_n))
        {
            return Some(ConditionExpr::RolledExactValueCount {
                player,
                value,
                exact_count,
            });
        }
        ts.restore(after_p);

        // `<player> [has|have] cycled ...` (`Yidaro`, `Spellpyre Phoenix`)
        let _ = ts.eat_any_word(&["has", "have"]);
        if ts.eat_word("cycled") {
            let cyc_cp = ts.checkpoint();
            if ts.eat_any_phrase(&[&["a", "card", "named"], &["cards", "named"]])
                && let Some(name) = parse_one_proper_card_name(ts)
                && let Some(n) = ts.next_number(false)
                && ts.eat_phrase(&["or", "more", "times", "this", "game"])
            {
                return Some(ConditionExpr::CycledCardNamedThisGame {
                    player,
                    name,
                    min_count: to_min_u16(n),
                });
            }
            ts.restore(cyc_cp);
            let at_least = ts.eat_phrase(&["at", "least"]);
            if let Some(n) = ts.next_number(false)
                && (at_least || ts.eat_phrase(&["or", "more"]))
                && ts.eat_any_word(&["cards", "card"])
                && ts.eat_phrase(&["this", "turn"])
            {
                return Some(ConditionExpr::PlayerCycledThisTurn {
                    player,
                    min_count: to_min_u16(n),
                });
            }
        }
        ts.restore(after_p);

        // `<player> removed <N> or more loyalty counters to activate it` (`Way of the Mind Sculptor`)
        if ts.eat_word("removed") {
            let rem_cp = ts.checkpoint();
            if let Some(n) = ts.next_number(false)
                && ts.eat_phrase(&["or", "more", "loyalty", "counters"])
                && ts.eat_phrase(&["to", "activate", "it"])
            {
                return Some(ConditionExpr::PlayerRemovedLoyaltyCountersToActivate {
                    player,
                    min_count: to_min_u16(n),
                });
            }
            ts.restore(rem_cp);
            // `<player> removed <flt> from the draft with cards named <Name>` (`Animus of Predation`)
            if let Ok(flt) = try_parse(ts, parse_object_filter)
                && ts.eat_phrase(&["from", "the", "draft"])
                && ts.eat_phrase(&["with", "cards", "named"])
                && let Some(name) = parse_one_proper_card_name(ts)
            {
                return Some(ConditionExpr::RemovedFromDraftWithCardsNamed {
                    player,
                    name,
                    filter: Box::new(flt),
                });
            }
        }
        ts.restore(after_p);

        // `<player> (pay|paid|pays) this cost <N> or more times` (`Tranquil Frillback`)
        if ts.eat_any_word(&["pay", "paid", "pays"]) {
            let pay_cp = ts.checkpoint();
            if ts.eat_phrase(&["this", "cost"])
                && let Some(n) = ts.next_number(false)
                && ts.eat_phrase(&["or", "more", "times"])
                && let Ok(min_times) = u8::try_from(n)
            {
                return Some(ConditionExpr::CostPaidTimesAtLeast { player, min_times });
            }
            ts.restore(pay_cp);
            // `<player> (pay|paid|pays) only <mana_cost>` (`Winter's Chill`)
            if ts.eat_word("only")
                && let Some(mc) = ts.eat_mana_cost()
            {
                return Some(ConditionExpr::PlayerPaidOnlyCost {
                    player,
                    cost: Box::new(Cost::Mana(mc)),
                });
            }
        }
        ts.restore(after_p);

        // `<player> (reveals|revealed) exactly the chosen number of <flt>` (`Scrying Glass`)
        if ts.eat_any_word(&["reveals", "revealed"])
            && ts.eat_phrase(&["exactly", "the", "chosen", "number", "of"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
        {
            return Some(ConditionExpr::RevealedExactChosenCount {
                player,
                filter: Box::new(flt),
            });
        }
        ts.restore(after_p);
    }
    ts.restore(cp);

    None
}

fn try_parse_sticker_kind_condition(ts: &mut TokenStream<'_>) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();
    if ts.eat_any_phrase(&[&["it's"], &["it", "is"], &["that", "sticker", "is"]]) {
        let negated = ts.eat_word("not");
        let _ = ts.eat_any_word(&["a", "an"]);
        let kind = parse_sticker_kind(ts);
        if ts.eat_word("sticker") {
            let flt = ObjectFilter {
                predicates: vec![FilterPredicate::WithSticker {
                    kind,
                    min_letters: None,
                    max_letters: None,
                    starts_with_chosen_letter: false,
                    max_ticket_cost: None,
                }],
                ..Default::default()
            };
            let cond = ConditionExpr::SubjectMatches {
                subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::It)),
                filter: Box::new(flt),
            };
            return Some(if negated { not_cond(cond) } else { cond });
        }
    }
    ts.restore(cp);
    None
}

fn parse_stage4c_subject_conditions(ts: &mut TokenStream<'_>) -> Option<ConditionExpr> {
    if let Some(cond) = try_parse_sticker_kind_condition(ts) {
        return Some(cond);
    }
    let cp = ts.checkpoint();

    // `it's only the color its controller chose` (`Selective Obliteration`)
    if ts.eat_phrase(&["it's", "only", "the", "color"])
        && ts.eat_phrase(&["its", "controller", "chose"])
    {
        return Some(ConditionExpr::SubjectIsOnlyControllerChosenColor(Box::new(
            SubjectRef::Anaphora(AnaphoraRef::It),
        )));
    }
    ts.restore(cp);

    // `at least one <flt1> (is|are) blocking <t1> and no <flt2> (is|are) blocking <t2>` (`Wall of Caltrops`)
    if ts.eat_phrase(&["at", "least", "one"])
        && let Ok(required) = try_parse(ts, parse_object_filter)
        && ts.eat_any_word(&["is", "are"])
        && ts.eat_word("blocking")
        && let Ok(target) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["and", "no"])
        && let Ok(forbidden) = try_parse(ts, parse_object_filter)
        && ts.eat_any_word(&["is", "are"])
        && ts.eat_word("blocking")
        && let Ok(target2) = try_parse(ts, parse_subject_ref)
        && target == target2
    {
        return Some(ConditionExpr::BlockingComposition {
            target: Box::new(target),
            required: Box::new(required),
            forbidden: Box::new(forbidden),
        });
    }
    ts.restore(cp);

    // `each of <subj> could (be blocked by|block) all <flt> that the other is (blocked by|blocking)` (`General Jarkeld`, `Sorrow's Path`)
    if ts.eat_phrase(&["each", "of"])
        && let Ok(subject) = try_parse(ts, parse_subject_ref)
        && ts.eat_word("could")
    {
        let as_attackers = if ts.eat_phrase(&["be", "blocked", "by"]) {
            Some(true)
        } else if ts.eat_word("block") {
            Some(false)
        } else {
            None
        };
        if let Some(as_attackers) = as_attackers
            && ts.eat_word("all")
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && !flt.is_empty()
            && ts.eat_phrase(&["that", "the", "other", "is"])
            && if as_attackers {
                ts.eat_phrase(&["blocked", "by"])
            } else {
                ts.eat_word("blocking")
            }
        {
            return Some(ConditionExpr::EachCouldExchangeBlockers {
                subject: Box::new(subject),
                as_attackers,
            });
        }
    }
    ts.restore(cp);

    // `any of <subj> (have|has) (power or toughness|power|toughness) equal to the chosen number` (`Squall`)
    if ts.eat_phrase(&["any", "of"])
        && let Ok(subjects) = try_parse(ts, parse_subject_ref)
        && ts.eat_any_word(&["have", "has"])
    {
        let stats = if ts.eat_phrase(&["power", "or", "toughness"]) {
            Some((true, true))
        } else if ts.eat_word("power") {
            Some((true, false))
        } else if ts.eat_word("toughness") {
            Some((false, true))
        } else {
            None
        };
        if let Some((power, toughness)) = stats
            && ts.eat_phrase(&["equal", "to", "the", "chosen", "number"])
        {
            return Some(ConditionExpr::AnySubjectStatEqualsChosenNumber {
                subjects: Box::new(subjects),
                power,
                toughness,
            });
        }
    }
    ts.restore(cp);

    // `<flt> dealt <N> or more noncombat damage this turn` (`Ojer Axonil`)
    if let Ok(filter) = try_parse(ts, parse_object_filter)
        && ts.eat_word("dealt")
        && let Some(n) = ts.next_number(false)
        && ts.eat_phrase(&["or", "more", "noncombat", "damage", "this", "turn"])
    {
        return Some(ConditionExpr::SourcesDealtNoncombatDamageThisTurn {
            filter: Box::new(filter),
            min_damage: to_min_u16(n),
        });
    }
    ts.restore(cp);

    // `(it|~) (enters|entered) as <flt>` (`Teferi's Time Twist`)
    if (ts.eat_word("it") || ts.eat_tilde())
        && ts.eat_any_word(&["enters", "entered"])
        && ts.eat_word("as")
        && let Ok(flt) = try_parse(ts, parse_object_filter)
    {
        return Some(ConditionExpr::EntersAsFilter(Box::new(flt)));
    }
    ts.restore(cp);

    // `(it|~) was unattached from <flt>` (`Shuriken`)
    if (ts.eat_word("it") || ts.eat_tilde())
        && ts.eat_phrase(&["was", "unattached", "from"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
    {
        return Some(ConditionExpr::SubjectUnattachedFrom(Box::new(flt)));
    }
    ts.restore(cp);

    // General `<subj> ...` Stage 4C conditions
    if let Ok(subj) = try_parse(ts, parse_subject_ref) {
        let after_s = ts.checkpoint();

        // `<subj> and at least <N> other creatures attacked this combat` (`Kytheon`)
        if ts.eat_phrase(&["and", "at", "least"])
            && let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["other", "creatures", "attacked", "this", "combat"])
            && let Ok(min_others) = u8::try_from(n)
        {
            return Some(ConditionExpr::SubjectAndOthersAttackedThisCombat {
                subject: Box::new(subj),
                min_others,
            });
        }
        ts.restore(after_s);

        // `<subj> has another activated ability` (`Tazri`)
        if ts.eat_phrase(&["has", "another", "activated", "ability"]) {
            return Some(ConditionExpr::SubjectHasAnotherActivatedAbility(Box::new(
                subj,
            )));
        }
        ts.restore(after_s);

        // `<subj> (was|is) attacking or blocking alone` (`Thijarian Witness`)
        if ts.eat_any_word(&["was", "is"])
            && ts.eat_phrase(&["attacking", "or", "blocking", "alone"])
        {
            return Some(ConditionExpr::SubjectAttackingOrBlockingAlone(Box::new(
                subj,
            )));
        }
        ts.restore(after_s);

        // `<subj> has blocked or been blocked since your last upkeep` (`Wiitigo`)
        if ts.eat_phrase(&["has", "blocked", "or", "been", "blocked"])
            && ts.eat_phrase(&["since", "your", "last", "upkeep"])
        {
            return Some(ConditionExpr::SubjectBlockedOrBeenBlockedSinceLastUpkeep(
                Box::new(subj),
            ));
        }
        ts.restore(after_s);

        // `<subj1> exploited <subj2>` (`Silumgar Scavenger`)
        if ts.eat_word("exploited")
            && let Ok(subj2) = try_parse(ts, parse_subject_ref)
        {
            return Some(ConditionExpr::SubjectExploited(
                Box::new(subj),
                Box::new(subj2),
            ));
        }
        ts.restore(after_s);

        // `<subj> regenerated this turn` (`Spiny Starfish`)
        if ts.eat_phrase(&["regenerated", "this", "turn"]) {
            return Some(ConditionExpr::SubjectRegeneratedThisTurn(Box::new(subj)));
        }
        ts.restore(after_s);

        // `<subj> (has|have) <N> or more colored mana symbols in (its|their) mana cost` (`Omnath, Locus of All`)
        if ts.eat_any_word(&["has", "have"])
            && let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["or", "more", "colored", "mana", "symbols"])
            && ts.eat_any_phrase(&[
                &["in", "its", "mana", "cost"],
                &["in", "their", "mana", "cost"],
            ])
            && let Ok(min_count) = u8::try_from(n)
        {
            return Some(ConditionExpr::SubjectHasMinColoredManaSymbols {
                subject: Box::new(subj),
                min_count,
            });
        }
        ts.restore(after_s);

        // `<subj> (has not|hasn't) been turned face up` (`Illusionary Mask`)
        if ts.eat_any_phrase(&[
            &["has", "not", "been", "turned", "face", "up"],
            &["hasn't", "been", "turned", "face", "up"],
        ]) {
            return Some(ConditionExpr::SubjectNotTurnedFaceUp(Box::new(subj)));
        }
        ts.restore(after_s);

        // `<subj> didn't attack this turn`
        if ts.eat_phrase(&["didn't", "attack", "this", "turn"]) {
            return Some(ConditionExpr::Not(Box::new(ConditionExpr::SubjectCheck {
                subject: Box::new(subj),
                kind: crate::v2::ir::SubjectConditionKind::AttackedThisTurn,
            })));
        }
        ts.restore(after_s);

        // `<subj> had (a|an) (nonbasic land type | <flt>)` (`Wonderscape Sage`)
        if ts.eat_word("had") {
            let hcp = ts.checkpoint();
            if ts.eat_phrase(&["a", "nonbasic", "land", "type"]) {
                return Some(ConditionExpr::SubjectHadFilter(
                    Box::new(subj),
                    Box::new(ObjectFilter {
                        predicates: vec![FilterPredicate::HasNonbasicLandType],
                        ..Default::default()
                    }),
                ));
            }
            ts.restore(hcp);
            if let Ok(flt) = try_parse(ts, parse_object_filter)
                && !flt.is_empty()
            {
                return Some(ConditionExpr::SubjectHadFilter(
                    Box::new(subj),
                    Box::new(flt),
                ));
            }
        }
        ts.restore(after_s);

        // `<subj> refers to any kind of counter` (`Everythingamajig`)
        if ts.eat_phrase(&["refers", "to", "any", "kind", "of", "counter"]) {
            return Some(ConditionExpr::ObjectRefersToAnyCounter(Box::new(subj)));
        }
        ts.restore(after_s);

        // `<subj> was played from <zone>` (`Fetching Garden`)
        if ts.eat_phrase(&["was", "played", "from"])
            && let Ok(zone) = try_parse(ts, parse_zone_ref)
        {
            return Some(ConditionExpr::WasPlayedFromZone {
                subject: Box::new(subj),
                zone,
            });
        }
        ts.restore(after_s);

        // `<subj> has any abilities other than keywords` (`TL;DR`)
        if ts.eat_phrase(&["has", "any", "abilities", "other", "than", "keywords"]) {
            return Some(ConditionExpr::ObjectHasNonKeywordAbilities(Box::new(subj)));
        }
        ts.restore(after_s);

        // `<subj> is <rarity> [or <rarity>]` (`Well Done`)
        if ts.eat_word("is")
            && let Some(first_r) = parse_card_rarity(ts)
        {
            let mut rarities = vec![first_r];
            while ts.eat_word("or") {
                if let Some(next_r) = parse_card_rarity(ts) {
                    rarities.push(next_r);
                } else {
                    break;
                }
            }
            return Some(ConditionExpr::ObjectHasRarity {
                subject: Box::new(subj),
                rarities,
            });
        }
        ts.restore(after_s);

        // `<subj> doesn't share an expansion symbol with <flt1> [or <flt2>]` (`Meet and Greet "Sisay"`)
        if ts.eat_phrase(&["doesn't", "share", "an", "expansion", "symbol", "with"])
            && let Ok(first_f) = try_parse(ts, parse_object_filter)
            && !first_f.is_empty()
        {
            let mut others = vec![first_f];
            while ts.eat_word("or") {
                if let Ok(next_f) = try_parse(ts, parse_object_filter)
                    && !next_f.is_empty()
                {
                    others.push(next_f);
                } else {
                    break;
                }
            }
            return Some(ConditionExpr::DoesntShareExpansionSymbolWith {
                subject: Box::new(subj),
                others,
            });
        }
        ts.restore(after_s);
    }
    ts.restore(cp);

    // `its emerge cost was paid`
    if ts.eat_phrase(&["its", "emerge", "cost", "was", "paid"]) {
        return Some(ConditionExpr::Flag(
            crate::v2::ir::ConditionFlag::PaidEmergeCost,
        ));
    }
    ts.restore(cp);

    // `<player> planeswalked to ~ this turn`
    if let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["planeswalked", "to"])
        && ts.eat_tilde()
        && ts.eat_phrase(&["this", "turn"])
    {
        return Some(ConditionExpr::PlayerCheck {
            player,
            kind: crate::v2::ir::PlayerConditionKind::PlaneswalkedToSelfThisTurn,
        });
    }
    ts.restore(cp);

    // `<player> drew a card last turn`
    if let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["drew", "a", "card", "last", "turn"])
    {
        return Some(ConditionExpr::PlayerCheck {
            player,
            kind: crate::v2::ir::PlayerConditionKind::DrewCardLastTurn,
        });
    }
    ts.restore(cp);

    // `(no opponent | <player> [hasn't|haven't]) cast a spell since your last turn ended`
    {
        let actor_neg = if ts.eat_phrase(&["no", "opponent"]) {
            Some((PlayerRef::AnyOpponent, true))
        } else if let Ok(player) = try_parse(ts, parse_player_ref) {
            let neg = ts.eat_any_word(&["hasn't", "haven't", "didn't"]);
            Some((player, neg))
        } else {
            None
        };
        if let Some((player, neg)) = actor_neg
            && ts.eat_phrase(&["cast", "a", "spell"])
            && parse_since_your_last_turn_ended(ts)
        {
            let cond = ConditionExpr::PlayerCheck {
                player,
                kind: crate::v2::ir::PlayerConditionKind::CastSpellSinceYourLastTurnEnded,
            };
            return Some(if neg {
                ConditionExpr::Not(Box::new(cond))
            } else {
                cond
            });
        }
    }
    ts.restore(cp);

    // `<player> have/has <N> or more emblems` (`Baneslayer Aspirant`)
    if let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_any_word(&["have", "has"])
    {
        let ecp = ts.checkpoint();
        if let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["or", "more", "emblems"])
            && let Ok(min_count) = u16::try_from(n)
        {
            return Some(ConditionExpr::PlayerHasEmblems { player, min_count });
        }
        ts.restore(ecp);
        // `<player> have/has a maximum hand size other than <N>` (`Learned Learner`)
        if ts.eat_phrase(&["a", "maximum", "hand", "size", "other", "than"])
            && let Some(n) = ts.next_number(false)
            && let Ok(size) = u16::try_from(n)
        {
            return Some(ConditionExpr::MaximumHandSizeNot { player, size });
        }
        ts.restore(ecp);
        // `<player> has/have no cards with the chosen name in their hand` (`Smart Ass`)
        if ts.eat_phrase(&["no", "cards", "with", "the", "chosen", "name"])
            && ts.eat_phrase(&["in", "their", "hand"])
        {
            return Some(ConditionExpr::PlayerHasNoCardsWithChosenNameInHand(player));
        }
    }
    ts.restore(cp);

    // `<player> are/is way behind` (`Knight of Lost Causes`)
    if let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_any_word(&["are", "is"])
        && ts.eat_phrase(&["way", "behind"])
    {
        return Some(ConditionExpr::PlayerWayBehind(player));
    }
    ts.restore(cp);

    // `you've/player [have|has] lost a game this match` (`Ruff, Underdog Champ`)
    {
        let p_opt = if ts.eat_word("you've") {
            Some(PlayerRef::You)
        } else if let Ok(player) = try_parse(ts, parse_player_ref)
            && ts.eat_any_word(&["have", "has"])
        {
            Some(player)
        } else {
            None
        };
        if let Some(player) = p_opt
            && ts.eat_phrase(&["lost", "a", "game", "this", "match"])
        {
            return Some(ConditionExpr::LostGameThisMatch(player));
        }
    }
    ts.restore(cp);

    // `your starting library had at least <N> cards over the minimum` (`Witty Demon`)
    if ts.eat_phrase(&["your", "starting", "library", "had", "at", "least"])
        && let Some(n) = ts.next_number(false)
        && ts.eat_phrase(&["cards", "over", "the", "minimum"])
        && let Ok(min_excess) = u16::try_from(n)
    {
        return Some(ConditionExpr::StartingLibraryOverMinimum {
            player: PlayerRef::You,
            min_excess,
        });
    }
    ts.restore(cp);

    // `your starting deck contains no cards with a silver, gold, orange, or purple expansion symbol` (`Lutri, Pauper Otter`)
    if ts.eat_phrase(&["your", "starting", "deck", "contains", "no", "cards"])
        && parse_silver_gold_orange_purple_symbol(ts)
    {
        return Some(ConditionExpr::StartingDeckNoExpansionSymbolColors);
    }
    ts.restore(cp);

    // `<player> didn't/don't reveal their hand` (`Smart Ass`)
    if let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_any_word(&["don't", "didn't", "doesn't"])
        && ts.eat_phrase(&["reveal", "their", "hand"])
    {
        return Some(ConditionExpr::PlayerDidNotRevealHand(player));
    }
    ts.restore(cp);

    // `<player> didn't tap any <flt> that turn` (`Burning Cinder Fury of Crimson Chaos Fire`)
    if let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["didn't", "tap", "any"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && !flt.is_empty()
        && ts.eat_phrase(&["that", "turn"])
    {
        return Some(ConditionExpr::PlayerDidNotTapPermanentThisTurn {
            player,
            filter: Box::new(flt),
        });
    }
    ts.restore(cp);

    // `the total [mana value of the cards revealed this way] is [exactly] <N> [or less|or more]` (`Push Your Luck`)
    if ts.eat_phrase(&["the", "total"]) {
        let _ = ts.eat_phrase(&[
            "mana", "value", "of", "the", "cards", "revealed", "this", "way",
        ]);
        if ts.eat_word("is") {
            let _ = ts.eat_word("exactly");
            if let Some(n) = ts.next_number(false)
                && let Ok(value) = u32::try_from(n)
            {
                let cmp = if ts.eat_phrase(&["or", "less"]) {
                    CompareOp::Le
                } else if ts.eat_phrase(&["or", "more"]) {
                    CompareOp::Ge
                } else {
                    CompareOp::Eq
                };
                return Some(ConditionExpr::RevealedTotalManaValue { cmp, value });
            }
        }
    }
    ts.restore(cp);

    // `you're not the starting player` (`Impatient Iguana`)
    if ts.eat_phrase(&["you're", "not", "the", "starting", "player"]) {
        return Some(ConditionExpr::NotStartingPlayer(PlayerRef::You));
    }
    ts.restore(cp);

    // `you control permanents with names that include all twenty-six letters of the English alphabet` (`Now I Know My ABC's`)
    if let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["control", "permanents", "with", "names", "that", "include"])
        && parse_all_alphabet_letters_tail(ts)
    {
        return Some(ConditionExpr::ControlsAllAlphabetLetters(player));
    }
    ts.restore(cp);

    // `it shares a mana value with one or more uncrossed digits in the chosen number` (`Duelists' Convocation International`)
    if ts.eat_phrase(&["it", "shares", "a", "mana", "value", "with"])
        && parse_uncrossed_digit_tail(ts)
    {
        return Some(ConditionExpr::SharesManaValueWithUncrossedDigit);
    }
    ts.restore(cp);

    // `all <N> digits are crossed out` (`Duelists' Convocation International`)
    if ts.eat_word("all")
        && let Some(n) = ts.next_number(false)
        && let Ok(count) = u32::try_from(n)
        && ts.eat_phrase(&["digits", "are", "crossed", "out"])
    {
        return Some(ConditionExpr::AllChosenDigitsCrossedOut { count });
    }
    ts.restore(cp);

    // `<player> put <N> [or more|or fewer] [<counter>] counters on <flt> this way` (`Guinan, Ancient Advisor`)
    if let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_word("put")
        && let Some(n) = ts.next_number(false)
        && let Ok(count) = u16::try_from(n)
    {
        let op = if ts.eat_phrase(&["or", "more"]) {
            CompareOp::Ge
        } else if ts.eat_phrase(&["or", "fewer"]) {
            CompareOp::Le
        } else {
            CompareOp::Eq
        };
        let kind = try_parse(ts, parse_counter_kind).ok();
        if ts.eat_any_word(&["counter", "counters"])
            && ts.eat_word("on")
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && !flt.is_empty()
            && ts.eat_phrase(&["this", "way"])
        {
            return Some(ConditionExpr::PutCountersCountThisWay {
                player,
                kind,
                filter: Box::new(flt),
                op,
                count,
            });
        }
    }
    ts.restore(cp);

    // `one of that creature's creature types is on your buddy list` (`Champion of the Hareish`)
    if ts.next_number(false) == Some(1)
        && ts.eat_phrase(&["of", "that", "creature's", "creature", "types"])
        && parse_is_on_your_buddy_list(ts)
    {
        return Some(ConditionExpr::ObjectCreatureTypeOnBuddyList);
    }
    ts.restore(cp);

    // `there are (more than <N> | fewer than <N> | at least <N> | <N> or more) players in the game` (`Topsy Turvy`, `Checks and Balances`)
    if ts.eat_phrase(&["there", "are"]) {
        let pcp = ts.checkpoint();
        let op = if ts.eat_phrase(&["more", "than"]) {
            Some(CompareOp::Gt)
        } else if ts.eat_phrase(&["fewer", "than"]) {
            Some(CompareOp::Lt)
        } else if ts.eat_phrase(&["at", "least"]) {
            Some(CompareOp::Ge)
        } else {
            None
        };
        if let Some(op) = op
            && let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["players", "in", "the", "game"])
        {
            return Some(ConditionExpr::PlayerCount {
                op,
                count: ValueExpr::Const(n),
            });
        }
        ts.restore(pcp);
        if let Some(n) = ts.next_number(false) {
            let op = if ts.eat_phrase(&["or", "more"]) {
                CompareOp::Ge
            } else if ts.eat_phrase(&["or", "fewer"]) {
                CompareOp::Le
            } else {
                CompareOp::Eq
            };
            if ts.eat_phrase(&["players", "in", "the", "game"]) {
                return Some(ConditionExpr::PlayerCount {
                    op,
                    count: ValueExpr::Const(n),
                });
            }
        }
    }
    ts.restore(cp);

    // `there's a <item> in its art` (`Selfie Preservation`)
    if ts.eat_any_phrase(&[&["there's", "a"], &["there's", "an"], &["there", "is", "a"]])
        && let Some(item_word) = ts.next_word()
        && ts.eat_phrase(&["in", "its", "art"])
    {
        return Some(ConditionExpr::ItemInArt {
            item: item_word.to_ascii_lowercase(),
        });
    }
    ts.restore(cp);

    // `<player> chooses <option>` (`The Fate of the Flammable`)
    if let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_any_word(&["choose", "chooses", "chose"])
        && let Some(opt_word) = ts.next_word()
        && matches!(
            opt_word.to_ascii_lowercase().as_str(),
            "self" | "others" | "time" | "knowledge" | "death" | "torture" | "friend" | "foe"
        )
    {
        return Some(ConditionExpr::PlayerChoseOption {
            player,
            option_name: opt_word.to_ascii_lowercase(),
        });
    }
    ts.restore(cp);

    // `<player> control(s) <N> different creatures from the above list [and don't control <flt>]` (`Auspicious Aquarium`)
    if let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_any_word(&["control", "controls"])
        && let Some(n) = ts.next_number(false)
        && ts.eat_phrase(&["different", "creatures", "from", "the", "above", "list"])
    {
        let base = ConditionExpr::ControlDistinctCreaturesFromList {
            player,
            count: ValueExpr::Const(n),
        };
        let ncp = ts.checkpoint();
        if ts.eat_phrase(&["and", "don't", "control"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && !flt.is_empty()
        {
            return Some(ConditionExpr::And(
                Box::new(base),
                Box::new(ConditionExpr::Not(Box::new(ConditionExpr::Controls {
                    player,
                    filter: Box::new(flt),
                    min_count: 1,
                }))),
            ));
        }
        ts.restore(ncp);
        return Some(base);
    }
    ts.restore(cp);

    // `you have an {E}, control a Blood, a Clue, ..., are the monarch, and have the city's blessing and the initiative`
    if let Ok(PlayerRef::You) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["have", "an"])
        && matches!(
            ts.peek().map(|t| &t.kind),
            Some(crate::v2::lexer::TokenKind::Mana(
                crate::v2::ir::ManaSymbol::Energy
            ))
        )
    {
        ts.next_tok();
        if ts.eat_comma() && ts.eat_word("control") {
            let mut conds = vec![ConditionExpr::PlayerHasCounters {
                player: PlayerRef::You,
                kind: crate::v2::ir::CounterKind::Energy,
                min_count: 1,
            }];
            let mut parsed_subtypes = 0usize;
            loop {
                let lcp = ts.checkpoint();
                let _ = ts.eat_word("and");
                if ts.eat_any_word(&["a", "an"])
                    && let Some(w) = ts.next_word()
                    && let Some(canon) = ts.vocab.lookup_subtype(&w.to_ascii_lowercase())
                {
                    let canon_owned = canon.to_string();
                    conds.push(ConditionExpr::Controls {
                        player: PlayerRef::You,
                        filter: Box::new(ObjectFilter {
                            subtypes: vec![canon_owned],
                            ..Default::default()
                        }),
                        min_count: 1,
                    });
                    parsed_subtypes += 1;
                    if ts.eat_comma() {
                        continue;
                    }
                    break;
                }
                ts.restore(lcp);
                break;
            }
            if parsed_subtypes > 0
                && ts.eat_phrase(&["are", "the", "monarch"])
                && ts.eat_comma()
                && parse_citys_blessing_and_initiative(ts)
            {
                conds.push(ConditionExpr::PlayerCheck {
                    player: PlayerRef::You,
                    kind: crate::v2::ir::PlayerConditionKind::IsMonarch,
                });
                conds.push(ConditionExpr::Flag(
                    crate::v2::ir::ConditionFlag::HasCitysBlessing,
                ));
                conds.push(ConditionExpr::Flag(
                    crate::v2::ir::ConditionFlag::HasInitiative,
                ));
                if let Some(combined) = conds
                    .into_iter()
                    .reduce(|acc, c| ConditionExpr::And(Box::new(acc), Box::new(c)))
                {
                    return Some(combined);
                }
            }
        }
    }
    ts.restore(cp);

    // `that letter wasn't already noted` (`Abstract Iguanart`)
    if ts.eat_phrase(&["that", "letter", "wasn't", "already", "noted"]) {
        return Some(ConditionExpr::NotedLetterNotAlreadyNoted);
    }
    ts.restore(cp);

    // `the result isn't stored on ~` (`Goblin Girder Gang`)
    if ts.eat_phrase(&["the", "result", "isn't", "stored", "on"]) && ts.eat_tilde() {
        return Some(ConditionExpr::DieRollResultNotStoredOnSource);
    }
    ts.restore(cp);

    // `<subject> is turned off` / `<subject> is turned on` (`Togglodyte`)
    if let Ok(subject) = try_parse(ts, parse_subject_ref) {
        if ts.eat_phrase(&["is", "turned", "off"]) {
            return Some(ConditionExpr::ObjectSwitchState {
                subject: Box::new(subject),
                on: false,
            });
        }
        if ts.eat_phrase(&["is", "turned", "on"]) {
            return Some(ConditionExpr::ObjectSwitchState {
                subject: Box::new(subject),
                on: true,
            });
        }
    }
    ts.restore(cp);

    // `they chose ~` (`Jalum Grifter`)
    if ts.eat_phrase(&["they", "chose"]) && ts.eat_tilde() {
        return Some(ConditionExpr::ChosenFaceDownCardIsSelf);
    }
    ts.restore(cp);

    // `all <N> types on ~ have counters over them` / `all <N> are checked off` (`Bucket List`, `Map to Lorthos's Temple`)
    if ts.eat_word("all") {
        let expected_count = ts.next_number(true).and_then(|n| u32::try_from(n).ok());
        if ts.eat_phrase(&["types", "on"])
            && ts.eat_tilde()
            && ts.eat_phrase(&["have", "counters", "over", "them"])
        {
            return Some(ConditionExpr::AllChecklistItemsMarked { expected_count });
        }
        if ts.eat_phrase(&["are", "checked", "off"]) {
            return Some(ConditionExpr::AllChecklistItemsMarked { expected_count });
        }
    }
    ts.restore(cp);

    // `you rolled any other total` (`Spark Fiend`)
    if ts.eat_phrase(&["you", "rolled", "any", "other", "total"]) {
        return Some(ConditionExpr::RolledAnyOtherTotal);
    }
    ts.restore(cp);

    // `you roll(ed) the noted total` (`Spark Fiend`)
    if ts.eat_phrase(&["you", "roll", "the", "noted", "total"])
        || ts.eat_phrase(&["you", "rolled", "the", "noted", "total"])
    {
        return Some(ConditionExpr::RolledNotedTotal);
    }
    ts.restore(cp);

    // `you named them correctly` (`Memory Test`)
    if ts.eat_phrase(&["you", "named", "them", "correctly"]) {
        return Some(ConditionExpr::NamedCardsCorrectly);
    }
    ts.restore(cp);

    // `it's spring` / `it's summer` / `it's autumn` / `it's winter` (`Spirit of the Season`)
    if ts.eat_word("it's") {
        let season = if ts.eat_word("spring") {
            Some(crate::v2::ir::Season::Spring)
        } else if ts.eat_word("summer") {
            Some(crate::v2::ir::Season::Summer)
        } else if ts.eat_word("autumn") {
            Some(crate::v2::ir::Season::Autumn)
        } else if ts.eat_word("winter") {
            Some(crate::v2::ir::Season::Winter)
        } else {
            None
        };
        if let Some(s) = season {
            return Some(ConditionExpr::CurrentSeason(s));
        }
        // `it's dark outdoors` (`Old-Fashioned Vampire`)
        if ts.eat_phrase(&["dark", "outdoors"]) {
            return Some(ConditionExpr::DarkOutdoors);
        }
        // `it's being held above the battlefield` (`Hoisted Hireling`)
        if ts.eat_phrase(&["being", "held", "above", "the", "battlefield"]) {
            return Some(ConditionExpr::HeldAboveBattlefield {
                subject: Box::new(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It)),
            });
        }
    }
    ts.restore(cp);

    // `you're at least <N>% cool` (`Rainbow Dash`)
    if ts.eat_phrase(&["you're", "at", "least"])
        && let Some(n) = ts.next_number(false)
        && n >= 0
        && ts.eat_percent()
        && ts.eat_word("cool")
    {
        return Some(ConditionExpr::CoolnessAtLeast {
            player: PlayerRef::You,
            percent: n as u32,
        });
    }
    ts.restore(cp);

    // `you're wearing a hat` (`"Brims" Barone`)
    if ts.eat_phrase(&["you're", "wearing", "a", "hat"]) {
        return Some(ConditionExpr::PlayerWearingHat {
            player: PlayerRef::You,
        });
    }
    ts.restore(cp);

    // `you're standing` (`Standing Army`)
    if ts.eat_phrase(&["you're", "standing"]) {
        return Some(ConditionExpr::PlayerStanding {
            player: PlayerRef::You,
        });
    }
    ts.restore(cp);

    // `you're eating` (`Fat Ass`)
    if ts.eat_phrase(&["you're", "eating"]) {
        return Some(ConditionExpr::PlayerEating {
            player: PlayerRef::You,
        });
    }
    ts.restore(cp);

    // `you're taller/shorter than <player>` (`Man of Measure`)
    if ts.eat_word("you're") {
        let taller = if ts.eat_word("taller") {
            Some(true)
        } else if ts.eat_word("shorter") {
            Some(false)
        } else {
            None
        };
        if let Some(taller) = taller
            && ts.eat_word("than")
            && let Ok(other) = try_parse(ts, parse_player_ref)
        {
            return Some(ConditionExpr::PlayerHeightComparison {
                player: PlayerRef::You,
                other,
                taller,
            });
        }
    }
    ts.restore(cp);

    // `you and <subj> each have a hat` (`Hat Trick`)
    if ts.eat_phrase(&["you", "and"])
        && let Ok(subj) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["each", "have", "a", "hat"])
    {
        return Some(ConditionExpr::And(
            Box::new(ConditionExpr::PlayerWearingHat {
                player: PlayerRef::You,
            }),
            Box::new(ConditionExpr::ObjectHasHat {
                subject: Box::new(subj),
            }),
        ));
    }
    ts.restore(cp);

    // `<subj> has a hat` (`Hat Trick`)
    if let Ok(subj) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["has", "a", "hat"])
    {
        return Some(ConditionExpr::ObjectHasHat {
            subject: Box::new(subj),
        });
    }
    ts.restore(cp);

    // `one player has won more Magic games that day than any other player` (`Ghazbán Ogress`)
    if ts.eat_phrase(&["one", "player", "has", "won", "more"])
        && parse_magic_games_that_day_tail(ts)
    {
        return Some(ConditionExpr::SinglePlayerWonMostGamesToday);
    }
    ts.restore(cp);

    // Bystander yes/no / answer conditions (`Flavor Judge`, `Bag Check`,
    // `Focused Funambulist`, `It That Gets Left Hanging`, `Phone a Friend`).
    // Deliberately excludes generic `they do` / `they don't` (handled as `Effect::IfPrevious`).
    if ts.eat_phrase(&["they", "say", "yes"]) {
        return Some(ConditionExpr::BystanderAnswered { expected: true });
    }
    if ts.eat_any_phrase(&[
        &["they", "say", "no"],
        &["they", "don't", "answer"],
        &["they", "won't"],
    ]) {
        return Some(ConditionExpr::BystanderAnswered { expected: false });
    }
    ts.restore(cp);

    // `they chose the same creature you chose` (`The Superlatorium`)
    if ts.eat_phrase(&["they", "chose", "the", "same", "creature"])
        && let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_word("chose")
    {
        return Some(ConditionExpr::BystanderChoseSameObject { player });
    }
    ts.restore(cp);

    // `the toy has wings` / `the toy has a horn` / `it has neither` (`Applejack`)
    if ts.eat_phrase(&["the", "toy", "has", "wings"]) {
        return Some(ConditionExpr::ExternalObjectHasTrait(
            crate::v2::ir::ExternalObjectTrait::Wings,
        ));
    }
    if ts.eat_phrase(&["the", "toy", "has", "a", "horn"]) {
        return Some(ConditionExpr::ExternalObjectHasTrait(
            crate::v2::ir::ExternalObjectTrait::Horn,
        ));
    }
    if ts.eat_phrase(&["it", "has", "neither"]) {
        return Some(ConditionExpr::ExternalObjectHasTrait(
            crate::v2::ir::ExternalObjectTrait::Neither,
        ));
    }
    ts.restore(cp);

    // `that person laughed` (`Pietra, Crafter of Clowns`)
    if ts.eat_phrase(&["that", "person", "laughed"]) {
        return Some(ConditionExpr::BystanderLaughed);
    }
    ts.restore(cp);

    // `there are more people in the room of a different gender than you are as you cast ~` (`Sex Appeal`)
    if ts.eat_phrase(&["there", "are", "more", "people", "in", "the", "room"])
        && eat_different_gender_tail(ts)
    {
        let cast_cp = ts.checkpoint();
        if !(ts.eat_phrase(&["as", "you", "cast"]) && ts.eat_tilde()) {
            ts.restore(cast_cp);
        }
        return Some(ConditionExpr::MorePeopleInRoomOfDifferentGender {
            player: PlayerRef::You,
        });
    }
    ts.restore(cp);

    // `<N> or more hands are touching <target>` (`A Real Handful`)
    if let Some(n) = ts.next_number(false)
        && let Ok(min_hands) = u32::try_from(n)
        && ts.eat_phrase(&["or", "more", "hands", "are", "touching"])
        && let Ok(target) = try_parse(ts, parse_subject_ref)
    {
        return Some(ConditionExpr::HandsTouchingAtLeast {
            target: Box::new(target),
            min_hands,
        });
    }
    ts.restore(cp);

    // `an opponent isn't touching their hand` (`Deadhead`)
    if ts.eat_phrase(&["an", "opponent", "isn't", "touching", "their", "hand"]) {
        return Some(ConditionExpr::PlayerTouchingOwnHand {
            player: PlayerRef::AnyOpponent,
            negated: true,
        });
    }
    ts.restore(cp);

    // `those cards completely cover <target>` (`Cover the Spot`)
    if ts.eat_phrase(&["those", "cards", "completely", "cover"])
        && let Ok(target) = try_parse(ts, parse_subject_ref)
    {
        return Some(ConditionExpr::DroppedCardsCompletelyCover {
            target: Box::new(target),
        });
    }
    ts.restore(cp);

    // `that card touches <target>` (`Dart Throw`)
    if ts.eat_phrase(&["that", "card", "touches"])
        && let Ok(target) = try_parse(ts, parse_subject_ref)
    {
        return Some(ConditionExpr::ThrownCardTouches {
            target: Box::new(target),
        });
    }
    ts.restore(cp);

    // `you stack at least <N> dice` (`Squirrel Stack`)
    if ts.eat_phrase(&["you", "stack", "at", "least"])
        && let Some(n) = ts.next_number(false)
        && let Ok(min_dice) = u32::try_from(n)
        && ts.eat_any_word(&["die", "dice"])
    {
        return Some(ConditionExpr::StackedDiceAtLeast {
            player: PlayerRef::You,
            min_dice,
        });
    }
    ts.restore(cp);

    // `it clears those creatures` (`Devil K. Nevil`)
    if ts.eat_phrase(&["it", "clears", "those", "creatures"]) {
        return Some(ConditionExpr::ClearedJumpedObjects);
    }
    ts.restore(cp);

    // `you sang a song the whole time you were searching and shuffling` (`Land Aid '04`)
    if let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["sang", "a", "song"])
        && eat_while_searching_and_shuffling_tail(ts)
    {
        return Some(ConditionExpr::SangSongWhileSearchingAndShuffling { player });
    }
    ts.restore(cp);

    // `(they | your opponent) guess(ed) wrong` (`Everythingamajig`, `My First Tome`, `Squirrel Farm`)
    if ts.eat_any_phrase(&[
        &["they", "guess", "wrong"],
        &["they", "guessed", "wrong"],
        &["your", "opponent", "guessed", "wrong"],
    ]) {
        return Some(ConditionExpr::OpponentGuessedWrong);
    }
    ts.restore(cp);

    // `you guessed correctly` (`Blufferfish`)
    if ts.eat_phrase(&["you", "guessed", "correctly"]) {
        return Some(ConditionExpr::GuessedCorrectly {
            player: PlayerRef::You,
        });
    }
    ts.restore(cp);

    // `you spell it correctly` (`Spelling Bee`)
    if ts.eat_phrase(&["you", "spell", "it", "correctly"]) {
        return Some(ConditionExpr::SpelledWordCorrectly {
            player: PlayerRef::You,
        });
    }
    ts.restore(cp);

    // `the cracks in ~'s art are completely covered` (`Astroquarium`)
    if ts.eat_phrase(&["the", "cracks", "in"])
        && ts.eat_tilde()
        && ts.eat_phrase(&["'s", "art", "are", "completely", "covered"])
    {
        return Some(ConditionExpr::ArtCracksCompletelyCovered {
            subject: Box::new(SubjectRef::SelfObject),
        });
    }
    ts.restore(cp);

    // `their guess appears in that card's name` (`Guess Your Fate`)
    if ts.eat_phrase(&["their", "guess", "appears", "in"])
        && ts.eat_phrase(&["that", "card's", "name"])
    {
        return Some(ConditionExpr::BystanderGuessInCardName);
    }
    ts.restore(cp);

    // `<viewer> can see <target> from your/their seat` (`Gobsmacked`)
    if let Ok(viewer) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["can", "see"])
        && let Ok(target) = try_parse(ts, parse_player_ref)
        && ts.eat_any_phrase(&[&["from", "your", "seat"], &["from", "their", "seat"]])
    {
        return Some(ConditionExpr::CanSeePlayerFromSeat { viewer, target });
    }
    ts.restore(cp);

    // Physical dexterity flip conditions (`Chaos Orb`, `Falling Star`, `Orcish Paratroopers`, `Trapeze Artist`)
    if let Ok(object) = try_parse(ts, parse_subject_ref)
        && let Some((must_land_face_up, negated)) = parse_flip_turnover_tail(ts)
    {
        return Some(ConditionExpr::FlipTurnedOver {
            object: Box::new(object),
            must_land_face_up,
            negated,
        });
    }
    ts.restore(cp);

    // `<player> catch(es) <subj> with one hand` (`Clay Pigeon`)
    if let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_any_word(&["catch", "catches"])
        && let Ok(object) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["with", "one", "hand"])
    {
        return Some(ConditionExpr::CaughtWithOneHand {
            player,
            object: Box::new(object),
        });
    }
    ts.restore(cp);

    // `you're touching one or more of those cards` (`Hot Fix`)
    if ts.eat_phrase(&["you're", "touching", "one", "or", "more"])
        && ts.eat_phrase(&["of", "those", "cards"])
    {
        return Some(ConditionExpr::PlayerTouchingCards {
            player: PlayerRef::You,
        });
    }
    ts.restore(cp);

    // `<player> swats the table within <N> seconds` (`Goblin S.W.A.T. Team`)
    if let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["swats", "the", "table", "within"])
        && let Some(n) = ts.next_number(false)
        && let Ok(seconds) = u32::try_from(n)
        && ts.eat_any_word(&["seconds", "second"])
    {
        return Some(ConditionExpr::PlayerSwatsTableWithinSeconds { player, seconds });
    }
    ts.restore(cp);

    None
}

fn parse_magic_games_that_day_tail(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["magic", "games", "that", "day", "than"])
        && ts.eat_phrase(&["any", "other", "player"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_flip_turnover_tail(ts: &mut TokenStream<'_>) -> Option<(bool, bool)> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["turns", "over", "completely"]) && eat_at_least_once_during_flip(ts) {
        let must_land_face_up = ts.eat_phrase(&["and", "lands", "face", "up"]);
        return Some((must_land_face_up, false));
    }
    ts.restore(cp);
    if (ts.eat_phrase(&["doesn't", "turn", "completely", "over"])
        || ts.eat_phrase(&["doesn't", "turn", "over", "completely"]))
        && eat_at_least_once_during_flip(ts)
    {
        return Some((false, true));
    }
    ts.restore(cp);
    if ts.eat_phrase(&["lands", "face", "down", "or"])
        && ts.eat_phrase(&["didn't", "turn", "over", "completely"])
        && eat_at_least_once_during_flip(ts)
    {
        return Some((true, true));
    }
    ts.restore(cp);
    None
}

fn eat_at_least_once_during_flip(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["at", "least", "once", "during", "the", "flip"])
}

fn parse_uncrossed_digit_tail(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["one", "or", "more", "uncrossed", "digits"])
        && ts.eat_phrase(&["in", "the", "chosen", "number"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_silver_gold_orange_purple_symbol(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["with", "a", "silver"])
        && ts.eat_comma()
        && ts.eat_word("gold")
        && ts.eat_comma()
        && ts.eat_word("orange")
        && ts.eat_comma()
        && ts.eat_phrase(&["or", "purple", "expansion", "symbol"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_all_alphabet_letters_tail(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_word("all")
        && ts.next_number(false) == Some(26)
        && ts.eat_phrase(&["letters", "of", "the", "english", "alphabet"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_card_rarity(ts: &mut TokenStream<'_>) -> Option<crate::v2::ir::CardRarity> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["mythic", "rare"]) {
        return Some(crate::v2::ir::CardRarity::MythicRare);
    }
    if ts.eat_word("rare") {
        return Some(crate::v2::ir::CardRarity::Rare);
    }
    if ts.eat_word("uncommon") {
        return Some(crate::v2::ir::CardRarity::Uncommon);
    }
    if ts.eat_word("common") {
        return Some(crate::v2::ir::CardRarity::Common);
    }
    ts.restore(cp);
    None
}

fn parse_citys_blessing_and_initiative(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["and", "have", "the", "city's", "blessing"])
        && ts.eat_phrase(&["and", "the", "initiative"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_is_on_your_buddy_list(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["is", "on", "your", "buddy", "list"]) {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_since_your_last_turn_ended(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["since", "your", "last", "turn", "ended"]) {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_different_gender_tail(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["of", "a", "different", "gender", "than", "you", "are"]) {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_while_searching_and_shuffling_tail(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&[
        "the",
        "whole",
        "time",
        "you",
        "were",
        "searching",
        "and",
        "shuffling",
    ]) {
        return true;
    }
    ts.restore(cp);
    false
}
