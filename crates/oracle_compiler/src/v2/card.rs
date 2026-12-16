//! Top-level card and face compiler for `v2`.
//!
//! Strips multi-line reminder text, normalizes card self-references to `~`, dispatches each
//! paragraph by syntactic structure (Saga chapters, Planeswalker loyalty, Modal/Spree blocks,
//! Activated abilities, Triggered abilities, Keyword lines, Replacements, Statics, Spell effects),
//! and records every unparsed clause as an explicit fail-closed [`ParseError`].

use crate::ast::{CardTypeMask, ColorMask};
use crate::preprocess::{
    BULLET, EM_DASH, normalize_self, split_cost_and_effect, split_loyalty_line, split_saga_line,
    strip_reminder,
};
use crate::v2::clause::{
    parse_effect_body_str, parse_effect_body_str_allow_external_x, parse_effect_sentence,
};
use crate::v2::cost::{parse_cost_atom, parse_cost_list};
use crate::v2::filter::{parse_keyword_list, parse_subject_ref};
use crate::v2::ir::{
    Ability, ActivationRestriction, AnaphoraRef, CastPermissionMode, ChoiceCount, ChoiceKind,
    CompiledCardV2, CompiledFaceV2, ConditionExpr, ConditionFlag, CopyException, Cost,
    DelayedTriggerKind, Duration, Effect, EntryModifiers, FilterPredicate, KeywordKind,
    LoyaltyDelta, ManaCost, ManaSymbol, ModalMode, ObjectFilter, ObjectMutation, ParseError,
    ParseStage, PlayerMutation, PlayerRef, Replacement, Span, SpreeMode, StaticAbility,
    StaticFlagKind, StepOwner, StickerPayload, SubjectRef, SubjectStaticRule, SubjectTriggerKind,
    TableRowPayload, TokenSpec, TriggerEvent, TriggerSpec, ValueExpr, VarName, ZoneKind, ZoneOwner,
    ZoneRef,
};
use crate::v2::lexer::{TokenKind, tokenize};
use crate::v2::parser::{TokenStream, try_parse};
use crate::v2::replacement::parse_replacement;
use crate::v2::static_ability::parse_static_ability;
use crate::v2::trigger::parse_trigger_header;
use crate::vocab::lookup_color;
use crate::{CardInput, FaceInput, Vocabulary};

/// Compile a multi-face card using the strictly-typed, fail-closed `v2` parser.
#[must_use]
pub fn compile_card_v2(input: &CardInput<'_>, vocab: &Vocabulary) -> CompiledCardV2 {
    let faces: Vec<CompiledFaceV2> = input
        .faces
        .iter()
        .map(|f| compile_face_v2(*f, vocab))
        .collect();
    let strictly_compiled = faces.iter().all(CompiledFaceV2::is_ok);
    CompiledCardV2 {
        oracle_id: input.oracle_id.to_string(),
        name: input.name.to_string(),
        layout: input.layout.to_string(),
        faces,
        strictly_compiled,
    }
}

/// Compile one card face using the strictly-typed, fail-closed `v2` parser.
#[must_use]
pub fn compile_face_v2(face: FaceInput<'_>, vocab: &Vocabulary) -> CompiledFaceV2 {
    compile_face_v2_inner(face, vocab, false)
}

/// CR 702.159b: Inline a `Prize — <effect>` paragraph immediately after each `ClaimAttractionPrize`
/// action inside the Attraction's Visit ability body so claiming the prize executes inline without
/// creating a separate triggered ability on the stack.
fn inline_prize_into_effects(effects: &mut Vec<Effect>, prize_body: &[Effect]) -> bool {
    let mut found = false;
    let mut idx = 0;
    while idx < effects.len() {
        let is_claim = matches!(
            &effects[idx],
            Effect::MutatePlayer {
                mutation: PlayerMutation::Action(
                    crate::v2::ir::PlayerActionKind::ClaimAttractionPrize
                ),
                ..
            }
        );
        if is_claim {
            found = true;
            let insert_at = idx + 1;
            effects.splice(insert_at..insert_at, prize_body.iter().cloned());
            idx = insert_at + prize_body.len();
            continue;
        }
        match &mut effects[idx] {
            Effect::Optional { body, .. }
            | Effect::IfPrevious { body, .. }
            | Effect::ReflexiveTrigger(body)
            | Effect::ReplacePrevious(body)
            | Effect::Unless { body, .. }
            | Effect::ForEach { body, .. }
            | Effect::BindVariable { body, .. }
            | Effect::DelayedTrigger { body, .. } => {
                if inline_prize_into_effects(body, prize_body) {
                    found = true;
                }
            }
            Effect::BranchCondition {
                then_body,
                else_body,
                ..
            } => {
                if inline_prize_into_effects(then_body, prize_body) {
                    found = true;
                }
                if inline_prize_into_effects(else_body, prize_body) {
                    found = true;
                }
            }
            Effect::UnlessEffect { body, unless, .. } => {
                if inline_prize_into_effects(body, prize_body) {
                    found = true;
                }
                if inline_prize_into_effects(unless, prize_body) {
                    found = true;
                }
            }
            Effect::PromptChoice { kind, .. } => match kind {
                ChoiceKind::Modal { modes, .. } => {
                    for mode in modes {
                        if inline_prize_into_effects(&mut mode.body, prize_body) {
                            found = true;
                        }
                    }
                }
                ChoiceKind::Spree { modes, .. } => {
                    for mode in modes {
                        if inline_prize_into_effects(&mut mode.body, prize_body) {
                            found = true;
                        }
                    }
                }
                ChoiceKind::ChooseBranch(branches)
                | ChoiceKind::VillainousChoice { options: branches } => {
                    for branch in branches {
                        if inline_prize_into_effects(branch, prize_body) {
                            found = true;
                        }
                    }
                }
                _ => {}
            },
            _ => {}
        }
        idx += 1;
    }
    found
}

/// Normalize typographic quotes and spaced separator dashes (` - `, ` -- `, ` – `, etc.)
/// into canonical Oracle punctuation (`"`, `'`, `\u{2014}`) so user-authored custom cards
/// using normal hyphens or en dashes compile identically to Scryfall em-dash text while
/// preserving `-1/-1`, `-2:`, `LEVEL 3-7`, and hyphenated words like `non-Elf`.
fn normalize_oracle_punctuation(raw: &str) -> String {
    let quotes_fixed = raw
        .replace(['\u{201C}', '\u{201D}'], "\"")
        .replace(['\u{2018}', '\u{2019}'], "'");
    let mut out_lines: Vec<String> = Vec::new();
    for line in quotes_fixed.split('\n') {
        let mut normalized = line
            .replace(" -- ", " \u{2014} ")
            .replace(" \u{2012} ", " \u{2014} ")
            .replace(" \u{2013} ", " \u{2014} ")
            .replace(" \u{2015} ", " \u{2014} ")
            .replace(" \u{2212} ", " \u{2014} ")
            .replace(" - ", " \u{2014} ");
        let trimmed_end = normalized.trim_end_matches([' ', '\t', '\r']);
        for suffix in [
            " --",
            " \u{2012}",
            " \u{2013}",
            " \u{2015}",
            " \u{2212}",
            " -",
        ] {
            if let Some(prefix) = trimmed_end.strip_suffix(suffix) {
                normalized = format!("{prefix} \u{2014}");
                break;
            }
        }
        out_lines.push(normalized);
    }
    out_lines.join("\n")
}

