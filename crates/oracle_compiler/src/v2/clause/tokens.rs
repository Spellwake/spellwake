//! Strictly-typed token creation parser (predefined, creature, X/X, and copy tokens) for `v2`.

use crate::ast::{CardTypeMask, ColorMask};
use crate::v2::filter::{parse_keyword_list, parse_subject_ref};
use crate::v2::ir::{
    CopyException, EntryModifiers, PredefinedToken, TokenSpec, ValueExpr, VarName,
};
use crate::v2::lexer::TokenKind;
use crate::v2::parser::{PResult, TokenStream, opt};
use crate::v2::value::{parse_for_each_expr, parse_value_expr};
use crate::vocab::{lookup_card_type, lookup_color};

use super::{compile_quoted_face, compile_quoted_permanent};

pub(crate) fn parse_token_creation(
    ts: &mut TokenStream<'_>,
) -> PResult<(ValueExpr, TokenSpec, EntryModifiers)> {
    parse_token_creation_named(ts, None)
}

fn finalize_token_count(
    ts: &mut TokenStream<'_>,
    count: ValueExpr,
    deferred_equal_to: bool,
) -> PResult<ValueExpr> {
    if deferred_equal_to && ts.eat_phrase(&["equal", "to"]) {
        parse_value_expr(ts)
    } else if let Some(fe) = opt(ts, parse_for_each_expr) {
        Ok(if matches!(count, ValueExpr::Const(1)) {
            fe
        } else {
            ValueExpr::Mul(Box::new(count), Box::new(fe))
        })
    } else {
        Ok(count)
    }
}

fn parse_token_combat_mods(ts: &mut TokenStream<'_>, mods: &mut EntryModifiers) {
    let eat_atk_target = |s: &mut TokenStream<'_>| -> Option<(crate::v2::ir::PlayerRef, bool)> {
        let player = if s.eat_any_phrase(&[&["that", "opponent"], &["that", "player"], &["them"]]) {
            Some(crate::v2::ir::PlayerRef::ThatPlayer)
        } else if s.eat_any_phrase(&[&["the", "defending", "player"], &["defending", "player"]]) {
            Some(crate::v2::ir::PlayerRef::DefendingPlayer)
        } else {
            None
        };
        let or_pw = s.eat_any_phrase(&[
            &["or", "a", "planeswalker", "they", "control"],
            &["or", "a", "planeswalker", "that", "player", "controls"],
        ]);
        player.map(|p| (p, or_pw))
    };
    let cm_cp = ts.checkpoint();
    let _ = ts.eat_comma();
    if ts.eat_any_phrase(&[
        &["and", "that's", "tapped", "and", "attacking"],
        &["and", "that", "are", "tapped", "and", "attacking"],
        &["that's", "tapped", "and", "attacking"],
        &["that", "are", "tapped", "and", "attacking"],
        &["tapped", "and", "attacking"],
    ]) {
        mods.tapped = true;
        mods.attacking = true;
        mods.attacking_defender = eat_atk_target(ts);
    } else if ts.eat_any_phrase(&[
        &["and", "that's", "blocking"],
        &["and", "that", "are", "blocking"],
        &["that's", "blocking"],
        &["blocking"],
    ]) {
        if let Ok(attacker) = crate::v2::parser::try_parse(ts, parse_subject_ref) {
            mods.blocking = Some(Box::new(attacker));
        }
    } else if ts.eat_any_phrase(&[
        &["that's", "attacking"],
        &["that", "are", "attacking"],
        &["attacking"],
    ]) {
        mods.attacking = true;
        mods.attacking_defender = eat_atk_target(ts);
    } else if ts.eat_any_phrase(&[
        &["that's", "tapped"],
        &["that", "are", "tapped"],
        &["tapped"],
    ]) {
        mods.tapped = true;
    } else {
        ts.restore(cm_cp);
    }
}

