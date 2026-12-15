//! Compositional parsers for Stage 4C extended sentence, clause, condition, and replacement
//! patterns in `v2::clause`.
//!
//! Keeps `clause/mod.rs` compact while covering delayed triggers, `The next time` inline
//! replacements, Stage 4C `For each` domains, compound/quantified player actors, life-gain
//! caps, and exotic combat/control/time patterns with strictly-typed IR.

use crate::ast::{CardTypeMask, CompareOp, PlayerStatKind, Rounding, StatKind};
use crate::v2::clause::player_verbs::parse_player_verb_frame;
use crate::v2::clause::subject_combat::{parse_subject_cant, parse_trailing_duration};
use crate::v2::condition::parse_condition;
use crate::v2::cost::parse_cost_atom;
use crate::v2::filter::{
    parse_counter_kind, parse_keyword_list, parse_object_filter, parse_player_ref,
    parse_subject_ref, parse_zone_ref,
};
use crate::v2::ir::{
    AnaphoraRef, BlockerPileStep, ChoiceKind, ConditionExpr, ConditionFlag, Cost, CountSpec,
    CounterKind, DelayedTriggerKind, Duration, Effect, ForEachDomain, ManaCost, ManaSpec,
    ManaSymbol, ObjectFilter, ObjectMutation, ObjectStateAction, ParseStage, PlayerMutation,
    PlayerRef, PriorActionKind, Replacement, RuleRestrictionKind, StaticAbility, StickerKind,
    SubjectConditionKind, SubjectRef, TriggerEvent, TriggerSpec, ValueExpr, VisibilityKind,
    ZoneKind, ZoneOpKind,
};
use crate::v2::lexer::TokenKind;
use crate::v2::parser::{PResult, TokenStream, try_parse};
use crate::v2::value::parse_value_expr;
use crate::vocab::lookup_color;

use super::{
    apply_continuous, apply_replacement, compile_quoted_permanent, eat_rounding,
    eat_type_color_subtype_run, mutate_obj, mutate_player, parse_clause_seq, parse_sentence_top,
    simple_zone_dest, simple_zone_op,
};

/// Parse a capitalized proper-name sequence into a `String` (used for `named <Name>` rules).
pub(super) fn parse_proper_name_string(ts: &mut TokenStream<'_>) -> Option<String> {
    let cp = ts.checkpoint();
    let mut parts = Vec::new();
    while parts.len() < 8 {
        if let Some(w) = ts.peek_word() {
            let low = w.to_ascii_lowercase();
            let is_cap = w.chars().next().is_some_and(|c| c.is_ascii_uppercase());
            let is_conn = !parts.is_empty()
                && matches!(low.as_str(), "the" | "of" | "to" | "in" | "at" | "on");
            let is_guarded_conn = !parts.is_empty()
                && matches!(low.as_str(), "and" | "a" | "an" | "for" | "from")
                && {
                    let gcp = ts.checkpoint();
                    ts.next_word();
                    let next_cap = ts.peek_word().is_some_and(|nw| {
                        nw.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                    });
                    ts.restore(gcp);
                    next_cap
                };
            if is_cap || is_conn || is_guarded_conn {
                ts.next_word();
                parts.push(w.to_string());
                let ccp = ts.checkpoint();
                if ts.eat_comma() {
                    let next_cap = ts.peek_word().is_some_and(|nw| {
                        nw.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                    });
                    if next_cap {
                        if let Some(last) = parts.last_mut() {
                            last.push(',');
                        }
                    } else {
                        ts.restore(ccp);
                        break;
                    }
                }
                continue;
            }
        }
        break;
    }
    if parts.is_empty() {
        ts.restore(cp);
        None
    } else {
        Some(parts.join(" "))
    }
}

/// Parse an optional sticker category (`name`, `art`, `ability`, `power and toughness`).
pub(super) fn parse_optional_sticker_kind(ts: &mut TokenStream<'_>) -> StickerKind {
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

fn parse_inline_compare_op(ts: &mut TokenStream<'_>) -> Option<CompareOp> {
    if ts.eat_phrase(&["greater", "than", "or", "equal", "to"]) {
        Some(CompareOp::Ge)
    } else if ts.eat_phrase(&["less", "than", "or", "equal", "to"]) {
        Some(CompareOp::Le)
    } else if ts.eat_phrase(&["greater", "than"]) {
        Some(CompareOp::Gt)
    } else if ts.eat_phrase(&["less", "than"]) {
        Some(CompareOp::Lt)
    } else if ts.eat_phrase(&["equal", "to"]) {
        Some(CompareOp::Eq)
    } else {
        None
    }
}

/// Parse a Stage 4C fallback boolean condition when `crate::v2::condition::parse_condition` fails.
pub(super) fn parse_exotic_condition(ts: &mut TokenStream<'_>) -> PResult<ConditionExpr> {
    let cp = ts.checkpoint();

    // Flag conditions
    const FLAG_TABLE: &[(&[&str], ConditionFlag)] = &[
        (
            &["it's", "your", "combat", "phase"],
            ConditionFlag::IsYourCombatPhase,
        ),
        (
            &["it's", "the", "first", "end", "step", "of", "the", "turn"],
            ConditionFlag::IsFirstEndStepOfTurn,
        ),
        (&["they", "match"], ConditionFlag::ChoicesMatch),
        (&["you", "win", "the", "bidding"], ConditionFlag::WonBidding),
        (
            &["both", "coins", "come", "up", "heads"],
            ConditionFlag::BothCoinsHeads,
        ),
        (
            &["both", "coins", "come", "up", "tails"],
            ConditionFlag::BothCoinsTails,
        ),
        (
            &["no", "creature", "got", "votes"],
            ConditionFlag::NoCreatureGotVotes,
        ),
        (
            &["a", "player", "does", "either"],
            ConditionFlag::PlayerDoesEither,
        ),
        (
            &["that", "player", "is", "you"],
            ConditionFlag::ThatPlayerIsYou,
        ),
        (
            &["you", "are", "one", "of", "those", "players"],
            ConditionFlag::YouAreOneOfThosePlayers,
        ),
        (
            &[
                "two", "or", "more", "players", "are", "tied", "for", "fewest",
            ],
            ConditionFlag::PlayersTiedForFewest,
        ),
        (
            &[
                "two", "or", "more", "cards", "are", "tied", "for", "greatest",
            ],
            ConditionFlag::CardsTiedForGreatest,
        ),
        (
            &[
                "two", "or", "more", "players'", "cards", "are", "tied", "for", "greatest",
            ],
            ConditionFlag::TwoOrMorePlayersTiedForGreatest,
        ),
        (
            &[
                "both", "targets", "are", "still", "legal", "as", "this", "ability", "resolves",
            ],
            ConditionFlag::BothTargetsStillLegal,
        ),
    ];
    for &(phrase, flag) in FLAG_TABLE {
        if ts.eat_phrase(phrase) {
            return Ok(ConditionExpr::Flag(flag));
        }
    }

    // `two or more of <subj> have the same name`
    if ts.eat_phrase(&["two", "or", "more", "of"])
        && let Ok(subj) = try_parse(ts, parse_subject_ref)
        && !matches!(subj, SubjectRef::Player(_))
        && ts.eat_phrase(&["have", "the", "same", "name"])
    {
        return Ok(ConditionExpr::Flag(ConditionFlag::TwoOrMoreExiledSameName));
    }
    ts.restore(cp);

    // `two <flt> are put onto the battlefield this way`
    if ts.next_number(false) == Some(2)
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && ((flt.any_types.0 & CardTypeMask::CREATURE.0) != 0)
        && ts.eat_phrase(&["are", "put", "onto", "the", "battlefield", "this", "way"])
    {
        return Ok(ConditionExpr::Flag(
            ConditionFlag::TwoCreaturesPutOntoBattlefieldThisWay,
        ));
    }
    ts.restore(cp);

    // `a creature left the battlefield under your control this turn`
    if let Ok(flt) = try_parse(ts, parse_object_filter)
        && ((flt.any_types.0 & CardTypeMask::CREATURE.0) != 0)
        && ts.eat_phrase(&["left", "the", "battlefield", "under"])
        && ts.eat_word("your")
        && ts.eat_phrase(&["control", "this", "turn"])
    {
        return Ok(ConditionExpr::CreatureLeftBattlefieldUnderControlThisTurn(
            PlayerRef::You,
        ));
    }
    ts.restore(cp);

    // `a/an <flt> left your graveyard this turn` (`Syrix`)
    if let Ok(flt) = try_parse(ts, parse_object_filter)
        && !flt.is_empty()
        && ts.eat_phrase(&["left", "your", "graveyard", "this", "turn"])
    {
        return Ok(ConditionExpr::FilteredCardsLeftGraveyardThisTurn {
            player: PlayerRef::You,
            filter: Box::new(flt),
            min_count: 1,
        });
    }
    ts.restore(cp);

    // `a counter was put on <subj> this turn`
    if ts.eat_phrase(&["a", "counter", "was", "put", "on"])
        && let Ok(subj) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["this", "turn"])
    {
        return Ok(ConditionExpr::CounterPutOnPermanentThisTurn {
            kind: CounterKind::Any,
            subject: Box::new(subj),
        });
    }
    ts.restore(cp);

    // `<player> was/were dealt <N> or more combat damage this turn`
    if let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_any_word(&["was", "were"])
        && ts.eat_word("dealt")
    {
        if let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["or", "more", "combat", "damage", "this", "turn"])
        {
            return Ok(ConditionExpr::PlayerWasDealtCombatDamageThisTurn {
                player,
                min_damage: u16::try_from(n.max(1)).unwrap_or(1),
            });
        }
        if ts.eat_phrase(&["damage", "this", "turn", "by"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
        {
            return Ok(ConditionExpr::DealtDamageByAnyOf {
                target: Box::new(SubjectRef::Player(player)),
                source: Box::new(flt),
                combat_only: false,
            });
        }
    }
    ts.restore(cp);

    // `<flt> dealt <N> or more noncombat damage this turn` (`Ojer Axonil`)
    if let Ok(flt) = try_parse(ts, parse_object_filter)
        && !flt.is_empty()
        && ts.eat_word("dealt")
        && let Some(n) = ts.next_number(false)
        && ts.eat_phrase(&["or", "more", "noncombat", "damage", "this", "turn"])
    {
        return Ok(ConditionExpr::SourcesDealtNoncombatDamageThisTurn {
            filter: Box::new(flt),
            min_damage: u16::try_from(n.max(1)).unwrap_or(1),
        });
    }
    ts.restore(cp);

    // `<subj> has another activated ability` (`Tazri`)
    if let Ok(subj) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["has", "another", "activated", "ability"])
    {
        return Ok(ConditionExpr::SubjectHasAnotherActivatedAbility(Box::new(
            subj,
        )));
    }
    ts.restore(cp);

    // `it exploited that creature` (`Silumgar Scavenger`)
    if let Ok(subj) = try_parse(ts, parse_subject_ref)
        && ts.eat_word("exploited")
        && let Ok(other) = try_parse(ts, parse_subject_ref)
    {
        return Ok(ConditionExpr::SubjectExploited(
            Box::new(subj),
            Box::new(other),
        ));
    }
    ts.restore(cp);

    // `it has blocked or been blocked since your last upkeep` (`Wiitigo`)
    if let Ok(subj) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["has", "blocked", "or", "been", "blocked"])
        && ts.eat_phrase(&["since", "your", "last", "upkeep"])
    {
        return Ok(ConditionExpr::SubjectBlockedOrBeenBlockedSinceLastUpkeep(
            Box::new(subj),
        ));
    }
    ts.restore(cp);

    // `it has <N> or more colored mana symbols in its mana cost` (`Omnath`)
    if let Ok(subj) = try_parse(ts, parse_subject_ref)
        && ts.eat_word("has")
        && let Some(n) = ts.next_number(false)
        && ts.eat_phrase(&["or", "more", "colored", "mana", "symbols"])
        && ts.eat_phrase(&["in", "its", "mana", "cost"])
    {
        return Ok(ConditionExpr::SubjectHasMinColoredManaSymbols {
            subject: Box::new(subj),
            min_count: u8::try_from(n.max(1)).unwrap_or(1),
        });
    }
    ts.restore(cp);

    // `<val> is greater than or equal to <val2>` (compositional value comparison, e.g. `LastNotedLifeTotal`)
    if let Ok(lhs) = try_parse(ts, parse_value_expr)
        && ts.eat_word("is")
        && let Some(op) = parse_inline_compare_op(ts)
        && let Ok(rhs) = try_parse(ts, parse_value_expr)
    {
        return Ok(ConditionExpr::Compare {
            lhs: Box::new(lhs),
            op,
            rhs: Box::new(rhs),
        });
    }
    ts.restore(cp);

    // `it was unattached from <flt>` (`Shuriken`)
    if ts.eat_phrase(&["it", "was", "unattached", "from"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
    {
        return Ok(ConditionExpr::SubjectUnattachedFrom(Box::new(flt)));
    }
    ts.restore(cp);

    // `<cond> or it's only the color its controller chose` (`Selective Obliteration`)
    if let Ok(lhs) = try_parse(ts, parse_condition)
        && ts.eat_word("or")
        && ts.eat_phrase(&["it's", "only", "the", "color", "its", "controller", "chose"])
    {
        return Ok(ConditionExpr::Or(
            Box::new(lhs),
            Box::new(ConditionExpr::SubjectIsOnlyControllerChosenColor(Box::new(
                SubjectRef::Anaphora(AnaphoraRef::It),
            ))),
        ));
    }
    ts.restore(cp);

    // `<subj> had <flt>` (`Wonderscape Sage`: `that land had a nonbasic land type`)
    if let Ok(subj) = try_parse(ts, parse_subject_ref)
        && ts.eat_word("had")
    {
        if ts.eat_phrase(&["a", "nonbasic", "land", "type"]) {
            let mut flt = ObjectFilter {
                any_types: CardTypeMask::LAND,
                ..Default::default()
            };
            flt.forbidden_supertypes = crate::ast::SupertypeMask::BASIC;
            return Ok(ConditionExpr::SubjectHadFilter(
                Box::new(subj),
                Box::new(flt),
            ));
        }
        if let Ok(flt) = try_parse(ts, parse_object_filter) {
            return Ok(ConditionExpr::SubjectHadFilter(
                Box::new(subj),
                Box::new(flt),
            ));
        }
    }
    ts.restore(cp);

    // `it enters as <flt>` (`Teferi's Time Twist`)
    if ts.eat_phrase(&["it", "enters", "as"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
    {
        return Ok(ConditionExpr::EntersAsFilter(Box::new(flt)));
    }
    ts.restore(cp);

    // `<subj> was attacking or blocking alone` (`Thijarian Witness`)
    if let Ok(subj) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["was", "attacking", "or", "blocking", "alone"])
    {
        return Ok(ConditionExpr::SubjectAttackingOrBlockingAlone(Box::new(
            subj,
        )));
    }
    ts.restore(cp);

    // `<subj> regenerated this turn` (`Spiny Starfish`)
    if let Ok(subj) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["regenerated", "this", "turn"])
    {
        return Ok(ConditionExpr::SubjectRegeneratedThisTurn(Box::new(subj)));
    }
    ts.restore(cp);

    // `<subj> didn't attack this turn` (`Arcum's Whistle`)
    if let Ok(subj) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["didn't", "attack", "this", "turn"])
    {
        return Ok(ConditionExpr::Not(Box::new(ConditionExpr::SubjectCheck {
            subject: Box::new(subj),
            kind: crate::v2::ir::SubjectConditionKind::AttackedThisTurn,
        })));
    }
    ts.restore(cp);

    // `<subj> and at least <N> other creatures attacked this combat` (`Kytheon`)
    if let Ok(subj) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["and", "at", "least"])
        && let Some(n) = ts.next_number(false)
        && ts.eat_phrase(&["other", "creatures", "attacked", "this", "combat"])
    {
        return Ok(ConditionExpr::SubjectAndOthersAttackedThisCombat {
            subject: Box::new(subj),
            min_others: u8::try_from(n.max(1)).unwrap_or(1),
        });
    }
    ts.restore(cp);

    // `each opponent chose <opt>` (`Prisoner's Dilemma`)
    if ts.eat_phrase(&["each", "opponent", "chose"])
        && let Some(opt_word) = ts.next_word()
    {
        return Ok(ConditionExpr::EachOpponentChoseOption(
            opt_word.to_ascii_lowercase(),
        ));
    }
    ts.restore(cp);

    // `any of <subj> have power or toughness equal to the chosen number` (`Squall`)
    if ts.eat_phrase(&["any", "of"])
        && let Ok(subjects) = try_parse(ts, parse_subject_ref)
        && ts.eat_any_word(&["have", "has"])
        && ts.eat_phrase(&["power", "or", "toughness"])
        && ts.eat_phrase(&["equal", "to", "the", "chosen", "number"])
    {
        return Ok(ConditionExpr::AnySubjectStatEqualsChosenNumber {
            subjects: Box::new(subjects),
            power: true,
            toughness: true,
        });
    }
    ts.restore(cp);

    // `at least one other <flt1> is blocking <tgt> and no <flt2> are blocking <tgt>` (`Wall of Caltrops`)
    if ts.eat_phrase(&["at", "least", "one", "other"])
        && let Ok(req) = try_parse(ts, parse_object_filter)
        && ts.eat_phrase(&["is", "blocking"])
        && let Ok(tgt) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["and", "no"])
        && let Ok(forb) = try_parse(ts, parse_object_filter)
        && ts.eat_phrase(&["are", "blocking"])
        && let Ok(tgt2) = try_parse(ts, parse_subject_ref)
        && tgt2 == tgt
    {
        return Ok(ConditionExpr::BlockingComposition {
            target: Box::new(tgt),
            required: Box::new(req),
            forbidden: Box::new(forb),
        });
    }
    ts.restore(cp);

    // `you cycled <N> or more cards this turn` (`Spellpyre Phoenix`)
    if let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_word("cycled")
        && let Some(n) = ts.next_number(false)
        && ts.eat_phrase(&["or", "more", "cards", "this", "turn"])
    {
        return Ok(ConditionExpr::PlayerCycledThisTurn {
            player,
            min_count: u16::try_from(n.max(1)).unwrap_or(1),
        });
    }
    ts.restore(cp);

    // `<player> didn't activate a loyalty ability of <flt> this turn` (`The Chain Veil`)
    if let Ok(player) = try_parse(ts, parse_player_ref)
        && player == PlayerRef::You
        && ts.eat_phrase(&["didn't", "activate", "a", "loyalty", "ability", "of"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && ((flt.any_types.0 & CardTypeMask::PLANESWALKER.0) != 0)
        && ts.eat_phrase(&["this", "turn"])
    {
        return Ok(ConditionExpr::Not(Box::new(ConditionExpr::Flag(
            ConditionFlag::ActivatedLoyaltyAbilityThisTurn,
        ))));
    }
    ts.restore(cp);

    // `you removed <N> or more loyalty counters to activate it` (`Way of the Mind Sculptor`)
    if let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_word("removed")
        && let Some(n) = ts.next_number(false)
        && ts.eat_phrase(&["or", "more", "loyalty", "counters"])
        && ts.eat_phrase(&["to", "activate", "it"])
    {
        return Ok(ConditionExpr::PlayerRemovedLoyaltyCountersToActivate {
            player,
            min_count: u16::try_from(n.max(1)).unwrap_or(1),
        });
    }
    ts.restore(cp);

    // `you rolled <V> exactly <C> times` (`Luck Bobblehead`)
    if let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_word("rolled")
        && let Some(val) = ts.next_number(false)
        && ts.eat_word("exactly")
        && let Some(cnt) = ts.next_number(false)
        && ts.eat_word("times")
    {
        return Ok(ConditionExpr::RolledExactValueCount {
            player,
            value: u8::try_from(val.max(0)).unwrap_or(0),
            exact_count: u8::try_from(cnt.max(0)).unwrap_or(0),
        });
    }
    ts.restore(cp);

    // `that player pays only <cost>` (`Winter's Chill`)
    if let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["pays", "only"])
        && let Ok(cost) = try_parse(ts, parse_cost_atom)
    {
        return Ok(ConditionExpr::PlayerPaidOnlyCost {
            player,
            cost: Box::new(cost),
        });
    }
    ts.restore(cp);

    // `that library contains exactly the chosen number of cards with the chosen name` (`Mindblaze`)
    if ts.eat_phrase(&["that", "library", "contains", "exactly"])
        && ts.eat_phrase(&["the", "chosen", "number", "of"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
    {
        return Ok(ConditionExpr::LibraryContainsExactChosenCount {
            player: PlayerRef::ThatPlayer,
            filter: Box::new(flt),
        });
    }
    ts.restore(cp);

    // `that opponent reveals exactly the chosen number of cards of the chosen color` (`Scrying Glass`)
    if let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["reveals", "exactly", "the", "chosen", "number", "of"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
    {
        return Ok(ConditionExpr::RevealedExactChosenCount {
            player,
            filter: Box::new(flt),
        });
    }
    ts.restore(cp);

    // `<spell>'s mana cost or <ability>'s activation cost contains {X}` (`Unbound Flourishing`)
    if let Ok(spell_subj) = try_parse(ts, parse_subject_ref)
        && !matches!(spell_subj, SubjectRef::Player(_))
        && ts.eat_phrase(&["'s", "mana", "cost", "or"])
        && let Ok(ab_subj) = try_parse(ts, parse_subject_ref)
        && !matches!(ab_subj, SubjectRef::Player(_))
        && ts.eat_phrase(&["'s", "activation", "cost", "contains"])
        && let Some(mc) = ts.eat_mana_cost()
        && mc.symbols == [ManaSymbol::VariableX]
    {
        return Ok(ConditionExpr::Flag(ConditionFlag::SpellOrAbilityHasXInCost));
    }
    ts.restore(cp);

    // `you can't choose/sacrifice <subj> [this way]` (`Territorial Hellkite`, `Xathrid Demon`)
    if ts.eat_phrase(&["you", "can't"]) {
        let sacrifice_opt = if ts.eat_word("sacrifice") {
            Some(true)
        } else if ts.eat_word("choose") {
            Some(false)
        } else {
            None
        };
        if let Some(sacrifice) = sacrifice_opt
            && let Ok(subj) = try_parse(ts, parse_subject_ref)
            && !matches!(subj, SubjectRef::SelfObject)
        {
            let _ = ts.eat_phrase(&["this", "way"]);
            return Ok(ConditionExpr::CantPerformAction {
                player: PlayerRef::You,
                sacrifice,
                subject: Box::new(subj),
            });
        }
    }
    ts.restore(cp);

    // `the chosen card is cast as a spell` (`Word of Command`)
    if ts.eat_phrase(&["the", "chosen", "card", "is", "cast"])
        && ts.eat_phrase(&["as", "a", "spell"])
    {
        return Ok(ConditionExpr::SubjectCheck {
            subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::ThatCard)),
            kind: SubjectConditionKind::WasCast,
        });
    }
    ts.restore(cp);

    // `you don't reveal it` (`Omnath, Locus of All`)
    if ts.eat_phrase(&["you", "don't", "reveal", "it"]) {
        return Ok(ConditionExpr::Not(Box::new(ConditionExpr::EventCheck(
            crate::v2::ir::EventCheckKind::PriorObjectEvent(PriorActionKind::RevealedThisWay),
        ))));
    }
    ts.restore(cp);

    // `each of <subj> could (be blocked by | block) <all_creatures> that the other is (blocked by | blocking)` (`General Jarkeld`, `Sorrow's Path`)
    if ts.eat_phrase(&["each", "of"])
        && let Ok(subject) = try_parse(ts, parse_subject_ref)
        && ts.eat_word("could")
    {
        if ts.eat_phrase(&["be", "blocked", "by"])
            && let Ok(all_c) = try_parse(ts, parse_subject_ref)
            && !matches!(all_c, SubjectRef::Player(_))
            && ts.eat_phrase(&["that", "the", "other", "is", "blocked", "by"])
        {
            return Ok(ConditionExpr::EachCouldExchangeBlockers {
                subject: Box::new(subject),
                as_attackers: true,
            });
        }
        if ts.eat_word("block")
            && let Ok(all_c) = try_parse(ts, parse_subject_ref)
            && !matches!(all_c, SubjectRef::Player(_))
            && ts.eat_phrase(&["that", "the", "other", "is", "blocking"])
        {
            return Ok(ConditionExpr::EachCouldExchangeBlockers {
                subject: Box::new(subject),
                as_attackers: false,
            });
        }
    }
    ts.restore(cp);

    // `it's a/an [name|art|ability|power and toughness] sticker`
    if ts.eat_word("it's") && ts.eat_any_word(&["a", "an"]) {
        let kind = parse_optional_sticker_kind(ts);
        if ts.eat_word("sticker") {
            return Ok(ConditionExpr::SubjectMatches {
                subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::It)),
                filter: Box::new(ObjectFilter {
                    predicates: vec![crate::v2::ir::FilterPredicate::WithSticker {
                        kind,
                        min_letters: None,
                        max_letters: None,
                        starts_with_chosen_letter: false,
                        max_ticket_cost: None,
                    }],
                    ..Default::default()
                }),
            });
        }
    }
    ts.restore(cp);

    Err(ts.err("not an exotic condition"))
}