fn extract_dungeon_leads_to(raw_line: &str) -> Vec<String> {
    let Some(start) = raw_line.find("(Leads to:") else {
        return Vec::new();
    };
    let after = &raw_line[start + "(Leads to:".len()..];
    let Some(end) = after.find(')') else {
        return Vec::new();
    };
    after[..end]
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

fn compile_face_v2_inner(
    face: FaceInput<'_>,
    vocab: &Vocabulary,
    allow_external_x: bool,
) -> CompiledFaceV2 {
    let mut out = CompiledFaceV2 {
        name: face.name.to_string(),
        type_line: face.type_line.to_string(),
        ..CompiledFaceV2::default()
    };
    let tl_lower = face.type_line.to_ascii_lowercase();
    let is_spell =
        (tl_lower.contains("instant") || tl_lower.contains("sorcery") || face.type_line == "Event")
            && !(tl_lower.contains("creature")
                || tl_lower.contains("artifact")
                || tl_lower.contains("enchantment")
                || tl_lower.contains("land")
                || tl_lower.contains("planeswalker"));
    let is_saga = face.type_line.contains("Saga");
    let is_dungeon = face.type_line.contains("Dungeon");
    let is_host_card = face.type_line.contains("Host");

    let normalized_quotes = normalize_oracle_punctuation(face.oracle_text);
    let dungeon_leads: std::collections::HashMap<String, Vec<String>> = if is_dungeon {
        normalized_quotes
            .split('\n')
            .filter_map(|l| {
                let (name, _) = l.split_once(" \u{2014} ")?;
                let leads = extract_dungeon_leads_to(l);
                if leads.is_empty() {
                    None
                } else {
                    Some((name.trim().to_owned(), leads))
                }
            })
            .collect()
    } else {
        std::collections::HashMap::new()
    };
    let stage_unwrapped = unwrap_stage_pt_parens(&normalized_quotes);
    let original: Vec<_> = face.oracle_text.split('\n').collect();
    let mut ends = Vec::new();
    let stripped_full =
        crate::preprocess::strip_reminder_with_breaks(&stage_unwrapped, |line| ends.push(line));
    ends.push(original.len() - 1);
    let effective_face_name = face.name.strip_prefix("Event: ").unwrap_or(face.name);
    let mut ranges = Vec::new();
    let lines: Vec<String> = stripped_full
        .split('\n')
        .enumerate()
        .filter_map(|(n, line)| {
            let line = strip_reminder(line);
            if line.is_empty() {
                return None;
            }
            let start = if n == 0 { 0 } else { ends[n - 1] + 1 };
            ranges.push(start..=ends[n]);
            Some(line)
        })
        .map(|l| normalize_self_v2(&l, effective_face_name, face.type_line, vocab))
        .collect();

    let has_augment_line = lines.iter().any(|l| {
        let low = l.to_ascii_lowercase();
        low.starts_with("augment ") || low == "augment"
    });

    let mut pending_spell_bind_x: Option<(ValueExpr, String)> = None;
    let mut current_class_level: Option<u8> = None;
    let mut class_level_rep_start: usize = 0;
    let mut i = 0;
    let mut start = 0;
    loop {
        // Close the preceding parser step here so early continues and multi-line
        // constructs retain exactly the same source range as the parser consumed.
        if start < i
            && (out.ability_text.len() < out.abilities.len()
                || out.keyword_text.len() < out.keywords.len()
                || out.static_text.len() < out.statics.len())
        {
            let first = *ranges[start].start();
            let last = *ranges[i - 1].end();
            let text = original[first..=last].join("\n");
            out.ability_text.resize(out.abilities.len(), text.clone());
            out.keyword_text.resize(out.keywords.len(), text.clone());
            out.static_text.resize(out.statics.len(), text);
        }
        if i >= lines.len() {
            break;
        }
        start = i;
        let raw_line = &lines[i];
        let is_boast_line = raw_line
            .split_once(" \u{2014} ")
            .is_some_and(|(prefix, _)| prefix.trim().eq_ignore_ascii_case("boast"));
        let is_exhaust_line = raw_line
            .split_once(" \u{2014} ")
            .is_some_and(|(prefix, _)| prefix.trim().eq_ignore_ascii_case("exhaust"));
        let is_power_up_line = raw_line
            .split_once(" \u{2014} ")
            .is_some_and(|(prefix, _)| prefix.trim().eq_ignore_ascii_case("power-up"));
        let is_forecast_line = raw_line
            .split_once(" \u{2014} ")
            .is_some_and(|(prefix, _)| prefix.trim().eq_ignore_ascii_case("forecast"));
        let is_max_speed_line = raw_line
            .split_once(" \u{2014} ")
            .is_some_and(|(prefix, _)| prefix.trim().eq_ignore_ascii_case("max speed"));
        let line_owned = strip_ability_word_prefix(raw_line);
        let line = line_owned.as_str();

        // 0a0. CR 309: Dungeon room line (`<Room Name> — <Effect body>.`)
        if is_dungeon
            && let Some((room_name, room_body)) = raw_line
                .split_once(" \u{2014} ")
                .or_else(|| raw_line.split_once("\u{2014}"))
        {
            let room_name = room_name.trim().to_string();
            let room_body = room_body.trim();
            if room_name.is_empty() {
                out.errors.push(make_parse_error(
                    0,
                    ParseStage::Effect,
                    "empty dungeon room name",
                    raw_line,
                ));
            } else if room_body.is_empty() {
                out.errors.push(make_parse_error(
                    raw_line.len(),
                    ParseStage::Effect,
                    "empty dungeon room effect body",
                    raw_line,
                ));
            } else {
                let leads_to = dungeon_leads.get(&room_name).cloned().unwrap_or_default();
                match parse_effect_body_str(room_body, vocab) {
                    Ok(body) if !body.is_empty() => out.abilities.push(Ability::DungeonRoom {
                        name: room_name,
                        leads_to,
                        body,
                    }),
                    Ok(_) => out.errors.push(make_parse_error(
                        raw_line.len(),
                        ParseStage::Effect,
                        "empty dungeon room effect body",
                        raw_line,
                    )),
                    Err(errs) => out.errors.extend(errs),
                }
            }
            i += 1;
            continue;
        }

        // 0a. Sticker row (`{TK}{TK} - 1/5` or `{TK}{TK}{TK} - Whenever ~ attacks, ...`)
        if let Some((ticket_cost, rhs)) = split_repeated_symbol_row(line, "{TK}") {
            if let Some((p, t)) = parse_bare_base_pt(rhs) {
                out.abilities.push(Ability::StickerRow {
                    ticket_cost,
                    payload: StickerPayload::BasePt(p, t),
                });
            } else {
                let compiled = compile_face_v2(
                    FaceInput {
                        name: face.name,
                        type_line: "Permanent",
                        oracle_text: rhs,
                    },
                    vocab,
                );
                if compiled.is_ok() {
                    out.abilities.push(Ability::StickerRow {
                        ticket_cost,
                        payload: StickerPayload::Face(Box::new(compiled)),
                    });
                } else {
                    out.errors.extend(compiled.errors);
                }
            }
            i += 1;
            continue;
        }

        // 0a1. Structural Un-set / playtest tabletop honor-system, Pig Latin, interrogative,
        // and split-sentence paired-card paragraphs.
        if try_parse_tabletop_exotic_line(line, is_spell, &mut out, vocab) {
            i += 1;
            continue;
        }

        // 0b. Die-roll table / Station threshold row (`1-9 | ...`, `20 | ...`, `9+ | Flying`)
        if let Some((min, max, open_ended, rhs_raw)) = split_pipe_table_row(line) {
            let rhs_owned = strip_ability_word_prefix(rhs_raw);
            let rhs = rhs_owned.as_str();
            if is_spell || !open_ended {
                match parse_effect_body_str_allow_external_x(rhs, vocab) {
                    Ok(effs) => out.abilities.push(Ability::TableRow {
                        min,
                        max,
                        open_ended,
                        payload: TableRowPayload::Effects(effs),
                    }),
                    Err(errs) => {
                        out.errors.extend(errs);
                    }
                }
            } else {
                // CR 721.2: On a Station permanent, a station threshold header (`N+ | ...`)
                // governs all following lines until the next threshold header (or end of text).
                let is_station_face = out
                    .keywords
                    .iter()
                    .any(|k| k.kind == crate::v2::ir::KeywordKind::Station);
                let block_text = if is_station_face {
                    let mut row_lines = vec![rhs.to_string()];
                    while i + 1 < lines.len() && split_pipe_table_row(&lines[i + 1]).is_none() {
                        i += 1;
                        row_lines.push(lines[i].clone());
                    }
                    row_lines.join("\n")
                } else {
                    rhs.to_string()
                };
                let compiled = compile_face_v2(
                    FaceInput {
                        name: face.name,
                        type_line: face.type_line,
                        oracle_text: &block_text,
                    },
                    vocab,
                );
                if compiled.is_ok() {
                    out.abilities.push(Ability::TableRow {
                        min,
                        max,
                        open_ended,
                        payload: TableRowPayload::Face(Box::new(compiled)),
                    });
                } else if !is_station_face
                    && let Ok(effs) = parse_effect_body_str_allow_external_x(rhs, vocab)
                {
                    out.abilities.push(Ability::TableRow {
                        min,
                        max,
                        open_ended,
                        payload: TableRowPayload::Effects(effs),
                    });
                } else {
                    out.errors.extend(compiled.errors);
                }
            }
            i += 1;
            continue;
        }

        // 0b1. Unbulleted em-dash die-roll table row (`1 - ...`, `1-9 - ...`, `1 or 2 - +2, ...`)
        if let Some((min, max, rhs)) = split_em_dash_table_row(line) {
            if let Ok(effs) = parse_die_roll_table_row_effects(rhs, vocab) {
                out.abilities.push(Ability::TableRow {
                    min,
                    max: Some(max),
                    open_ended: false,
                    payload: TableRowPayload::Effects(effs),
                });
                i += 1;
                continue;
            }
            if let Ok(flt) = parse_die_roll_table_row_filter(rhs, vocab) {
                out.abilities.push(Ability::TableRow {
                    min,
                    max: Some(max),
                    open_ended: false,
                    payload: TableRowPayload::Filter(Box::new(flt)),
                });
                i += 1;
                continue;
            }
        }

        // 0b2. Leveler band section (`LEVEL N-M` or `LEVEL N+` followed by band P/T, keywords, and abilities)
        if !is_spell && let Some((min, max, open_ended)) = parse_leveler_band_header(line) {
            i += 1;
            let mut band_lines = Vec::new();
            while i < lines.len() && parse_leveler_band_header(&lines[i]).is_none() {
                band_lines.push(lines[i].as_str());
                i += 1;
            }
            let band_text = band_lines.join("\n");
            let compiled = compile_face_v2(
                FaceInput {
                    name: face.name,
                    type_line: face.type_line,
                    oracle_text: &band_text,
                },
                vocab,
            );
            if compiled.is_ok() {
                out.abilities.push(Ability::TableRow {
                    min,
                    max,
                    open_ended,
                    payload: TableRowPayload::Face(Box::new(compiled)),
                });
            } else {
                out.errors.extend(compiled.errors);
            }
            continue;
        }

        // 0b3. Commander Bounty variant `Rewards` table (`Rewards` followed by `1 — ...` .. `4 — (Max) ...`)
        if !is_spell && line.trim() == "Rewards" {
            i += 1;
            let mut levels = Vec::new();
            let mut had_err = false;
            while i < lines.len() {
                let row = lines[i].trim();
                let Some((num_part, rhs_raw)) = row.split_once(" \u{2014} ") else {
                    break;
                };
                let Ok(level) = num_part.trim().parse::<u8>() else {
                    break;
                };
                let rhs = rhs_raw.trim();
                let (is_max, body_raw) = if let Some(rest) = rhs.strip_prefix("(Max)") {
                    (true, rest.trim())
                } else {
                    (false, rhs)
                };
                let cleaned = body_raw.replace("*or*", "or").replace("*and*", "and");
                match tokenize(&cleaned).and_then(|toks| {
                    let mut ts = TokenStream::new(&cleaned, &toks, vocab, ParseStage::Effect);
                    let effs = crate::v2::clause::parse_effect_sentence(&mut ts)?;
                    let _ = ts.eat_period();
                    ts.expect_eof()?;
                    Ok(effs)
                }) {
                    Ok(effects) => levels.push(crate::v2::ir::BountyRewardLevel {
                        level,
                        is_max,
                        effects,
                    }),
                    Err(e) => {
                        out.errors.push(e);
                        had_err = true;
                    }
                }
                i += 1;
            }
            if !levels.is_empty() && !had_err {
                out.statics
                    .push(crate::v2::ir::StaticAbility::BountyRewardLevels(levels));
            } else if levels.is_empty() && !had_err {
                out.errors.push(ParseError {
                    span: Span { start: 0, end: 7 },
                    stage: ParseStage::Static,
                    message: "expected reward level rows after `Rewards`".to_string(),
                    text: line.to_string(),
                });
            }
            continue;
        }

        // 0c. Case enchantment rows (`To solve - <cond>` / `Solved - <ability>`)
        if let Some(cond_str) = line.strip_prefix("To solve \u{2014} ") {
            let cond_trimmed = cond_str.trim().trim_end_matches('.');
            match tokenize(cond_trimmed).and_then(|toks| {
                let mut ts = TokenStream::new(cond_trimmed, &toks, vocab, ParseStage::Static);
                let c = crate::v2::condition::parse_condition(&mut ts)?;
                ts.expect_eof()?;
                Ok(c)
            }) {
                Ok(c) => out.abilities.push(Ability::CaseSolveCondition(c)),
                Err(e) => out.errors.push(e),
            }
            i += 1;
            continue;
        }
        if let Some(solved_rhs) = line.strip_prefix("Solved \u{2014} ") {
            let compiled = compile_face_v2(
                FaceInput {
                    name: face.name,
                    type_line: face.type_line,
                    oracle_text: solved_rhs.trim(),
                },
                vocab,
            );
            if compiled.is_ok() {
                out.abilities.push(Ability::CaseSolved(Box::new(compiled)));
            } else {
                out.errors.extend(compiled.errors);
            }
            i += 1;
            continue;
        }
        if let Some(inf_rhs) = line.strip_prefix("\u{221e} \u{2014} ") {
            let compiled = compile_face_v2(
                FaceInput {
                    name: face.name,
                    type_line: face.type_line,
                    oracle_text: inf_rhs.trim(),
                },
                vocab,
            );
            if compiled.is_ok() {
                out.abilities
                    .push(Ability::InfinityHarnessed(Box::new(compiled)));
            } else {
                out.errors.extend(compiled.errors);
            }
            i += 1;
            continue;
        }

        // 0c2. Playtest Ransom declaration (`Ransom — <cost>`, e.g. `Squidnapper`).
        if let Some(ransom_rhs) = raw_line.strip_prefix("Ransom \u{2014} ") {
            let rhs = ransom_rhs.trim();
            match tokenize(rhs) {
                Ok(toks) => {
                    let mut cts = TokenStream::new(rhs, &toks, vocab, ParseStage::Cost);
                    let mut costs = Vec::new();
                    let mut ok = true;
                    while !cts.is_eof() {
                        if let Ok(c) = crate::v2::cost::parse_cost_atom(&mut cts) {
                            costs.push(c);
                        } else {
                            let lcp = cts.checkpoint();
                            if let Some(n) = cts.next_number(false)
                                && cts.eat_word("life")
                            {
                                costs.push(Cost::PayLife(crate::v2::ir::ValueExpr::Const(n)));
                            } else {
                                cts.restore(lcp);
                                ok = false;
                                break;
                            }
                        }
                        if cts.eat_comma() || cts.eat_word("and") {
                            continue;
                        }
                        if !cts.is_eof() {
                            ok = false;
                            break;
                        }
                    }
                    if ok && !costs.is_empty() {
                        out.statics.push(StaticAbility::Ransom { cost: costs });
                    } else {
                        out.errors.push(make_parse_error(
                            rhs.len(),
                            ParseStage::Cost,
                            "expected ransom cost",
                            rhs,
                        ));
                    }
                }
                Err(e) => out.errors.push(e),
            }
            i += 1;
            continue;
        }

        // 0d. Attraction Visit / Prize ability rows (`Visit - <effect>`, `Prize - <effect>`).
        // CR 702.159b: `Prize — <effect>` is part of the Attraction's Visit ability; claiming
        // the prize performs the Prize actions inline during resolution of the Visit ability.
        if let Some(prize_rhs) = line.strip_prefix("Prize \u{2014} ") {
            let rhs = prize_rhs.trim();
            match parse_effect_body_str(rhs, vocab) {
                Ok(prize_body) => {
                    let mut inlined = false;
                    for ability in out.abilities.iter_mut().rev() {
                        if let Ability::Triggered { body, .. } = ability
                            && inline_prize_into_effects(body, &prize_body)
                        {
                            inlined = true;
                            break;
                        }
                    }
                    if !inlined {
                        out.errors.push(make_parse_error(
                            line.len(),
                            ParseStage::Effect,
                            "Prize paragraph without a preceding claim-the-prize Visit ability",
                            line,
                        ));
                    }
                }
                Err(errs) => out.errors.extend(errs),
            }
            i += 1;
            continue;
        }
        if let Some(visit_rhs) = line.strip_prefix("Visit \u{2014} ") {
            let rhs = visit_rhs.trim();
            let next_is_bullet = lines.get(i + 1).is_some_and(|l| l.starts_with(BULLET));
            let visit_trigger = TriggerSpec {
                events: vec![TriggerEvent::VisitSubject {
                    player: PlayerRef::You,
                    subject: SubjectRef::SelfObject,
                }],
                intervening_if: None,
                trigger_time_cond: None,
            };
            if let Some(hdr) = parse_modal_header(rhs, next_is_bullet, vocab) {
                i += 1;
                let start_i = i;
                let modes = collect_modal_modes(&lines, &mut i, vocab, &mut out.errors);
                if modes.is_empty() {
                    if i == start_i {
                        out.errors.push(make_parse_error(
                            line.len(),
                            ParseStage::Effect,
                            "modal visit ability with zero modes",
                            line,
                        ));
                    }
                } else {
                    let body = build_modal_effects(hdr, modes, vocab, &mut out.errors);
                    out.abilities.push(Ability::Triggered {
                        trigger: visit_trigger,
                        body,
                    });
                }
                continue;
            }
            match parse_effect_body_str(rhs, vocab) {
                Ok(body) => out.abilities.push(Ability::Triggered {
                    trigger: visit_trigger,
                    body,
                }),
                Err(errs) => out.errors.extend(errs),
            }
            i += 1;
            continue;
        }

        // 0e. Playtest checklist rows (`☐, ☐, ...`, `☐ artifact ☐ creature ...`, `☐ <Name> — <Event>.`)
        if line.starts_with('\u{2610}') {
            if let Some(stat) = parse_checklist_line(line, vocab) {
                out.statics.push(stat);
            } else {
                out.errors.push(make_parse_error(
                    line.len(),
                    ParseStage::Static,
                    "malformed checklist row",
                    line,
                ));
            }
            i += 1;
            continue;
        }

        // 0f. Playtest progression-arrow rows (`<Label> [<N>] → <Face>`, `<Category> → <Options>`, `<N> point(s) [each] → <Options>`)
        if line.contains(" \u{2192} ") {
            if let Some(stat) = parse_arrow_row_line(line, face.name, face.type_line, vocab) {
                out.statics.push(stat);
            } else {
                out.errors.push(make_parse_error(
                    line.len(),
                    ParseStage::Static,
                    "malformed progression-arrow row",
                    line,
                ));
            }
            i += 1;
            continue;
        }

        // 0g. Playtest numbered stage rows (`Stage <N> — (<P>/<T>) [<abilities>]`)
        if raw_line.starts_with("Stage ") && raw_line.contains(" \u{2014} ") {
            if let Some(stat) = parse_stage_face_line(line, face.name, face.type_line, vocab) {
                out.statics.push(stat);
            } else {
                out.errors.push(make_parse_error(
                    line.len(),
                    ParseStage::Static,
                    "malformed stage definition row",
                    line,
                ));
            }
            i += 1;
            continue;
        }

        // 0. Spell-or-permanent static rules (`As an additional cost to cast ...`, `This spell/~ costs ...`,
        //    `This spell can't be countered`, `You may <cost> rather than pay ...`), including multi-sentence static rules
        //    like `This spell costs {1} less to cast ... This effect reduces only the amount of colored mana you pay.`
        let low_line = line.to_ascii_lowercase();
        if (low_line.starts_with("as an additional cost to cast ")
            || low_line.starts_with("a deck can have ")
            || low_line.contains("this spell costs ")
            || low_line.contains("~ costs ")
            || low_line.starts_with("this spell can't be countered")
            || low_line.starts_with("~ can't be countered")
            || low_line.starts_with("~ is all colors")
            || low_line.starts_with("this spell is all colors")
            || low_line.contains("from your opening hand")
            || low_line.contains("as though it had flash")
            || low_line.contains("rather than pay")
            || low_line.starts_with("reveal ~ as you draft it")
            || low_line.starts_with("draft ~ face up")
            || (low_line.starts_with("if ") && low_line.contains("without paying its mana cost")))
            && let Ok(toks) = tokenize(line)
        {
            let mut st_ts = TokenStream::new(line, &toks, vocab, ParseStage::Static);
            if let Ok(st) = parse_static_ability(&mut st_ts) {
                out.statics.push(st);
                i += 1;
                continue;
            }
            if low_line.contains("as though it had flash")
                && let Some(st) = try_parse_self_flash_extra_cost_static(line, &toks, vocab)
            {
                out.statics.push(st);
                i += 1;
                continue;
            }
            if low_line.starts_with("a deck can have ")
                && let Some(st) = try_parse_deck_max_copies_named_static(line, &toks, vocab)
            {
                out.statics.push(st);
                i += 1;
                continue;
            }
            if low_line.contains("rather than pay")
                && let Some(st) =
                    try_parse_conditional_life_gain_alt_cost_static(line, &toks, vocab)
            {
                out.statics.push(st);
                i += 1;
                continue;
            }
            // Split multi-sentence static paragraphs (e.g. Defiler cycle, Gorex, Explosive Singularity).
            let mut segments: Vec<&[crate::v2::lexer::Token<'_>]> = Vec::new();
            let mut seg_start = 0usize;
            for (idx, tok) in toks.iter().enumerate() {
                if matches!(tok.kind, TokenKind::Period) {
                    if idx > seg_start {
                        segments.push(&toks[seg_start..idx]);
                    }
                    seg_start = idx + 1;
                }
            }
            if seg_start < toks.len() {
                segments.push(&toks[seg_start..]);
            }
            if segments.len() >= 2 {
                let mut parsed = Vec::with_capacity(segments.len());
                let mut all_ok = true;
                for seg in segments {
                    let mut seg_ts = TokenStream::new(line, seg, vocab, ParseStage::Static);
                    if let Ok(mut st) = parse_static_ability(&mut seg_ts) {
                        if let Some(prev) = parsed.last()
                            && let Some(prev_subj) =
                                super::static_ability::primary_subject_of_static(prev)
                        {
                            super::static_ability::rewrite_plural_anaphora_in_static(
                                &mut st, prev_subj,
                            );
                        }
                        parsed.push(st);
                    } else {
                        all_ok = false;
                        break;
                    }
                }
                if all_ok {
                    out.statics.extend(parsed);
                    i += 1;
                    continue;
                }
            }
        }

        // 1. Pawprint modal block (`Choose up to five {P} worth of modes...` followed by `{P} - ...` lines)
        let next_is_pawprint = lines
            .get(i + 1)
            .is_some_and(|l| split_repeated_symbol_row(l, "{P}").is_some());
        if next_is_pawprint && low_line.starts_with("choose ") && low_line.contains("{p}") {
            let mut paw_modes = Vec::new();
            i += 1;
            while i < lines.len()
                && let Some((cost_n, body_raw)) = split_repeated_symbol_row(&lines[i], "{P}")
            {
                let cost = vec![Cost::Mana(ManaCost {
                    symbols: vec![ManaSymbol::Pawprint; usize::from(cost_n)],
                })];
                match parse_modal_mode_body(body_raw, vocab) {
                    Ok(body) => paw_modes.push(SpreeMode { cost, body }),
                    Err(errs) => out.errors.extend(errs),
                }
                i += 1;
            }
            push_spree_choice(&mut out, paw_modes);
            continue;
        }

        // 1a2. Weighted-budget modal (`Pick Your Poison`: `Choose any number of modes that total exactly N...` followed by `[W] <effect>` or `W <effect>` rows)
        if let Some(rest) = low_line.strip_prefix("choose any number of modes that total exactly ")
            && let Some((total_str, tail)) = rest.split_once('.')
            && let Ok(exact_total) = total_str.trim().parse::<u16>()
            && lines
                .get(i + 1)
                .and_then(|l| split_weighted_modal_row(l))
                .is_some()
        {
            let tail_trim = tail.trim();
            let allow_repeat = tail_trim == "you may choose the same mode more than once.";
            if tail_trim.is_empty() || allow_repeat {
                let mut w_modes = Vec::new();
                i += 1;
                while i < lines.len()
                    && let Some((weight, body_raw)) = split_weighted_modal_row(&lines[i])
                {
                    match parse_modal_mode_body(body_raw, vocab) {
                        Ok(body) => w_modes.push(crate::v2::ir::WeightedModalMode { weight, body }),
                        Err(errs) => out.errors.extend(errs),
                    }
                    i += 1;
                }
                if !w_modes.is_empty() {
                    out.spell_effects.push(Effect::WeightedBudgetModal {
                        exact_total,
                        allow_repeat,
                        modes: w_modes,
                    });
                }
                continue;
            }
        }

        // 1a3. Random card-name bullet list (`Jund 'Em Out`, `Who's That Praetor?`)
        let next_is_bullet = lines.get(i + 1).is_some_and(|l| l.starts_with(BULLET));
        if is_spell && next_is_bullet {
            let random_action = if low_line
                == "choose one at random. create a copy of the chosen card. you may cast the copy without paying its mana cost."
            {
                Some(crate::v2::ir::RandomCardListAction::CastCopy {
                    without_paying_mana_cost: true,
                    optional: true,
                })
            } else if low_line
                == "choose one at random. create a token that's a copy of the chosen card."
            {
                Some(crate::v2::ir::RandomCardListAction::CreateTokenCopy)
            } else {
                None
            };
            if let Some(action) = random_action {
                let mut card_names = Vec::new();
                i += 1;
                while i < lines.len()
                    && let Some(raw_bullet) = lines[i].strip_prefix(BULLET)
                {
                    let name = raw_bullet.trim();
                    if !name.is_empty() {
                        card_names.push(name.to_string());
                    }
                    i += 1;
                }
                if !card_names.is_empty() {
                    out.spell_effects
                        .push(Effect::ChooseRandomCardFromList { card_names, action });
                }
                continue;
            }
        }

        // 1a4. Conspiracy Secret Mission (`Marchesa's Surprise Party`: bulleted conditions followed by `Reward — <effect>`)
        if !is_spell && line.starts_with(BULLET) {
            let mut look = i;
            while look < lines.len() && lines[look].starts_with(BULLET) {
                look += 1;
            }
            if look > i
                && let Some(reward_raw) = lines
                    .get(look)
                    .and_then(|l| l.strip_prefix("Reward \u{2014} "))
            {
                let mut conditions = Vec::new();
                let mut ok = true;
                for bullet_line in &lines[i..look] {
                    let cond_text = bullet_line
                        .strip_prefix(BULLET)
                        .unwrap_or(bullet_line)
                        .trim()
                        .trim_end_matches('.');
                    match tokenize(cond_text) {
                        Ok(toks) => {
                            let mut cts =
                                TokenStream::new(cond_text, &toks, vocab, ParseStage::Static);
                            match crate::v2::condition::parse_condition(&mut cts) {
                                Ok(cond) if cts.is_eof() => conditions.push(cond),
                                Ok(_) => {
                                    out.errors.push(make_parse_error(
                                        cond_text.len(),
                                        ParseStage::Static,
                                        "unexpected trailing tokens in secret mission condition",
                                        cond_text,
                                    ));
                                    ok = false;
                                }
                                Err(e) => {
                                    out.errors.push(e);
                                    ok = false;
                                }
                            }
                        }
                        Err(e) => {
                            out.errors.push(e);
                            ok = false;
                        }
                    }
                }
                match parse_effect_body_str(reward_raw.trim(), vocab) {
                    Ok(reward) if ok && !conditions.is_empty() => {
                        out.statics
                            .push(StaticAbility::SecretMission { conditions, reward });
                    }
                    Ok(_) => {}
                    Err(errs) => out.errors.extend(errs),
                }
                i = look + 1;
                continue;
            }
        }

        // 1a5. Multi-line Aura granting loyalty abilities (`Planeswalkerificate`: `... and gains the following abilities —\n+1: ...`)
        if !is_spell
            && let Some(prefix_raw) =
                line.strip_suffix(" and gains the following abilities \u{2014}")
            && lines.get(i + 1).is_some_and(|l| {
                l.split_once(':')
                    .is_some_and(|(lhs, _)| parse_loyalty_delta(lhs.trim()).is_some())
            })
        {
            let mut granted_loyalty = Vec::new();
            let mut next_i = i + 1;
            while next_i < lines.len()
                && let Some((lhs, rhs)) = lines[next_i].split_once(':')
                && let Some(delta) = parse_loyalty_delta(lhs.trim())
            {
                let allow_x = matches!(delta, LoyaltyDelta::MinusX);
                let body_res = if allow_x {
                    parse_effect_body_str_allow_external_x(rhs.trim(), vocab)
                } else {
                    parse_effect_body_str(rhs.trim(), vocab)
                };
                match body_res {
                    Ok(body) => granted_loyalty.push(Ability::Loyalty { delta, body }),
                    Err(errs) => out.errors.extend(errs),
                }
                next_i += 1;
            }
            let mut primary_subject =
                SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::EnchantedCreature);
            for raw_sent in prefix_raw.split('.') {
                let sent = raw_sent.trim();
                if sent.is_empty() {
                    continue;
                }
                if sent.eq_ignore_ascii_case("its toughness becomes its loyalty") {
                    out.statics.push(StaticAbility::ToughnessBecomesLoyalty {
                        subject: primary_subject.clone(),
                    });
                    continue;
                }
                match tokenize(sent) {
                    Ok(toks) => {
                        let mut st_ts = TokenStream::new(sent, &toks, vocab, ParseStage::Static);
                        match parse_static_ability(&mut st_ts) {
                            Ok(mut st) if st_ts.is_eof() => {
                                if let Some(subj) =
                                    super::static_ability::primary_subject_of_static(&st)
                                {
                                    if !matches!(
                                        subj,
                                        SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It)
                                    ) {
                                        primary_subject = subj.clone();
                                    } else {
                                        super::static_ability::rewrite_anaphora_subject_in_static(
                                            &mut st,
                                            &primary_subject,
                                        );
                                    }
                                }
                                out.statics.push(st);
                            }
                            Ok(_) => out.errors.push(make_parse_error(
                                sent.len(),
                                ParseStage::Static,
                                "unexpected trailing tokens in planeswalker-granting static",
                                sent,
                            )),
                            Err(e) => out.errors.push(e),
                        }
                    }
                    Err(e) => out.errors.push(e),
                }
            }
            if !granted_loyalty.is_empty() {
                out.statics.push(StaticAbility::GrantLoyaltyAbilities {
                    subject: primary_subject,
                    abilities: granted_loyalty,
                });
            }
            i = next_i;
            continue;
        }

        // 1b. Modal block (`Choose one -`, `Choose one:`, `An opponent chooses one -`, `Choose five. ...` followed by bullet or unbulleted lines)
        let explicit_modal_tail =
            line.trim_end().ends_with(EM_DASH) || line.trim_end().ends_with(':');
        if let Some(hdr) = parse_modal_header(line, next_is_bullet, vocab) {
            i += 1;
            let start_i = i;
            let modes = if next_is_bullet {
                collect_modal_modes(&lines, &mut i, vocab, &mut out.errors)
            } else if explicit_modal_tail {
                collect_unbulleted_modal_modes(&lines, &mut i, vocab)
            } else {
                Vec::new()
            };
            if modes.is_empty() {
                if i == start_i {
                    out.errors.push(make_parse_error(
                        line.len(),
                        ParseStage::Effect,
                        "modal header with zero modes",
                        line,
                    ));
                }
            } else {
                out.spell_effects
                    .extend(build_modal_effects(hdr, modes, vocab, &mut out.errors));
            }
            continue;
        }
        if is_spell
            && next_is_bullet
            && let Some(body) =
                try_compile_characteristic_mutation_modal(line, &lines, &mut i, vocab)
        {
            out.spell_effects.extend(body);
            continue;
        }
        if is_spell
            && next_is_bullet
            && !is_trigger_line(line)
            && let Some(body) =
                try_compile_extended_modal_body(line, &lines, &mut i, vocab, &mut out.errors)
        {
            out.spell_effects.extend(body);
            continue;
        }

        if !next_is_bullet
            && low_line.starts_with("choose one \u{2014} ")
            && let Some((_, rest)) = line.split_once(" \u{2014} ")
            && let Some((prefix, last)) = rest.rsplit_once("; or ")
        {
            let mut modes = Vec::new();
            for part in prefix.split("; ").chain(std::iter::once(last)) {
                let cleaned = part.trim().trim_end_matches('.');
                match parse_modal_mode_body(cleaned, vocab) {
                    Ok(body) => modes.push(ModalMode { body }),
                    Err(errs) => out.errors.extend(errs),
                }
            }
            if !modes.is_empty() {
                out.spell_effects.extend(build_modal_choice_branch(
                    PlayerRef::You,
                    ChoiceCount::Exact(1),
                    false,
                    false,
                    modes,
                ));
            }
            i += 1;
            continue;
        }

        // 2. Spree block (`Spree` followed by `+ {cost} - <body>` lines)
        if line.eq_ignore_ascii_case("spree") {
            push_header_keywords(line, vocab, &mut out);
            let mut spree_modes = Vec::new();
            i += 1;
            while i < lines.len() && lines[i].starts_with("+ ") {
                if let Some((cost_raw, body_raw)) = lines[i]["+ ".len()..].split_once(EM_DASH) {
                    match (
                        parse_cost_str(cost_raw.trim(), vocab),
                        parse_modal_mode_body(body_raw.trim(), vocab),
                    ) {
                        (Ok(cost), Ok(body)) => spree_modes.push(SpreeMode { cost, body }),
                        (Err(e), _) => out.errors.push(e),
                        (_, Err(errs)) => out.errors.extend(errs),
                    }
                } else {
                    out.errors.push(make_parse_error(
                        lines[i].len(),
                        ParseStage::Effect,
                        "malformed Spree mode line",
                        &lines[i],
                    ));
                }
                i += 1;
            }
            push_spree_choice(&mut out, spree_modes);
            continue;
        }

        // 2b. Tiered block (`Tiered` followed by bullet `<Label> - <Cost> - <Body>` lines,
        //     optionally preceded by a shared P/T header line ending in `and has the chosen base power and toughness.`)
        if line.eq_ignore_ascii_case("tiered") {
            push_header_keywords(line, vocab, &mut out);
            i += 1;
            if let Some(shared_line) = lines.get(i)
                && split_tiered_bullet(shared_line).is_none()
                && lines
                    .get(i + 1)
                    .is_some_and(|l| split_tiered_bullet(l).is_some())
                && try_compile_tiered_shared_pt(shared_line, &lines, &mut i, vocab, &mut out)
            {
                continue;
            }
            let tiered_modes = collect_tiered_modes(&lines, &mut i, vocab, &mut out.errors);
            push_spree_choice(&mut out, tiered_modes);
            continue;
        }

        // 3. Saga chapter line (`I - ...`, `II - ...`, `III - ...`, including inline modal and ability words)
        if is_saga && let Some((chapters_str, body_raw)) = split_saga_line(line) {
            let chapters: Vec<u8> = chapters_str.iter().filter_map(|r| roman_to_u8(r)).collect();
            let body_owned = strip_ability_word_prefix(body_raw);
            let body_str = body_owned.as_str();
            let next_is_bullet = lines.get(i + 1).is_some_and(|l| l.starts_with(BULLET));
            if let Some(hdr) = parse_modal_header(body_str, next_is_bullet, vocab) {
                i += 1;
                let modes = collect_modal_modes(&lines, &mut i, vocab, &mut out.errors);
                if !modes.is_empty() {
                    let body = build_modal_effects(hdr, modes, vocab, &mut out.errors);
                    out.abilities.push(Ability::SagaChapter { chapters, body });
                }
                continue;
            }
            if next_is_bullet
                && let Some(body) = try_compile_extended_modal_body(
                    body_str,
                    &lines,
                    &mut i,
                    vocab,
                    &mut out.errors,
                )
            {
                if !body.is_empty() {
                    out.abilities.push(Ability::SagaChapter { chapters, body });
                }
                continue;
            }
            match parse_effect_body_str(body_str, vocab) {
                Ok(body) => out.abilities.push(Ability::SagaChapter { chapters, body }),
                Err(errs) => out.errors.extend(errs),
            }
            i += 1;
            continue;
        }

        // 4. Planeswalker loyalty line (`+1: ...`, `-2: ...`, `-7: ...`, including inline modals)
        if !is_spell && let Some((delta_str, body_str)) = split_loyalty_line(line) {
            let delta = parse_loyalty_delta(&delta_str);
            let next_is_bullet = lines.get(i + 1).is_some_and(|l| l.starts_with(BULLET));
            if let Some(hdr) = parse_modal_header(body_str, next_is_bullet, vocab) {
                i += 1;
                let start_i = i;
                let modes = collect_modal_modes(&lines, &mut i, vocab, &mut out.errors);
                match delta {
                    Some(d) if !modes.is_empty() => {
                        let body = build_modal_effects(hdr, modes, vocab, &mut out.errors);
                        out.abilities.push(Ability::Loyalty { delta: d, body });
                    }
                    Some(_) if i == start_i => out.errors.push(make_parse_error(
                        line.len(),
                        ParseStage::Effect,
                        "modal loyalty ability with zero modes",
                        line,
                    )),
                    Some(_) => {}
                    None => out.errors.push(make_parse_error(
                        delta_str.len(),
                        ParseStage::Cost,
                        format!("invalid loyalty delta `{delta_str}`"),
                        line,
                    )),
                }
                continue;
            }
            if next_is_bullet
                && let Some(body) = try_compile_extended_modal_body(
                    body_str,
                    &lines,
                    &mut i,
                    vocab,
                    &mut out.errors,
                )
            {
                match delta {
                    Some(d) if !body.is_empty() => {
                        out.abilities.push(Ability::Loyalty { delta: d, body });
                    }
                    Some(_) => {}
                    None => out.errors.push(make_parse_error(
                        delta_str.len(),
                        ParseStage::Cost,
                        format!("invalid loyalty delta `{delta_str}`"),
                        line,
                    )),
                }
                continue;
            }
            match (delta, parse_effect_body_str(body_str, vocab)) {
                (Some(d), Ok(body)) => out.abilities.push(Ability::Loyalty { delta: d, body }),
                (None, _) => out.errors.push(make_parse_error(
                    delta_str.len(),
                    ParseStage::Cost,
                    format!("invalid loyalty delta `{delta_str}`"),
                    line,
                )),
                (_, Err(errs)) => out.errors.extend(errs),
            }
            i += 1;
            continue;
        }

        // 5. Activated ability (`<cost>: <body>`, including inline modal and spell-zone activations)
        if has_augment_line
            && let Some(cost_only) = line.trim_end().strip_suffix(':')
            && !cost_only.trim().is_empty()
            && let Ok(cost) = parse_cost_str(cost_only.trim(), vocab)
        {
            out.abilities.push(Ability::AugmentActivatedHeader(cost));
            i += 1;
            continue;
        }
        if !line.starts_with(BULLET)
            && let Some((cost_str, body_str)) = split_cost_and_effect(line)
        {
            // Disjunctive multi-part activation costs like `{3}, {T} or {U}, {T}: ...` (e.g. Crystal Shard):
            // split into separate activated abilities when the left side has a comma and every branch parses cleanly.
            if let Some((lhs, rhs)) = cost_str.split_once(" or ")
                && lhs.contains(',')
                && let Ok(c_left) = parse_cost_str(lhs.trim(), vocab)
                && let Ok(c_right) = parse_cost_str(rhs.trim(), vocab)
                && !lines.get(i + 1).is_some_and(|l| l.starts_with(BULLET))
            {
                let parsed_body = if cost_has_variable_x(&c_left) || cost_has_variable_x(&c_right) {
                    parse_effect_body_str_allow_external_x(body_str, vocab)
                } else {
                    parse_effect_body_str(body_str, vocab)
                };
                match parsed_body {
                    Ok(mut body) => {
                        let mut restrictions = Vec::new();
                        if is_boast_line {
                            restrictions.push(ActivationRestriction::Boast);
                        }
                        if is_exhaust_line {
                            restrictions.push(ActivationRestriction::Once);
                        }
                        if is_power_up_line {
                            restrictions.push(ActivationRestriction::PowerUp);
                        }
                        if is_forecast_line {
                            // CR 702.57a-b: Forecast abilities may be activated only during
                            // your upkeep and only once each turn.
                            restrictions.push(ActivationRestriction::DuringYourUpkeep);
                            restrictions.push(ActivationRestriction::OnceEachTurn);
                        }
                        if is_max_speed_line {
                            // CR 702.179d-e: `Max speed — <activated ability>` can be activated
                            // only if your speed is 4 (max speed).
                            restrictions.push(ActivationRestriction::OnlyIf(Box::new(
                                max_speed_condition(),
                            )));
                        }
                        body.retain(|eff| match eff {
                            Effect::Restriction(rs) => {
                                for r in rs {
                                    if !restrictions.contains(r) {
                                        restrictions.push(r.clone());
                                    }
                                }
                                false
                            }
                            _ => true,
                        });
                        for cost in [c_left, c_right] {
                            out.abilities.push(Ability::Activated {
                                cost,
                                body: body.clone(),
                                restrictions: restrictions.clone(),
                            });
                        }
                    }
                    Err(errs) => out.errors.extend(errs),
                }
                i += 1;
                continue;
            }
            let cost_res = parse_cost_str(cost_str, vocab);
            if !is_spell || cost_res.is_ok() {
                let next_is_bullet = lines.get(i + 1).is_some_and(|l| l.starts_with(BULLET));
                if let Some(hdr) = parse_modal_header(body_str, next_is_bullet, vocab) {
                    i += 1;
                    let start_i = i;
                    let modes = collect_modal_modes(&lines, &mut i, vocab, &mut out.errors);
                    match cost_res {
                        Ok(cost) if !modes.is_empty() => {
                            let mut body = build_modal_effects(hdr, modes, vocab, &mut out.errors);
                            let mut restrictions = Vec::new();
                            if is_boast_line {
                                restrictions.push(ActivationRestriction::Boast);
                            }
                            if is_exhaust_line {
                                restrictions.push(ActivationRestriction::Once);
                            }
                            if is_power_up_line {
                                restrictions.push(ActivationRestriction::PowerUp);
                            }
                            if is_forecast_line {
                                // CR 702.57a-b: Forecast abilities may be activated only during
                                // your upkeep and only once each turn.
                                restrictions.push(ActivationRestriction::DuringYourUpkeep);
                                restrictions.push(ActivationRestriction::OnceEachTurn);
                            }
                            if is_max_speed_line {
                                restrictions.push(ActivationRestriction::OnlyIf(Box::new(
                                    max_speed_condition(),
                                )));
                            }
                            body.retain(|eff| match eff {
                                Effect::Restriction(rs) => {
                                    for r in rs {
                                        if !restrictions.contains(r) {
                                            restrictions.push(r.clone());
                                        }
                                    }
                                    false
                                }
                                _ => true,
                            });
                            out.abilities.push(Ability::Activated {
                                cost,
                                body,
                                restrictions,
                            });
                        }
                        Ok(_) if i == start_i => out.errors.push(make_parse_error(
                            line.len(),
                            ParseStage::Effect,
                            "modal activated ability with zero modes",
                            line,
                        )),
                        Ok(_) => {}
                        Err(e) => out.errors.push(e),
                    }
                    continue;
                }
                if next_is_bullet
                    && let Some(mut body) = try_compile_extended_modal_body(
                        body_str,
                        &lines,
                        &mut i,
                        vocab,
                        &mut out.errors,
                    )
                {
                    match cost_res {
                        Ok(cost) if !body.is_empty() => {
                            let mut restrictions = Vec::new();
                            if is_boast_line {
                                restrictions.push(ActivationRestriction::Boast);
                            }
                            if is_exhaust_line {
                                restrictions.push(ActivationRestriction::Once);
                            }
                            if is_power_up_line {
                                restrictions.push(ActivationRestriction::PowerUp);
                            }
                            if is_forecast_line {
                                // CR 702.57a-b: Forecast abilities may be activated only during
                                // your upkeep and only once each turn.
                                restrictions.push(ActivationRestriction::DuringYourUpkeep);
                                restrictions.push(ActivationRestriction::OnceEachTurn);
                            }
                            if is_max_speed_line {
                                restrictions.push(ActivationRestriction::OnlyIf(Box::new(
                                    max_speed_condition(),
                                )));
                            }
                            body.retain(|eff| match eff {
                                Effect::Restriction(rs) => {
                                    for r in rs {
                                        if !restrictions.contains(r) {
                                            restrictions.push(r.clone());
                                        }
                                    }
                                    false
                                }
                                _ => true,
                            });
                            out.abilities.push(Ability::Activated {
                                cost,
                                body,
                                restrictions,
                            });
                        }
                        Ok(_) => {}
                        Err(e) => out.errors.push(e),
                    }
                    continue;
                }
                match cost_res {
                    Ok(cost) => {
                        let parsed_body = if cost_has_variable_x(&cost) {
                            parse_effect_body_str_allow_external_x(body_str, vocab)
                        } else {
                            parse_effect_body_str(body_str, vocab)
                        };
                        match parsed_body {
                            Ok(mut body) => {
                                let mut restrictions = Vec::new();
                                if is_boast_line {
                                    restrictions.push(ActivationRestriction::Boast);
                                }
                                if is_exhaust_line {
                                    restrictions.push(ActivationRestriction::Once);
                                }
                                if is_power_up_line {
                                    restrictions.push(ActivationRestriction::PowerUp);
                                }
                                if is_forecast_line {
                                    // CR 702.57a-b: Forecast abilities may be activated only during
                                    // your upkeep and only once each turn.
                                    restrictions.push(ActivationRestriction::DuringYourUpkeep);
                                    restrictions.push(ActivationRestriction::OnceEachTurn);
                                }
                                if is_max_speed_line {
                                    restrictions.push(ActivationRestriction::OnlyIf(Box::new(
                                        max_speed_condition(),
                                    )));
                                }
                                body.retain(|eff| match eff {
                                    Effect::Restriction(rs) => {
                                        for r in rs {
                                            if !restrictions.contains(r) {
                                                restrictions.push(r.clone());
                                            }
                                        }
                                        false
                                    }
                                    _ => true,
                                });
                                if let Some(lvl) = extract_class_level_up_level_ir(&body) {
                                    if let Some(prev_lvl) = current_class_level {
                                        for rep in &mut out.replacements[class_level_rep_start..] {
                                            let inner = std::mem::replace(
                                                rep,
                                                Replacement::EntersTapped { unless: None },
                                            );
                                            *rep = Replacement::ClassLevelGated {
                                                level: prev_lvl,
                                                inner: Box::new(inner),
                                            };
                                        }
                                    }
                                    current_class_level = Some(lvl);
                                    class_level_rep_start = out.replacements.len();
                                    out.statics.push(StaticAbility::LevelStructure(
                                        crate::v2::ir::LevelMarker::ClassLevel(lvl),
                                    ));
                                }
                                out.abilities.push(Ability::Activated {
                                    cost,
                                    body,
                                    restrictions,
                                });
                            }
                            Err(errs) => out.errors.extend(errs),
                        }
                    }
                    Err(e) => out.errors.push(e),
                }
                i += 1;
                continue;
            }
        }

        // 6. Triggered ability (`When/Whenever/At ..., <body>`, including inline modals, reflexive modals, and Haunt triggers on spells)
        if is_trigger_line(line) {
            if is_spell {
                if !low_line.starts_with("when you next ")
                    && !low_line.starts_with("when you cast your next ")
                    && let Ok(ab) = parse_triggered_line(line, vocab)
                {
                    out.abilities.push(ab);
                    i += 1;
                    continue;
                }
            } else {
                if is_host_card
                    && line.trim_end().ends_with(',')
                    && let Some(next_line) = lines.get(i + 1)
                    && !next_line.starts_with(BULLET)
                {
                    let joined = format!("{} {}", line.trim_end(), next_line.trim_start());
                    match parse_triggered_line(&joined, vocab) {
                        Ok(ab) => {
                            out.abilities.push(ab);
                            i += 2;
                            continue;
                        }
                        Err(errs) => {
                            out.errors.extend(errs);
                            i += 2;
                            continue;
                        }
                    }
                }
                if has_augment_line
                    && line.trim_end().ends_with(',')
                    && let Ok(toks) = tokenize(line)
                {
                    let mut ts = TokenStream::new(line, &toks, vocab, ParseStage::Trigger);
                    if let Ok(trigger) = parse_trigger_header(&mut ts)
                        && ts.eat_comma()
                        && ts.is_eof()
                    {
                        out.abilities.push(Ability::AugmentTriggerHeader(trigger));
                        i += 1;
                        continue;
                    }
                }
                let next_is_bullet = lines.get(i + 1).is_some_and(|l| l.starts_with(BULLET));
                let explicit_modal_tail =
                    line.trim_end().ends_with(EM_DASH) || line.trim_end().ends_with(':');
                let prev_ab_len = out.abilities.len();
                if (next_is_bullet || explicit_modal_tail)
                    && try_compile_triggered_modal(
                        line,
                        &lines,
                        &mut i,
                        next_is_bullet,
                        vocab,
                        &mut out,
                    )
                {
                    if is_max_speed_line {
                        for ab in &mut out.abilities[prev_ab_len..] {
                            gate_triggered_with_max_speed(ab);
                        }
                    }
                    continue;
                }
                match parse_triggered_line(line, vocab) {
                    Ok(mut ab) => {
                        if is_max_speed_line {
                            gate_triggered_with_max_speed(&mut ab);
                        }
                        out.abilities.push(ab);
                        i += 1;
                    }
                    Err(errs) => {
                        out.errors.extend(errs);
                        i += 1;
                        if next_is_bullet && line.trim_end().ends_with(EM_DASH) {
                            let _ = collect_modal_modes(&lines, &mut i, vocab, &mut out.errors);
                        }
                    }
                }
                continue;
            }
        }

        // 6b. Standalone bullet lines (Tiered modes, die-roll keyword bullets, Siege / named-choice bullets)
        if line.starts_with(BULLET) {
            if split_tiered_bullet(line).is_some() {
                let tiered_modes = collect_tiered_modes(&lines, &mut i, vocab, &mut out.errors);
                push_spree_choice(&mut out, tiered_modes);
                continue;
            }
            let raw_bullet = line.trim_start_matches(BULLET).trim();
            if let Some((num_str, rhs)) = raw_bullet.split_once(" \u{2014} ")
                && let Ok(min) = num_str.trim().parse::<u16>()
            {
                let compiled = compile_face_v2(
                    FaceInput {
                        name: face.name,
                        type_line: face.type_line,
                        oracle_text: rhs.trim(),
                    },
                    vocab,
                );
                if compiled.is_ok() {
                    out.abilities.push(Ability::TableRow {
                        min,
                        max: Some(min),
                        open_ended: false,
                        payload: TableRowPayload::Face(Box::new(compiled)),
                    });
                } else {
                    out.errors.extend(compiled.errors);
                }
                i += 1;
                continue;
            }
            let (bullet_label, bullet_body) = split_bullet_label(raw_bullet);
            let compiled = compile_face_v2(
                FaceInput {
                    name: face.name,
                    type_line: face.type_line,
                    oracle_text: &bullet_body,
                },
                vocab,
            );
            if compiled.is_ok() {
                if let Some(label) = bullet_label {
                    let mode_cond = ConditionExpr::ChosenModeLabel(label);
                    out.keywords.extend(compiled.keywords);
                    for ab in compiled.abilities {
                        let gated = match ab {
                            Ability::Triggered { mut trigger, body } => {
                                trigger.intervening_if = Some(match trigger.intervening_if {
                                    Some(existing) => ConditionExpr::And(
                                        Box::new(mode_cond.clone()),
                                        Box::new(existing),
                                    ),
                                    None => mode_cond.clone(),
                                });
                                Ability::Triggered { trigger, body }
                            }
                            Ability::Activated {
                                cost,
                                body,
                                mut restrictions,
                            } => {
                                restrictions.push(ActivationRestriction::OnlyIf(Box::new(
                                    mode_cond.clone(),
                                )));
                                Ability::Activated {
                                    cost,
                                    body,
                                    restrictions,
                                }
                            }
                            other => other,
                        };
                        out.abilities.push(gated);
                    }
                    out.spell_effects.extend(compiled.spell_effects);
                    for st in compiled.statics {
                        out.statics.push(StaticAbility::Conditional {
                            condition: mode_cond.clone(),
                            inner: Box::new(st),
                        });
                    }
                    for rep in compiled.replacements {
                        out.replacements.push(Replacement::ConditionalEnters {
                            condition: mode_cond.clone(),
                            inner: Box::new(rep),
                        });
                    }
                } else {
                    out.keywords.extend(compiled.keywords);
                    out.abilities.extend(compiled.abilities);
                    out.spell_effects.extend(compiled.spell_effects);
                    out.statics.extend(compiled.statics);
                    out.replacements.extend(compiled.replacements);
                }
            } else {
                out.errors.extend(compiled.errors);
            }
            i += 1;
            continue;
        }

        // 7. Standalone keyword line (`Flying, vigilance`, `Kicker - Sacrifice an artifact.`, `Equip {3}. This ability costs {1} less to activate ...`)
        if let Ok(toks) = tokenize(line) {
            let mut ts = TokenStream::new(line, &toks, vocab, ParseStage::Face);
            if let Ok((kws, _)) = parse_keyword_list(&mut ts) {
                let ate_period = ts.eat_period();
                if ts.is_eof() {
                    out.keywords.extend(kws);
                    i += 1;
                    continue;
                }
                if ate_period {
                    let mut tail_ts =
                        TokenStream::new(line, &toks[ts.pos..], vocab, ParseStage::Static);
                    if let Ok(st) = parse_static_ability(&mut tail_ts) {
                        out.keywords.extend(kws);
                        out.statics.push(st);
                        i += 1;
                        continue;
                    }
                    let mut rep_ts =
                        TokenStream::new(line, &toks[ts.pos..], vocab, ParseStage::Replacement);
                    if let Ok(rep) = parse_replacement(&mut rep_ts) {
                        out.keywords.extend(kws);
                        out.replacements.push(rep);
                        i += 1;
                        continue;
                    }
                    if kws.iter().any(|k| k.kind == KeywordKind::Flashback)
                        && let Some(st) =
                            try_parse_flashback_cost_reduction(line, &toks[ts.pos..], vocab)
                    {
                        out.keywords.extend(kws);
                        out.statics.push(st);
                        i += 1;
                        continue;
                    }
                    if let Some(st) =
                        try_parse_copy_exception_sentence(line, &toks[ts.pos..], vocab)
                    {
                        out.keywords.extend(kws);
                        out.statics.push(st);
                        i += 1;
                        continue;
                    }
                    if is_spell {
                        let mut eff_ts =
                            TokenStream::new(line, &toks[ts.pos..], vocab, ParseStage::Effect);
                        if let Ok(effs) = crate::v2::clause::parse_effect_sentence(&mut eff_ts)
                            && {
                                let _ = eff_ts.eat_period();
                                eff_ts.is_eof()
                            }
                        {
                            out.keywords.extend(kws);
                            out.spell_effects.extend(effs);
                            i += 1;
                            continue;
                        }
                    }
                }
            }
        }

        // 7b. Gotcha static/graveyard ability (works on both permanents and instants/sorceries)
        if low_line.starts_with("if ")
            && let Ok(toks) = tokenize(line)
        {
            let mut ts = TokenStream::new(line, &toks, vocab, ParseStage::Static);
            if let Some(st) = crate::v2::static_ability::parse_gotcha_static(&mut ts)
                && {
                    let _ = ts.eat_period();
                    ts.is_eof()
                }
            {
                out.statics.push(st);
                i += 1;
                continue;
            }
        }

        // 8. Spell effects on Instant/Sorcery
        if is_spell {
            if pending_spell_bind_x.is_none()
                && let Some(expr) = parse_standalone_x_is_expr(line, vocab)
            {
                pending_spell_bind_x = Some((expr, line.to_string()));
                i += 1;
                continue;
            }
            if crate::v2::clause::try_expand_do_all_of_the_above_str(
                &mut out.spell_effects,
                line,
                vocab,
            ) {
                i += 1;
                continue;
            }
            let parsed = if allow_external_x {
                parse_effect_body_str_allow_external_x(line, vocab)
            } else {
                parse_effect_body_str(line, vocab)
            };
            match parsed {
                Ok(effs) => out.spell_effects.extend(effs),
                Err(errs) => out.errors.extend(errs),
            }
            i += 1;
            continue;
        }

        // 8b. Replacement modal (`As ~ enters, choose one -` followed by bullet lines)
        if next_is_bullet
            && let Some(as_enters_rest) = low_line
                .strip_prefix("as ~ enters, ")
                .map(|r| &line[line.len() - r.len()..])
                .or_else(|| {
                    low_line
                        .strip_prefix("as ~ enters the battlefield, ")
                        .map(|r| &line[line.len() - r.len()..])
                })
        {
            if let Some(hdr) = parse_modal_header(as_enters_rest, true, vocab) {
                i += 1;
                let modes = collect_modal_modes(&lines, &mut i, vocab, &mut out.errors);
                if !modes.is_empty() {
                    let body = build_modal_effects(hdr, modes, vocab, &mut out.errors);
                    if !body.is_empty() {
                        out.replacements.push(Replacement::AsEnters(body));
                    }
                }
                continue;
            }
            if let Some(body) = try_compile_extended_modal_body(
                as_enters_rest,
                &lines,
                &mut i,
                vocab,
                &mut out.errors,
            ) {
                if !body.is_empty() {
                    out.replacements.push(Replacement::AsEnters(body));
                }
                continue;
            }
        }

        // 8b. Combined `As ~ enters and whenever <event>, <body>.` (`Boomstacker`)
        if let Some(whenever_rest) = low_line
            .strip_prefix("as ~ enters and whenever ")
            .map(|r| &line[line.len() - r.len()..])
        {
            let trig_line = format!("Whenever {whenever_rest}");
            if let Ok(toks) = tokenize(&trig_line) {
                let mut tts = TokenStream::new(&trig_line, &toks, vocab, ParseStage::Trigger);
                if let Ok(trig) = parse_trigger_header(&mut tts)
                    && tts.eat_comma()
                    && let Some(body_start) = tts.peek().map(|t| t.span.start)
                    && let Ok(body) = parse_effect_body_str(&trig_line[body_start..], vocab)
                    && !body.is_empty()
                {
                    out.replacements.push(Replacement::AsEnters(body.clone()));
                    out.abilities.push(Ability::Triggered {
                        trigger: trig,
                        body,
                    });
                    i += 1;
                    continue;
                }
            }
        }

        // 9. Replacement or Static ability on permanent/emblem (supports multi-sentence paragraphs
        //    such as `You may exert ~ as it attacks. When you do, ...` or `If damage would be dealt to ~, prevent that damage. Remove a +1/+1 counter from ~.`)
        match tokenize(line) {
            Ok(toks) => {
                let mut rep_ts = TokenStream::new(line, &toks, vocab, ParseStage::Replacement);
                if let Ok(rep) = parse_replacement(&mut rep_ts) {
                    out.replacements.push(rep);
                    i += 1;
                    continue;
                }
                let mut st_ts = TokenStream::new(line, &toks, vocab, ParseStage::Static);
                if let Ok(st) = parse_static_ability(&mut st_ts) {
                    out.statics.push(st);
                    i += 1;
                    continue;
                }
                if let Some(st) = try_parse_reveal_opening_hand_static(line, &toks, vocab) {
                    out.statics.push(st);
                    i += 1;
                    continue;
                }
                if let Some(st) = try_parse_opponent_untap_step_static(line, &toks, vocab) {
                    out.statics.push(st);
                    i += 1;
                    continue;
                }
                if let Some(st) = try_parse_opponent_draw_step_static(line, &toks, vocab) {
                    out.statics.push(st);
                    i += 1;
                    continue;
                }
                if let Some(st) = try_parse_effects_count_as_named_static(line, &toks, vocab) {
                    out.statics.push(st);
                    i += 1;
                    continue;
                }
                // Multi-sentence permanent paragraph fallback: split on top-level `.` (outside quotes)
                // when sentence 1 is a valid Replacement or Static. Follow-up effect sentences are
                // ONLY attached to `EventInstead` / `AsEnters` replacements (never detached into
                // `out.spell_effects` on non-spell cards).
                if let Some(first_dot) = toks
                    .iter()
                    .position(|t| matches!(t.kind, TokenKind::Period))
                    && first_dot + 1 < toks.len()
                {
                    let head_toks = &toks[..first_dot];
                    let tail_toks = &toks[first_dot + 1..];
                    let head_rep = {
                        let mut rts =
                            TokenStream::new(line, head_toks, vocab, ParseStage::Replacement);
                        parse_replacement(&mut rts).ok()
                    };
                    let mut head_st = if head_rep.is_none() {
                        let mut sts = TokenStream::new(line, head_toks, vocab, ParseStage::Static);
                        parse_static_ability(&mut sts)
                            .ok()
                            .or_else(|| try_parse_conditional_exert_static(line, head_toks, vocab))
                            .or_else(|| {
                                try_parse_opponent_untap_step_static(line, head_toks, vocab)
                            })
                    } else {
                        None
                    };
                    if head_rep.is_some() || head_st.is_some() {
                        let can_attach_effects = matches!(
                            head_rep,
                            Some(Replacement::EventInstead { .. } | Replacement::AsEnters(_))
                        );
                        let is_exert_static = match head_st.as_ref() {
                            Some(StaticAbility::GlobalFlag(StaticFlagKind::MayExertOnAttack)) => {
                                true
                            }
                            Some(StaticAbility::Conditional { inner, .. }) => matches!(
                                inner.as_ref(),
                                StaticAbility::GlobalFlag(StaticFlagKind::MayExertOnAttack)
                            ),
                            _ => false,
                        };
                        let mut tail_effects = Vec::new();
                        let mut tail_statics = Vec::new();
                        let mut tail_reps = Vec::new();
                        let mut tail_triggers = Vec::new();
                        let mut parse_tail_slice = |sl: &[crate::v2::lexer::Token<'_>]| -> bool {
                            if let (Some(first), Some(last)) = (sl.first(), sl.last())
                                && let Some(sl_str) = line.get(first.span.start..last.span.end)
                                && is_trigger_line(sl_str)
                                && !is_when_you_do_prefix(sl)
                                && let Ok(ab) = parse_triggered_line(sl_str, vocab)
                            {
                                tail_triggers.push(ab);
                                return true;
                            }
                            let mut sts = TokenStream::new(line, sl, vocab, ParseStage::Static);
                            if let Ok(mut st) = parse_static_ability(&mut sts) {
                                if let Some(prev) = tail_statics.last().or(head_st.as_ref())
                                    && let Some(prev_subj) =
                                        super::static_ability::primary_subject_of_static(prev)
                                {
                                    super::static_ability::rewrite_plural_anaphora_in_static(
                                        &mut st, prev_subj,
                                    );
                                }
                                tail_statics.push(st);
                                return true;
                            }
                            // Merge standalone `"It's still a land."` / `"They're still lands."`
                            // onto preceding `SetCardTypes`/`SetSubtypes` in static paragraphs.
                            if is_still_land_or_type_static(sl, line, vocab) {
                                if let Some(ref mut st) = head_st {
                                    mark_static_keep_existing(st);
                                }
                                for st in &mut tail_statics {
                                    mark_static_keep_existing(st);
                                }
                                return true;
                            }
                            if let Some(prev) = tail_statics.last().or(head_st.as_ref())
                                && let Some(expanded) =
                                    try_expand_same_is_true_for(sl, line, vocab, prev)
                            {
                                tail_statics.extend(expanded);
                                return true;
                            }
                            let mut rts =
                                TokenStream::new(line, sl, vocab, ParseStage::Replacement);
                            if let Ok(rp) = parse_replacement(&mut rts) {
                                tail_reps.push(rp);
                                return true;
                            }
                            if is_exert_static {
                                let mut sub = TokenStream::new(line, sl, vocab, ParseStage::Effect);
                                if sub.eat_phrase(&["when", "you", "do"])
                                    && sub.eat_comma()
                                    && let Ok(body) = parse_effect_sentence(&mut sub)
                                {
                                    tail_triggers.push(Ability::Triggered {
                                        trigger: TriggerSpec {
                                            events: vec![TriggerEvent::SubjectState {
                                                subject: SubjectRef::SelfObject,
                                                event: SubjectTriggerKind::Exerted,
                                            }],
                                            intervening_if: None,
                                            trigger_time_cond: None,
                                        },
                                        body,
                                    });
                                    return true;
                                }
                            }
                            if can_attach_effects {
                                let mut sub = TokenStream::new(line, sl, vocab, ParseStage::Effect);
                                if let Ok(effs) = parse_effect_sentence(&mut sub) {
                                    tail_effects.extend(effs);
                                    return true;
                                }
                            }
                            false
                        };
                        let mut tail_ok = true;
                        let mut cur_start = 0usize;
                        while cur_start < tail_toks.len() {
                            if (is_exert_static || can_attach_effects)
                                && is_when_you_do_prefix(&tail_toks[cur_start..])
                                && cur_start + 4 < tail_toks.len()
                            {
                                let start_byte = tail_toks[cur_start + 4].span.start;
                                let rest_str = line.get(start_byte..).unwrap_or("").trim();
                                match parse_effect_body_str(rest_str, vocab) {
                                    Ok(body) if !body.is_empty() => {
                                        if is_exert_static {
                                            tail_triggers.push(Ability::Triggered {
                                                trigger: TriggerSpec {
                                                    events: vec![TriggerEvent::SubjectState {
                                                        subject: SubjectRef::SelfObject,
                                                        event: SubjectTriggerKind::Exerted,
                                                    }],
                                                    intervening_if: None,
                                                    trigger_time_cond: None,
                                                },
                                                body,
                                            });
                                        } else {
                                            tail_effects.push(Effect::ReflexiveTrigger(body));
                                        }
                                        break;
                                    }
                                    _ => {
                                        tail_ok = false;
                                        break;
                                    }
                                }
                            }
                            if let Some(rel_dot) = tail_toks[cur_start..]
                                .iter()
                                .position(|tok| matches!(tok.kind, TokenKind::Period))
                            {
                                let idx = cur_start + rel_dot;
                                if idx > cur_start && !parse_tail_slice(&tail_toks[cur_start..idx])
                                {
                                    tail_ok = false;
                                    break;
                                }
                                cur_start = idx + 1;
                            } else {
                                tail_ok = parse_tail_slice(&tail_toks[cur_start..]);
                                break;
                            }
                        }
                        if tail_ok {
                            if let Some(mut rep) = head_rep {
                                if !tail_effects.is_empty()
                                    && let Replacement::EventInstead { instead, .. }
                                    | Replacement::AsEnters(instead) = &mut rep
                                {
                                    instead.extend(tail_effects);
                                }
                                out.replacements.push(rep);
                            } else if let Some(st) = head_st {
                                out.statics.push(st);
                            }
                            out.statics.extend(tail_statics);
                            out.replacements.extend(tail_reps);
                            out.abilities.extend(tail_triggers);
                            i += 1;
                            continue;
                        }
                    }
                }
                let mut err_ts = TokenStream::new(line, &toks, vocab, ParseStage::Static);
                if let Err(e) = parse_static_ability(&mut err_ts) {
                    out.errors.push(e);
                }
            }
            Err(e) => out.errors.push(e),
        }
        i += 1;
    }

    if let Some(lvl) = current_class_level {
        for rep in &mut out.replacements[class_level_rep_start..] {
            let inner = std::mem::replace(rep, Replacement::EntersTapped { unless: None });
            *rep = Replacement::ClassLevelGated {
                level: lvl,
                inner: Box::new(inner),
            };
        }
    }

    if let Some((expr, raw_line)) = pending_spell_bind_x {
        if out.spell_effects.is_empty() {
            out.errors.push(make_parse_error(
                raw_line.len(),
                ParseStage::Effect,
                "dangling `X is` line with no spell effects",
                &raw_line,
            ));
        } else {
            let body = std::mem::take(&mut out.spell_effects);
            out.spell_effects.push(Effect::BindVariable {
                var: VarName::X,
                expr,
                body,
            });
        }
    }

    if out.is_ok()
        && out.keywords.iter().any(|k| k.kind == KeywordKind::Cleave)
        && stripped_full.contains('[')
        && stripped_full.contains(']')
    {
        let unbracketed_text = strip_cleave_bracket_spans(&stripped_full);
        if !unbracketed_text.is_empty() {
            let cleave_has_x = out.keywords.iter().any(|k| {
                k.kind == KeywordKind::Cleave
                    && matches!(
                        &k.param,
                        Some(crate::v2::ir::KeywordParam::Cost(costs)) if cost_has_variable_x(costs)
                    )
            });
            let cleave_face = compile_face_v2_inner(
                FaceInput {
                    name: face.name,
                    type_line: face.type_line,
                    oracle_text: &unbracketed_text,
                },
                vocab,
                cleave_has_x,
            );
            if cleave_face.is_ok() && !cleave_face.spell_effects.is_empty() {
                out.cleave_unbracketed_effects = cleave_face.spell_effects;
            }
        }
    }

    out
}

