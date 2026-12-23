//! Strictly-typed [`Replacement`] parser for `v2`.

mod if_would;
mod if_would_ext;

use crate::v2::clause::parse_effect_sentence;
use crate::v2::filter::{parse_counter_kind, parse_object_filter, parse_subject_ref};
use crate::v2::ir::{
    DamageReplacement, ObjectFilter, PlayerObjectTriggerKind, PlayerRef, PlayerTriggerKind,
    Replacement, ReplacementRuleKind, SubjectRef, TriggerEvent, ValueExpr,
};
use crate::v2::parser::{PResult, TokenStream, opt, try_parse};
use crate::v2::static_ability::cond_ext::{parse_static_condition, parse_static_value_expr};
use crate::v2::value::parse_value_expr;

pub(super) fn wrap_while_cond(
    while_cond: Option<crate::v2::ir::ConditionExpr>,
    inner: Replacement,
) -> Replacement {
    match while_cond {
        Some(condition) => Replacement::ConditionalEnters {
            condition,
            inner: Box::new(inner),
        },
        None => inner,
    }
}

pub(super) fn eat_period_eof(ts: &mut TokenStream<'_>) -> bool {
    let _ = ts.eat_period();
    ts.is_eof()
}

pub(super) fn parse_effect_sentences_commit(
    ts: &mut TokenStream<'_>,
) -> Option<Vec<crate::v2::ir::Effect>> {
    let cp = ts.checkpoint();
    let mut out = Vec::new();
    while !ts.is_eof() {
        let start = ts.pos;
        let mut end = start;
        while end < ts.tokens.len()
            && !matches!(ts.tokens[end].kind, crate::v2::lexer::TokenKind::Period)
        {
            end += 1;
        }
        if end == start {
            let _ = ts.eat_period();
            continue;
        }
        let mut sub = ts.sub_stream(&ts.tokens[start..end], crate::v2::ir::ParseStage::Effect);
        if let Ok(effs) = parse_effect_sentence(&mut sub)
            && sub.is_eof()
        {
            out.extend(effs);
            ts.commit_substream_eof(end, &sub);
            let _ = ts.eat_period();
        } else {
            // Support `If you can't, <eff>` (`Nefarious Lich`)
            let mut sub2 = ts.sub_stream(&ts.tokens[start..end], crate::v2::ir::ParseStage::Effect);
            if sub2.eat_phrase(&["if", "you", "can't"])
                && sub2.eat_comma()
                && let Ok(effs) = parse_effect_sentence(&mut sub2)
                && !effs.is_empty()
                && sub2.is_eof()
            {
                out.push(crate::v2::ir::Effect::IfPrevious {
                    succeeded: false,
                    body: effs,
                });
                ts.commit_substream_eof(end, &sub2);
                let _ = ts.eat_period();
            } else {
                ts.restore(cp);
                return None;
            }
        }
    }
    if out.is_empty() {
        ts.restore(cp);
        return None;
    }
    Some(out)
}

fn grant_self_as_enters(compiled: crate::v2::ir::CompiledFaceV2) -> Replacement {
    Replacement::AsEnters(vec![crate::v2::ir::Effect::ApplyContinuous {
        effect: Box::new(crate::v2::ir::StaticAbility::GrantAbility {
            subject: SubjectRef::SelfObject,
            ability: Box::new(compiled),
            condition: None,
        }),
        duration: crate::v2::ir::Duration::Permanent,
    }])
}

pub(super) fn wrap_optional(
    optional: bool,
    body: Vec<crate::v2::ir::Effect>,
) -> Vec<crate::v2::ir::Effect> {
    if optional {
        vec![crate::v2::ir::Effect::Optional {
            actor: PlayerRef::You,
            body,
        }]
    } else {
        body
    }
}

pub(super) fn parse_possessive_player_control(ts: &mut TokenStream<'_>) -> PResult<PlayerRef> {
    const TABLE: &[(&[&str], PlayerRef)] = &[
        (&["your", "control"], PlayerRef::You),
        (&["an", "opponent's", "control"], PlayerRef::AnyOpponent),
        (&["your", "opponents'", "control"], PlayerRef::EachOpponent),
        (&["each", "opponent's", "control"], PlayerRef::EachOpponent),
        (&["opponents'", "control"], PlayerRef::EachOpponent),
        (&["each", "player's", "control"], PlayerRef::EachPlayer),
        (&["a", "player's", "control"], PlayerRef::EachPlayer),
        (&["players'", "control"], PlayerRef::EachPlayer),
        (&["that", "player's", "control"], PlayerRef::ThatPlayer),
        (&["their", "control"], PlayerRef::ThatPlayer),
        (
            &["target", "opponent's", "control"],
            PlayerRef::TargetOpponent,
        ),
        (&["target", "player's", "control"], PlayerRef::TargetPlayer),
    ];
    for &(phrase, player) in TABLE {
        if ts.eat_phrase(phrase) {
            return Ok(player);
        }
    }
    Err(ts.err("expected `<player>'s control`"))
}

pub(super) fn parse_die_sides_word(ts: &mut TokenStream<'_>) -> Option<u8> {
    let w = ts.peek_word()?;
    let low = w.to_ascii_lowercase();
    let stem = low.strip_suffix("-sided")?;
    let sides = match stem {
        "four" | "4" => 4,
        "six" | "6" => 6,
        "eight" | "8" => 8,
        "ten" | "10" => 10,
        "twelve" | "12" => 12,
        "twenty" | "20" => 20,
        _ => stem.parse::<u8>().ok()?,
    };
    ts.next_word();
    Some(sides)
}

fn parse_ordinal_index(ts: &mut TokenStream<'_>) -> Option<u8> {
    let w = ts.peek_word()?;
    let idx = match w.to_ascii_lowercase().as_str() {
        "first" | "1st" => 1,
        "second" | "2nd" => 2,
        "third" | "3rd" => 3,
        "fourth" | "4th" => 4,
        _ => return None,
    };
    ts.next_word();
    Some(idx)
}

fn compile_quoted_copy_ability(
    ts: &TokenStream<'_>,
    quoted: &str,
) -> Option<crate::v2::ir::CompiledFaceV2> {
    let tokens = crate::v2::lexer::tokenize(quoted).ok()?;
    let mut sub = TokenStream::new(
        quoted,
        &tokens,
        ts.vocab,
        crate::v2::ir::ParseStage::Trigger,
    );
    let trigger = try_parse(&mut sub, crate::v2::trigger::parse_trigger_header).ok()?;
    if !sub.eat_comma() {
        return None;
    }
    let optional = sub.eat_phrase(&["you", "may", "have"]);
    let subject = try_parse(&mut sub, parse_subject_ref).ok()?;
    if !sub.eat_phrase(&["become", "a", "copy", "of"]) {
        return None;
    }
    let source = try_parse(&mut sub, parse_subject_ref).ok()?;
    let mut exceptions = crate::v2::clause::tokens::parse_copy_exceptions(&mut sub);
    parse_extended_copy_exceptions(&mut sub, &mut exceptions);
    if !eat_period_eof(&mut sub) {
        return None;
    }
    let copy_eff = crate::v2::ir::Effect::MutateObject {
        subject,
        mutation: crate::v2::ir::ObjectMutation::BecomeCopy {
            source: Box::new(source),
            exceptions,
        },
        duration: crate::v2::ir::Duration::Permanent,
    };
    let body = wrap_optional(optional, vec![copy_eff]);
    Some(crate::v2::ir::CompiledFaceV2 {
        abilities: vec![crate::v2::ir::Ability::Triggered { trigger, body }],
        ..Default::default()
    })
}

fn parse_single_extended_copy_exception(
    ts: &mut TokenStream<'_>,
) -> Option<crate::v2::ir::CopyException> {
    use crate::v2::ir::CopyException;
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["its", "name", "is"])
        && let Some(name) = crate::v2::static_ability::cond_ext::parse_card_name_words(ts)
    {
        return Some(CopyException::SetName(name));
    }
    ts.restore(cp);
    if ts.eat_any_phrase(&[&["it", "isn't", "legendary"], &["it's", "not", "legendary"]]) {
        return Some(CopyException::NotLegendary);
    }
    ts.restore(cp);
    if ts.eat_any_phrase(&[&["it", "isn't"], &["it's", "not"], &["it", "loses"]]) {
        let _ = ts.eat_any_word(&["a", "an"]);
        let mut removed = Vec::new();
        while let Some(w) = ts.peek_word() {
            let low = w.to_ascii_lowercase();
            if let Some(sub) = ts.vocab.lookup_subtype(&low) {
                ts.next_word();
                removed.push(sub.to_string());
                let _ = ts.eat_any_word(&["or", "and"]);
                let _ = ts.eat_any_word(&["a", "an"]);
            } else {
                break;
            }
        }
        if !removed.is_empty() {
            return Some(CopyException::RemoveSubtypes(removed));
        }
    }
    ts.restore(cp);
    if ts.eat_phrase(&["it", "keeps", "its", "name"]) {
        return Some(CopyException::KeepOwnName);
    }
    ts.restore(cp);
    if ts.eat_phrase(&["it", "has", "this", "ability"]) {
        return Some(CopyException::HasThisAbility);
    }
    ts.restore(cp);
    // `[it] doesn't copy (that creature's|that permanent's|that card's|its) color(s)`
    {
        let _ = ts.eat_word("it");
        if ts.eat_phrase(&["doesn't", "copy"])
            && ts.eat_any_phrase(&[
                &["that", "creature's"],
                &["that", "permanent's"],
                &["that", "card's"],
                &["its"],
            ])
            && ts.eat_any_word(&["color", "colors"])
        {
            return Some(CopyException::DontCopyColor);
        }
    }
    ts.restore(cp);
    // `its power and toughness are equal to ~'s power and toughness`
    if ts.eat_phrase(&["its", "power", "and", "toughness", "are", "equal", "to"])
        && matches!(try_parse(ts, parse_subject_ref), Ok(SubjectRef::SelfObject))
        && ts.eat_phrase(&["'s", "power", "and", "toughness"])
    {
        return Some(CopyException::KeepSelfPowerToughness);
    }
    ts.restore(cp);
    // `their/its power is half <stat_val> and their/its toughness is half <stat_val>[. Round up each time]`
    if ts.eat_any_word(&["their", "its"])
        && ts.eat_phrase(&["power", "is", "half"])
        && matches!(
            try_parse(ts, parse_value_expr),
            Ok(ValueExpr::ObjectStat {
                stat: crate::ast::StatKind::Power,
                ..
            })
        )
        && ts.eat_word("and")
        && ts.eat_any_word(&["their", "its"])
        && ts.eat_phrase(&["toughness", "is", "half"])
        && matches!(
            try_parse(ts, parse_value_expr),
            Ok(ValueExpr::ObjectStat {
                stat: crate::ast::StatKind::Toughness,
                ..
            })
        )
    {
        let rcp = ts.checkpoint();
        let round_up = if ts.eat_period() && ts.eat_phrase(&["round", "up", "each", "time"]) {
            true
        } else {
            ts.restore(rcp);
            false
        };
        return Some(CopyException::HalfSourcePowerToughness { round_up });
    }
    ts.restore(cp);
    // `its power is equal to the total power of <subj>, its toughness is equal to the total toughness of <subj>`
    if ts.eat_phrase(&["its", "power", "is", "equal", "to"])
        && ts.eat_phrase(&["the", "total", "power", "of"])
        && let Ok(src_ref) = try_parse(ts, parse_subject_ref)
        && (ts.eat_comma() || ts.eat_word("and"))
        && ts.eat_phrase(&["its", "toughness", "is", "equal", "to"])
        && ts.eat_phrase(&["the", "total", "toughness", "of"])
        && let Ok(src_ref2) = try_parse(ts, parse_subject_ref)
        && src_ref == src_ref2
    {
        return Some(CopyException::TotalPowerToughnessOf(Box::new(src_ref)));
    }
    ts.restore(cp);
    if ts.eat_any_phrase(&[
        &["the", "token", "has", "no", "mana", "cost"],
        &["it", "has", "no", "mana", "cost"],
        &["has", "no", "mana", "cost"],
    ]) {
        return Some(CopyException::NoManaCost);
    }
    ts.restore(cp);
    if ts.eat_phrase(&["it", "has"]) {
        if let Some(quoted) = ts.next_quoted() {
            if let Ok(face) = ts.compile_quoted_permanent_ability(quoted) {
                return Some(CopyException::AddAbility(Box::new(face)));
            }
            if let Some(face) = compile_quoted_copy_ability(ts, quoted) {
                return Some(CopyException::AddAbility(Box::new(face)));
            }
            ts.restore(cp);
            return None;
        }
        if let Ok((kws, _)) = try_parse(ts, crate::v2::filter::parse_keyword_list)
            && !kws.is_empty()
        {
            return Some(CopyException::AddKeywords(kws));
        }
    }
    ts.restore(cp);
    if ts.eat_word("it's") || ts.eat_phrase(&["it", "is"]) {
        let had_article = ts.eat_any_word(&["a", "an"]);
        let base_pt = ts.next_base_pt();
        let mut colors = crate::ast::ColorMask::EMPTY;
        let mut types = crate::ast::CardTypeMask::EMPTY;
        let mut subtypes = Vec::new();
        while let Some(w) = ts.peek_word() {
            let low = w.to_ascii_lowercase();
            if let Some(c) = crate::vocab::lookup_color(&low) {
                ts.next_word();
                colors = colors.union(c);
            } else if let Some(ct) = crate::vocab::lookup_card_type(&low) {
                ts.next_word();
                types = types.union(ct);
            } else if let Some(sub) = ts.vocab.lookup_subtype(&low) {
                ts.next_word();
                subtypes.push(sub.to_string());
            } else if low == "and" {
                let acp = ts.checkpoint();
                ts.next_word();
                if ts.peek_word().is_some_and(|nw| {
                    let nl = nw.to_ascii_lowercase();
                    crate::vocab::lookup_color(&nl).is_some()
                        || crate::vocab::lookup_card_type(&nl).is_some()
                        || ts.vocab.lookup_subtype(&nl).is_some()
                }) {
                    continue;
                }
                ts.restore(acp);
                break;
            } else {
                break;
            }
        }
        let mut keep_existing_types = false;
        let mut keep_existing_colors = false;
        if ts.eat_phrase(&[
            "in", "addition", "to", "its", "other", "colors", "and", "types",
        ]) || ts.eat_phrase(&[
            "in", "addition", "to", "its", "other", "types", "and", "colors",
        ]) {
            keep_existing_types = true;
            keep_existing_colors = true;
        } else if ts.eat_phrase(&["in", "addition", "to", "its", "other", "types"]) {
            keep_existing_types = true;
        } else if ts.eat_phrase(&["in", "addition", "to", "its", "other", "colors"]) {
            keep_existing_colors = true;
        }
        if !had_article
            && base_pt.is_none()
            && types.is_empty()
            && subtypes.is_empty()
            && !colors.is_empty()
            && !keep_existing_types
        {
            if keep_existing_colors {
                return Some(CopyException::SetColorWithKeep {
                    colors,
                    keep_existing: true,
                });
            }
            return Some(CopyException::SetColor(colors));
        }
        if base_pt.is_some() || !types.is_empty() || !subtypes.is_empty() {
            if !colors.is_empty() {
                return Some(CopyException::SetBasePTColorsAndTypes {
                    power: base_pt.map(|(p, _)| p),
                    toughness: base_pt.map(|(_, t)| t),
                    colors,
                    keep_existing_colors,
                    subtypes,
                    types,
                    keep_existing_types,
                });
            }
            if !keep_existing_colors {
                return Some(CopyException::SetBasePTAndTypes {
                    power: base_pt.map(|(p, _)| p),
                    toughness: base_pt.map(|(_, t)| t),
                    subtypes,
                    types,
                    keep_existing_types,
                });
            }
        }
    }
    ts.restore(cp);
    None
}

