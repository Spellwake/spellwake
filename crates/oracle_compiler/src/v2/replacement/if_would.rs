//! `If <event> would ...` replacement effect parser for `v2`.

use crate::v2::clause::parse_effect_sentence;
use crate::v2::filter::{parse_counter_kind, parse_object_filter, parse_subject_ref};
use crate::v2::ir::{
    DamageReplacement, ObjectFilter, PlayerRef, PlayerReplacementKind, PlayerTriggerKind,
    Replacement, ReplacementRuleKind, SubjectRef, TokenReplacementKind, TriggerEvent, ValueExpr,
    ZoneKind,
};
use crate::v2::parser::{PResult, TokenStream, opt, try_parse};
use crate::v2::static_ability::cond_ext::parse_static_condition;
use crate::v2::value::parse_value_expr;

use super::{
    eat_period_eof, lookup_predefined_token, parse_die_sides_word, parse_effect_sentences_commit,
    parse_instead_clause, parse_possessive_player_control, wrap_optional, wrap_while_cond,
};

fn parse_half_that_many_tail(
    ts: &mut TokenStream<'_>,
    counters: bool,
    include_players: bool,
) -> Option<crate::ast::Rounding> {
    let cp = ts.checkpoint();
    if !ts.eat_phrase(&["half", "that", "many", "of", "each", "of", "those"]) {
        ts.restore(cp);
        return None;
    }
    let _ = ts.eat_phrase(&["kinds", "of"]);
    let noun_ok = if counters {
        ts.eat_word("counters")
            && ts.eat_phrase(&["on", "that", "permanent"])
            && (!include_players || ts.eat_phrase(&["or", "player"]))
    } else {
        ts.eat_word("tokens")
    };
    if !noun_ok {
        ts.restore(cp);
        return None;
    }
    let saw_instead_before = ts.eat_word("instead");
    let _ = ts.eat_comma();
    let rounding = if ts.eat_phrase(&["rounded", "up"]) {
        crate::ast::Rounding::Up
    } else {
        let _ = ts.eat_phrase(&["rounded", "down"]);
        crate::ast::Rounding::Down
    };
    let _ = ts.eat_comma();
    let saw_instead_after = ts.eat_word("instead");
    if saw_instead_before || saw_instead_after {
        return Some(rounding);
    }
    ts.restore(cp);
    None
}

fn parse_roll_dice_replacement(ts: &mut TokenStream<'_>) -> Option<Replacement> {
    let cp = ts.checkpoint();
    if !ts.eat_word("roll") {
        return None;
    }
    let (single_die, planar) = if ts.eat_phrase(&["one", "or", "more"]) {
        let planar = ts.eat_word("planar");
        if !ts.eat_word("dice") {
            ts.restore(cp);
            return None;
        }
        (false, planar)
    } else if ts.eat_word("a") {
        let planar = ts.eat_word("planar");
        if !ts.eat_word("die") {
            ts.restore(cp);
            return None;
        }
        (true, planar)
    } else {
        ts.restore(cp);
        return None;
    };
    if !ts.eat_comma() {
        ts.restore(cp);
        return None;
    }
    let leading_instead = ts.eat_word("instead");
    if !ts.eat_word("roll") {
        ts.restore(cp);
        return None;
    }
    let rolled_extra = if single_die {
        ts.next_number(false) == Some(2) && {
            let _ = ts.eat_phrase(&["of", "those"]);
            (!planar || ts.eat_word("planar")) && ts.eat_word("dice")
        }
    } else {
        ts.eat_phrase(&["that", "many"])
            && (!planar || ts.eat_word("planar"))
            && ts.eat_phrase(&["dice", "plus"])
            && ts.next_number(false) == Some(1)
    };
    if !rolled_extra || !ts.eat_word("and") {
        ts.restore(cp);
        return None;
    }
    let rule = if !planar && ts.eat_phrase(&["ignore", "the", "lowest", "roll"]) {
        PlayerReplacementKind::RollDicePlusOneIgnoreLowest
    } else if ts.eat_word("ignore") && ts.next_number(false) == Some(1) {
        let _ = ts.eat_any_phrase(&[
            &["of", "those", "rolls"],
            &["of", "those", "results"],
            &["of", "them"],
        ]) || ts.eat_any_word(&["roll", "result"]);
        PlayerReplacementKind::RollDiceIgnoreOne { planar }
    } else {
        ts.restore(cp);
        return None;
    };
    if (leading_instead || ts.eat_word("instead")) && eat_period_eof(ts) {
        return Some(Replacement::PlayerRule {
            player: PlayerRef::You,
            rule,
        });
    }
    ts.restore(cp);
    None
}

fn parse_flip_two_coins_replacement(ts: &mut TokenStream<'_>) -> Option<Replacement> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["flip", "a", "coin"]) && ts.eat_comma() {
        let leading_instead = ts.eat_word("instead");
        if ts.eat_word("flip")
            && ts.next_number(false) == Some(2)
            && ts.eat_phrase(&["coins", "and", "ignore"])
            && ts.next_number(false) == Some(1)
            && (leading_instead || ts.eat_word("instead"))
            && eat_period_eof(ts)
        {
            return Some(Replacement::PlayerRule {
                player: PlayerRef::You,
                rule: PlayerReplacementKind::FlipTwoCoinsIgnoreOne,
            });
        }
    }
    ts.restore(cp);
    None
}

fn parse_learn_instead_replacement(ts: &mut TokenStream<'_>) -> Option<Replacement> {
    let cp = ts.checkpoint();
    if ts.eat_word("learn") && ts.eat_comma() {
        let optional = ts.eat_phrase(&["you", "may"]);
        let lead_cp = ts.checkpoint();
        if ts.eat_word("instead")
            && let Some(effs) = parse_effect_sentences_commit(ts)
            && !effs.is_empty()
            && eat_period_eof(ts)
        {
            return Some(Replacement::PlayerRule {
                player: PlayerRef::You,
                rule: PlayerReplacementKind::LearnInstead(wrap_optional(optional, effs)),
            });
        }
        ts.restore(lead_cp);
        if let Ok(effs) = parse_instead_clause(ts)
            && !effs.is_empty()
            && eat_period_eof(ts)
        {
            return Some(Replacement::PlayerRule {
                player: PlayerRef::You,
                rule: PlayerReplacementKind::LearnInstead(wrap_optional(optional, effs)),
            });
        }
    }
    ts.restore(cp);
    None
}

fn parse_excess_damage_redirect(ts: &mut TokenStream<'_>) -> Option<Replacement> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["excess", "damage", "would", "be", "dealt", "to"])
        && let Ok(orig_subj) = try_parse(ts, parse_subject_ref)
    {
        let _ = ts.eat_phrase(&["this", "way"]);
        if ts.eat_comma() {
            let leading_instead = ts.eat_word("instead");
            if ts.eat_any_phrase(&[
                &["that", "excess", "damage", "is", "dealt", "to"],
                &["that", "damage", "is", "dealt", "to"],
            ]) && let Ok(target) = try_parse(ts, parse_subject_ref)
                && !matches!(
                    orig_subj,
                    SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::TheRest)
                )
            {
                let mut rider = Vec::new();
                let rcp = ts.checkpoint();
                if ts.eat_word("and") {
                    if let Ok(r) = try_parse(ts, parse_effect_sentence)
                        && !r.is_empty()
                    {
                        rider.extend(r);
                    } else {
                        ts.restore(rcp);
                        if ts.eat_phrase(&["and", "you", "convert"])
                            && matches!(
                                try_parse(ts, parse_subject_ref),
                                Ok(SubjectRef::SelfObject
                                    | SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It))
                            )
                        {
                            rider.push(crate::v2::ir::Effect::MutateObject {
                                subject: SubjectRef::SelfObject,
                                mutation: crate::v2::ir::ObjectMutation::StateAction(
                                    crate::v2::ir::ObjectStateAction::Transform,
                                ),
                                duration: crate::v2::ir::Duration::Instant,
                            });
                        } else {
                            ts.restore(rcp);
                        }
                    }
                }
                if (leading_instead || ts.eat_word("instead")) && eat_period_eof(ts) {
                    return Some(Replacement::ExcessDamageRedirect {
                        from: orig_subj,
                        target,
                        rider: (!rider.is_empty()).then_some(rider),
                    });
                }
            }
        }
    }
    ts.restore(cp);
    None
}

fn parse_dying_dealt_damage_exile(ts: &mut TokenStream<'_>) -> Option<Replacement> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["a", "creature", "dealt", "damage"]) {
        let _ = ts.eat_phrase(&["this", "turn"]);
        if ts.eat_word("by") {
            let tilde_cp = ts.checkpoint();
            if ts.eat_tilde() {
                ts.restore(cp);
                return None;
            }
            ts.restore(tilde_cp);
            if let Ok(source) = try_parse(ts, parse_object_filter) {
                let _ = ts.eat_phrase(&["this", "turn"]);
                if ts.eat_phrase(&["would", "die"])
                    && ts.eat_comma()
                    && ts.eat_phrase(&["exile", "it", "instead"])
                    && eat_period_eof(ts)
                {
                    return Some(Replacement::DyingDealtDamageExile { source });
                }
            }
        }
    }
    ts.restore(cp);
    None
}

fn eat_mana_override_cost(ts: &mut TokenStream<'_>) -> Option<crate::v2::ir::ManaCost> {
    if let Some(mc) = ts.eat_mana_cost() {
        Some(mc)
    } else if ts.eat_phrase(&["colorless", "mana"]) {
        Some(crate::v2::ir::ManaCost {
            symbols: vec![crate::v2::ir::ManaSymbol::Colorless],
        })
    } else {
        None
    }
}

fn eat_token_multiplier(ts: &mut TokenStream<'_>) -> Option<u8> {
    if ts.eat_phrase(&["twice", "that", "many"]) {
        Some(2)
    } else if ts.eat_phrase(&["three", "times", "that", "many"]) {
        Some(3)
    } else {
        None
    }
}

fn is_anaphoric_same_target(orig: &SubjectRef, tail: &SubjectRef) -> bool {
    use crate::v2::ir::AnaphoraRef;
    if orig == tail {
        return true;
    }
    match (orig, tail) {
        (SubjectRef::Player(_), SubjectRef::Player(PlayerRef::ThatPlayer)) => true,
        (
            SubjectRef::Group(flt) | SubjectRef::All(flt) | SubjectRef::Each(flt),
            SubjectRef::Anaphora(
                AnaphoraRef::ThatPermanent
                | AnaphoraRef::ThatCreature
                | AnaphoraRef::It
                | AnaphoraRef::Them
                | AnaphoraRef::ThosePermanents
                | AnaphoraRef::ThoseCreatures,
            ),
        ) => {
            matches!(
                tail,
                SubjectRef::Anaphora(
                    AnaphoraRef::ThatPermanent
                        | AnaphoraRef::It
                        | AnaphoraRef::Them
                        | AnaphoraRef::ThosePermanents
                )
            ) || (flt.any_types.0 & crate::ast::CardTypeMask::CREATURE.0) != 0
                || (flt.all_types.0 & crate::ast::CardTypeMask::CREATURE.0) != 0
        }
        (
            SubjectRef::SelfObject | SubjectRef::Anaphora(_),
            SubjectRef::Anaphora(
                AnaphoraRef::It
                | AnaphoraRef::ThatPermanent
                | AnaphoraRef::ThatCreature
                | AnaphoraRef::SameTarget,
            ),
        ) => true,
        (SubjectRef::Compound(a), SubjectRef::Compound(b)) if a.len() == 2 && b.len() == 2 => {
            let has_anaphora = b.iter().any(|e| {
                matches!(
                    e,
                    SubjectRef::Anaphora(_) | SubjectRef::Player(PlayerRef::ThatPlayer)
                )
            });
            if !has_anaphora {
                return false;
            }
            let plain_permanent = ObjectFilter {
                any_permanent: true,
                ..Default::default()
            };
            let match_elem = |x: &SubjectRef, y: &SubjectRef| {
                is_anaphoric_same_target(x, y)
                    || matches!(
                        (x, y),
                        (
                            SubjectRef::Group(_) | SubjectRef::All(_) | SubjectRef::Each(_),
                            SubjectRef::Group(g)
                        ) if g.as_ref() == &plain_permanent
                    )
                    || matches!(
                        (x, y),
                        (
                            SubjectRef::Player(_),
                            SubjectRef::Player(PlayerRef::AnyPlayer)
                        )
                    )
            };
            (match_elem(&a[0], &b[0]) && match_elem(&a[1], &b[1]))
                || (match_elem(&a[0], &b[1]) && match_elem(&a[1], &b[0]))
        }
        _ => false,
    }
}

fn resolve_optional_to_target(
    ts: &mut TokenStream<'_>,
    existing: &Option<SubjectRef>,
    allow_or_noun: bool,
) -> PResult<Option<SubjectRef>> {
    let cp = ts.checkpoint();
    if !ts.eat_word("to") {
        return Ok(existing.clone());
    }
    let first = match try_parse(ts, parse_subject_ref) {
        Ok(s) => s,
        Err(e) => {
            ts.restore(cp);
            return Err(e);
        }
    };
    let tail = if allow_or_noun && ts.eat_word("or") {
        let second = if let Ok(s2) = try_parse(ts, parse_subject_ref) {
            s2
        } else if ts.eat_word("permanent") {
            SubjectRef::Group(Box::new(ObjectFilter {
                any_permanent: true,
                ..Default::default()
            }))
        } else if ts.eat_word("player") {
            SubjectRef::Player(PlayerRef::AnyPlayer)
        } else {
            ts.restore(cp);
            return Err(ts.err("expected target after `or` in damage replacement"));
        };
        SubjectRef::Compound(vec![first, second])
    } else {
        first
    };
    match existing {
        None => Ok(Some(tail)),
        Some(orig) if is_anaphoric_same_target(orig, &tail) => Ok(Some(orig.clone())),
        Some(_) => {
            ts.restore(cp);
            Err(ts.err("conflicting target in damage replacement"))
        }
    }
}

fn parse_planar_deck_ref(ts: &mut TokenStream<'_>) -> Option<crate::v2::ir::ZoneRef> {
    let cp = ts.checkpoint();
    if let Ok(z) = try_parse(ts, crate::v2::filter::parse_zone_ref)
        && z.zone == ZoneKind::PlanarDeck
    {
        return Some(z);
    }
    ts.restore(cp);
    let owner = if ts.eat_word("your") {
        crate::v2::ir::ZoneOwner::You
    } else if ts.eat_word("their") || ts.eat_phrase(&["that", "player's"]) {
        crate::v2::ir::ZoneOwner::ThatPlayer
    } else {
        crate::v2::ir::ZoneOwner::Default
    };
    if ts.eat_phrase(&["planar", "deck"]) {
        return Some(crate::v2::ir::ZoneRef {
            zone: ZoneKind::PlanarDeck,
            owner,
        });
    }
    ts.restore(cp);
    None
}

fn filter_excludes_cast_this_way(flt: &ObjectFilter) -> bool {
    use crate::v2::ir::{FilterPredicate, PriorActionKind};
    flt.predicates.iter().any(|p| match p {
        FilterPredicate::Exclude(subj) => match subj.as_ref() {
            SubjectRef::Group(inner) => inner.predicates.iter().any(|ip| {
                matches!(
                    ip,
                    FilterPredicate::AffectedByPriorAction(PriorActionKind::CastThisWay)
                )
            }),
            _ => false,
        },
        _ => false,
    })
}

fn parse_cycling_exile_cast_body(ts: &mut TokenStream<'_>) -> Option<Vec<crate::v2::ir::Effect>> {
    use crate::v2::ir::{AnaphoraRef, Effect, EntryModifiers, FilterPredicate, ZoneOpKind};
    let cp = ts.checkpoint();
    // S1: `exile cards from the top of <lib> until <player> exile <card> that shares a card type with the cycled <card>.`
    if ts.eat_phrase(&["exile", "cards", "from", "the", "top", "of"])
        && let Ok(lib_z) = try_parse(ts, crate::v2::filter::parse_zone_ref)
        && lib_z.zone == ZoneKind::Library
        && ts.eat_word("until")
        && let Ok(actor) = try_parse(ts, crate::v2::filter::parse_player_ref)
        && ts.eat_any_word(&["exile", "exiles"])
        && let Ok(mut target_flt) = try_parse(ts, parse_object_filter)
        && target_flt.any_card
    {
        let already_shares = target_flt
            .predicates
            .iter()
            .any(|p| matches!(p, FilterPredicate::SharesAnyCardTypeWith(_)));
        let shares_ok = if already_shares {
            true
        } else if ts.eat_phrase(&[
            "that", "shares", "a", "card", "type", "with", "the", "cycled",
        ]) && let Ok(cycled_flt) = try_parse(ts, parse_object_filter)
            && cycled_flt.any_card
        {
            target_flt
                .predicates
                .push(FilterPredicate::SharesAnyCardTypeWith(Box::new(
                    SubjectRef::Anaphora(AnaphoraRef::ThatCard),
                )));
            true
        } else {
            false
        };
        if shares_ok && ts.eat_period() {
            let mut out = vec![Effect::ZoneOp {
                actor,
                op: ZoneOpKind::ExileUntilReveal {
                    filter: Box::new(target_flt),
                },
                subject: SubjectRef::TopCardOf(lib_z),
                from: vec![lib_z],
                to: None,
                modifiers: EntryModifiers::default(),
                except: None,
                count: None,
            }];
            // S2: `<effect sentence>.` (e.g. `You may cast that card without paying its mana cost.`)
            let s2_start = ts.pos;
            let mut s2_end = s2_start;
            while s2_end < ts.tokens.len()
                && !matches!(ts.tokens[s2_end].kind, crate::v2::lexer::TokenKind::Period)
            {
                s2_end += 1;
            }
            let mut s2_sub = ts.sub_stream(
                &ts.tokens[s2_start..s2_end],
                crate::v2::ir::ParseStage::Effect,
            );
            if let Ok(s2_effs) = parse_effect_sentence(&mut s2_sub)
                && !s2_effs.is_empty()
                && s2_sub.is_eof()
            {
                out.extend(s2_effs);
                ts.commit_substream_eof(s2_end, &s2_sub);
                if ts.eat_period() {
                    // S3: `[Then] put the <exiled cards> that weren't cast this way <dest>.`
                    let _ = ts.eat_word("then");
                    if ts.eat_phrase(&["put", "the"])
                        && let Ok(ex_flt) = try_parse(ts, parse_object_filter)
                        && ex_flt.any_card
                        && (filter_excludes_cast_this_way(&ex_flt)
                            || ts.eat_phrase(&["that", "weren't", "cast", "this", "way"]))
                        && let Ok((dest, _)) = try_parse(ts, crate::v2::filter::parse_zone_dest)
                        && eat_period_eof(ts)
                    {
                        out.push(Effect::ZoneOp {
                            actor,
                            op: ZoneOpKind::Move,
                            subject: SubjectRef::Anaphora(AnaphoraRef::TheRest),
                            from: Vec::new(),
                            to: Some(dest),
                            modifiers: EntryModifiers::default(),
                            except: None,
                            count: None,
                        });
                        return Some(out);
                    }
                }
            }
        }
    }
    ts.restore(cp);
    None
}