/// Remove the `Cleave ...` keyword line and every `[...]` bracketed span so the
/// cleaved version of a spell can be compiled cleanly into lossless IR.
fn strip_cleave_bracket_spans(text: &str) -> String {
    let mut out_lines = Vec::new();
    for raw_line in text.split('\n') {
        let stripped = strip_reminder(raw_line);
        let trimmed = stripped.trim();
        if trimmed.is_empty() {
            continue;
        }
        let low = trimmed.to_ascii_lowercase();
        if low == "cleave" || low.starts_with("cleave ") || low.starts_with("cleave\u{2014}") {
            continue;
        }
        let mut without_brackets = String::with_capacity(trimmed.len());
        let mut depth = 0usize;
        for ch in trimmed.chars() {
            match ch {
                '[' => depth += 1,
                ']' => depth = depth.saturating_sub(1),
                _ if depth == 0 => without_brackets.push(ch),
                _ => {}
            }
        }
        let mut normalized = String::with_capacity(without_brackets.len());
        let mut prev_space = false;
        for ch in without_brackets.chars() {
            if ch.is_ascii_whitespace() {
                if !normalized.is_empty() {
                    prev_space = true;
                }
                continue;
            }
            if matches!(ch, '.' | ',' | ';' | ':' | '!' | '?') {
                prev_space = false;
            } else if prev_space {
                normalized.push(' ');
                prev_space = false;
            }
            normalized.push(ch);
        }
        let cleaned = normalized.trim();
        if !cleaned.is_empty() {
            out_lines.push(cleaned.to_string());
        }
    }
    out_lines.join("\n")
}

