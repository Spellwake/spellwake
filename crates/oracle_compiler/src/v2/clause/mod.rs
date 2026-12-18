//! Compositional top-down effect-sentence and verb-frame clause parser for `v2`.
//!
//! Modular layout:
//! - `mod.rs`: sentence-level dispatch (BindX, VillainousChoice, Conditionals, DelayedTrigger,
//!   ScopedDuration, ForEach, Restrictions) and clause sequencing with player-actor propagation.
//! - `player_verbs.rs`: player-initiated verb frames, mana additions, damage prevention, keyword actions.
//! - `subject_verbs.rs`: object/subject-initiated verb frames and trailing duration parsing.
//! - `tokens.rs`: predefined, creature, and copy-token creation parser.

mod exotic_patterns;
pub(crate) mod player_actions;
mod player_verbs;
mod player_verbs_ext;
mod restrictions;
mod sentence_ext;
mod subject_combat;
mod subject_verbs;
pub(crate) mod tokens;
mod zone_ext;
mod zone_verbs;

use crate::ast::CardTypeMask;
use crate::v2::clause::player_verbs::parse_player_verb_frame;
use crate::v2::clause::restrictions::{
    parse_activation_restrictions, parse_additional_combat, parse_temporary_static_clause,
};
use crate::v2::clause::subject_verbs::parse_subject_verb_frame;
use crate::v2::condition::parse_condition;
use crate::v2::cost::parse_cost_atom;
use crate::v2::filter::{parse_object_filter, parse_player_ref, parse_subject_ref, parse_zone_ref};
use crate::v2::ir::{
    ActivationRestriction, ChoiceKind, Cost, DelayedTriggerKind, Duration, Effect, ForEachDomain,
    LevelMarker, ManaRuleKind, ManaSpendRule, ObjectFilter, ObjectMutation, ParseError, ParseStage,
    PlayerActionKind, PlayerMutation, PlayerRef, RuleRestrictionKind, StaticAbility, SubjectRef,
    SubjectStaticRule, ValueExpr, VarName, ZoneDest, ZoneKind, ZoneOpKind,
};
use crate::v2::ir::{PlayerTargetCount, PlayerTargetFilter, PlayerTargetScope};
use crate::v2::lexer::{Token, TokenKind, tokenize};
use crate::v2::parser::{PResult, TokenStream, opt, try_parse};
use crate::v2::replacement::parse_replacement;
use crate::v2::static_ability::parse_static_ability;
use crate::v2::trigger::{parse_step_with_owner, parse_trigger_header};
use crate::v2::value::parse_value_expr;
use crate::vocab::{Vocabulary, lookup_color};

pub(super) use restrictions::{
    all_zone_cards_subject, apply_continuous, apply_replacement, compile_quoted_face,
    compile_quoted_permanent, counted_zone_op, eat_in_addition_to_other_types_any, eat_rounding,
    eat_type_color_subtype_run, exact_count, exile_zone_op, move_zone_op, mutate_obj,
    mutate_player, parse_from_zone_list, player_action, prompt_choice, shuffled_zone_dest,
    simple_zone_dest, simple_zone_op, zone_cards_subject,
};

const SENTENCE_STARTERS: &[&str] = &[
    "It's",
    "They're",
    "It",
    "They",
    "Its",
    "Their",
    "Your",
    "That",
    "Those",
    "Activate",
    "Do",
    "This",
    "Exile",
    "Sacrifice",
    "Return",
    "Draw",
    "Put",
    "You",
    "Each",
    "If",
    "When",
    "Whenever",
    "At",
    "Until",
    "Then",
    "Otherwise",
    "The",
    "Cast",
    "Empower",
    "Creatures",
    "Permanents",
    "Players",
    "Opponents",
    "Search",
    "Only",
    "Create",
    "Choose",
    "Discard",
    "Tap",
    "Untap",
    "Destroy",
    "Target",
    "All",
    "For",
    "Gain",
    "Add",
    "Reveal",
    "Shuffle",
    "Look",
    "Scry",
    "Surveil",
    "Mill",
    "Copy",
    "Remove",
    "Move",
    "Prevent",
    "Flip",
    "Roll",
    "Repeat",
    "End",
    "Any",
    "An",
    "A",
];

