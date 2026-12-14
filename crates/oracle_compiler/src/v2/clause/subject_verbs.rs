//! Subject-initiated verb frames and trailing duration clauses for `v2`.

use crate::ast::CardTypeMask;
use crate::v2::condition::parse_condition;
use crate::v2::filter::{
    parse_counter_kind, parse_keyword_list, parse_object_filter, parse_player_ref,
    parse_subject_ref,
};
use crate::v2::ir::{
    AnaphoraRef, CharacteristicKind, ChoiceKind, Duration, Effect, EntryModifiers,
    ObjectKeywordAction, ObjectMutation, ObjectStateAction, PlayerMutation, PlayerRef, Replacement,
    RuleRestrictionKind, ScaledPlayerAction, StaticAbility, SubjectRef, SubjectStaticRule,
    ValueExpr,
};
use crate::v2::lexer::TokenKind;
use crate::v2::parser::{PResult, TokenStream, opt, try_parse};
use crate::v2::value::{parse_for_each_expr, parse_value_expr};
use crate::vocab::lookup_card_type;

pub(super) use super::subject_combat::parse_trailing_duration;
use super::subject_combat::{parse_damage_target, parse_subject_cant};
use super::{
    apply_continuous, apply_replacement, compile_quoted_permanent, eat_type_color_subtype_run,
    mutate_obj, mutate_player, prompt_choice,
};

const DONT_UNTAP_STEPS: &[&[&str]] = &[
    &["your", "next", "untap", "step"],
    &["its", "controller's", "next", "untap", "step"],
    &["their", "controllers'", "next", "untap", "steps"],
    &["the", "hydra's", "next", "untap", "step"],
    &["the", "horde's", "next", "untap", "step"],
    &["xenagos's", "next", "untap", "step"],
];

/// Parse optional defending player (and trailing `or a planeswalker [or battle] they control`) after `attacking`.
pub(super) fn parse_optional_defending_player(
    ts: &mut TokenStream<'_>,
) -> (Option<PlayerRef>, bool) {
    let cp = ts.checkpoint();
    let defending = if ts.eat_any_phrase(&[
        &["that", "player"],
        &["that", "opponent"],
        &["him", "or", "her"],
        &["them"],
    ]) {
        Some(PlayerRef::ThatPlayer)
    } else if ts.eat_any_phrase(&[&["the", "defending", "player"], &["defending", "player"]]) {
        Some(PlayerRef::DefendingPlayer)
    } else if ts.eat_any_phrase(&[
        &["an", "opponent", "of", "your", "choice"],
        &["an", "opponent"],
    ]) {
        Some(PlayerRef::AnyOpponent)
    } else if ts.eat_phrase(&["target", "opponent"]) {
        Some(PlayerRef::TargetOpponent)
    } else if ts.eat_phrase(&["target", "player"]) {
        Some(PlayerRef::TargetPlayer)
    } else if ts.eat_word("you") {
        Some(PlayerRef::You)
    } else if !ts.peek_word().is_some_and(|w| {
        matches!(
            w.to_ascii_lowercase().as_str(),
            "and"
                | "with"
                | "until"
                | "unless"
                | "if"
                | "for"
                | "under"
                | "at"
                | "exile"
                | "sacrifice"
                | "then"
        )
    }) {
        if let Ok(p) = try_parse(ts, parse_player_ref) {
            Some(p)
        } else {
            ts.restore(cp);
            None
        }
    } else {
        None
    };
    let or_planeswalker_or_battle = if defending.is_some() {
        ts.eat_any_phrase(&[
            &["or", "a", "planeswalker", "or", "battle", "they", "control"],
            &["or", "a", "planeswalker", "that", "player", "controls"],
            &["or", "a", "planeswalker", "they", "control"],
            &["or", "planeswalker", "they", "control"],
        ])
    } else {
        false
    };
    (defending, or_planeswalker_or_battle)
}

fn try_parse_and_cant_rider(
    ts: &mut TokenStream<'_>,
    post_duration: bool,
) -> Option<ObjectMutation> {
    let mut_opt = if ts.eat_any_phrase(&[
        &[
            "and", "can't", "be", "blocked", "this", "turn", "except", "by",
        ],
        &["and", "can't", "be", "blocked", "except", "by"],
    ]) && let Ok(flt) = try_parse(ts, crate::v2::filter::parse_object_filter)
    {
        Some(ObjectMutation::ApplyRule(
            RuleRestrictionKind::CantBeBlockedExceptBy(Box::new(flt)),
        ))
    } else if ts.eat_any_phrase(&[
        &["and", "can't", "be", "blocked", "this", "turn", "by"],
        &["and", "can't", "be", "blocked", "by"],
    ]) && let Ok(flt) = try_parse(ts, crate::v2::filter::parse_object_filter)
    {
        Some(ObjectMutation::ApplyRule(
            RuleRestrictionKind::CantBeBlockedBy(Box::new(flt)),
        ))
    } else if ts.eat_phrase(&["and", "can't", "be", "blocked"]) {
        Some(ObjectMutation::ApplyRule(
            RuleRestrictionKind::CantBeBlocked,
        ))
    } else if ts.eat_phrase(&["and", "can't", "block"]) {
        Some(ObjectMutation::ApplyRule(RuleRestrictionKind::CantBlock))
    } else if ts.eat_phrase(&["and", "can't", "attack"]) {
        Some(ObjectMutation::ApplyRule(RuleRestrictionKind::CantAttack))
    } else if !post_duration
        && ts.eat_any_phrase(&[
            &[
                "and",
                "its",
                "activated",
                "abilities",
                "can't",
                "be",
                "activated",
            ],
            &[
                "and",
                "their",
                "activated",
                "abilities",
                "can't",
                "be",
                "activated",
            ],
        ])
    {
        return Some(ObjectMutation::ApplyRule(
            RuleRestrictionKind::ActivatedAbilitiesCantBeActivated {
                except_mana: crate::v2::static_ability::eat_except_mana_abilities(ts),
            },
        ));
    } else if post_duration && ts.eat_phrase(&["and", "can", "block", "an", "additional"]) {
        let extra = ts
            .next_number(false)
            .and_then(|n| u8::try_from(n).ok())
            .unwrap_or(1);
        let _ = ts.eat_any_word(&["creature", "creatures"]);
        let _ = ts.eat_phrase(&["each", "combat"]);
        Some(ObjectMutation::CanBlockAdditional(extra))
    } else {
        None
    };
    if post_duration && mut_opt.is_some() {
        let _ = parse_trailing_duration(ts);
    }
    mut_opt
}

fn parse_divided_damage_target(ts: &mut TokenStream<'_>) -> PResult<SubjectRef> {
    if let Ok(tgt) = try_parse(ts, parse_subject_ref) {
        return Ok(tgt);
    }
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["any", "number", "of"]) {
        let has_those = ts.eat_word("those");
        if let Ok(mut flt) = try_parse(ts, parse_object_filter) {
            if has_those {
                flt.predicates
                    .push(crate::v2::ir::FilterPredicate::AmongPriorCards);
            }
            return Ok(SubjectRef::Counted {
                filter: Box::new(flt),
                count: crate::v2::ir::CountSpec {
                    count: ValueExpr::Const(0),
                    up_to: false,
                    any_number: true,
                },
            });
        }
    }
    ts.restore(cp);
    parse_subject_ref(ts)
}

fn eat_didnt_action_this_way(ts: &mut TokenStream<'_>) {
    if ts.eat_phrase(&["do", "so"]) {
        return;
    }
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["sacrifice", "a", "permanent"]) {
        let _ = ts.eat_phrase(&["or", "discard", "a", "card"]);
        if ts.eat_phrase(&["this", "way"]) {
            return;
        }
    }
    ts.restore(cp);
}

fn try_parse_damage_to_who_player(
    ts: &mut TokenStream<'_>,
    source: &SubjectRef,
    amount: &ValueExpr,
) -> Option<Effect> {
    let cp = ts.checkpoint();
    let rel_player = if ts.eat_phrase(&["each", "opponent"]) {
        Some(PlayerRef::EachOpponent)
    } else if ts.eat_phrase(&["each", "player"]) {
        Some(PlayerRef::EachPlayer)
    } else {
        None
    };
    if let Some(rp) = rel_player {
        if ts.eat_any_phrase(&[&["who", "didn't"], &["who", "can't"]]) {
            eat_didnt_action_this_way(ts);
            return Some(Effect::ForEach {
                over: crate::v2::ir::ForEachDomain::EachPlayerWhoCant(rp),
                body: vec![Effect::DealDamage {
                    source: source.clone(),
                    target: SubjectRef::Player(PlayerRef::ThatPlayer),
                    amount: amount.clone(),
                    divided_by: None,
                }],
            });
        }
        if ts.eat_phrase(&["who", "discarded", "their", "hand", "this", "way"]) {
            return Some(Effect::ForEach {
                over: crate::v2::ir::ForEachDomain::EachPlayerWhoDoes(rp),
                body: vec![Effect::DealDamage {
                    source: source.clone(),
                    target: SubjectRef::Player(PlayerRef::ThatPlayer),
                    amount: amount.clone(),
                    divided_by: None,
                }],
            });
        }
        let speed_op = if ts.eat_phrase(&["who", "doesn't", "have", "max", "speed"]) {
            Some(crate::ast::CompareOp::Lt)
        } else if ts.eat_phrase(&["who", "has", "max", "speed"]) {
            Some(crate::ast::CompareOp::Ge)
        } else {
            None
        };
        if let Some(op) = speed_op {
            return Some(Effect::ForEach {
                over: crate::v2::ir::ForEachDomain::Player(rp),
                body: vec![Effect::BranchCondition {
                    condition: crate::v2::ir::ConditionExpr::Compare {
                        lhs: Box::new(ValueExpr::Speed(PlayerRef::ThatPlayer)),
                        op,
                        rhs: Box::new(ValueExpr::Const(4)),
                    },
                    then_body: vec![Effect::DealDamage {
                        source: source.clone(),
                        target: SubjectRef::Player(PlayerRef::ThatPlayer),
                        amount: amount.clone(),
                        divided_by: None,
                    }],
                    else_body: Vec::new(),
                }],
            });
        }
    }
    ts.restore(cp);
    None
}

/// Subject-headed verb frames (`<src> deals ...`, `<subj> gets ...`, `<subj> gains ...`,
/// `<subj> becomes ...`, `<subj> is goaded ...`, `<subj> can't ...`).
pub(super) fn parse_subject_verb_frame(ts: &mut TokenStream<'_>) -> PResult<Vec<Effect>> {
    let mut effects = parse_subject_verb_frame_inner(ts)?;
    dedup_cloned_compound_verb_targets(&mut effects);
    Ok(effects)
}

/// When a single subject-headed sentence parses ONE `SubjectRef::TargetObject` and clones it
/// across multiple compound-verb effects (e.g. `"target artifact creature becomes blue and
/// isn't an artifact"` or `"target creature gets +1/+1 and gains haste"`), rewrite the cloned
/// subject on effects[1..] to `Anaphora(SameTarget)` so CR 115.3 only counts distinct `"target"`
/// instances as separate target slots.
fn dedup_cloned_compound_verb_targets(effects: &mut [Effect]) {
    if effects.len() < 2 {
        return;
    }
    let first_target = match &effects[0] {
        Effect::MutateObject { subject, .. }
            if matches!(subject, SubjectRef::TargetObject { .. }) =>
        {
            subject.clone()
        }
        Effect::ApplyContinuous { effect, .. } => match effect.as_ref() {
            StaticAbility::SubjectRule { subject, .. }
                if matches!(subject, SubjectRef::TargetObject { .. }) =>
            {
                subject.clone()
            }
            _ => return,
        },
        _ => return,
    };
    fn rewrite_cloned_targets(effects: &mut [Effect], first_target: &SubjectRef) {
        for eff in effects {
            match eff {
                Effect::MutateObject { subject, .. }
                | Effect::ZoneOp { subject, .. }
                | Effect::EntersTappedAndAttacking { subject, .. }
                    if subject == first_target =>
                {
                    *subject = SubjectRef::Anaphora(AnaphoraRef::SameTarget);
                }
                Effect::DealDamage { source, .. } if source == first_target => {
                    *source = SubjectRef::Anaphora(AnaphoraRef::SameTarget);
                }
                Effect::ApplyContinuous { effect, .. } => {
                    if let StaticAbility::SubjectRule { subject, .. } = effect.as_mut()
                        && subject == first_target
                    {
                        *subject = SubjectRef::Anaphora(AnaphoraRef::SameTarget);
                    }
                }
                Effect::BranchCondition {
                    then_body,
                    else_body,
                    ..
                } => {
                    rewrite_cloned_targets(then_body, first_target);
                    rewrite_cloned_targets(else_body, first_target);
                }
                Effect::ScopedDuration { body, .. }
                | Effect::BindVariable { body, .. }
                | Effect::Optional { body, .. }
                | Effect::IfPrevious { body, .. }
                | Effect::ForEach { body, .. }
                | Effect::ReplacePrevious(body) => {
                    rewrite_cloned_targets(body, first_target);
                }
                _ => {}
            }
        }
    }
    rewrite_cloned_targets(&mut effects[1..], &first_target);
}

