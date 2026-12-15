//! Combat restrictions, `can't` predicates, compound damage targets, and trailing duration
//! helpers for subject-headed effect clauses in `v2`.

use crate::ast::{CardTypeMask, Rounding};
use crate::v2::condition::parse_condition;
use crate::v2::filter::parse_subject_ref;
use crate::v2::ir::{
    Duration, Effect, EntryModifiers, ObjectMutation, ObjectStateAction, PlayerActionKind,
    PlayerRef, PlayerRestrictionKind, RuleRestrictionKind, StaticAbility, SubjectRef, ValueExpr,
};
use crate::v2::lexer::TokenKind;
use crate::v2::parser::{PResult, TokenStream, opt, try_parse};
use crate::v2::value::{parse_for_each_expr, parse_value_expr};

use super::subject_verbs::parse_subject_verb_frame;
use super::{
    apply_continuous, apply_replacement, compile_quoted_face, eat_rounding,
    eat_type_color_subtype_run, mutate_obj, simple_zone_op,
};

/// Parse `<subj> can't ... [duration]` (handles both player-level and object-level restrictions).
pub(super) fn parse_subject_cant(
    ts: &mut TokenStream<'_>,
    subject: SubjectRef,
) -> PResult<Vec<Effect>> {
    // `<subj> can't attack/block [<tgt>] unless their/its controller pays <cost> [for each <expr>]` (`War Cadence`, `Forbidding Spirit`, `Sivitri`, `War Tax`)
    {
        let tax_cp = ts.checkpoint();
        if ts.eat_word("attack") || ts.eat_word("block") {
            let target = if !ts
                .peek_word()
                .is_some_and(|w| w.eq_ignore_ascii_case("unless"))
            {
                let t1 = opt(ts, parse_subject_ref).unwrap_or_else(|| subject.clone());
                let ocp = ts.checkpoint();
                if ts.eat_word("or")
                    && let Ok(t2) = try_parse(ts, parse_subject_ref)
                {
                    SubjectRef::Compound(vec![t1, t2])
                } else {
                    ts.restore(ocp);
                    t1
                }
            } else {
                subject.clone()
            };
            if ts.eat_word("unless")
                && ts.eat_any_phrase(&[
                    &["their", "controller", "pays"],
                    &["its", "controller", "pays"],
                ])
                && let Ok(cost) = try_parse(ts, crate::v2::cost::parse_cost_atom)
            {
                let per_creature = ts.eat_phrase(&["for", "each", "of", "those", "creatures"])
                    || opt(ts, parse_for_each_expr).is_some();
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                return Ok(vec![apply_continuous(
                    StaticAbility::AttackTax {
                        target,
                        cost,
                        per_creature,
                    },
                    duration,
                )]);
            }
        }
        ts.restore(tax_cp);
    }
    if ts.eat_phrase(&[
        "become",
        "tapped",
        "unless",
        "they're",
        "being",
        "declared",
        "as",
        "attackers",
    ]) || ts.eat_phrase(&[
        "become", "tapped", "unless", "it's", "being", "declared", "as", "an", "attacker",
    ]) {
        let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
        return Ok(vec![apply_continuous(
            StaticAbility::RuleRestriction {
                subject: Some(subject),
                rule: RuleRestrictionKind::CantBecomeTappedExceptAttacking,
                condition: None,
            },
            duration,
        )]);
    }
    let player_opt = match subject {
        SubjectRef::Player(p) => Some(p),
        SubjectRef::TargetPlayer {
            opponent_only,
            count,
        } => match count {
            crate::v2::ir::TargetCount::Exact(1) => Some(if opponent_only {
                PlayerRef::TargetOpponent
            } else {
                PlayerRef::TargetPlayer
            }),
            crate::v2::ir::TargetCount::UpTo(1) => Some(PlayerRef::Targeted {
                scope: if opponent_only {
                    crate::v2::ir::PlayerTargetScope::Opponent
                } else {
                    crate::v2::ir::PlayerTargetScope::AnyPlayer
                },
                count: crate::v2::ir::PlayerTargetCount::UpToOne,
                filter: crate::v2::ir::PlayerTargetFilter::Any,
            }),
            crate::v2::ir::TargetCount::AnyNumber => Some(PlayerRef::Targeted {
                scope: if opponent_only {
                    crate::v2::ir::PlayerTargetScope::Opponent
                } else {
                    crate::v2::ir::PlayerTargetScope::AnyPlayer
                },
                count: crate::v2::ir::PlayerTargetCount::AnyNumber,
                filter: crate::v2::ir::PlayerTargetFilter::Any,
            }),
            _ => None,
        },
        _ => None,
    };
    if let Some(player) = player_opt {
        if ts.eat_phrase(&[
            "choose", "any", "player", "as", "a", "target", "more", "than", "once",
        ]) {
            let duration = parse_trailing_duration(ts).unwrap_or(Duration::Instant);
            return Ok(vec![apply_continuous(
                StaticAbility::PlayerRestriction {
                    player,
                    restriction: PlayerRestrictionKind::CantTargetSamePlayerMoreThanOnce,
                    condition: None,
                },
                duration,
            )]);
        }
        if ts.eat_phrase(&["attack", "with", "creatures"]) {
            let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
            return Ok(vec![apply_continuous(
                StaticAbility::RuleRestriction {
                    subject: Some(SubjectRef::Each(Box::new(crate::v2::ir::ObjectFilter {
                        any_types: CardTypeMask::CREATURE,
                        predicates: vec![crate::v2::ir::FilterPredicate::ControlledByPlayerRef(
                            player,
                        )],
                        ..Default::default()
                    }))),
                    rule: RuleRestrictionKind::CantAttack,
                    condition: None,
                },
                duration,
            )]);
        }
        let atk_cp = ts.checkpoint();
        if ts.eat_word("attack")
            && let Ok(atk_tgt) = try_parse(ts, parse_subject_ref)
        {
            let final_tgt = {
                let ocp = ts.checkpoint();
                if ts.eat_word("or") {
                    if let Ok(tgt2) = try_parse(ts, parse_subject_ref) {
                        SubjectRef::Compound(vec![atk_tgt, tgt2])
                    } else if let Ok(flt2) = try_parse(ts, crate::v2::filter::parse_object_filter) {
                        SubjectRef::Compound(vec![atk_tgt, SubjectRef::All(Box::new(flt2))])
                    } else {
                        ts.restore(ocp);
                        atk_tgt
                    }
                } else {
                    ts.restore(ocp);
                    atk_tgt
                }
            };
            let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
            return Ok(vec![apply_continuous(
                StaticAbility::RuleRestriction {
                    subject: Some(final_tgt),
                    rule: RuleRestrictionKind::CantAttack,
                    condition: None,
                },
                duration,
            )]);
        }
        ts.restore(atk_cp);
        if ts.eat_phrase(&["activate", "abilities"]) {
            let except_mana = crate::v2::static_ability::eat_except_mana_abilities(ts);
            let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
            return Ok(vec![apply_continuous(
                StaticAbility::PlayerRestriction {
                    player,
                    restriction: PlayerRestrictionKind::CantActivateAbilities { except_mana },
                    condition: None,
                },
                duration,
            )]);
        }
        {
            let gy_cp = ts.checkpoint();
            if ts.eat_phrase(&["play", "lands", "or", "cast", "spells", "from"])
                && (ts.eat_phrase(&["their", "graveyards"])
                    || ts.eat_phrase(&["their", "graveyard"])
                    || ts.eat_phrase(&["your", "graveyard"])
                    || ts.eat_word("graveyards"))
            {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                return Ok(vec![
                    apply_continuous(
                        StaticAbility::PlayerRestriction {
                            player,
                            restriction: PlayerRestrictionKind::CantPlayLandsFromGraveyard,
                            condition: None,
                        },
                        duration.clone(),
                    ),
                    apply_continuous(
                        StaticAbility::PlayerRestriction {
                            player,
                            restriction: PlayerRestrictionKind::CantCastSpellsFromGraveyard,
                            condition: None,
                        },
                        duration,
                    ),
                ]);
            }
            ts.restore(gy_cp);
        }
        const PLAYER_CANT_TABLE: &[(&[&str], PlayerRestrictionKind)] = &[
            (
                &["cast", "additional", "spells"],
                PlayerRestrictionKind::CantCastMoreThanOnePerTurn,
            ),
            (&["gain", "life"], PlayerRestrictionKind::CantGainLife),
            (&["lose", "life"], PlayerRestrictionKind::CantLoseLife),
            (&["play", "lands"], PlayerRestrictionKind::CantPlayLands),
            (
                &["search", "libraries"],
                PlayerRestrictionKind::CantSearchLibraries,
            ),
            (
                &["get", "poison", "counters"],
                PlayerRestrictionKind::CantGetPoisonCounters,
            ),
            (&["cycle", "cards"], PlayerRestrictionKind::CantCycle),
            (
                &["activate", "loyalty", "abilities"],
                PlayerRestrictionKind::CantActivateLoyaltyAbilities,
            ),
            (
                &["become", "the", "monarch"],
                PlayerRestrictionKind::CantBecomeMonarch,
            ),
            (
                &["block", "with", "more", "than", "one", "creature"],
                PlayerRestrictionKind::CantBlockWithMoreThanOne,
            ),
        ];
        if let Some(restriction) = PLAYER_CANT_TABLE
            .iter()
            .find_map(|&(p, r)| ts.eat_phrase(p).then_some(r))
        {
            let second_r = if restriction == PlayerRestrictionKind::CantGainLife
                && ts.eat_phrase(&["or", "lose", "life"])
            {
                Some(PlayerRestrictionKind::CantLoseLife)
            } else if restriction == PlayerRestrictionKind::CantLoseLife
                && ts.eat_phrase(&["or", "gain", "life"])
            {
                Some(PlayerRestrictionKind::CantGainLife)
            } else {
                None
            };
            let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
            let cond = {
                let icp = ts.checkpoint();
                if ts.eat_word("if")
                    && let Ok(c) = try_parse(ts, parse_condition)
                {
                    Some(c)
                } else {
                    ts.restore(icp);
                    None
                }
            };
            let mut out = vec![apply_continuous(
                StaticAbility::PlayerRestriction {
                    player,
                    restriction,
                    condition: cond.clone(),
                },
                duration.clone(),
            )];
            if let Some(r2) = second_r {
                out.push(apply_continuous(
                    StaticAbility::PlayerRestriction {
                        player,
                        restriction: r2,
                        condition: cond,
                    },
                    duration,
                ));
            }
            let acp = ts.checkpoint();
            let _ = ts.eat_comma();
            if ts.eat_word("and")
                && let Ok(more) = try_parse(ts, parse_subject_verb_frame)
            {
                out.extend(more);
            } else {
                ts.restore(acp);
            }
            return Ok(out);
        }
        if ts.eat_word("sacrifice")
            && let Ok(sac_subj) = try_parse(ts, parse_subject_ref)
        {
            let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
            return Ok(vec![apply_continuous(
                StaticAbility::PlayerCantSacrificeSubject {
                    player,
                    subject: Box::new(sac_subj),
                    condition: None,
                },
                duration,
            )]);
        }
        let is_win = ts.eat_phrase(&["win", "the", "game"]);
        if is_win || ts.eat_phrase(&["lose", "the", "game"]) {
            let also_other = if is_win {
                ts.eat_phrase(&["or", "lose", "the", "game"])
            } else {
                ts.eat_phrase(&["or", "win", "the", "game"])
            };
            let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
            let (first_r, second_r) = if is_win {
                (
                    PlayerRestrictionKind::CantWinGame,
                    PlayerRestrictionKind::CantLoseGame,
                )
            } else {
                (
                    PlayerRestrictionKind::CantLoseGame,
                    PlayerRestrictionKind::CantWinGame,
                )
            };
            let mut out = vec![apply_continuous(
                StaticAbility::PlayerRestriction {
                    player,
                    restriction: first_r,
                    condition: None,
                },
                duration.clone(),
            )];
            if also_other {
                out.push(apply_continuous(
                    StaticAbility::PlayerRestriction {
                        player,
                        restriction: second_r,
                        condition: None,
                    },
                    duration,
                ));
            }
            let acp = ts.checkpoint();
            if ts.eat_word("and")
                && let Ok(more) = try_parse(ts, parse_subject_verb_frame)
            {
                out.extend(more);
            } else {
                ts.restore(acp);
            }
            return Ok(out);
        }
        if ts.eat_word("cast")
            && let Ok(mut flt) = try_parse(ts, crate::v2::filter::parse_object_filter)
        {
            let during_that_players_next = ts.eat_any_phrase(&[
                &["during", "that", "player's", "next", "turn"],
                &["during", "their", "next", "turn"],
            ]);
            if during_that_players_next
                && matches!(player, PlayerRef::EachOpponent | PlayerRef::EachPlayer)
            {
                let per_player = Effect::ForEach {
                    over: crate::v2::ir::ForEachDomain::PlayersMatching(Box::new(
                        SubjectRef::Player(player),
                    )),
                    body: vec![apply_continuous(
                        StaticAbility::CantCastSpellsMatching {
                            player: PlayerRef::ThatPlayer,
                            filter: flt,
                            condition: None,
                        },
                        Duration::DuringNextTurnOf(PlayerRef::ThatPlayer),
                    )],
                };
                let mut out = {
                    let icp = ts.checkpoint();
                    if ts.eat_word("if")
                        && let Ok(cond) = try_parse(ts, parse_condition)
                    {
                        vec![Effect::BranchCondition {
                            condition: cond,
                            then_body: vec![per_player],
                            else_body: Vec::new(),
                        }]
                    } else {
                        ts.restore(icp);
                        vec![per_player]
                    }
                };
                let _ = &mut out;
                return Ok(out);
            }
            let duration = if during_that_players_next {
                Duration::UntilEndOfNextTurn
            } else {
                parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn)
            };
            let ability = if player == PlayerRef::EachOpponent && flt.controller.is_none() {
                flt.controller = Some(crate::ast::ControllerRelation::Opponent);
                StaticAbility::RuleRestriction {
                    subject: Some(SubjectRef::Group(Box::new(flt))),
                    rule: RuleRestrictionKind::CantBeCast,
                    condition: None,
                }
            } else if player == PlayerRef::EachPlayer {
                StaticAbility::RuleRestriction {
                    subject: Some(SubjectRef::Group(Box::new(flt))),
                    rule: RuleRestrictionKind::CantBeCast,
                    condition: None,
                }
            } else {
                StaticAbility::CantCastSpellsMatching {
                    player,
                    filter: flt,
                    condition: None,
                }
            };
            let base = apply_continuous(ability, duration);
            let mut out = {
                let icp = ts.checkpoint();
                if ts.eat_word("if")
                    && let Ok(cond) = try_parse(ts, parse_condition)
                {
                    vec![Effect::BranchCondition {
                        condition: cond,
                        then_body: vec![base],
                        else_body: Vec::new(),
                    }]
                } else {
                    ts.restore(icp);
                    vec![base]
                }
            };
            let acp = ts.checkpoint();
            let _ = ts.eat_comma();
            if ts.eat_phrase(&["and", "can't"])
                && let Ok(more) = try_parse(ts, |s| parse_subject_cant(s, subject.clone()))
            {
                out.extend(more);
            } else {
                ts.restore(acp);
                let _ = ts.eat_comma();
                if ts.eat_word("and")
                    && let Ok(more) = try_parse(ts, parse_subject_verb_frame)
                {
                    out.extend(more);
                } else {
                    ts.restore(acp);
                }
            }
            return Ok(out);
        }
    }
    let mutation = if ts.eat_phrase(&["become", "untapped"]) {
        ObjectMutation::ApplyRule(RuleRestrictionKind::CantBecomeUntapped)
    } else if ts.eat_phrase(&["be", "the", "targets", "of"])
        || ts.eat_phrase(&["be", "the", "target", "of"])
    {
        let flt = crate::v2::filter::parse_object_filter(ts)?;
        ObjectMutation::ApplyRule(RuleRestrictionKind::CantBeTargetedBy(Box::new(flt)))
    } else if ts.eat_phrase(&["attack", "or", "block"]) {
        ObjectMutation::ApplyRule(RuleRestrictionKind::CantAttackOrBlock)
    } else if ts.eat_word("attack") {
        let tcp = ts.checkpoint();
        let next_is_duration = ts.peek_phrase(&["this", "turn"])
            || ts.peek_phrase(&["this", "combat"])
            || ts
                .peek_word()
                .is_some_and(|w| w.eq_ignore_ascii_case("until"));
        let first_tgt = if next_is_duration {
            None
        } else if let Ok(tgt) = try_parse(ts, parse_subject_ref) {
            Some(tgt)
        } else if let Ok(flt) = try_parse(ts, crate::v2::filter::parse_object_filter) {
            Some(SubjectRef::All(Box::new(flt)))
        } else {
            None
        };
        if let Some(tgt) = first_tgt {
            let ocp = ts.checkpoint();
            if ts.eat_word("or") {
                if let Ok(tgt2) = try_parse(ts, parse_subject_ref) {
                    ObjectMutation::ApplyRule(RuleRestrictionKind::CantAttackTarget(Box::new(
                        SubjectRef::Compound(vec![tgt, tgt2]),
                    )))
                } else if let Ok(flt2) = try_parse(ts, crate::v2::filter::parse_object_filter) {
                    ObjectMutation::ApplyRule(RuleRestrictionKind::CantAttackTarget(Box::new(
                        SubjectRef::Compound(vec![tgt, SubjectRef::All(Box::new(flt2))]),
                    )))
                } else {
                    ts.restore(ocp);
                    ObjectMutation::ApplyRule(RuleRestrictionKind::CantAttackTarget(Box::new(tgt)))
                }
            } else {
                ts.restore(ocp);
                ObjectMutation::ApplyRule(RuleRestrictionKind::CantAttackTarget(Box::new(tgt)))
            }
        } else {
            ts.restore(tcp);
            ObjectMutation::ApplyRule(RuleRestrictionKind::CantAttack)
        }
    } else if ts.eat_word("block") {
        if let Ok(blk_subj) = try_parse(ts, parse_subject_ref) {
            ObjectMutation::ApplyRule(RuleRestrictionKind::CantBlockSubject(Box::new(blk_subj)))
        } else {
            ObjectMutation::ApplyRule(RuleRestrictionKind::CantBlock)
        }
    } else if ts.eat_phrase(&["be", "blocked"]) {
        let _ = ts.eat_any_phrase(&[&["this", "turn"], &["this", "combat"]]);
        if ts.eat_phrase(&["by", "more", "than"])
            && let Some(n) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
            && ts.eat_any_word(&["creature", "creatures"])
        {
            let _ = ts.eat_phrase(&["each", "combat"]);
            ObjectMutation::ApplyRule(RuleRestrictionKind::CantBeBlockedByMoreThan(n))
        } else if ts.eat_phrase(&["except", "by"]) {
            let ecp = ts.checkpoint();
            if let Some(n) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
                && ts.eat_phrase(&["or", "more"])
                && ts.eat_any_word(&["creature", "creatures"])
            {
                ObjectMutation::ApplyRule(RuleRestrictionKind::CantBeBlockedExceptByCount(n))
            } else {
                ts.restore(ecp);
                let flt = crate::v2::filter::parse_object_filter(ts)?;
                let pile_cp = ts.checkpoint();
                if ts.eat_word("and")
                    && let Ok(flt2) = try_parse(ts, crate::v2::filter::parse_object_filter)
                    && ((flt2.any_types.0 & CardTypeMask::CREATURE.0) != 0)
                    && (flt2
                        .predicates
                        .contains(&crate::v2::ir::FilterPredicate::InPileWithChosenLabel)
                        || ts.eat_phrase(&["in", "a", "pile", "with", "the", "chosen", "label"]))
                {
                    ObjectMutation::ApplyRule(
                        RuleRestrictionKind::CantBeBlockedExceptByFlyingAndChosenPile,
                    )
                } else {
                    ts.restore(pile_cp);
                    ObjectMutation::ApplyRule(RuleRestrictionKind::CantBeBlockedExceptBy(Box::new(
                        flt,
                    )))
                }
            }
        } else if ts.eat_word("by")
            && let Ok(flt) = try_parse(ts, crate::v2::filter::parse_object_filter)
        {
            ObjectMutation::ApplyRule(RuleRestrictionKind::CantBeBlockedBy(Box::new(flt)))
        } else {
            ObjectMutation::ApplyRule(RuleRestrictionKind::CantBeBlocked)
        }
    } else if ts.eat_phrase(&["be", "prevented"]) {
        ObjectMutation::ApplyRule(RuleRestrictionKind::DamageCantBePrevented)
    } else if ts.eat_phrase(&["be", "regenerated"]) {
        ObjectMutation::CantBeRegenerated
    } else if ts.eat_phrase(&["be", "countered"]) {
        if ts.eat_word("by") {
            let flt = crate::v2::filter::parse_object_filter(ts)?;
            ObjectMutation::ApplyRule(RuleRestrictionKind::CantBeCounteredBy(Box::new(flt)))
        } else {
            ObjectMutation::ApplyRule(RuleRestrictionKind::CantBeCountered)
        }
    } else if ts.eat_phrase(&["be", "sacrificed"]) {
        ObjectMutation::ApplyRule(RuleRestrictionKind::CantBeSacrificed)
    } else if ts.eat_phrase(&["be", "equipped"]) {
        ObjectMutation::ApplyRule(RuleRestrictionKind::CantBeEquipped)
    } else if ts.eat_phrase(&["phase", "in"]) {
        ObjectMutation::ApplyRule(RuleRestrictionKind::CantPhaseIn)
    } else if ts.eat_word("transform") {
        ObjectMutation::ApplyRule(RuleRestrictionKind::CantTransform)
    } else if ts.eat_phrase(&["crew", "vehicles"]) {
        ObjectMutation::ApplyRule(RuleRestrictionKind::CantCrewVehicles)
    } else if ts.eat_phrase(&["be", "copied"]) {
        ObjectMutation::ApplyRule(RuleRestrictionKind::CantBeCopied)
    } else if ts.eat_phrase(&["phase", "out"]) {
        ObjectMutation::ApplyRule(RuleRestrictionKind::CantPhaseOut)
    } else if (ts.eat_phrase(&["have", "counters", "put", "on"])
        && (ts.eat_any_word(&["it", "them"]) || ts.eat_tilde()))
        || ts.eat_phrase(&["get", "counters"])
    {
        ObjectMutation::ApplyRule(RuleRestrictionKind::CantHaveCountersPutOn)
    } else if ts.eat_any_phrase(&[&["have", "or", "gain"], &["have"]])
        && let Ok((kws, _)) = try_parse(ts, crate::v2::filter::parse_keyword_list)
    {
        let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
        return Ok(vec![apply_continuous(
            StaticAbility::SubjectRule {
                subject,
                rule: crate::v2::ir::SubjectStaticRule::CantHaveOrGainKeywords(kws),
                condition: None,
            },
            duration,
        )]);
    } else if ts.eat_phrase(&["be", "cast"]) || ts.eat_phrase(&["be", "played"]) {
        ObjectMutation::ApplyRule(RuleRestrictionKind::CantBeCast)
    } else if ts.eat_any_phrase(&[
        &["enter", "from", "exile"],
        &["enter", "the", "battlefield", "from", "exile"],
    ]) {
        ObjectMutation::ApplyRule(RuleRestrictionKind::CantEnterBattlefield {
            from_zones: vec![crate::v2::ir::ZoneKind::Exile],
        })
    } else if ts.eat_phrase(&["be", "set", "in", "motion"]) {
        ObjectMutation::ApplyRule(RuleRestrictionKind::CantBeSetInMotion)
    } else {
        return Err(ts.err("expected combat restriction after `can't`"));
    };
    let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
    let mut out = vec![mutate_obj(subject.clone(), mutation, duration)];
    // Optional `and has base power and toughness P/T [dur]` (`Atomic Microsizer`)
    {
        let hcp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["and", "has", "base", "power", "and", "toughness"],
            &["and", "have", "base", "power", "and", "toughness"],
        ]) && let Some((power, toughness)) = ts.next_base_pt()
        {
            let d2 = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
            out.push(mutate_obj(
                subject,
                ObjectMutation::SetDynamicBasePT {
                    power: ValueExpr::Const(power),
                    toughness: ValueExpr::Const(toughness),
                    add_types: CardTypeMask::EMPTY,
                    keep_existing_types: true,
                },
                d2,
            ));
        } else {
            ts.restore(hcp);
        }
    }
    // Optional `and becomes/become a[n] <subtype/type> [in addition to its/their other types] [dur]`
    {
        let bcp = ts.checkpoint();
        if ts.eat_any_phrase(&[&["and", "becomes"], &["and", "become"]]) {
            let _ = ts.eat_any_word(&["a", "an"]);
            let (add_types, colors, mut subtypes) =
                eat_type_color_subtype_run(ts, true, false, false);
            if add_types.is_empty() && colors.is_empty() && subtypes.is_empty() && ts.eat_tilde() {
                subtypes.push("~".to_string());
            }
            if !subtypes.is_empty() || !add_types.is_empty() || !colors.is_empty() {
                let (keep_existing_types, keep_existing_colors) =
                    super::eat_in_addition_to_other_types_any(ts);
                let d2 = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                if !colors.is_empty() {
                    out.push(mutate_obj(
                        SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It),
                        ObjectMutation::BecomeColors {
                            colors,
                            keep_existing_colors,
                        },
                        d2.clone(),
                    ));
                }
                if !subtypes.is_empty() || !add_types.is_empty() {
                    out.push(mutate_obj(
                        SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It),
                        ObjectMutation::BecomeCreatureTypes {
                            subtypes,
                            add_types,
                            keep_existing_types,
                            base_pt: None,
                            keywords: Vec::new(),
                        },
                        d2,
                    ));
                }
            } else {
                ts.restore(bcp);
            }
        } else {
            ts.restore(bcp);
        }
    }
    Ok(out)
}