fn cost_has_variable_x(costs: &[Cost]) -> bool {
    costs.iter().any(cost_atom_has_variable_x)
}

fn cost_atom_has_variable_x(cost: &Cost) -> bool {
    match cost {
        Cost::Mana(mc) | Cost::ScaledMana { base: mc, .. } | Cost::Waterbend(mc) => {
            mc.symbols.contains(&ManaSymbol::VariableX)
        }
        Cost::PayLife(v)
        | Cost::PayEnergy(v)
        | Cost::Mill(v)
        | Cost::CollectEvidence(v)
        | Cost::Blight(v)
        | Cost::Sacrifice { count: v, .. }
        | Cost::Discard { count: v, .. }
        | Cost::Exile { count: v, .. }
        | Cost::TapUntapped { count: v, .. }
        | Cost::UntapTapped { count: v, .. }
        | Cost::PutCounters { count: v, .. }
        | Cost::RemoveCounters {
            count: v,
            all: false,
            ..
        }
        | Cost::RevealFromHand { count: v, .. }
        | Cost::ExileTop { count: v, .. }
        | Cost::ExileTopMatching { count: v, .. }
        | Cost::BeholdCount { count: v, .. } => matches!(v, ValueExpr::Var(VarName::X)),
        Cost::Or(a, b) => cost_atom_has_variable_x(a) || cost_atom_has_variable_x(b),
        Cost::PayCostAnyNumberOfTimes(inner) | Cost::PayCostUpToTimes { cost: inner, .. } => {
            cost_atom_has_variable_x(inner)
        }
        _ => false,
    }
}