fn parse_subject_verb_frame_inner(ts: &mut TokenStream<'_>) -> PResult<Vec<Effect>> {
    // `It becomes night` / `It becomes day`
    {
        let dn_cp = ts.checkpoint();
        if ts.eat_phrase(&["it", "becomes", "night"]) {
            return Ok(vec![super::player_action(
                PlayerRef::You,
                crate::v2::ir::PlayerActionKind::BecomeNight,
                Duration::Permanent,
            )]);
        }
        ts.restore(dn_cp);
        if ts.eat_phrase(&["it", "becomes", "day"]) {
            return Ok(vec![super::player_action(
                PlayerRef::You,
                crate::v2::ir::PlayerActionKind::BecomeDay,
                Duration::Permanent,
            )]);
        }
        ts.restore(dn_cp);
        if ts.eat_tilde() && ts.eat_phrase(&["can", "be", "your", "commander"]) {
            return Ok(vec![apply_continuous(
                StaticAbility::GlobalFlag(crate::v2::ir::StaticFlagKind::CanBeCommander),
                Duration::Permanent,
            )]);
        }
        ts.restore(dn_cp);
        // `<subj>'s artist becomes the artist of your choice [dur]` (`Brushstroke Paintermage`)
        {
            let acp = ts.checkpoint();
            let start_idx = ts.pos;
            for offset in 0..6 {
                let Some(tok) = ts.tokens.get(start_idx + offset) else {
                    break;
                };
                if let TokenKind::Word(w) = tok.kind
                    && let Some(stem) = w.strip_suffix("'s").or_else(|| w.strip_suffix("\u{2019}s"))
                    && !stem.is_empty()
                    && ts.tokens.get(start_idx + offset + 1).is_some_and(|nt| {
                        matches!(nt.kind, TokenKind::Word(nw) if nw.eq_ignore_ascii_case("artist"))
                    })
                {
                    let mut synthetic: Vec<crate::v2::lexer::Token<'_>> =
                        ts.tokens[start_idx..=start_idx + offset].to_vec();
                    if let Some(last) = synthetic.last_mut() {
                        last.kind = TokenKind::Word(stem);
                    }
                    let mut sub_ts = TokenStream::new(ts.source, &synthetic, ts.vocab, ts.stage);
                    if let Ok(subject) = parse_subject_ref(&mut sub_ts)
                        && sub_ts.is_eof()
                    {
                        for _ in 0..=offset + 1 {
                            ts.next_tok();
                        }
                        if ts.eat_phrase(&["becomes", "the", "artist", "of", "your", "choice"]) {
                            let dur = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
                            return Ok(vec![mutate_obj(
                                subject,
                                ObjectMutation::SetArtist {
                                    artist: crate::v2::ir::ArtistSpec::OfYourChoice,
                                },
                                dur,
                            )]);
                        }
                    }
                    break;
                }
            }
            ts.restore(acp);
        }
    }
    // `(It's|They're) (no longer suspected | no longer snow | goaded [dur])`
    {
        let st_cp = ts.checkpoint();
        let subj_opt = if ts.eat_word("it's") {
            Some(SubjectRef::Anaphora(AnaphoraRef::It))
        } else if ts.eat_word("they're") {
            Some(SubjectRef::Anaphora(AnaphoraRef::Them))
        } else {
            None
        };
        if let Some(subj) = subj_opt {
            if ts.eat_phrase(&["no", "longer", "suspected"]) {
                return Ok(vec![mutate_obj(
                    subj,
                    ObjectMutation::StateAction(ObjectStateAction::NoLongerSuspected),
                    Duration::Permanent,
                )]);
            }
            if ts.eat_phrase(&["no", "longer", "snow"]) {
                return Ok(vec![mutate_obj(
                    subj,
                    ObjectMutation::StateAction(ObjectStateAction::NoLongerSnow),
                    Duration::Permanent,
                )]);
            }
            if ts.eat_phrase(&["no", "longer", "goaded"]) {
                return Ok(vec![mutate_obj(
                    subj,
                    ObjectMutation::StateAction(ObjectStateAction::NoLongerGoaded),
                    Duration::Permanent,
                )]);
            }
            if ts.eat_word("goaded") {
                let dur = parse_trailing_duration(ts).unwrap_or(Duration::UntilYourNextTurn);
                return Ok(vec![mutate_obj(
                    subj,
                    ObjectMutation::StateAction(ObjectStateAction::Goad),
                    dur,
                )]);
            }
            if ts.eat_word("attacking")
                && let Ok(tgt) = try_parse(ts, parse_subject_ref)
            {
                return Ok(vec![mutate_obj(
                    subj,
                    ObjectMutation::AttackingTarget(Box::new(tgt)),
                    Duration::UntilEndOfCombat,
                )]);
            }
        }
        ts.restore(st_cp);
    }
    // `all phased-out <flt> phase in` (`Time and Tide`)
    {
        let ph_cp = ts.checkpoint();
        if ts.eat_phrase(&["all", "phased-out"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && !flt.is_empty()
            && ts.eat_phrase(&["phase", "in"])
        {
            return Ok(vec![mutate_obj(
                SubjectRef::All(Box::new(flt)),
                ObjectMutation::StateAction(ObjectStateAction::PhaseIn),
                Duration::Instant,
            )]);
        }
        ts.restore(ph_cp);
    }
    // `It's a/an [<P>/<T>] [<colors>] <Subtypes/Types> [with base power and toughness P/T | with <kws> [and "<quoted>"]] [in addition to its other [colors and] types] [dur] [~ loses all other abilities]`
    {
        let its_cp = ts.checkpoint();
        if ts.eat_any_phrase(&[&["it's", "a"], &["it's", "an"]])
            && !ts
                .peek_word()
                .is_some_and(|w| w.eq_ignore_ascii_case("copy"))
        {
            let mut base_pt = ts.next_base_pt();
            let (add_types, colors, subtypes) = eat_type_color_subtype_run(ts, true, false, true);
            let mut keywords = Vec::new();
            let mut granted_abilities = Vec::new();
            if base_pt.is_none() && ts.eat_phrase(&["with", "base", "power", "and", "toughness"]) {
                base_pt = ts.next_base_pt();
            } else if ts.eat_word("with") {
                loop {
                    let wcp = ts.checkpoint();
                    if let Some(quoted) = ts.next_quoted() {
                        if let Ok(compiled) =
                            compile_quoted_permanent(ts, quoted.trim_end_matches(','))
                        {
                            granted_abilities.push(compiled);
                        } else {
                            ts.restore(wcp);
                            break;
                        }
                    } else if let Ok((kws, _)) = try_parse(ts, parse_keyword_list) {
                        keywords.extend(kws);
                    } else {
                        ts.restore(wcp);
                        break;
                    }
                    let sep_cp = ts.checkpoint();
                    let had_comma = ts.eat_comma();
                    let had_and = ts.eat_word("and");
                    if !had_comma && !had_and {
                        ts.restore(sep_cp);
                        break;
                    }
                }
            }
            if !subtypes.is_empty() || !add_types.is_empty() || base_pt.is_some() {
                let (keep_existing_types, keep_existing_colors) =
                    super::eat_in_addition_to_other_types_any(ts);
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
                let loses_other_abilities = {
                    let lcp = ts.checkpoint();
                    let _ = ts.eat_period();
                    if (ts.eat_tilde() || ts.eat_word("it"))
                        && ts.eat_phrase(&["loses", "all", "other", "abilities"])
                    {
                        true
                    } else {
                        ts.restore(lcp);
                        false
                    }
                };
                if ts.is_eof() {
                    let subj = SubjectRef::Anaphora(AnaphoraRef::It);
                    let mut out = Vec::new();
                    if loses_other_abilities {
                        out.push(mutate_obj(
                            subj.clone(),
                            ObjectMutation::RemoveAllAbilities,
                            duration.clone(),
                        ));
                    }
                    if !colors.is_empty() {
                        out.push(mutate_obj(
                            subj.clone(),
                            ObjectMutation::BecomeColors {
                                colors,
                                keep_existing_colors,
                            },
                            duration.clone(),
                        ));
                    }
                    out.push(mutate_obj(
                        subj.clone(),
                        ObjectMutation::BecomeCreatureTypes {
                            subtypes,
                            add_types,
                            keep_existing_types,
                            base_pt,
                            keywords,
                        },
                        duration.clone(),
                    ));
                    for ab in granted_abilities {
                        out.push(mutate_obj(
                            subj.clone(),
                            ObjectMutation::GrantAbility(Box::new(ab)),
                            duration.clone(),
                        ));
                    }
                    return Ok(out);
                }
            }
        }
        ts.restore(its_cp);
    }
    if ts.eat_phrase(&["damage", "can't", "be", "prevented"]) {
        let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
        return Ok(vec![apply_continuous(
            StaticAbility::RuleRestriction {
                subject: None,
                rule: RuleRestrictionKind::DamageCantBePrevented,
                condition: None,
            },
            duration,
        )]);
    }
    let started_with_they = ts
        .peek_word()
        .is_some_and(|w| w.eq_ignore_ascii_case("they"));
    let mut first_subject = if ts.eat_phrase(&["the", "army", "you", "amassed"]) {
        SubjectRef::Anaphora(AnaphoraRef::ThatCreature)
    } else if ts.eat_phrase(&["the", "first", "creature"]) {
        SubjectRef::Anaphora(AnaphoraRef::FirstCreature)
    } else if ts.eat_phrase(&["the", "second", "creature"]) {
        SubjectRef::Anaphora(AnaphoraRef::SecondCreature)
    } else if ts.eat_phrase(&["those", "spells"]) {
        SubjectRef::Compound(vec![
            SubjectRef::Anaphora(AnaphoraRef::ThatSpell),
            SubjectRef::Anaphora(AnaphoraRef::TheCopy),
        ])
    } else {
        parse_subject_ref(ts)?
    };
    if let SubjectRef::All(ref mut flt)
    | SubjectRef::Group(ref mut flt)
    | SubjectRef::Each(ref mut flt) = first_subject
        && ts.eat_phrase(&["of", "the", "first", "chosen", "type"])
    {
        flt.predicates
            .push(crate::v2::ir::FilterPredicate::WithFirstChosenType);
    }
    let they_was_player =
        started_with_they && first_subject == SubjectRef::Player(PlayerRef::ThatPlayer);
    // Support compound subjects: `<subj1> and <subj2> [both | each] <pred>` (`Alandra`, `Ballroom Brawlers`, `Dream Fighter`, `Spore Cloud`, `Guardian Archon`)
    let (subject, mut out) = {
        let ccp = ts.checkpoint();
        if ts.eat_word("and")
            && let Ok(second_subject) = try_parse(ts, parse_subject_ref)
            && let Ok(effs) = try_parse(ts, |s| {
                parse_subject_predicate(
                    s,
                    SubjectRef::Compound(vec![first_subject.clone(), second_subject.clone()]),
                )
            })
        {
            (
                SubjectRef::Compound(vec![first_subject, second_subject]),
                effs,
            )
        } else {
            ts.restore(ccp);
            let effs = parse_subject_predicate(ts, first_subject.clone())?;
            (first_subject, effs)
        }
    };
    // Allow conditional guard on first predicate when chained with `,` / `and` (`Alacrian Armory`: `becomes saddled if it's a Mount and becomes an artifact creature if it's a Vehicle`)
    {
        let first_if_cp = ts.checkpoint();
        if ts.eat_word("if")
            && let Ok(cond) = try_parse(ts, parse_condition)
            && (matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Comma))
                || ts
                    .peek_word()
                    .is_some_and(|w| w.eq_ignore_ascii_case("and")))
        {
            out = vec![Effect::BranchCondition {
                condition: cond,
                then_body: out,
                else_body: Vec::new(),
            }];
        } else {
            ts.restore(first_if_cp);
        }
    }
    // Compositional `, <pred2> [if <cond>], and [it|they] <pred3> [if <cond>]` / `and <pred2>` chaining on the same subject
    loop {
        let ccp = ts.checkpoint();
        let had_comma = ts.eat_comma();
        let had_and = ts.eat_word("and");
        if (had_and || had_comma)
            && !ts
                .peek_word()
                .is_some_and(|w| w.eq_ignore_ascii_case("target"))
        {
            let chained_subj = if (had_and || had_comma) && ts.eat_word("it") {
                SubjectRef::Anaphora(AnaphoraRef::It)
            } else if (had_and || had_comma) && ts.eat_word("they") {
                SubjectRef::Anaphora(AnaphoraRef::Them)
            } else if matches!(subject, SubjectRef::TargetObject { .. }) {
                SubjectRef::Anaphora(AnaphoraRef::SameTarget)
            } else {
                subject.clone()
            };
            if let Ok(more) = try_parse(ts, |s| parse_subject_predicate(s, chained_subj)) {
                let icp = ts.checkpoint();
                if ts.eat_word("if")
                    && let Ok(cond) = try_parse(ts, parse_condition)
                {
                    out.push(Effect::BranchCondition {
                        condition: cond,
                        then_body: more,
                        else_body: Vec::new(),
                    });
                } else {
                    ts.restore(icp);
                    out.extend(more);
                }
                continue;
            }
        }
        ts.restore(ccp);
        break;
    }
    if they_was_player {
        rewrite_they_object_mutations(&mut out);
    }
    Ok(out)
}

fn rewrite_they_object_mutations(effects: &mut [Effect]) {
    for eff in effects {
        match eff {
            Effect::MutateObject { subject, .. }
                if *subject == SubjectRef::Player(PlayerRef::ThatPlayer) =>
            {
                *subject = SubjectRef::Anaphora(AnaphoraRef::Them);
            }
            Effect::DealDamage { source, .. }
                if *source == SubjectRef::Player(PlayerRef::ThatPlayer) =>
            {
                *source = SubjectRef::Anaphora(AnaphoraRef::Them);
            }
            Effect::EntersTappedAndAttacking { subject, .. }
                if *subject == SubjectRef::Player(PlayerRef::ThatPlayer) =>
            {
                *subject = SubjectRef::Anaphora(AnaphoraRef::Them);
            }
            Effect::BranchCondition {
                then_body,
                else_body,
                ..
            } => {
                rewrite_they_object_mutations(then_body);
                rewrite_they_object_mutations(else_body);
            }
            Effect::Optional { body, .. }
            | Effect::IfPrevious { body, .. }
            | Effect::ScopedDuration { body, .. }
            | Effect::ForEach { body, .. }
            | Effect::BindVariable { body, .. }
            | Effect::DelayedTrigger { body, .. } => {
                rewrite_they_object_mutations(body);
            }
            Effect::ReplacePrevious(body) => {
                rewrite_they_object_mutations(body);
            }
            _ => {}
        }
    }
}