fn parse_token_creation_named(
    ts: &mut TokenStream<'_>,
    explicit_name: Option<&str>,
) -> PResult<(ValueExpr, TokenSpec, EntryModifiers)> {
    // Named legendary token: `Create <Name>, a[n] [legendary] P/T <colors> <subtypes> creature token [with ...]`
    if explicit_name.is_none() {
        let ncp = ts.checkpoint();
        let mut name_parts: Vec<&str> = Vec::new();
        while name_parts.len() < 10 {
            if ts.eat_tilde() {
                if ts.eat_word("'s") {
                    name_parts.push("~'s");
                } else {
                    name_parts.push("~");
                }
                if ts.eat_comma()
                    && (ts.peek_phrase(&["a", "legendary"]) || ts.peek_phrase(&["an", "legendary"]))
                {
                    break;
                }
            } else if let Some(w) = ts.peek_word()
                && (w.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                    || (!name_parts.is_empty()
                        && matches!(
                            w.to_ascii_lowercase().as_str(),
                            "the" | "of" | "and" | "to" | "in" | "at" | "on" | "from" | "for"
                        )))
            {
                ts.next_word();
                name_parts.push(w);
                if ts.eat_comma() {
                    if ts.peek_phrase(&["a", "legendary"]) || ts.peek_phrase(&["an", "legendary"]) {
                        break;
                    }
                    name_parts.push(",");
                    continue;
                }
            } else {
                break;
            }
        }
        if !name_parts.is_empty()
            && (ts.peek_phrase(&["a", "legendary"]) || ts.peek_phrase(&["an", "legendary"]))
        {
            let joined = name_parts.join(" ").replace(" ,", ",");
            if let Ok(res) =
                crate::v2::parser::try_parse(ts, |s| parse_token_creation_named(s, Some(&joined)))
            {
                return Ok(res);
            }
        }
        ts.restore(ncp);
    }

    // `create that token` / `create those tokens` (`Mr. House`)
    // Guarded against clause-subject continuations (e.g. `, and those tokens gain haste until end of turn`).
    {
        let tcp = ts.checkpoint();
        let token_ref = if ts.eat_phrase(&["those", "tokens"]) {
            Some(crate::v2::ir::AnaphoraRef::ThoseTokens)
        } else if ts.eat_phrase(&["that", "token"]) {
            Some(crate::v2::ir::AnaphoraRef::ThatToken)
        } else {
            None
        };
        if let Some(anaphora) = token_ref {
            let followed_by_clause_verb = ts.peek_word().is_some_and(|w| {
                matches!(
                    w.to_ascii_lowercase().as_str(),
                    "gain"
                        | "gains"
                        | "get"
                        | "gets"
                        | "have"
                        | "has"
                        | "enter"
                        | "enters"
                        | "attack"
                        | "attacks"
                        | "block"
                        | "blocks"
                        | "are"
                        | "is"
                        | "become"
                        | "becomes"
                        | "can't"
                        | "cannot"
                        | "don't"
                        | "doesn't"
                        | "deal"
                        | "deals"
                        | "lose"
                        | "loses"
                        | "must"
                        | "may"
                        | "tap"
                        | "taps"
                        | "untap"
                        | "untaps"
                        | "fight"
                        | "fights"
                        | "phase"
                        | "phases"
                        | "die"
                        | "dies"
                        | "leave"
                        | "leaves"
                        | "do"
                        | "does"
                        | "each"
                        | "both"
                        | "'s"
                )
            });
            if !followed_by_clause_verb {
                let mut mods = EntryModifiers::default();
                parse_token_combat_mods(ts, &mut mods);
                return Ok((
                    ValueExpr::Const(1),
                    TokenSpec::CopyOf {
                        source: Box::new(crate::v2::ir::SubjectRef::Anaphora(anaphora)),
                        exceptions: Vec::new(),
                    },
                    mods,
                ));
            }
            ts.restore(tcp);
        }
    }

    let mut deferred_equal_to = false;
    let count = if ts.eat_phrase(&["a", "number", "of"]) {
        deferred_equal_to = true;
        ValueExpr::Const(1)
    } else if ts.eat_phrase(&["that", "many"]) {
        ValueExpr::PriorActionCount(crate::v2::ir::PriorActionKind::ThatMany)
    } else if ts.eat_phrase(&["another", "one"])
        || ts.eat_phrase(&["an", "additional"])
        || ts.eat_word("a")
        || ts.eat_word("an")
    {
        ValueExpr::Const(1)
    } else {
        parse_value_expr(ts)?
    };
    if ts.eat_phrase(&["of", "those", "tokens"]) || ts.eat_phrase(&["of", "that", "token"]) {
        let mut mods = EntryModifiers::default();
        parse_token_combat_mods(ts, &mut mods);
        return Ok((
            count,
            TokenSpec::CopyOf {
                source: Box::new(crate::v2::ir::SubjectRef::Anaphora(
                    crate::v2::ir::AnaphoraRef::ThatToken,
                )),
                exceptions: Vec::new(),
            },
            mods,
        ));
    }
    let leading_tapped_and_attacking = ts.eat_phrase(&["tapped", "and", "attacking"]);
    let leading_tapped = leading_tapped_and_attacking || ts.eat_word("tapped");

    // Copy token: `tokens that are copies of <src> [and that are tapped and attacking] [, except ...]`
    if (ts.eat_word("token") || ts.eat_word("tokens"))
        && (ts.eat_phrase(&["that", "are", "copies", "of"])
            || ts.eat_phrase(&["that", "are", "each", "copies", "of"])
            || ts.eat_phrase(&["that's", "a", "copy", "of"]))
    {
        let source = parse_subject_ref(ts)?;
        let mut modifiers = EntryModifiers {
            tapped: leading_tapped,
            attacking: leading_tapped_and_attacking,
            ..EntryModifiers::default()
        };
        parse_token_combat_mods(ts, &mut modifiers);
        if ts.eat_phrase(&["attached", "to"]) {
            modifiers.attached_to = Some(Box::new(parse_attached_host(ts)?));
        }
        let exceptions = parse_copy_exceptions(ts);
        if modifiers.attached_to.is_none() && ts.eat_phrase(&["attached", "to"]) {
            modifiers.attached_to = Some(Box::new(parse_attached_host(ts)?));
        }
        let final_count = finalize_token_count(ts, count, deferred_equal_to)?;
        return Ok((
            final_count,
            TokenSpec::CopyOf {
                source: Box::new(source),
                exceptions,
            },
            modifiers,
        ));
    }

    // Predefined tokens (`Treasure token`, `Clue token`, `Wicked Role token`, `Mutagen token`, etc.)
    {
        let cp = ts.checkpoint();
        let predef = if ts.eat_phrase(&["wicked", "role"]) {
            Some(PredefinedToken::WickedRole)
        } else if ts.eat_phrase(&["monster", "role"]) {
            Some(PredefinedToken::MonsterRole)
        } else if ts.eat_phrase(&["royal", "role"]) {
            Some(PredefinedToken::RoyalRole)
        } else if ts.eat_phrase(&["sorcerer", "role"]) {
            Some(PredefinedToken::SorcererRole)
        } else if ts.eat_phrase(&["cursed", "role"]) {
            Some(PredefinedToken::CursedRole)
        } else if ts.eat_phrase(&["young", "hero", "role"]) {
            Some(PredefinedToken::YoungHeroRole)
        } else if ts.eat_phrase(&["virtuous", "role"]) {
            Some(PredefinedToken::VirtuousRole)
        } else if ts.eat_phrase(&["questing", "role"]) {
            Some(PredefinedToken::QuestingRole)
        } else if ts.eat_phrase(&["mana", "confluence"]) {
            Some(PredefinedToken::ManaConfluence)
        } else if ts.eat_phrase(&["spellgorger", "weird"]) {
            Some(PredefinedToken::SpellgorgerWeird)
        } else if ts.eat_phrase(&["giant", "badger"]) {
            Some(PredefinedToken::GiantBadger)
        } else if ts.eat_phrase(&["black", "lotus"]) {
            Some(PredefinedToken::BlackLotus)
        } else if ts.eat_phrase(&["feroz's", "ban"])
            || ts.eat_phrase(&["feroz", "'s", "ban"])
            || crate::v2::parser::try_parse(ts, |s| {
                if s.eat_tilde() && s.eat_phrase(&["'s", "ban"]) {
                    Ok(())
                } else {
                    Err(s.err("not ~'s ban"))
                }
            })
            .is_ok()
        {
            Some(PredefinedToken::FerozsBan)
        } else if ts.eat_phrase(&["scryb", "sprites"]) {
            Some(PredefinedToken::ScrybSprites)
        } else if ts.eat_phrase(&["baneslayer", "angel"]) {
            Some(PredefinedToken::BaneslayerAngel)
        } else if crate::v2::parser::try_parse(ts, |s| {
            if s.eat_word("akroma") && s.eat_comma() && s.eat_phrase(&["angel", "of", "wrath"]) {
                Ok(())
            } else {
                Err(s.err("not akroma"))
            }
        })
        .is_ok()
        {
            Some(PredefinedToken::AkromaAngelOfWrath)
        } else if ts.eat_phrase(&["lord", "of", "the", "pit"]) {
            Some(PredefinedToken::LordOfThePit)
        } else if ts.eat_phrase(&["deep", "dish", "pizza"]) {
            Some(PredefinedToken::DeepDishPizza)
        } else if crate::v2::parser::try_parse(ts, |s| {
            if s.eat_word("lorthos") && s.eat_comma() && s.eat_phrase(&["the", "tidemaker"]) {
                Ok(())
            } else {
                Err(s.err("not lorthos"))
            }
        })
        .is_ok()
        {
            Some(PredefinedToken::LorthosTheTidemaker)
        } else if let Some(w) = ts.next_word() {
            match w.to_ascii_lowercase().as_str() {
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
                "role" => Some(PredefinedToken::Role),
                "walker" => Some(PredefinedToken::Walker),
                "mutagen" => Some(PredefinedToken::Mutagen),
                "tarmogoyf" => Some(PredefinedToken::Tarmogoyf),
                "heartwood" => Some(PredefinedToken::Heartwood),
                "vibranium" => Some(PredefinedToken::Vibranium),
                "mutavault" => Some(PredefinedToken::Mutavault),
                "gingerbrute" => Some(PredefinedToken::Gingerbrute),
                "wastes" => Some(PredefinedToken::Wastes),
                _ => None,
            }
        } else {
            None
        };
        if let Some(pt) = predef
            && (ts.eat_word("token") || ts.eat_word("tokens"))
        {
            let mut mods = EntryModifiers {
                tapped: leading_tapped,
                ..EntryModifiers::default()
            };
            if ts.eat_word("tapped") {
                mods.tapped = true;
            }
            if ts.eat_phrase(&["attached", "to"]) {
                mods.attached_to = Some(Box::new(parse_attached_host(ts)?));
            }
            let final_count = finalize_token_count(ts, count, deferred_equal_to)?;
            return Ok((final_count, TokenSpec::Predefined(pt), mods));
        }
        ts.restore(cp);
    }

    // Creature/artifact token: `[legendary] [<P>/<T>] [colors] [subtypes...] [card_types...] token(s) [named <Name>] [with <kws|"...">] [that are <colors>]`
    // Also supports `X/X`, `X/1`, `1/X` dynamic P/T tokens and non-P/T tokens (`black Vampire creature token`, `colorless artifact token named Lotus`)!
    let mut supertypes = crate::ast::SupertypeMask::EMPTY;
    loop {
        if ts.eat_word("legendary") {
            supertypes = supertypes.union(crate::ast::SupertypeMask::LEGENDARY);
        } else if ts.eat_word("snow") {
            supertypes = supertypes.union(crate::ast::SupertypeMask::SNOW);
        } else if ts.eat_word("basic") {
            supertypes = supertypes.union(crate::ast::SupertypeMask::BASIC);
        } else {
            break;
        }
    }
    let mut colors = ColorMask::EMPTY;
    let mut un_colors = Vec::new();
    // Allow leading colors before P/T (e.g. `white 2/2 Cat creature token`).
    loop {
        let lcp = ts.checkpoint();
        if let Some(w) = ts.peek_word() {
            let low = w.to_ascii_lowercase();
            if let Some(c) = lookup_color(&low) {
                ts.next_word();
                colors = colors.union(c);
                let _ = ts.eat_word("and");
                continue;
            }
        }
        ts.restore(lcp);
        break;
    }
    let (power_expr, toughness_expr) = if let Some((p, t)) = ts.next_base_pt() {
        (Some(ValueExpr::Const(p)), Some(ValueExpr::Const(t)))
    } else {
        let p_cp = ts.checkpoint();
        let p_val = if ts.eat_word("x") {
            Some(ValueExpr::Var(VarName::X))
        } else {
            ts.next_number(false).map(ValueExpr::Const)
        };
        let slash_ok = matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Slash));
        if let Some(pv) = p_val
            && slash_ok
        {
            ts.next_tok();
            let t_val = if ts.eat_word("x") {
                Some(ValueExpr::Var(VarName::X))
            } else {
                ts.next_number(false).map(ValueExpr::Const)
            };
            if let Some(tv) = t_val {
                (Some(pv), Some(tv))
            } else {
                ts.restore(p_cp);
                (None, None)
            }
        } else {
            ts.restore(p_cp);
            (None, None)
        }
    };
    let mut card_types = CardTypeMask::EMPTY;
    let mut subtypes = Vec::new();
    let mut saw_token_word = false;
    loop {
        if ts.eat_comma() {
            continue;
        }
        let Some(w) = ts.peek_word() else {
            break;
        };
        let low = w.to_ascii_lowercase();
        if low == "token" || low == "tokens" {
            ts.next_word();
            saw_token_word = true;
            break;
        }
        if low == "legendary" {
            ts.next_word();
            supertypes = supertypes.union(crate::ast::SupertypeMask::LEGENDARY);
            continue;
        }
        if low == "snow" {
            ts.next_word();
            supertypes = supertypes.union(crate::ast::SupertypeMask::SNOW);
            continue;
        }
        if low == "basic" {
            ts.next_word();
            supertypes = supertypes.union(crate::ast::SupertypeMask::BASIC);
            continue;
        }
        if low == "and" || low == "colorless" {
            ts.next_word();
            continue;
        }
        if low == "pink" {
            ts.next_word();
            if !un_colors.contains(&crate::v2::ir::UnColor::Pink) {
                un_colors.push(crate::v2::ir::UnColor::Pink);
            }
            continue;
        }
        if let Some(c) = lookup_color(&low) {
            ts.next_word();
            colors = colors.union(c);
        } else if let Some(ct) = lookup_card_type(&low) {
            ts.next_word();
            card_types = card_types.union(ct);
        } else if let Some(sub) = ts.vocab.lookup_subtype(&low) {
            ts.next_word();
            subtypes.push(sub.to_string());
        } else {
            return Err(ts.err(format!("unexpected token descriptor `{w}`")));
        }
    }
    if !saw_token_word || (power_expr.is_none() && card_types.is_empty() && subtypes.is_empty()) {
        return Err(ts.err("expected P/T or token types before `token`"));
    }
    // Optional `named your choice of <A>, <B>, ..., or <Z>` (`Goblin Cruciverbalist`) OR `named [~'s] <Capitalized Name>`
    let mut inline_name: Option<String> = None;
    let mut name_choices: Vec<String> = Vec::new();
    if ts.eat_word("named") {
        let choice_cp = ts.checkpoint();
        if ts.eat_phrase(&["your", "choice", "of"]) {
            let mut parsed = Vec::new();
            let mut saw_or = false;
            if let Some(first) = ts.peek_word()
                && first.chars().next().is_some_and(|c| c.is_ascii_uppercase())
            {
                ts.next_word();
                parsed.push(first.to_owned());
                loop {
                    let sep_cp = ts.checkpoint();
                    let comma = ts.eat_comma();
                    let or_kw = ts.eat_word("or");
                    if (comma || or_kw)
                        && let Some(w) = ts.peek_word()
                        && w.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                    {
                        ts.next_word();
                        parsed.push(w.to_owned());
                        if or_kw {
                            saw_or = true;
                            break;
                        }
                        continue;
                    }
                    ts.restore(sep_cp);
                    break;
                }
            }
            if parsed.len() >= 2 && saw_or {
                name_choices = parsed;
            } else {
                ts.restore(choice_cp);
            }
        }
        if name_choices.is_empty() {
            inline_name = parse_token_proper_name(ts);
        }
    }

    // Optional `of the chosen color [and type]` / `of the chosen type`
    let (chosen_color, chosen_creature_type) =
        if ts.eat_phrase(&["of", "the", "chosen", "color", "and", "type"]) {
            (true, true)
        } else if ts.eat_phrase(&["of", "the", "chosen", "color"]) {
            (true, false)
        } else if ts.eat_phrase(&["of", "the", "chosen", "type"]) {
            (false, true)
        } else {
            (false, false)
        };

    let mut keywords = Vec::new();
    let mut abilities = Vec::new();
    let mut power_expr = power_expr;
    let mut toughness_expr = toughness_expr;
    if ts.eat_word("with") {
        let token_face_name = explicit_name.or(inline_name.as_deref()).unwrap_or("~");
        if ts.eat_phrase(&["those", "characteristics"]) {
            // Characteristics selected by a preceding modal choice.
        } else if (ts.eat_phrase(&["base", "power", "and", "toughness", "each", "equal", "to"])
            || ts.eat_phrase(&["power", "and", "toughness", "each", "equal", "to"]))
            && let Ok(val) = crate::v2::parser::try_parse(ts, parse_value_expr)
        {
            power_expr = Some(val.clone());
            toughness_expr = Some(val);
        } else if ts.eat_phrase(&["power", "equal", "to"])
            && let Ok(pv) = crate::v2::parser::try_parse(ts, parse_value_expr)
            && ts.eat_phrase(&["and", "toughness", "equal", "to"])
            && let Ok(tv) = crate::v2::parser::try_parse(ts, parse_value_expr)
        {
            power_expr = Some(pv);
            toughness_expr = Some(tv);
        } else {
            loop {
                let wcp = ts.checkpoint();
                if let Some(quoted) = ts.next_quoted() {
                    let face_type = if (card_types.0 & CardTypeMask::ENCHANTMENT.0) != 0
                        && (card_types.0 & CardTypeMask::CREATURE.0) == 0
                    {
                        "Enchantment"
                    } else {
                        "Creature"
                    };
                    let compiled = compile_quoted_face(
                        ts,
                        token_face_name,
                        face_type,
                        quoted.trim_end_matches(','),
                    )?;
                    abilities.push(compiled);
                } else if let Ok((kws, _)) = crate::v2::parser::try_parse(ts, parse_keyword_list) {
                    keywords.extend(kws);
                } else if let Some(scope) =
                    if ts.eat_phrase(&["all", "activated", "and", "triggered", "abilities", "of"]) {
                        Some(crate::v2::ir::AbilityCopyScope::ActivatedAndTriggered)
                    } else if ts.eat_phrase(&["all", "triggered", "abilities", "of"]) {
                        Some(crate::v2::ir::AbilityCopyScope::TriggeredOnly)
                    } else {
                        None
                    }
                    && let Ok(src) = crate::v2::parser::try_parse(ts, parse_subject_ref)
                {
                    let mut face = crate::v2::ir::CompiledFaceV2::default();
                    face.statics
                        .push(crate::v2::ir::StaticAbility::HasAbilitiesOf {
                            subject: crate::v2::ir::SubjectRef::SelfObject,
                            source: src,
                            scope,
                            exclude_loyalty: false,
                        });
                    abilities.push(face);
                } else {
                    ts.restore(wcp);
                    break;
                }
                // Optional `, and` / `,` / `and` [with] before next quoted ability (or adjacent quoted ability when comma is inside quotes)
                if matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Quoted(_))) {
                    continue;
                }
                let sep_cp = ts.checkpoint();
                let had_comma = ts.eat_comma();
                let had_and = ts.eat_word("and");
                let _ = ts.eat_word("with");
                if (had_comma || had_and)
                    && (matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Quoted(_)))
                        || (had_and
                            && (ts
                                .peek_word()
                                .is_some_and(|w| w.eq_ignore_ascii_case("equip"))
                                || ts.peek_phrase(&["all", "triggered", "abilities", "of"]))))
                {
                    continue;
                }
                ts.restore(sep_cp);
                break;
            }
            if keywords.is_empty() && abilities.is_empty() {
                return Err(ts.err("expected keyword or quoted ability after `with`"));
            }
        }
    }

    // Trailing `named <Proper Name>` (e.g. `with flying named Storm Crow`, `with flying named Ornithopter`)
    if ts.eat_word("named")
        && let Some(trailing_name) = parse_token_proper_name(ts)
        && inline_name.is_none()
    {
        inline_name = Some(trailing_name);
    }

    // Trailing `that are blue, black, and red` / `that's all colors` / `that is every basic land type`
    {
        let that_cp = ts.checkpoint();
        if ts.eat_phrase(&["that", "are"])
            || ts.eat_phrase(&["that's"])
            || ts.eat_phrase(&["that", "is"])
        {
            if ts.eat_phrase(&["every", "basic", "land", "type"]) {
                for basic in ["Plains", "Island", "Swamp", "Mountain", "Forest"] {
                    if !subtypes.iter().any(|s| s.eq_ignore_ascii_case(basic)) {
                        subtypes.push(basic.to_string());
                    }
                }
            } else if ts.eat_phrase(&["all", "colors"]) {
                colors = ColorMask::WHITE
                    .union(ColorMask::BLUE)
                    .union(ColorMask::BLACK)
                    .union(ColorMask::RED)
                    .union(ColorMask::GREEN);
            } else {
                let mut matched_colors = 0usize;
                loop {
                    let sep_cp = ts.checkpoint();
                    let _ = ts.eat_comma();
                    let _ = ts.eat_word("and");
                    if let Some(w) = ts.peek_word()
                        && let Some(c) = lookup_color(&w.to_ascii_lowercase())
                    {
                        ts.next_word();
                        colors = colors.union(c);
                        matched_colors += 1;
                        continue;
                    }
                    ts.restore(sep_cp);
                    break;
                }
                if matched_colors == 0 {
                    ts.restore(that_cp);
                }
            }
        }
    }

    let mut mods = EntryModifiers {
        tapped: leading_tapped,
        attacking: leading_tapped_and_attacking,
        ..EntryModifiers::default()
    };
    parse_token_combat_mods(ts, &mut mods);
    if ts.peek_phrase(&["that's"]) || ts.peek_phrase(&["that", "are"]) {
        return Err(ts.err("expected color or combat modifier after `that's`/`that are`"));
    }
    if ts.eat_phrase(&["attached", "to"]) {
        mods.attached_to = Some(Box::new(parse_attached_host(ts)?));
    }
    // Optional follow-up grant on created tokens: `[.] Those tokens have <kws> and "<quoted>".`
    {
        let follow_cp = ts.checkpoint();
        let _ = ts.eat_period();
        if ts.eat_any_phrase(&[
            &["those", "tokens", "have"],
            &["that", "token", "has"],
            &["the", "token", "has"],
            &["the", "tokens", "have"],
        ]) {
            let face_type = if (card_types.0 & CardTypeMask::ENCHANTMENT.0) != 0
                && (card_types.0 & CardTypeMask::CREATURE.0) == 0
            {
                "Enchantment"
            } else {
                "Creature"
            };
            let token_face_name = explicit_name.or(inline_name.as_deref()).unwrap_or("~");
            let mut parsed_any = false;
            loop {
                let icp = ts.checkpoint();
                if let Some(quoted) = ts.next_quoted() {
                    if let Ok(compiled) = compile_quoted_face(
                        ts,
                        token_face_name,
                        face_type,
                        quoted.trim_end_matches(','),
                    ) {
                        abilities.push(compiled);
                        parsed_any = true;
                    } else {
                        ts.restore(icp);
                        break;
                    }
                } else if let Ok((kws, _)) = crate::v2::parser::try_parse(ts, parse_keyword_list) {
                    keywords.extend(kws);
                    parsed_any = true;
                } else {
                    ts.restore(icp);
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
            if !parsed_any {
                ts.restore(follow_cp);
            }
        } else {
            ts.restore(follow_cp);
        }
    }
    let final_count = finalize_token_count(ts, count, deferred_equal_to)?;

    let name = explicit_name.map(str::to_owned).or(inline_name);

    Ok((
        final_count,
        TokenSpec::Creature {
            power: power_expr,
            toughness: toughness_expr,
            colors,
            un_colors,
            card_types,
            supertypes,
            subtypes,
            keywords,
            abilities,
            name,
            chosen_color,
            chosen_creature_type,
            name_choices,
        },
        mods,
    ))
}

fn parse_token_proper_name(ts: &mut TokenStream<'_>) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    if ts.eat_tilde() {
        if ts.eat_word("'s") {
            parts.push("~'s");
        } else {
            parts.push("~");
        }
    }
    while parts.len() < 8 {
        let Some(w) = ts.peek_word() else {
            break;
        };
        if w.eq_ignore_ascii_case("with") {
            break;
        }
        if w.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
            ts.next_word();
            parts.push(w);
            let ccp = ts.checkpoint();
            if ts.eat_comma() {
                let next_ok = ts.peek_word().is_some_and(|nw| {
                    nw.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                        || nw.eq_ignore_ascii_case("the")
                });
                if next_ok {
                    parts.push(",");
                } else {
                    ts.restore(ccp);
                    break;
                }
            }
        } else if !parts.is_empty()
            && matches!(
                w.to_ascii_lowercase().as_str(),
                "of" | "the" | "in" | "on" | "and" | "to" | "at" | "from" | "for"
            )
        {
            let next_continues = match ts.peek_n(1).map(|t| &t.kind) {
                Some(TokenKind::Word(nw))
                    if nw.chars().next().is_some_and(|c| c.is_ascii_uppercase()) =>
                {
                    true
                }
                Some(TokenKind::Word(nw)) if nw.eq_ignore_ascii_case("the") => {
                    matches!(
                        ts.peek_n(2).map(|t| &t.kind),
                        Some(TokenKind::Word(nw2))
                            if nw2.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                    )
                }
                _ => false,
            };
            if next_continues {
                ts.next_word();
                parts.push(w);
            } else {
                break;
            }
        } else {
            break;
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" ").replace(" ,", ","))
    }
}