pub(super) fn parse_damage_target(ts: &mut TokenStream<'_>) -> PResult<SubjectRef> {
    let first_tgt = {
        let ocp = ts.checkpoint();
        if ts.eat_any_word(&["himself", "herself", "themselves"]) {
            SubjectRef::SelfObject
        } else if ts.eat_any_phrase(&[&["a", "third", "target"], &["a", "second", "target"]]) {
            if let Ok(flt) = try_parse(ts, crate::v2::filter::parse_object_filter) {
                SubjectRef::TargetObject {
                    filter: Box::new(flt),
                    count: crate::v2::ir::TargetCount::Exact(1),
                    another: true,
                }
            } else {
                SubjectRef::AnyTargetCounted {
                    count: crate::v2::ir::TargetCount::Exact(1),
                    another: true,
                }
            }
        } else {
            ts.restore(ocp);
            if ts.peek_phrase(&["a", "target"]) {
                let _ = ts.eat_word("a");
            }
            parse_subject_ref(ts)?
        }
    };
    let mut tgts = vec![first_tgt];
    loop {
        let tcp = ts.checkpoint();
        if ts.eat_word("and") {
            let acp = ts.checkpoint();
            if opt(ts, parse_value_expr).is_some() && ts.eat_word("damage") {
                ts.restore(tcp);
                break;
            }
            ts.restore(acp);
            if let Ok(next_t) = try_parse(ts, parse_subject_ref) {
                let after_is_boundary = ts.is_eof()
                    || matches!(
                        ts.peek().map(|t| &t.kind),
                        Some(TokenKind::Comma | TokenKind::Period)
                    )
                    || ts.peek_word().is_some_and(|w| {
                        matches!(
                            w.to_ascii_lowercase().as_str(),
                            "and" | "for" | "until" | "if" | "unless" | "this" | "at" | "equal"
                        )
                    });
                if after_is_boundary {
                    tgts.push(next_t);
                    continue;
                }
            }
        }
        ts.restore(tcp);
        break;
    }
    Ok(if tgts.len() == 1 {
        tgts.remove(0)
    } else {
        SubjectRef::Compound(tgts)
    })
}