/// If `slice` is a standalone type-retention follow-up sentence (e.g. `"It's still a land."`
/// or `"They're still lands."`) and `prev_sentence_effects` contains a `BecomeCreatureTypes` or
/// `SetDynamicBasePT` mutation, merge it onto the prior mutation by setting
/// `keep_existing_types = true` instead of emitting a separate `Duration::Permanent` mutation.
pub(crate) fn try_merge_still_type_sentence(
    prev_sentence_effects: &mut [Effect],
    slice: &[Token<'_>],
    source: &str,
    vocab: &Vocabulary,
) -> bool {
    if prev_sentence_effects.is_empty() {
        return false;
    }
    if is_still_type_retention_sentence(slice, source, vocab)
        && mark_keep_existing_types(prev_sentence_effects)
    {
        return true;
    }
    try_merge_gain_that_ability_sentence(prev_sentence_effects, slice, source, vocab)
        || try_merge_round_up_each_time_sentence(prev_sentence_effects, slice, source, vocab)
}

fn is_still_type_retention_sentence(slice: &[Token<'_>], source: &str, vocab: &Vocabulary) -> bool {
    let end_trim = if matches!(slice.last().map(|t| &t.kind), Some(TokenKind::Period)) {
        slice.len() - 1
    } else {
        slice.len()
    };
    let mut ts = TokenStream::new(source, &slice[..end_trim], vocab, ParseStage::Effect);
    if !ts.eat_any_word(&["it's", "they're"]) || !ts.eat_word("still") {
        return false;
    }
    let mut matched = false;
    loop {
        let item_cp = ts.checkpoint();
        if matched {
            let _ = ts.eat_comma();
            let _ = ts.eat_word("and");
        }
        let _ = ts.eat_any_word(&["a", "an"]);
        let Some(w) = ts.peek_word() else {
            ts.restore(item_cp);
            break;
        };
        let low = w.to_ascii_lowercase();
        if crate::vocab::lookup_card_type(&low).is_some()
            || crate::vocab::lookup_supertype(&low).is_some()
            || vocab.lookup_subtype(&low).is_some()
        {
            ts.next_word();
            matched = true;
            continue;
        }
        ts.restore(item_cp);
        break;
    }
    matched && ts.is_eof()
}

fn mark_keep_existing_types(effects: &mut [Effect]) -> bool {
    let mut updated = false;
    for eff in effects.iter_mut() {
        match eff {
            Effect::MutateObject {
                mutation:
                    ObjectMutation::BecomeCreatureTypes {
                        keep_existing_types,
                        ..
                    }
                    | ObjectMutation::SetDynamicBasePT {
                        keep_existing_types,
                        ..
                    },
                ..
            } => {
                *keep_existing_types = true;
                updated = true;
            }
            Effect::ScopedDuration { body, .. }
            | Effect::Optional { body, .. }
            | Effect::ForEach { body, .. }
            | Effect::BindVariable { body, .. }
            | Effect::DelayedTrigger { body, .. }
            | Effect::IfPrevious { body, .. }
            | Effect::ReflexiveTrigger(body)
            | Effect::ReplacePrevious(body)
            | Effect::StartingWith { body, .. } => {
                updated |= mark_keep_existing_types(body);
            }
            Effect::BranchCondition {
                then_body,
                else_body,
                ..
            } => {
                updated |= mark_keep_existing_types(then_body);
                updated |= mark_keep_existing_types(else_body);
            }
            _ => {}
        }
    }
    updated
}

fn try_merge_gain_that_ability_sentence(
    prev_sentence_effects: &mut [Effect],
    slice: &[Token<'_>],
    source: &str,
    vocab: &Vocabulary,
) -> bool {
    if prev_sentence_effects.is_empty() {
        return false;
    }
    let end_trim = if matches!(slice.last().map(|t| &t.kind), Some(TokenKind::Period)) {
        slice.len() - 1
    } else {
        slice.len()
    };
    let mut ts = TokenStream::new(source, &slice[..end_trim], vocab, ParseStage::Effect);
    let Ok(subject) = try_parse(&mut ts, parse_subject_ref) else {
        return false;
    };
    if !ts.eat_any_word(&["gains", "gain"]) || !ts.eat_phrase(&["that", "ability"]) {
        return false;
    }
    let duration = crate::v2::clause::subject_verbs::parse_trailing_duration(&mut ts)
        .unwrap_or(Duration::UntilEndOfTurn);
    if !ts.is_eof() {
        return false;
    }
    update_choose_keyword_and_grant(prev_sentence_effects, &subject, &duration)
}

fn update_choose_keyword_and_grant(
    effects: &mut [Effect],
    new_subject: &SubjectRef,
    new_duration: &Duration,
) -> bool {
    let mut updated = false;
    for eff in effects.iter_mut() {
        match eff {
            Effect::PromptChoice {
                kind:
                    ChoiceKind::ChooseKeywordAndGrant {
                        subject, duration, ..
                    },
                ..
            } => {
                *subject = new_subject.clone();
                *duration = new_duration.clone();
                updated = true;
            }
            Effect::ScopedDuration { body, .. }
            | Effect::Optional { body, .. }
            | Effect::ForEach { body, .. }
            | Effect::BindVariable { body, .. }
            | Effect::DelayedTrigger { body, .. }
            | Effect::IfPrevious { body, .. }
            | Effect::ReflexiveTrigger(body)
            | Effect::ReplacePrevious(body)
            | Effect::StartingWith { body, .. } => {
                updated |= update_choose_keyword_and_grant(body, new_subject, new_duration);
            }
            Effect::BranchCondition {
                then_body,
                else_body,
                ..
            } => {
                updated |= update_choose_keyword_and_grant(then_body, new_subject, new_duration);
                updated |= update_choose_keyword_and_grant(else_body, new_subject, new_duration);
            }
            _ => {}
        }
    }
    updated
}

fn json_references_var_x(val: &serde_json::Value) -> bool {
    match val {
        serde_json::Value::String(s) => s == "VariableX",
        serde_json::Value::Array(items) => items.iter().any(json_references_var_x),
        serde_json::Value::Object(map) => {
            if map.len() == 1
                && map
                    .get("Var")
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|v| v == "X")
            {
                return true;
            }
            map.values().any(json_references_var_x)
        }
        _ => false,
    }
}

fn effects_reference_var_x(effects: &[Effect]) -> bool {
    serde_json::to_value(effects)
        .map(|v| json_references_var_x(&v))
        .unwrap_or(false)
}

fn parse_standalone_x_is_slice(
    slice: &[Token<'_>],
    source: &str,
    vocab: &Vocabulary,
) -> Option<ValueExpr> {
    let end_trim = if matches!(slice.last().map(|t| &t.kind), Some(TokenKind::Period)) {
        slice.len() - 1
    } else {
        slice.len()
    };
    let mut ts = TokenStream::new(source, &slice[..end_trim], vocab, ParseStage::Effect);
    if !ts.eat_phrase(&["x", "is"]) {
        return None;
    }
    let _ = ts.eat_phrase(&["equal", "to"]);
    let expr = parse_value_expr(&mut ts).ok()?;
    ts.is_eof().then_some(expr)
}

fn try_merge_standalone_x_is_sentence(
    out: &mut Vec<Effect>,
    prev_sentence_start: usize,
    slice: &[Token<'_>],
    source: &str,
    vocab: &Vocabulary,
) -> bool {
    let Some(expr) = parse_standalone_x_is_slice(slice, source, vocab) else {
        return false;
    };
    // Bind `X` around the preceding sentence if it references `X`, or around the earlier
    // ability body if an earlier sentence referenced `X`.
    if prev_sentence_start < out.len() && effects_reference_var_x(&out[prev_sentence_start..]) {
        let body = out.split_off(prev_sentence_start);
        out.push(Effect::BindVariable {
            var: VarName::X,
            expr,
            body,
        });
        return true;
    }
    if !out.is_empty() && effects_reference_var_x(out) {
        let body = std::mem::take(out);
        out.push(Effect::BindVariable {
            var: VarName::X,
            expr,
            body,
        });
        return true;
    }
    false
}

fn is_choose_friend_or_foe_header(slice: &[Token<'_>], source: &str, vocab: &Vocabulary) -> bool {
    let end_trim = if matches!(slice.last().map(|t| &t.kind), Some(TokenKind::Period)) {
        slice.len() - 1
    } else {
        slice.len()
    };
    let mut ts = TokenStream::new(source, &slice[..end_trim], vocab, ParseStage::Effect);
    ts.eat_phrase(&["for", "each", "player"])
        && ts.eat_comma()
        && ts.eat_phrase(&["choose", "friend", "or", "foe"])
        && ts.is_eof()
}

fn try_parse_each_friend_or_foe_sentence(
    slice: &[Token<'_>],
    source: &str,
    vocab: &Vocabulary,
    role: &str,
) -> Option<Vec<Effect>> {
    let end_trim = if matches!(slice.last().map(|t| &t.kind), Some(TokenKind::Period)) {
        slice.len() - 1
    } else {
        slice.len()
    };
    if end_trim <= 2 {
        return None;
    }
    let role_pos = (0..end_trim.saturating_sub(1)).find(|&i| {
        matches!(slice[i].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("each"))
            && matches!(slice[i + 1].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case(role))
    })?;
    let mut synth = Vec::with_capacity(end_trim);
    synth.extend_from_slice(&slice[..role_pos]);
    synth.push(Token {
        kind: TokenKind::Word(if role_pos == 0 { "That" } else { "that" }),
        span: slice[role_pos].span,
    });
    synth.push(Token {
        kind: TokenKind::Word("player"),
        span: slice[role_pos + 1].span,
    });
    synth.extend_from_slice(&slice[role_pos + 2..end_trim]);
    let mut ts = TokenStream::new(source, &synth, vocab, ParseStage::Effect);
    let effs = parse_effect_sentence(&mut ts).ok()?;
    (ts.is_eof() && !effs.is_empty()).then_some(effs)
}

fn effects_contain_copy_for_each_other(effects: &[Effect]) -> bool {
    effects.iter().any(|e| match e {
        Effect::CopyForEachOther { .. } => true,
        Effect::Optional { body, .. }
        | Effect::ScopedDuration { body, .. }
        | Effect::ForEach { body, .. }
        | Effect::BindVariable { body, .. }
        | Effect::DelayedTrigger { body, .. }
        | Effect::IfPrevious { body, .. }
        | Effect::ReflexiveTrigger(body)
        | Effect::ReplacePrevious(body)
        | Effect::StartingWith { body, .. } => effects_contain_copy_for_each_other(body),
        Effect::BranchCondition {
            then_body,
            else_body,
            ..
        } => {
            effects_contain_copy_for_each_other(then_body)
                || effects_contain_copy_for_each_other(else_body)
        }
        _ => false,
    })
}

fn try_merge_copy_for_each_other_followup(
    prev: &[Effect],
    slice: &[Token<'_>],
    source: &str,
    vocab: &Vocabulary,
) -> bool {
    if !effects_contain_copy_for_each_other(prev) {
        return false;
    }
    let end_trim = if matches!(slice.last().map(|t| &t.kind), Some(TokenKind::Period)) {
        slice.len() - 1
    } else {
        slice.len()
    };
    let mut ts = TokenStream::new(source, &slice[..end_trim], vocab, ParseStage::Effect);
    if !ts.eat_phrase(&["each", "copy", "targets", "a", "different", "one", "of"]) {
        return false;
    }
    let _ = ts.eat_word("those");
    if ts.eat_any_phrase(&[
        &["permanents", "or", "players"],
        &["permanents", "and", "players"],
        &["creatures", "or", "players"],
        &["creatures", "and", "players"],
        &["creatures", "or", "planeswalkers"],
        &["creatures", "and", "planeswalkers"],
        &["targets"],
        &["players"],
        &["them"],
    ]) {
        return ts.is_eof();
    }
    if let Ok(flt) = try_parse(&mut ts, parse_object_filter)
        && !flt.is_empty()
    {
        let _ = ts.eat_any_phrase(&[&["or", "players"], &["and", "players"]]);
        return ts.is_eof();
    }
    false
}

fn effects_contain_vote_or_secret(effects: &[Effect]) -> bool {
    effects.iter().any(|e| match e {
        Effect::Vote { .. } | Effect::SecretlyChoose { .. } => true,
        Effect::StartingWith { body, .. }
        | Effect::Optional { body, .. }
        | Effect::ForEach { body, .. } => effects_contain_vote_or_secret(body),
        _ => false,
    })
}

fn try_merge_reveal_votes_or_choices_followup(
    prev: &[Effect],
    slice: &[Token<'_>],
    source: &str,
    vocab: &Vocabulary,
) -> bool {
    if !effects_contain_vote_or_secret(prev) {
        return false;
    }
    let end_trim = if matches!(slice.last().map(|t| &t.kind), Some(TokenKind::Period)) {
        slice.len() - 1
    } else {
        slice.len()
    };
    let mut ts = TokenStream::new(source, &slice[..end_trim], vocab, ParseStage::Effect);
    let _ = ts.eat_word("then");
    let matched = ts.eat_any_phrase(&[
        &["those", "votes", "are", "revealed"],
        &["reveal", "those", "votes"],
        &["those", "choices", "are", "revealed"],
        &["reveal", "those", "choices"],
    ]);
    matched && ts.is_eof()
}

/// Parse a `For each <domain>` header prefix into its typed [`ForEachDomain`].
pub(crate) fn parse_for_each_prefix_str(raw: &str, vocab: &Vocabulary) -> Option<ForEachDomain> {
    let probe = format!("{}, proliferate", raw.trim().trim_end_matches(','));
    let toks = tokenize(&probe).ok()?;
    let mut ts = TokenStream::new(&probe, &toks, vocab, ParseStage::Effect);
    let effs = parse_effect_sentence(&mut ts).ok()?;
    if !ts.is_eof() {
        return None;
    }
    match effs.as_slice() {
        [Effect::ForEach { over, .. }] => Some(over.clone()),
        _ => None,
    }
}

fn mark_rounding_in_value(val: &mut crate::v2::ir::ValueExpr, target: crate::ast::Rounding) {
    use crate::v2::ir::ValueExpr;
    match val {
        ValueExpr::Div { expr, rounding, .. } => {
            *rounding = target;
            mark_rounding_in_value(expr, target);
        }
        ValueExpr::Add(a, b)
        | ValueExpr::Sub(a, b)
        | ValueExpr::Mul(a, b)
        | ValueExpr::DifferenceBetween(a, b) => {
            mark_rounding_in_value(a, target);
            mark_rounding_in_value(b, target);
        }
        _ => {}
    }
}

fn mark_rounding_in_effects(effects: &mut [Effect], target: crate::ast::Rounding) {
    for eff in effects.iter_mut() {
        match eff {
            Effect::AdjustLife { amount, .. } | Effect::DealDamage { amount, .. } => {
                mark_rounding_in_value(amount, target);
            }
            Effect::CreateToken { count, .. } => {
                mark_rounding_in_value(count, target);
            }
            Effect::ZoneOp { count, subject, .. } => {
                if let Some(cs) = count {
                    mark_rounding_in_value(&mut cs.count, target);
                }
                if let SubjectRef::Counted { count: cs, .. } = subject {
                    mark_rounding_in_value(&mut cs.count, target);
                }
            }
            Effect::MutateObject { mutation, .. } => match mutation {
                ObjectMutation::ModifyPT {
                    scale: Some(scale), ..
                } => {
                    mark_rounding_in_value(scale, target);
                }
                ObjectMutation::SetDynamicBasePT {
                    power, toughness, ..
                } => {
                    mark_rounding_in_value(power, target);
                    mark_rounding_in_value(toughness, target);
                }
                ObjectMutation::PutCounters { count, .. }
                | ObjectMutation::PutUpToCounters { count, .. }
                | ObjectMutation::DistributeCounters { count, .. } => {
                    mark_rounding_in_value(count, target);
                }
                ObjectMutation::RemoveCounters {
                    count: Some(count), ..
                }
                | ObjectMutation::MoveCounters {
                    count: Some(count), ..
                } => {
                    mark_rounding_in_value(count, target);
                }
                _ => {}
            },
            Effect::ScopedDuration { body, .. }
            | Effect::Optional { body, .. }
            | Effect::ForEach { body, .. }
            | Effect::BindVariable { body, .. }
            | Effect::DelayedTrigger { body, .. }
            | Effect::IfPrevious { body, .. }
            | Effect::ReflexiveTrigger(body)
            | Effect::ReplacePrevious(body)
            | Effect::StartingWith { body, .. }
            | Effect::Unless { body, .. } => {
                mark_rounding_in_effects(body, target);
            }
            Effect::BranchCondition {
                then_body,
                else_body,
                ..
            } => {
                mark_rounding_in_effects(then_body, target);
                mark_rounding_in_effects(else_body, target);
            }
            _ => {}
        }
    }
}

fn try_merge_round_up_each_time_sentence(
    prev_sentence_effects: &mut [Effect],
    slice: &[Token<'_>],
    source: &str,
    vocab: &Vocabulary,
) -> bool {
    if prev_sentence_effects.is_empty() {
        return false;
    }
    let end_trim = if matches!(slice.last().map(|t| &t.kind), Some(TokenKind::Period)) {
        slice.len() - 1
    } else {
        slice.len()
    };
    let mut ts = TokenStream::new(source, &slice[..end_trim], vocab, ParseStage::Effect);
    if ts.eat_phrase(&["round", "up", "each", "time"]) && ts.is_eof() {
        mark_rounding_in_effects(prev_sentence_effects, crate::ast::Rounding::Up);
        return true;
    }
    if ts.eat_phrase(&["round", "down", "each", "time"]) && ts.is_eof() {
        mark_rounding_in_effects(prev_sentence_effects, crate::ast::Rounding::Down);
        return true;
    }
    false
}

/// Lossless expansion for follow-up sentences of the form:
/// `[Then] repeat this process for <flt> with mana values <N1>[, <N2>]* and <Nk>.`
/// (e.g. `Firemind's Foresight`). Clones the preceding sentence's effect sequence once per
/// listed mana value, replacing only the `ManaValue == _` bound on matching zone operations.
fn try_expand_repeat_process_for_mana_values(
    out: &mut Vec<Effect>,
    prev_sentence_start: usize,
    slice: &[Token<'_>],
    source: &str,
    vocab: &Vocabulary,
) -> bool {
    let prev = &out[prev_sentence_start..];
    if prev.is_empty() {
        return false;
    }
    let end_trim = if matches!(slice.last().map(|t| &t.kind), Some(TokenKind::Period)) {
        slice.len() - 1
    } else {
        slice.len()
    };
    let mut ts = TokenStream::new(source, &slice[..end_trim], vocab, ParseStage::Effect);
    if ts.eat_word("then") {
        let _ = ts.eat_comma();
    }
    if !ts.eat_phrase(&["repeat", "this", "process", "for"]) {
        return false;
    }
    let Some(wmv_idx) = find_phrase_index(ts.tokens, ts.pos, &["with", "mana", "values"]) else {
        return false;
    };
    if wmv_idx <= ts.pos {
        return false;
    }
    let mut flt_ts = ts.sub_stream(&ts.tokens[ts.pos..wmv_idx], ParseStage::Effect);
    let Ok(base_flt) = try_parse(&mut flt_ts, parse_object_filter) else {
        return false;
    };
    if !flt_ts.is_eof() {
        return false;
    }
    ts.commit_substream_eof(wmv_idx + 3, &flt_ts);
    let mut values = Vec::new();
    loop {
        if !values.is_empty() {
            let sep_cp = ts.checkpoint();
            let had_comma = ts.eat_comma();
            let had_and = ts.eat_word("and");
            if !had_comma && !had_and {
                ts.restore(sep_cp);
                break;
            }
        }
        let Some(n) = ts.next_number(false) else {
            return false;
        };
        values.push(n);
        if ts.is_eof() {
            break;
        }
    }
    if values.is_empty() || !ts.is_eof() {
        return false;
    }
    let template = prev.to_vec();
    let mut expanded = Vec::with_capacity(template.len() * values.len());
    for mv in values {
        let mut step = template.clone();
        let mut replaced_any = false;
        for eff in &mut step {
            if let Effect::ZoneOp { subject, .. } = eff {
                let flt_opt = match subject {
                    SubjectRef::Group(f)
                    | SubjectRef::Counted { filter: f, .. }
                    | SubjectRef::TargetObject { filter: f, .. } => Some(f.as_mut()),
                    _ => None,
                };
                if let Some(flt) = flt_opt
                    && flt.any_types == base_flt.any_types
                    && flt.all_types == base_flt.all_types
                    && flt.forbidden_types == base_flt.forbidden_types
                    && flt.subtypes == base_flt.subtypes
                    && flt.any_colors == base_flt.any_colors
                {
                    for sb in &mut flt.stat_bounds {
                        if sb.stat == crate::ast::StatKind::ManaValue
                            && sb.op == crate::ast::CompareOp::Eq
                        {
                            *sb.value = crate::v2::ir::ValueExpr::Const(mv);
                            replaced_any = true;
                        }
                    }
                }
            }
        }
        if !replaced_any {
            return false;
        }
        expanded.extend(step);
    }
    out.extend(expanded);
    true
}

/// Lossless expansion for `, then do the same for <subtype1>, <subtype2>, and <subtype3>`
/// (e.g. `Grim Captain's Call`). Clones the preceding `ZoneOp` once per listed subtype.
fn try_parse_do_the_same_for_subtypes(
    ts: &mut TokenStream<'_>,
    prev_effects: &[Effect],
) -> Option<Vec<Effect>> {
    let cp = ts.checkpoint();
    if !ts.eat_phrase(&["do", "the", "same", "for"]) {
        ts.restore(cp);
        return None;
    }
    let template = prev_effects.last()?;
    let has_single_subtype = matches!(
        template,
        Effect::ZoneOp {
            subject: SubjectRef::Group(f)
                | SubjectRef::Counted { filter: f, .. }
                | SubjectRef::TargetObject { filter: f, .. },
            ..
        } if f.subtypes.len() == 1
    );
    if !has_single_subtype {
        ts.restore(cp);
        return None;
    }
    let mut subtypes = Vec::new();
    loop {
        if !subtypes.is_empty() {
            let sep_cp = ts.checkpoint();
            let had_comma = ts.eat_comma();
            let had_and = ts.eat_word("and");
            if !had_comma && !had_and {
                ts.restore(sep_cp);
                break;
            }
        }
        let Some(w) = ts.peek_word() else {
            ts.restore(cp);
            return None;
        };
        let low = w.to_ascii_lowercase();
        let Some(canon) = ts.vocab.lookup_subtype(&low).map(str::to_string) else {
            ts.restore(cp);
            return None;
        };
        ts.next_word();
        subtypes.push(canon);
        if ts.is_eof() {
            break;
        }
    }
    if subtypes.is_empty() {
        ts.restore(cp);
        return None;
    }
    let mut out = Vec::with_capacity(subtypes.len());
    for sub in subtypes {
        let mut cloned = template.clone();
        if let Effect::ZoneOp {
            subject:
                SubjectRef::Group(f)
                | SubjectRef::Counted { filter: f, .. }
                | SubjectRef::TargetObject { filter: f, .. },
            ..
        } = &mut cloned
        {
            f.subtypes = vec![sub];
        }
        out.push(cloned);
    }
    Some(out)
}

fn try_parse_alt_cast_ignore_bracketed_body(
    source: &str,
    toks: &[Token<'_>],
    vocab: &Vocabulary,
) -> Option<Vec<Effect>> {
    let mut ts = TokenStream::new(source, toks, vocab, ParseStage::Effect);
    if let Ok(PlayerRef::You) = try_parse(&mut ts, parse_player_ref)
        && ts.eat_phrase(&["may", "cast"])
        && (ts.eat_tilde() || ts.eat_phrase(&["this", "spell"]))
        && ts.eat_word("for")
        && let Ok(cost) = try_parse(&mut ts, crate::v2::cost::parse_cost_list)
        && !cost.is_empty()
        && ts.eat_period()
        && ts.eat_phrase(&["if", "you", "do"])
        && ts.eat_comma()
        && ts.eat_phrase(&["ignore", "the", "bracketed", "text"])
    {
        let _ = ts.eat_period();
        if ts.is_eof() {
            return Some(vec![Effect::AlternativeCastIgnoreBracketedText { cost }]);
        }
    }
    None
}

fn try_parse_licid_body(
    source: &str,
    toks: &[Token<'_>],
    vocab: &Vocabulary,
) -> Option<Vec<Effect>> {
    // 1. Modern Licid (`~ loses this ability and becomes an Aura enchantment with enchant creature. Attach it to target creature. You may pay <cost> to end this effect.`)
    //    and Playtest Licid (`Flanking Licid`: `~ loses this ability and becomes a creature enchantment that reads "<static>" instead of a creature. Move ~ onto target creature. You may pay <cost> to end this effect.`).
    {
        let mut ts = TokenStream::new(source, toks, vocab, ParseStage::Effect);
        let subj_ok = ts.eat_tilde() || (ts.eat_word("this") && ts.eat_word("creature"));
        if subj_ok && ts.eat_phrase(&["loses", "this", "ability", "and", "becomes"]) {
            if ts.eat_phrase(&["an", "aura", "enchantment", "with", "enchant", "creature"])
                && matches!(ts.next_tok().map(|t| &t.kind), Some(TokenKind::Period))
                && ts.eat_phrase(&["attach", "it", "to", "target", "creature"])
                && matches!(ts.next_tok().map(|t| &t.kind), Some(TokenKind::Period))
                && ts.eat_phrase(&["you", "may", "pay"])
                && let Ok(end_cost) = try_parse(&mut ts, parse_cost_atom)
                && ts.eat_phrase(&["to", "end", "this", "effect"])
            {
                let _ = ts.eat_period();
                if ts.is_eof() {
                    return Some(vec![Effect::LicidAttach { end_cost }]);
                }
            } else if ts.eat_phrase(&["a", "creature", "enchantment", "that", "reads"])
                && let Some(TokenKind::Quoted(q)) = ts.peek().map(|t| &t.kind)
            {
                let quoted = (*q).to_string();
                ts.next_tok();
                if ts.eat_phrase(&["instead", "of", "a"])
                    && let Ok(cre_flt) = try_parse(&mut ts, parse_object_filter)
                    && ((cre_flt.all_types.0 | cre_flt.any_types.0) & CardTypeMask::CREATURE.0) != 0
                    && ts.eat_period()
                    && ts.eat_word("move")
                    && matches!(
                        try_parse(&mut ts, parse_subject_ref),
                        Ok(SubjectRef::SelfObject)
                    )
                    && ts.eat_word("onto")
                    && let Ok(tgt) = try_parse(&mut ts, parse_subject_ref)
                    && matches!(tgt, SubjectRef::TargetObject { .. })
                    && ts.eat_period()
                    && matches!(try_parse(&mut ts, parse_player_ref), Ok(PlayerRef::You))
                    && ts.eat_phrase(&["may", "pay"])
                    && let Ok(end_cost) = try_parse(&mut ts, parse_cost_atom)
                    && ts.eat_phrase(&["to", "end", "this", "effect"])
                {
                    let _ = ts.eat_period();
                    if ts.is_eof()
                        && let Ok(qtoks) = crate::v2::lexer::tokenize(&quoted)
                    {
                        let mut qts = TokenStream::new(&quoted, &qtoks, vocab, ParseStage::Static);
                        let parsed_static = if let Ok(st) =
                            crate::v2::static_ability::parse_static_ability(&mut qts)
                            && qts.is_eof()
                        {
                            Some(st)
                        } else {
                            let mut qts2 =
                                TokenStream::new(&quoted, &qtoks, vocab, ParseStage::Static);
                            if qts2.eat_phrase(&["enchanted", "creature", "gains"])
                                && let Ok(kw) = crate::v2::keywords::parse_keyword_kind(&mut qts2)
                                && qts2.is_eof()
                            {
                                Some(crate::v2::ir::StaticAbility::GrantKeywords {
                                    subject: SubjectRef::Anaphora(
                                        crate::v2::ir::AnaphoraRef::EnchantedCreature,
                                    ),
                                    keywords: vec![crate::v2::ir::KeywordSpec {
                                        kind: kw,
                                        param: None,
                                    }],
                                    condition: None,
                                })
                            } else {
                                None
                            }
                        };
                        if let Some(granted_static) = parsed_static {
                            return Some(vec![Effect::LicidAttachWithStatic {
                                granted_static: Box::new(granted_static),
                                end_cost,
                            }]);
                        }
                    }
                }
            }
        }
    }

    // 2. Playtest (`Zyym, Mesmeric Lord`): `<player> chooses an order for the cards in their hand, then reveals them one by one until you say stop. That player then discards the most recently revealed card.`
    {
        let mut ts = TokenStream::new(source, toks, vocab, ParseStage::Effect);
        if let Ok(player) = try_parse(&mut ts, parse_player_ref)
            && ts.eat_phrase(&["chooses", "an", "order", "for"])
            && let Ok(hand_subj) = try_parse(&mut ts, parse_subject_ref)
            && !matches!(hand_subj, SubjectRef::SelfObject)
            && ts.eat_comma()
            && ts.eat_phrase(&["then", "reveals"])
            && let Ok(them) = try_parse(&mut ts, parse_subject_ref)
            && matches!(them, SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::Them))
            && ts.eat_phrase(&["one", "by", "one", "until"])
            && let Ok(stopper) = try_parse(&mut ts, parse_player_ref)
            && ts.eat_phrase(&["say", "stop"])
            && ts.eat_period()
            && matches!(
                try_parse(&mut ts, parse_player_ref),
                Ok(PlayerRef::ThatPlayer)
            )
            && ts.eat_phrase(&[
                "then", "discards", "the", "most", "recently", "revealed", "card",
            ])
        {
            let _ = ts.eat_period();
            if ts.is_eof() {
                return Some(vec![Effect::OrderAndRevealHandUntilStopThenDiscardLast {
                    player,
                    stopper,
                }]);
            }
        }
    }

    // 3. Playtest (`Xyru Specter`): `<player> discards a card unless they challenge you. If challenged, and you show them <N> <flt> in your hand, they must discard <M> cards.`
    {
        let mut ts = TokenStream::new(source, toks, vocab, ParseStage::Effect);
        if let Ok(target) = try_parse(&mut ts, parse_player_ref)
            && ts.eat_phrase(&["discards", "a"])
            && let Ok(disc_flt) = try_parse(&mut ts, parse_object_filter)
            && disc_flt.any_card
            && ts.eat_phrase(&["unless", "they", "challenge"])
            && matches!(try_parse(&mut ts, parse_player_ref), Ok(PlayerRef::You))
            && ts.eat_period()
            && ts.eat_phrase(&["if", "challenged"])
            && ts.eat_comma()
            && ts.eat_word("and")
            && matches!(try_parse(&mut ts, parse_player_ref), Ok(PlayerRef::You))
            && ts.eat_phrase(&["show", "them"])
            && let Some(rc) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
            && let Ok(reveal_filter) = try_parse(&mut ts, parse_object_filter)
            && !reveal_filter.is_empty()
            && ts.eat_comma()
            && ts.eat_phrase(&["they", "must", "discard"])
            && let Some(fc) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
            && ts.eat_any_word(&["card", "cards"])
        {
            let _ = ts.eat_period();
            if ts.is_eof() {
                return Some(vec![Effect::DiscardUnlessChallenged {
                    target,
                    discard_count: 1,
                    reveal_filter: Box::new(reveal_filter),
                    reveal_count: rc,
                    challenge_fail_discard: fc,
                }]);
            }
        }
    }

    None
}

fn try_parse_count_the_number_sentence(
    slice: &[Token<'_>],
    source: &str,
    vocab: &Vocabulary,
) -> Option<crate::v2::ir::ValueExpr> {
    let end_trim = if matches!(slice.last().map(|t| &t.kind), Some(TokenKind::Period)) {
        slice.len() - 1
    } else {
        slice.len()
    };
    let mut ts = TokenStream::new(source, &slice[..end_trim], vocab, ParseStage::Effect);
    if !ts.eat_word("count") || !ts.peek_phrase(&["the", "number", "of"]) {
        return None;
    }
    let expr = parse_value_expr(&mut ts).ok()?;
    ts.is_eof().then_some(expr)
}

/// Expand a standalone spell paragraph `If <cond>, do all of the above.` across preceding
/// non-targeted spell effects (`Multiple Choice`).
pub(crate) fn try_expand_do_all_of_the_above_str(
    out: &mut Vec<Effect>,
    line: &str,
    vocab: &Vocabulary,
) -> bool {
    let Ok(toks) = tokenize(line) else {
        return false;
    };
    sentence_ext::try_expand_do_all_of_the_above(out, &toks, line, vocab)
}

fn starts_with_they_or_that_player(slice: &[Token<'_>]) -> bool {
    match (
        slice.first().map(|t| &t.kind),
        slice.get(1).map(|t| &t.kind),
    ) {
        (Some(TokenKind::Word(w)), _) if w.eq_ignore_ascii_case("they") => true,
        (Some(TokenKind::Word(w1)), Some(TokenKind::Word(w2)))
            if w1.eq_ignore_ascii_case("that") && w2.eq_ignore_ascii_case("player") =>
        {
            true
        }
        _ => false,
    }
}

/// Fold a `They ...` / `That player ...` follow-up sentence inside the immediately preceding
/// `BranchCondition` when that branch ended in `[you may] choose a player` (`Multiple Choice`).
fn try_fold_branch_chosen_player_followup(
    prev: &mut [Effect],
    slice: &[Token<'_>],
    effs: Vec<Effect>,
) -> Result<(), Vec<Effect>> {
    if !starts_with_they_or_that_player(slice)
        || !matches!(
            effs.first(),
            Some(
                Effect::ZoneOp {
                    actor: PlayerRef::ThatPlayer,
                    ..
                } | Effect::AdjustLife {
                    player: PlayerRef::ThatPlayer,
                    ..
                } | Effect::MutatePlayer {
                    player: PlayerRef::ThatPlayer,
                    ..
                }
            )
        )
    {
        return Err(effs);
    }
    let [
        Effect::BranchCondition {
            then_body,
            else_body,
            ..
        },
    ] = prev
    else {
        return Err(effs);
    };
    if !else_body.is_empty() {
        return Err(effs);
    }
    match then_body.last() {
        Some(Effect::Optional { body, .. })
            if matches!(
                body.as_slice(),
                [Effect::PromptChoice {
                    kind: ChoiceKind::ChooseObject(SubjectRef::Player(_)),
                    ..
                }]
            ) =>
        {
            then_body.push(Effect::IfPrevious {
                succeeded: true,
                body: effs,
            });
            Ok(())
        }
        Some(Effect::PromptChoice {
            kind: ChoiceKind::ChooseObject(SubjectRef::Player(_)),
            ..
        }) => {
            then_body.extend(effs);
            Ok(())
        }
        _ => Err(effs),
    }
}

/// Fold `You may choose new targets for the copy/copies.` inside the immediately preceding
/// delayed copy trigger (`Repeated Reverberation`, etc.).
fn try_fold_delayed_copy_retarget(
    prev: &mut [Effect],
    effs: Vec<Effect>,
) -> Result<(), Vec<Effect>> {
    let is_copy_retarget = matches!(
        effs.as_slice(),
        [Effect::Optional { body, .. }]
            if matches!(
                body.as_slice(),
                [Effect::MutatePlayer {
                    mutation: PlayerMutation::Retarget { subject, .. },
                    ..
                }] if matches!(
                    subject.as_ref(),
                    SubjectRef::Anaphora(
                        crate::v2::ir::AnaphoraRef::TheCopy
                            | crate::v2::ir::AnaphoraRef::TheCopies
                    )
                )
            )
    );
    if !is_copy_retarget {
        return Err(effs);
    }
    let target_body = match prev {
        [Effect::DelayedTrigger { body, .. }]
            if body.iter().any(|e| matches!(e, Effect::CopyObject { .. })) =>
        {
            Some(body)
        }
        [Effect::ScopedDuration { body: scoped, .. }] => match scoped.as_mut_slice() {
            [Effect::DelayedTrigger { body, .. }]
                if body.iter().any(|e| matches!(e, Effect::CopyObject { .. })) =>
            {
                Some(body)
            }
            _ => None,
        },
        _ => None,
    };
    if let Some(body) = target_body {
        body.extend(effs);
        Ok(())
    } else {
        Err(effs)
    }
}

/// Fold a standalone `Otherwise, <else_body>` sentence (`Effect::IfPrevious { succeeded: false, .. }`)
/// into the `else_body` of an immediately preceding `DelayedTrigger`'s trailing `BranchCondition`.
fn try_fold_delayed_otherwise(prev: &mut [Effect], effs: Vec<Effect>) -> Result<(), Vec<Effect>> {
    let is_otherwise = matches!(
        effs.as_slice(),
        [Effect::IfPrevious {
            succeeded: false,
            body,
        }] if !body.is_empty()
    );
    if !is_otherwise {
        return Err(effs);
    }
    let Some(Effect::DelayedTrigger {
        body: trig_body, ..
    }) = prev.last_mut()
    else {
        return Err(effs);
    };
    let Some(Effect::BranchCondition { else_body, .. }) = trig_body.last_mut() else {
        return Err(effs);
    };
    if !else_body.is_empty() {
        return Err(effs);
    }
    if let [Effect::IfPrevious { body, .. }] = effs.as_slice() {
        *else_body = body.clone();
        Ok(())
    } else {
        Err(effs)
    }
}

/// Fold trailing standalone `ApplyReplacement(EntersWithCounters | ConditionalEnters)` riders
/// (e.g. `Semester's End`) into the front of an immediately preceding `DelayedTrigger` that
/// returns cards to the battlefield, so the entry replacements activate when the delayed trigger
/// resolves rather than expiring early at the end of the current turn.
fn try_fold_delayed_enters_replacement(
    prev: &mut [Effect],
    effs: Vec<Effect>,
) -> Result<(), Vec<Effect>> {
    let all_enters_repl = !effs.is_empty()
        && effs.iter().all(|e| {
            matches!(
                e,
                Effect::ApplyReplacement { replacement, .. }
                    if matches!(
                        replacement.as_ref(),
                        crate::v2::ir::Replacement::EntersWithCounters { .. }
                            | crate::v2::ir::Replacement::ConditionalEnters { .. }
                    )
            )
        });
    if !all_enters_repl {
        return Err(effs);
    }
    let Some(Effect::DelayedTrigger {
        body: trig_body, ..
    }) = prev.last_mut()
    else {
        return Err(effs);
    };
    let returns_to_bf = trig_body.iter().any(|e| {
        matches!(
            e,
            Effect::ZoneOp {
                op: ZoneOpKind::Move,
                to: Some(crate::v2::ir::ZoneDest {
                    zone: crate::v2::ir::ZoneKind::Battlefield,
                    ..
                }),
                ..
            }
        )
    });
    if !returns_to_bf {
        return Err(effs);
    }
    let mut combined = effs;
    combined.append(trig_body);
    *trig_body = combined;
    Ok(())
}

/// Fold a paired `If you do, add {M}.` sentence directly into the preceding
/// `PayLifeAnyTimeAsManaAbility { life, add }` (including inside `ScopedDuration`).
fn try_fold_pay_life_mana_ability_add(
    prev: &mut [Effect],
    effs: Vec<Effect>,
) -> Result<(), Vec<Effect>> {
    let [
        Effect::IfPrevious {
            succeeded: true,
            body,
        },
    ] = effs.as_slice()
    else {
        return Err(effs);
    };
    let [
        Effect::MutatePlayer {
            mutation: PlayerMutation::AddMana(crate::v2::ir::ManaSpec::Exact(mc)),
            ..
        },
    ] = body.as_slice()
    else {
        return Err(effs);
    };
    fn attach_add(effects: &mut [Effect], mc: &crate::v2::ir::ManaCost) -> bool {
        match effects.last_mut() {
            Some(Effect::MutatePlayer {
                mutation: PlayerMutation::PayLifeAnyTimeAsManaAbility { add, .. },
                ..
            }) if add.symbols.is_empty() => {
                *add = mc.clone();
                true
            }
            Some(Effect::ScopedDuration { body, .. }) => attach_add(body, mc),
            _ => false,
        }
    }
    if attach_add(prev, mc) {
        Ok(())
    } else {
        Err(effs)
    }
}

/// Fold a trailing `If you do, ...` / `If you don't, ...` sentence (`Effect::IfPrevious`)
/// into an immediately preceding `ReflexiveTrigger` (including one wrapped in a single-branch
/// `BranchCondition`, e.g. `Priority Boarding`) so the follow-up stays inside the reflexive trigger.
fn try_fold_reflexive_if_previous(
    prev: &mut [Effect],
    effs: Vec<Effect>,
) -> Result<(), Vec<Effect>> {
    let is_foldable = matches!(effs.as_slice(), [Effect::IfPrevious { .. }])
        || matches!(
            effs.as_slice(),
            [Effect::ForEach {
                over: crate::v2::ir::ForEachDomain::Object(flt),
                ..
            }] if flt
                .predicates
                .iter()
                .any(|p| matches!(p, crate::v2::ir::FilterPredicate::AffectedByPriorAction(_)))
        )
        || matches!(
            effs.as_slice(),
            [Effect::BranchCondition {
                condition: crate::v2::ir::ConditionExpr::SubjectMatches { subject, .. },
                else_body,
                ..
            }] if else_body.is_empty()
                && matches!(
                    subject.as_ref(),
                    SubjectRef::Anaphora(
                        crate::v2::ir::AnaphoraRef::SacrificedObject
                            | crate::v2::ir::AnaphoraRef::ExiledObject
                            | crate::v2::ir::AnaphoraRef::TheExiledCard
                            | crate::v2::ir::AnaphoraRef::DiscardedObject,
                    )
                )
        );
    if !is_foldable {
        return Err(effs);
    }
    let rbody_opt = match prev.last_mut() {
        Some(Effect::ReflexiveTrigger(rbody)) => Some(rbody),
        Some(Effect::BranchCondition {
            then_body,
            else_body,
            ..
        }) if else_body.is_empty() => match then_body.last_mut() {
            Some(Effect::ReflexiveTrigger(rbody)) => Some(rbody),
            _ => None,
        },
        _ => None,
    };
    let Some(rbody) = rbody_opt else {
        return Err(effs);
    };
    rbody.extend(effs);
    Ok(())
}

/// Fold trailing `It loses ... and gains ...` mutations into an immediately preceding
/// `IfPrevious { succeeded: false, body }` branch that returns the object as a non-Aura
/// enchantment (e.g. `Takklemaggot`), so those mutations do not apply to the `succeeded: true` branch.
fn try_fold_non_aura_entry_followup(
    prev: &mut [Effect],
    effs: Vec<Effect>,
) -> Result<(), Vec<Effect>> {
    use crate::v2::ir::AnaphoraRef;
    if effs.is_empty()
        || !effs.iter().all(|e| {
            matches!(
                e,
                Effect::MutateObject {
                    subject: SubjectRef::SelfObject
                        | SubjectRef::Anaphora(
                            AnaphoraRef::It
                                | AnaphoraRef::ThatPermanent
                                | AnaphoraRef::ThatCard
                                | AnaphoraRef::ThatObject
                        ),
                    mutation: ObjectMutation::LoseQuotedAbility(_)
                        | ObjectMutation::GrantAbility(_),
                    ..
                }
            )
        })
    {
        return Err(effs);
    }
    let Some(Effect::IfPrevious {
        succeeded: false,
        body,
    }) = prev.last_mut()
    else {
        return Err(effs);
    };
    let has_non_aura_entry = body.iter().any(|e| {
        matches!(
            e,
            Effect::MutateObject {
                mutation: ObjectMutation::EnterAsNonAuraEnchantment,
                ..
            }
        )
    });
    if !has_non_aura_entry {
        return Err(effs);
    }
    body.extend(effs);
    Ok(())
}

/// Fold a trailing `<subj> can't be regenerated.` sentence (`ObjectMutation::CantBeRegenerated`)
/// into matching `Destroy` branches of an immediately preceding `ChooseBranch` (`Catastrophe`,
/// `Reign of Terror`).
fn try_fold_choose_branch_cant_be_regenerated(
    prev: &mut [Effect],
    effs: Vec<Effect>,
) -> Result<(), Vec<Effect>> {
    use crate::v2::ir::AnaphoraRef;
    let [
        Effect::MutateObject {
            subject: regen_subj,
            mutation: ObjectMutation::CantBeRegenerated,
            ..
        },
    ] = effs.as_slice()
    else {
        return Err(effs);
    };
    let Some(Effect::PromptChoice {
        kind: ChoiceKind::ChooseBranch(branches),
        ..
    }) = prev.last_mut()
    else {
        return Err(effs);
    };
    let applies_to_all = matches!(
        regen_subj,
        SubjectRef::Player(PlayerRef::ThatPlayer)
            | SubjectRef::Anaphora(
                AnaphoraRef::It
                    | AnaphoraRef::Them
                    | AnaphoraRef::ThatCreature
                    | AnaphoraRef::ThoseCreatures
                    | AnaphoraRef::ThatPermanent
                    | AnaphoraRef::ThosePermanents
            )
    );
    let regen_types = match regen_subj {
        SubjectRef::All(f) | SubjectRef::Group(f) | SubjectRef::Each(f)
            if !f.any_types.is_empty() || !f.all_types.is_empty() =>
        {
            Some(f.any_types.union(f.all_types))
        }
        _ => None,
    };
    let mut updated = false;
    for branch in branches.iter_mut() {
        for eff in branch.iter_mut() {
            if let Effect::ZoneOp {
                op: ZoneOpKind::Destroy { can_regenerate },
                subject: destroy_subj,
                ..
            } = eff
            {
                let matches_branch = if applies_to_all {
                    true
                } else if let Some(rt) = regen_types {
                    match destroy_subj {
                        SubjectRef::All(bf)
                        | SubjectRef::Group(bf)
                        | SubjectRef::Each(bf)
                        | SubjectRef::TargetObject { filter: bf, .. }
                        | SubjectRef::Counted { filter: bf, .. } => {
                            let bt = bf.any_types.union(bf.all_types);
                            (bt.0 & rt.0) != 0
                        }
                        _ => false,
                    }
                } else {
                    false
                };
                if matches_branch {
                    *can_regenerate = false;
                    updated = true;
                }
            }
        }
    }
    if updated { Ok(()) } else { Err(effs) }
}

/// Refine `OneOfThem(cnt)` subjects in follow-up cast/move sentences after `ExileUntilReveal`
/// so they inherit the exact stopped-card filter and prior-action predicate (`Invasion of Alara`).
fn refine_exile_until_one_of_them(
    effects: &mut [Effect],
    prior_filter: &ObjectFilter,
    prior_action: crate::v2::ir::PriorActionKind,
) {
    let make_counted = |cnt: ValueExpr| {
        let mut refined = prior_filter.clone();
        let pred = crate::v2::ir::FilterPredicate::AffectedByPriorAction(prior_action);
        if !refined.predicates.contains(&pred) {
            refined.predicates.push(pred);
        }
        SubjectRef::Counted {
            filter: Box::new(refined),
            count: exact_count(cnt),
        }
    };
    for eff in effects {
        match eff {
            Effect::MutatePlayer {
                mutation: PlayerMutation::GrantPlayPermission { subject, .. },
                ..
            } => {
                if let SubjectRef::OneOfThem(cnt) = subject.as_ref() {
                    **subject = make_counted(cnt.clone());
                }
            }
            Effect::ZoneOp {
                op: ZoneOpKind::Move,
                subject,
                ..
            } => {
                if let SubjectRef::OneOfThem(cnt) = subject {
                    *subject = make_counted(cnt.clone());
                }
            }
            Effect::Optional { body, .. } | Effect::IfPrevious { body, .. } => {
                refine_exile_until_one_of_them(body, prior_filter, prior_action);
            }
            Effect::BranchCondition {
                then_body,
                else_body,
                ..
            } => {
                refine_exile_until_one_of_them(then_body, prior_filter, prior_action);
                refine_exile_until_one_of_them(else_body, prior_filter, prior_action);
            }
            _ => {}
        }
    }
}

fn tokens_have_explicit_eot(tokens: &[Token<'_>]) -> bool {
    let words: Vec<&str> = tokens
        .iter()
        .filter_map(|t| match t.kind {
            TokenKind::Word(w) => Some(w),
            _ => None,
        })
        .collect();
    let has_until_eot = words.windows(4).any(|w| {
        w[0].eq_ignore_ascii_case("until")
            && w[1].eq_ignore_ascii_case("end")
            && w[2].eq_ignore_ascii_case("of")
            && w[3].eq_ignore_ascii_case("turn")
    });
    let has_this_turn = words
        .windows(2)
        .any(|w| w[0].eq_ignore_ascii_case("this") && w[1].eq_ignore_ascii_case("turn"));
    has_until_eot || has_this_turn
}

fn propagate_scoped_duration(effects: &mut [Effect], duration: &Duration, overwrite_eot: bool) {
    for eff in effects {
        match eff {
            Effect::MutateObject {
                duration: inner_dur,
                ..
            }
            | Effect::MutatePlayer {
                duration: inner_dur,
                ..
            }
            | Effect::ApplyContinuous {
                duration: inner_dur,
                ..
            } if *inner_dur == Duration::Permanent
                || (overwrite_eot && *inner_dur == Duration::UntilEndOfTurn) =>
            {
                *inner_dur = duration.clone();
            }
            Effect::Optional { body, .. }
            | Effect::IfPrevious { body, .. }
            | Effect::ForEach { body, .. }
            | Effect::BindVariable { body, .. } => {
                propagate_scoped_duration(body, duration, overwrite_eot);
            }
            Effect::BranchCondition {
                then_body,
                else_body,
                ..
            } => {
                propagate_scoped_duration(then_body, duration, overwrite_eot);
                propagate_scoped_duration(else_body, duration, overwrite_eot);
            }
            _ => {}
        }
    }
}

fn find_last_exile_until_filter(
    effects: &[Effect],
) -> Option<(ObjectFilter, crate::v2::ir::PriorActionKind)> {
    let mut found = None;
    for eff in effects {
        if let Effect::ZoneOp {
            op: ZoneOpKind::ExileUntilReveal { filter },
            to,
            ..
        } = eff
        {
            let action = if matches!(
                to,
                Some(ZoneDest {
                    zone: ZoneKind::Exile,
                    ..
                })
            ) {
                crate::v2::ir::PriorActionKind::ExiledThisWay
            } else {
                crate::v2::ir::PriorActionKind::RevealedThisWay
            };
            found = Some((filter.as_ref().clone(), action));
        }
    }
    found
}

/// Parse a multi-sentence effect body into strictly-typed `Vec<Effect>` (fail-closed).
fn try_parse_multi_sentence_wave13_body(
    body: &str,
    toks: &[Token<'_>],
    vocab: &Vocabulary,
) -> Option<Vec<Effect>> {
    let mut ts = TokenStream::new(body, toks, vocab, ParseStage::Effect);
    let cp = ts.checkpoint();

    // `Choose a triggered ability of <target>. It triggers. You control that ability.` (`Trigger Happy`)
    if ts.eat_phrase(&["choose", "a", "triggered", "ability", "of"])
        && let Ok(target) = try_parse(&mut ts, parse_subject_ref)
        && ts.eat_period()
        && ts.eat_phrase(&["it", "triggers"])
        && ts.eat_period()
        && ts.eat_phrase(&["you", "control", "that", "ability"])
    {
        let _ = ts.eat_period();
        if ts.is_eof() {
            return Some(vec![Effect::TriggerChosenAbilityOfTarget {
                target,
                controller: PlayerRef::You,
            }]);
        }
    }
    ts.restore(cp);

    // `Choose an "until end of turn" or "this turn" effect. As long as ~ remains tapped, that effect doesn't end.` (`Grand Marshal Macie`)
    if ts.eat_phrase(&["choose", "an"])
        && matches!(
            ts.peek().map(|t| &t.kind),
            Some(TokenKind::Quoted(q)) if q.eq_ignore_ascii_case("until end of turn")
        )
    {
        let _ = ts.next_tok();
        if ts.eat_word("or")
            && matches!(
                ts.peek().map(|t| &t.kind),
                Some(TokenKind::Quoted(q)) if q.eq_ignore_ascii_case("this turn")
            )
        {
            let _ = ts.next_tok();
            if ts.eat_word("effect")
                && ts.eat_period()
                && ts.eat_phrase(&["as", "long", "as"])
                && matches!(
                    try_parse(&mut ts, parse_condition),
                    Ok(crate::v2::ir::ConditionExpr::SubjectState {
                        subject,
                        state: crate::v2::ir::ObjectStateKind::Tapped,
                        ..
                    }) if matches!(subject.as_ref(), SubjectRef::SelfObject)
                )
                && ts.eat_comma()
                && ts.eat_phrase(&["that", "effect", "doesn't", "end"])
            {
                let _ = ts.eat_period();
                if ts.is_eof() {
                    return Some(vec![Effect::SuspendTurnDurationEffectWhileTapped]);
                }
            }
        }
    }
    ts.restore(cp);

    // `shuffle your library and deal it into <N> libraries. If anything refers to your library, choose one of your libraries for it.` (`Split Screen`)
    if ts.eat_word("shuffle")
        && matches!(
            try_parse(&mut ts, parse_zone_ref),
            Ok(crate::v2::ir::ZoneRef {
                zone: ZoneKind::Library,
                owner: crate::v2::ir::ZoneOwner::You,
            })
        )
        && ts.eat_phrase(&["and", "deal", "it", "into"])
        && let Some(n) = ts.next_number(false)
        && let Ok(count) = u8::try_from(n)
        && count >= 2
        && ts.eat_word("libraries")
        && ts.eat_period()
        && parse_choose_one_of_libraries_sentence(&mut ts)
    {
        let _ = ts.eat_period();
        if ts.is_eof() {
            return Some(vec![Effect::DealLibraryIntoLibraries {
                player: PlayerRef::You,
                count,
            }]);
        }
    }
    ts.restore(cp);

    // `Add or subtract <val> from a number or number word on <target> <dur>. This effect can't reduce a number below <min> or a number word below <min>.` (`Truss, Chief Engineer`)
    if ts.eat_phrase(&["add", "or", "subtract"])
        && let Ok(delta) = try_parse(&mut ts, parse_value_expr)
        && ts.eat_phrase(&["from", "a", "number", "or", "number", "word", "on"])
        && let Ok(target) = try_parse(&mut ts, parse_subject_ref)
    {
        let duration =
            subject_verbs::parse_trailing_duration(&mut ts).unwrap_or(Duration::Permanent);
        if ts.eat_period()
            && ts.eat_phrase(&["this", "effect", "can't", "reduce", "a", "number", "below"])
            && let Some(min_n) = ts.next_number(false)
            && let Ok(min_value) = u32::try_from(min_n)
            && ts.eat_phrase(&["or", "a", "number", "word", "below"])
            && ts.next_number(false).is_some_and(|m| m == min_n)
        {
            let _ = ts.eat_period();
            if ts.is_eof() {
                return Some(vec![Effect::ModifyNumberOrWordOnObject {
                    target,
                    delta,
                    min_value,
                    duration,
                }]);
            }
        }
    }
    ts.restore(cp);

    None
}

fn parse_choose_one_of_libraries_sentence(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["if", "anything", "refers", "to"])
        && matches!(
            try_parse(ts, parse_zone_ref),
            Ok(crate::v2::ir::ZoneRef {
                zone: ZoneKind::Library,
                owner: crate::v2::ir::ZoneOwner::You,
            })
        )
        && ts.eat_comma()
        && ts.eat_phrase(&["choose", "one", "of", "your", "libraries", "for", "it"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

pub fn parse_effect_body_str(
    body: &str,
    vocab: &Vocabulary,
) -> Result<Vec<Effect>, Vec<ParseError>> {
    parse_effect_body_str_inner(body, vocab, false)
}

/// Parse a multi-sentence effect body where an enclosing cost or table header already defines `X`.
pub(crate) fn parse_effect_body_str_allow_external_x(
    body: &str,
    vocab: &Vocabulary,
) -> Result<Vec<Effect>, Vec<ParseError>> {
    parse_effect_body_str_inner(body, vocab, true)
}

fn parse_effect_body_str_inner(
    body: &str,
    vocab: &Vocabulary,
    allow_external_x: bool,
) -> Result<Vec<Effect>, Vec<ParseError>> {
    let toks = tokenize(body).map_err(|e| vec![e])?;
    if let Some(licid_effs) = try_parse_licid_body(body, &toks, vocab) {
        return Ok(licid_effs);
    }
    if let Some(alt_cast_effs) = try_parse_alt_cast_ignore_bracketed_body(body, &toks, vocab) {
        return Ok(alt_cast_effs);
    }
    if let Some(w13_effs) = try_parse_multi_sentence_wave13_body(body, &toks, vocab) {
        return Ok(w13_effs);
    }
    let mut out = Vec::new();
    let mut errors = Vec::new();
    let mut prev_sentence_start = 0usize;
    let mut pending_count_x: Option<(crate::v2::ir::ValueExpr, crate::v2::ir::Span)> = None;
    let mut pending_standalone_x: Option<(crate::v2::ir::ValueExpr, usize, crate::v2::ir::Span)> =
        None;
    let mut pending_friend_or_foe: Option<(Option<Vec<Effect>>, crate::v2::ir::Span)> = None;
    let mut pending_repeat_domain: Option<(ForEachDomain, usize, crate::v2::ir::Span)> = None;
    let mut pending_type_order: Option<([crate::ast::CardTypeMask; 3], crate::v2::ir::Span)> = None;
    let mut prior_exile_until: Option<(ObjectFilter, crate::v2::ir::PriorActionKind)> = None;
    let mut parse_slice = |slice: &[Token<'_>]| {
        let slice_span = || match (slice.first(), slice.last()) {
            (Some(f), Some(l)) => crate::v2::ir::Span {
                start: f.span.start,
                end: l.span.end,
            },
            _ => crate::v2::ir::Span::default(),
        };
        if let Some((fof_state, header_span)) = pending_friend_or_foe.take() {
            match fof_state {
                None => {
                    if let Some(friend_body) =
                        try_parse_each_friend_or_foe_sentence(slice, body, vocab, "friend")
                    {
                        pending_friend_or_foe = Some((Some(friend_body), header_span));
                        return;
                    }
                    if let Some(foe_body) =
                        try_parse_each_friend_or_foe_sentence(slice, body, vocab, "foe")
                    {
                        prev_sentence_start = out.len();
                        out.push(Effect::FriendOrFoe {
                            friend_body: Vec::new(),
                            foe_body,
                        });
                        return;
                    }
                    errors.push(ParseError {
                        span: header_span,
                        stage: ParseStage::Effect,
                        message: "unclosed `choose friend or foe` sentence before next clause"
                            .to_string(),
                        text: body
                            .get(header_span.start..header_span.end)
                            .unwrap_or(body)
                            .to_string(),
                    });
                }
                Some(friend_body) => {
                    if let Some(foe_body) =
                        try_parse_each_friend_or_foe_sentence(slice, body, vocab, "foe")
                    {
                        prev_sentence_start = out.len();
                        out.push(Effect::FriendOrFoe {
                            friend_body,
                            foe_body,
                        });
                        return;
                    }
                    prev_sentence_start = out.len();
                    out.push(Effect::FriendOrFoe {
                        friend_body,
                        foe_body: Vec::new(),
                    });
                }
            }
        }
        if pending_friend_or_foe.is_none() && is_choose_friend_or_foe_header(slice, body, vocab) {
            pending_friend_or_foe = Some((None, slice_span()));
            return;
        }
        if let Some((types, _)) = pending_type_order
            && let Some(eff) =
                sentence_ext::try_parse_ordered_sacrifice_body(types, slice, body, vocab)
        {
            pending_type_order = None;
            prev_sentence_start = out.len();
            out.push(eff);
            return;
        }
        if pending_repeat_domain.is_none()
            && let Some(domain) =
                sentence_ext::try_parse_repeat_process_for_each_header(slice, body, vocab)
        {
            pending_repeat_domain = Some((domain, out.len(), slice_span()));
            return;
        }
        if pending_type_order.is_none()
            && let Some(types) =
                sentence_ext::try_parse_choose_type_order_header(slice, body, vocab)
        {
            pending_type_order = Some((types, slice_span()));
            return;
        }
        if pending_count_x.is_none()
            && let Some(expr) = try_parse_count_the_number_sentence(slice, body, vocab)
        {
            pending_count_x = Some((expr, slice_span()));
            return;
        }
        if try_merge_still_type_sentence(&mut out[prev_sentence_start..], slice, body, vocab) {
            return;
        }
        if try_merge_gain_that_ability_sentence(&mut out[prev_sentence_start..], slice, body, vocab)
        {
            return;
        }
        if try_merge_round_up_each_time_sentence(
            &mut out[prev_sentence_start..],
            slice,
            body,
            vocab,
        ) {
            return;
        }
        if try_merge_copy_for_each_other_followup(&out[prev_sentence_start..], slice, body, vocab)
            || try_merge_reveal_votes_or_choices_followup(
                &out[prev_sentence_start..],
                slice,
                body,
                vocab,
            )
        {
            return;
        }
        if try_merge_standalone_x_is_sentence(&mut out, prev_sentence_start, slice, body, vocab) {
            return;
        }
        if pending_standalone_x.is_none()
            && let Some(expr) = parse_standalone_x_is_slice(slice, body, vocab)
        {
            pending_standalone_x = Some((expr, out.len(), slice_span()));
            return;
        }
        if try_expand_repeat_process_for_mana_values(
            &mut out,
            prev_sentence_start,
            slice,
            body,
            vocab,
        ) {
            return;
        }
        if sentence_ext::try_merge_if_that_cost_wasnt_paid(
            &mut out,
            prev_sentence_start,
            slice,
            body,
            vocab,
        ) || sentence_ext::try_fold_transmute_pay_followup(&mut out, slice, body, vocab)
            || sentence_ext::try_merge_tunnel_vision_if_it_is(
                &mut out,
                prev_sentence_start,
                slice,
                body,
                vocab,
            )
            || sentence_ext::try_expand_do_all_of_the_above(&mut out, slice, body, vocab)
            || sentence_ext::try_merge_undergrowth_exception(
                &mut out,
                prev_sentence_start,
                slice,
                body,
                vocab,
            )
            || sentence_ext::try_merge_instead_of_hand_replacement(&mut out, slice, body, vocab)
            || sentence_ext::try_merge_named_token_enters_modifiers(
                &mut out[prev_sentence_start..],
                slice,
                body,
                vocab,
            )
            || sentence_ext::try_merge_prevent_damage_rider(
                &mut out[prev_sentence_start..],
                slice,
                body,
                vocab,
            )
            || sentence_ext::try_expand_do_the_same_for_keywords(
                &mut out,
                prev_sentence_start,
                slice,
                body,
                vocab,
            )
            || sentence_ext::try_expand_player_does_the_same(
                &mut out,
                prev_sentence_start,
                slice,
                body,
                vocab,
            )
        {
            return;
        }
        let mut ts = TokenStream::new(body, slice, vocab, ParseStage::Effect);
        match parse_effect_sentence(&mut ts).and_then(|res| {
            ts.expect_eof()?;
            Ok(res)
        }) {
            Ok(mut effs) => {
                if let Some((ref flt, action)) = prior_exile_until {
                    refine_exile_until_one_of_them(&mut effs, flt, action);
                }
                if let Some(found) = find_last_exile_until_filter(&effs) {
                    prior_exile_until = Some(found);
                }
                if pending_count_x.is_none() && prev_sentence_start < out.len() {
                    effs =
                        match try_fold_delayed_copy_retarget(&mut out[prev_sentence_start..], effs)
                        {
                            Ok(()) => return,
                            Err(e) => e,
                        };
                    effs = match try_fold_delayed_otherwise(&mut out[prev_sentence_start..], effs) {
                        Ok(()) => return,
                        Err(e) => e,
                    };
                    effs = match try_fold_delayed_enters_replacement(
                        &mut out[prev_sentence_start..],
                        effs,
                    ) {
                        Ok(()) => return,
                        Err(e) => e,
                    };
                    effs = match try_fold_pay_life_mana_ability_add(
                        &mut out[prev_sentence_start..],
                        effs,
                    ) {
                        Ok(()) => return,
                        Err(e) => e,
                    };
                    effs =
                        match try_fold_reflexive_if_previous(&mut out[prev_sentence_start..], effs)
                        {
                            Ok(()) => return,
                            Err(e) => e,
                        };
                    effs = match try_fold_non_aura_entry_followup(
                        &mut out[prev_sentence_start..],
                        effs,
                    ) {
                        Ok(()) => return,
                        Err(e) => e,
                    };
                    effs = match try_fold_choose_branch_cant_be_regenerated(
                        &mut out[prev_sentence_start..],
                        effs,
                    ) {
                        Ok(()) => return,
                        Err(e) => e,
                    };
                    effs = match try_fold_branch_chosen_player_followup(
                        &mut out[prev_sentence_start..],
                        slice,
                        effs,
                    ) {
                        Ok(()) => return,
                        Err(e) => e,
                    };
                }
                if slice_has_creature_type_of_your_choice(slice)
                    && !effects_already_prompt_creature_type(&effs)
                {
                    effs.insert(
                        0,
                        Effect::PromptChoice {
                            chooser: PlayerRef::You,
                            kind: crate::v2::ir::ChoiceKind::ChooseCharacteristic(
                                crate::v2::ir::CharacteristicKind::CreatureType,
                            ),
                        },
                    );
                }
                prev_sentence_start = out.len();
                if let Some((expr, _)) = pending_count_x.take() {
                    if effs.is_empty() {
                        out.extend(effs);
                    } else {
                        out.push(Effect::BindVariable {
                            var: VarName::X,
                            expr,
                            body: effs,
                        });
                    }
                } else {
                    out.extend(effs);
                }
            }
            Err(e) => errors.push(e),
        }
    };
    let mut cur_start = 0usize;
    for (idx, tok) in toks.iter().enumerate() {
        let is_domain_dot = matches!(tok.kind, TokenKind::Period)
            && toks.get(idx + 1).is_some_and(|next| {
                next.span.start == tok.span.end
                    && matches!(next.kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("com"))
            });
        let is_ellipsis_dot = matches!(tok.kind, TokenKind::Period)
            && (matches!(toks.get(idx + 1).map(|t| &t.kind), Some(TokenKind::Period))
                || (idx > 0 && matches!(toks[idx - 1].kind, TokenKind::Period)));
        let is_period =
            (matches!(tok.kind, TokenKind::Period) && !is_domain_dot && !is_ellipsis_dot)
                || (matches!(tok.kind, TokenKind::Bang)
                    && toks.get(idx + 1).is_some_and(|next| {
                        matches!(
                            next.kind,
                            TokenKind::Word(w)
                                if w.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                                    && SENTENCE_STARTERS.contains(&w)
                        )
                    }));
        let is_sentence_ending_quote = matches!(tok.kind, TokenKind::Quoted(q) if q.trim_end().ends_with('.'))
            && toks.get(idx + 1).is_some_and(|next| {
                matches!(
                    next.kind,
                    TokenKind::Word(w)
                        if w.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                            && SENTENCE_STARTERS.contains(&w)
                )
            });
        if is_period || is_sentence_ending_quote {
            let end_idx = if is_period { idx } else { idx + 1 };
            if end_idx > cur_start {
                parse_slice(&toks[cur_start..end_idx]);
            }
            cur_start = idx + 1;
        }
    }
    if cur_start < toks.len() {
        parse_slice(&toks[cur_start..]);
    }
    if let Some((fof_state, header_span)) = pending_friend_or_foe {
        match fof_state {
            Some(friend_body) => out.push(Effect::FriendOrFoe {
                friend_body,
                foe_body: Vec::new(),
            }),
            None => errors.push(ParseError {
                span: header_span,
                stage: ParseStage::Effect,
                message: "unclosed `choose friend or foe` sentence without friend/foe follow-up"
                    .to_string(),
                text: body
                    .get(header_span.start..header_span.end)
                    .unwrap_or(body)
                    .to_string(),
            }),
        }
    }
    if let Some((expr, start_idx, span)) = pending_standalone_x {
        if start_idx < out.len() && (allow_external_x || effects_reference_var_x(&out[start_idx..]))
        {
            let bound_body = out.split_off(start_idx);
            out.push(Effect::BindVariable {
                var: VarName::X,
                expr,
                body: bound_body,
            });
        } else if allow_external_x && !out.is_empty() {
            let bound_body = std::mem::take(&mut out);
            out.push(Effect::BindVariable {
                var: VarName::X,
                expr,
                body: bound_body,
            });
        } else if allow_external_x {
            out.push(Effect::DefineVariable {
                var: VarName::X,
                expr,
            });
        } else {
            errors.push(ParseError {
                span,
                stage: ParseStage::Effect,
                message: "standalone `X is` sentence without matching X reference".to_string(),
                text: body.get(span.start..span.end).unwrap_or(body).to_string(),
            });
        }
    }
    if let Some((domain, start_idx, span)) = pending_repeat_domain {
        if start_idx < out.len() {
            let repeated = out.split_off(start_idx);
            out.push(Effect::ForEach {
                over: domain,
                body: repeated,
            });
        } else {
            errors.push(ParseError {
                span,
                stage: ParseStage::Effect,
                message: "dangling `repeat the following process` sentence".to_string(),
                text: body.get(span.start..span.end).unwrap_or(body).to_string(),
            });
        }
    }
    if let Some((_, span)) = pending_type_order {
        errors.push(ParseError {
            span,
            stage: ParseStage::Effect,
            message: "dangling `choose an order for` sentence".to_string(),
            text: body.get(span.start..span.end).unwrap_or(body).to_string(),
        });
    }
    if let Some((_, span)) = pending_count_x {
        errors.push(ParseError {
            span,
            stage: ParseStage::Effect,
            message: "dangling `count the number of` sentence".to_string(),
            text: body.get(span.start..span.end).unwrap_or(body).to_string(),
        });
    }
    // Fold a follow-up coin-flip result branch (`If you win/lose the flip, ...`) into a
    // preceding `For each <object>, flip a coin.` loop when the loop body flips a coin
    // (e.g. Fighting Chance).
    let mut i = 0;
    while i + 1 < out.len() {
        let should_fold = matches!(
            (&out[i], &out[i + 1]),
            (
                Effect::ForEach {
                    over: ForEachDomain::Object(_),
                    body,
                },
                Effect::BranchCondition {
                    condition: crate::v2::ir::ConditionExpr::PlayerCheck {
                        kind: crate::v2::ir::PlayerConditionKind::WonCoinFlip
                            | crate::v2::ir::PlayerConditionKind::LostCoinFlip,
                        ..
                    }
                    | crate::v2::ir::ConditionExpr::Flag(crate::v2::ir::ConditionFlag::WonCoinFlip),
                    ..
                }
            ) if body.iter().any(|e| matches!(
                e,
                Effect::MutatePlayer {
                    mutation: PlayerMutation::Action(PlayerActionKind::FlipCoin),
                    ..
                }
            ))
        );
        if should_fold {
            let branch = out.remove(i + 1);
            if let Effect::ForEach { body, .. } = &mut out[i] {
                body.push(branch);
            }
        } else {
            i += 1;
        }
    }
    if errors.is_empty() {
        Ok(out)
    } else {
        Err(errors)
    }
}

/// Parse one complete effect sentence from a [`TokenStream`] (strictly fail-closed).
pub fn parse_effect_sentence(ts: &mut TokenStream<'_>) -> PResult<Vec<Effect>> {
    // Strip trailing period on slice boundaries if present
    let end_trim = if matches!(ts.tokens.last().map(|t| &t.kind), Some(TokenKind::Period)) {
        ts.tokens.len() - 1
    } else {
        ts.tokens.len()
    };
    let mut ts_inner = ts.sub_stream(&ts.tokens[ts.pos..end_trim], ParseStage::Effect);
    let effects = parse_sentence_top(&mut ts_inner)?;
    ts_inner.expect_eof()?;
    ts.commit_substream_eof(ts.tokens.len(), &ts_inner);
    Ok(effects)
}

fn parse_sentence_top(ts: &mut TokenStream<'_>) -> PResult<Vec<Effect>> {
    // `if a triggered ability of <subj> triggers, (that ability|it) triggers an additional time`
    // (e.g. `Lwaxana Troi, Charming Guest`, inside `For as long as ~ remains tapped, ...`)
    {
        let tcp = ts.checkpoint();
        if ts.eat_phrase(&["if", "a", "triggered", "ability", "of"])
            && let Ok(subject) = try_parse(ts, parse_subject_ref)
            && ts.eat_word("triggers")
            && ts.eat_comma()
            && ts.eat_any_phrase(&[
                &["that", "ability", "triggers", "an", "additional", "time"],
                &["it", "triggers", "an", "additional", "time"],
            ])
        {
            return Ok(vec![Effect::ApplyContinuous {
                effect: Box::new(crate::v2::ir::StaticAbility::SubjectRule {
                    subject,
                    rule: crate::v2::ir::SubjectStaticRule::TriggersAdditionalTime,
                    condition: None,
                }),
                duration: Duration::Instant,
            }]);
        }
        ts.restore(tcp);
    }
    // `On a <N> or (higher|lower), <effect>` (`Lobe Lobber`, `Mad Science Fair Project`)
    {
        let ocp = ts.checkpoint();
        if ts.eat_phrase(&["on", "a"])
            && let Some(n) = ts.next_number(false)
            && ts.eat_word("or")
        {
            let op_opt = if ts.eat_word("higher") {
                Some(crate::ast::CompareOp::Ge)
            } else if ts.eat_word("lower") {
                Some(crate::ast::CompareOp::Le)
            } else {
                None
            };
            if let Some(op) = op_opt
                && ts.eat_comma()
                && let Ok(then_body) = try_parse(ts, parse_sentence_top)
                && !then_body.is_empty()
            {
                return Ok(vec![Effect::BranchCondition {
                    condition: crate::v2::ir::ConditionExpr::Compare {
                        lhs: Box::new(ValueExpr::PriorActionCount(
                            crate::v2::ir::PriorActionKind::DieRollResult,
                        )),
                        op,
                        rhs: Box::new(ValueExpr::Const(n)),
                    },
                    then_body,
                    else_body: Vec::new(),
                }]);
            }
        }
        ts.restore(ocp);
    }
    // Strip optional Saga chapter flavor/ability word prefix (`Word ... --`) OR Pawprint modal prefix (`{P}+ --`)
    {
        let aw_cp = ts.checkpoint();
        let mut sym_count = 0usize;
        while matches!(
            ts.peek().map(|t| &t.kind),
            Some(TokenKind::Mana(crate::v2::ir::ManaSymbol::Pawprint))
        ) {
            ts.next_tok();
            sym_count += 1;
        }
        if !(sym_count >= 1 && ts.eat_em_dash()) {
            ts.restore(aw_cp);
            let mut word_count = 0usize;
            let mut found_dash = false;
            while word_count < 4 {
                match ts.peek().map(|t| &t.kind) {
                    Some(TokenKind::Word(_)) => {
                        ts.next_tok();
                        word_count += 1;
                    }
                    Some(TokenKind::EmDash) if word_count >= 1 => {
                        ts.next_tok();
                        found_dash = true;
                        break;
                    }
                    _ => break,
                }
            }
            if !found_dash {
                ts.restore(aw_cp);
            }
        }
    }
    // Strip optional leading `Then [,]`, `Also [,]`, `Simultaneously [,]`, or `Instead [,]` sequential/replacement connector
    // Preserve `simultaneously` before `planeswalk(s)` so `PlayerMutation::PlaneswalkTo { simultaneous: true, .. }` captures it.
    let preserve_simultaneous = ts.peek_phrase(&["simultaneously", "planeswalk"])
        || ts.peek_phrase(&["simultaneously", "planeswalks"]);
    if ts.eat_any_word(&["then", "also"])
        || (!preserve_simultaneous && ts.eat_word("simultaneously"))
    {
        let _ = ts.eat_comma();
    }
    if let Some(effs) = sentence_ext::try_parse_whichever_is_greater_sentence(ts) {
        return Ok(effs);
    }
    if !ts.peek_phrase(&["instead", "of"]) && ts.eat_word("instead") {
        let _ = ts.eat_comma();
        let _ = ts.eat_word("only");
        let body = parse_sentence_top(ts)?;
        return Ok(vec![Effect::ReplacePrevious(body)]);
    }
    // `As a team, <sentence>` (co-op PvE `Event` cards)
    if ts.eat_phrase(&["as", "a", "team"]) && ts.eat_comma() {
        let body = parse_sentence_top(ts)?;
        return Ok(vec![Effect::AsATeam(body)]);
    }
    // CR 702.179: `Max speed is <N>` (`Start Your Engines!`)
    {
        let mcp = ts.checkpoint();
        if ts.eat_phrase(&["max", "speed", "is"])
            && let Some(n) = ts.next_number(false)
            && let Ok(cap) = u8::try_from(n)
        {
            return Ok(vec![Effect::ApplyContinuous {
                effect: Box::new(StaticAbility::MaxSpeed(cap)),
                duration: Duration::Permanent,
            }]);
        }
        ts.restore(mcp);
    }
    // `Each blank roll of the planar die is a {CHAOS} roll [until ...]` (`Chaotic Aether`)
    {
        let pcp = ts.checkpoint();
        if ts.eat_phrase(&[
            "each", "blank", "roll", "of", "the", "planar", "die", "is", "a",
        ]) && matches!(
            ts.peek().map(|t| &t.kind),
            Some(TokenKind::Mana(crate::v2::ir::ManaSymbol::Chaos))
        ) {
            ts.next_tok();
            if ts.eat_word("roll") {
                let dur =
                    subject_combat::parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
                return Ok(vec![Effect::ApplyContinuous {
                    effect: Box::new(StaticAbility::PlanarDieBlankIsChaos),
                    duration: dur,
                }]);
            }
        }
        ts.restore(pcp);
    }
    // `Each of <subj>'s chaos abilities triggers` / `<subj>'s chaos ability/abilities trigger(s)` (`Pools of Becoming`)
    {
        let pcp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &[
                "each",
                "of",
                "the",
                "revealed",
                "cards'",
                "chaos",
                "abilities",
                "triggers",
            ],
            &[
                "each",
                "of",
                "the",
                "revealed",
                "cards'",
                "chaos",
                "abilities",
                "trigger",
            ],
            &[
                "each",
                "of",
                "those",
                "cards'",
                "chaos",
                "abilities",
                "triggers",
            ],
            &[
                "each",
                "of",
                "those",
                "cards'",
                "chaos",
                "abilities",
                "trigger",
            ],
            &[
                "each",
                "of",
                "the",
                "revealed",
                "planes'",
                "chaos",
                "abilities",
                "triggers",
            ],
            &[
                "each",
                "of",
                "those",
                "planes'",
                "chaos",
                "abilities",
                "triggers",
            ],
        ]) {
            return Ok(vec![mutate_player(
                PlayerRef::You,
                PlayerMutation::TriggerChaosOn {
                    target: Box::new(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::ThoseCards)),
                },
                Duration::Instant,
            )]);
        }
        let _ = ts.eat_phrase(&["each", "of"]);
        if let Ok(target) = try_parse(ts, parse_subject_ref)
            && ts.eat_any_phrase(&[
                &["'s", "chaos", "abilities", "triggers"],
                &["'s", "chaos", "abilities", "trigger"],
                &["'s", "chaos", "ability", "triggers"],
                &["'", "chaos", "abilities", "triggers"],
                &["'", "chaos", "abilities", "trigger"],
                &["chaos", "abilities", "triggers"],
                &["chaos", "abilities", "trigger"],
            ])
        {
            return Ok(vec![mutate_player(
                PlayerRef::You,
                PlayerMutation::TriggerChaosOn {
                    target: Box::new(target),
                },
                Duration::Instant,
            )]);
        }
        ts.restore(pcp);
    }
    {
        let xcp = ts.checkpoint();
        if ts.eat_phrase(&["x", "can't", "be"]) {
            if ts.next_number(false) == Some(0) {
                return Ok(vec![player_action(
                    PlayerRef::You,
                    PlayerActionKind::XCantBeZero,
                    Duration::Instant,
                )]);
            }
            if ts.eat_phrase(&["greater", "than"]) {
                let bound_opt =
                    if ts.eat_phrase(&["the", "number", "of", "players", "in", "the", "game"]) {
                        Some(crate::v2::ir::ValueExpr::Add(
                            Box::new(crate::v2::ir::ValueExpr::OpponentsCount),
                            Box::new(crate::v2::ir::ValueExpr::Const(1)),
                        ))
                    } else {
                        try_parse(ts, parse_value_expr).ok()
                    };
                if let Some(bound) = bound_opt {
                    return Ok(vec![mutate_player(
                        PlayerRef::You,
                        PlayerMutation::XMaxBound(bound),
                        Duration::Instant,
                    )]);
                }
            }
        }
        ts.restore(xcp);
    }
    if ts.eat_phrase(&["the", "game", "is", "a", "draw"]) {
        return Ok(vec![mutate_player(
            PlayerRef::You,
            PlayerMutation::GameIsDraw,
            Duration::Instant,
        )]);
    }
    {
        let lcp = ts.checkpoint();
        if ts.eat_word("the")
            && ts
                .next_quoted()
                .is_some_and(|q| q.eq_ignore_ascii_case("legend rule"))
            && ts.eat_phrase(&["doesn't", "apply"])
        {
            let filter = if ts.eat_word("to") {
                if ts.eat_any_word(&["them", "it"]) {
                    None
                } else {
                    opt(ts, parse_object_filter)
                }
            } else {
                None
            };
            let dur = crate::v2::clause::subject_verbs::parse_trailing_duration(ts)
                .unwrap_or(Duration::Permanent);
            return Ok(vec![apply_continuous(
                StaticAbility::LegendRuleDoesntApply(filter),
                dur,
            )]);
        }
        ts.restore(lcp);
    }
    if ts.eat_phrase(&[
        "you", "may", "choose", "the", "same", "mode", "more", "than", "once",
    ]) {
        return Ok(vec![player_action(
            PlayerRef::You,
            PlayerActionKind::ChooseSameModeMultiple,
            Duration::Instant,
        )]);
    }
    {
        let scp = ts.checkpoint();
        if ts.eat_phrase(&["spend", "only"]) {
            let mut colors = crate::ast::ColorMask::EMPTY;
            loop {
                let ccp = ts.checkpoint();
                if !colors.is_empty() {
                    let had_comma = ts.eat_comma();
                    let had_conj = ts.eat_any_word(&["and/or", "or", "and"]);
                    if !had_comma && !had_conj {
                        ts.restore(ccp);
                        break;
                    }
                }
                if let Some(w) = ts.peek_word()
                    && let Some(c) = lookup_color(&w.to_ascii_lowercase())
                {
                    ts.next_word();
                    colors = colors.union(c);
                    continue;
                }
                ts.restore(ccp);
                break;
            }
            if !colors.is_empty() && ts.eat_phrase(&["mana", "on", "x"]) {
                return Ok(vec![mutate_player(
                    PlayerRef::You,
                    PlayerMutation::ManaRule(ManaRuleKind::SpendOnlyColorOnX(colors)),
                    Duration::Instant,
                )]);
            }
        }
        ts.restore(scp);
    }
    if ts.eat_phrase(&["do", "this", "only", "once", "each", "turn"]) {
        return Ok(vec![Effect::RestrictionNote(
            crate::v2::ir::EffectRestrictionNote::DoThisOnlyOnceEachTurn,
        )]);
    }
    if ts.eat_phrase(&[
        "the",
        "flashback",
        "cost",
        "is",
        "equal",
        "to",
        "its",
        "mana",
        "cost",
    ]) {
        return Ok(vec![player_action(
            PlayerRef::You,
            PlayerActionKind::FlashbackCostEqualsManaCost,
            Duration::UntilEndOfTurn,
        )]);
    }
    if let Ok(extra) = try_parse(ts, |s| {
        let res = player_actions::parse_extra_sentence_effect(s)?;
        s.expect_eof()?;
        Ok(res)
    }) {
        return Ok(extra);
    }
    if let Ok(ext) = try_parse(ts, |s| {
        let res = restrictions::parse_extra_restriction_or_cost_sentence(s)?;
        s.expect_eof()?;
        Ok(res)
    }) {
        return Ok(ext);
    }
    if let Ok(ext) = try_parse(ts, |s| {
        let res = sentence_ext::parse_leading_sentence_ext(s)?;
        s.expect_eof()?;
        Ok(res)
    }) {
        return Ok(ext);
    }
    if let Ok(ext) = try_parse(ts, |s| {
        let res = exotic_patterns::parse_exotic_leading_sentence(s)?;
        s.expect_eof()?;
        Ok(res)
    }) {
        return Ok(ext);
    }

    // 0. `, where X is [less than or equal to | at most] <ValueExpr>` binder (supports BOTH trailing and mid-sentence `, where X is <expr>, <rest>`, plus `"..., " where X is`)
    if let Some((body_end, expr_start)) = find_where_x_is(ts.tokens, ts.pos) {
        let body_slice = &ts.tokens[ts.pos..body_end];
        let after_where = &ts.tokens[expr_start..];
        let mut expr_ts = ts.sub_stream(after_where, ParseStage::Effect);
        let is_max_bound =
            expr_ts.eat_any_phrase(&[&["less", "than", "or", "equal", "to"], &["at", "most"]]);
        if let Ok(x_expr) = parse_value_expr(&mut expr_ts) {
            if expr_ts.is_eof() {
                let mut body_ts = ts.sub_stream(body_slice, ParseStage::Effect);
                let body = parse_sentence_top(&mut body_ts)?;
                body_ts.expect_eof()?;
                if !body.is_empty() {
                    ts.commit_substream_eof(ts.tokens.len(), &body_ts);
                    if is_max_bound {
                        let mut out = vec![mutate_player(
                            PlayerRef::You,
                            PlayerMutation::XMaxBound(x_expr),
                            Duration::Instant,
                        )];
                        out.extend(body);
                        return Ok(out);
                    }
                    return Ok(wrap_bind_var_x_preserving_prior_action(x_expr, body));
                }
            }
            if expr_ts.eat_comma() && !expr_ts.is_eof() {
                let mut combined = Vec::with_capacity(body_slice.len() + 1 + after_where.len());
                combined.extend_from_slice(body_slice);
                combined.push(after_where[expr_ts.pos - 1].clone());
                combined.extend_from_slice(&after_where[expr_ts.pos..]);
                let mut body_ts = ts.sub_stream(&combined, ParseStage::Effect);
                if let Ok(body) = parse_sentence_top(&mut body_ts)
                    && body_ts.is_eof()
                    && !body.is_empty()
                {
                    ts.commit_substream_eof(ts.tokens.len(), &body_ts);
                    if is_max_bound {
                        let mut out = vec![mutate_player(
                            PlayerRef::You,
                            PlayerMutation::XMaxBound(x_expr),
                            Duration::Instant,
                        )];
                        out.extend(body);
                        return Ok(out);
                    }
                    return Ok(wrap_bind_var_x_preserving_prior_action(x_expr, body));
                }
            }
        }
    }

    // 1. Villainous choice frame: `<player> face(s) a villainous choice -- <opt1>, or <opt2>`
    //    Handled BEFORE any `, then` or `and` splitting so `, then ...` stays strictly inside Option 2!
    if let Some(vc) = opt(ts, parse_villainous_choice) {
        return Ok(vec![vc]);
    }

    // 2. Leading `When you do, <effect>` (reflexive trigger),
    //    `When it regenerates this way, <effect>` (CR 701.15a / CR 603.7 delayed trigger),
    //    AND dedicated delayed triggers (`When excess damage is dealt`, `When damage is prevented`, `When you remove a counter`)
    //    AND `When/Whenever <trigger_header>, <effect>` / `When <player> next <trigger_event> [this turn], <effect>`
    if ts.eat_phrase(&["when", "you", "do"]) && ts.eat_comma() {
        let body = parse_sentence_top(ts)?;
        return Ok(vec![Effect::ReflexiveTrigger(body)]);
    }
    if ts.eat_phrase(&["when", "it", "regenerates", "this", "way"]) && ts.eat_comma() {
        let body = parse_sentence_top(ts)?;
        return Ok(vec![Effect::DelayedTrigger {
            trigger: DelayedTriggerKind::Event(crate::v2::ir::TriggerSpec {
                events: vec![crate::v2::ir::TriggerEvent::SubjectState {
                    subject: SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It),
                    event: crate::v2::ir::SubjectTriggerKind::Regenerates,
                }],
                intervening_if: None,
                trigger_time_cond: None,
            }),
            body,
        }]);
    }
    {
        let dcp = ts.checkpoint();
        if ts.eat_any_word(&["when", "whenever"]) {
            if ts.eat_phrase(&["excess", "damage", "is", "dealt"]) {
                let target = if ts.eat_word("to") {
                    try_parse(ts, parse_subject_ref).ok().map(Box::new)
                } else {
                    None
                };
                if ts.eat_phrase(&["this", "way"])
                    && ts.eat_comma()
                    && let Ok(body) = try_parse(ts, parse_sentence_top)
                    && !body.is_empty()
                {
                    return Ok(vec![Effect::DelayedTrigger {
                        trigger: DelayedTriggerKind::WhenExcessDamageDealt { target },
                        body,
                    }]);
                }
            }
            ts.restore(dcp);
            if ts.eat_any_word(&["when", "whenever"])
                && ts.eat_any_phrase(&[
                    &["damage", "is", "prevented", "this", "way"],
                    &[
                        "one",
                        "or",
                        "more",
                        "damage",
                        "is",
                        "prevented",
                        "this",
                        "way",
                    ],
                ])
                && ts.eat_comma()
                && let Ok(body) = try_parse(ts, parse_sentence_top)
                && !body.is_empty()
            {
                return Ok(vec![Effect::DelayedTrigger {
                    trigger: DelayedTriggerKind::WhenDamagePrevented,
                    body,
                }]);
            }
            ts.restore(dcp);
            if ts.eat_any_word(&["when", "whenever"])
                && ts.eat_any_phrase(&[
                    &["you", "remove", "a", "counter"],
                    &["one", "or", "more", "counters", "are", "removed"],
                    &["a", "counter", "is", "removed"],
                ])
            {
                let fcp = ts.checkpoint();
                let mut source = None;
                if ts.eat_word("from") {
                    if let Ok(src) = try_parse(ts, parse_subject_ref) {
                        source = Some(Box::new(src));
                    } else {
                        ts.restore(fcp);
                    }
                }
                if ts.eat_phrase(&["this", "way"])
                    && ts.eat_comma()
                    && let Ok(body) = try_parse(ts, parse_sentence_top)
                    && !body.is_empty()
                {
                    return Ok(vec![Effect::DelayedTrigger {
                        trigger: DelayedTriggerKind::WhenCounterRemovedThisWay { source },
                        body,
                    }]);
                }
            }
        }
        ts.restore(dcp);
    }
    if ts
        .peek_word()
        .is_some_and(|w| w.eq_ignore_ascii_case("when") || w.eq_ignore_ascii_case("whenever"))
    {
        let wcp = ts.checkpoint();
        let hdr_start = ts.pos;
        if let Ok(mut trig) = try_parse(ts, parse_trigger_header) {
            let hdr_end = ts.pos;
            let scoped_dur = if hdr_end >= hdr_start + 2
                && matches!(
                    ts.tokens[hdr_end - 2].kind,
                    TokenKind::Word(w) if w.eq_ignore_ascii_case("this")
                ) {
                match ts.tokens[hdr_end - 1].kind {
                    TokenKind::Word(w) if w.eq_ignore_ascii_case("turn") => {
                        Some(Duration::UntilEndOfTurn)
                    }
                    TokenKind::Word(w) if w.eq_ignore_ascii_case("combat") => {
                        Some(Duration::UntilEndOfCombat)
                    }
                    _ => None,
                }
            } else {
                None
            };
            if ts.eat_comma() {
                let body_starts_with_if =
                    ts.peek_word().is_some_and(|w| w.eq_ignore_ascii_case("if"));
                if let Ok(mut body) = try_parse(ts, parse_sentence_top) {
                    crate::v2::trigger::hoist_leading_intervening_if(
                        &mut trig,
                        &mut body,
                        body_starts_with_if,
                    );
                    let delayed = Effect::DelayedTrigger {
                        trigger: DelayedTriggerKind::Event(trig),
                        body,
                    };
                    return Ok(vec![match scoped_dur {
                        Some(duration) => Effect::ScopedDuration {
                            duration,
                            body: vec![delayed],
                        },
                        None => delayed,
                    }]);
                }
            }
        }
        ts.restore(wcp);
        // `When you roll a natural <N>, <body>`
        if ts.eat_phrase(&["when", "you", "roll", "a", "natural"])
            && let Some(n) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
            && !body.is_empty()
        {
            return Ok(vec![Effect::DelayedTrigger {
                trigger: DelayedTriggerKind::Event(crate::v2::ir::TriggerSpec {
                    events: vec![crate::v2::ir::TriggerEvent::RolledNaturalDie {
                        player: PlayerRef::You,
                        value: n,
                    }],
                    intervening_if: None,
                    trigger_time_cond: None,
                }),
                body,
            }]);
        }
        ts.restore(wcp);
        // `When its power becomes <N> this way, <body>`
        if ts.eat_phrase(&["when", "its", "power", "becomes"])
            && let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["this", "way"])
            && ts.eat_comma()
            && let Ok(body) = try_parse(ts, parse_sentence_top)
            && !body.is_empty()
        {
            return Ok(vec![Effect::DelayedTrigger {
                trigger: DelayedTriggerKind::WhenStatBecomesThisWay {
                    subject: Box::new(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It)),
                    stat: crate::ast::StatKind::Power,
                    value: crate::v2::ir::ValueExpr::Const(n),
                },
                body,
            }]);
        }
        ts.restore(wcp);
        // `When <player> next <trigger_event> [this turn | this combat], <body>`
        let when_span = ts.current_span();
        if ts.eat_word("when") {
            let player_start = ts.pos;
            if let Ok(player) = try_parse(ts, parse_player_ref) {
                let player_end = ts.pos;
                if ts.eat_word("next") {
                    for comma_idx in (ts.pos..ts.tokens.len())
                        .filter(|&k| matches!(ts.tokens[k].kind, TokenKind::Comma))
                    {
                        if comma_idx <= ts.pos {
                            continue;
                        }
                        let mut ev_end = comma_idx;
                        let mut scoped_dur = None;
                        if ev_end >= ts.pos + 2
                            && matches!(
                                ts.tokens[ev_end - 2].kind,
                                TokenKind::Word(w) if w.eq_ignore_ascii_case("this")
                            )
                        {
                            match ts.tokens[ev_end - 1].kind {
                                TokenKind::Word(w) if w.eq_ignore_ascii_case("turn") => {
                                    scoped_dur = Some(Duration::UntilEndOfTurn);
                                    ev_end -= 2;
                                }
                                TokenKind::Word(w) if w.eq_ignore_ascii_case("combat") => {
                                    scoped_dur = Some(Duration::UntilEndOfCombat);
                                    ev_end -= 2;
                                }
                                _ => {}
                            }
                        }
                        if ev_end <= ts.pos {
                            continue;
                        }
                        let mut synth =
                            Vec::with_capacity(1 + (player_end - player_start) + (ev_end - ts.pos));
                        synth.push(Token {
                            kind: TokenKind::Word("Whenever"),
                            span: when_span,
                        });
                        synth.extend_from_slice(&ts.tokens[player_start..player_end]);
                        synth.extend_from_slice(&ts.tokens[ts.pos..ev_end]);
                        let mut ev_ts = ts.sub_stream(&synth, ParseStage::Trigger);
                        if let Ok(mut trig) = try_parse(&mut ev_ts, parse_trigger_header)
                            && ev_ts.is_eof()
                            && !trig.events.is_empty()
                        {
                            let body_cp = ts.checkpoint();
                            ts.commit_substream_eof(comma_idx + 1, &ev_ts);
                            if let Ok(body) = try_parse(ts, parse_sentence_top)
                                && !body.is_empty()
                            {
                                let trigger = if trig.events.len() == 1 {
                                    DelayedTriggerKind::NextAction {
                                        player,
                                        event: Box::new(trig.events.remove(0)),
                                    }
                                } else {
                                    DelayedTriggerKind::Event(trig)
                                };
                                let delayed = Effect::DelayedTrigger { trigger, body };
                                return Ok(vec![match scoped_dur {
                                    Some(duration) => Effect::ScopedDuration {
                                        duration,
                                        body: vec![delayed],
                                    },
                                    None => delayed,
                                }]);
                            }
                            ts.restore(body_cp);
                        }
                    }
                }
            }
        }
        ts.restore(wcp);
    }
    if ts.eat_word("otherwise") && ts.eat_comma() {
        let body = parse_sentence_top(ts)?;
        return Ok(vec![Effect::IfPrevious {
            succeeded: false,
            body,
        }]);
    }
    {
        let icp = ts.checkpoint();
        const IF_PREV_FALSE: &[&[&str]] = &[
            &["if", "no", "one", "does"],
            &["if", "no", "player", "does"],
            &["if", "you", "don't", "cast", "it"],
            &["if", "you", "don't", "play", "it"],
            &["if", "you", "didn't", "cast", "it"],
            &["if", "you", "didn't", "play", "it"],
            &["if", "you", "didn't", "create", "a", "token", "this", "way"],
            &["if", "you", "don't", "draw", "a", "card", "this", "way"],
            &["if", "you", "didn't", "draw", "a", "card", "this", "way"],
            &["if", "you", "don't", "draw", "cards", "this", "way"],
            &["if", "you", "didn't", "draw", "cards", "this", "way"],
            &["if", "you", "don't", "copy", "a", "spell", "this", "way"],
            &["if", "you", "didn't", "copy", "a", "spell", "this", "way"],
            &[
                "if", "you", "don't", "or", "can't", "make", "an", "exchange",
            ],
            &["if", "you", "can't", "make", "an", "exchange"],
            &["if", "you", "don't", "make", "an", "exchange"],
            &["if", "it", "doesn't"],
        ];
        if ts.eat_any_phrase(IF_PREV_FALSE) && ts.eat_comma() {
            let body = parse_sentence_top(ts)?;
            return Ok(vec![Effect::IfPrevious {
                succeeded: false,
                body,
            }]);
        }
        ts.restore(icp);
        const IF_PREV_TRUE: &[&[&str]] = &[
            &["if", "it", "does"],
            &[
                "if",
                "those",
                "permanents",
                "are",
                "exchanged",
                "this",
                "way",
            ],
            &["if", "control", "is", "exchanged", "this", "way"],
            &[
                "if", "you", "draw", "one", "or", "more", "cards", "this", "way",
            ],
            &[
                "if", "you", "drew", "one", "or", "more", "cards", "this", "way",
            ],
            &["if", "you", "draw", "a", "card", "this", "way"],
        ];
        if ts.eat_any_phrase(IF_PREV_TRUE) && ts.eat_comma() {
            let body = parse_sentence_top(ts)?;
            return Ok(vec![Effect::IfPrevious {
                succeeded: true,
                body,
            }]);
        }
        ts.restore(icp);
    }
    {
        let cp = ts.checkpoint();
        if ts.eat_word("if") && opt(ts, parse_player_ref).is_some() {
            let succeeded = if ts.eat_any_word(&["do", "does", "pay", "pays"]) {
                Some(true)
            } else if ts.eat_any_word(&["don't", "doesn't", "can't", "didn't"]) {
                let _ = ts.eat_word("pay");
                Some(false)
            } else {
                None
            };
            if let Some(ok) = succeeded {
                let extra_or_cond = if ts.eat_phrase(&["or", "if"]) {
                    opt(ts, parse_condition)
                } else {
                    None
                };
                let extra_and_cond = if extra_or_cond.is_none()
                    && (ts.eat_phrase(&["and", "if"]) || ts.eat_word("and"))
                {
                    opt(ts, parse_condition)
                } else {
                    None
                };
                if ts.eat_comma() {
                    let body = parse_sentence_top(ts)?;
                    if let Some(or_c) = extra_or_cond {
                        return Ok(vec![Effect::BranchCondition {
                            condition: or_c,
                            then_body: body.clone(),
                            else_body: vec![Effect::IfPrevious {
                                succeeded: ok,
                                body,
                            }],
                        }]);
                    }
                    if let Some(and_c) = extra_and_cond {
                        return Ok(vec![Effect::IfPrevious {
                            succeeded: ok,
                            body: vec![Effect::BranchCondition {
                                condition: and_c,
                                then_body: body,
                                else_body: Vec::new(),
                            }],
                        }]);
                    }
                    return Ok(vec![Effect::IfPrevious {
                        succeeded: ok,
                        body,
                    }]);
                }
            }
        }
        ts.restore(cp);
    }

    // 3. Mana spend rider: `If/When [any of] (that|this) mana is spent [to cast | on] <spell_flt>, <rider>` OR `(If|When) you spend (this|that) mana to cast <spell_flt>, <rider>`
    const MANA_RIDER_PREFIXES: &[&[&str]] = &[
        &[
            "if", "any", "of", "that", "mana", "is", "spent", "to", "cast",
        ],
        &["if", "any", "of", "that", "mana", "is", "spent", "on"],
        &[
            "if", "any", "of", "this", "mana", "is", "spent", "to", "cast",
        ],
        &["if", "any", "of", "this", "mana", "is", "spent", "on"],
        &["if", "that", "mana", "is", "spent", "to", "cast"],
        &["if", "that", "mana", "is", "spent", "on"],
        &["if", "this", "mana", "is", "spent", "to", "cast"],
        &["if", "this", "mana", "is", "spent", "on"],
        &["when", "that", "mana", "is", "spent", "to", "cast"],
        &["when", "that", "mana", "is", "spent", "on"],
        &["when", "this", "mana", "is", "spent", "to", "cast"],
        &["when", "this", "mana", "is", "spent", "on"],
        &["when", "you", "spend", "this", "mana", "to", "cast"],
        &["if", "you", "spend", "this", "mana", "to", "cast"],
        &["if", "you", "spend", "that", "mana", "to", "cast"],
    ];
    if ts.eat_any_phrase(MANA_RIDER_PREFIXES) {
        let spell_filter = if ts.eat_phrase(&["your", "commander"]) {
            ObjectFilter {
                controller: Some(crate::ast::ControllerRelation::You),
                flags: crate::v2::ir::FilterFlags::IS_COMMANDER,
                ..Default::default()
            }
        } else {
            parse_object_filter(ts)?
        };
        let _ = ts.eat_phrase(&["or", "activate", "an", "ability"]);
        let _ = ts.eat_phrase(&["this", "turn"]);
        if !ts.eat_comma() {
            return Err(ts.err("expected `,` after mana spend rider condition"));
        }
        let rider = parse_sentence_top(ts)?;
        return Ok(vec![mutate_player(
            PlayerRef::You,
            PlayerMutation::AddManaSpendRider {
                spell_filter,
                rider,
            },
            Duration::UntilEndOfTurn,
        )]);
    }

    // 4. Leading conditional: `If <cond>, <then_body> [instead]` OR `Unless <player> pays/pay <cost>, <body>`
    {
        let ucp = ts.checkpoint();
        if ts.eat_word("unless")
            && let Ok(payer) = try_parse(ts, parse_player_ref)
            && (ts.eat_word("pay") || ts.eat_word("pays"))
            && let Ok(cost) = try_parse(ts, parse_unless_cost)
            && ts.eat_comma()
        {
            let body = parse_sentence_top(ts)?;
            return Ok(vec![Effect::Unless {
                body,
                payer: Some(payer),
                cost: Some(cost),
                condition: None,
            }]);
        }
        ts.restore(ucp);
    }
    {
        let cp = ts.checkpoint();
        if ts.eat_word("if")
            && let Ok(cond) = try_parse(ts, parse_condition)
                .or_else(|_| try_parse(ts, exotic_patterns::parse_exotic_condition))
            && ts.eat_comma()
        {
            if let crate::v2::ir::ConditionExpr::Compare { lhs, .. } = &cond
                && let ValueExpr::PlayerStat {
                    player,
                    stat: crate::ast::PlayerStatKind::LifeTotal,
                } = lhs.as_ref()
            {
                let lcp = ts.checkpoint();
                if ts.eat_phrase(&["it", "becomes"])
                    && let Ok(val) = try_parse(ts, parse_value_expr)
                    && (ts.is_eof()
                        || matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Period)))
                {
                    let player = *player;
                    return Ok(vec![Effect::BranchCondition {
                        condition: cond,
                        then_body: vec![Effect::AdjustLife {
                            player,
                            amount: val,
                            op: crate::v2::ir::LifeOp::Set,
                        }],
                        else_body: Vec::new(),
                    }]);
                }
                ts.restore(lcp);
            }
            // Support trailing `instead` on conditional effects, while preserving full replacement sentences
            // (e.g. `If you win the flip, the next time ... deals double that damage instead`).
            let remaining = &ts.tokens[ts.pos..];
            let has_trailing_instead = remaining.last().is_some_and(
                |t| matches!(t.kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("instead")),
            );
            let then_body = if has_trailing_instead && remaining.len() > 1 {
                let mut sub = ts.sub_stream(&remaining[..remaining.len() - 1], ParseStage::Effect);
                if let Ok(inner) = parse_sentence_top(&mut sub)
                    && sub.is_eof()
                {
                    ts.commit_substream_eof(ts.tokens.len(), &sub);
                    vec![Effect::ReplacePrevious(inner)]
                } else {
                    parse_sentence_top(ts)?
                }
            } else {
                parse_sentence_top(ts)?
            };
            return Ok(vec![Effect::BranchCondition {
                condition: cond,
                then_body,
                else_body: Vec::new(),
            }]);
        }
        ts.restore(cp);
    }
    // `If <player> don't/doesn't/didn't <cost>, <body>` (fallback after real condition checks)
    {
        let cp = ts.checkpoint();
        if ts.eat_word("if")
            && let Ok(payer) = try_parse(ts, parse_player_ref)
            && ts.eat_any_word(&["don't", "doesn't", "didn't"])
            && let Ok(cost) = try_parse(ts, parse_unless_cost)
            && ts.eat_comma()
        {
            let body = parse_sentence_top(ts)?;
            return Ok(vec![Effect::IfDidntPay {
                player: payer,
                cost,
                body,
            }]);
        }
        ts.restore(cp);
    }

    {
        let cp = ts.checkpoint();
        let eoc_owner = if ts.eat_phrase(&["at", "this", "turn's", "next", "end", "of", "combat"]) {
            Some(crate::v2::ir::StepOwner::Next)
        } else if ts.eat_phrase(&["at", "the", "end", "of", "combat"])
            || ts.eat_phrase(&["at", "end", "of", "combat"])
        {
            Some(crate::v2::ir::StepOwner::ThatCombat)
        } else {
            None
        };
        if let Some(owner) = eoc_owner
            && ts.eat_comma()
        {
            let body = parse_sentence_top(ts)?;
            return Ok(vec![Effect::DelayedTrigger {
                trigger: DelayedTriggerKind::Step {
                    step: crate::ast::TurnStepAst::EndOfCombat,
                    owner,
                },
                body,
            }]);
        }
        ts.restore(cp);
    }
    // `At the beginning of each of your upkeeps for the rest of the game, <body>`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["at", "the", "beginning", "of"]) {
            let owner_opt = if ts.eat_phrase(&["each", "of", "your", "upkeeps"])
                || ts.eat_phrase(&["your", "upkeep"])
            {
                Some(crate::v2::ir::StepOwner::Your)
            } else if ts.eat_phrase(&["each", "player's", "upkeep"])
                || ts.eat_phrase(&["each", "upkeep"])
            {
                Some(crate::v2::ir::StepOwner::EachPlayer)
            } else {
                None
            };
            if let Some(owner) = owner_opt
                && ts.eat_phrase(&["for", "the", "rest", "of", "the", "game"])
                && ts.eat_comma()
            {
                let body = parse_sentence_top(ts)?;
                return Ok(vec![Effect::ScopedDuration {
                    duration: Duration::ForTheRestOfTheGame,
                    body: vec![Effect::DelayedTrigger {
                        trigger: DelayedTriggerKind::Step {
                            step: crate::ast::TurnStepAst::Upkeep,
                            owner,
                        },
                        body,
                    }],
                }]);
            }
        }
        ts.restore(cp);
    }
    // 5. Delayed trigger prefix: `At the beginning of <step>, <body>` or `When <event>, <body>`
    {
        let cp = ts.checkpoint();
        if ts.peek_phrase(&["at", "the", "beginning", "of"])
            && let Ok((step, owner)) = try_parse(ts, |s| {
                s.eat_phrase(&["at", "the", "beginning", "of"]);
                parse_step_with_owner(s)
            })
            && ts.eat_comma()
        {
            let body = parse_sentence_top(ts)?;
            return Ok(vec![Effect::DelayedTrigger {
                trigger: DelayedTriggerKind::Step { step, owner },
                body,
            }]);
        }
        ts.restore(cp);
    }
    {
        let cp = ts.checkpoint();
        if (ts.eat_phrase(&["when", "you", "next", "cast"])
            || ts.eat_phrase(&["when", "you", "cast", "your", "next"]))
            && let Ok(flt) = try_parse(ts, parse_object_filter)
        {
            let this_turn = ts.eat_phrase(&["this", "turn"]);
            if ts.eat_comma() {
                let body = parse_sentence_top(ts)?;
                let eff = Effect::DelayedTrigger {
                    trigger: DelayedTriggerKind::Event(crate::v2::ir::TriggerSpec {
                        events: vec![crate::v2::ir::TriggerEvent::SpellCast {
                            caster: PlayerRef::You,
                            spell: Some(flt),
                            from_outside_hand: false,
                        }],
                        intervening_if: None,
                        trigger_time_cond: None,
                    }),
                    body,
                };
                return Ok(vec![if this_turn {
                    Effect::ScopedDuration {
                        duration: Duration::UntilEndOfTurn,
                        body: vec![eff],
                    }
                } else {
                    eff
                }]);
            }
        }
        ts.restore(cp);
    }
    {
        let cp = ts.checkpoint();
        if ts
            .peek_word()
            .is_some_and(|w| w.eq_ignore_ascii_case("when") || w.eq_ignore_ascii_case("whenever"))
            && let Ok(trig) = try_parse(ts, parse_trigger_header)
        {
            let this_turn = ts.eat_phrase(&["this", "turn"]);
            if ts.eat_comma() {
                let body = parse_sentence_top(ts)?;
                let eff = Effect::DelayedTrigger {
                    trigger: DelayedTriggerKind::Event(trig),
                    body,
                };
                return Ok(vec![if this_turn {
                    Effect::ScopedDuration {
                        duration: Duration::UntilEndOfTurn,
                        body: vec![eff],
                    }
                } else {
                    eff
                }]);
            }
        }
        ts.restore(cp);
    }

    // 6. Scoped leading duration: `[For] as long as <cond>, <body>` / `Until end of turn, <body>` / `Until the end of your next turn, <body>` / `This turn and next turn, <body>`
    {
        let acp = ts.checkpoint();
        if ts.eat_phrase(&["for", "as", "long", "as"]) || ts.eat_phrase(&["as", "long", "as"]) {
            let cond_cp = ts.checkpoint();
            let scoped_dur = if ts.eat_any_phrase(&[
                &["it", "remains", "exiled"],
                &["they", "remain", "exiled"],
                &["those", "cards", "remain", "exiled"],
                &["that", "card", "remains", "exiled"],
            ]) {
                Some(Duration::ForAsLongAsExiled)
            } else if let Ok(top_subj) = try_parse(ts, |s| {
                let subj = parse_subject_ref(s)?;
                if !s.eat_phrase(&["remains", "on", "top", "of"]) {
                    return Err(s.err("expected `remains on top of`"));
                }
                let zr = parse_zone_ref(s)?;
                if zr.zone != ZoneKind::Library {
                    return Err(s.err("expected library zone"));
                }
                Ok(subj)
            }) {
                Some(Duration::WhileRemainsOnTopOfLibrary(Box::new(top_subj)))
            } else if (ts.eat_tilde() || ts.eat_word("it"))
                && ts.eat_phrase(&["remains", "attached", "to"])
                && let Some(host_ref) = if ts.eat_word("it") {
                    Some(crate::v2::ir::AnaphoraRef::It)
                } else if ts.eat_phrase(&["that", "creature"]) {
                    Some(crate::v2::ir::AnaphoraRef::ThatCreature)
                } else if ts.eat_phrase(&["that", "permanent"]) {
                    Some(crate::v2::ir::AnaphoraRef::ThatPermanent)
                } else {
                    None
                }
            {
                Some(Duration::ForAsLongAs(Box::new(
                    crate::v2::ir::ConditionExpr::SubjectMatches {
                        subject: Box::new(SubjectRef::SelfObject),
                        filter: Box::new(ObjectFilter {
                            predicates: vec![crate::v2::ir::FilterPredicate::AttachedTo(Box::new(
                                SubjectRef::Anaphora(host_ref),
                            ))],
                            ..Default::default()
                        }),
                    },
                )))
            } else {
                ts.restore(cond_cp);
                try_parse(ts, parse_condition)
                    .ok()
                    .map(|cond| Duration::ForAsLongAs(Box::new(cond)))
            };
            if let Some(duration) = scoped_dur
                && ts.eat_comma()
            {
                let body_start = ts.pos;
                let mut body = parse_sentence_top(ts)?;
                let overwrite_eot = !tokens_have_explicit_eot(&ts.tokens[body_start..ts.pos]);
                propagate_scoped_duration(&mut body, &duration, overwrite_eot);
                return Ok(vec![Effect::ScopedDuration { duration, body }]);
            }
        }
        ts.restore(acp);
    }
    // `Until ~ is turned face down, <body>` (`Vesuvan Shapeshifter`)
    {
        let ucp = ts.checkpoint();
        if ts.eat_word("until")
            && let Ok(subj) = try_parse(ts, parse_subject_ref)
            && ts.eat_phrase(&["is", "turned", "face", "down"])
            && ts.eat_comma()
        {
            let duration = Duration::UntilTurnedFaceDown(Box::new(subj));
            let body_start = ts.pos;
            let mut body = parse_sentence_top(ts)?;
            let overwrite_eot = !tokens_have_explicit_eot(&ts.tokens[body_start..ts.pos]);
            propagate_scoped_duration(&mut body, &duration, overwrite_eot);
            return Ok(vec![Effect::ScopedDuration { duration, body }]);
        }
        ts.restore(ucp);
    }
    // `During <player>'s next turn, <effects | static>`
    {
        let dcp = ts.checkpoint();
        if ts.eat_word("during")
            && let Some(turn_player) = eat_possessive_next_turn_owner(ts)
            && ts.eat_comma()
        {
            let duration = Duration::DuringNextTurnOf(turn_player);
            let body_start = ts.pos;
            let body_res: PResult<Vec<Effect>> = try_parse(ts, parse_sentence_top).or_else(|_| {
                let mut st_ts = ts.sub_stream(&ts.tokens[ts.pos..], ParseStage::Static);
                let st = parse_static_ability(&mut st_ts)?;
                st_ts.expect_eof()?;
                ts.commit_substream_eof(ts.tokens.len(), &st_ts);
                Ok(vec![apply_continuous(st, duration.clone())])
            });
            if let Ok(mut body) = body_res
                && !body.is_empty()
            {
                let overwrite_eot = !tokens_have_explicit_eot(&ts.tokens[body_start..ts.pos]);
                propagate_scoped_duration(&mut body, &duration, overwrite_eot);
                return Ok(vec![Effect::ScopedDuration { duration, body }]);
            }
        }
        ts.restore(dcp);
    }
    // `As many times as you choose, <body>`
    {
        let acp = ts.checkpoint();
        if ts.eat_phrase(&["as", "many", "times", "as", "you", "choose"]) && ts.eat_comma() {
            let body = parse_sentence_top(ts)?;
            if !body.is_empty() {
                return Ok(vec![Effect::RepeatAsManyTimesAsYouChoose { body }]);
            }
        }
        ts.restore(acp);
    }
    const SCOPED_DURATIONS: &[(&[&str], Duration)] = &[
        (
            &["this", "turn", "and", "next", "turn"],
            Duration::UntilEndOfNextTurn,
        ),
        (
            &["until", "the", "end", "of", "your", "next", "turn"],
            Duration::UntilEndOfNextTurn,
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
            &[
                "until", "the", "end", "of", "that", "player's", "next", "turn",
            ],
            Duration::UntilEndOfPlayersNextTurn(PlayerRef::ThatPlayer),
        ),
        (
            &["until", "that", "player's", "next", "end", "step"],
            Duration::UntilPlayersNextEndStep(PlayerRef::ThatPlayer),
        ),
        (
            &["until", "that", "player's", "next", "turn"],
            Duration::UntilNextTurnOf(PlayerRef::ThatPlayer),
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
            &["until", "your", "next", "end", "step"],
            Duration::UntilYourNextEndStep,
        ),
        (
            &["until", "your", "next", "upkeep"],
            Duration::UntilYourNextUpkeep,
        ),
        (
            &["until", "the", "beginning", "of", "your", "next", "upkeep"],
            Duration::UntilYourNextUpkeep,
        ),
        (
            &["until", "your", "next", "turn"],
            Duration::UntilYourNextTurn,
        ),
        (&["until", "end", "of", "turn"], Duration::UntilEndOfTurn),
        (&["during", "that", "turn"], Duration::UntilEndOfThatTurn),
        (&["this", "turn"], Duration::UntilEndOfTurn),
    ];
    for (phrase, duration) in SCOPED_DURATIONS {
        let scp = ts.checkpoint();
        if ts.eat_phrase(phrase) && ts.eat_comma() {
            let body_start = ts.pos;
            let body_cp = ts.checkpoint();
            if let Ok(mut body) = try_parse(ts, parse_sentence_top)
                && !body.is_empty()
                && ts.is_eof()
            {
                let overwrite_eot = *duration != Duration::UntilEndOfTurn
                    && !tokens_have_explicit_eot(&ts.tokens[body_start..ts.pos]);
                propagate_scoped_duration(&mut body, duration, overwrite_eot);
                return Ok(vec![Effect::ScopedDuration {
                    duration: duration.clone(),
                    body,
                }]);
            }
            ts.restore(body_cp);
            if let Ok(rep) = try_parse(ts, crate::v2::replacement::parse_replacement)
                && ts.is_eof()
            {
                return Ok(vec![apply_replacement(rep, duration.clone())]);
            }
            ts.restore(body_cp);
            if let Ok(st) = try_parse(ts, crate::v2::static_ability::parse_static_ability)
                && ts.is_eof()
            {
                return Ok(vec![apply_continuous(st, duration.clone())]);
            }
            ts.restore(body_cp);
            let mut body = parse_sentence_top(ts)?;
            let overwrite_eot = *duration != Duration::UntilEndOfTurn
                && !tokens_have_explicit_eot(&ts.tokens[body_start..ts.pos]);
            propagate_scoped_duration(&mut body, duration, overwrite_eot);
            return Ok(vec![Effect::ScopedDuration {
                duration: duration.clone(),
                body,
            }]);
        }
        ts.restore(scp);
    }

    // 6b. Leading `Starting with <player>, <body>` / `In turn order, <body>`
    {
        let scp = ts.checkpoint();
        if ts.eat_phrase(&["starting", "with"]) {
            if ts.eat_phrase(&["the", "next", "opponent", "in", "turn", "order"]) && ts.eat_comma()
            {
                let body = parse_sentence_top(ts)?;
                return Ok(vec![Effect::StartingWith {
                    player: PlayerRef::NextOpponentInTurnOrder,
                    body,
                }]);
            }
            if let Ok(player) = try_parse(ts, parse_player_ref)
                && ts.eat_comma()
            {
                let body = parse_sentence_top(ts)?;
                return Ok(vec![Effect::StartingWith { player, body }]);
            }
        }
        ts.restore(scp);
        if ts.eat_phrase(&["in", "turn", "order"]) && ts.eat_comma() {
            let body = parse_sentence_top(ts)?;
            return Ok(vec![Effect::StartingWith {
                player: PlayerRef::ActivePlayer,
                body,
            }]);
        }
        ts.restore(scp);
    }

    // 7. Leading `For each graveyard with <flt> in it, <body>` / `For each of those <flt>, <body>`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["for", "each", "graveyard", "with"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && (ts.eat_phrase(&["in", "it"])
                || flt
                    .predicates
                    .contains(&crate::v2::ir::FilterPredicate::AmongPriorCards))
            && ts.eat_comma()
        {
            let body = parse_sentence_top(ts)?;
            return Ok(vec![Effect::ForEach {
                over: ForEachDomain::GraveyardWith(Box::new(flt)),
                body,
            }]);
        }
        ts.restore(cp);
    }
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["for", "each", "of", "those"])
            && let Ok(mut flt) = try_parse(ts, parse_object_filter)
            && ts.eat_comma()
        {
            if flt.zones.is_empty() && flt.controller.is_none() && flt.predicates.is_empty() {
                flt.predicates
                    .push(crate::v2::ir::FilterPredicate::AmongPriorCards);
            }
            let body = parse_sentence_top(ts)?;
            return Ok(vec![Effect::ForEach {
                over: ForEachDomain::Object(Box::new(flt)),
                body,
            }]);
        }
        ts.restore(cp);
    }
    // General `For each <player who can't | 1 damage/life | opponent with ... | player | filter>, <body>`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["for", "each"]) {
            // `For each <mana_sym> in a cost, you may pay <N> life rather than pay that mana`
            {
                let pcp = ts.checkpoint();
                if let Some(sym) = match ts.peek().map(|t| &t.kind) {
                    Some(TokenKind::Mana(s)) => Some(s.clone()),
                    _ => None,
                } {
                    ts.next_tok();
                    if ts.eat_phrase(&["in", "a", "cost"])
                        && ts.eat_comma()
                        && ts.eat_word("you")
                        && ts.eat_word("may")
                        && let Ok(Cost::PayLife(ValueExpr::Const(n))) =
                            try_parse(ts, parse_cost_atom)
                        && let Ok(life) = u16::try_from(n)
                        && ts.eat_phrase(&["rather", "than", "pay", "that", "mana"])
                    {
                        return Ok(vec![apply_continuous(
                            StaticAbility::PayLifeInsteadOfManaSymbol { symbol: sym, life },
                            Duration::Permanent,
                        )]);
                    }
                }
                ts.restore(pcp);
            }
            if ts.eat_phrase(&["kind", "of", "counter"])
                && (ts.eat_word("on") || ts.eat_word("among"))
                && let Ok(subj) = try_parse(ts, parse_subject_ref)
                && ts.eat_comma()
            {
                let body = parse_sentence_top(ts)?;
                if !body.is_empty() {
                    return Ok(vec![Effect::ForEach {
                        over: ForEachDomain::KindOfCounterOn(Box::new(subj)),
                        body,
                    }]);
                }
            }
            // `For each of [up to] <N|X> target <filter>, <body>`
            {
                let tcp = ts.checkpoint();
                if ts.eat_word("of") {
                    let up_to = ts.eat_phrase(&["up", "to"]);
                    let count_opt = if ts.eat_word("x") {
                        Some(if up_to {
                            crate::v2::ir::TargetCount::UpToX
                        } else {
                            crate::v2::ir::TargetCount::VariableX
                        })
                    } else {
                        ts.next_number(false)
                            .and_then(|v| u16::try_from(v).ok())
                            .map(|n| {
                                if up_to {
                                    crate::v2::ir::TargetCount::UpTo(n)
                                } else {
                                    crate::v2::ir::TargetCount::Exact(n)
                                }
                            })
                    };
                    if let Some(count) = count_opt
                        && ts.eat_word("target")
                        && let Ok(flt) = try_parse(ts, parse_object_filter)
                        && ts.eat_comma()
                    {
                        let body = parse_sentence_top(ts)?;
                        if !body.is_empty() {
                            return Ok(vec![Effect::ForEach {
                                over: ForEachDomain::TargetObjects {
                                    count,
                                    filter: Box::new(flt),
                                },
                                body,
                            }]);
                        }
                    }
                }
                ts.restore(tcp);
            }
            // `For each nonland card type, <body>`
            {
                let ncp = ts.checkpoint();
                if ts.eat_phrase(&["nonland", "card", "type"]) && ts.eat_comma() {
                    let body = parse_sentence_top(ts)?;
                    if !body.is_empty() {
                        return Ok(vec![Effect::ForEach {
                            over: ForEachDomain::NonlandCardType,
                            body,
                        }]);
                    }
                }
                ts.restore(ncp);
            }
            // `For each basic land type among <filter>, <body>`
            {
                let bcp = ts.checkpoint();
                if ts.eat_phrase(&["basic", "land", "type", "among"])
                    && let Ok(flt) = try_parse(ts, parse_object_filter)
                    && ts.eat_comma()
                {
                    let body = parse_sentence_top(ts)?;
                    if !body.is_empty() {
                        return Ok(vec![Effect::ForEach {
                            over: ForEachDomain::BasicLandTypeAmong(Box::new(flt)),
                            body,
                        }]);
                    }
                }
                ts.restore(bcp);
            }
            // `For each card type among <filter>, <body>`
            {
                let ccp = ts.checkpoint();
                if ts.eat_phrase(&["card", "type", "among"])
                    && let Ok(flt) = try_parse(ts, parse_object_filter)
                    && ts.eat_comma()
                {
                    let body = parse_sentence_top(ts)?;
                    if !body.is_empty() {
                        return Ok(vec![Effect::ForEach {
                            over: ForEachDomain::CardTypeAmong(Box::new(flt)),
                            body,
                        }]);
                    }
                }
                ts.restore(ccp);
            }
            // `For each additional <mana> you paid, <body>`
            {
                let acp = ts.checkpoint();
                if ts.eat_word("additional")
                    && let Some(cost) = ts.eat_mana_cost()
                    && (ts.eat_phrase(&["you", "paid"])
                        || ts.eat_phrase(&["you", "pay"])
                        || ts.eat_phrase(&["paid"])
                        || ts.eat_phrase(&["spent", "to", "cast", "it"]))
                    && ts.eat_comma()
                {
                    let body = parse_sentence_top(ts)?;
                    if !body.is_empty() {
                        return Ok(vec![Effect::ForEach {
                            over: ForEachDomain::AdditionalManaPaid(cost),
                            body,
                        }]);
                    }
                }
                ts.restore(acp);
            }
            {
                let onecp = ts.checkpoint();
                if ts.next_number(false) == Some(1) {
                    if ts.eat_phrase(&["damage", "prevented", "this", "way"]) && ts.eat_comma() {
                        let body = parse_sentence_top(ts)?;
                        return Ok(vec![Effect::ForEach {
                            over: ForEachDomain::EachUnitOfValue(
                                crate::v2::ir::ValueExpr::PriorActionCount(
                                    crate::v2::ir::PriorActionKind::DamagePreventedThisWay,
                                ),
                            ),
                            body,
                        }]);
                    }
                    if ts.eat_any_phrase(&[
                        &["life", "you", "lost", "this", "turn"],
                        &["life", "you", "lost"],
                    ]) && ts.eat_comma()
                    {
                        let body = parse_sentence_top(ts)?;
                        return Ok(vec![Effect::ForEach {
                            over: ForEachDomain::EachUnitOfValue(
                                crate::v2::ir::ValueExpr::EventCountThisTurn {
                                    event: crate::v2::ir::TurnEventKind::LifeLost,
                                    player: Some(PlayerRef::You),
                                    exclude_first: false,
                                },
                            ),
                            body,
                        }]);
                    }
                    if ts.eat_phrase(&["life", "lost", "this", "way"]) && ts.eat_comma() {
                        let body = parse_sentence_top(ts)?;
                        return Ok(vec![Effect::ForEach {
                            over: ForEachDomain::EachUnitOfValue(
                                crate::v2::ir::ValueExpr::PriorActionCount(
                                    crate::v2::ir::PriorActionKind::LifeLostThisWay,
                                ),
                            ),
                            body,
                        }]);
                    }
                    if ts.eat_any_phrase(&[
                        &["life", "you", "gained", "this", "turn"],
                        &["life", "you", "gained"],
                    ]) && ts.eat_comma()
                    {
                        let body = parse_sentence_top(ts)?;
                        return Ok(vec![Effect::ForEach {
                            over: ForEachDomain::EachUnitOfValue(
                                crate::v2::ir::ValueExpr::EventCountThisTurn {
                                    event: crate::v2::ir::TurnEventKind::LifeGained,
                                    player: Some(PlayerRef::You),
                                    exclude_first: false,
                                },
                            ),
                            body,
                        }]);
                    }
                    if ts.eat_phrase(&["life", "gained", "this", "way"]) && ts.eat_comma() {
                        let body = parse_sentence_top(ts)?;
                        return Ok(vec![Effect::ForEach {
                            over: ForEachDomain::EachUnitOfValue(
                                crate::v2::ir::ValueExpr::PriorActionCount(
                                    crate::v2::ir::PriorActionKind::LifeGainedThisWay,
                                ),
                            ),
                            body,
                        }]);
                    }
                }
                ts.restore(onecp);
            }
            {
                let ocp = ts.checkpoint();
                if ts.eat_phrase(&["opponent", "with", "no", "cards", "in", "hand"])
                    && ts.eat_comma()
                {
                    let body = parse_sentence_top(ts)?;
                    return Ok(vec![Effect::ForEach {
                        over: ForEachDomain::EachOpponentWithCondition(
                            crate::v2::ir::ConditionExpr::ZoneMetric {
                                zone: crate::v2::ir::ZoneRef {
                                    zone: crate::v2::ir::ZoneKind::Hand,
                                    owner: crate::v2::ir::ZoneOwner::Opponent,
                                },
                                kind: crate::v2::ir::ZoneMetricKind::IsEmpty,
                                min_count: 0,
                            },
                        ),
                        body,
                    }]);
                }
                ts.restore(ocp);
                if ts.eat_phrase(&["opponent", "with"])
                    && let Some(n) = ts.next_number(false)
                    && ts.eat_phrase(&["or", "more"])
                    && let Ok(kind) = try_parse(ts, crate::v2::filter::parse_counter_kind)
                    && ts.eat_any_word(&["counters", "counter"])
                    && ts.eat_comma()
                {
                    let body = parse_sentence_top(ts)?;
                    return Ok(vec![Effect::ForEach {
                        over: ForEachDomain::EachOpponentWithCondition(
                            crate::v2::ir::ConditionExpr::PlayerHasCounters {
                                player: PlayerRef::EachOpponent,
                                kind,
                                min_count: u16::try_from(n.max(1)).unwrap_or(1),
                            },
                        ),
                        body,
                    }]);
                }
                ts.restore(ocp);
            }
            {
                let fcp = ts.checkpoint();
                let simple_domain = if ts.eat_phrase(&["opponent", "who", "does"]) {
                    Some(ForEachDomain::EachPlayerWhoDoes(PlayerRef::EachOpponent))
                } else if ts.eat_phrase(&["player", "who", "does"]) {
                    Some(ForEachDomain::EachPlayerWhoDoes(PlayerRef::EachPlayer))
                } else if ts.eat_any_phrase(&[
                    &["opponent", "who", "can't"],
                    &["opponent", "who", "doesn't"],
                    &["opponent", "who", "didn't"],
                ]) {
                    Some(ForEachDomain::EachPlayerWhoCant(PlayerRef::EachOpponent))
                } else if ts.eat_any_phrase(&[
                    &["player", "who", "can't"],
                    &["player", "who", "doesn't"],
                    &["player", "who", "didn't"],
                ]) {
                    Some(ForEachDomain::EachPlayerWhoCant(PlayerRef::EachPlayer))
                } else if ts.eat_phrase(&["other", "player"]) {
                    Some(ForEachDomain::Player(PlayerRef::EachOtherPlayer))
                } else if ts.eat_phrase(&["other", "opponent"]) {
                    Some(ForEachDomain::Player(PlayerRef::EachOtherOpponent))
                } else if ts.eat_word("opponent") {
                    Some(ForEachDomain::Player(PlayerRef::EachOpponent))
                } else if ts.eat_word("player") {
                    Some(ForEachDomain::Player(PlayerRef::EachPlayer))
                } else {
                    None
                };
                if let Some(over) = simple_domain
                    && ts.eat_comma()
                {
                    let body = parse_sentence_top(ts)?;
                    return Ok(vec![Effect::ForEach { over, body }]);
                }
                ts.restore(fcp);
            }
            {
                let dcp = ts.checkpoint();
                if ts.next_number(false) == Some(1)
                    && (ts.eat_phrase(&["damage", "prevented", "this", "way"])
                        || (ts.eat_phrase(&["damage", "dealt"]) && {
                            if ts.eat_word("to") {
                                let _ = opt(ts, parse_subject_ref);
                            }
                            let _ = ts.eat_any_phrase(&[&["this", "turn"], &["this", "way"]]);
                            true
                        }))
                    && ts.eat_comma()
                {
                    let body = parse_sentence_top(ts)?;
                    return Ok(vec![Effect::ForEach {
                        over: ForEachDomain::EachUnitOfValue(
                            crate::v2::ir::ValueExpr::PriorActionCount(
                                crate::v2::ir::PriorActionKind::DamagePreventedThisWay,
                            ),
                        ),
                        body,
                    }]);
                }
                ts.restore(dcp);
            }
            {
                let fcp = ts.checkpoint();
                let simple_obj = if ts.eat_phrase(&["of", "them"]) {
                    Some(ForEachDomain::Object(Box::new(ObjectFilter {
                        any_card: true,
                        ..Default::default()
                    })))
                } else if ts.eat_word("one") {
                    Some(ForEachDomain::Object(Box::new(ObjectFilter {
                        any_card: true,
                        predicates: vec![crate::v2::ir::FilterPredicate::AmongPriorCards],
                        ..Default::default()
                    })))
                } else if ts.eat_word("copy") {
                    Some(ForEachDomain::Object(Box::new(ObjectFilter {
                        any_spell: true,
                        ..Default::default()
                    })))
                } else if ts.eat_phrase(&["card", "type"]) {
                    Some(ForEachDomain::CardType)
                } else {
                    None
                };
                if let Some(over) = simple_obj
                    && ts.eat_comma()
                {
                    let body = parse_sentence_top(ts)?;
                    return Ok(vec![Effect::ForEach { over, body }]);
                }
                ts.restore(fcp);
            }
            if ts.eat_phrase(&["color", "among"])
                && let Ok(flt) = try_parse(ts, parse_object_filter)
                && ts.eat_comma()
            {
                let body = parse_sentence_top(ts)?;
                return Ok(vec![Effect::ForEach {
                    over: ForEachDomain::ColorAmong(Box::new(flt)),
                    body,
                }]);
            }
            {
                let ccp = ts.checkpoint();
                if let Ok(kind) = try_parse(ts, crate::v2::filter::parse_counter_kind)
                    && (ts.eat_word("counter") || ts.eat_word("counters"))
                    && ts.eat_word("on")
                    && let Ok(subject) = try_parse(ts, parse_subject_ref)
                    && ts.eat_comma()
                {
                    let body = parse_sentence_top(ts)?;
                    return Ok(vec![Effect::ForEach {
                        over: ForEachDomain::Count(crate::v2::ir::ValueExpr::CounterCount {
                            subject: Box::new(subject),
                            kind,
                        }),
                        body,
                    }]);
                }
                ts.restore(ccp);
            }
            if let Ok(flt) = try_parse(ts, parse_object_filter)
                && ts.eat_comma()
            {
                let body = parse_sentence_top(ts)?;
                return Ok(vec![Effect::ForEach {
                    over: ForEachDomain::Object(Box::new(flt)),
                    body,
                }]);
            }
        }
        ts.restore(cp);
    }

    if let Some(lp) = if ts.eat_phrase(&["your", "life", "total", "can't", "change"]) {
        Some(PlayerRef::You)
    } else if ts.eat_phrase(&["their", "life", "total", "can't", "change"]) {
        Some(PlayerRef::ThatPlayer)
    } else {
        None
    } {
        let duration = subject_verbs::parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
        let mut out = vec![player_action(
            lp,
            PlayerActionKind::LifeTotalCantChange,
            duration,
        )];
        let pcp = ts.checkpoint();
        let _ = ts.eat_comma();
        if ts.eat_word("and")
            && let Ok(more) = try_parse(ts, parse_sentence_top)
        {
            out.extend(more);
        } else {
            ts.restore(pcp);
        }
        return Ok(out);
    }
    // 7b1. `<player>'s life total becomes [equal to] <val>` / `half their starting life total [, rounded down/up]` (`Torgaar`, `Resolute Archangel`)
    {
        let lcp = ts.checkpoint();
        if let Some(player) = eat_possessive_life_total_becomes(ts) {
            let _ = ts.eat_phrase(&["equal", "to"]);
            if ts.eat_word("half") {
                let half_p = if ts.eat_phrase(&["your", "starting", "life", "total"]) {
                    Some(PlayerRef::You)
                } else if ts.eat_any_phrase(&[
                    &["their", "starting", "life", "total"],
                    &["that", "player's", "starting", "life", "total"],
                ]) {
                    Some(player)
                } else {
                    None
                };
                if let Some(hp) = half_p {
                    let rounding = eat_rounding(ts, crate::ast::Rounding::Down);
                    return Ok(vec![Effect::AdjustLife {
                        player,
                        amount: ValueExpr::HalfStartingLifeTotal {
                            player: hp,
                            rounding,
                        },
                        op: crate::v2::ir::LifeOp::Set,
                    }]);
                }
            }
            if let Ok(amount) = try_parse(ts, parse_value_expr) {
                return Ok(vec![Effect::AdjustLife {
                    player,
                    amount,
                    op: crate::v2::ir::LifeOp::Set,
                }]);
            }
        }
        ts.restore(lcp);
    }
    // 7b1b. `the damage can't be prevented` (`Demonfire`, `Urza's Rage`, `Skullcrack`)
    if ts.eat_phrase(&["the", "damage", "can't", "be", "prevented"]) {
        return Ok(vec![apply_continuous(
            StaticAbility::RuleRestriction {
                subject: None,
                rule: RuleRestrictionKind::DamageCantBePrevented,
                condition: None,
            },
            Duration::UntilEndOfTurn,
        )]);
    }
    // 7b1b2. `Its/Their/That permanent's/<subj>'s activated abilities can't be activated [dur]`
    //        AND `activated abilities of <subj> can't be activated [dur]` (`Trickbind`)
    {
        let acp = ts.checkpoint();
        if ts.eat_phrase(&["activated", "abilities", "of"])
            && let Ok(subj) = try_parse(ts, parse_subject_ref)
            && ts.eat_phrase(&["can't", "be", "activated"])
        {
            let except_mana = crate::v2::static_ability::eat_except_mana_abilities(ts);
            let duration = crate::v2::clause::subject_verbs::parse_trailing_duration(ts)
                .unwrap_or(Duration::UntilEndOfTurn);
            return Ok(vec![mutate_obj(
                subj,
                ObjectMutation::ApplyRule(RuleRestrictionKind::ActivatedAbilitiesCantBeActivated {
                    except_mana,
                }),
                duration,
            )]);
        }
        ts.restore(acp);
        let subj_opt = if ts.eat_word("its") {
            Some(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It))
        } else if ts.eat_word("their") {
            Some(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::Them))
        } else if ts.eat_phrase(&["that", "permanent's"]) {
            Some(SubjectRef::Anaphora(
                crate::v2::ir::AnaphoraRef::ThatPermanent,
            ))
        } else if ts.eat_phrase(&["that", "creature's"]) {
            Some(SubjectRef::Anaphora(
                crate::v2::ir::AnaphoraRef::ThatCreature,
            ))
        } else if ts.eat_phrase(&["that", "land's"]) {
            Some(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::ThatLand))
        } else if ts.eat_any_phrase(&[
            &["that", "artifact's"],
            &["that", "enchantment's"],
            &["that", "planeswalker's"],
        ]) {
            Some(SubjectRef::Anaphora(
                crate::v2::ir::AnaphoraRef::ThatPermanent,
            ))
        } else if let Ok(s) = try_parse(ts, parse_subject_ref)
            && ts.eat_word("'s")
        {
            Some(s)
        } else {
            None
        };
        if let Some(subj) = subj_opt
            && ts.eat_phrase(&["activated", "abilities", "can't", "be", "activated"])
        {
            let except_mana = crate::v2::static_ability::eat_except_mana_abilities(ts);
            let duration = crate::v2::clause::subject_verbs::parse_trailing_duration(ts)
                .unwrap_or(Duration::UntilEndOfTurn);
            return Ok(vec![mutate_obj(
                subj,
                ObjectMutation::ApplyRule(RuleRestrictionKind::ActivatedAbilitiesCantBeActivated {
                    except_mana,
                }),
                duration,
            )]);
        }
        ts.restore(acp);
    }
    // 7b1c. `(Its | <subj>'s) base power [and toughness] become(s) equal to (<other>'s power and toughness | <val>) [dur]` OR `the base power and toughness of <subj> become equal to <val> [dur]`
    {
        let bcp = ts.checkpoint();
        let mut power_only = false;
        let base_pt_subj = if ts.eat_phrase(&["the", "base", "power", "and", "toughness", "of"]) {
            let dcp = ts.checkpoint();
            let dealt_subj =
                if ts.eat_phrase(&["each", "creature", "that", "dealt", "damage", "to"]) {
                    let target_subj = if ts.eat_tilde() {
                        Some(SubjectRef::SelfObject)
                    } else if ts.eat_word("it") {
                        Some(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It))
                    } else {
                        None
                    };
                    if let Some(target_subj) = target_subj
                        && ts.eat_phrase(&["this", "turn"])
                    {
                        let mut flt = ObjectFilter {
                            any_types: CardTypeMask::CREATURE,
                            ..Default::default()
                        };
                        flt.predicates.push(
                            crate::v2::ir::FilterPredicate::DealtDamageToSubjectThisTurn(Box::new(
                                target_subj,
                            )),
                        );
                        Some(SubjectRef::Each(Box::new(flt)))
                    } else {
                        ts.restore(dcp);
                        None
                    }
                } else {
                    None
                };
            dealt_subj.or_else(|| try_parse(ts, parse_subject_ref).ok())
        } else if ts.eat_phrase(&["its", "base"]) {
            if ts.eat_phrase(&["power", "and", "toughness"]) {
                Some(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It))
            } else if ts.eat_word("power") {
                power_only = true;
                Some(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It))
            } else {
                None
            }
        } else if ts.eat_phrase(&["their", "base"]) {
            if ts.eat_phrase(&["power", "and", "toughness"]) {
                Some(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::Them))
            } else if ts.eat_word("power") {
                power_only = true;
                Some(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::Them))
            } else {
                None
            }
        } else if let Ok(subject) = try_parse(ts, parse_subject_ref)
            && ts.eat_word("'s")
            && ts.eat_word("base")
        {
            if ts.eat_phrase(&["power", "and", "toughness"]) {
                Some(subject)
            } else if ts.eat_word("power") {
                power_only = true;
                Some(subject)
            } else {
                None
            }
        } else {
            None
        };
        if let Some(subject) = base_pt_subj {
            let b_pt_cp = ts.checkpoint();
            if !power_only && ts.eat_any_word(&["become", "becomes"]) {
                if let Some((power, toughness)) = ts.next_base_pt() {
                    let duration = crate::v2::clause::subject_verbs::parse_trailing_duration(ts)
                        .unwrap_or(Duration::Permanent);
                    return Ok(vec![mutate_obj(
                        subject,
                        ObjectMutation::SetDynamicBasePT {
                            power: crate::v2::ir::ValueExpr::Const(power),
                            toughness: crate::v2::ir::ValueExpr::Const(toughness),
                            add_types: CardTypeMask::EMPTY,
                            keep_existing_types: true,
                        },
                        duration,
                    )]);
                }
                if ts.eat_word("x")
                    && matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Slash))
                    && ts.peek_n(1).is_some_and(
                        |t| matches!(t.kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("x")),
                    )
                {
                    ts.next_tok();
                    ts.next_tok();
                    let duration = crate::v2::clause::subject_verbs::parse_trailing_duration(ts)
                        .unwrap_or(Duration::Permanent);
                    return Ok(vec![mutate_obj(
                        subject,
                        ObjectMutation::SetDynamicBasePT {
                            power: crate::v2::ir::ValueExpr::Var(crate::v2::ir::VarName::X),
                            toughness: crate::v2::ir::ValueExpr::Var(crate::v2::ir::VarName::X),
                            add_types: CardTypeMask::EMPTY,
                            keep_existing_types: true,
                        },
                        duration,
                    )]);
                }
            }
            ts.restore(b_pt_cp);
            if ts.eat_any_word(&["become", "becomes"]) {
                let p_twice = ts.eat_word("twice");
                if let Ok(p_val) = try_parse(ts, parse_value_expr)
                    && ts.eat_phrase(&["and", "its", "base", "toughness"])
                    && ts.eat_any_word(&["become", "becomes"])
                {
                    let t_twice = ts.eat_word("twice");
                    if let Ok(t_val) = try_parse(ts, parse_value_expr) {
                        let power = if p_twice {
                            crate::v2::ir::ValueExpr::Mul(
                                Box::new(crate::v2::ir::ValueExpr::Const(2)),
                                Box::new(p_val),
                            )
                        } else {
                            p_val
                        };
                        let toughness = if t_twice {
                            crate::v2::ir::ValueExpr::Mul(
                                Box::new(crate::v2::ir::ValueExpr::Const(2)),
                                Box::new(t_val),
                            )
                        } else {
                            t_val
                        };
                        let duration =
                            crate::v2::clause::subject_verbs::parse_trailing_duration(ts)
                                .unwrap_or(Duration::Permanent);
                        return Ok(vec![mutate_obj(
                            subject,
                            ObjectMutation::SetDynamicBasePT {
                                power,
                                toughness,
                                add_types: CardTypeMask::EMPTY,
                                keep_existing_types: true,
                            },
                            duration,
                        )]);
                    }
                }
            }
            ts.restore(b_pt_cp);
            if ts.eat_any_phrase(&[&["become", "equal", "to"], &["becomes", "equal", "to"]]) {
                let other_cp = ts.checkpoint();
                if !power_only {
                    let other_opt = player_verbs::try_parse_possessive_pt_owner(ts).or_else(|| {
                        let pcp = ts.checkpoint();
                        if ts.eat_phrase(&["the", "power", "and", "toughness", "of"])
                            && let Ok(o) = try_parse(ts, parse_subject_ref)
                        {
                            Some(o)
                        } else {
                            ts.restore(pcp);
                            None
                        }
                    });
                    if let Some(other) = other_opt {
                        let duration =
                            crate::v2::clause::subject_verbs::parse_trailing_duration(ts)
                                .unwrap_or(Duration::Permanent);
                        return Ok(vec![mutate_obj(
                            subject,
                            ObjectMutation::SetDynamicBasePT {
                                power: crate::v2::ir::ValueExpr::ObjectStat {
                                    subject: Box::new(other.clone()),
                                    stat: crate::ast::StatKind::Power,
                                },
                                toughness: crate::v2::ir::ValueExpr::ObjectStat {
                                    subject: Box::new(other),
                                    stat: crate::ast::StatKind::Toughness,
                                },
                                add_types: CardTypeMask::EMPTY,
                                keep_existing_types: true,
                            },
                            duration,
                        )]);
                    }
                }
                ts.restore(other_cp);
                if let Ok(val) = try_parse(ts, parse_value_expr) {
                    let duration = crate::v2::clause::subject_verbs::parse_trailing_duration(ts)
                        .unwrap_or(Duration::Permanent);
                    let toughness = if power_only {
                        crate::v2::ir::ValueExpr::ObjectStat {
                            subject: Box::new(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It)),
                            stat: crate::ast::StatKind::Toughness,
                        }
                    } else {
                        val.clone()
                    };
                    return Ok(vec![mutate_obj(
                        subject,
                        ObjectMutation::SetDynamicBasePT {
                            power: val,
                            toughness,
                            add_types: CardTypeMask::EMPTY,
                            keep_existing_types: true,
                        },
                        duration,
                    )]);
                }
            }
        }
        ts.restore(bcp);
    }
    // 7b2. `All creatures able to block <tgt> this turn do so`
    {
        let bcp = ts.checkpoint();
        if ts.eat_phrase(&["all", "creatures", "able", "to", "block"])
            && let Ok(subject) = try_parse(ts, parse_subject_ref)
            && ts.eat_any_phrase(&[&["this", "turn", "do", "so"], &["do", "so"]])
        {
            return Ok(vec![apply_continuous(
                StaticAbility::SubjectRule {
                    subject,
                    rule: SubjectStaticRule::AllMustBlock,
                    condition: None,
                },
                Duration::UntilEndOfTurn,
            )]);
        }
        ts.restore(bcp);
    }

    // 7c. `This ability costs {M} less/more to activate [for each <expr>]` / Class `Level <N>`
    if ts.eat_word("level")
        && let Some(lvl) = ts.next_number(false).and_then(|n| u8::try_from(n).ok())
    {
        return Ok(vec![apply_continuous(
            StaticAbility::LevelStructure(LevelMarker::ClassLevel(lvl)),
            Duration::Permanent,
        )]);
    }
    if ts.peek_phrase(&["this", "ability", "costs"])
        && let Ok(st) = try_parse(ts, parse_static_ability)
    {
        return Ok(vec![apply_continuous(st, Duration::Permanent)]);
    }

    // 8. Activation / trigger / cast restrictions
    {
        let tcp = ts.checkpoint();
        if ts.eat_phrase(&["this", "ability", "triggers", "only"]) {
            if ts.eat_phrase(&["once", "each", "turn"]) {
                return Ok(vec![Effect::Restriction(vec![
                    ActivationRestriction::OnceEachTurn,
                ])]);
            }
            if ts.eat_phrase(&["twice", "each", "turn"]) {
                return Ok(vec![Effect::Restriction(vec![
                    ActivationRestriction::MaxTimesPerTurn(2),
                ])]);
            }
            if let Some(n) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
                && ts.eat_phrase(&["times", "each", "turn"])
            {
                return Ok(vec![Effect::Restriction(vec![
                    ActivationRestriction::MaxTimesPerTurn(n),
                ])]);
            }
        }
        ts.restore(tcp);
    }
    {
        let acp = ts.checkpoint();
        let _ = ts.eat_word("only");
        if let Ok(player) = try_parse(ts, parse_player_ref)
            && ts.eat_phrase(&["may", "activate", "this", "ability"])
        {
            let mut restrs = vec![ActivationRestriction::AllowedPlayer(player)];
            let _ = ts.eat_comma();
            if ts.eat_any_phrase(&[
                &["and", "only", "as", "a", "sorcery"],
                &["but", "only", "as", "a", "sorcery"],
                &["only", "as", "a", "sorcery"],
            ]) {
                restrs.push(ActivationRestriction::AsSorcery);
            } else if ts.eat_any_phrase(&[
                &["and", "only", "during"],
                &["but", "only", "during"],
                &["only", "during"],
            ]) {
                if ts.eat_any_phrase(&[
                    &["their", "turn", "before", "the", "end", "step"],
                    &["their", "turn"],
                    &["your", "turn"],
                ]) {
                    restrs.push(ActivationRestriction::DuringYourTurn);
                } else if ts.eat_any_phrase(&[
                    &["any", "upkeep", "step"],
                    &["any", "upkeep"],
                    &["their", "upkeep"],
                ]) {
                    restrs.push(ActivationRestriction::DuringYourUpkeep);
                } else if ts
                    .eat_any_phrase(&[&["their", "draw", "step"], &["your", "draw", "step"]])
                {
                    restrs.push(ActivationRestriction::OnlyIf(Box::new(
                        crate::v2::ir::ConditionExpr::EventCheck(
                            crate::v2::ir::EventCheckKind::DuringStep(
                                crate::ast::TurnStepAst::DrawStep,
                            ),
                        ),
                    )));
                }
            } else if ts.eat_any_phrase(&[
                &["and", "only", "if"],
                &["but", "only", "if"],
                &["only", "if"],
            ]) && let Ok(cond) = try_parse(ts, parse_condition)
            {
                restrs.push(ActivationRestriction::OnlyIf(Box::new(cond)));
            }
            return Ok(vec![Effect::Restriction(restrs)]);
        }
        ts.restore(acp);
    }
    if let Some(restr) = opt(ts, parse_activation_restrictions) {
        return Ok(vec![Effect::Restriction(restr)]);
    }

    // 9. Trailing `instead` / `instead of one` replacement inside a spell/ability
    if ts.tokens.len() > ts.pos {
        let trim_len = if ts.tokens.len() >= ts.pos + 3
            && matches!(ts.tokens[ts.tokens.len() - 3].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("instead"))
            && matches!(ts.tokens[ts.tokens.len() - 2].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("of"))
            && match ts.tokens[ts.tokens.len() - 1].kind {
                TokenKind::Number(_) => true,
                TokenKind::Word(w) => {
                    let low = w.to_ascii_lowercase();
                    ["one", "two", "three", "it", "them"].contains(&low.as_str())
                }
                _ => false,
            } {
            Some(3)
        } else if ts.tokens.len() >= ts.pos + 4
            && matches!(ts.tokens[ts.tokens.len() - 4].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("instead"))
            && matches!(ts.tokens[ts.tokens.len() - 3].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("of"))
            && matches!(ts.tokens[ts.tokens.len() - 2].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("that"))
            && matches!(ts.tokens[ts.tokens.len() - 1].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("many"))
        {
            Some(4)
        } else if matches!(
            ts.tokens[ts.tokens.len() - 1].kind,
            TokenKind::Word(w) if w.eq_ignore_ascii_case("instead")
        ) {
            Some(1)
        } else {
            None
        };
        if let Some(k) = trim_len {
            let inner_slice = &ts.tokens[ts.pos..ts.tokens.len() - k];
            let mut inner_ts = ts.sub_stream(inner_slice, ParseStage::Effect);
            if let Ok(inner) = parse_clause_seq(&mut inner_ts, None)
                && inner_ts.is_eof()
            {
                ts.commit_substream_eof(ts.tokens.len(), &inner_ts);
                return Ok(vec![Effect::ReplacePrevious(inner)]);
            }
        }
    }

    // 10. Trailing `if <cond>` on a sentence (`draw two cards if you control a Demon`,
    //     `Create five of those tokens instead if ...`, `Destroy that creature if it has mana value 4 or less instead if a permanent left the battlefield under your control this turn`)
    //     Iterate rightmost-first so nested `<body> if <inner> instead if <outer>` composes cleanly!
    for if_idx in (ts.pos + 1..ts.tokens.len()).rev() {
        if !matches!(
            ts.tokens[if_idx].kind,
            TokenKind::Word(w) if w.eq_ignore_ascii_case("if")
        ) {
            continue;
        }
        let mut body_end = if_idx;
        if body_end > ts.pos && matches!(ts.tokens[body_end - 1].kind, TokenKind::Comma) {
            body_end -= 1;
        }
        let body_slice = &ts.tokens[ts.pos..body_end];
        // Do not split an `if` that qualifies an `, except ...` copy-exception clause
        // (e.g. "Copy target creature spell you control, except it isn't legendary if the
        // spell is legendary" or "except it has haste if ..."); `parse_copy_exceptions`
        // handles those qualifiers in `parse_clause_seq`, and `wrap_optional_trailing_if`
        // still handles any genuine sentence-level trailing `if` afterward.
        if body_slice
            .iter()
            .any(|t| matches!(t.kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("except")))
        {
            continue;
        }
        let cond_slice = &ts.tokens[if_idx + 1..];
        let mut cond_ts = ts.sub_stream(cond_slice, ParseStage::Effect);
        let parsed_cond = try_parse(&mut cond_ts, parse_condition)
            .or_else(|_| try_parse(&mut cond_ts, exotic_patterns::parse_exotic_condition))
            .ok()
            .filter(|_| cond_ts.is_eof());
        if let Some(cond) = parsed_cond {
            let mut body_ts = ts.sub_stream(body_slice, ParseStage::Effect);
            if let Ok(body) = parse_sentence_top(&mut body_ts)
                && body_ts.is_eof()
                && !(body.len() > 1
                    && body.iter().any(|e| {
                        matches!(
                            e,
                            Effect::BranchCondition { .. } | Effect::DelayedTrigger { .. }
                        ) || matches!(
                            e,
                            Effect::ApplyReplacement { replacement, .. }
                                if matches!(
                                    replacement.as_ref(),
                                    crate::v2::ir::Replacement::ConditionalEnters { .. }
                                )
                        )
                    }))
            {
                ts.commit_substream_eof(ts.tokens.len(), &body_ts);
                return Ok(vec![Effect::BranchCondition {
                    condition: cond,
                    then_body: body,
                    else_body: Vec::new(),
                }]);
            }
        }
    }

    // 10b. Trailing `unless <player> [pays] <cost>` / `unless <cond>` on any sentence
    if let Some(u_idx) = find_top_level_word(ts.tokens, ts.pos, "unless")
        && u_idx > ts.pos
    {
        let body_slice = &ts.tokens[ts.pos..u_idx];
        let tail_slice = &ts.tokens[u_idx + 1..];
        let mut tail_ts = ts.sub_stream(tail_slice, ParseStage::Effect);
        let payer_opt =
            if tail_ts.eat_phrase(&["that", "permanent's", "controller", "or", "that", "player"]) {
                Some(PlayerRef::ThatPlayer)
            } else {
                try_parse(&mut tail_ts, parse_player_ref).ok()
            };
        if let Some(payer) = payer_opt {
            let pcp = tail_ts.checkpoint();
            let parsed_cost = if let Ok(c) = try_parse(&mut tail_ts, parse_unless_cost)
                && tail_ts.is_eof()
            {
                Some(c)
            } else {
                tail_ts.restore(pcp);
                let _ = tail_ts.eat_any_word(&["pays", "pay"]);
                if let Ok(c) = try_parse(&mut tail_ts, parse_unless_cost)
                    && tail_ts.is_eof()
                {
                    Some(c)
                } else {
                    None
                }
            };
            if let Some(cost) = parsed_cost {
                let mut body_ts = ts.sub_stream(body_slice, ParseStage::Effect);
                if let Ok(body) = parse_sentence_top(&mut body_ts)
                    && body_ts.is_eof()
                {
                    ts.commit_substream_eof(ts.tokens.len(), &body_ts);
                    return Ok(vec![Effect::Unless {
                        body,
                        payer: Some(payer),
                        cost: Some(cost),
                        condition: None,
                    }]);
                }
            }
        }
        let mut cond_ts = ts.sub_stream(tail_slice, ParseStage::Effect);
        let parsed_cond = try_parse(&mut cond_ts, parse_condition)
            .or_else(|_| try_parse(&mut cond_ts, exotic_patterns::parse_exotic_condition))
            .ok()
            .filter(|_| cond_ts.is_eof());
        if let Some(cond) = parsed_cond {
            let mut body_ts = ts.sub_stream(body_slice, ParseStage::Effect);
            if let Ok(body) = parse_clause_seq(&mut body_ts, None)
                && body_ts.is_eof()
            {
                ts.commit_substream_eof(ts.tokens.len(), &body_ts);
                return Ok(vec![Effect::Unless {
                    body,
                    payer: None,
                    cost: None,
                    condition: Some(cond),
                }]);
            }
        }
        // Fallback: `<body> unless <effect>` (`unless that player sacrifices it`, `unless that player discards two cards or sacrifices ...`, `unless you pay {1} for each ...`)
        let mut eff_ts = ts.sub_stream(tail_slice, ParseStage::Effect);
        if let Ok(unless) = parse_sentence_top(&mut eff_ts)
            && eff_ts.is_eof()
        {
            let mut body_ts = ts.sub_stream(body_slice, ParseStage::Effect);
            if let Ok(body) = parse_clause_seq(&mut body_ts, None)
                && body_ts.is_eof()
            {
                ts.commit_substream_eof(ts.tokens.len(), &body_ts);
                return Ok(vec![Effect::UnlessEffect { body, unless }]);
            }
        }
    }

    // 11. Trailing `at the beginning of <step>` / `at end of combat` / `when <trigger_event>` / `whenever <player> casts a spell` delayed suffix
    if let Some(effs) = exotic_patterns::try_parse_trailing_whenever(ts) {
        return Ok(effs);
    }
    if let Some(w_idx) = find_top_level_word(ts.tokens, ts.pos, "when")
        && w_idx > ts.pos
    {
        let body_slice = &ts.tokens[ts.pos..w_idx];
        let trig_slice = &ts.tokens[w_idx..];
        let mut trig_ts = ts.sub_stream(trig_slice, ParseStage::Effect);
        let parsed_trig = try_parse(&mut trig_ts, parse_trigger_header)
            .ok()
            .filter(|_| trig_ts.is_eof());
        if let Some(trig) = parsed_trig {
            let mut body_ts = ts.sub_stream(body_slice, ParseStage::Effect);
            if let Ok(body) = parse_clause_seq(&mut body_ts, None)
                && body_ts.is_eof()
            {
                ts.commit_substream_eof(ts.tokens.len(), &body_ts);
                return Ok(vec![Effect::DelayedTrigger {
                    trigger: DelayedTriggerKind::Event(trig),
                    body,
                }]);
            }
        }
    }
    if let Some(eoc_idx) = find_phrase_index(ts.tokens, ts.pos, &["at", "end", "of", "combat"])
        && eoc_idx > ts.pos
        && eoc_idx + 4 == ts.tokens.len()
    {
        let body_slice = &ts.tokens[ts.pos..eoc_idx];
        let mut body_ts = ts.sub_stream(body_slice, ParseStage::Effect);
        if let Ok(body) = parse_clause_seq(&mut body_ts, None)
            && body_ts.is_eof()
        {
            ts.commit_substream_eof(ts.tokens.len(), &body_ts);
            return Ok(vec![Effect::ScopedDuration {
                duration: Duration::UntilEndOfCombat,
                body,
            }]);
        }
    }
    if let Some(at_idx) = find_phrase_index(ts.tokens, ts.pos, &["at", "the", "beginning", "of"])
        && at_idx > ts.pos
    {
        let body_slice = &ts.tokens[ts.pos..at_idx];
        let step_slice = &ts.tokens[at_idx + 4..];
        let mut step_ts = ts.sub_stream(step_slice, ParseStage::Effect);
        const EXTRA_STEPS: &[(&[&str], crate::ast::TurnStepAst, crate::v2::ir::StepOwner)] = &[
            (
                &[
                    "the",
                    "declare",
                    "attackers",
                    "step",
                    "on",
                    "your",
                    "next",
                    "turn",
                ],
                crate::ast::TurnStepAst::DeclareAttackers,
                crate::v2::ir::StepOwner::YourNext,
            ),
            (
                &["that", "player's", "next", "declare", "attackers", "step"],
                crate::ast::TurnStepAst::DeclareAttackers,
                crate::v2::ir::StepOwner::ThatPlayer,
            ),
            (
                &["their", "next", "declare", "attackers", "step"],
                crate::ast::TurnStepAst::DeclareAttackers,
                crate::v2::ir::StepOwner::ThatPlayer,
            ),
            (
                &["your", "next", "upkeep", "step"],
                crate::ast::TurnStepAst::Upkeep,
                crate::v2::ir::StepOwner::YourNext,
            ),
            (
                &["your", "next", "main", "phase", "this", "turn"],
                crate::ast::TurnStepAst::MainPhase,
                crate::v2::ir::StepOwner::YourNext,
            ),
            (
                &["your", "next", "main", "phase"],
                crate::ast::TurnStepAst::MainPhase,
                crate::v2::ir::StepOwner::YourNext,
            ),
            (
                &["that", "player's", "next", "end", "step"],
                crate::ast::TurnStepAst::EndStep,
                crate::v2::ir::StepOwner::ThatPlayer,
            ),
            (
                &["their", "next", "end", "step"],
                crate::ast::TurnStepAst::EndStep,
                crate::v2::ir::StepOwner::ThatPlayer,
            ),
        ];
        // Unhinged (`Time Machine`): `your upkeep on your turn X in the next game you play with one of your opponents in this game[, where X is <val>]`
        let next_game_cp = step_ts.checkpoint();
        if let Ok((
            crate::ast::TurnStepAst::Upkeep,
            crate::v2::ir::StepOwner::Your | crate::v2::ir::StepOwner::YourNext,
        )) = try_parse(&mut step_ts, parse_step_with_owner)
            && step_ts.eat_phrase(&["on", "your", "turn"])
            && let Ok(ValueExpr::Var(crate::v2::ir::VarName::X)) =
                try_parse(&mut step_ts, parse_value_expr)
            && step_ts.eat_phrase(&["in", "the", "next", "game"])
            && matches!(
                try_parse(&mut step_ts, parse_player_ref),
                Ok(PlayerRef::You)
            )
            && step_ts.eat_phrase(&["play", "with"])
            && step_ts.next_number(false) == Some(1)
            && step_ts.eat_phrase(&["of", "your", "opponents", "in", "this", "game"])
        {
            let turn_val = if step_ts.eat_comma()
                && step_ts.eat_phrase(&["where", "x", "is"])
                && let Ok(v) = try_parse(&mut step_ts, parse_value_expr)
            {
                v
            } else {
                ValueExpr::Var(crate::v2::ir::VarName::X)
            };
            if step_ts.is_eof() {
                let mut body_ts = ts.sub_stream(body_slice, ParseStage::Effect);
                if let Ok(body) = parse_clause_seq(&mut body_ts, None)
                    && body_ts.is_eof()
                {
                    ts.commit_substream_eof(ts.tokens.len(), &body_ts);
                    return Ok(vec![Effect::DelayedTrigger {
                        trigger: DelayedTriggerKind::NextGameUpkeepOnTurn {
                            turn: Box::new(turn_val),
                        },
                        body,
                    }]);
                }
            }
        }
        step_ts.restore(next_game_cp);

        if let Ok((step, owner)) = EXTRA_STEPS
            .iter()
            .find_map(|&(p, s, o)| step_ts.eat_phrase(p).then_some((s, o)))
            .ok_or(())
            .or_else(|()| try_parse(&mut step_ts, parse_step_with_owner))
        {
            let trailing_cond = if step_ts.eat_word("if") {
                parse_condition(&mut step_ts).ok()
            } else {
                None
            };
            let trailing_unless = if trailing_cond.is_none() {
                let ucp = step_ts.checkpoint();
                if step_ts.eat_word("unless") {
                    let payer_opt = if step_ts.eat_phrase(&[
                        "that",
                        "player",
                        "or",
                        "that",
                        "planeswalker's",
                        "controller",
                    ]) {
                        Some(PlayerRef::ThatPlayer)
                    } else {
                        try_parse(&mut step_ts, parse_player_ref).ok()
                    };
                    if let Some(payer) = payer_opt
                        && step_ts.eat_any_word(&["pay", "pays"])
                        && let Ok(cost) = try_parse(&mut step_ts, parse_unless_cost)
                        && step_ts.eat_phrase(&["before", "that"])
                    {
                        let _ = step_ts.eat_any_word(&["draw", "upkeep"]);
                        if step_ts.eat_word("step") {
                            Some((payer, cost))
                        } else {
                            step_ts.restore(ucp);
                            None
                        }
                    } else {
                        step_ts.restore(ucp);
                        None
                    }
                } else {
                    step_ts.restore(ucp);
                    None
                }
            } else {
                None
            };
            let trailing_and = if trailing_cond.is_none()
                && trailing_unless.is_none()
                && step_ts.eat_word("and")
            {
                try_parse(&mut step_ts, parse_sentence_top).ok()
            } else {
                None
            };
            let trailing_then = if trailing_cond.is_none()
                && trailing_unless.is_none()
                && trailing_and.is_none()
                && step_ts.eat_comma()
                && step_ts.eat_word("then")
            {
                try_parse(&mut step_ts, parse_sentence_top).ok()
            } else {
                None
            };
            if step_ts.is_eof() {
                let mut body_ts = ts.sub_stream(body_slice, ParseStage::Effect);
                if let Ok(mut body) = parse_clause_seq(&mut body_ts, None)
                    && body_ts.is_eof()
                {
                    if let Some(extra) = trailing_then {
                        body.extend(extra);
                    }
                    ts.commit_substream_eof(ts.tokens.len(), &body_ts);
                    let delayed = Effect::DelayedTrigger {
                        trigger: DelayedTriggerKind::Step { step, owner },
                        body: if let Some(cond) = trailing_cond {
                            vec![Effect::BranchCondition {
                                condition: cond,
                                then_body: body,
                                else_body: Vec::new(),
                            }]
                        } else if let Some((payer, cost)) = trailing_unless {
                            vec![Effect::Unless {
                                body,
                                payer: Some(payer),
                                cost: Some(cost),
                                condition: None,
                            }]
                        } else {
                            body
                        },
                    };
                    let mut out = vec![delayed];
                    if let Some(more) = trailing_and {
                        out.extend(more);
                    }
                    return Ok(out);
                }
            }
        }
    }

    // 11b. Binary choice `<opt1> or <opt2>` (`pay 4 life or put the card on top of your library`)
    if let Some(or_idx) = find_top_level_word(ts.tokens, ts.pos, "or")
        && or_idx > ts.pos
        && !ts.tokens[ts.pos..or_idx]
            .iter()
            .any(|t| matches!(&t.kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("can't")))
    {
        let left_slice = &ts.tokens[ts.pos..or_idx];
        let right_slice = &ts.tokens[or_idx + 1..];
        let mut l_ts = ts.sub_stream(left_slice, ParseStage::Effect);
        let mut r_ts = ts.sub_stream(right_slice, ParseStage::Effect);
        if let Ok(left_effs) = parse_clause_seq(&mut l_ts, None)
            && l_ts.is_eof()
            && let Ok(right_effs) = parse_clause_seq(&mut r_ts, None)
            && r_ts.is_eof()
        {
            ts.commit_substream_eof(ts.tokens.len(), &r_ts);
            return Ok(vec![Effect::PromptChoice {
                chooser: PlayerRef::You,
                kind: ChoiceKind::ChooseBranch(vec![left_effs, right_effs]),
            }]);
        }
    }

    // 11c. Clause sequence with automatic player-actor propagation, plus trailing `, rounded up/down`, life-cap/up-to-times/sentence-modifier suffixes, and `for each <expr>` fallbacks!
    {
        let seq_cp = ts.checkpoint();
        if let Ok(mut effs) = parse_clause_seq(ts, None) {
            if ts.is_eof() {
                return Ok(effs);
            }
            let rcp = ts.checkpoint();
            if exotic_patterns::try_apply_life_cap_suffix(ts, &mut effs) && ts.is_eof() {
                return Ok(effs);
            }
            ts.restore(rcp);
            if exotic_patterns::try_apply_up_to_times_suffix(ts, &mut effs) && ts.is_eof() {
                return Ok(effs);
            }
            ts.restore(rcp);
            if exotic_patterns::try_apply_trailing_sentence_modifier(ts, &mut effs) && ts.is_eof() {
                return Ok(effs);
            }
            ts.restore(rcp);
            if let Some(round_up) = ts.eat_rounded_modifier()
                && ts.is_eof()
            {
                mark_rounding_in_effects(
                    &mut effs,
                    if round_up {
                        crate::ast::Rounding::Up
                    } else {
                        crate::ast::Rounding::Down
                    },
                );
                return Ok(effs);
            }
            ts.restore(rcp);
            if ts.eat_phrase(&["chosen", "at", "random"]) {
                let _ = ts.eat_phrase(&["from", "among", "your", "opponents"]);
                if ts.is_eof() {
                    return Ok(effs);
                }
            }
            ts.restore(rcp);
            if ts.eat_phrase(&["at", "random"]) && ts.is_eof() {
                return Ok(effs);
            }
            ts.restore(rcp);
            if ts.eat_phrase(&["if", "able"]) && ts.is_eof() {
                return Ok(effs);
            }
            ts.restore(rcp);
        }
        ts.restore(seq_cp);
        if let Some(effs) = sentence_ext::try_parse_trailing_for_each_sentence(ts) {
            return Ok(effs);
        }
        ts.restore(seq_cp);
        // Temporary continuous rule ending with `this turn` (e.g. `activated abilities of artifact tokens you control cost {2} less to activate this turn`).
        let rem_len = ts.tokens.len().saturating_sub(ts.pos);
        if rem_len >= 3
            && matches!(ts.tokens[ts.tokens.len() - 2].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("this"))
            && matches!(ts.tokens[ts.tokens.len() - 1].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("turn"))
        {
            let prefix = &ts.tokens[ts.pos..ts.tokens.len() - 2];
            let mut st_ts = ts.sub_stream(prefix, ParseStage::Static);
            if let Ok(st) = crate::v2::static_ability::parse_static_ability(&mut st_ts)
                && st_ts.is_eof()
            {
                ts.commit_substream_eof(ts.tokens.len(), &st_ts);
                return Ok(vec![apply_continuous(st, Duration::UntilEndOfTurn)]);
            }
        }
        ts.restore(seq_cp);
    }

    // 11d. Standalone `Target <flt>` sentence (`Indicate`: `Target permanent.`).
    // Must run only as a whole-sentence fallback after normal clause parsing fails so
    // `or`-clause splitting never hijacks `Target <X> or <Y> <verb>...`.
    {
        let tcp = ts.checkpoint();
        if ts.pos == 0
            && ts.eat_word("target")
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && !flt.is_empty()
            && ts.is_eof()
        {
            return Ok(vec![Effect::TargetOnly(Box::new(flt))]);
        }
        ts.restore(tcp);
    }

    // 12. Clause sequence with automatic player-actor propagation.
    parse_clause_seq(ts, None)
}