fn parse_copy_exception_condition(
    ts: &mut TokenStream<'_>,
) -> PResult<crate::v2::ir::ConditionExpr> {
    let cp = ts.checkpoint();
    if (ts.eat_tilde() || ts.eat_word("it") || ts.eat_phrase(&["this", "creature"]))
        && ts.eat_phrase(&["was", "embalmed"])
    {
        return Ok(crate::v2::ir::ConditionExpr::Flag(
            crate::v2::ir::ConditionFlag::WasEmbalmed,
        ));
    }
    ts.restore(cp);
    parse_static_condition(ts)
}

fn prev_token_is_exception_sep(ts: &TokenStream<'_>) -> bool {
    if ts.pos == 0 {
        return false;
    }
    matches!(
        ts.tokens[ts.pos - 1].kind,
        crate::v2::lexer::TokenKind::Comma
            | crate::v2::lexer::TokenKind::Word("and")
            | crate::v2::lexer::TokenKind::Word("And")
            | crate::v2::lexer::TokenKind::Word("except")
            | crate::v2::lexer::TokenKind::Word("Except")
    )
}

fn parse_extended_copy_exceptions(
    ts: &mut TokenStream<'_>,
    out: &mut Vec<crate::v2::ir::CopyException>,
) {
    use crate::v2::ir::CopyException;
    loop {
        let cp = ts.checkpoint();
        let had_comma = ts.eat_comma();
        let had_except = ts.eat_word("except");
        if had_except {
            let _ = ts.eat_word("that");
        }
        let had_and = !had_except && ts.eat_word("and");
        let inherited_sep = !had_comma
            && !had_except
            && !had_and
            && !out.is_empty()
            && prev_token_is_exception_sep(ts);
        if !had_comma && !had_except && !had_and && !inherited_sep {
            ts.restore(cp);
            break;
        }
        if ts.eat_word("if")
            && let Ok(cond) = try_parse(ts, parse_copy_exception_condition)
            && ts.eat_comma()
        {
            let mut inner_excs = Vec::new();
            loop {
                let icp = ts.checkpoint();
                let _ = ts.eat_comma();
                let _ = ts.eat_word("and");
                if let Some(exc) = parse_single_extended_copy_exception(ts) {
                    inner_excs.push(exc);
                    continue;
                }
                ts.restore(icp);
                break;
            }
            if !inner_excs.is_empty() {
                let all_kw = inner_excs
                    .iter()
                    .all(|e| matches!(e, CopyException::AddKeywords(_)));
                if all_kw {
                    for exc in inner_excs {
                        if let CopyException::AddKeywords(keywords) = exc {
                            out.push(CopyException::AddKeywordsConditional {
                                keywords,
                                condition: cond.clone(),
                            });
                        }
                    }
                } else {
                    out.push(CopyException::ConditionalExceptions {
                        condition: Box::new(cond),
                        exceptions: inner_excs,
                    });
                }
                continue;
            }
            ts.restore(cp);
            break;
        }
        if let Some(exc) = parse_single_extended_copy_exception(ts) {
            out.push(exc);
            continue;
        }
        ts.restore(cp);
        break;
    }
}

fn eat_flips_coins_each_turn(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_any_word(&["flip", "flips"])
        && ts.eat_any_phrase(&[&["one", "or", "more", "coins"], &["a", "coin"]])
        && ts.eat_phrase(&["each", "turn"])
        && ts.eat_comma()
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_come_up_heads_win(ts: &mut TokenStream<'_>, player: PlayerRef) -> Option<bool> {
    let cp = ts.checkpoint();
    if ts.eat_any_phrase(&[
        &["those", "coins", "come", "up", "heads"],
        &["that", "coin", "comes", "up", "heads"],
    ]) {
        let wcp = ts.checkpoint();
        if ts.eat_word("and")
            && let Ok(winner) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && (winner == player || winner == PlayerRef::ThatPlayer)
            && ts.eat_any_word(&["win", "wins"])
            && ts.eat_any_phrase(&[&["those", "flips"], &["that", "flip"], &["the", "flip"]])
        {
            let _ = ts.eat_word("instead");
            return Some(true);
        }
        ts.restore(wcp);
        let _ = ts.eat_word("instead");
        return Some(false);
    }
    ts.restore(cp);
    None
}

fn eat_for_each_previous_cast_from_cz(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["for", "each", "previous", "time"])
        && ts.eat_any_phrase(&[&["you've", "cast"], &["you", "have", "cast"]])
        && (ts.eat_tilde() || ts.eat_phrase(&["this", "spell"]))
        && ts.eat_word("from")
        && let Ok(zone) = try_parse(ts, crate::v2::filter::parse_zone_ref)
        && zone.zone == crate::v2::ir::ZoneKind::CommandZone
    {
        let _ = ts.eat_phrase(&["this", "game"]);
        if ts.eat_comma() {
            return true;
        }
    }
    ts.restore(cp);
    false
}

fn eat_optional_play_exiled_cards_sentence(ts: &mut TokenStream<'_>) -> (bool, bool) {
    let cp = ts.checkpoint();
    if ts.eat_period()
        && ts.eat_phrase(&["you", "may", "play", "those", "cards"])
        && ts.eat_phrase(&["for", "as", "long", "as"])
        && ts.eat_any_phrase(&[&["they", "remain", "exiled"], &["it", "remains", "exiled"]])
    {
        let scp = ts.checkpoint();
        if ts.eat_comma()
            && ts.eat_word("and")
            && let Ok(crate::v2::ir::StaticAbility::FilterRule {
                kind:
                    crate::v2::ir::FilterStaticKind::SpendManaAsAnyColor
                    | crate::v2::ir::FilterStaticKind::SpendManaAsAnyType,
                ..
            }) = try_parse(ts, crate::v2::static_ability::parse_static_ability)
        {
            return (true, true);
        }
        ts.restore(scp);
        return (true, false);
    }
    ts.restore(cp);
    (false, false)
}

fn eat_as_put_into_exile(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["as", "it's", "put", "into", "exile"])
}

fn eat_instead_add_that_much(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["instead", "add", "that", "much"])
}

fn eat_would_add_colored_mana_instead(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["that", "would", "add", "colored", "mana"]) && eat_instead_add_that_much(ts)
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_pillar5_replacements(ts: &mut TokenStream<'_>) -> Option<Replacement> {
    use crate::v2::ir::PlayerReplacementKind;
    // `Note the mana value of each card as it's put into exile.`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["note", "the", "mana", "value", "of", "each", "card"])
            && eat_as_put_into_exile(ts)
            && eat_period_eof(ts)
        {
            return Some(Replacement::NoteStatOnZoneChange {
                stat: crate::ast::StatKind::ManaValue,
                zone: crate::v2::ir::ZoneKind::Exile,
                filter: ObjectFilter {
                    any_card: true,
                    ..Default::default()
                },
            });
        }
        ts.restore(cp);
    }
    // `spells and abilities you control that would add colored mana instead add that much <color> mana`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["spells", "and", "abilities", "you", "control"])
            && eat_would_add_colored_mana_instead(ts)
            && let Some(w) = ts.peek_word()
            && let Some(color) = crate::vocab::lookup_color(&w.to_ascii_lowercase())
        {
            ts.next_word();
            if ts.eat_word("mana") && eat_period_eof(ts) {
                return Some(Replacement::ColoredManaOverride { color });
            }
        }
        ts.restore(cp);
    }
    // `The first time <player> flip(s) one or more coins each turn, those coins come up heads [and <player> win(s) those flips].`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["the", "first", "time"])
            && let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && eat_flips_coins_each_turn(ts)
            && let Some(win_flips) = eat_come_up_heads_win(ts, player)
            && eat_period_eof(ts)
        {
            return Some(Replacement::PlayerRule {
                player,
                rule: PlayerReplacementKind::FirstCoinFlipHeads { win_flips },
            });
        }
        ts.restore(cp);
    }
    // `Each token / Tokens that would be created under <from>'s control [this turn] is/are created under <to>'s control instead.`
    {
        let cp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["each", "token", "that", "would", "be", "created"],
            &["tokens", "that", "would", "be", "created"],
        ]) && ts.eat_word("under")
            && let Ok(from) = try_parse(ts, parse_possessive_player_control)
        {
            let _ = ts.eat_phrase(&["this", "turn"]);
            if ts.eat_any_phrase(&[&["is", "created", "under"], &["are", "created", "under"]])
                && let Ok(to) = try_parse(ts, parse_possessive_player_control)
                && ts.eat_word("instead")
                && eat_period_eof(ts)
            {
                return Some(Replacement::TokenControllerOverride { from, to });
            }
        }
        ts.restore(cp);
    }
    // `Rather than pay {2} for each previous time you've cast ~ from the command zone [this game], [you may] pay <N> life that many times.`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["rather", "than", "pay"])
            && let Some(tax) = ts.eat_mana_cost()
            && (tax.symbols == [crate::v2::ir::ManaSymbol::Generic(2)]
                || tax.symbols
                    == [
                        crate::v2::ir::ManaSymbol::Colorless,
                        crate::v2::ir::ManaSymbol::Colorless,
                    ])
            && eat_for_each_previous_cast_from_cz(ts)
        {
            let optional = ts.eat_phrase(&["you", "may"]);
            if ts.eat_word("pay")
                && let Some(life) = ts.next_number(false).and_then(|v| u16::try_from(v).ok())
                && ts.eat_phrase(&["life", "that", "many", "times"])
                && eat_period_eof(ts)
            {
                return Some(Replacement::CommanderTaxLifeInstead { life, optional });
            }
        }
        ts.restore(cp);
    }
    // `While <player> is searching their library, they exile each card they find. [You may play those cards for as long as they remain exiled[, and you may spend mana as though it were mana of any color to cast them].]`
    {
        let cp = ts.checkpoint();
        if ts.eat_word("while")
            && let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && ts.eat_any_phrase(&[&["is", "searching"], &["are", "searching"]])
            && let Ok(zone) = try_parse(ts, crate::v2::filter::parse_zone_ref)
            && zone.zone == crate::v2::ir::ZoneKind::Library
            && ts.eat_comma()
            && ts.eat_phrase(&["they", "exile", "each", "card", "they", "find"])
        {
            let (play_while_exiled, spend_as_any_color) =
                eat_optional_play_exiled_cards_sentence(ts);
            if eat_period_eof(ts) {
                return Some(Replacement::PlayerRule {
                    player,
                    rule: PlayerReplacementKind::SearchLibraryExileInstead {
                        play_while_exiled,
                        spend_as_any_color,
                    },
                });
            }
        }
        ts.restore(cp);
    }
    None
}

fn parse_stage4c_replacements(ts: &mut TokenStream<'_>) -> Option<Replacement> {
    // `For each 1 damage that would be dealt to <target>, [if <it> has a <counter> counter on <it>,] remove a <counter> counter from <it> [and prevent that 1 damage].`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["for", "each"])
            && ts.next_number(false) == Some(1)
            && ts.eat_phrase(&["damage", "that", "would", "be", "dealt", "to"])
            && let Ok(target) = try_parse(ts, parse_subject_ref)
            && ts.eat_comma()
        {
            let cond_cp = ts.checkpoint();
            let cond_counter = if ts.eat_word("if")
                && matches!(
                    try_parse(ts, parse_subject_ref),
                    Ok(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It)
                        | SubjectRef::SelfObject)
                )
                && ts.eat_word("has")
                && ts.eat_any_word(&["a", "an"])
                && let Ok(ck) = try_parse(ts, parse_counter_kind)
                && ts.eat_phrase(&["counter", "on"])
                && matches!(
                    try_parse(ts, parse_subject_ref),
                    Ok(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It)
                        | SubjectRef::SelfObject)
                )
                && ts.eat_comma()
            {
                Some(ck)
            } else {
                ts.restore(cond_cp);
                None
            };
            if ts.eat_word("remove")
                && ts.eat_any_word(&["a", "an"])
                && let Ok(counter) = try_parse(ts, parse_counter_kind)
                && cond_counter.as_ref().is_none_or(|c| c == &counter)
                && ts.eat_phrase(&["counter", "from"])
                && matches!(
                    try_parse(ts, parse_subject_ref),
                    Ok(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It)
                        | SubjectRef::SelfObject)
                )
            {
                let pcp = ts.checkpoint();
                let prevent = if ts.eat_phrase(&["and", "prevent", "that"])
                    && ts.next_number(false) == Some(1)
                    && ts.eat_word("damage")
                {
                    true
                } else {
                    ts.restore(pcp);
                    false
                };
                if eat_period_eof(ts) {
                    return Some(Replacement::OneDamageRemoveCounterInstead {
                        target,
                        counter,
                        prevent,
                    });
                }
            }
        }
        ts.restore(cp);
    }
    None
}

fn parse_total_count_sum_expr(ts: &mut TokenStream<'_>) -> Option<ValueExpr> {
    let cp = ts.checkpoint();
    if ts.eat_word("the") {
        let _ = ts.eat_word("total");
        if ts.eat_phrase(&["number", "of"])
            && let Ok(first) = try_parse(ts, parse_object_filter)
            && !first.is_empty()
        {
            let inferred_owner = match first.controller {
                Some(
                    crate::ast::ControllerRelation::Opponent
                    | crate::ast::ControllerRelation::Opponents,
                ) => Some(crate::v2::ir::ZoneOwner::Opponents),
                Some(crate::ast::ControllerRelation::You) => Some(crate::v2::ir::ZoneOwner::You),
                _ => None,
            };
            let mut acc = ValueExpr::Count(Box::new(first));
            loop {
                let pcp = ts.checkpoint();
                if ts.eat_phrase(&["plus", "the"]) {
                    let _ = ts.eat_word("total");
                    if ts.eat_phrase(&["number", "of"])
                        && let Ok(mut next) = try_parse(ts, parse_object_filter)
                        && !next.is_empty()
                    {
                        if let Some(owner) = inferred_owner {
                            for z in &mut next.zones {
                                if z.owner == crate::v2::ir::ZoneOwner::ThatPlayer {
                                    z.owner = owner;
                                }
                            }
                        }
                        acc = ValueExpr::Add(
                            Box::new(acc),
                            Box::new(ValueExpr::Count(Box::new(next))),
                        );
                        continue;
                    }
                }
                ts.restore(pcp);
                break;
            }
            return Some(acc);
        }
    }
    ts.restore(cp);
    None
}