pub(super) fn parse_trailing_duration(ts: &mut TokenStream<'_>) -> Option<Duration> {
    {
        let ncp = ts.checkpoint();
        if ts.eat_phrase(&["the", "next", "time"])
            && let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && ts.eat_any_word(&["cast", "casts"])
            && let Ok(subj) = try_parse(ts, parse_subject_ref)
        {
            return Some(Duration::NextTimeCast {
                player,
                subject: Box::new(subj),
            });
        }
        ts.restore(ncp);
    }
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["for", "as", "long", "as"])
            && ts.eat_tilde()
            && ts.eat_phrase(&["remains", "face", "up"])
        {
            return Some(Duration::ForAsLongAs(Box::new(
                crate::v2::ir::ConditionExpr::Not(Box::new(
                    crate::v2::ir::ConditionExpr::SubjectState {
                        subject: Box::new(SubjectRef::SelfObject),
                        state: crate::v2::ir::ObjectStateKind::FaceDown,
                    },
                )),
            )));
        }
        ts.restore(cp);
    }
    if ts.eat_phrase(&["until", "end", "of", "turn"]) {
        // Check `, or until any player rolls a <N>, whichever comes first` (`Drop Tower`)
        let rcp = ts.checkpoint();
        if ts.eat_comma()
            && ts.eat_phrase(&["or", "until", "any", "player", "rolls", "a"])
            && let Some(n) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
            && ts.eat_comma()
            && ts.eat_phrase(&["whichever", "comes", "first"])
        {
            return Some(Duration::UntilEndOfTurnOrAnyPlayerRolls(n));
        }
        ts.restore(rcp);
        return Some(Duration::UntilEndOfTurn);
    }
    if ts.eat_phrase(&["this", "turn"]) {
        return Some(Duration::UntilEndOfTurn);
    }
    if ts.eat_phrase(&["that", "turn"]) {
        return Some(Duration::UntilEndOfThatTurn);
    }
    {
        let cp = ts.checkpoint();
        if ts.eat_word("until") && ts.eat_tilde() {
            if ts.eat_any_phrase(&[
                &["leaves", "the", "battlefield"],
                &["leave", "the", "battlefield"],
            ]) {
                if ts.eat_phrase(&["or", "that", "player", "pays", "the", "ransom"]) {
                    return Some(Duration::UntilSourceLeavesOrRansomPaid);
                }
                return Some(Duration::UntilSourceLeaves);
            }
            if ts.eat_phrase(&["is", "cast", "from", "exile"]) {
                return Some(Duration::ForAsLongAsExiled);
            }
            if ts.eat_phrase(&["finishes", "resolving"]) {
                return Some(Duration::UntilSourceFinishesResolving);
            }
            if ts.eat_phrase(&["is", "turned", "face", "down"]) {
                return Some(Duration::UntilTurnedFaceDown(Box::new(
                    SubjectRef::SelfObject,
                )));
            }
            if ts.eat_phrase(&["becomes", "unattached", "from", "it"])
                || ts.eat_phrase(&["becomes", "unattached"])
            {
                return Some(Duration::UntilSourceUnattached);
            }
        }
        ts.restore(cp);
    }
    const FIXED_DURATIONS: &[(&[&str], Duration)] = &[
        (
            &[
                "until",
                "a",
                "player",
                "planeswalks",
                "away",
                "from",
                "a",
                "plane",
            ],
            Duration::UntilAPlayerPlaneswalks,
        ),
        (
            &["until", "a", "player", "planeswalks"],
            Duration::UntilAPlayerPlaneswalks,
        ),
        (
            &["until", "the", "end", "of", "that", "turn"],
            Duration::UntilEndOfThatTurn,
        ),
        (
            &["until", "end", "of", "that", "turn"],
            Duration::UntilEndOfThatTurn,
        ),
        (
            &["until", "end", "of", "combat"],
            Duration::UntilEndOfCombat,
        ),
        (&["at", "end", "of", "combat"], Duration::UntilEndOfCombat),
        (&["this", "combat"], Duration::UntilEndOfCombat),
        (&["that", "combat"], Duration::UntilEndOfCombat),
        (
            &["until", "your", "next", "end", "step"],
            Duration::UntilYourNextEndStep,
        ),
        (
            &["until", "that", "player's", "next", "end", "step"],
            Duration::UntilPlayersNextEndStep(PlayerRef::ThatPlayer),
        ),
        (
            &[
                "until", "the", "end", "of", "the", "hydra's", "next", "turn",
            ],
            Duration::UntilEndOfPlayersNextTurn(PlayerRef::ChallengeDeck(
                crate::v2::ir::ChallengeDeckPlayer::Hydra,
            )),
        ),
        (
            &[
                "until", "the", "end", "of", "the", "horde's", "next", "turn",
            ],
            Duration::UntilEndOfPlayersNextTurn(PlayerRef::ChallengeDeck(
                crate::v2::ir::ChallengeDeckPlayer::Horde,
            )),
        ),
        (
            &["until", "the", "end", "of", "xenagos's", "next", "turn"],
            Duration::UntilEndOfPlayersNextTurn(PlayerRef::ChallengeDeck(
                crate::v2::ir::ChallengeDeckPlayer::Xenagos,
            )),
        ),
        (
            &["until", "the", "hydra's", "next", "turn"],
            Duration::UntilNextTurnOf(PlayerRef::ChallengeDeck(
                crate::v2::ir::ChallengeDeckPlayer::Hydra,
            )),
        ),
        (
            &["until", "the", "horde's", "next", "turn"],
            Duration::UntilNextTurnOf(PlayerRef::ChallengeDeck(
                crate::v2::ir::ChallengeDeckPlayer::Horde,
            )),
        ),
        (
            &["until", "xenagos's", "next", "turn"],
            Duration::UntilNextTurnOf(PlayerRef::ChallengeDeck(
                crate::v2::ir::ChallengeDeckPlayer::Xenagos,
            )),
        ),
        (
            &[
                "until",
                "the",
                "end",
                "of",
                "defending",
                "player's",
                "next",
                "turn",
            ],
            Duration::UntilEndOfPlayersNextTurn(PlayerRef::DefendingPlayer),
        ),
        (
            &["until", "that", "player's", "next", "turn"],
            Duration::UntilNextTurnOf(PlayerRef::ThatPlayer),
        ),
        (
            &["until", "the", "next", "end", "step"],
            Duration::UntilYourNextEndStep,
        ),
        (
            &["until", "the", "end", "of", "your", "next", "upkeep"],
            Duration::UntilEndOfYourNextUpkeep,
        ),
        (
            &["until", "your", "next", "upkeep"],
            Duration::UntilYourNextUpkeep,
        ),
        (
            &["until", "its", "controller's", "next", "untap", "step"],
            Duration::UntilYourNextUpkeep,
        ),
        (
            &["until", "their", "controller's", "next", "untap", "step"],
            Duration::UntilYourNextUpkeep,
        ),
        (
            &["until", "their", "next", "untap", "step"],
            Duration::UntilYourNextUpkeep,
        ),
        (
            &["until", "your", "next", "turn"],
            Duration::UntilYourNextTurn,
        ),
        (
            &["until", "the", "end", "of", "your", "next", "turn"],
            Duration::UntilEndOfNextTurn,
        ),
        (
            &["until", "the", "end", "of", "their", "next", "turn"],
            Duration::UntilEndOfNextTurn,
        ),
        (
            &[
                "until", "the", "end", "of", "that", "player's", "next", "turn",
            ],
            Duration::UntilEndOfPlayersNextTurn(PlayerRef::ThatPlayer),
        ),
        (
            &[
                "until",
                "the",
                "end",
                "of",
                "its",
                "controller's",
                "next",
                "turn",
            ],
            Duration::UntilEndOfNextTurn,
        ),
        (
            &["during", "that", "player's", "next", "combat", "phase"],
            Duration::DuringNextCombatOf(PlayerRef::ThatPlayer),
        ),
        (
            &["during", "their", "next", "combat", "phase"],
            Duration::DuringNextCombatOf(PlayerRef::ThatPlayer),
        ),
        (
            &["during", "that", "player's", "next", "turn"],
            Duration::UntilEndOfNextTurn,
        ),
        (
            &["during", "their", "next", "turn"],
            Duration::UntilEndOfNextTurn,
        ),
        (
            &["during", "its", "controller's", "next", "turn"],
            Duration::UntilEndOfNextTurn,
        ),
    ];
    if let Some(d) = FIXED_DURATIONS
        .iter()
        .find_map(|(p, d)| ts.eat_phrase(p).then(|| d.clone()))
    {
        return Some(d);
    }
    {
        let lcp = ts.checkpoint();
        if ts.eat_word("until")
            && (ts.eat_phrase(&["it", "leaves", "the", "battlefield"])
                || (try_parse(ts, parse_subject_ref).is_ok()
                    && ts.eat_phrase(&["leaves", "the", "battlefield"])))
        {
            return Some(Duration::UntilSourceLeaves);
        }
        ts.restore(lcp);
    }
    if ts.eat_phrase(&["for", "the", "rest", "of", "the", "game"]) {
        return Some(Duration::ForTheRestOfTheGame);
    }
    if ts.eat_phrase(&["for", "the", "rest", "of", "the", "main", "game"]) {
        return Some(Duration::ForTheRestOfTheMainGame);
    }
    if ts.eat_phrase(&["until", "an", "opponent", "becomes", "the", "monarch"]) {
        return Some(Duration::ForAsLongAs(Box::new(
            crate::v2::ir::ConditionExpr::Not(Box::new(
                crate::v2::ir::ConditionExpr::PlayerCheck {
                    player: PlayerRef::AnyOpponent,
                    kind: crate::v2::ir::PlayerConditionKind::IsMonarch,
                },
            )),
        )));
    }
    if ts.eat_any_phrase(&[
        &["for", "as", "long", "as", "it", "remains", "exiled"],
        &["for", "as", "long", "as", "they", "remain", "exiled"],
    ]) {
        return Some(Duration::ForAsLongAsExiled);
    }
    {
        let uecp = ts.checkpoint();
        if ts.eat_phrase(&["until", "you", "exile", "another", "card", "with"]) && ts.eat_tilde() {
            return Some(Duration::ForAsLongAsExiled);
        }
        ts.restore(uecp);
    }
    // `until <player> casts <flt>` (`Soul Sculptor`) / `until <player> roll(s) a <N> or less while rolling to visit your Attractions` (`Ferris Wheel`)
    {
        let ucp = ts.checkpoint();
        if ts.eat_word("until")
            && let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
        {
            let vcp = ts.checkpoint();
            if ts.eat_any_word(&["casts", "cast"])
                && let Ok(filter) = try_parse(ts, crate::v2::filter::parse_object_filter)
                && !filter.is_empty()
            {
                return Some(Duration::UntilPlayerCastsSpell {
                    player,
                    filter: Box::new(filter),
                });
            }
            ts.restore(vcp);
            if ts.eat_any_word(&["roll", "rolls"])
                && ts.eat_any_word(&["a", "an"])
                && let Some(max_roll) = ts.next_number(false).and_then(|n| u8::try_from(n).ok())
                && ts.eat_phrase(&["or", "less", "while", "rolling", "to", "visit"])
                && ts.eat_phrase(&["your", "attractions"])
            {
                return Some(Duration::UntilRollAtMostWhileVisitingAttractions {
                    player,
                    max_roll,
                });
            }
        }
        ts.restore(ucp);
    }
    // `while <subj> is resolving` (`Word of Command`)
    {
        let wcp = ts.checkpoint();
        if ts.eat_word("while")
            && let Ok(subj) = try_parse(ts, parse_subject_ref)
            && ts.eat_phrase(&["is", "resolving"])
        {
            return Some(Duration::WhileSpellIsResolving(Box::new(subj)));
        }
        ts.restore(wcp);
    }
    if ts.eat_any_phrase(&[&["for", "as", "long", "as"], &["as", "long", "as"]]) {
        let fcp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["they", "control", "it"],
            &["that", "player", "controls", "it"],
        ]) {
            return Some(Duration::ForAsLongAs(Box::new(
                crate::v2::ir::ConditionExpr::ControlsSubject {
                    player: PlayerRef::ThatPlayer,
                    subject: Box::new(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It)),
                },
            )));
        }
        ts.restore(fcp);
        if let Some(subj) = if ts.eat_tilde() {
            Some(SubjectRef::SelfObject)
        } else if ts.eat_word("it") {
            Some(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It))
        } else {
            None
        } && ts.eat_phrase(&["remains", "on", "the", "battlefield"])
        {
            return Some(Duration::ForAsLongAs(Box::new(
                crate::v2::ir::ConditionExpr::InZone {
                    subject: Box::new(subj),
                    zone: crate::v2::ir::ZoneRef {
                        zone: crate::v2::ir::ZoneKind::Battlefield,
                        owner: crate::v2::ir::ZoneOwner::Any,
                    },
                },
            )));
        }
        ts.restore(fcp);
        let cond = parse_condition(ts).ok()?;
        return Some(Duration::ForAsLongAs(Box::new(cond)));
    }
    None
}