fn parse_villainous_choice(ts: &mut TokenStream<'_>) -> PResult<Effect> {
    let chooser = parse_player_ref(ts)?;
    if !ts.eat_any_phrase(&[
        &["faces", "a", "villainous", "choice"],
        &["face", "a", "villainous", "choice"],
    ]) {
        return Err(ts.err("expected `face(s) a villainous choice`"));
    }
    if !ts.eat_em_dash() {
        return Err(ts.err("expected em dash after `villainous choice`"));
    }
    parse_villainous_options(ts, chooser)
}

fn parse_villainous_options(ts: &mut TokenStream<'_>, chooser: PlayerRef) -> PResult<Effect> {
    // Split remaining tokens on `, or ` so BOTH options retain internal `, then` and `and` clauses!
    let or_idx = find_comma_or(ts.tokens, ts.pos)
        .ok_or_else(|| ts.err("expected `, or` separating villainous choice options"))?;
    let mut ts1 = ts.sub_stream(&ts.tokens[ts.pos..or_idx], ParseStage::Effect);
    let b1 = parse_sentence_top(&mut ts1)?;
    ts1.expect_eof()?;
    let mut ts2 = ts.sub_stream(&ts.tokens[or_idx + 2..], ParseStage::Effect);
    let b2 = parse_sentence_top(&mut ts2)?;
    ts2.expect_eof()?;
    ts.commit_substream_eof(ts.tokens.len(), &ts2);
    Ok(prompt_choice(
        chooser,
        ChoiceKind::VillainousChoice {
            options: vec![b1, b2],
        },
    ))
}