/// Parse Stage 4C leading sentences (delayed triggers, `The next time`, `For each`, time/combat/exotic frames).
pub(super) fn parse_exotic_leading_sentence(ts: &mut TokenStream<'_>) -> PResult<Vec<Effect>> {
    // 1. `If it doesn't have "<ability>," it gains that ability` (`Musician`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["if", "it", "doesn't", "have"])
            && let Some(quoted) = ts.next_quoted()
            && ts.eat_phrase(&["it", "gains", "that", "ability"])
            && ts.is_eof()
        {
            let compiled = compile_quoted_permanent(ts, quoted)?;
            return Ok(vec![Effect::BranchCondition {
                condition: ConditionExpr::Not(Box::new(ConditionExpr::SubjectCheck {
                    subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::It)),
                    kind: SubjectConditionKind::HasAbilityText(Box::new(compiled.clone())),
                })),
                then_body: vec![mutate_obj(
                    SubjectRef::Anaphora(AnaphoraRef::It),
                    ObjectMutation::GrantAbility(Box::new(compiled)),
                    Duration::Permanent,
                )],
                else_body: Vec::new(),
            }]);
        }
        ts.restore(cp);
    }

    // 1b. `If the total is exactly <N>, claim the prize Shuffle <rest>` (`Push Your Luck` — Scryfall missing period)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["if", "the", "total", "is", "exactly"])
            && let Some(n) = ts.next_number(false).and_then(|v| u32::try_from(v).ok())
            && ts.eat_comma()
            && ts.eat_phrase(&["claim", "the", "prize"])
            && ts
                .peek_word()
                .is_some_and(|w| w.eq_ignore_ascii_case("shuffle"))
            && let Ok(rest_effs) = try_parse(ts, |s| super::parse_sentence_top(s))
            && ts.is_eof()
        {
            let mut out = vec![Effect::BranchCondition {
                condition: ConditionExpr::RevealedTotalManaValue {
                    cmp: crate::ast::CompareOp::Eq,
                    value: n,
                },
                then_body: vec![Effect::MutatePlayer {
                    player: PlayerRef::You,
                    mutation: PlayerMutation::Action(
                        crate::v2::ir::PlayerActionKind::ClaimAttractionPrize,
                    ),
                    duration: Duration::Instant,
                }],
                else_body: Vec::new(),
            }];
            out.extend(rest_effs);
            return Ok(out);
        }
        ts.restore(cp);
    }

    // 1b2. `If you do, claim the prize Then <rest>` (`Scavenger Hunt` — Scryfall missing period)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["if", "you", "do"])
            && ts.eat_comma()
            && ts.eat_phrase(&["claim", "the", "prize"])
            && ts.eat_word("then")
            && let Ok(rest_effs) = try_parse(ts, |s| super::parse_sentence_top(s))
            && ts.is_eof()
        {
            let mut out = vec![Effect::IfPrevious {
                succeeded: true,
                body: vec![Effect::MutatePlayer {
                    player: PlayerRef::You,
                    mutation: PlayerMutation::Action(
                        crate::v2::ir::PlayerActionKind::ClaimAttractionPrize,
                    ),
                    duration: Duration::Instant,
                }],
            }];
            out.extend(rest_effs);
            return Ok(out);
        }
        ts.restore(cp);
    }

    // 1c. `~ deals to <player> an amount of damage equal to that creature's casting cost` (`Call from the Grave`)
    {
        let cp = ts.checkpoint();
        if ts.eat_tilde()
            && ts.eat_phrase(&["deals", "to"])
            && let Ok(player) = try_parse(ts, parse_player_ref)
            && ts.eat_phrase(&["an", "amount", "of", "damage", "equal", "to"])
            && ts
                .peek_word()
                .is_some_and(|w| w.eq_ignore_ascii_case("that"))
            && {
                ts.next_word();
                ts.eat_word("creature's")
            }
            && ts.eat_phrase(&["casting", "cost"])
            && ts.is_eof()
        {
            return Ok(vec![Effect::DealDamage {
                source: SubjectRef::SelfObject,
                target: SubjectRef::Player(player),
                amount: ValueExpr::ObjectStat {
                    subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::ThatCreature)),
                    stat: StatKind::ManaValue,
                },
                divided_by: None,
            }]);
        }
        ts.restore(cp);
    }

    // 2. Stage 4C Delayed Triggers inside effects (`When` / `Whenever`)
    if let Some(effs) = try_parse_exotic_delayed_trigger(ts) {
        return Ok(effs);
    }

    // 3. `The next time ...` inline replacements (`Bamboozling Beeble`, `Squid Fire Knight`, `Soulfire Grand Master`, `Aladdin's Lamp`, `Mangara's Tome`)
    if let Some(effs) = try_parse_the_next_time_sentence(ts) {
        return Ok(effs);
    }

    // 4. Stage 4C `For each ...` effect loops
    if let Some(effs) = try_parse_exotic_for_each(ts) {
        return Ok(effs);
    }

    // 5. Stage 4C inline `If ...` replacements (that don't route through `replacement.rs`)
    if let Some(effs) = try_parse_exotic_if_replacement(ts) {
        return Ok(effs);
    }

    // 6. Time / Duration / Special Prefixes
    // 6a. `any time <player> could activate a mana ability, <player> may pay <N> life [dur]`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["any", "time"])
            && let Ok(actor) = try_parse(ts, parse_player_ref)
            && ts.eat_phrase(&["could", "activate", "a", "mana", "ability"])
            && ts.eat_comma()
            && let Ok(payer) = try_parse(ts, parse_player_ref)
            && payer == actor
            && ts.eat_phrase(&["may", "pay"])
            && let Some(n) = ts.next_number(false)
            && ts.eat_word("life")
        {
            let duration = parse_trailing_duration(ts).unwrap_or(Duration::Instant);
            if ts.is_eof() {
                return Ok(vec![mutate_player(
                    actor,
                    PlayerMutation::PayLifeAnyTimeAsManaAbility {
                        life: u16::try_from(n.max(0)).unwrap_or(1),
                        add: ManaCost::default(),
                    },
                    duration,
                )]);
            }
        }
        ts.restore(cp);
    }

    // 6b. `During any turn <cond>, <body>` (`Goblin Researcher`, `Summon: Brynhildr`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["during", "any", "turn"]) {
            let cond_cp = ts.checkpoint();
            let mut cond_opt = if ts.eat_phrase(&["you", "attacked", "with"])
                && let Ok(subj) = try_parse(ts, parse_subject_ref)
            {
                Some(ConditionExpr::SubjectCheck {
                    subject: Box::new(subj),
                    kind: SubjectConditionKind::AttackedThisTurn,
                })
            } else {
                ts.restore(cond_cp);
                None
            };
            if cond_opt.is_none() {
                if ts.eat_phrase(&["you", "put"])
                    && ts.eat_any_word(&["a", "an"])
                    && let Ok(kind) = try_parse(ts, parse_counter_kind)
                    && ts.eat_any_word(&["counter", "counters"])
                    && ts.eat_word("on")
                    && let Ok(subj) = try_parse(ts, parse_subject_ref)
                {
                    cond_opt = Some(ConditionExpr::CounterPutOnPermanentThisTurn {
                        kind,
                        subject: Box::new(subj),
                    });
                } else {
                    ts.restore(cond_cp);
                }
            }
            if cond_opt.is_none() {
                cond_opt = try_parse(ts, parse_condition).ok();
            }
            if let Some(cond) = cond_opt
                && ts.eat_comma()
                && let Ok(body) = try_parse(ts, parse_sentence_top)
                && !body.is_empty()
                && ts.is_eof()
            {
                return Ok(vec![Effect::ScopedDuration {
                    duration: Duration::DuringAnyTurnWhenCondition(Box::new(cond)),
                    body,
                }]);
            }
        }
        ts.restore(cp);
    }

    // 6c. `rather than pay (~'s | this spell's) mana cost, you may have <player> gain <N> life` (`Invigorate`, `Reverent Silence`, `Skyshroud Cutter`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["rather", "than", "pay"])
            && ((ts.eat_tilde() && ts.eat_phrase(&["'s", "mana", "cost"]))
                || ts.eat_phrase(&["this", "spell's", "mana", "cost"]))
            && ts.eat_comma()
            && ts.eat_phrase(&["you", "may", "have"])
            && let Ok(player) = try_parse(ts, parse_player_ref)
            && ts.eat_word("gain")
            && let Ok(amount) = try_parse(ts, parse_value_expr)
            && ts.eat_word("life")
            && ts.is_eof()
        {
            return Ok(vec![apply_continuous(
                StaticAbility::ZoneCastPermission {
                    player: PlayerRef::You,
                    filter: None,
                    subject: Some(SubjectRef::SelfObject),
                    zone: None,
                    mode: crate::v2::ir::CastPermissionMode::AlternativeCost(vec![
                        Cost::HavePlayerGainLife { player, amount },
                    ]),
                    condition: None,
                },
                Duration::Instant,
            )]);
        }
        ts.restore(cp);
    }

    // 6d. `Triple <subj>'s power [and toughness] [dur]` (`Tifa's Limit Break`)
    {
        let cp = ts.checkpoint();
        if ts.eat_word("triple")
            && let Some((subj, power, toughness)) = try_parse_possessive_pt_subject(ts)
        {
            let dur = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
            if ts.is_eof() {
                return Ok(vec![mutate_obj(
                    subj,
                    ObjectMutation::TripleStat { power, toughness },
                    dur,
                )]);
            }
        }
        ts.restore(cp);
    }

    // 6e. `Each one [then] blocks <all_creatures> the other was blocking`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["each", "one"])
            && {
                let _ = ts.eat_word("then");
                ts.eat_any_word(&["blocks", "block"])
            }
            && let Ok(all_c) = try_parse(ts, parse_subject_ref)
            && !matches!(all_c, SubjectRef::Player(_))
            && ts.eat_phrase(&["the", "other", "was", "blocking"])
            && ts.is_eof()
        {
            return Ok(vec![mutate_obj(
                SubjectRef::Anaphora(AnaphoraRef::ThoseCreatures),
                ObjectMutation::BlockCreaturesOtherWasBlocking {
                    creatures: Box::new(all_c),
                },
                Duration::UntilEndOfCombat,
            )]);
        }
        ts.restore(cp);
    }

    // 6f. `<blk_subj> that's blocking exactly one of <atk_subj> stops blocking it and is blocking <other_subj>` (`General Jarkeld`)
    {
        let cp = ts.checkpoint();
        if let Ok(blk) = try_parse(ts, parse_subject_ref)
            && ts.eat_phrase(&["that's", "blocking", "exactly", "one", "of"])
            && let Ok(atk) = try_parse(ts, parse_subject_ref)
            && !matches!(atk, SubjectRef::Player(_))
            && ts.eat_phrase(&["stops", "blocking", "it", "and", "is", "blocking"])
            && let Ok(other) = try_parse(ts, parse_subject_ref)
            && !matches!(other, SubjectRef::Player(_))
            && ts.is_eof()
        {
            return Ok(vec![mutate_obj(
                blk,
                ObjectMutation::StopBlockingAndBlockOther {
                    old: Some(Box::new(atk)),
                    new_target: Box::new(other),
                },
                Duration::UntilEndOfCombat,
            )]);
        }
        ts.restore(cp);
    }

    // 6g. Blocker-pile sentences (`instead of declaring blockers, ...`, `Creatures ... may likewise be put into additional piles`,
    //     `Assign each pile ...`, `Each creature in a pile that can block the creature that pile is assigned to does so`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["instead", "of", "declaring", "blockers"])
            && ts.eat_comma()
            && let Ok(def_player) = try_parse(ts, parse_player_ref)
            && ts.eat_any_word(&["chooses", "choose"])
        {
            let _ = ts.eat_phrase(&["any", "number", "of"]);
            if let Ok(flt) = try_parse(ts, parse_object_filter)
                && !flt.is_empty()
                && ts.eat_phrase(&["and", "divides"])
                && matches!(
                    try_parse(ts, parse_subject_ref),
                    Ok(SubjectRef::Anaphora(AnaphoraRef::Them))
                )
                && ts.eat_phrase(&["into", "a", "number", "of", "piles", "equal", "to"])
                && let Ok(pile_cnt) = try_parse(ts, parse_value_expr)
                && matches!(pile_cnt, ValueExpr::Count(_))
                && ts.eat_phrase(&["for", "whom"])
                && let Ok(who_p) = try_parse(ts, parse_player_ref)
                && matches!(who_p, PlayerRef::ThatPlayer | PlayerRef::You)
                && ts.eat_phrase(&["is", "the", "defending", "player"])
                && ts.is_eof()
            {
                return Ok(vec![Effect::DivideBlockersStep {
                    player: def_player,
                    step: BlockerPileStep::DivideCreaturesIntoPiles {
                        filter: Box::new(flt),
                        pile_count: pile_cnt,
                    },
                    duration: Duration::UntilEndOfCombat,
                }]);
            }
        }
        ts.restore(cp);
        if ts.eat_phrase(&["assign", "each", "pile", "to"])
            && ts.eat_phrase(&["a", "different", "one", "of"])
            && let Ok(atk_subj) = try_parse(ts, parse_subject_ref)
            && (matches!(
                &atk_subj,
                SubjectRef::Group(f) | SubjectRef::All(f) | SubjectRef::Each(f)
                    if f.flags.contains(crate::v2::ir::FilterFlags::AT_RANDOM)
            ) || ts.eat_phrase(&["at", "random"]))
            && ts.is_eof()
        {
            return Ok(vec![Effect::DivideBlockersStep {
                player: PlayerRef::EachDefendingPlayer,
                step: BlockerPileStep::AssignPilesAtRandom {
                    attackers: Box::new(atk_subj),
                },
                duration: Duration::UntilEndOfCombat,
            }]);
        }
        ts.restore(cp);
        if let Ok(blk_subj) = try_parse(ts, parse_subject_ref)
            && !matches!(blk_subj, SubjectRef::Player(_))
        {
            let tail_cp = ts.checkpoint();
            let rel_ok = if ts.eat_phrase(&["that", "can", "block", "additional"]) {
                matches!(
                    try_parse(ts, parse_object_filter),
                    Ok(add_flt) if (add_flt.any_types.0 & CardTypeMask::CREATURE.0) != 0
                )
            } else {
                true
            };
            if rel_ok
                && ts.eat_phrase(&[
                    "may",
                    "likewise",
                    "be",
                    "put",
                    "into",
                    "additional",
                    "piles",
                ])
                && ts.is_eof()
            {
                return Ok(vec![Effect::DivideBlockersStep {
                    player: PlayerRef::EachDefendingPlayer,
                    step: BlockerPileStep::AdditionalPilesForMultiBlockers {
                        subject: Box::new(blk_subj),
                    },
                    duration: Duration::UntilEndOfCombat,
                }]);
            }
            ts.restore(tail_cp);
            if ts.eat_phrase(&["in", "a", "pile", "that", "can", "block"])
                && let Ok(tgt) = try_parse(ts, parse_subject_ref)
                && !matches!(tgt, SubjectRef::Player(_))
                && ts.eat_phrase(&["that", "pile", "is", "assigned", "to", "does", "so"])
                && ts.is_eof()
            {
                return Ok(vec![Effect::DivideBlockersStep {
                    player: PlayerRef::EachDefendingPlayer,
                    step: BlockerPileStep::BlockAssignedCreature {
                        subject: Box::new(blk_subj),
                    },
                    duration: Duration::UntilEndOfCombat,
                }]);
            }
        }
        ts.restore(cp);
    }

    // 6h. `one of their piles is chosen by one of their opponents of their choice`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["one", "of", "their", "piles", "is", "chosen", "by"])
            && ts.eat_phrase(&["one", "of"])
        {
            let opp_opt = if ts.eat_any_phrase(&[&["their", "opponents"], &["your", "opponents"]]) {
                Some(PlayerRef::AnyOpponent)
            } else {
                try_parse(ts, parse_player_ref).ok()
            };
            if let Some(opp) = opp_opt
                && ts.eat_phrase(&["of", "their", "choice"])
                && ts.is_eof()
            {
                return Ok(vec![simple_zone_op(
                    opp,
                    ZoneOpKind::ChoosePile,
                    SubjectRef::Anaphora(AnaphoraRef::OnePile),
                    Vec::new(),
                    None,
                )]);
            }
        }
        ts.restore(cp);
    }

    // 6i. `you may have <subj>'s base power become equal to <StickerStatTotal> and its base toughness become equal to <StickerStatTotal> [dur]`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["you", "may", "have"])
            && let Ok(subj) = try_parse(ts, parse_subject_ref)
            && ts.eat_phrase(&["'s", "base", "power", "become", "equal", "to"])
            && let Ok(pow_val @ ValueExpr::StickerStatTotal { .. }) =
                try_parse(ts, parse_value_expr)
            && ts.eat_phrase(&["and", "its", "base", "toughness", "become", "equal", "to"])
            && let Ok(tgh_val @ ValueExpr::StickerStatTotal { .. }) =
                try_parse(ts, parse_value_expr)
        {
            let dur = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
            if ts.is_eof() {
                return Ok(vec![Effect::Optional {
                    actor: PlayerRef::You,
                    body: vec![mutate_obj(
                        subj,
                        ObjectMutation::SetBasePTFromStickers {
                            power: Box::new(pow_val),
                            toughness: Box::new(tgh_val),
                        },
                        dur,
                    )],
                }]);
            }
        }
        ts.restore(cp);
    }

    // 6j. `you may have any number of them phase out` (`Change of Plans`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["you", "may", "have", "any", "number", "of", "them"])
            && ts.eat_phrase(&["phase", "out"])
            && ts.is_eof()
        {
            return Ok(vec![Effect::Optional {
                actor: PlayerRef::You,
                body: vec![mutate_obj(
                    SubjectRef::Counted {
                        filter: Box::new(ObjectFilter {
                            predicates: vec![crate::v2::ir::FilterPredicate::AmongPriorCards],
                            ..Default::default()
                        }),
                        count: CountSpec {
                            count: ValueExpr::Const(0),
                            up_to: false,
                            any_number: true,
                        },
                    },
                    ObjectMutation::StateAction(ObjectStateAction::PhaseOut),
                    Duration::Instant,
                )],
            }]);
        }
        ts.restore(cp);
    }

    // 6k. `you may choose to have <subj_clause>` (`Gaze of Pain`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["you", "may", "choose", "to", "have"])
            && let Ok(body) = try_parse(ts, super::subject_verbs::parse_subject_verb_frame)
            && ts.is_eof()
        {
            return Ok(vec![Effect::Optional {
                actor: PlayerRef::You,
                body,
            }]);
        }
        ts.restore(cp);
    }

    // 6l. `<player> may choose that for each 1 damage that would be dealt to <tgt> <dur>, you remove <kind> counter from <subj> instead` (`Soul Echo`)
    {
        let cp = ts.checkpoint();
        if let Ok(chooser) = try_parse(ts, parse_player_ref)
            && ts.eat_phrase(&["may", "choose", "that", "for", "each"])
            && ts.next_number(false) == Some(1)
            && ts.eat_phrase(&["damage", "that", "would", "be", "dealt", "to"])
            && let Ok(target) = try_parse(ts, parse_subject_ref)
        {
            let dur = parse_trailing_duration(ts).unwrap_or(Duration::UntilYourNextUpkeep);
            if ts.eat_comma()
                && ts.eat_phrase(&["you", "remove"])
                && ts.eat_any_word(&["a", "an"])
                && let Ok(counter) = try_parse(ts, parse_counter_kind)
                && ts.eat_any_word(&["counter", "counters"])
                && ts.eat_word("from")
                && let Ok(src) = try_parse(ts, parse_subject_ref)
                && matches!(src, SubjectRef::SelfObject | SubjectRef::Anaphora(_))
                && ts.eat_word("instead")
                && ts.is_eof()
            {
                return Ok(vec![Effect::Optional {
                    actor: chooser,
                    body: vec![apply_replacement(
                        Replacement::OneDamageRemoveCounterInstead {
                            target,
                            counter,
                            prevent: false,
                        },
                        dur,
                    )],
                }]);
            }
        }
        ts.restore(cp);
    }

    // 6m. `Each opponent gains control of the permanent for which they were chosen` (`Dack Fayden`)
    {
        let cp = ts.checkpoint();
        if let Ok(player) = try_parse(ts, parse_player_ref)
            && ts.eat_any_phrase(&[
                &["gains", "control", "of", "the", "permanent"],
                &["gain", "control", "of", "the", "permanent"],
            ])
            && ts.eat_phrase(&["for", "which", "they", "were", "chosen"])
            && ts.is_eof()
        {
            return Ok(vec![Effect::GainControlOfChosenPermanent { player }]);
        }
        ts.restore(cp);
    }

    // 6n. `Each player chooses a creature controlled by the next player in that direction` (`Order of Succession`)
    {
        let cp = ts.checkpoint();
        if let Ok(player) = try_parse(ts, parse_player_ref)
            && ts.eat_any_word(&["chooses", "choose"])
            && let Ok(mut flt) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["controlled", "by", "the", "next", "player"])
            && ts.eat_phrase(&["in", "that", "direction"])
            && ts.is_eof()
        {
            flt.predicates
                .push(crate::v2::ir::FilterPredicate::ControlledByPlayerRef(
                    PlayerRef::NextPlayerInChosenDirection,
                ));
            return Ok(vec![mutate_player(
                player,
                PlayerMutation::ChooseOpponentControlsPermanentRotate(Box::new(flt)),
                Duration::Instant,
            )]);
        }
        ts.restore(cp);
    }

    // 6o. `separate <flt> into two piles and <player> chooses one` (`Stand or Fall`)
    {
        let cp = ts.checkpoint();
        if ts.eat_word("separate")
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["into", "two", "piles", "and"])
            && let Ok(chooser) = try_parse(ts, parse_player_ref)
            && ts.eat_phrase(&["chooses", "one"])
            && ts.is_eof()
        {
            return Ok(vec![mutate_player(
                chooser,
                PlayerMutation::ChooseOneOfTwoPiles {
                    filter: Box::new(flt),
                    only_chosen_can_block: false,
                },
                Duration::Instant,
            )]);
        }
        ts.restore(cp);
    }

    // 6p. `put the top card of the exiled pile into <dest_zone>` (`Mangara's Tome`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["put", "the", "top", "card", "of"])
            && ts.eat_phrase(&["the", "exiled", "pile", "into"])
            && let Ok(dest) = try_parse(ts, parse_zone_ref)
            && ts.is_eof()
        {
            return Ok(vec![super::move_zone_op(
                PlayerRef::You,
                SubjectRef::Anaphora(AnaphoraRef::TheExiledCard),
                vec![crate::v2::ir::ZoneRef {
                    zone: ZoneKind::Exile,
                    owner: crate::v2::ir::ZoneOwner::You,
                }],
                simple_zone_dest(dest.zone, dest.owner),
                crate::v2::ir::EntryModifiers::default(),
                None,
            )]);
        }
        ts.restore(cp);
    }

    // 6q. `Tap <subj> as it phases in this way` (`Oubliette`)
    {
        let cp = ts.checkpoint();
        if ts.eat_word("tap")
            && let Ok(subj) = try_parse(ts, parse_subject_ref)
            && ts.eat_phrase(&["as", "it", "phases", "in", "this", "way"])
            && ts.is_eof()
        {
            return Ok(vec![Effect::DelayedTrigger {
                trigger: DelayedTriggerKind::Event(TriggerSpec {
                    events: vec![TriggerEvent::SubjectState {
                        subject: subj.clone(),
                        event: crate::v2::ir::SubjectTriggerKind::PhasesIn,
                    }],
                    intervening_if: None,
                    trigger_time_cond: None,
                }),
                body: vec![mutate_obj(subj, ObjectMutation::Tap, Duration::Instant)],
            }]);
        }
        ts.restore(cp);
    }

    // 6r. `you may attach to it any number of <flt1> and you may put onto the battlefield attached to it any number of <flt2> from <zones>` (`Bruna`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["you", "may", "attach", "to"])
            && let Ok(target) = try_parse(ts, parse_subject_ref)
            && ts.eat_phrase(&["any", "number", "of"])
            && let Ok(bf_flt) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["and", "you", "may", "put"])
            && ts.eat_phrase(&["onto", "the", "battlefield", "attached", "to"])
            && let Ok(tgt2) = try_parse(ts, parse_subject_ref)
            && tgt2 == target
            && ts.eat_phrase(&["any", "number", "of"])
            && let Ok(mut zone_flt) = try_parse(ts, parse_object_filter)
        {
            if ts.eat_phrase(&["that", "could", "enchant", "it"]) {
                zone_flt
                    .predicates
                    .push(crate::v2::ir::FilterPredicate::CanBeEnchantedBy(Box::new(
                        target.clone(),
                    )));
            }
            if let Ok(from_zones) = try_parse(ts, super::parse_from_zone_list)
                && !from_zones.is_empty()
                && ts.is_eof()
            {
                return Ok(vec![Effect::Optional {
                    actor: PlayerRef::You,
                    body: vec![Effect::PutAndAttachMany {
                        actor: PlayerRef::You,
                        target,
                        from_battlefield: bf_flt,
                        from_zones,
                        zone_filter: zone_flt,
                    }],
                }]);
            }
        }
        ts.restore(cp);
    }

    // 6s. `attacking doesn't cause creatures you control to tap this combat [if <cond>]` (`Johan`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["attacking", "doesn't", "cause", "creatures"])
            && ts.eat_phrase(&["you", "control", "to", "tap"])
        {
            let dur = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfCombat);
            let condition = if ts.eat_word("if") {
                try_parse(ts, parse_condition).ok()
            } else {
                None
            };
            if ts.is_eof() {
                return Ok(vec![apply_continuous(
                    StaticAbility::AttackingDoesntTapCreatures { condition },
                    dur,
                )]);
            }
        }
        ts.restore(cp);
    }

    // 6t. Standalone modal creature descriptor `<P>/<T> <Subtypes> [with <kws>]` (`Wild Shape`)
    {
        let cp = ts.checkpoint();
        if let Some(base_pt) = ts.next_base_pt() {
            let (add_types, _, subtypes) = eat_type_color_subtype_run(ts, false, false, false);
            let keywords = if ts.eat_word("with") {
                try_parse(ts, parse_keyword_list)
                    .map(|(k, _)| k)
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            if (!subtypes.is_empty() || !add_types.is_empty()) && ts.is_eof() {
                return Ok(vec![mutate_obj(
                    SubjectRef::Anaphora(AnaphoraRef::It),
                    ObjectMutation::BecomeCreatureTypes {
                        subtypes,
                        add_types,
                        keep_existing_types: false,
                        base_pt: Some(base_pt),
                        keywords,
                    },
                    Duration::UntilEndOfTurn,
                )]);
            }
        }
        ts.restore(cp);
    }

    Err(ts.err("not an exotic leading sentence"))
}

fn try_parse_possessive_pt_subject(ts: &mut TokenStream<'_>) -> Option<(SubjectRef, bool, bool)> {
    use crate::v2::lexer::Token;
    let cp = ts.checkpoint();
    // Try direct `<subj> 's power [and toughness]`
    if let Ok(subj) = try_parse(ts, parse_subject_ref)
        && ts.eat_word("'s")
    {
        if ts.eat_phrase(&["power", "and", "toughness"]) {
            return Some((subj, true, true));
        }
        if ts.eat_word("power") {
            return Some((subj, true, false));
        }
        if ts.eat_word("toughness") {
            return Some((subj, false, true));
        }
    }
    ts.restore(cp);
    // Try fused `<subj_word>'s power [and toughness]` (e.g. `target creature's power and toughness`)
    let start_idx = ts.pos;
    for offset in 0..8 {
        let tok = ts.tokens.get(start_idx + offset)?;
        if let TokenKind::Word(w) = tok.kind
            && let Some(stem) = w.strip_suffix("'s").or_else(|| w.strip_suffix("\u{2019}s"))
            && !stem.is_empty()
        {
            let mut synth: Vec<Token<'_>> = ts.tokens[start_idx..=start_idx + offset].to_vec();
            if let Some(last) = synth.last_mut() {
                last.kind = TokenKind::Word(stem);
            }
            let mut sub_ts = TokenStream::new(ts.source, &synth, ts.vocab, ts.stage);
            if let Ok(subj) = parse_subject_ref(&mut sub_ts)
                && sub_ts.is_eof()
            {
                for _ in 0..=offset {
                    ts.next_tok();
                }
                if ts.eat_phrase(&["power", "and", "toughness"]) {
                    return Some((subj, true, true));
                }
                if ts.eat_word("power") {
                    return Some((subj, true, false));
                }
                if ts.eat_word("toughness") {
                    return Some((subj, false, true));
                }
                ts.restore(cp);
                continue;
            }
        }
    }
    ts.restore(cp);
    None
}