fn is_still_land_or_type_static(
    sl: &[crate::v2::lexer::Token<'_>],
    source: &str,
    vocab: &Vocabulary,
) -> bool {
    let mut ts = TokenStream::new(source, sl, vocab, ParseStage::Static);
    if !ts.eat_any_word(&["it's", "they're"]) || !ts.eat_word("still") {
        return false;
    }
    let _ = ts.eat_any_word(&["a", "an"]);
    let mut matched = false;
    while let Some(w) = ts.peek_word() {
        let low = w.to_ascii_lowercase();
        if crate::vocab::lookup_card_type(&low).is_some()
            || crate::vocab::lookup_supertype(&low).is_some()
            || vocab.lookup_subtype(&low).is_some()
        {
            ts.next_word();
            matched = true;
            let _ = ts.eat_comma();
            let _ = ts.eat_word("and");
            let _ = ts.eat_any_word(&["a", "an"]);
        } else {
            break;
        }
    }
    matched && ts.is_eof()
}

fn replace_static_subject(st: &StaticAbility, new_subj: SubjectRef) -> Option<StaticAbility> {
    match st {
        StaticAbility::SetCardTypes {
            card_types,
            keep_existing,
            ..
        } => Some(StaticAbility::SetCardTypes {
            subject: new_subj,
            card_types: *card_types,
            keep_existing: *keep_existing,
        }),
        StaticAbility::SetSubtypes {
            subtypes,
            keep_existing,
            ..
        } => Some(StaticAbility::SetSubtypes {
            subject: new_subj,
            subtypes: subtypes.clone(),
            keep_existing: *keep_existing,
        }),
        StaticAbility::ContinuousModifyPT {
            power,
            toughness,
            grant_keywords,
            scale,
            condition,
            ..
        } => Some(StaticAbility::ContinuousModifyPT {
            subject: new_subj,
            power: *power,
            toughness: *toughness,
            grant_keywords: grant_keywords.clone(),
            scale: scale.clone(),
            condition: condition.clone(),
        }),
        StaticAbility::GrantKeywords {
            keywords,
            condition,
            ..
        } => Some(StaticAbility::GrantKeywords {
            subject: new_subj,
            keywords: keywords.clone(),
            condition: condition.clone(),
        }),
        StaticAbility::GrantAbility {
            ability, condition, ..
        } => Some(StaticAbility::GrantAbility {
            subject: new_subj,
            ability: ability.clone(),
            condition: condition.clone(),
        }),
        StaticAbility::SubjectRule {
            rule, condition, ..
        } => Some(StaticAbility::SubjectRule {
            subject: new_subj,
            rule: rule.clone(),
            condition: condition.clone(),
        }),
        StaticAbility::RuleRestriction {
            subject: Some(_),
            rule,
            condition,
        } => Some(StaticAbility::RuleRestriction {
            subject: Some(new_subj),
            rule: rule.clone(),
            condition: condition.clone(),
        }),
        StaticAbility::Conditional { condition, inner } => Some(StaticAbility::Conditional {
            condition: condition.clone(),
            inner: Box::new(replace_static_subject(inner, new_subj)?),
        }),
        StaticAbility::Compound(parts) => {
            let mut out = Vec::with_capacity(parts.len());
            for p in parts {
                out.push(replace_static_subject(p, new_subj.clone())?);
            }
            Some(StaticAbility::Compound(out))
        }
        _ => None,
    }
}

fn try_expand_same_is_true_for(
    sl: &[crate::v2::lexer::Token<'_>],
    source: &str,
    vocab: &Vocabulary,
    prev: &StaticAbility,
) -> Option<Vec<StaticAbility>> {
    let mut ts = TokenStream::new(source, sl, vocab, ParseStage::Static);
    if !ts.eat_phrase(&["the", "same", "is", "true", "for"]) {
        return None;
    }
    // 1. Keyword list (`The same is true for first strike, trample, and protection from any color.`)
    {
        let kcp = ts.checkpoint();
        if let Ok((kws, _)) = try_parse(&mut ts, parse_keyword_list)
            && !kws.is_empty()
            && ts.is_eof()
            && let StaticAbility::GrantKeywords {
                subject, condition, ..
            } = prev
        {
            return Some(vec![StaticAbility::GrantKeywords {
                subject: subject.clone(),
                keywords: kws,
                condition: condition.clone(),
            }]);
        }
        ts.restore(kcp);
    }
    // 2. One or more subjects (`The same is true for permanent spells you control and nonland permanent cards you own...`)
    let mut subjects = Vec::new();
    while let Ok(subj) = try_parse(&mut ts, parse_subject_ref) {
        subjects.push(subj);
        let ccp = ts.checkpoint();
        let had_comma = ts.eat_comma();
        let had_and = ts.eat_word("and");
        if !had_comma && !had_and {
            ts.restore(ccp);
            break;
        }
    }
    if subjects.is_empty() || !ts.is_eof() {
        return None;
    }
    let mut expanded = Vec::with_capacity(subjects.len());
    for subj in subjects {
        expanded.push(replace_static_subject(prev, subj)?);
    }
    Some(expanded)
}

fn mark_static_keep_existing(st: &mut StaticAbility) {
    match st {
        StaticAbility::SetSubtypes { keep_existing, .. }
        | StaticAbility::SetCardTypes { keep_existing, .. } => *keep_existing = true,
        StaticAbility::Conditional { inner, .. } | StaticAbility::BindVariable { inner, .. } => {
            mark_static_keep_existing(inner);
        }
        StaticAbility::Compound(parts) => {
            for p in parts {
                mark_static_keep_existing(p);
            }
        }
        _ => {}
    }
}

enum ExtraModalEffects {
    Raw(String),
    LeadingRaw(String),
    Parsed(Vec<Effect>),
}

struct ModalHeaderInfo {
    chooser: PlayerRef,
    count: ChoiceCount,
    optional: bool,
    secret: bool,
    extra_effects: Option<ExtraModalEffects>,
    bind_x: Option<ValueExpr>,
    conditional_alt: Option<(ConditionExpr, PlayerRef, ChoiceCount)>,
    conditional_upgrade: Option<(u8, u8, Option<PlayerRef>, bool, ConditionExpr)>,
}

const MODAL_CHOOSER_PREFIXES: &[(&str, PlayerRef, bool, bool)] = &[
    (
        "an opponent of your choice chooses ",
        PlayerRef::AnyOpponent,
        false,
        false,
    ),
    (
        "an opponent of your choice may choose ",
        PlayerRef::AnyOpponent,
        true,
        false,
    ),
    ("an opponent chooses ", PlayerRef::AnyOpponent, false, false),
    (
        "an opponent may choose ",
        PlayerRef::AnyOpponent,
        true,
        false,
    ),
    (
        "target opponent chooses ",
        PlayerRef::TargetOpponent,
        false,
        false,
    ),
    (
        "target opponent may choose ",
        PlayerRef::TargetOpponent,
        true,
        false,
    ),
    (
        "target player chooses ",
        PlayerRef::TargetPlayer,
        false,
        false,
    ),
    (
        "target player may choose ",
        PlayerRef::TargetPlayer,
        true,
        false,
    ),
    (
        "the defending player chooses ",
        PlayerRef::DefendingPlayer,
        false,
        false,
    ),
    (
        "defending player chooses ",
        PlayerRef::DefendingPlayer,
        false,
        false,
    ),
    (
        "defending player may choose ",
        PlayerRef::DefendingPlayer,
        true,
        false,
    ),
    (
        "each player secretly chooses ",
        PlayerRef::EachPlayer,
        false,
        true,
    ),
    ("each player chooses ", PlayerRef::EachPlayer, false, false),
    (
        "each player may choose ",
        PlayerRef::EachPlayer,
        true,
        false,
    ),
    (
        "each other player chooses ",
        PlayerRef::EachOtherPlayer,
        false,
        false,
    ),
    (
        "each opponent secretly chooses ",
        PlayerRef::EachOpponent,
        false,
        true,
    ),
    (
        "each opponent chooses ",
        PlayerRef::EachOpponent,
        false,
        false,
    ),
    (
        "each opponent may choose ",
        PlayerRef::EachOpponent,
        true,
        false,
    ),
    ("that player chooses ", PlayerRef::ThatPlayer, false, false),
    (
        "that player may choose ",
        PlayerRef::ThatPlayer,
        true,
        false,
    ),
    (
        "that opponent chooses ",
        PlayerRef::ThatPlayer,
        false,
        false,
    ),
    (
        "the chosen player chooses ",
        PlayerRef::ChosenPlayer,
        false,
        false,
    ),
    (
        "the chosen player may choose ",
        PlayerRef::ChosenPlayer,
        true,
        false,
    ),
    ("a player chooses ", PlayerRef::AnyPlayer, false, false),
    (
        "the active player chooses ",
        PlayerRef::ActivePlayer,
        false,
        false,
    ),
    (
        "active player chooses ",
        PlayerRef::ActivePlayer,
        false,
        false,
    ),
    (
        "attacking player chooses ",
        PlayerRef::AttackingPlayer,
        false,
        false,
    ),
    (
        "its controller chooses ",
        PlayerRef::ItsController,
        false,
        false,
    ),
    (
        "that creature's controller chooses ",
        PlayerRef::ThatObjectController,
        false,
        false,
    ),
    (
        "that permanent's controller chooses ",
        PlayerRef::ThatObjectController,
        false,
        false,
    ),
    (
        "that spell's controller chooses ",
        PlayerRef::ThatSpellController,
        false,
        false,
    ),
    ("secretly choose ", PlayerRef::You, false, true),
    ("you may choose ", PlayerRef::You, true, false),
    ("choose ", PlayerRef::You, false, false),
];

const MODAL_COUNT_TABLE: &[(&str, ChoiceCount)] = &[
    ("one", ChoiceCount::Exact(1)),
    ("two", ChoiceCount::Exact(2)),
    ("three", ChoiceCount::Exact(3)),
    ("four", ChoiceCount::Exact(4)),
    ("five", ChoiceCount::Exact(5)),
    ("one at random", ChoiceCount::RandomOne),
    ("two at random", ChoiceCount::Random(2)),
    ("three at random", ChoiceCount::Random(3)),
    ("four at random", ChoiceCount::Random(4)),
    ("five at random", ChoiceCount::Random(5)),
    ("one or both", ChoiceCount::OneOrBoth),
    ("one or more", ChoiceCount::OneOrMore),
    ("up to one", ChoiceCount::UpTo(1)),
    ("up to two", ChoiceCount::UpTo(2)),
    ("up to three", ChoiceCount::UpTo(3)),
    ("up to four", ChoiceCount::UpTo(4)),
    ("up to five", ChoiceCount::UpTo(5)),
    ("up to x", ChoiceCount::UpToX),
    ("up to that many", ChoiceCount::UpToThatMany),
    ("x", ChoiceCount::VariableX),
    ("that many", ChoiceCount::VariableX),
    ("any number", ChoiceCount::AnyNumber),
    (
        "one that hasn't been chosen",
        ChoiceCount::UniqueOneNotChosen,
    ),
    (
        "one that hasn't been chosen this turn",
        ChoiceCount::UniqueOnePerTurn,
    ),
];

fn parse_simple_modal_core(clause_low: &str) -> Option<(PlayerRef, bool, bool, ChoiceCount)> {
    let (chooser, optional, secret, prefix_len) =
        MODAL_CHOOSER_PREFIXES
            .iter()
            .find_map(|&(pfx, p, opt, sec)| {
                clause_low
                    .starts_with(pfx)
                    .then_some((p, opt, sec, pfx.len()))
            })?;
    let core = clause_low[prefix_len..].trim();
    let c = MODAL_COUNT_TABLE
        .iter()
        .find_map(|(k, c)| (*k == core).then_some(*c))?;
    Some((chooser, optional, secret, c))
}

fn parse_modal_value_expr(raw: &str, vocab: &Vocabulary) -> Option<ValueExpr> {
    let trimmed = raw.trim().trim_end_matches('.').trim();
    let toks = tokenize(trimmed).ok()?;
    let mut ts = TokenStream::new(trimmed, &toks, vocab, ParseStage::Effect);
    let val = crate::v2::value::parse_value_expr(&mut ts).ok()?;
    ts.is_eof().then_some(val)
}

fn parse_modal_condition(raw: &str, vocab: &Vocabulary) -> Option<ConditionExpr> {
    let trimmed = raw.trim().trim_end_matches('.').trim();
    let toks = tokenize(trimmed).ok()?;
    let mut ts = TokenStream::new(trimmed, &toks, vocab, ParseStage::Effect);
    let cond = crate::v2::condition::parse_condition(&mut ts).ok()?;
    let cp = ts.checkpoint();
    if !(ts.eat_phrase(&["as", "you", "cast"])
        && (ts.eat_tilde() || ts.eat_phrase(&["this", "spell"])))
    {
        ts.restore(cp);
    }
    ts.is_eof().then_some(cond)
}

fn parse_standalone_x_is_expr(raw: &str, vocab: &Vocabulary) -> Option<ValueExpr> {
    let trimmed = raw.trim().trim_end_matches('.').trim();
    let toks = tokenize(trimmed).ok()?;
    let mut ts = TokenStream::new(trimmed, &toks, vocab, ParseStage::Effect);
    if !ts.eat_phrase(&["x", "is"]) {
        return None;
    }
    let _ = ts.eat_phrase(&["equal", "to"]);
    let expr = crate::v2::value::parse_value_expr(&mut ts).ok()?;
    ts.is_eof().then_some(expr)
}

fn parse_modal_header(
    line: &str,
    allow_no_dash: bool,
    vocab: &Vocabulary,
) -> Option<ModalHeaderInfo> {
    let trimmed = line.trim();
    let head = if let Some(h) = trimmed.strip_suffix(EM_DASH) {
        h.trim()
    } else if let Some(h) = trimmed.strip_suffix(':') {
        h.trim()
    } else if allow_no_dash {
        trimmed.trim_end_matches('.').trim()
    } else {
        return None;
    };
    let head_low = head.to_ascii_lowercase();
    // Multi-sentence modal headers:
    // - `Choose three. You may choose the same mode more than once.`
    // - `Choose up to four. You may choose the same mode more than once.`
    // - `Choose one. If you control a commander as you cast ~, you may choose both instead.`
    // - `Choose one. If <cond>, [you may] choose both instead.`
    // - `Choose one at random. If <cond>, you choose one instead.`
    // - `Choose one. X is <val>.`
    // - `Choose one that hasn't been chosen this turn. Create a creature token with those characteristics.`
    if let Some((first_sent, second_sent)) = head.split_once('.') {
        let first_trimmed = first_sent.trim();
        let first_low = first_trimmed.to_ascii_lowercase();
        let second_trimmed = second_sent.trim().trim_end_matches('.').trim();
        let second_low = second_trimmed.to_ascii_lowercase();
        if second_low == "you may choose the same mode more than once" {
            let (base_low, bind_x) = if let Some(w_idx) = first_low.find(", where x is ") {
                let val_str = first_trimmed[w_idx + ", where x is ".len()..].trim();
                let val = parse_modal_value_expr(val_str, vocab)?;
                (first_low[..w_idx].trim().to_string(), Some(val))
            } else {
                (first_low.clone(), None)
            };
            if let Some((chooser, optional, secret, raw_count)) = parse_simple_modal_core(&base_low)
            {
                let count = match raw_count {
                    ChoiceCount::Exact(n) if n >= 2 => Some(ChoiceCount::Repeatable(n)),
                    ChoiceCount::UpTo(n) if n >= 2 => Some(ChoiceCount::RepeatableUpTo(n)),
                    ChoiceCount::VariableX => Some(ChoiceCount::RepeatableX),
                    ChoiceCount::UpToX => Some(ChoiceCount::RepeatableUpToX),
                    _ => None,
                };
                if let Some(count) = count {
                    return Some(ModalHeaderInfo {
                        chooser,
                        count,
                        optional,
                        secret,
                        extra_effects: None,
                        bind_x,
                        conditional_alt: None,
                        conditional_upgrade: None,
                    });
                }
            }
            return None;
        }
        if second_low == "each mode must target a different player" {
            if let Some((chooser, optional, secret, raw_count)) =
                parse_simple_modal_core(&first_low)
            {
                let diff_count = match raw_count {
                    ChoiceCount::Exact(n) => Some(ChoiceCount::EachModeDifferentPlayer {
                        min: n,
                        max: Some(n),
                        up_to: false,
                    }),
                    ChoiceCount::UpTo(n) => Some(ChoiceCount::EachModeDifferentPlayer {
                        min: 0,
                        max: Some(n),
                        up_to: true,
                    }),
                    ChoiceCount::OneOrMore => Some(ChoiceCount::EachModeDifferentPlayer {
                        min: 1,
                        max: None,
                        up_to: false,
                    }),
                    ChoiceCount::OneOrBoth => Some(ChoiceCount::EachModeDifferentPlayer {
                        min: 1,
                        max: Some(2),
                        up_to: false,
                    }),
                    _ => None,
                };
                if let Some(count) = diff_count {
                    return Some(ModalHeaderInfo {
                        chooser,
                        count,
                        optional,
                        secret,
                        extra_effects: None,
                        bind_x: None,
                        conditional_alt: None,
                        conditional_upgrade: None,
                    });
                }
            }
            return None;
        }
        if first_low == "choose one"
            && (second_low
                == "if you control a commander as you cast ~, you may choose both instead"
                || second_low
                    == "if you control a commander as you cast this spell, you may choose both instead")
        {
            return Some(ModalHeaderInfo {
                chooser: PlayerRef::You,
                count: ChoiceCount::OneOrBothWithCommander,
                optional: false,
                secret: false,
                extra_effects: None,
                bind_x: None,
                conditional_alt: None,
                conditional_upgrade: None,
            });
        }
        if second_low.starts_with("activate only") {
            let (chooser, optional, secret, count) = parse_simple_modal_core(&first_low)?;
            return Some(ModalHeaderInfo {
                chooser,
                count,
                optional,
                secret,
                extra_effects: Some(ExtraModalEffects::Raw(second_sent.trim().to_string())),
                bind_x: None,
                conditional_alt: None,
                conditional_upgrade: None,
            });
        }
        // `Choose one. <leading effect>, then —` (`Common Black Removal`)
        if let Some(prefix_len) = second_low.strip_suffix(", then").map(str::len)
            && prefix_len > 0
            && let Some((chooser, optional, secret, count)) = parse_simple_modal_core(&first_low)
        {
            return Some(ModalHeaderInfo {
                chooser,
                count,
                optional,
                secret,
                extra_effects: Some(ExtraModalEffects::LeadingRaw(
                    second_trimmed[..prefix_len].trim().to_string(),
                )),
                bind_x: None,
                conditional_alt: None,
                conditional_upgrade: None,
            });
        }
        if second_low.starts_with("x is ")
            && let Some((chooser, optional, secret, count)) = parse_simple_modal_core(&first_low)
            && let Some(val) = parse_modal_value_expr(&second_trimmed[5..], vocab)
        {
            return Some(ModalHeaderInfo {
                chooser,
                count,
                optional,
                secret,
                extra_effects: None,
                bind_x: Some(val),
                conditional_alt: None,
                conditional_upgrade: None,
            });
        }
        if second_low.starts_with("if ")
            && let Some((chooser, optional, secret, count)) = parse_simple_modal_core(&first_low)
        {
            if let ChoiceCount::Exact(base) = count {
                let upgrade_spec = second_low
                    .strip_suffix(", you may choose two instead")
                    .map(|s| (s.len(), 2u8, Some(PlayerRef::You), true))
                    .or_else(|| {
                        second_low
                            .strip_suffix(", you choose two instead")
                            .map(|s| (s.len(), 2u8, Some(PlayerRef::You), false))
                    })
                    .or_else(|| {
                        second_low
                            .strip_suffix(", choose two instead")
                            .map(|s| (s.len(), 2u8, None, false))
                    })
                    .or_else(|| {
                        second_low
                            .strip_suffix(", you may choose three instead")
                            .map(|s| (s.len(), 3u8, Some(PlayerRef::You), true))
                    })
                    .or_else(|| {
                        second_low
                            .strip_suffix(", you choose three instead")
                            .map(|s| (s.len(), 3u8, Some(PlayerRef::You), false))
                    })
                    .or_else(|| {
                        second_low
                            .strip_suffix(", choose three instead")
                            .map(|s| (s.len(), 3u8, None, false))
                    });
                if let Some((cond_end, upgraded, alt_chooser, alt_optional)) = upgrade_spec
                    && cond_end > 3
                    && let Some(cond) = parse_modal_condition(&second_trimmed[3..cond_end], vocab)
                {
                    return Some(ModalHeaderInfo {
                        chooser,
                        count,
                        optional,
                        secret,
                        extra_effects: None,
                        bind_x: None,
                        conditional_alt: None,
                        conditional_upgrade: Some((
                            base,
                            upgraded,
                            alt_chooser,
                            alt_optional,
                            cond,
                        )),
                    });
                }
            }
            let alt_spec = if let Some(cond_low_end) =
                second_low.strip_suffix(", you may choose both instead")
            {
                Some((cond_low_end.len(), PlayerRef::You, ChoiceCount::OneOrBoth))
            } else if let Some(cond_low_end) = second_low.strip_suffix(", choose both instead") {
                Some((cond_low_end.len(), chooser, ChoiceCount::Exact(2)))
            } else {
                second_low
                    .strip_suffix(", you choose one instead")
                    .or_else(|| second_low.strip_suffix(", choose one instead"))
                    .map(|cond_low_end| (cond_low_end.len(), PlayerRef::You, ChoiceCount::Exact(1)))
            };
            if let Some((cond_end, alt_chooser, alt_count)) = alt_spec
                && cond_end > 3
                && let Some(cond) = parse_modal_condition(&second_trimmed[3..cond_end], vocab)
            {
                return Some(ModalHeaderInfo {
                    chooser,
                    count,
                    optional,
                    secret,
                    extra_effects: None,
                    bind_x: None,
                    conditional_alt: Some((cond, alt_chooser, alt_count)),
                    conditional_upgrade: None,
                });
            }
        }
        if allow_no_dash
            && let Some((chooser, optional, secret, count)) = parse_simple_modal_core(&first_low)
        {
            if second_low == "create a creature token with those characteristics" {
                return Some(ModalHeaderInfo {
                    chooser,
                    count,
                    optional,
                    secret,
                    extra_effects: None,
                    bind_x: None,
                    conditional_alt: None,
                    conditional_upgrade: None,
                });
            }
            if !second_trimmed.is_empty()
                && let Ok(effs) = parse_effect_body_str(second_trimmed, vocab)
            {
                return Some(ModalHeaderInfo {
                    chooser,
                    count,
                    optional,
                    secret,
                    extra_effects: Some(ExtraModalEffects::Parsed(effs)),
                    bind_x: None,
                    conditional_alt: None,
                    conditional_upgrade: None,
                });
            }
        }
        return None;
    }
    let first_low = head_low;
    let (chooser, optional, secret, prefix_len) =
        MODAL_CHOOSER_PREFIXES
            .iter()
            .find_map(|&(pfx, p, opt, sec)| {
                first_low
                    .starts_with(pfx)
                    .then_some((p, opt, sec, pfx.len()))
            })?;
    let rest_raw = head[prefix_len..].trim();
    let rest_low = rest_raw.to_ascii_lowercase();
    if let Some(where_idx) = rest_low.find(", where x is ") {
        let core = rest_low[..where_idx].trim();
        let val_str = rest_raw[where_idx + ", where x is ".len()..].trim();
        let count = MODAL_COUNT_TABLE
            .iter()
            .find_map(|(k, c)| (*k == core).then_some(*c))?;
        let val = parse_modal_value_expr(val_str, vocab)?;
        return Some(ModalHeaderInfo {
            chooser,
            count,
            optional,
            secret,
            extra_effects: None,
            bind_x: Some(val),
            conditional_alt: None,
            conditional_upgrade: None,
        });
    }
    let (core, extra_effects) = if let Some(and_idx) = rest_low.find(" and ") {
        let after = rest_raw[and_idx + 5..].trim();
        let extra = (!after.is_empty()).then(|| ExtraModalEffects::Raw(after.to_string()));
        (rest_low[..and_idx].trim(), extra)
    } else {
        (rest_low.as_str(), None)
    };
    let count = MODAL_COUNT_TABLE
        .iter()
        .find_map(|(k, c)| (*k == core).then_some(*c))?;
    Some(ModalHeaderInfo {
        chooser,
        count,
        optional,
        secret,
        extra_effects,
        bind_x: None,
        conditional_alt: None,
        conditional_upgrade: None,
    })
}

enum ReflexiveModalHeader {
    WhenYouDo,
    WhenCounterRemovedThisWay,
    DelayedEvent(TriggerSpec),
}

fn split_reflexive_modal<'a>(
    rest: &'a str,
    vocab: &Vocabulary,
) -> Option<(&'a str, ReflexiveModalHeader, ModalHeaderInfo)> {
    let low = rest.to_ascii_lowercase();
    let dot_idx = low.rfind(". when ")?;
    let pre_str = rest[..dot_idx].trim();
    if pre_str.is_empty() {
        return None;
    }
    let reflex_str = rest[dot_idx + 2..].trim();
    for (idx, _) in reflex_str.rmatch_indices(", ") {
        let header_part = reflex_str[..idx].trim();
        let modal_part = reflex_str[idx + 2..].trim();
        let Some(hdr) = parse_modal_header(modal_part, true, vocab) else {
            continue;
        };
        if header_part.eq_ignore_ascii_case("when you do")
            || header_part.eq_ignore_ascii_case("when they do")
            || header_part.eq_ignore_ascii_case("when that player does")
        {
            return Some((pre_str, ReflexiveModalHeader::WhenYouDo, hdr));
        }
        if header_part.eq_ignore_ascii_case("when you remove a counter this way")
            || header_part.eq_ignore_ascii_case("when they remove a counter this way")
        {
            return Some((
                pre_str,
                ReflexiveModalHeader::WhenCounterRemovedThisWay,
                hdr,
            ));
        }
        if let Ok(htoks) = tokenize(header_part) {
            let mut hts = TokenStream::new(header_part, &htoks, vocab, ParseStage::Trigger);
            if let Ok(trig) = parse_trigger_header(&mut hts)
                && hts.is_eof()
            {
                return Some((pre_str, ReflexiveModalHeader::DelayedEvent(trig), hdr));
            }
        }
    }
    None
}

fn try_compile_extended_modal_body(
    rest: &str,
    lines: &[String],
    i: &mut usize,
    vocab: &Vocabulary,
    errors: &mut Vec<ParseError>,
) -> Option<Vec<Effect>> {
    // 1. Conditional modal (`if <cond>, <modal>`)
    if rest.len() > 3 && rest[..3].eq_ignore_ascii_case("if ") {
        let after_if = rest[3..].trim();
        for (idx, _) in after_if.rmatch_indices(", ") {
            let cond_str = after_if[..idx].trim();
            let modal_str = after_if[idx + 2..].trim();
            let Some(hdr) = parse_modal_header(modal_str, true, vocab) else {
                continue;
            };
            if let Ok(ctoks) = tokenize(cond_str) {
                let mut cts = TokenStream::new(cond_str, &ctoks, vocab, ParseStage::Effect);
                if let Ok(cond) = crate::v2::condition::parse_condition(&mut cts)
                    && cts.is_eof()
                {
                    *i += 1;
                    let modes = collect_modal_modes(lines, i, vocab, errors);
                    if modes.is_empty() {
                        return Some(Vec::new());
                    }
                    let modal_body = build_modal_effects(hdr, modes, vocab, errors);
                    return Some(vec![Effect::BranchCondition {
                        condition: cond,
                        then_body: modal_body,
                        else_body: Vec::new(),
                    }]);
                }
            }
        }
    }

    // 2. For-each modal (`For each <domain>, <modal>`)
    if rest.len() > 9 && rest[..9].eq_ignore_ascii_case("for each ") {
        for (idx, _) in rest.rmatch_indices(", ") {
            let prefix_str = rest[..idx].trim();
            let modal_str = rest[idx + 2..].trim();
            let Some(hdr) = parse_modal_header(modal_str, true, vocab) else {
                continue;
            };
            if let Some(domain) = crate::v2::clause::parse_for_each_prefix_str(prefix_str, vocab) {
                *i += 1;
                let modes = collect_modal_modes(lines, i, vocab, errors);
                if modes.is_empty() {
                    return Some(Vec::new());
                }
                let modal_body = build_modal_effects(hdr, modes, vocab, errors);
                if modal_body.is_empty() {
                    return Some(Vec::new());
                }
                return Some(vec![Effect::ForEach {
                    over: domain,
                    body: modal_body,
                }]);
            }
        }
    }

    // 3. Reflexive modal (`<eff>. When you do / When they do / When <event>, <modal>`)
    if let Some((pre_str, reflex_hdr, hdr)) = split_reflexive_modal(rest, vocab) {
        *i += 1;
        let modes = collect_modal_modes(lines, i, vocab, errors);
        let pre_res = parse_effect_body_str(pre_str, vocab)
            .or_else(|errs| try_parse_optional_pay_up_to_times(pre_str, vocab).ok_or(errs));
        match pre_res {
            Ok(mut body) if !modes.is_empty() => {
                let reflex_body = build_modal_effects(hdr, modes, vocab, errors);
                match reflex_hdr {
                    ReflexiveModalHeader::WhenYouDo => {
                        body.push(Effect::ReflexiveTrigger(reflex_body));
                    }
                    ReflexiveModalHeader::WhenCounterRemovedThisWay => {
                        body.push(Effect::DelayedTrigger {
                            trigger: DelayedTriggerKind::WhenCounterRemovedThisWay { source: None },
                            body: reflex_body,
                        });
                    }
                    ReflexiveModalHeader::DelayedEvent(delayed_trig) => {
                        body.push(Effect::DelayedTrigger {
                            trigger: DelayedTriggerKind::Event(delayed_trig),
                            body: reflex_body,
                        });
                    }
                }
                return Some(body);
            }
            Ok(_) => return Some(Vec::new()),
            Err(errs) => {
                errors.extend(errs);
                return Some(Vec::new());
            }
        }
    }

    // 4. Leading effect sentence(s) followed by modal (`<eff>. <modal>` or `<eff>. If <cond>, <modal>`)
    for (dot_idx, _) in rest.rmatch_indices(". ") {
        let pre_str = rest[..dot_idx].trim();
        let modal_str = rest[dot_idx + 2..].trim();
        if pre_str.is_empty() {
            continue;
        }
        if let Some(hdr) = parse_modal_header(modal_str, true, vocab)
            && let Ok(mut body) = parse_effect_body_str(pre_str, vocab)
        {
            *i += 1;
            let modes = collect_modal_modes(lines, i, vocab, errors);
            if modes.is_empty() {
                return Some(Vec::new());
            }
            body.extend(build_modal_effects(hdr, modes, vocab, errors));
            return Some(body);
        }
    }

    // 5. Leading effect followed by `, then <modal>`
    let rest_low = rest.to_ascii_lowercase();
    for (idx, _) in rest_low.rmatch_indices(", then ") {
        let pre_str = rest[..idx].trim();
        let modal_str = rest[idx + ", then ".len()..].trim();
        if pre_str.is_empty() {
            continue;
        }
        if let Some(hdr) = parse_modal_header(modal_str, true, vocab)
            && let Ok(mut body) = parse_effect_body_str(pre_str, vocab)
        {
            *i += 1;
            let modes = collect_modal_modes(lines, i, vocab, errors);
            if modes.is_empty() {
                return Some(Vec::new());
            }
            body.extend(build_modal_effects(hdr, modes, vocab, errors));
            return Some(body);
        }
    }

    None
}

fn try_compile_triggered_modal(
    line: &str,
    lines: &[String],
    i: &mut usize,
    next_is_bullet: bool,
    vocab: &Vocabulary,
    out: &mut CompiledFaceV2,
) -> bool {
    let Ok(toks) = tokenize(line) else {
        return false;
    };
    let mut ts = TokenStream::new(line, &toks, vocab, ParseStage::Trigger);
    let Ok(trigger) = parse_trigger_header(&mut ts) else {
        return false;
    };
    if !ts.eat_comma() {
        return false;
    }
    let rest = ts
        .peek()
        .map_or("", |t| line.get(t.span.start..).unwrap_or(""))
        .trim();

    if let Some(hdr) = parse_modal_header(rest, next_is_bullet, vocab) {
        let saved_i = *i;
        *i += 1;
        let start_i = *i;
        let modes = if next_is_bullet {
            collect_modal_modes(lines, i, vocab, &mut out.errors)
        } else {
            collect_unbulleted_modal_modes(lines, i, vocab)
        };
        if modes.is_empty() {
            if !next_is_bullet {
                *i = saved_i;
                return false;
            }
            if *i == start_i {
                out.errors.push(make_parse_error(
                    line.len(),
                    ParseStage::Effect,
                    "modal trigger with zero modes",
                    line,
                ));
            }
        } else {
            let body = build_modal_effects(hdr, modes, vocab, &mut out.errors);
            out.abilities.push(Ability::Triggered { trigger, body });
        }
        return true;
    }

    if next_is_bullet {
        if let Some(body) = try_compile_extended_modal_body(rest, lines, i, vocab, &mut out.errors)
        {
            if !body.is_empty() {
                out.abilities.push(Ability::Triggered { trigger, body });
            }
            return true;
        }
    } else if let Some(body) =
        try_compile_unbulleted_extended_modal_body(rest, lines, i, vocab, &mut out.errors)
    {
        if !body.is_empty() {
            out.abilities.push(Ability::Triggered { trigger, body });
        }
        return true;
    }

    false
}

fn try_compile_unbulleted_extended_modal_body(
    rest: &str,
    lines: &[String],
    i: &mut usize,
    vocab: &Vocabulary,
    errors: &mut Vec<ParseError>,
) -> Option<Vec<Effect>> {
    for (dot_idx, _) in rest.rmatch_indices(". ") {
        let pre_str = rest[..dot_idx].trim();
        let modal_str = rest[dot_idx + 2..].trim();
        if pre_str.is_empty() {
            continue;
        }
        if let Some(hdr) = parse_modal_header(modal_str, false, vocab)
            && let Ok(mut body) = parse_effect_body_str(pre_str, vocab)
        {
            let saved_i = *i;
            *i += 1;
            let modes = collect_unbulleted_modal_modes(lines, i, vocab);
            if modes.is_empty() {
                *i = saved_i;
                return None;
            }
            body.extend(build_modal_effects(hdr, modes, vocab, errors));
            return Some(body);
        }
    }
    None
}

fn make_parse_error(
    end: usize,
    stage: ParseStage,
    message: impl Into<String>,
    text: &str,
) -> ParseError {
    ParseError {
        span: Span { start: 0, end },
        stage,
        message: message.into(),
        text: text.to_string(),
    }
}

fn parse_cost_str(cost_raw: &str, vocab: &Vocabulary) -> Result<Vec<Cost>, ParseError> {
    tokenize(cost_raw).and_then(|toks| {
        let mut ts = TokenStream::new(cost_raw, &toks, vocab, ParseStage::Cost);
        let c = parse_cost_list(&mut ts)?;
        ts.expect_eof()?;
        Ok(c)
    })
}

fn try_parse_flashback_cost_reduction(
    line: &str,
    toks: &[crate::v2::lexer::Token<'_>],
    vocab: &Vocabulary,
) -> Option<StaticAbility> {
    let mut ts = TokenStream::new(line, toks, vocab, ParseStage::Static);
    let is_self = ts.eat_tilde() || ts.eat_phrase(&["this", "spell"]);
    if !is_self || !ts.eat_word("costs") {
        return None;
    }
    let delta = ts.eat_mana_cost()?;
    let less = if ts.eat_phrase(&["less", "to", "cast"]) {
        true
    } else if ts.eat_phrase(&["more", "to", "cast"]) {
        false
    } else {
        return None;
    };
    if !ts.eat_word("this") || !ts.eat_word("way") {
        return None;
    }
    let scale = if ts.eat_comma() && ts.eat_phrase(&["where", "x", "is"]) {
        Some(crate::v2::value::parse_value_expr(&mut ts).ok()?)
    } else {
        None
    };
    let _ = ts.eat_period();
    if !ts.is_eof() {
        return None;
    }
    Some(StaticAbility::CostModifier {
        subject: ObjectFilter {
            any_spell: true,
            zones: vec![ZoneRef {
                zone: ZoneKind::Graveyard,
                owner: ZoneOwner::You,
            }],
            predicates: vec![FilterPredicate::NamedSelf],
            ..Default::default()
        },
        self_spell: true,
        delta,
        less,
        scale,
        min_mana: None,
        condition: None,
    })
}

fn try_parse_self_flash_extra_cost_static(
    line: &str,
    toks: &[crate::v2::lexer::Token<'_>],
    vocab: &Vocabulary,
) -> Option<StaticAbility> {
    let mut ts = TokenStream::new(line, toks, vocab, ParseStage::Static);
    if !ts.eat_phrase(&["you", "may", "cast"]) {
        return None;
    }
    if !(ts.eat_tilde() || ts.eat_phrase(&["this", "spell"])) {
        return None;
    }
    if !ts.eat_phrase(&["as", "though", "it", "had", "flash"]) {
        return None;
    }
    let extra_cost = if ts.eat_word("by") {
        let cost = parse_cost_atom(&mut ts).ok()?;
        if !ts.eat_phrase(&["in", "addition", "to", "paying", "its", "other", "costs"]) {
            return None;
        }
        cost
    } else if ts.eat_phrase(&["if", "you"]) {
        let cost = parse_cost_atom(&mut ts).ok()?;
        if !ts.eat_phrase(&["as", "an", "additional", "cost", "to", "cast"])
            || !(ts.eat_word("it") || ts.eat_tilde() || ts.eat_phrase(&["this", "spell"]))
        {
            return None;
        }
        cost
    } else {
        return None;
    };
    let _ = ts.eat_period();
    if !ts.is_eof() {
        return None;
    }
    Some(StaticAbility::ZoneCastPermission {
        player: PlayerRef::You,
        filter: Some(ObjectFilter {
            any_spell: true,
            ..Default::default()
        }),
        subject: Some(SubjectRef::SelfObject),
        zone: None,
        mode: CastPermissionMode::AsThoughFlash {
            extra_cost: Some(Box::new(extra_cost)),
        },
        condition: None,
    })
}

fn try_parse_reveal_opening_hand_static(
    line: &str,
    toks: &[crate::v2::lexer::Token<'_>],
    vocab: &Vocabulary,
) -> Option<StaticAbility> {
    let mut ts = TokenStream::new(line, toks, vocab, ParseStage::Static);
    if !ts.eat_phrase(&["you", "may", "reveal"])
        || !ts.eat_tilde()
        || !ts.eat_phrase(&["from", "your", "opening", "hand"])
    {
        return None;
    }
    let _ = ts.eat_period();
    if !ts.eat_phrase(&["if", "you", "do"]) || !ts.eat_comma() {
        return None;
    }
    let start_byte = ts.peek()?.span.start;
    let rest_str = line.get(start_byte..)?.trim();
    if is_trigger_line(rest_str)
        && let Ok(Ability::Triggered { trigger, body }) = parse_triggered_line(rest_str, vocab)
    {
        let delayed = match trigger.events.as_slice() {
            [TriggerEvent::StepBegins { step, owner }] if trigger.intervening_if.is_none() => {
                DelayedTriggerKind::Step {
                    step: *step,
                    owner: *owner,
                }
            }
            _ => DelayedTriggerKind::Event(trigger),
        };
        return Some(StaticAbility::RevealOpeningHand {
            effect: vec![Effect::DelayedTrigger {
                trigger: delayed,
                body,
            }],
        });
    }
    let effs = parse_effect_body_str(rest_str, vocab).ok()?;
    (!effs.is_empty()).then_some(StaticAbility::RevealOpeningHand { effect: effs })
}

fn try_parse_conditional_exert_static(
    line: &str,
    toks: &[crate::v2::lexer::Token<'_>],
    vocab: &Vocabulary,
) -> Option<StaticAbility> {
    let mut ts = TokenStream::new(line, toks, vocab, ParseStage::Static);
    if ts.eat_word("if")
        && ts.eat_tilde()
        && ts.eat_word("hasn't")
        && ts.eat_word("been")
        && ts.eat_word("exerted")
        && ts.eat_word("this")
        && ts.eat_word("turn")
        && ts.eat_comma()
        && ts.eat_word("you")
        && ts.eat_word("may")
        && ts.eat_word("exert")
        && (ts.eat_word("it") || ts.eat_tilde())
        && ts.eat_word("as")
        && ts.eat_word("it")
        && ts.eat_word("attacks")
        && ts.is_eof()
    {
        return Some(StaticAbility::Conditional {
            condition: ConditionExpr::Not(Box::new(ConditionExpr::Flag(
                ConditionFlag::FirstTimeEachTurn,
            ))),
            inner: Box::new(StaticAbility::GlobalFlag(StaticFlagKind::MayExertOnAttack)),
        });
    }
    None
}

fn is_when_you_do_prefix(toks: &[crate::v2::lexer::Token<'_>]) -> bool {
    if toks.len() < 4 {
        return false;
    }
    matches!(&toks[0].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("when"))
        && matches!(&toks[1].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("you") || w.eq_ignore_ascii_case("they"))
        && matches!(&toks[2].kind, TokenKind::Word(w) if w.eq_ignore_ascii_case("do"))
        && matches!(&toks[3].kind, TokenKind::Comma)
}

fn build_modal_choice_branch(
    chooser: PlayerRef,
    count: ChoiceCount,
    optional: bool,
    secret: bool,
    modes: Vec<ModalMode>,
) -> Vec<Effect> {
    let kind = ChoiceKind::Modal { count, modes };
    let prompt = if secret {
        Effect::SecretlyChoose {
            chooser,
            kind,
            reveal_immediately: false,
        }
    } else {
        Effect::PromptChoice { chooser, kind }
    };
    vec![if optional {
        Effect::Optional {
            actor: chooser,
            body: vec![prompt],
        }
    } else {
        prompt
    }]
}

fn try_distribute_extra_into_target_modes(modes: &mut [ModalMode], extra: &[Effect]) -> bool {
    if modes.is_empty() || extra.len() != 1 {
        return false;
    }
    let all_target_only = modes.iter().all(|m| {
        matches!(
            m.body.as_slice(),
            [Effect::PromptChoice {
                chooser: PlayerRef::You,
                kind: ChoiceKind::ChooseObject(SubjectRef::TargetObject { .. }),
            }]
        )
    });
    if !all_target_only {
        return false;
    }
    let is_modal_anaphora = |s: &SubjectRef| match s {
        SubjectRef::Anaphora(
            AnaphoraRef::ThoseCards
            | AnaphoraRef::ThosePermanents
            | AnaphoraRef::ThoseCreatures
            | AnaphoraRef::Them
            | AnaphoraRef::It,
        ) => true,
        SubjectRef::Group(flt) => {
            flt.any_types.is_empty()
                && flt.all_types.is_empty()
                && flt.forbidden_types.is_empty()
                && flt.subtypes.is_empty()
                && flt.predicates.is_empty()
                && (flt.any_card || flt.any_permanent)
        }
        _ => false,
    };
    let can_substitute = match &extra[0] {
        Effect::ZoneOp { subject, .. } => is_modal_anaphora(subject),
        Effect::MutateObject { subject, .. } => is_modal_anaphora(subject),
        Effect::DealDamage { target, .. } => is_modal_anaphora(target),
        _ => false,
    };
    if !can_substitute {
        return false;
    }
    for m in modes.iter_mut() {
        let Effect::PromptChoice {
            kind: ChoiceKind::ChooseObject(subj),
            ..
        } = &m.body[0]
        else {
            unreachable!();
        };
        let mut target_subj = subj.clone();
        let mut eff = extra[0].clone();
        match &mut eff {
            Effect::ZoneOp { subject, from, .. } => {
                if let SubjectRef::TargetObject { filter, .. } = &mut target_subj
                    && filter.zones.is_empty()
                {
                    if let SubjectRef::Group(extra_flt) = subject
                        && !extra_flt.zones.is_empty()
                    {
                        filter.zones.clone_from(&extra_flt.zones);
                    } else if !from.is_empty() {
                        filter.zones.clone_from(from);
                    }
                }
                *subject = target_subj;
            }
            Effect::MutateObject { subject, .. } => {
                *subject = target_subj;
            }
            Effect::DealDamage { target, .. } => {
                *target = target_subj;
            }
            _ => unreachable!(),
        }
        m.body = vec![eff];
    }
    true
}

fn build_modal_effects(
    mut hdr: ModalHeaderInfo,
    mut modes: Vec<ModalMode>,
    vocab: &Vocabulary,
    errors: &mut Vec<ParseError>,
) -> Vec<Effect> {
    let (leading_extra, resolved_extra): (Option<Vec<Effect>>, Option<Vec<Effect>>) =
        match hdr.extra_effects.take() {
            Some(ExtraModalEffects::Parsed(effs)) => (None, Some(effs)),
            Some(ExtraModalEffects::Raw(raw)) => match parse_effect_body_str(&raw, vocab) {
                Ok(effs) => (None, Some(effs)),
                Err(errs) => {
                    errors.extend(errs);
                    (None, None)
                }
            },
            Some(ExtraModalEffects::LeadingRaw(raw)) => match parse_effect_body_str(&raw, vocab) {
                Ok(effs) => (Some(effs), None),
                Err(errs) => {
                    errors.extend(errs);
                    (None, None)
                }
            },
            None => (None, None),
        };
    let trailing_extra =
        resolved_extra.filter(|extra| !try_distribute_extra_into_target_modes(&mut modes, extra));
    let mut body =
        if let Some((base, upgraded, alt_chooser, alt_optional, cond)) = hdr.conditional_upgrade {
            let kind = ChoiceKind::ModalConditionalUpgrade {
                base,
                upgraded,
                alt_chooser,
                alt_optional,
                condition: Box::new(cond),
                modes,
            };
            let prompt = if hdr.secret {
                Effect::SecretlyChoose {
                    chooser: hdr.chooser,
                    kind,
                    reveal_immediately: false,
                }
            } else {
                Effect::PromptChoice {
                    chooser: hdr.chooser,
                    kind,
                }
            };
            vec![if hdr.optional {
                Effect::Optional {
                    actor: hdr.chooser,
                    body: vec![prompt],
                }
            } else {
                prompt
            }]
        } else if let Some((cond, alt_chooser, alt_count)) = hdr.conditional_alt {
            let then_body =
                build_modal_choice_branch(alt_chooser, alt_count, false, hdr.secret, modes.clone());
            let else_body =
                build_modal_choice_branch(hdr.chooser, hdr.count, hdr.optional, hdr.secret, modes);
            vec![Effect::BranchCondition {
                condition: cond,
                then_body,
                else_body,
            }]
        } else {
            build_modal_choice_branch(hdr.chooser, hdr.count, hdr.optional, hdr.secret, modes)
        };
    if let Some(mut lead) = leading_extra {
        lead.extend(body);
        body = lead;
    }
    if let Some(extra) = trailing_extra {
        body.extend(extra);
    }
    if let Some(expr) = hdr.bind_x {
        vec![Effect::BindVariable {
            var: VarName::X,
            expr,
            body,
        }]
    } else {
        body
    }
}

fn push_spree_choice(out: &mut CompiledFaceV2, modes: Vec<SpreeMode>) {
    if !modes.is_empty() {
        out.spell_effects.push(Effect::PromptChoice {
            chooser: PlayerRef::You,
            kind: ChoiceKind::Spree { modes },
        });
    }
}

fn push_header_keywords(line: &str, vocab: &Vocabulary, out: &mut CompiledFaceV2) {
    if let Ok(toks) = tokenize(line) {
        let mut ts = TokenStream::new(line, &toks, vocab, ParseStage::Face);
        if let Ok((kws, _)) = parse_keyword_list(&mut ts) {
            out.keywords.extend(kws);
        }
    }
}

fn collect_modal_modes(
    lines: &[String],
    i: &mut usize,
    vocab: &Vocabulary,
    errors: &mut Vec<ParseError>,
) -> Vec<ModalMode> {
    let mut modes = Vec::new();
    while *i < lines.len() && lines[*i].starts_with(BULLET) {
        let raw_mode = lines[*i].trim_start_matches(BULLET).trim();
        match parse_modal_mode_body(raw_mode, vocab) {
            Ok(body) => modes.push(ModalMode { body }),
            Err(errs) => {
                if is_standalone_named_card_mode(raw_mode) {
                    modes.push(ModalMode {
                        body: vec![Effect::NamedCardSpellEffect {
                            card_name: raw_mode.to_owned(),
                        }],
                    });
                } else {
                    errors.extend(errs);
                }
            }
        }
        *i += 1;
    }
    modes
}

/// Strict guard for playtest modal spells whose bullets are bare Title-Case Magic card names
/// (e.g. `Growth Charm`: `Rampant Growth`, `Giant Growth`, `Regrowth`).
fn is_standalone_named_card_mode(raw: &str) -> bool {
    let words: Vec<&str> = raw.split_whitespace().collect();
    if words.is_empty() || words.len() > 3 {
        return false;
    }
    words.iter().all(|w| {
        let mut chars = w.chars();
        matches!(chars.next(), Some(c) if c.is_ascii_uppercase())
            && chars.all(|c| c.is_ascii_lowercase() || matches!(c, '-' | '\''))
    })
}

fn collect_unbulleted_modal_modes(
    lines: &[String],
    i: &mut usize,
    vocab: &Vocabulary,
) -> Vec<ModalMode> {
    let start_i = *i;
    let mut modes = Vec::new();
    while *i < lines.len() {
        let raw_mode = lines[*i].trim();
        if raw_mode.is_empty()
            || raw_mode.starts_with(BULLET)
            || is_trigger_line(raw_mode)
            || split_loyalty_line(raw_mode).is_some()
            || split_saga_line(raw_mode).is_some()
            || split_cost_and_effect(raw_mode).is_some()
        {
            break;
        }
        if let Ok(body) = parse_modal_mode_body(raw_mode, vocab)
            && !body.is_empty()
        {
            modes.push(ModalMode { body });
            *i += 1;
        } else {
            break;
        }
    }
    if modes.len() < 2 {
        *i = start_i;
        return Vec::new();
    }
    modes
}

fn try_compile_tiered_shared_pt(
    shared_line: &str,
    lines: &[String],
    i: &mut usize,
    vocab: &Vocabulary,
    out: &mut CompiledFaceV2,
) -> bool {
    const SUFFIX: &str = " and has the chosen base power and toughness.";
    if shared_line.len() <= SUFFIX.len() {
        return false;
    }
    let split_at = shared_line.len() - SUFFIX.len();
    if !shared_line.is_char_boundary(split_at)
        || !shared_line[split_at..].eq_ignore_ascii_case(SUFFIX)
    {
        return false;
    }
    if !shared_line[..split_at]
        .to_ascii_lowercase()
        .contains("until end of turn")
    {
        return false;
    }
    let mut scan = *i + 1;
    let mut raw_modes = Vec::new();
    while scan < lines.len()
        && let Some((cost_raw, body_raw)) = split_tiered_bullet(&lines[scan])
    {
        let Some((p, t)) = parse_bare_base_pt(body_raw.trim_end_matches('.')) else {
            return false;
        };
        raw_modes.push((cost_raw, p, t));
        scan += 1;
    }
    if raw_modes.is_empty() {
        return false;
    }
    let prefix = format!("{}.", shared_line[..split_at].trim_end());
    let Ok(shared_effs) = parse_effect_body_str(&prefix, vocab) else {
        return false;
    };
    let mut modes = Vec::with_capacity(raw_modes.len());
    for (cost_raw, p, t) in raw_modes {
        let Ok(cost) = parse_cost_str(cost_raw, vocab) else {
            return false;
        };
        modes.push(SpreeMode {
            cost,
            body: vec![Effect::MutateObject {
                subject: SubjectRef::Anaphora(AnaphoraRef::It),
                mutation: ObjectMutation::SetDynamicBasePT {
                    power: ValueExpr::Const(p),
                    toughness: ValueExpr::Const(t),
                    add_types: CardTypeMask::EMPTY,
                    keep_existing_types: true,
                },
                duration: Duration::UntilEndOfTurn,
            }],
        });
    }
    out.spell_effects.extend(shared_effs);
    push_spree_choice(out, modes);
    *i = scan;
    true
}

fn split_tiered_bullet(line: &str) -> Option<(&str, &str)> {
    let rest = line.strip_prefix(BULLET)?.trim();
    let (_label, after_first) = rest.split_once(" \u{2014} ")?;
    let (cost_str, body_str) = after_first.split_once(" \u{2014} ")?;
    let c = cost_str.trim();
    let b = body_str.trim();
    if c.is_empty() || b.is_empty() || !c.contains('{') {
        return None;
    }
    Some((c, b))
}

fn collect_tiered_modes(
    lines: &[String],
    i: &mut usize,
    vocab: &Vocabulary,
    errors: &mut Vec<ParseError>,
) -> Vec<SpreeMode> {
    let mut modes = Vec::new();
    while *i < lines.len()
        && let Some((cost_raw, body_raw)) = split_tiered_bullet(&lines[*i])
    {
        match (
            parse_cost_str(cost_raw, vocab),
            parse_modal_mode_body(body_raw, vocab),
        ) {
            (Ok(cost), Ok(body)) => modes.push(SpreeMode { cost, body }),
            (Err(e), _) => errors.push(e),
            (_, Err(errs)) => errors.extend(errs),
        }
        *i += 1;
    }
    modes
}

fn split_repeated_symbol_row<'a>(line: &'a str, sym: &str) -> Option<(u8, &'a str)> {
    let (lhs, rhs) = line.split_once(" \u{2014} ")?;
    let mut rest = lhs.trim();
    let mut count = 0u8;
    while let Some(after) = rest.strip_prefix(sym) {
        count = count.saturating_add(1);
        rest = after;
    }
    (count > 0 && rest.is_empty()).then_some((count, rhs.trim()))
}

fn split_bullet_label(raw: &str) -> (Option<String>, String) {
    if let Some(after) = raw.strip_prefix("~ \u{2014} ") {
        return (None, after.trim().to_string());
    }
    let stripped = strip_ability_word_prefix(raw);
    if stripped != raw
        && let Some((label, _)) = raw.split_once(" \u{2014} ")
    {
        let label = label.trim();
        if !label.is_empty() {
            return (Some(label.to_string()), stripped);
        }
    }
    (None, stripped)
}

fn strip_bullet_label(raw: &str) -> String {
    split_bullet_label(raw).1
}

fn parse_modal_mode_body(
    raw_mode: &str,
    vocab: &Vocabulary,
) -> Result<Vec<Effect>, Vec<ParseError>> {
    let mode_clean = strip_bullet_label(raw_mode);
    match parse_effect_body_str(&mode_clean, vocab) {
        Ok(effs) => Ok(effs),
        Err(errs) => {
            if let Some(char_effs) = parse_characteristic_bullet(&mode_clean, vocab) {
                return Ok(char_effs);
            }
            let trimmed = mode_clean.trim().trim_end_matches('.');
            if let Ok(toks) = tokenize(trimmed) {
                let mut ts = TokenStream::new(trimmed, &toks, vocab, ParseStage::Effect);
                if let Ok(subj) = try_parse(&mut ts, parse_subject_ref)
                    && ts.is_eof()
                {
                    return Ok(vec![Effect::PromptChoice {
                        chooser: PlayerRef::You,
                        kind: ChoiceKind::ChooseObject(subj),
                    }]);
                }
            }
            Err(errs)
        }
    }
}

struct CharacteristicBulletSpec {
    power: i32,
    toughness: i32,
    colors: ColorMask,
    subtypes: Vec<String>,
    keywords: Vec<crate::v2::ir::KeywordSpec>,
    abilities: Vec<CompiledFaceV2>,
}

fn parse_characteristic_bullet_spec(
    mode: &str,
    vocab: &Vocabulary,
) -> Option<CharacteristicBulletSpec> {
    let trimmed = mode.trim().trim_end_matches('.');
    let toks = tokenize(trimmed).ok()?;
    let mut ts = TokenStream::new(trimmed, &toks, vocab, ParseStage::Effect);
    let (power, toughness) = ts.next_base_pt()?;
    let mut colors = ColorMask::EMPTY;
    let mut subtypes = Vec::new();
    while let Some(w) = ts.peek_word() {
        let low = w.to_ascii_lowercase();
        if let Some(c) = lookup_color(&low) {
            ts.next_word();
            colors = colors.union(c);
            let _ = ts.eat_word("and");
        } else if let Some(sub) = vocab.lookup_subtype(&low) {
            ts.next_word();
            subtypes.push(sub.to_string());
        } else {
            break;
        }
    }
    let mut keywords = Vec::new();
    let mut abilities = Vec::new();
    if ts.eat_word("with") {
        if let Ok((kws, _)) = try_parse(&mut ts, parse_keyword_list) {
            keywords.extend(kws);
        }
        let _ = ts.eat_word("and");
        if let Some(quoted) = ts.next_quoted() {
            let compiled = compile_face_v2(
                FaceInput {
                    name: "",
                    type_line: "Creature",
                    oracle_text: quoted,
                },
                vocab,
            );
            if !compiled.is_ok() {
                return None;
            }
            abilities.push(compiled);
        }
    }
    if !ts.is_eof() {
        return None;
    }
    Some(CharacteristicBulletSpec {
        power,
        toughness,
        colors,
        subtypes,
        keywords,
        abilities,
    })
}

fn parse_characteristic_bullet(mode: &str, vocab: &Vocabulary) -> Option<Vec<Effect>> {
    let spec = parse_characteristic_bullet_spec(mode, vocab)?;
    if spec.colors.is_empty()
        && spec.subtypes.is_empty()
        && spec.keywords.is_empty()
        && spec.abilities.is_empty()
    {
        return Some(vec![Effect::MutateObject {
            subject: SubjectRef::SelfObject,
            mutation: ObjectMutation::SetDynamicBasePT {
                power: ValueExpr::Const(spec.power),
                toughness: ValueExpr::Const(spec.toughness),
                add_types: CardTypeMask::EMPTY,
                keep_existing_types: true,
            },
            duration: Duration::UntilEndOfTurn,
        }]);
    }
    if spec.subtypes.is_empty() && spec.keywords.is_empty() {
        return None;
    }
    Some(vec![Effect::CreateToken {
        controller: PlayerRef::You,
        count: ValueExpr::Const(1),
        spec: TokenSpec::Creature {
            power: Some(ValueExpr::Const(spec.power)),
            toughness: Some(ValueExpr::Const(spec.toughness)),
            colors: spec.colors,
            un_colors: Vec::new(),
            card_types: CardTypeMask::CREATURE,
            supertypes: crate::ast::SupertypeMask::EMPTY,
            subtypes: spec.subtypes,
            keywords: spec.keywords,
            abilities: spec.abilities,
            name: None,
            chosen_color: false,
            chosen_creature_type: false,
            name_choices: Vec::new(),
        },
        modifiers: EntryModifiers::default(),
    }])
}

/// CR 702.179e: `you have max speed` (`Speed(You) >= 4`).
fn max_speed_condition() -> ConditionExpr {
    ConditionExpr::Compare {
        lhs: Box::new(ValueExpr::Speed(PlayerRef::You)),
        op: crate::ast::CompareOp::Ge,
        rhs: Box::new(ValueExpr::Const(4)),
    }
}

/// Gate a `Max speed — <triggered ability>` with `you have max speed` (CR 702.179e).
fn gate_triggered_with_max_speed(ab: &mut Ability) {
    if let Ability::Triggered { trigger, .. } = ab {
        let cond = max_speed_condition();
        trigger.intervening_if = Some(match trigger.intervening_if.take() {
            Some(existing) => ConditionExpr::And(Box::new(cond), Box::new(existing)),
            None => cond,
        });
    }
}

/// Extract the target Class level `N >= 2` from a `{cost}: Level N` activated ability body.
fn extract_class_level_up_level_ir(body: &[Effect]) -> Option<u8> {
    let mut found: Option<u8> = None;
    for eff in body {
        match eff {
            Effect::Restriction(_) => {}
            Effect::ApplyContinuous {
                effect,
                duration: Duration::Permanent | Duration::Instant,
            } => match effect.as_ref() {
                StaticAbility::LevelStructure(crate::v2::ir::LevelMarker::ClassLevel(lvl))
                    if *lvl >= 2 =>
                {
                    if found.replace(*lvl).is_some() {
                        return None;
                    }
                }
                StaticAbility::ActivationCostModifier {
                    less: true,
                    condition: None,
                    ..
                } => {}
                _ => return None,
            },
            _ => return None,
        }
    }
    found
}

/// Strip CR 207.2c flavor-only ability word prefix (`Landfall`, `Threshold`, `Channel`,
/// `Heroic`) while preserving modal, saga, spree, case, attraction, and sticker lines.
fn strip_ability_word_prefix(line: &str) -> String {
    let Some((prefix, rest)) = line.split_once(" \u{2014} ") else {
        return line.to_string();
    };
    // CR 702.179e: `Max speed — <ability>` is a rules-bearing prefix, NOT a flavor ability word.
    // Rewrite static max-speed lines to `As long as you have max speed, <rest>` so they flow
    // through the standard conditional-static parser instead of applying unconditionally.
    if prefix.trim().eq_ignore_ascii_case("max speed") {
        let body = rest.trim();
        let body_low = body.to_ascii_lowercase();
        let is_trigger = body_low.starts_with("when ")
            || body_low.starts_with("whenever ")
            || body_low.starts_with("at ");
        let is_activated = body.contains(':');
        if !is_trigger && !is_activated && !body.is_empty() {
            let mut chars = body.chars();
            let lowered = match chars.next() {
                Some(ch) if ch.is_ascii_uppercase() => {
                    format!("{}{}", ch.to_ascii_lowercase(), chars.as_str())
                }
                _ => body.to_string(),
            };
            return format!("As long as you have max speed, {lowered}");
        }
        return body.to_string();
    }
    let p = prefix.trim();
    if p.is_empty() || p.len() > 50 || p.contains('{') || p.contains('+') {
        return line.to_string();
    }
    let low = p.to_ascii_lowercase();
    // Preserve structural em-dash headers (modal, saga, case, attraction, villainous choice, stages)
    if low.starts_with("choose ")
        || low.contains("villainous choice")
        || low.starts_with("stage ")
        || matches!(
            low.as_str(),
            "i" | "ii"
                | "iii"
                | "iv"
                | "v"
                | "vi"
                | "to solve"
                | "solved"
                | "visit"
                | "prize"
                | "ward"
        )
        || low.contains("i, ")
        || low.ends_with("cycling")
    {
        return line.to_string();
    }
    // Only strip recognized CR 207.2c ability words (all words alphanumeric/hyphen/quote/bang/tilde, <= 8 words)
    let p_clean = p.strip_prefix("... ").unwrap_or(p);
    let words: Vec<&str> = p_clean.split_whitespace().collect();
    let first_ch = words.first().and_then(|w| w.chars().next());
    let first_ok = match first_ch {
        Some(c) if c.is_uppercase() => true,
        Some('~') => words.len() >= 2,
        Some(c) if c.is_ascii_digit() => words
            .iter()
            .any(|w| !w.eq_ignore_ascii_case("or") && w.chars().any(char::is_alphabetic)),
        _ => false,
    };
    if words.len() <= 8
        && first_ok
        && words.iter().all(|w| {
            w.chars().all(|c| {
                c.is_alphanumeric() || matches!(c, '-' | '\'' | '!' | ',' | '?' | '.' | '~')
            })
        })
        && !low.starts_with("when ")
        && !low.starts_with("whenever ")
        && !low.starts_with("if ")
        && !low.starts_with("as ")
    {
        return rest.trim().to_string();
    }
    line.to_string()
}

fn split_em_dash_table_row(line: &str) -> Option<(u16, u16, &str)> {
    let (lhs, rhs) = line.split_once(" \u{2014} ")?;
    let h = lhs.trim();
    for sep in ["\u{2014}", "\u{2013}", "-", " or "] {
        if let Some((a, b)) = h.split_once(sep) {
            let min = a.trim().parse::<u16>().ok()?;
            let max = b.trim().parse::<u16>().ok()?;
            let valid = if sep == " or " {
                min.checked_add(1) == Some(max)
            } else {
                max >= min
            };
            return valid.then_some((min, max, rhs.trim()));
        }
    }
    let min = h.parse::<u16>().ok()?;
    Some((min, min, rhs.trim()))
}

fn inline_loyalty_effect(delta: LoyaltyDelta) -> Effect {
    Effect::MutatePlayer {
        player: PlayerRef::You,
        mutation: PlayerMutation::AdjustLoyaltyInline(delta),
        duration: Duration::Instant,
    }
}

fn try_parse_activate_loyalty_more_times(rhs: &str, vocab: &Vocabulary) -> Option<Vec<Effect>> {
    let trimmed = rhs.trim().trim_end_matches('.').trim();
    let toks = tokenize(trimmed).ok()?;
    let mut ts = TokenStream::new(trimmed, &toks, vocab, ParseStage::Effect);
    if !ts.eat_phrase(&["you", "may", "activate"]) {
        return None;
    }
    let subj = if ts.eat_tilde() && ts.eat_word("'s") {
        Some(SubjectRef::SelfObject)
    } else {
        None
    };
    if !ts.eat_word("loyalty") || !ts.eat_any_word(&["ability", "abilities"]) {
        return None;
    }
    let extra_times = if ts.eat_word("twice") {
        if !ts.eat_phrase(&["more", "this", "turn"]) {
            return None;
        }
        2u8
    } else if ts.eat_word("once") {
        if !ts.eat_phrase(&["more", "this", "turn"]) {
            return None;
        }
        1u8
    } else if let Some(n) = ts.next_number(false)
        && n >= 1
        && ts.eat_any_phrase(&[
            &["more", "times", "this", "turn"],
            &["more", "time", "this", "turn"],
        ])
    {
        u8::try_from(n).ok()?
    } else {
        return None;
    };
    if !ts.is_eof() {
        return None;
    }
    Some(vec![Effect::ActivateLoyaltyMoreTimesThisTurn {
        subject: subj,
        extra_times,
    }])
}

fn parse_die_roll_table_row_filter(
    rhs: &str,
    vocab: &Vocabulary,
) -> Result<ObjectFilter, Vec<ParseError>> {
    let toks = tokenize(rhs).map_err(|e| vec![e])?;
    let mut ts = TokenStream::new(rhs, &toks, vocab, ParseStage::Effect);
    let flt = crate::v2::filter::parse_object_filter(&mut ts).map_err(|e| vec![e])?;
    let _ = ts.eat_period();
    if !ts.is_eof() {
        return Err(vec![
            ts.err("unexpected trailing tokens in table row filter"),
        ]);
    }
    Ok(flt)
}

/// Parse the RHS of an em-dash die-roll table row, supporting leading or trailing
/// signed loyalty deltas (`+2, ...`, `-1, ...`, `..., then −2.`).
fn parse_die_roll_table_row_effects(
    rhs: &str,
    vocab: &Vocabulary,
) -> Result<Vec<Effect>, Vec<ParseError>> {
    if let Ok(effs) = parse_effect_body_str_allow_external_x(rhs, vocab) {
        return Ok(effs);
    }
    // Trailing `, then <signed_loyalty>[.]`
    let rhs_no_dot = rhs.trim().trim_end_matches('.').trim();
    if let Some((head, tail)) = rhs_no_dot.rsplit_once(", then ") {
        let t = tail.trim();
        let starts_signed = t.starts_with('+') || t.starts_with('-') || t.starts_with('\u{2212}');
        if starts_signed && let Some(delta @ LoyaltyDelta::Fixed(_)) = parse_loyalty_delta(t) {
            let mut effs = parse_effect_body_str_allow_external_x(head.trim(), vocab)?;
            effs.push(inline_loyalty_effect(delta));
            return Ok(effs);
        }
    }
    let split = rhs.split_once(", ").or_else(|| rhs.split_once(": "));
    if let Some((prefix, rest)) = split {
        let p = prefix.trim();
        let starts_signed = p.starts_with('+') || p.starts_with('-') || p.starts_with('\u{2212}');
        if starts_signed && let Some(delta @ LoyaltyDelta::Fixed(_)) = parse_loyalty_delta(p) {
            let rest_trimmed = rest.trim();
            let rest_clean = rest_trimmed
                .strip_prefix("and ")
                .or_else(|| rest_trimmed.strip_prefix("And "))
                .unwrap_or(rest_trimmed);
            let rest_effs =
                parse_effect_body_str_allow_external_x(rest_clean, vocab).or_else(|errs| {
                    try_parse_activate_loyalty_more_times(rest_clean, vocab).ok_or(errs)
                })?;
            let mut out = Vec::with_capacity(rest_effs.len() + 1);
            out.push(inline_loyalty_effect(delta));
            out.extend(rest_effs);
            return Ok(out);
        }
    }
    parse_effect_body_str_allow_external_x(rhs, vocab)
}

fn try_compile_characteristic_mutation_modal(
    line: &str,
    lines: &[String],
    i: &mut usize,
    vocab: &Vocabulary,
) -> Option<Vec<Effect>> {
    let (first_sent, second_sent) = line.split_once('.')?;
    let first_low = first_sent.trim().to_ascii_lowercase();
    let (chooser, optional, secret, count) = parse_simple_modal_core(&first_low)?;
    let second_trimmed = second_sent.trim().trim_end_matches('.').trim();
    if second_trimmed.is_empty() {
        return None;
    }
    let toks = tokenize(second_trimmed).ok()?;
    let mut ts = TokenStream::new(second_trimmed, &toks, vocab, ParseStage::Effect);
    let duration = if ts.eat_phrase(&["until", "end", "of", "turn"]) {
        let _ = ts.eat_comma();
        Duration::UntilEndOfTurn
    } else {
        Duration::Permanent
    };
    let subject = try_parse(&mut ts, parse_subject_ref).ok()?;
    let mut has_base_pt = false;
    let mut has_creature_type = false;
    let mut has_ability = false;
    loop {
        if ts.eat_phrase(&["has", "that", "base", "power", "and", "toughness"]) {
            has_base_pt = true;
        } else if ts.eat_phrase(&["becomes", "that", "creature", "type"]) {
            has_creature_type = true;
        } else if ts.eat_phrase(&["gains", "that", "ability"]) {
            has_ability = true;
        } else {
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
    if !ts.is_eof() || !(has_base_pt && has_creature_type) {
        return None;
    }
    let mut scan = *i + 1;
    let mut modes = Vec::new();
    while scan < lines.len() && lines[scan].starts_with(BULLET) {
        let raw_mode = lines[scan].trim_start_matches(BULLET).trim();
        let spec = parse_characteristic_bullet_spec(raw_mode, vocab)?;
        if !has_ability && (!spec.keywords.is_empty() || !spec.abilities.is_empty()) {
            return None;
        }
        let mut mode_body = vec![Effect::MutateObject {
            subject: subject.clone(),
            mutation: ObjectMutation::BecomeCreatureTypes {
                subtypes: spec.subtypes,
                add_types: CardTypeMask::EMPTY,
                keep_existing_types: false,
                base_pt: Some((spec.power, spec.toughness)),
                keywords: spec.keywords,
            },
            duration: duration.clone(),
        }];
        if !spec.colors.is_empty() {
            mode_body.push(Effect::MutateObject {
                subject: subject.clone(),
                mutation: ObjectMutation::BecomeColors {
                    colors: spec.colors,
                    keep_existing_colors: false,
                },
                duration: duration.clone(),
            });
        }
        for ability in spec.abilities {
            mode_body.push(Effect::MutateObject {
                subject: subject.clone(),
                mutation: ObjectMutation::GrantAbility(Box::new(ability)),
                duration: duration.clone(),
            });
        }
        modes.push(ModalMode { body: mode_body });
        scan += 1;
    }
    if modes.is_empty() {
        return None;
    }
    *i = scan;
    Some(build_modal_choice_branch(
        chooser, count, optional, secret, modes,
    ))
}

fn try_parse_optional_pay_up_to_times(pre_str: &str, vocab: &Vocabulary) -> Option<Vec<Effect>> {
    let trimmed = pre_str.trim().trim_end_matches('.').trim();
    let toks = tokenize(trimmed).ok()?;
    let mut ts = TokenStream::new(trimmed, &toks, vocab, ParseStage::Effect);
    let actor = try_parse(&mut ts, crate::v2::filter::parse_player_ref).ok()?;
    let optional = ts.eat_word("may");
    let cost = try_parse(&mut ts, parse_cost_atom).ok()?;
    if !matches!(
        cost,
        Cost::PayCostUpToTimes { .. } | Cost::PayCostAnyNumberOfTimes(_)
    ) || !ts.is_eof()
    {
        return None;
    }
    let pay_eff = Effect::MutatePlayer {
        player: actor,
        mutation: PlayerMutation::PayCost(cost),
        duration: Duration::Instant,
    };
    Some(vec![if optional {
        Effect::Optional {
            actor,
            body: vec![pay_eff],
        }
    } else {
        pay_eff
    }])
}

fn try_parse_copy_exception_sentence(
    line: &str,
    toks: &[crate::v2::lexer::Token<'_>],
    vocab: &Vocabulary,
) -> Option<StaticAbility> {
    let mut ts = TokenStream::new(line, toks, vocab, ParseStage::Static);
    if !ts.eat_phrase(&["the", "copy"]) {
        return None;
    }
    let mut exceptions = Vec::new();
    loop {
        if ts.eat_any_phrase(&[&["isn't", "legendary"], &["is", "not", "legendary"]]) {
            exceptions.push(CopyException::NotLegendary);
        } else if ts.eat_phrase(&["has", "starting", "loyalty"]) {
            let val = try_parse(&mut ts, crate::v2::value::parse_value_expr).ok()?;
            exceptions.push(CopyException::StartingLoyalty(val));
        } else if ts.eat_word("has")
            && let Ok((kws, _)) = try_parse(&mut ts, parse_keyword_list)
        {
            exceptions.push(CopyException::AddKeywords(kws));
        } else {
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
    let _ = ts.eat_period();
    if exceptions.is_empty() || !ts.is_eof() {
        return None;
    }
    Some(StaticAbility::CopyKeywordExceptions(exceptions))
}

fn try_parse_deck_max_copies_named_static(
    line: &str,
    toks: &[crate::v2::lexer::Token<'_>],
    vocab: &Vocabulary,
) -> Option<StaticAbility> {
    let mut ts = TokenStream::new(line, toks, vocab, ParseStage::Static);
    if !ts.eat_phrase(&["a", "deck", "can", "have", "up", "to"]) {
        return None;
    }
    let n = ts.next_number(false)?;
    let max = u8::try_from(n).ok()?;
    if !ts.eat_phrase(&["cards", "named"]) {
        return None;
    }
    let name = crate::v2::static_ability::cond_ext::parse_card_name_words(&mut ts)?;
    let _ = ts.eat_period();
    ts.is_eof()
        .then_some(StaticAbility::DeckMaxCopiesNamed { max, name })
}

fn try_parse_conditional_life_gain_alt_cost_static(
    line: &str,
    toks: &[crate::v2::lexer::Token<'_>],
    vocab: &Vocabulary,
) -> Option<StaticAbility> {
    let mut ts = TokenStream::new(line, toks, vocab, ParseStage::Static);
    let cond = if ts.eat_word("if") {
        let c = try_parse(&mut ts, crate::v2::condition::parse_condition).ok()?;
        if !ts.eat_comma() {
            return None;
        }
        Some(c)
    } else {
        None
    };
    if !ts.eat_phrase(&["rather", "than", "pay"]) {
        return None;
    }
    let self_cost = (ts.eat_tilde() && ts.eat_phrase(&["'s", "mana", "cost"]))
        || ts.eat_phrase(&["this", "spell's", "mana", "cost"])
        || ts.eat_phrase(&["its", "mana", "cost"]);
    if !self_cost || !ts.eat_comma() || !ts.eat_phrase(&["you", "may", "have"]) {
        return None;
    }
    let gain_player = try_parse(&mut ts, crate::v2::filter::parse_player_ref).ok()?;
    if !ts.eat_word("gain") {
        return None;
    }
    let amount = try_parse(&mut ts, crate::v2::value::parse_value_expr).ok()?;
    if !ts.eat_word("life") {
        return None;
    }
    let _ = ts.eat_period();
    if !ts.is_eof() {
        return None;
    }
    Some(StaticAbility::ZoneCastPermission {
        player: PlayerRef::You,
        filter: None,
        subject: Some(SubjectRef::SelfObject),
        zone: None,
        mode: CastPermissionMode::AlternativeCost(vec![Cost::HavePlayerGainLife {
            player: gain_player,
            amount,
        }]),
        condition: cond,
    })
}

fn try_parse_effects_count_as_named_static(
    line: &str,
    toks: &[crate::v2::lexer::Token<'_>],
    vocab: &Vocabulary,
) -> Option<StaticAbility> {
    let mut ts = TokenStream::new(line, toks, vocab, ParseStage::Static);
    let cond = if ts.eat_word("if") {
        let c = try_parse(&mut ts, crate::v2::condition::parse_condition).ok()?;
        if !ts.eat_comma() {
            return None;
        }
        Some(c)
    } else {
        None
    };
    if !ts.eat_phrase(&["effects", "from", "spells", "named"]) {
        return None;
    }
    let spell_name = crate::v2::static_ability::cond_ext::parse_card_name_words(&mut ts)?;
    if !ts.eat_phrase(&["count", "it", "as", "a", "card", "named"]) {
        return None;
    }
    let count_as = crate::v2::static_ability::cond_ext::parse_card_name_words(&mut ts)?;
    let _ = ts.eat_period();
    if !ts.is_eof() {
        return None;
    }
    let inner = StaticAbility::EffectsCountAsNamed {
        spell_name,
        count_as,
    };
    Some(match cond {
        Some(condition) => StaticAbility::Conditional {
            condition,
            inner: Box::new(inner),
        },
        None => inner,
    })
}

/// Parse `Untap <subj> during each opponent's untap step.` as a permanent/emblem static rule.
fn try_parse_opponent_untap_step_static(
    line: &str,
    toks: &[crate::v2::lexer::Token<'_>],
    vocab: &Vocabulary,
) -> Option<StaticAbility> {
    let mut ts = TokenStream::new(line, toks, vocab, ParseStage::Static);
    if !ts.eat_word("untap") {
        return None;
    }
    let subject = try_parse(&mut ts, parse_subject_ref).ok()?;
    if !(ts.eat_phrase(&["during", "each", "opponent's", "untap", "step"])
        || ts.eat_phrase(&["during", "each", "other", "player's", "untap", "step"]))
    {
        return None;
    }
    let _ = ts.eat_period();
    if !ts.is_eof() {
        return None;
    }
    Some(StaticAbility::SubjectRule {
        subject,
        rule: SubjectStaticRule::UntapDuringEachOtherUntap,
        condition: None,
    })
}

/// Parse `<player> draw(s) a card during each opponent's draw step.` as a static draw-step rule.
fn try_parse_opponent_draw_step_static(
    line: &str,
    toks: &[crate::v2::lexer::Token<'_>],
    vocab: &Vocabulary,
) -> Option<StaticAbility> {
    let mut ts = TokenStream::new(line, toks, vocab, ParseStage::Static);
    let player = try_parse(&mut ts, crate::v2::filter::parse_player_ref).ok()?;
    if !ts.eat_any_word(&["draw", "draws"]) {
        return None;
    }
    let step_owner =
        if ts.eat_phrase(&["a", "card", "during", "each", "opponent's", "draw", "step"]) {
            StepOwner::EachOpponent
        } else if ts.eat_phrase(&[
            "a", "card", "during", "each", "other", "player's", "draw", "step",
        ]) {
            StepOwner::EachOtherPlayer
        } else {
            return None;
        };
    let _ = ts.eat_period();
    if !ts.is_eof() {
        return None;
    }
    Some(StaticAbility::DrawDuringStep { player, step_owner })
}

fn roman_to_u8(s: &str) -> Option<u8> {
    match s.trim() {
        "I" => Some(1),
        "II" => Some(2),
        "III" => Some(3),
        "IV" => Some(4),
        "V" => Some(5),
        "VI" => Some(6),
        _ => None,
    }
}

fn parse_loyalty_delta(s: &str) -> Option<LoyaltyDelta> {
    let norm = s.trim().replace('\u{2212}', "-");
    if norm.eq_ignore_ascii_case("-x") {
        return Some(LoyaltyDelta::MinusX);
    }
    norm.parse::<i16>().ok().map(LoyaltyDelta::Fixed)
}

fn split_weighted_modal_row(line: &str) -> Option<(u16, &str)> {
    let trimmed = line.trim();
    if let Some(rest) = trimmed.strip_prefix('[')
        && let Some((num, body)) = rest.split_once(']')
        && let Ok(w) = num.trim().parse::<u16>()
        && !body.trim().is_empty()
    {
        return Some((w, body.trim()));
    }
    if let Some((num, body)) = trimmed.split_once(' ')
        && num.chars().all(|c| c.is_ascii_digit())
        && let Ok(w) = num.parse::<u16>()
        && !body.trim().is_empty()
    {
        return Some((w, body.trim()));
    }
    None
}

fn parse_bare_base_pt(s: &str) -> Option<(i32, i32)> {
    let (p, t) = s.trim().split_once('/')?;
    Some((p.parse().ok()?, t.parse().ok()?))
}

fn split_pipe_table_row(line: &str) -> Option<(u16, Option<u16>, bool, &str)> {
    let (lhs, rhs) = line.split_once(" | ")?;
    let h = lhs.trim();
    if let Some(num) = h.strip_suffix('+') {
        let min = num.trim().parse::<u16>().ok()?;
        return Some((min, None, true, rhs.trim()));
    }
    let h_low = h.to_ascii_lowercase();
    if let Some(num) = h_low.strip_suffix(" or less") {
        let max = num.trim().parse::<u16>().ok()?;
        return Some((0, Some(max), false, rhs.trim()));
    }
    if let Some(num) = h_low.strip_suffix(" or more") {
        let min = num.trim().parse::<u16>().ok()?;
        return Some((min, None, true, rhs.trim()));
    }
    for sep in ["\u{2014}", "\u{2013}", "-"] {
        if let Some((a, b)) = h.split_once(sep) {
            let min = a.trim().parse::<u16>().ok()?;
            let max = b.trim().parse::<u16>().ok()?;
            return Some((min, Some(max), false, rhs.trim()));
        }
    }
    let min = h.parse::<u16>().ok()?;
    Some((min, Some(min), false, rhs.trim()))
}

fn is_trigger_line(line: &str) -> bool {
    let low = line.to_ascii_lowercase();
    low.starts_with("when ")
        || low.starts_with("whenever ")
        || low.starts_with("at the beginning of ")
        || low.starts_with("at the start of ")
        || low.starts_with("at the end of ")
        || low.starts_with("at end of combat")
}

fn parse_leveler_band_header(line: &str) -> Option<(u16, Option<u16>, bool)> {
    let rest = line.trim().strip_prefix("LEVEL ")?;
    let rest = rest.trim();
    if let Some(num) = rest.strip_suffix('+') {
        let min = num.trim().parse::<u16>().ok()?;
        return Some((min, None, true));
    }
    let (lo, hi) = rest
        .split_once('-')
        .or_else(|| rest.split_once('\u{2013}'))
        .or_else(|| rest.split_once('\u{2014}'))?;
    let min = lo.trim().parse::<u16>().ok()?;
    let max = hi.trim().parse::<u16>().ok()?;
    (max >= min).then_some((min, Some(max), false))
}

fn parse_triggered_line(line: &str, vocab: &Vocabulary) -> Result<Ability, Vec<ParseError>> {
    let toks = tokenize(line).map_err(|e| vec![e])?;
    let mut ts = TokenStream::new(line, &toks, vocab, ParseStage::Trigger);
    let mut trigger = parse_trigger_header(&mut ts).map_err(|e| vec![e])?;
    let ended_with_quoted_comma = ts
        .pos
        .checked_sub(1)
        .and_then(|idx| toks.get(idx))
        .is_some_and(|t| matches!(t.kind, TokenKind::Quoted(s) if s.ends_with(',')));
    if !ts.eat_comma() && !ended_with_quoted_comma {
        return Err(vec![ts.err("expected `,` after trigger header")]);
    }
    let body_starts_with_if = ts.peek_word().is_some_and(|w| w.eq_ignore_ascii_case("if"));
    let body_str = ts
        .peek()
        .map_or("", |t| line.get(t.span.start..).unwrap_or(""))
        .trim();
    if body_str.is_empty() {
        return Err(vec![ts.err("expected effect body after trigger header")]);
    }
    let mut body = parse_effect_body_str(body_str, vocab)?;
    crate::v2::trigger::hoist_leading_intervening_if(&mut trigger, &mut body, body_starts_with_if);
    Ok(Ability::Triggered { trigger, body })
}

/// Self-reference normalization for `v2` that preserves subtype/planeswalker-type
/// occurrences in subtype positions and ends `named <CardName>` spans at `": "`.
fn normalize_self_v2(text: &str, face_name: &str, type_line: &str, vocab: &Vocabulary) -> String {
    if !face_name.is_empty() && !face_name.contains(':') {
        let low = text.to_ascii_lowercase();
        if low.contains("named ") && text.contains(": ") {
            let mut out = String::with_capacity(text.len());
            let mut start = 0usize;
            let bytes = text.as_bytes();
            let mut idx = 0usize;
            while idx + 1 < bytes.len() {
                if bytes[idx] == b':'
                    && bytes[idx + 1] == b' '
                    && low[start..idx].contains("named ")
                {
                    out.push_str(&normalize_self_segment(
                        &text[start..idx],
                        face_name,
                        type_line,
                        vocab,
                    ));
                    out.push_str(": ");
                    start = idx + 2;
                    idx += 2;
                    continue;
                }
                idx += 1;
            }
            if start > 0 {
                out.push_str(&normalize_self_segment(
                    &text[start..],
                    face_name,
                    type_line,
                    vocab,
                ));
                return out;
            }
        }
    }
    normalize_self_segment(text, face_name, type_line, vocab)
}

fn normalize_self_segment(
    text: &str,
    face_name: &str,
    type_line: &str,
    vocab: &Vocabulary,
) -> String {
    let candidates = collect_self_subtype_candidates(face_name, type_line, vocab);
    if candidates.is_empty() {
        return normalize_self(text, face_name, type_line);
    }
    let bytes = text.as_bytes();
    let is_word_char = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut protected: Vec<(usize, usize)> = Vec::new();
    for cand in &candidates {
        let mut search = 0usize;
        while let Some(rel) = text[search..].find(cand) {
            let start = search + rel;
            let end = start + cand.len();
            let left_ok = start == 0 || !is_word_char(bytes[start - 1]);
            let right_ok = end == bytes.len() || !is_word_char(bytes[end]);
            let is_part_of_full_name = *cand != face_name && text[start..].starts_with(face_name);
            let overlaps = protected.iter().any(|&(s, e)| start < e && end > s);
            if left_ok
                && right_ok
                && !is_part_of_full_name
                && !overlaps
                && is_subtype_preceded(&text[..start], vocab)
            {
                protected.push((start, end));
            }
            search = end;
        }
    }
    if protected.is_empty() {
        return normalize_self(text, face_name, type_line);
    }
    protected.sort_unstable_by_key(|&(s, _)| s);
    let mut masked = String::with_capacity(text.len() + protected.len() * 6);
    let mut placeholders: Vec<(String, &str)> = Vec::with_capacity(protected.len());
    let mut cursor = 0usize;
    for (idx, (s, e)) in protected.into_iter().enumerate() {
        masked.push_str(&text[cursor..s]);
        let ph = format!("\u{E000}{idx}\u{E001}");
        masked.push_str(&ph);
        placeholders.push((ph, &text[s..e]));
        cursor = e;
    }
    masked.push_str(&text[cursor..]);
    let mut normalized = normalize_self(&masked, face_name, type_line);
    for (ph, orig) in placeholders {
        normalized = normalized.replace(&ph, orig);
    }
    normalized
}

fn collect_self_subtype_candidates<'a>(
    face_name: &'a str,
    type_line: &str,
    vocab: &Vocabulary,
) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut push_if_subtype = |cand: &'a str| {
        let trimmed = cand.trim();
        if trimmed.len() >= 2
            && vocab
                .lookup_subtype(&trimmed.to_ascii_lowercase())
                .is_some()
            && !out.contains(&trimmed)
        {
            out.push(trimmed);
        }
    };
    push_if_subtype(face_name);
    if let Some((short, _)) = face_name.split_once(',') {
        push_if_subtype(short);
    } else if type_line.contains("Legendary") {
        let earliest = [" of ", " the ", " the,", " and ", " and the "]
            .into_iter()
            .filter_map(|delim| face_name.find(delim).map(|pos| (pos, &face_name[..pos])))
            .min_by_key(|(pos, _)| *pos);
        if let Some((_, short)) = earliest {
            push_if_subtype(short);
        } else if (type_line.contains("Creature") || type_line.contains("Planeswalker"))
            && let Some((first, rest)) = face_name.split_once(' ')
            && !rest.is_empty()
            && first.len() >= 4
        {
            push_if_subtype(first);
        }
        if let Some((prefix, _)) = face_name.rsplit_once(' ') {
            push_if_subtype(prefix);
        }
    } else if let Some((short, _)) = face_name.split_once(" and the ") {
        push_if_subtype(short);
    }
    out.sort_by_key(|s| std::cmp::Reverse(s.len()));
    out
}

fn is_subtype_preceded(before: &str, vocab: &Vocabulary) -> bool {
    if !before
        .as_bytes()
        .last()
        .is_some_and(u8::is_ascii_whitespace)
    {
        return false;
    }
    let trimmed = before.trim_end();
    let start = trimmed
        .bytes()
        .rposition(|b| !(b.is_ascii_alphabetic() || b == b'-' || b == b'\''))
        .map_or(0, |i| i + 1);
    let prev = &trimmed[start..];
    if prev.is_empty() {
        return false;
    }
    let low = prev.to_ascii_lowercase();
    matches!(
        low.as_str(),
        "a" | "an"
            | "each"
            | "other"
            | "another"
            | "every"
            | "all"
            | "empower"
            | "named"
            | "attacking"
            | "blocking"
            | "tapped"
            | "untapped"
            | "target"
            | "nontoken"
            | "token"
            | "colorless"
            | "multicolored"
            | "monocolored"
    ) || lookup_color(&low).is_some()
        || crate::vocab::lookup_supertype(&low).is_some()
        || crate::vocab::lookup_card_type(&low).is_some()
        || vocab.lookup_subtype(&low).is_some()
}

/// Parse a Playtest checklist row (`☐, ☐, ...`, `☐ artifact ☐ creature ...`, or `☐ <Name> — <Event>.`).
fn parse_checklist_line(line: &str, vocab: &Vocabulary) -> Option<StaticAbility> {
    let trimmed = line.trim();
    // 1. Comma-separated unmarked nodes: `☐, ☐, ☐, ☐, ☐` (`Gold Mine`)
    if trimmed.contains(',') {
        let parts: Vec<&str> = trimmed.split(',').map(str::trim).collect();
        if !parts.is_empty() && parts.iter().all(|p| *p == "\u{2610}") {
            let count = u32::try_from(parts.len()).ok()?;
            return Some(StaticAbility::ChecklistNodes { count });
        }
        return None;
    }

    // 2. Named objective: `☐ <Name> — <TriggerEvent>.` (`Map to Lorthos's Temple`)
    if let Some((lhs, rhs)) = trimmed.split_once(" \u{2014} ") {
        let name = lhs.strip_prefix('\u{2610}')?.trim();
        if name.is_empty() {
            return None;
        }
        let ev_text = rhs.trim().trim_end_matches('.').trim();
        if ev_text.is_empty() {
            return None;
        }
        let tokens = tokenize(ev_text).ok()?;
        let mut ts = TokenStream::new(ev_text, &tokens, vocab, ParseStage::Trigger);
        let events = crate::v2::trigger::parse_trigger_event_list(&mut ts).ok()?;
        if !ts.is_eof() || events.len() != 1 {
            return None;
        }
        return Some(StaticAbility::ChecklistObjective {
            name: name.to_owned(),
            condition: Box::new(events.into_iter().next()?),
        });
    }

    // 3. Card-type checklist: `☐ artifact ☐ creature ☐ enchantment ☐ instant ☐ sorcery` (`Bucket List`)
    let rest = trimmed.strip_prefix('\u{2610}')?;
    let mut types = Vec::new();
    for seg in rest.split('\u{2610}') {
        let s = seg.trim();
        if s.is_empty() {
            return None;
        }
        let ct = crate::vocab::lookup_card_type(&s.to_ascii_lowercase())?;
        types.push(ct);
    }
    if types.len() >= 2 {
        return Some(StaticAbility::ChecklistCardTypes { types });
    }
    None
}

fn split_semicolon_options(rhs: &str) -> Vec<&str> {
    let clean = rhs.trim().trim_end_matches('.');
    let raw: Vec<&str> = clean.split(';').map(str::trim).collect();
    let len = raw.len();
    raw.into_iter()
        .enumerate()
        .map(|(idx, item)| {
            if idx + 1 == len && len >= 2 {
                item.strip_prefix("or ")
                    .or_else(|| item.strip_prefix("Or "))
                    .unwrap_or(item)
                    .trim()
            } else {
                item
            }
        })
        .collect()
}

fn parse_single_keyword_option(
    text: &str,
    vocab: &Vocabulary,
) -> Option<crate::v2::ir::KeywordSpec> {
    let tokens = tokenize(text).ok()?;
    let mut ts = TokenStream::new(text, &tokens, vocab, ParseStage::Static);
    let (kws, _) = parse_keyword_list(&mut ts).ok()?;
    if ts.is_eof() && kws.len() == 1 {
        kws.into_iter().next()
    } else {
        None
    }
}

fn parse_single_pt_pair(text: &str) -> Option<(i32, i32)> {
    let (p, t) = text.trim().split_once('/')?;
    Some((p.trim().parse::<i32>().ok()?, t.trim().parse::<i32>().ok()?))
}

fn parse_single_pt_mod(
    text: &str,
    vocab: &Vocabulary,
) -> Option<(crate::v2::ir::PtDelta, crate::v2::ir::PtDelta)> {
    let tokens = tokenize(text).ok()?;
    if tokens.len() == 1
        && let TokenKind::PtMod(dp, dt) = tokens[0].kind
    {
        let _ = vocab;
        Some((dp, dt))
    } else {
        None
    }
}

/// Parse a Playtest progression-arrow row (`<Label> [<N>] → <Face>`, `<Category> → <Options>`,
/// `<N> point(s) [each] → <Options>`).
fn parse_arrow_row_line(
    line: &str,
    face_name: &str,
    type_line: &str,
    vocab: &Vocabulary,
) -> Option<StaticAbility> {
    let (lhs_raw, rhs_raw) = line.split_once(" \u{2192} ")?;
    let lhs = lhs_raw.trim();
    let rhs = rhs_raw.trim();
    if lhs.is_empty() || rhs.is_empty() {
        return None;
    }

    // 1. Legacy point-buy row: `<N> point(s) [each] → <opt1>; <opt2>; or <opt3>` (`Built Bear`)
    let point_spec = lhs
        .strip_suffix(" points each")
        .map(|n| (n, true))
        .or_else(|| lhs.strip_suffix(" point each").map(|n| (n, true)))
        .or_else(|| lhs.strip_suffix(" points").map(|n| (n, false)))
        .or_else(|| lhs.strip_suffix(" point").map(|n| (n, false)));
    if let Some((num_str, per_option)) = point_spec
        && let Ok(point_cost) = num_str.trim().parse::<u32>()
        && point_cost > 0
    {
        let raw_opts = split_semicolon_options(rhs);
        if raw_opts.is_empty() {
            return None;
        }
        let mut options = Vec::with_capacity(raw_opts.len());
        for opt_text in raw_opts {
            if opt_text.is_empty() {
                return None;
            }
            if let Some((dp, dt)) = parse_single_pt_mod(opt_text, vocab) {
                options.push(crate::v2::ir::CategoryChoiceOption::PtMod(dp, dt));
            } else if let Some((p, t)) = parse_single_pt_pair(opt_text) {
                options.push(crate::v2::ir::CategoryChoiceOption::BasePt(p, t));
            } else if let Some(kw) = parse_single_keyword_option(opt_text, vocab) {
                options.push(crate::v2::ir::CategoryChoiceOption::Keyword(kw));
            } else {
                let compiled = compile_face_v2(
                    FaceInput {
                        name: face_name,
                        type_line,
                        oracle_text: opt_text,
                    },
                    vocab,
                );
                if compiled.is_ok()
                    && (!compiled.abilities.is_empty()
                        || !compiled.keywords.is_empty()
                        || !compiled.statics.is_empty())
                {
                    options.push(crate::v2::ir::CategoryChoiceOption::Face(Box::new(
                        compiled,
                    )));
                } else {
                    return None;
                }
            }
        }
        return Some(StaticAbility::LegacyPointOptionRow {
            point_cost,
            per_option,
            options,
        });
    }

    // 2. Category choice rows (`Catch of the Day`): `Keyword → ...`, `Size → ...`, `Whenever ~ attacks → ...`
    let lhs_low = lhs.to_ascii_lowercase();
    if lhs_low == "keyword" {
        let raw_opts = split_semicolon_options(rhs);
        if raw_opts.len() < 2 {
            return None;
        }
        let mut options = Vec::with_capacity(raw_opts.len());
        for opt_text in raw_opts {
            let kw = parse_single_keyword_option(opt_text, vocab)?;
            options.push(crate::v2::ir::CategoryChoiceOption::Keyword(kw));
        }
        return Some(StaticAbility::CategoryChoiceRow {
            category: crate::v2::ir::CategoryChoiceKind::Keyword,
            options,
        });
    }
    if lhs_low == "size" {
        let raw_opts = split_semicolon_options(rhs);
        if raw_opts.len() < 2 {
            return None;
        }
        let mut options = Vec::with_capacity(raw_opts.len());
        for opt_text in raw_opts {
            let (p, t) = parse_single_pt_pair(opt_text)?;
            options.push(crate::v2::ir::CategoryChoiceOption::BasePt(p, t));
        }
        return Some(StaticAbility::CategoryChoiceRow {
            category: crate::v2::ir::CategoryChoiceKind::Size,
            options,
        });
    }
    if lhs_low == "whenever ~ attacks" || lhs_low == "whenever this creature attacks" {
        let raw_opts = split_semicolon_options(rhs);
        if raw_opts.len() < 2 {
            return None;
        }
        let mut options = Vec::with_capacity(raw_opts.len());
        for opt_text in raw_opts {
            let effs = parse_effect_body_str(opt_text, vocab).ok()?;
            if effs.is_empty() {
                return None;
            }
            options.push(crate::v2::ir::CategoryChoiceOption::Effects(effs));
        }
        return Some(StaticAbility::CategoryChoiceRow {
            category: crate::v2::ir::CategoryChoiceKind::OnAttack,
            options,
        });
    }

    // 3. Counter-threshold ability row: `<Label> [<N>] → <Face>` (`Vuzzle Spaceship`)
    if let Some((label_part, num_part)) = lhs.rsplit_once(' ') {
        let label = label_part.trim();
        let num_clean = num_part
            .trim()
            .trim_start_matches('[')
            .trim_end_matches(']');
        if !label.is_empty()
            && label
                .chars()
                .all(|c| c.is_ascii_alphabetic() || c == ' ' || c == '-')
            && let Ok(threshold) = num_clean.parse::<u32>()
            && threshold > 0
        {
            let compiled = compile_face_v2(
                FaceInput {
                    name: face_name,
                    type_line,
                    oracle_text: rhs,
                },
                vocab,
            );
            if compiled.is_ok()
                && (!compiled.keywords.is_empty()
                    || !compiled.abilities.is_empty()
                    || !compiled.statics.is_empty())
            {
                return Some(StaticAbility::CounterThresholdAbility {
                    label: label.to_owned(),
                    threshold,
                    face: Box::new(compiled),
                });
            }
        }
    }

    None
}

/// Unwrap `Stage <N> — (<P>/<T>)` parenthesized base P/T before reminder-text stripping
/// so numeric stage stats are preserved while true reminder text is still stripped.
fn unwrap_stage_pt_parens(text: &str) -> String {
    if !text.contains("Stage ") {
        return text.to_owned();
    }
    text.split('\n')
        .map(|raw_line| {
            let trimmed = raw_line.trim();
            if let Some((lhs, rhs)) = trimmed.split_once(" \u{2014} (")
                && lhs
                    .strip_prefix("Stage ")
                    .is_some_and(|n| n.trim().parse::<u8>().is_ok())
                && let Some((pt_str, tail)) = rhs.split_once(')')
                && parse_single_pt_pair(pt_str).is_some()
            {
                if tail.trim().is_empty() {
                    format!("{lhs} \u{2014} {}", pt_str.trim())
                } else {
                    format!("{lhs} \u{2014} {} {}", pt_str.trim(), tail.trim())
                }
            } else {
                raw_line.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Parse a Playtest stage definition row (`Stage <N> — (<P>/<T>) [<abilities>]`, e.g. `Loopy Lobster`).
fn parse_stage_face_line(
    line: &str,
    face_name: &str,
    type_line: &str,
    vocab: &Vocabulary,
) -> Option<StaticAbility> {
    let (lhs, rhs) = line.split_once(" \u{2014} ")?;
    let stage = lhs
        .trim()
        .strip_prefix("Stage ")?
        .trim()
        .parse::<u8>()
        .ok()?;
    if stage == 0 {
        return None;
    }
    let rhs_trimmed = rhs.trim();
    let (pt_str, tail_raw) = if let Some(after_open) = rhs_trimmed.strip_prefix('(') {
        after_open.split_once(')')?
    } else if let Some((pt, tail)) = rhs_trimmed.split_once(' ') {
        (pt, tail)
    } else {
        (rhs_trimmed, "")
    };
    let (power, toughness) = parse_single_pt_pair(pt_str)?;
    let tail = tail_raw.trim();
    let face = if tail.is_empty() {
        CompiledFaceV2::default()
    } else {
        let direct = compile_face_v2(
            FaceInput {
                name: face_name,
                type_line,
                oracle_text: tail,
            },
            vocab,
        );
        let face_non_empty = |f: &CompiledFaceV2| {
            !f.keywords.is_empty()
                || !f.abilities.is_empty()
                || !f.statics.is_empty()
                || !f.replacements.is_empty()
        };
        if direct.is_ok() && face_non_empty(&direct) {
            direct
        } else if tail.contains(". ") {
            let split_lines = tail.replace(". ", "\n");
            let multi = compile_face_v2(
                FaceInput {
                    name: face_name,
                    type_line,
                    oracle_text: &split_lines,
                },
                vocab,
            );
            if multi.is_ok() && face_non_empty(&multi) {
                multi
            } else {
                return None;
            }
        } else {
            return None;
        }
    };
    Some(StaticAbility::StageFace {
        stage,
        power,
        toughness,
        face: Box::new(face),
    })
}

/// Structural parser for Un-set / playtest tabletop honor-system, Pig Latin, interrogative,
/// board-game parody, and two-card split-sentence lines.
///
/// Every tabletop/honor-system construct emits explicit THS IR (`TabletopHonorAction`,
/// `TabletopHonorTrigger`, `TabletopHonorRule`, `TabletopHonorExileHeadCards`,
/// `TabletopHonorWishToHand`) which `v2_lowering` strictly forbids on black-border base formats.
fn try_parse_tabletop_exotic_line(
    line: &str,
    is_spell: bool,
    out: &mut CompiledFaceV2,
    vocab: &Vocabulary,
) -> bool {
    let trimmed = line.trim();
    let low = trimmed.to_ascii_lowercase();

    // 1. Pig Latin keyword (`Oubleday ikestray` -> Double strike)
    if low == "oubleday ikestray" {
        out.keywords.push(crate::v2::ir::KeywordSpec {
            kind: crate::v2::ir::KeywordKind::DoubleStrike,
            param: None,
        });
        return true;
    }

    // 2. Pig Latin verbal-rule trigger (`Enwhay ouyay eakspay ay onnay-igpay-atinlay ordway, acrificesay isthay eaturecray.`)
    if low == "enwhay ouyay eakspay ay onnay-igpay-atinlay ordway, acrificesay isthay eaturecray."
        && let Ok(then_effects) = parse_effect_body_str("sacrifice ~.", vocab)
    {
        out.statics.push(StaticAbility::TabletopHonorTrigger {
            prompt: "You spoke a non-Pig-Latin word".to_owned(),
            any_player_can_trigger: true,
            then_effects,
        });
        return true;
    }

    // 3. Interrogative keyword form (`Did you know ~ has <keyword>?`)
    if let Some(rest) = low
        .strip_prefix("did you know ~ has ")
        .or_else(|| low.strip_prefix("did you know this creature has "))
        && let Some(kw_raw) = rest.strip_suffix('?')
    {
        let kw_str = kw_raw.trim();
        if let Ok(tokens) = tokenize(kw_str) {
            let mut ts = TokenStream::new(kw_str, &tokens, vocab, ParseStage::Effect);
            if let Ok((kws, _)) = parse_keyword_list(&mut ts)
                && !kws.is_empty()
                && ts.is_eof()
            {
                out.keywords.extend(kws);
                return true;
            }
        }
    }

    // 4. Interrogative verbal-challenge trigger (`Are you aware that any time you say something that isn't a question, when a player points out this fact first, they gain control of ~?`)
    if low.starts_with("are you aware that any time you say something that isn't a question, when a player points out this fact first, they gain control of ")
        && low.ends_with('?')
        && let Ok(then_effects) = parse_effect_body_str("that player gains control of ~.", vocab)
    {
        out.statics.push(StaticAbility::TabletopHonorTrigger {
            prompt: "Controller said something that isn't a question".to_owned(),
            any_player_can_trigger: true,
            then_effects,
        });
        return true;
    }

    // 5. Head-balancing card-transformation ETB (`When ~ enters, you gain 7 life. You become a card until you leave your library or that library is shuffled. Put yourself seventh from the top, balancing the cards on top of you on your head.`)
    if (low.starts_with("when ~ enters, you gain 7 life. you become a card until you leave your library or that library is shuffled.")
        || low.starts_with("when this enchantment enters, you gain 7 life. you become a card until you leave your library or that library is shuffled."))
        && low.contains("balancing the cards on top of you on your head")
    {
        let trig_src = "When ~ enters";
        if let Ok(trig_tokens) = tokenize(trig_src) {
            let mut tts = TokenStream::new(trig_src, &trig_tokens, vocab, ParseStage::Trigger);
            if let Ok(trigger) = parse_trigger_header(&mut tts)
                && let Ok(mut body) = parse_effect_body_str("you gain 7 life.", vocab)
            {
                body.push(Effect::TabletopHonorAction {
                    player: PlayerRef::You,
                    prompt: "Become a card in your library seventh from the top, balancing the cards on top of you on your head".to_owned(),
                });
                out.abilities.push(Ability::Triggered { trigger, body });
                return true;
            }
        }
    }

    // 6. Self-draw win trigger (`When you draw yourself, you win the game.`)
    if low == "when you draw yourself, you win the game."
        && let Ok(then_effects) = parse_effect_body_str("you win the game.", vocab)
    {
        out.statics.push(StaticAbility::TabletopHonorTrigger {
            prompt: "You drew yourself from your library".to_owned(),
            any_player_can_trigger: false,
            then_effects,
        });
        return true;
    }

    // 7. Cards-falling-off-head trigger (`When one or more cards fall off your head, exile them and all cards on your head, then sacrifice ~.`)
    if low.starts_with("when one or more cards fall off your head, exile them and all cards on your head, then sacrifice ")
        && let Ok(mut sac_effects) = parse_effect_body_str("sacrifice ~.", vocab)
    {
        let mut then_effects = vec![Effect::TabletopHonorExileHeadCards {
            player: PlayerRef::You,
            max_count: 6,
            prompt: "How many cards were on your head to exile".to_owned(),
        }];
        then_effects.append(&mut sac_effects);
        out.statics.push(StaticAbility::TabletopHonorTrigger {
            prompt: "One or more cards fell off your head".to_owned(),
            any_player_can_trigger: true,
            then_effects,
        });
        return true;
    }

    // 8. Legalistic action-queue upkeep trigger (`Pursuant to subsection 3.1(4) of Richard's Rules of Order, at the beginning of the upkeep of each participant...`)
    // Note: parentheticals like `(4)` and `(hereafter known as "ACTION QUEUE")` are stripped by `strip_reminder_multiline`.
    if low.starts_with("pursuant to subsection 3.1")
        && low.contains("richard's rules of order")
        && low.contains("performs all actions in the sequence of previously added actions")
    {
        let trig_src = "At the beginning of each player's upkeep";
        if let Ok(trig_tokens) = tokenize(trig_src) {
            let mut tts = TokenStream::new(trig_src, &trig_tokens, vocab, ParseStage::Trigger);
            if let Ok(trigger) = parse_trigger_header(&mut tts) {
                out.abilities.push(Ability::Triggered {
                    trigger,
                    body: vec![Effect::TabletopHonorAction {
                        player: PlayerRef::ActivePlayer,
                        prompt: "Perform all actions in the ACTION QUEUE in order, then add another simple physical or verbal action".to_owned(),
                    }],
                });
                return true;
            }
        }
    }

    // 9. Action-queue failure trigger (`When any PLAYER does not perform all the prescribed actions in the correct order, sacrifice ~ and said PLAYER discards their complement of cards in hand...`)
    if low.starts_with("when any player does not perform all the prescribed actions in the correct order, sacrifice ")
        && low.contains("discards their complement of cards in hand")
        && let Ok(then_effects) =
            parse_effect_body_str("sacrifice ~. the active player discards their hand.", vocab)
    {
        out.statics.push(StaticAbility::TabletopHonorTrigger {
            prompt: "A player did not perform all prescribed actions in the correct order"
                .to_owned(),
            any_player_can_trigger: true,
            then_effects,
        });
        return true;
    }

    // 10. Pregame social-media pose action (`Before the game begins, you may post a picture of yourself posing like the art of any Magic card...`)
    if low.starts_with("before the game begins, you may post a picture of yourself posing like the art of any magic card") {
        out.statics.push(StaticAbility::TabletopHonorRule {
            description: trimmed.to_owned(),
        });
        return true;
    }

    // 11. Social-media guess wish-to-hand + exile (`You may reveal a reply posted today with a guess and a card you own from outside the game with the same name as that guess. Put that card into your hand. Exile ~.`)
    if is_spell
        && low.starts_with("you may reveal a reply posted today with a guess and a card you own from outside the game with the same name as that guess. put that card into your hand. exile ")
        && let Ok(mut exile_effects) = parse_effect_body_str("exile ~.", vocab)
    {
        out.spell_effects.push(Effect::TabletopHonorWishToHand {
            player: PlayerRef::You,
            prompt: "Reveal a reply posted today with a guess and a matching card you own from outside the game".to_owned(),
        });
        out.spell_effects.append(&mut exile_effects);
        return true;
    }

    // 12. Parody Euro-board-game keyword & production-phase static rules (`Sinecure`, `odd-numbered ... production phases, you may spend two additional sheep...`)
    if low == "sinecure"
        || (low.starts_with("once on each of your odd-numbered")
            && low.contains("production phases")
            && low.contains("spend two additional sheep when constructing a building"))
    {
        out.statics.push(StaticAbility::TabletopHonorRule {
            description: trimmed.to_owned(),
        });
        return true;
    }

    // 13. Split-sentence two-card paired permanent halves (cast-both requirement, LTB sacrifice, and 3+-blocker evasion).
    if (low.starts_with("you must cast both ") && low.ends_with(" cards to put"))
        || low == "leaves the battlefield, sacrifice the other."
        || (low.contains("onto the battlefield. if one ") && low.ends_with(" card"))
    {
        out.statics.push(StaticAbility::TabletopHonorRule {
            description: trimmed.to_owned(),
        });
        return true;
    }
    if low.ends_with("can't be blocked except by three or") || low == "more creatures." {
        let stat_src = "~ can't be blocked except by three or more creatures.";
        if let Ok(stat_tokens) = tokenize(stat_src) {
            let mut sts = TokenStream::new(stat_src, &stat_tokens, vocab, ParseStage::Static);
            if let Ok(st) = parse_static_ability(&mut sts) {
                out.statics.push(st);
                return true;
            }
        }
    }

    false
}

#[cfg(test)]
mod cleave_ir_tests {
    use super::*;

    #[test]
    fn all_twelve_cleave_cards_emit_lossless_unbracketed_effects() {
        let vocab = Vocabulary::from_creature_members(&[
            "Human".to_string(),
            "Wolf".to_string(),
            "Werewolf".to_string(),
        ]);
        let cards = [
            (
                "Alchemist's Gambit",
                "Sorcery",
                "Cleave {4}{U}{U}{R} (You may cast this spell for its cleave cost. If you do, remove the words in square brackets.)\nTake an extra turn after this one. During that turn, damage can't be prevented. [At the beginning of that turn's end step, you lose the game.]\nExile Alchemist's Gambit.",
            ),
            (
                "Alchemist's Retrieval",
                "Instant",
                "Cleave {1}{U} (You may cast this spell for its cleave cost. If you do, remove the words in square brackets.)\nReturn target nonland permanent [you control] to its owner's hand.",
            ),
            (
                "Dig Up",
                "Sorcery",
                "Cleave {1}{B}{B}{G} (You may cast this spell for its cleave cost. If you do, remove the words in square brackets.)\nSearch your library for a [basic land] card, [reveal it,] put it into your hand, then shuffle.",
            ),
            (
                "Dread Fugue",
                "Sorcery",
                "Cleave {2}{B} (You may cast this spell for its cleave cost. If you do, remove the words in square brackets.)\nTarget player reveals their hand. You choose a nonland card from it [with mana value 2 or less]. That player discards that card.",
            ),
            (
                "Fierce Retribution",
                "Instant",
                "Cleave {5}{W} (You may cast this spell for its cleave cost. If you do, remove the words in square brackets.)\nDestroy target [attacking] creature.",
            ),
            (
                "Inspired Idea",
                "Sorcery",
                "Cleave {3}{U}{U} (You may cast this spell for its cleave cost. If you do, remove the words in square brackets.)\nDraw three cards. [Your maximum hand size is reduced by three for the rest of the game.]",
            ),
            (
                "Lantern Flare",
                "Instant",
                "Cleave {X}{R}{W} (You may cast this spell for its cleave cost. If you do, remove the words in square brackets.)\nLantern Flare deals X damage to target creature or planeswalker and you gain X life. [X is the number of creatures you control.]",
            ),
            (
                "Lunar Rejection",
                "Instant",
                "Cleave {3}{U} (You may cast this spell for its cleave cost. If you do, remove the words in square brackets.)\nReturn target [Wolf or Werewolf] creature to its owner's hand.\nDraw a card.",
            ),
            (
                "Parasitic Grasp",
                "Instant",
                "Cleave {1}{B}{B} (You may cast this spell for its cleave cost. If you do, remove the words in square brackets.)\nParasitic Grasp deals 3 damage to target [Human] creature. You gain 3 life.",
            ),
            (
                "Path of Peril",
                "Sorcery",
                "Cleave {4}{W}{B} (You may cast this spell for its cleave cost. If you do, remove the words in square brackets.)\nDestroy all creatures [with mana value 2 or less].",
            ),
            (
                "Wash Away",
                "Instant",
                "Cleave {1}{U}{U} (You may cast this spell for its cleave cost. If you do, remove the words in square brackets.)\nCounter target spell [that wasn't cast from its owner's hand].",
            ),
            (
                "Winged Portent",
                "Instant",
                "Cleave {4}{G}{U} (You may cast this spell for its cleave cost. If you do, remove the words in square brackets.)\nDraw a card for each creature you control [with flying].",
            ),
        ];
        for (name, type_line, oracle_text) in cards {
            let compiled = compile_face_v2(
                FaceInput {
                    name,
                    type_line,
                    oracle_text,
                },
                &vocab,
            );
            assert!(
                compiled.is_ok(),
                "{name} failed to compile: {:?}",
                compiled.errors
            );
            assert!(
                !compiled.spell_effects.is_empty(),
                "{name} had empty normal spell_effects"
            );
            assert!(
                !compiled.cleave_unbracketed_effects.is_empty(),
                "{name} had empty cleave_unbracketed_effects"
            );
            assert_ne!(
                compiled.spell_effects, compiled.cleave_unbracketed_effects,
                "{name} cleaved effects must differ from normal effects"
            );
        }
    }

    #[test]
    fn normalizes_spaced_hyphens_and_en_dashes_identically_to_em_dashes() {
        let vocab = Vocabulary::from_creature_members(&["Elf".to_string(), "Ooze".to_string()]);

        let case_hyphen = compile_face_v2(
            FaceInput {
                name: "Case of the Keyboard Hyphen",
                type_line: "Enchantment \u{2014} Case",
                oracle_text: "To solve - You control three or more creatures.\nSolved -- Creatures you control have vigilance.",
            },
            &vocab,
        );
        let case_en_dash = compile_face_v2(
            FaceInput {
                name: "Case of the Keyboard Hyphen",
                type_line: "Enchantment \u{2014} Case",
                oracle_text: "To solve \u{2013} You control three or more creatures.\nSolved \u{2013} Creatures you control have vigilance.",
            },
            &vocab,
        );
        let case_em_dash = compile_face_v2(
            FaceInput {
                name: "Case of the Keyboard Hyphen",
                type_line: "Enchantment \u{2014} Case",
                oracle_text: "To solve \u{2014} You control three or more creatures.\nSolved \u{2014} Creatures you control have vigilance.",
            },
            &vocab,
        );

        assert!(
            case_hyphen.is_ok(),
            "hyphen case failed: {:?}",
            case_hyphen.errors
        );
        assert_eq!(case_hyphen.abilities, case_em_dash.abilities);
        assert_eq!(case_en_dash.abilities, case_em_dash.abilities);

        let saga_hyphen = compile_face_v2(
            FaceInput {
                name: "History of Hyphens",
                type_line: "Enchantment \u{2014} Saga",
                oracle_text: "I - Draw a card.\nII \u{2013} Gain 2 life.",
            },
            &vocab,
        );
        let saga_em = compile_face_v2(
            FaceInput {
                name: "History of Hyphens",
                type_line: "Enchantment \u{2014} Saga",
                oracle_text: "I \u{2014} Draw a card.\nII \u{2014} Gain 2 life.",
            },
            &vocab,
        );
        assert!(
            saga_hyphen.is_ok(),
            "hyphen saga failed: {:?}",
            saga_hyphen.errors
        );
        assert_eq!(saga_hyphen.abilities, saga_em.abilities);

        // Preserve non-separator hyphens (-1/-1, hyphenated subtypes, etc.).
        assert_eq!(
            normalize_oracle_punctuation(
                "Target non-Elf creature gets -1/-1 until end of turn.\nChoose one -"
            ),
            "Target non-Elf creature gets -1/-1 until end of turn.\nChoose one \u{2014}"
        );
    }
}