pub(super) fn eat_proper_name_words(ts: &mut TokenStream<'_>) -> Option<String> {
    let cp = ts.checkpoint();
    let mut words: Vec<&str> = Vec::new();
    while words.len() < 7 {
        let Some(w) = ts.peek_word() else {
            break;
        };
        let low = w.to_ascii_lowercase();
        let is_stop = matches!(
            low.as_str(),
            "with"
                | "and"
                | "or"
                | "until"
                | "unless"
                | "if"
                | "in"
                | "that"
                | "that's"
                | "tapped"
                | "attacking"
                | "blocking"
                | "except"
                | "loses"
                | "lose"
                | "gains"
                | "gain"
                | "has"
                | "have"
                | "becomes"
                | "become"
                | "isn't"
                | "aren't"
                | "onto"
                | "under"
        );
        if is_stop && !words.is_empty() {
            break;
        }
        let is_cap = w.chars().next().is_some_and(|c| c.is_ascii_uppercase());
        let is_connector = !words.is_empty()
            && matches!(
                low.as_str(),
                "the" | "of" | "to" | "at" | "on" | "from" | "for"
            );
        if is_cap || is_connector {
            ts.next_word();
            words.push(w);
            let ccp = ts.checkpoint();
            if ts.eat_comma() {
                let next_ok = ts.peek_word().is_some_and(|nw| {
                    nw.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                        || nw.eq_ignore_ascii_case("the")
                });
                if next_ok {
                    words.push(",");
                } else {
                    ts.restore(ccp);
                    break;
                }
            }
        } else {
            break;
        }
    }
    if words.is_empty() {
        ts.restore(cp);
        None
    } else {
        Some(words.join(" ").replace(" ,", ","))
    }
}