fn try_parse_exotic_delayed_trigger(ts: &mut TokenStream<'_>) -> Option<Vec<Effect>> {
    let cp = ts.checkpoint();
    if !ts
        .peek_word()
        .is_some_and(|w| w.eq_ignore_ascii_case("when") || w.eq_ignore_ascii_case("whenever"))
    {
        return None;
    }

    // `When <flt> is put onto the battlefield this way, <body>` (`Vivien's Invocation`)
    if ts.eat_any_word(&["when", "whenever"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && !flt.is_empty()
        && ts.eat_phrase(&["is", "put", "onto", "the", "battlefield", "this", "way"])
        && ts.eat_comma()
        && let Ok(body) = try_parse(ts, parse_sentence_top)
        && !body.is_empty()
        && ts.is_eof()
    {
        return Some(vec![Effect::DelayedTrigger {
            trigger: DelayedTriggerKind::Event(TriggerSpec {
                events: vec![TriggerEvent::ObjectPutIntoZoneThisWay {
                    subject: SubjectRef::Group(Box::new(flt)),
                    dest: ZoneKind::Battlefield,
                }],
                intervening_if: None,
                trigger_time_cond: None,
            }),
            body,
        }]);
    }
    ts.restore(cp);

    // `When [one or more] <flt> is/are exiled this way, <body>` (CR 603.12 reflexive trigger, e.g. `Agatha's Soul Cauldron`, `Augusta, Order Returned`)
    if ts.eat_word("when") {
        let _ = ts.eat_phrase(&["one", "or", "more"]);
        if let Ok(flt) = try_parse(ts, parse_object_filter)
            && !flt.is_empty()
            && (ts.eat_phrase(&["is", "exiled", "this", "way"])
                || ts.eat_phrase(&["are", "exiled", "this", "way"]))
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
            && !body.is_empty()
            && ts.is_eof()
        {
            return Some(vec![Effect::DelayedTrigger {
                trigger: DelayedTriggerKind::Event(TriggerSpec {
                    events: vec![TriggerEvent::ObjectPutIntoZoneThisWay {
                        subject: SubjectRef::Group(Box::new(flt)),
                        dest: ZoneKind::Exile,
                    }],
                    intervening_if: None,
                    trigger_time_cond: None,
                }),
                body,
            }]);
        }
    }
    ts.restore(cp);

    // `When it's put into a graveyard this turn, <body>` (`Melira, the Living Cure`)
    if ts.eat_any_word(&["when", "whenever"])
        && ts.eat_phrase(&["it's", "put", "into", "a", "graveyard", "this", "turn"])
        && ts.eat_comma()
        && let Ok(body) = try_parse(ts, parse_sentence_top)
        && !body.is_empty()
        && ts.is_eof()
    {
        return Some(vec![Effect::DelayedTrigger {
            trigger: DelayedTriggerKind::Event(TriggerSpec {
                events: vec![TriggerEvent::ZoneChange {
                    from: Some(ZoneKind::Battlefield),
                    exclude_from: None,
                    to: Some(ZoneKind::Graveyard),
                    subject: SubjectRef::Anaphora(AnaphoraRef::It),
                    by_controller_spell_or_ability: false,
                    entered_tapped: None,
                }],
                intervening_if: None,
                trigger_time_cond: None,
            }),
            body,
        }]);
    }
    ts.restore(cp);

    // `When the targeted creature leaves the battlefield this turn, <body>` (`Acidic Dagger`)
    if ts.eat_any_word(&["when", "whenever"])
        && ts.eat_phrase(&[
            "the",
            "targeted",
            "creature",
            "leaves",
            "the",
            "battlefield",
        ])
        && ts.eat_phrase(&["this", "turn"])
        && ts.eat_comma()
        && let Ok(body) = try_parse(ts, parse_sentence_top)
        && !body.is_empty()
        && ts.is_eof()
    {
        return Some(vec![Effect::ScopedDuration {
            duration: Duration::UntilEndOfTurn,
            body: vec![Effect::DelayedTrigger {
                trigger: DelayedTriggerKind::Event(TriggerSpec {
                    events: vec![TriggerEvent::ZoneChange {
                        from: Some(ZoneKind::Battlefield),
                        exclude_from: None,
                        to: None,
                        subject: SubjectRef::Anaphora(AnaphoraRef::ThatCreature),
                        by_controller_spell_or_ability: false,
                        entered_tapped: None,
                    }],
                    intervening_if: None,
                    trigger_time_cond: None,
                }),
                body,
            }],
        }]);
    }
    ts.restore(cp);

    // `When one or more Equipment become attached to <subj> this way, <body>` (`Thorin`)
    if ts.eat_any_word(&["when", "whenever"])
        && ts.eat_phrase(&["one", "or", "more", "equipment"])
        && ts.eat_phrase(&["become", "attached", "to"])
        && let Ok(target) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["this", "way"])
        && ts.eat_comma()
        && let Ok(body) = try_parse(ts, parse_sentence_top)
        && !body.is_empty()
        && ts.is_eof()
    {
        return Some(vec![Effect::DelayedTrigger {
            trigger: DelayedTriggerKind::Event(TriggerSpec {
                events: vec![TriggerEvent::EquipmentAttachedThisWay { target }],
                intervening_if: None,
                trigger_time_cond: None,
            }),
            body,
        }]);
    }
    ts.restore(cp);

    // `When you next cast <flt> that targets only a single opponent or a single permanent an opponent controls this turn, <body>`
    if ts.eat_phrase(&["when", "you", "next", "cast"])
        && let Ok(filter) = try_parse(ts, parse_object_filter)
        && ts.eat_phrase(&["that", "targets", "only", "a", "single"])
        && ts.eat_word("opponent")
        && ts.eat_phrase(&["or", "a", "single"])
        && let Ok(perm) = try_parse(ts, parse_object_filter)
        && perm.any_permanent
        && parse_trailing_duration(ts) == Some(Duration::UntilEndOfTurn)
        && ts.eat_comma()
        && let Ok(body) = try_parse(ts, parse_sentence_top)
        && !body.is_empty()
        && ts.is_eof()
    {
        return Some(vec![Effect::ScopedDuration {
            duration: Duration::UntilEndOfTurn,
            body: vec![Effect::DelayedTrigger {
                trigger: DelayedTriggerKind::Event(TriggerSpec {
                    events: vec![TriggerEvent::NextSpellCastTargetingSingleOpponent {
                        player: PlayerRef::You,
                        filter,
                    }],
                    intervening_if: None,
                    trigger_time_cond: None,
                }),
                body,
            }],
        }]);
    }
    ts.restore(cp);

    // `When that mana is spent, <body>` (`Second City`)
    if ts.eat_any_word(&["when", "whenever"])
        && ts.eat_phrase(&["that", "mana", "is", "spent"])
        && ts.eat_comma()
        && let Ok(body) = try_parse(ts, parse_sentence_top)
        && !body.is_empty()
        && ts.is_eof()
    {
        return Some(vec![Effect::DelayedTrigger {
            trigger: DelayedTriggerKind::Event(TriggerSpec {
                events: vec![TriggerEvent::ThatManaIsSpent],
                intervening_if: None,
                trigger_time_cond: None,
            }),
            body,
        }]);
    }
    ts.restore(cp);

    // `Whenever a card is drawn this way, <body>` (`Explosion of Riches`)
    if ts.eat_any_word(&["when", "whenever"])
        && ts.eat_phrase(&["a", "card", "is", "drawn", "this", "way"])
        && ts.eat_comma()
        && let Ok(body) = try_parse(ts, parse_sentence_top)
        && !body.is_empty()
        && ts.is_eof()
    {
        return Some(vec![Effect::DelayedTrigger {
            trigger: DelayedTriggerKind::Event(TriggerSpec {
                events: vec![TriggerEvent::CardDrawnThisWay],
                intervening_if: None,
                trigger_time_cond: None,
            }),
            body,
        }]);
    }
    ts.restore(cp);

    // `Whenever a creature that fought this way dies this turn, <body>` (`T'Pring, Never Parted`)
    if ts.eat_any_word(&["when", "whenever"])
        && ts.eat_phrase(&[
            "a", "creature", "that", "fought", "this", "way", "dies", "this", "turn",
        ])
        && ts.eat_comma()
        && let Ok(body) = try_parse(ts, parse_sentence_top)
        && !body.is_empty()
        && ts.is_eof()
    {
        return Some(vec![Effect::DelayedTrigger {
            trigger: DelayedTriggerKind::Event(TriggerSpec {
                events: vec![TriggerEvent::CreatureFoughtThisWayDiesThisTurn],
                intervening_if: None,
                trigger_time_cond: None,
            }),
            body,
        }]);
    }
    ts.restore(cp);

    // `When <player> draws <subj>, <body>` (`Letter Bomb` — restricted to self/anaphora card references so standard `draws a card` triggers stay untouched)
    if ts.eat_any_word(&["when", "whenever"])
        && let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_any_word(&["draw", "draws"])
        && let Ok(card) = try_parse(ts, parse_subject_ref)
        && matches!(card, SubjectRef::SelfObject | SubjectRef::Anaphora(_))
        && ts.eat_comma()
        && let Ok(body) = try_parse(ts, parse_sentence_top)
        && !body.is_empty()
        && ts.is_eof()
    {
        return Some(vec![Effect::DelayedTrigger {
            trigger: DelayedTriggerKind::Event(TriggerSpec {
                events: vec![TriggerEvent::DrawsSpecificCard {
                    player,
                    card: Box::new(card),
                }],
                intervening_if: None,
                trigger_time_cond: None,
            }),
            body,
        }]);
    }
    ts.restore(cp);

    // `Whenever a creature dealt damage by <subj> dies this turn, <body>` (`Touch of Moonglove`)
    if ts.eat_any_word(&["when", "whenever"])
        && ts.eat_phrase(&["a", "creature", "dealt", "damage", "by"])
        && let Ok(source) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["dies", "this", "turn"])
        && ts.eat_comma()
        && let Ok(body) = try_parse(ts, parse_sentence_top)
        && !body.is_empty()
        && ts.is_eof()
    {
        return Some(vec![Effect::DelayedTrigger {
            trigger: DelayedTriggerKind::Event(TriggerSpec {
                events: vec![TriggerEvent::CreatureDealtDamageByDiesThisTurn { source }],
                intervening_if: None,
                trigger_time_cond: None,
            }),
            body,
        }]);
    }
    ts.restore(cp);

    // `Whenever you put a/an [name|art|ability] sticker on <subj>, <body>` (`A Good Day to Pie`, `Unlawful Entry`)
    if ts.eat_any_word(&["when", "whenever"])
        && let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_any_word(&["put", "puts"])
        && ts.eat_any_word(&["a", "an"])
    {
        let kind = parse_optional_sticker_kind(ts);
        if ts.eat_phrase(&["sticker", "on"])
            && let Ok(subject) = try_parse(ts, parse_subject_ref)
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
            && !body.is_empty()
            && ts.is_eof()
        {
            return Some(vec![Effect::DelayedTrigger {
                trigger: DelayedTriggerKind::Event(TriggerSpec {
                    events: vec![TriggerEvent::PutStickerOn {
                        player,
                        kind,
                        subject,
                    }],
                    intervening_if: None,
                    trigger_time_cond: None,
                }),
                body,
            }]);
        }
    }
    ts.restore(cp);

    // `Whenever you visit <subj>, <body>` (`Myra the Magnificent`)
    if ts.eat_any_word(&["when", "whenever"])
        && let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_any_word(&["visit", "visits"])
        && let Ok(subject) = try_parse(ts, parse_subject_ref)
        && ts.eat_comma()
        && let Ok(body) = try_parse(ts, parse_sentence_top)
        && !body.is_empty()
        && ts.is_eof()
    {
        return Some(vec![Effect::DelayedTrigger {
            trigger: DelayedTriggerKind::Event(TriggerSpec {
                events: vec![TriggerEvent::VisitSubject { player, subject }],
                intervening_if: None,
                trigger_time_cond: None,
            }),
            body,
        }]);
    }
    ts.restore(cp);

    // `Whenever <src> deals combat damage to <flt> this turn, <body>` (`Acidic Dagger`)
    if ts.eat_any_word(&["when", "whenever"])
        && let Ok(source) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["deals", "combat", "damage", "to"])
        && let Ok(tgt_flt) = try_parse(ts, parse_object_filter)
        && ts.eat_phrase(&["this", "turn"])
        && ts.eat_comma()
        && let Ok(body) = try_parse(ts, parse_sentence_top)
        && !body.is_empty()
        && ts.is_eof()
    {
        return Some(vec![Effect::ScopedDuration {
            duration: Duration::UntilEndOfTurn,
            body: vec![Effect::DelayedTrigger {
                trigger: DelayedTriggerKind::Event(TriggerSpec {
                    events: vec![TriggerEvent::DealsDamage {
                        combat_only: true,
                        noncombat_only: false,
                        source: Some(source),
                        target: Some(SubjectRef::Group(Box::new(tgt_flt))),
                    }],
                    intervening_if: None,
                    trigger_time_cond: None,
                }),
                body,
            }],
        }]);
    }
    ts.restore(cp);

    None
}

fn try_parse_the_next_time_sentence(ts: &mut TokenStream<'_>) -> Option<Vec<Effect>> {
    let cp = ts.checkpoint();
    if !ts.eat_phrase(&["the", "next", "time"]) {
        return None;
    }

    // 1. `The next time <player> would roll one or more dice this turn, instead they roll that many dice plus one (and|, then) you choose one of those rolls to ignore`
    if let Ok(target) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["would", "roll", "one", "or", "more", "dice"])
    {
        let dur = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
        if ts.eat_comma()
            && ts.eat_word("instead")
            && let Ok(roller) = try_parse(ts, parse_player_ref)
            && matches!(roller, PlayerRef::ThatPlayer)
            && ts.eat_phrase(&["roll", "that", "many", "dice", "plus"])
            && ts.next_number(false) == Some(1)
            && (ts.eat_word("and") || (ts.eat_comma() && ts.eat_word("then")))
            && let Ok(chooser) = try_parse(ts, parse_player_ref)
            && chooser == PlayerRef::You
            && ts.eat_phrase(&["choose", "one", "of", "those", "rolls", "to", "ignore"])
            && ts.is_eof()
        {
            return Some(vec![apply_replacement(
                Replacement::RollDicePlusOneOpponentIgnores { target },
                dur,
            )]);
        }
    }
    ts.restore(cp);

    // 2. `The next time <player> cast(s) <flt> from your hand this turn, put that card into your hand instead of into your graveyard as it resolves` (`Soulfire Grand Master`)
    if ts.eat_phrase(&["the", "next", "time"])
        && let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_any_word(&["cast", "casts"])
        && let Ok(mut filter) = try_parse(ts, parse_object_filter)
    {
        if ts.eat_word("from")
            && let Ok(zr) = try_parse(ts, parse_zone_ref)
        {
            filter.zones.push(zr);
        }
        let dur = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
        if ts.eat_comma()
            && ts.eat_word("put")
            && let Ok(card) = try_parse(ts, parse_subject_ref)
            && !matches!(card, SubjectRef::Player(_))
            && ts.eat_word("into")
            && let Ok(hand) = try_parse(ts, parse_zone_ref)
            && hand.zone == ZoneKind::Hand
            && ts.eat_phrase(&["instead", "of", "into"])
            && let Ok(gy) = try_parse(ts, parse_zone_ref)
            && gy.zone == ZoneKind::Graveyard
            && ts.eat_phrase(&["as", "it", "resolves"])
            && ts.is_eof()
        {
            return Some(vec![apply_replacement(
                Replacement::SpellResolvesToHandInstead { player, filter },
                dur,
            )]);
        }
    }
    ts.restore(cp);

    // 3. `The next time <player> would draw a card this turn, instead <body>` (`Aladdin's Lamp`, `Mangara's Tome`)
    if ts.eat_phrase(&["the", "next", "time"])
        && let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["would", "draw", "a", "card"])
    {
        let dur = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
        if ts.eat_comma()
            && ts.eat_word("instead")
            && let Ok(instead) = try_parse(ts, parse_sentence_top)
            && !instead.is_empty()
            && ts.is_eof()
        {
            return Some(vec![apply_replacement(
                Replacement::NextDrawInstead { player, instead },
                dur,
            )]);
        }
    }
    ts.restore(cp);

    None
}