/// Parse a sequence of clauses joined by `, then`, `, and`, or `and`, propagating any explicit
/// non-`You` leading player actor forward to subsequent bare-verb clauses!
fn parse_clause_seq(
    ts: &mut TokenStream<'_>,
    inherited_actor: Option<PlayerRef>,
) -> PResult<Vec<Effect>> {
    parse_clause_seq_with_actor(ts, inherited_actor).map(|(effects, _)| effects)
}

pub(super) fn parse_clause_seq_with_actor(
    ts: &mut TokenStream<'_>,
    inherited_actor: Option<PlayerRef>,
) -> PResult<(Vec<Effect>, Option<PlayerRef>)> {
    let (first_effs, mut active_actor) = parse_single_clause(ts, inherited_actor)?;
    let mut effects = wrap_optional_trailing_if(ts, first_effs);

    loop {
        if ts.is_eof() {
            break;
        }
        if ts.peek_phrase(&["so", "on", "for"])
            && let Some(expanded) = sentence_ext::try_parse_inline_do_same_or_repeat(ts, &effects)
        {
            effects.extend(expanded);
            continue;
        }
        let cp = ts.checkpoint();
        let sep = if ts.eat_comma() {
            let _ = ts.eat_word("then") || ts.eat_word("and");
            true
        } else {
            ts.eat_word("and")
        };
        if !sep {
            ts.restore(cp);
            break;
        }
        // Optional `then` after `and`
        let _ = ts.eat_word("then");
        if let Some(expanded) = try_parse_do_the_same_for_subtypes(ts, &effects) {
            effects.extend(expanded);
            continue;
        }
        if let Some(expanded) = sentence_ext::try_parse_inline_do_same_or_repeat(ts, &effects) {
            effects.extend(expanded);
            continue;
        }
        match try_parse(ts, |s| parse_single_clause(s, active_actor)) {
            Ok((next_effs, next_actor)) => {
                let wrapped = wrap_optional_trailing_if(ts, next_effs);
                // When a `, then` / `and` continuation inherits `ThatPlayer` (no new explicit
                // player subject) right after `ForEach(PlayersMatching(_))`, keep the continuation
                // inside that loop's body so `ThatPlayer` stays bound to the filtered player subset
                // (e.g. Wheel of Misfortune: "Each player who didn't choose the lowest number
                // discards their hand, then draws seven cards.").
                if active_actor == Some(PlayerRef::ThatPlayer)
                    && (next_actor.is_none() || next_actor == active_actor)
                    && let Some(Effect::ForEach {
                        over: ForEachDomain::PlayersMatching(subject),
                        body,
                    }) = effects.last_mut()
                    && !matches!(subject.as_ref(), SubjectRef::TargetPlayer { .. })
                {
                    body.extend(wrapped);
                } else {
                    effects.extend(wrapped);
                }
                if next_actor.is_some() {
                    active_actor = next_actor;
                }
            }
            Err(_) => {
                // Allow a trailing sentence-level frame after `, then` / `, and` when it consumes to EOF
                // (e.g. `, and until your next turn, ...`, `, and at the beginning of ..., ...`,
                // `, then faces a villainous choice -- ...`).
                let rem_cp = ts.checkpoint();
                if let Ok(tail_effs) = try_parse(ts, parse_sentence_top)
                    && ts.is_eof()
                {
                    effects.extend(tail_effs);
                    break;
                }
                ts.restore(rem_cp);
                // Also support inherited-actor villainous choice after `, then`
                if let Some(actor) = active_actor
                    && ts.eat_any_phrase(&[
                        &["faces", "a", "villainous", "choice"],
                        &["face", "a", "villainous", "choice"],
                    ])
                    && ts.eat_em_dash()
                    && let Ok(vc) = try_parse(ts, |s| parse_villainous_options(s, actor))
                {
                    effects.push(vc);
                    break;
                }
                ts.restore(cp);
                break;
            }
        }
    }

    Ok((effects, active_actor))
}