pub(super) fn eat_optional_named_clause(ts: &mut TokenStream<'_>) -> Option<String> {
    let cp = ts.checkpoint();
    if !ts.eat_word("named") {
        return None;
    }
    if let Some(name) = eat_proper_name_words(ts) {
        Some(name)
    } else {
        ts.restore(cp);
        None
    }
}

/// Shared strictly-typed parser for `, except ...` copy clauses used across copy tokens,
/// `copy <spell>` effects, and `becomes a copy of <src>` effects.
pub(crate) fn parse_copy_exceptions(ts: &mut TokenStream<'_>) -> Vec<CopyException> {
    let cp = ts.checkpoint();
    let _ = ts.eat_comma();
    if !ts.eat_word("except") {
        ts.restore(cp);
        return Vec::new();
    }
    let _ = ts.eat_word("that");
    let exceptions = parse_copy_exceptions_list(ts);
    if exceptions.is_empty() {
        ts.restore(cp);
    }
    exceptions
}

fn parse_attached_host(ts: &mut TokenStream<'_>) -> PResult<crate::v2::ir::SubjectRef> {
    let subj = parse_subject_ref(ts)?;
    if matches!(subj, crate::v2::ir::SubjectRef::SelfObject)
        && let Some(suffix) = eat_proper_name_words(ts)
    {
        return Ok(crate::v2::ir::SubjectRef::Group(Box::new(
            crate::v2::ir::ObjectFilter {
                predicates: vec![crate::v2::ir::FilterPredicate::Named(format!("~ {suffix}"))],
                ..Default::default()
            },
        )));
    }
    Ok(subj)
}