/// Extended subject-headed predicates delegated from `subject_verbs.rs`.
pub(super) fn parse_extra_subject_predicates(
    ts: &mut TokenStream<'_>,
    subject: SubjectRef,
) -> PResult<Vec<Effect>> {
    // 1. `<subj> assigns/assign combat damage equal to its/their toughness rather than its/their power [dur]`
    {
        let cp = ts.checkpoint();
        if ts.eat_any_word(&["assigns", "assign"])
            && ts.eat_phrase(&["combat", "damage", "equal", "to"])
            && ts.eat_any_word(&["its", "their"])
            && ts.eat_phrase(&["toughness", "rather", "than"])
            && ts.eat_any_word(&["its", "their"])
            && ts.eat_word("power")
        {
            let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
            return Ok(vec![apply_continuous(
                StaticAbility::SubjectRule {
                    subject,
                    rule: crate::v2::ir::SubjectStaticRule::AssignDamageByToughness,
                    condition: None,
                },
                duration,
            )]);
        }
        ts.restore(cp);
    }

    // 2. `<subj> attacks/attack ... if able`
    {
        let cp = ts.checkpoint();
        if ts.eat_any_word(&["attacks", "attack"]) {
            if ts.eat_any_phrase(&[
                &["each", "combat", "if", "able"],
                &["a", "player", "each", "combat", "if", "able"],
                &["a", "player", "other", "than", "you", "if", "able"],
            ]) {
                return Ok(vec![mutate_obj(
                    subject,
                    ObjectMutation::StateAction(ObjectStateAction::MustAttackEachCombat),
                    Duration::UntilYourNextTurn,
                )]);
            }
            if ts.eat_any_phrase(&[
                &[
                    "during",
                    "its",
                    "controller's",
                    "next",
                    "combat",
                    "phase",
                    "if",
                    "able",
                ],
                &[
                    "during",
                    "their",
                    "controller's",
                    "next",
                    "combat",
                    "phase",
                    "if",
                    "able",
                ],
            ]) {
                return Ok(vec![mutate_obj(
                    subject,
                    ObjectMutation::StateAction(ObjectStateAction::MustAttackEachCombat),
                    Duration::UntilEndOfNextTurn,
                )]);
            }
            if ts.eat_any_phrase(&[&["or", "blocks"], &["or", "block"]])
                && ts.eat_any_phrase(&[
                    &["this", "combat", "if", "able"],
                    &["this", "turn", "if", "able"],
                    &["if", "able"],
                ])
            {
                return Ok(vec![
                    mutate_obj(
                        subject.clone(),
                        ObjectMutation::StateAction(ObjectStateAction::MustAttackEachCombat),
                        Duration::UntilEndOfTurn,
                    ),
                    mutate_obj(
                        subject,
                        ObjectMutation::MustBlockThisTurn(None),
                        Duration::UntilEndOfTurn,
                    ),
                ]);
            }
            if ts.eat_phrase(&["if", "able"]) {
                return Ok(vec![mutate_obj(
                    subject,
                    ObjectMutation::StateAction(ObjectStateAction::MustAttackEachCombat),
                    Duration::UntilEndOfTurn,
                )]);
            }
            // `<subj> attacks <tgt> [each combat | during its/their controller's next turn/combat phase | this combat | this turn] if able` (`The Brothers' War`, `Territorial Hellkite`)
            let tgt_opt = if ts.eat_phrase(&["the", "other", "chosen", "player"]) {
                Some(SubjectRef::Player(PlayerRef::OtherChosenPlayer))
            } else {
                try_parse(ts, parse_subject_ref).ok()
            };
            if let Some(tgt) = tgt_opt {
                let dur = if ts.eat_phrase(&["each", "combat"]) {
                    Duration::UntilYourNextTurn
                } else if ts.eat_any_phrase(&[
                    &["during", "its", "controller's", "next", "combat", "phase"],
                    &["during", "their", "controller's", "next", "combat", "phase"],
                ]) {
                    Duration::DuringNextCombatOf(PlayerRef::ItsController)
                } else if ts.eat_any_phrase(&[
                    &["during", "its", "controller's", "next", "turn"],
                    &["during", "their", "controller's", "next", "turn"],
                ]) {
                    Duration::UntilEndOfNextTurn
                } else {
                    parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn)
                };
                if ts.eat_phrase(&["if", "able"]) {
                    return Ok(vec![mutate_obj(
                        subject,
                        ObjectMutation::MustAttackTarget(Box::new(tgt)),
                        dur,
                    )]);
                }
            }
        }
        ts.restore(cp);
    }

    // 3. `<subj> isn't/aren't [a/an] (<card_type> | Equipment | snow) [dur]`
    {
        let cp = ts.checkpoint();
        if ts.eat_any_word(&["isn't", "aren't"]) {
            let _ = ts.eat_any_word(&["a", "an"]);
            if ts.eat_word("snow") {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                return Ok(vec![mutate_obj(
                    subject,
                    ObjectMutation::StateAction(ObjectStateAction::NoLongerSnow),
                    duration,
                )]);
            }
            if ts.eat_word("equipment") {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                return Ok(vec![mutate_obj(
                    subject,
                    ObjectMutation::StateAction(ObjectStateAction::RemoveFromEquipmentType),
                    duration,
                )]);
            }
            if let Some(w) = ts.peek_word() {
                let low = w.to_ascii_lowercase();
                if let Some(ct) = crate::vocab::lookup_card_type(&low)
                    && ct != CardTypeMask::EMPTY
                {
                    ts.next_word();
                    let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                    return Ok(vec![apply_continuous(
                        StaticAbility::SubjectRule {
                            subject,
                            rule: crate::v2::ir::SubjectStaticRule::RemoveTypes(ct),
                            condition: None,
                        },
                        duration,
                    )]);
                }
            }
        }
        ts.restore(cp);
    }

    // 3b. `<subj> (is|are|becomes|become) no longer (suspected|snow|goaded)`
    {
        let cp = ts.checkpoint();
        if ts.eat_any_word(&["is", "are", "becomes", "become"]) && ts.eat_phrase(&["no", "longer"])
        {
            let action_opt = if ts.eat_word("suspected") {
                Some(ObjectStateAction::NoLongerSuspected)
            } else if ts.eat_word("snow") {
                Some(ObjectStateAction::NoLongerSnow)
            } else if ts.eat_word("goaded") {
                Some(ObjectStateAction::NoLongerGoaded)
            } else {
                None
            };
            if let Some(action) = action_opt {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
                return Ok(vec![mutate_obj(
                    subject,
                    ObjectMutation::StateAction(action),
                    duration,
                )]);
            }
        }
        ts.restore(cp);
    }

    // 3c. `<subj> (is|are) [now] attacking (<player> | <subj_tgt>)` (`Tahngarth`, etc.)
    {
        let cp = ts.checkpoint();
        if ts.eat_any_word(&["is", "are"]) {
            let had_now = ts.eat_word("now");
            if ts.eat_word("attacking") {
                if had_now
                    && let Ok(target) = try_parse(ts, crate::v2::filter::parse_player_ref)
                    && !ts.peek_word().is_some_and(|w| w.eq_ignore_ascii_case("or"))
                {
                    return Ok(vec![Effect::ChangeAttackTargetTo { subject, target }]);
                }
                if let Ok(tgt) = try_parse(ts, parse_subject_ref) {
                    let final_tgt = {
                        let ocp = ts.checkpoint();
                        if ts.eat_word("or") {
                            if let Ok(tgt2) = try_parse(ts, parse_subject_ref) {
                                SubjectRef::Compound(vec![tgt, tgt2])
                            } else if let Ok(flt2) =
                                try_parse(ts, crate::v2::filter::parse_object_filter)
                            {
                                SubjectRef::Compound(vec![tgt, SubjectRef::Group(Box::new(flt2))])
                            } else {
                                ts.restore(ocp);
                                tgt
                            }
                        } else {
                            ts.restore(ocp);
                            tgt
                        }
                    };
                    return Ok(vec![mutate_obj(
                        subject,
                        ObjectMutation::AttackingTarget(Box::new(final_tgt)),
                        Duration::UntilEndOfCombat,
                    )]);
                }
            }
        }
        ts.restore(cp);
    }

    // 3d. `<subj> can be the target(s) of spells and abilities <ctrl> as though (it|they) didn't have (hexproof|shroud)`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["can", "be", "the"])
            && ts.eat_any_word(&["target", "targets"])
            && ts.eat_phrase(&["of", "spells", "and", "abilities"])
        {
            let by_opt = if ts.eat_phrase(&["controlled", "by"]) {
                try_parse(ts, crate::v2::filter::parse_player_ref).ok()
            } else {
                let ccp = ts.checkpoint();
                if let Ok(p) = try_parse(ts, crate::v2::filter::parse_player_ref)
                    && ts.eat_any_word(&["control", "controls"])
                {
                    Some(p)
                } else {
                    ts.restore(ccp);
                    Some(PlayerRef::EachPlayer)
                }
            };
            if let Some(by) = by_opt
                && ts.eat_phrase(&["as", "though"])
                && ts.eat_any_word(&["it", "they"])
                && ts.eat_phrase(&["didn't", "have"])
            {
                let mut hexproof = ts.eat_word("hexproof");
                let mut shroud = !hexproof && ts.eat_word("shroud");
                if hexproof || shroud {
                    let ocp = ts.checkpoint();
                    if ts.eat_word("or") {
                        if ts.eat_word("hexproof") {
                            hexproof = true;
                        } else if ts.eat_word("shroud") {
                            shroud = true;
                        } else {
                            ts.restore(ocp);
                        }
                    } else {
                        ts.restore(ocp);
                    }
                    let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                    return Ok(vec![apply_continuous(
                        StaticAbility::RuleRestriction {
                            subject: Some(subject),
                            rule: RuleRestrictionKind::CanBeTargetedIgnoringHexproof {
                                by,
                                hexproof,
                                shroud,
                            },
                            condition: None,
                        },
                        duration,
                    )]);
                }
            }
        }
        ts.restore(cp);
    }

    // 4. `<subj> loses/lose all other card types and abilities [dur]`
    if ts.eat_any_phrase(&[
        &["loses", "all", "other", "card", "types", "and", "abilities"],
        &["lose", "all", "other", "card", "types", "and", "abilities"],
    ]) {
        let duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
        return Ok(vec![
            mutate_obj(
                subject.clone(),
                ObjectMutation::BecomeCreatureTypes {
                    subtypes: Vec::new(),
                    add_types: CardTypeMask::EMPTY,
                    keep_existing_types: false,
                    base_pt: None,
                    keywords: Vec::new(),
                },
                duration.clone(),
            ),
            mutate_obj(subject, ObjectMutation::RemoveAllAbilities, duration),
        ]);
    }

    // 5. `<subj> is/are a/an <P>/<T> [<colors>] <Subtypes/Types> [with <kws>] [in addition to its/their other [colors and] types] [dur]`
    {
        let cp = ts.checkpoint();
        if ts.eat_any_word(&["is", "are"]) {
            let _ = ts.eat_any_word(&["a", "an"]);
            if let Some(base_pt) = ts.next_base_pt() {
                let (add_types, colors, subtypes) =
                    eat_type_color_subtype_run(ts, true, false, false);
                let mut keywords = Vec::new();
                if ts.eat_word("with")
                    && let Ok((kws, _)) = try_parse(ts, crate::v2::filter::parse_keyword_list)
                {
                    keywords = kws;
                }
                let (keep_existing_types, keep_existing_colors) =
                    super::eat_in_addition_to_other_types_any(ts);
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
                let mut out = Vec::new();
                if !colors.is_empty() {
                    out.push(mutate_obj(
                        subject.clone(),
                        ObjectMutation::BecomeColors {
                            colors,
                            keep_existing_colors,
                        },
                        duration.clone(),
                    ));
                }
                out.push(mutate_obj(
                    subject,
                    ObjectMutation::BecomeCreatureTypes {
                        subtypes,
                        add_types,
                        keep_existing_types,
                        base_pt: Some(base_pt),
                        keywords,
                    },
                    duration,
                ));
                return Ok(out);
            }
        }
        ts.restore(cp);
    }

    // 6. Extended `<subj> doesn't/don't untap [during <owner> next [<N>] untap step(s)]`
    {
        let cp = ts.checkpoint();
        if ts.eat_any_phrase(&[&["doesn't", "untap"], &["don't", "untap"]]) {
            if ts.eat_word("during") {
                if ts.eat_any_phrase(&[
                    &["their", "next"],
                    &["the", "player's", "next"],
                    &["target", "player's", "next"],
                    &["target", "opponent's", "next"],
                    &["its", "controller's", "next"],
                    &["their", "controller's", "next"],
                    &["their", "controllers'", "next"],
                    &["that", "player's", "next"],
                    &["your", "next"],
                ]) {
                    let _ = ts.next_number(false);
                    if ts.eat_any_phrase(&[&["untap", "step"], &["untap", "steps"]]) {
                        let duration =
                            parse_trailing_duration(ts).unwrap_or(Duration::UntilYourNextTurn);
                        return Ok(vec![mutate_obj(
                            subject,
                            ObjectMutation::StateAction(ObjectStateAction::DoesntUntapNextUntap),
                            duration,
                        )]);
                    }
                }
            } else if ts.is_eof() {
                return Ok(vec![mutate_obj(
                    subject,
                    ObjectMutation::StateAction(ObjectStateAction::DoesntUntapNextUntap),
                    Duration::UntilYourNextTurn,
                )]);
            }
        }
        ts.restore(cp);
    }

    // 7. `<subj> becomes/become (all colors | legendary ...)`
    {
        let cp = ts.checkpoint();
        if ts.eat_any_word(&["becomes", "become"]) {
            if ts.eat_phrase(&["all", "colors"]) {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                return Ok(vec![mutate_obj(
                    subject,
                    ObjectMutation::BecomeColors {
                        colors: crate::ast::ColorMask::WHITE
                            .union(crate::ast::ColorMask::BLUE)
                            .union(crate::ast::ColorMask::BLACK)
                            .union(crate::ast::ColorMask::RED)
                            .union(crate::ast::ColorMask::GREEN),
                        keep_existing_colors: false,
                    },
                    duration,
                )]);
            }
            let _ = ts.eat_any_word(&["a", "an"]);
            if ts.eat_word("legendary") {
                let base_pt = ts.next_base_pt();
                let (add_types, colors, subtypes) =
                    eat_type_color_subtype_run(ts, true, false, false);
                let mut named_opt = super::tokens::eat_optional_named_clause(ts);
                let mut keywords = Vec::new();
                if ts.eat_word("with")
                    && let Ok((kws, _)) = try_parse(ts, crate::v2::filter::parse_keyword_list)
                {
                    keywords = kws;
                }
                if named_opt.is_none() {
                    named_opt = super::tokens::eat_optional_named_clause(ts);
                }
                if base_pt.is_some() || !add_types.is_empty() || !subtypes.is_empty() {
                    let (keep_existing_types, keep_existing_colors) =
                        super::eat_in_addition_to_other_types_any(ts);
                    let loses_all = ts.eat_any_phrase(&[
                        &["and", "loses", "all", "abilities"],
                        &["and", "lose", "all", "abilities"],
                        &["and", "loses", "all", "other", "abilities"],
                    ]);
                    let duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
                    let mut out = Vec::new();
                    if !colors.is_empty() {
                        out.push(mutate_obj(
                            subject.clone(),
                            ObjectMutation::BecomeColors {
                                colors,
                                keep_existing_colors,
                            },
                            duration.clone(),
                        ));
                    }
                    if let Some(name) = named_opt {
                        out.push(apply_continuous(
                            StaticAbility::SetNameStatic {
                                subject: subject.clone(),
                                name,
                            },
                            duration.clone(),
                        ));
                    }
                    if loses_all {
                        out.push(mutate_obj(
                            subject.clone(),
                            ObjectMutation::RemoveAllAbilities,
                            duration.clone(),
                        ));
                    }
                    out.push(mutate_obj(
                        subject,
                        ObjectMutation::BecomeCreatureTypes {
                            subtypes,
                            add_types,
                            keep_existing_types,
                            base_pt,
                            keywords,
                        },
                        duration,
                    ));
                    return Ok(out);
                }
            }
        }
        ts.restore(cp);
    }

    // 10. `<subj> assign(s) its/their combat damage [this turn] as though it/they weren't blocked`
    {
        let cp = ts.checkpoint();
        if ts.eat_any_word(&["assigns", "assign"])
            && ts.eat_any_word(&["its", "their"])
            && ts.eat_phrase(&["combat", "damage"])
        {
            let _ = ts.eat_phrase(&["this", "turn"]);
            if ts.eat_phrase(&["as", "though"])
                && ts.eat_any_word(&["it", "they"])
                && ts.eat_phrase(&["weren't", "blocked"])
            {
                return Ok(vec![apply_continuous(
                    StaticAbility::SubjectRule {
                        subject,
                        rule: crate::v2::ir::SubjectStaticRule::AssignDamageAsUnblocked,
                        condition: None,
                    },
                    Duration::UntilEndOfTurn,
                )]);
            }
        }
        ts.restore(cp);
    }

    // 11. `<subj> must be blocked each combat [this turn] if able`
    if ts.eat_any_phrase(&[
        &[
            "must", "be", "blocked", "each", "combat", "this", "turn", "if", "able",
        ],
        &["must", "be", "blocked", "each", "combat", "if", "able"],
    ]) {
        return Ok(vec![apply_continuous(
            StaticAbility::RuleRestriction {
                subject: Some(subject),
                rule: RuleRestrictionKind::MustBeBlocked,
                condition: None,
            },
            Duration::UntilEndOfTurn,
        )]);
    }

    // 12. `<subj> attacks that combat if able`
    if ts.eat_any_phrase(&[
        &["attacks", "that", "combat", "if", "able"],
        &["attack", "that", "combat", "if", "able"],
    ]) {
        return Ok(vec![mutate_obj(
            subject,
            ObjectMutation::StateAction(ObjectStateAction::MustAttackEachCombat),
            Duration::UntilEndOfCombat,
        )]);
    }

    // 13. `<subj> enters tapped and attacking [defending]`
    if ts.eat_any_phrase(&[
        &["enters", "tapped", "and", "attacking"],
        &["enter", "tapped", "and", "attacking"],
    ]) {
        let (defending, or_planeswalker_or_battle) =
            super::subject_verbs::parse_optional_defending_player(ts);
        let modifiers = EntryModifiers {
            tapped: true,
            attacking: true,
            ..EntryModifiers::default()
        };
        let mut out = vec![Effect::EntersTappedAndAttacking {
            actor: PlayerRef::You,
            subject: subject.clone(),
            from: Vec::new(),
            to: crate::v2::ir::ZoneDest {
                owner: crate::v2::ir::ZoneOwner::Any,
                zone: crate::v2::ir::ZoneKind::Battlefield,
                library_position: None,
                library_order: None,
                under_control: None,
            },
            defending,
            or_planeswalker_or_battle,
            modifiers,
            except: None,
            count: None,
        }];
        let gcp = ts.checkpoint();
        let _ = ts.eat_comma();
        if ts.eat_any_phrase(&[&["and", "gains"], &["and", "gain"]])
            && let Ok((kws, _)) = try_parse(ts, crate::v2::filter::parse_keyword_list)
            && !kws.is_empty()
        {
            let dur = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
            out.push(mutate_obj(subject, ObjectMutation::GrantKeywords(kws), dur));
        } else {
            ts.restore(gcp);
        }
        return Ok(out);
    }
    if ts.eat_any_phrase(&[&["enters", "tapped"], &["enter", "tapped"]]) {
        return Ok(vec![mutate_obj(
            subject,
            ObjectMutation::Tap,
            Duration::Instant,
        )]);
    }

    // 14. `<subj> loses/lose all other abilities [dur]`
    if ts.eat_any_phrase(&[
        &["loses", "all", "other", "abilities"],
        &["lose", "all", "other", "abilities"],
    ]) {
        let duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
        return Ok(vec![mutate_obj(
            subject,
            ObjectMutation::RemoveAllAbilities,
            duration,
        )]);
    }

    // 15. Extended `loses`/`lose` predicates
    {
        let cp = ts.checkpoint();
        if ts.eat_any_word(&["loses", "lose"]) {
            let player = match subject {
                SubjectRef::Player(p) => p,
                _ => PlayerRef::ThatPlayer,
            };
            if ts.eat_phrase(&["all", "unspent", "mana"]) {
                return Ok(vec![super::player_action(
                    player,
                    PlayerActionKind::LoseAllUnspentMana,
                    Duration::Instant,
                )]);
            }
            if ts.eat_any_phrase(&[
                &["all", "land", "types", "and", "abilities"],
                &["all", "other", "land", "types", "and", "abilities"],
            ]) {
                let mut out = vec![
                    mutate_obj(
                        subject.clone(),
                        ObjectMutation::BecomeCreatureTypes {
                            subtypes: Vec::new(),
                            add_types: CardTypeMask::EMPTY,
                            keep_existing_types: false,
                            base_pt: None,
                            keywords: Vec::new(),
                        },
                        Duration::Permanent,
                    ),
                    mutate_obj(
                        subject.clone(),
                        ObjectMutation::RemoveAllAbilities,
                        Duration::Permanent,
                    ),
                ];
                let hcp = ts.checkpoint();
                if ts.eat_any_phrase(&[&["and", "has"], &["and", "have"]])
                    && let Some(quoted) = ts.next_quoted()
                {
                    if let Ok(compiled) = compile_quoted_face(ts, "~", "Land", quoted) {
                        out.push(mutate_obj(
                            subject,
                            ObjectMutation::GrantAbility(Box::new(compiled)),
                            Duration::Permanent,
                        ));
                    } else {
                        ts.restore(hcp);
                    }
                } else {
                    ts.restore(hcp);
                }
                return Ok(out);
            }
            if ts.eat_word("all") {
                if ts.eat_word("but")
                    && let Ok(keep) = try_parse(ts, parse_value_expr)
                    && ts.eat_word("life")
                {
                    return Ok(vec![Effect::AdjustLife {
                        player,
                        amount: keep,
                        op: crate::v2::ir::LifeOp::Set,
                    }]);
                }
                let kind = opt(ts, crate::v2::filter::parse_counter_kind)
                    .unwrap_or(crate::v2::ir::CounterKind::Any);
                if ts.eat_any_word(&["counters", "counter"]) {
                    return Ok(vec![mutate_obj(
                        subject,
                        ObjectMutation::RemoveCounters {
                            kind,
                            count: None,
                            all: true,
                        },
                        Duration::Instant,
                    )]);
                }
            }
            if ts.eat_any_phrase(&[
                &["a", "third", "of", "their", "life"],
                &["a", "third", "of", "your", "life"],
            ]) {
                let rounding = eat_rounding(ts, Rounding::Up);
                return Ok(vec![Effect::AdjustLife {
                    player,
                    amount: ValueExpr::Div {
                        expr: Box::new(ValueExpr::PlayerStat {
                            player,
                            stat: crate::ast::PlayerStatKind::LifeTotal,
                        }),
                        denom: 3,
                        rounding,
                    },
                    op: crate::v2::ir::LifeOp::Lose,
                }]);
            }
            if matches!(
                subject,
                SubjectRef::Player(_) | SubjectRef::TargetPlayer { .. }
            ) && let Ok(amt) = try_parse(ts, parse_value_expr)
                && ts.eat_word("life")
            {
                let p = match subject {
                    SubjectRef::Player(p) => p,
                    SubjectRef::TargetPlayer { opponent_only, .. } => {
                        if opponent_only {
                            PlayerRef::TargetOpponent
                        } else {
                            PlayerRef::TargetPlayer
                        }
                    }
                    _ => player,
                };
                return Ok(vec![Effect::AdjustLife {
                    player: p,
                    amount: amt,
                    op: crate::v2::ir::LifeOp::Lose,
                }]);
            }
        }
        ts.restore(cp);
    }

    // 16. `is colorless`, `is sacrificed by its controller`, `can cast only one more spell`
    if ts.eat_any_phrase(&[&["is", "colorless"], &["are", "colorless"]]) {
        let duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
        return Ok(vec![mutate_obj(
            subject,
            ObjectMutation::BecomeColors {
                colors: crate::ast::ColorMask::EMPTY,
                keep_existing_colors: false,
            },
            duration,
        )]);
    }
    if ts.eat_any_phrase(&[
        &["is", "sacrificed", "by", "its", "controller"],
        &["are", "sacrificed", "by", "their", "controllers"],
    ]) {
        return Ok(vec![simple_zone_op(
            PlayerRef::EachPlayer,
            crate::v2::ir::ZoneOpKind::Sacrifice,
            subject,
            Vec::new(),
            None,
        )]);
    }
    if ts.eat_phrase(&["can", "cast", "only", "one", "more", "spell"]) {
        let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
        let player = match subject {
            SubjectRef::Player(p) => p,
            _ => PlayerRef::EachPlayer,
        };
        return Ok(vec![apply_continuous(
            StaticAbility::PlayerRestriction {
                player,
                restriction: PlayerRestrictionKind::CantCastMoreThanOnePerTurn,
                condition: None,
            },
            duration,
        )]);
    }

    // 17. `[this turn] that are <colors> cost(s) {M} less/more to cast` + inline token/mana replacement predicates
    {
        let cp = ts.checkpoint();
        let _ = ts.eat_phrase(&["this", "turn"]);
        if ts.eat_phrase(&["that", "are"]) {
            let mut saw_c = false;
            while let Some(w) = ts.peek_word() {
                let low = w.to_ascii_lowercase();
                if crate::vocab::lookup_color(&low).is_some()
                    || matches!(low.as_str(), "and/or" | "or" | "and")
                {
                    saw_c |= crate::vocab::lookup_color(&low).is_some();
                    ts.next_word();
                } else {
                    break;
                }
            }
            if saw_c
                && ts.eat_any_word(&["cost", "costs"])
                && let Some(delta) = ts.eat_mana_cost()
            {
                let less = if ts.eat_phrase(&["less", "to", "cast"]) {
                    Some(true)
                } else if ts.eat_phrase(&["more", "to", "cast"]) {
                    Some(false)
                } else {
                    None
                };
                if let Some(less) = less {
                    let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                    return Ok(vec![apply_continuous(
                        StaticAbility::CostModifier {
                            subject: crate::v2::ir::ObjectFilter {
                                any_spell: true,
                                ..Default::default()
                            },
                            self_spell: false,
                            delta,
                            less,
                            scale: None,
                            min_mana: None,
                            condition: None,
                        },
                        duration,
                    )]);
                }
            }
        }
        ts.restore(cp);
    }

    // 18. Stage 4C extended subject predicates
    // 18a. `it was blocking that (had become blocked by only <subj> | hadn't become blocked by another creature) [this combat] become unblocked` (`False Orders`, `Ydwen Efreet`, `Balduvian Warlord`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["it", "was", "blocking", "that"]) {
            let pred_opt = if ts.eat_phrase(&["had", "become", "blocked", "by", "only"])
                && let Ok(only_subj) = try_parse(ts, parse_subject_ref)
                && !matches!(only_subj, SubjectRef::Player(_))
            {
                Some(
                    crate::v2::ir::FilterPredicate::BlockedOrWasBlockedThisTurn {
                        by: None,
                        only_by: Some(Box::new(only_subj)),
                        negated_other_blocker: false,
                    },
                )
            } else if ts.eat_phrase(&["hadn't", "become", "blocked", "by"])
                && let Ok(other_flt) = try_parse(ts, crate::v2::filter::parse_object_filter)
                && ((other_flt.any_types.0 & CardTypeMask::CREATURE.0) != 0)
            {
                Some(
                    crate::v2::ir::FilterPredicate::BlockedOrWasBlockedThisTurn {
                        by: Some(Box::new(other_flt)),
                        only_by: None,
                        negated_other_blocker: true,
                    },
                )
            } else {
                None
            };
            if let Some(pred) = pred_opt {
                let dur = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfCombat);
                if ts.eat_phrase(&["become", "unblocked"]) {
                    let refined = match subject {
                        SubjectRef::All(mut flt) => {
                            flt.predicates.push(pred);
                            SubjectRef::All(flt)
                        }
                        SubjectRef::Group(mut flt) => {
                            flt.predicates.push(pred);
                            SubjectRef::Group(flt)
                        }
                        SubjectRef::Each(mut flt) => {
                            flt.predicates.push(pred);
                            SubjectRef::Each(flt)
                        }
                        other => other,
                    };
                    return Ok(vec![mutate_obj(
                        refined,
                        ObjectMutation::StateAction(ObjectStateAction::BecomeUnblocked),
                        dur,
                    )]);
                }
            }
        }
        ts.restore(cp);
    }

    // 18b. `[in each sector] can be blocked [this turn] only by creatures in the same sector`
    {
        let cp = ts.checkpoint();
        let _ = ts.eat_phrase(&["in", "each", "sector"]);
        if ts.eat_phrase(&["can", "be", "blocked"]) {
            let dur = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
            if ts.eat_phrase(&["only", "by"])
                && let Ok(blk_flt) = try_parse(ts, crate::v2::filter::parse_object_filter)
                && ((blk_flt.any_types.0 & CardTypeMask::CREATURE.0) != 0)
                && (blk_flt
                    .predicates
                    .contains(&crate::v2::ir::FilterPredicate::InSameSector)
                    || ts.eat_phrase(&["in", "the", "same", "sector"]))
            {
                return Ok(vec![apply_continuous(
                    StaticAbility::RuleRestriction {
                        subject: Some(subject),
                        rule: RuleRestrictionKind::BlockedOnlyBySameSector,
                        condition: None,
                    },
                    dur,
                )]);
            }
        }
        ts.restore(cp);
    }

    // 18c. `in a pile that can block the creature that pile is assigned to does so`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["in", "a", "pile", "that", "can", "block"])
            && let Ok(tgt) = try_parse(ts, parse_subject_ref)
            && !matches!(tgt, SubjectRef::Player(_))
            && ts.eat_phrase(&["that", "pile", "is", "assigned", "to", "does", "so"])
        {
            return Ok(vec![mutate_obj(
                subject,
                ObjectMutation::MustBlockThisTurn(Some(Box::new(tgt))),
                Duration::UntilEndOfCombat,
            )]);
        }
        ts.restore(cp);
    }

    // 18c2. `[exactly one of <atk>] stops blocking it and is blocking <other>`
    {
        let cp = ts.checkpoint();
        let (opt_exact_ok, atk) = if ts.eat_phrase(&["exactly", "one", "of"]) {
            match try_parse(ts, parse_subject_ref) {
                Ok(s) if !matches!(s, SubjectRef::Player(_)) => (true, Some(s)),
                _ => (false, None),
            }
        } else {
            (true, None)
        };
        if opt_exact_ok
            && ts.eat_phrase(&["stops", "blocking", "it", "and", "is", "blocking"])
            && let Ok(other) = try_parse(ts, parse_subject_ref)
            && !matches!(other, SubjectRef::Player(_))
        {
            return Ok(vec![mutate_obj(
                subject,
                ObjectMutation::StopBlockingAndBlockOther {
                    old: atk.map(Box::new),
                    new_target: Box::new(other),
                },
                Duration::UntilEndOfCombat,
            )]);
        }
        ts.restore(cp);
    }

    // 18c3. `[then] blocks <all_creatures> the other was blocking`
    {
        let cp = ts.checkpoint();
        let _ = ts.eat_word("then");
        if ts.eat_any_word(&["blocks", "block"])
            && let Ok(all_c) = try_parse(ts, parse_subject_ref)
            && !matches!(all_c, SubjectRef::Player(_))
            && ts.eat_phrase(&["the", "other", "was", "blocking"])
        {
            return Ok(vec![mutate_obj(
                subject,
                ObjectMutation::BlockCreaturesOtherWasBlocking {
                    creatures: Box::new(all_c),
                },
                Duration::UntilEndOfCombat,
            )]);
        }
        ts.restore(cp);
    }

    // 18d. `that would be created under an opponent's control [this turn] is created under your control instead` (`Crafty Cutpurse`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["that", "would", "be", "created", "under"])
            && ts.eat_phrase(&["an", "opponent's", "control"])
        {
            let dur = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
            if ts.eat_phrase(&["is", "created", "under", "your", "control", "instead"]) {
                return Ok(vec![apply_replacement(
                    crate::v2::ir::Replacement::TokenControllerOverride {
                        from: PlayerRef::AnyOpponent,
                        to: PlayerRef::You,
                    },
                    dur,
                )]);
            }
        }
        ts.restore(cp);
    }

    // 18e. `for mana produce <mana_spec> instead of any other (color|type)` (`Hall of Gemstone`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["for", "mana"])
            && ts.eat_any_word(&["produce", "produces"])
            && let Some(produce) = parse_override_mana_spec(ts)
            && ts.eat_phrase(&["instead", "of", "any", "other"])
            && ts.eat_any_word(&["color", "type"])
        {
            let filter = match subject {
                SubjectRef::All(f) | SubjectRef::Group(f) | SubjectRef::Each(f) => *f,
                _ => crate::v2::ir::ObjectFilter {
                    any_types: CardTypeMask::LAND,
                    ..Default::default()
                },
            };
            return Ok(vec![apply_continuous(
                StaticAbility::TapLandForManaColorOverride {
                    filter,
                    produce,
                    condition: None,
                },
                Duration::UntilEndOfTurn,
            )]);
        }
        ts.restore(cp);
    }

    // 18g. `with the chosen ability loses it and <to_subj> gains it` (`Phyrexian Splicer`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["with", "the", "chosen", "ability", "loses", "it", "and"])
            && let Ok(to) = try_parse(ts, parse_subject_ref)
            && ts.eat_phrase(&["gains", "it"])
        {
            let dur = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
            return Ok(vec![mutate_obj(
                subject.clone(),
                ObjectMutation::GainAbilityFromChosenAndLose {
                    from: Box::new(subject),
                    to: Box::new(to),
                },
                dur,
            )]);
        }
        ts.restore(cp);
    }

    // 18h. `played this way enters tapped` (`Lightstall Inquisitor`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["played", "this", "way", "enters", "tapped"]) {
            return Ok(vec![apply_continuous(
                StaticAbility::SubjectRule {
                    subject,
                    rule: crate::v2::ir::SubjectStaticRule::EntersTapped,
                    condition: None,
                },
                Duration::ForAsLongAsExiled,
            )]);
        }
        ts.restore(cp);
    }

    // 18i. `with a name originally printed in the <Expansion> expansion is sacrificed by its controller` (`Golgothian Sylex`)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["with", "a", "name", "originally", "printed", "in", "the"])
            && let Some(exp) = super::exotic_patterns::parse_proper_name_string(ts)
            && ts.eat_phrase(&["expansion", "is", "sacrificed", "by", "its", "controller"])
        {
            let refined = match subject {
                SubjectRef::Each(mut flt) => {
                    flt.predicates
                        .push(crate::v2::ir::FilterPredicate::OriginallyPrintedInExpansion(exp));
                    SubjectRef::Each(flt)
                }
                SubjectRef::All(mut flt) => {
                    flt.predicates
                        .push(crate::v2::ir::FilterPredicate::OriginallyPrintedInExpansion(exp));
                    SubjectRef::All(flt)
                }
                SubjectRef::Group(mut flt) => {
                    flt.predicates
                        .push(crate::v2::ir::FilterPredicate::OriginallyPrintedInExpansion(exp));
                    SubjectRef::Group(flt)
                }
                other => other,
            };
            return Ok(vec![simple_zone_op(
                PlayerRef::EachPlayer,
                crate::v2::ir::ZoneOpKind::Sacrifice,
                refined,
                Vec::new(),
                None,
            )]);
        }
        ts.restore(cp);
    }

    // 18j. `[permanently] steals <victim>'s text box` (`Phoebe, Head of S.N.E.A.K.`)
    {
        let cp = ts.checkpoint();
        let permanent = ts.eat_word("permanently");
        if ts.eat_any_word(&["steal", "steals"])
            && let Some(victim) = try_parse_possessive_victim_for_text_box(ts)
            && ts.eat_phrase(&["text", "box"])
        {
            let duration = if permanent {
                Duration::Permanent
            } else {
                parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn)
            };
            return Ok(vec![Effect::StealTextBox {
                thief: subject,
                victim,
                duration,
            }]);
        }
        ts.restore(cp);
    }

    // 18k. `becomes one of those counters` / `becomes a/an <counter_kind> counter` (`Everythingamajig`)
    {
        let cp = ts.checkpoint();
        if ts.eat_any_word(&["become", "becomes"]) {
            if ts.eat_phrase(&["one", "of", "those", "counters"]) {
                return Ok(vec![Effect::ChangeCounterKind {
                    counter: subject,
                    to: crate::v2::ir::CounterKind::ReferencedByObject,
                }]);
            }
            let _ = ts.eat_any_word(&["a", "an"]);
            if let Ok(kind) = try_parse(ts, crate::v2::filter::parse_counter_kind)
                && ts.eat_any_word(&["counter", "counters"])
            {
                return Ok(vec![Effect::ChangeCounterKind {
                    counter: subject,
                    to: kind,
                }]);
            }
        }
        ts.restore(cp);
    }

    // 18l. `become(s) blocked by <blocker>` (`Noble Ox`: `all unblocked creatures attacking you become blocked by ~`)
    {
        let cp = ts.checkpoint();
        if ts.eat_any_phrase(&[&["become", "blocked", "by"], &["becomes", "blocked", "by"]])
            && let Ok(blocker) = try_parse(ts, parse_subject_ref)
        {
            return Ok(vec![Effect::BecomeBlockedBy {
                attackers: subject,
                blocker,
            }]);
        }
        ts.restore(cp);
    }

    Err(ts.err("expected verb predicate after subject"))
}