fn parse_as_enters_stage4c_sentence(
    ts: &mut TokenStream<'_>,
    s_idx: usize,
) -> Option<Vec<crate::v2::ir::Effect>> {
    use crate::v2::ir::{
        AnaphoraRef, ChoiceKind, ConditionExpr, ConditionFlag, CopyException, Cost, CountSpec,
        Duration, Effect, FilterPredicate, NoteKind, ObjectMutation, PlayerMutation, ZoneKind,
    };
    let cp = ts.checkpoint();

    // `note your life total`
    if ts.eat_word("note")
        && matches!(
            try_parse(ts, parse_value_expr),
            Ok(ValueExpr::PlayerStat {
                player: PlayerRef::You,
                stat: crate::ast::PlayerStatKind::LifeTotal,
            })
        )
        && ts.is_eof()
    {
        return Some(vec![Effect::MutatePlayer {
            player: PlayerRef::You,
            mutation: PlayerMutation::NoteCharacteristic(NoteKind::LifeTotal),
            duration: Duration::Instant,
        }]);
    }
    ts.restore(cp);

    // `pay any amount of life`
    if ts.eat_phrase(&["pay", "any", "amount", "of", "life"]) && ts.is_eof() {
        return Some(vec![Effect::MutatePlayer {
            player: PlayerRef::You,
            mutation: PlayerMutation::PayCost(Cost::PayAnyAmountLife),
            duration: Duration::Instant,
        }]);
    }
    ts.restore(cp);

    // `The amount <player> pay can't be more than <count_sum>`
    if s_idx > 0
        && ts.eat_phrase(&["the", "amount"])
        && let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
        && ts.eat_phrase(&["pay", "can't", "be", "more", "than"])
        && let Some(cap) = parse_total_count_sum_expr(ts)
        && ts.is_eof()
    {
        return Some(vec![Effect::MutatePlayer {
            player,
            mutation: PlayerMutation::LifePayMaxBound(cap),
            duration: Duration::Instant,
        }]);
    }
    ts.restore(cp);

    // `roll a <sides>-sided die [twice | <N> times]`
    if ts.eat_phrase(&["roll", "a"])
        && let Some(sides) = parse_die_sides_word(ts)
        && ts.eat_word("die")
    {
        let count = if ts.eat_word("twice") {
            2u8
        } else if let Some(n) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
            && ts.eat_word("times")
        {
            n
        } else {
            1u8
        };
        if ts.is_eof() {
            return Some(vec![Effect::MutatePlayer {
                player: PlayerRef::You,
                mutation: PlayerMutation::RollDie { sides, count },
                duration: Duration::Instant,
            }]);
        }
    }
    ts.restore(cp);

    // `Its base power becomes the <ord1> result and its base toughness becomes the <ord2> result`
    if s_idx > 0
        && ts.eat_phrase(&["its", "base", "power", "becomes", "the"])
        && let Some(p_idx) = parse_ordinal_index(ts)
        && ts.eat_phrase(&[
            "result",
            "and",
            "its",
            "base",
            "toughness",
            "becomes",
            "the",
        ])
        && let Some(t_idx) = parse_ordinal_index(ts)
        && ts.eat_word("result")
        && ts.is_eof()
    {
        return Some(vec![Effect::MutateObject {
            subject: SubjectRef::SelfObject,
            mutation: ObjectMutation::SetDynamicBasePT {
                power: ValueExpr::DieRollResultIndex(p_idx),
                toughness: ValueExpr::DieRollResultIndex(t_idx),
                add_types: crate::ast::CardTypeMask::EMPTY,
                keep_existing_types: true,
            },
            duration: Duration::Permanent,
        }]);
    }
    ts.restore(cp);

    // `choose <flt> it could be attached to`
    if ts.eat_word("choose")
        && let Ok(mut flt) = try_parse(ts, parse_object_filter)
        && !flt.is_empty()
        && ts.eat_phrase(&["it", "could", "be", "attached", "to"])
        && ts.is_eof()
    {
        flt.predicates
            .push(FilterPredicate::CanBeEnchantedBy(Box::new(
                SubjectRef::SelfObject,
            )));
        return Some(vec![Effect::PromptChoice {
            chooser: PlayerRef::You,
            kind: ChoiceKind::ChooseObject(SubjectRef::Group(Box::new(flt))),
        }]);
    }
    ts.restore(cp);

    // `If you do, <it|~> enters attached to <tgt>`
    if s_idx > 0
        && ts.eat_phrase(&["if", "you", "do"])
        && ts.eat_comma()
        && matches!(
            try_parse(ts, parse_subject_ref),
            Ok(SubjectRef::Anaphora(AnaphoraRef::It) | SubjectRef::SelfObject)
        )
        && ts.eat_phrase(&["enters", "attached", "to"])
        && let Ok(tgt) = try_parse(ts, parse_subject_ref)
        && ts.is_eof()
    {
        return Some(vec![Effect::IfPrevious {
            succeeded: true,
            body: vec![Effect::MutateObject {
                subject: SubjectRef::SelfObject,
                mutation: ObjectMutation::AttachTo(Box::new(tgt)),
                duration: Duration::Instant,
            }],
        }]);
    }
    ts.restore(cp);

    // `[you may] exile <N> <flt> from <zone>` (e.g. `from graveyards`)
    {
        let optional = ts.eat_phrase(&["you", "may"]);
        if ts.eat_word("exile")
            && let Some(n) = ts.next_number(false)
            && n >= 1
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && !flt.is_empty()
            && ts.eat_word("from")
            && let Ok(zone) = try_parse(ts, crate::v2::filter::parse_zone_ref)
            && zone.zone == ZoneKind::Graveyard
            && ts.is_eof()
        {
            let eff = Effect::ZoneOp {
                actor: PlayerRef::You,
                op: crate::v2::ir::ZoneOpKind::Exile {
                    face_down: false,
                    counters: None,
                },
                subject: SubjectRef::Group(Box::new(flt)),
                from: vec![zone],
                to: None,
                modifiers: crate::v2::ir::EntryModifiers::default(),
                except: None,
                count: Some(CountSpec {
                    count: ValueExpr::Const(n),
                    up_to: false,
                    any_number: false,
                }),
            };
            return Some(wrap_optional(optional, vec![eff]));
        }
    }
    ts.restore(cp);

    // `If you do, <it|~> enters as a copy of one of <those> with a number of additional <kind> counters on <it> equal to the power of the other <card>`
    if s_idx > 0
        && ts.eat_phrase(&["if", "you", "do"])
        && ts.eat_comma()
        && matches!(
            try_parse(ts, parse_subject_ref),
            Ok(SubjectRef::Anaphora(AnaphoraRef::It) | SubjectRef::SelfObject)
        )
        && ts.eat_phrase(&["enters", "as", "a", "copy", "of"])
        && ts.next_number(false) == Some(1)
        && ts.eat_word("of")
        && matches!(
            try_parse(ts, parse_subject_ref),
            Ok(SubjectRef::Anaphora(
                AnaphoraRef::ThoseCards | AnaphoraRef::Them
            ))
        )
        && ts.eat_phrase(&["with", "a", "number", "of", "additional"])
        && matches!(
            try_parse(ts, parse_counter_kind),
            Ok(crate::v2::ir::CounterKind::PlusOnePlusOne)
        )
        && ts.eat_phrase(&["counters", "on"])
        && matches!(
            try_parse(ts, parse_subject_ref),
            Ok(SubjectRef::Anaphora(AnaphoraRef::It) | SubjectRef::SelfObject)
        )
        && ts.eat_phrase(&["equal", "to", "the", "power", "of", "the", "other"])
        && let Ok(other_flt) = try_parse(ts, parse_object_filter)
        && other_flt.any_card
        && ts.is_eof()
    {
        return Some(vec![Effect::IfPrevious {
            succeeded: true,
            body: vec![Effect::MutateObject {
                subject: SubjectRef::SelfObject,
                mutation: ObjectMutation::BecomeCopy {
                    source: Box::new(SubjectRef::OneOfThem(ValueExpr::Const(1))),
                    exceptions: vec![CopyException::EntersWithAdditionalCountersOfOtherPower],
                },
                duration: Duration::Permanent,
            }],
        }]);
    }
    ts.restore(cp);

    // `If (the coin | it) comes up (heads | tails), <~|it> enters as a/an <P/T> <types> [with <kws>]`
    if s_idx > 0
        && ts.eat_word("if")
        && (ts.eat_phrase(&["the", "coin"]) || ts.eat_word("it"))
        && ts.eat_phrase(&["comes", "up"])
    {
        let heads_opt = if ts.eat_word("heads") {
            Some(true)
        } else if ts.eat_word("tails") {
            Some(false)
        } else {
            None
        };
        if let Some(heads) = heads_opt
            && ts.eat_comma()
            && matches!(
                try_parse(ts, parse_subject_ref),
                Ok(SubjectRef::SelfObject | SubjectRef::Anaphora(AnaphoraRef::It))
            )
            && ts.eat_phrase(&["enters", "as"])
        {
            let _ = ts.eat_any_word(&["a", "an"]);
            if let Some((p, t)) = ts.next_base_pt() {
                let mut subtypes = Vec::new();
                let mut add_types = crate::ast::CardTypeMask::EMPTY;
                while let Some(w) = ts.peek_word() {
                    let low = w.to_ascii_lowercase();
                    if let Some(ct) = crate::vocab::lookup_card_type(&low) {
                        ts.next_word();
                        add_types = add_types.union(ct);
                    } else if let Some(sub) = ts.vocab.lookup_subtype(&low) {
                        ts.next_word();
                        subtypes.push(sub.to_string());
                    } else {
                        break;
                    }
                }
                let keywords = if ts.eat_word("with") {
                    try_parse(ts, crate::v2::filter::parse_keyword_list)
                        .map(|(k, _)| k)
                        .unwrap_or_default()
                } else {
                    Vec::new()
                };
                if (!add_types.is_empty() || !subtypes.is_empty()) && ts.is_eof() {
                    let cond = if heads {
                        ConditionExpr::Flag(ConditionFlag::CoinCameUpHeads)
                    } else {
                        ConditionExpr::Not(Box::new(ConditionExpr::Flag(
                            ConditionFlag::CoinCameUpHeads,
                        )))
                    };
                    let keep_existing_types = subtypes.is_empty();
                    return Some(vec![Effect::BranchCondition {
                        condition: cond,
                        then_body: vec![Effect::MutateObject {
                            subject: SubjectRef::SelfObject,
                            mutation: ObjectMutation::BecomeCreatureTypes {
                                subtypes,
                                add_types,
                                keep_existing_types,
                                base_pt: Some((p, t)),
                                keywords,
                            },
                            duration: Duration::Permanent,
                        }],
                        else_body: Vec::new(),
                    }]);
                }
            }
        }
    }
    ts.restore(cp);

    None
}