fn eat_half_stat_clause(ts: &mut TokenStream<'_>, stat: &str) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_any_word(&["their", "its"])
        && ts.eat_word(stat)
        && ts.eat_phrase(&["is", "half"])
        && (ts.eat_word("its")
            || ts.eat_phrase(&["that", "creature's"])
            || ts.eat_phrase(&["that", "permanent's"])
            || ts.eat_phrase(&["that", "object's"])
            || (ts.eat_tilde() && ts.eat_word("'s")))
        && ts.eat_word(stat)
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn parse_copy_exceptions_list(ts: &mut TokenStream<'_>) -> Vec<CopyException> {
    let mut exceptions = Vec::new();
    const HAS_THIS_AB: &[&[&str]] = &[
        &["it", "has", "this", "ability"],
        &["they", "have", "this", "ability"],
        &["has", "this", "ability"],
        &["have", "this", "ability"],
    ];
    const ENTERS_WITH: &[&[&str]] = &[
        &["it", "enters", "with"],
        &["they", "enter", "with"],
        &["the", "token", "enters", "with"],
    ];
    const HAS_PREFIXES: &[&[&str]] = &[
        &["it", "has"],
        &["he", "has"],
        &["she", "has"],
        &["they", "have"],
        &["the", "token", "has"],
        &["the", "tokens", "have"],
        &["the", "copy", "has"],
        &["the", "copies", "have"],
        &["has"],
        &["have"],
    ];
    const NOT_LEGENDARY: &[&[&str]] = &[
        &["it", "isn't", "legendary"],
        &["it's", "not", "legendary"],
        &["they", "aren't", "legendary"],
        &["they're", "not", "legendary"],
        &["those", "creatures", "aren't", "legendary"],
        &["those", "permanents", "aren't", "legendary"],
        &["the", "copy", "isn't", "legendary"],
        &["the", "token", "isn't", "legendary"],
        &["the", "tokens", "aren't", "legendary"],
        &["the", "copies", "aren't", "legendary"],
    ];
    const IS_TYPE_PREFIXES: &[&[&str]] = &[
        &["it's", "an"],
        &["it's", "a"],
        &["it's"],
        &["he's", "an"],
        &["he's", "a"],
        &["he's"],
        &["she's", "an"],
        &["she's", "a"],
        &["she's"],
        &["they're"],
        &["is", "an"],
        &["is", "a"],
        &["the", "token", "is", "an"],
        &["the", "token", "is", "a"],
        &["the", "token", "is"],
        &["the", "copy", "is", "an"],
        &["the", "copy", "is", "a"],
        &["the", "copy", "is"],
        &["the", "tokens", "are"],
        &["the", "copies", "are"],
    ];
    let eat_name_is = |ts: &mut TokenStream<'_>, cp: crate::v2::parser::Checkpoint| -> bool {
        let ok = (ts.eat_tilde() && ts.eat_phrase(&["'s", "name", "is"]))
            || ts.eat_any_phrase(&[
                &["its", "name", "is"],
                &["his", "name", "is"],
                &["her", "name", "is"],
                &["the", "token's", "name", "is"],
                &["the", "copy's", "name", "is"],
            ]);
        if !ok {
            ts.restore(cp);
        }
        ok
    };
    let eat_dont_copy_color =
        |ts: &mut TokenStream<'_>, cp: crate::v2::parser::Checkpoint| -> bool {
            let ok = ts.eat_phrase(&["it", "doesn't", "copy"])
                && (ts.eat_word("its")
                    || ts.eat_phrase(&["that", "creature's"])
                    || ts.eat_phrase(&["that", "permanent's"])
                    || ts.eat_phrase(&["that", "object's"]))
                && ts.eat_any_word(&["color", "colors"]);
            if !ok {
                ts.restore(cp);
            }
            ok
        };
    let eat_keep_self_pt = |ts: &mut TokenStream<'_>, cp: crate::v2::parser::Checkpoint| -> bool {
        let ok = ts.eat_phrase(&["its", "power", "and", "toughness", "are", "equal", "to"])
            && matches!(
                super::player_verbs::try_parse_possessive_pt_owner(ts),
                Some(crate::v2::ir::SubjectRef::SelfObject)
            );
        if !ok {
            ts.restore(cp);
        }
        ok
    };
    let eat_half_pt = |ts: &mut TokenStream<'_>, cp: crate::v2::parser::Checkpoint| -> bool {
        let ok = eat_half_stat_clause(ts, "power")
            && ts.eat_word("and")
            && eat_half_stat_clause(ts, "toughness");
        if !ok {
            ts.restore(cp);
        }
        ok
    };
    loop {
        let item_cp = ts.checkpoint();
        if ts.eat_any_phrase(HAS_THIS_AB) {
            exceptions.push(CopyException::HasThisAbility);
        } else if eat_name_is(ts, item_cp) {
            if ts.eat_tilde() {
                let pcp = ts.checkpoint();
                if ts.eat_word("'s")
                    && let Some(rest) = eat_proper_name_words(ts)
                {
                    exceptions.push(CopyException::SetName(format!("~'s {rest}")));
                } else {
                    ts.restore(pcp);
                    exceptions.push(CopyException::KeepOwnName);
                }
            } else if let Some(name) = eat_proper_name_words(ts) {
                exceptions.push(CopyException::SetName(name));
            } else {
                ts.restore(item_cp);
                break;
            }
        } else if ts.eat_any_phrase(&[
            &["its", "starting", "loyalty", "is"],
            &["the", "copy's", "starting", "loyalty", "is"],
            &["the", "token's", "starting", "loyalty", "is"],
        ]) {
            if let Ok(val) = crate::v2::parser::try_parse(ts, parse_value_expr) {
                exceptions.push(CopyException::StartingLoyalty(val));
            } else {
                ts.restore(item_cp);
                break;
            }
        } else if eat_dont_copy_color(ts, item_cp) {
            exceptions.push(CopyException::DontCopyColor);
        } else if ts.eat_any_phrase(&[
            &["its", "color", "is", "that", "color"],
            &["it's", "that", "color"],
            &["they're", "that", "color"],
        ]) {
            exceptions.push(CopyException::SetColorToLoopColor);
        } else if eat_keep_self_pt(ts, item_cp) {
            exceptions.push(CopyException::KeepSelfPowerToughness);
        } else if eat_half_pt(ts, item_cp) {
            let rcp = ts.checkpoint();
            let round_up = if ts.eat_comma() {
                let _ = ts.eat_word("each");
                if ts.eat_phrase(&["rounded", "up"]) {
                    true
                } else if ts.eat_phrase(&["rounded", "down"]) {
                    false
                } else {
                    ts.restore(rcp);
                    false
                }
            } else {
                false
            };
            exceptions.push(CopyException::HalfSourcePowerToughness { round_up });
        } else if let Some(subj) = {
            if (ts.eat_phrase(&[
                "its", "power", "is", "equal", "to", "the", "total", "power", "of",
            ]) || ts.eat_phrase(&[
                "its",
                "toughness",
                "is",
                "equal",
                "to",
                "the",
                "total",
                "toughness",
                "of",
            ])) && let Ok(s) = crate::v2::parser::try_parse(ts, parse_subject_ref)
            {
                Some(s)
            } else {
                ts.restore(item_cp);
                None
            }
        } {
            let already = exceptions
                .iter()
                .any(|e| matches!(e, CopyException::TotalPowerToughnessOf(_)));
            if !already {
                exceptions.push(CopyException::TotalPowerToughnessOf(Box::new(subj)));
            }
        } else if let Some(name) = eat_optional_named_clause(ts) {
            exceptions.push(CopyException::SetName(name));
        } else if ts.eat_any_phrase(NOT_LEGENDARY) {
            let cond_cp = ts.checkpoint();
            if ts.eat_word("if") {
                if ts.eat_any_phrase(&[
                    &["the", "spell", "is", "legendary"],
                    &["that", "spell", "is", "legendary"],
                    &["it", "is", "legendary"],
                    &["it's", "legendary"],
                    &["that", "permanent", "is", "legendary"],
                    &["that", "creature", "is", "legendary"],
                ]) {
                    // Vacuous qualifier (e.g. Double Major: "except it isn't legendary if the
                    // spell is legendary") — removing Legendary is already a no-op if nonlegendary.
                } else {
                    ts.restore(cond_cp);
                }
            }
            exceptions.push(CopyException::NotLegendary);
        } else if ts.eat_any_phrase(&[
            &["it", "isn't", "a"],
            &["it", "isn't", "an"],
            &["they", "aren't"],
            &["the", "token", "isn't", "a"],
            &["the", "token", "isn't", "an"],
            &["the", "copy", "isn't", "a"],
            &["the", "copy", "isn't", "an"],
            &["isn't", "a"],
            &["isn't", "an"],
            &["aren't"],
        ]) {
            let mut removed = Vec::new();
            while let Some(w) = ts.peek_word() {
                let low = w.to_ascii_lowercase();
                if let Some(sub) = ts.vocab.lookup_subtype(&low) {
                    ts.next_word();
                    removed.push(sub.to_string());
                    let ocp = ts.checkpoint();
                    if ts.eat_any_word(&["or", "and"]) {
                        let _ = ts.eat_any_word(&["a", "an"]);
                    } else {
                        ts.restore(ocp);
                        break;
                    }
                } else {
                    break;
                }
            }
            if removed.is_empty() {
                ts.restore(item_cp);
                break;
            }
            exceptions.push(CopyException::RemoveSubtypes(removed));
        } else if ts.eat_any_phrase(ENTERS_WITH) {
            let count = if ts.eat_phrase(&["an", "additional"]) || ts.eat_any_word(&["a", "an"]) {
                ValueExpr::Const(1)
            } else {
                let c = crate::v2::parser::try_parse(ts, parse_value_expr)
                    .unwrap_or(ValueExpr::Const(1));
                let _ = ts.eat_word("additional");
                c
            };
            if let Ok(kind) =
                crate::v2::parser::try_parse(ts, crate::v2::filter::parse_counter_kind)
                && ts.eat_any_word(&["counter", "counters"])
                && ts.eat_any_phrase(&[&["on", "it"], &["on", "them"]])
            {
                let cond = if ts.eat_word("if") {
                    opt(ts, crate::v2::condition::parse_condition_no_comma)
                } else {
                    None
                };
                exceptions.push(CopyException::EntersWithCounters {
                    kind,
                    count,
                    condition: cond,
                });
            } else {
                ts.restore(item_cp);
                break;
            }
        } else if ts.eat_any_phrase(HAS_PREFIXES) {
            if ts.eat_tilde() && ts.eat_phrase(&["'s", "other", "abilities"]) {
                exceptions.push(CopyException::KeepOwnOtherAbilities);
            } else if ts.eat_phrase(&["no", "mana", "cost"]) {
                exceptions.push(CopyException::NoManaCost);
            } else if ts.eat_phrase(&["starting", "loyalty"])
                && let Ok(val) = crate::v2::parser::try_parse(ts, parse_value_expr)
            {
                exceptions.push(CopyException::StartingLoyalty(val));
            } else if let Some(quoted) = ts.next_quoted() {
                if let Ok(compiled) = compile_quoted_permanent(ts, quoted.trim_end_matches(',')) {
                    exceptions.push(CopyException::AddAbility(Box::new(compiled)));
                } else {
                    ts.restore(item_cp);
                    break;
                }
            } else if let Ok((kws, _)) = crate::v2::parser::try_parse(ts, parse_keyword_list) {
                if ts.eat_word("if")
                    && let Ok(cond) = crate::v2::parser::try_parse(
                        ts,
                        crate::v2::condition::parse_condition_no_comma,
                    )
                {
                    exceptions.push(CopyException::AddKeywordsConditional {
                        keywords: kws,
                        condition: cond,
                    });
                } else {
                    exceptions.push(CopyException::AddKeywords(kws));
                    let tacp = ts.checkpoint();
                    if ts.eat_phrase(&["and", "this", "ability"]) {
                        exceptions.push(CopyException::HasThisAbility);
                    } else {
                        ts.restore(tacp);
                    }
                }
            } else {
                ts.restore(item_cp);
                break;
            }
        } else if !ts.peek_phrase(&["it", "loses", "all", "other", "card", "types"])
            && !ts.peek_phrase(&["they", "lose", "all", "other", "card", "types"])
            && !ts.peek_phrase(&["loses", "all", "other", "card", "types"])
            && !ts.peek_phrase(&["lose", "all", "other", "card", "types"])
            && ts.eat_any_phrase(&[&["it", "loses"], &["they", "lose"], &["loses"], &["lose"]])
        {
            if let Ok((kws, _)) = crate::v2::parser::try_parse(ts, parse_keyword_list)
                && !kws.is_empty()
            {
                exceptions.push(CopyException::RemoveKeywords(kws));
            } else {
                ts.restore(item_cp);
                break;
            }
        } else if ts.eat_any_phrase(IS_TYPE_PREFIXES) {
            let mut pt = ts.next_base_pt();
            let mut colors = ColorMask::EMPTY;
            let mut is_colorless = false;
            let mut supertypes = crate::ast::SupertypeMask::EMPTY;
            let mut subtypes = Vec::new();
            let mut types = CardTypeMask::EMPTY;
            loop {
                if pt.is_none()
                    && let Some(parsed_pt) = ts.next_base_pt()
                {
                    pt = Some(parsed_pt);
                    continue;
                }
                let Some(w) = ts.peek_word() else {
                    break;
                };
                let low = w.to_ascii_lowercase();
                if low == "colorless" {
                    ts.next_word();
                    is_colorless = true;
                } else if let Some(c) = lookup_color(&low) {
                    ts.next_word();
                    colors = colors.union(c);
                } else if let Some(st) = crate::vocab::lookup_supertype(&low) {
                    ts.next_word();
                    supertypes = supertypes.union(st);
                } else if let Some(ct) = lookup_card_type(&low) {
                    ts.next_word();
                    types = types.union(ct);
                } else if let Some(sub) = ts.vocab.lookup_subtype(&low) {
                    ts.next_word();
                    subtypes.push(sub.to_string());
                } else if low == "and"
                    && ts.peek_n(1).is_some_and(|t| {
                        matches!(t.kind, TokenKind::Word(nw) if {
                            let nl = nw.to_ascii_lowercase();
                            lookup_color(&nl).is_some()
                                || crate::vocab::lookup_supertype(&nl).is_some()
                                || lookup_card_type(&nl).is_some()
                                || ts.vocab.lookup_subtype(&nl).is_some()
                        })
                    })
                {
                    ts.next_word();
                } else {
                    break;
                }
            }
            let mut inline_kws = None;
            let mut inline_ability = None;
            {
                let wcp = ts.checkpoint();
                if ts.eat_word("with") {
                    if let Some(quoted) = ts.next_quoted()
                        && let Ok(compiled) =
                            compile_quoted_permanent(ts, quoted.trim_end_matches(','))
                    {
                        inline_ability = Some(compiled);
                    } else if let Ok((kws, _)) =
                        crate::v2::parser::try_parse(ts, parse_keyword_list)
                    {
                        inline_kws = Some(kws);
                    } else {
                        ts.restore(wcp);
                    }
                }
            }
            let inline_name = eat_optional_named_clause(ts);
            let keep_existing_colors = ts.eat_any_phrase(&[
                &[
                    "in", "addition", "to", "its", "other", "colors", "and", "types",
                ],
                &[
                    "in", "addition", "to", "their", "other", "colors", "and", "types",
                ],
                &[
                    "in", "addition", "to", "his", "other", "colors", "and", "types",
                ],
                &[
                    "in", "addition", "to", "her", "other", "colors", "and", "types",
                ],
            ]);
            let keep_existing_types = keep_existing_colors
                || ts.eat_in_addition_to_other_types()
                || ts.eat_any_phrase(&[
                    &["in", "addition", "to", "his", "other", "types"],
                    &["in", "addition", "to", "her", "other", "types"],
                ]);
            let has_pt_or_types = pt.is_some() || !subtypes.is_empty() || !types.is_empty();
            if has_pt_or_types {
                if !supertypes.is_empty() {
                    exceptions.push(CopyException::AddSupertypes {
                        supertypes,
                        keep_existing_types,
                    });
                }
                if is_colorless && colors.is_empty() {
                    exceptions.push(CopyException::SetColor(ColorMask::EMPTY));
                } else if !colors.is_empty() {
                    exceptions.push(CopyException::SetColorWithKeep {
                        colors,
                        keep_existing: keep_existing_colors,
                    });
                }
                exceptions.push(CopyException::SetBasePTAndTypes {
                    power: pt.map(|(p, _)| p),
                    toughness: pt.map(|(_, t)| t),
                    subtypes,
                    types,
                    keep_existing_types,
                });
                if let Some(name) = inline_name {
                    exceptions.push(CopyException::SetName(name));
                }
                if let Some(kws) = inline_kws {
                    exceptions.push(CopyException::AddKeywords(kws));
                }
                if let Some(ab) = inline_ability {
                    exceptions.push(CopyException::AddAbility(Box::new(ab)));
                }
            } else if !colors.is_empty() || is_colorless {
                exceptions.push(CopyException::SetColor(
                    if is_colorless && colors.is_empty() {
                        ColorMask::EMPTY
                    } else {
                        colors
                    },
                ));
                if let Some(name) = inline_name {
                    exceptions.push(CopyException::SetName(name));
                }
            } else if !supertypes.is_empty() {
                exceptions.push(CopyException::AddSupertypes {
                    supertypes,
                    keep_existing_types,
                });
                if let Some(name) = inline_name {
                    exceptions.push(CopyException::SetName(name));
                }
            } else if let Some(name) = inline_name {
                exceptions.push(CopyException::SetName(name));
            } else {
                ts.restore(item_cp);
                break;
            }
        } else if ts.eat_any_phrase(&[
            &["it", "loses", "all", "other", "card", "types"],
            &["they", "lose", "all", "other", "card", "types"],
            &["loses", "all", "other", "card", "types"],
            &["lose", "all", "other", "card", "types"],
        ]) {
            if let Some(CopyException::SetBasePTAndTypes {
                keep_existing_types,
                ..
            }) = exceptions
                .iter_mut()
                .rev()
                .find(|e| matches!(e, CopyException::SetBasePTAndTypes { .. }))
            {
                *keep_existing_types = false;
            } else {
                ts.restore(item_cp);
                break;
            }
        } else if let Some(quoted) = ts.next_quoted() {
            if let Ok(compiled) = compile_quoted_permanent(ts, quoted) {
                exceptions.push(CopyException::AddAbility(Box::new(compiled)));
            } else {
                ts.restore(item_cp);
                break;
            }
        } else {
            let _ = ts.eat_comma();
            if !ts.eat_word("if") {
                ts.restore(item_cp);
                break;
            }
            let cond_opt = {
                let ecp = ts.checkpoint();
                if ts.eat_tilde() && ts.eat_phrase(&["was", "embalmed"]) {
                    Some(crate::v2::ir::ConditionExpr::Flag(
                        crate::v2::ir::ConditionFlag::WasEmbalmed,
                    ))
                } else {
                    ts.restore(ecp);
                    crate::v2::parser::try_parse(ts, crate::v2::condition::parse_condition).ok()
                }
            };
            if let Some(cond) = cond_opt
                && ts.eat_comma()
            {
                let after_comma = ts.checkpoint();
                if ts.eat_any_phrase(ENTERS_WITH) {
                    let count =
                        if ts.eat_phrase(&["an", "additional"]) || ts.eat_any_word(&["a", "an"]) {
                            ValueExpr::Const(1)
                        } else {
                            let c = crate::v2::parser::try_parse(ts, parse_value_expr)
                                .unwrap_or(ValueExpr::Const(1));
                            let _ = ts.eat_word("additional");
                            c
                        };
                    if let Ok(kind) =
                        crate::v2::parser::try_parse(ts, crate::v2::filter::parse_counter_kind)
                        && ts.eat_any_word(&["counter", "counters"])
                        && ts.eat_any_phrase(&[&["on", "it"], &["on", "them"]])
                    {
                        exceptions.push(CopyException::EntersWithCounters {
                            kind,
                            count,
                            condition: Some(cond.clone()),
                        });
                        let kw_cp = ts.checkpoint();
                        if ts.eat_any_phrase(&[&["and", "has"], &["and", "have"]])
                            && let Ok((kws, _)) =
                                crate::v2::parser::try_parse(ts, parse_keyword_list)
                        {
                            exceptions.push(CopyException::AddKeywordsConditional {
                                keywords: kws,
                                condition: cond,
                            });
                        } else {
                            ts.restore(kw_cp);
                        }
                    } else {
                        ts.restore(item_cp);
                        break;
                    }
                } else {
                    ts.restore(after_comma);
                    let sub_excs = parse_copy_exceptions_list(ts);
                    if !sub_excs.is_empty() {
                        exceptions.push(CopyException::ConditionalExceptions {
                            condition: Box::new(cond),
                            exceptions: sub_excs,
                        });
                    } else {
                        ts.restore(item_cp);
                        break;
                    }
                }
            } else {
                ts.restore(item_cp);
                break;
            }
        }
        let sep_cp = ts.checkpoint();
        let had_comma = ts.eat_comma();
        let had_and = ts.eat_word("and");
        if !had_comma && !had_and {
            ts.restore(sep_cp);
            break;
        }
    }
    exceptions
}
