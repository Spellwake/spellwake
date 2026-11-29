//! Top-level card and face compiler for `v2`.
//!
//! Strips multi-line reminder text, normalizes card self-references to `~`, dispatches each
//! paragraph by syntactic structure (Saga chapters, Planeswalker loyalty, Modal/Spree blocks,
//! Activated abilities, Triggered abilities, Keyword lines, Replacements, Statics, Spell effects),
//! and records every unparsed clause as an explicit fail-closed [`ParseError`].

use crate::ast::{CardTypeMask, ColorMask, CompareOp, ControllerRelation};
use crate::preprocess::{
    BULLET, EM_DASH, normalize_self, split_cost_and_effect, split_loyalty_line, split_saga_line,
    strip_reminder, strip_reminder_multiline,
};
use crate::v2::clause::{parse_effect_body_str, parse_effect_sentence};
use crate::v2::cost::{parse_cost_atom, parse_cost_list};
use crate::v2::filter::{parse_keyword_list, parse_subject_ref};
use crate::v2::ir::{
    Ability, ActivationRestriction, AnaphoraRef, CastPermissionMode, ChoiceCount, ChoiceKind,
    CompiledCardV2, CompiledFaceV2, ConditionExpr, ConditionFlag, Cost, DelayedTriggerKind,
    Duration, Effect, EntryModifiers, FilterFlags, FilterPredicate, KeywordKind, KeywordParam,
    LoyaltyDelta, ManaCost, ManaSymbol, ModalMode, ObjectFilter, ObjectMutation, ObjectStateKind,
    ParseError, ParseStage, PlayerObjectTriggerKind, PlayerRef, Replacement, Span, SpreeMode,
    StaticAbility, StaticFlagKind, StickerPayload, SubjectRef, SubjectTriggerKind, TableRowPayload,
    TargetCount, TokenSpec, TriggerEvent, TriggerSpec, ValueExpr, VarName, ZoneKind, ZoneOwner,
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
    let mut out = CompiledFaceV2 {
        name: face.name.to_string(),
        type_line: face.type_line.to_string(),
        ..CompiledFaceV2::default()
    };
    let is_spell = (face.type_line.contains("Instant") || face.type_line.contains("Sorcery"))
        && !(face.type_line.contains("Creature")
            || face.type_line.contains("Artifact")
            || face.type_line.contains("Enchantment")
            || face.type_line.contains("Land")
            || face.type_line.contains("Planeswalker"));
    let is_saga = face.type_line.contains("Saga");

    let normalized_quotes = face
        .oracle_text
        .replace(['\u{201C}', '\u{201D}'], "\"")
        .replace(['\u{2018}', '\u{2019}'], "'");
    let stripped_full = strip_reminder_multiline(&normalized_quotes);
    let lines: Vec<String> = stripped_full
        .split('\n')
        .map(strip_reminder)
        .filter(|l| !l.is_empty())
        .map(|l| normalize_self_v2(&l, face.name, face.type_line, vocab))
        .collect();

    let mut pending_spell_bind_x: Option<(ValueExpr, String)> = None;
    let mut i = 0;
    while i < lines.len() {
        let raw_line = &lines[i];
        let line_owned = strip_ability_word_prefix(raw_line);
        let line = line_owned.as_str();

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

        // 0b. Die-roll table / Station threshold row (`1-9 | ...`, `20 | ...`, `9+ | Flying`)
        if let Some((min, max, open_ended, rhs_raw)) = split_pipe_table_row(line) {
            let rhs_owned = strip_ability_word_prefix(rhs_raw);
            let rhs = rhs_owned.as_str();
            if is_spell || !open_ended {
                match parse_effect_body_str(rhs, vocab) {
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
                let compiled = compile_face_v2(
                    FaceInput {
                        name: face.name,
                        type_line: face.type_line,
                        oracle_text: rhs,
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
                } else if let Ok(effs) = parse_effect_body_str(rhs, vocab) {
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

        // 0b1. Unbulleted em-dash die-roll table row (`1 — It has base toughness 1...`, `1—9 — ...`)
        if let Some((min, max, rhs)) = split_em_dash_table_row(line)
            && let Ok(effs) = parse_effect_body_str(rhs, vocab)
        {
            out.abilities.push(Ability::TableRow {
                min,
                max: Some(max),
                open_ended: false,
                payload: TableRowPayload::Effects(effs),
            });
            i += 1;
            continue;
        }

        // 0b1b. Infinity-threshold harnessed ability row (`∞ — At the beginning of your upkeep, ...`)
        if let Some(rhs) = line.strip_prefix("\u{221e} \u{2014} ") {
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
                    min: u16::MAX,
                    max: None,
                    open_ended: true,
                    payload: TableRowPayload::Face(Box::new(compiled)),
                });
            } else {
                out.errors.extend(compiled.errors);
            }
            i += 1;
            continue;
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

        // 0d. Attraction Visit / Prize ability rows (`Visit - <effect>`, `Prize - <effect>`)
        if let Some(visit_rhs) = line
            .strip_prefix("Visit \u{2014} ")
            .or_else(|| line.strip_prefix("Prize \u{2014} "))
        {
            let rhs = visit_rhs.trim();
            let next_is_bullet = lines.get(i + 1).is_some_and(|l| l.starts_with(BULLET));
            let visit_trigger = TriggerSpec {
                events: vec![TriggerEvent::StateTrigger {
                    condition: Box::new(ConditionExpr::Compare {
                        lhs: Box::new(ValueExpr::VisitedAttractionsThisTurn),
                        op: CompareOp::Ge,
                        rhs: Box::new(ValueExpr::Const(1)),
                    }),
                }],
                intervening_if: None,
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
                    if let Ok(st) = parse_static_ability(&mut seg_ts) {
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

        // 1b. Modal block (`Choose one -`, `An opponent chooses one -`, `Choose five. ...` followed by bullet lines)
        let next_is_bullet = lines.get(i + 1).is_some_and(|l| l.starts_with(BULLET));
        if let Some(hdr) = parse_modal_header(line, next_is_bullet, vocab) {
            i += 1;
            let start_i = i;
            let modes = collect_modal_modes_with_transform(
                &lines,
                &mut i,
                hdr.bullet_transform.as_ref(),
                vocab,
                &mut out.errors,
            );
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
        if let Some((cost_str, body_str)) = split_cost_and_effect(line) {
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
                            body.retain(|eff| match eff {
                                Effect::Restriction(rs) => {
                                    restrictions.extend(rs.iter().cloned());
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
                match (cost_res, parse_effect_body_str(body_str, vocab)) {
                    (Ok(cost), Ok(mut body)) => {
                        let mut restrictions = Vec::new();
                        body.retain(|eff| match eff {
                            Effect::Restriction(rs) => {
                                restrictions.extend(rs.iter().cloned());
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
                    (Err(e), _) => out.errors.push(e),
                    (_, Err(errs)) => out.errors.extend(errs),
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
                let next_is_bullet = lines.get(i + 1).is_some_and(|l| l.starts_with(BULLET));
                if next_is_bullet
                    && try_compile_triggered_modal(line, &lines, &mut i, vocab, &mut out)
                {
                    continue;
                }
                match parse_triggered_line(line, vocab) {
                    Ok(ab) => {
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
            let bullet_body = strip_bullet_label(raw_bullet);
            let compiled = compile_face_v2(
                FaceInput {
                    name: face.name,
                    type_line: face.type_line,
                    oracle_text: &bullet_body,
                },
                vocab,
            );
            if compiled.is_ok() {
                out.keywords.extend(compiled.keywords);
                out.abilities.extend(compiled.abilities);
                out.spell_effects.extend(compiled.spell_effects);
                out.statics.extend(compiled.statics);
                out.replacements.extend(compiled.replacements);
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
                    } else if let Some(ab) =
                        try_compile_restricted_equip_keyword(&kws, line, &toks[ts.pos..], vocab)
                    {
                        out.abilities.push(ab);
                        i += 1;
                        continue;
                    }
                }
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
            match parse_effect_body_str(line, vocab) {
                Ok(effs) => out.spell_effects.extend(effs),
                Err(errs) => out.errors.extend(errs),
            }
            i += 1;
            continue;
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
                        let zone_cast_triggers =
                            head_st.as_ref().and_then(zone_cast_trigger_events);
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
                            if let Ok(st) = parse_static_ability(&mut sts) {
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
                            if (is_exert_static
                                || zone_cast_triggers.is_some()
                                || can_attach_effects)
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
                                                },
                                                body,
                                            });
                                        } else if let Some(ref events) = zone_cast_triggers {
                                            tail_triggers.push(Ability::Triggered {
                                                trigger: TriggerSpec {
                                                    events: events.clone(),
                                                    intervening_if: None,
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

    out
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

struct BulletTransform {
    subject: SubjectRef,
    duration: Duration,
}

enum ExtraModalEffects {
    Raw(String),
    Parsed(Vec<Effect>),
}

struct ModalHeaderInfo {
    chooser: PlayerRef,
    count: ChoiceCount,
    optional: bool,
    extra_effects: Option<ExtraModalEffects>,
    distinct_target_players: bool,
    at_random: bool,
    bind_x: Option<ValueExpr>,
    conditional_alt: Option<(ConditionExpr, ChoiceCount, bool)>,
    bullet_transform: Option<BulletTransform>,
}

const MODAL_CHOOSER_PREFIXES: &[(&str, PlayerRef, bool)] = &[
    ("an opponent chooses ", PlayerRef::AnyOpponent, false),
    ("target opponent chooses ", PlayerRef::TargetOpponent, false),
    ("target player chooses ", PlayerRef::TargetPlayer, false),
    (
        "defending player chooses ",
        PlayerRef::DefendingPlayer,
        false,
    ),
    ("each player chooses ", PlayerRef::EachPlayer, false),
    ("each opponent chooses ", PlayerRef::EachOpponent, false),
    ("that player chooses ", PlayerRef::ThatPlayer, false),
    ("you may choose ", PlayerRef::You, true),
    ("choose ", PlayerRef::You, false),
];

const MODAL_COUNT_TABLE: &[(&str, ChoiceCount)] = &[
    ("one", ChoiceCount::Exact(1)),
    ("two", ChoiceCount::Exact(2)),
    ("three", ChoiceCount::Exact(3)),
    ("four", ChoiceCount::Exact(4)),
    ("five", ChoiceCount::Exact(5)),
    ("one or both", ChoiceCount::OneOrBoth),
    ("one or more", ChoiceCount::OneOrMore),
    ("up to one", ChoiceCount::UpTo(1)),
    ("up to two", ChoiceCount::UpTo(2)),
    ("up to three", ChoiceCount::UpTo(3)),
    ("up to four", ChoiceCount::UpTo(4)),
    ("up to five", ChoiceCount::UpTo(5)),
    ("up to x", ChoiceCount::VariableX),
    ("x", ChoiceCount::VariableX),
    ("that many", ChoiceCount::VariableX),
    ("any number", ChoiceCount::AnyNumber),
    ("one that hasn't been chosen", ChoiceCount::UniqueOne),
    (
        "one that hasn't been chosen this turn",
        ChoiceCount::UniqueOnePerTurn,
    ),
];

fn parse_simple_modal_core(clause_low: &str) -> Option<(PlayerRef, bool, ChoiceCount, bool)> {
    let (chooser, optional, prefix_len) = MODAL_CHOOSER_PREFIXES
        .iter()
        .find_map(|&(pfx, p, opt)| clause_low.starts_with(pfx).then_some((p, opt, pfx.len())))?;
    let core = clause_low[prefix_len..].trim();
    if let Some(core_base) = core.strip_suffix(" at random") {
        let c = MODAL_COUNT_TABLE
            .iter()
            .find_map(|(k, c)| (*k == core_base.trim()).then_some(*c))?;
        Some((chooser, optional, c, true))
    } else {
        let c = MODAL_COUNT_TABLE
            .iter()
            .find_map(|(k, c)| (*k == core).then_some(*c))?;
        Some((chooser, optional, c, false))
    }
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

fn parse_modal_bullet_transform(raw: &str, vocab: &Vocabulary) -> Option<BulletTransform> {
    let trimmed = raw.trim().trim_end_matches('.').trim();
    let toks = tokenize(trimmed).ok()?;
    let mut ts = TokenStream::new(trimmed, &toks, vocab, ParseStage::Effect);
    let mut duration = None;
    if ts.eat_phrase(&["until", "end", "of", "turn"]) {
        let _ = ts.eat_comma();
        duration = Some(Duration::UntilEndOfTurn);
    }
    let subject = parse_subject_ref(&mut ts).ok()?;
    if !ts.eat_phrase(&["has", "that", "base", "power", "and", "toughness"])
        || !ts.eat_comma()
        || !ts.eat_phrase(&["becomes", "that", "creature", "type"])
        || !ts.eat_comma()
        || !ts.eat_phrase(&["and", "gains", "that", "ability"])
    {
        return None;
    }
    if duration.is_none() && ts.eat_phrase(&["until", "end", "of", "turn"]) {
        duration = Some(Duration::UntilEndOfTurn);
    }
    let _ = ts.eat_period();
    if !ts.is_eof() {
        return None;
    }
    Some(BulletTransform {
        subject,
        duration: duration.unwrap_or(Duration::Permanent),
    })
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
        let first_low = first_sent.trim().to_ascii_lowercase();
        let second_trimmed = second_sent.trim().trim_end_matches('.').trim();
        let second_low = second_trimmed.to_ascii_lowercase();
        if second_low == "you may choose the same mode more than once" {
            if let Some(count) = match first_low.as_str() {
                "choose two" => Some(ChoiceCount::Repeatable(2)),
                "choose three" => Some(ChoiceCount::Repeatable(3)),
                "choose four" => Some(ChoiceCount::Repeatable(4)),
                "choose five" => Some(ChoiceCount::Repeatable(5)),
                "choose x" => Some(ChoiceCount::RepeatableX),
                _ => None,
            } {
                return Some(ModalHeaderInfo {
                    chooser: PlayerRef::You,
                    count,
                    optional: false,
                    extra_effects: None,
                    distinct_target_players: false,
                    at_random: false,
                    bind_x: None,
                    conditional_alt: None,
                    bullet_transform: None,
                });
            }
            if let Some((chooser, optional, count, at_random)) = parse_simple_modal_core(&first_low)
                && matches!(count, ChoiceCount::UpTo(_) | ChoiceCount::VariableX)
            {
                return Some(ModalHeaderInfo {
                    chooser,
                    count,
                    optional,
                    extra_effects: Some(ExtraModalEffects::Raw(second_trimmed.to_string())),
                    distinct_target_players: false,
                    at_random,
                    bind_x: None,
                    conditional_alt: None,
                    bullet_transform: None,
                });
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
                extra_effects: None,
                distinct_target_players: false,
                at_random: false,
                bind_x: None,
                conditional_alt: None,
                bullet_transform: None,
            });
        }
        if second_low == "each mode must target a different player"
            || second_low == "each mode must target a different opponent"
        {
            let (chooser, optional, count, at_random) = parse_simple_modal_core(&first_low)?;
            return Some(ModalHeaderInfo {
                chooser,
                count,
                optional,
                extra_effects: None,
                distinct_target_players: true,
                at_random,
                bind_x: None,
                conditional_alt: None,
                bullet_transform: None,
            });
        }
        if second_low.starts_with("activate only") {
            let (chooser, optional, count, at_random) = parse_simple_modal_core(&first_low)?;
            return Some(ModalHeaderInfo {
                chooser,
                count,
                optional,
                extra_effects: Some(ExtraModalEffects::Raw(second_sent.trim().to_string())),
                distinct_target_players: false,
                at_random,
                bind_x: None,
                conditional_alt: None,
                bullet_transform: None,
            });
        }
        if second_low.starts_with("x is ")
            && let Some((chooser, optional, count, at_random)) = parse_simple_modal_core(&first_low)
            && let Some(val) = parse_modal_value_expr(&second_trimmed[5..], vocab)
        {
            return Some(ModalHeaderInfo {
                chooser,
                count,
                optional,
                extra_effects: None,
                distinct_target_players: false,
                at_random,
                bind_x: Some(val),
                conditional_alt: None,
                bullet_transform: None,
            });
        }
        if second_low.starts_with("if ")
            && let Some((chooser, optional, count, at_random)) = parse_simple_modal_core(&first_low)
        {
            let alt_spec = if let Some(cond_low_end) = second_low
                .strip_suffix(", you may choose both instead")
                .or_else(|| second_low.strip_suffix(", you may choose two instead"))
            {
                Some((cond_low_end.len(), ChoiceCount::OneOrBoth, false))
            } else if let Some(cond_low_end) = second_low
                .strip_suffix(", choose both instead")
                .or_else(|| second_low.strip_suffix(", choose two instead"))
            {
                Some((cond_low_end.len(), ChoiceCount::Exact(2), false))
            } else {
                second_low
                    .strip_suffix(", you choose one instead")
                    .map(|cond_low_end| (cond_low_end.len(), ChoiceCount::Exact(1), false))
            };
            if let Some((cond_end, alt_count, alt_random)) = alt_spec
                && cond_end > 3
                && let Some(cond) = parse_modal_condition(&second_trimmed[3..cond_end], vocab)
            {
                return Some(ModalHeaderInfo {
                    chooser,
                    count,
                    optional,
                    extra_effects: None,
                    distinct_target_players: false,
                    at_random,
                    bind_x: None,
                    conditional_alt: Some((cond, alt_count, alt_random)),
                    bullet_transform: None,
                });
            }
        }
        if allow_no_dash
            && let Some((chooser, optional, count, at_random)) = parse_simple_modal_core(&first_low)
        {
            if second_low == "create a creature token with those characteristics" {
                return Some(ModalHeaderInfo {
                    chooser,
                    count,
                    optional,
                    extra_effects: None,
                    distinct_target_players: false,
                    at_random,
                    bind_x: None,
                    conditional_alt: None,
                    bullet_transform: None,
                });
            }
            if let Some(bt) = parse_modal_bullet_transform(second_trimmed, vocab) {
                return Some(ModalHeaderInfo {
                    chooser,
                    count,
                    optional,
                    extra_effects: None,
                    distinct_target_players: false,
                    at_random,
                    bind_x: None,
                    conditional_alt: None,
                    bullet_transform: Some(bt),
                });
            }
            if !second_trimmed.is_empty()
                && let Ok(effs) = parse_effect_body_str(second_trimmed, vocab)
            {
                return Some(ModalHeaderInfo {
                    chooser,
                    count,
                    optional,
                    extra_effects: Some(ExtraModalEffects::Parsed(effs)),
                    distinct_target_players: false,
                    at_random,
                    bind_x: None,
                    conditional_alt: None,
                    bullet_transform: None,
                });
            }
        }
        return None;
    }
    let first_low = head_low;
    let (chooser, optional, prefix_len) = MODAL_CHOOSER_PREFIXES
        .iter()
        .find_map(|&(pfx, p, opt)| first_low.starts_with(pfx).then_some((p, opt, pfx.len())))?;
    let rest_raw = head[prefix_len..].trim();
    let rest_low = rest_raw.to_ascii_lowercase();
    if let Some(where_idx) = rest_low.find(", where x is ") {
        let core = rest_low[..where_idx].trim();
        let val_str = rest_raw[where_idx + ", where x is ".len()..].trim();
        if core == "up to x" {
            return None;
        }
        let count = MODAL_COUNT_TABLE
            .iter()
            .find_map(|(k, c)| (*k == core).then_some(*c))?;
        let val = parse_modal_value_expr(val_str, vocab)?;
        return Some(ModalHeaderInfo {
            chooser,
            count,
            optional,
            extra_effects: None,
            distinct_target_players: false,
            at_random: false,
            bind_x: Some(val),
            conditional_alt: None,
            bullet_transform: None,
        });
    }
    let (core, extra_effects) = if let Some(and_idx) = rest_low.find(" and ") {
        let after = rest_raw[and_idx + 5..].trim();
        let extra = (!after.is_empty()).then(|| ExtraModalEffects::Raw(after.to_string()));
        (rest_low[..and_idx].trim(), extra)
    } else {
        (rest_low.as_str(), None)
    };
    let (count, at_random) = if let Some(core_base) = core.strip_suffix(" at random") {
        let c = MODAL_COUNT_TABLE
            .iter()
            .find_map(|(k, c)| (*k == core_base.trim()).then_some(*c))?;
        (c, true)
    } else {
        let c = MODAL_COUNT_TABLE
            .iter()
            .find_map(|(k, c)| (*k == core).then_some(*c))?;
        (c, false)
    };
    Some(ModalHeaderInfo {
        chooser,
        count,
        optional,
        extra_effects,
        distinct_target_players: false,
        at_random,
        bind_x: None,
        conditional_alt: None,
        bullet_transform: None,
    })
}

enum ReflexiveModalHeader {
    WhenYouDo,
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
        if header_part.eq_ignore_ascii_case("when you do") {
            return Some((pre_str, ReflexiveModalHeader::WhenYouDo, hdr));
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

fn try_compile_triggered_modal(
    line: &str,
    lines: &[String],
    i: &mut usize,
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

    if let Some(hdr) = parse_modal_header(rest, true, vocab) {
        *i += 1;
        let start_i = *i;
        let modes = collect_modal_modes(lines, i, vocab, &mut out.errors);
        if modes.is_empty() {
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

    // Conditional modal trigger (`Whenever ..., if <cond>, choose one -`)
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
                    let start_i = *i;
                    let modes = collect_modal_modes(lines, i, vocab, &mut out.errors);
                    if modes.is_empty() {
                        if *i == start_i {
                            out.errors.push(make_parse_error(
                                line.len(),
                                ParseStage::Effect,
                                "modal trigger with zero modes",
                                line,
                            ));
                        }
                    } else {
                        let modal_body = build_modal_effects(hdr, modes, vocab, &mut out.errors);
                        out.abilities.push(Ability::Triggered {
                            trigger,
                            body: vec![Effect::BranchCondition {
                                condition: cond,
                                then_body: modal_body,
                                else_body: Vec::new(),
                            }],
                        });
                    }
                    return true;
                }
            }
        }
    }

    if let Some((pre_str, reflex_hdr, hdr)) = split_reflexive_modal(rest, vocab) {
        *i += 1;
        let start_i = *i;
        let modes = collect_modal_modes(lines, i, vocab, &mut out.errors);
        match parse_effect_body_str(pre_str, vocab) {
            Ok(mut body) if !modes.is_empty() => {
                let reflex_body = build_modal_effects(hdr, modes, vocab, &mut out.errors);
                match reflex_hdr {
                    ReflexiveModalHeader::WhenYouDo => {
                        body.push(Effect::ReflexiveTrigger(reflex_body));
                    }
                    ReflexiveModalHeader::DelayedEvent(delayed_trig) => {
                        body.push(Effect::DelayedTrigger {
                            trigger: DelayedTriggerKind::Event(delayed_trig),
                            body: reflex_body,
                        });
                    }
                }
                out.abilities.push(Ability::Triggered { trigger, body });
            }
            Ok(_) if *i == start_i => out.errors.push(make_parse_error(
                line.len(),
                ParseStage::Effect,
                "modal trigger with zero modes",
                line,
            )),
            Ok(_) => {}
            Err(errs) => out.errors.extend(errs),
        }
        return true;
    }

    // Trigger with leading effect sentence(s) followed by a modal choice (`When ..., <eff>. Choose one -`)
    if let Some(dot_idx) = rest.rfind(". ") {
        let pre_str = rest[..dot_idx].trim();
        let modal_str = rest[dot_idx + 2..].trim();
        if !pre_str.is_empty()
            && let Some(hdr) = parse_modal_header(modal_str, true, vocab)
            && let Ok(mut body) = parse_effect_body_str(pre_str, vocab)
        {
            *i += 1;
            let start_i = *i;
            let modes = collect_modal_modes(lines, i, vocab, &mut out.errors);
            if modes.is_empty() {
                if *i == start_i {
                    out.errors.push(make_parse_error(
                        line.len(),
                        ParseStage::Effect,
                        "modal trigger with zero modes",
                        line,
                    ));
                }
            } else {
                body.extend(build_modal_effects(hdr, modes, vocab, &mut out.errors));
                out.abilities.push(Ability::Triggered { trigger, body });
            }
            return true;
        }
    }

    false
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

fn zone_cast_trigger_events(st: &StaticAbility) -> Option<Vec<TriggerEvent>> {
    match st {
        StaticAbility::ZoneCastPermission {
            player,
            filter,
            zone,
            mode,
            ..
        } => {
            let from_outside_hand = zone.is_some_and(|z| z.zone != ZoneKind::Hand);
            let mut evs = Vec::new();
            let allows_lands = matches!(mode, CastPermissionMode::PlayFromZone { lands: true, .. })
                || filter.as_ref().is_some_and(|f| {
                    (f.any_types.0 & CardTypeMask::LAND.0) != 0
                        || (f.all_types.0 & CardTypeMask::LAND.0) != 0
                });
            let allows_spells = matches!(
                mode,
                CastPermissionMode::PlayFromZone { spells: true, .. }
                    | CastPermissionMode::CastFromZone
                    | CastPermissionMode::OncePerTurn { .. }
            ) || filter.as_ref().is_some_and(|f| f.any_spell);
            if allows_lands {
                let land_filter = if allows_spells {
                    let mut f = filter.clone().unwrap_or_default();
                    if f.any_types.is_empty() && f.all_types.is_empty() {
                        f.any_types = CardTypeMask::LAND;
                    }
                    Some(f)
                } else {
                    filter.clone()
                };
                evs.push(TriggerEvent::PlayerObjectEvent {
                    player: *player,
                    kind: PlayerObjectTriggerKind::CardPlayed,
                    filter: land_filter,
                });
            }
            if allows_spells || evs.is_empty() {
                let spell_filter = if allows_lands {
                    let mut f = filter.clone().unwrap_or_default();
                    if f.any_types.is_empty() && f.all_types.is_empty() {
                        f.any_spell = true;
                    }
                    Some(f)
                } else {
                    filter.clone()
                };
                evs.push(TriggerEvent::SpellCast {
                    caster: *player,
                    spell: spell_filter,
                    from_outside_hand,
                });
            }
            Some(evs)
        }
        StaticAbility::Compound(parts) => {
            let mut evs = Vec::new();
            for p in parts {
                if matches!(p, StaticAbility::FilterRule { .. }) {
                    continue;
                }
                evs.extend(zone_cast_trigger_events(p)?);
            }
            (!evs.is_empty()).then_some(evs)
        }
        StaticAbility::Conditional { inner, .. } => zone_cast_trigger_events(inner),
        _ => None,
    }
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
    at_random: bool,
    modes: Vec<ModalMode>,
) -> Vec<Effect> {
    let prompt = Effect::PromptChoice {
        chooser,
        kind: ChoiceKind::Modal { count, modes },
    };
    let mut branch = vec![if optional {
        Effect::Optional {
            actor: chooser,
            body: vec![prompt],
        }
    } else {
        prompt
    }];
    if at_random {
        branch.push(Effect::Restriction(vec![ActivationRestriction::OnlyIf(
            Box::new(ConditionExpr::SubjectMatches {
                subject: Box::new(SubjectRef::SelfObject),
                filter: Box::new(ObjectFilter {
                    flags: FilterFlags::AT_RANDOM,
                    ..Default::default()
                }),
            }),
        )]));
    }
    branch
}

fn build_modal_effects(
    hdr: ModalHeaderInfo,
    modes: Vec<ModalMode>,
    vocab: &Vocabulary,
    errors: &mut Vec<ParseError>,
) -> Vec<Effect> {
    let mut body = if let Some((cond, alt_count, alt_random)) = hdr.conditional_alt {
        let then_body =
            build_modal_choice_branch(hdr.chooser, alt_count, false, alt_random, modes.clone());
        let else_body =
            build_modal_choice_branch(hdr.chooser, hdr.count, hdr.optional, hdr.at_random, modes);
        vec![Effect::BranchCondition {
            condition: cond,
            then_body,
            else_body,
        }]
    } else {
        build_modal_choice_branch(hdr.chooser, hdr.count, hdr.optional, hdr.at_random, modes)
    };
    if hdr.distinct_target_players {
        body.push(Effect::Restriction(vec![ActivationRestriction::OnlyIf(
            Box::new(ConditionExpr::SubjectState {
                subject: Box::new(SubjectRef::Player(PlayerRef::EachOtherPlayer)),
                state: ObjectStateKind::Paired,
            }),
        )]));
    }
    if let Some(extra) = hdr.extra_effects {
        match extra {
            ExtraModalEffects::Parsed(effs) => body.extend(effs),
            ExtraModalEffects::Raw(raw) => match parse_effect_body_str(&raw, vocab) {
                Ok(effs) => body.extend(effs),
                Err(errs) => errors.extend(errs),
            },
        }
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
    collect_modal_modes_with_transform(lines, i, None, vocab, errors)
}

fn collect_modal_modes_with_transform(
    lines: &[String],
    i: &mut usize,
    transform: Option<&BulletTransform>,
    vocab: &Vocabulary,
    errors: &mut Vec<ParseError>,
) -> Vec<ModalMode> {
    let mut modes = Vec::new();
    while *i < lines.len() && lines[*i].starts_with(BULLET) {
        let raw_mode = lines[*i].trim_start_matches(BULLET).trim();
        let res = if let Some(bt) = transform {
            parse_modal_transform_bullet(raw_mode, bt, vocab)
        } else {
            parse_modal_mode_body(raw_mode, vocab)
        };
        match res {
            Ok(body) => modes.push(ModalMode { body }),
            Err(errs) => errors.extend(errs),
        }
        *i += 1;
    }
    modes
}

fn parse_modal_transform_bullet(
    raw_mode: &str,
    bt: &BulletTransform,
    vocab: &Vocabulary,
) -> Result<Vec<Effect>, Vec<ParseError>> {
    let mode_clean = strip_bullet_label(raw_mode);
    if let Some(spec) = parse_characteristic_bullet_spec(&mode_clean, vocab)
        && spec.abilities.is_empty()
        && spec.colors.is_empty()
    {
        return Ok(vec![Effect::MutateObject {
            subject: bt.subject.clone(),
            mutation: ObjectMutation::BecomeCreatureTypes {
                subtypes: spec.subtypes,
                add_types: CardTypeMask::CREATURE,
                keep_existing_types: false,
                base_pt: Some((spec.power, spec.toughness)),
                keywords: spec.keywords,
            },
            duration: bt.duration.clone(),
        }]);
    }
    parse_modal_mode_body(raw_mode, vocab)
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

fn try_compile_restricted_equip_keyword(
    kws: &[crate::v2::ir::KeywordSpec],
    line: &str,
    tail_toks: &[crate::v2::lexer::Token<'_>],
    vocab: &Vocabulary,
) -> Option<Ability> {
    if kws.len() != 1 || kws[0].kind != KeywordKind::Equip {
        return None;
    }
    let (cost, target_filter) = match kws[0].param.as_ref()? {
        KeywordParam::Cost(cost) => (
            cost.clone(),
            ObjectFilter {
                any_types: CardTypeMask::CREATURE,
                controller: Some(ControllerRelation::You),
                ..Default::default()
            },
        ),
        KeywordParam::FilterAndCost(flt, cost) => {
            let mut f = (**flt).clone();
            if f.all_types.is_empty() && f.any_types.is_empty() {
                f.any_types = CardTypeMask::CREATURE;
            }
            if f.controller.is_none() {
                f.controller = Some(ControllerRelation::You);
            }
            (cost.clone(), f)
        }
        _ => return None,
    };
    let mut eff_ts = TokenStream::new(line, tail_toks, vocab, ParseStage::Effect);
    let effs = parse_effect_sentence(&mut eff_ts).ok()?;
    let _ = eff_ts.eat_period();
    if !eff_ts.is_eof() || effs.len() != 1 {
        return None;
    }
    let Effect::Restriction(extra_rs) = &effs[0] else {
        return None;
    };
    let mut restrictions = vec![ActivationRestriction::AsSorcery];
    for r in extra_rs {
        if !restrictions.contains(r) {
            restrictions.push(r.clone());
        }
    }
    Some(Ability::Activated {
        cost,
        body: vec![Effect::MutateObject {
            subject: SubjectRef::SelfObject,
            mutation: ObjectMutation::AttachTo(Box::new(SubjectRef::TargetObject {
                filter: Box::new(target_filter),
                count: TargetCount::Exact(1),
                another: false,
            })),
            duration: Duration::Permanent,
        }],
        restrictions,
    })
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

fn strip_bullet_label(raw: &str) -> String {
    if let Some(after) = raw.strip_prefix("~ \u{2014} ") {
        return after.trim().to_string();
    }
    strip_ability_word_prefix(raw)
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
            card_types: CardTypeMask::CREATURE,
            subtypes: spec.subtypes,
            keywords: spec.keywords,
            abilities: spec.abilities,
        },
        modifiers: EntryModifiers::default(),
    }])
}

/// Strip CR 207.2c flavor-only ability word prefix (`Landfall`, `Threshold`, `Channel`,
/// `Heroic`) while preserving modal, saga, spree, case, attraction, and sticker lines.
fn strip_ability_word_prefix(line: &str) -> String {
    let Some((prefix, rest)) = line.split_once(" \u{2014} ") else {
        return line.to_string();
    };
    let p = prefix.trim();
    if p.is_empty() || p.len() > 50 || p.contains('{') || p.contains('+') {
        return line.to_string();
    }
    let low = p.to_ascii_lowercase();
    // Preserve structural em-dash headers (modal, saga, case, attraction, villainous choice)
    if low.starts_with("choose ")
        || low.contains("villainous choice")
        || matches!(
            low.as_str(),
            "i" | "ii" | "iii" | "iv" | "v" | "vi" | "to solve" | "solved" | "visit" | "prize"
        )
        || low.contains("i, ")
    {
        return line.to_string();
    }
    // Only strip recognized CR 207.2c ability words (all words alphanumeric/hyphen/quote/bang/tilde, <= 7 words)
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
    if words.len() <= 7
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
    for sep in ["\u{2014}", "\u{2013}", "-"] {
        if let Some((a, b)) = h.split_once(sep) {
            let min = a.trim().parse::<u16>().ok()?;
            let max = b.trim().parse::<u16>().ok()?;
            return (max >= min).then_some((min, max, rhs.trim()));
        }
    }
    let min = h.parse::<u16>().ok()?;
    Some((min, min, rhs.trim()))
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
    let trigger = parse_trigger_header(&mut ts).map_err(|e| vec![e])?;
    if !ts.eat_comma() {
        return Err(vec![ts.err("expected `,` after trigger header")]);
    }
    let body_str = ts
        .peek()
        .map_or("", |t| line.get(t.span.start..).unwrap_or(""))
        .trim();
    if body_str.is_empty() {
        return Err(vec![ts.err("expected effect body after trigger header")]);
    }
    let body = parse_effect_body_str(body_str, vocab)?;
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