fn wrap_optional_trailing_if(ts: &mut TokenStream<'_>, effs: Vec<Effect>) -> Vec<Effect> {
    let cp = ts.checkpoint();
    if ts.eat_word("if")
        && let Ok(cond) = try_parse(ts, parse_condition)
            .or_else(|_| try_parse(ts, exotic_patterns::parse_exotic_condition))
    {
        return vec![Effect::BranchCondition {
            condition: cond,
            then_body: effs,
            else_body: Vec::new(),
        }];
    }
    ts.restore(cp);
    effs
}

/// Parse one atomic clause, returning `(Vec<Effect>, Option<PlayerRef>)` where the second element
/// is the clause's explicit player actor (for propagation across `and` / `, then`).
fn parse_single_clause(
    ts: &mut TokenStream<'_>,
    inherited_actor: Option<PlayerRef>,
) -> PResult<(Vec<Effect>, Option<PlayerRef>)> {
    // `all damage [already] dealt to <subj> is healed` / `all damage marked on <subj> is removed`
    {
        let hcp = ts.checkpoint();
        if (ts.eat_phrase(&["all", "damage", "already", "dealt", "to"])
            || ts.eat_phrase(&["all", "damage", "dealt", "to"])
            || ts.eat_phrase(&["all", "damage", "marked", "on"]))
            && let Ok(subj) = try_parse(ts, parse_subject_ref)
            && (ts.eat_phrase(&["is", "healed"]) || ts.eat_phrase(&["is", "removed"]))
        {
            return Ok((
                vec![mutate_obj(
                    subj,
                    ObjectMutation::StateAction(
                        crate::v2::ir::ObjectStateAction::RemoveAllMarkedDamage,
                    ),
                    Duration::Instant,
                )],
                inherited_actor,
            ));
        }
        ts.restore(hcp);
    }
    // A0. `you may spend [colorless] mana as though it were mana of any color/type to cast that spell / those spells / it`
    //     OR `[you] [may] pay <cost> rather than pay [~'s | this spell's | its | that spell's] mana cost` (Zendikar Traps, `Bolas's Citadel`, `Xander's Pact`)
    {
        let acp = ts.checkpoint();
        let _ = ts.eat_word("you");
        let _ = ts.eat_word("may");
        if let Ok(costs) = try_parse(ts, crate::v2::cost::parse_cost_list)
            && ts.eat_any_phrase(&[&["rather", "than", "pay"], &["rather", "than", "paying"]])
            && (ts.eat_any_phrase(&[
                &["its", "mana", "cost"],
                &["that", "spell's", "mana", "cost"],
                &["this", "spell's", "mana", "cost"],
                &["that", "mana"],
            ]) || (ts.eat_tilde() && ts.eat_phrase(&["'s", "mana", "cost"])))
        {
            return Ok((
                vec![apply_continuous(
                    StaticAbility::AlternativeCost(costs),
                    Duration::Instant,
                )],
                Some(PlayerRef::You),
            ));
        }
        ts.restore(acp);
    }
    {
        let scp = ts.checkpoint();
        let spend_actor = if ts.eat_phrase(&["you", "may", "spend"]) {
            Some(PlayerRef::You)
        } else if ts.eat_any_phrase(&[
            &["they", "may", "spend"],
            &["that", "player", "may", "spend"],
        ]) {
            Some(PlayerRef::ThatPlayer)
        } else {
            None
        };
        if let Some(actor) = spend_actor {
            let _ = ts.eat_word("colorless");
            if ts.eat_phrase(&["mana", "as", "though", "it", "were", "mana", "of", "any"])
                && let Some(action) = if ts.eat_word("type") {
                    Some(PlayerActionKind::SpendManaAsAnyType)
                } else if ts.eat_word("color") {
                    Some(PlayerActionKind::SpendManaAsAnyColor)
                } else {
                    None
                }
            {
                let mut ok = true;
                if ts.eat_phrase(&["to", "cast"]) {
                    ok = ts.eat_any_phrase(&[
                        &["a", "spell", "this", "way"],
                        &["spells", "this", "way"],
                        &["that", "spell"],
                        &["those", "spells"],
                        &["that", "card"],
                        &["those", "cards"],
                        &["it"],
                        &["them"],
                    ]) || try_parse(ts, parse_object_filter).is_ok();
                } else if ts.eat_phrase(&["to", "pay"]) {
                    ok = ts.eat_any_phrase(&[
                        &["that", "spell's", "mana", "cost"],
                        &["its", "mana", "cost"],
                        &["the", "mana", "cost"],
                    ]) || try_parse(ts, parse_object_filter).is_ok();
                } else if ts.eat_phrase(&["to", "activate"]) {
                    ok = ts.eat_any_phrase(&[
                        &["abilities", "of", "that", "permanent"],
                        &["those", "abilities"],
                        &["that", "ability"],
                        &["abilities"],
                    ]);
                }
                if ok {
                    let dur = subject_combat::parse_trailing_duration(ts)
                        .unwrap_or(Duration::UntilEndOfTurn);
                    return Ok((vec![player_action(actor, action, dur)], Some(actor)));
                }
            }
        }
        ts.restore(scp);
        if ts.eat_phrase(&["mana", "of", "any"])
            && let Some(action) = if ts.eat_word("type") {
                Some(PlayerActionKind::SpendManaAsAnyType)
            } else if ts.eat_word("color") {
                Some(PlayerActionKind::SpendManaAsAnyColor)
            } else {
                None
            }
            && ts.eat_phrase(&["can", "be", "spent", "to", "cast"])
            && (ts.eat_any_phrase(&[
                &["a", "spell", "this", "way"],
                &["spells", "this", "way"],
                &["that", "spell"],
                &["those", "spells"],
                &["that", "card"],
                &["those", "cards"],
                &["it"],
                &["them"],
            ]) || try_parse(ts, parse_object_filter).is_ok())
        {
            return Ok((
                vec![player_action(
                    inherited_actor.unwrap_or(PlayerRef::You),
                    action,
                    Duration::UntilEndOfTurn,
                )],
                inherited_actor,
            ));
        }
        ts.restore(scp);
    }

    // A. Spend restriction (`Spend this mana only to ...` / `This mana can't be spent to ...`)
    if ts.eat_phrase(&["this", "mana", "can't", "be", "spent", "to"]) {
        let forbid = |purpose| {
            Ok((
                vec![mutate_player(
                    PlayerRef::You,
                    PlayerMutation::ManaRule(ManaRuleKind::SpendForbidden(purpose)),
                    Duration::Instant,
                )],
                Some(PlayerRef::You),
            ))
        };
        if ts.eat_word("cast")
            && let Ok(flt) = try_parse(ts, parse_object_filter)
        {
            return forbid(crate::v2::ir::ManaSpendPurpose::CastSpells(Some(flt)));
        }
        if ts.eat_any_phrase(&[&["activate", "abilities"], &["activate", "an", "ability"]]) {
            let flt = if ts.eat_word("of") {
                let f = opt(ts, parse_object_filter);
                let _ = ts.eat_any_word(&["source", "sources"]);
                f
            } else {
                None
            };
            return forbid(crate::v2::ir::ManaSpendPurpose::ActivateAbilities(flt));
        }
        if let Some(purpose) = restrictions::try_parse_extra_mana_spend_purpose(ts) {
            return forbid(purpose);
        }
        return Err(ts.err("expected mana spend purpose after `This mana can't be spent to`"));
    }
    if ts.eat_phrase(&["spend", "this", "mana", "only", "on"]) {
        if ts.eat_phrase(&["costs", "that", "contain"])
            && let Some(mc) = ts.eat_mana_cost()
        {
            if mc.symbols == [crate::v2::ir::ManaSymbol::VariableX] {
                return Ok((
                    vec![mutate_player(
                        PlayerRef::You,
                        PlayerMutation::ManaRule(ManaRuleKind::SpendPurpose(
                            crate::v2::ir::ManaSpendPurpose::CostsContainingX,
                        )),
                        Duration::Instant,
                    )],
                    Some(PlayerRef::You),
                ));
            }
            if mc.symbols == [crate::v2::ir::ManaSymbol::Colorless] {
                return Ok((
                    vec![mutate_player(
                        PlayerRef::You,
                        PlayerMutation::ManaRule(ManaRuleKind::SpendPurpose(
                            crate::v2::ir::ManaSpendPurpose::CostsContainingColorless,
                        )),
                        Duration::Instant,
                    )],
                    Some(PlayerRef::You),
                ));
            }
        }
        return Err(ts.err("expected mana spend purpose after `Spend this mana only on`"));
    }
    if ts.eat_phrase(&["spend", "this", "mana", "only", "to"]) {
        if ts.eat_phrase(&["cast", "spells", "from"]) {
            let zref = parse_zone_ref(ts)?;
            return Ok((
                vec![mutate_player(
                    PlayerRef::You,
                    PlayerMutation::ManaRule(ManaRuleKind::SpendRestriction(ManaSpendRule {
                        only_for: true,
                        cast_from_zone: Some(zref.zone),
                        spell_filter: None,
                    })),
                    Duration::Instant,
                )],
                Some(PlayerRef::You),
            ));
        }
        let mut purposes = Vec::new();
        loop {
            let pcp = ts.checkpoint();
            if !purposes.is_empty() {
                let had_comma = ts.eat_comma();
                let had_conj = ts.eat_any_word(&["or", "and"]);
                if !had_comma && !had_conj {
                    ts.restore(pcp);
                    break;
                }
                let _ = ts.eat_word("to");
            }
            if let Some(purpose) = restrictions::try_parse_extra_mana_spend_purpose(ts) {
                purposes.push(purpose);
            } else if ts.eat_phrase(&["foretell", "a", "card", "from", "your", "hand"]) {
                purposes.push(crate::v2::ir::ManaSpendPurpose::Foretell);
            } else if ts
                .eat_any_phrase(&[&["activate", "abilities"], &["activate", "an", "ability"]])
            {
                let flt = if ts.eat_word("of") {
                    let f = opt(ts, parse_object_filter);
                    let _ = ts.eat_any_word(&["source", "sources"]);
                    f
                } else {
                    None
                };
                purposes.push(crate::v2::ir::ManaSpendPurpose::ActivateAbilities(flt));
            } else if ts.eat_word("cast") {
                if ts.eat_phrase(&["spells", "from"])
                    && let Ok(zref) = try_parse(ts, parse_zone_ref)
                {
                    purposes.push(crate::v2::ir::ManaSpendPurpose::CastFromZone(zref.zone));
                } else if let Ok(flt) = try_parse(ts, parse_object_filter) {
                    purposes.push(crate::v2::ir::ManaSpendPurpose::CastSpells(Some(flt)));
                } else {
                    ts.restore(pcp);
                    break;
                }
            } else if matches!(
                purposes.last(),
                Some(crate::v2::ir::ManaSpendPurpose::CastSpells(_))
            ) && let Ok(flt) = try_parse(ts, parse_object_filter)
            {
                purposes.push(crate::v2::ir::ManaSpendPurpose::CastSpells(Some(flt)));
            } else {
                ts.restore(pcp);
                break;
            }
        }
        if purposes.len() == 1
            && let Some(crate::v2::ir::ManaSpendPurpose::CastSpells(Some(flt))) = purposes.first()
        {
            return Ok((
                vec![mutate_player(
                    PlayerRef::You,
                    PlayerMutation::ManaRule(ManaRuleKind::SpendRestriction(ManaSpendRule {
                        only_for: true,
                        cast_from_zone: None,
                        spell_filter: Some(flt.clone()),
                    })),
                    Duration::Instant,
                )],
                Some(PlayerRef::You),
            ));
        }
        if !purposes.is_empty() {
            let purpose = if purposes.len() == 1 {
                purposes.remove(0)
            } else {
                crate::v2::ir::ManaSpendPurpose::AnyOf(purposes)
            };
            return Ok((
                vec![mutate_player(
                    PlayerRef::You,
                    PlayerMutation::ManaRule(ManaRuleKind::SpendPurpose(purpose)),
                    Duration::Instant,
                )],
                Some(PlayerRef::You),
            ));
        }
        return Err(ts.err("expected mana spend purpose after `Spend this mana only to`"));
    }

    // B. Standalone additional combat phase (`After this phase, there is an additional combat phase` /
    //    `there is an additional combat phase after this phase`)
    if let Some(ac) = opt(ts, parse_additional_combat) {
        return Ok((vec![ac], inherited_actor));
    }

    // C. Replacement sentence embedded inside a spell (`The next Construct spell you cast this turn enters with ...`)
    if let Ok(rep) = try_parse(ts, parse_replacement) {
        return Ok((
            vec![apply_replacement(rep, Duration::UntilEndOfTurn)],
            inherited_actor,
        ));
    }

    // D. Static sentence embedded inside a spell (`The next enchantment spell you cast this turn can't be countered`,
    //    `creatures can't attack`, `players and permanents can't be the targets of ...`)
    if let Some(st_eff) = opt(ts, parse_temporary_static_clause) {
        return Ok((vec![st_eff], inherited_actor));
    }

    // E. Check for explicit leading player actor (`Each player`, `Each opponent`, `They`, `That player`,
    //    `Target opponent`, `An opponent`, `You`, `The player with the lowest life total`,
    //    `Each opponent dealt combat damage this game by <flt>`)
    {
        let cp = ts.checkpoint();
        // `Each opponent dealt combat damage this game by <flt> <action>`
        if let Ok(SubjectRef::PlayersDealtCombatDamageBy {
            player,
            source,
            this_game,
        }) = try_parse(ts, parse_subject_ref)
        {
            let _ = ts.eat_word("each");
            let optional = ts.eat_word("may");
            let _ = ts.eat_word("also");
            let body = if let Ok((b, _)) =
                try_parse(ts, |s| parse_player_verb_frame(s, PlayerRef::ThatPlayer))
            {
                b
            } else if !optional && *source != ObjectFilter::default() && ts.eat_word("can't") {
                subject_combat::parse_subject_cant(ts, SubjectRef::Player(PlayerRef::ThatPlayer))?
            } else {
                parse_player_verb_frame(ts, PlayerRef::ThatPlayer)?.0
            };
            if !body.is_empty() {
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
                        over: ForEachDomain::PlayersMatching(Box::new(
                            SubjectRef::PlayersDealtCombatDamageBy {
                                player,
                                source,
                                this_game,
                            },
                        )),
                        body: wrapped,
                    }],
                    Some(player),
                ));
            }
        }
        ts.restore(cp);
    }

    // `the damage can't be prevented` as a clause
    if ts.eat_phrase(&["the", "damage", "can't", "be", "prevented"]) {
        return Ok((
            vec![apply_continuous(
                StaticAbility::RuleRestriction {
                    subject: None,
                    rule: RuleRestrictionKind::DamageCantBePrevented,
                    condition: None,
                },
                Duration::UntilEndOfTurn,
            )],
            inherited_actor,
        ));
    }

    // `<player>'s life total becomes [equal to] <val>` / `it becomes [equal to] <val>` as a clause
    {
        let lcp = ts.checkpoint();
        if let Some(player) = eat_possessive_life_total_becomes(ts) {
            let _ = ts.eat_phrase(&["equal", "to"]);
            if let Ok(amount) = try_parse(ts, parse_value_expr) {
                return Ok((
                    vec![Effect::AdjustLife {
                        player,
                        amount,
                        op: crate::v2::ir::LifeOp::Set,
                    }],
                    Some(player),
                ));
            }
        }
        ts.restore(lcp);
    }

    if ts.eat_phrase(&["their", "life", "total", "can't", "change"]) {
        let duration = subject_verbs::parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
        return Ok((
            vec![player_action(
                PlayerRef::ThatPlayer,
                PlayerActionKind::LifeTotalCantChange,
                duration,
            )],
            Some(PlayerRef::ThatPlayer),
        ));
    }
    if ts.eat_phrase(&["your", "life", "total", "can't", "change"]) {
        let duration = subject_verbs::parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
        return Ok((
            vec![player_action(
                PlayerRef::You,
                PlayerActionKind::LifeTotalCantChange,
                duration,
            )],
            Some(PlayerRef::You),
        ));
    }

    // `only <player1> [and <player2>] can <perm1> [and <perm2>]` (`Choose Your Champion`)
    {
        let ocp = ts.checkpoint();
        if ts.eat_word("only")
            && let Ok(p1) = try_parse(ts, parse_player_ref)
        {
            let mut players = vec![p1];
            loop {
                let acp = ts.checkpoint();
                if ts.eat_word("and")
                    && let Ok(p_next) = try_parse(ts, parse_player_ref)
                {
                    players.push(p_next);
                } else {
                    ts.restore(acp);
                    break;
                }
            }
            if ts.eat_word("can") {
                let mut permissions = Vec::new();
                let mut perm_ok = true;
                loop {
                    if ts.eat_phrase(&["cast", "spells"]) {
                        permissions.push(crate::v2::ir::PlayerActionPermission::CastSpells);
                    } else if ts.eat_phrase(&["attack", "with", "creatures"]) {
                        permissions
                            .push(crate::v2::ir::PlayerActionPermission::AttackWithCreatures);
                    } else {
                        perm_ok = false;
                        break;
                    }
                    let acp = ts.checkpoint();
                    if !ts.eat_word("and") {
                        ts.restore(acp);
                        break;
                    }
                    // Trailing `and` requires another valid permission; otherwise fail closed.
                }
                if perm_ok && !permissions.is_empty() {
                    let duration = subject_verbs::parse_trailing_duration(ts)
                        .unwrap_or(Duration::UntilEndOfTurn);
                    return Ok((
                        vec![apply_continuous(
                            StaticAbility::OnlyPlayersCan {
                                players,
                                permissions,
                            },
                            duration,
                        )],
                        None,
                    ));
                }
            }
        }
        ts.restore(ocp);
    }

    // Explicit `You and <player2> [may] [each] <verb1> [(, then | and | then) <verbN>]*`
    // (`You and target opponent each create a Treasure token`, `Cait, Cage Brawler`, `Karazikar`, `Mages' Contest`)
    // Emits every chained verb frame for BOTH `You` and `<player2>` (never drops `You`, rejects
    // `another`, and returns `None` as propagated actor so trailing clauses can't silently drop `You`).
    {
        let p2_cp = ts.checkpoint();
        if ts.eat_phrase(&["you", "and"]) {
            let other_opt = if ts.eat_phrase(&["target", "spell's", "controller"]) {
                Some(PlayerRef::TargetSpellController)
            } else {
                try_parse(ts, parse_player_ref).ok()
            };
            if let Some(other) = other_opt {
                let mut optional = ts.eat_word("may");
                let _ = ts.eat_word("each");
                if !optional {
                    optional = ts.eat_word("may");
                }
                let mut combined = Vec::new();
                let mut you_all = Vec::new();
                let mut other_all = Vec::new();
                let mut parsed_any = false;
                loop {
                    let step_cp = ts.checkpoint();
                    if parsed_any {
                        let had_comma = ts.eat_comma();
                        let had_then = ts.eat_word("then");
                        let had_and = !had_then && ts.eat_word("and");
                        if !had_then && !had_and {
                            ts.restore(step_cp);
                            break;
                        }
                        let _ = had_comma;
                    }
                    let verb_cp = ts.checkpoint();
                    if let Ok((you_body, _)) =
                        try_parse(ts, |s| parse_player_verb_frame(s, PlayerRef::You))
                    {
                        let end_pos = ts.pos;
                        ts.restore(verb_cp);
                        if let Ok((mut other_body, _)) =
                            try_parse(ts, |s| parse_player_verb_frame(s, other))
                            && ts.pos == end_pos
                        {
                            let other_zone_owner = match other {
                                PlayerRef::TargetOpponent => {
                                    Some(crate::v2::ir::ZoneOwner::TargetOpponent)
                                }
                                PlayerRef::TargetPlayer => {
                                    Some(crate::v2::ir::ZoneOwner::TargetPlayer)
                                }
                                PlayerRef::ThatPlayer
                                | PlayerRef::EachPlayer
                                | PlayerRef::EachOpponent
                                | PlayerRef::AnyOpponent => {
                                    Some(crate::v2::ir::ZoneOwner::ThatPlayer)
                                }
                                _ => None,
                            };
                            if let Some(zo) = other_zone_owner {
                                rewrite_you_zone_owners_in_effects(&mut other_body, zo);
                            }
                            if optional {
                                you_all.extend(you_body);
                                other_all.extend(other_body);
                            } else if you_body.len() == 1
                                && you_body == other_body
                                && let Effect::ExchangeControl {
                                    subject: SubjectRef::Group(flt),
                                } = &you_body[0]
                                && flt.predicates.iter().any(|p| {
                                    matches!(
                                        p,
                                        crate::v2::ir::FilterPredicate::ControlledByPlayerRef(
                                            PlayerRef::EachPlayer
                                        )
                                    )
                                })
                                && let Some(other_ctrl) = match other {
                                    PlayerRef::TargetPlayer => {
                                        Some(crate::ast::ControllerRelation::TargetPlayer)
                                    }
                                    PlayerRef::TargetOpponent => {
                                        Some(crate::ast::ControllerRelation::TargetOpponent)
                                    }
                                    PlayerRef::AnyOpponent => {
                                        Some(crate::ast::ControllerRelation::Opponent)
                                    }
                                    PlayerRef::ThatPlayer => {
                                        Some(crate::ast::ControllerRelation::ThatPlayer)
                                    }
                                    _ => None,
                                }
                            {
                                let mut your_flt = (**flt).clone();
                                your_flt.controller = Some(crate::ast::ControllerRelation::You);
                                your_flt.predicates.retain(|p| {
                                    !matches!(
                                        p,
                                        crate::v2::ir::FilterPredicate::ControlledByPlayerRef(
                                            PlayerRef::EachPlayer
                                        )
                                    )
                                });
                                let mut other_flt = your_flt.clone();
                                other_flt.controller = Some(other_ctrl);
                                combined.push(Effect::ExchangeControl {
                                    subject: SubjectRef::Compound(vec![
                                        SubjectRef::Group(Box::new(your_flt)),
                                        SubjectRef::Group(Box::new(other_flt)),
                                    ]),
                                });
                            } else if you_body.len() == 1
                                && other_body.len() == 1
                                && let (
                                    Effect::MutateObject {
                                        subject: SubjectRef::All(f_you) | SubjectRef::Group(f_you),
                                        mutation:
                                            ObjectMutation::GainControl {
                                                controller: PlayerRef::You,
                                            },
                                        duration: d_you,
                                    },
                                    Effect::MutateObject {
                                        subject:
                                            SubjectRef::All(f_other) | SubjectRef::Group(f_other),
                                        mutation:
                                            ObjectMutation::GainControl {
                                                controller: c_other,
                                            },
                                        duration: d_other,
                                    },
                                ) = (&you_body[0], &other_body[0])
                                && *c_other == other
                                && d_you == d_other
                                && f_you.controller
                                    == Some(crate::ast::ControllerRelation::Opponent)
                                && let Some(other_ctrl) = match other {
                                    PlayerRef::TargetPlayer => {
                                        Some(crate::ast::ControllerRelation::TargetPlayer)
                                    }
                                    PlayerRef::TargetOpponent => {
                                        Some(crate::ast::ControllerRelation::TargetOpponent)
                                    }
                                    PlayerRef::AnyOpponent => {
                                        Some(crate::ast::ControllerRelation::Opponent)
                                    }
                                    PlayerRef::ThatPlayer => {
                                        Some(crate::ast::ControllerRelation::ThatPlayer)
                                    }
                                    _ => None,
                                }
                            {
                                // Reciprocal two-player board control swap (e.g. Reins of Power:
                                // "You and that opponent each gain control of all creatures the
                                // other controls until end of turn"): bind each side strictly to
                                // `other_ctrl` and `You`, never generic `Opponent` (third players).
                                let mut you_gains = (**f_you).clone();
                                you_gains.controller = Some(other_ctrl);
                                let mut other_gains = (**f_other).clone();
                                other_gains.controller = Some(crate::ast::ControllerRelation::You);
                                combined.push(Effect::MutateObject {
                                    subject: SubjectRef::All(Box::new(you_gains)),
                                    mutation: ObjectMutation::GainControl {
                                        controller: PlayerRef::You,
                                    },
                                    duration: d_you.clone(),
                                });
                                combined.push(Effect::MutateObject {
                                    subject: SubjectRef::All(Box::new(other_gains)),
                                    mutation: ObjectMutation::GainControl { controller: other },
                                    duration: d_other.clone(),
                                });
                            } else {
                                combined.extend(you_body);
                                combined.extend(other_body);
                            }
                            parsed_any = true;
                            continue;
                        }
                    }
                    ts.restore(step_cp);
                    break;
                }
                if parsed_any {
                    if optional {
                        combined.push(Effect::Optional {
                            actor: PlayerRef::You,
                            body: you_all,
                        });
                        combined.push(Effect::Optional {
                            actor: other,
                            body: other_all,
                        });
                    }
                    return Ok((combined, None));
                }
            }
        }
        ts.restore(p2_cp);
    }

    // Stage 4C compound/quantified player clauses & exotic atomic clauses
    if let Ok(res) = try_parse(ts, |s| {
        exotic_patterns::parse_exotic_clause(s, inherited_actor)
    }) {
        return Ok(res);
    }

    // Compound possessive player actors and embedded blocking clauses
    if let Ok(res) = try_parse(ts, sentence_ext::parse_possessive_player_clause) {
        return Ok(res);
    }

    // Bare plural `Opponents` as explicit player actor (`Academic Probation`: `Opponents can't cast spells with the chosen name until your next turn`)
    {
        let ocp = ts.checkpoint();
        if ts.eat_word("opponents") {
            let _ = ts.eat_word("each");
            let optional = ts.eat_word("may");
            if let Ok((body, _)) =
                try_parse(ts, |s| parse_player_verb_frame(s, PlayerRef::EachOpponent))
            {
                let effs = if optional {
                    vec![Effect::Optional {
                        actor: PlayerRef::EachOpponent,
                        body,
                    }]
                } else {
                    body
                };
                return Ok((effs, Some(PlayerRef::EachOpponent)));
            }
            if !optional
                && ts.eat_word("can't")
                && let Ok(effs) = try_parse(ts, |s| {
                    subject_combat::parse_subject_cant(
                        s,
                        SubjectRef::Player(PlayerRef::EachOpponent),
                    )
                })
            {
                return Ok((effs, Some(PlayerRef::EachOpponent)));
            }
        }
        ts.restore(ocp);
    }

    // Explicit player prefix + optional `each` + optional restrictive relative (`who can't`, `who didn't`, `with no cards in hand`) + optional `may` + verb frame
    {
        let cp = ts.checkpoint();
        if let Ok(player) = try_parse(ts, parse_player_ref) {
            let had_each = ts.eat_word("each");
            if player == PlayerRef::You && had_each {
                let optional = ts.eat_word("may");
                let _ = ts.eat_word("also");
                let verb_cp = ts.checkpoint();
                if let Ok((mut you_body, _)) =
                    try_parse(ts, |s| parse_player_verb_frame(s, PlayerRef::You))
                {
                    let end_pos = ts.pos;
                    ts.restore(verb_cp);
                    if let Ok((mut other_body, _)) =
                        try_parse(ts, |s| parse_player_verb_frame(s, PlayerRef::ThatPlayer))
                        && ts.pos == end_pos
                    {
                        rewrite_you_zone_owners_in_effects(
                            &mut other_body,
                            crate::v2::ir::ZoneOwner::ThatPlayer,
                        );
                        rewrite_you_each_revealed_preds(
                            &mut you_body,
                            PlayerRef::You,
                            PlayerRef::ThatPlayer,
                        );
                        rewrite_you_each_revealed_preds(
                            &mut other_body,
                            PlayerRef::ThatPlayer,
                            PlayerRef::You,
                        );
                        let mut effs = Vec::new();
                        if optional {
                            effs.push(Effect::Optional {
                                actor: PlayerRef::You,
                                body: you_body,
                            });
                            effs.push(Effect::Optional {
                                actor: PlayerRef::ThatPlayer,
                                body: other_body,
                            });
                        } else {
                            effs.extend(you_body);
                            effs.extend(other_body);
                        }
                        return Ok((effs, None));
                    }
                    ts.restore(verb_cp);
                }
            }
            let _ = ts.eat_word("also");
            if !(ts.peek_phrase(&["simultaneously", "planeswalk"])
                || ts.peek_phrase(&["simultaneously", "planeswalks"]))
            {
                let _ = ts.eat_word("simultaneously");
            }
            let _ = ts.eat_phrase(&["chosen", "at", "random"]);
            if let Ok(res) = try_parse(ts, |s| {
                sentence_ext::parse_player_relative_clause(s, player)
            }) {
                return Ok(res);
            }
            // `<player> who can't/didn't/doesn't [<prior_verb> this way] <verb>`
            {
                const WHO_NEG: &[&[&str]] =
                    &[&["who", "can't"], &["who", "didn't"], &["who", "doesn't"]];
                let wd_cp = ts.checkpoint();
                if ts.eat_any_phrase(WHO_NEG) {
                    if let Some(tw_idx) = find_phrase_index(ts.tokens, ts.pos, &["this", "way"])
                        && tw_idx > ts.pos
                        && tw_idx + 2 < ts.tokens.len()
                    {
                        let prior_slice = &ts.tokens[ts.pos..tw_idx];
                        let mut prior_ts = ts.sub_stream(prior_slice, ParseStage::Effect);
                        if parse_player_verb_frame(&mut prior_ts, player).is_ok()
                            && prior_ts.is_eof()
                        {
                            ts.commit_substream_eof(tw_idx + 2, &prior_ts);
                            if let Ok((body, _)) =
                                try_parse(ts, |s| parse_player_verb_frame(s, player))
                            {
                                return Ok((
                                    vec![Effect::ForEach {
                                        over: ForEachDomain::EachPlayerWhoCant(player),
                                        body,
                                    }],
                                    Some(player),
                                ));
                            }
                        }
                    }
                    ts.restore(wd_cp);
                    if ts.eat_any_phrase(WHO_NEG) {
                        let after_neg = ts.checkpoint();
                        // `<player> who didn't <prior_verb> <body_verb>` without `this way`
                        // (e.g. `each opponent who didn't sacrifice a creature discards two cards`).
                        // Preserves `prior_action` in IR and refuses turn/game-scoped predicates (`this turn`/`this game`).
                        let prior_start = ts.pos;
                        if let Ok((prior_action, _)) =
                            try_parse(ts, |s| parse_player_verb_frame(s, player))
                            && !prior_action.is_empty()
                            && !ts.is_eof()
                        {
                            let prior_has_temporal =
                                ts.tokens[prior_start..ts.pos].windows(2).any(|w| {
                                    matches!(
                                        (&w[0].kind, &w[1].kind),
                                        (TokenKind::Word(a), TokenKind::Word(b))
                                            if a.eq_ignore_ascii_case("this")
                                                && (b.eq_ignore_ascii_case("turn")
                                                    || b.eq_ignore_ascii_case("game"))
                                    )
                                });
                            if !prior_has_temporal
                                && let Ok((body, _)) =
                                    try_parse(ts, |s| parse_player_verb_frame(s, player))
                            {
                                return Ok((
                                    vec![Effect::ForEach {
                                        over: ForEachDomain::EachPlayerWhoDidnt {
                                            player,
                                            prior_action,
                                        },
                                        body,
                                    }],
                                    Some(player),
                                ));
                            }
                        }
                        ts.restore(after_neg);
                        if let Ok((body, _)) = try_parse(ts, |s| parse_player_verb_frame(s, player))
                        {
                            return Ok((
                                vec![Effect::ForEach {
                                    over: ForEachDomain::EachPlayerWhoCant(player),
                                    body,
                                }],
                                Some(player),
                            ));
                        }
                    }
                }
                ts.restore(wd_cp);
            }
            // `<player> who [doesn't/don't] control(s) [N or more] <flt> <verb>` (`Shatter the Sky`, `Depopulate`, `Thornbow Archer`)
            {
                let ccp = ts.checkpoint();
                let negated = ts.eat_any_phrase(&[
                    &["who", "doesn't", "control"],
                    &["who", "don't", "control"],
                ]);
                let matched = negated
                    || ts.eat_phrase(&["who", "controls"])
                    || ts.eat_phrase(&["who", "control"]);
                if matched {
                    let min_count = ts
                        .next_number(false)
                        .and_then(|n| u16::try_from(n).ok())
                        .unwrap_or(1);
                    let _ = ts.eat_phrase(&["or", "more"]);
                    if let Ok(flt) = try_parse(ts, parse_object_filter)
                        && let Ok((body, _)) =
                            try_parse(ts, |s| parse_player_verb_frame(s, PlayerRef::ThatPlayer))
                    {
                        let base_cond = crate::v2::ir::ConditionExpr::Controls {
                            player: PlayerRef::ThatPlayer,
                            filter: Box::new(flt),
                            min_count,
                        };
                        let condition = if negated {
                            crate::v2::ir::ConditionExpr::Not(Box::new(base_cond))
                        } else {
                            base_cond
                        };
                        let branch = Effect::BranchCondition {
                            condition,
                            then_body: body,
                            else_body: Vec::new(),
                        };
                        return Ok((
                            vec![Effect::ForEach {
                                over: ForEachDomain::Player(player),
                                body: vec![branch],
                            }],
                            Some(player),
                        ));
                    }
                }
                ts.restore(ccp);
            }
            // `<player> who has <N> or more <kind> counters <verb>` (`Feed the Infection`, `Ixhel`)
            {
                let wcp = ts.checkpoint();
                if ts.eat_phrase(&["who", "has"])
                    && let Some(n) = ts.next_number(false)
                    && ts.eat_phrase(&["or", "more"])
                    && let Ok(kind) = try_parse(ts, crate::v2::filter::parse_counter_kind)
                    && (ts.eat_word("counters") || ts.eat_word("counter"))
                    && let Ok((body, _)) = try_parse(ts, |s| parse_player_verb_frame(s, player))
                {
                    return Ok((
                        vec![Effect::ForEach {
                            over: ForEachDomain::EachOpponentWithCondition(
                                crate::v2::ir::ConditionExpr::PlayerHasCounters {
                                    player,
                                    kind,
                                    min_count: u16::try_from(n.max(1)).unwrap_or(1),
                                },
                            ),
                            body,
                        }],
                        Some(player),
                    ));
                }
                ts.restore(wcp);
                // `<player> who lost [<N> or more] life this turn <verb>` (`Davros`, `Papalymo`)
                if ts.eat_phrase(&["who", "lost"]) {
                    let min_life = if let Some(n) = ts.next_number(false) {
                        let _ = ts.eat_phrase(&["or", "more"]);
                        Some(n)
                    } else {
                        None
                    };
                    if ts.eat_phrase(&["life", "this", "turn"]) {
                        let cond = if let Some(n) = min_life {
                            crate::v2::ir::ConditionExpr::PlayerTurnEvent {
                                player,
                                event: crate::v2::ir::TurnEventKind::LifeLost,
                                filter: None,
                                min_count: u16::try_from(n.max(1)).unwrap_or(1),
                            }
                        } else {
                            crate::v2::ir::ConditionExpr::PlayerCheck {
                                player,
                                kind: crate::v2::ir::PlayerConditionKind::LostLifeThisTurn,
                            }
                        };
                        let vcp = ts.checkpoint();
                        if ts.eat_any_phrase(&[
                            &["faces", "a", "villainous", "choice"],
                            &["face", "a", "villainous", "choice"],
                        ]) && ts.eat_em_dash()
                            && let Ok(vc) = try_parse(ts, |s| {
                                parse_villainous_options(s, PlayerRef::ThatPlayer)
                            })
                        {
                            return Ok((
                                vec![Effect::ForEach {
                                    over: ForEachDomain::EachOpponentWithCondition(cond),
                                    body: vec![vc],
                                }],
                                Some(player),
                            ));
                        }
                        ts.restore(vcp);
                        if let Ok((body, _)) = try_parse(ts, |s| parse_player_verb_frame(s, player))
                        {
                            return Ok((
                                vec![Effect::ForEach {
                                    over: ForEachDomain::EachOpponentWithCondition(cond),
                                    body,
                                }],
                                Some(player),
                            ));
                        }
                    }
                }
                ts.restore(wcp);
            }
            // `<player> with exactly <N> life <verb>` (`Triskaidekaphobia`)
            {
                let lcp = ts.checkpoint();
                if ts.eat_phrase(&["with", "exactly"])
                    && let Some(n) = ts.next_number(false)
                    && ts.eat_word("life")
                    && let Ok((body, _)) =
                        try_parse(ts, |s| parse_player_verb_frame(s, PlayerRef::ThatPlayer))
                {
                    let branch = Effect::BranchCondition {
                        condition: crate::v2::ir::ConditionExpr::Compare {
                            lhs: Box::new(crate::v2::ir::ValueExpr::PlayerStat {
                                player: PlayerRef::ThatPlayer,
                                stat: crate::ast::PlayerStatKind::LifeTotal,
                            }),
                            op: crate::ast::CompareOp::Eq,
                            rhs: Box::new(crate::v2::ir::ValueExpr::Const(n)),
                        },
                        then_body: body,
                        else_body: Vec::new(),
                    };
                    return Ok((
                        vec![Effect::ForEach {
                            over: ForEachDomain::Player(player),
                            body: vec![branch],
                        }],
                        Some(player),
                    ));
                }
                ts.restore(lcp);
            }
            // `<player> with no cards in hand <verb>` (`Tinybones, Trinket Thief`)
            if ts.eat_phrase(&["with", "no", "cards", "in", "hand"])
                && let Ok((body, _)) = try_parse(ts, |s| parse_player_verb_frame(s, player))
            {
                return Ok((
                    vec![Effect::ForEach {
                        over: ForEachDomain::EachOpponentWithCondition(
                            crate::v2::ir::ConditionExpr::ZoneMetric {
                                zone: crate::v2::ir::ZoneRef {
                                    zone: crate::v2::ir::ZoneKind::Hand,
                                    owner: crate::v2::ir::ZoneOwner::Opponent,
                                },
                                kind: crate::v2::ir::ZoneMetricKind::IsEmpty,
                                min_count: 0,
                            },
                        ),
                        body,
                    }],
                    Some(player),
                ));
            }
            if ts.eat_word("may") {
                // `Each player may exile their hand and draw ...` or `You may [instead] ...`
                let is_instead = ts.eat_word("instead");
                let _ = ts.eat_word("also");
                let (mut body, _) = if let Some(top_effs) =
                    sentence_ext::try_parse_play_top_card_clause(ts, player)
                {
                    (top_effs, ())
                } else {
                    parse_player_verb_frame(ts, player)?
                };
                // Consume chained `and [may] <verb>` INSIDE `Optional` when it's `may <v1> and [may] <v2>`!
                let and_cp = ts.checkpoint();
                if ts.eat_word("and") {
                    let _ = ts.eat_word("may");
                    if let Ok((more, _)) = try_parse(ts, |s| parse_player_verb_frame(s, player)) {
                        body.extend(more);
                    } else {
                        ts.restore(and_cp);
                    }
                }
                let wrapped = if is_instead {
                    vec![Effect::ReplacePrevious(body)]
                } else {
                    body
                };
                return Ok((
                    vec![Effect::Optional {
                        actor: player,
                        body: wrapped,
                    }],
                    Some(player),
                ));
            }
            if ts.peek_phrase(&["get", "an", "emblem", "with"])
                || ts.peek_phrase(&["gets", "an", "emblem", "with"])
            {
                let (effs, _) = parse_player_verb_frame(ts, player)?;
                return Ok((effs, Some(player)));
            }
            if let Ok((mut effs, _)) = try_parse(ts, |s| parse_player_verb_frame(s, player)) {
                // Keep per-player creature-type choice scoped inside one `ForEach` when the
                // same sentence chains `and <verb>` (CR 101.4, e.g. `each player chooses a
                // creature type and returns any number of cards of that type ...`).
                if matches!(
                    player,
                    PlayerRef::EachPlayer | PlayerRef::EachOpponent | PlayerRef::EachOtherPlayer
                ) && effs.len() == 1
                    && matches!(
                        effs.first(),
                        Some(Effect::PromptChoice {
                            kind: ChoiceKind::ChooseCharacteristic(
                                crate::v2::ir::CharacteristicKind::CreatureType
                            ),
                            ..
                        })
                    )
                {
                    let and_cp = ts.checkpoint();
                    if ts.eat_word("and")
                        && let Ok((more, _)) =
                            try_parse(ts, |s| parse_player_verb_frame(s, PlayerRef::ThatPlayer))
                    {
                        if let Some(Effect::PromptChoice { chooser, .. }) = effs.first_mut() {
                            *chooser = PlayerRef::ThatPlayer;
                        }
                        effs.extend(more);
                        return Ok((
                            vec![Effect::ForEach {
                                over: ForEachDomain::Player(player),
                                body: effs,
                            }],
                            Some(player),
                        ));
                    }
                    ts.restore(and_cp);
                }
                return Ok((effs, Some(player)));
            }
        }
        ts.restore(cp);
    }

    // F0. Meld clause: `meld them into <Proper Name>`
    {
        let mcp = ts.checkpoint();
        if ts.eat_phrase(&["meld", "them", "into"]) && player_verbs_ext::eat_proper_name_words(ts) {
            return Ok((vec![Effect::Meld], inherited_actor));
        }
        ts.restore(mcp);
    }

    // F. Bare verb frame (uses `inherited_actor.unwrap_or(PlayerRef::You)`), including `and may <verb>`
    let actor = inherited_actor.unwrap_or(PlayerRef::You);
    {
        let may_cp = ts.checkpoint();
        if inherited_actor.is_some()
            && ts.eat_word("may")
            && let Ok((body, _)) = try_parse(ts, |s| parse_player_verb_frame(s, actor))
        {
            return Ok((vec![Effect::Optional { actor, body }], inherited_actor));
        }
        ts.restore(may_cp);
    }
    if let Ok((effs, _)) = try_parse(ts, |s| parse_player_verb_frame(s, actor)) {
        return Ok((effs, inherited_actor));
    }

    // F2. Quantified / modified / conditional player subjects parsed by `parse_subject_ref`
    //     (e.g. `Another target player creates ...`, `The player who controls the most creatures gains control of ~`,
    //     `Each player other than its controller creates ...`, `Each opponent attacking that player does the same`)
    {
        let tp_cp = ts.checkpoint();
        if let Ok(mut subj) = try_parse(ts, parse_subject_ref) {
            if let SubjectRef::Player(base_p) = subj {
                let acp = ts.checkpoint();
                if ts.eat_word("attacking")
                    && let Ok(def_p) = try_parse(ts, parse_player_ref)
                {
                    subj = SubjectRef::PlayerWithCondition {
                        player: base_p,
                        condition: Box::new(crate::v2::ir::ConditionExpr::PlayerCheck {
                            player: PlayerRef::ThatPlayer,
                            kind: crate::v2::ir::PlayerConditionKind::AttackingPlayer(def_p),
                        }),
                    };
                } else {
                    ts.restore(acp);
                }
            }
            let is_player_matching_subj = matches!(
                subj,
                SubjectRef::PlayerWhoControls { .. }
                    | SubjectRef::PlayerWithCondition { .. }
                    | SubjectRef::PlayerOtherThanController { .. }
                    | SubjectRef::PlayersDealtCombatDamageBy { .. }
            ) || matches!(
                subj,
                SubjectRef::TargetPlayer { count, .. }
                    if !matches!(count, crate::v2::ir::TargetCount::Exact(1))
            );
            if is_player_matching_subj {
                let _ = ts.eat_word("each");
                let optional = ts.eat_word("may");
                let _ = ts.eat_word("also");
                let mut body_opt = if let Ok((mut b, _)) =
                    try_parse(ts, |s| parse_player_verb_frame(s, PlayerRef::ThatPlayer))
                {
                    if optional {
                        let and_cp = ts.checkpoint();
                        if ts.eat_word("and") {
                            let _ = ts.eat_word("may");
                            if let Ok((more, _)) =
                                try_parse(ts, |s| parse_player_verb_frame(s, PlayerRef::ThatPlayer))
                            {
                                b.extend(more);
                            } else {
                                ts.restore(and_cp);
                            }
                        }
                    }
                    Some(b)
                } else if !optional && ts.eat_word("can't") {
                    try_parse(ts, |s| {
                        subject_combat::parse_subject_cant(
                            s,
                            SubjectRef::Player(PlayerRef::ThatPlayer),
                        )
                    })
                    .ok()
                } else {
                    None
                };
                if let Some(body) = body_opt.take()
                    && !body.is_empty()
                {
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
                            over: ForEachDomain::PlayersMatching(Box::new(subj)),
                            body: wrapped,
                        }],
                        Some(PlayerRef::ThatPlayer),
                    ));
                }
            } else {
                let player_actor = match subj {
                    SubjectRef::TargetPlayer { opponent_only, .. } => Some(if opponent_only {
                        PlayerRef::TargetOpponent
                    } else {
                        PlayerRef::TargetPlayer
                    }),
                    SubjectRef::Player(p) => Some(p),
                    _ => None,
                };
                if let Some(p_actor) = player_actor {
                    let _ = ts.eat_word("each");
                    let optional = ts.eat_word("may");
                    let _ = ts.eat_word("also");
                    if let Ok((body, _)) = try_parse(ts, |s| parse_player_verb_frame(s, p_actor)) {
                        let effs = if optional {
                            vec![Effect::Optional {
                                actor: p_actor,
                                body,
                            }]
                        } else {
                            body
                        };
                        return Ok((effs, Some(p_actor)));
                    }
                }
            }
        }
        ts.restore(tp_cp);
    }

    // G. Subject-headed object verb frames:
    //    `<src> deals N damage to <tgt>`, `<subj> gets +X/+Y ...`, `<subj> gains <kws>`,
    //    `<subj> becomes ...`, `<subj> is goaded ...`, `<subj> can't ...`
    let effs = parse_subject_verb_frame(ts)?;
    Ok((effs, inherited_actor))
}