fn parse_stage4c_if_would_replacement(ts: &mut TokenStream<'_>) -> Option<Replacement> {
    use crate::v2::ir::{AnaphoraRef, CounterKind, FilterPredicate, LibraryPosition};
    let cp = ts.checkpoint();

    // `a card would be put into enchanted player's graveyard from anywhere, instead <that card> is revealed and put <bottom of library>.`
    if let Ok(card_flt) = try_parse(ts, parse_object_filter)
        && card_flt.any_card
        && ts.eat_phrase(&["would", "be", "put", "into"])
        && let Ok(src_zone) = try_parse(ts, crate::v2::filter::parse_zone_ref)
        && src_zone.zone == ZoneKind::Graveyard
        && ts.eat_phrase(&["from", "anywhere"])
        && ts.eat_comma()
        && ts.eat_word("instead")
        && matches!(
            try_parse(ts, parse_subject_ref),
            Ok(SubjectRef::Anaphora(
                AnaphoraRef::ThatCard | AnaphoraRef::It
            ))
        )
        && ts.eat_phrase(&["is", "revealed", "and", "put"])
        && let Ok((dest, _)) = try_parse(ts, crate::v2::filter::parse_zone_dest)
        && dest.zone == ZoneKind::Library
        && dest.library_position == Some(LibraryPosition::Bottom)
        && eat_period_eof(ts)
    {
        let player = match src_zone.owner {
            crate::v2::ir::ZoneOwner::You => Some(PlayerRef::You),
            crate::v2::ir::ZoneOwner::Opponent | crate::v2::ir::ZoneOwner::Opponents => {
                Some(PlayerRef::AnyOpponent)
            }
            crate::v2::ir::ZoneOwner::TargetPlayer => Some(PlayerRef::TargetPlayer),
            crate::v2::ir::ZoneOwner::TargetOpponent => Some(PlayerRef::TargetOpponent),
            crate::v2::ir::ZoneOwner::EnchantedPlayer => Some(PlayerRef::EnchantedPlayer),
            crate::v2::ir::ZoneOwner::ThatPlayer => Some(PlayerRef::ThatPlayer),
            crate::v2::ir::ZoneOwner::EachPlayer => Some(PlayerRef::EachPlayer),
            crate::v2::ir::ZoneOwner::DefendingPlayer => Some(PlayerRef::DefendingPlayer),
            crate::v2::ir::ZoneOwner::Any => Some(PlayerRef::AnyPlayer),
            _ => None,
        };
        if let Some(player) = player {
            return Some(Replacement::GraveyardToLibraryBottomRevealed {
                player,
                filter: card_flt,
            });
        }
    }
    ts.restore(cp);

    // `a cycling ability of <flt> would cause <player> to draw <card>, instead <effects>.`
    if ts.eat_phrase(&["a", "cycling", "ability", "of"])
        && let Ok(filter) = try_parse(ts, parse_object_filter)
        && !filter.is_empty()
        && ts.eat_phrase(&["would", "cause"])
        && let Ok(PlayerRef::You) = try_parse(ts, crate::v2::filter::parse_player_ref)
        && ts.eat_phrase(&["to", "draw"])
        && let Ok(c_flt) = try_parse(ts, parse_object_filter)
        && c_flt.any_card
        && ts.eat_comma()
        && ts.eat_word("instead")
    {
        if let Some(instead) = parse_effect_sentences_commit(ts)
            && !instead.is_empty()
            && eat_period_eof(ts)
        {
            return Some(Replacement::CyclingDrawInstead { filter, instead });
        }
        if let Some(instead) = parse_cycling_exile_cast_body(ts) {
            return Some(Replacement::CyclingDrawInstead { filter, instead });
        }
    }
    ts.restore(cp);

    // `<flt> would assemble a Contraption, <it> assembles <N> Contraptions instead.`
    if let Ok(filter) = try_parse(ts, parse_object_filter)
        && !filter.is_empty()
        && ts.eat_phrase(&["would", "assemble"])
        && ts.eat_any_word(&["a", "an"])
        && ts.eat_word("contraption")
        && ts.eat_comma()
        && matches!(
            try_parse(ts, parse_subject_ref),
            Ok(SubjectRef::Anaphora(AnaphoraRef::It))
        )
        && ts.eat_any_word(&["assembles", "assemble"])
        && let Some(count) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
        && count >= 1
        && ts.eat_any_word(&["contraptions", "contraption"])
        && ts.eat_word("instead")
        && eat_period_eof(ts)
    {
        return Some(Replacement::AssembleContraptionMultiply { filter, count });
    }
    ts.restore(cp);

    // `<opponent> who controls at least as many <lands> as <you> do would put <a land> <onto bf>, <that player> instead puts <that land> <onto bf> then sacrifices <a land> of their choice.`
    if let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
        && ts.eat_phrase(&["who", "controls", "at", "least", "as", "many"])
        && let Ok(l1) = try_parse(ts, parse_object_filter)
        && (l1.any_types.0 & crate::ast::CardTypeMask::LAND.0) != 0
        && ts.eat_word("as")
        && matches!(
            try_parse(ts, crate::v2::filter::parse_player_ref),
            Ok(PlayerRef::You)
        )
        && ts.eat_any_word(&["do", "does"])
        && ts.eat_phrase(&["would", "put"])
        && let Ok(l2) = try_parse(ts, parse_object_filter)
        && (l2.any_types.0 & crate::ast::CardTypeMask::LAND.0) != 0
        && let Ok((d1, _)) = try_parse(ts, crate::v2::filter::parse_zone_dest)
        && d1.zone == ZoneKind::Battlefield
        && ts.eat_comma()
        && matches!(
            try_parse(ts, crate::v2::filter::parse_player_ref),
            Ok(PlayerRef::ThatPlayer)
        )
        && ts.eat_phrase(&["instead", "puts"])
        && matches!(
            try_parse(ts, parse_subject_ref),
            Ok(SubjectRef::Anaphora(
                AnaphoraRef::ThatLand | AnaphoraRef::It
            ))
        )
        && let Ok((d2, _)) = try_parse(ts, crate::v2::filter::parse_zone_dest)
        && d2.zone == ZoneKind::Battlefield
        && ts.eat_phrase(&["then", "sacrifices"])
        && let Ok(l3) = try_parse(ts, parse_object_filter)
        && (l3.any_types.0 & crate::ast::CardTypeMask::LAND.0) != 0
        && (l3
            .predicates
            .iter()
            .any(|p| matches!(p, FilterPredicate::OfPlayerChoice(_)))
            || ts.eat_phrase(&["of", "their", "choice"]))
        && eat_period_eof(ts)
    {
        return Some(Replacement::LandEnterWithExcessSacrifice { player });
    }
    ts.restore(cp);

    // `damage dealt to <planeswalker flt> [of the chosen type] would result in all loyalty counters on <it> being removed, instead all but 1 of those counters are removed.`
    if ts.eat_phrase(&["damage", "dealt", "to"])
        && let Ok(mut filter) = try_parse(ts, parse_object_filter)
        && !filter.is_empty()
    {
        if ts.eat_phrase(&["of", "the", "chosen", "type"]) {
            let pw_mask = crate::ast::CardTypeMask::PLANESWALKER.0;
            let pred = if (filter.any_types.0 & pw_mask) != 0 || (filter.all_types.0 & pw_mask) != 0
            {
                FilterPredicate::OfChosenPlaneswalkerType
            } else {
                FilterPredicate::OfChosenCreatureType
            };
            filter.predicates.push(pred);
        }
        if ts.eat_phrase(&["would", "result", "in", "all"])
            && matches!(try_parse(ts, parse_counter_kind), Ok(CounterKind::Loyalty))
            && ts.eat_phrase(&["counters", "on"])
            && matches!(
                try_parse(ts, parse_subject_ref),
                Ok(SubjectRef::Anaphora(AnaphoraRef::It))
            )
            && ts.eat_phrase(&["being", "removed"])
            && ts.eat_comma()
            && ts.eat_phrase(&["instead", "all", "but"])
            && ts.next_number(false) == Some(1)
            && ts.eat_phrase(&["of", "those", "counters", "are", "removed"])
            && eat_period_eof(ts)
        {
            return Some(Replacement::DamageToPlaneswalkerLeavesOneLoyalty { filter });
        }
    }
    ts.restore(cp);

    // `<subj> would deal combat damage to 1 of your opponents, <it> deals (double|triple) that damage to <that player> instead.`
    if let Ok(source) = try_parse(ts, parse_subject_ref)
        && !matches!(source, SubjectRef::Group(_))
        && ts.eat_phrase(&["would", "deal", "combat", "damage", "to"])
        && ts.next_number(false) == Some(1)
        && ts.eat_phrase(&["of", "your", "opponents"])
        && ts.eat_comma()
        && matches!(
            try_parse(ts, parse_subject_ref),
            Ok(SubjectRef::Anaphora(_))
        )
        && ts.eat_any_word(&["deals", "deal"])
    {
        let factor = if ts.eat_word("double") {
            Some(2u8)
        } else if ts.eat_word("triple") {
            Some(3u8)
        } else {
            None
        };
        if let Some(factor) = factor
            && ts.eat_phrase(&["that", "damage", "to"])
            && matches!(
                try_parse(ts, crate::v2::filter::parse_player_ref),
                Ok(PlayerRef::ThatPlayer)
            )
            && ts.eat_word("instead")
            && eat_period_eof(ts)
        {
            return Some(Replacement::DamageCombatMultiplyToOpponent {
                source,
                opponent: PlayerRef::AnyOpponent,
                factor,
            });
        }
    }
    ts.restore(cp);

    // `a spell or ability that targets <tgt> would cause a source to deal damage to <tgt> [this turn], prevent that damage.`
    if ts.eat_phrase(&["a", "spell", "or", "ability", "that", "targets"])
        && let Ok(target) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&[
            "would", "cause", "a", "source", "to", "deal", "damage", "to",
        ])
        && let Ok(target2) = try_parse(ts, parse_subject_ref)
        && target == target2
    {
        let _ = ts.eat_phrase(&["this", "turn"]);
        if ts.eat_comma() && ts.eat_phrase(&["prevent", "that", "damage"]) && eat_period_eof(ts) {
            return Some(Replacement::DamageFromTargetingSpellPrevented { target });
        }
    }
    ts.restore(cp);

    // `1 or more <flt> would enter from <exile> or after being cast from <exile>, their owners shuffle <them> into <libraries> instead.`
    if ts.next_number(false) == Some(1)
        && ts.eat_phrase(&["or", "more"])
        && let Ok(filter) = try_parse(ts, parse_object_filter)
        && !filter.is_empty()
        && ts.eat_phrase(&["would", "enter", "from"])
        && let Ok(z1) = try_parse(ts, crate::v2::filter::parse_zone_ref)
        && z1.zone == ZoneKind::Exile
        && ts.eat_phrase(&["or", "after", "being", "cast", "from"])
        && let Ok(z2) = try_parse(ts, crate::v2::filter::parse_zone_ref)
        && z2.zone == ZoneKind::Exile
        && ts.eat_comma()
        && ts.eat_phrase(&["their", "owners", "shuffle"])
        && matches!(
            try_parse(ts, parse_subject_ref),
            Ok(SubjectRef::Anaphora(AnaphoraRef::Them))
        )
        && ts.eat_word("into")
        && let Ok(lib_z) = try_parse(ts, crate::v2::filter::parse_zone_ref)
        && lib_z.zone == ZoneKind::Library
        && ts.eat_word("instead")
        && eat_period_eof(ts)
    {
        return Some(Replacement::EntersFromExileShuffleInstead { filter });
    }
    ts.restore(cp);

    // `<creature> dealt damage by (the targeted <creature> | <subj>) would die [this turn], exile <that creature> instead.`
    if let Ok(dying_flt) = try_parse(ts, parse_object_filter)
        && (dying_flt.any_types.0 & crate::ast::CardTypeMask::CREATURE.0) != 0
        && ts.eat_phrase(&["dealt", "damage", "by"])
    {
        let src_opt = if ts.eat_phrase(&["the", "targeted"])
            && let Ok(t_flt) = try_parse(ts, parse_object_filter)
            && !t_flt.is_empty()
        {
            Some(SubjectRef::Anaphora(AnaphoraRef::ThatCreature))
        } else {
            try_parse(ts, parse_subject_ref).ok()
        };
        if let Some(source) = src_opt
            && !matches!(source, SubjectRef::Group(_))
            && ts.eat_phrase(&["would", "die"])
        {
            let _ = ts.eat_phrase(&["this", "turn"]);
            if ts.eat_comma()
                && ts.eat_word("exile")
                && matches!(
                    try_parse(ts, parse_subject_ref),
                    Ok(SubjectRef::Anaphora(
                        AnaphoraRef::ThatCreature | AnaphoraRef::It
                    ))
                )
                && ts.eat_word("instead")
                && eat_period_eof(ts)
            {
                return Some(Replacement::CreatureDealtDamageByDiesExile { source });
            }
        }
    }
    ts.restore(cp);

    // `you've cycled a card named <CardName> <N> or more times this game, put <it> <onto bf> from <gy> instead.`
    if ts.eat_phrase(&["you've", "cycled", "a", "card", "named"]) {
        let name_opt = if ts.eat_tilde() {
            Some("~".to_string())
        } else {
            crate::v2::static_ability::cond_ext::parse_card_name_words(ts)
        };
        if let Some(name) = name_opt
            && let Some(min_count) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
            && min_count >= 1
            && ts.eat_phrase(&["or", "more", "times", "this", "game"])
            && ts.eat_comma()
            && ts.eat_word("put")
            && matches!(
                try_parse(ts, parse_subject_ref),
                Ok(SubjectRef::Anaphora(AnaphoraRef::It) | SubjectRef::SelfObject)
            )
            && let Ok((dest, _)) = try_parse(ts, crate::v2::filter::parse_zone_dest)
            && dest.zone == ZoneKind::Battlefield
            && ts.eat_word("from")
            && let Ok(gy_z) = try_parse(ts, crate::v2::filter::parse_zone_ref)
            && gy_z.zone == ZoneKind::Graveyard
            && ts.eat_word("instead")
            && eat_period_eof(ts)
        {
            return Some(Replacement::CycledEnoughTimesEnterBattlefield { name, min_count });
        }
    }
    ts.restore(cp);

    None
}