/// Parse a strictly-typed [`Replacement`] sentence (`As ~ enters, ...`,
/// `If <event> would ..., <instead> instead`,
/// `The next <flt> you cast this turn enters with ...`).
pub fn parse_replacement(ts: &mut TokenStream<'_>) -> PResult<Replacement> {
    // `If enchanted graveyard would leave the battlefield, instead <effects>.` (`Animate Graveyard`)
    {
        let gcp = ts.checkpoint();
        if ts.eat_phrase(&[
            "if",
            "enchanted",
            "graveyard",
            "would",
            "leave",
            "the",
            "battlefield",
        ]) && ts.eat_comma()
            && ts.eat_word("instead")
            && let Ok(instead) = try_parse(ts, parse_effect_sentence)
            && !instead.is_empty()
            && eat_period_eof(ts)
        {
            return Ok(Replacement::EnchantedGraveyardLeavesInstead { instead });
        }
        ts.restore(gcp);
    }
    if let Some(rep) = parse_pillar5_replacements(ts) {
        return Ok(rep);
    }
    if let Some(rep) = parse_stage4c_replacements(ts) {
        return Ok(rep);
    }
    // 0. `As [~ | it] enters [or is turned face up] / is turned face up / transforms into ~, <body (one or more sentences)>`
    {
        let cp = ts.checkpoint();
        let mut enters_or_turned_face_up = false;
        let mut turned_face_up_only = false;
        let matched_as = ts.eat_word("as")
            && (ts.eat_tilde() || ts.eat_word("it"))
            && (if ts.eat_phrase(&["enters", "or", "is", "turned", "face", "up"]) {
                enters_or_turned_face_up = true;
                true
            } else if ts.eat_phrase(&["is", "turned", "face", "up"]) {
                turned_face_up_only = true;
                true
            } else {
                ts.eat_phrase(&["enters", "the", "battlefield"])
                    || ts.eat_word("enters")
                    || (ts.eat_phrase(&["transforms", "into"]) && ts.eat_tilde())
            })
            && ts.eat_comma();
        if matched_as {
            // `As ~ enters or is turned face up, [you may] choose <flt>. If you do, until <subj> is turned face down, it becomes a copy of <that>[, except ...].`
            if enters_or_turned_face_up {
                let vcp = ts.checkpoint();
                let optional = ts.eat_phrase(&["you", "may"]);
                if ts.eat_word("choose")
                    && let Ok(filter) = try_parse(ts, parse_object_filter)
                    && !filter.is_empty()
                    && ts.eat_period()
                    && ts.eat_phrase(&["if", "you", "do"])
                    && ts.eat_comma()
                    && ts.eat_word("until")
                    && let Ok(face_down_subj) = try_parse(ts, parse_subject_ref)
                    && ts.eat_phrase(&["is", "turned", "face", "down"])
                    && ts.eat_comma()
                    && matches!(
                        try_parse(ts, parse_subject_ref),
                        Ok(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It)
                            | SubjectRef::SelfObject)
                    )
                    && ts.eat_phrase(&["becomes", "a", "copy", "of"])
                    && matches!(
                        try_parse(ts, parse_subject_ref),
                        Ok(SubjectRef::Anaphora(_))
                    )
                {
                    let mut exceptions = crate::v2::clause::tokens::parse_copy_exceptions(ts);
                    parse_extended_copy_exceptions(ts, &mut exceptions);
                    if eat_period_eof(ts) {
                        return Ok(Replacement::EntersOrTurnedFaceUpAsCopy {
                            optional,
                            filter,
                            exceptions,
                            duration: crate::v2::ir::Duration::UntilTurnedFaceDown(Box::new(
                                face_down_subj,
                            )),
                        });
                    }
                }
                ts.restore(vcp);
            }
            // `As ~ enters, you may have it become a copy of <flt> [until end of turn] [, except ...] [. If/When you do, <effs>]`
            {
                let ccp = ts.checkpoint();
                if ts.eat_phrase(&["you", "may", "have", "it", "become", "a", "copy", "of"]) {
                    let _ = ts.eat_word("any");
                    if let Ok(filter) = try_parse(ts, parse_object_filter) {
                        let until_eot = ts.eat_phrase(&["until", "end", "of", "turn"]);
                        let mut exceptions = crate::v2::clause::tokens::parse_copy_exceptions(ts);
                        parse_extended_copy_exceptions(ts, &mut exceptions);
                        let mut rider = Vec::new();
                        let rcp = ts.checkpoint();
                        let (matched_rider, is_reflexive) = if ts.eat_period() {
                            if ts.eat_phrase(&["when", "you", "do"]) {
                                (true, true)
                            } else if ts.eat_phrase(&["if", "you", "do"]) {
                                (true, false)
                            } else {
                                (false, false)
                            }
                        } else {
                            (false, false)
                        };
                        if matched_rider
                            && ts.eat_comma()
                            && let Some(effs) = parse_effect_sentences_commit(ts)
                            && !effs.is_empty()
                        {
                            if is_reflexive {
                                rider.push(crate::v2::ir::Effect::ReflexiveTrigger(effs));
                            } else {
                                rider.extend(effs);
                            }
                        } else {
                            ts.restore(rcp);
                        }
                        if eat_period_eof(ts) {
                            if until_eot {
                                let mut body = vec![crate::v2::ir::Effect::MutateObject {
                                    subject: SubjectRef::SelfObject,
                                    mutation: crate::v2::ir::ObjectMutation::BecomeCopy {
                                        source: Box::new(SubjectRef::Group(Box::new(filter))),
                                        exceptions,
                                    },
                                    duration: crate::v2::ir::Duration::UntilEndOfTurn,
                                }];
                                body.extend(rider);
                                return Ok(Replacement::AsEnters(vec![
                                    crate::v2::ir::Effect::Optional {
                                        actor: PlayerRef::You,
                                        body,
                                    },
                                ]));
                            }
                            if !rider.is_empty() {
                                return Ok(Replacement::EnterAsCopyWithRider {
                                    optional: true,
                                    filter,
                                    exceptions,
                                    rider,
                                });
                            }
                            return Ok(Replacement::EnterAsCopy {
                                optional: true,
                                filter,
                                exceptions,
                            });
                        }
                    }
                }
                ts.restore(ccp);
            }
            // `As ~ enters [or is turned face up], it becomes your choice of <P/T ...>, ..., or <P/T ...>`
            {
                let bcp = ts.checkpoint();
                if ts.eat_phrase(&["it", "becomes", "your", "choice", "of"])
                    && let Some(branches) = parse_as_enters_pt_choices(ts)
                    && eat_period_eof(ts)
                {
                    return Ok(Replacement::AsEnters(vec![
                        crate::v2::ir::Effect::PromptChoice {
                            chooser: PlayerRef::You,
                            kind: crate::v2::ir::ChoiceKind::ChooseBranch(branches),
                        },
                    ]));
                }
                ts.restore(bcp);
            }
            // `As ~ enters, you may exchange (~'s | his | its | her) text box and another <type>'s`
            {
                let xcp = ts.checkpoint();
                if ts.eat_phrase(&["you", "may", "exchange"])
                    && (ts.eat_any_word(&["his", "its", "her"])
                        || (ts.eat_tilde() && ts.eat_word("'s")))
                    && ts.eat_phrase(&["text", "box", "and"])
                {
                    let another = ts.eat_word("another");
                    if let Some(w) = ts.peek_word()
                        && let Some(stem) = w.strip_suffix("'s").or_else(|| w.strip_suffix("'S"))
                        && let Some(ct) = crate::vocab::lookup_card_type(&stem.to_ascii_lowercase())
                    {
                        ts.next_word();
                        if eat_period_eof(ts) {
                            let mut flt = ObjectFilter {
                                any_types: ct,
                                ..Default::default()
                            };
                            if another {
                                flt.flags = crate::v2::ir::FilterFlags::EXCLUDE_SELF;
                            }
                            return Ok(Replacement::AsEnters(vec![
                                crate::v2::ir::Effect::Optional {
                                    actor: PlayerRef::You,
                                    body: vec![crate::v2::ir::Effect::ExchangeTextBox {
                                        subject1: SubjectRef::SelfObject,
                                        subject2: Some(SubjectRef::Group(Box::new(flt))),
                                    }],
                                },
                            ]));
                        }
                    }
                }
                ts.restore(xcp);
            }
            // `As ~ enters, you become ~.` (`Abian, Luvion Usurper`)
            {
                let bcp = ts.checkpoint();
                if ts.eat_phrase(&["you", "become"]) && ts.eat_tilde() && eat_period_eof(ts) {
                    return Ok(Replacement::EntersYouBecomeSelf);
                }
                ts.restore(bcp);
            }
            // `As ~ enters, choose a word with <N> or more letters.` (`Nocturno of Myra's Marvels`)
            {
                let wcp = ts.checkpoint();
                if ts.eat_phrase(&["choose", "a", "word", "with"])
                    && let Some(n) = ts.next_number(false)
                    && let Ok(min_letters) = u8::try_from(n.max(1))
                    && ts.eat_phrase(&["or", "more", "letters"])
                    && eat_period_eof(ts)
                {
                    return Ok(Replacement::EntersChooseWord { min_letters });
                }
                ts.restore(wcp);
            }
            // `As ~ enters, choose a sentence with <N> or fewer words.` (`Loose Lips`)
            {
                let scp = ts.checkpoint();
                if ts.eat_phrase(&["choose", "a", "sentence", "with"])
                    && let Some(n) = ts.next_number(false)
                    && let Ok(max_words) = u8::try_from(n.max(1))
                    && ts.eat_phrase(&["or", "fewer", "words"])
                    && eat_period_eof(ts)
                {
                    return Ok(Replacement::EntersChooseSentence { max_words });
                }
                ts.restore(scp);
            }
            // `As ~ enters, choose <choice1> [and <choice2>]`
            {
                let ch_cp = ts.checkpoint();
                if let Some(ch_effs) = parse_as_enters_characteristic_choice(ts)
                    && !ch_effs.is_empty()
                    && eat_period_eof(ts)
                {
                    return Ok(Replacement::AsEnters(ch_effs));
                }
                ts.restore(ch_cp);
            }
            let mut body = Vec::new();
            let mut s_idx = 0usize;
            while !ts.is_eof() {
                let start = ts.pos;
                let mut end = start;
                while end < ts.tokens.len()
                    && !matches!(ts.tokens[end].kind, crate::v2::lexer::TokenKind::Period)
                {
                    end += 1;
                }
                if end == start {
                    let _ = ts.eat_period();
                    continue;
                }
                let sl = &ts.tokens[start..end];
                let mut sub = ts.sub_stream(sl, crate::v2::ir::ParseStage::Effect);
                if let Ok(effs) = parse_effect_sentence(&mut sub)
                    && sub.is_eof()
                {
                    body.extend(effs);
                    ts.commit_substream_eof(end, &sub);
                    let _ = ts.eat_period();
                    s_idx += 1;
                    continue;
                }
                {
                    let mut s4c = ts.sub_stream(sl, crate::v2::ir::ParseStage::Effect);
                    if let Some(effs) = parse_as_enters_stage4c_sentence(&mut s4c, s_idx)
                        && !effs.is_empty()
                        && s4c.is_eof()
                    {
                        body.extend(effs);
                        ts.commit_substream_eof(end, &s4c);
                        let _ = ts.eat_period();
                        s_idx += 1;
                        continue;
                    }
                }
                if s_idx > 0 {
                    // `If you can't, put <subj> <dest> instead of onto the battlefield` (`Frankenstein's Monster`)
                    {
                        let mut cts = ts.sub_stream(sl, crate::v2::ir::ParseStage::Effect);
                        if cts.eat_phrase(&["if", "you", "can't"])
                            && cts.eat_comma()
                            && cts.eat_word("put")
                            && let Ok(subject) = try_parse(&mut cts, parse_subject_ref)
                            && let Ok((dest, _)) =
                                try_parse(&mut cts, crate::v2::filter::parse_zone_dest)
                            && cts.eat_phrase(&["instead", "of", "onto", "the", "battlefield"])
                            && cts.is_eof()
                        {
                            body.push(crate::v2::ir::Effect::IfPrevious {
                                succeeded: false,
                                body: vec![crate::v2::ir::Effect::ZoneOp {
                                    actor: PlayerRef::You,
                                    op: crate::v2::ir::ZoneOpKind::Move,
                                    subject,
                                    from: Vec::new(),
                                    to: Some(dest),
                                    modifiers: crate::v2::ir::EntryModifiers::default(),
                                    except: None,
                                    count: None,
                                }],
                            });
                            ts.commit_substream_eof(end, &cts);
                            let _ = ts.eat_period();
                            s_idx += 1;
                            continue;
                        }
                    }
                    // `For each <flt>, <subj> enters with (a|an) <k1>, <k2>, or <k3> counter on it`
                    {
                        let mut fts = ts.sub_stream(sl, crate::v2::ir::ParseStage::Effect);
                        if fts.eat_phrase(&["for", "each"])
                            && let Ok(flt) = try_parse(&mut fts, parse_object_filter)
                            && fts.eat_comma()
                            && let Ok(subject) = try_parse(&mut fts, parse_subject_ref)
                            && fts.eat_phrase(&["enters", "with"])
                            && fts.eat_any_word(&["a", "an"])
                            && let Ok(first_kind) = try_parse(&mut fts, parse_counter_kind)
                        {
                            let mut kinds = vec![first_kind];
                            while fts.eat_comma() || fts.eat_word("or") {
                                let _ = fts.eat_word("or");
                                let _ = fts.eat_any_word(&["a", "an"]);
                                if let Ok(k) = try_parse(&mut fts, parse_counter_kind) {
                                    kinds.push(k);
                                } else {
                                    break;
                                }
                            }
                            if kinds.len() >= 2
                                && fts.eat_any_word(&["counter", "counters"])
                                && fts.eat_phrase(&["on", "it"])
                                && fts.is_eof()
                            {
                                let branches = kinds
                                    .into_iter()
                                    .map(|kind| {
                                        vec![crate::v2::ir::Effect::MutateObject {
                                            subject: subject.clone(),
                                            mutation: crate::v2::ir::ObjectMutation::PutCounters {
                                                kind,
                                                count: ValueExpr::Const(1),
                                            },
                                            duration: crate::v2::ir::Duration::Instant,
                                        }]
                                    })
                                    .collect();
                                body.push(crate::v2::ir::Effect::ForEach {
                                    over: crate::v2::ir::ForEachDomain::Object(Box::new(flt)),
                                    body: vec![crate::v2::ir::Effect::PromptChoice {
                                        chooser: PlayerRef::You,
                                        kind: crate::v2::ir::ChoiceKind::ChooseBranch(branches),
                                    }],
                                });
                                ts.commit_substream_eof(end, &fts);
                                let _ = ts.eat_period();
                                s_idx += 1;
                                continue;
                            }
                        }
                    }
                    let mut rts = ts.sub_stream(sl, crate::v2::ir::ParseStage::Replacement);
                    if let Ok(rep) = parse_replacement(&mut rts)
                        && rts.is_eof()
                    {
                        body.push(crate::v2::ir::Effect::ApplyReplacement {
                            replacement: Box::new(rep),
                            duration: crate::v2::ir::Duration::Permanent,
                        });
                        ts.commit_substream_eof(end, &rts);
                        let _ = ts.eat_period();
                        s_idx += 1;
                        continue;
                    }
                    let mut sts = ts.sub_stream(sl, crate::v2::ir::ParseStage::Static);
                    if let Ok(st) = crate::v2::static_ability::parse_static_ability(&mut sts)
                        && sts.is_eof()
                    {
                        body.push(crate::v2::ir::Effect::ApplyContinuous {
                            effect: Box::new(st),
                            duration: crate::v2::ir::Duration::Permanent,
                        });
                        ts.commit_substream_eof(end, &sts);
                        let _ = ts.eat_period();
                        s_idx += 1;
                        continue;
                    }
                }
                let mut err_sub = ts.sub_stream(sl, crate::v2::ir::ParseStage::Effect);
                let _ = parse_effect_sentence(&mut err_sub)?;
                err_sub.expect_eof()?;
            }
            if body.is_empty() {
                ts.restore(cp);
                return Err(ts.err("empty `As ~ enters` body"));
            }
            if turned_face_up_only {
                return Ok(Replacement::AsTurnedFaceUp(body));
            }
            return Ok(Replacement::AsEnters(body));
        }
        ts.restore(cp);
    }

    // 0a1. `Reveal the first card you draw (each turn | on each of your turns) [as you draw it]. Whenever you reveal <flt> this way, <body...>`
    // Optional `You may reveal the first card you draw ...` is routed to `StaticAbility::MayRevealFirstCardDrawn`.
    {
        let rcp = ts.checkpoint();
        if ts.eat_phrase(&["reveal", "the", "first", "card", "you", "draw"]) {
            let your_turn_only = if ts.eat_phrase(&["on", "each", "of", "your", "turns"]) {
                Some(true)
            } else if ts.eat_phrase(&["each", "turn"]) {
                Some(false)
            } else {
                None
            };
            if let Some(your_turn_only) = your_turn_only {
                let _ = ts.eat_phrase(&["as", "you", "draw", "it"]);
                if ts.eat_period() {
                    let mut branches: Vec<crate::v2::ir::Effect> = Vec::new();
                    while !ts.is_eof() {
                        if !ts.eat_phrase(&["whenever", "you", "reveal"]) {
                            branches.clear();
                            break;
                        }
                        let Ok(flt) = try_parse(ts, parse_object_filter) else {
                            branches.clear();
                            break;
                        };
                        if !(ts.eat_phrase(&["this", "way"]) && ts.eat_comma()) {
                            branches.clear();
                            break;
                        }
                        let mut branch_body: Vec<crate::v2::ir::Effect> = Vec::new();
                        while !ts.is_eof() && !ts.peek_phrase(&["whenever", "you", "reveal"]) {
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
                            if end == start {
                                let _ = ts.eat_period();
                                continue;
                            }
                            let sl = &ts.tokens[start..end];
                            let mut sub = ts.sub_stream(sl, crate::v2::ir::ParseStage::Effect);
                            if let Ok(effs) = parse_effect_sentence(&mut sub)
                                && !effs.is_empty()
                                && sub.is_eof()
                            {
                                branch_body.extend(effs);
                                ts.commit_substream_eof(end, &sub);
                                let _ = ts.eat_period();
                                continue;
                            }
                            branch_body.clear();
                            break;
                        }
                        if branch_body.is_empty() {
                            branches.clear();
                            break;
                        }
                        branches.push(crate::v2::ir::Effect::BranchCondition {
                            condition: crate::v2::ir::ConditionExpr::PriorActionMatched {
                                action: crate::v2::ir::PriorActionKind::RevealedThisWay,
                                filter: Box::new(flt),
                            },
                            then_body: vec![crate::v2::ir::Effect::ReflexiveTrigger(branch_body)],
                            else_body: Vec::new(),
                        });
                    }
                    if !branches.is_empty() && eat_period_eof(ts) {
                        let mut reveal_and_branches = vec![crate::v2::ir::Effect::ZoneOp {
                            actor: PlayerRef::You,
                            op: crate::v2::ir::ZoneOpKind::Reveal,
                            subject: SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::ThatCard),
                            from: Vec::new(),
                            to: None,
                            modifiers: crate::v2::ir::EntryModifiers::default(),
                            except: None,
                            count: None,
                        }];
                        reveal_and_branches.extend(branches);
                        let mut instead = vec![crate::v2::ir::Effect::ZoneOp {
                            actor: PlayerRef::You,
                            op: crate::v2::ir::ZoneOpKind::Draw,
                            subject: SubjectRef::Player(PlayerRef::You),
                            from: Vec::new(),
                            to: None,
                            modifiers: crate::v2::ir::EntryModifiers::default(),
                            except: None,
                            count: Some(crate::v2::ir::CountSpec {
                                count: ValueExpr::Const(1),
                                up_to: false,
                                any_number: false,
                            }),
                        }];
                        instead.extend(reveal_and_branches);
                        let inner = Replacement::EventInstead {
                            event: TriggerEvent::NthCardDrawn {
                                player: PlayerRef::You,
                                nth: 1,
                            },
                            instead,
                        };
                        let cond = your_turn_only.then_some(crate::v2::ir::ConditionExpr::Flag(
                            crate::v2::ir::ConditionFlag::IsYourTurn,
                        ));
                        return Ok(wrap_while_cond(cond, inner));
                    }
                }
            }
        }
        ts.restore(rcp);
    }

    // 0a. `Double all damage <subj> would deal.`
    {
        let dcp = ts.checkpoint();
        if ts.eat_phrase(&["double", "all", "damage"]) {
            let _ = ts.eat_word("that");
            if let Ok(src_flt) = try_parse(ts, parse_object_filter)
                && ts.eat_phrase(&["would", "deal"])
                && eat_period_eof(ts)
            {
                return Ok(Replacement::ModifyDamage {
                    source: Some(src_flt),
                    target: None,
                    add: 0,
                    factor: 2,
                });
            }
            ts.restore(dcp);
            if ts.eat_phrase(&["double", "all", "damage"])
                && ts.eat_tilde()
                && ts.eat_phrase(&["would", "deal"])
                && eat_period_eof(ts)
            {
                return Ok(Replacement::ModifyDamage {
                    source: None,
                    target: None,
                    add: 0,
                    factor: 2,
                });
            }
        }
        ts.restore(dcp);
    }

    // 0b. `You may have ~ enter [the battlefield] [tapped] as a copy of <flt> [, except ...] [. If/When you do, <effs>]`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["you", "may", "have"]) && ts.eat_tilde() && ts.eat_word("enter") {
            let _ = ts.eat_phrase(&["the", "battlefield"]);
            let enters_tapped = ts.eat_word("tapped");
            if ts.eat_phrase(&["as", "a", "copy", "of"]) {
                let _ = ts.eat_word("any");
                if let Ok(filter) = try_parse(ts, parse_object_filter) {
                    let mut exceptions = crate::v2::clause::tokens::parse_copy_exceptions(ts);
                    parse_extended_copy_exceptions(ts, &mut exceptions);
                    let mut rider = Vec::new();
                    if enters_tapped {
                        rider.push(crate::v2::ir::Effect::MutateObject {
                            subject: SubjectRef::SelfObject,
                            mutation: crate::v2::ir::ObjectMutation::Tap,
                            duration: crate::v2::ir::Duration::Instant,
                        });
                    }
                    let rcp = ts.checkpoint();
                    let (matched_rider, is_reflexive) = if ts.eat_period() {
                        if ts.eat_phrase(&["when", "you", "do"]) {
                            (true, true)
                        } else if ts.eat_phrase(&["if", "you", "do"]) {
                            (true, false)
                        } else {
                            (false, false)
                        }
                    } else {
                        (false, false)
                    };
                    if matched_rider && ts.eat_comma() {
                        let copy_counters_cp = ts.checkpoint();
                        let copied_counters_clause = if (ts.eat_word("it") || ts.eat_tilde())
                            && ts.eat_phrase(&["enters", "with", "additional", "counters"])
                        {
                            let _ = ts.eat_phrase(&["on", "it"]);
                            let head_ok = ts.eat_phrase(&["equal", "to", "the"]) && {
                                let _ = ts.eat_word("same");
                                ts.eat_phrase(&["number", "and", "kinds", "of", "counters"])
                            };
                            let donor_ok = head_ok
                                && match try_parse(ts, parse_subject_ref) {
                                    Ok(SubjectRef::Anaphora(
                                        crate::v2::ir::AnaphoraRef::ThatPermanent
                                        | crate::v2::ir::AnaphoraRef::ThatCreature
                                        | crate::v2::ir::AnaphoraRef::It,
                                    )) => true,
                                    _ => ts.eat_any_phrase(&[
                                        &["the", "copied", "permanent"],
                                        &["the", "copied", "creature"],
                                    ]),
                                };
                            if donor_ok && ts.eat_word("has") {
                                let _ = ts.eat_phrase(&["on", "it"]);
                                true
                            } else {
                                false
                            }
                        } else {
                            false
                        };
                        if copied_counters_clause {
                            exceptions.push(crate::v2::ir::CopyException::CopyCountersFromCopied);
                        } else {
                            ts.restore(copy_counters_cp);
                            if let Some(effs) = parse_effect_sentences_commit(ts)
                                && !effs.is_empty()
                            {
                                if is_reflexive {
                                    rider.push(crate::v2::ir::Effect::ReflexiveTrigger(effs));
                                } else {
                                    rider.extend(effs);
                                }
                            } else {
                                ts.restore(rcp);
                            }
                        }
                    } else {
                        ts.restore(rcp);
                    }
                    if eat_period_eof(ts) {
                        if !rider.is_empty() {
                            return Ok(Replacement::EnterAsCopyWithRider {
                                optional: true,
                                filter,
                                exceptions,
                                rider,
                            });
                        }
                        return Ok(Replacement::EnterAsCopy {
                            optional: true,
                            filter,
                            exceptions,
                        });
                    }
                }
            }
        }
        ts.restore(cp);
    }

    // 0c. `[All] damage that would ...`
    {
        let cp = ts.checkpoint();
        let _ = ts.eat_word("all");
        if ts.eat_phrase(&["damage", "that", "would", "reduce"])
            && let Ok(crate::v2::ir::ValueExpr::PlayerStat {
                player: PlayerRef::You,
                stat: crate::ast::PlayerStatKind::LifeTotal,
            }) = try_parse(ts, parse_value_expr)
            && ts.eat_phrase(&["to", "less", "than"])
            && let Some(floor) = ts.next_number(false)
            && ts.eat_phrase(&["reduces", "it", "to"])
            && ts.next_number(false) == Some(floor)
            && ts.eat_word("instead")
            && eat_period_eof(ts)
        {
            return Ok(Replacement::Rule(ReplacementRuleKind::LifeFloor(floor)));
        }
        ts.restore(cp);
        let _ = ts.eat_word("all");
        if ts.eat_phrase(&["damage", "that", "would", "be", "dealt", "by"])
            && let Ok(src) = try_parse(ts, parse_subject_ref)
            && ts.eat_phrase(&["can't", "be", "prevented"])
            && eat_period_eof(ts)
        {
            return Ok(Replacement::DamageRule(
                DamageReplacement::UnpreventableBySource(src),
            ));
        }
        ts.restore(cp);
        let _ = ts.eat_word("all");
        if ts.eat_phrase(&["damage", "that", "would", "be", "dealt", "to"])
            && let Ok(from) = try_parse(ts, parse_subject_ref)
            && ts.eat_phrase(&["is", "dealt", "to"])
            && let Ok(to) = try_parse(ts, parse_subject_ref)
            && ts.eat_word("instead")
            && eat_period_eof(ts)
        {
            return Ok(Replacement::DamageRule(DamageReplacement::RedirectAll {
                from,
                to,
            }));
        }
        ts.restore(cp);
    }

    // 1. `If ... would ...`
    {
        let if_cp = ts.checkpoint();
        if ts.eat_word("if")
            && let Ok(rep) = try_parse(ts, if_would::parse_if_would_replacement)
        {
            return Ok(rep);
        }
        ts.restore(if_cp);
    }

    // 2a0. `The first time <player> would draw a card / create one or more tokens (each turn | during each of your turns), [you may] <instead>`
    {
        let cp = ts.checkpoint();
        // `The first time <player> would draw a card each turn except the first card <player> draw during each of your draw steps, <player> draw <N> cards instead.`
        if ts.eat_phrase(&["the", "first", "time"])
            && let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && ts.eat_phrase(&["would", "draw"])
            && let Ok(card1) = try_parse(ts, parse_object_filter)
            && card1.any_card
            && ts.eat_phrase(&["each", "turn", "except", "the", "first"])
            && let Ok(card2) = try_parse(ts, parse_object_filter)
            && card2.any_card
            && let Ok(p2) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && p2 == player
            && ts.eat_any_word(&["draw", "draws"])
            && ts.eat_any_phrase(&[
                &["during", "each", "of", "your", "draw", "steps"],
                &["during", "their", "draw", "step"],
                &["during", "your", "draw", "step"],
            ])
            && ts.eat_comma()
            && let Ok(p3) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && p3 == player
            && ts.eat_any_word(&["draw", "draws"])
            && let Some(n) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
            && n >= 1
            && ts.eat_any_word(&["cards", "card"])
            && ts.eat_word("instead")
            && eat_period_eof(ts)
        {
            return Ok(Replacement::FirstExtraDrawEachTurnInstead { player, count: n });
        }
        ts.restore(cp);
        let first_time_cond =
            || crate::v2::ir::ConditionExpr::Flag(crate::v2::ir::ConditionFlag::FirstTimeEachTurn);
        if ts.eat_phrase(&["the", "first", "time"])
            && let Ok(PlayerRef::You) = try_parse(ts, crate::v2::filter::parse_player_ref)
            && ts.eat_word("would")
        {
            let ev = if ts.eat_phrase(&["draw", "a", "card"]) {
                Some(TriggerEvent::PlayerAction {
                    player: PlayerRef::You,
                    action: PlayerTriggerKind::CardDrawn,
                })
            } else if ts.eat_phrase(&["create", "one", "or", "more", "tokens"]) {
                Some(TriggerEvent::PlayerObjectEvent {
                    player: PlayerRef::You,
                    kind: PlayerObjectTriggerKind::CreatesTokens,
                    filter: Some(ObjectFilter {
                        token: Some(true),
                        ..Default::default()
                    }),
                })
            } else {
                None
            };
            let turn_cond = if ts.eat_phrase(&["during", "each", "of", "your", "turns"]) {
                Some(crate::v2::ir::ConditionExpr::And(
                    Box::new(first_time_cond()),
                    Box::new(crate::v2::ir::ConditionExpr::Flag(
                        crate::v2::ir::ConditionFlag::IsYourTurn,
                    )),
                ))
            } else if ts.eat_phrase(&["each", "turn"]) {
                Some(first_time_cond())
            } else {
                None
            };
            if let Some(event) = ev
                && let Some(cond) = turn_cond
                && ts.eat_comma()
            {
                let optional = ts.eat_phrase(&["you", "may"]);
                let m_cp = ts.checkpoint();
                if ts.eat_word("instead")
                    && let Some(instead) = parse_effect_sentences_commit(ts)
                {
                    return Ok(Replacement::ConditionalEnters {
                        condition: cond,
                        inner: Box::new(Replacement::EventInstead {
                            event,
                            instead: wrap_optional(optional, instead),
                        }),
                    });
                }
                ts.restore(m_cp);
                if let Ok(instead) = parse_instead_clause(ts)
                    && eat_period_eof(ts)
                {
                    return Ok(Replacement::ConditionalEnters {
                        condition: cond,
                        inner: Box::new(Replacement::EventInstead {
                            event,
                            instead: wrap_optional(optional, instead),
                        }),
                    });
                }
            }
        }
        ts.restore(cp);
    }

    // 2a1. `The next <val> damage that would be dealt to <from> this turn is dealt to <to> instead.`
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["the", "next"])
            && let Ok(amount) = try_parse(ts, parse_value_expr)
            && ts.eat_phrase(&["damage", "that", "would", "be", "dealt", "to"])
            && let Ok(from) = try_parse(ts, parse_subject_ref)
        {
            let _ = ts.eat_phrase(&["this", "turn"]);
            if ts.eat_phrase(&["is", "dealt", "to"])
                && let Ok(to) = try_parse(ts, parse_subject_ref)
                && ts.eat_word("instead")
            {
                let _ = ts.eat_period();
                if ts.is_eof() {
                    return Ok(Replacement::DamageRule(DamageReplacement::RedirectNext {
                        amount,
                        from,
                        to,
                    }));
                }
            }
        }
        ts.restore(cp);
    }

    // 2a. `The next time ... [this turn], <instead>` (damage redirect/prevent/replace, draw replacement, lose-game replacement)
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["the", "next", "time"]) {
            // 2a-roll: `The next time <target> would roll one or more dice [this turn], instead <they> roll that many dice plus one (and | , then) <you> choose one of those rolls to ignore.`
            {
                let rcp = ts.checkpoint();
                if let Ok(target) = try_parse(ts, crate::v2::filter::parse_player_ref)
                    && ts.eat_phrase(&["would", "roll"])
                    && ts.next_number(false) == Some(1)
                    && ts.eat_phrase(&["or", "more", "dice"])
                {
                    let _ = ts.eat_phrase(&["this", "turn"]);
                    if ts.eat_comma()
                        && ts.eat_word("instead")
                        && matches!(
                            try_parse(ts, crate::v2::filter::parse_player_ref),
                            Ok(PlayerRef::ThatPlayer | PlayerRef::You)
                        )
                        && ts.eat_phrase(&["roll", "that", "many", "dice", "plus"])
                        && ts.next_number(false) == Some(1)
                        && (ts.eat_word("and") || (ts.eat_comma() && ts.eat_word("then")))
                        && matches!(
                            try_parse(ts, crate::v2::filter::parse_player_ref),
                            Ok(PlayerRef::You)
                        )
                        && ts.eat_word("choose")
                        && ts.next_number(false) == Some(1)
                        && ts.eat_phrase(&["of", "those", "rolls", "to", "ignore"])
                        && eat_period_eof(ts)
                    {
                        return Ok(Replacement::RollDicePlusOneOpponentIgnores { target });
                    }
                }
                ts.restore(rcp);
            }
            // 2a-cast-hand: `The next time <player> cast <flt> [from <zone>] [this turn], put <that card> into <hand> instead of into <gy> as it resolves.`
            {
                let ccp = ts.checkpoint();
                if let Ok(player) = try_parse(ts, crate::v2::filter::parse_player_ref)
                    && ts.eat_any_word(&["cast", "casts"])
                    && let Ok(mut filter) = try_parse(ts, parse_object_filter)
                    && !filter.is_empty()
                {
                    let zcp = ts.checkpoint();
                    if ts.eat_word("from")
                        && let Ok(z) = try_parse(ts, crate::v2::filter::parse_zone_ref)
                    {
                        filter.zones.push(z);
                    } else {
                        ts.restore(zcp);
                    }
                    let _ = ts.eat_phrase(&["this", "turn"]);
                    if ts.eat_comma()
                        && ts.eat_word("put")
                        && matches!(
                            try_parse(ts, parse_subject_ref),
                            Ok(SubjectRef::Anaphora(_))
                        )
                        && ts.eat_word("into")
                        && let Ok(hand_z) = try_parse(ts, crate::v2::filter::parse_zone_ref)
                        && hand_z.zone == crate::v2::ir::ZoneKind::Hand
                        && ts.eat_phrase(&["instead", "of", "into"])
                        && let Ok(gy_z) = try_parse(ts, crate::v2::filter::parse_zone_ref)
                        && gy_z.zone == crate::v2::ir::ZoneKind::Graveyard
                        && ts.eat_phrase(&["as", "it", "resolves"])
                        && eat_period_eof(ts)
                    {
                        return Ok(Replacement::SpellResolvesToHandInstead { player, filter });
                    }
                }
                ts.restore(ccp);
            }
            // 2a-draw: `The next time you would draw a card [this turn], <instead>`
            {
                let dcp = ts.checkpoint();
                if ts.eat_phrase(&["you", "would", "draw", "a", "card"]) {
                    let this_turn = ts.eat_phrase(&["this", "turn"]);
                    if ts.eat_comma() {
                        let bcp = ts.checkpoint();
                        if let Ok(instead) = try_parse(ts, parse_instead_clause)
                            && eat_period_eof(ts)
                        {
                            let instead = if this_turn {
                                vec![crate::v2::ir::Effect::ScopedDuration {
                                    duration: crate::v2::ir::Duration::UntilEndOfTurn,
                                    body: instead,
                                }]
                            } else {
                                instead
                            };
                            return Ok(Replacement::EventInstead {
                                event: TriggerEvent::PlayerAction {
                                    player: PlayerRef::You,
                                    action: PlayerTriggerKind::CardDrawn,
                                },
                                instead,
                            });
                        }
                        ts.restore(bcp);
                        if ts.eat_word("instead") {
                            let icp = ts.checkpoint();
                            // `put the top <card> of the exiled pile into <hand>`
                            if ts.eat_phrase(&["put", "the", "top"])
                                && let Ok(c_flt) = try_parse(ts, parse_object_filter)
                                && c_flt.any_card
                                && ts.eat_phrase(&["of", "the", "exiled", "pile", "into"])
                                && let Ok(dest_z) = try_parse(ts, crate::v2::filter::parse_zone_ref)
                                && eat_period_eof(ts)
                            {
                                let exile_zone = crate::v2::ir::ZoneRef {
                                    zone: crate::v2::ir::ZoneKind::Exile,
                                    owner: crate::v2::ir::ZoneOwner::Default,
                                };
                                let move_body = vec![crate::v2::ir::Effect::ZoneOp {
                                    actor: PlayerRef::You,
                                    op: crate::v2::ir::ZoneOpKind::Move,
                                    subject: SubjectRef::TopCardOf(exile_zone),
                                    from: vec![exile_zone],
                                    to: Some(crate::v2::ir::ZoneDest {
                                        zone: dest_z.zone,
                                        owner: dest_z.owner,
                                        library_position: None,
                                        library_order: None,
                                        under_control: None,
                                    }),
                                    modifiers: crate::v2::ir::EntryModifiers::default(),
                                    except: None,
                                    count: None,
                                }];
                                let instead = if this_turn {
                                    vec![crate::v2::ir::Effect::ScopedDuration {
                                        duration: crate::v2::ir::Duration::UntilEndOfTurn,
                                        body: move_body,
                                    }]
                                } else {
                                    move_body
                                };
                                return Ok(Replacement::NextDrawInstead {
                                    player: PlayerRef::You,
                                    instead,
                                });
                            }
                            ts.restore(icp);
                            // `look at the top <val> cards of <lib>, put all but 1 of <them> <dest>, then <eff>[. X can't be 0]`
                            if ts.eat_phrase(&["look", "at", "the", "top"])
                                && let Ok(val) = try_parse(ts, parse_value_expr)
                                && ts.eat_phrase(&["cards", "of"])
                                && let Ok(lib_z) = try_parse(ts, crate::v2::filter::parse_zone_ref)
                                && lib_z.zone == crate::v2::ir::ZoneKind::Library
                                && ts.eat_comma()
                                && ts.eat_phrase(&["put", "all", "but"])
                                && ts.next_number(false) == Some(1)
                                && ts.eat_word("of")
                                && matches!(
                                    try_parse(ts, parse_subject_ref),
                                    Ok(SubjectRef::Anaphora(_))
                                )
                                && let Ok((dest, _)) =
                                    try_parse(ts, crate::v2::filter::parse_zone_dest)
                                && ts.eat_comma()
                                && ts.eat_word("then")
                            {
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
                                let mut tail_sub = ts.sub_stream(
                                    &ts.tokens[start..end],
                                    crate::v2::ir::ParseStage::Effect,
                                );
                                if let Ok(tail_effs) = parse_effect_sentence(&mut tail_sub)
                                    && !tail_effs.is_empty()
                                    && tail_sub.is_eof()
                                {
                                    ts.commit_substream_eof(end, &tail_sub);
                                    let mut draw_body = vec![
                                        crate::v2::ir::Effect::ZoneOp {
                                            actor: PlayerRef::You,
                                            op: crate::v2::ir::ZoneOpKind::LookTop {
                                                reveal: false,
                                            },
                                            subject: SubjectRef::Player(PlayerRef::You),
                                            from: vec![lib_z],
                                            to: None,
                                            modifiers: crate::v2::ir::EntryModifiers::default(),
                                            except: None,
                                            count: Some(crate::v2::ir::CountSpec {
                                                count: val,
                                                up_to: false,
                                                any_number: false,
                                            }),
                                        },
                                        crate::v2::ir::Effect::PromptChoice {
                                            chooser: PlayerRef::You,
                                            kind: crate::v2::ir::ChoiceKind::ChooseObject(
                                                SubjectRef::OneOfThem(ValueExpr::Const(1)),
                                            ),
                                        },
                                        crate::v2::ir::Effect::ZoneOp {
                                            actor: PlayerRef::You,
                                            op: crate::v2::ir::ZoneOpKind::Move,
                                            subject: SubjectRef::Anaphora(
                                                crate::v2::ir::AnaphoraRef::TheRest,
                                            ),
                                            from: Vec::new(),
                                            to: Some(dest),
                                            modifiers: crate::v2::ir::EntryModifiers::default(),
                                            except: None,
                                            count: None,
                                        },
                                    ];
                                    draw_body.extend(tail_effs);
                                    let mut instead = Vec::new();
                                    let xcp = ts.checkpoint();
                                    if ts.eat_period()
                                        && ts.eat_phrase(&["x", "can't", "be"])
                                        && ts.next_number(false) == Some(0)
                                    {
                                        instead.push(crate::v2::ir::Effect::Restriction(vec![
                                            crate::v2::ir::ActivationRestriction::OnlyIf(Box::new(
                                                crate::v2::ir::ConditionExpr::Not(Box::new(
                                                    crate::v2::ir::ConditionExpr::Compare {
                                                        lhs: Box::new(ValueExpr::Var(
                                                            crate::v2::ir::VarName::X,
                                                        )),
                                                        op: crate::ast::CompareOp::Eq,
                                                        rhs: Box::new(ValueExpr::Const(0)),
                                                    },
                                                )),
                                            )),
                                        ]));
                                    } else {
                                        ts.restore(xcp);
                                    }
                                    if this_turn {
                                        instead.push(crate::v2::ir::Effect::ScopedDuration {
                                            duration: crate::v2::ir::Duration::UntilEndOfTurn,
                                            body: draw_body,
                                        });
                                    } else {
                                        instead.extend(draw_body);
                                    }
                                    if eat_period_eof(ts) {
                                        return Ok(Replacement::NextDrawInstead {
                                            player: PlayerRef::You,
                                            instead,
                                        });
                                    }
                                }
                            }
                        }
                    }
                }
                ts.restore(dcp);
            }
            // 2a-lose: `The next time you would lose the game this turn, <instead>`
            {
                let lcp = ts.checkpoint();
                if ts.eat_phrase(&["you", "would", "lose", "the", "game"]) {
                    let _ = ts.eat_phrase(&["this", "turn"]);
                    if ts.eat_comma()
                        && let Ok(instead) = parse_instead_clause(ts)
                        && eat_period_eof(ts)
                    {
                        return Ok(Replacement::EventInstead {
                            event: TriggerEvent::PlayerAction {
                                player: PlayerRef::You,
                                action: PlayerTriggerKind::LosesGame,
                            },
                            instead,
                        });
                    }
                }
                ts.restore(lcp);
            }
            // 2a-dmg-to: `The next time [combat] damage would be dealt to <tgt> this turn, <instead>`
            {
                let d2cp = ts.checkpoint();
                let combat_only = ts.eat_word("combat");
                if ts.eat_phrase(&["damage", "would", "be", "dealt", "to"])
                    && let Ok(tgt) = try_parse(ts, parse_subject_ref)
                {
                    let _ = ts.eat_phrase(&["this", "turn"]);
                    if ts.eat_comma()
                        && let Ok(instead) = parse_instead_clause(ts)
                        && eat_period_eof(ts)
                    {
                        return Ok(Replacement::EventInstead {
                            event: TriggerEvent::DealtDamage {
                                subject: tgt,
                                combat_only,
                            },
                            instead,
                        });
                    }
                }
                ts.restore(d2cp);
            }
            let mut src_flt = ObjectFilter::default();
            let mut parsed_source = false;
            {
                let scp = ts.checkpoint();
                if ts.eat_word("a") || ts.eat_word("an") {
                    if let Some(w) = ts.peek_word()
                        && let Some(c) = crate::vocab::lookup_color(&w.to_ascii_lowercase())
                    {
                        ts.next_word();
                        src_flt.any_colors = src_flt.any_colors.union(c);
                    } else if let Some(w) = ts.peek_word()
                        && let Some(ct) = crate::vocab::lookup_card_type(&w.to_ascii_lowercase())
                    {
                        ts.next_word();
                        src_flt.any_types = src_flt.any_types.union(ct);
                    }
                    if ts.eat_word("source") {
                        parsed_source = true;
                        let _ = ts.eat_phrase(&["of", "your", "choice"]);
                        if ts.eat_phrase(&["of", "the", "chosen", "color"]) {
                            src_flt
                                .predicates
                                .push(crate::v2::ir::FilterPredicate::OfChosenColor);
                        } else if ts.eat_phrase(&["you", "control"]) {
                            src_flt.controller = Some(crate::ast::ControllerRelation::You);
                        }
                    }
                }
                if !parsed_source {
                    ts.restore(scp);
                }
            }
            if !parsed_source && let Ok(f) = try_parse(ts, parse_object_filter) {
                src_flt = f;
                parsed_source = true;
            }
            if parsed_source && ts.eat_phrase(&["would", "deal", "damage"]) {
                let target = if ts.eat_word("to") {
                    opt(ts, parse_subject_ref)
                } else {
                    None
                };
                let _ = ts.eat_phrase(&["this", "turn"]);
                if ts.eat_comma() {
                    // `prevent half that damage, rounded down/up`
                    {
                        let hcp = ts.checkpoint();
                        if ts.eat_phrase(&["prevent", "half", "that", "damage"]) {
                            let rounding = if ts.eat_rounded_modifier() == Some(true) {
                                crate::ast::Rounding::Up
                            } else {
                                crate::ast::Rounding::Down
                            };
                            if eat_period_eof(ts) {
                                return Ok(Replacement::DamageRule(
                                    DamageReplacement::PreventFixed {
                                        source: Some(src_flt),
                                        target,
                                        amount: ValueExpr::Div {
                                            expr: Box::new(ValueExpr::PriorActionCount(
                                                crate::v2::ir::PriorActionKind::ThatMany,
                                            )),
                                            denom: 2,
                                            rounding,
                                        },
                                    },
                                ));
                            }
                        }
                        ts.restore(hcp);
                    }
                    // `that damage is dealt to <to> instead` (only when unfiltered source & explicit target)
                    if src_flt == ObjectFilter::default()
                        && let Some(from) = target.clone()
                    {
                        let rcp = ts.checkpoint();
                        if ts.eat_any_phrase(&[
                            &["that", "damage", "is", "dealt", "to"],
                            &["that", "source", "deals", "that", "damage", "to"],
                            &["that", "creature", "deals", "that", "damage", "to"],
                            &["it", "deals", "that", "damage", "to"],
                        ]) && let Ok(to) = try_parse(ts, parse_subject_ref)
                            && ts.eat_word("instead")
                            && eat_period_eof(ts)
                        {
                            return Ok(Replacement::DamageRule(DamageReplacement::RedirectAll {
                                from,
                                to,
                            }));
                        }
                        ts.restore(rcp);
                    }
                    {
                        let pcp = ts.checkpoint();
                        if ts.eat_word("prevent")
                            && let Ok(amount) = try_parse(ts, parse_value_expr)
                            && ts.eat_phrase(&["of", "that", "damage"])
                            && eat_period_eof(ts)
                        {
                            return Ok(Replacement::DamageRule(DamageReplacement::PreventFixed {
                                source: Some(src_flt),
                                target,
                                amount,
                            }));
                        }
                        ts.restore(pcp);
                    }
                    if let Ok(instead) = parse_instead_clause(ts) {
                        let _ = ts.eat_period();
                        ts.expect_eof()?;
                        return Ok(Replacement::DamageRule(DamageReplacement::ReplaceNext {
                            source: Some(src_flt),
                            target,
                            instead,
                        }));
                    }
                }
            }
        }
        ts.restore(cp);
    }

    // 2. `The next <flt> you cast this turn enters with [a number of] [additional] <kind> counters on it equal to <val>`
    if ts.eat_phrase(&["the", "next"]) {
        let flt = parse_object_filter(ts)?;
        if ts.eat_phrase(&["you", "cast", "this", "turn", "enters", "with"])
            || ts.eat_phrase(&["this", "turn", "enters", "with"])
        {
            let _ = ts.eat_phrase(&["a", "number", "of"]);
            let additional = ts.eat_word("additional");
            let kind = parse_counter_kind(ts)?;
            if (ts.eat_word("counters") || ts.eat_word("counter"))
                && ts.eat_phrase(&["on", "it", "equal", "to"])
            {
                let count = parse_value_expr(ts)?;
                let _ = ts.eat_period();
                ts.expect_eof()?;
                return Ok(Replacement::EntersWithCounters {
                    subject: Some(SubjectRef::Group(Box::new(flt))),
                    kind,
                    count,
                    additional,
                });
            }
        }
        return Err(ts.err("unsupported `The next ... enters with ...` replacement"));
    }

    // 3. `~ escapes with ...` / `~ enters tapped [unless <cond>]` / `~ enters with ...`
    if ts.eat_tilde() || ts.eat_word("it") {
        if ts.eat_phrase(&["escapes", "with"]) {
            if let Some(quoted) = ts.next_quoted()
                && let Ok(compiled) = ts.compile_quoted_permanent_ability(quoted)
            {
                let _ = ts.eat_period();
                ts.expect_eof()?;
                return Ok(grant_self_as_enters(compiled));
            }
            {
                let ccp = ts.checkpoint();
                if ts.eat_phrase(&["your", "choice", "of"])
                    && ts.eat_any_word(&["a", "an"])
                    && let Ok(kind1) = try_parse(ts, parse_counter_kind)
                    && ts.eat_any_word(&["counter", "counters"])
                    && ts.eat_word("or")
                    && ts.eat_any_word(&["a", "an"])
                    && let Ok(kind2) = try_parse(ts, parse_counter_kind)
                    && ts.eat_any_word(&["counter", "counters"])
                    && ts.eat_phrase(&["on", "it"])
                {
                    let _ = ts.eat_period();
                    ts.expect_eof()?;
                    return Ok(Replacement::Rule(
                        ReplacementRuleKind::EntersWithChoiceCounter { kind1, kind2 },
                    ));
                }
                ts.restore(ccp);
            }
            // `~ escapes with a <kw> counter on (it|him|her) if an exiled creature card had <kw>. The same is true for <kw_list>.` (`Zagreus`)
            {
                let zcp = ts.checkpoint();
                if ts.eat_any_word(&["a", "an"])
                    && let Ok(first_kw) = try_parse(ts, crate::v2::keywords::parse_keyword_kind)
                    && ts.eat_word("counter")
                    && ts.eat_word("on")
                    && ts.eat_any_word(&["it", "him", "her"])
                    && ts.eat_phrase(&["if", "an", "exiled", "creature", "card", "had"])
                    && let Ok(cond_kw) = try_parse(ts, crate::v2::keywords::parse_keyword_kind)
                    && cond_kw == first_kw
                {
                    let mut kws = vec![first_kw];
                    let _ = ts.eat_period();
                    if ts.eat_phrase(&["the", "same", "is", "true", "for"])
                        && let Ok((more, _)) =
                            try_parse(ts, crate::v2::keywords::parse_keyword_list)
                    {
                        for spec in more {
                            if !kws.contains(&spec.kind) {
                                kws.push(spec.kind);
                            }
                        }
                    }
                    let _ = ts.eat_period();
                    if ts.is_eof() {
                        return Ok(Replacement::Rule(
                            ReplacementRuleKind::EscapesWithKeywordCountersFromExiled(kws),
                        ));
                    }
                }
                ts.restore(zcp);
            }
            let count = if ts.eat_any_word(&["a", "an"]) {
                ValueExpr::Const(1)
            } else {
                parse_value_expr(ts)?
            };
            let kind = parse_counter_kind(ts)?;
            if ts.eat_any_word(&["counters", "counter"]) && ts.eat_phrase(&["on", "it"]) {
                let _ = ts.eat_word("instead");
                let _ = ts.eat_period();
                let esc =
                    Replacement::Rule(ReplacementRuleKind::EscapesWithCounters { kind, count });
                if ts.is_eof() {
                    return Ok(esc);
                }
                // `. When it enters this way, <effs>` (`Pharika's Spawn`)
                let wcp = ts.checkpoint();
                if ts.eat_phrase(&["when", "it", "enters", "this", "way"])
                    && ts.eat_comma()
                    && let Some(effs) = parse_effect_sentences_commit(ts)
                    && !effs.is_empty()
                    && eat_period_eof(ts)
                {
                    return Ok(Replacement::Compound(vec![
                        esc,
                        Replacement::ConditionalEnters {
                            condition: crate::v2::ir::ConditionExpr::EventCheck(
                                crate::v2::ir::EventCheckKind::KeywordCostPaid(
                                    crate::v2::ir::KeywordKind::Escape,
                                ),
                            ),
                            inner: Box::new(Replacement::AsEnters(vec![
                                crate::v2::ir::Effect::ReflexiveTrigger(effs),
                            ])),
                        },
                    ]));
                }
                ts.restore(wcp);
                ts.expect_eof()?;
            }
        }
        // `~ enters by being (flipped from a height of at least N foot/feet | thrown from a distance of at least N feet). [If <cond>, <body>.]` (`Trapeze Artist`, `Slaying Mantis`)
        {
            let pcp = ts.checkpoint();
            if ts.eat_phrase(&["enters", "by", "being"]) {
                let action_opt = if ts
                    .eat_phrase(&["flipped", "from", "a", "height", "of", "at", "least"])
                    && let Some(n) = ts.next_number(false)
                    && let Ok(feet) = u32::try_from(n)
                    && ts.eat_any_word(&["foot", "feet"])
                {
                    Some(crate::v2::ir::PhysicalEntryAction::FlippedFromHeightFeet(
                        feet,
                    ))
                } else if ts.eat_phrase(&["thrown", "from", "a", "distance", "of", "at", "least"])
                    && let Some(n) = ts.next_number(false)
                    && let Ok(feet) = u32::try_from(n)
                    && ts.eat_any_word(&["foot", "feet"])
                {
                    Some(crate::v2::ir::PhysicalEntryAction::ThrownFromDistanceFeet(
                        feet,
                    ))
                } else {
                    None
                };
                if let Some(action) = action_opt {
                    let _ = ts.eat_period();
                    if ts.is_eof() {
                        return Ok(Replacement::EntersByPhysicalAction {
                            action,
                            fail_condition: None,
                            fail_body: Vec::new(),
                        });
                    }
                    if ts.eat_word("if")
                        && let Ok(cond) = try_parse(ts, crate::v2::condition::parse_condition)
                        && ts.eat_comma()
                        && let Ok(body) = try_parse(ts, parse_effect_sentence)
                        && eat_period_eof(ts)
                    {
                        return Ok(Replacement::EntersByPhysicalAction {
                            action,
                            fail_condition: Some(cond),
                            fail_body: body,
                        });
                    }
                }
            }
            ts.restore(pcp);
        }
        if ts.eat_any_phrase(&[
            &["enters", "the", "battlefield", "tapped"],
            &["enters", "tapped"],
        ]) {
            // Support `~ enters tapped [and] with N <kind> counters on it`
            let wcp = ts.checkpoint();
            if ts.eat_phrase(&["and", "with"]) || ts.eat_word("with") {
                let count_opt = if ts.eat_word("a") || ts.eat_word("an") {
                    Some(ValueExpr::Const(1))
                } else {
                    try_parse(ts, parse_value_expr).ok()
                };
                if let Some(count) = count_opt
                    && let Ok(kind) = try_parse(ts, parse_counter_kind)
                    && (ts.eat_word("counters") || ts.eat_word("counter"))
                    && ts.eat_phrase(&["on", "it"])
                {
                    let _ = ts.eat_period();
                    ts.expect_eof()?;
                    return Ok(Replacement::Compound(vec![
                        Replacement::EntersTapped { unless: None },
                        Replacement::EntersWithCounters {
                            subject: None,
                            kind,
                            count,
                            additional: false,
                        },
                    ]));
                }
                ts.restore(wcp);
            }
            let unless = if ts.eat_word("unless") {
                Some(parse_static_condition(ts)?)
            } else {
                None
            };
            let _ = ts.eat_period();
            if !ts.is_eof()
                && ts.peek_word().is_some_and(|w| w.eq_ignore_ascii_case("as"))
                && let Ok(second) = try_parse(ts, parse_replacement)
            {
                ts.expect_eof()?;
                return Ok(Replacement::Compound(vec![
                    Replacement::EntersTapped { unless },
                    second,
                ]));
            }
            ts.expect_eof()?;
            return Ok(Replacement::EntersTapped { unless });
        }
        if ts.eat_any_phrase(&[
            &["enters", "the", "battlefield", "with"],
            &["enters", "with"],
        ]) {
            // `~ enters with a token copy of <CardName> attached to it` (`Domesticated Mammoth`)
            {
                let dcp = ts.checkpoint();
                if ts.eat_phrase(&["a", "token", "copy", "of"])
                    && let Some(card_name) =
                        crate::v2::static_ability::cond_ext::parse_card_name_words(ts)
                    && ts.eat_phrase(&["attached", "to", "it"])
                    && eat_period_eof(ts)
                {
                    return Ok(Replacement::EntersWithAttachedTokenCopy { card_name });
                }
                ts.restore(dcp);
            }
            // `~ enters with your choice of a/an <k1> counter or a/an <k2> counter on it`
            // `~ enters with your choice of a/an <k1>, <k2>, or <k3> counter on it` (`Denry Klin`)
            // `~ enters with your choice of two different counters on it from among <k1>, <k2>, and <k3>` (`Grimdancer`)
            {
                let ccp = ts.checkpoint();
                if ts.eat_phrase(&["your", "choice", "of"]) {
                    // `two different counters on it from among <k1>, <k2>, and <k3>`
                    let gcp = ts.checkpoint();
                    if let Some(n) = ts.next_number(false)
                        && let Ok(n_u8) = u8::try_from(n)
                        && n_u8 >= 2
                        && ts.eat_phrase(&["different", "counters", "on", "it", "from", "among"])
                    {
                        let mut kinds = Vec::new();
                        while let Ok(k) = try_parse(ts, parse_counter_kind) {
                            kinds.push(k);
                            let sep = ts.checkpoint();
                            let had_comma = ts.eat_comma();
                            let had_conj = ts.eat_any_word(&["and", "or"]);
                            if !had_comma && !had_conj {
                                ts.restore(sep);
                                break;
                            }
                        }
                        if kinds.len() >= usize::from(n_u8) && eat_period_eof(ts) {
                            let modes = kinds
                                .into_iter()
                                .map(|kind| crate::v2::ir::ModalMode {
                                    body: vec![crate::v2::ir::Effect::MutateObject {
                                        subject: SubjectRef::SelfObject,
                                        mutation: crate::v2::ir::ObjectMutation::PutCounters {
                                            kind,
                                            count: ValueExpr::Const(1),
                                        },
                                        duration: crate::v2::ir::Duration::Instant,
                                    }],
                                })
                                .collect();
                            return Ok(Replacement::AsEnters(vec![
                                crate::v2::ir::Effect::PromptChoice {
                                    chooser: PlayerRef::You,
                                    kind: crate::v2::ir::ChoiceKind::Modal {
                                        count: crate::v2::ir::ChoiceCount::Exact(n_u8),
                                        modes,
                                    },
                                },
                            ]));
                        }
                    }
                    ts.restore(gcp);
                    if (ts.eat_word("a") || ts.eat_word("an"))
                        && let Ok(kind1) = try_parse(ts, parse_counter_kind)
                    {
                        let two_cp = ts.checkpoint();
                        if (ts.eat_word("counter") || ts.eat_word("counters"))
                            && ts.eat_word("or")
                            && (ts.eat_word("a") || ts.eat_word("an"))
                            && let Ok(kind2) = try_parse(ts, parse_counter_kind)
                            && (ts.eat_word("counter") || ts.eat_word("counters"))
                            && ts.eat_phrase(&["on", "it"])
                            && eat_period_eof(ts)
                        {
                            return Ok(Replacement::Rule(
                                ReplacementRuleKind::EntersWithChoiceCounter { kind1, kind2 },
                            ));
                        }
                        ts.restore(two_cp);
                        let mut kinds = vec![kind1];
                        while ts.eat_comma() || ts.eat_word("or") {
                            let _ = ts.eat_word("or");
                            let _ = ts.eat_any_word(&["a", "an"]);
                            if let Ok(k) = try_parse(ts, parse_counter_kind) {
                                kinds.push(k);
                            } else {
                                break;
                            }
                        }
                        if kinds.len() >= 2
                            && ts.eat_any_word(&["counter", "counters"])
                            && ts.eat_phrase(&["on", "it"])
                            && eat_period_eof(ts)
                        {
                            let branches = kinds
                                .into_iter()
                                .map(|kind| {
                                    vec![crate::v2::ir::Effect::MutateObject {
                                        subject: SubjectRef::SelfObject,
                                        mutation: crate::v2::ir::ObjectMutation::PutCounters {
                                            kind,
                                            count: ValueExpr::Const(1),
                                        },
                                        duration: crate::v2::ir::Duration::Instant,
                                    }]
                                })
                                .collect();
                            return Ok(Replacement::AsEnters(vec![
                                crate::v2::ir::Effect::PromptChoice {
                                    chooser: PlayerRef::You,
                                    kind: crate::v2::ir::ChoiceKind::ChooseBranch(branches),
                                },
                            ]));
                        }
                    }
                }
                ts.restore(ccp);
            }
            // `~ enters with <kws> and with <count> <kind> counters on it [, where X is ...]`
            let mut leading_kws: Option<Vec<crate::v2::ir::KeywordSpec>> = None;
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
            if let Ok(rep) = parse_enters_with_counters_body(ts, leading_kws) {
                return Ok(rep);
            }
        }
    }

    Err(ts.err("expected replacement effect"))
}