fn parse_subject_predicate(ts: &mut TokenStream<'_>, subject: SubjectRef) -> PResult<Vec<Effect>> {
    let _ = ts.eat_any_word(&["also", "each", "both"]);

    // 0. `<subj>'s power becomes <val1> [dur1] [, and its toughness becomes <val2> [dur2]]` (`Sworn Defender`)
    {
        let pcp = ts.checkpoint();
        if ts.eat_word("'s") {
            if ts.eat_word("power")
                && ts.eat_any_word(&["becomes", "become"])
                && let Ok(val1) = try_parse(ts, parse_value_expr)
            {
                let dur1 = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
                let tcp = ts.checkpoint();
                let _ = ts.eat_comma();
                if ts.eat_any_phrase(&[
                    &["and", "its", "toughness", "becomes"],
                    &["and", "their", "toughness", "becomes"],
                ]) && let Ok(val2) = try_parse(ts, parse_value_expr)
                {
                    let dur2 = parse_trailing_duration(ts).unwrap_or(dur1);
                    return Ok(vec![mutate_obj(
                        subject,
                        ObjectMutation::SetDynamicBasePT {
                            power: val1,
                            toughness: val2,
                            add_types: CardTypeMask::EMPTY,
                            keep_existing_types: true,
                        },
                        dur2,
                    )]);
                }
                ts.restore(tcp);
                return Ok(vec![mutate_obj(
                    subject,
                    ObjectMutation::SetDynamicBasePT {
                        power: val1,
                        toughness: ValueExpr::ObjectStat {
                            subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::It)),
                            stat: crate::ast::StatKind::Toughness,
                        },
                        add_types: CardTypeMask::EMPTY,
                        keep_existing_types: true,
                    },
                    dur1,
                )]);
            }
            ts.restore(pcp);
            if ts.eat_word("'s")
                && ts.eat_word("toughness")
                && ts.eat_any_word(&["becomes", "become"])
                && let Ok(val2) = try_parse(ts, parse_value_expr)
            {
                let dur = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
                return Ok(vec![mutate_obj(
                    subject,
                    ObjectMutation::SetDynamicBasePT {
                        power: ValueExpr::ObjectStat {
                            subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::It)),
                            stat: crate::ast::StatKind::Power,
                        },
                        toughness: val2,
                        add_types: CardTypeMask::EMPTY,
                        keep_existing_types: true,
                    },
                    dur,
                )]);
            }
        }
        ts.restore(pcp);
    }

    // 1. `<src> deals <amt> damage ...` OR `<src> deals damage equal to <val> to <tgt>` OR `<src> deals damage to <tgt> equal to <val>`
    if ts.eat_word("deals") || ts.eat_word("deal") {
        // 1.0 `<src> deals an amount of damage of your/their/its controller's choice to <tgt>` (`Volcano Hellion`)
        {
            let acp = ts.checkpoint();
            if ts.eat_phrase(&["an", "amount", "of", "damage", "of"]) {
                let chooser = if ts.eat_phrase(&["your", "choice"]) {
                    Some(PlayerRef::You)
                } else if ts.eat_phrase(&["their", "choice"]) {
                    Some(PlayerRef::ThatPlayer)
                } else if ts.eat_phrase(&["its", "controller's", "choice"]) {
                    Some(PlayerRef::ItsController)
                } else {
                    None
                };
                if let Some(chooser) = chooser
                    && ts.eat_word("to")
                {
                    let target = parse_damage_target(ts)?;
                    return Ok(vec![
                        prompt_choice(
                            chooser,
                            ChoiceKind::ChooseCharacteristic(CharacteristicKind::Number),
                        ),
                        Effect::DealDamage {
                            source: subject,
                            target,
                            amount: ValueExpr::PriorActionCount(
                                crate::v2::ir::PriorActionKind::ThatMany,
                            ),
                            divided_by: None,
                        },
                    ]);
                }
            }
            ts.restore(acp);
        }
        // 1a. `deals damage equal to <val> [divided as <player> chooses among <tgt> | to <tgt> [and <amt2> damage to <tgt2>]]`
        //     OR `deals damage to <tgt> equal to <val>`
        if ts.eat_word("damage") {
            if ts.eat_phrase(&["equal", "to"]) {
                let mut amount = parse_value_expr(ts)?;
                if subject == SubjectRef::Anaphora(AnaphoraRef::ThatCreature)
                    && let ValueExpr::ObjectStat {
                        subject: ref mut stat_subj,
                        ..
                    } = amount
                    && **stat_subj == SubjectRef::Anaphora(AnaphoraRef::It)
                {
                    **stat_subj = SubjectRef::Anaphora(AnaphoraRef::ThatCreature);
                }
                if ts.eat_phrase(&["divided", "as"]) {
                    let divider = parse_player_ref(ts)?;
                    if !(ts.eat_word("chooses") || ts.eat_word("choose")) || !ts.eat_word("among") {
                        return Err(ts.err("expected `chooses among` in divided damage"));
                    }
                    let target = parse_divided_damage_target(ts)?;
                    return Ok(vec![Effect::DealDamage {
                        source: subject,
                        target,
                        amount,
                        divided_by: Some(divider),
                    }]);
                }
                if ts.eat_word("instead") {
                    return Ok(vec![Effect::ReplacePrevious(vec![Effect::DealDamage {
                        source: subject,
                        target: SubjectRef::Anaphora(AnaphoraRef::SameTarget),
                        amount,
                        divided_by: None,
                    }])]);
                }
                if !ts.eat_word("to") {
                    return Err(ts.err("expected `to` after `damage equal to <val>`"));
                }
                if let Some(who_eff) = try_parse_damage_to_who_player(ts, &subject, &amount) {
                    return Ok(vec![who_eff]);
                }
                let target = parse_damage_target(ts)?;
                let mut out = vec![Effect::DealDamage {
                    source: subject.clone(),
                    target,
                    amount: amount.clone(),
                    divided_by: None,
                }];
                let acp = ts.checkpoint();
                if ts.eat_word("and") {
                    let _ = ts.eat_phrase(&["an", "additional"]);
                    let amt2_opt = if ts.eat_phrase(&["that", "much"]) {
                        Some(amount)
                    } else {
                        try_parse(ts, parse_value_expr).ok()
                    };
                    if let Some(amt2) = amt2_opt
                        && ts.eat_phrase(&["damage", "to"])
                        && let Ok(tgt2) = try_parse(ts, parse_damage_target)
                    {
                        out.push(Effect::DealDamage {
                            source: subject,
                            target: tgt2,
                            amount: amt2,
                            divided_by: None,
                        });
                    } else {
                        ts.restore(acp);
                    }
                }
                return Ok(out);
            }
            if ts.eat_word("to") {
                let sc_cp = ts.checkpoint();
                if ts.eat_phrase(&["each", "opponent", "who", "controls", "more"])
                    && let Ok(flt) = try_parse(ts, parse_object_filter)
                    && ts.eat_phrase(&["than", "you", "equal", "to", "the", "difference"])
                {
                    return Ok(vec![Effect::ForEach {
                        over: crate::v2::ir::ForEachDomain::EachOpponentWithCondition(
                            crate::v2::ir::ConditionExpr::ControlsMoreThan {
                                player: PlayerRef::ThatPlayer,
                                other: PlayerRef::You,
                                filter: Box::new(flt),
                            },
                        ),
                        body: vec![Effect::DealDamage {
                            source: subject,
                            target: SubjectRef::Player(PlayerRef::ThatPlayer),
                            amount: ValueExpr::PriorActionCount(
                                crate::v2::ir::PriorActionKind::DifferenceThisWay,
                            ),
                            divided_by: None,
                        }],
                    }]);
                }
                ts.restore(sc_cp);
                let target = parse_damage_target(ts)?;
                if ts.eat_phrase(&["equal", "to"]) {
                    let amount = parse_value_expr(ts)?;
                    return Ok(vec![Effect::DealDamage {
                        source: subject,
                        target,
                        amount,
                        divided_by: None,
                    }]);
                }
                return Err(ts.err("expected `equal to <val>` after `deals damage to <tgt>`"));
            }
            return Err(ts.err("expected `equal to` or `to` after `deals damage`"));
        }

        let mut out = Vec::new();
        let mut pending_amount: Option<ValueExpr> = None;
        loop {
            let amount = if let Some(amt) = pending_amount.take() {
                amt
            } else {
                let _ = ts.eat_phrase(&["an", "additional"]);
                if ts.eat_phrase(&["double", "that"]) {
                    ValueExpr::Mul(
                        Box::new(ValueExpr::Const(2)),
                        Box::new(ValueExpr::PriorActionCount(
                            crate::v2::ir::PriorActionKind::DealtDamageThisWay,
                        )),
                    )
                } else if ts.eat_phrase(&["that", "much"]) {
                    ValueExpr::PriorActionCount(crate::v2::ir::PriorActionKind::DealtDamageThisWay)
                } else {
                    parse_value_expr(ts)?
                }
            };
            let _ = ts.eat_word("of");
            let _ = ts.eat_word("additional");
            if !ts.eat_word("damage") {
                return Err(ts.err("expected `damage` after amount"));
            }
            // Optional `, rounded down/up [,]` (e.g. `half X damage, rounded down, to any target`)
            if ts.eat_rounded_modifier().is_some() {
                let _ = ts.eat_comma();
            }
            if ts.eat_phrase(&["divided", "evenly"]) {
                if ts.eat_rounded_modifier().is_some() {
                    let _ = ts.eat_comma();
                }
                if !ts.eat_word("among") {
                    return Err(ts.err("expected `among` after `divided evenly`"));
                }
                let target = parse_divided_damage_target(ts)?;
                out.push(Effect::DealDamage {
                    source: subject.clone(),
                    target,
                    amount,
                    divided_by: Some(PlayerRef::You),
                });
                break;
            }
            if ts.eat_phrase(&["divided", "as"]) {
                let divider = parse_player_ref(ts)?;
                if !ts.eat_any_word(&["chooses", "choose"]) || !ts.eat_word("among") {
                    return Err(ts.err("expected `chooses among` in divided damage"));
                }
                let target = parse_divided_damage_target(ts)?;
                out.push(Effect::DealDamage {
                    source: subject.clone(),
                    target,
                    amount,
                    divided_by: Some(divider),
                });
                break;
            }
            if ts.is_eof()
                || ts
                    .peek_word()
                    .is_some_and(|w| w.eq_ignore_ascii_case("instead"))
            {
                out.push(Effect::DealDamage {
                    source: subject.clone(),
                    target: SubjectRef::Anaphora(AnaphoraRef::SameTarget),
                    amount,
                    divided_by: None,
                });
                break;
            }
            if !ts.eat_word("to") {
                return Err(ts.err("expected `to` after `damage`"));
            }
            // `<src> deals <N> damage to each opponent/player who (didn't [<act> this way] | discarded their hand this way)` (`Zoyowa`, `Osseous Sticktwister`, `Snort`)
            if let Some(who_eff) = try_parse_damage_to_who_player(ts, &subject, &amount) {
                out.push(who_eff);
                break;
            }
            let mut target = parse_damage_target(ts)?;
            {
                let ecp = ts.checkpoint();
                let _ = ts.eat_comma();
                if ts.eat_word("except") {
                    let _ = ts.eat_word("for");
                    if let Ok(ex_subj) = try_parse(ts, parse_subject_ref) {
                        match &mut target {
                            SubjectRef::All(f) | SubjectRef::Each(f) | SubjectRef::Group(f) => {
                                f.predicates.push(crate::v2::ir::FilterPredicate::Exclude(
                                    Box::new(ex_subj),
                                ));
                            }
                            _ => {}
                        }
                    } else {
                        ts.restore(ecp);
                    }
                } else {
                    ts.restore(ecp);
                }
            }
            let scaled_amt = if let Some(fe) = opt(ts, parse_for_each_expr) {
                if amount == ValueExpr::Const(1) {
                    fe
                } else {
                    ValueExpr::Mul(Box::new(amount), Box::new(fe))
                }
            } else {
                amount
            };
            let last_amt = scaled_amt.clone();
            let dmg_eff = Effect::DealDamage {
                source: subject.clone(),
                target,
                amount: scaled_amt,
                divided_by: None,
            };
            let if_cp = ts.checkpoint();
            if ts.eat_word("if")
                && let Ok(cond) = try_parse(ts, parse_condition)
            {
                out.push(Effect::BranchCondition {
                    condition: cond,
                    then_body: vec![dmg_eff],
                    else_body: Vec::new(),
                });
            } else {
                ts.restore(if_cp);
                out.push(dmg_eff);
            }
            if ts.eat_any_phrase(&[
                &["and", "doesn't", "untap", "during"],
                &["and", "don't", "untap", "during"],
            ]) && ts.eat_any_phrase(DONT_UNTAP_STEPS)
            {
                out.push(mutate_obj(
                    subject.clone(),
                    ObjectMutation::StateAction(ObjectStateAction::DoesntUntapNextUntap),
                    Duration::UntilYourNextTurn,
                ));
            }
            let cp = ts.checkpoint();
            let has_sep = if ts.eat_comma() {
                let _ = ts.eat_word("and");
                true
            } else {
                ts.eat_word("and")
            };
            if has_sep {
                let _ = ts.eat_phrase(&["an", "additional"]);
                let amt_opt = if ts.eat_phrase(&["that", "much"]) {
                    Some(last_amt)
                } else {
                    try_parse(ts, parse_value_expr).ok()
                };
                if let Some(next_amt) = amt_opt {
                    let _ = ts.eat_word("additional");
                    if ts
                        .peek_word()
                        .is_some_and(|w| w.eq_ignore_ascii_case("damage"))
                    {
                        pending_amount = Some(next_amt);
                        continue;
                    }
                }
            }
            ts.restore(cp);
            break;
        }
        // CR 119.9 / 608.2f: Coalesce simultaneous same-source, same-amount non-targeted
        // damage clauses parsed from one `"deals N damage to <A> and N damage to <B>"` sentence
        // (e.g. Dagger Caster: "deals 1 damage to each opponent and 1 damage to each creature
        // your opponents control") into a single `Compound` `DealDamage` so lifelink produces
        // a single life-gain event. Keep at most one player subject per compound so lowering
        // produces `DamageTargetQuery::Both { objects, players }` cleanly.
        if out.len() >= 2
            && out.iter().all(|eff| {
                matches!(
                    eff,
                    Effect::DealDamage {
                        target: SubjectRef::Player(_)
                            | SubjectRef::All(_)
                            | SubjectRef::Each(_)
                            | SubjectRef::Group(_),
                        divided_by: None,
                        ..
                    }
                )
            })
        {
            let player_count = out
                .iter()
                .filter(|eff| {
                    matches!(
                        eff,
                        Effect::DealDamage {
                            target: SubjectRef::Player(_),
                            ..
                        }
                    )
                })
                .count();
            if player_count <= 1
                && let Some(Effect::DealDamage {
                    source: first_src,
                    amount: first_amt,
                    ..
                }) = out.first()
                && out.iter().skip(1).all(|eff| {
                    matches!(
                        eff,
                        Effect::DealDamage { source, amount, .. }
                            if source == first_src && amount == first_amt
                    )
                })
            {
                let first_src = first_src.clone();
                let first_amt = first_amt.clone();
                let targets: Vec<SubjectRef> = out
                    .into_iter()
                    .filter_map(|eff| match eff {
                        Effect::DealDamage { target, .. } => Some(target),
                        _ => None,
                    })
                    .collect();
                return Ok(vec![Effect::DealDamage {
                    source: first_src,
                    target: SubjectRef::Compound(targets),
                    amount: first_amt,
                    divided_by: None,
                }]);
            }
        }
        return Ok(out);
    }

    // 2. `<subj> gets/get [an additional | twice] +X/+Y [and gains <kws>] [until end of turn] [for each <expr>]`
    if ts.eat_any_word(&["gets", "get"]) {
        let _ = ts.eat_phrase(&["an", "additional"]);
        let is_twice = ts.eat_word("twice");
        let (power, toughness) = ts
            .next_pt_mod()
            .ok_or_else(|| ts.err("expected P/T modifier after `get(s)`"))?;
        if ts.eat_word("or")
            && let Some((p2, t2)) = ts.next_pt_mod()
        {
            let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
            return Ok(vec![prompt_choice(
                PlayerRef::You,
                ChoiceKind::ChooseBranch(vec![
                    vec![mutate_obj(
                        subject.clone(),
                        ObjectMutation::ModifyPT {
                            power,
                            toughness,
                            scale: None,
                        },
                        duration.clone(),
                    )],
                    vec![mutate_obj(
                        subject,
                        ObjectMutation::ModifyPT {
                            power: p2,
                            toughness: t2,
                            scale: None,
                        },
                        duration,
                    )],
                ]),
            )]);
        }
        let mut gained_kws = None;
        let mut gained_kws_is_choice = false;
        let mut gained_ability = None;
        let mut gained_all_creature_types = false;
        if ts.eat_any_phrase(&[
            &["and", "gains"],
            &["and", "gain"],
            &["and", "has"],
            &["and", "have"],
        ]) {
            if ts.eat_phrase(&["all", "creature", "types"]) {
                gained_all_creature_types = true;
            } else if let Some(quoted) = ts.next_quoted() {
                gained_ability = Some(compile_quoted_permanent(ts, quoted)?);
            } else {
                gained_kws_is_choice = ts.eat_phrase(&["your", "choice", "of"]);
                let (kws, _) = parse_keyword_list(ts)?;
                gained_kws = Some(kws);
                let qcp = ts.checkpoint();
                let _ = ts.eat_comma();
                if ts.eat_word("and")
                    && let Some(quoted) = ts.next_quoted()
                {
                    gained_ability = Some(compile_quoted_permanent(ts, quoted)?);
                } else {
                    ts.restore(qcp);
                }
            }
        }
        let mut lost_kws = None;
        let mut lost_all_abilities = false;
        let mut lost_all_creature_types = false;
        if ts.eat_any_phrase(&[&["and", "loses"], &["and", "lose"]]) {
            if ts.eat_phrase(&["all", "creature", "types"]) {
                lost_all_creature_types = true;
            } else if ts.eat_phrase(&["all", "abilities"]) {
                lost_all_abilities = true;
            } else {
                let (kws, _) = parse_keyword_list(ts)?;
                lost_kws = Some(kws);
            }
        }
        let mut cant_mut = try_parse_and_cant_rider(ts, false);
        let mut duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
        if cant_mut.is_none() {
            cant_mut = try_parse_and_cant_rider(ts, true);
        }
        if gained_kws.is_none()
            && ts.eat_any_phrase(&[&["and", "gains"], &["and", "gain"]])
            && let Ok((kws, _)) = try_parse(ts, parse_keyword_list)
        {
            if gained_ability.is_none() {
                let qcp = ts.checkpoint();
                let _ = ts.eat_comma();
                if ts.eat_word("and")
                    && let Some(quoted) = ts.next_quoted()
                {
                    gained_ability =
                        Some(compile_quoted_permanent(ts, quoted.trim_end_matches(','))?);
                } else {
                    ts.restore(qcp);
                }
            }
            if let Some(d2) = parse_trailing_duration(ts) {
                duration = d2;
            }
            gained_kws = Some(kws);
        }
        let scale = opt(ts, parse_for_each_expr)
            .map(|fe| {
                let fe = if ts.eat_phrase(&["beyond", "the", "first"]) {
                    ValueExpr::Sub(Box::new(fe), Box::new(ValueExpr::Const(1)))
                } else {
                    fe
                };
                if is_twice {
                    ValueExpr::Mul(Box::new(ValueExpr::Const(2)), Box::new(fe))
                } else {
                    fe
                }
            })
            .or_else(|| is_twice.then_some(ValueExpr::Const(2)))
            .map(Box::new);
        if let Some(d2) = parse_trailing_duration(ts) {
            duration = d2;
        }
        if cant_mut.is_none() && ts.eat_phrase(&["and", "can't", "be", "blocked"]) {
            if let Some(d2) = parse_trailing_duration(ts) {
                duration = d2;
            }
            cant_mut = Some(ObjectMutation::ApplyRule(
                RuleRestrictionKind::CantBeBlocked,
            ));
        }
        let mut out = vec![mutate_obj(
            subject.clone(),
            ObjectMutation::ModifyPT {
                power,
                toughness,
                scale,
            },
            duration.clone(),
        )];
        if gained_all_creature_types {
            out.push(apply_continuous(
                StaticAbility::SubjectRule {
                    subject: subject.clone(),
                    rule: SubjectStaticRule::AllCreatureTypes,
                    condition: None,
                },
                duration.clone(),
            ));
        }
        if let Some(kws) = gained_kws {
            if gained_kws_is_choice && kws.len() >= 2 {
                let branches: Vec<Vec<Effect>> = kws
                    .into_iter()
                    .map(|kw| {
                        vec![mutate_obj(
                            subject.clone(),
                            ObjectMutation::GrantKeywords(vec![kw]),
                            duration.clone(),
                        )]
                    })
                    .collect();
                out.push(prompt_choice(
                    PlayerRef::You,
                    ChoiceKind::ChooseBranch(branches),
                ));
            } else {
                out.push(mutate_obj(
                    subject.clone(),
                    ObjectMutation::GrantKeywords(kws),
                    duration.clone(),
                ));
            }
        }
        if let Some(ab) = gained_ability {
            out.push(mutate_obj(
                subject.clone(),
                ObjectMutation::GrantAbility(Box::new(ab)),
                duration.clone(),
            ));
        }
        if lost_all_creature_types {
            out.push(mutate_obj(
                subject.clone(),
                ObjectMutation::BecomeCreatureTypes {
                    subtypes: Vec::new(),
                    add_types: CardTypeMask::EMPTY,
                    keep_existing_types: false,
                    base_pt: None,
                    keywords: Vec::new(),
                },
                duration.clone(),
            ));
        }
        if lost_all_abilities {
            out.push(mutate_obj(
                subject.clone(),
                ObjectMutation::RemoveAllAbilities,
                duration.clone(),
            ));
        }
        if let Some(kws) = lost_kws {
            out.push(mutate_obj(
                subject.clone(),
                ObjectMutation::RemoveKeywords(kws),
                duration.clone(),
            ));
        }
        if let Some(cm) = cant_mut {
            out.push(mutate_obj(subject.clone(), cm, duration.clone()));
        }
        append_trailing_subject_riders(ts, &subject, &duration, &mut out);
        // Optional `, where X is <val1> and Y is <val2>` (`+X/+Y` dual-variable binding)
        {
            let xy_wcp = ts.checkpoint();
            let _ = ts.eat_comma();
            if ts.eat_phrase(&["where", "x", "is"])
                && let Ok(val1) = try_parse(ts, parse_value_expr)
                && ts.eat_phrase(&["and", "y", "is"])
                && let Ok(val2) = try_parse(ts, parse_value_expr)
            {
                use crate::v2::ir::PtDelta;
                let final_dur = parse_trailing_duration(ts).unwrap_or_else(|| duration.clone());
                if let [
                    Effect::MutateObject {
                        subject: s,
                        mutation:
                            ObjectMutation::ModifyPT {
                                power: px @ (PtDelta::PlusX | PtDelta::MinusX),
                                toughness: py @ (PtDelta::PlusY | PtDelta::MinusY),
                                scale: None,
                            },
                        ..
                    },
                    rest @ ..,
                ] = out.as_slice()
                {
                    let p_delta = if matches!(px, PtDelta::MinusX) {
                        PtDelta::Fixed(-1)
                    } else {
                        PtDelta::Fixed(1)
                    };
                    let t_delta = if matches!(py, PtDelta::MinusY) {
                        PtDelta::Fixed(-1)
                    } else {
                        PtDelta::Fixed(1)
                    };
                    let mut split = vec![
                        mutate_obj(
                            s.clone(),
                            ObjectMutation::ModifyPT {
                                power: p_delta,
                                toughness: PtDelta::Fixed(0),
                                scale: Some(Box::new(val1)),
                            },
                            final_dur.clone(),
                        ),
                        mutate_obj(
                            s.clone(),
                            ObjectMutation::ModifyPT {
                                power: PtDelta::Fixed(0),
                                toughness: t_delta,
                                scale: Some(Box::new(val2)),
                            },
                            final_dur.clone(),
                        ),
                    ];
                    split.extend(rest.iter().cloned().map(|mut eff| {
                        if let Effect::MutateObject { duration: d, .. } = &mut eff {
                            *d = final_dur.clone();
                        }
                        eff
                    }));
                    return Ok(split);
                }
                for eff in &mut out {
                    if let Effect::MutateObject { duration: d, .. } = eff {
                        *d = final_dur.clone();
                    }
                }
                return Ok(vec![Effect::BindVariable {
                    var: crate::v2::ir::VarName::X,
                    expr: val1,
                    body: vec![Effect::BindVariable {
                        var: crate::v2::ir::VarName::Y,
                        expr: val2,
                        body: out,
                    }],
                }]);
            }
            ts.restore(xy_wcp);
        }
        // Optional `, where X is the (greatest|least) power and/or toughness among <flt>` (`Freelance Muscle`)
        {
            let wcp = ts.checkpoint();
            let _ = ts.eat_comma();
            if ts.eat_phrase(&["where", "x", "is", "the"]) {
                let extremum = if ts.eat_word("greatest") {
                    Some((crate::v2::ir::AggregateOp::Max, crate::ast::CompareOp::Ge))
                } else if ts.eat_word("least") {
                    Some((crate::v2::ir::AggregateOp::Min, crate::ast::CompareOp::Le))
                } else {
                    None
                };
                if let Some((agg_op, cmp_op)) = extremum
                    && ts.eat_phrase(&["power", "and/or", "toughness", "among"])
                    && let Ok(scope) = try_parse(ts, parse_object_filter)
                {
                    let agg_p = ValueExpr::AggregateStat {
                        op: agg_op,
                        stat: crate::ast::StatKind::Power,
                        filter: Box::new(scope.clone()),
                    };
                    let agg_t = ValueExpr::AggregateStat {
                        op: agg_op,
                        stat: crate::ast::StatKind::Toughness,
                        filter: Box::new(scope),
                    };
                    return Ok(vec![Effect::BranchCondition {
                        condition: crate::v2::ir::ConditionExpr::Compare {
                            lhs: Box::new(agg_p.clone()),
                            op: cmp_op,
                            rhs: Box::new(agg_t.clone()),
                        },
                        then_body: vec![Effect::BindVariable {
                            var: crate::v2::ir::VarName::X,
                            expr: agg_p,
                            body: out.clone(),
                        }],
                        else_body: vec![Effect::BindVariable {
                            var: crate::v2::ir::VarName::X,
                            expr: agg_t,
                            body: out,
                        }],
                    }]);
                }
            }
            ts.restore(wcp);
        }
        return Ok(out);
    }

    // 2z. `<subj> perpetually gains/gain <kws>` (Alchemy perpetual keyword grant)
    {
        let pcp = ts.checkpoint();
        if ts.eat_word("perpetually")
            && ts.eat_any_word(&["gains", "gain"])
            && let Ok((kws, _)) = try_parse(ts, parse_keyword_list)
            && !kws.is_empty()
        {
            return Ok(vec![mutate_obj(
                subject,
                ObjectMutation::GrantKeywords(kws),
                Duration::Perpetually,
            )]);
        }
        ts.restore(pcp);
    }

    // 2z2. Unstable Contraptions: `<subj> assembles/assemble (a | <val>) Contraption(s) [for each <flt>]`
    {
        let acp = ts.checkpoint();
        if ts.eat_any_word(&["assembles", "assemble"]) {
            let count = if ts.eat_phrase(&["a", "contraption"]) {
                Some(ValueExpr::Const(1))
            } else if ts.eat_phrase(&["a", "number", "of", "contraptions", "equal", "to"])
                && let Ok(v) = try_parse(ts, parse_value_expr)
            {
                Some(v)
            } else if let Ok(v) = try_parse(ts, parse_value_expr)
                && ts.eat_any_word(&["contraption", "contraptions"])
            {
                Some(v)
            } else {
                None
            };
            if let Some(count) = count {
                let fe_cp = ts.checkpoint();
                let final_count = if ts.eat_phrase(&["for", "each"]) {
                    if let Ok(each_v) = try_parse(ts, parse_for_each_expr) {
                        if count == ValueExpr::Const(1) {
                            each_v
                        } else {
                            ValueExpr::Mul(Box::new(count), Box::new(each_v))
                        }
                    } else {
                        ts.restore(fe_cp);
                        count
                    }
                } else {
                    count
                };
                return Ok(vec![mutate_obj(
                    subject,
                    ObjectMutation::AssembleContraptions { count: final_count },
                    Duration::Instant,
                )]);
            }
        }
        ts.restore(acp);
    }

    // 2z3. Unstable Contraptions: `<subj> reassembles/reassemble <target>`
    {
        let rcp = ts.checkpoint();
        if ts.eat_any_word(&["reassembles", "reassemble"])
            && let Ok(target) = try_parse(ts, parse_subject_ref)
        {
            return Ok(vec![mutate_obj(
                target,
                ObjectMutation::ReassembleContraption {
                    assembler: Some(Box::new(subject)),
                },
                Duration::Instant,
            )]);
        }
        ts.restore(rcp);
    }

    // 3. `<subj> gains/gain "<quoted ability>" [and "<q2>"] [duration]` OR `<subj> gains/gain [your choice of] <kws> [and gets +P/+T] [duration]`
    //    CRITICAL RULE: Unqualified `gains <kw>` defaults to `Duration::Permanent`!
    if ts.eat_any_word(&["gains", "gain"]) {
        if let Some(quoted) = ts.next_quoted() {
            let mut granted = vec![compile_quoted_permanent(ts, quoted)?];
            loop {
                let qcp = ts.checkpoint();
                let had_comma = ts.eat_comma();
                let had_and = ts.eat_word("and");
                if (had_comma || had_and)
                    && let Some(q2) = ts.next_quoted()
                {
                    granted.push(compile_quoted_permanent(ts, q2)?);
                    continue;
                }
                ts.restore(qcp);
                break;
            }
            let duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
            return Ok(granted
                .into_iter()
                .map(|ab| {
                    mutate_obj(
                        subject.clone(),
                        ObjectMutation::GrantAbility(Box::new(ab)),
                        duration.clone(),
                    )
                })
                .collect());
        }
        if ts.eat_any_phrase(&[
            &["all", "basic", "land", "types"],
            &["all", "creature", "types"],
        ]) {
            let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
            return Ok(vec![apply_continuous(
                StaticAbility::SubjectRule {
                    subject,
                    rule: SubjectStaticRule::AllCreatureTypes,
                    condition: None,
                },
                duration,
            )]);
        }
        if ts.eat_phrase(&["the", "indicated", "ability"]) {
            let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
            return Ok(vec![mutate_obj(
                subject,
                ObjectMutation::GainIndicatedAbilityFromDieTable,
                duration,
            )]);
        }
        if ts.eat_phrase(&["that", "ability"]) {
            let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
            return Ok(vec![mutate_obj(
                subject,
                ObjectMutation::GainThatAbility,
                duration,
            )]);
        }
        if ts.eat_phrase(&[
            "protection",
            "from",
            "the",
            "card",
            "type",
            "of",
            "your",
            "choice",
        ]) {
            let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
            return Ok(vec![
                prompt_choice(
                    PlayerRef::You,
                    ChoiceKind::ChooseCharacteristic(CharacteristicKind::CardType),
                ),
                mutate_obj(
                    subject,
                    ObjectMutation::GrantKeywords(vec![crate::v2::ir::KeywordSpec {
                        kind: crate::v2::ir::KeywordKind::Protection,
                        param: Some(crate::v2::ir::KeywordParam::ChosenCardType),
                    }]),
                    duration,
                ),
            ]);
        }
        // `<subj> gains protection from each color with the most votes [or tied for [the] most votes] [dur]`
        {
            let vcp = ts.checkpoint();
            if ts.eat_phrase(&[
                "protection",
                "from",
                "each",
                "color",
                "with",
                "the",
                "most",
                "votes",
            ]) {
                let _ = ts.eat_any_phrase(&[
                    &["or", "tied", "for", "most", "votes"],
                    &["or", "tied", "for", "the", "most", "votes"],
                ]);
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
                return Ok(vec![apply_continuous(
                    StaticAbility::ProtectionFromDynamic {
                        subject,
                        predicate: crate::v2::ir::FilterPredicate::HasMostVotes,
                    },
                    duration,
                )]);
            }
            ts.restore(vcp);
        }
        // `<subj> gains <source>'s [other] abilities [dur]`
        {
            let oacp = ts.checkpoint();
            if let Ok(source) = try_parse(ts, parse_subject_ref)
                && ts.eat_word("'s")
            {
                let _ = ts.eat_word("other");
                if ts.eat_word("abilities") {
                    let duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
                    return Ok(vec![apply_continuous(
                        StaticAbility::HasAbilitiesOf {
                            subject,
                            source,
                            scope: crate::v2::ir::AbilityCopyScope::All,
                            exclude_loyalty: false,
                        },
                        duration,
                    )]);
                }
            }
            ts.restore(oacp);
        }
        {
            let acp = ts.checkpoint();
            let scope =
                if ts.eat_phrase(&["all", "activated", "and", "triggered", "abilities", "of"]) {
                    Some(crate::v2::ir::AbilityCopyScope::ActivatedAndTriggered)
                } else if ts.eat_phrase(&["all", "triggered", "abilities", "of"]) {
                    Some(crate::v2::ir::AbilityCopyScope::TriggeredOnly)
                } else {
                    None
                };
            if let Some(scope) = scope
                && let Ok(source) = try_parse(ts, parse_subject_ref)
            {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
                return Ok(vec![apply_continuous(
                    StaticAbility::HasAbilitiesOf {
                        subject,
                        source,
                        scope,
                        exclude_loyalty: false,
                    },
                    duration,
                )]);
            }
            ts.restore(acp);
        }
        if ts.eat_phrase(&["all", "activated", "abilities", "of"]) {
            let flt_opt = if let Ok(flt) = try_parse(ts, crate::v2::filter::parse_object_filter) {
                Some(flt)
            } else if try_parse(ts, parse_subject_ref).is_ok() {
                Some(crate::v2::ir::ObjectFilter::default())
            } else {
                None
            };
            if let Some(flt) = flt_opt {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                return Ok(vec![apply_continuous(
                    StaticAbility::SubjectRule {
                        subject,
                        rule: SubjectStaticRule::CopyActivatedAbilities(flt),
                        condition: None,
                    },
                    duration,
                )]);
            }
        }
        let mut is_choice = ts.eat_phrase(&["your", "choice", "of"]);
        let (mut kws, _) = parse_keyword_list(ts)?;
        if ts.eat_any_phrase(&[
            &["of", "the", "chosen", "type"],
            &["of", "the", "type", "of", "your", "choice"],
        ]) && let Some(last) = kws.last_mut()
            && last.param.is_none()
        {
            last.param = Some(crate::v2::ir::KeywordParam::ChosenSubtype);
        }
        if kws.len() == 1
            && kws[0].kind == crate::v2::ir::KeywordKind::Protection
            && ts.eat_any_phrase(&[
                &["or", "from", "the", "color", "of", "your", "choice"],
                &["or", "from", "a", "color", "of", "your", "choice"],
            ])
        {
            is_choice = true;
            kws.push(crate::v2::ir::KeywordSpec {
                kind: crate::v2::ir::KeywordKind::Protection,
                param: Some(crate::v2::ir::KeywordParam::ChosenColor),
            });
        }
        let mut extra_pt = None;
        let mut extra_pt_scale = None;
        if ts.eat_any_phrase(&[&["and", "gets"], &["and", "get"]])
            && let Some((p, t)) = ts.next_pt_mod()
        {
            extra_pt = Some((p, t));
            extra_pt_scale = opt(ts, parse_for_each_expr).map(Box::new);
        }
        let mut extra_abilities = Vec::new();
        loop {
            let qcp = ts.checkpoint();
            let had_comma = ts.eat_comma();
            let had_and = ts.eat_word("and");
            if (had_comma || had_and)
                && let Some(quoted) = ts.next_quoted()
            {
                extra_abilities.push(compile_quoted_permanent(ts, quoted.trim_end_matches(','))?);
                continue;
            }
            ts.restore(qcp);
            break;
        }
        let mut cant_mut = try_parse_and_cant_rider(ts, false);
        let duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
        if cant_mut.is_none() {
            cant_mut = try_parse_and_cant_rider(ts, true);
        }
        if is_choice {
            return Ok(vec![prompt_choice(
                PlayerRef::You,
                ChoiceKind::ChooseKeywordAndGrant {
                    subject,
                    keywords: kws,
                    duration,
                },
            )]);
        }
        let first_kw_eff = mutate_obj(
            subject.clone(),
            ObjectMutation::GrantKeywords(kws.clone()),
            duration.clone(),
        );
        let mut out = Vec::new();
        {
            let icp = ts.checkpoint();
            if ts.eat_word("if")
                && let Ok(cond1) = try_parse(ts, parse_condition)
            {
                out.push(Effect::BranchCondition {
                    condition: cond1,
                    then_body: vec![first_kw_eff],
                    else_body: Vec::new(),
                });
                let is_prot =
                    kws.len() == 1 && kws[0].kind == crate::v2::ir::KeywordKind::Protection;
                loop {
                    let bcp = ts.checkpoint();
                    let had_comma = ts.eat_comma();
                    let had_and = ts.eat_word("and");
                    if !had_comma && !had_and {
                        ts.restore(bcp);
                        break;
                    }
                    if is_prot
                        && ts.eat_word("from")
                        && let Some(w) = ts.next_word()
                        && let Some(col) = crate::vocab::lookup_color(&w.to_ascii_lowercase())
                        && ts.eat_word("if")
                        && let Ok(ci) = try_parse(ts, parse_condition)
                    {
                        out.push(Effect::BranchCondition {
                            condition: ci,
                            then_body: vec![mutate_obj(
                                subject.clone(),
                                ObjectMutation::GrantKeywords(vec![crate::v2::ir::KeywordSpec {
                                    kind: crate::v2::ir::KeywordKind::Protection,
                                    param: Some(crate::v2::ir::KeywordParam::Color(col)),
                                }]),
                                duration.clone(),
                            )],
                            else_body: Vec::new(),
                        });
                        continue;
                    }
                    ts.restore(bcp);
                    let had_comma2 = ts.eat_comma();
                    let had_and2 = ts.eat_word("and");
                    if (had_comma2 || had_and2)
                        && let Ok((kws2, _)) = try_parse(ts, parse_keyword_list)
                        && ts.eat_word("if")
                        && let Ok(c2) = try_parse(ts, parse_condition)
                    {
                        out.push(Effect::BranchCondition {
                            condition: c2,
                            then_body: vec![mutate_obj(
                                subject.clone(),
                                ObjectMutation::GrantKeywords(kws2),
                                duration.clone(),
                            )],
                            else_body: Vec::new(),
                        });
                        continue;
                    }
                    ts.restore(bcp);
                    break;
                }
            } else {
                ts.restore(icp);
                out.push(first_kw_eff);
            }
        }
        if let Some((power, toughness)) = extra_pt {
            out.push(mutate_obj(
                subject.clone(),
                ObjectMutation::ModifyPT {
                    power,
                    toughness,
                    scale: extra_pt_scale,
                },
                duration.clone(),
            ));
        }
        for ab in extra_abilities {
            out.push(mutate_obj(
                subject.clone(),
                ObjectMutation::GrantAbility(Box::new(ab)),
                duration.clone(),
            ));
        }
        if let Some(cm) = cant_mut {
            out.push(mutate_obj(subject.clone(), cm, duration.clone()));
        }
        append_trailing_subject_riders(ts, &subject, &duration, &mut out);
        return Ok(out);
    }

    // 4. `<subj> enters tapped [and attacking [defending]] [dur]` / `<subj> enters with <N> [additional] <kind> counters on it`
    if ts.eat_any_phrase(&[&["enters", "tapped"], &["enter", "tapped"]]) {
        if ts.eat_phrase(&["and", "attacking"]) {
            let (defending, or_planeswalker_or_battle) = parse_optional_defending_player(ts);
            let mut modifiers = EntryModifiers {
                tapped: true,
                attacking: true,
                ..EntryModifiers::default()
            };
            let mut out = Vec::new();
            let mut additional_counters = None;
            let wcp = ts.checkpoint();
            if ts.eat_word("with") {
                let mut additional = false;
                let n_opt = if ts.eat_phrase(&["an", "additional"]) {
                    additional = true;
                    Some(1u16)
                } else if ts.eat_any_word(&["a", "an"]) {
                    Some(1u16)
                } else {
                    ts.next_number(false)
                        .and_then(|n| u16::try_from(n).ok())
                        .inspect(|_| {
                            if ts.eat_word("additional") {
                                additional = true;
                            }
                        })
                };
                if let Some(n) = n_opt
                    && let Ok(kind) = try_parse(ts, parse_counter_kind)
                    && ts.eat_any_word(&["counter", "counters"])
                    && ts.eat_any_phrase(&[&["on", "it"], &["on", "them"]])
                {
                    if additional {
                        additional_counters = Some((kind, n));
                    } else {
                        modifiers.with_counter = Some((kind, n));
                    }
                } else {
                    ts.restore(wcp);
                }
            }
            out.push(Effect::EntersTappedAndAttacking {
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
            });
            if let Some((kind, n)) = additional_counters {
                out.push(super::apply_replacement(
                    crate::v2::ir::Replacement::EntersWithCounters {
                        subject: Some(subject.clone()),
                        kind,
                        count: ValueExpr::Const(i32::from(n)),
                        additional: true,
                    },
                    Duration::Instant,
                ));
            }
            let gcp = ts.checkpoint();
            let _ = ts.eat_comma();
            if ts.eat_any_phrase(&[&["and", "gains"], &["and", "gain"]])
                && let Ok((kws, _)) = try_parse(ts, parse_keyword_list)
                && !kws.is_empty()
            {
                let dur = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                out.push(mutate_obj(subject, ObjectMutation::GrantKeywords(kws), dur));
            } else {
                ts.restore(gcp);
            }
            return Ok(out);
        }
        let duration = parse_trailing_duration(ts).unwrap_or(Duration::Instant);
        if !matches!(duration, Duration::Instant)
            || !matches!(subject, SubjectRef::SelfObject | SubjectRef::Anaphora(_))
        {
            return Ok(vec![apply_continuous(
                StaticAbility::SubjectRule {
                    subject,
                    rule: SubjectStaticRule::EntersTapped,
                    condition: None,
                },
                duration,
            )]);
        }
        return Ok(vec![apply_replacement(
            Replacement::EntersTapped { unless: None },
            duration,
        )]);
    }
    if ts.eat_any_phrase(&[
        &["enters", "the", "battlefield", "with"],
        &["enter", "the", "battlefield", "with"],
        &["enters", "with"],
        &["enter", "with"],
    ]) {
        let mut out = Vec::new();
        loop {
            let icp = ts.checkpoint();
            if !out.is_empty() && !ts.eat_word("and") {
                break;
            }
            let mut additional = false;
            let mut count = if ts.eat_phrase(&["an", "additional"]) {
                additional = true;
                ValueExpr::Const(1)
            } else if ts.eat_any_word(&["a", "an"]) {
                ValueExpr::Const(1)
            } else if let Ok(v) = try_parse(ts, parse_value_expr) {
                v
            } else {
                ts.restore(icp);
                break;
            };
            if ts.eat_word("additional") {
                additional = true;
            }
            if let Ok(first_kind) = try_parse(ts, parse_counter_kind)
                && ts.eat_any_word(&["counters", "counter"])
            {
                let mut kinds = vec![first_kind];
                loop {
                    let kcp = ts.checkpoint();
                    let had_comma = ts.eat_comma();
                    let had_and = ts.eat_word("and");
                    if (had_comma || had_and)
                        && let Ok(next_kind) = try_parse(ts, parse_counter_kind)
                        && ts.eat_any_word(&["counters", "counter"])
                    {
                        kinds.push(next_kind);
                        continue;
                    }
                    ts.restore(kcp);
                    break;
                }
                if ts.eat_any_phrase(&[&["on", "it"], &["on", "them"]]) {
                    if let ValueExpr::Div { rounding, .. } = &mut count
                        && let Some(round_up) = ts.eat_rounded_modifier()
                    {
                        *rounding = if round_up {
                            crate::ast::Rounding::Up
                        } else {
                            crate::ast::Rounding::Down
                        };
                    }
                    let cond = if ts.eat_word("if") {
                        opt(ts, parse_condition)
                    } else {
                        None
                    };
                    for kind in kinds {
                        let rep = Replacement::EntersWithCounters {
                            subject: Some(subject.clone()),
                            kind,
                            count: count.clone(),
                            additional,
                        };
                        let eff = apply_replacement(
                            match cond.clone() {
                                Some(condition) => Replacement::ConditionalEnters {
                                    condition,
                                    inner: Box::new(rep),
                                },
                                None => rep,
                            },
                            Duration::UntilEndOfTurn,
                        );
                        out.push(eff);
                    }
                    continue;
                }
            }
            ts.restore(icp);
            break;
        }
        if !out.is_empty() {
            return Ok(out);
        }
    }

    // 4b. `<subj> has/have no effect` OR `<subj> has/have base power and toughness <P>/<T> [dur]` OR `<subj> has/have base power/toughness <N> [dur]` OR `<subj> has/have "<quoted ability>" [dur]` OR `<subj> has/have <kws> [dur]`
    if ts.eat_any_word(&["has", "have"]) {
        if ts.eat_phrase(&["no", "effect"]) {
            return Ok(vec![Effect::HasNoEffect(subject)]);
        }
        if ts.eat_phrase(&["that", "base", "power", "and", "toughness"]) {
            let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
            return Ok(vec![mutate_obj(
                subject,
                ObjectMutation::ModifyBasePTFromModalChoice,
                duration,
            )]);
        }
        {
            let acp = ts.checkpoint();
            let scope =
                if ts.eat_phrase(&["all", "activated", "and", "triggered", "abilities", "of"]) {
                    Some(crate::v2::ir::AbilityCopyScope::ActivatedAndTriggered)
                } else if ts.eat_phrase(&["all", "triggered", "abilities", "of"]) {
                    Some(crate::v2::ir::AbilityCopyScope::TriggeredOnly)
                } else {
                    None
                };
            if let Some(scope) = scope
                && let Ok(source) = try_parse(ts, parse_subject_ref)
            {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
                return Ok(vec![apply_continuous(
                    StaticAbility::HasAbilitiesOf {
                        subject,
                        source,
                        scope,
                        exclude_loyalty: false,
                    },
                    duration,
                )]);
            }
            ts.restore(acp);
        }
        if ts.eat_phrase(&["base", "power", "and"]) && {
            let _ = ts.eat_word("base");
            ts.eat_word("toughness")
        } {
            let pt_pair = if let Some((power, toughness)) = ts.next_base_pt() {
                Some((ValueExpr::Const(power), ValueExpr::Const(toughness)))
            } else if ts.eat_word("x")
                && matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Slash))
            {
                ts.next_tok();
                if ts.eat_word("x") {
                    Some((
                        ValueExpr::Var(crate::v2::ir::VarName::X),
                        ValueExpr::Var(crate::v2::ir::VarName::X),
                    ))
                } else {
                    None
                }
            } else if (ts.eat_phrase(&["each", "equal", "to"]) || ts.eat_phrase(&["equal", "to"]))
                && let Ok(val) = try_parse(ts, parse_value_expr)
            {
                Some((val.clone(), val))
            } else {
                None
            };
            if let Some((power, toughness)) = pt_pair {
                let mut duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                let mut out = vec![mutate_obj(
                    subject.clone(),
                    ObjectMutation::SetDynamicBasePT {
                        power,
                        toughness,
                        add_types: CardTypeMask::EMPTY,
                        keep_existing_types: true,
                    },
                    duration.clone(),
                )];
                loop {
                    let tcp = ts.checkpoint();
                    let _ = ts.eat_comma();
                    let _ = ts.eat_word("and");
                    if ts.eat_any_phrase(&[
                        &["gains", "all", "creature", "types"],
                        &["gain", "all", "creature", "types"],
                    ]) {
                        out.push(apply_continuous(
                            StaticAbility::SubjectRule {
                                subject: subject.clone(),
                                rule: SubjectStaticRule::AllCreatureTypes,
                                condition: None,
                            },
                            duration.clone(),
                        ));
                        continue;
                    }
                    ts.restore(tcp);
                    let _ = ts.eat_comma();
                    let _ = ts.eat_word("and");
                    if ts.eat_any_word(&["gains", "gain", "has", "have"])
                        && let Ok((kws, _)) = try_parse(ts, parse_keyword_list)
                    {
                        let gdur = parse_trailing_duration(ts).unwrap_or_else(|| duration.clone());
                        if gdur != duration {
                            duration = gdur.clone();
                        }
                        out.push(mutate_obj(
                            subject.clone(),
                            ObjectMutation::GrantKeywords(kws),
                            gdur,
                        ));
                        continue;
                    }
                    ts.restore(tcp);
                    let _ = ts.eat_comma();
                    let _ = ts.eat_word("and");
                    if ts.eat_phrase(&["can't", "be", "blocked"]) {
                        let bdur = parse_trailing_duration(ts).unwrap_or_else(|| duration.clone());
                        out.push(mutate_obj(
                            subject.clone(),
                            ObjectMutation::ApplyRule(RuleRestrictionKind::CantBeBlocked),
                            bdur,
                        ));
                        continue;
                    }
                    ts.restore(tcp);
                    let _ = ts.eat_comma();
                    if ts.eat_any_phrase(&[&["and", "isn't"], &["and", "aren't"]]) {
                        let _ = ts.eat_any_word(&["a", "an"]);
                        if ts.eat_word("equipment") {
                            let ndur =
                                parse_trailing_duration(ts).unwrap_or_else(|| duration.clone());
                            out.push(mutate_obj(
                                subject.clone(),
                                ObjectMutation::StateAction(
                                    ObjectStateAction::RemoveFromEquipmentType,
                                ),
                                ndur,
                            ));
                            continue;
                        }
                        if let Some(w) = ts.peek_word() {
                            let low = w.to_ascii_lowercase();
                            if let Some(ct) = lookup_card_type(&low)
                                && ct != CardTypeMask::EMPTY
                            {
                                ts.next_word();
                                let ndur =
                                    parse_trailing_duration(ts).unwrap_or_else(|| duration.clone());
                                out.push(apply_continuous(
                                    StaticAbility::SubjectRule {
                                        subject: subject.clone(),
                                        rule: SubjectStaticRule::RemoveTypes(ct),
                                        condition: None,
                                    },
                                    ndur,
                                ));
                                continue;
                            }
                            if let Some(sub) = ts.vocab.lookup_subtype(&low).map(str::to_string) {
                                ts.next_word();
                                let ndur =
                                    parse_trailing_duration(ts).unwrap_or_else(|| duration.clone());
                                out.push(mutate_obj(
                                    subject.clone(),
                                    ObjectMutation::RemoveSubtypes(vec![sub]),
                                    ndur,
                                ));
                                continue;
                            }
                        }
                    }
                    ts.restore(tcp);
                    break;
                }
                if let Some(fdur) = parse_trailing_duration(ts) {
                    for eff in &mut out {
                        if let Effect::MutateObject { duration: d, .. } = eff {
                            *d = fdur.clone();
                        }
                    }
                }
                {
                    let wcp = ts.checkpoint();
                    let _ = ts.eat_comma();
                    if ts.eat_phrase(&["where", "x", "is"])
                        && let Ok(val) = try_parse(ts, parse_value_expr)
                    {
                        if let Some(fdur) = parse_trailing_duration(ts) {
                            for eff in &mut out {
                                if let Effect::MutateObject { duration: d, .. } = eff {
                                    *d = fdur.clone();
                                }
                            }
                        }
                        return Ok(vec![Effect::BindVariable {
                            var: crate::v2::ir::VarName::X,
                            expr: val,
                            body: out,
                        }]);
                    }
                    ts.restore(wcp);
                }
                return Ok(out);
            }
        }
        {
            let bpcp = ts.checkpoint();
            if ts.eat_phrase(&["base", "power"])
                && let Some(p) = ts.next_number(false)
            {
                let alt_t = {
                    let ocp = ts.checkpoint();
                    if ts.eat_phrase(&["or", "base", "toughness"])
                        && let Some(t) = ts.next_number(false)
                    {
                        Some(t)
                    } else {
                        ts.restore(ocp);
                        None
                    }
                };
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                let eff_p = mutate_obj(
                    subject.clone(),
                    ObjectMutation::SetDynamicBasePT {
                        power: ValueExpr::Const(p),
                        toughness: ValueExpr::ObjectStat {
                            subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::It)),
                            stat: crate::ast::StatKind::Toughness,
                        },
                        add_types: CardTypeMask::EMPTY,
                        keep_existing_types: true,
                    },
                    duration.clone(),
                );
                if let Some(t) = alt_t {
                    let eff_t = mutate_obj(
                        subject,
                        ObjectMutation::SetDynamicBasePT {
                            power: ValueExpr::ObjectStat {
                                subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::It)),
                                stat: crate::ast::StatKind::Power,
                            },
                            toughness: ValueExpr::Const(t),
                            add_types: CardTypeMask::EMPTY,
                            keep_existing_types: true,
                        },
                        duration,
                    );
                    return Ok(vec![prompt_choice(
                        PlayerRef::You,
                        ChoiceKind::ChooseBranch(vec![vec![eff_p], vec![eff_t]]),
                    )]);
                }
                return Ok(vec![eff_p]);
            }
            ts.restore(bpcp);
            if ts.eat_phrase(&["base", "toughness"])
                && let Some(t) = ts.next_number(false)
            {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                return Ok(vec![mutate_obj(
                    subject,
                    ObjectMutation::SetDynamicBasePT {
                        power: ValueExpr::ObjectStat {
                            subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::It)),
                            stat: crate::ast::StatKind::Power,
                        },
                        toughness: ValueExpr::Const(t),
                        add_types: CardTypeMask::EMPTY,
                        keep_existing_types: true,
                    },
                    duration,
                )]);
            }
            ts.restore(bpcp);
        }
        if let Some(quoted) = ts.next_quoted() {
            let compiled = compile_quoted_permanent(ts, quoted)?;
            let duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
            return Ok(vec![mutate_obj(
                subject,
                ObjectMutation::GrantAbility(Box::new(compiled)),
                duration,
            )]);
        }
        if let Ok((kws, _)) = try_parse(ts, parse_keyword_list) {
            let mut out = vec![mutate_obj(
                subject.clone(),
                ObjectMutation::GrantKeywords(kws),
                Duration::Permanent,
            )];
            loop {
                let qcp = ts.checkpoint();
                let had_comma = ts.eat_comma();
                let had_and = ts.eat_word("and");
                if !had_comma
                    && !had_and
                    && !matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Quoted(_)))
                {
                    ts.restore(qcp);
                    break;
                }
                if let Some(quoted) = ts.next_quoted()
                    && let Ok(compiled) = compile_quoted_permanent(ts, quoted.trim_end_matches(','))
                {
                    out.push(mutate_obj(
                        subject.clone(),
                        ObjectMutation::GrantAbility(Box::new(compiled)),
                        Duration::Permanent,
                    ));
                    continue;
                }
                if had_and && let Ok((more_kws, _)) = try_parse(ts, parse_keyword_list) {
                    out.push(mutate_obj(
                        subject.clone(),
                        ObjectMutation::GrantKeywords(more_kws),
                        Duration::Permanent,
                    ));
                    continue;
                }
                ts.restore(qcp);
                break;
            }
            // Support `has flying and is a [color] <subtype/type> in addition to its other types`
            {
                let tcp = ts.checkpoint();
                if ts.eat_any_phrase(&[&["and", "is"], &["and", "are"]]) {
                    let _ = ts.eat_any_word(&["a", "an"]);
                    let (add_types, colors, subtypes) =
                        eat_type_color_subtype_run(ts, true, false, false);
                    if !subtypes.is_empty() || !add_types.is_empty() || !colors.is_empty() {
                        let keep_existing_types = ts.eat_in_addition_to_other_types();
                        if !colors.is_empty() {
                            out.push(mutate_obj(
                                subject.clone(),
                                ObjectMutation::BecomeColors {
                                    colors,
                                    keep_existing_colors: keep_existing_types,
                                },
                                Duration::Permanent,
                            ));
                        }
                        if !subtypes.is_empty() || !add_types.is_empty() {
                            out.push(mutate_obj(
                                subject.clone(),
                                ObjectMutation::BecomeCreatureTypes {
                                    subtypes,
                                    add_types,
                                    keep_existing_types,
                                    base_pt: None,
                                    keywords: Vec::new(),
                                },
                                Duration::Permanent,
                            ));
                        }
                    } else {
                        ts.restore(tcp);
                    }
                } else {
                    ts.restore(tcp);
                }
            }
            let duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
            for eff in &mut out {
                if let Effect::MutateObject { duration: d, .. } = eff {
                    *d = duration.clone();
                }
            }
            return Ok(out);
        }
    }

    // 5. `<subj> becomes ...` (`a copy of <src>`, `the color of your choice`, `a <Subtypes/Types> [with base power and toughness P/T] [with <kws>] [dur]`)
    {
        let becomes_cp = ts.checkpoint();
        if ts.eat_any_word(&["becomes", "become"]) {
            if ts.eat_word("colorless") {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                return Ok(vec![mutate_obj(
                    subject,
                    ObjectMutation::BecomeColors {
                        colors: crate::ast::ColorMask::EMPTY,
                        keep_existing_colors: false,
                    },
                    duration,
                )]);
            }
            if ts.eat_phrase(&["the", "color", "or", "colors", "of", "your", "choice"]) {
                let keep_existing_colors = ts.eat_any_phrase(&[
                    &["in", "addition", "to", "its", "other", "colors"],
                    &["in", "addition", "to", "their", "other", "colors"],
                ]);
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                return Ok(vec![mutate_obj(
                    subject,
                    ObjectMutation::BecomeColorOrColorsOfChoice {
                        keep_existing_colors,
                    },
                    duration,
                )]);
            }
            if ts.eat_any_phrase(&[
                &["the", "color", "of", "your", "choice"],
                &["the", "color", "of", "its", "controller's", "choice"],
                &["the", "chosen", "color"],
                &["that", "color"],
            ]) {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                return Ok(vec![mutate_obj(
                    subject,
                    ObjectMutation::BecomeChosen(CharacteristicKind::Color),
                    duration,
                )]);
            }
            if ts.eat_word("prepared") {
                return Ok(vec![mutate_obj(
                    subject,
                    ObjectMutation::StateAction(ObjectStateAction::Prepare),
                    Duration::Permanent,
                )]);
            }
            if ts.eat_word("unprepared") {
                return Ok(vec![mutate_obj(
                    subject,
                    ObjectMutation::StateAction(ObjectStateAction::BecomeUnprepared),
                    Duration::Permanent,
                )]);
            }
            if ts.eat_word("saddled") {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                return Ok(vec![mutate_obj(
                    subject,
                    ObjectMutation::StateAction(ObjectStateAction::BecomeSaddled),
                    duration,
                )]);
            }
            if ts.eat_word("unblocked") {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfCombat);
                return Ok(vec![mutate_obj(
                    subject,
                    ObjectMutation::StateAction(ObjectStateAction::BecomeUnblocked),
                    duration,
                )]);
            }
            if ts.eat_word("blocked")
                && !ts.peek_word().is_some_and(|w| w.eq_ignore_ascii_case("by"))
            {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfCombat);
                return Ok(vec![mutate_obj(
                    subject,
                    ObjectMutation::StateAction(ObjectStateAction::BecomeBlocked),
                    duration,
                )]);
            }
            if ts.eat_word("plotted") {
                return Ok(vec![mutate_obj(
                    subject,
                    ObjectMutation::GrantKeywords(vec![crate::v2::ir::KeywordSpec {
                        kind: crate::v2::ir::KeywordKind::Plot,
                        param: None,
                    }]),
                    Duration::Permanent,
                )]);
            }
            if ts.eat_word("foretold") {
                return Ok(vec![mutate_obj(
                    subject,
                    ObjectMutation::GrantKeywords(vec![crate::v2::ir::KeywordSpec {
                        kind: crate::v2::ir::KeywordKind::Foretell,
                        param: None,
                    }]),
                    Duration::Permanent,
                )]);
            }
            if ts.eat_word("snow")
                && !ts.peek_word().is_some_and(|w| {
                    let lw = w.to_ascii_lowercase();
                    crate::vocab::lookup_card_type(&lw).is_some()
                        || ts.vocab.lookup_subtype(&lw).is_some()
                })
            {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
                return Ok(vec![mutate_obj(
                    subject,
                    ObjectMutation::StateAction(ObjectStateAction::BecomeSnow),
                    duration,
                )]);
            }
            if ts.eat_phrase(&["the", "basic", "land", "type", "of", "your", "choice"]) {
                let _ = ts.eat_in_addition_to_other_types();
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                return Ok(vec![mutate_obj(
                    subject,
                    ObjectMutation::BecomeChosen(CharacteristicKind::BasicLandType),
                    duration,
                )]);
            }
            if ts.eat_phrase(&["the", "second", "chosen", "type"]) {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                return Ok(vec![mutate_obj(
                    subject,
                    ObjectMutation::BecomeTypeOfSecondChosen,
                    duration,
                )]);
            }
            // `it becomes equal to (your|their) starting life total` / `half (their|your) starting life total, rounded down` (`Resolute Archangel`)
            if matches!(subject, SubjectRef::Anaphora(AnaphoraRef::It)) {
                let sl_cp = ts.checkpoint();
                let _ = ts.eat_phrase(&["equal", "to"]);
                if ts.eat_phrase(&["your", "starting", "life", "total"]) {
                    return Ok(vec![Effect::AdjustLife {
                        player: PlayerRef::You,
                        amount: ValueExpr::StartingLifeTotal(PlayerRef::You),
                        op: crate::v2::ir::LifeOp::Set,
                    }]);
                }
                if ts.eat_any_phrase(&[
                    &["their", "starting", "life", "total"],
                    &["that", "player's", "starting", "life", "total"],
                ]) {
                    return Ok(vec![Effect::AdjustLife {
                        player: PlayerRef::ThatPlayer,
                        amount: ValueExpr::StartingLifeTotal(PlayerRef::ThatPlayer),
                        op: crate::v2::ir::LifeOp::Set,
                    }]);
                }
                ts.restore(sl_cp);
            }
            if ts.eat_any_phrase(&[
                &["that", "creature", "type"],
                &["that", "type"],
                &["the", "creature", "type", "of", "your", "choice"],
            ]) {
                let _ = ts.eat_in_addition_to_other_types();
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                return Ok(vec![mutate_obj(
                    subject,
                    ObjectMutation::BecomeChosen(CharacteristicKind::CreatureType),
                    duration,
                )]);
            }
            if ts.eat_any_phrase(&[&["a", "copy", "of"], &["copies", "of"]]) {
                let is_second = ts.eat_phrase(&["a", "second"]);
                let mut source = if ts.eat_word("any") {
                    let flt = parse_object_filter(ts)?;
                    SubjectRef::Group(Box::new(flt))
                } else {
                    parse_subject_ref(ts)?
                };
                if is_second && let SubjectRef::TargetObject { another, .. } = &mut source {
                    *another = true;
                }
                let mut exceptions = crate::v2::clause::tokens::parse_copy_exceptions(ts);
                let mut duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
                if exceptions.is_empty() {
                    exceptions = crate::v2::clause::tokens::parse_copy_exceptions(ts);
                    if let Some(d2) = parse_trailing_duration(ts) {
                        duration = d2;
                    }
                }
                return Ok(vec![mutate_obj(
                    subject,
                    ObjectMutation::BecomeCopy {
                        source: Box::new(source),
                        exceptions,
                    },
                    duration,
                )]);
            }
            let _ = ts.eat_any_word(&["a", "an"]);
            let is_xx = {
                let xcp = ts.checkpoint();
                if ts.eat_word("x")
                    && matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Slash))
                    && ts.peek_n(1).is_some_and(
                        |t| matches!(t.kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("x")),
                    )
                {
                    ts.next_tok();
                    ts.next_tok();
                    true
                } else {
                    ts.restore(xcp);
                    false
                }
            };
            let _ = ts.eat_word("legendary");
            let mut base_pt = if is_xx { None } else { ts.next_base_pt() };
            let _ = ts.eat_word("legendary");
            let (add_types, colors, subtypes) = eat_type_color_subtype_run(ts, true, true, true);
            let named = super::tokens::eat_optional_named_clause(ts);
            let (mut keep_existing_types, mut keep_existing_colors) =
                super::eat_in_addition_to_other_types_any(ts);
            if is_xx {
                let mut kws = Vec::new();
                if ts.eat_word("with")
                    && let Ok((k, _)) = try_parse(ts, parse_keyword_list)
                {
                    kws = k;
                }
                if ts.eat_in_addition_to_other_types() {
                    keep_existing_types = true;
                }
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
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
                    subject.clone(),
                    ObjectMutation::SetDynamicBasePT {
                        power: ValueExpr::Var(crate::v2::ir::VarName::X),
                        toughness: ValueExpr::Var(crate::v2::ir::VarName::X),
                        add_types,
                        keep_existing_types,
                    },
                    duration.clone(),
                ));
                if !subtypes.is_empty() || !kws.is_empty() {
                    out.push(mutate_obj(
                        subject.clone(),
                        ObjectMutation::BecomeCreatureTypes {
                            subtypes,
                            add_types,
                            keep_existing_types,
                            base_pt: None,
                            keywords: kws,
                        },
                        duration.clone(),
                    ));
                }
                if let Some(name) = named {
                    out.push(apply_continuous(
                        StaticAbility::SetNameStatic { subject, name },
                        duration,
                    ));
                }
                return Ok(out);
            }
            if ts.eat_any_phrase(&[
                &["in", "addition", "to", "its", "other", "colors"],
                &["in", "addition", "to", "their", "other", "colors"],
            ]) {
                keep_existing_colors = true;
            }
            if subtypes.is_empty()
                && add_types.is_empty()
                && base_pt.is_none()
                && !colors.is_empty()
            {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                let mut out = vec![mutate_obj(
                    subject.clone(),
                    ObjectMutation::BecomeColors {
                        colors,
                        keep_existing_colors,
                    },
                    duration.clone(),
                )];
                if let Some(name) = named {
                    out.push(apply_continuous(
                        StaticAbility::SetNameStatic {
                            subject: subject.clone(),
                            name,
                        },
                        duration.clone(),
                    ));
                }
                if ts.eat_phrase(&["and", "attacks", "this", "turn", "if", "able"]) {
                    out.push(mutate_obj(
                        subject,
                        ObjectMutation::StateAction(ObjectStateAction::MustAttackEachCombat),
                        Duration::UntilEndOfTurn,
                    ));
                }
                return Ok(out);
            }
            let has_dyn_bpt = {
                let bpt_cp = ts.checkpoint();
                let ok = (ts.eat_phrase(&["and", "has"]) || ts.eat_word("with")) && {
                    let _ = ts.eat_word("base");
                    ts.eat_phrase(&["power", "and"]) && {
                        let _ = ts.eat_word("base");
                        ts.eat_phrase(&["toughness", "each", "equal", "to"])
                    }
                };
                if !ok {
                    ts.restore(bpt_cp);
                }
                ok
            };
            if has_dyn_bpt {
                let val = parse_value_expr(ts)?;
                let mut gained_kws = Vec::new();
                let mut gained_abilities = Vec::new();
                {
                    let gcp = ts.checkpoint();
                    let _ = ts.eat_comma();
                    if ts.eat_word("and") {
                        let _ = ts.eat_any_word(&["it", "they"]);
                        if ts.eat_any_word(&["gains", "gain"]) {
                            if let Some(quoted) = ts.next_quoted() {
                                if let Ok(compiled) =
                                    compile_quoted_permanent(ts, quoted.trim_end_matches(','))
                                {
                                    gained_abilities.push(compiled);
                                } else {
                                    ts.restore(gcp);
                                }
                            } else if let Ok((kws, _)) = try_parse(ts, parse_keyword_list) {
                                gained_kws.extend(kws);
                                loop {
                                    let qcp = ts.checkpoint();
                                    let had_comma = ts.eat_comma();
                                    let had_and = ts.eat_word("and");
                                    if (had_comma || had_and)
                                        && let Some(quoted) = ts.next_quoted()
                                        && let Ok(compiled) = compile_quoted_permanent(
                                            ts,
                                            quoted.trim_end_matches(','),
                                        )
                                    {
                                        gained_abilities.push(compiled);
                                        continue;
                                    }
                                    ts.restore(qcp);
                                    break;
                                }
                            } else {
                                ts.restore(gcp);
                            }
                        } else {
                            ts.restore(gcp);
                        }
                    } else {
                        ts.restore(gcp);
                    }
                }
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
                    subject.clone(),
                    ObjectMutation::SetDynamicBasePT {
                        power: val.clone(),
                        toughness: val,
                        add_types,
                        keep_existing_types,
                    },
                    duration.clone(),
                ));
                if !subtypes.is_empty() {
                    out.push(mutate_obj(
                        subject.clone(),
                        ObjectMutation::BecomeCreatureTypes {
                            subtypes,
                            add_types,
                            keep_existing_types,
                            base_pt: None,
                            keywords: Vec::new(),
                        },
                        duration.clone(),
                    ));
                }
                if !gained_kws.is_empty() {
                    out.push(mutate_obj(
                        subject.clone(),
                        ObjectMutation::GrantKeywords(gained_kws),
                        duration.clone(),
                    ));
                }
                for ab in gained_abilities {
                    out.push(mutate_obj(
                        subject.clone(),
                        ObjectMutation::GrantAbility(Box::new(ab)),
                        duration.clone(),
                    ));
                }
                return Ok(out);
            }
            let mut keywords = Vec::new();
            let mut extra_dyn_pt: Option<(ValueExpr, ValueExpr)> = None;
            {
                let bcp = ts.checkpoint();
                if ts.eat_phrase(&["with", "base", "power", "and", "toughness"]) {
                    if let Some(pt) = ts.next_base_pt() {
                        base_pt = Some(pt);
                    } else if ts.eat_word("x")
                        && matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Slash))
                        && ts.peek_n(1).is_some_and(
                            |t| matches!(t.kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("x")),
                        )
                    {
                        ts.next_tok();
                        ts.next_tok();
                        extra_dyn_pt = Some((
                            ValueExpr::Var(crate::v2::ir::VarName::X),
                            ValueExpr::Var(crate::v2::ir::VarName::X),
                        ));
                    } else {
                        ts.restore(bcp);
                    }
                    if base_pt.is_some() || extra_dyn_pt.is_some() {
                        let kw_cp = ts.checkpoint();
                        let had_comma = ts.eat_comma();
                        let had_and = ts.eat_word("and");
                        if (had_comma || had_and)
                            && let Ok((kws, _)) = try_parse(ts, parse_keyword_list)
                        {
                            keywords = kws;
                        } else {
                            ts.restore(kw_cp);
                        }
                    }
                }
            }
            let mut extra_abilities = Vec::new();
            let mut gained_all_creature_types = false;
            let wcp = ts.checkpoint();
            if ts.eat_word("with") {
                if ts.eat_phrase(&["all", "creature", "types"]) {
                    gained_all_creature_types = true;
                } else if let Some(quoted) = ts.next_quoted() {
                    if let Ok(compiled) = compile_quoted_permanent(ts, quoted.trim_end_matches(','))
                    {
                        extra_abilities.push(compiled);
                    } else {
                        ts.restore(wcp);
                    }
                } else if let Ok((kws, _)) = try_parse(ts, parse_keyword_list) {
                    keywords = kws;
                    let qcp = ts.checkpoint();
                    let _ = ts.eat_comma();
                    if ts.eat_phrase(&["and", "all", "creature", "types"]) {
                        gained_all_creature_types = true;
                    } else if ts.eat_word("and")
                        && let Some(quoted) = ts.next_quoted()
                        && let Ok(compiled) =
                            compile_quoted_permanent(ts, quoted.trim_end_matches(','))
                    {
                        extra_abilities.push(compiled);
                    } else {
                        ts.restore(qcp);
                        if ts.eat_phrase(&["and", "base", "power", "and"])
                            && {
                                let _ = ts.eat_word("base");
                                ts.eat_word("toughness")
                            }
                            && (ts.eat_phrase(&["each", "equal", "to"])
                                || ts.eat_phrase(&["equal", "to"]))
                        {
                            if let Some(other) =
                                super::player_verbs::try_parse_possessive_pt_owner(ts)
                            {
                                extra_dyn_pt = Some((
                                    ValueExpr::ObjectStat {
                                        subject: Box::new(other.clone()),
                                        stat: crate::ast::StatKind::Power,
                                    },
                                    ValueExpr::ObjectStat {
                                        subject: Box::new(other),
                                        stat: crate::ast::StatKind::Toughness,
                                    },
                                ));
                            } else if let Ok(v) = try_parse(ts, parse_value_expr) {
                                extra_dyn_pt = Some((v.clone(), v));
                            } else {
                                ts.restore(qcp);
                            }
                        } else {
                            ts.restore(qcp);
                        }
                    }
                }
            }
            let named_after = super::tokens::eat_optional_named_clause(ts);
            let final_name = named_after.or(named);
            let (kt, kc) = super::eat_in_addition_to_other_types_any(ts);
            if kt {
                keep_existing_types = true;
            }
            if kc {
                keep_existing_colors = true;
            }
            {
                let gcp = ts.checkpoint();
                if ts.eat_any_phrase(&[&["and", "gains"], &["and", "gain"]]) {
                    if let Some(quoted) = ts.next_quoted() {
                        if let Ok(compiled) =
                            compile_quoted_permanent(ts, quoted.trim_end_matches(','))
                        {
                            extra_abilities.push(compiled);
                            loop {
                                let qcp = ts.checkpoint();
                                let had_comma = ts.eat_comma();
                                let had_and = ts.eat_word("and");
                                if (had_comma || had_and)
                                    && let Some(q2) = ts.next_quoted()
                                    && let Ok(c2) =
                                        compile_quoted_permanent(ts, q2.trim_end_matches(','))
                                {
                                    extra_abilities.push(c2);
                                    continue;
                                }
                                ts.restore(qcp);
                                break;
                            }
                        } else {
                            ts.restore(gcp);
                        }
                    } else if let Ok((kws, _)) = try_parse(ts, parse_keyword_list) {
                        keywords.extend(kws);
                        loop {
                            let qcp = ts.checkpoint();
                            let had_comma = ts.eat_comma();
                            let had_and = ts.eat_word("and");
                            if (had_comma || had_and)
                                && let Some(quoted) = ts.next_quoted()
                                && let Ok(compiled) =
                                    compile_quoted_permanent(ts, quoted.trim_end_matches(','))
                            {
                                extra_abilities.push(compiled);
                                continue;
                            }
                            ts.restore(qcp);
                            break;
                        }
                    } else {
                        ts.restore(gcp);
                    }
                } else {
                    ts.restore(gcp);
                }
            }
            let mut retained_type = None;
            if ts.eat_any_phrase(&[
                &["that's", "still", "a"],
                &["that's", "still", "an"],
                &["that", "are", "still"],
            ]) && let Some(w) = ts.peek_word()
                && let Some(ct) = lookup_card_type(&w.to_ascii_lowercase())
            {
                ts.next_word();
                retained_type = Some(ct);
                keep_existing_types = true;
            }
            if !subtypes.is_empty() || !add_types.is_empty() || base_pt.is_some() {
                // `<subj> becomes a <Sub1> or a[n] <Sub2> [dur]` (`Tundra Kavu`)
                let alt_branch = {
                    let ocp = ts.checkpoint();
                    if ts.eat_word("or") {
                        let _ = ts.eat_any_word(&["a", "an"]);
                        let (t2, c2, s2) = eat_type_color_subtype_run(ts, true, false, false);
                        if !s2.is_empty() || !t2.is_empty() {
                            Some((t2, c2, s2))
                        } else {
                            ts.restore(ocp);
                            None
                        }
                    } else {
                        None
                    }
                };
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
                if let Some((t2, c2, s2)) = alt_branch {
                    let mut b1 = Vec::new();
                    if !colors.is_empty() {
                        b1.push(mutate_obj(
                            subject.clone(),
                            ObjectMutation::BecomeColors {
                                colors,
                                keep_existing_colors,
                            },
                            duration.clone(),
                        ));
                    }
                    b1.push(mutate_obj(
                        subject.clone(),
                        ObjectMutation::BecomeCreatureTypes {
                            subtypes,
                            add_types,
                            keep_existing_types,
                            base_pt,
                            keywords,
                        },
                        duration.clone(),
                    ));
                    if let Some(name) = final_name {
                        b1.push(apply_continuous(
                            StaticAbility::SetNameStatic {
                                subject: subject.clone(),
                                name,
                            },
                            duration.clone(),
                        ));
                    }
                    let mut b2 = Vec::new();
                    if !c2.is_empty() {
                        b2.push(mutate_obj(
                            subject.clone(),
                            ObjectMutation::BecomeColors {
                                colors: c2,
                                keep_existing_colors,
                            },
                            duration.clone(),
                        ));
                    }
                    b2.push(mutate_obj(
                        subject,
                        ObjectMutation::BecomeCreatureTypes {
                            subtypes: s2,
                            add_types: t2,
                            keep_existing_types,
                            base_pt: None,
                            keywords: Vec::new(),
                        },
                        duration,
                    ));
                    return Ok(vec![prompt_choice(
                        PlayerRef::You,
                        ChoiceKind::ChooseBranch(vec![b1, b2]),
                    )]);
                }
                let (kt, kc) = super::eat_in_addition_to_other_types_any(ts);
                if kt {
                    keep_existing_types = true;
                }
                if kc {
                    keep_existing_colors = true;
                }
                let mut removed_equipment =
                    ts.eat_phrase(&["that's", "no", "longer", "an", "equipment"]);
                let mut removed_types = CardTypeMask::EMPTY;
                let mut removed_subtypes = Vec::new();
                if !removed_equipment && ts.eat_phrase(&["that's", "no", "longer", "a", "creature"])
                {
                    removed_types = removed_types.union(CardTypeMask::CREATURE);
                }
                {
                    let ncp = ts.checkpoint();
                    let _ = ts.eat_comma();
                    if ts.eat_any_phrase(&[
                        &["and", "isn't", "a"],
                        &["and", "isn't", "an"],
                        &["and", "it", "isn't", "a"],
                        &["and", "it", "isn't", "an"],
                        &["and", "aren't"],
                        &["and", "they", "aren't"],
                    ]) {
                        let mut matched_sub = false;
                        while let Some(w) = ts.peek_word() {
                            let low = w.to_ascii_lowercase();
                            if low == "equipment" {
                                ts.next_word();
                                removed_equipment = true;
                                matched_sub = true;
                            } else if let Some(ct) = lookup_card_type(&low) {
                                ts.next_word();
                                removed_types = removed_types.union(ct);
                                matched_sub = true;
                            } else if let Some(sub) =
                                ts.vocab.lookup_subtype(&low).map(str::to_string)
                            {
                                ts.next_word();
                                removed_subtypes.push(sub);
                                matched_sub = true;
                            } else {
                                break;
                            }
                            let ocp = ts.checkpoint();
                            if ts.eat_any_word(&["or", "and"]) {
                                let _ = ts.eat_any_word(&["a", "an"]);
                            } else {
                                ts.restore(ocp);
                                break;
                            }
                        }
                        if !matched_sub {
                            ts.restore(ncp);
                        }
                    } else {
                        ts.restore(ncp);
                    }
                }
                let duration = parse_trailing_duration(ts).unwrap_or(duration);
                let mut loses_abilities = ts.eat_any_phrase(&[
                    &["and", "has", "no", "abilities"],
                    &["and", "loses", "all", "abilities"],
                    &["and", "loses", "all", "other", "abilities"],
                    &["and", "lose", "all", "other", "abilities"],
                ]);
                if !loses_abilities {
                    let lcp = ts.checkpoint();
                    if ts.eat_comma() && ts.eat_phrase(&["loses", "all", "abilities"]) {
                        loses_abilities = true;
                        let _ = ts.eat_comma();
                    } else {
                        ts.restore(lcp);
                    }
                }
                let duration = if loses_abilities {
                    parse_trailing_duration(ts).unwrap_or(duration)
                } else {
                    duration
                };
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
                    subject.clone(),
                    ObjectMutation::BecomeCreatureTypes {
                        subtypes,
                        add_types,
                        keep_existing_types,
                        base_pt,
                        keywords,
                    },
                    duration.clone(),
                ));
                if let Some(name) = final_name {
                    out.push(apply_continuous(
                        StaticAbility::SetNameStatic {
                            subject: subject.clone(),
                            name,
                        },
                        duration.clone(),
                    ));
                }
                if removed_equipment {
                    out.push(mutate_obj(
                        subject.clone(),
                        ObjectMutation::StateAction(ObjectStateAction::RemoveFromEquipmentType),
                        duration.clone(),
                    ));
                }
                if !removed_types.is_empty() {
                    out.push(apply_continuous(
                        StaticAbility::SubjectRule {
                            subject: subject.clone(),
                            rule: SubjectStaticRule::RemoveTypes(removed_types),
                            condition: None,
                        },
                        duration.clone(),
                    ));
                }
                if !removed_subtypes.is_empty() {
                    out.push(mutate_obj(
                        subject.clone(),
                        ObjectMutation::RemoveSubtypes(removed_subtypes),
                        duration.clone(),
                    ));
                }
                if let Some((power, toughness)) = extra_dyn_pt {
                    out.push(mutate_obj(
                        subject.clone(),
                        ObjectMutation::SetDynamicBasePT {
                            power,
                            toughness,
                            add_types: CardTypeMask::EMPTY,
                            keep_existing_types: true,
                        },
                        duration.clone(),
                    ));
                }
                if loses_abilities {
                    out.push(mutate_obj(
                        subject.clone(),
                        ObjectMutation::RemoveAllAbilities,
                        duration.clone(),
                    ));
                }
                for ab in extra_abilities {
                    out.push(mutate_obj(
                        subject.clone(),
                        ObjectMutation::GrantAbility(Box::new(ab)),
                        duration.clone(),
                    ));
                }
                if let Some(ct) = retained_type {
                    out.push(mutate_obj(
                        subject.clone(),
                        ObjectMutation::RetainTypes(ct),
                        duration.clone(),
                    ));
                }
                if gained_all_creature_types {
                    out.push(apply_continuous(
                        StaticAbility::SubjectRule {
                            subject: subject.clone(),
                            rule: SubjectStaticRule::AllCreatureTypes,
                            condition: None,
                        },
                        duration.clone(),
                    ));
                }
                {
                    let bcp = ts.checkpoint();
                    if ts.eat_phrase(&["and", "can't", "be", "blocked"]) {
                        let bdur = parse_trailing_duration(ts).unwrap_or_else(|| duration.clone());
                        out.push(mutate_obj(
                            subject.clone(),
                            ObjectMutation::ApplyRule(RuleRestrictionKind::CantBeBlocked),
                            bdur,
                        ));
                    } else {
                        ts.restore(bcp);
                    }
                }
                {
                    let gcp = ts.checkpoint();
                    if ts.eat_any_phrase(&[&["and", "gains"], &["and", "gain"]])
                        && let Ok((kws, _)) = try_parse(ts, parse_keyword_list)
                    {
                        let mut extra_q = Vec::new();
                        loop {
                            let qcp = ts.checkpoint();
                            let had_comma = ts.eat_comma();
                            let had_and = ts.eat_word("and");
                            if (had_comma || had_and)
                                && let Some(quoted) = ts.next_quoted()
                                && let Ok(compiled) =
                                    compile_quoted_permanent(ts, quoted.trim_end_matches(','))
                            {
                                extra_q.push(compiled);
                                continue;
                            }
                            ts.restore(qcp);
                            break;
                        }
                        let gdur = parse_trailing_duration(ts).unwrap_or(duration);
                        out.push(mutate_obj(
                            subject.clone(),
                            ObjectMutation::GrantKeywords(kws),
                            gdur.clone(),
                        ));
                        for ab in extra_q {
                            out.push(mutate_obj(
                                subject.clone(),
                                ObjectMutation::GrantAbility(Box::new(ab)),
                                gdur.clone(),
                            ));
                        }
                    } else {
                        ts.restore(gcp);
                    }
                }
                return Ok(out);
            }
        }
        ts.restore(becomes_cp);
    }

    // 5a. `<subj> becomes prepared`
    if ts.eat_any_phrase(&[&["becomes", "prepared"], &["become", "prepared"]]) {
        return Ok(vec![mutate_obj(
            subject,
            ObjectMutation::StateAction(ObjectStateAction::Prepare),
            Duration::Permanent,
        )]);
    }

    // 5b. `<subj> assigns no combat damage this turn`
    if ts.eat_any_phrase(&[
        &["assigns", "no", "combat", "damage"],
        &["assign", "no", "combat", "damage"],
    ]) {
        let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
        return Ok(vec![mutate_obj(
            subject,
            ObjectMutation::StateAction(ObjectStateAction::AssignsNoCombatDamage),
            duration,
        )]);
    }

    // 5c. `<subj> can attack [this turn] as though it/they didn't have defender`
    {
        let acp = ts.checkpoint();
        if ts.eat_phrase(&["can", "attack"]) {
            let _ = ts.eat_phrase(&["this", "turn"]);
            if ts.eat_phrase(&["as", "though"])
                && ts.eat_any_word(&["it", "they"])
                && ts.eat_phrase(&["didn't", "have", "defender"])
            {
                return Ok(vec![apply_continuous(
                    StaticAbility::SubjectRule {
                        subject,
                        rule: SubjectStaticRule::CanAttackWithDefender,
                        condition: None,
                    },
                    Duration::UntilEndOfTurn,
                )]);
            }
        }
        ts.restore(acp);
    }

    // 5c2. `<subj> can block [up to] an additional creature / <N> additional creatures [dur]`
    {
        let bcp = ts.checkpoint();
        if ts.eat_phrase(&["can", "block"]) {
            let _ = ts.eat_phrase(&["up", "to"]);
            let extra = if ts.eat_phrase(&["an", "additional", "creature"]) {
                Some(1u8)
            } else if let Some(n) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
                && ts.eat_any_phrase(&[&["additional", "creatures"], &["additional", "creature"]])
            {
                Some(n)
            } else {
                None
            };
            if let Some(n) = extra {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                return Ok(vec![mutate_obj(
                    subject,
                    ObjectMutation::CanBlockAdditional(n),
                    duration,
                )]);
            }
        }
        ts.restore(bcp);
    }
    // 5c3. `<subj> [this turn | cast by an opponent this way | [cast] this way] cost(s) {M} less/more to cast [for each <expr>] [if <cond>]`
    {
        let ccp = ts.checkpoint();
        let _ = ts.eat_phrase(&["this", "turn"]);
        let cast_by_opp_this_way = ts.eat_any_phrase(&[
            &["cast", "by", "an", "opponent", "this", "way"],
            &["cast", "by", "opponents", "this", "way"],
        ]);
        let cast_this_way = cast_by_opp_this_way
            || ts.eat_any_phrase(&[&["cast", "this", "way"], &["this", "way"]]);
        if ts.eat_any_word(&["cost", "costs"])
            && let Some(delta) = ts.eat_mana_cost()
        {
            let less_opt = if ts.eat_phrase(&["less", "to", "cast"]) {
                Some(true)
            } else if ts.eat_phrase(&["more", "to", "cast"]) {
                Some(false)
            } else {
                None
            };
            if let Some(less) = less_opt {
                let trailing_this_way = ts.eat_phrase(&["this", "way"]);
                let scale = opt(ts, parse_for_each_expr);
                let cond = if ts.eat_word("if") {
                    opt(ts, parse_condition)
                } else {
                    None
                };
                let default_dur = if cast_by_opp_this_way {
                    Duration::ForAsLongAsExiled
                } else {
                    Duration::UntilEndOfTurn
                };
                let duration = parse_trailing_duration(ts).unwrap_or(default_dur);
                let flt_opt = match &subject {
                    SubjectRef::Group(f)
                    | SubjectRef::All(f)
                    | SubjectRef::Each(f)
                    | SubjectRef::Counted { filter: f, .. } => Some((**f).clone()),
                    SubjectRef::Anaphora(AnaphoraRef::TheCopy) => None,
                    _ => Some(crate::v2::ir::ObjectFilter {
                        any_spell: true,
                        ..Default::default()
                    }),
                };
                if let Some(mut flt) = flt_opt {
                    if cast_by_opp_this_way {
                        flt.any_spell = true;
                        flt.controller = Some(crate::ast::ControllerRelation::Opponent);
                    }
                    if cast_this_way || trailing_this_way {
                        flt.any_spell = true;
                        let pred = crate::v2::ir::FilterPredicate::AffectedByPriorAction(
                            crate::v2::ir::PriorActionKind::CastThisWay,
                        );
                        if !flt.predicates.contains(&pred) {
                            flt.predicates.push(pred);
                        }
                    }
                    let is_self_spell = matches!(subject, SubjectRef::SelfObject)
                        && !cast_this_way
                        && !trailing_this_way
                        && !cast_by_opp_this_way;
                    return Ok(vec![apply_continuous(
                        StaticAbility::CostModifier {
                            subject: flt,
                            self_spell: is_self_spell,
                            delta,
                            less,
                            scale,
                            min_mana: None,
                            condition: cond,
                        },
                        duration,
                    )]);
                }
            }
        }
        ts.restore(ccp);
    }

    // 5d. `<subj> attacks [<player>] this turn/combat if able` / `<subj> blocks [<tgt>] this turn if able` / `<subj> must be blocked this turn if able`
    if ts.eat_any_phrase(&[
        &["attacks", "this", "turn", "if", "able"],
        &["attack", "this", "turn", "if", "able"],
        &["attacks", "this", "combat", "if", "able"],
        &["attack", "this", "combat", "if", "able"],
    ]) {
        return Ok(vec![mutate_obj(
            subject,
            ObjectMutation::StateAction(ObjectStateAction::MustAttackEachCombat),
            Duration::UntilEndOfTurn,
        )]);
    }
    {
        let acp = ts.checkpoint();
        if ts.eat_any_word(&["attacks", "attack"])
            && try_parse(ts, parse_subject_ref).is_ok()
            && ts.eat_any_phrase(&[
                &["this", "combat", "if", "able"],
                &["this", "turn", "if", "able"],
            ])
        {
            return Ok(vec![mutate_obj(
                subject,
                ObjectMutation::StateAction(ObjectStateAction::MustAttackEachCombat),
                Duration::UntilEndOfCombat,
            )]);
        }
        ts.restore(acp);
    }
    if ts.eat_phrase(&["can", "block", "any", "number", "of", "creatures"]) {
        let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
        return Ok(vec![apply_continuous(
            StaticAbility::SubjectRule {
                subject,
                rule: SubjectStaticRule::CanBlockAnyNumber,
                condition: None,
            },
            duration,
        )]);
    }
    if ts.eat_phrase(&["must", "be", "blocked", "this", "turn", "if", "able"]) {
        return Ok(vec![apply_continuous(
            StaticAbility::RuleRestriction {
                subject: Some(subject),
                rule: RuleRestrictionKind::MustBeBlocked,
                condition: None,
            },
            Duration::UntilEndOfTurn,
        )]);
    }
    if ts.eat_phrase(&["must", "be", "blocked", "this", "combat", "if", "able"]) {
        return Ok(vec![apply_continuous(
            StaticAbility::RuleRestriction {
                subject: Some(subject),
                rule: RuleRestrictionKind::MustBeBlocked,
                condition: None,
            },
            Duration::UntilEndOfCombat,
        )]);
    }
    {
        let bcp = ts.checkpoint();
        if ts.eat_any_word(&["blocks", "block"]) {
            let blocked_tgt = if ts.peek_phrase(&["this", "turn", "if", "able"])
                || ts.peek_phrase(&["this", "combat", "if", "able"])
            {
                None
            } else {
                let t = opt(ts, parse_subject_ref);
                if t.is_some() {
                    let ocp = ts.checkpoint();
                    if ts.eat_phrase(&["other", "than"])
                        && let Ok(excl) = try_parse(ts, parse_subject_ref)
                        && !matches!(excl, SubjectRef::Player(_))
                    {
                        // consumed trailing `other than ~` qualifier (`Lineprancers`)
                    } else {
                        ts.restore(ocp);
                    }
                    let _ = ts.eat_phrase(&["of", "your", "choice"]);
                }
                t.map(Box::new)
            };
            if ts.eat_any_phrase(&[
                &["this", "turn", "if", "able"],
                &["this", "combat", "if", "able"],
            ]) {
                return Ok(vec![mutate_obj(
                    subject,
                    ObjectMutation::MustBlockThisTurn(blocked_tgt),
                    Duration::UntilEndOfTurn,
                )]);
            }
            if blocked_tgt.is_some()
                && (ts.is_eof() || matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Comma)))
            {
                return Ok(vec![mutate_obj(
                    subject,
                    ObjectMutation::MustBlockThisTurn(blocked_tgt),
                    Duration::UntilEndOfCombat,
                )]);
            }
        }
        ts.restore(bcp);
    }

    // 5c4. `<subj> able to block <tgt> [dur] do(es) so` (`You Look Upon the Tarrasque`)
    {
        let acp = ts.checkpoint();
        if ts.eat_phrase(&["able", "to", "block"])
            && let Ok(blocked) = try_parse(ts, parse_subject_ref)
        {
            let dur = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
            if ts.eat_phrase(&["do", "so"]) || ts.eat_phrase(&["does", "so"]) {
                return Ok(vec![mutate_obj(
                    subject,
                    ObjectMutation::MustBlockThisTurn(Some(Box::new(blocked))),
                    dur,
                )]);
            }
        }
        ts.restore(acp);
    }

    // 6. `<subj> is on the battlefield and in <zone> [dur]` (`Masterful Ninja`)
    {
        let zcp = ts.checkpoint();
        if ts.eat_phrase(&["is", "on", "the", "battlefield", "and", "in"])
            && let Ok(other_zone) = try_parse(ts, crate::v2::filter::parse_zone_ref)
        {
            let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
            return Ok(vec![Effect::SimultaneousZones {
                subject: Box::new(subject),
                zones: vec![
                    crate::v2::ir::ZoneRef {
                        zone: crate::v2::ir::ZoneKind::Battlefield,
                        owner: crate::v2::ir::ZoneOwner::Default,
                    },
                    other_zone,
                ],
                duration,
            }]);
        }
        ts.restore(zcp);
    }

    // 6. `<subj> is [also] goaded [duration]` OR `<subj> is/are [a/an] [<color>] <Subtypes> [in addition to its/their other [colors and] types] [dur]`
    if !matches!(subject, SubjectRef::Player(_))
        || (subject == SubjectRef::Player(PlayerRef::ThatPlayer)
            && ts
                .peek_word()
                .is_some_and(|w| w.eq_ignore_ascii_case("are")))
    {
        let icp = ts.checkpoint();
        if (ts.eat_any_phrase(&[&["is", "a"], &["is", "an"]]) || ts.eat_any_word(&["is", "are"]))
            && !ts
                .peek_word()
                .is_some_and(|w| w.eq_ignore_ascii_case("copy") || w.eq_ignore_ascii_case("goaded"))
        {
            let (add_types, colors, subtypes) = eat_type_color_subtype_run(ts, true, false, false);
            if !subtypes.is_empty() || !add_types.is_empty() || !colors.is_empty() {
                let mut granted_abilities = Vec::new();
                let mut keywords = Vec::new();
                {
                    let wcp = ts.checkpoint();
                    if ts.eat_word("with") {
                        loop {
                            let icp2 = ts.checkpoint();
                            if let Some(q) = ts.next_quoted() {
                                if let Ok(compiled) =
                                    compile_quoted_permanent(ts, q.trim_end_matches(','))
                                {
                                    granted_abilities.push(compiled);
                                } else {
                                    ts.restore(icp2);
                                    break;
                                }
                            } else if let Ok((kws, _)) = try_parse(ts, parse_keyword_list) {
                                keywords.extend(kws);
                            } else {
                                ts.restore(icp2);
                                break;
                            }
                            let sep_cp = ts.checkpoint();
                            let had_comma = ts.eat_comma();
                            let had_and = ts.eat_word("and");
                            if !had_comma && !had_and {
                                ts.restore(sep_cp);
                                break;
                            }
                        }
                        if granted_abilities.is_empty() && keywords.is_empty() {
                            ts.restore(wcp);
                        }
                    }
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
                if subtypes.len() == 1
                    && subtypes[0].eq_ignore_ascii_case("food")
                    && add_types == CardTypeMask::ARTIFACT
                    && !keep_existing_types
                    && granted_abilities.len() == 1
                    && keywords.is_empty()
                {
                    let ab = granted_abilities.remove(0);
                    out.push(mutate_obj(
                        subject,
                        ObjectMutation::BecomeFoodArtifactWithAbility(Box::new(ab)),
                        duration,
                    ));
                    return Ok(out);
                }
                if !subtypes.is_empty() || !add_types.is_empty() {
                    out.push(mutate_obj(
                        subject.clone(),
                        ObjectMutation::BecomeCreatureTypes {
                            subtypes,
                            add_types,
                            keep_existing_types,
                            base_pt: None,
                            keywords,
                        },
                        duration.clone(),
                    ));
                }
                for ab in granted_abilities {
                    out.push(mutate_obj(
                        subject.clone(),
                        ObjectMutation::GrantAbility(Box::new(ab)),
                        duration.clone(),
                    ));
                }
                return Ok(out);
            }
        }
        ts.restore(icp);
    }
    if ts.eat_any_phrase(&[
        &["is", "also", "goaded"],
        &["are", "also", "goaded"],
        &["is", "goaded"],
        &["are", "goaded"],
    ]) {
        let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilYourNextTurn);
        return Ok(vec![mutate_obj(
            subject,
            ObjectMutation::StateAction(ObjectStateAction::Goad),
            duration,
        )]);
    }

    // 7. `<subj> [this turn] can't ... [duration]` (delegated to `subject_combat.rs`)
    {
        let cant_cp = ts.checkpoint();
        let had_this_turn = ts.eat_phrase(&["this", "turn"]);
        if ts.eat_word("can't") {
            return parse_subject_cant(ts, subject);
        }
        if had_this_turn {
            ts.restore(cant_cp);
        }
    }

    // 8. `<subj> doesn't untap during its controller's [next] untap step [for as long as <cond>]`
    {
        let ucp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["doesn't", "untap", "during"],
            &["don't", "untap", "during"],
        ]) && ts.eat_any_phrase(&[
            &["its", "controller's", "next", "untap", "step"],
            &["their", "controller's", "next", "untap", "step"],
            &["their", "controllers'", "next", "untap", "steps"],
            &["that", "player's", "next", "untap", "step"],
            &["your", "next", "untap", "step"],
            &["the", "hydra's", "next", "untap", "step"],
            &["the", "horde's", "next", "untap", "step"],
            &["xenagos's", "next", "untap", "step"],
            &["its", "controller's", "untap", "step"],
            &["their", "controller's", "untap", "step"],
            &["their", "controllers'", "untap", "steps"],
            &["that", "player's", "untap", "step"],
            &["your", "untap", "step"],
        ]) {
            let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilYourNextTurn);
            return Ok(vec![mutate_obj(
                subject,
                ObjectMutation::StateAction(ObjectStateAction::DoesntUntapNextUntap),
                duration,
            )]);
        }
        ts.restore(ucp);
    }

    // 9. `<subj> loses/lose [all abilities [and becomes ...] | [your choice of] <kws>] [duration]`
    {
        let loses_cp = ts.checkpoint();
        if ts.eat_any_word(&["loses", "lose"]) {
            if ts.eat_phrase(&["all", "keyword", "abilities"]) {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
                return Ok(vec![mutate_obj(
                    subject,
                    ObjectMutation::RemoveAllKeywordAbilities,
                    duration,
                )]);
            }
            // `<subj> loses "<quoted>" [and gains "<quoted2>"] [dur]` (`Animate Dead`, `Dance of the Dead`, `Takklemaggot`, `Glittering Lion`, `Glittering Lynx`)
            if let Some(quoted) = ts.next_quoted() {
                let lost_ab = compile_quoted_permanent(ts, quoted)?;
                let mut gained_ab = None;
                {
                    let gcp = ts.checkpoint();
                    if ts.eat_any_phrase(&[&["and", "gains"], &["and", "gain"]])
                        && let Some(q2) = ts.next_quoted()
                    {
                        gained_ab = Some(compile_quoted_permanent(ts, q2)?);
                    } else {
                        ts.restore(gcp);
                    }
                }
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
                let mut out = vec![mutate_obj(
                    subject.clone(),
                    ObjectMutation::LoseQuotedAbility(Box::new(lost_ab)),
                    duration.clone(),
                )];
                if let Some(ab2) = gained_ab {
                    out.push(mutate_obj(
                        subject,
                        ObjectMutation::GrantAbility(Box::new(ab2)),
                        duration,
                    ));
                }
                return Ok(out);
            }
            // `<subj> loses all "bands with other" abilities [dur]` (`Shelkin Brownie`)
            {
                let bcp = ts.checkpoint();
                if ts.eat_word("all")
                    && ts
                        .next_quoted()
                        .is_some_and(|q| q.eq_ignore_ascii_case("bands with other"))
                    && ts.eat_any_word(&["abilities", "ability"])
                {
                    let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                    return Ok(vec![mutate_obj(
                        subject,
                        ObjectMutation::LoseAllBandsWithOther,
                        duration,
                    )]);
                }
                ts.restore(bcp);
            }
            if ts.eat_phrase(&["all", "creature", "types"]) {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                return Ok(vec![mutate_obj(
                    subject,
                    ObjectMutation::BecomeCreatureTypes {
                        subtypes: Vec::new(),
                        add_types: CardTypeMask::EMPTY,
                        keep_existing_types: false,
                        base_pt: None,
                        keywords: Vec::new(),
                    },
                    duration,
                )]);
            }
            if ts.eat_any_phrase(&[&["all", "landwalk", "abilities"], &["all", "landwalk"]]) {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                let kws = [
                    crate::v2::ir::KeywordKind::Plainswalk,
                    crate::v2::ir::KeywordKind::Islandwalk,
                    crate::v2::ir::KeywordKind::Swampwalk,
                    crate::v2::ir::KeywordKind::Mountainwalk,
                    crate::v2::ir::KeywordKind::Forestwalk,
                    crate::v2::ir::KeywordKind::Landwalk,
                ]
                .into_iter()
                .map(|kind| crate::v2::ir::KeywordSpec { kind, param: None })
                .collect();
                return Ok(vec![mutate_obj(
                    subject,
                    ObjectMutation::RemoveKeywords(kws),
                    duration,
                )]);
            }
            if ts.eat_phrase(&["all", "abilities"]) {
                // CR 611.2a: A continuous effect generated by the resolution of a spell or ability
                // with no stated duration lasts indefinitely (`Duration::Permanent`).
                let mut duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
                let mut out = vec![mutate_obj(
                    subject.clone(),
                    ObjectMutation::RemoveAllAbilities,
                    duration.clone(),
                )];
                {
                    let ptcp = ts.checkpoint();
                    if ts.eat_any_phrase(&[
                        &["and", "has", "base", "power", "and", "toughness"],
                        &["and", "have", "base", "power", "and", "toughness"],
                    ]) && let Some((power, toughness)) = ts.next_base_pt()
                    {
                        let pdur = parse_trailing_duration(ts).unwrap_or_else(|| duration.clone());
                        duration = pdur.clone();
                        out.push(mutate_obj(
                            subject.clone(),
                            ObjectMutation::SetDynamicBasePT {
                                power: ValueExpr::Const(power),
                                toughness: ValueExpr::Const(toughness),
                                add_types: CardTypeMask::EMPTY,
                                keep_existing_types: true,
                            },
                            pdur,
                        ));
                    } else {
                        ts.restore(ptcp);
                    }
                }
                {
                    let bcp = ts.checkpoint();
                    if ts.eat_any_phrase(&[&["and", "becomes"], &["and", "become"]]) {
                        let is_choice = ts.eat_any_phrase(&[
                            &["your", "choice", "of"],
                            &["their", "choice", "of"],
                        ]);
                        let _ = ts.eat_any_word(&["a", "an"]);
                        let mut base_pt = ts.next_base_pt();
                        let (add_types, colors, subtypes) =
                            eat_type_color_subtype_run(ts, true, false, true);
                        if base_pt.is_none()
                            && ts.eat_phrase(&["with", "base", "power", "and", "toughness"])
                        {
                            base_pt = ts.next_base_pt();
                        }
                        let keep_existing_types = ts.eat_in_addition_to_other_types();
                        let choice_alt = if is_choice && ts.eat_word("or") {
                            let _ = ts.eat_any_word(&["a", "an"]);
                            let mut bp2 = ts.next_base_pt();
                            let (t2, c2, s2) = eat_type_color_subtype_run(ts, true, false, true);
                            if bp2.is_none()
                                && ts.eat_phrase(&["with", "base", "power", "and", "toughness"])
                            {
                                bp2 = ts.next_base_pt();
                            }
                            if !t2.is_empty() || !s2.is_empty() || !c2.is_empty() || bp2.is_some() {
                                Some((t2, c2, s2, bp2))
                            } else {
                                None
                            }
                        } else {
                            None
                        };
                        if !add_types.is_empty()
                            || !subtypes.is_empty()
                            || !colors.is_empty()
                            || base_pt.is_some()
                        {
                            let bdur =
                                parse_trailing_duration(ts).unwrap_or_else(|| duration.clone());
                            if bdur != duration {
                                duration = bdur.clone();
                                out[0] = mutate_obj(
                                    subject.clone(),
                                    ObjectMutation::RemoveAllAbilities,
                                    duration.clone(),
                                );
                            }
                            if let Some((t2, c2, s2, bp2)) = choice_alt {
                                let mut b1 = Vec::new();
                                if !colors.is_empty() {
                                    b1.push(mutate_obj(
                                        subject.clone(),
                                        ObjectMutation::BecomeColors {
                                            colors,
                                            keep_existing_colors: false,
                                        },
                                        bdur.clone(),
                                    ));
                                }
                                b1.push(mutate_obj(
                                    subject.clone(),
                                    ObjectMutation::BecomeCreatureTypes {
                                        subtypes,
                                        add_types,
                                        keep_existing_types,
                                        base_pt,
                                        keywords: Vec::new(),
                                    },
                                    bdur.clone(),
                                ));
                                let mut b2 = Vec::new();
                                if !c2.is_empty() {
                                    b2.push(mutate_obj(
                                        subject.clone(),
                                        ObjectMutation::BecomeColors {
                                            colors: c2,
                                            keep_existing_colors: false,
                                        },
                                        bdur.clone(),
                                    ));
                                }
                                b2.push(mutate_obj(
                                    subject,
                                    ObjectMutation::BecomeCreatureTypes {
                                        subtypes: s2,
                                        add_types: t2,
                                        keep_existing_types,
                                        base_pt: bp2,
                                        keywords: Vec::new(),
                                    },
                                    bdur,
                                ));
                                out.push(prompt_choice(
                                    PlayerRef::You,
                                    ChoiceKind::ChooseBranch(vec![b1, b2]),
                                ));
                            } else {
                                if !colors.is_empty() {
                                    out.push(mutate_obj(
                                        subject.clone(),
                                        ObjectMutation::BecomeColors {
                                            colors,
                                            keep_existing_colors: false,
                                        },
                                        bdur.clone(),
                                    ));
                                }
                                out.push(mutate_obj(
                                    subject,
                                    ObjectMutation::BecomeCreatureTypes {
                                        subtypes,
                                        add_types,
                                        keep_existing_types,
                                        base_pt,
                                        keywords: Vec::new(),
                                    },
                                    bdur,
                                ));
                            }
                        } else {
                            ts.restore(bcp);
                        }
                    } else {
                        ts.restore(bcp);
                    }
                }
                return Ok(out);
            }
            let _ = ts.eat_phrase(&["your", "choice", "of"]);
            if let Ok((kws, _)) = try_parse(ts, parse_keyword_list) {
                let also_bands_with_other = {
                    let bcp = ts.checkpoint();
                    if ts.eat_phrase(&["and", "all"])
                        && ts
                            .next_quoted()
                            .is_some_and(|q| q.eq_ignore_ascii_case("bands with other"))
                        && ts.eat_any_word(&["abilities", "ability"])
                    {
                        true
                    } else {
                        ts.restore(bcp);
                        false
                    }
                };
                let mut duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                let mut out = vec![mutate_obj(
                    subject.clone(),
                    ObjectMutation::RemoveKeywords(kws),
                    duration.clone(),
                )];
                if also_bands_with_other {
                    out.push(mutate_obj(
                        subject.clone(),
                        ObjectMutation::LoseAllBandsWithOther,
                        duration.clone(),
                    ));
                }
                let gcp = ts.checkpoint();
                if ts.eat_any_phrase(&[
                    &["and", "can't", "have", "or", "gain"],
                    &["and", "can't", "have"],
                ]) && let Ok((ckws, _)) = try_parse(ts, parse_keyword_list)
                {
                    let cdur = parse_trailing_duration(ts).unwrap_or_else(|| duration.clone());
                    out.push(apply_continuous(
                        StaticAbility::SubjectRule {
                            subject: subject.clone(),
                            rule: SubjectStaticRule::CantHaveOrGainKeywords(ckws),
                            condition: None,
                        },
                        cdur,
                    ));
                } else if ts.eat_any_phrase(&[&["and", "gains"], &["and", "gain"]])
                    && let Ok((gkws, _)) = try_parse(ts, parse_keyword_list)
                {
                    let gdur = parse_trailing_duration(ts).unwrap_or_else(|| duration.clone());
                    if gdur != duration {
                        duration = gdur.clone();
                        if let Effect::MutateObject { duration: d, .. } = &mut out[0] {
                            *d = duration.clone();
                        }
                    }
                    out.push(mutate_obj(
                        subject,
                        ObjectMutation::GrantKeywords(gkws),
                        gdur,
                    ));
                } else {
                    ts.restore(gcp);
                }
                return Ok(out);
            }
        }
        ts.restore(loses_cp);
    }

    // 9b. `<subj> enter(s) as (a copy|copies) of <src>`, `<subj> adapt(s) as though ...`, `<subj> (isn't|aren't) destroyed`
    {
        let ecp = ts.checkpoint();
        if ts.eat_any_word(&["enter", "enters"])
            && ts.eat_any_phrase(&[&["as", "a", "copy", "of"], &["as", "copies", "of"]])
            && let Ok(source) = try_parse(ts, parse_subject_ref)
        {
            let exceptions = crate::v2::clause::tokens::parse_copy_exceptions(ts);
            let duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
            return Ok(vec![mutate_obj(
                subject,
                ObjectMutation::BecomeCopy {
                    source: Box::new(source),
                    exceptions,
                },
                duration,
            )]);
        }
        ts.restore(ecp);
        if ts.eat_any_word(&["adapt", "adapts"])
            && ts.eat_phrase(&["as", "though", "it", "had", "no"])
            && let Ok(ck) = try_parse(ts, crate::v2::filter::parse_counter_kind)
            && ck == crate::v2::ir::CounterKind::PlusOnePlusOne
            && ts.eat_any_word(&["counters", "counter"])
            && ts.eat_phrase(&["on", "it"])
        {
            return Ok(vec![mutate_obj(
                subject,
                ObjectMutation::StateAction(ObjectStateAction::AdaptIgnoringCounters),
                Duration::Instant,
            )]);
        }
        ts.restore(ecp);
        if ts.eat_any_phrase(&[&["isn't", "destroyed"], &["aren't", "destroyed"]]) {
            return Ok(vec![mutate_obj(
                subject,
                ObjectMutation::StateAction(ObjectStateAction::PreventDestruction),
                Duration::Instant,
            )]);
        }
        ts.restore(ecp);
    }

    // 10. `<subj> phases out [until ...]` / `<subj> phases in` / `<subj> fights <tgt>` / `<subj> fight each other` / `<subj> explores` / `<subj> connives`
    if ts.eat_any_phrase(&[&["phases", "out"], &["phase", "out"]]) {
        let duration = parse_trailing_duration(ts).unwrap_or(Duration::Instant);
        let mutation = if duration == Duration::Instant {
            ObjectMutation::StateAction(ObjectStateAction::PhaseOut)
        } else {
            ObjectMutation::PhaseOutUntil(duration.clone())
        };
        return Ok(vec![mutate_obj(subject, mutation, duration)]);
    }
    if ts.eat_any_phrase(&[&["phases", "in"], &["phase", "in"]]) {
        return Ok(vec![mutate_obj(
            subject,
            ObjectMutation::StateAction(ObjectStateAction::PhaseIn),
            Duration::Instant,
        )]);
    }
    if ts.eat_any_word(&["fights", "fight"]) {
        let target = if ts.eat_phrase(&["each", "other"]) {
            SubjectRef::Anaphora(AnaphoraRef::Them)
        } else {
            parse_subject_ref(ts)?
        };
        return Ok(vec![mutate_obj(
            subject,
            ObjectMutation::Fight(Box::new(target)),
            Duration::Instant,
        )]);
    }
    if ts.eat_any_word(&["endures", "endure"]) {
        let amount = parse_value_expr(ts)?;
        return Ok(vec![mutate_obj(
            subject,
            ObjectMutation::KeywordAction {
                kind: ObjectKeywordAction::Endure,
                amount,
            },
            Duration::Instant,
        )]);
    }
    if ts.eat_any_word(&["explores", "explore"]) {
        let _ = ts.eat_word("again");
        let ecp = ts.checkpoint();
        let amount = if let Ok(times) = try_parse(ts, parse_value_expr)
            && ts.eat_word("times")
        {
            times
        } else {
            ts.restore(ecp);
            ValueExpr::Const(1)
        };
        return Ok(vec![mutate_obj(
            subject,
            ObjectMutation::KeywordAction {
                kind: ObjectKeywordAction::Explore,
                amount,
            },
            Duration::Instant,
        )]);
    }
    if ts.eat_any_word(&["connives", "connive"]) {
        let amount = opt(ts, parse_value_expr).unwrap_or(ValueExpr::Const(1));
        if !matches!(subject, SubjectRef::Player(_)) {
            return Ok(vec![mutate_obj(
                subject,
                ObjectMutation::Connive(amount),
                Duration::Instant,
            )]);
        }
        return Ok(vec![mutate_player(
            PlayerRef::You,
            PlayerMutation::ScaledAction {
                kind: ScaledPlayerAction::Connive,
                amount,
            },
            Duration::Instant,
        )]);
    }

    if ts.eat_any_word(&["targets", "target"]) {
        let new_tgt = if ts.eat_phrase(&["the", "chosen", "player", "or", "permanent"]) {
            SubjectRef::Compound(vec![
                SubjectRef::Player(PlayerRef::ChosenPlayer),
                SubjectRef::Anaphora(AnaphoraRef::ChosenObject),
            ])
        } else {
            parse_subject_ref(ts)?
        };
        return Ok(vec![mutate_obj(
            subject,
            ObjectMutation::RetargetTo(Box::new(new_tgt)),
            Duration::Instant,
        )]);
    }

    super::subject_combat::parse_extra_subject_predicates(ts, subject)
}