pub(super) fn parse_if_would_replacement(ts: &mut TokenStream<'_>) -> PResult<Replacement> {
    // 1a-wave8. `If a player would add mana, instead all players add that mana.` (`Mana Abundance`)
    {
        let cp = ts.checkpoint();
        if let Ok(actor) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && ts.eat_phrase(&["would", "add", "mana"])
            && ts.eat_comma()
            && ts.eat_word("instead")
            && matches!(
                try_parse(ts, crate::v2::filter::parse_player_ref),
                Ok(PlayerRef::EachPlayer)
            )
            && ts.eat_phrase(&["add", "that", "mana"])
            && eat_period_eof(ts)
        {
            return Ok(Replacement::PlayerRule {
                player: actor,
                rule: PlayerReplacementKind::AllPlayersAddMana,
            });
        }
        ts.restore(cp);
    }

    // 1a-wave8b. `If <player> would create one or more tokens, ...` (`Halving Season`)
    {
        let cp = ts.checkpoint();
        if let Ok(actor) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && ts.eat_phrase(&["would", "create", "one", "or", "more", "tokens"])
            && ts.eat_comma()
            && let Ok(rep_actor) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && (rep_actor == PlayerRef::ThatPlayer || rep_actor == actor)
            && ts.eat_any_word(&["create", "creates"])
            && let Some(rounding) = parse_half_that_many_tail(ts, false, false)
            && eat_period_eof(ts)
        {
            return Ok(Replacement::TokenRule {
                controller: actor,
                filter: None,
                rule: TokenReplacementKind::Halve { rounding },
            });
        }
        ts.restore(cp);
    }

    // 1a-wave8c. `If <player> would put one or more counters on a permanent [or player], ...` (`Halving Season`)
    {
        let cp = ts.checkpoint();
        if let Ok(actor) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && ts.eat_phrase(&["would", "put", "one", "or", "more", "counters"])
            && ts.eat_phrase(&["on", "a", "permanent"])
        {
            let include_players = ts.eat_phrase(&["or", "player"]);
            if ts.eat_comma()
                && let Ok(rep_actor) = try_parse(ts, crate::v2::filter::parse_player_ref)
                && (rep_actor == PlayerRef::ThatPlayer || rep_actor == actor)
                && ts.eat_any_word(&["put", "puts"])
                && let Some(rounding) = parse_half_that_many_tail(ts, true, include_players)
                && eat_period_eof(ts)
            {
                return Ok(Replacement::HalveCounters {
                    actor,
                    include_players,
                    rounding,
                });
            }
        }
        ts.restore(cp);
    }

    // 1a0. Opening hand battlefield start (`If ~ is in your opening hand [and you're not the starting player], you may begin the game with it/~ on the battlefield [with a <kind> counter on it. If you do, <effects>.]`)
    {
        let cp = ts.checkpoint();
        if ts.eat_tilde() && ts.eat_phrase(&["is", "in", "your", "opening", "hand"]) {
            let not_starting = eat_and_not_starting_player(ts);
            if ts.eat_comma() && eat_you_may_begin_on_battlefield(ts) {
                let counter_opt = eat_optional_with_counter_on_it(ts);
                let rider_opt = eat_optional_if_you_do_effects(ts);
                if eat_period_eof(ts) {
                    let mut parts = vec![Replacement::Rule(
                        ReplacementRuleKind::OpeningHandOnBattlefield,
                    )];
                    if let Some(kind) = counter_opt {
                        parts.push(Replacement::EntersWithCounters {
                            subject: None,
                            kind,
                            count: ValueExpr::Const(1),
                            additional: false,
                        });
                    }
                    if let Some(effs) = rider_opt {
                        parts.push(Replacement::AsEnters(effs));
                    }
                    let inner = if parts.len() == 1 {
                        parts.remove(0)
                    } else {
                        Replacement::Compound(parts)
                    };
                    return Ok(if not_starting {
                        Replacement::ConditionalEnters {
                            condition: crate::v2::ir::ConditionExpr::Flag(
                                crate::v2::ir::ConditionFlag::NotStartingPlayer,
                            ),
                            inner: Box::new(inner),
                        }
                    } else {
                        inner
                    });
                }
            }
        }
        ts.restore(cp);
    }

    // 1a0b. Wave 3 `If ... would ...` and `If tapped for mana, ...` replacements
    if let Some(w3) = parse_wave3_if_would_replacement(ts) {
        return Ok(w3);
    }

    // 1a0b2. Stage 4C `If ... would ...` replacements
    if let Some(s4c) = parse_stage4c_if_would_replacement(ts) {
        return Ok(s4c);
    }

    // 1a0c2. Subject `would` replacements
    {
        let cp = ts.checkpoint();
        if let Ok(subj) = try_parse(ts, parse_subject_ref)
            && ts.eat_word("would")
        {
            let wcp = ts.checkpoint();
            if ts.eat_phrase(&["be", "dealt", "damage"])
                && ts.eat_comma()
                && ts.eat_phrase(&["prevent", "that", "damage", "and"])
                && let Ok(rider) = try_parse(ts, parse_effect_sentence)
                && !rider.is_empty()
                && eat_period_eof(ts)
            {
                return Ok(Replacement::DamageRule(
                    DamageReplacement::PreventWithRider {
                        target: subj,
                        condition: None,
                        rider,
                    },
                ));
            }
            ts.restore(wcp);
            if matches!(subj, SubjectRef::SelfObject) && ts.eat_word("die") && ts.eat_comma() {
                // Multi-sentence: `return it to its owner's hand instead. Until that player's next turn, that player plays with that card revealed in their hand and can't play it.`
                let fcp = ts.checkpoint();
                let start = ts.pos;
                let mut first_end = start;
                while first_end < ts.tokens.len()
                    && !matches!(
                        ts.tokens[first_end].kind,
                        crate::v2::lexer::TokenKind::Period
                    )
                {
                    first_end += 1;
                }
                if first_end < ts.tokens.len() {
                    let mut s1 = ts.sub_stream(&ts.tokens[start..first_end], ts.stage);
                    if let Ok(mut s1_instead) = parse_instead_clause(&mut s1)
                        && !s1_instead.is_empty()
                        && s1.is_eof()
                    {
                        ts.commit_substream_eof(first_end, &s1);
                        if eat_until_next_turn_revealed_cant_play(ts) && eat_period_eof(ts) {
                            s1_instead.push(crate::v2::ir::Effect::ApplyContinuous {
                                effect: Box::new(crate::v2::ir::StaticAbility::RuleRestriction {
                                    subject: Some(SubjectRef::Anaphora(
                                        crate::v2::ir::AnaphoraRef::ThatCard,
                                    )),
                                    rule:
                                        crate::v2::ir::RuleRestrictionKind::RevealedAndCantBePlayed,
                                    condition: None,
                                }),
                                duration: crate::v2::ir::Duration::UntilNextTurnOf(
                                    PlayerRef::ThatPlayer,
                                ),
                            });
                            return Ok(Replacement::EventInstead {
                                event: TriggerEvent::Dies { subject: subj },
                                instead: s1_instead,
                            });
                        }
                    }
                }
                ts.restore(fcp);
                if let Ok(instead) = try_parse(ts, parse_instead_clause)
                    && eat_period_eof(ts)
                {
                    return Ok(Replacement::EventInstead {
                        event: TriggerEvent::Dies {
                            subject: SubjectRef::SelfObject,
                        },
                        instead,
                    });
                }
            }
        }
        ts.restore(cp);
    }

    // 1a0c2b. `If you tap a [basic] (land|permanent) for mana, it produces (twice|three times) as much of that mana instead.`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["you", "tap", "a"]) {
            let is_perm = ts.eat_word("permanent");
            let basic_only = !is_perm && ts.eat_word("basic");
            if (is_perm || ts.eat_word("land"))
                && ts.eat_phrase(&["for", "mana"])
                && ts.eat_comma()
                && ts.eat_phrase(&["it", "produces"])
            {
                let factor = if ts.eat_word("twice") {
                    Some(2u8)
                } else if ts.eat_phrase(&["three", "times"]) {
                    Some(3u8)
                } else {
                    None
                };
                if let Some(factor) = factor
                    && ts.eat_phrase(&["as", "much", "of", "that", "mana"])
                    && ts.eat_word("instead")
                    && eat_period_eof(ts)
                {
                    if is_perm {
                        return Ok(Replacement::PermanentTappedManaMultiply { factor });
                    }
                    return Ok(Replacement::PlayerRule {
                        player: PlayerRef::You,
                        rule: PlayerReplacementKind::TapLandManaMultiply { basic_only, factor },
                    });
                }
            }
        }
        ts.restore(cp);
    }

    // 1a0c2b. `If <player> would planeswalk [as a result of rolling the planar die], <effects> instead` (`Fixed Point in Time`)
    {
        let pcp = ts.checkpoint();
        if let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && ts.eat_phrase(&["would", "planeswalk"])
        {
            let from_planar_die =
                ts.eat_phrase(&["as", "a", "result", "of", "rolling", "the", "planar", "die"]);
            if from_planar_die && ts.eat_comma() {
                let _ = ts.eat_word("instead");
                if let Some(effs) = parse_effect_sentences_commit(ts)
                    && !effs.is_empty()
                {
                    let _ = ts.eat_word("instead");
                    if eat_period_eof(ts) {
                        return Ok(Replacement::PlaneswalkFromPlanarDieInstead {
                            player,
                            instead: effs,
                        });
                    }
                }
            }
        }
        ts.restore(pcp);
    }

    // 1a0c2c. Unstable (`Clam-I-Am`): `If <player> roll(s) a <N> on a six-sided die, <reroller> [may] reroll that die.`
    {
        let rcp = ts.checkpoint();
        if let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && ts.eat_any_word(&["roll", "rolls"])
            && ts.eat_any_word(&["a", "an"])
            && let Some(result) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
            && ts.eat_phrase(&["on", "a", "six-sided", "die"])
            && ts.eat_comma()
            && let Ok(reroller) = try_parse(ts, crate::v2::filter::parse_player_ref)
        {
            let optional = ts.eat_word("may");
            if ts.eat_phrase(&["reroll", "that", "die"]) && eat_period_eof(ts) {
                return Ok(Replacement::RerollDieResult {
                    player,
                    reroller,
                    result,
                    sides: 6,
                    optional,
                });
            }
        }
        ts.restore(rcp);
    }

    // 1a0c3. `If you would scry / roll dice / flip a coin / learn / get counters / draw ...`
    {
        let ycp = ts.checkpoint();
        if ts.eat_phrase(&["you", "would"]) {
            let ybody = ts.checkpoint();
            if let Some(rep) = parse_roll_dice_replacement(ts) {
                return Ok(rep);
            }
            ts.restore(ybody);
            // `If you would planeswalk, instead <effects>`
            if ts.eat_word("planeswalk") && ts.eat_comma() && ts.eat_word("instead") {
                let pbody = ts.checkpoint();
                if let Some(effs) = parse_effect_sentences_commit(ts)
                    && !effs.is_empty()
                    && eat_period_eof(ts)
                {
                    return Ok(Replacement::PlaneswalkInstead(effs));
                }
                ts.restore(pbody);
                if ts.eat_phrase(&["look", "at", "the", "top"])
                    && let Ok(count) = try_parse(ts, parse_value_expr)
                    && ts.eat_phrase(&["cards", "of"])
                    && let Some(deck1) = parse_planar_deck_ref(ts)
                    && ts.eat_comma()
                    && ts.eat_word("put")
                    && ts.next_number(false) == Some(1)
                    && ts.eat_phrase(&["on", "the", "bottom", "of"])
                    && let Some(deck2) = parse_planar_deck_ref(ts)
                    && ts.eat_phrase(&["and", "the", "other", "on", "top"])
                    && ts.eat_comma()
                    && ts.eat_phrase(&["then", "planeswalk"])
                    && eat_period_eof(ts)
                {
                    use crate::v2::ir::{
                        AnaphoraRef, CountSpec, Duration, Effect, EntryModifiers, LibraryPosition,
                        PlayerActionKind, PlayerMutation, ZoneDest, ZoneOpKind,
                    };
                    return Ok(Replacement::PlaneswalkInstead(vec![
                        Effect::ZoneOp {
                            actor: PlayerRef::You,
                            op: ZoneOpKind::LookTop { reveal: false },
                            subject: SubjectRef::Player(PlayerRef::You),
                            from: vec![deck1],
                            to: None,
                            modifiers: EntryModifiers::default(),
                            except: None,
                            count: Some(CountSpec {
                                count,
                                up_to: false,
                                any_number: false,
                            }),
                        },
                        Effect::ZoneOp {
                            actor: PlayerRef::You,
                            op: ZoneOpKind::Move,
                            subject: SubjectRef::OneOfThem(ValueExpr::Const(1)),
                            from: Vec::new(),
                            to: Some(ZoneDest {
                                zone: deck2.zone,
                                owner: deck2.owner,
                                library_position: Some(LibraryPosition::Bottom),
                                library_order: None,
                                under_control: None,
                            }),
                            modifiers: EntryModifiers::default(),
                            except: None,
                            count: None,
                        },
                        Effect::ZoneOp {
                            actor: PlayerRef::You,
                            op: ZoneOpKind::Move,
                            subject: SubjectRef::Anaphora(AnaphoraRef::TheRest),
                            from: Vec::new(),
                            to: Some(ZoneDest {
                                zone: deck2.zone,
                                owner: deck2.owner,
                                library_position: Some(LibraryPosition::Top),
                                library_order: None,
                                under_control: None,
                            }),
                            modifiers: EntryModifiers::default(),
                            except: None,
                            count: None,
                        },
                        Effect::MutatePlayer {
                            player: PlayerRef::You,
                            mutation: PlayerMutation::Action(PlayerActionKind::Planeswalk),
                            duration: Duration::Instant,
                        },
                    ]));
                }
            }
            ts.restore(ybody);
            // `If you would roll 1 or more <N>-sided dice, instead roll <them> and <you> may exchange 1 result with <subj>'s base power or base toughness.`
            if ts.eat_word("roll")
                && ts.next_number(false) == Some(1)
                && ts.eat_phrase(&["or", "more"])
                && let Some(sides) = parse_die_sides_word(ts)
                && ts.eat_word("dice")
                && ts.eat_comma()
                && ts.eat_phrase(&["instead", "roll"])
                && matches!(
                    try_parse(ts, parse_subject_ref),
                    Ok(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::Them))
                )
                && ts.eat_word("and")
                && matches!(
                    try_parse(ts, crate::v2::filter::parse_player_ref),
                    Ok(PlayerRef::You)
                )
                && ts.eat_phrase(&["may", "exchange"])
                && ts.next_number(false) == Some(1)
                && ts.eat_phrase(&["result", "with"])
                && let Ok(subj) = try_parse(ts, parse_subject_ref)
                && ts.eat_phrase(&["'s", "base", "power", "or", "base", "toughness"])
                && eat_period_eof(ts)
            {
                use crate::v2::ir::{ChoiceKind, Duration, Effect, PlayerMutation};
                let rider = vec![Effect::Optional {
                    actor: PlayerRef::You,
                    body: vec![Effect::PromptChoice {
                        chooser: PlayerRef::You,
                        kind: ChoiceKind::ChooseBranch(vec![
                            vec![Effect::MutatePlayer {
                                player: PlayerRef::You,
                                mutation: PlayerMutation::ExchangeDieResultWithBaseStat {
                                    subject: Box::new(subj.clone()),
                                    stat: crate::ast::StatKind::Power,
                                },
                                duration: Duration::Permanent,
                            }],
                            vec![Effect::MutatePlayer {
                                player: PlayerRef::You,
                                mutation: PlayerMutation::ExchangeDieResultWithBaseStat {
                                    subject: Box::new(subj),
                                    stat: crate::ast::StatKind::Toughness,
                                },
                                duration: Duration::Permanent,
                            }],
                        ]),
                    }],
                }];
                return Ok(Replacement::RollDiceWithRider { sides, rider });
            }
            ts.restore(ybody);
            if let Some(rep) = parse_flip_two_coins_replacement(ts) {
                return Ok(rep);
            }
            ts.restore(ybody);
            if let Some(rep) = parse_learn_instead_replacement(ts) {
                return Ok(rep);
            }
            ts.restore(ybody);
            if ts.eat_phrase(&["scry", "a", "number", "of", "cards"]) && ts.eat_comma() {
                let s_cp = ts.checkpoint();
                if ts.eat_phrase(&["scry", "that", "many", "cards", "plus"])
                    && let Some(n) = ts.next_number(false)
                    && ts.eat_word("instead")
                {
                    let _ = ts.eat_period();
                    if ts.is_eof() {
                        return Ok(Replacement::EventInstead {
                            event: TriggerEvent::PlayerAction {
                                player: PlayerRef::You,
                                action: PlayerTriggerKind::Scry,
                            },
                            instead: vec![crate::v2::ir::Effect::MutatePlayer {
                                player: PlayerRef::You,
                                mutation: crate::v2::ir::PlayerMutation::ScaledAction {
                                    kind: crate::v2::ir::ScaledPlayerAction::Scry,
                                    amount: ValueExpr::Add(
                                        Box::new(ValueExpr::PriorActionCount(
                                            crate::v2::ir::PriorActionKind::ThatMany,
                                        )),
                                        Box::new(ValueExpr::Const(n)),
                                    ),
                                },
                                duration: crate::v2::ir::Duration::Instant,
                            }],
                        });
                    }
                }
                ts.restore(s_cp);
                if let Ok(instead) = parse_instead_clause(ts) {
                    let _ = ts.eat_period();
                    if ts.is_eof() {
                        return Ok(Replacement::EventInstead {
                            event: TriggerEvent::PlayerAction {
                                player: PlayerRef::You,
                                action: PlayerTriggerKind::Scry,
                            },
                            instead,
                        });
                    }
                }
            }
            ts.restore(ybody);
            if ts.eat_phrase(&["get", "one", "or", "more"]) {
                let kind_opt = if matches!(
                    ts.peek().map(|t| &t.kind),
                    Some(crate::v2::lexer::TokenKind::Mana(
                        crate::v2::ir::ManaSymbol::Energy
                    ))
                ) {
                    ts.next_tok();
                    Some(Some(crate::v2::ir::CounterKind::Energy))
                } else if ts.eat_word("counters") {
                    Some(None)
                } else {
                    None
                };
                if let Some(kind) = kind_opt
                    && ts.eat_comma()
                    && ts.eat_phrase(&["you", "get"])
                {
                    let (add, factor) = if ts.eat_phrase(&["twice", "that", "many"]) {
                        (0i16, 2u8)
                    } else if ts.eat_phrase(&["that", "many", "plus"])
                        && let Some(n) = ts.next_number(false)
                        && n > 0
                    {
                        (i16::try_from(n).unwrap_or(1), 1u8)
                    } else {
                        (0, 0)
                    };
                    if add != 0 || factor > 1 {
                        let _ = ts
                            .eat_phrase(&["of", "each", "of", "those", "kinds", "of", "counters"])
                            || ts.eat_phrase(&["of", "those", "counters"])
                            || (matches!(
                                ts.peek().map(|t| &t.kind),
                                Some(crate::v2::lexer::TokenKind::Mana(
                                    crate::v2::ir::ManaSymbol::Energy
                                ))
                            ) && ts.next_tok().is_some());
                        if ts.eat_word("instead") {
                            let _ = ts.eat_period();
                            if ts.is_eof() {
                                return Ok(Replacement::CounterRule {
                                    filter: ObjectFilter::default(),
                                    include_players: true,
                                    kind,
                                    add,
                                    factor,
                                    effect_only: false,
                                });
                            }
                        }
                    }
                }
            }
            ts.restore(ybody);
            if ts.eat_phrase(&["draw", "one", "or", "more", "cards"])
                && ts.eat_comma()
                && {
                    let _ = ts.eat_word("you");
                    ts.eat_phrase(&["draw", "that", "many", "cards", "plus"])
                }
                && let Some(n) = ts.next_number(false)
                && ts.eat_word("instead")
            {
                let _ = ts.eat_period();
                if ts.is_eof() {
                    return Ok(Replacement::EventInstead {
                        event: TriggerEvent::PlayerAction {
                            player: PlayerRef::You,
                            action: PlayerTriggerKind::CardDrawn,
                        },
                        instead: vec![crate::v2::ir::Effect::ZoneOp {
                            actor: PlayerRef::You,
                            op: crate::v2::ir::ZoneOpKind::Draw,
                            subject: SubjectRef::Player(PlayerRef::You),
                            from: Vec::new(),
                            to: None,
                            modifiers: crate::v2::ir::EntryModifiers::default(),
                            except: None,
                            count: Some(crate::v2::ir::CountSpec {
                                count: ValueExpr::Add(
                                    Box::new(ValueExpr::PriorActionCount(
                                        crate::v2::ir::PriorActionKind::ThatMany,
                                    )),
                                    Box::new(ValueExpr::Const(n)),
                                ),
                                up_to: false,
                                any_number: false,
                            }),
                        }],
                    });
                }
            }
        }
        ts.restore(ycp);
    }

    // 1a0c3b. `If a source would deal damage to ~, prevent that damage. <rider>`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["a", "source", "would", "deal", "damage", "to"])
            && ts.eat_tilde()
            && ts.eat_comma()
            && ts.eat_phrase(&["prevent", "that", "damage"])
            && ts.eat_period()
            && let Ok(rider) = try_parse(ts, parse_effect_sentence)
            && !rider.is_empty()
            && eat_period_eof(ts)
        {
            return Ok(Replacement::DamageRule(
                DamageReplacement::PreventWithRider {
                    target: SubjectRef::SelfObject,
                    condition: None,
                    rider,
                },
            ));
        }
        ts.restore(cp);
    }

    // 1a0c. `If ~ would leave the battlefield, exile it instead of putting it anywhere else.`
    {
        let cp = ts.checkpoint();
        if ts.eat_tilde()
            && ts.eat_phrase(&["would", "leave", "the", "battlefield"])
            && ts.eat_comma()
            && ts.eat_phrase(&[
                "exile", "it", "instead", "of", "putting", "it", "anywhere", "else",
            ])
            && eat_period_eof(ts)
        {
            return Ok(Replacement::Rule(
                ReplacementRuleKind::LeaveBattlefieldExileInstead,
            ));
        }
        ts.restore(cp);
    }

    // 1a0c. Playtest (`Lich's Duel Mastery`):
    // `If <player> would lose life, instead put one of your shields <dest>. If you can't, <fallback>.`
    {
        let cp = ts.checkpoint();
        if let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && ts.eat_phrase(&["would", "lose", "life"])
            && ts.eat_comma()
            && ts.eat_phrase(&["instead", "put", "one", "of", "your", "shields"])
            && let Ok((dest, mods)) = try_parse(ts, crate::v2::filter::parse_zone_dest)
            && dest.zone == crate::v2::ir::ZoneKind::Hand
            && matches!(
                dest.owner,
                crate::v2::ir::ZoneOwner::You | crate::v2::ir::ZoneOwner::Default
            )
            && mods == crate::v2::ir::EntryModifiers::default()
        {
            let _ = ts.eat_period();
            let fallback = if ts.eat_phrase(&["if", "you", "can't"]) && ts.eat_comma() {
                try_parse(ts, crate::v2::clause::parse_effect_sentence).unwrap_or_default()
            } else {
                Vec::new()
            };
            if eat_period_eof(ts) {
                return Ok(Replacement::LoseLifePutShieldInHandOr { player, fallback });
            }
        }
        ts.restore(cp);
    }

    // 1a0d. `If an opponent would lose life [during your turn], they lose twice that much life instead.`
    {
        let cp = ts.checkpoint();
        if let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && ts.eat_phrase(&["would", "lose", "life"])
        {
            let during_your_turn = ts.eat_phrase(&["during", "your", "turn"]);
            if ts.eat_comma()
                && ts.eat_any_phrase(&[
                    &["they", "lose", "twice", "that", "much", "life", "instead"],
                    &[
                        "that", "player", "loses", "twice", "that", "much", "life", "instead",
                    ],
                ])
                && eat_period_eof(ts)
            {
                return Ok(Replacement::PlayerRule {
                    player,
                    rule: PlayerReplacementKind::LoseLifeMultiply {
                        factor: 2,
                        during_your_turn,
                    },
                });
            }
        }
        ts.restore(cp);
    }

    // 1a0d2. Life-gain-to-loss and extra-turn-skip replacements
    {
        let cp = ts.checkpoint();
        if let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref) {
            if ts.eat_phrase(&["would", "gain", "life"])
                && ts.eat_comma()
                && ts.eat_any_phrase(&[
                    &["that", "player", "loses", "that", "much", "life", "instead"],
                    &["they", "lose", "that", "much", "life", "instead"],
                ])
                && eat_period_eof(ts)
            {
                return Ok(Replacement::LoseLifeInsteadOfGain(player));
            }
            ts.restore(cp);
            if let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
                && ts.eat_phrase(&["would", "begin", "an", "extra", "turn"])
                && ts.eat_comma()
                && ts.eat_any_phrase(&[
                    &["that", "player", "skips", "that", "turn", "instead"],
                    &["they", "skip", "that", "turn", "instead"],
                ])
                && eat_period_eof(ts)
            {
                return Ok(Replacement::PlayerRule {
                    player,
                    rule: PlayerReplacementKind::SkipExtraTurn,
                });
            }
        }
        ts.restore(cp);
    }

    // 1a0f3. `If <player> would mill one or more cards, <player> mill(s) that many cards plus <N> instead.`
    {
        let cp = ts.checkpoint();
        if let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && ts.eat_phrase(&["would", "mill", "one", "or", "more", "cards"])
            && ts.eat_comma()
            && try_parse(ts, crate::v2::filter::parse_player_ref).is_ok()
            && (ts.eat_word("mill") || ts.eat_word("mills"))
            && ts.eat_phrase(&["that", "many", "cards", "plus"])
            && let Ok(extra) = try_parse(ts, parse_value_expr)
            && ts.eat_word("instead")
            && eat_period_eof(ts)
        {
            return Ok(Replacement::EventInstead {
                event: TriggerEvent::PlayerObjectEvent {
                    player,
                    kind: crate::v2::ir::PlayerObjectTriggerKind::MillsCard,
                    filter: None,
                },
                instead: vec![crate::v2::ir::Effect::ZoneOp {
                    actor: player,
                    op: crate::v2::ir::ZoneOpKind::Mill,
                    subject: SubjectRef::Player(player),
                    from: vec![crate::v2::ir::ZoneRef {
                        zone: ZoneKind::Library,
                        owner: crate::v2::ir::ZoneOwner::ThatPlayer,
                    }],
                    to: None,
                    modifiers: crate::v2::ir::EntryModifiers::default(),
                    except: None,
                    count: Some(crate::v2::ir::CountSpec {
                        count: ValueExpr::Add(
                            Box::new(ValueExpr::PriorActionCount(
                                crate::v2::ir::PriorActionKind::ThatMany,
                            )),
                            Box::new(extra),
                        ),
                        up_to: false,
                        any_number: false,
                    }),
                }],
            });
        }
        ts.restore(cp);
    }

    // 1a0f4. `If <player> would draw one or more cards, <player> draw(s) that many cards plus <N> instead.`
    {
        let cp = ts.checkpoint();
        if let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && ts.eat_phrase(&["would", "draw", "one", "or", "more", "cards"])
            && ts.eat_comma()
            && try_parse(ts, crate::v2::filter::parse_player_ref).is_ok()
            && (ts.eat_word("draw") || ts.eat_word("draws"))
            && ts.eat_phrase(&["that", "many", "cards", "plus"])
            && let Ok(extra) = try_parse(ts, parse_value_expr)
            && ts.eat_word("instead")
            && eat_period_eof(ts)
        {
            return Ok(Replacement::EventInstead {
                event: TriggerEvent::PlayerAction {
                    player,
                    action: crate::v2::ir::PlayerTriggerKind::CardDrawn,
                },
                instead: vec![crate::v2::ir::Effect::ZoneOp {
                    actor: player,
                    op: crate::v2::ir::ZoneOpKind::Draw,
                    subject: SubjectRef::Player(player),
                    from: vec![crate::v2::ir::ZoneRef {
                        zone: ZoneKind::Library,
                        owner: crate::v2::ir::ZoneOwner::ThatPlayer,
                    }],
                    to: None,
                    modifiers: crate::v2::ir::EntryModifiers::default(),
                    except: None,
                    count: Some(crate::v2::ir::CountSpec {
                        count: ValueExpr::Add(
                            Box::new(ValueExpr::PriorActionCount(
                                crate::v2::ir::PriorActionKind::ThatMany,
                            )),
                            Box::new(extra),
                        ),
                        up_to: false,
                        any_number: false,
                    }),
                }],
            });
        }
        ts.restore(cp);
    }

    // 1a0f. `If a land is tapped for mana, it produces [{M} | colorless mana] instead of any other type [and amount].`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["a", "land", "is", "tapped", "for", "mana"])
            && ts.eat_comma()
            && ts.eat_phrase(&["it", "produces"])
            && let Some(mc) = eat_mana_override_cost(ts)
            && ts.eat_phrase(&["instead", "of", "any", "other", "type"])
        {
            let _ = ts.eat_phrase(&["and", "amount"]);
            if eat_period_eof(ts) {
                return Ok(Replacement::Rule(ReplacementRuleKind::ManaOverride(mc)));
            }
        }
        ts.restore(cp);
    }

    // 1a0f2. `If ([<player> tap(s)] <land_flt> [is tapped]) for [<N> or more] mana, it produces <mana_spec> instead of any other type [and amount].`
    if let Some(rep) = parse_land_tapped_mana_override(ts) {
        return Ok(rep);
    }

    // 1a0b. Daybound enter (`If it's neither day nor night, it becomes day as ~ enters.`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["it's", "neither", "day", "nor", "night"])
            && ts.eat_comma()
            && ts.eat_phrase(&["it", "becomes", "day", "as"])
            && ts.eat_tilde()
            && ts.eat_word("enters")
        {
            let _ = ts.eat_period();
            if ts.is_eof() {
                return Ok(Replacement::Rule(ReplacementRuleKind::BecomesDayOnEnter));
            }
        }
        ts.restore(cp);
    }

    // Stage 4B Pillar 5: excess damage redirect and dying creature dealt damage by <flt> exile
    if let Some(rep) = parse_excess_damage_redirect(ts) {
        return Ok(rep);
    }
    if let Some(rep) = parse_dying_dealt_damage_exile(ts) {
        return Ok(rep);
    }

    // 1a. Token creation replacements
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["an", "effect", "would", "create", "one", "or", "more"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && flt.token == Some(true)
        {
            let under_you = flt.controller == Some(crate::ast::ControllerRelation::You)
                || ts.eat_phrase(&["under", "your", "control"]);
            if (under_you || flt.controller.is_none())
                && ts.eat_comma()
                && ts.eat_phrase(&["it", "creates"])
                && let Some(factor) = eat_token_multiplier(ts)
                && ts.eat_phrase(&["of", "those", "tokens", "instead"])
            {
                let _ = ts.eat_period();
                ts.expect_eof()?;
                return Ok(Replacement::TokenRule {
                    controller: if under_you {
                        PlayerRef::You
                    } else {
                        PlayerRef::EachPlayer
                    },
                    filter: (!flt.any_types.is_empty()).then_some(flt),
                    rule: TokenReplacementKind::Multiply(factor),
                });
            }
        }
        ts.restore(cp);
        if ts.eat_phrase(&["one", "or", "more"]) {
            let filter = if ts.eat_word("creature") {
                Some(ObjectFilter {
                    token: Some(true),
                    any_types: crate::ast::CardTypeMask::CREATURE,
                    ..Default::default()
                })
            } else if ts.eat_word("artifact") {
                Some(ObjectFilter {
                    token: Some(true),
                    any_types: crate::ast::CardTypeMask::ARTIFACT,
                    ..Default::default()
                })
            } else if ts.eat_word("enchantment") {
                Some(ObjectFilter {
                    token: Some(true),
                    any_types: crate::ast::CardTypeMask::ENCHANTMENT,
                    ..Default::default()
                })
            } else {
                None
            };
            if ts.eat_phrase(&["tokens", "would", "be", "created"]) {
                let under_cp = ts.checkpoint();
                let explicit_from = if ts.eat_word("under") {
                    try_parse(ts, parse_possessive_player_control).ok()
                } else {
                    None
                };
                if explicit_from.is_none() {
                    ts.restore(under_cp);
                }
                let controller = explicit_from.unwrap_or(PlayerRef::EachPlayer);
                if ts.eat_comma() {
                    if filter.is_none()
                        && let Some(from) = explicit_from
                    {
                        let ov_cp = ts.checkpoint();
                        if ts.eat_any_phrase(&[
                            &["those", "tokens", "are", "created", "under"],
                            &["they", "are", "created", "under"],
                            &["they're", "created", "under"],
                        ]) && let Ok(to) = try_parse(ts, parse_possessive_player_control)
                            && ts.eat_word("instead")
                            && eat_period_eof(ts)
                        {
                            return Ok(Replacement::TokenControllerOverride { from, to });
                        }
                        ts.restore(ov_cp);
                    }
                    if let Some(factor) = eat_token_multiplier(ts)
                        && ts.eat_phrase(&["of", "those", "tokens", "are", "created", "instead"])
                    {
                        let _ = ts.eat_period();
                        ts.expect_eof()?;
                        return Ok(Replacement::TokenRule {
                            controller,
                            filter,
                            rule: TokenReplacementKind::Multiply(factor),
                        });
                    }
                    {
                        let dcp = ts.checkpoint();
                        if ts.peek_phrase(&["that", "many"])
                            && let Ok((_, spec, _)) =
                                try_parse(ts, crate::v2::clause::tokens::parse_token_creation)
                            && ts.eat_phrase(&["are", "created", "instead"])
                        {
                            let _ = ts.eat_period();
                            if ts.is_eof() {
                                return Ok(Replacement::TokenRule {
                                    controller,
                                    filter,
                                    rule: TokenReplacementKind::Replace(Box::new(spec)),
                                });
                            }
                        }
                        ts.restore(dcp);
                    }
                    if ts.eat_phrase(&["those", "tokens", "plus"]) {
                        let t_cp = ts.checkpoint();
                        let _ = ts.eat_phrase(&["an", "additional"])
                            || ts.eat_word("a")
                            || ts.eat_word("an");
                        if let Some(w) = ts.peek_word()
                            && let Some(pt) = lookup_predefined_token(&w.to_ascii_lowercase())
                        {
                            ts.next_word();
                            if (ts.eat_word("token") || ts.eat_word("tokens"))
                                && ts.eat_phrase(&["are", "created", "instead"])
                            {
                                let _ = ts.eat_period();
                                if ts.is_eof() {
                                    return Ok(Replacement::TokenRule {
                                        controller,
                                        filter,
                                        rule: TokenReplacementKind::Bonus {
                                            spec: Box::new(crate::v2::ir::TokenSpec::Predefined(
                                                pt,
                                            )),
                                            count: ValueExpr::Const(1),
                                        },
                                    });
                                }
                            }
                        }
                        ts.restore(t_cp);
                        if let Ok((bonus_count, spec, _)) =
                            try_parse(ts, crate::v2::clause::tokens::parse_token_creation)
                            && ts.eat_phrase(&["are", "created", "instead"])
                        {
                            let _ = ts.eat_period();
                            if ts.is_eof() {
                                return Ok(Replacement::TokenRule {
                                    controller,
                                    filter,
                                    rule: TokenReplacementKind::Bonus {
                                        spec: Box::new(spec),
                                        count: bonus_count,
                                    },
                                });
                            }
                        }
                    }
                }
            }
        }
        ts.restore(cp);
        // `If <filter> would enter [the battlefield] [while <cond> | if <cond>], instead it enters tapped and attacking.`
        // (e.g. `Kira Nerys, Firebrand`)
        if let Ok(flt) = try_parse(ts, parse_object_filter)
            && !flt.is_empty()
            && ts.eat_phrase(&["would", "enter"])
        {
            let _ = ts.eat_phrase(&["the", "battlefield"]);
            let cond = if ts.eat_any_word(&["while", "if"]) {
                try_parse(ts, parse_static_condition).ok()
            } else {
                None
            };
            if ts.eat_comma()
                && ((ts.eat_phrase(&["instead", "it", "enters", "tapped", "and", "attacking"])
                    || ts.eat_phrase(&["it", "enters", "tapped", "and", "attacking", "instead"]))
                    && eat_period_eof(ts))
            {
                let inner = Replacement::SubjectEntersTappedAndAttacking { filter: flt };
                return Ok(match cond {
                    Some(condition) => Replacement::ConditionalEnters {
                        condition,
                        inner: Box::new(inner),
                    },
                    None => inner,
                });
            }
        }
        ts.restore(cp);
        if ts.eat_phrase(&["you", "would", "create", "one", "or", "more"]) {
            let mut filter: Option<ObjectFilter> = None;
            if let Some(w) = ts.peek_word()
                && let Some(pt) = lookup_predefined_token(&w.to_ascii_lowercase())
            {
                ts.next_word();
                filter = Some(ObjectFilter {
                    token: Some(true),
                    subtypes: vec![format!("{pt:?}")],
                    ..Default::default()
                });
            } else if ts.eat_word("artifact") {
                filter = Some(ObjectFilter {
                    token: Some(true),
                    any_types: crate::ast::CardTypeMask::ARTIFACT,
                    ..Default::default()
                });
            } else if ts.eat_word("creature") {
                filter = Some(ObjectFilter {
                    token: Some(true),
                    any_types: crate::ast::CardTypeMask::CREATURE,
                    ..Default::default()
                });
            } else if ts.eat_word("enchantment") {
                filter = Some(ObjectFilter {
                    token: Some(true),
                    any_types: crate::ast::CardTypeMask::ENCHANTMENT,
                    ..Default::default()
                });
            }
            if (ts.eat_word("tokens") || ts.eat_word("token")) && ts.eat_comma() {
                // `you may instead create <tok1> or <tok2>` (`Jinnie Fay, Jetmir's Second`)
                {
                    let jf_cp = ts.checkpoint();
                    if ts.eat_phrase(&["you", "may", "instead", "create"])
                        && let Ok((c1, spec1, mods1)) =
                            try_parse(ts, crate::v2::clause::tokens::parse_token_creation)
                        && ts.eat_word("or")
                        && let Ok((c2, spec2, mods2)) =
                            try_parse(ts, crate::v2::clause::tokens::parse_token_creation)
                        && eat_period_eof(ts)
                    {
                        return Ok(Replacement::EventInstead {
                            event: TriggerEvent::PlayerObjectEvent {
                                player: PlayerRef::You,
                                kind: crate::v2::ir::PlayerObjectTriggerKind::CreatesTokens,
                                filter: filter.or(Some(ObjectFilter {
                                    token: Some(true),
                                    ..Default::default()
                                })),
                            },
                            instead: vec![crate::v2::ir::Effect::Optional {
                                actor: PlayerRef::You,
                                body: vec![crate::v2::ir::Effect::PromptChoice {
                                    chooser: PlayerRef::You,
                                    kind: crate::v2::ir::ChoiceKind::ChooseBranch(vec![
                                        vec![crate::v2::ir::Effect::CreateToken {
                                            controller: PlayerRef::You,
                                            count: c1,
                                            spec: spec1,
                                            modifiers: mods1,
                                        }],
                                        vec![crate::v2::ir::Effect::CreateToken {
                                            controller: PlayerRef::You,
                                            count: c2,
                                            spec: spec2,
                                            modifiers: mods2,
                                        }],
                                    ]),
                                }],
                            }],
                        });
                    }
                    ts.restore(jf_cp);
                }
                // `you may [instead] create <tok> [instead]` (e.g. `Flitwing, Lyev Detective`)
                {
                    let opt_cp = ts.checkpoint();
                    let lead_instead = ts.eat_phrase(&["you", "may", "instead", "create"]);
                    if (lead_instead || ts.eat_phrase(&["you", "may", "create"]))
                        && let Ok((c1, spec1, mods1)) =
                            try_parse(ts, crate::v2::clause::tokens::parse_token_creation)
                        && (lead_instead || ts.eat_word("instead"))
                        && eat_period_eof(ts)
                    {
                        return Ok(Replacement::EventInstead {
                            event: TriggerEvent::PlayerObjectEvent {
                                player: PlayerRef::You,
                                kind: crate::v2::ir::PlayerObjectTriggerKind::CreatesTokens,
                                filter: filter.or(Some(ObjectFilter {
                                    token: Some(true),
                                    ..Default::default()
                                })),
                            },
                            instead: vec![crate::v2::ir::Effect::Optional {
                                actor: PlayerRef::You,
                                body: vec![crate::v2::ir::Effect::CreateToken {
                                    controller: PlayerRef::You,
                                    count: c1,
                                    spec: spec1,
                                    modifiers: mods1,
                                }],
                            }],
                        });
                    }
                    ts.restore(opt_cp);
                }
                if ts.eat_phrase(&["instead", "create", "those", "tokens", "plus"]) {
                    if let Ok((bonus_count, spec, _)) =
                        try_parse(ts, crate::v2::clause::tokens::parse_token_creation)
                    {
                        let _ = ts.eat_period();
                        if ts.is_eof() {
                            return Ok(Replacement::TokenRule {
                                controller: PlayerRef::You,
                                filter,
                                rule: TokenReplacementKind::Bonus {
                                    spec: Box::new(spec),
                                    count: bonus_count,
                                },
                            });
                        }
                    }
                } else if ts.eat_phrase(&["instead", "create"])
                    && let Ok((_, spec1, _)) =
                        try_parse(ts, crate::v2::clause::tokens::parse_token_creation)
                    && eat_period_eof(ts)
                {
                    return Ok(Replacement::TokenRule {
                        controller: PlayerRef::You,
                        filter,
                        rule: TokenReplacementKind::Replace(Box::new(spec1)),
                    });
                }
            }
        }
        ts.restore(cp);
        // `If you would create a <Predef1>, <Predef2>, or <Predef3> token, instead create one of each.` (`Academy Manufactor`)
        if ts.eat_phrase(&["you", "would", "create"]) && ts.eat_any_word(&["a", "an"]) {
            let mut predefs: Vec<crate::v2::ir::PredefinedToken> = Vec::new();
            while let Some(w) = ts.peek_word()
                && let Some(pt) = lookup_predefined_token(&w.to_ascii_lowercase())
            {
                ts.next_word();
                predefs.push(pt);
                let scp = ts.checkpoint();
                let had_comma = ts.eat_comma();
                let had_or = ts.eat_word("or");
                if !had_comma && !had_or {
                    ts.restore(scp);
                    break;
                }
            }
            if predefs.len() >= 2
                && ts.eat_word("token")
                && ts.eat_comma()
                && ts.eat_phrase(&["instead", "create", "one", "of", "each"])
                && eat_period_eof(ts)
            {
                let subtypes = predefs.iter().map(|pt| format!("{pt:?}")).collect();
                let instead = predefs
                    .into_iter()
                    .map(|pt| crate::v2::ir::Effect::CreateToken {
                        controller: PlayerRef::You,
                        count: ValueExpr::PriorActionCount(
                            crate::v2::ir::PriorActionKind::ThatMany,
                        ),
                        spec: crate::v2::ir::TokenSpec::Predefined(pt),
                        modifiers: crate::v2::ir::EntryModifiers::default(),
                    })
                    .collect();
                return Ok(Replacement::EventInstead {
                    event: TriggerEvent::PlayerObjectEvent {
                        player: PlayerRef::You,
                        kind: crate::v2::ir::PlayerObjectTriggerKind::CreatesTokens,
                        filter: Some(ObjectFilter {
                            token: Some(true),
                            subtypes,
                            subtypes_match_any: true,
                            ..Default::default()
                        }),
                    },
                    instead,
                });
            }
        }
        ts.restore(cp);
        // `If you would create a/an <Subtype|Predefined|Type> token, [instead] create <spec> [instead]`
        // and `If you would create a <Predefined> token, instead create a <same> token and <bonus>.`
        if ts.eat_phrase(&["you", "would", "create"]) && ts.eat_any_word(&["a", "an"]) {
            let mut filter: Option<ObjectFilter> = None;
            let mut matched_predefined: Option<crate::v2::ir::PredefinedToken> = None;
            if let Some(w) = ts.peek_word() {
                let low = w.to_ascii_lowercase();
                if let Some(pt) = lookup_predefined_token(&low) {
                    ts.next_word();
                    matched_predefined = Some(pt);
                    filter = Some(ObjectFilter {
                        token: Some(true),
                        subtypes: vec![format!("{pt:?}")],
                        ..Default::default()
                    });
                } else if ts.eat_word("artifact") {
                    filter = Some(ObjectFilter {
                        token: Some(true),
                        any_types: crate::ast::CardTypeMask::ARTIFACT,
                        ..Default::default()
                    });
                } else if ts.eat_word("creature") {
                    filter = Some(ObjectFilter {
                        token: Some(true),
                        any_types: crate::ast::CardTypeMask::CREATURE,
                        ..Default::default()
                    });
                } else if ts.eat_word("enchantment") {
                    filter = Some(ObjectFilter {
                        token: Some(true),
                        any_types: crate::ast::CardTypeMask::ENCHANTMENT,
                        ..Default::default()
                    });
                } else if let Some(sub) = ts.vocab.lookup_subtype(&low) {
                    let sub = sub.to_string();
                    ts.next_word();
                    filter = Some(ObjectFilter {
                        token: Some(true),
                        subtypes: vec![sub],
                        ..Default::default()
                    });
                }
            }
            if filter.is_some() && ts.eat_word("token") && ts.eat_comma() {
                let leading_instead = ts.eat_word("instead");
                if ts.eat_word("create")
                    && let Ok((count1, spec1, _)) =
                        try_parse(ts, crate::v2::clause::tokens::parse_token_creation)
                {
                    if leading_instead
                        && ts.eat_word("and")
                        && count1 == ValueExpr::Const(1)
                        && matched_predefined.is_some_and(|pt| {
                            matches!(spec1, crate::v2::ir::TokenSpec::Predefined(p) if p == pt)
                        })
                        && let Ok((bonus_count, bonus_spec, _)) =
                            try_parse(ts, crate::v2::clause::tokens::parse_token_creation)
                        && eat_period_eof(ts)
                    {
                        return Ok(Replacement::TokenRule {
                            controller: PlayerRef::You,
                            filter,
                            rule: TokenReplacementKind::Bonus {
                                spec: Box::new(bonus_spec),
                                count: bonus_count,
                            },
                        });
                    }
                    if (leading_instead || ts.eat_word("instead")) && eat_period_eof(ts) {
                        return Ok(Replacement::TokenRule {
                            controller: PlayerRef::You,
                            filter,
                            rule: TokenReplacementKind::Replace(Box::new(spec1)),
                        });
                    }
                }
            }
        }
        ts.restore(cp);
        // `If <flt> would die, instead exile it and <effect>` / `If <flt> would die, instead <effect>` (`The Doctor's Tomb`)
        if let Ok(flt) = try_parse(ts, parse_object_filter)
            && !flt.is_empty()
            && ts.eat_phrase(&["would", "die"])
            && ts.eat_comma()
            && ts.eat_word("instead")
        {
            let ecp = ts.checkpoint();
            if ts.eat_phrase(&["exile", "it", "and"])
                && let Ok(rest) = try_parse(ts, crate::v2::clause::parse_effect_sentence)
                && !rest.is_empty()
                && eat_period_eof(ts)
            {
                let mut instead = vec![crate::v2::ir::Effect::ZoneOp {
                    actor: PlayerRef::You,
                    op: crate::v2::ir::ZoneOpKind::Exile {
                        face_down: false,
                        counters: None,
                    },
                    subject: SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::ThatCreature),
                    from: Vec::new(),
                    to: None,
                    modifiers: crate::v2::ir::EntryModifiers::default(),
                    except: None,
                    count: None,
                }];
                instead.extend(rest);
                return Ok(Replacement::EventInstead {
                    event: TriggerEvent::Dies {
                        subject: SubjectRef::All(Box::new(flt)),
                    },
                    instead,
                });
            }
            ts.restore(ecp);
            if let Ok(instead) = try_parse(ts, crate::v2::clause::parse_effect_sentence)
                && !instead.is_empty()
                && eat_period_eof(ts)
            {
                return Ok(Replacement::EventInstead {
                    event: TriggerEvent::Dies {
                        subject: SubjectRef::All(Box::new(flt)),
                    },
                    instead,
                });
            }
        }
        ts.restore(cp);
    }

    // 1b0. `If you would put one or more [<kind>] counters on <a permanent or player | flt>, put <twice that many | that many plus N> [of each of those kinds of counters | of those counters] on <that permanent [or player] | it> instead.`
    {
        let ccp = ts.checkpoint();
        if ts.eat_phrase(&["you", "would", "put", "one", "or", "more"]) {
            let kind = opt(ts, parse_counter_kind);
            if ts.eat_phrase(&["counters", "on"]) {
                let (flt_opt, include_players, or_on_self) =
                    if ts.eat_phrase(&["a", "permanent", "or", "player"]) {
                        (
                            Some(ObjectFilter {
                                any_permanent: true,
                                ..Default::default()
                            }),
                            true,
                            false,
                        )
                    } else {
                        let f = try_parse(ts, parse_object_filter).ok();
                        let self_flag = f.is_some() && ts.eat_phrase(&["or", "on", "yourself"]);
                        (f, self_flag, self_flag)
                    };
                if let Some(flt) = flt_opt
                    && ts.eat_comma()
                    && (ts.eat_phrase(&["you", "put"]) || ts.eat_word("put"))
                {
                    let mod_opt = if let Some(factor) = eat_token_multiplier(ts) {
                        Some((0i16, factor))
                    } else if ts.eat_phrase(&["that", "many", "plus"])
                        && let Some(n) = ts.next_number(false)
                        && let Ok(n16) = i16::try_from(n)
                        && n16 > 0
                    {
                        Some((n16, 1u8))
                    } else {
                        None
                    };
                    if let Some((add, factor)) = mod_opt {
                        let _ = ts.eat_any_phrase(&[
                            &["of", "each", "of", "those", "kinds", "of", "counters"],
                            &["of", "those", "counters"],
                        ]);
                        if let Some(ref expected_kind) = kind {
                            let rcp = ts.checkpoint();
                            if let Ok(rep_kind) = try_parse(ts, parse_counter_kind)
                                && &rep_kind == expected_kind
                                && ts.eat_any_word(&["counters", "counter"])
                            {
                                // repeated counter kind consumed
                            } else {
                                ts.restore(rcp);
                            }
                        }
                        if ts.eat_word("on")
                            && (ts.eat_phrase(&["that", "permanent", "or", "player"])
                                || try_parse(ts, parse_subject_ref).is_ok())
                            && ts.eat_word("instead")
                            && eat_period_eof(ts)
                        {
                            if or_on_self && add == 1 && factor == 1 {
                                return Ok(Replacement::AddCounterPlusOne {
                                    filter: flt,
                                    kind,
                                    include_player: Some(PlayerRef::You),
                                });
                            }
                            return Ok(Replacement::CounterRule {
                                filter: flt,
                                include_players,
                                kind,
                                add,
                                factor,
                                effect_only: false,
                            });
                        }
                    }
                }
            }
        }
        ts.restore(ccp);
    }

    // 1a2. `If an opponent would put one or more counters on a permanent or player, they put half that many of each of those kinds of counters on that permanent or player instead, rounded down.` (Vorinclex)
    {
        let vcp = ts.checkpoint();
        if matches!(
            try_parse(ts, crate::v2::filter::parse_player_ref),
            Ok(PlayerRef::AnyOpponent)
        ) && ts.eat_word("would")
            && ts.eat_word("put")
            && ts.eat_phrase(&["one", "or", "more", "counters"])
            && ts.eat_word("on")
            && ts.eat_phrase(&["a", "permanent", "or", "player"])
            && ts.eat_comma()
            && ts.eat_word("they")
            && ts.eat_word("put")
            && ts.eat_phrase(&["half", "that", "many"])
        {
            let _ = ts.eat_any_phrase(&[
                &["of", "each", "of", "those", "kinds", "of", "counters"],
                &["of", "those", "counters"],
            ]);
            if ts.eat_word("on")
                && ts.eat_phrase(&["that", "permanent", "or", "player"])
                && ts.eat_word("instead")
            {
                let _ = ts.eat_comma();
                if ts.eat_phrase(&["rounded", "down"]) && eat_period_eof(ts) {
                    return Ok(Replacement::Rule(
                        crate::v2::ir::ReplacementRuleKind::HalveOpponentCounters,
                    ));
                }
            }
        }
        ts.restore(vcp);
    }

    // 1b. `If an effect would put one or more counters on <flt>, it puts twice that many of those counters on that permanent instead.`
    if ts.eat_phrase(&["an", "effect", "would", "put"])
        && ts.eat_phrase(&["one", "or", "more", "counters", "on"])
    {
        let flt = parse_object_filter(ts)?;
        if ts.eat_comma()
            && ts.eat_phrase(&["it", "puts"])
            && let Some(factor) = eat_token_multiplier(ts)
            && ts.eat_phrase(&["of", "those", "counters", "on"])
            && try_parse(ts, parse_subject_ref).is_ok()
            && ts.eat_word("instead")
        {
            let _ = ts.eat_period();
            ts.expect_eof()?;
            return Ok(Replacement::CounterRule {
                filter: flt,
                include_players: false,
                kind: None,
                add: 0,
                factor,
                effect_only: true,
            });
        }
        return Err(ts.err("unsupported counter-doubling replacement clause"));
    }

    // 1c0b. `If <player> would gain life [this turn], that player gains no life instead.`
    {
        let ncp = ts.checkpoint();
        if let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && ts.eat_phrase(&["would", "gain", "life"])
        {
            let _ = ts.eat_phrase(&["this", "turn"]);
            if ts.eat_comma()
                && ts.eat_phrase(&["that", "player", "gains", "no", "life", "instead"])
                && eat_period_eof(ts)
            {
                return Ok(Replacement::PlayerRule {
                    player,
                    rule: PlayerReplacementKind::ModifyLifeGain { add: 0, factor: 0 },
                });
            }
        }
        ts.restore(ncp);
    }

    // 1c. `If you would gain life [while <cond>], you gain that much life plus <N> / twice that much life instead.`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["you", "would", "gain", "life"]) {
            let while_cond = if ts.eat_word("while") {
                opt(ts, parse_static_condition)
            } else {
                None
            };
            if ts.eat_comma() {
                let gcp = ts.checkpoint();
                if ts.eat_phrase(&["you", "gain"]) {
                    if ts.eat_phrase(&["twice", "that", "much", "life", "instead"]) {
                        let _ = ts.eat_period();
                        ts.expect_eof()?;
                        return Ok(wrap_while_cond(
                            while_cond,
                            Replacement::PlayerRule {
                                player: PlayerRef::You,
                                rule: PlayerReplacementKind::ModifyLifeGain { add: 0, factor: 2 },
                            },
                        ));
                    }
                    if ts.eat_phrase(&["that", "much", "life", "plus"])
                        && let Some(n) = ts.next_number(false)
                        && n > 0
                        && ts.eat_word("instead")
                    {
                        let _ = ts.eat_period();
                        ts.expect_eof()?;
                        return Ok(wrap_while_cond(
                            while_cond,
                            Replacement::PlayerRule {
                                player: PlayerRef::You,
                                rule: PlayerReplacementKind::ModifyLifeGain {
                                    add: i16::try_from(n).unwrap_or(1),
                                    factor: 1,
                                },
                            },
                        ));
                    }
                }
                ts.restore(gcp);
                if let Ok(instead) = parse_instead_clause(ts)
                    && eat_period_eof(ts)
                {
                    return Ok(wrap_while_cond(
                        while_cond,
                        Replacement::EventInstead {
                            event: TriggerEvent::LifeChanged {
                                player: PlayerRef::You,
                                gained: true,
                                exact_amount: None,
                                one_or_more: false,
                            },
                            instead,
                        },
                    ));
                }
            }
        }
        ts.restore(cp);
    }

    // 1d. `If one or more [<kind>] counters would be put on [a/an] <flt>, that many plus/minus <N> / twice that many [of those | <kind>] counters are put on it/that permanent/that creature instead.`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["one", "or", "more"]) {
            let kind = opt(ts, parse_counter_kind);
            if (ts.eat_word("counters") || ts.eat_word("counter"))
                && ts.eat_phrase(&["would", "be", "put", "on"])
            {
                let _ = ts.eat_word("a") || ts.eat_word("an") || ts.eat_word("any");
                let flt_opt = if ts.eat_tilde() {
                    Some(ObjectFilter {
                        predicates: vec![crate::v2::ir::FilterPredicate::NamedSelf],
                        ..Default::default()
                    })
                } else {
                    try_parse(ts, parse_object_filter).ok()
                };
                if let Some(flt) = flt_opt
                    && ts.eat_comma()
                {
                    if ts.eat_phrase(&["twice", "that", "many"]) {
                        let _ = ts
                            .eat_phrase(&["of", "each", "of", "those", "kinds", "of", "counters"])
                            || ts.eat_phrase(&["of", "those", "counters"])
                            || (opt(ts, parse_counter_kind).is_some()
                                && (ts.eat_word("counters") || ts.eat_word("counter")));
                        if ts.eat_phrase(&["are", "put", "on", "it", "instead"])
                            || ts.eat_phrase(&["are", "put", "on", "that", "permanent", "instead"])
                            || ts.eat_phrase(&["are", "put", "on", "that", "creature", "instead"])
                        {
                            let _ = ts.eat_period();
                            ts.expect_eof()?;
                            return Ok(Replacement::CounterRule {
                                filter: flt,
                                include_players: false,
                                kind,
                                add: 0,
                                factor: 2,
                                effect_only: false,
                            });
                        }
                    } else if ts.eat_phrase(&["that", "many"]) {
                        {
                            let kcp = ts.checkpoint();
                            if !ts.peek_word().is_some_and(|w| {
                                w.eq_ignore_ascii_case("plus") || w.eq_ignore_ascii_case("minus")
                            }) && opt(ts, parse_counter_kind).is_some()
                                && (ts.eat_word("counters") || ts.eat_word("counter"))
                            {
                                // consumed optional `<kind> counter(s)` before `plus`/`minus`
                            } else {
                                ts.restore(kcp);
                            }
                        }
                        let sign: i16 = if ts.eat_word("plus") {
                            1
                        } else if ts.eat_word("minus") {
                            -1
                        } else {
                            0
                        };
                        if sign != 0
                            && let Some(n) = ts.next_number(false)
                            && n > 0
                        {
                            if !ts.eat_phrase(&[
                                "of", "each", "of", "those", "kinds", "of", "counters",
                            ]) && !ts.eat_phrase(&["of", "those", "counters"])
                            {
                                let k2cp = ts.checkpoint();
                                if !(opt(ts, parse_counter_kind).is_some()
                                    && (ts.eat_word("counters") || ts.eat_word("counter")))
                                {
                                    ts.restore(k2cp);
                                }
                            }
                            if ts.eat_phrase(&["are", "put", "on", "it", "instead"])
                                || ts.eat_phrase(&[
                                    "are",
                                    "put",
                                    "on",
                                    "that",
                                    "permanent",
                                    "instead",
                                ])
                                || ts.eat_phrase(&[
                                    "are", "put", "on", "that", "creature", "instead",
                                ])
                            {
                                let _ = ts.eat_period();
                                ts.expect_eof()?;
                                return Ok(Replacement::CounterRule {
                                    filter: flt,
                                    include_players: false,
                                    kind,
                                    add: sign * i16::try_from(n).unwrap_or(1),
                                    factor: 1,
                                    effect_only: false,
                                });
                            }
                        }
                    }
                }
            }
        }
        ts.restore(cp);
    }

    // 1e. `If <source> would deal [combat] damage [to <tgt>], <prevent | modify | instead>`
    {
        let cp = ts.checkpoint();
        let mut src_flt_opt: Option<ObjectFilter> = None;
        let mut src_is_self = false;
        {
            let scp = ts.checkpoint();
            let mut src_flt = ObjectFilter::default();
            let mut matched_src_word = false;
            let _ = ts.eat_word("a") || ts.eat_word("an") || ts.eat_word("any");
            if ts.eat_word("another") {
                src_flt.flags = src_flt
                    .flags
                    .union(crate::v2::ir::FilterFlags::EXCLUDE_SELF);
            }
            if ts.eat_word("noncreature") {
                src_flt.forbidden_types = src_flt
                    .forbidden_types
                    .union(crate::ast::CardTypeMask::CREATURE);
            }
            if let Some(w) = ts.peek_word()
                && let Some(c) = crate::vocab::lookup_color(&w.to_ascii_lowercase())
            {
                ts.next_word();
                src_flt.any_colors = src_flt.any_colors.union(c);
            }
            if ts.eat_word("source") {
                matched_src_word = true;
                if ts.eat_phrase(&["you", "control"]) {
                    src_flt.controller = Some(crate::ast::ControllerRelation::You);
                } else if ts.eat_phrase(&["an", "opponent", "controls"]) {
                    src_flt.controller = Some(crate::ast::ControllerRelation::Opponent);
                } else if ts.eat_phrase(&[
                    "controlled",
                    "by",
                    "one",
                    "of",
                    "the",
                    "chosen",
                    "players",
                ]) {
                    src_flt.controller = Some(crate::ast::ControllerRelation::ChosenPlayer);
                }
                let pcp = ts.checkpoint();
                if ts.eat_word("with") {
                    let _ = ts.eat_any_word(&["an", "a"]);
                    let odd_opt = if ts.eat_word("odd") {
                        Some(true)
                    } else if ts.eat_word("even") {
                        Some(false)
                    } else {
                        None
                    };
                    if let Some(odd) = odd_opt
                        && ts.eat_phrase(&["mana", "value"])
                    {
                        src_flt
                            .predicates
                            .push(crate::v2::ir::FilterPredicate::ManaValueParity { odd });
                    } else {
                        ts.restore(pcp);
                    }
                }
            } else if ts.eat_phrase(&["instant", "or", "sorcery", "source"]) {
                matched_src_word = true;
                src_flt.any_types =
                    crate::ast::CardTypeMask::INSTANT.union(crate::ast::CardTypeMask::SORCERY);
                if ts.eat_phrase(&["you", "control"]) {
                    src_flt.controller = Some(crate::ast::ControllerRelation::You);
                } else if ts.eat_phrase(&["an", "opponent", "controls"]) {
                    src_flt.controller = Some(crate::ast::ControllerRelation::Opponent);
                }
            }
            if matched_src_word {
                src_flt_opt = Some(src_flt);
            } else {
                ts.restore(scp);
                if ts.eat_tilde() {
                    src_is_self = true;
                    src_flt_opt = Some(ObjectFilter::default());
                } else if ts.eat_any_word(&["enchanted", "equipped"]) {
                    let mut att_flt = ObjectFilter {
                        predicates: vec![crate::v2::ir::FilterPredicate::AttachedTo(Box::new(
                            SubjectRef::SelfObject,
                        ))],
                        ..Default::default()
                    };
                    if ts.eat_word("creature") {
                        att_flt.any_types = crate::ast::CardTypeMask::CREATURE;
                        src_flt_opt = Some(att_flt);
                    } else if ts.eat_word("permanent") {
                        att_flt.any_permanent = true;
                        src_flt_opt = Some(att_flt);
                    }
                } else if let Ok(mut f) = try_parse(ts, parse_object_filter) {
                    let ocp = ts.checkpoint();
                    if ts.eat_word("or")
                        && let Ok(f2) = try_parse(ts, parse_object_filter)
                    {
                        f = ObjectFilter {
                            predicates: vec![crate::v2::ir::FilterPredicate::AnyOf(vec![f, f2])],
                            ..Default::default()
                        };
                    } else {
                        ts.restore(ocp);
                    }
                    src_flt_opt = Some(f);
                }
            }
        }
        if let Some(src_flt) = src_flt_opt
            && ts.eat_phrase(&["would", "deal"])
        {
            let combat_only = ts.eat_word("combat");
            let noncombat_only = !combat_only && ts.eat_word("noncombat");
            let min_dmg = {
                let dcp = ts.checkpoint();
                if let Some(n) = ts.next_number(false)
                    && ts.eat_phrase(&["or", "more"])
                {
                    Some(n)
                } else {
                    ts.restore(dcp);
                    None
                }
            };
            if ts.eat_word("damage") {
                let _ = ts.eat_phrase(&["this", "turn"]);
                let target = if ts.eat_word("to") {
                    if ts.eat_phrase(&["one", "of", "your", "opponents"]) {
                        Some(SubjectRef::Player(PlayerRef::AnyOpponent))
                    } else if let Some(mut first_tgt) = opt(ts, parse_subject_ref) {
                        let mut tgts = vec![first_tgt.clone()];
                        loop {
                            let tcp = ts.checkpoint();
                            let had_comma = ts.eat_comma();
                            let had_or = ts.eat_word("or") || ts.eat_word("and/or");
                            if !had_comma && !had_or {
                                ts.restore(tcp);
                                break;
                            }
                            if had_comma && !had_or {
                                if ts.eat_word("battle") {
                                    tgts.push(SubjectRef::Group(Box::new(ObjectFilter {
                                        any_types: crate::ast::CardTypeMask::BATTLE,
                                        ..Default::default()
                                    })));
                                    continue;
                                }
                                if ts.eat_word("planeswalker") {
                                    tgts.push(SubjectRef::Group(Box::new(ObjectFilter {
                                        any_types: crate::ast::CardTypeMask::PLANESWALKER,
                                        ..Default::default()
                                    })));
                                    continue;
                                }
                                ts.restore(tcp);
                                break;
                            }
                            let _ = ts.eat_phrase(&["one", "or", "more"]);
                            if ts.eat_word("opponent") {
                                tgts.push(SubjectRef::Player(PlayerRef::AnyOpponent));
                                continue;
                            }
                            if ts.eat_word("player") {
                                tgts.push(SubjectRef::Player(PlayerRef::AnyPlayer));
                                continue;
                            }
                            if let Ok(next_tgt) = try_parse(ts, parse_subject_ref) {
                                tgts.push(next_tgt);
                                continue;
                            }
                            ts.restore(tcp);
                            break;
                        }
                        if tgts.len() > 1 {
                            first_tgt = SubjectRef::Compound(tgts);
                        }
                        Some(first_tgt)
                    } else {
                        None
                    }
                } else {
                    None
                };
                let _ = ts.eat_phrase(&["this", "turn"]);
                let while_cond = if ts.eat_word("while") {
                    opt(ts, parse_static_condition)
                } else {
                    None
                };
                let dmg_source = if src_is_self {
                    None
                } else {
                    Some(src_flt.clone())
                };
                if ts.eat_comma() {
                    // `prevent half that damage, rounded up/down`
                    if !combat_only && !noncombat_only && min_dmg.is_none() {
                        let hcp = ts.checkpoint();
                        if ts.eat_phrase(&["prevent", "half", "that", "damage"]) {
                            let rounding = if ts.eat_rounded_modifier() == Some(true) {
                                crate::ast::Rounding::Up
                            } else {
                                crate::ast::Rounding::Down
                            };
                            if eat_period_eof(ts) {
                                return Ok(wrap_while_cond(
                                    while_cond,
                                    Replacement::DamageRule(DamageReplacement::PreventFixed {
                                        source: dmg_source,
                                        target,
                                        amount: ValueExpr::Div {
                                            expr: Box::new(ValueExpr::PriorActionCount(
                                                crate::v2::ir::PriorActionKind::ThatMany,
                                            )),
                                            denom: 2,
                                            rounding,
                                        },
                                    }),
                                ));
                            }
                        }
                        ts.restore(hcp);
                    }
                    // `prevent that damage` for filtered source without rider (e.g. `Rem Karolus`)
                    if !combat_only
                        && !noncombat_only
                        && min_dmg.is_none()
                        && let Some(tgt) = target.clone()
                        && (src_is_self || src_flt != ObjectFilter::default())
                    {
                        let pcp = ts.checkpoint();
                        if ts.eat_phrase(&["prevent", "that", "damage"]) && eat_period_eof(ts) {
                            return Ok(wrap_while_cond(
                                while_cond,
                                Replacement::DamageRule(DamageReplacement::PreventAllBut {
                                    source: dmg_source,
                                    target: Some(tgt),
                                    remaining: 0,
                                }),
                            ));
                        }
                        ts.restore(pcp);
                    }
                    // `prevent that damage [and/, <rider>] [. <rider2>]`
                    if !noncombat_only && min_dmg.is_none() {
                        let pcp = ts.checkpoint();
                        if ts.eat_phrase(&["prevent", "that", "damage"]) {
                            let mut rider = Vec::new();
                            if ts.eat_word("and") || ts.eat_comma() {
                                let _ = ts.eat_word("and");
                                let start = ts.pos;
                                let mut end = start;
                                while end < ts.tokens.len()
                                    && !matches!(
                                        ts.tokens[end].kind,
                                        crate::v2::lexer::TokenKind::Period
                                    )
                                {
                                    end += 1;
                                }
                                let mut sub = ts.sub_stream(
                                    &ts.tokens[start..end],
                                    crate::v2::ir::ParseStage::Effect,
                                );
                                if let Ok(r) = parse_effect_sentence(&mut sub)
                                    && sub.is_eof()
                                {
                                    rider.extend(r);
                                    ts.commit_substream_eof(end, &sub);
                                }
                            }
                            if ts.eat_period() && !ts.is_eof() {
                                if let Some(r2) = super::parse_effect_sentences_commit(ts) {
                                    rider.extend(r2);
                                } else {
                                    // `<p1> and <p2> each draw half that many cards[, rounded up/down]`
                                    let sk_cp = ts.checkpoint();
                                    let p1_opt =
                                        if ts.eat_tilde() && ts.eat_phrase(&["'s", "controller"]) {
                                            Some(PlayerRef::ItsController)
                                        } else {
                                            try_parse(ts, crate::v2::filter::parse_player_ref).ok()
                                        };
                                    if let Some(p1) = p1_opt
                                        && ts.eat_word("and")
                                        && let Ok(p2) =
                                            try_parse(ts, crate::v2::filter::parse_player_ref)
                                        && ts.eat_phrase(&["each", "draw", "half"])
                                        && ts.eat_phrase(&["that", "many", "cards"])
                                    {
                                        let rounding = if ts.eat_rounded_modifier() == Some(true) {
                                            crate::ast::Rounding::Up
                                        } else {
                                            crate::ast::Rounding::Down
                                        };
                                        let half_cnt = ValueExpr::Div {
                                            expr: Box::new(ValueExpr::PriorActionCount(
                                                crate::v2::ir::PriorActionKind::ThatMany,
                                            )),
                                            denom: 2,
                                            rounding,
                                        };
                                        let mk_draw =
                                            |p: PlayerRef| crate::v2::ir::Effect::ZoneOp {
                                                actor: p,
                                                op: crate::v2::ir::ZoneOpKind::Draw,
                                                subject: SubjectRef::Player(p),
                                                from: Vec::new(),
                                                to: None,
                                                modifiers: crate::v2::ir::EntryModifiers::default(),
                                                except: None,
                                                count: Some(crate::v2::ir::CountSpec {
                                                    count: half_cnt.clone(),
                                                    up_to: false,
                                                    any_number: false,
                                                }),
                                            };
                                        rider.push(mk_draw(p1));
                                        rider.push(mk_draw(p2));
                                    } else {
                                        ts.restore(sk_cp);
                                    }
                                }
                            }
                            if eat_period_eof(ts) {
                                if !combat_only
                                    && !src_is_self
                                    && src_flt == ObjectFilter::default()
                                    && let Some(tgt) = target.clone()
                                {
                                    if rider.is_empty() {
                                        return Ok(wrap_while_cond(
                                            while_cond,
                                            Replacement::DamageRule(
                                                DamageReplacement::PreventAll { target: tgt },
                                            ),
                                        ));
                                    }
                                    return Ok(Replacement::DamageRule(
                                        DamageReplacement::PreventWithRider {
                                            target: tgt,
                                            condition: while_cond,
                                            rider,
                                        },
                                    ));
                                }
                                if !rider.is_empty() {
                                    let source = if src_is_self {
                                        ObjectFilter {
                                            predicates: vec![
                                                crate::v2::ir::FilterPredicate::NamedSelf,
                                            ],
                                            ..Default::default()
                                        }
                                    } else {
                                        src_flt.clone()
                                    };
                                    return Ok(wrap_while_cond(
                                        while_cond,
                                        Replacement::DamageRule(
                                            DamageReplacement::PreventSourceWithRider {
                                                source,
                                                target,
                                                combat_only,
                                                rider,
                                            },
                                        ),
                                    ));
                                }
                            }
                        }
                        ts.restore(pcp);
                    }
                    if !combat_only && let Some(threshold) = min_dmg {
                        let ccp = ts.checkpoint();
                        if ts.eat_any_phrase(&[&["it", "deals"], &["that", "source", "deals"]])
                            && let Some(capped_to) = ts.next_number(false)
                            && ts.eat_word("damage")
                            && let Ok(resolved_target) =
                                resolve_optional_to_target(ts, &target, true)
                            && ts.eat_word("instead")
                            && eat_period_eof(ts)
                        {
                            return Ok(wrap_while_cond(
                                while_cond,
                                Replacement::DamageRule(DamageReplacement::Cap {
                                    source: dmg_source,
                                    target: resolved_target,
                                    threshold,
                                    capped_to,
                                }),
                            ));
                        }
                        ts.restore(ccp);
                    }
                    if !combat_only
                        && min_dmg.is_none()
                        && ts.eat_phrase(&["prevent", "all", "but"])
                        && let Some(n) = ts.next_number(false)
                        && ts.eat_phrase(&["of", "that", "damage"])
                    {
                        let _ = ts.eat_period();
                        ts.expect_eof()?;
                        return Ok(wrap_while_cond(
                            while_cond,
                            Replacement::DamageRule(DamageReplacement::PreventAllBut {
                                source: dmg_source,
                                target,
                                remaining: u16::try_from(n).unwrap_or(1),
                            }),
                        ));
                    }
                    if !noncombat_only && min_dmg.is_none() {
                        let pcp = ts.checkpoint();
                        if ts.eat_word("prevent")
                            && let Ok(amount) = try_parse(ts, parse_value_expr)
                        {
                            let resolved_target = if ts.eat_phrase(&["of", "that", "damage"]) {
                                Some(target.clone())
                            } else if ts.eat_word("damage") {
                                let _ = ts.eat_any_phrase(&[
                                    &["that", "spell", "would", "deal"],
                                    &["that", "source", "would", "deal"],
                                ]);
                                resolve_optional_to_target(ts, &target, false).ok()
                            } else {
                                None
                            };
                            if let Some(resolved_target) = resolved_target {
                                let final_amount = if ts.eat_comma()
                                    && ts.eat_phrase(&["where", "x", "is"])
                                    && let Ok(val) = try_parse(ts, parse_value_expr)
                                {
                                    val
                                } else {
                                    amount
                                };
                                if eat_period_eof(ts) {
                                    let rule = if combat_only {
                                        DamageReplacement::PreventCombatFixed {
                                            source: dmg_source,
                                            target: resolved_target,
                                            amount: final_amount,
                                        }
                                    } else {
                                        DamageReplacement::PreventFixed {
                                            source: dmg_source,
                                            target: resolved_target,
                                            amount: final_amount,
                                        }
                                    };
                                    return Ok(wrap_while_cond(
                                        while_cond,
                                        Replacement::DamageRule(rule),
                                    ));
                                }
                            }
                        }
                        ts.restore(pcp);
                    }
                    if combat_only && min_dmg.is_none() {
                        let deals_cp = ts.checkpoint();
                        let leading_instead = ts.eat_word("instead");
                        let has_deals = ts.eat_any_phrase(&[
                            &["it", "deals"],
                            &["they", "deal"],
                            &["that", "source", "deals"],
                            &["that", "creature", "deals"],
                        ]);
                        if has_deals
                            && ts.eat_any_phrase(&[
                                &["double", "that", "damage"],
                                &["twice", "that", "much", "damage"],
                            ])
                            && let Ok(resolved_target) =
                                resolve_optional_to_target(ts, &target, true)
                            && (leading_instead || ts.eat_word("instead"))
                            && eat_period_eof(ts)
                        {
                            return Ok(wrap_while_cond(
                                while_cond,
                                Replacement::DamageRule(DamageReplacement::DoubleCombatToPlayer {
                                    source: dmg_source,
                                    target: resolved_target,
                                }),
                            ));
                        }
                        ts.restore(deals_cp);
                    }
                    if !combat_only && min_dmg.is_none() {
                        let deals_cp = ts.checkpoint();
                        let leading_instead = ts.eat_word("instead");
                        if ts.eat_any_phrase(&[
                            &["it", "deals"],
                            &["they", "deal"],
                            &["that", "source", "deals"],
                        ]) {
                            if !noncombat_only && ts.eat_phrase(&["half", "that", "damage"]) {
                                let prevent_rounding = if ts.eat_rounded_modifier() == Some(true) {
                                    crate::ast::Rounding::Down
                                } else {
                                    crate::ast::Rounding::Up
                                };
                                let _ = ts.eat_comma();
                                if let Ok(resolved_target) =
                                    resolve_optional_to_target(ts, &target, true)
                                    && (leading_instead || ts.eat_word("instead"))
                                    && eat_period_eof(ts)
                                {
                                    return Ok(wrap_while_cond(
                                        while_cond,
                                        Replacement::DamageRule(DamageReplacement::PreventFixed {
                                            source: dmg_source,
                                            target: resolved_target,
                                            amount: ValueExpr::Div {
                                                expr: Box::new(ValueExpr::PriorActionCount(
                                                    crate::v2::ir::PriorActionKind::ThatMany,
                                                )),
                                                denom: 2,
                                                rounding: prevent_rounding,
                                            },
                                        }),
                                    ));
                                }
                            }
                            if !noncombat_only && let Some(from) = target.clone() {
                                let rcp = ts.checkpoint();
                                if ts.eat_phrase(&["that", "damage", "to"])
                                    && let Ok(to) = try_parse(ts, parse_subject_ref)
                                    && (leading_instead || ts.eat_word("instead"))
                                    && eat_period_eof(ts)
                                {
                                    if !src_is_self && src_flt == ObjectFilter::default() {
                                        return Ok(wrap_while_cond(
                                            while_cond,
                                            Replacement::DamageRule(
                                                DamageReplacement::RedirectAll { from, to },
                                            ),
                                        ));
                                    }
                                    let ev_src = if src_is_self {
                                        SubjectRef::SelfObject
                                    } else {
                                        SubjectRef::Group(Box::new(src_flt))
                                    };
                                    return Ok(wrap_while_cond(
                                        while_cond,
                                        Replacement::EventInstead {
                                            event: TriggerEvent::DealsDamage {
                                                combat_only: false,
                                                noncombat_only: false,
                                                source: Some(ev_src),
                                                target: Some(from),
                                            },
                                            instead: vec![crate::v2::ir::Effect::DealDamage {
                                                source: SubjectRef::Anaphora(
                                                    crate::v2::ir::AnaphoraRef::It,
                                                ),
                                                target: to,
                                                amount: ValueExpr::PriorActionCount(
                                                    crate::v2::ir::PriorActionKind::ThatMany,
                                                ),
                                                divided_by: None,
                                            }],
                                        },
                                    ));
                                }
                                ts.restore(rcp);
                            }
                            let factor_opt = if ts.eat_any_phrase(&[
                                &["double", "that", "damage"],
                                &["twice", "that", "much", "damage"],
                            ]) {
                                Some(2u8)
                            } else if ts.eat_phrase(&["triple", "that", "damage"]) {
                                Some(3u8)
                            } else {
                                None
                            };
                            if let Some(factor) = factor_opt
                                && let Ok(resolved_target) =
                                    resolve_optional_to_target(ts, &target, true)
                                && (leading_instead || ts.eat_word("instead"))
                            {
                                let _ = ts.eat_period();
                                ts.expect_eof()?;
                                if noncombat_only {
                                    let ev_src = if src_is_self {
                                        SubjectRef::SelfObject
                                    } else {
                                        SubjectRef::Group(Box::new(src_flt))
                                    };
                                    return Ok(wrap_while_cond(
                                        while_cond,
                                        Replacement::EventInstead {
                                            event: TriggerEvent::DealsDamage {
                                                combat_only: false,
                                                noncombat_only: true,
                                                source: Some(ev_src),
                                                target: resolved_target,
                                            },
                                            instead: vec![crate::v2::ir::Effect::DealDamage {
                                                source: SubjectRef::Anaphora(
                                                    crate::v2::ir::AnaphoraRef::ThatSource,
                                                ),
                                                target: SubjectRef::Anaphora(
                                                    crate::v2::ir::AnaphoraRef::SameTarget,
                                                ),
                                                amount: ValueExpr::Mul(
                                                    Box::new(ValueExpr::PriorActionCount(
                                                        crate::v2::ir::PriorActionKind::ThatMany,
                                                    )),
                                                    Box::new(ValueExpr::Const(i32::from(factor))),
                                                ),
                                                divided_by: None,
                                            }],
                                        },
                                    ));
                                }
                                return Ok(wrap_while_cond(
                                    while_cond,
                                    Replacement::ModifyDamage {
                                        source: dmg_source,
                                        target: resolved_target,
                                        add: 0,
                                        factor,
                                    },
                                ));
                            }
                            {
                                let dcp = ts.checkpoint();
                                if ts.eat_phrase(&["that", "much", "damage", "plus"]) {
                                    let add_opt = if ts.eat_word("x") {
                                        let add = if ts.eat_comma()
                                            && ts.eat_phrase(&["where", "x", "is"])
                                            && let Ok(val) = try_parse(ts, parse_value_expr)
                                        {
                                            val
                                        } else {
                                            ValueExpr::Var(crate::v2::ir::VarName::X)
                                        };
                                        Some(add)
                                    } else {
                                        try_parse(ts, parse_value_expr).ok()
                                    };
                                    if let Some(add) = add_opt
                                        && let Ok(resolved_target) =
                                            resolve_optional_to_target(ts, &target, true)
                                        && (leading_instead || ts.eat_word("instead"))
                                        && eat_period_eof(ts)
                                    {
                                        let rule = if noncombat_only {
                                            DamageReplacement::ModifyNoncombat {
                                                source: dmg_source,
                                                target: resolved_target,
                                                add,
                                            }
                                        } else {
                                            DamageReplacement::ModifyDynamic {
                                                source: dmg_source,
                                                target: resolved_target,
                                                add,
                                            }
                                        };
                                        return Ok(wrap_while_cond(
                                            while_cond,
                                            Replacement::DamageRule(rule),
                                        ));
                                    }
                                    ts.restore(dcp);
                                }
                            }
                            {
                                let dcp = ts.checkpoint();
                                if ts.eat_phrase(&["that", "much", "damage", "plus"]) {
                                    if ts.eat_phrase(&[
                                        "an", "amount", "of", "damage", "equal", "to",
                                    ]) && let Ok(add) = try_parse(ts, parse_value_expr)
                                        && let Ok(resolved_target) =
                                            resolve_optional_to_target(ts, &target, true)
                                        && (leading_instead || ts.eat_word("instead"))
                                        && eat_period_eof(ts)
                                    {
                                        let rule = if noncombat_only {
                                            DamageReplacement::ModifyNoncombat {
                                                source: dmg_source,
                                                target: resolved_target,
                                                add,
                                            }
                                        } else {
                                            DamageReplacement::ModifyDynamic {
                                                source: dmg_source,
                                                target: resolved_target,
                                                add,
                                            }
                                        };
                                        return Ok(wrap_while_cond(
                                            while_cond,
                                            Replacement::DamageRule(rule),
                                        ));
                                    }
                                    ts.restore(dcp);
                                }
                            }
                            let sign_opt = if !noncombat_only
                                && ts.eat_phrase(&["that", "much", "damage", "minus"])
                            {
                                Some(-1i16)
                            } else if ts.eat_phrase(&["that", "much", "damage", "plus"]) {
                                Some(1i16)
                            } else {
                                None
                            };
                            if let Some(sign) = sign_opt
                                && let Some(n) = ts.next_number(false)
                                && n > 0
                                && let Ok(resolved_target) =
                                    resolve_optional_to_target(ts, &target, true)
                                && (leading_instead || ts.eat_word("instead"))
                            {
                                let _ = ts.eat_period();
                                ts.expect_eof()?;
                                let rep = if noncombat_only {
                                    Replacement::DamageRule(DamageReplacement::ModifyNoncombat {
                                        source: dmg_source,
                                        target: resolved_target,
                                        add: ValueExpr::Const(n),
                                    })
                                } else {
                                    Replacement::ModifyDamage {
                                        source: dmg_source,
                                        target: resolved_target,
                                        add: sign * i16::try_from(n).unwrap_or(1),
                                        factor: 1,
                                    }
                                };
                                return Ok(wrap_while_cond(while_cond, rep));
                            }
                        }
                        ts.restore(deals_cp);
                    }
                    // General damage replacement (`If a source you control would deal [combat] damage to ..., <instead>.`)
                    if min_dmg.is_none()
                        && let Ok(instead) = parse_instead_clause(ts)
                    {
                        let _ = ts.eat_period();
                        ts.expect_eof()?;
                        let ev_src = if src_is_self {
                            SubjectRef::SelfObject
                        } else {
                            SubjectRef::Group(Box::new(src_flt))
                        };
                        return Ok(wrap_while_cond(
                            while_cond,
                            Replacement::EventInstead {
                                event: TriggerEvent::DealsDamage {
                                    combat_only,
                                    noncombat_only,
                                    source: Some(ev_src),
                                    target,
                                },
                                instead,
                            },
                        ));
                    }
                }
            }
        }
        ts.restore(cp);
    }

    // 1f-1g. Extended `If ... would ...` replacements (delegated to `if_would_ext.rs`)
    if let Ok(rep) = try_parse(ts, super::if_would_ext::parse_if_would_ext) {
        return Ok(rep);
    }

    // 1h. `If <cond>, it/~ enters with ... / enters tapped`
    {
        let cp = ts.checkpoint();
        let cond_opt = if ts.eat_phrase(&["at", "least"])
            && let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["mana", "of", "the", "same", "color"])
            && ts.eat_phrase(&["was", "spent", "to", "cast"])
            && (ts.eat_tilde() || ts.eat_phrase(&["this", "spell"]))
        {
            Some(crate::v2::ir::ConditionExpr::ColoredManaSpent {
                color: crate::ast::ColorMask(0b11111),
                min_count: u8::try_from(n).unwrap_or(3),
            })
        } else if (ts.eat_word("it") || ts.eat_tilde())
            && ts.eat_phrase(&["enters", "as"])
            && let Ok(as_flt) = try_parse(ts, parse_object_filter)
            && !as_flt.is_empty()
        {
            Some(crate::v2::ir::ConditionExpr::EntersAsFilter(Box::new(
                as_flt,
            )))
        } else {
            ts.restore(cp);
            try_parse(ts, parse_static_condition).ok()
        };
        if let Some(condition) = cond_opt
            && ts.eat_comma()
            && (ts.eat_word("it") || ts.eat_tilde())
        {
            if ts.eat_phrase(&["enters", "tapped"]) {
                let _ = ts.eat_period();
                if ts.is_eof() {
                    return Ok(Replacement::ConditionalEnters {
                        condition,
                        inner: Box::new(Replacement::EntersTapped { unless: None }),
                    });
                }
            } else if ts.eat_phrase(&["enters", "with"]) {
                let mut leading_kws = None;
                {
                    let lkw_cp = ts.checkpoint();
                    if let Ok((kws, _)) = try_parse(ts, crate::v2::keywords::parse_keyword_list)
                        && ts.eat_phrase(&["and", "with"])
                    {
                        leading_kws = Some(kws);
                    } else {
                        ts.restore(lkw_cp);
                    }
                }
                if let Ok(inner) = super::parse_enters_with_counters_body(ts, leading_kws) {
                    return Ok(Replacement::ConditionalEnters {
                        condition,
                        inner: Box::new(inner),
                    });
                }
            }
        }
        ts.restore(cp);
    }

    // 1i. `If a <colors> permanent, spell, or card [not on the battlefield] would be put into <gy>, <instead>` (`Sanctifier en-Vec`)
    {
        let scp = ts.checkpoint();
        if ts.eat_any_word(&["a", "an"]) {
            let mut colors = crate::ast::ColorMask::EMPTY;
            while let Some(w) = ts.peek_word()
                && let Some(c) = crate::vocab::lookup_color(&w.to_ascii_lowercase())
            {
                ts.next_word();
                colors = colors.union(c);
                let _ = ts.eat_word("or");
            }
            if !colors.is_empty() {
                let mut kind_alts = Vec::new();
                loop {
                    let kcp = ts.checkpoint();
                    if ts.eat_word("permanent") {
                        kind_alts.push(ObjectFilter {
                            any_permanent: true,
                            ..Default::default()
                        });
                    } else if ts.eat_word("spell") {
                        kind_alts.push(ObjectFilter {
                            any_spell: true,
                            ..Default::default()
                        });
                    } else if ts.eat_word("card") {
                        let not_bf = ts.eat_phrase(&["not", "on", "the", "battlefield"]);
                        kind_alts.push(ObjectFilter {
                            any_card: true,
                            flags: if not_bf {
                                crate::v2::ir::FilterFlags::NOT_ON_BATTLEFIELD
                            } else {
                                crate::v2::ir::FilterFlags::EMPTY
                            },
                            ..Default::default()
                        });
                    } else {
                        ts.restore(kcp);
                        break;
                    }
                    let sep_cp = ts.checkpoint();
                    let had_comma = ts.eat_comma();
                    let had_or = ts.eat_word("or");
                    if !had_comma && !had_or {
                        ts.restore(sep_cp);
                        break;
                    }
                }
                if kind_alts.len() >= 2
                    && ts.eat_phrase(&["would", "be", "put", "into"])
                    && let Ok(z) = try_parse(ts, crate::v2::filter::parse_zone_ref)
                    && z.zone == ZoneKind::Graveyard
                    && let Some(req_owner) = graveyard_zone_owner_relation(z.owner)
                    && ts.eat_comma()
                    && let Ok(instead) = parse_instead_clause(ts)
                    && eat_period_eof(ts)
                {
                    let flt = ObjectFilter {
                        any_colors: colors,
                        owner: req_owner,
                        predicates: vec![crate::v2::ir::FilterPredicate::AnyOf(kind_alts)],
                        ..Default::default()
                    };
                    return Ok(Replacement::EventInstead {
                        event: TriggerEvent::ZoneChange {
                            from: None,
                            exclude_from: None,
                            to: Some(ZoneKind::Graveyard),
                            subject: SubjectRef::Group(Box::new(flt)),
                            by_controller_spell_or_ability: false,
                            entered_tapped: None,
                        },
                        instead,
                    });
                }
            }
        }
        ts.restore(scp);
    }

    let mut subj = parse_subject_ref(ts)?;
    // Support trailing relative/owner/damage modifiers on subject (`Abandoned Sarcophagus`, `Anafenza`, `Kumano`)
    if let SubjectRef::Group(ref mut flt) = subj {
        loop {
            let m_cp = ts.checkpoint();
            if ts.eat_phrase(&["that", "has"])
                && ts.eat_any_word(&["a", "an"])
                && let Ok(kw) = try_parse(ts, crate::v2::filter::parse_keyword_kind)
                && ts.eat_word("ability")
            {
                flt.predicates
                    .push(crate::v2::ir::FilterPredicate::HasNamedAbility(kw));
                continue;
            }
            ts.restore(m_cp);
            if ts.eat_phrase(&["an", "opponent", "owns"]) {
                flt.owner = Some(crate::ast::ControllerRelation::OwnerOpponent);
                continue;
            }
            ts.restore(m_cp);
            if ts.eat_phrase(&["dealt", "damage"]) {
                let saw_turn_first = ts.eat_phrase(&["this", "turn"]);
                if ts.eat_word("by") && ts.eat_tilde() {
                    let saw_turn_after = ts.eat_phrase(&["this", "turn"]);
                    if saw_turn_first || saw_turn_after {
                        flt.flags = flt
                            .flags
                            .union(crate::v2::ir::FilterFlags::DEALT_DAMAGE_THIS_TURN);
                        flt.predicates
                            .push(crate::v2::ir::FilterPredicate::DealtDamageBySelfThisTurn);
                        continue;
                    }
                }
            }
            ts.restore(m_cp);
            break;
        }
    }
    if ts.eat_phrase(&["would", "enter", "the", "battlefield"])
        || ts.eat_phrase(&["would", "enter"])
    {
        if let SubjectRef::Group(ref mut flt) = subj
            && flt.controller.is_none()
        {
            let ucp = ts.checkpoint();
            if ts.eat_word("under") {
                let rel = if ts.eat_phrase(&["your", "control"]) {
                    Some(crate::ast::ControllerRelation::You)
                } else if ts.eat_phrase(&["an", "opponent's", "control"]) {
                    Some(crate::ast::ControllerRelation::Opponent)
                } else if ts.eat_phrase(&["opponents'", "control"])
                    || ts.eat_phrase(&["your", "opponents'", "control"])
                {
                    Some(crate::ast::ControllerRelation::Opponents)
                } else if ts.eat_phrase(&["that", "player's", "control"])
                    || ts.eat_phrase(&["their", "control"])
                {
                    Some(crate::ast::ControllerRelation::ThatPlayer)
                } else {
                    None
                };
                if let Some(ctrl) = rel {
                    flt.controller = Some(ctrl);
                } else {
                    ts.restore(ucp);
                }
            }
        }
        let _ = ts.eat_phrase(&["this", "turn"]);
        let enter_cond = if ts.eat_any_phrase(&[
            &["and", "it", "wasn't", "cast"],
            &["and", "they", "weren't", "cast"],
        ]) {
            if ts.eat_phrase(&["or", "no", "mana", "was", "spent"])
                && ts.eat_any_phrase(&[&["to", "cast", "it"], &["to", "cast", "them"]])
            {
                Some(crate::v2::ir::ConditionExpr::SubjectCheck {
                    subject: Box::new(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It)),
                    kind: crate::v2::ir::SubjectConditionKind::NotCastOrNoManaSpent,
                })
            } else {
                Some(crate::v2::ir::ConditionExpr::Not(Box::new(
                    crate::v2::ir::ConditionExpr::SubjectCheck {
                        subject: Box::new(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It)),
                        kind: crate::v2::ir::SubjectConditionKind::WasCast,
                    },
                )))
            }
        } else {
            None
        };
        if ts.eat_comma() {
            // `instead sacrifice each other permanent named <Name> you control, then put ~ onto the battlefield` (`Sheltered Valley`)
            {
                let sv_cp = ts.checkpoint();
                if ts.eat_phrase(&[
                    "instead",
                    "sacrifice",
                    "each",
                    "other",
                    "permanent",
                    "named",
                ]) && let Some(card_name) =
                    crate::v2::static_ability::cond_ext::parse_card_name_words(ts)
                    && ts.eat_phrase(&["you", "control"])
                    && ts.eat_comma()
                    && ts.eat_phrase(&["then", "put"])
                    && ts.eat_tilde()
                    && ts.eat_phrase(&["onto", "the", "battlefield"])
                    && eat_period_eof(ts)
                {
                    let sac_flt = ObjectFilter {
                        any_permanent: true,
                        controller: Some(crate::ast::ControllerRelation::You),
                        flags: crate::v2::ir::FilterFlags::EXCLUDE_SELF,
                        predicates: vec![crate::v2::ir::FilterPredicate::Named(card_name)],
                        ..Default::default()
                    };
                    let instead = vec![
                        crate::v2::ir::Effect::ZoneOp {
                            actor: PlayerRef::You,
                            op: crate::v2::ir::ZoneOpKind::Sacrifice,
                            subject: SubjectRef::Each(Box::new(sac_flt)),
                            from: Vec::new(),
                            to: None,
                            modifiers: crate::v2::ir::EntryModifiers::default(),
                            except: None,
                            count: None,
                        },
                        crate::v2::ir::Effect::ZoneOp {
                            actor: PlayerRef::You,
                            op: crate::v2::ir::ZoneOpKind::Move,
                            subject: SubjectRef::SelfObject,
                            from: Vec::new(),
                            to: Some(crate::v2::ir::ZoneDest {
                                zone: ZoneKind::Battlefield,
                                owner: crate::v2::ir::ZoneOwner::You,
                                library_position: None,
                                library_order: None,
                                under_control: None,
                            }),
                            modifiers: crate::v2::ir::EntryModifiers::default(),
                            except: None,
                            count: None,
                        },
                    ];
                    let ev_rep = Replacement::EventInstead {
                        event: TriggerEvent::ZoneChange {
                            from: None,
                            exclude_from: None,
                            to: Some(ZoneKind::Battlefield),
                            subject: subj,
                            by_controller_spell_or_ability: false,
                            entered_tapped: None,
                        },
                        instead,
                    };
                    return Ok(wrap_while_cond(enter_cond, ev_rep));
                }
                ts.restore(sv_cp);
            }
            // `it enters [the battlefield] under (your|an opponent's|that player's|their) control instead` (`Gather Specimens`)
            {
                let gs_cp = ts.checkpoint();
                if (ts.eat_word("it") || ts.eat_tilde())
                    && (ts.eat_phrase(&["enters", "the", "battlefield"]) || ts.eat_word("enters"))
                    && ts.eat_word("under")
                {
                    let ctrl_opt = if ts.eat_phrase(&["your", "control"]) {
                        Some((PlayerRef::You, crate::v2::ir::ZoneOwner::You))
                    } else if ts.eat_phrase(&["an", "opponent's", "control"]) {
                        Some((PlayerRef::AnyOpponent, crate::v2::ir::ZoneOwner::Opponent))
                    } else if ts.eat_phrase(&["that", "player's", "control"])
                        || ts.eat_phrase(&["their", "control"])
                    {
                        Some((PlayerRef::ThatPlayer, crate::v2::ir::ZoneOwner::ThatPlayer))
                    } else {
                        None
                    };
                    if let Some((actor, under_owner)) = ctrl_opt
                        && ts.eat_word("instead")
                        && eat_period_eof(ts)
                    {
                        let ev_rep = Replacement::EventInstead {
                            event: TriggerEvent::ZoneChange {
                                from: None,
                                exclude_from: None,
                                to: Some(ZoneKind::Battlefield),
                                subject: subj,
                                by_controller_spell_or_ability: false,
                                entered_tapped: None,
                            },
                            instead: vec![crate::v2::ir::Effect::ZoneOp {
                                actor,
                                op: crate::v2::ir::ZoneOpKind::Move,
                                subject: SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It),
                                from: Vec::new(),
                                to: Some(crate::v2::ir::ZoneDest {
                                    zone: ZoneKind::Battlefield,
                                    owner: crate::v2::ir::ZoneOwner::Default,
                                    library_position: None,
                                    library_order: None,
                                    under_control: Some(under_owner),
                                }),
                                modifiers: crate::v2::ir::EntryModifiers::default(),
                                except: None,
                                count: None,
                            }],
                        };
                        return Ok(wrap_while_cond(enter_cond, ev_rep));
                    }
                }
                ts.restore(gs_cp);
            }
            let instead = parse_instead_clause(ts)?;
            let _ = ts.eat_period();
            ts.expect_eof()?;
            let ev_rep = Replacement::EventInstead {
                event: TriggerEvent::ZoneChange {
                    from: None,
                    exclude_from: None,
                    to: Some(crate::v2::ir::ZoneKind::Battlefield),
                    subject: subj,
                    by_controller_spell_or_ability: false,
                    entered_tapped: None,
                },
                instead,
            };
            return Ok(match enter_cond {
                Some(condition) => Replacement::ConditionalEnters {
                    condition,
                    inner: Box::new(ev_rep),
                },
                None => ev_rep,
            });
        }
    }
    if ts.eat_phrase(&["would", "die"]) {
        // `If <subj1> would die or <subj2> [not on the battlefield] would be put into <gy>, <instead>` (`Anafenza, the Foremost`)
        let ocp = ts.checkpoint();
        if ts.eat_word("or")
            && let Ok(mut subj2) = try_parse(ts, parse_subject_ref)
        {
            if let SubjectRef::Group(ref mut flt2) = subj2
                && ts.eat_phrase(&["not", "on", "the", "battlefield"])
            {
                flt2.flags = flt2
                    .flags
                    .union(crate::v2::ir::FilterFlags::NOT_ON_BATTLEFIELD);
            }
            if ts.eat_phrase(&["would", "be", "put", "into"])
                && let Ok(z) = try_parse(ts, crate::v2::filter::parse_zone_ref)
                && z.zone == ZoneKind::Graveyard
                && ts.eat_comma()
                && let Ok(instead) = parse_instead_clause(ts)
                && eat_period_eof(ts)
                && apply_graveyard_owner_to_subject(&mut subj2, z.owner)
            {
                return Ok(Replacement::Compound(vec![
                    Replacement::EventInstead {
                        event: TriggerEvent::Dies { subject: subj },
                        instead: instead.clone(),
                    },
                    Replacement::EventInstead {
                        event: TriggerEvent::ZoneChange {
                            from: None,
                            exclude_from: None,
                            to: Some(ZoneKind::Graveyard),
                            subject: subj2,
                            by_controller_spell_or_ability: false,
                            entered_tapped: None,
                        },
                        instead,
                    },
                ]));
            }
        }
        ts.restore(ocp);
        let _ = ts.eat_phrase(&["this", "turn"]);
        if ts.eat_comma() {
            let instead = parse_instead_clause(ts)?;
            let _ = ts.eat_period();
            ts.expect_eof()?;
            return Ok(Replacement::EventInstead {
                event: TriggerEvent::Dies { subject: subj },
                instead,
            });
        }
    }
    if ts.eat_phrase(&["would", "leave", "the", "battlefield"]) && {
        let _ = ts.eat_phrase(&["this", "turn"]);
        ts.eat_comma()
    } {
        let instead = parse_instead_clause(ts)?;
        let _ = ts.eat_period();
        ts.expect_eof()?;
        return Ok(Replacement::EventInstead {
            event: TriggerEvent::ZoneChange {
                from: Some(crate::v2::ir::ZoneKind::Battlefield),
                exclude_from: None,
                to: None,
                subject: subj,
                by_controller_spell_or_ability: false,
                entered_tapped: None,
            },
            instead,
        });
    }
    if ts.eat_phrase(&["would", "be", "put", "into"]) {
        let z = crate::v2::filter::parse_zone_ref(ts)?;
        let also_exile =
            z.zone == crate::v2::ir::ZoneKind::Graveyard && ts.eat_phrase(&["or", "exile"]);
        if (z.zone == crate::v2::ir::ZoneKind::Graveyard
            && apply_graveyard_owner_to_subject(&mut subj, z.owner))
            || z.zone == crate::v2::ir::ZoneKind::Hand
        {
            let from = if ts.eat_phrase(&["from", "the", "battlefield"]) {
                Some(crate::v2::ir::ZoneKind::Battlefield)
            } else {
                let _ = ts.eat_phrase(&["from", "anywhere"]);
                None
            };
            let _ = ts.eat_phrase(&["this", "turn"]);
            let not_cycled_cond = if ts.eat_phrase(&["and", "it", "wasn't", "cycled"]) {
                Some(crate::v2::ir::ConditionExpr::Not(Box::new(
                    crate::v2::ir::ConditionExpr::EventCheck(
                        crate::v2::ir::EventCheckKind::KeywordCostPaid(
                            crate::v2::ir::KeywordKind::Cycling,
                        ),
                    ),
                )))
            } else {
                None
            };
            if ts.eat_comma() {
                let instead = parse_instead_clause(ts)?;
                let _ = ts.eat_period();
                ts.expect_eof()?;
                let primary = Replacement::EventInstead {
                    event: TriggerEvent::ZoneChange {
                        from,
                        exclude_from: None,
                        to: Some(z.zone),
                        subject: subj.clone(),
                        by_controller_spell_or_ability: false,
                        entered_tapped: None,
                    },
                    instead: instead.clone(),
                };
                let rep = if also_exile {
                    Replacement::Compound(vec![
                        primary,
                        Replacement::EventInstead {
                            event: TriggerEvent::ZoneChange {
                                from,
                                exclude_from: None,
                                to: Some(ZoneKind::Exile),
                                subject: subj,
                                by_controller_spell_or_ability: false,
                                entered_tapped: None,
                            },
                            instead,
                        },
                    ])
                } else {
                    primary
                };
                return Ok(wrap_while_cond(not_cycled_cond, rep));
            }
        }
    }
    Err(ts.err("unsupported `If ... would ...` replacement event"))
}