fn try_parse_exotic_for_each(ts: &mut TokenStream<'_>) -> Option<Vec<Effect>> {
    let cp = ts.checkpoint();
    if !ts.eat_phrase(&["for", "each"]) {
        return None;
    }

    let domain_cp = ts.checkpoint();

    // `For each permanent type, <body>` (`Revival Experiment`)
    if ts.eat_phrase(&["permanent", "type"])
        && ts.eat_comma()
        && let Ok(body) = try_parse(ts, parse_sentence_top)
        && !body.is_empty()
        && ts.is_eof()
    {
        return Some(vec![Effect::ForEach {
            over: ForEachDomain::PermanentType,
            body,
        }]);
    }
    ts.restore(domain_cp);

    // `For each different power among <flt>, <body>` (`Celestial Judgment`)
    if ts.eat_phrase(&["different", "power", "among"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && ts.eat_comma()
        && let Ok(body) = try_parse(ts, parse_sentence_top)
        && !body.is_empty()
        && ts.is_eof()
    {
        return Some(vec![Effect::ForEach {
            over: ForEachDomain::DifferentPowerAmong(Box::new(flt)),
            body,
        }]);
    }
    ts.restore(domain_cp);

    // `For each <flt> <player> controls in excess of the number you control, <body>`
    if let Ok(mut flt) = try_parse(ts, parse_object_filter)
        && !flt.is_empty()
    {
        let player_opt = match flt.controller.take() {
            Some(crate::ast::ControllerRelation::TargetPlayer) => Some(PlayerRef::TargetPlayer),
            Some(crate::ast::ControllerRelation::TargetOpponent) => Some(PlayerRef::TargetOpponent),
            Some(crate::ast::ControllerRelation::ThatPlayer) => Some(PlayerRef::ThatPlayer),
            Some(crate::ast::ControllerRelation::Opponent) => Some(PlayerRef::AnyOpponent),
            Some(other) => {
                flt.controller = Some(other);
                None
            }
            None => {
                if let Ok(tp) = try_parse(ts, parse_player_ref)
                    && ts.eat_any_word(&["controls", "control"])
                {
                    Some(tp)
                } else {
                    None
                }
            }
        };
        if let Some(target_player) = player_opt
            && ts.eat_phrase(&["in", "excess", "of", "the", "number", "you", "control"])
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
            && !body.is_empty()
            && ts.is_eof()
        {
            return Some(vec![Effect::ForEach {
                over: ForEachDomain::ExcessOverYourFilter {
                    target_player,
                    filter: Box::new(flt),
                },
                body,
            }]);
        }
    }
    ts.restore(domain_cp);

    // `For each player who chose <opt>, <body>` (`Seize the Spotlight`, `Master of Ceremonies`)
    if ts.eat_phrase(&["player", "who", "chose"])
        && let Some(opt_word) = ts.next_word()
        && ts.eat_comma()
        && let Ok(body) = try_parse(ts, parse_sentence_top)
        && !body.is_empty()
        && ts.is_eof()
    {
        return Some(vec![Effect::ForEach {
            over: ForEachDomain::PlayerWhoChoseOption(opt_word.to_ascii_lowercase()),
            body,
        }]);
    }
    ts.restore(domain_cp);

    // `For each opponent who didn't discard <N> <flt> this way, <body>` (`Garruk, Veiled Butcher`)
    if ts.eat_phrase(&["opponent", "who", "didn't", "discard"])
        && let Some(n) = ts.next_number(true)
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && ts.eat_phrase(&["this", "way"])
        && ts.eat_comma()
        && let Ok(body) = try_parse(ts, parse_sentence_top)
        && !body.is_empty()
        && ts.is_eof()
    {
        return Some(vec![Effect::ForEach {
            over: ForEachDomain::OpponentWhoDidntDiscard {
                count: u8::try_from(n.max(1)).unwrap_or(1),
                filter: Box::new(flt),
            },
            body,
        }]);
    }
    ts.restore(domain_cp);

    // `For each card less than <N> a player draws this way, <body>` (`Truce`, `Temporary Truce`)
    if ts.eat_phrase(&["card", "less", "than"])
        && let Some(n) = ts.next_number(false)
        && ts.eat_phrase(&["a", "player", "draws", "this", "way"])
        && ts.eat_comma()
        && let Ok(body) = try_parse(ts, parse_sentence_top)
        && !body.is_empty()
        && ts.is_eof()
    {
        return Some(vec![Effect::ForEach {
            over: ForEachDomain::CardLessThanDrawn {
                limit: u8::try_from(n.max(1)).unwrap_or(1),
            },
            body,
        }]);
    }
    ts.restore(domain_cp);

    // `For each [colored|<color>] mana symbol in (the mana costs of <subj> | <subj>'s mana cost[s]), <body>` (`Sanity Grinding`, `Charmed Pendant`)
    {
        let color_opt = if ts.eat_word("colored") {
            Some(None)
        } else if let Some(w) = ts.peek_word()
            && let Some(c) = lookup_color(&w.to_ascii_lowercase())
        {
            ts.next_word();
            Some(Some(c))
        } else {
            None
        };
        if let Some(color) = color_opt
            && ts.eat_phrase(&["mana", "symbol", "in"])
        {
            let subj_opt = if ts.eat_phrase(&["the", "mana", "costs", "of"])
                || ts.eat_phrase(&["the", "mana", "cost", "of"])
            {
                if ts.eat_phrase(&["the", "revealed", "cards"]) {
                    Some(SubjectRef::Anaphora(AnaphoraRef::RevealedCard))
                } else {
                    try_parse(ts, parse_subject_ref).ok()
                }
            } else if ts.eat_phrase(&["the", "milled", "card's", "mana", "cost"]) {
                Some(SubjectRef::Anaphora(AnaphoraRef::DiscardedObject))
            } else if let Ok(s) = try_parse(ts, parse_subject_ref)
                && ts.eat_phrase(&["'s", "mana", "cost"])
            {
                Some(s)
            } else {
                None
            };
            if let Some(subject) = subj_opt
                && ts.eat_comma()
                && let Ok(body) = try_parse(ts, parse_sentence_top)
                && !body.is_empty()
                && ts.is_eof()
            {
                return Some(vec![Effect::ForEach {
                    over: ForEachDomain::ColoredManaSymbolInSubjectCost {
                        color,
                        subject: Box::new(subject),
                    },
                    body,
                }]);
            }
        }
    }
    ts.restore(domain_cp);

    // `For each <mana_cost> spent to cast (it | ~ | <subj>), <body>` (`Bladecoil Serpent`, `Clay Champion`)
    if let Some(mc) = ts.eat_mana_cost()
        && ts.eat_phrase(&["spent", "to", "cast"])
        && let Ok(subj) = try_parse(ts, parse_subject_ref)
        && matches!(subj, SubjectRef::SelfObject | SubjectRef::Anaphora(_))
        && ts.eat_comma()
        && let Ok(body) = try_parse(ts, parse_sentence_top)
        && !body.is_empty()
        && ts.is_eof()
    {
        return Some(vec![Effect::ForEach {
            over: ForEachDomain::ManaGroupSpentToCastSpell(mc),
            body,
        }]);
    }
    ts.restore(domain_cp);

    // `For each other result, <body>` (`Celebr-8000`)
    if ts.eat_phrase(&["other", "result"])
        && ts.eat_comma()
        && let Ok(body) = try_parse(ts, parse_sentence_top)
        && !body.is_empty()
        && ts.is_eof()
    {
        return Some(vec![Effect::ForEach {
            over: ForEachDomain::OtherDieResult,
            body,
        }]);
    }
    ts.restore(domain_cp);

    // `For each mana in this ability's activation cost, <body>` (`Heirloom Epic`)
    if ts.eat_phrase(&["mana", "in", "this", "ability's", "activation", "cost"])
        && ts.eat_comma()
        && let Ok(body) = try_parse(ts, parse_sentence_top)
        && !body.is_empty()
        && ts.is_eof()
    {
        return Some(vec![Effect::ForEach {
            over: ForEachDomain::ManaInActivationCost,
            body,
        }]);
    }
    ts.restore(domain_cp);

    // `For each creature with one or more votes, <body>` (`Trap the Trespassers`)
    if ts.eat_phrase(&["creature", "with", "one", "or", "more", "votes"])
        && ts.eat_comma()
        && let Ok(body) = try_parse(ts, parse_sentence_top)
        && !body.is_empty()
        && ts.is_eof()
    {
        return Some(vec![Effect::ForEach {
            over: ForEachDomain::CreatureWithVotes,
            body,
        }]);
    }
    ts.restore(domain_cp);

    // `For each creature that dealt damage to (~ | it) this turn, <body>` (`Giant Albatross`)
    if ts.eat_phrase(&["creature", "that", "dealt", "damage", "to"]) {
        let target_subj = if ts.eat_tilde() {
            Some(SubjectRef::SelfObject)
        } else if ts.eat_word("it") {
            Some(SubjectRef::Anaphora(AnaphoraRef::It))
        } else {
            None
        };
        if let Some(target_subj) = target_subj
            && ts.eat_phrase(&["this", "turn"])
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
            && !body.is_empty()
            && ts.is_eof()
        {
            let mut flt = ObjectFilter {
                any_types: CardTypeMask::CREATURE,
                ..Default::default()
            };
            flt.predicates.push(
                crate::v2::ir::FilterPredicate::DealtDamageToSubjectThisTurn(Box::new(target_subj)),
            );
            return Some(vec![Effect::ForEach {
                over: ForEachDomain::Object(Box::new(flt)),
                body,
            }]);
        }
    }
    ts.restore(domain_cp);

    // `For each defending player, <body>` (`Stand or Fall`)
    if ts.eat_phrase(&["defending", "player"])
        && ts.eat_comma()
        && let Ok(body) = try_parse(ts, parse_sentence_top)
        && !body.is_empty()
        && ts.is_eof()
    {
        return Some(vec![Effect::ForEach {
            over: ForEachDomain::Player(PlayerRef::EachDefendingPlayer),
            body,
        }]);
    }
    ts.restore(domain_cp);

    // `For each opponent/player you attacked this turn, <body>` (e.g. `Rite of Ascension`).
    // Fail closed if `<body>` contains player-anaphora (`that player`/`that opponent`/`they`/etc.),
    // which requires a per-player iteration binding rather than a count-only loop.
    if let Some(opponents_only) = if ts.eat_phrase(&["opponent", "you", "attacked", "this", "turn"])
    {
        Some(true)
    } else if ts.eat_phrase(&["player", "you", "attacked", "this", "turn"]) {
        Some(false)
    } else {
        None
    } && ts.eat_comma()
    {
        let body_slice = &ts.tokens[ts.pos..];
        let body_mentions_iterated_player = body_slice.iter().enumerate().any(|(idx, tok)| {
            let w = match &tok.kind {
                crate::v2::lexer::TokenKind::Word(w) => w.to_ascii_lowercase(),
                _ => return false,
            };
            match w.as_str() {
                "they" | "them" | "their" | "theirs" | "themselves" => true,
                "that" => body_slice.get(idx + 1).is_some_and(|next| {
                    matches!(
                        &next.kind,
                        crate::v2::lexer::TokenKind::Word(nw)
                            if nw.eq_ignore_ascii_case("player")
                                || nw.eq_ignore_ascii_case("opponent")
                    )
                }),
                _ => false,
            }
        });
        if !body_mentions_iterated_player
            && let Ok(body) = try_parse(ts, parse_sentence_top)
            && !body.is_empty()
            && ts.is_eof()
        {
            return Some(vec![Effect::ForEach {
                over: ForEachDomain::Count(ValueExpr::PlayersAttackedThisTurn {
                    attacker: PlayerRef::You,
                    opponents_only,
                }),
                body,
            }]);
        }
    }
    ts.restore(cp);
    None
}

fn try_parse_exotic_if_replacement(ts: &mut TokenStream<'_>) -> Option<Vec<Effect>> {
    let cp = ts.checkpoint();
    if !ts.eat_word("if") {
        return None;
    }

    // 1. `If damage would be dealt to any creature [dur], <player> may have that damage dealt to you instead [dur]` (`Blood of the Martyr`)
    if ts.eat_phrase(&["damage", "would", "be", "dealt", "to", "any"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && ((flt.any_types.0 & CardTypeMask::CREATURE.0) != 0)
    {
        let pre_dur = parse_trailing_duration(ts);
        if ts.eat_comma()
            && let Ok(actor) = try_parse(ts, parse_player_ref)
            && actor == PlayerRef::You
            && ts.eat_phrase(&["may", "have", "that", "damage", "dealt", "to"])
            && let Ok(dest) = try_parse(ts, parse_player_ref)
            && dest == PlayerRef::You
            && ts.eat_word("instead")
        {
            let duration = parse_trailing_duration(ts)
                .or(pre_dur)
                .unwrap_or(Duration::Instant);
            if ts.is_eof() {
                return Some(vec![apply_replacement(
                    Replacement::RedirectDamageToPlayer {
                        from: SubjectRef::Group(Box::new(flt)),
                        to: PlayerRef::You,
                        optional: true,
                    },
                    duration,
                )]);
            }
        }
    }
    ts.restore(cp);

    // 2. `If <flt> dealt damage by <src> would die this turn, exile <subj> instead` (`Runesword`)
    if ts.eat_word("if")
        && let Ok(dying) = try_parse(ts, parse_object_filter)
        && ((dying.any_types.0 & CardTypeMask::CREATURE.0) != 0)
        && ts.eat_phrase(&["dealt", "damage", "by"])
    {
        let src_opt = if ts.eat_phrase(&["the", "targeted", "creature"]) {
            Some(SubjectRef::Anaphora(AnaphoraRef::ThatCreature))
        } else {
            try_parse(ts, parse_subject_ref).ok()
        };
        if let Some(source) = src_opt
            && !matches!(source, SubjectRef::Player(_))
            && ts.eat_phrase(&["would", "die"])
            && parse_trailing_duration(ts) == Some(Duration::UntilEndOfTurn)
            && ts.eat_comma()
            && ts.eat_word("exile")
            && let Ok(ex_subj) = try_parse(ts, parse_subject_ref)
            && !matches!(ex_subj, SubjectRef::Player(_))
            && ts.eat_word("instead")
            && ts.is_eof()
        {
            return Some(vec![apply_replacement(
                Replacement::CreatureDealtDamageByDiesExile { source },
                Duration::UntilEndOfTurn,
            )]);
        }
    }
    ts.restore(cp);

    // 3. `If the creature deals damage to <tgt> this turn, the creature dealt damage can't be regenerated this turn` (`Runesword`)
    if ts.eat_phrase(&["if", "the", "creature", "deals", "damage", "to"])
        && let Ok(tgt) = try_parse(ts, parse_object_filter)
        && !tgt.is_empty()
        && parse_trailing_duration(ts) == Some(Duration::UntilEndOfTurn)
        && ts.eat_comma()
        && ts.eat_phrase(&["the", "creature", "dealt", "damage", "can't"])
        && let Ok(body) = try_parse(ts, |s| {
            parse_subject_cant(s, SubjectRef::Anaphora(AnaphoraRef::ThatCreature))
        })
        && ts.is_eof()
    {
        return Some(vec![Effect::ScopedDuration {
            duration: Duration::UntilEndOfTurn,
            body: vec![Effect::DelayedTrigger {
                trigger: DelayedTriggerKind::Event(TriggerSpec {
                    events: vec![TriggerEvent::DealsDamage {
                        combat_only: false,
                        noncombat_only: false,
                        source: Some(SubjectRef::Anaphora(AnaphoraRef::ThatCreature)),
                        target: Some(SubjectRef::Group(Box::new(tgt))),
                    }],
                    intervening_if: None,
                    trigger_time_cond: None,
                }),
                body,
            }],
        }]);
    }
    ts.restore(cp);

    // 4. `If a spell or ability that targets <subj> would cause a source to deal damage to <subj> this turn, prevent that damage` (`Silhouette`)
    if ts.eat_phrase(&["if", "a", "spell", "or", "ability", "that", "targets"])
        && let Ok(target) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&[
            "would", "cause", "a", "source", "to", "deal", "damage", "to",
        ])
        && let Ok(tgt2) = try_parse(ts, parse_subject_ref)
        && (tgt2 == target || matches!(tgt2, SubjectRef::Anaphora(_)))
        && parse_trailing_duration(ts) == Some(Duration::UntilEndOfTurn)
        && ts.eat_comma()
        && ts.eat_phrase(&["prevent", "that", "damage"])
        && ts.is_eof()
    {
        return Some(vec![apply_replacement(
            Replacement::DamageFromTargetingSpellPrevented { target },
            Duration::UntilEndOfTurn,
        )]);
    }
    ts.restore(cp);

    // 5. `If one or more <flt> would enter from exile or after being cast from exile, their owners shuffle them into their libraries instead` (`Don't Blink`)
    if ts.eat_phrase(&["if", "one", "or", "more"])
        && let Ok(filter) = try_parse(ts, parse_object_filter)
        && ts.eat_phrase(&["would", "enter", "from"])
        && let Ok(z1) = try_parse(ts, parse_zone_ref)
        && z1.zone == ZoneKind::Exile
        && ts.eat_phrase(&["or", "after", "being", "cast", "from"])
        && let Ok(z2) = try_parse(ts, parse_zone_ref)
        && z2.zone == ZoneKind::Exile
        && ts.eat_comma()
        && ts.eat_phrase(&["their", "owners", "shuffle"])
        && let Ok(them) = try_parse(ts, parse_subject_ref)
        && !matches!(them, SubjectRef::Player(_))
        && ts.eat_word("into")
        && let Ok(lib) = try_parse(ts, parse_zone_ref)
        && lib.zone == ZoneKind::Library
        && ts.eat_word("instead")
        && ts.is_eof()
    {
        return Some(vec![apply_replacement(
            Replacement::EntersFromExileShuffleInstead { filter },
            Duration::UntilEndOfTurn,
        )]);
    }
    ts.restore(cp);

    // 6. `If <subj> would deal combat damage to <opponent> [dur], it deals (double|triple) that damage to that player instead [dur]`
    if ts.eat_word("if")
        && let Ok(source) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["would", "deal", "combat", "damage", "to"])
        && let Ok(opp) = try_parse(ts, parse_player_ref)
        && matches!(
            opp,
            PlayerRef::AnyOpponent | PlayerRef::TargetOpponent | PlayerRef::EachOpponent
        )
    {
        let pre_dur = parse_trailing_duration(ts);
        if ts.eat_comma() && ts.eat_phrase(&["it", "deals"]) {
            let factor = if ts.eat_word("triple") {
                Some(3u8)
            } else if ts.eat_word("double") {
                Some(2u8)
            } else {
                None
            };
            if let Some(factor) = factor
                && ts.eat_phrase(&["that", "damage", "to", "that", "player", "instead"])
            {
                let duration = parse_trailing_duration(ts)
                    .or(pre_dur)
                    .unwrap_or(Duration::Instant);
                if ts.is_eof() {
                    return Some(vec![apply_replacement(
                        Replacement::DamageCombatMultiplyToOpponent {
                            source,
                            opponent: opp,
                            factor,
                        },
                        duration,
                    )]);
                }
            }
        }
    }
    ts.restore(cp);

    // 7. `If excess damage would be dealt to <subj> this way, instead that damage is dealt to that creature's controller [and <body>]` (`Megatron`)
    if ts.eat_phrase(&["if", "excess", "damage", "would", "be", "dealt", "to"])
        && let Ok(from) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["this", "way"])
        && ts.eat_comma()
        && ts.eat_phrase(&["instead", "that", "damage", "is", "dealt", "to"])
        && let Ok(target) = try_parse(ts, parse_subject_ref)
    {
        if ts.eat_word("and") {
            if let Ok(more) = try_parse(ts, parse_sentence_top)
                && !more.is_empty()
                && ts.is_eof()
            {
                return Some(vec![apply_replacement(
                    Replacement::ExcessDamageRedirect {
                        from,
                        target,
                        rider: Some(more),
                    },
                    Duration::Instant,
                )]);
            }
        } else if ts.is_eof() {
            return Some(vec![apply_replacement(
                Replacement::ExcessDamageRedirect {
                    from,
                    target,
                    rider: None,
                },
                Duration::Instant,
            )]);
        }
    }
    ts.restore(cp);

    // 8. `If you would put one or more <kind> counters on <flt>, put that many plus one <kind> counters on it instead` (`Prairie Dog`)
    if ts.eat_phrase(&["if", "you", "would", "put", "one", "or", "more"])
        && let Ok(kind) = try_parse(ts, parse_counter_kind)
        && ts.eat_any_word(&["counters", "counter"])
        && ts.eat_word("on")
        && let Ok(filter) = try_parse(ts, parse_object_filter)
        && ts.eat_comma()
        && ts.eat_phrase(&["put", "that", "many", "plus", "one"])
        && let Ok(kind2) = try_parse(ts, parse_counter_kind)
        && kind2 == kind
        && ts.eat_any_word(&["counters", "counter"])
        && ts.eat_phrase(&["on", "it", "instead"])
        && ts.is_eof()
    {
        return Some(vec![apply_replacement(
            Replacement::AddCounterPlusOne {
                filter,
                kind: Some(kind),
                include_player: None,
            },
            Duration::UntilEndOfTurn,
        )]);
    }
    ts.restore(cp);

    // 9. `If ~ would deal damage to <flt>, that damage can't be prevented or dealt instead to <redir>` (`Lava Burst`)
    if ts.eat_word("if")
        && let Ok(src) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["would", "deal", "damage", "to"])
        && let Ok(tgt_flt) = try_parse(ts, parse_object_filter)
        && !tgt_flt.is_empty()
        && ts.eat_comma()
        && ts.eat_phrase(&["that", "damage", "can't", "be", "prevented"])
        && ts.eat_phrase(&["or", "dealt", "instead", "to"])
        && let Ok(redir) = try_parse(ts, parse_subject_ref)
        && !matches!(redir, SubjectRef::SelfObject)
        && ts.is_eof()
    {
        return Some(vec![apply_continuous(
            StaticAbility::RuleRestriction {
                subject: Some(src),
                rule: RuleRestrictionKind::DamageToFilterCantBePreventedOrRedirected {
                    target_filter: Box::new(tgt_flt),
                    redirect_target: Some(Box::new(redir)),
                },
                condition: None,
            },
            Duration::Instant,
        )]);
    }
    ts.restore(cp);

    // 10. `If you've cycled a card named <Name> <N> or more times this game, put <subj> onto the battlefield from <zone> instead` (`Yidaro`)
    if ts.eat_phrase(&["if", "you've", "cycled", "a", "card", "named"])
        && let Some(name) = parse_proper_name_string(ts)
        && let Some(n) = ts.next_number(false)
        && ts.eat_phrase(&["or", "more", "times", "this", "game"])
        && ts.eat_comma()
        && ts.eat_word("put")
        && let Ok(subj) = try_parse(ts, parse_subject_ref)
        && !matches!(subj, SubjectRef::Player(_))
        && ts.eat_phrase(&["onto", "the", "battlefield", "from"])
        && let Ok(from_z) = try_parse(ts, parse_zone_ref)
        && from_z.zone == ZoneKind::Graveyard
        && ts.eat_word("instead")
        && ts.is_eof()
    {
        return Some(vec![apply_replacement(
            Replacement::CycledEnoughTimesEnterBattlefield {
                name,
                min_count: u8::try_from(n.max(1)).unwrap_or(1),
            },
            Duration::Instant,
        )]);
    }
    ts.restore(cp);

    // 11. `If <subj> is tapped for mana, <subj2> produces colorless mana instead of <color> mana`
    if ts.eat_word("if")
        && let Ok(subj) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["is", "tapped", "for", "mana"])
        && ts.eat_comma()
        && let Ok(prod_subj) = try_parse(ts, parse_subject_ref)
        && !matches!(prod_subj, SubjectRef::Player(_))
        && ts.eat_phrase(&["produces", "colorless", "mana", "instead", "of"])
        && let Some(w) = ts.next_word()
        && let Some(orig_color) = lookup_color(&w.to_ascii_lowercase())
        && ts.eat_word("mana")
        && ts.is_eof()
    {
        return Some(vec![apply_replacement(
            Replacement::TargetedLandManaColorOverride {
                subject: subj,
                replaced_color: Some(orig_color),
                produce: ManaSpec::Exact(ManaCost {
                    symbols: vec![ManaSymbol::Colorless],
                }),
            },
            Duration::Permanent,
        )]);
    }
    ts.restore(cp);

    // 12. `If the creature that spell becomes as it resolves has not been turned face up and would <events>, instead it's turned face up and <events>` (`Illusionary Mask`)
    if ts.eat_word("if")
        && let Ok(cr) = try_parse(ts, parse_subject_ref)
        && !matches!(cr, SubjectRef::Player(_))
        && let Ok(spell_ref) = try_parse(ts, parse_subject_ref)
        && !matches!(spell_ref, SubjectRef::Player(_))
        && ts.eat_phrase(&["becomes", "as"])
        && let Ok(it_ref) = try_parse(ts, parse_subject_ref)
        && matches!(it_ref, SubjectRef::Anaphora(AnaphoraRef::It))
        && ts.eat_phrase(&["resolves", "has", "not", "been", "turned", "face", "up"])
        && ts.eat_phrase(&["and", "would"])
        && let Some((on_damage, on_dealt_damage, on_tapped)) =
            eat_face_up_trigger_actions(ts, false)
        && ts.eat_comma()
        && ts.eat_phrase(&["instead", "it's", "turned", "face", "up", "and"])
        && let Some((on_damage2, on_dealt_damage2, on_tapped2)) =
            eat_face_up_trigger_actions(ts, true)
        && (on_damage, on_dealt_damage, on_tapped) == (on_damage2, on_dealt_damage2, on_tapped2)
        && ts.is_eof()
    {
        return Some(vec![apply_replacement(
            Replacement::TurnFaceUpBeforeEvents {
                subject: cr,
                on_damage,
                on_dealt_damage,
                on_tapped,
            },
            Duration::Permanent,
        )]);
    }
    ts.restore(cp);

    None
}

fn eat_face_up_trigger_actions(
    ts: &mut TokenStream<'_>,
    present_tense: bool,
) -> Option<(bool, bool, bool)> {
    let cp = ts.checkpoint();
    let mut matched = 0usize;
    let mut on_damage = false;
    let mut on_dealt_damage = false;
    let mut on_tapped = false;
    loop {
        let iter_cp = ts.checkpoint();
        if matched > 0 {
            let had_comma = ts.eat_comma();
            let had_or = ts.eat_word("or");
            if !had_comma && !had_or {
                ts.restore(iter_cp);
                break;
            }
        }
        let ok = if present_tense {
            if ts.eat_phrase(&["assigns", "or", "deals", "damage"]) {
                on_damage = true;
                true
            } else if ts.eat_phrase(&["is", "dealt", "damage"]) {
                on_dealt_damage = true;
                true
            } else if ts.eat_phrase(&["becomes", "tapped"]) {
                on_tapped = true;
                true
            } else {
                false
            }
        } else if ts.eat_phrase(&["assign", "or", "deal", "damage"]) {
            on_damage = true;
            true
        } else if ts.eat_phrase(&["be", "dealt", "damage"]) {
            on_dealt_damage = true;
            true
        } else if ts.eat_phrase(&["become", "tapped"]) {
            on_tapped = true;
            true
        } else {
            false
        };
        if ok {
            matched += 1;
        } else {
            ts.restore(iter_cp);
            break;
        }
    }
    if matched >= 1 {
        Some((on_damage, on_dealt_damage, on_tapped))
    } else {
        ts.restore(cp);
        None
    }
}