fn append_trailing_subject_riders(
    ts: &mut TokenStream<'_>,
    subject: &SubjectRef,
    duration: &Duration,
    out: &mut Vec<Effect>,
) {
    {
        let acp = ts.checkpoint();
        if ts.eat_phrase(&["and", "can", "attack"]) {
            let _ = ts.eat_phrase(&["this", "turn"]);
            if ts.eat_phrase(&["as", "though"])
                && ts.eat_any_word(&["it", "they"])
                && ts.eat_phrase(&["didn't", "have", "defender"])
            {
                out.push(apply_continuous(
                    StaticAbility::SubjectRule {
                        subject: subject.clone(),
                        rule: SubjectStaticRule::CanAttackWithDefender,
                        condition: None,
                    },
                    Duration::UntilEndOfTurn,
                ));
            } else {
                ts.restore(acp);
            }
        } else {
            ts.restore(acp);
        }
    }
    if ts.eat_any_phrase(&[
        &["and", "doesn't", "untap", "during"],
        &["and", "don't", "untap", "during"],
    ]) && ts.eat_any_phrase(DONT_UNTAP_STEPS)
    {
        out.push(mutate_obj(
            subject.clone(),
            ObjectMutation::StateAction(ObjectStateAction::DoesntUntapNextUntap),
            Duration::UntilYourNextTurn,
        ));
    }
    if ts.eat_phrase(&["and", "must", "be", "blocked", "this", "turn", "if", "able"]) {
        out.push(apply_continuous(
            StaticAbility::RuleRestriction {
                subject: Some(subject.clone()),
                rule: RuleRestrictionKind::MustBeBlocked,
                condition: None,
            },
            Duration::UntilEndOfTurn,
        ));
    }
    let gcp = ts.checkpoint();
    if ts.eat_any_phrase(&[&["and", "gains"], &["and", "gain"]])
        && let Ok((kws, _)) = try_parse(ts, parse_keyword_list)
    {
        let mut extra_q = Vec::new();
        loop {
            let qcp = ts.checkpoint();
            let had_comma = ts.eat_comma();
            let had_and = ts.eat_word("and");
            if (had_comma || had_and)
                && let Some(quoted) = ts.next_quoted()
                && let Ok(compiled) = compile_quoted_permanent(ts, quoted.trim_end_matches(','))
            {
                extra_q.push(compiled);
                continue;
            }
            ts.restore(qcp);
            break;
        }
        let gdur = parse_trailing_duration(ts).unwrap_or_else(|| duration.clone());
        out.push(mutate_obj(
            subject.clone(),
            ObjectMutation::GrantKeywords(kws),
            gdur.clone(),
        ));
        for ab in extra_q {
            out.push(mutate_obj(
                subject.clone(),
                ObjectMutation::GrantAbility(Box::new(ab)),
                gdur.clone(),
            ));
        }
    } else {
        ts.restore(gcp);
    }
    let bcp = ts.checkpoint();
    if ts.eat_any_phrase(&[&["and", "becomes"], &["and", "become"]]) {
        let _ = ts.eat_any_word(&["a", "an"]);
        let (add_types, _, subtypes) = eat_type_color_subtype_run(ts, false, false, false);
        if !add_types.is_empty() || !subtypes.is_empty() {
            let keep_existing_types = ts.eat_in_addition_to_other_types();
            let bdur = parse_trailing_duration(ts).unwrap_or_else(|| duration.clone());
            let cond_opt = {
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
            let become_eff = mutate_obj(
                subject.clone(),
                ObjectMutation::BecomeCreatureTypes {
                    subtypes,
                    add_types,
                    keep_existing_types,
                    base_pt: None,
                    keywords: Vec::new(),
                },
                bdur,
            );
            out.push(match cond_opt {
                Some(condition) => Effect::BranchCondition {
                    condition,
                    then_body: vec![become_eff],
                    else_body: Vec::new(),
                },
                None => become_eff,
            });
        } else {
            ts.restore(bcp);
        }
    } else {
        ts.restore(bcp);
    }
    let dcp = ts.checkpoint();
    if ts.eat_phrase(&["and", "deals"])
        && let Ok(dmg) = try_parse(ts, parse_value_expr)
        && ts.eat_phrase(&["damage", "to"])
        && let Ok(tgt) = try_parse(ts, parse_subject_ref)
    {
        out.push(Effect::DealDamage {
            source: subject.clone(),
            target: tgt,
            amount: dmg,
            divided_by: None,
        });
    } else {
        ts.restore(dcp);
    }
}