fn graveyard_zone_owner_relation(
    owner: crate::v2::ir::ZoneOwner,
) -> Option<Option<crate::ast::ControllerRelation>> {
    match owner {
        crate::v2::ir::ZoneOwner::Opponent
        | crate::v2::ir::ZoneOwner::Opponents
        | crate::v2::ir::ZoneOwner::SingleOpponent => {
            Some(Some(crate::ast::ControllerRelation::OwnerOpponent))
        }
        crate::v2::ir::ZoneOwner::You => Some(Some(crate::ast::ControllerRelation::OwnerYou)),
        crate::v2::ir::ZoneOwner::ThatPlayer => {
            Some(Some(crate::ast::ControllerRelation::OwnerThatPlayer))
        }
        crate::v2::ir::ZoneOwner::Any
        | crate::v2::ir::ZoneOwner::SinglePlayer
        | crate::v2::ir::ZoneOwner::All
        | crate::v2::ir::ZoneOwner::Default
        | crate::v2::ir::ZoneOwner::ItsOwner
        | crate::v2::ir::ZoneOwner::TheirOwners
        | crate::v2::ir::ZoneOwner::ItsController
        | crate::v2::ir::ZoneOwner::TheirControllers
        | crate::v2::ir::ZoneOwner::EachPlayer => Some(None),
        crate::v2::ir::ZoneOwner::TargetOpponent
        | crate::v2::ir::ZoneOwner::TargetPlayer
        | crate::v2::ir::ZoneOwner::DefendingPlayer
        | crate::v2::ir::ZoneOwner::ThatCreatureOwner
        | crate::v2::ir::ZoneOwner::ThoseOpponents
        | crate::v2::ir::ZoneOwner::ThosePlayers
        | crate::v2::ir::ZoneOwner::EnchantedPlayer
        | crate::v2::ir::ZoneOwner::TargetPlayers(_)
        | crate::v2::ir::ZoneOwner::TargetOpponents(_)
        | crate::v2::ir::ZoneOwner::UpToOneTargetOpponent
        | crate::v2::ir::ZoneOwner::ChallengeDeck(_)
        | crate::v2::ir::ZoneOwner::PlayerToRight
        | crate::v2::ir::ZoneOwner::PlayerToLeft
        | crate::v2::ir::ZoneOwner::SelfOwnersOpponent
        | crate::v2::ir::ZoneOwner::HandContainingSelf => None,
    }
}