pub(super) fn parse_enters_with_counters_body(
    ts: &mut TokenStream<'_>,
    leading_kws: Option<Vec<crate::v2::ir::KeywordSpec>>,
) -> PResult<Replacement> {
    let mut counter_entries: Vec<Replacement> = Vec::new();
    let mut deferred_equal_to = false;
    let mut pre_additional = false;
    loop {
        let mut additional = pre_additional;
        let count_opt = if pre_additional {
            pre_additional = false;
            if ts.eat_any_word(&["a", "an"]) {
                Some(ValueExpr::Const(1))
            } else if let Ok(v) = try_parse(ts, parse_value_expr) {
                Some(v)
            } else {
                Some(ValueExpr::Const(1))
            }
        } else if ts.eat_phrase(&["a", "number", "of"]) {
            deferred_equal_to = true;
            None
        } else if ts.eat_phrase(&["an", "additional"]) {
            additional = true;
            Some(ValueExpr::Const(1))
        } else if ts.eat_word("a") || ts.eat_word("an") {
            Some(ValueExpr::Const(1))
        } else {
            Some(parse_value_expr(ts)?)
        };
        if ts.eat_word("additional") {
            additional = true;
        }
        let kind = parse_counter_kind(ts)?;
        if !(ts.eat_word("counters") || ts.eat_word("counter")) {
            return Err(ts.err("expected `counter` or `counters`"));
        }
        let had_on_it = ts.eat_phrase(&["on", "it"]);
        let mut count = if let Some(c) = count_opt {
            if let Some(scale) = parse_enters_scale_expr(ts) {
                if c == ValueExpr::Const(1) {
                    scale
                } else {
                    ValueExpr::Mul(Box::new(c), Box::new(scale))
                }
            } else {
                c
            }
        } else if deferred_equal_to && ts.eat_phrase(&["equal", "to"]) {
            parse_static_value_expr(ts)?
        } else {
            return Err(
                ts.err("expected `equal to <val>` after `a number of <kind> counters on it`")
            );
        };
        {
            let wcp = ts.checkpoint();
            if ts.eat_comma() && ts.eat_phrase(&["where", "x", "is"]) {
                count = parse_static_value_expr(ts)?;
            } else {
                ts.restore(wcp);
            }
        }
        counter_entries.push(Replacement::EntersWithCounters {
            subject: None,
            kind,
            count,
            additional,
        });
        // Multi-counter list: `, a <kind> counter`, `and a <kind> counter`, `plus an additional <kind> counter on it`
        let next_cp = ts.checkpoint();
        if !had_on_it && (ts.eat_comma() || ts.eat_word("and")) {
            let _ = ts.eat_word("and");
            continue;
        }
        if had_on_it {
            let was_plus_add = ts.eat_phrase(&["plus", "an", "additional"]);
            if (was_plus_add || ts.eat_word("and"))
                && !ts
                    .peek_word()
                    .is_some_and(|w| w.eq_ignore_ascii_case("with"))
            {
                let probe_cp = ts.checkpoint();
                if ts.peek_word().is_some_and(|w| {
                    let l = w.to_ascii_lowercase();
                    l == "a"
                        || l == "an"
                        || l == "+1/+1"
                        || crate::vocab::parse_number_word(&l).is_some()
                }) || matches!(
                    ts.peek().map(|t| &t.kind),
                    Some(
                        crate::v2::lexer::TokenKind::Number(_)
                            | crate::v2::lexer::TokenKind::PtMod(_, _)
                    )
                ) {
                    pre_additional = was_plus_add;
                    continue;
                }
                ts.restore(probe_cp);
            }
        }
        ts.restore(next_cp);
        if !had_on_it {
            return Err(ts.err("expected `on it` after counters"));
        }
        break;
    }
    if let Some(kws) = leading_kws {
        counter_entries.push(Replacement::Rule(ReplacementRuleKind::EntersWithKeywords(
            kws,
        )));
    }
    let kwcp = ts.checkpoint();
    if ts.eat_phrase(&["and", "with"]) {
        if let Some(quoted) = ts.next_quoted() {
            if let Ok(compiled) = ts.compile_quoted_permanent_ability(quoted) {
                counter_entries.push(grant_self_as_enters(compiled));
            } else {
                ts.restore(kwcp);
            }
        } else if let Ok((kws, _)) = try_parse(ts, crate::v2::keywords::parse_keyword_list) {
            counter_entries.push(Replacement::Rule(ReplacementRuleKind::EntersWithKeywords(
                kws,
            )));
        } else {
            ts.restore(kwcp);
        }
    }
    let cond = if ts.eat_word("if") {
        Some(parse_static_condition(ts)?)
    } else if ts.eat_word("unless") {
        Some(crate::v2::ir::ConditionExpr::Not(Box::new(
            parse_static_condition(ts)?,
        )))
    } else {
        None
    };
    let _ = ts.eat_period();
    ts.expect_eof()?;
    let base = if counter_entries.len() == 1 {
        counter_entries.remove(0)
    } else {
        Replacement::Compound(counter_entries)
    };
    Ok(wrap_while_cond(cond, base))
}