fn try_parse_possessive_victim_for_text_box(ts: &mut TokenStream<'_>) -> Option<SubjectRef> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["target", "creature's"]) {
        return Some(SubjectRef::TargetObject {
            filter: Box::new(crate::v2::ir::ObjectFilter {
                all_types: crate::ast::CardTypeMask::CREATURE,
                ..Default::default()
            }),
            count: crate::v2::ir::TargetCount::Exact(1),
            another: false,
        });
    }
    if ts.eat_phrase(&["that", "creature's"]) {
        return Some(SubjectRef::Anaphora(
            crate::v2::ir::AnaphoraRef::ThatCreature,
        ));
    }
    if ts.eat_phrase(&["target", "permanent's"]) {
        return Some(SubjectRef::TargetObject {
            filter: Box::new(crate::v2::ir::ObjectFilter {
                any_permanent: true,
                ..Default::default()
            }),
            count: crate::v2::ir::TargetCount::Exact(1),
            another: false,
        });
    }
    ts.restore(cp);
    None
}

fn parse_override_mana_spec(ts: &mut TokenStream<'_>) -> Option<crate::v2::ir::ManaSpec> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["mana", "of", "the", "chosen", "color"]) {
        return Some(crate::v2::ir::ManaSpec::ChosenColor(ValueExpr::Const(1)));
    }
    if ts.eat_phrase(&["colorless", "mana"]) {
        return Some(crate::v2::ir::ManaSpec::Exact(crate::v2::ir::ManaCost {
            symbols: vec![crate::v2::ir::ManaSymbol::Colorless],
        }));
    }
    if let Some(mc) = ts.eat_mana_cost() {
        return Some(crate::v2::ir::ManaSpec::Exact(mc));
    }
    ts.restore(cp);
    None
}