fn apply_graveyard_owner_to_subject(
    subject: &mut SubjectRef,
    z_owner: crate::v2::ir::ZoneOwner,
) -> bool {
    match graveyard_zone_owner_relation(z_owner) {
        Some(None) => true,
        Some(Some(req_owner)) => match subject {
            SubjectRef::Group(flt)
            | SubjectRef::All(flt)
            | SubjectRef::Each(flt)
            | SubjectRef::Counted { filter: flt, .. } => {
                if flt.owner.is_none() {
                    flt.owner = Some(req_owner);
                    true
                } else {
                    flt.owner == Some(req_owner)
                }
            }
            SubjectRef::SelfObject | SubjectRef::Anaphora(_)
                if matches!(
                    z_owner,
                    crate::v2::ir::ZoneOwner::ThatPlayer | crate::v2::ir::ZoneOwner::You
                ) =>
            {
                true
            }
            _ => false,
        },
        None => false,
    }
}

fn parse_mana_override_spec(ts: &mut TokenStream<'_>) -> Option<crate::v2::ir::ManaSpec> {
    let cp = ts.checkpoint();
    if let Some(mc) = eat_mana_override_cost(ts) {
        return Some(crate::v2::ir::ManaSpec::Exact(mc));
    }
    ts.restore(cp);
    let _ = ts.eat_word("one");
    if ts.eat_phrase(&["mana", "of"])
        && (ts.eat_phrase(&["any", "color"])
            || ts.eat_phrase(&["a", "color", "of", "your", "choice"]))
    {
        return Some(crate::v2::ir::ManaSpec::AnyColor {
            amount: ValueExpr::Const(1),
            single_color: true,
        });
    }
    ts.restore(cp);
    None
}