/// Parse Stage 4C compound/quantified player clauses and exotic atomic clauses inside `parse_single_clause`.
pub(super) fn parse_exotic_clause(
    ts: &mut TokenStream<'_>,
    inherited_actor: Option<PlayerRef>,
) -> PResult<(Vec<Effect>, Option<PlayerRef>)> {
    let cp = ts.checkpoint();

    // 1. `the Ring tempts you` as a clause (allows `, then ...` chaining)
    if ts.eat_phrase(&["the", "ring", "tempts", "you"]) {
        return Ok((
            vec![super::player_action(
                PlayerRef::You,
                crate::v2::ir::PlayerActionKind::RingTemptsYou,
                Duration::Instant,
            )],
            Some(PlayerRef::You),
        ));
    }

    // 1a. CR 725: `Players play a Magic subgame [under the table][,] [starting at <N> life] [and] [using their libraries as their decks]`
    if ts.eat_any_phrase(&[
        &["players", "play", "a", "magic", "subgame"],
        &["players", "play", "a", "subgame"],
    ]) {
        let under_the_table = ts.eat_phrase(&["under", "the", "table"]);
        let _ = ts.eat_comma();
        let starting_life = if ts.eat_phrase(&["starting", "at"])
            && let Ok(v) = try_parse(ts, parse_value_expr)
            && ts.eat_word("life")
        {
            Some(v)
        } else {
            None
        };
        let lib_cp = ts.checkpoint();
        let _ = ts.eat_comma();
        let _ = ts.eat_word("and");
        let using_libraries_as_decks =
            ts.eat_phrase(&["using", "their", "libraries", "as", "their", "decks"]);
        if !using_libraries_as_decks {
            ts.restore(lib_cp);
        }
        let perm_cp = ts.checkpoint();
        let _ = ts.eat_comma();
        let _ = ts.eat_word("and");
        let starting_battlefield_unique_permanents_up_to = if ts.eat_phrase(&["with", "up", "to"])
            && let Some(n) = ts.next_number(true)
            && let Ok(limit) = u32::try_from(n)
            && limit > 0
            && parse_subgame_starting_permanents_tail(ts)
        {
            Some(limit)
        } else {
            ts.restore(perm_cp);
            None
        };
        if using_libraries_as_decks
            || starting_life.is_some()
            || starting_battlefield_unique_permanents_up_to.is_some()
        {
            return Ok((
                vec![Effect::PlaySubgame {
                    starting_life,
                    using_libraries_as_decks,
                    under_the_table,
                    starting_battlefield_unique_permanents_up_to,
                }],
                inherited_actor,
            ));
        }
    }
    ts.restore(cp);

    // 1a2. `Reroll any die` / `reroll that die` / `Reroll to break ties[, if necessary]`
    if ts.eat_any_word(&["reroll", "rerolls"]) {
        if ts.eat_phrase(&["any", "die"]) {
            return Ok((
                vec![Effect::RerollDie {
                    target: crate::v2::ir::RerollDieTarget::AnyDie,
                }],
                inherited_actor,
            ));
        }
        if ts.eat_phrase(&["that", "die"]) {
            return Ok((
                vec![Effect::RerollDie {
                    target: crate::v2::ir::RerollDieTarget::ThatDie,
                }],
                inherited_actor,
            ));
        }
        if ts.eat_phrase(&["to", "break", "ties"]) {
            let _ = ts.eat_comma();
            let _ = ts.eat_phrase(&["if", "necessary"]);
            return Ok((
                vec![Effect::RerollDie {
                    target: crate::v2::ir::RerollDieTarget::ToBreakTies,
                }],
                inherited_actor,
            ));
        }
    }
    ts.restore(cp);

    // 1a3. `Reflip any coin [or reroll any die]` (`Goblin Bookie`)
    if ts.eat_any_word(&["reflip", "reflips"]) && ts.eat_phrase(&["any", "coin"]) {
        let mut effs = vec![Effect::ReflipCoin {
            target: crate::v2::ir::ReflipCoinTarget::AnyCoin,
        }];
        if ts.eat_phrase(&["or", "reroll", "any", "die"]) {
            effs = vec![super::prompt_choice(
                inherited_actor.unwrap_or(PlayerRef::You),
                ChoiceKind::ChooseBranch(vec![
                    effs,
                    vec![Effect::RerollDie {
                        target: crate::v2::ir::RerollDieTarget::AnyDie,
                    }],
                ]),
            )];
        }
        return Ok((effs, inherited_actor));
    }
    ts.restore(cp);

    // 1a4. Unstable (`Pippa, Duchess of Dice`): `It becomes a <color> <subtype> creature token with power and toughness each equal to its result`
    if ts.eat_phrase(&["it", "becomes"])
        && ts.eat_any_word(&["a", "an"])
        && let Some(cword) = ts.peek_word()
        && let Some(colors) = crate::vocab::lookup_color(&cword.to_ascii_lowercase())
    {
        ts.next_word();
        if let Some(sub) = ts.next_word()
            && ts.eat_phrase(&["creature", "token", "with"])
            && let Ok(stat_pair) = parse_pt_each_equal_to_its_result(ts)
            && stat_pair
        {
            return Ok((
                vec![Effect::DieBecomesCreatureToken {
                    colors,
                    subtype: sub.to_owned(),
                }],
                inherited_actor,
            ));
        }
    }
    ts.restore(cp);

    // 1a5. Unstable Augment/Host: `Combine <source> [from <zone>] with <host>`
    if ts.eat_any_word(&["combine", "combines"])
        && let Ok(source) = try_parse(ts, parse_subject_ref)
    {
        let source_zone = if ts.eat_word("from") {
            try_parse(ts, parse_zone_ref).ok()
        } else {
            None
        };
        if ts.eat_word("with")
            && let Ok(host) = try_parse(ts, parse_subject_ref)
        {
            return Ok((
                vec![Effect::CombineWithHost {
                    source: Box::new(source),
                    source_zone,
                    host: Box::new(host),
                }],
                inherited_actor,
            ));
        }
    }
    ts.restore(cp);

    // 1a6. Unstable Contraptions (`Clock of DOOOOOOOOOOOOM!`):
    // `Move the CRANK! counter to your Contraption deck's next sprocket and crank any number of that sprocket's Contraptions`
    if ts.eat_phrase(&["move", "the", "crank"]) {
        if matches!(
            ts.peek().map(|t| &t.kind),
            Some(crate::v2::lexer::TokenKind::Bang)
        ) {
            ts.next_tok();
        }
        if ts.eat_phrase(&["counter", "to"])
            && let Ok(sprocket_ok) = parse_next_sprocket_crank_tail(ts)
            && sprocket_ok
        {
            return Ok((
                vec![Effect::AdvanceCrankAndCrank {
                    actor: inherited_actor.unwrap_or(PlayerRef::You),
                }],
                inherited_actor,
            ));
        }
    }
    ts.restore(cp);

    // 1a9. `copy this ability if <cond>` (`Discord, Lord of Disharmony`)
    if ts.eat_phrase(&["copy", "this", "ability", "if"])
        && let Ok(cond) = try_parse(ts, parse_condition)
    {
        return Ok((
            vec![Effect::BranchCondition {
                condition: cond,
                then_body: vec![Effect::CopyObject {
                    actor: inherited_actor.unwrap_or(PlayerRef::You),
                    subject: SubjectRef::Anaphora(AnaphoraRef::ThisAbility),
                    count: ValueExpr::Const(1),
                    modifiers: crate::v2::ir::EntryModifiers::default(),
                    exceptions: Vec::new(),
                }],
                else_body: Vec::new(),
            }],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // 1a10. Playtest (`You Compleat Me`): `For the rest of the game, <player>'s maximum life total is <val>`
    if ts.eat_phrase(&["for", "the", "rest", "of", "the", "game"]) && ts.eat_comma() {
        let player = if ts.eat_word("your") {
            Some(PlayerRef::You)
        } else if ts.eat_phrase(&["each", "player's"]) {
            Some(PlayerRef::EachPlayer)
        } else if ts.eat_phrase(&["that", "player's"]) {
            Some(PlayerRef::ThatPlayer)
        } else {
            None
        };
        if let Some(player) = player
            && ts.eat_phrase(&["maximum", "life", "total", "is"])
            && let Ok(max) = try_parse(ts, parse_value_expr)
        {
            return Ok((
                vec![Effect::ApplyContinuous {
                    effect: Box::new(crate::v2::ir::StaticAbility::MaximumLifeTotal {
                        player,
                        max,
                    }),
                    duration: Duration::ForTheRestOfTheGame,
                }],
                inherited_actor,
            ));
        }
    }
    ts.restore(cp);

    // 1a11. Playtest (`Seek Bolas's Counsel`): `Planeswalk to <Proper Plane Name>`
    // Guard against `planeswalk to both of them, except ...` (`Norn's Seedcore`) by requiring
    // a capitalized proper-noun plane name and sentence boundary.
    if ts.eat_phrase(&["planeswalk", "to"])
        && ts
            .peek_word()
            .is_some_and(|w| w.chars().next().is_some_and(char::is_uppercase))
    {
        let mut parts = Vec::new();
        while let Some(w) = ts.peek_word() {
            parts.push(w.to_string());
            ts.next_word();
        }
        let at_end = ts.is_eof()
            || matches!(
                ts.peek().map(|t| &t.kind),
                Some(crate::v2::lexer::TokenKind::Period)
            );
        if !parts.is_empty() && at_end {
            return Ok((vec![Effect::PlaneswalkTo(parts.join(" "))], inherited_actor));
        }
    }
    ts.restore(cp);

    // 1a12. Playtest (`Truth or Dare`): `Mill all but the bottom <val> cards of <player>'s library`
    if ts.eat_phrase(&["mill", "all", "but", "the", "bottom"])
        && let Ok(keep) = try_parse(ts, parse_value_expr)
        && ts.eat_any_word(&["cards", "card"])
        && ts.eat_word("of")
        && let Ok(zref) = try_parse(ts, parse_zone_ref)
        && zref.zone == ZoneKind::Library
    {
        let player = match zref.owner {
            crate::v2::ir::ZoneOwner::You | crate::v2::ir::ZoneOwner::Default => {
                Some(PlayerRef::You)
            }
            crate::v2::ir::ZoneOwner::ThatPlayer => Some(PlayerRef::ThatPlayer),
            crate::v2::ir::ZoneOwner::TargetPlayer => Some(PlayerRef::TargetPlayer),
            crate::v2::ir::ZoneOwner::TargetOpponent => Some(PlayerRef::TargetOpponent),
            crate::v2::ir::ZoneOwner::EachPlayer => Some(PlayerRef::EachPlayer),
            crate::v2::ir::ZoneOwner::Opponents => Some(PlayerRef::EachOpponent),
            _ => None,
        };
        if let Some(player) = player {
            return Ok((
                vec![Effect::MillAllButBottom { player, keep }],
                inherited_actor,
            ));
        }
    }
    ts.restore(cp);

    // 1a13. Commander Bounty variant (`OTJ`): `collect your reward`
    if ts.eat_phrase(&["collect", "your", "reward"]) {
        return Ok((vec![Effect::CollectBountyReward], inherited_actor));
    }
    ts.restore(cp);

    // 1a7. Unstable (`The Big Idea`):
    // `The next time you would roll a six-sided die, instead roll two six-sided dice and use the total of those results`
    if ts.eat_phrase(&["the", "next", "time"])
        && let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["would", "roll", "a", "six-sided", "die"])
        && ts.eat_comma()
        && ts.eat_phrase(&["instead", "roll"])
        && let Some(count) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
        && ts.eat_phrase(&["six-sided", "dice", "and", "use"])
        && matches!(
            try_parse(ts, parse_value_expr),
            Ok(ValueExpr::PriorActionCount(
                crate::v2::ir::PriorActionKind::DieRollResult
            ))
        )
    {
        return Ok((
            vec![apply_replacement(
                crate::v2::ir::Replacement::RollMultipleDiceTakeTotal {
                    player,
                    sides: 6,
                    count,
                    next_time_only: true,
                },
                Duration::Instant,
            )],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // 1a8. CR 725 (`The Countdown Is at One`): `For the rest of the main game, <replacement>`
    if ts.eat_phrase(&["for", "the", "rest", "of", "the", "main", "game"])
        && ts.eat_comma()
        && let Ok(rep) = try_parse(ts, crate::v2::replacement::parse_replacement)
    {
        return Ok((
            vec![apply_replacement(rep, Duration::ForTheRestOfTheMainGame)],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // 1a9. Compositional damage-multiplier replacement (`Dual Doomsuits`):
    // `each time <source filter> would deal damage this turn, it deals (double|triple) that damage instead`
    if ts.eat_phrase(&["each", "time"])
        && let Ok(source) = try_parse(ts, parse_object_filter)
        && !source.is_empty()
        && ts.eat_phrase(&["would", "deal", "damage"])
        && let Some(dur) = super::subject_combat::parse_trailing_duration(ts)
        && ts.eat_comma()
        && ts.eat_phrase(&["it", "deals"])
    {
        let factor = if ts.eat_word("double") {
            Some(2u8)
        } else if ts.eat_word("triple") {
            Some(3u8)
        } else {
            None
        };
        if let Some(factor) = factor
            && ts.eat_phrase(&["that", "damage", "instead"])
        {
            return Ok((
                vec![apply_replacement(
                    crate::v2::ir::Replacement::ModifyDamage {
                        source: Some(source),
                        target: None,
                        add: 0,
                        factor,
                    },
                    dur,
                )],
                inherited_actor,
            ));
        }
    }
    ts.restore(cp);

    // 1b. `the target [or targets] remain(s) unchanged`
    if ts.eat_any_phrase(&[
        &["the", "target", "or", "targets", "remain", "unchanged"],
        &["the", "targets", "remain", "unchanged"],
        &["the", "target", "remains", "unchanged"],
    ]) {
        return Ok((
            vec![super::player_action(
                PlayerRef::You,
                crate::v2::ir::PlayerActionKind::TargetsRemainUnchanged,
                Duration::Instant,
            )],
            inherited_actor,
        ));
    }

    // 1c. `remove(s) both of them from combat`
    if ts.eat_any_phrase(&[
        &["remove", "both", "of", "them", "from", "combat"],
        &["removes", "both", "of", "them", "from", "combat"],
    ]) {
        return Ok((
            vec![mutate_obj(
                SubjectRef::Anaphora(AnaphoraRef::Them),
                ObjectMutation::StateAction(ObjectStateAction::RemoveFromCombat),
                Duration::Instant,
            )],
            inherited_actor,
        ));
    }

    // 1d. `choose(s) <flt> with that power`
    if ts.eat_any_word(&["choose", "chooses"])
        && let Ok(mut flt) = try_parse(ts, parse_object_filter)
        && !flt.is_empty()
        && ts.eat_phrase(&["with", "that", "power"])
    {
        flt.predicates
            .push(crate::v2::ir::FilterPredicate::PowerOfChosenQuality);
        let actor = inherited_actor.unwrap_or(PlayerRef::You);
        return Ok((
            vec![super::prompt_choice(
                actor,
                ChoiceKind::ChooseObject(SubjectRef::Group(Box::new(flt))),
            )],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // 2. `play with the top card of your library revealed` as a clause (`Temporal Aperture`)
    if ts.eat_phrase(&["play", "with", "the", "top", "card", "of"])
        && let Ok(zr) = try_parse(ts, parse_zone_ref)
        && zr.zone == ZoneKind::Library
        && ts.eat_word("revealed")
    {
        return Ok((
            vec![apply_continuous(
                StaticAbility::VisibilityRule {
                    player: inherited_actor.unwrap_or(PlayerRef::You),
                    kind: VisibilityKind::PlayWithTopRevealed,
                },
                Duration::UntilEndOfTurn,
            )],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // 3. `if a player taps <flt> for mana, <subj> produces colorless mana instead of any other type` (`Chaos Moon`)
    if ts.eat_phrase(&["if", "a", "player", "taps"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && ts.eat_phrase(&["for", "mana"])
        && ts.eat_comma()
        && let Ok(subj) = try_parse(ts, parse_subject_ref)
        && !matches!(subj, SubjectRef::Player(_))
        && ts.eat_phrase(&["produces", "colorless", "mana", "instead", "of"])
        && ts.eat_phrase(&["any", "other", "type"])
    {
        return Ok((
            vec![apply_continuous(
                StaticAbility::TapLandForManaColorOverride {
                    filter: flt,
                    produce: ManaSpec::Exact(ManaCost {
                        symbols: vec![ManaSymbol::Colorless],
                    }),
                    condition: None,
                },
                Duration::UntilEndOfTurn,
            )],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // 4. `you may pay <cost> any time you could cast an instant` (`Guardian Angel`)
    if ts.eat_phrase(&["you", "may", "pay"])
        && let Ok(cost) = try_parse(ts, parse_cost_atom)
        && ts.eat_phrase(&["any", "time", "you", "could", "cast", "an", "instant"])
    {
        return Ok((
            vec![Effect::Optional {
                actor: PlayerRef::You,
                body: vec![mutate_player(
                    PlayerRef::You,
                    PlayerMutation::PayCostAnyTimeAsInstant {
                        cost: Box::new(cost),
                    },
                    Duration::UntilEndOfTurn,
                )],
            }],
            Some(PlayerRef::You),
        ));
    }
    ts.restore(cp);

    // 5. `that player simultaneously sacrifices the artifact and returns the artifact card to the battlefield` (`Goblin Welder`)
    //    AND `that player simultaneously untaps each tapped <flt> and taps each untapped <flt>` (`Sands of Time`)
    if let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_word("simultaneously")
    {
        let scp = ts.checkpoint();
        if ts.eat_any_word(&["sacrifices", "sacrifice"])
            && let Ok(sacrifice) = try_parse(ts, parse_subject_ref)
            && ts.eat_any_phrase(&[&["and", "returns"], &["and", "return"]])
            && let Ok(return_card) = try_parse(ts, parse_subject_ref)
            && ts.eat_phrase(&["to", "the", "battlefield"])
        {
            return Ok((
                vec![Effect::SimultaneousZoneSwap {
                    player,
                    sacrifice,
                    return_card,
                }],
                Some(player),
            ));
        }
        ts.restore(scp);
        if ts.eat_any_word(&["untaps", "untap"])
            && ts.eat_phrase(&["each", "tapped"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && ts.eat_any_phrase(&[
                &["and", "taps", "each", "untapped"],
                &["and", "tap", "each", "untapped"],
            ])
            && let Ok(flt2) = try_parse(ts, parse_object_filter)
            && flt2 == flt
        {
            return Ok((
                vec![mutate_obj(
                    SubjectRef::All(Box::new(flt.clone())),
                    ObjectMutation::ToggleTapUntapAll(Box::new(flt)),
                    Duration::Instant,
                )],
                Some(player),
            ));
        }
    }
    ts.restore(cp);

    // 6a. `you and each opponent who voted for a choice you voted for [may] [each] <verb>` (`Model of Unity`)
    if ts.eat_phrase(&["you", "and"])
        && let Ok(opp) = try_parse(ts, parse_player_ref)
        && opp == PlayerRef::EachOpponent
        && ts.eat_phrase(&["who", "voted", "for", "a", "choice"])
        && let Ok(you_p) = try_parse(ts, parse_player_ref)
        && you_p == PlayerRef::You
        && ts.eat_phrase(&["voted", "for"])
    {
        let mut optional = false;
        for _ in 0..3 {
            if ts.eat_word("may") {
                optional = true;
            } else if ts.eat_any_word(&["each", "also", "then"]) {
                // consumed quantifier/adverb
            } else {
                break;
            }
        }
        let verb_cp = ts.checkpoint();
        if let Ok((you_body, ())) = try_parse(ts, |s| parse_player_verb_frame(s, PlayerRef::You)) {
            let end_cp = ts.checkpoint();
            ts.restore(verb_cp);
            if let Ok((opp_body, ())) =
                try_parse(ts, |s| parse_player_verb_frame(s, PlayerRef::ThatPlayer))
                && ts.checkpoint() == end_cp
            {
                let mut combined = if optional {
                    vec![Effect::Optional {
                        actor: PlayerRef::You,
                        body: you_body,
                    }]
                } else {
                    you_body
                };
                let opp_effs = if optional {
                    vec![Effect::Optional {
                        actor: PlayerRef::ThatPlayer,
                        body: opp_body,
                    }]
                } else {
                    opp_body
                };
                combined.push(Effect::ForEach {
                    over: ForEachDomain::Player(PlayerRef::EachOpponent),
                    body: vec![Effect::BranchCondition {
                        condition: ConditionExpr::SubjectMatches {
                            subject: Box::new(SubjectRef::Player(PlayerRef::ThatPlayer)),
                            filter: Box::new(ObjectFilter {
                                predicates: vec![
                                    crate::v2::ir::FilterPredicate::VotedSameChoiceAsYou,
                                ],
                                ..Default::default()
                            }),
                        },
                        then_body: opp_effs,
                        else_body: Vec::new(),
                    }],
                });
                return Ok((combined, None));
            }
        }
    }
    ts.restore(cp);

    // 6. Compound & quantified Stage 4C player actors routed cleanly to `parse_player_verb_frame` / `parse_subject_cant`
    if let Some(actor) = try_eat_stage4c_player(ts) {
        let mut optional = false;
        // Allow `may`, `each`, `also`, `then` in any order (e.g. `may each`, `each may`, `also`).
        for _ in 0..3 {
            if ts.eat_word("may") {
                optional = true;
            } else if ts.eat_any_word(&["each", "also", "then"]) {
                // consumed quantifier/adverb
            } else {
                break;
            }
        }
        if let Ok((body, ())) = try_parse(ts, |s| parse_player_verb_frame(s, actor)) {
            let effs = if optional {
                vec![Effect::Optional { actor, body }]
            } else {
                body
            };
            return Ok((effs, Some(actor)));
        }
        if !optional
            && ts.eat_word("can't")
            && let Ok(effs) = try_parse(ts, |s| parse_subject_cant(s, SubjectRef::Player(actor)))
        {
            return Ok((effs, Some(actor)));
        }
    }
    ts.restore(cp);

    // 7. `The player who (exiled|reveals|revealed) the card with the greatest mana value [may] <verb>`
    if ts.eat_phrase(&["the", "player", "who"]) {
        let revealed_opt = if ts.eat_any_word(&["reveals", "revealed"]) {
            Some(true)
        } else if ts.eat_word("exiled") {
            Some(false)
        } else {
            None
        };
        if let Some(revealed) = revealed_opt
            && let Ok(card_ref) = try_parse(ts, parse_subject_ref)
            && !matches!(card_ref, SubjectRef::Player(_))
        {
            let has_greatest_mv = matches!(
                &card_ref,
                SubjectRef::Group(f) | SubjectRef::All(f) | SubjectRef::Each(f)
                    if f.predicates.iter().any(|p| matches!(
                        p,
                        crate::v2::ir::FilterPredicate::GreatestStat {
                            stat: StatKind::ManaValue,
                            ..
                        }
                    ))
            ) || ts.eat_phrase(&["with", "the", "greatest", "mana", "value"]);
            if has_greatest_mv {
                let optional = ts.eat_word("may");
                let body_opt = if ts.eat_any_phrase(&[
                    &["change", "the", "target", "or", "targets"],
                    &["changes", "the", "target", "or", "targets"],
                ]) {
                    Some(vec![mutate_player(
                        PlayerRef::ThatPlayer,
                        PlayerMutation::Retarget {
                            subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::ThatSpell)),
                            new_target: None,
                        },
                        Duration::Instant,
                    )])
                } else {
                    try_parse(ts, |s| parse_player_verb_frame(s, PlayerRef::ThatPlayer))
                        .ok()
                        .map(|(b, ())| b)
                };
                if let Some(body) = body_opt {
                    let wrapped = if optional {
                        vec![Effect::Optional {
                            actor: PlayerRef::ThatPlayer,
                            body,
                        }]
                    } else {
                        body
                    };
                    return Ok((
                        vec![Effect::ForEach {
                            over: ForEachDomain::PlayersMatching(Box::new(SubjectRef::Group(
                                Box::new(ObjectFilter {
                                    predicates: vec![
                                        crate::v2::ir::FilterPredicate::PlayerExiledGreatestManaValue {
                                            revealed,
                                        },
                                    ],
                                    ..Default::default()
                                }),
                            ))),
                            body: wrapped,
                        }],
                        Some(PlayerRef::ThatPlayer),
                    ));
                }
            }
        }
    }
    ts.restore(cp);

    // 8. `Each player with fewer cards in hand than the player with the most cards in hand <verb>` (`Tales of the Ancestors`)
    if let Ok(base_p) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["with", "fewer", "cards", "in"])
        && let Ok(z1) = try_parse(ts, parse_zone_ref)
        && z1.zone == ZoneKind::Hand
        && ts.eat_phrase(&[
            "than", "the", "player", "with", "the", "most", "cards", "in",
        ])
        && let Ok(z2) = try_parse(ts, parse_zone_ref)
        && z2.zone == ZoneKind::Hand
        && let Ok((body, ())) = try_parse(ts, |s| parse_player_verb_frame(s, PlayerRef::ThatPlayer))
    {
        let cond = ConditionExpr::Compare {
            lhs: Box::new(ValueExpr::PlayerStatDifferenceFromMax {
                player: PlayerRef::ThatPlayer,
                stat: PlayerStatKind::CardsInHand,
            }),
            op: CompareOp::Gt,
            rhs: Box::new(ValueExpr::Const(0)),
        };
        let branch = Effect::BranchCondition {
            condition: cond,
            then_body: body,
            else_body: Vec::new(),
        };
        return Ok((
            vec![Effect::ForEach {
                over: ForEachDomain::Player(base_p),
                body: vec![branch],
            }],
            Some(PlayerRef::ThatPlayer),
        ));
    }
    ts.restore(cp);

    // 9. `<player> whose coin comes up (tails|heads) <verb>` (`Goblin Assassin`)
    if let Ok(base_p) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["whose", "coin", "comes", "up"])
    {
        let heads_opt = if ts.eat_word("heads") {
            Some(true)
        } else if ts.eat_word("tails") {
            Some(false)
        } else {
            None
        };
        if let Some(heads) = heads_opt
            && let Ok((body, ())) =
                try_parse(ts, |s| parse_player_verb_frame(s, PlayerRef::ThatPlayer))
        {
            let kind = crate::v2::ir::PlayerConditionKind::CoinOutcome { heads };
            return Ok((
                vec![Effect::ForEach {
                    over: ForEachDomain::Player(base_p),
                    body: vec![Effect::BranchCondition {
                        condition: ConditionExpr::PlayerCheck {
                            player: PlayerRef::ThatPlayer,
                            kind,
                        },
                        then_body: body,
                        else_body: Vec::new(),
                    }],
                }],
                Some(PlayerRef::ThatPlayer),
            ));
        }
    }
    ts.restore(cp);

    // 10. `<player> dealt [combat] damage by <src> this turn <verb>` (`Wicked Akuba`)
    if let Ok(base_p) = try_parse(ts, parse_player_ref)
        && ts.eat_word("dealt")
    {
        let combat_only = ts.eat_word("combat");
        if ts.eat_phrase(&["damage", "by"])
            && let Ok(src) = try_parse(ts, parse_subject_ref)
            && ts.eat_phrase(&["this", "turn"])
        {
            let src_flt_opt = match src {
                SubjectRef::SelfObject => Some(ObjectFilter {
                    predicates: vec![crate::v2::ir::FilterPredicate::NamedSelf],
                    ..Default::default()
                }),
                SubjectRef::Group(f)
                | SubjectRef::All(f)
                | SubjectRef::Each(f)
                | SubjectRef::TargetObject { filter: f, .. } => Some(*f),
                _ => None,
            };
            let is_quantified = matches!(
                base_p,
                PlayerRef::EachPlayer
                    | PlayerRef::EachOpponent
                    | PlayerRef::EachOtherPlayer
                    | PlayerRef::EachOtherOpponent
            );
            let inner_p = if is_quantified {
                PlayerRef::ThatPlayer
            } else {
                base_p
            };
            if let Some(src_flt) = src_flt_opt
                && let Ok((body, ())) = try_parse(ts, |s| parse_player_verb_frame(s, inner_p))
            {
                let branch = Effect::BranchCondition {
                    condition: ConditionExpr::DealtDamageByAnyOf {
                        target: Box::new(SubjectRef::Player(inner_p)),
                        source: Box::new(src_flt),
                        combat_only,
                    },
                    then_body: body,
                    else_body: Vec::new(),
                };
                if is_quantified {
                    return Ok((
                        vec![Effect::ForEach {
                            over: ForEachDomain::Player(base_p),
                            body: vec![branch],
                        }],
                        Some(PlayerRef::ThatPlayer),
                    ));
                }
                return Ok((vec![branch], Some(base_p)));
            }
        }
    }
    ts.restore(cp);

    // 11. `<player> who discarded <flt> that shares a card type with the card you discarded <verb>` (`Creeping Dread`)
    if let Ok(base_p) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["who", "discarded"])
        && let Ok(mut flt) = try_parse(ts, parse_object_filter)
        && flt.any_card
        && ts.eat_phrase(&["that", "shares", "a", "card", "type", "with"])
        && ts.eat_phrase(&["the", "card"])
        && let Ok(you_p) = try_parse(ts, parse_player_ref)
        && you_p == PlayerRef::You
        && ts.eat_word("discarded")
        && let Ok((body, ())) = try_parse(ts, |s| parse_player_verb_frame(s, PlayerRef::ThatPlayer))
    {
        flt.predicates
            .push(crate::v2::ir::FilterPredicate::PlayerDiscardedSharedCardType);
        return Ok((
            vec![Effect::ForEach {
                over: ForEachDomain::Player(base_p),
                body: vec![Effect::BranchCondition {
                    condition: ConditionExpr::PriorActionMatched {
                        action: PriorActionKind::DiscardedThisWay,
                        filter: Box::new(flt),
                    },
                    then_body: body,
                    else_body: Vec::new(),
                }],
            }],
            Some(base_p),
        ));
    }
    ts.restore(cp);

    // `<player>'s hand becomes a program` (`The Grand Calcutron`)
    if ts.eat_phrase(&["each", "player's", "hand", "becomes", "a", "program"]) {
        return Ok((
            vec![Effect::HandBecomesProgram(PlayerRef::EachPlayer)],
            Some(PlayerRef::EachPlayer),
        ));
    }
    ts.restore(cp);

    // `if <player>'s program has fewer than <val> cards, <player2> draw(s) cards equal to the difference` (`The Grand Calcutron`)
    if ts.eat_word("if")
        && let Ok(zone) = try_parse(ts, parse_zone_ref)
        && zone.zone == crate::v2::ir::ZoneKind::Program
        && ts.eat_phrase(&["has", "fewer", "than"])
        && let Ok(limit) = try_parse(ts, parse_value_expr)
        && ts.eat_any_word(&["card", "cards"])
        && ts.eat_comma()
        && let Ok(drawer) = try_parse(ts, parse_player_ref)
        && ts.eat_any_word(&["draw", "draws"])
        && ts.eat_phrase(&["cards", "equal", "to", "the", "difference"])
    {
        return Ok((
            vec![Effect::BranchCondition {
                condition: ConditionExpr::ZoneCardCount {
                    zone,
                    op: crate::ast::CompareOp::Lt,
                    value: Box::new(limit),
                },
                then_body: vec![Effect::ZoneOp {
                    actor: drawer,
                    op: ZoneOpKind::Draw,
                    subject: SubjectRef::Counted {
                        filter: Box::new(ObjectFilter {
                            any_card: true,
                            ..Default::default()
                        }),
                        count: crate::v2::ir::CountSpec {
                            count: crate::v2::ir::ValueExpr::PriorDifference,
                            up_to: false,
                            any_number: false,
                        },
                    },
                    from: Vec::new(),
                    to: None,
                    modifiers: crate::v2::ir::EntryModifiers::default(),
                    except: None,
                    count: Some(crate::v2::ir::CountSpec {
                        count: crate::v2::ir::ValueExpr::PriorDifference,
                        up_to: false,
                        any_number: false,
                    }),
                }],
                else_body: Vec::new(),
            }],
            Some(drawer),
        ));
    }
    ts.restore(cp);

    // `for the rest of the game, tokens you own become cards that are still tokens` (`Claire D'Loon, Joy Sculptor`)
    if ts.eat_phrase(&["for", "the", "rest", "of", "the", "game"])
        && ts.eat_comma()
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && flt.token == Some(true)
        && flt.controller.is_none()
        && ts.eat_phrase(&["become", "cards", "that", "are", "still", "tokens"])
    {
        let owner_opt = match flt.owner {
            Some(
                crate::ast::ControllerRelation::You | crate::ast::ControllerRelation::OwnerYou,
            ) => Some(PlayerRef::You),
            Some(
                crate::ast::ControllerRelation::Opponent
                | crate::ast::ControllerRelation::Opponents,
            ) => Some(PlayerRef::AnyOpponent),
            None => Some(PlayerRef::EachPlayer),
            _ => None,
        };
        if let Some(owner) = owner_opt {
            return Ok((
                vec![apply_continuous(
                    StaticAbility::TokensBecomeCards { owner },
                    Duration::ForTheRestOfTheGame,
                )],
                Some(owner),
            ));
        }
    }
    ts.restore(cp);

    // `Add or subtract <N> from <target1>, <target2>, or <target3>` (`Scooch`)
    if ts.eat_phrase(&["add", "or", "subtract"])
        && let Some(delta) = ts.next_number(false)
        && ts.eat_word("from")
        && let Some(first) = parse_adjustable_target(ts)
    {
        let mut targets = vec![first];
        loop {
            let sep = ts.checkpoint();
            let ate_comma = ts.eat_comma();
            let ate_or = ts.eat_word("or");
            if (ate_comma || ate_or)
                && let Some(tgt) = parse_adjustable_target(ts)
            {
                targets.push(tgt);
            } else {
                ts.restore(sep);
                break;
            }
        }
        return Ok((
            vec![Effect::AdjustValueChoice { delta, targets }],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `Restart the turn, except with ~ in exile` (`Do-Over`)
    if ts.eat_phrase(&["restart", "the", "turn"]) {
        let mut except_in_exile = Vec::new();
        let ecp = ts.checkpoint();
        if ts.eat_comma()
            && ts.eat_phrase(&["except", "with"])
            && let Ok(subj) = try_parse(ts, parse_subject_ref)
            && ts.eat_phrase(&["in", "exile"])
        {
            except_in_exile.push(subj);
        } else {
            ts.restore(ecp);
        }
        return Ok((
            vec![Effect::RestartTurn { except_in_exile }],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `The player who wins this game also wins the match` (`Snap Judgment`)
    if ts.eat_phrase(&["the", "player", "who", "wins", "this", "game"]) && parse_also_wins_match(ts)
    {
        return Ok((vec![Effect::GameWinnerWinsMatch], inherited_actor));
    }
    ts.restore(cp);

    if let Some(res) = try_parse_wave9_exotic_effects(ts, inherited_actor) {
        return Ok(res);
    }
    ts.restore(cp);

    Err(ts.err("not an exotic clause"))
}

/// Wave 9 orthogonal playtest and un-set effect clauses.
fn try_parse_wave9_exotic_effects(
    ts: &mut TokenStream<'_>,
    inherited_actor: Option<PlayerRef>,
) -> Option<(Vec<Effect>, Option<PlayerRef>)> {
    let cp = ts.checkpoint();
    let actor = inherited_actor.unwrap_or(PlayerRef::You);

    // `you become the starting player` (`Impatient Iguana`)
    if ts.eat_phrase(&["you", "become", "the", "starting", "player"]) {
        return Some((
            vec![Effect::BecomeStartingPlayer(PlayerRef::You)],
            Some(PlayerRef::You),
        ));
    }
    ts.restore(cp);

    // `curse <player>` (`Celestine Cave Witch`)
    if ts.eat_word("curse")
        && let Ok(player) = try_parse(ts, parse_player_ref)
    {
        return Some((vec![Effect::CursePlayer(player)], inherited_actor));
    }
    ts.restore(cp);

    // `ransom <subject>` (`Frogkin Kidnapper`)
    if ts.eat_word("ransom")
        && let Ok(subj) = try_parse(ts, parse_subject_ref)
    {
        return Some((vec![Effect::Ransom(subj)], inherited_actor));
    }
    ts.restore(cp);

    // `conjure the Power Nine into <zone>` (`Oracle of the Alpha`)
    if ts.eat_phrase(&["conjure", "the", "power", "nine", "into"])
        && let Ok(zone) = try_parse(ts, parse_zone_ref)
    {
        return Some((
            vec![Effect::ConjureNamedSet {
                set: crate::v2::ir::ConjureSet::PowerNine,
                zone,
            }],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `switch upkeep steps with <player> [for as long as it remains on the battlefield]` (`Chronobot`)
    if ts.eat_phrase(&["switch", "upkeep", "steps", "with"])
        && let Ok(opponent) = try_parse(ts, parse_player_ref)
    {
        let duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
        return Some((
            vec![Effect::SwitchStepWithOpponent {
                step: crate::ast::TurnStepAst::Upkeep,
                opponent,
                duration,
            }],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `You get a [one-time] boon with "<trigger>"` (`Tenacious Pup`)
    if let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_any_word(&["get", "gets"])
        && ts.eat_word("a")
    {
        let one_time = ts.eat_word("one-time");
        if ts.eat_word("boon")
            && ts.eat_word("with")
            && let Some(quoted) = ts.next_quoted()
            && let Ok(mut face) = super::compile_quoted_face(ts, "~", "Boon", quoted)
            && face.abilities.len() == 1
        {
            let ab = face.abilities.remove(0);
            return Some((
                vec![Effect::GainBoon {
                    player,
                    one_time,
                    trigger: Box::new(ab),
                }],
                Some(player),
            ));
        }
    }
    ts.restore(cp);

    // `destroy the other` (`Soulmates`)
    if ts.eat_phrase(&["destroy", "the", "other"]) && ts.is_eof() {
        return Some((
            vec![simple_zone_op(
                actor,
                ZoneOpKind::Destroy {
                    can_regenerate: true,
                },
                SubjectRef::Anaphora(AnaphoraRef::OtherEnchantedObject),
                Vec::new(),
                None,
            )],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `each opponent with more than <val> cards in hand discards cards equal to the difference` (`Kozilek, Compleated`)
    if let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["with", "more", "than"])
        && let Ok(max_hand_size) = try_parse(ts, parse_value_expr)
        && ts.eat_phrase(&["cards", "in", "hand"])
        && ts.eat_any_word(&["discards", "discard"])
        && ts.eat_phrase(&["cards", "equal", "to", "the", "difference"])
    {
        return Some((
            vec![Effect::DiscardExcessHand {
                player,
                max_hand_size,
            }],
            Some(player),
        ));
    }
    ts.restore(cp);

    // `It's a/an <types> in addition to its other types with power and toughness each equal to <val>` (`Animate Spell`)
    if ts.eat_word("it's") && ts.eat_any_word(&["a", "an"]) {
        let mut add_types = crate::ast::CardTypeMask::default();
        while let Some(w) = ts.peek_word()
            && let Some(ct) = crate::vocab::lookup_card_type(&w.to_ascii_lowercase())
        {
            add_types = add_types.union(ct);
            ts.next_word();
        }
        if !add_types.is_empty()
            && ts.eat_in_addition_to_other_types()
            && ts.eat_phrase(&["with", "power", "and", "toughness"])
            && ts.eat_phrase(&["each", "equal", "to"])
            && let Ok(val) = try_parse(ts, parse_value_expr)
        {
            return Some((
                vec![mutate_obj(
                    SubjectRef::Anaphora(AnaphoraRef::It),
                    ObjectMutation::SetDynamicBasePT {
                        power: val.clone(),
                        toughness: val,
                        add_types,
                        keep_existing_types: true,
                    },
                    Duration::Permanent,
                )],
                inherited_actor,
            ));
        }
    }
    ts.restore(cp);

    // `<player> secretly put <N> or fewer <kind> counters on <subj>, then <opp> guesses the number of counters` (`Six-y Beast`, sentence 1)
    if let Ok(PlayerRef::You) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["secretly", "put"])
        && let Some(n) = ts.next_number(false)
        && let Ok(max_counters) = u8::try_from(n)
        && ts.eat_phrase(&["or", "fewer"])
        && let Ok(kind) = try_parse(ts, parse_counter_kind)
        && ts.eat_any_word(&["counters", "counter"])
        && ts.eat_word("on")
        && matches!(
            try_parse(ts, parse_subject_ref),
            Ok(SubjectRef::Anaphora(AnaphoraRef::It) | SubjectRef::SelfObject)
        )
        && ts.eat_comma()
        && ts.eat_word("then")
        && let Ok(guesser) = try_parse(ts, parse_player_ref)
        && matches!(guesser, PlayerRef::AnyOpponent | PlayerRef::TargetOpponent)
        && ts.eat_phrase(&["guesses", "the", "number", "of", "counters"])
    {
        return Some((
            vec![Effect::SecretlyPutCountersOpponentGuesses {
                max_counters,
                kind,
                guesser,
            }],
            Some(PlayerRef::You),
        ));
    }
    ts.restore(cp);

    // `sacrifice ~ after it enters` (`Six-y Beast`, sentence 2 tail)
    if ts.eat_word("sacrifice") && ts.eat_tilde() && ts.eat_phrase(&["after", "it", "enters"]) {
        return Some((
            vec![Effect::DelayedTrigger {
                trigger: crate::v2::ir::DelayedTriggerKind::Event(crate::v2::ir::TriggerSpec {
                    events: vec![crate::v2::ir::TriggerEvent::ZoneChange {
                        from: None,
                        exclude_from: None,
                        to: Some(crate::v2::ir::ZoneKind::Battlefield),
                        subject: SubjectRef::SelfObject,
                        by_controller_spell_or_ability: false,
                        entered_tapped: None,
                    }],
                    intervening_if: None,
                    trigger_time_cond: None,
                }),
                body: vec![simple_zone_op(
                    actor,
                    ZoneOpKind::Sacrifice,
                    SubjectRef::SelfObject,
                    Vec::new(),
                    None,
                )],
            }],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `name a keyword ability or ability word` (`Pithing Spyglass`)
    if ts.eat_phrase(&["name", "a", "keyword", "ability", "or", "ability", "word"]) {
        return Some((
            vec![super::prompt_choice(
                actor,
                ChoiceKind::ChooseCharacteristic(
                    crate::v2::ir::CharacteristicKind::KeywordOrAbilityWord,
                ),
            )],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `This ability has the indicated effect` / `~ gets the indicated result` (`Jack-in-the-Mox`, `Urza's Science Fair Project`)
    if ts.eat_phrase(&["this", "ability", "has", "the", "indicated", "effect"])
        || (ts.eat_tilde() && ts.eat_phrase(&["gets", "the", "indicated", "result"]))
    {
        return Some((
            vec![super::player_action(
                actor,
                crate::v2::ir::PlayerActionKind::ApplyIndicatedDieTableResult,
                Duration::Instant,
            )],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `Turn over <subj>` (`Very Cryptic Command`)
    if ts.eat_phrase(&["turn", "over"])
        && let Ok(subj) = try_parse(ts, parse_subject_ref)
    {
        return Some((
            vec![mutate_obj(
                subj,
                ObjectMutation::StateAction(ObjectStateAction::TurnOver),
                Duration::Instant,
            )],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `Steal that phase from <player> during their next turn` (`Clocknapper`)
    if ts.eat_phrase(&["steal", "that", "phase", "from"])
        && let Ok(target_player) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["during", "their", "next", "turn"])
    {
        return Some((
            vec![mutate_player(
                actor,
                PlayerMutation::StealPhaseNextTurn { target_player },
                Duration::Instant,
            )],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `<subj> also attacks the player or planeswalker <other> is attacking` (`Interplanar Brushwagg`)
    if let Ok(subj) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["also", "attacks", "the", "player", "or", "planeswalker"])
        && let Ok(other) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["is", "attacking"])
    {
        return Some((
            vec![mutate_obj(
                subj,
                ObjectMutation::AlsoAttackSameTargetAs(Box::new(other)),
                Duration::Instant,
            )],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `exchange control of all permanents you and <player> control, and exchange cards in your hands, cards in your libraries, and cards in your graveyards` (`Mirror Mirror`, `Everythingamajig`)
    if ts.eat_phrase(&["exchange", "control", "of", "all", "permanents"])
        && let Ok(PlayerRef::You) = try_parse(ts, parse_player_ref)
        && ts.eat_word("and")
        && let Ok(other) = try_parse(ts, parse_player_ref)
        && ts.eat_word("control")
        && ts.eat_comma()
        && ts.eat_phrase(&["and", "exchange", "cards", "in"])
    {
        let mut include_hands = false;
        let mut include_libraries = false;
        let mut include_graveyards = false;
        loop {
            let _ = ts.eat_phrase(&["cards", "in"]);
            if let Ok(z) = try_parse(ts, parse_zone_ref) {
                match z.zone {
                    crate::v2::ir::ZoneKind::Hand => include_hands = true,
                    crate::v2::ir::ZoneKind::Library => include_libraries = true,
                    crate::v2::ir::ZoneKind::Graveyard => include_graveyards = true,
                    _ => break,
                }
            } else {
                break;
            }
            let sep = ts.checkpoint();
            let had_comma = ts.eat_comma();
            let had_and = ts.eat_word("and");
            if !had_comma && !had_and {
                ts.restore(sep);
                break;
            }
        }
        if include_hands || include_libraries || include_graveyards {
            return Some((
                vec![Effect::ExchangeControlAndZones {
                    other,
                    include_permanents: true,
                    include_hands,
                    include_libraries,
                    include_graveyards,
                }],
                inherited_actor,
            ));
        }
    }
    ts.restore(cp);

    // `<player1> and <player2> exchange life totals` (`Get a Life`)
    if let Ok(player_a) = try_parse(ts, parse_player_ref)
        && ts.eat_word("and")
        && let Ok(player_b) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["exchange", "life", "totals"])
    {
        return Some((
            vec![Effect::ExchangeLifeTotals { player_a, player_b }],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `Give <player> a number of <subj> chosen at random equal to the number of <subj> the player controlled` (`Gerrymandering`)
    if ts.eat_word("give")
        && matches!(try_parse(ts, parse_player_ref), Ok(PlayerRef::EachPlayer))
        && ts.eat_phrase(&["a", "number", "of"])
        && let Ok(subj1) = try_parse(ts, parse_subject_ref)
        && !matches!(subj1, SubjectRef::SelfObject)
        && {
            let _ = ts.eat_phrase(&["chosen", "at", "random"]);
            true
        }
        && ts.eat_phrase(&["equal", "to", "the", "number", "of"])
        && let Ok(subj2) = try_parse(ts, parse_subject_ref)
        && !matches!(subj2, SubjectRef::SelfObject)
        && {
            let _ = ts.eat_phrase(&["the", "player", "controlled"]);
            true
        }
        && ts.is_eof()
    {
        return Some((
            vec![Effect::RedistributeExiledCardsRandomlyByPriorController {
                prior_controlled: Box::new(SubjectRef::Anaphora(AnaphoraRef::ThoseCards)),
            }],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `Exchange ~ from <zone> with <flt1> or <flt2>` (`Red Herring`, sentence 1)
    if ts.eat_word("exchange")
        && ts.eat_tilde()
        && ts.eat_word("from")
        && let Ok(z) = try_parse(ts, parse_zone_ref)
        && z.zone == crate::v2::ir::ZoneKind::Hand
        && z.owner == crate::v2::ir::ZoneOwner::You
        && ts.eat_word("with")
        && let Ok(perm_flt) = try_parse(ts, crate::v2::filter::parse_object_filter)
        && perm_flt.any_permanent
        && ts.eat_word("or")
        && let Ok(mut spell_flt) = try_parse(ts, crate::v2::filter::parse_object_filter)
        && spell_flt.any_spell
    {
        if ts.eat_phrase(&["on", "the", "stack"])
            && !spell_flt
                .zones
                .iter()
                .any(|z| z.zone == crate::v2::ir::ZoneKind::Stack)
        {
            spell_flt.zones.push(crate::v2::ir::ZoneRef {
                zone: crate::v2::ir::ZoneKind::Stack,
                owner: crate::v2::ir::ZoneOwner::Default,
            });
        }
        return Some((
            vec![Effect::ExchangeFromHandWithPermanentOrSpell {
                permanent_filter: Box::new(perm_flt),
                spell_filter: Box::new(spell_flt),
            }],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `Copy its chapter <roman> ability` (`The Many Deeds of Belzenlok`)
    if ts.eat_phrase(&["copy", "its", "chapter"])
        && let Some(roman) = ts.peek_word()
        && let Some(chapter) = match roman.to_ascii_uppercase().as_str() {
            "I" => Some(1u8),
            "II" => Some(2u8),
            "III" => Some(3u8),
            "IV" => Some(4u8),
            "V" => Some(5u8),
            "VI" => Some(6u8),
            _ => None,
        }
    {
        ts.next_word();
        if ts.eat_word("ability") {
            return Some((
                vec![Effect::CopyChapterAbility {
                    object: Box::new(SubjectRef::Anaphora(AnaphoraRef::It)),
                    chapter,
                }],
                inherited_actor,
            ));
        }
    }
    ts.restore(cp);

    // `remove <subj> from the game` (`AWOL`)
    if ts.eat_word("remove")
        && let Ok(subject) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["from", "the", "game"])
    {
        return Some((vec![Effect::RemoveFromGame { subject }], inherited_actor));
    }
    ts.restore(cp);

    // `Cast a copy of one of the following cards chosen at random—<Name1>, <Name2>, ...` (`Tibalt the Chaotic`)
    if ts.eat_phrase(&["cast", "a", "copy", "of"])
        && ts.next_number(false) == Some(1)
        && ts.eat_phrase(&["of", "the", "following"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && flt.any_card
        && ((flt.flags.0 & crate::v2::ir::FilterFlags::AT_RANDOM.0) != 0
            || ts.eat_phrase(&["chosen", "at", "random"]))
        && ts.eat_em_dash()
    {
        let mut card_names = Vec::new();
        let mut current = String::new();
        let mut ok = true;
        while let Some(tok) = ts.peek() {
            match &tok.kind {
                TokenKind::Comma => {
                    ts.next_tok();
                    let name = current.trim().to_string();
                    if name.is_empty() {
                        ok = false;
                        break;
                    }
                    card_names.push(name);
                    current.clear();
                }
                TokenKind::Period => break,
                TokenKind::Word(w) => {
                    if !current.is_empty() {
                        current.push(' ');
                    }
                    current.push_str(w);
                    ts.next_tok();
                }
                _ => {
                    ok = false;
                    break;
                }
            }
        }
        if ok {
            let last = current.trim().to_string();
            if !last.is_empty() {
                card_names.push(last);
            }
            if !card_names.is_empty() {
                return Some((
                    vec![Effect::ChooseRandomCardFromList {
                        card_names,
                        action: crate::v2::ir::RandomCardListAction::CastCopy {
                            without_paying_mana_cost: false,
                            optional: false,
                        },
                    }],
                    inherited_actor,
                ));
            }
        }
    }
    ts.restore(cp);

    // `Put a random <flt> from a random graveyard into play under your control` (`Call from the Grave`)
    if ts.eat_phrase(&["put", "a", "random"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && !flt.is_empty()
        && ts.eat_phrase(&[
            "from",
            "a",
            "random",
            "graveyard",
            "into",
            "play",
            "under",
            "your",
            "control",
        ])
    {
        return Some((
            vec![Effect::PutRandomFromRandomGraveyard {
                filter: Box::new(flt),
                controller: PlayerRef::You,
            }],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `Reveal cards from the top of your library until you decide to stop` (`Push Your Luck`)
    if ts.eat_word("reveal")
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && flt.any_card
        && (flt
            .zones
            .iter()
            .any(|z| z.zone == crate::v2::ir::ZoneKind::Library)
            || (ts.eat_phrase(&["from", "the", "top", "of"])
                && matches!(
                    try_parse(ts, parse_zone_ref),
                    Ok(z) if z.zone == crate::v2::ir::ZoneKind::Library
                )))
        && ts.eat_word("until")
        && matches!(try_parse(ts, parse_player_ref), Ok(PlayerRef::You))
        && ts.eat_phrase(&["decide", "to", "stop"])
    {
        return Some((vec![Effect::RevealTopUntilDecideToStop], inherited_actor));
    }
    ts.restore(cp);

    // `put a <counter> counter on its mana value` (`B-I-N-G-O`)
    if ts.eat_word("put")
        && ts.eat_any_word(&["a", "an"])
        && let Ok(counter) = try_parse(ts, crate::v2::filter::parse_counter_kind)
        && ts.eat_phrase(&["counter", "on", "its", "mana", "value"])
    {
        return Some((
            vec![Effect::PutCounterOnManaValue {
                counter,
                value: ValueExpr::ObjectStat {
                    subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::It)),
                    stat: StatKind::ManaValue,
                },
            }],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `<player> may counter the next spell played or put an additional counter on a permanent that has already been played, but not countered` (`Ambiguity`)
    if let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["may", "counter", "the", "next"])
        && let Ok(spell_flt) = try_parse(ts, parse_object_filter)
        && spell_flt.any_spell
        && ts.eat_phrase(&[
            "played",
            "or",
            "put",
            "an",
            "additional",
            "counter",
            "on",
            "a",
        ])
        && let Ok(perm_flt) = try_parse(ts, parse_object_filter)
        && perm_flt.any_permanent
        && ts.eat_phrase(&["that", "has", "already", "been", "played"])
        && ts.eat_comma()
        && ts.eat_phrase(&["but", "not", "countered"])
    {
        return Some((
            vec![Effect::AmbiguityCounterOrAddCounter { player }],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `<player> chooses one of their opponents` (`Burning Cinder Fury of Crimson Chaos Fire`)
    if let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_any_word(&["choose", "chooses"])
        && ts.eat_phrase(&["one", "of", "their", "opponents"])
    {
        return Some((
            vec![super::prompt_choice(
                player,
                ChoiceKind::ChooseObject(SubjectRef::Player(PlayerRef::ThatPlayersOpponents)),
            )],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `<subj> jump(s) in a log <duration>` (`Log Flume`)
    if let Ok(subject) = try_parse(ts, parse_subject_ref)
        && ts.eat_any_word(&["jump", "jumps"])
        && ts.eat_phrase(&["in", "a", "log"])
    {
        let duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
        return Some((
            vec![mutate_obj(subject, ObjectMutation::JumpInALog, duration)],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `If <subj> was the target of <flt>, change that target to ~` (`Red Herring`, sentence 2)
    if ts.eat_word("if")
        && ts.eat_phrase(&["that", "permanent", "or", "spell"])
        && ts.eat_phrase(&["was", "the", "target", "of"])
        && let Ok(src_flt) = try_parse(ts, crate::v2::filter::parse_object_filter)
        && !src_flt.is_empty()
        && ts.eat_comma()
        && ts.eat_phrase(&["change", "that", "target", "to"])
        && ts.eat_tilde()
    {
        return Some((
            vec![Effect::RetargetPriorExchangeTargetToSelf {
                source_filter: Box::new(src_flt),
            }],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `<player> [may] pass(es) the ball` (`All-Star Kicker`)
    if let Ok(player) = try_parse(ts, parse_player_ref) {
        let is_may = ts.eat_word("may");
        if ts.eat_any_phrase(&[&["pass", "the", "ball"], &["passes", "the", "ball"]]) {
            let act = Effect::MutatePlayer {
                player,
                mutation: PlayerMutation::Action(crate::v2::ir::PlayerActionKind::PassTheBall),
                duration: Duration::Instant,
            };
            let eff = if is_may {
                Effect::Optional {
                    actor: player,
                    body: vec![act],
                }
            } else {
                act
            };
            return Some((vec![eff], inherited_actor));
        }
    }
    ts.restore(cp);

    // `look at the top <N> cards of your library and put them back-to-back in the same sleeve with either card in front` (`Blurry Visionary`)
    if ts.eat_phrase(&["look", "at", "the", "top"])
        && let Some(n) = ts.next_number(false)
        && ts.eat_phrase(&["cards", "of"])
        && let Ok(zone) = try_parse(ts, parse_zone_ref)
        && zone.zone == crate::v2::ir::ZoneKind::Library
        && parse_back_to_back_sleeve_tail(ts)
    {
        return Some((
            vec![
                Effect::ZoneOp {
                    actor: PlayerRef::You,
                    op: ZoneOpKind::LookTop { reveal: false },
                    subject: SubjectRef::SelfObject,
                    from: vec![zone],
                    to: None,
                    modifiers: crate::v2::ir::EntryModifiers::default(),
                    except: None,
                    count: Some(crate::v2::ir::CountSpec {
                        count: ValueExpr::Const(n),
                        up_to: false,
                        any_number: false,
                    }),
                },
                Effect::PutBackToBackInSameSleeve,
            ],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `<subj> become(s) a modal double-faced card <duration>` (`Blurry Visionary`)
    if let Ok(subject) = try_parse(ts, parse_subject_ref)
        && ts.eat_any_word(&["become", "becomes"])
        && ts.eat_phrase(&["a", "modal", "double-faced", "card"])
    {
        let duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
        return Some((
            vec![mutate_obj(
                subject,
                ObjectMutation::BecomeModalDoubleFacedCard,
                duration,
            )],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `choose a <N>-digit number at random and write it down` (`Duelists' Convocation International`)
    if ts.eat_phrase(&["choose", "a"])
        && let Some(count) = parse_n_digit_word(ts)
        && ts.eat_phrase(&["number", "at", "random", "and", "write", "it", "down"])
    {
        return Some((vec![Effect::ChooseRandomDigits { count }], inherited_actor));
    }
    ts.restore(cp);

    // `cross out one of those digits` (`Duelists' Convocation International`)
    if ts.eat_phrase(&["cross", "out", "one", "of", "those", "digits"]) {
        return Some((vec![Effect::CrossOutMatchingDigit], inherited_actor));
    }
    ts.restore(cp);

    // `put <N> of ~'s resources into its owner's hand` (`Alberix, the Trade Planet`)
    if ts.eat_word("put")
        && let Ok(count) = try_parse(ts, parse_value_expr)
        && ts.eat_word("of")
        && ts.eat_tilde()
        && ts.eat_phrase(&["'s", "resources", "into", "its", "owner's", "hand"])
    {
        return Some((
            vec![Effect::PutSourceResourcesIntoOwnersHand { count }],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `Exile the top [N] card(s) of <player>'s library as a resource` (`Alberix, the Trade Planet`)
    if ts.eat_phrase(&["exile", "the", "top"]) {
        let count = if let Some(n) = ts.next_number(false) {
            ValueExpr::Const(n)
        } else {
            ValueExpr::Const(1)
        };
        if ts.eat_any_word(&["card", "cards"])
            && ts.eat_word("of")
            && let Ok(zone) = try_parse(ts, parse_zone_ref)
            && zone.zone == crate::v2::ir::ZoneKind::Library
            && ts.eat_phrase(&["as", "a", "resource"])
            && let Some(player) = match zone.owner {
                crate::v2::ir::ZoneOwner::You => Some(PlayerRef::You),
                crate::v2::ir::ZoneOwner::ThatPlayer => Some(PlayerRef::ThatPlayer),
                crate::v2::ir::ZoneOwner::TargetPlayer => Some(PlayerRef::TargetPlayer),
                crate::v2::ir::ZoneOwner::TargetOpponent => Some(PlayerRef::TargetOpponent),
                crate::v2::ir::ZoneOwner::EachPlayer => Some(PlayerRef::EachPlayer),
                _ => None,
            }
        {
            return Some((
                vec![Effect::ExileTopAsResource { player, count }],
                inherited_actor,
            ));
        }
    }
    ts.restore(cp);

    // `write one of its creature types on your buddy list` (`Champion of the Hareish`)
    if ts.eat_word("write")
        && ts.next_number(false) == Some(1)
        && ts.eat_phrase(&["of", "its", "creature", "types"])
        && ts.eat_phrase(&["on", "your", "buddy", "list"])
    {
        return Some((
            vec![Effect::WriteObjectCreatureTypeOnBuddyList],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `Shuffle your whammy deck` (`Whammy Burn`)
    if ts.eat_phrase(&["shuffle", "your", "whammy", "deck"]) {
        return Some((
            vec![Effect::ShuffleZone {
                player: PlayerRef::You,
                zone: crate::v2::ir::ZoneKind::WhammyDeck,
            }],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `reveal cards from the top of your whammy deck until you reveal <flt> or choose to stop` (`Whammy Burn`)
    if ts.eat_word("reveal")
        && let Ok(card_flt) = try_parse(ts, parse_object_filter)
        && card_flt
            == (ObjectFilter {
                any_card: true,
                ..Default::default()
            })
        && ts.eat_phrase(&["from", "the", "top", "of"])
        && ts.eat_phrase(&["your", "whammy", "deck"])
        && ts.eat_word("until")
        && matches!(try_parse(ts, parse_player_ref), Ok(PlayerRef::You))
        && ts.eat_word("reveal")
        && let Ok(stop_flt) = try_parse(ts, parse_object_filter)
        && !stop_flt.is_empty()
        && ts.eat_phrase(&["or", "choose", "to", "stop"])
    {
        return Some((
            vec![Effect::RevealTopOfZoneUntilOrStop {
                player: PlayerRef::You,
                zone: crate::v2::ir::ZoneKind::WhammyDeck,
                stop_filter: Box::new(stop_flt),
            }],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `[starting with <player>,] each player assigns their creatures to the left or right of the volcano` (`Problematic Volcano`)
    {
        let starting_player = if ts.eat_phrase(&["starting", "with"])
            && let Ok(p) = try_parse(ts, parse_player_ref)
            && ts.eat_comma()
        {
            p
        } else {
            ts.restore(cp);
            PlayerRef::You
        };
        if ts.eat_phrase(&["each", "player", "assigns", "their", "creatures"])
            && parse_left_or_right_of_volcano(ts)
        {
            return Some((
                vec![Effect::AssignCreaturesToBattlefieldSide { starting_player }],
                inherited_actor,
            ));
        }
    }
    ts.restore(cp);

    // `Creatures enter to the left or right of the volcano` (`Problematic Volcano`)
    if ts.eat_phrase(&["creatures", "enter"]) && parse_left_or_right_of_volcano(ts) {
        return Some((
            vec![Effect::CreaturesEnterOnBattlefieldSide],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `<player> put(s) their library into their hand` (`Mine, Mine, Mine!`)
    if let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_any_word(&["put", "puts"])
        && ts.eat_any_phrase(&[
            &["their", "library", "into", "their", "hand"],
            &["your", "library", "into", "your", "hand"],
        ])
    {
        return Some((vec![Effect::PutLibraryIntoHand { player }], inherited_actor));
    }
    ts.restore(cp);

    // `~'s name becomes the card name of your choice` (`_____`)
    if ts.eat_tilde()
        && ts.eat_phrase(&["'s", "name", "becomes", "the", "card", "name"])
        && ts.eat_phrase(&["of", "your", "choice"])
    {
        return Some((
            vec![mutate_obj(
                SubjectRef::SelfObject,
                ObjectMutation::BecomeChosenCardName,
                Duration::Permanent,
            )],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `On a <N> [or <M> | or higher], <effect>` (`Inhumaniac`)
    if ts.eat_phrase(&["on", "a"])
        && let Some(min_n) = ts.next_number(false)
        && let Ok(min) = u8::try_from(min_n)
    {
        let max = if ts.eat_phrase(&["or", "higher"]) {
            None
        } else if ts.eat_word("or")
            && let Some(max_n) = ts.next_number(false)
            && let Ok(max_u8) = u8::try_from(max_n)
        {
            Some(max_u8)
        } else {
            Some(min)
        };
        if ts.eat_comma()
            && let Ok((body, _)) = try_parse(ts, |s| super::parse_single_clause(s, inherited_actor))
            && !body.is_empty()
        {
            return Some((
                vec![Effect::DieRollResultBranch { min, max, body }],
                inherited_actor,
            ));
        }
    }
    ts.restore(cp);

    // `Delete the first letter of <subj>'s name <duration>` (`Stet, Draconic Proofreader`)
    if ts.eat_phrase(&["delete", "the", "first", "letter", "of"]) {
        let target_opt = if ts.eat_phrase(&["target", "permanent", "or", "player's"]) {
            Some(SubjectRef::Compound(vec![
                SubjectRef::TargetObject {
                    filter: Box::new(ObjectFilter {
                        any_permanent: true,
                        ..Default::default()
                    }),
                    count: crate::v2::ir::TargetCount::Exact(1),
                    another: false,
                },
                SubjectRef::Player(PlayerRef::TargetPlayer),
            ]))
        } else if let Ok(target) = try_parse(ts, parse_subject_ref)
            && ts.eat_word("'s")
        {
            Some(target)
        } else {
            None
        };
        if let Some(target) = target_opt
            && ts.eat_word("name")
        {
            let duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
            return Some((
                vec![Effect::DeleteFirstLetterOfName { target, duration }],
                inherited_actor,
            ));
        }
    }
    ts.restore(cp);

    // `Choose a Magic set` (`World-Bottling Kit`)
    if ts.eat_phrase(&["choose", "a", "magic", "set"]) {
        return Some((vec![Effect::ChooseMagicSet], inherited_actor));
    }
    ts.restore(cp);

    // `note the first letter of its artist's name` (`Abstract Iguanart`)
    if ts.eat_phrase(&["note", "the", "first", "letter", "of", "its"])
        && ts.eat_phrase(&["artist's", "name"])
    {
        return Some((vec![Effect::NoteFirstLetterOfArtistName], inherited_actor));
    }
    ts.restore(cp);

    // `Do nothing` / `~ has no effect` (`Strategy, Schmategy`, `Goblin Tutor`, `Spark Fiend`)
    if ts.eat_phrase(&["do", "nothing"])
        || (ts.eat_tilde() && ts.eat_phrase(&["has", "no", "effect"]))
    {
        return Some((vec![Effect::NoOp], inherited_actor));
    }
    ts.restore(cp);

    // `~ has the indicated effect` (`Strategy, Schmategy`)
    if ts.eat_tilde() && ts.eat_phrase(&["has", "the", "indicated", "effect"]) {
        return Some((vec![Effect::ResolveIndicatedTableEffect], inherited_actor));
    }
    ts.restore(cp);

    // `search your library for the indicated card, reveal it, put it into your hand, then shuffle` (`Goblin Tutor`)
    if ts.eat_phrase(&[
        "search",
        "your",
        "library",
        "for",
        "the",
        "indicated",
        "card",
    ]) {
        let _ = ts.eat_comma();
        let reveal = ts.eat_phrase(&["reveal", "it"]);
        let _ = ts.eat_comma();
        if ts.eat_phrase(&["put", "it", "into", "your", "hand"]) {
            let shuf_cp = ts.checkpoint();
            let shuffle = ts.eat_comma() && ts.eat_phrase(&["then", "shuffle"]);
            if !shuffle {
                ts.restore(shuf_cp);
            }
            return Some((
                vec![Effect::SearchLibraryForIndicatedTableCard {
                    player: PlayerRef::You,
                    reveal,
                    destination: ZoneKind::Hand,
                    shuffle,
                }],
                inherited_actor,
            ));
        }
    }
    ts.restore(cp);

    // `store that result on it` (`Goblin Girder Gang`)
    if ts.eat_phrase(&["store", "that", "result", "on"]) && (ts.eat_word("it") || ts.eat_tilde()) {
        return Some((vec![Effect::StoreDieRollResultOnSource], inherited_actor));
    }
    ts.restore(cp);

    // `Uninstall all results from ~` (`Socketed Sprocketer`)
    if ts.eat_phrase(&["uninstall", "all", "results", "from"]) && ts.eat_tilde() {
        return Some((
            vec![Effect::UninstallAllDieResultsFromSource],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `Install the result on ~` (`Socketed Sprocketer`)
    if ts.eat_phrase(&["install", "the", "result", "on"]) && ts.eat_tilde() {
        return Some((vec![Effect::InstallDieRollResultOnSource], inherited_actor));
    }
    ts.restore(cp);

    // `Choose <N> letters` (`Leading Performance`)
    if ts.eat_word("choose")
        && let Some(n) = ts.next_number(false)
        && let Ok(count) = u8::try_from(n)
        && count > 0
        && ts.eat_any_word(&["letter", "letters"])
    {
        return Some((vec![Effect::ChooseLetters { count }], inherited_actor));
    }
    ts.restore(cp);

    // `~ becomes that card [until end of turn]` (`Standard Procedure`)
    if ts.eat_tilde() && ts.eat_phrase(&["becomes", "that", "card"]) {
        let duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
        return Some((
            vec![Effect::MutateObject {
                subject: SubjectRef::SelfObject,
                mutation: ObjectMutation::BecomeChosenCard,
                duration,
            }],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `toggle ~'s ON/OFF switch` (`Togglodyte`)
    if ts.eat_word("toggle")
        && ts.eat_tilde()
        && ts.eat_word("'s")
        && ts.eat_word("on")
        && matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Slash))
    {
        let _ = ts.next_tok();
        if ts.eat_phrase(&["off", "switch"]) {
            return Some((
                vec![Effect::ToggleSwitch {
                    subject: SubjectRef::SelfObject,
                }],
                inherited_actor,
            ));
        }
    }
    ts.restore(cp);

    // `shuffle your libraries together` (`Split Screen`)
    if ts.eat_phrase(&["shuffle", "your", "libraries", "together"]) {
        return Some((
            vec![Effect::ShuffleLibrariesTogether {
                player: PlayerRef::You,
            }],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `Shuffle ~ and <subject> face down` (`Jalum Grifter`)
    if ts.eat_word("shuffle")
        && ts.eat_tilde()
        && ts.eat_word("and")
        && let Ok(other) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["face", "down"])
    {
        return Some((
            vec![Effect::ShuffleObjectsFaceDown {
                subjects: vec![SubjectRef::SelfObject, other],
            }],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `<player> chooses one of those cards` (`Jalum Grifter`)
    if let Ok(chooser) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["chooses", "one", "of", "those", "cards"])
    {
        return Some((
            vec![Effect::ChooseOneOfFaceDownCards { chooser }],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `Turn the cards face up` (`Jalum Grifter`)
    if ts.eat_phrase(&["turn", "the", "cards", "face", "up"]) {
        return Some((vec![Effect::TurnFaceDownCardsUp], inherited_actor));
    }
    ts.restore(cp);

    // `move [the | that player's] <counter>[!] counter [one numeral to the left | up one]` (`Baron Von Count`, `Water Gun Balloon Game`)
    if ts.eat_word("move") {
        let owner = if ts.eat_word("the") {
            None
        } else if ts.eat_phrase(&["that", "player's"]) {
            Some(PlayerRef::ThatPlayer)
        } else {
            None
        };
        if let Some(cname) = ts.next_word() {
            let mut counter_type = cname.to_ascii_lowercase();
            if matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Bang)) {
                let _ = ts.next_tok();
                counter_type.push('!');
            }
            if ts.eat_word("counter") {
                if ts.eat_phrase(&["one", "numeral", "to", "the", "left"]) {
                    return Some((
                        vec![Effect::MoveCounterOnTrack {
                            counter_type,
                            owner,
                            direction: crate::v2::ir::CounterTrackDirection::Left,
                            steps: 1,
                        }],
                        inherited_actor,
                    ));
                }
                if ts.eat_phrase(&["up", "one"]) {
                    return Some((
                        vec![Effect::MoveCounterOnTrack {
                            counter_type,
                            owner,
                            direction: crate::v2::ir::CounterTrackDirection::Up,
                            steps: 1,
                        }],
                        inherited_actor,
                    ));
                }
            }
        }
    }
    ts.restore(cp);

    // `put that <counter>[!] counter on "<pos>"` / `resets all <counter>[!] counters to "<pos>"` (`Baron Von Count`, `Water Gun Balloon Game`)
    if ts.eat_phrase(&["put", "that"])
        && let Some(cname) = ts.next_word()
    {
        let mut counter_type = cname.to_ascii_lowercase();
        if matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Bang)) {
            let _ = ts.next_tok();
            counter_type.push('!');
        }
        if ts.eat_phrase(&["counter", "on"])
            && let Some(TokenKind::Quoted(raw_pos)) = ts.peek().map(|t| &t.kind).cloned()
        {
            let _ = ts.next_tok();
            let position = raw_pos.trim_end_matches([',', '.']).to_owned();
            if !position.is_empty() {
                return Some((
                    vec![Effect::PutCounterOnTrackPosition {
                        counter_type,
                        owner: None,
                        position,
                        reset_all: false,
                    }],
                    inherited_actor,
                ));
            }
        }
    }
    ts.restore(cp);
    if ts.eat_any_phrase(&[&["resets", "all"], &["reset", "all"]])
        && let Some(cname) = ts.next_word()
    {
        let mut counter_type = cname.to_ascii_lowercase();
        if matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Bang)) {
            let _ = ts.next_tok();
            counter_type.push('!');
        }
        if ts.eat_phrase(&["counters", "to"])
            && let Some(TokenKind::Quoted(raw_pos)) = ts.peek().map(|t| &t.kind).cloned()
        {
            let _ = ts.next_tok();
            let position = raw_pos.trim_end_matches([',', '.']).to_owned();
            if !position.is_empty() {
                return Some((
                    vec![Effect::PutCounterOnTrackPosition {
                        counter_type,
                        owner: None,
                        position,
                        reset_all: true,
                    }],
                    inherited_actor,
                ));
            }
        }
    }
    ts.restore(cp);

    // `destroy target player` (`Baron Von Count`)
    if ts.eat_word("destroy")
        && let Ok(player) = try_parse(ts, parse_player_ref)
    {
        return Some((vec![Effect::DestroyPlayer { player }], inherited_actor));
    }
    ts.restore(cp);

    // `open the "<name>" plot booster` (`Planequake`)
    if ts.eat_phrase(&["open", "the"])
        && let Some(TokenKind::Quoted(name)) = ts.peek().map(|t| &t.kind).cloned()
    {
        let _ = ts.next_tok();
        if ts.eat_phrase(&["plot", "booster"]) && !name.is_empty() {
            return Some((
                vec![Effect::OpenPlotBooster {
                    name: name.to_owned(),
                }],
                inherited_actor,
            ));
        }
    }
    ts.restore(cp);

    // `As the subgame ends, the winner chooses one of the cards they put onto the battlefield as the subgame began and puts it onto the battlefield rather than shuffling it into their library` (`Tug of War`)
    if ts.eat_phrase(&["as", "the", "subgame", "ends"])
        && ts.eat_comma()
        && matches!(
            try_parse(ts, parse_player_ref),
            Ok(PlayerRef::SubgameWinner)
        )
        && parse_subgame_winner_keeps_card_tail(ts)
    {
        return Some((
            vec![Effect::SubgameWinnerKeepsStartingCard],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `put a counter over that type` (`Bucket List`)
    if ts.eat_phrase(&["put", "a", "counter", "over", "that", "type"]) {
        return Some((
            vec![Effect::PutCounterOverSpellTypeOnSource],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `check it off` (`Map to Lorthos's Temple`)
    if ts.eat_phrase(&["check", "it", "off"]) {
        return Some((vec![Effect::CheckOffCompletedObjective], inherited_actor));
    }
    ts.restore(cp);

    // `don't roll dice for ~ during any of your following upkeeps` (`Spark Fiend`)
    if ts.eat_phrase(&["don't", "roll", "dice", "for"])
        && matches!(try_parse(ts, parse_subject_ref), Ok(SubjectRef::SelfObject))
        && ts.eat_phrase(&["during", "any", "of", "your", "following", "upkeeps"])
    {
        return Some((
            vec![Effect::SkipFutureUpkeepDiceRollsForSource],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `note that total` (`Spark Fiend`)
    if ts.eat_phrase(&["note", "that", "total"]) {
        return Some((vec![Effect::NoteDieRollTotal], inherited_actor));
    }
    ts.restore(cp);

    // `<player> [who doesn't control ~] guesses the noted word or an unguessed letter in that word` (`Hangman`)
    if let Ok(player) = try_parse(ts, parse_player_ref) {
        let exclude_controller = ts.eat_phrase(&["who", "doesn't", "control"]) && ts.eat_tilde();
        if ts.eat_word("guesses") && parse_noted_word_or_unguessed_letter(ts) {
            return Some((
                vec![Effect::GuessNotedWordOrLetter {
                    player,
                    exclude_controller,
                }],
                inherited_actor,
            ));
        }
    }
    ts.restore(cp);

    // `Name the exiled face-down cards` (`Memory Test`)
    if ts.eat_word("name")
        && let Ok(target) = try_parse(ts, parse_subject_ref)
        && matches!(
            ts.peek().map(|t| &t.kind),
            None | Some(TokenKind::Comma | TokenKind::Period)
        )
    {
        return Some((
            vec![Effect::NameObjects {
                chooser: PlayerRef::You,
                target,
            }],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `using the first letters of the names of permanents you control, spell a word you haven't spelled this game` (`Goblin Cruciverbalist`)
    if ts.eat_phrase(&[
        "using", "the", "first", "letters", "of", "the", "names", "of",
    ]) && let Ok(flt) = try_parse(ts, parse_object_filter)
        && flt
            == (ObjectFilter {
                any_permanent: true,
                controller: Some(crate::ast::ControllerRelation::You),
                ..ObjectFilter::default()
            })
        && ts.eat_comma()
        && ts.eat_phrase(&["spell", "a", "word"])
    {
        let unused_this_game = ts.eat_phrase(&["you", "haven't", "spelled", "this", "game"]);
        return Some((
            vec![Effect::SpellWordFromPermanentInitials {
                controller: PlayerRef::You,
                unused_this_game,
            }],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `~ becomes the colors of your choice [until end of turn]` (`Greater Morphling`)
    if ts.eat_tilde() && ts.eat_phrase(&["becomes", "the", "colors", "of", "your", "choice"]) {
        let duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
        return Some((
            vec![Effect::MutateObject {
                subject: SubjectRef::SelfObject,
                mutation: ObjectMutation::BecomeColorsOfChoice,
                duration,
            }],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `~'s expansion symbol becomes the symbol of your choice [until end of turn]` (`Greater Morphling`)
    if ts.eat_tilde()
        && ts.eat_phrase(&[
            "'s",
            "expansion",
            "symbol",
            "becomes",
            "the",
            "symbol",
            "of",
            "your",
            "choice",
        ])
    {
        let duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
        return Some((
            vec![Effect::MutateObject {
                subject: SubjectRef::SelfObject,
                mutation: ObjectMutation::BecomeExpansionSymbolOfChoice,
                duration,
            }],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `~'s art becomes by the artist of your choice [until end of turn]` (`Greater Morphling`)
    if ts.eat_tilde()
        && ts.eat_phrase(&[
            "'s", "art", "becomes", "by", "the", "artist", "of", "your", "choice",
        ])
    {
        let duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
        return Some((
            vec![Effect::MutateObject {
                subject: SubjectRef::SelfObject,
                mutation: ObjectMutation::SetArtist {
                    artist: crate::v2::ir::ArtistSpec::OfYourChoice,
                },
                duration,
            }],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `that card becomes ~'s back face and that back face has nightbound` (`Werewhat`)
    if let Ok(source) = try_parse(ts, parse_subject_ref)
        && ts.eat_word("becomes")
        && ts.eat_tilde()
        && ts.eat_phrase(&["'s", "back", "face", "and"])
        && ts.eat_phrase(&["that", "back", "face", "has", "nightbound"])
    {
        return Some((
            vec![Effect::BecomeBackFaceWithNightbound { source }],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `[Until end of turn,] <flt> lose all <chars> and become <colors> <types> named <Name> that cost <cost> with "<quoted>"` (`Bombardment`)
    {
        let until_eot = ts.eat_phrase(&["until", "end", "of", "turn"]) && ts.eat_comma();
        if let Ok(flt) = try_parse(ts, crate::v2::filter::parse_object_filter)
            && !flt.is_empty()
            && ts.eat_phrase(&["lose", "all"])
        {
            let (mut lost_types, mut lost_costs, mut lost_names, mut lost_abilities) =
                (false, false, false, false);
            loop {
                let ccp = ts.checkpoint();
                if ts.eat_phrase(&["card", "types"]) {
                    lost_types = true;
                } else if ts.eat_word("costs") {
                    lost_costs = true;
                } else if ts.eat_word("names") {
                    lost_names = true;
                } else if ts.eat_word("abilities") {
                    lost_abilities = true;
                } else {
                    ts.restore(ccp);
                    break;
                }
                let sep = ts.checkpoint();
                let had_comma = ts.eat_comma();
                let had_and = ts.eat_word("and");
                if !had_comma && !had_and {
                    ts.restore(sep);
                    break;
                }
                if ts
                    .peek_word()
                    .is_some_and(|w| w.eq_ignore_ascii_case("become"))
                {
                    ts.restore(sep);
                    break;
                }
            }
            let lose_all_other_characteristics =
                lost_types && lost_costs && lost_names && lost_abilities;
            if lose_all_other_characteristics && ts.eat_phrase(&["and", "become"]) {
                let mut colors = crate::ast::ColorMask::default();
                while let Some(w) = ts.peek_word()
                    && let Some(c) = crate::vocab::lookup_color(&w.to_ascii_lowercase())
                {
                    colors = colors.union(c);
                    ts.next_word();
                }
                let mut card_types = crate::ast::CardTypeMask::default();
                while let Some(w) = ts.peek_word()
                    && let Some(ct) = crate::vocab::lookup_card_type(&w.to_ascii_lowercase())
                {
                    card_types = card_types.union(ct);
                    ts.next_word();
                }
                let face_type_line = if card_types == crate::ast::CardTypeMask::SORCERY {
                    Some("Sorcery")
                } else if card_types == crate::ast::CardTypeMask::INSTANT {
                    Some("Instant")
                } else {
                    None
                };
                if let Some(type_line) = face_type_line
                    && ts.eat_word("named")
                    && let Some(name) =
                        crate::v2::static_ability::cond_ext::parse_card_name_words(ts)
                    && ts.eat_phrase(&["that", "cost"])
                    && let Some(mana_cost) = ts.eat_mana_cost()
                    && ts.eat_word("with")
                    && let Some(quoted) = ts.next_quoted()
                    && let Ok(face) = super::compile_quoted_face(ts, &name, type_line, quoted)
                    && !face.spell_effects.is_empty()
                {
                    let duration = if until_eot {
                        Duration::UntilEndOfTurn
                    } else {
                        Duration::Permanent
                    };
                    return Some((
                        vec![Effect::TransformOwnedCards {
                            filter: Box::new(flt),
                            duration,
                            colors,
                            card_types,
                            name,
                            mana_cost,
                            granted_effects: face.spell_effects,
                            lose_all_other_characteristics,
                        }],
                        inherited_actor,
                    ));
                }
            }
        }
    }
    ts.restore(cp);

    // `name <subject>` (`A Girl and Her Dogs`: `... and name it`)
    if ts.eat_word("name")
        && let Ok(subj) = try_parse(ts, parse_subject_ref)
    {
        return Some((vec![Effect::NameObject(subj)], inherited_actor));
    }
    ts.restore(cp);

    // `[you] open a sealed Magic booster pack[, reveal the cards, and put one of them into your hand]` (`Booster Tutor`, `Opening Ceremony`)
    {
        let explicit_actor = if ts.eat_word("you") {
            Some(PlayerRef::You)
        } else {
            None
        };
        if ts.eat_phrase(&["open", "a", "sealed", "magic", "booster", "pack"]) {
            let tail_cp = ts.checkpoint();
            let reveal_and_take_one = if ts.eat_comma()
                && ts.eat_phrase(&["reveal", "the", "cards"])
                && ts.eat_comma()
                && ts.eat_phrase(&["and", "put", "one", "of", "them"])
                && ts.eat_word("into")
                && let Ok(z) = try_parse(ts, parse_zone_ref)
                && z.zone == crate::v2::ir::ZoneKind::Hand
            {
                true
            } else {
                ts.restore(tail_cp);
                false
            };
            return Some((
                vec![Effect::OpenSealedBoosterPack {
                    player: explicit_actor.unwrap_or(actor),
                    reveal_and_take_one,
                }],
                explicit_actor.or(inherited_actor),
            ));
        }
    }
    ts.restore(cp);

    // `Add or subtract <N> [or <same N word>] from a number or number word on <target> [until end of turn]` (`More or Less`, `Very Cryptic Command`)
    if ts.eat_phrase(&["add", "or", "subtract"])
        && let Some(n) = ts.next_number(false)
        && let Ok(delta) = i8::try_from(n)
    {
        let word_cp = ts.checkpoint();
        if !(ts.eat_word("or") && ts.next_number(false) == Some(n)) {
            ts.restore(word_cp);
        }
        if ts.eat_phrase(&["from", "a", "number", "or", "number", "word", "on"])
            && let Ok(target) = try_parse(ts, parse_subject_ref)
        {
            let duration = parse_trailing_duration(ts).unwrap_or(Duration::Instant);
            return Some((
                vec![Effect::AdjustTextNumber {
                    target,
                    delta,
                    duration,
                }],
                inherited_actor,
            ));
        }
    }
    ts.restore(cp);

    // `Change the text of <target> by replacing all instances of + with -, and vice versa[, until end of turn]` (`Magical Hacker`)
    if ts.eat_phrase(&["change", "the", "text", "of"])
        && let Ok(target) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["by", "replacing", "all", "instances", "of"])
        && matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Plus))
    {
        ts.next_tok();
        if ts.eat_word("with") && matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Minus)) {
            ts.next_tok();
            let _ = ts.eat_comma();
            if ts.eat_phrase(&["and", "vice", "versa"]) {
                let _ = ts.eat_comma();
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::Instant);
                return Some((
                    vec![Effect::SwapPlusMinusInText { target, duration }],
                    inherited_actor,
                ));
            }
        }
    }
    ts.restore(cp);

    // `Switch <flt> [or ~] in your hand with one on the battlefield` (`Mary O'Kill`)
    if ts.eat_word("switch")
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && !flt.is_empty()
    {
        let self_cp = ts.checkpoint();
        let include_self = if ts.eat_word("or") && ts.eat_tilde() {
            let _ = ts.eat_phrase(&["in", "your", "hand"]);
            true
        } else {
            ts.restore(self_cp);
            false
        };
        if ts.eat_phrase(&["with", "one", "on", "the", "battlefield"]) {
            return Some((
                vec![Effect::SwitchHandWithBattlefield {
                    player: actor,
                    filter: Box::new(flt),
                    include_self,
                }],
                inherited_actor,
            ));
        }
    }
    ts.restore(cp);

    // `Ban a card other than a basic land card for the rest of the match` (`Look at Me, I'm the DCI`)
    if ts.eat_phrase(&["ban", "a", "card"]) {
        let exclude_basic_lands = ts.eat_phrase(&["other", "than", "a", "basic", "land", "card"]);
        if ts.eat_phrase(&["for", "the", "rest", "of", "the", "match"]) {
            return Some((
                vec![Effect::BanCardForMatch {
                    player: actor,
                    exclude_basic_lands,
                }],
                inherited_actor,
            ));
        }
    }
    ts.restore(cp);

    // `<player> chooses whether <subj> attacks this turn` (`Dumb Ass`)
    if let Ok(chooser) = try_parse(ts, parse_player_ref)
        && ts.eat_any_word(&["chooses", "choose"])
        && ts.eat_word("whether")
        && let Ok(creature) = try_parse(ts, parse_subject_ref)
        && ts.eat_any_word(&["attacks", "attack"])
    {
        let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
        return Some((
            vec![Effect::PlayerChoosesWhetherAttacks {
                chooser,
                creature,
                duration,
            }],
            Some(chooser),
        ));
    }
    ts.restore(cp);

    // `Any other commanders <player> have/has are no longer <possessive> commander` (`You're in Command`)
    if ts.eat_phrase(&["any", "other", "commanders"])
        && let Ok(player) = try_parse(ts, parse_player_ref)
        && ts.eat_any_word(&["have", "has"])
        && ts.eat_phrase(&["are", "no", "longer"])
        && ts.eat_any_word(&["your", "their"])
        && ts.eat_word("commander")
    {
        return Some((vec![Effect::RemoveOtherCommanders(player)], inherited_actor));
    }
    ts.restore(cp);

    // `<subj> becomes your commander` (`You're in Command`)
    if let Ok(subj) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["becomes", "your", "commander"])
    {
        return Some((
            vec![mutate_obj(
                subj,
                ObjectMutation::BecomeCommander(PlayerRef::You),
                Duration::Permanent,
            )],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `<subj> becomes a copy of <CardName>` (`Transcantation`)
    if let Ok(subj) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["becomes", "a", "copy", "of"])
        && let Some(card_name) = crate::v2::static_ability::cond_ext::parse_card_name_words(ts)
    {
        let duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
        return Some((
            vec![mutate_obj(
                subj,
                ObjectMutation::BecomeCopyOfNamedCard { card_name },
                duration,
            )],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    if let Some(res) = try_parse_tabletop_exotic_clause(ts, inherited_actor) {
        return Some(res);
    }

    None
}

fn try_parse_tabletop_exotic_clause(
    ts: &mut TokenStream<'_>,
    inherited_actor: Option<PlayerRef>,
) -> Option<(Vec<Effect>, Option<PlayerRef>)> {
    let cp = ts.checkpoint();

    // Two-player tabletop contests (`Eye to Eye`, `Face to Face`, `Head to Head`, `Mouth to Mouth`, `Side to Side`):
    // `You and <opponent> (have a staring contest | play a best two-out-of-three Rock, Paper, Scissors match |
    //  play Seven Questions with <subj> | have a breath-holding contest | arm-wrestle)`
    if ts.eat_phrase(&["you", "and"])
        && let Ok(opponent) = try_parse(ts, parse_player_ref)
    {
        let kind = if ts.eat_phrase(&["have", "a", "staring", "contest"]) {
            Some(crate::v2::ir::TabletopContestKind::StaringContest)
        } else if ts.eat_phrase(&["have", "a", "breath-holding", "contest"]) {
            Some(crate::v2::ir::TabletopContestKind::BreathHoldingContest)
        } else if ts.eat_word("arm-wrestle") {
            Some(crate::v2::ir::TabletopContestKind::ArmWrestle)
        } else if ts.eat_phrase(&["play", "a", "best", "two-out-of-three", "rock"])
            && ts.eat_comma()
            && ts.eat_word("paper")
            && ts.eat_comma()
            && ts.eat_phrase(&["scissors", "match"])
        {
            Some(crate::v2::ir::TabletopContestKind::RockPaperScissorsBestOfThree)
        } else if ts.eat_phrase(&["play", "seven", "questions", "with"])
            && let Ok(card) = try_parse(ts, parse_subject_ref)
        {
            Some(crate::v2::ir::TabletopContestKind::SevenQuestions {
                card: Box::new(card),
            })
        } else {
            None
        };
        if let Some(kind) = kind {
            return Some((
                vec![Effect::TabletopContest {
                    challenger: PlayerRef::You,
                    opponent,
                    kind,
                }],
                Some(PlayerRef::You),
            ));
        }
    }
    ts.restore(cp);

    // `Neither player may advise <player> until the end of that turn` (`Kindslaver`)
    if ts.eat_phrase(&["neither", "player", "may", "advise"])
        && let Ok(target) = try_parse(ts, parse_player_ref)
    {
        let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
        return Some((
            vec![Effect::PreventAdvice { target, duration }],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `without speaking or indicating any specific creature, pantomime to <bystander>, then they choose <flt>` (`Ticking Mime Bomb`)
    if eat_without_speaking_lead(ts)
        && ts.eat_comma()
        && ts.eat_phrase(&["pantomime", "to"])
        && matches!(
            try_parse(ts, parse_player_ref),
            Ok(PlayerRef::PersonOutsideTheGame)
        )
        && ts.eat_comma()
        && ts.eat_phrase(&["then", "they", "choose"])
        && let Ok(filter) = try_parse(ts, parse_object_filter)
    {
        return Some((
            vec![Effect::AskPersonOutsideTheGame {
                prompt: crate::v2::ir::BystanderPromptKind::ChooseObject {
                    filter: Box::new(filter),
                    criteria: crate::v2::ir::BystanderSelectionCriteria::AfterPantomime,
                },
            }],
            Some(PlayerRef::You),
        ));
    }
    ts.restore(cp);

    // `They guess a word` (`Guess Your Fate`)
    if ts.eat_phrase(&["they", "guess", "a", "word"]) {
        return Some((
            vec![Effect::AskPersonOutsideTheGame {
                prompt: crate::v2::ir::BystanderPromptKind::GuessWord,
            }],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `<subj> has no effect` (`Falling Star`)
    if let Ok(subj) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["has", "no", "effect"])
    {
        return Some((vec![Effect::HasNoEffect(subj)], inherited_actor));
    }
    ts.restore(cp);

    // `the token has <kws>` (`Applejack`) — require EOF so `the token has "<q1>" and "<q2>"` is not intercepted.
    if ts.eat_phrase(&["the", "token", "has"])
        && let Ok((kws, _)) = try_parse(ts, crate::v2::keywords::parse_keyword_list)
        && !kws.is_empty()
        && ts.is_eof()
    {
        return Some((
            vec![Effect::MutateObject {
                subject: SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::ThatToken),
                mutation: ObjectMutation::GrantKeywords(kws),
                duration: Duration::Permanent,
            }],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `It must be represented by a unique hand and two fingers at all times, or it ceases to exist` (`Handy Dandy Clone Machine`)
    if let Ok(subject) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["must", "be", "represented", "by"])
        && eat_unique_hand_and_two_fingers_tail(ts)
    {
        return Some((
            vec![Effect::RequirePhysicalRepresentation {
                subject: Box::new(subject),
                representation: crate::v2::ir::PhysicalRepresentation::UniqueHandAndTwoFingers,
                cease_to_exist_otherwise: true,
            }],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `For each Magic-branded item you're wearing, roll an additional six-sided die` (`Souvenir T-Shirt`)
    if ts.eat_phrase(&["for", "each", "magic-branded", "item"])
        && ts.eat_phrase(&["you're", "wearing"])
        && ts.eat_comma()
        && let Some(sides) = parse_roll_additional_die_clause(ts)
    {
        return Some((
            vec![Effect::RollAdditionalDicePer {
                player: PlayerRef::You,
                sides,
                count: ValueExpr::MagicBrandedItemsWorn {
                    player: PlayerRef::You,
                },
            }],
            Some(PlayerRef::You),
        ));
    }
    ts.restore(cp);

    // `For each die, <body...>` (`Ol' Buzzbark`)
    if ts.eat_phrase(&["for", "each", "die"])
        && ts.eat_comma()
        && let Ok(body) = try_parse(ts, super::parse_sentence_top)
    {
        return Some((vec![Effect::ForEachPhysicalDie { body }], inherited_actor));
    }
    ts.restore(cp);

    // `One at a time, throw <N> cards you own from outside the game onto the playing area from a distance of [at least] <N> feet` (`Knife and Death`)
    if ts.eat_phrase(&["one", "at", "a", "time"])
        && ts.eat_comma()
        && ts.eat_any_word(&["throw", "throws"])
        && let Some((source, onto, min_distance_feet)) =
            super::player_verbs::parse_throw_outside_cards_tail(ts)
    {
        return Some((
            vec![Effect::PhysicalThrowCards {
                player: PlayerRef::You,
                source,
                onto,
                one_at_a_time: true,
                min_distance_feet,
            }],
            Some(PlayerRef::You),
        ));
    }
    ts.restore(cp);

    // `You can't repeat a song` (`Clam Session`)
    if ts.eat_phrase(&["you", "can't", "repeat", "a", "song"]) {
        return Some((
            vec![Effect::TabletopRestriction(
                crate::v2::ir::TabletopRestrictionKind::CantRepeatSong,
            )],
            Some(PlayerRef::You),
        ));
    }
    ts.restore(cp);

    // `Using a mobile device, take a picture of <target>` (`Mobile Clone`)
    if ts.eat_phrase(&["using", "a", "mobile", "device"])
        && ts.eat_comma()
        && ts.eat_phrase(&["take", "a", "picture", "of"])
        && let Ok(target) = try_parse(ts, parse_subject_ref)
    {
        return Some((
            vec![Effect::TakePictureOf {
                player: PlayerRef::You,
                target: Box::new(target),
            }],
            Some(PlayerRef::You),
        ));
    }
    ts.restore(cp);

    // `That device enters as a token that's a photocopy of the pictured creature` (`Mobile Clone`)
    if ts.eat_phrase(&["that", "device", "enters", "as", "a", "token"])
        && eat_photocopy_of_pictured_creature_tail(ts)
    {
        return Some((vec![Effect::MobileDeviceEntersAsPhotocopy], inherited_actor));
    }
    ts.restore(cp);

    // `When that card falls or touches another card, <body...>` (`Plate Spinning`)
    if ts.eat_phrase(&[
        "when", "that", "card", "falls", "or", "touches", "another", "card",
    ]) && ts.eat_comma()
        && let Ok(body) = try_parse(ts, super::parse_sentence_top)
    {
        return Some((
            vec![Effect::DelayedPhysicalBalanceTrigger {
                subject: crate::v2::ir::PhysicalBalanceSubject::ThatCardFallsOrTouchesAnother,
                body,
            }],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    // `If you do and (your opponent | they) guessed wrong, <body...>` (`Everythingamajig`, `My First Tome`)
    if ts.eat_phrase(&["if", "you", "do", "and"])
        && ts.eat_any_phrase(&[
            &["your", "opponent", "guessed", "wrong"],
            &["they", "guessed", "wrong"],
        ])
        && ts.eat_comma()
        && let Ok(then_body) = try_parse(ts, super::parse_sentence_top)
    {
        return Some((
            vec![Effect::IfPrevious {
                succeeded: true,
                body: vec![Effect::BranchCondition {
                    condition: ConditionExpr::OpponentGuessedWrong,
                    then_body,
                    else_body: Vec::new(),
                }],
            }],
            inherited_actor,
        ));
    }
    ts.restore(cp);

    None
}

fn eat_without_speaking_lead(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["without", "speaking", "or", "indicating"])
        && ts.eat_phrase(&["any", "specific", "creature"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_adjustable_target(ts: &mut TokenStream<'_>) -> Option<crate::v2::ir::AdjustableTarget> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["target", "creature's", "power"]) {
        return Some(crate::v2::ir::AdjustableTarget::TargetCreaturePower);
    }
    if ts.eat_phrase(&["target", "player's", "life", "total"]) {
        return Some(crate::v2::ir::AdjustableTarget::TargetPlayerLifeTotal);
    }
    if ts.eat_phrase(&["target", "die", "roll's", "result"]) {
        return Some(crate::v2::ir::AdjustableTarget::TargetDieRollResult);
    }
    ts.restore(cp);
    None
}

fn parse_also_wins_match(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["also", "wins", "the", "match"])
}

fn try_eat_stage4c_player(ts: &mut TokenStream<'_>) -> Option<PlayerRef> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["the", "player", "who", "revealed", "the", "fewest", "items"]) {
        let _ = ts.eat_word("then");
        return Some(PlayerRef::EachPlayerWithFewest);
    }
    if let Ok(player) = crate::v2::filter::parse_player_ref(ts)
        && matches!(
            player,
            PlayerRef::Targeted { .. }
                | PlayerRef::OtherChosenPlayer
                | PlayerRef::PlayerWhoseTurnItIs
                | PlayerRef::AnyOtherPlayer
                | PlayerRef::TiedPlayers
                | PlayerRef::EachPlayerWithHighest
                | PlayerRef::EachPlayerNotLowest
        )
    {
        return Some(player);
    }
    ts.restore(cp);
    if ts.eat_phrase(&["the", "player"]) {
        if !ts
            .peek_word()
            .is_some_and(|w| w.eq_ignore_ascii_case("who") || w.eq_ignore_ascii_case("whose"))
        {
            return Some(PlayerRef::ThatPlayer);
        }
        ts.restore(cp);
    }
    if ts.eat_word("each") {
        return Some(PlayerRef::ThosePlayers);
    }
    None
}

/// Parse trailing `, but not more [life] than <cap1>[, <cap2>]*[,] or <capk>` (`Drain Life`, `Soul Burn`)
/// and wrap the last `AdjustLife` effect's `amount` in `ValueExpr::CappedBy`.
pub(super) fn try_apply_life_cap_suffix(ts: &mut TokenStream<'_>, effects: &mut [Effect]) -> bool {
    let cp = ts.checkpoint();
    if !ts.eat_comma() || !ts.eat_phrase(&["but", "not", "more"]) {
        ts.restore(cp);
        return false;
    }
    let _ = ts.eat_word("life");
    if !ts.eat_word("than") {
        ts.restore(cp);
        return false;
    }
    let mut caps = Vec::new();
    loop {
        if !caps.is_empty() {
            let scp = ts.checkpoint();
            let had_comma = ts.eat_comma();
            let had_or = ts.eat_word("or");
            if !had_comma && !had_or {
                ts.restore(scp);
                break;
            }
        }
        let ccp = ts.checkpoint();
        let cap_opt = if ts.eat_phrase(&["the", "amount", "of"])
            && let Some(sym) = ts.next_mana()
            && ts.eat_phrase(&["spent", "on", "x"])
        {
            Some(ValueExpr::ManaSymbolSpentOnX(sym))
        } else if ts.eat_phrase(&["the", "player's", "life", "total", "before"])
            && ts.eat_phrase(&["the", "damage", "was", "dealt"])
        {
            Some(ValueExpr::LifeTotalBeforeDamage(Box::new(
                SubjectRef::Player(PlayerRef::ThatPlayer),
            )))
        } else if ts.eat_phrase(&["the", "planeswalker's", "loyalty", "before"])
            && ts.eat_phrase(&["the", "damage", "was", "dealt"])
        {
            Some(ValueExpr::LoyaltyBeforeDamage(Box::new(
                SubjectRef::Anaphora(AnaphoraRef::ThatPermanent),
            )))
        } else if ts.eat_phrase(&["the", "creature's", "toughness"]) {
            Some(ValueExpr::ObjectStat {
                subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::ThatCreature)),
                stat: StatKind::Toughness,
            })
        } else {
            ts.restore(ccp);
            try_parse(ts, parse_value_expr).ok()
        };
        if let Some(cap) = cap_opt {
            caps.push(cap);
        } else {
            ts.restore(cp);
            return false;
        }
        if ts.is_eof() {
            break;
        }
    }
    if caps.is_empty() || !ts.is_eof() {
        ts.restore(cp);
        return false;
    }
    if let Some(Effect::AdjustLife { amount, .. }) = effects.last_mut() {
        let prev = std::mem::replace(amount, ValueExpr::Const(0));
        *amount = ValueExpr::CappedBy {
            expr: Box::new(prev),
            caps,
        };
        return true;
    }
    ts.restore(cp);
    false
}

/// Parse trailing `up to <N> times` on a `PayCost` effect (`Hawkeye`, `Tranquil Frillback`).
pub(super) fn try_apply_up_to_times_suffix(
    ts: &mut TokenStream<'_>,
    effects: &mut [Effect],
) -> bool {
    let cp = ts.checkpoint();
    if !ts.eat_phrase(&["up", "to"]) {
        return false;
    }
    let Some(max) = ts.next_number(false).and_then(|n| u8::try_from(n).ok()) else {
        ts.restore(cp);
        return false;
    };
    if !ts.eat_word("times") || !ts.is_eof() {
        ts.restore(cp);
        return false;
    }
    fn wrap_pay_cost(effs: &mut [Effect], max: u8) -> bool {
        for eff in effs.iter_mut().rev() {
            match eff {
                Effect::MutatePlayer {
                    mutation: PlayerMutation::PayCost(cost),
                    ..
                } => {
                    let inner = std::mem::replace(cost, Cost::PayAnyAmountMana);
                    *cost = Cost::PayCostUpToTimes {
                        cost: Box::new(inner),
                        max,
                    };
                    return true;
                }
                Effect::Optional { body, .. } => {
                    if wrap_pay_cost(body, max) {
                        return true;
                    }
                }
                _ => {}
            }
        }
        false
    }
    if wrap_pay_cost(effects, max) {
        true
    } else {
        ts.restore(cp);
        false
    }
}

/// Parse trailing `as a non-Aura enchantment` (`Takklemaggot`) or `before it fights` (`Savage Punch`).
pub(super) fn try_apply_trailing_sentence_modifier(
    ts: &mut TokenStream<'_>,
    effects: &mut Vec<Effect>,
) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["as", "a", "non-aura", "enchantment"]) && ts.is_eof() {
        effects.push(mutate_obj(
            SubjectRef::SelfObject,
            ObjectMutation::EnterAsNonAuraEnchantment,
            Duration::Permanent,
        ));
        return true;
    }
    ts.restore(cp);
    if ts.eat_phrase(&["before", "it", "fights"])
        && ts.is_eof()
        && let Some(eff) = effects.pop()
    {
        effects.push(Effect::BeforePriorFight(vec![eff]));
        return true;
    }
    ts.restore(cp);
    // `that attack <tgt> [this turn] if able` (`Furygale Flocking`)
    if ts.eat_phrase(&["that", "attack"])
        && let Ok(tgt) = try_parse(ts, parse_subject_ref)
    {
        let dur = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
        if ts.eat_phrase(&["if", "able"]) && ts.is_eof() {
            effects.push(mutate_obj(
                SubjectRef::Anaphora(AnaphoraRef::Them),
                ObjectMutation::AttackingTarget(Box::new(tgt)),
                dur,
            ));
            return true;
        }
    }
    ts.restore(cp);
    // `and all [activated and] triggered abilities of <src>` (`The Book of Vile Darkness`)
    let scope_opt = if ts.eat_phrase(&[
        "and",
        "all",
        "activated",
        "and",
        "triggered",
        "abilities",
        "of",
    ]) {
        Some(crate::v2::ir::AbilityCopyScope::ActivatedAndTriggered)
    } else if ts.eat_phrase(&["and", "all", "triggered", "abilities", "of"]) {
        Some(crate::v2::ir::AbilityCopyScope::TriggeredOnly)
    } else {
        None
    };
    if let Some(scope) = scope_opt
        && let Ok(source) = try_parse(ts, parse_subject_ref)
        && ts.is_eof()
    {
        let subject_opt = match effects.last() {
            Some(Effect::CreateToken { .. }) => Some(SubjectRef::Anaphora(AnaphoraRef::ThatToken)),
            Some(Effect::MutateObject { subject, .. }) => Some(subject.clone()),
            _ => None,
        };
        if let Some(subject) = subject_opt {
            effects.push(apply_continuous(
                StaticAbility::HasAbilitiesOf {
                    subject,
                    source,
                    scope,
                    exclude_loyalty: false,
                },
                Duration::Permanent,
            ));
            return true;
        }
    }
    ts.restore(cp);
    // `by one of those <flt> this turn[, rounded (up|down)]` (`Backdraft` fallback if split)
    if ts.eat_phrase(&["by", "one", "of", "those"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && ts.eat_phrase(&["this", "turn"])
    {
        let rounding = eat_rounding(ts, Rounding::Down);
        if ts.is_eof() {
            for eff in effects.iter_mut() {
                if let Effect::DealDamage { amount, .. } = eff {
                    match amount {
                        ValueExpr::Div {
                            expr,
                            rounding: existing_rounding,
                            ..
                        } if matches!(
                            expr.as_ref(),
                            ValueExpr::DamageDealtToSubjectThisTurn { .. }
                        ) =>
                        {
                            **expr = ValueExpr::DamageDealtBySourceThisTurn {
                                source: Box::new(flt),
                                single_source: true,
                            };
                            *existing_rounding = rounding;
                            return true;
                        }
                        ValueExpr::DamageDealtToSubjectThisTurn { .. } => {
                            *amount = ValueExpr::DamageDealtBySourceThisTurn {
                                source: Box::new(flt),
                                single_source: true,
                            };
                            return true;
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    ts.restore(cp);
    // `that shares a color with (the mana spent on this activation cost | <subj>)` refining trailing `PreventDamage` source
    if matches!(effects.last(), Some(Effect::PreventDamage { .. }))
        && ts.eat_phrase(&["that", "shares", "a", "color", "with"])
    {
        let pred_opt = if ts.eat_any_phrase(&[
            &["the", "mana", "spent", "on", "this", "activation", "cost"],
            &["the", "mana", "spent", "to", "activate", "this", "ability"],
            &["the", "mana", "spent", "to", "cast", "it"],
        ]) {
            Some(crate::v2::ir::FilterPredicate::SharesColorWithManaSpent)
        } else if let Ok(reference) = try_parse(ts, parse_subject_ref) {
            Some(crate::v2::ir::FilterPredicate::SharesPropertyWith {
                property: crate::v2::ir::SharedProperty::Color,
                reference: Box::new(reference),
                negated: false,
            })
        } else {
            None
        };
        if let Some(pred) = pred_opt
            && ts.is_eof()
            && let Some(Effect::PreventDamage { source, .. }) = effects.last_mut()
        {
            match source {
                Some(SubjectRef::Group(flt) | SubjectRef::All(flt)) => {
                    flt.predicates.push(pred);
                }
                _ => {
                    *source = Some(SubjectRef::Group(Box::new(ObjectFilter {
                        predicates: vec![pred],
                        ..Default::default()
                    })));
                }
            }
            return true;
        }
    }
    // Trailing `unless <cond>` (`Orcish Paratroopers`, `Goblin S.W.A.T. Team`)
    if ts.eat_word("unless")
        && let Ok(cond) = try_parse(ts, parse_condition)
        && ts.is_eof()
        && !effects.is_empty()
    {
        let body = std::mem::take(effects);
        effects.push(Effect::Unless {
            body,
            payer: None,
            cost: None,
            condition: Some(cond),
        });
        return true;
    }
    ts.restore(cp);

    // Trailing `when your head stops touching the table` (`Skull Saucer`)
    if ts.eat_phrase(&["when", "your", "head", "stops", "touching", "the", "table"])
        && ts.is_eof()
        && !effects.is_empty()
    {
        let body = std::mem::take(effects);
        effects.push(Effect::DelayedTrigger {
            trigger: crate::v2::ir::DelayedTriggerKind::Event(crate::v2::ir::TriggerSpec {
                events: vec![crate::v2::ir::TriggerEvent::PhysicalTouch {
                    actor: PlayerRef::You,
                    body_part: crate::v2::ir::PhysicalBodyPart::HeadOnTable,
                    target: Box::new(SubjectRef::SelfObject),
                    negated: true,
                }],
                intervening_if: None,
                trigger_time_cond: None,
            }),
            body,
        });
        return true;
    }
    ts.restore(cp);
    false
}

/// Parse trailing `whenever <player> casts a spell` (`Nuka-Nuke Launcher`).
pub(super) fn try_parse_trailing_whenever(ts: &mut TokenStream<'_>) -> Option<Vec<Effect>> {
    let w_idx = super::find_top_level_word(ts.tokens, ts.pos, "whenever")?;
    if w_idx <= ts.pos {
        return None;
    }
    let body_slice = &ts.tokens[ts.pos..w_idx];
    let trig_slice = &ts.tokens[w_idx + 1..];
    let mut trig_ts = ts.sub_stream(trig_slice, ParseStage::Effect);
    let caster = try_parse(&mut trig_ts, parse_player_ref).ok()?;
    if !trig_ts.eat_any_word(&["cast", "casts"])
        || !trig_ts.eat_phrase(&["a", "spell"])
        || !trig_ts.is_eof()
    {
        return None;
    }
    let mut body_ts = ts.sub_stream(body_slice, ParseStage::Effect);
    let body = parse_clause_seq(&mut body_ts, None).ok()?;
    if !body_ts.is_eof() || body.is_empty() {
        return None;
    }
    ts.commit_substream_eof(ts.tokens.len(), &trig_ts);
    Some(vec![Effect::DelayedTrigger {
        trigger: DelayedTriggerKind::Event(TriggerSpec {
            events: vec![TriggerEvent::SpellCast {
                caster,
                spell: None,
                from_outside_hand: false,
            }],
            intervening_if: None,
            trigger_time_cond: None,
        }),
        body,
    }])
}

fn parse_pt_each_equal_to_its_result(ts: &mut TokenStream<'_>) -> PResult<bool> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["power", "and", "toughness", "each", "equal", "to"])
        && ts.eat_phrase(&["its", "result"])
    {
        return Ok(true);
    }
    ts.restore(cp);
    Ok(false)
}

fn parse_next_sprocket_crank_tail(ts: &mut TokenStream<'_>) -> PResult<bool> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["your", "contraption", "deck's", "next", "sprocket"])
        && ts.eat_word("and")
        && parse_crank_sprocket_contraptions(ts)?
    {
        return Ok(true);
    }
    ts.restore(cp);
    Ok(false)
}

fn parse_crank_sprocket_contraptions(ts: &mut TokenStream<'_>) -> PResult<bool> {
    let cp = ts.checkpoint();
    if ts.eat_word("crank")
        && ts.eat_phrase(&["any", "number", "of", "that", "sprocket's"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
        && flt.subtypes.iter().any(|s| s == "Contraption")
    {
        return Ok(true);
    }
    ts.restore(cp);
    Ok(false)
}

fn parse_back_to_back_sleeve_tail(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["and", "put"])
        && matches!(
            try_parse(ts, parse_subject_ref),
            Ok(SubjectRef::Anaphora(AnaphoraRef::Them))
        )
        && ts.eat_phrase(&["back-to-back", "in", "the", "same", "sleeve"])
        && parse_either_card_in_front(ts)
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_either_card_in_front(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["with", "either", "card", "in", "front"]) {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_n_digit_word(ts: &mut TokenStream<'_>) -> Option<u32> {
    let cp = ts.checkpoint();
    if let Some(w) = ts.next_word()
        && let Some(num_str) = w.strip_suffix("-digit")
        && let Ok(n) = num_str.parse::<u32>()
    {
        return Some(n);
    }
    ts.restore(cp);
    if let Some(n) = ts.next_number(false)
        && let Ok(count) = u32::try_from(n)
    {
        if matches!(
            ts.peek().map(|t| &t.kind),
            Some(crate::v2::lexer::TokenKind::Minus)
        ) {
            ts.next_tok();
        }
        if ts.eat_word("digit") {
            return Some(count);
        }
    }
    ts.restore(cp);
    None
}

fn parse_left_or_right_of_volcano(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["to", "the", "left", "or", "right", "of", "the", "volcano"]) {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_subgame_starting_permanents_tail(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if let Ok(flt) = try_parse(ts, parse_object_filter)
        && flt.any_permanent
        && flt.flags == crate::v2::ir::FilterFlags::DIFFERENT_NAMES
        && flt
            == (ObjectFilter {
                any_permanent: true,
                any_card: flt.any_card,
                flags: crate::v2::ir::FilterFlags::DIFFERENT_NAMES,
                ..ObjectFilter::default()
            })
        && ts.eat_phrase(&["from", "their", "main-game", "library"])
        && ts.eat_phrase(&["on", "the", "battlefield"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_subgame_winner_keeps_card_tail(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["chooses", "one", "of", "the", "cards"])
        && matches!(try_parse(ts, parse_player_ref), Ok(PlayerRef::ThatPlayer))
        && ts.eat_phrase(&["put", "onto"])
        && matches!(
            try_parse(ts, parse_zone_ref),
            Ok(crate::v2::ir::ZoneRef {
                zone: ZoneKind::Battlefield,
                ..
            })
        )
        && ts.eat_phrase(&["as", "the", "subgame", "began"])
        && ts.eat_phrase(&["and", "puts", "it", "onto"])
        && matches!(
            try_parse(ts, parse_zone_ref),
            Ok(crate::v2::ir::ZoneRef {
                zone: ZoneKind::Battlefield,
                ..
            })
        )
        && ts.eat_phrase(&["rather", "than", "shuffling", "it", "into"])
        && matches!(
            try_parse(ts, parse_zone_ref),
            Ok(crate::v2::ir::ZoneRef {
                zone: ZoneKind::Library,
                ..
            })
        )
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_noted_word_ref(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["the", "noted", "word"])
}

fn parse_noted_word_or_unguessed_letter(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if parse_noted_word_ref(ts)
        && ts.eat_word("or")
        && ts.eat_phrase(&["an", "unguessed", "letter", "in", "that", "word"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_unique_hand_and_two_fingers_tail(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["a", "unique", "hand", "and"])
        && ts.next_number(false) == Some(2)
        && ts.eat_phrase(&["fingers", "at", "all", "times"])
        && ts.eat_comma()
        && ts.eat_phrase(&["or", "it", "ceases", "to", "exist"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_roll_additional_die_clause(ts: &mut TokenStream<'_>) -> Option<u32> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["roll", "an", "additional", "six-sided", "die"]) {
        return Some(6);
    }
    ts.restore(cp);
    None
}

fn eat_photocopy_of_pictured_creature_tail(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&[
        "that's",
        "a",
        "photocopy",
        "of",
        "the",
        "pictured",
        "creature",
    ]) {
        return true;
    }
    ts.restore(cp);
    false
}