fn parse_enters_scale_expr(ts: &mut TokenStream<'_>) -> Option<ValueExpr> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["for", "each", "creature", "that", "convoked", "it"]) {
        return Some(ValueExpr::ConvokedCount);
    }
    if ts.eat_phrase(&["for", "each", "counter", "removed", "this", "way"]) {
        return Some(ValueExpr::PriorActionCount(
            crate::v2::ir::PriorActionKind::CountersRemovedThisWay,
        ));
    }
    if ts.eat_phrase(&["for", "each", "other", "spell", "cast", "this", "turn"]) {
        return Some(ValueExpr::EventCountThisTurn {
            event: crate::v2::ir::TurnEventKind::SpellCast,
            player: None,
            exclude_first: true,
        });
    }
    if ts.eat_phrase(&["for", "each", "mana", "spent", "to", "cast", "it"]) {
        return Some(ValueExpr::ManaPaidThisWay);
    }
    if ts.eat_phrase(&["for", "each", "card", "exiled", "this", "way"]) {
        return Some(ValueExpr::PriorActionCount(
            crate::v2::ir::PriorActionKind::ExiledThisWay,
        ));
    }
    if ts.eat_phrase(&["for", "each", "different", "mana", "cost", "among"])
        && let Ok(flt) = try_parse(ts, parse_object_filter)
    {
        return Some(ValueExpr::DistinctManaCostsAmong(Box::new(flt)));
    }
    ts.restore(cp);
    if ts.eat_phrase(&["for", "each"])
        && let Some(mc) = ts.eat_mana_cost()
        && ts.eat_phrase(&["spent", "to", "cast"])
        && (ts.eat_word("it") || ts.eat_tilde() || ts.eat_phrase(&["this", "spell"]))
    {
        return Some(ValueExpr::ManaGroupSpentToCast(mc));
    }
    ts.restore(cp);
    opt(ts, crate::v2::value::parse_for_each_expr)
}