fn eat_and_not_starting_player(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["and", "you're", "not", "the", "starting", "player"])
}

fn eat_you_may_begin_on_battlefield(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["you", "may", "begin", "the", "game", "with"])
        && (ts.eat_word("it") || ts.eat_tilde())
        && ts.eat_phrase(&["on", "the", "battlefield"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_optional_with_counter_on_it(ts: &mut TokenStream<'_>) -> Option<crate::v2::ir::CounterKind> {
    let cp = ts.checkpoint();
    if ts.eat_word("with")
        && ts.eat_any_word(&["a", "an"])
        && let Ok(kind) = try_parse(ts, parse_counter_kind)
        && ts.eat_word("counter")
        && ts.eat_phrase(&["on", "it"])
    {
        return Some(kind);
    }
    ts.restore(cp);
    None
}

fn eat_optional_if_you_do_effects(ts: &mut TokenStream<'_>) -> Option<Vec<crate::v2::ir::Effect>> {
    let cp = ts.checkpoint();
    if ts.eat_period()
        && ts.eat_phrase(&["if", "you", "do"])
        && ts.eat_comma()
        && let Ok(effs) = try_parse(ts, parse_effect_sentence)
        && !effs.is_empty()
    {
        return Some(effs);
    }
    ts.restore(cp);
    None
}

fn eat_until_next_turn_revealed_cant_play(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_period()
        && ts.eat_phrase(&["until", "that", "player's", "next", "turn"])
        && ts.eat_comma()
        && matches!(
            try_parse(ts, crate::v2::filter::parse_player_ref),
            Ok(PlayerRef::ThatPlayer)
        )
        && ts.eat_phrase(&["plays", "with"])
        && matches!(
            try_parse(ts, parse_subject_ref),
            Ok(SubjectRef::Anaphora(
                crate::v2::ir::AnaphoraRef::ThatCard | crate::v2::ir::AnaphoraRef::It
            ))
        )
        && ts.eat_phrase(&["revealed", "in"])
        && matches!(
            try_parse(ts, crate::v2::filter::parse_zone_ref),
            Ok(z) if z.zone == ZoneKind::Hand
        )
        && ts.eat_phrase(&["and", "can't", "play", "it"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_cant_get_additional_poison_this_turn(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&[
        "can't",
        "get",
        "additional",
        "poison",
        "counters",
        "this",
        "turn",
    ])
}

fn eat_put_card_into_owners_graveyard(ts: &mut TokenStream<'_>) -> Option<bool> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["if", "a", "player", "does"])
        && ts.eat_comma()
        && ts.eat_phrase(&["put", "that", "card", "into"])
        && matches!(
            try_parse(ts, crate::v2::filter::parse_zone_ref),
            Ok(z) if z.zone == ZoneKind::Graveyard
        )
    {
        let ocp = ts.checkpoint();
        let otherwise_draw = ts.eat_period()
            && ts.eat_word("otherwise")
            && ts.eat_comma()
            && matches!(
                try_parse(ts, crate::v2::filter::parse_player_ref),
                Ok(PlayerRef::ThatPlayer)
            )
            && ts.eat_phrase(&["draws", "a", "card"]);
        if !otherwise_draw {
            ts.restore(ocp);
        }
        return Some(otherwise_draw);
    }
    ts.restore(cp);
    None
}

fn eat_one_of_opponents_libraries(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["one", "of", "their", "opponents'", "libraries"])
}

fn eat_face_down_instead(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["face", "down", "instead"])
}

fn eat_exiles_top_of_opponent_library_face_down(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["exiles", "the", "top", "card", "of"])
        && eat_one_of_opponents_libraries(ts)
        && eat_face_down_instead(ts)
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_spell_or_ability_gain_life_tail(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["would", "cause", "its", "controller", "to", "gain", "life"])
        && ts.eat_comma()
        && matches!(
            try_parse(ts, crate::v2::filter::parse_player_ref),
            Ok(PlayerRef::ThatPlayer)
        )
        && ts.eat_phrase(&["loses", "that", "much", "life", "instead"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_optional_choose_new_targets_copy(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_period()
        && matches!(
            try_parse(ts, crate::v2::filter::parse_player_ref),
            Ok(PlayerRef::You)
        )
        && ts.eat_phrase(&["may", "choose", "new", "targets", "for"])
        && ts.eat_any_phrase(&[&["the", "additional", "copy"], &["the", "copies"]])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_basic_land_mana_mapping(
    ts: &mut TokenStream<'_>,
) -> Option<(String, crate::v2::ir::ManaCost)> {
    let cp = ts.checkpoint();
    let land_type = if ts.eat_word("plains") {
        Some("Plains")
    } else if ts.eat_word("islands") {
        Some("Island")
    } else if ts.eat_word("swamps") {
        Some("Swamp")
    } else if ts.eat_word("mountains") {
        Some("Mountain")
    } else if ts.eat_word("forests") {
        Some("Forest")
    } else {
        None
    };
    if let Some(land) = land_type
        && ts.eat_word("produce")
        && let Some(mana) = ts.eat_mana_cost()
    {
        return Some((land.to_string(), mana));
    }
    ts.restore(cp);
    None
}

fn eat_modular_put_counters_clause(ts: &mut TokenStream<'_>) -> Option<ObjectFilter> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["would", "put", "one", "or", "more"])
        && matches!(
            try_parse(ts, parse_counter_kind),
            Ok(crate::v2::ir::CounterKind::PlusOnePlusOne)
        )
        && ts.eat_phrase(&["counters", "on"])
        && let Ok(filter) = try_parse(ts, parse_object_filter)
        && !filter.is_empty()
        && ts.eat_comma()
    {
        return Some(filter);
    }
    ts.restore(cp);
    None
}

fn eat_that_many_plus_one_counters_instead(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["that", "many", "plus"])
        && ts.next_number(false) == Some(1)
        && matches!(
            try_parse(ts, parse_counter_kind),
            Ok(crate::v2::ir::CounterKind::PlusOnePlusOne)
        )
        && ts.eat_phrase(&["counters", "are", "put", "on", "it", "instead"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_self_power_ref(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_tilde() && ts.eat_phrase(&["'s", "power"]) {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_floor_damage_instead_clause(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["that", "source", "deals", "damage", "equal", "to"])
        && eat_self_power_ref(ts)
        && ts.eat_word("instead")
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_less_than_self_power(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["less", "than"]) && eat_self_power_ref(ts) {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_instead_copy_plus_one(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["instead", "copy", "it", "that", "many", "times"])
        && eat_plus_an_additional_time(ts)
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_plus_an_additional_time(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["plus", "an", "additional", "time"])
}

fn parse_wave3_if_would_replacement(ts: &mut TokenStream<'_>) -> Option<Replacement> {
    let cp = ts.checkpoint();

    // `If tapped for mana, Plains produce {R}, ... instead of any other type.`
    if ts.eat_phrase(&["tapped", "for", "mana"]) && ts.eat_comma() {
        let mut mappings = Vec::new();
        while let Some(pair) = eat_basic_land_mana_mapping(ts) {
            mappings.push(pair);
            let sep_cp = ts.checkpoint();
            let had_comma = ts.eat_comma();
            let _ = ts.eat_word("and");
            if !had_comma {
                ts.restore(sep_cp);
                break;
            }
        }
        if mappings.len() >= 2
            && ts.eat_phrase(&["instead", "of", "any", "other", "type"])
            && eat_period_eof(ts)
        {
            return Some(Replacement::BasicLandManaOverride(mappings));
        }
    }
    ts.restore(cp);

    // `If a spell or ability would cause its controller to gain life, that player loses that much life instead.`
    if ts.eat_phrase(&["a", "spell", "or", "ability"])
        && eat_spell_or_ability_gain_life_tail(ts)
        && eat_period_eof(ts)
    {
        return Some(Replacement::SpellOrAbilityLifeGainBecomesLoss);
    }
    ts.restore(cp);

    // `If a modular triggered ability would put one or more +1/+1 counters on <flt>, that many plus one +1/+1 counters are put on it instead.`
    if ts.eat_phrase(&["a", "modular", "triggered", "ability"])
        && let Some(filter) = eat_modular_put_counters_clause(ts)
        && eat_that_many_plus_one_counters_instead(ts)
        && eat_period_eof(ts)
    {
        return Some(Replacement::ModularCounterPlusOne { filter });
    }
    ts.restore(cp);

    // `If <source> would deal an amount of noncombat damage less than ~'s power to an opponent, that source deals damage equal to ~'s power instead.`
    if let Ok(source) = try_parse(ts, parse_object_filter)
        && !source.is_empty()
        && ts.eat_phrase(&["would", "deal", "an", "amount", "of", "noncombat", "damage"])
        && eat_less_than_self_power(ts)
        && ts.eat_word("to")
        && matches!(
            try_parse(ts, crate::v2::filter::parse_player_ref),
            Ok(PlayerRef::AnyOpponent)
        )
        && ts.eat_comma()
        && eat_floor_damage_instead_clause(ts)
        && eat_period_eof(ts)
    {
        return Some(Replacement::DamageRule(
            DamageReplacement::FloorNoncombatDamageToSelfPower { source },
        ));
    }
    ts.restore(cp);

    // Player-headed Wave 3 replacements
    if let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
        && ts.eat_word("would")
    {
        let wcp = ts.checkpoint();

        // `If you would draw a card, you may skip that draw instead.`
        if ts.eat_phrase(&["draw", "a", "card"]) && ts.eat_comma() {
            let dcp = ts.checkpoint();
            if matches!(
                try_parse(ts, crate::v2::filter::parse_player_ref),
                Ok(PlayerRef::You | PlayerRef::ThatPlayer)
            ) && ts.eat_phrase(&["may", "skip", "that", "draw", "instead"])
                && eat_period_eof(ts)
            {
                return Some(Replacement::PlayerRule {
                    player,
                    rule: PlayerReplacementKind::MaySkipDraw,
                });
            }
            ts.restore(dcp);

            // `If a player would draw a card, they reveal it instead. Then any other player may pay <cost>. If a player does, put that card into its owner's graveyard. [Otherwise, that player draws a card.]`
            if matches!(
                try_parse(ts, crate::v2::filter::parse_player_ref),
                Ok(PlayerRef::ThatPlayer)
            ) && ts.eat_phrase(&["reveal", "it", "instead"])
                && ts.eat_period()
                && ts.eat_phrase(&["then", "any", "other", "player", "may"])
                && let Ok(mut costs) = try_parse(ts, crate::v2::cost::parse_cost_list)
                && costs.len() == 1
                && ts.eat_period()
                && let Some(otherwise_draw) = eat_put_card_into_owners_graveyard(ts)
                && eat_period_eof(ts)
            {
                return Some(Replacement::PlayerRule {
                    player,
                    rule: PlayerReplacementKind::DrawRevealOptionalPayDiscard {
                        cost: Box::new(costs.remove(0)),
                        otherwise_draw,
                    },
                });
            }
            ts.restore(dcp);

            // `If a player would draw a card, that player exiles the top card of one of their opponents' libraries face down instead.`
            if matches!(
                try_parse(ts, crate::v2::filter::parse_player_ref),
                Ok(PlayerRef::ThatPlayer)
            ) && eat_exiles_top_of_opponent_library_face_down(ts)
                && eat_period_eof(ts)
            {
                return Some(Replacement::PlayerRule {
                    player,
                    rule: PlayerReplacementKind::DrawExileOpponentLibraryFaceDown,
                });
            }
        }
        ts.restore(wcp);

        // `If you would get one or more poison counters, instead you get one poison counter and you can't get additional poison counters this turn.`
        if ts.eat_phrase(&["get", "one", "or", "more", "poison", "counters"])
            && ts.eat_comma()
            && ts.eat_word("instead")
            && matches!(
                try_parse(ts, crate::v2::filter::parse_player_ref),
                Ok(PlayerRef::You)
            )
            && ts.eat_word("get")
            && ts.next_number(false) == Some(1)
            && ts.eat_phrase(&["poison", "counter", "and"])
            && matches!(
                try_parse(ts, crate::v2::filter::parse_player_ref),
                Ok(PlayerRef::You)
            )
            && eat_cant_get_additional_poison_this_turn(ts)
            && eat_period_eof(ts)
        {
            return Some(Replacement::PlayerRule {
                player,
                rule: PlayerReplacementKind::PoisonCapOnePerTurn,
            });
        }
        ts.restore(wcp);

        // `If you would copy a spell one or more times, instead copy it that many times plus an additional time. [You may choose new targets for ...]`
        if ts.eat_phrase(&["copy", "a", "spell", "one", "or", "more", "times"])
            && ts.eat_comma()
            && eat_instead_copy_plus_one(ts)
        {
            let may_choose_new_targets = eat_optional_choose_new_targets_copy(ts);
            if eat_period_eof(ts) {
                return Some(Replacement::PlayerRule {
                    player,
                    rule: PlayerReplacementKind::CopySpellPlusOne {
                        may_choose_new_targets,
                    },
                });
            }
        }
        ts.restore(wcp);

        // `If an opponent would face a villainous choice, they face that choice an additional time.`
        if ts.eat_phrase(&["face", "a", "villainous", "choice"])
            && ts.eat_comma()
            && matches!(
                try_parse(ts, crate::v2::filter::parse_player_ref),
                Ok(PlayerRef::ThatPlayer)
            )
            && ts.eat_phrase(&["face", "that", "choice", "an", "additional", "time"])
            && eat_period_eof(ts)
        {
            return Some(Replacement::PlayerRule {
                player,
                rule: PlayerReplacementKind::VillainousChoiceAdditionalTime,
            });
        }
        ts.restore(wcp);

        // `If you would begin your turn while ~ is tapped, you may skip that turn instead. If you do, <effects>.`
        if player == PlayerRef::You
            && ts.eat_phrase(&["begin", "your", "turn", "while"])
            && ts.eat_tilde()
            && ts.eat_phrase(&["is", "tapped"])
            && ts.eat_comma()
            && matches!(
                try_parse(ts, crate::v2::filter::parse_player_ref),
                Ok(PlayerRef::You)
            )
            && ts.eat_phrase(&["may", "skip", "that", "turn", "instead"])
            && let Some(instead) = eat_optional_if_you_do_effects(ts)
            && eat_period_eof(ts)
        {
            return Some(Replacement::PlayerRule {
                player: PlayerRef::You,
                rule: PlayerReplacementKind::MaySkipTurnIf {
                    condition: Box::new(crate::v2::ir::ConditionExpr::SubjectState {
                        subject: Box::new(SubjectRef::SelfObject),
                        state: crate::v2::ir::ObjectStateKind::Tapped,
                    }),
                    rider: instead,
                },
            });
        }
    }
    ts.restore(cp);

    None
}

fn parse_land_tapped_mana_override(ts: &mut TokenStream<'_>) -> Option<Replacement> {
    let cp = ts.checkpoint();
    let (player, filter, is_target) = {
        let pcp = ts.checkpoint();
        if let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && ts.eat_any_word(&["tap", "taps"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && !flt.is_empty()
        {
            (Some(player), flt, false)
        } else {
            ts.restore(pcp);
            let is_target = ts.eat_word("target");
            if let Ok(flt) = try_parse(ts, parse_object_filter)
                && !flt.is_empty()
                && ts.eat_phrase(&["is", "tapped"])
            {
                (None, flt, is_target)
            } else {
                ts.restore(cp);
                return None;
            }
        }
    };
    if !ts.eat_word("for") {
        ts.restore(cp);
        return None;
    }
    let min_mana = {
        let ncp = ts.checkpoint();
        if let Some(n) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
            && ts.eat_phrase(&["or", "more"])
        {
            Some(n)
        } else {
            ts.restore(ncp);
            None
        }
    };
    if ts.eat_word("mana") && ts.eat_comma() {
        let mut produces_subject = ts.eat_phrase(&["it", "produces"]);
        if !produces_subject
            && ts.eat_word("that")
            && let Ok(rep_flt) = try_parse(ts, parse_object_filter)
            && !rep_flt.is_empty()
            && rep_flt.subtypes == filter.subtypes
            && rep_flt.any_types == filter.any_types
            && ts.eat_word("produces")
        {
            produces_subject = true;
        }
        if produces_subject && let Some(produce) = parse_mana_override_spec(ts) {
            let tail_ok = if ts.eat_phrase(&["instead", "of", "any", "other", "type"]) {
                Some((ts.eat_phrase(&["and", "amount"]), None))
            } else if ts.eat_phrase(&["instead", "of"])
                && let Some(w) = ts.peek_word()
                && let Some(orig_color) = crate::vocab::lookup_color(&w.to_ascii_lowercase())
                && !orig_color.is_empty()
            {
                ts.next_word();
                ts.eat_word("mana").then_some((false, Some(orig_color)))
            } else {
                None
            };
            if let Some((override_amount, replaced_color)) = tail_ok
                && eat_period_eof(ts)
            {
                if is_target || replaced_color.is_some() {
                    let subject = if is_target {
                        SubjectRef::TargetObject {
                            filter: Box::new(filter),
                            count: crate::v2::ir::TargetCount::Exact(1),
                            another: false,
                        }
                    } else {
                        SubjectRef::Group(Box::new(filter))
                    };
                    return Some(Replacement::TargetedLandManaColorOverride {
                        subject,
                        replaced_color,
                        produce,
                    });
                }
                return Some(Replacement::LandTappedManaOverride {
                    player,
                    filter,
                    min_mana,
                    produce,
                    override_amount,
                });
            }
        }
    }
    ts.restore(cp);
    None
}