fn parse_unless_cost_atom(ts: &mut TokenStream<'_>) -> PResult<Cost> {
    let cp = ts.checkpoint();
    if let Ok(c) = try_parse(ts, parse_cost_atom) {
        return Ok(c);
    }
    ts.restore(cp);
    let amt = parse_value_expr(ts)?;
    if ts.eat_word("life") {
        return Ok(Cost::PayLife(amt));
    }
    ts.restore(cp);
    Err(ts.err("expected cost in `unless` clause"))
}

fn parse_unless_cost(ts: &mut TokenStream<'_>) -> PResult<Cost> {
    let mut cost = parse_unless_cost_atom(ts)?;
    loop {
        let cp = ts.checkpoint();
        if ts.eat_word("or") {
            let _ = ts.eat_any_word(&["pays", "pay"]);
            if let Ok(rhs) = try_parse(ts, parse_unless_cost_atom) {
                cost = Cost::Or(Box::new(cost), Box::new(rhs));
                continue;
            }
        }
        ts.restore(cp);
        break;
    }
    Ok(cost)
}

fn find_where_x_is(tokens: &[Token<'_>], start: usize) -> Option<(usize, usize)> {
    if tokens.len() < start + 4 {
        return None;
    }
    for i in start..tokens.len().saturating_sub(3) {
        if matches!(tokens[i].kind, TokenKind::Comma)
            && i + 4 <= tokens.len()
            && matches!(tokens[i + 1].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("where"))
            && matches!(tokens[i + 2].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("x"))
            && matches!(tokens[i + 3].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("is"))
        {
            return Some((i, i + 4));
        }
        if matches!(tokens[i].kind, TokenKind::Quoted(q) if q.ends_with(','))
            && i + 4 <= tokens.len()
            && matches!(tokens[i + 1].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("where"))
            && matches!(tokens[i + 2].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("x"))
            && matches!(tokens[i + 3].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("is"))
        {
            return Some((i + 1, i + 4));
        }
        if i > start
            && matches!(tokens[i].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("where"))
            && matches!(tokens[i + 1].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("x"))
            && matches!(tokens[i + 2].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("is"))
        {
            return Some((i, i + 3));
        }
    }
    None
}

fn find_comma_or(tokens: &[Token<'_>], start: usize) -> Option<usize> {
    for i in start..tokens.len().saturating_sub(1) {
        if matches!(tokens[i].kind, TokenKind::Comma)
            && matches!(tokens[i + 1].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("or"))
        {
            return Some(i);
        }
    }
    None
}

fn find_top_level_word(tokens: &[Token<'_>], start: usize, word: &str) -> Option<usize> {
    for (i, tok) in tokens.iter().enumerate().skip(start) {
        if matches!(tok.kind, TokenKind::Word(w) if w.eq_ignore_ascii_case(word)) {
            return Some(i);
        }
    }
    None
}

pub(super) fn find_phrase_index(
    tokens: &[Token<'_>],
    start: usize,
    words: &[&str],
) -> Option<usize> {
    if words.is_empty() || tokens.len() < start + words.len() {
        return None;
    }
    for i in start..=tokens.len() - words.len() {
        let matched = words.iter().enumerate().all(|(off, &expected)| {
            matches!(tokens[i + off].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case(expected))
        });
        if matched {
            return Some(i);
        }
    }
    None
}

fn eat_possessive_life_total_becomes(ts: &mut TokenStream<'_>) -> Option<PlayerRef> {
    const TABLE: &[(&[&str], PlayerRef)] = &[
        (
            &[
                "up", "to", "one", "target", "player's", "life", "total", "becomes",
            ],
            PlayerRef::Targeted {
                scope: PlayerTargetScope::AnyPlayer,
                count: PlayerTargetCount::UpToOne,
                filter: PlayerTargetFilter::Any,
            },
        ),
        (
            &[
                "up",
                "to",
                "one",
                "target",
                "opponent's",
                "life",
                "total",
                "becomes",
            ],
            PlayerRef::Targeted {
                scope: PlayerTargetScope::Opponent,
                count: PlayerTargetCount::UpToOne,
                filter: PlayerTargetFilter::Any,
            },
        ),
        (
            &["each", "player's", "life", "total", "becomes"],
            PlayerRef::EachPlayer,
        ),
        (
            &["each", "opponent's", "life", "total", "becomes"],
            PlayerRef::EachOpponent,
        ),
        (
            &["target", "player's", "life", "total", "becomes"],
            PlayerRef::TargetPlayer,
        ),
        (
            &["target", "opponent's", "life", "total", "becomes"],
            PlayerRef::TargetOpponent,
        ),
        (
            &["that", "player's", "life", "total", "becomes"],
            PlayerRef::ThatPlayer,
        ),
        (
            &["their", "life", "total", "becomes"],
            PlayerRef::ThatPlayer,
        ),
        (&["your", "life", "total", "becomes"], PlayerRef::You),
        (
            &["each", "opponent's", "life", "total", "becomes"],
            PlayerRef::EachOpponent,
        ),
    ];
    TABLE
        .iter()
        .find_map(|&(phrase, player)| ts.eat_phrase(phrase).then_some(player))
}

pub(super) fn eat_possessive_next_turn_owner(ts: &mut TokenStream<'_>) -> Option<PlayerRef> {
    const TABLE: &[(&[&str], PlayerRef)] = &[
        (&["your", "next", "turn"], PlayerRef::You),
        (&["that", "player's", "next", "turn"], PlayerRef::ThatPlayer),
        (&["their", "next", "turn"], PlayerRef::ThatPlayer),
        (
            &["target", "player's", "next", "turn"],
            PlayerRef::TargetPlayer,
        ),
        (
            &["target", "opponent's", "next", "turn"],
            PlayerRef::TargetOpponent,
        ),
        (
            &["each", "opponent's", "next", "turn"],
            PlayerRef::EachOpponent,
        ),
        (&["each", "player's", "next", "turn"], PlayerRef::EachPlayer),
        (
            &["the", "chosen", "player's", "next", "turn"],
            PlayerRef::ChosenPlayer,
        ),
        (
            &["an", "opponent's", "next", "turn"],
            PlayerRef::AnyOpponent,
        ),
        (
            &["its", "controller's", "next", "turn"],
            PlayerRef::ItsController,
        ),
        (
            &["that", "creature's", "controller's", "next", "turn"],
            PlayerRef::ThatObjectController,
        ),
        (
            &["that", "permanent's", "controller's", "next", "turn"],
            PlayerRef::ThatObjectController,
        ),
        (
            &["enchanted", "player's", "next", "turn"],
            PlayerRef::EnchantedPlayer,
        ),
        (
            &["defending", "player's", "next", "turn"],
            PlayerRef::DefendingPlayer,
        ),
    ];
    TABLE
        .iter()
        .find_map(|&(phrase, player)| ts.eat_phrase(phrase).then_some(player))
}

fn filter_depends_on_prior_action(filter: &ObjectFilter) -> bool {
    filter.predicates.iter().any(|p| {
        matches!(
            p,
            crate::v2::ir::FilterPredicate::AffectedByPriorAction(_)
                | crate::v2::ir::FilterPredicate::AmongPriorCards
                | crate::v2::ir::FilterPredicate::PutIntoHandThisWay { .. }
        )
    })
}

fn value_expr_depends_on_prior_action(expr: &ValueExpr) -> bool {
    match expr {
        ValueExpr::PriorActionCount(_)
        | ValueExpr::ManaPaidThisWay
        | ValueExpr::PriorDifference
        | ValueExpr::CountersChangedThisWay { .. }
        | ValueExpr::OpponentsDealtDamageThisWay { .. }
        | ValueExpr::ManaByPlayerThisWay { .. }
        | ValueExpr::ManaColorsSpentThisWay(_) => true,
        ValueExpr::Count(filter) => filter_depends_on_prior_action(filter),
        ValueExpr::Add(a, b)
        | ValueExpr::Sub(a, b)
        | ValueExpr::Mul(a, b)
        | ValueExpr::Min(a, b) => {
            value_expr_depends_on_prior_action(a) || value_expr_depends_on_prior_action(b)
        }
        ValueExpr::Div { expr, .. } => value_expr_depends_on_prior_action(expr),
        _ => false,
    }
}

/// CR 608.2c: When `, where X is <prior-action count>` trails a multi-effect sentence like
/// `"Destroy all creatures, then create an X/X token, where X is the number of creatures
/// destroyed this way"`, keep leading effects that do not reference `X` BEFORE `BindVariable`
/// so `X` is evaluated after the preceding action has executed.
fn wrap_bind_var_x_preserving_prior_action(
    x_expr: ValueExpr,
    mut body: Vec<Effect>,
) -> Vec<Effect> {
    if value_expr_depends_on_prior_action(&x_expr)
        && let Some(first_x) = body
            .iter()
            .position(|eff| effects_reference_var_x(std::slice::from_ref(eff)))
        && first_x > 0
    {
        let bound_tail = body.split_off(first_x);
        body.push(Effect::BindVariable {
            var: VarName::X,
            expr: x_expr,
            body: bound_tail,
        });
        return body;
    }
    vec![Effect::BindVariable {
        var: VarName::X,
        expr: x_expr,
        body,
    }]
}

fn slice_has_creature_type_of_your_choice(slice: &[Token<'_>]) -> bool {
    const PHRASE: [&str; 7] = ["of", "the", "creature", "type", "of", "your", "choice"];
    slice.windows(PHRASE.len()).any(|win| {
        win.iter().zip(PHRASE.iter()).all(|(tok, expected)| {
            matches!(tok.kind, TokenKind::Word(w) if w.eq_ignore_ascii_case(expected))
        })
    })
}

fn effects_already_prompt_creature_type(effs: &[Effect]) -> bool {
    effs.iter().any(|eff| {
        matches!(
            eff,
            Effect::PromptChoice {
                kind: crate::v2::ir::ChoiceKind::ChooseCharacteristic(
                    crate::v2::ir::CharacteristicKind::CreatureType
                ),
                ..
            }
        )
    })
}

fn rewrite_you_zone_owners_in_effects(effs: &mut [Effect], target_owner: crate::v2::ir::ZoneOwner) {
    for eff in effs {
        match eff {
            Effect::ZoneOp { from, to, .. } => {
                for zr in from.iter_mut() {
                    if zr.owner == crate::v2::ir::ZoneOwner::You {
                        zr.owner = target_owner;
                    }
                }
                if let Some(dest) = to
                    && dest.owner == crate::v2::ir::ZoneOwner::You
                {
                    dest.owner = target_owner;
                }
            }
            Effect::Optional { body, .. } => {
                rewrite_you_zone_owners_in_effects(body, target_owner);
            }
            _ => {}
        }
    }
}

fn rewrite_filter_revealed_preds(
    flt: &mut crate::v2::ir::ObjectFilter,
    self_player: PlayerRef,
    other_player: PlayerRef,
) {
    for pred in &mut flt.predicates {
        match pred {
            crate::v2::ir::FilterPredicate::RevealedBy(PlayerRef::OtherChosenPlayer) => {
                *pred = crate::v2::ir::FilterPredicate::RevealedBy(other_player);
            }
            crate::v2::ir::FilterPredicate::AffectedByPriorAction(
                crate::v2::ir::PriorActionKind::RevealedThisWay,
            ) => {
                *pred = crate::v2::ir::FilterPredicate::RevealedBy(self_player);
            }
            _ => {}
        }
    }
}

fn rewrite_subject_revealed_preds(
    subj: &mut SubjectRef,
    self_player: PlayerRef,
    other_player: PlayerRef,
) {
    match subj {
        SubjectRef::Group(f)
        | SubjectRef::All(f)
        | SubjectRef::Each(f)
        | SubjectRef::Counted { filter: f, .. } => {
            rewrite_filter_revealed_preds(f, self_player, other_player);
        }
        _ => {}
    }
}

fn rewrite_value_revealed_preds(
    val: &mut crate::v2::ir::ValueExpr,
    self_player: PlayerRef,
    other_player: PlayerRef,
) {
    match val {
        crate::v2::ir::ValueExpr::ObjectStat { subject, .. } => {
            rewrite_subject_revealed_preds(subject, self_player, other_player);
        }
        crate::v2::ir::ValueExpr::Add(a, b)
        | crate::v2::ir::ValueExpr::Sub(a, b)
        | crate::v2::ir::ValueExpr::Mul(a, b)
        | crate::v2::ir::ValueExpr::Min(a, b) => {
            rewrite_value_revealed_preds(a, self_player, other_player);
            rewrite_value_revealed_preds(b, self_player, other_player);
        }
        crate::v2::ir::ValueExpr::Div { expr, .. } => {
            rewrite_value_revealed_preds(expr, self_player, other_player);
        }
        _ => {}
    }
}

fn rewrite_you_each_revealed_preds(
    effs: &mut [Effect],
    self_player: PlayerRef,
    other_player: PlayerRef,
) {
    for eff in effs {
        match eff {
            Effect::ZoneOp { subject, .. } => {
                rewrite_subject_revealed_preds(subject, self_player, other_player);
            }
            Effect::AdjustLife { amount, .. } => {
                rewrite_value_revealed_preds(amount, self_player, other_player);
            }
            Effect::DealDamage { amount, .. } => {
                rewrite_value_revealed_preds(amount, self_player, other_player);
            }
            Effect::Optional { body, .. } => {
                rewrite_you_each_revealed_preds(body, self_player, other_player);
            }
            _ => {}
        }
    }
}