fn parse_as_enters_pt_choices(ts: &mut TokenStream<'_>) -> Option<Vec<Vec<crate::v2::ir::Effect>>> {
    let mut branches: Vec<Vec<crate::v2::ir::Effect>> = Vec::new();
    loop {
        let _ = ts.eat_word("a") || ts.eat_word("an");
        let (p, t) = ts.next_base_pt()?;
        let mut subtypes = Vec::new();
        let mut add_types = crate::ast::CardTypeMask::EMPTY;
        while let Some(w) = ts.peek_word() {
            let low = w.to_ascii_lowercase();
            if let Some(ct) = crate::vocab::lookup_card_type(&low) {
                ts.next_word();
                add_types = add_types.union(ct);
            } else if let Some(sub) = ts.vocab.lookup_subtype(&low) {
                ts.next_word();
                subtypes.push(sub.to_string());
            } else {
                break;
            }
        }
        let keywords = if ts.eat_word("with") {
            try_parse(ts, crate::v2::filter::parse_keyword_list)
                .map(|(k, _)| k)
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let keep_existing_types = ts.eat_in_addition_to_other_types();
        branches.push(vec![crate::v2::ir::Effect::MutateObject {
            subject: SubjectRef::SelfObject,
            mutation: crate::v2::ir::ObjectMutation::BecomeCreatureTypes {
                subtypes,
                add_types,
                keep_existing_types,
                base_pt: Some((p, t)),
                keywords,
            },
            duration: crate::v2::ir::Duration::Permanent,
        }]);
        let had_comma = ts.eat_comma();
        let had_or = ts.eat_word("or");
        if had_comma || had_or {
            continue;
        }
        break;
    }
    if branches.len() >= 2 {
        Some(branches)
    } else {
        None
    }
}

fn eat_shared_among_craft_cards(ts: &mut TokenStream<'_>) -> Option<u8> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["shared", "among"])
        && let Some(n) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
        && n >= 1
        && ts.eat_phrase(&["exiled", "cards", "used", "to", "craft"])
        && (ts.eat_word("it") || ts.eat_tilde())
    {
        return Some(n);
    }
    ts.restore(cp);
    None
}

fn parse_as_enters_choice_item(ts: &mut TokenStream<'_>) -> Option<Vec<crate::v2::ir::Effect>> {
    use crate::v2::ir::{CharacteristicKind, ChoiceKind, Effect};
    let mk_char = |kind: CharacteristicKind| Effect::PromptChoice {
        chooser: PlayerRef::You,
        kind: ChoiceKind::ChooseCharacteristic(kind),
    };
    let mk_player = |p: PlayerRef| Effect::PromptChoice {
        chooser: PlayerRef::You,
        kind: ChoiceKind::ChooseObject(SubjectRef::Player(p)),
    };

    // `<N> abilities from among <keyword_list>`
    {
        let ab_cp = ts.checkpoint();
        if let Some(count) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
            && ts.eat_phrase(&["abilities", "from", "among"])
            && let Ok((keywords, _)) = try_parse(ts, crate::v2::filter::parse_keyword_list)
            && !keywords.is_empty()
        {
            return Some(vec![Effect::PromptChoice {
                chooser: PlayerRef::You,
                kind: ChoiceKind::ChooseAbilitiesFromList { count, keywords },
            }]);
        }
        ts.restore(ab_cp);
    }

    if ts.eat_phrase(&["a", "basic", "land", "type"]) {
        return Some(vec![mk_char(CharacteristicKind::BasicLandType)]);
    }
    if ts.eat_phrase(&["a", "land", "type"]) {
        return Some(vec![mk_char(CharacteristicKind::LandType)]);
    }
    {
        let n_cp = ts.checkpoint();
        if let Some(n) = ts.next_number(false)
            && n >= 2
            && let Ok(n_u8) = u8::try_from(n)
            && ts.eat_phrase(&["basic", "land", "types"])
        {
            return Some(vec![mk_char(CharacteristicKind::BasicLandTypes(n_u8))]);
        }
        ts.restore(n_cp);
    }
    if ts.eat_phrase(&["two", "colors"]) {
        return Some(vec![
            mk_char(CharacteristicKind::Color),
            mk_char(CharacteristicKind::Color),
        ]);
    }
    if ts.eat_phrase(&["two", "players"]) {
        return Some(vec![
            mk_player(PlayerRef::AnyPlayer),
            mk_player(PlayerRef::AnyPlayer),
        ]);
    }
    if ts.eat_phrase(&["a", "color", "word"]) {
        return Some(vec![mk_char(CharacteristicKind::ColorWord)]);
    }
    if ts.eat_phrase(&["a", "color"]) {
        return Some(vec![mk_char(CharacteristicKind::Color)]);
    }
    if ts.eat_phrase(&["a", "creature", "type"]) {
        return Some(vec![mk_char(CharacteristicKind::CreatureType)]);
    }
    if ts.eat_phrase(&["a", "card", "type"]) {
        if let Some(min_cards) = eat_shared_among_craft_cards(ts) {
            return Some(vec![Effect::PromptChoice {
                chooser: PlayerRef::You,
                kind: ChoiceKind::ChooseSharedCardTypeAmongCraftCards { min_cards },
            }]);
        }
        return Some(vec![mk_char(CharacteristicKind::CardType)]);
    }
    if ts.eat_phrase(&["a", "nonbasic", "land", "card", "name"]) {
        return Some(vec![mk_char(CharacteristicKind::NonbasicLandCardName)]);
    }
    if ts.eat_phrase(&["a", "nonland", "card", "name"]) {
        return Some(vec![mk_char(CharacteristicKind::NonlandCardName)]);
    }
    {
        let bcp = ts.checkpoint();
        if ts.eat_phrase(&["a", "card", "name", "other"])
            && ts.eat_word("than")
            && ts.eat_word("a")
            && ts.eat_phrase(&["basic", "land", "card", "name"])
        {
            return Some(vec![mk_char(CharacteristicKind::CardNameExceptBasicLand)]);
        }
        ts.restore(bcp);
    }
    if ts.eat_phrase(&["a", "card", "name"]) {
        return Some(vec![mk_char(CharacteristicKind::CardName)]);
    }
    if ts.eat_phrase(&["an", "artist"]) {
        return Some(vec![mk_char(CharacteristicKind::Artist)]);
    }
    if ts.eat_phrase(&["a", "watermark"]) {
        return Some(vec![mk_char(CharacteristicKind::Watermark)]);
    }
    if ts.eat_phrase(&["a", "rarity"]) {
        return Some(vec![mk_char(CharacteristicKind::Rarity)]);
    }
    if ts.eat_phrase(&["white-bordered", "or", "silver-bordered"]) {
        return Some(vec![Effect::PromptChoice {
            chooser: PlayerRef::You,
            kind: ChoiceKind::ChooseBorderFrom(vec![
                crate::v2::ir::CardBorder::White,
                crate::v2::ir::CardBorder::Silver,
            ]),
        }]);
    }
    if ts.eat_phrase(&["a", "number"]) {
        return Some(vec![mk_char(CharacteristicKind::Number)]);
    }
    if ts.eat_phrase(&["odd", "or", "even"]) {
        return Some(vec![mk_char(CharacteristicKind::OddOrEven)]);
    }
    if ts.eat_phrase(&["an", "opponent"]) {
        return Some(vec![mk_player(PlayerRef::AnyOpponent)]);
    }
    if ts.eat_phrase(&["a", "player"]) {
        return Some(vec![mk_player(PlayerRef::AnyPlayer)]);
    }
    if let Some(w1) = ts.peek_word()
        && w1.chars().next().is_some_and(|c| c.is_ascii_uppercase())
    {
        let cp = ts.checkpoint();
        ts.next_word();
        if ts.eat_word("or")
            && let Some(w2) = ts.peek_word()
            && w2.chars().next().is_some_and(|c| c.is_ascii_uppercase())
        {
            ts.next_word();
            return Some(vec![Effect::PromptChoice {
                chooser: PlayerRef::You,
                kind: ChoiceKind::ChooseNamedOptions(vec![w1.to_string(), w2.to_string()]),
            }]);
        }
        ts.restore(cp);
    }
    None
}

fn parse_as_enters_characteristic_choice(
    ts: &mut TokenStream<'_>,
) -> Option<Vec<crate::v2::ir::Effect>> {
    let mut also_opponent = false;
    let lead_cp = ts.checkpoint();
    if ts.eat_phrase(&["you", "and", "an", "opponent", "each"]) && ts.eat_word("choose") {
        also_opponent = true;
    } else {
        ts.restore(lead_cp);
        if !ts.eat_word("choose") {
            return None;
        }
    }
    let mut out = parse_as_enters_choice_item(ts)?;
    // Support compound choices such as `choose a color and an opponent` or
    // `choose a color and a creature type`.
    let acp = ts.checkpoint();
    if ts.eat_word("and") {
        if let Some(second) = parse_as_enters_choice_item(ts) {
            out.extend(second);
        } else {
            ts.restore(acp);
            return None;
        }
    }
    if also_opponent {
        let mut opp_effs = Vec::with_capacity(out.len());
        for eff in &out {
            if let crate::v2::ir::Effect::PromptChoice { kind, .. } = eff {
                opp_effs.push(crate::v2::ir::Effect::PromptChoice {
                    chooser: PlayerRef::AnyOpponent,
                    kind: kind.clone(),
                });
            }
        }
        out.extend(opp_effs);
    }
    Some(out)
}

pub(super) fn lookup_predefined_token(low: &str) -> Option<crate::v2::ir::PredefinedToken> {
    use crate::v2::ir::PredefinedToken;
    match low {
        "treasure" => Some(PredefinedToken::Treasure),
        "clue" => Some(PredefinedToken::Clue),
        "food" => Some(PredefinedToken::Food),
        "blood" => Some(PredefinedToken::Blood),
        "map" => Some(PredefinedToken::Map),
        "powerstone" => Some(PredefinedToken::Powerstone),
        "shard" => Some(PredefinedToken::Shard),
        "lander" => Some(PredefinedToken::Lander),
        "junk" => Some(PredefinedToken::Junk),
        "gold" => Some(PredefinedToken::Gold),
        "incubator" => Some(PredefinedToken::Incubator),
        "mutagen" => Some(PredefinedToken::Mutagen),
        _ => None,
    }
}

pub(super) fn parse_instead_clause(
    ts: &mut TokenStream<'_>,
) -> PResult<Vec<crate::v2::ir::Effect>> {
    // Support both leading `instead <effect>` and trailing `<effect> instead`
    if ts.eat_word("instead") {
        let start = ts.pos;
        let mut end = ts.tokens.len();
        if end > start && matches!(ts.tokens[end - 1].kind, crate::v2::lexer::TokenKind::Period) {
            end -= 1;
        }
        let body_slice = &ts.tokens[start..end];
        let mut sub = ts.sub_stream(body_slice, ts.stage);
        let effects = parse_effect_sentence(&mut sub)?;
        sub.expect_eof()?;
        if effects.is_empty() {
            return Err(ts.err("empty replacement `instead` clause"));
        }
        ts.commit_substream_eof(end, &sub);
        return Ok(effects);
    }
    let start = ts.pos;
    let mut end = ts.tokens.len();
    if end > start && matches!(ts.tokens[end - 1].kind, crate::v2::lexer::TokenKind::Period) {
        end -= 1;
    }
    let remaining = &ts.tokens[start..end];
    // Support trailing `instead of putting it/them anywhere else` / `instead of putting it/them into <zone> [as it resolves]`
    let mut instead_idx: Option<usize> = None;
    for i in (0..remaining.len()).rev() {
        if matches!(
            remaining[i].kind,
            crate::v2::lexer::TokenKind::Word(w) if w.eq_ignore_ascii_case("instead")
        ) {
            if i + 1 == remaining.len() {
                instead_idx = Some(i);
                break;
            }
            let tail = &remaining[i + 1..];
            let mut tail_ts = ts.sub_stream(tail, ts.stage);
            let ok_tail = (tail_ts.eat_phrase(&["of", "putting", "it", "anywhere", "else"])
                || tail_ts.eat_phrase(&["of", "putting", "them", "anywhere", "else"])
                || ((tail_ts.eat_phrase(&["of", "putting", "it", "into"])
                    || tail_ts.eat_phrase(&["of", "putting", "them", "into"]))
                    && try_parse(&mut tail_ts, crate::v2::filter::parse_zone_ref).is_ok()
                    && {
                        let _ = tail_ts.eat_phrase(&["as", "it", "resolves"]);
                        true
                    }))
                && tail_ts.is_eof();
            if ok_tail {
                instead_idx = Some(i);
                break;
            }
        }
    }
    let Some(idx) = instead_idx else {
        return Err(ts.err("expected trailing `instead` on replacement clause"));
    };
    let body_slice = &remaining[..idx];
    let mut sub = ts.sub_stream(body_slice, ts.stage);
    let effects = parse_effect_sentence(&mut sub)?;
    sub.expect_eof()?;
    if effects.is_empty() {
        return Err(ts.err("empty replacement `instead` clause"));
    }
    ts.commit_substream_eof(start + idx, &sub);
    if !ts.eat_word("instead") {
        return Err(ts.err("expected `instead`"));
    }
    if start + idx + 1 < end {
        let tail_start = ts.pos;
        let mut tail_ts = ts.sub_stream(&ts.tokens[tail_start..end], ts.stage);
        let ok_tail = (tail_ts.eat_phrase(&["of", "putting", "it", "anywhere", "else"])
            || tail_ts.eat_phrase(&["of", "putting", "them", "anywhere", "else"])
            || ((tail_ts.eat_phrase(&["of", "putting", "it", "into"])
                || tail_ts.eat_phrase(&["of", "putting", "them", "into"]))
                && try_parse(&mut tail_ts, crate::v2::filter::parse_zone_ref).is_ok()
                && {
                    let _ = tail_ts.eat_phrase(&["as", "it", "resolves"]);
                    true
                }))
            && tail_ts.is_eof();
        if !ok_tail {
            return Err(ts.err("unexpected trailing tokens after `instead`"));
        }
        ts.commit_substream_eof(end, &tail_ts);
    }
    Ok(effects)
}
