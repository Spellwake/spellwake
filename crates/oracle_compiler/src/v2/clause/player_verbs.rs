//! Player-initiated verb frames, mana additions, damage prevention, and keyword action verbs for `v2`.

use crate::v2::clause::player_actions::{
    parse_keyword_action_verb, parse_mana_addition, parse_prevent_damage,
};
use crate::v2::clause::subject_verbs::parse_trailing_duration;
use crate::v2::condition::parse_condition;
use crate::v2::cost::parse_cost_atom;
use crate::v2::filter::{
    parse_counter_kind, parse_object_filter, parse_player_ref, parse_subject_ref, parse_zone_ref,
};
use crate::v2::ir::{
    CastPermissionMode, CharacteristicKind, ChoiceKind, Cost, CountSpec, CounterKind, Duration,
    Effect, EntryModifiers, ForEachDomain, LifeOp, ManaSpec, ManaSymbol, ObjectFilter,
    ObjectMutation, ObjectStateAction, PlayerActionKind, PlayerMutation, PlayerRef,
    PlayerRestrictionKind, StaticAbility, SubjectRef, ValueExpr, ZoneKind, ZoneOpKind, ZoneOwner,
    ZoneRef,
};
use crate::v2::lexer::TokenKind;
use crate::v2::parser::{PResult, TokenStream, opt, try_parse};
use crate::v2::value::{parse_for_each_expr, parse_value_expr};

use super::{
    all_zone_cards_subject, apply_continuous, compile_quoted_face, counted_zone_op, eat_rounding,
    exact_count, mutate_obj, mutate_player, player_action, prompt_choice, simple_zone_dest,
    simple_zone_op,
};

fn attach_zones_to_subject(subj: &mut SubjectRef, zones: &[ZoneRef]) -> bool {
    let flt = match subj {
        SubjectRef::Group(f)
        | SubjectRef::All(f)
        | SubjectRef::Each(f)
        | SubjectRef::TargetObject { filter: f, .. }
        | SubjectRef::Counted { filter: f, .. } => f,
        _ => return false,
    };
    for &z in zones {
        if !flt.zones.contains(&z) {
            flt.zones.push(z);
        }
    }
    true
}

fn build_play_permission_effect(
    actor: PlayerRef,
    mut subj: SubjectRef,
    cast_only: bool,
    free: bool,
    from_zones: &[ZoneRef],
    top_only: bool,
    dur: Duration,
) -> Effect {
    if !top_only && (from_zones.is_empty() || attach_zones_to_subject(&mut subj, from_zones)) {
        return mutate_player(
            actor,
            PlayerMutation::GrantPlayPermission {
                cast_only,
                subject: Box::new(subj),
                free,
            },
            dur,
        );
    }
    let mode = if free {
        CastPermissionMode::WithoutPaying
    } else if cast_only {
        CastPermissionMode::CastFromZone
    } else {
        CastPermissionMode::PlayFromZone {
            top_only,
            lands: true,
            spells: true,
        }
    };
    apply_continuous(
        StaticAbility::ZoneCastPermission {
            player: actor,
            filter: None,
            subject: Some(subj),
            zone: from_zones.first().copied(),
            mode,
            condition: None,
        },
        dur,
    )
}

/// Verb frames with a known player actor (`actor`).
pub(super) fn parse_player_verb_frame(
    ts: &mut TokenStream<'_>,
    actor: PlayerRef,
) -> PResult<(Vec<Effect>, ())> {
    if let Some(effs) = try_parse_tabletop_player_verb(ts, actor) {
        return Ok((effs, ()));
    }
    // 0. Wave 9 player-initiated verb frames (`open a sealed Magic booster pack`, `get(s) a [one-time] boon with "..."`)
    {
        let wcp = ts.checkpoint();
        if ts.eat_phrase(&["open", "a", "sealed", "magic", "booster", "pack"]) {
            let tail_cp = ts.checkpoint();
            let reveal_and_take_one = if ts.eat_comma()
                && ts.eat_phrase(&["reveal", "the", "cards"])
                && ts.eat_comma()
                && ts.eat_phrase(&["and", "put", "one", "of", "them"])
                && ts.eat_word("into")
                && let Ok(z) = try_parse(ts, parse_zone_ref)
                && z.zone == ZoneKind::Hand
            {
                true
            } else {
                ts.restore(tail_cp);
                false
            };
            return Ok((
                vec![Effect::OpenSealedBoosterPack {
                    player: actor,
                    reveal_and_take_one,
                }],
                (),
            ));
        }
        ts.restore(wcp);
        if ts.eat_any_word(&["get", "gets"]) && ts.eat_word("a") {
            let one_time = ts.eat_word("one-time");
            if ts.eat_word("boon")
                && ts.eat_word("with")
                && let Some(quoted) = ts.next_quoted()
                && let Ok(mut face) = super::compile_quoted_face(ts, "~", "Boon", quoted)
                && face.abilities.len() == 1
            {
                let ab = face.abilities.remove(0);
                return Ok((
                    vec![Effect::GainBoon {
                        player: actor,
                        one_time,
                        trigger: Box::new(ab),
                    }],
                    (),
                ));
            }
        }
        ts.restore(wcp);
    }

    // 1. `double the power/toughness/number of counters ...` (falls through to section 3i for `double <subj>'s power [and toughness] [<val> times]`)
    let outer_dcp = ts.checkpoint();
    if ts.eat_any_word(&["double", "doubles"]) {
        if let Some(res) = super::player_verbs_ext::try_parse_double_ext(ts, actor) {
            return res;
        }
        const DOUBLE_OF: &[(&[&str], bool, bool)] = &[
            (&["the", "power", "and", "toughness", "of"], true, true),
            (&["the", "power", "of"], true, false),
            (&["the", "toughness", "of"], false, true),
        ];
        for &(phrase, power, toughness) in DOUBLE_OF {
            let dcp = ts.checkpoint();
            if ts.eat_phrase(phrase)
                && let Ok(subject) = try_parse(ts, parse_subject_ref)
            {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                return Ok((
                    vec![mutate_obj(
                        subject,
                        ObjectMutation::DoubleStat { power, toughness },
                        duration,
                    )],
                    (),
                ));
            }
            ts.restore(dcp);
        }
        if ts.eat_phrase(&["the", "number", "of"]) {
            let kind = if ts.eat_any_phrase(&[
                &["each", "kind", "of", "counter", "on"],
                &["each", "kind", "of", "counters", "on"],
            ]) {
                Some(None)
            } else if let Ok(k) = try_parse(ts, parse_counter_kind)
                && ts.eat_any_word(&["counters", "counter"])
                && ts.eat_word("on")
            {
                Some(Some(k))
            } else if ts.eat_any_word(&["counters", "counter"]) && ts.eat_word("on") {
                Some(None)
            } else {
                None
            };
            if let Some(kind) = kind
                && let Ok(subject) = try_parse(ts, parse_subject_ref)
            {
                return Ok((
                    vec![mutate_obj(
                        subject,
                        ObjectMutation::DoubleCounters { kind },
                        Duration::Instant,
                    )],
                    (),
                ));
            }
        }
        const DOUBLE_ITS: &[(&[&str], bool, bool)] = &[
            (&["its", "power", "and", "toughness"], true, true),
            (&["its", "power"], true, false),
            (&["its", "toughness"], false, true),
        ];
        for &(phrase, power, toughness) in DOUBLE_ITS {
            if ts.eat_phrase(phrase) {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                return Ok((
                    vec![mutate_obj(
                        SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It),
                        ObjectMutation::DoubleStat { power, toughness },
                        duration,
                    )],
                    (),
                ));
            }
        }
        ts.restore(outer_dcp);
    }

    if ts.eat_any_word(&["add", "adds"]) {
        if ts.eat_phrase(&["the", "mana", "lost", "this", "way"]) {
            return Ok((
                vec![player_action(
                    actor,
                    PlayerActionKind::AddManaLostThisWay,
                    Duration::Instant,
                )],
                (),
            ));
        }
        // `Add {T}{T}` (`Sole Performer`)
        if matches!(
            ts.peek().map(|t| &t.kind),
            Some(TokenKind::Mana(crate::v2::ir::ManaSymbol::Tap))
        ) {
            let mut tap_count = 0u8;
            while matches!(
                ts.peek().map(|t| &t.kind),
                Some(TokenKind::Mana(crate::v2::ir::ManaSymbol::Tap))
            ) {
                ts.next_tok();
                tap_count = tap_count.saturating_add(1);
            }
            return Ok((
                vec![mutate_player(
                    actor,
                    PlayerMutation::AddTapSymbols(tap_count),
                    Duration::Instant,
                )],
                (),
            ));
        }
        let base = parse_mana_addition(ts)?;
        let spec = if let Some(scale) = opt(ts, parse_for_each_expr) {
            ManaSpec::Scaled {
                base: Box::new(base),
                scale,
            }
        } else {
            base
        };
        return Ok((
            vec![mutate_player(
                actor,
                PlayerMutation::AddMana(spec),
                Duration::Instant,
            )],
            (),
        ));
    }

    // 2. `get(s) {E}...` / `get(s) an emblem with "..."` / `get(s) <val> additional <step> steps after this phase`
    if ts.eat_any_word(&["get", "gets"]) {
        // `get(s) <N>% cooler` (`Rainbow Dash`)
        {
            let ccp = ts.checkpoint();
            if let Some(n) = ts.next_number(false)
                && n >= 0
                && ts.eat_percent()
                && ts.eat_word("cooler")
            {
                return Ok((
                    vec![Effect::GainCoolness {
                        player: actor,
                        percent: n as u32,
                    }],
                    (),
                ));
            }
            ts.restore(ccp);
        }
        if let Some(res) = super::player_verbs_ext::try_parse_get_ext(ts, actor) {
            return res;
        }
        {
            let acp = ts.checkpoint();
            let count_opt = if ts.eat_any_word(&["an", "a"]) {
                Some(ValueExpr::Const(1))
            } else {
                try_parse(ts, parse_value_expr).ok()
            };
            if let Some(count) = count_opt
                && ts.eat_word("additional")
                && let Some((step, is_beginning_phase)) =
                    super::restrictions::eat_additional_turn_step(ts)
            {
                let _ = ts.eat_any_phrase(&[
                    &["after", "this", "phase"],
                    &["after", "this", "step"],
                    &["after", "this", "one"],
                ]);
                return Ok((
                    vec![Effect::AdditionalStep {
                        player: Some(actor),
                        step,
                        is_beginning_phase,
                        count,
                    }],
                    (),
                ));
            }
            ts.restore(acp);
        }
        if ts.eat_phrase(&["an", "emblem", "with"]) {
            let _ = ts.eat_comma();
            let quoted = ts
                .next_quoted()
                .ok_or_else(|| ts.err("expected quoted emblem text"))?;
            let emblem_face = compile_quoted_face(ts, "Emblem", "Emblem", quoted)?;
            return Ok((
                vec![mutate_player(
                    actor,
                    PlayerMutation::CreateEmblem(Box::new(emblem_face)),
                    Duration::Permanent,
                )],
                (),
            ));
        }
        let gain_counters = |kind, count| {
            mutate_player(
                actor,
                PlayerMutation::GainCounters { kind, count },
                Duration::Instant,
            )
        };
        // `an amount of {E} equal to <val>`
        {
            let ecp = ts.checkpoint();
            if ts.eat_phrase(&["an", "amount", "of"])
                && matches!(
                    ts.peek().map(|t| &t.kind),
                    Some(TokenKind::Mana(ManaSymbol::Energy))
                )
            {
                ts.next_tok();
                if ts.eat_phrase(&["equal", "to"])
                    && let Ok(count) = try_parse(ts, parse_value_expr)
                {
                    return Ok((vec![gain_counters(CounterKind::Energy, count)], ()));
                }
            }
            ts.restore(ecp);
        }
        // `<val> {E}` or `<val> {TK}`
        {
            let vecp = ts.checkpoint();
            if let Ok(count) = try_parse(ts, parse_value_expr) {
                if matches!(
                    ts.peek().map(|t| &t.kind),
                    Some(TokenKind::Mana(ManaSymbol::Energy))
                ) {
                    ts.next_tok();
                    return Ok((vec![gain_counters(CounterKind::Energy, count)], ()));
                }
                if matches!(
                    ts.peek().map(|t| &t.kind),
                    Some(TokenKind::Mana(ManaSymbol::Ticket))
                ) {
                    ts.next_tok();
                    return Ok((
                        vec![gain_counters(
                            CounterKind::Named("ticket".to_string()),
                            count,
                        )],
                        (),
                    ));
                }
                if matches!(
                    ts.peek().map(|t| &t.kind),
                    Some(TokenKind::Mana(ManaSymbol::Acorn))
                ) {
                    ts.next_tok();
                    return Ok((vec![gain_counters(CounterKind::Acorn, count)], ()));
                }
            }
            ts.restore(vecp);
        }
        // `a number of <kind> counters equal to <val>`
        {
            let ncp = ts.checkpoint();
            if ts.eat_phrase(&["a", "number", "of"])
                && let Ok(kind) = try_parse(ts, parse_counter_kind)
                && ts.eat_any_word(&["counters", "counter"])
                && ts.eat_phrase(&["equal", "to"])
                && let Ok(count) = try_parse(ts, parse_value_expr)
            {
                return Ok((vec![gain_counters(kind, count)], ()));
            }
            ts.restore(ncp);
        }
        // Energy symbols `{E}{E}{E}` / Ticket symbols `{TK}{TK}` / Acorn symbols `{A}`
        for (sym, kind) in [
            (ManaSymbol::Energy, CounterKind::Energy),
            (ManaSymbol::Ticket, CounterKind::Named("ticket".to_string())),
            (ManaSymbol::Acorn, CounterKind::Acorn),
        ] {
            let mut count = 0i32;
            while matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Mana(s)) if *s == sym) {
                ts.next_tok();
                count += 1;
            }
            if count > 0 {
                return Ok((vec![gain_counters(kind, ValueExpr::Const(count))], ()));
            }
        }
        // `get(s) [a/an/another/an additional/<val>] <kind> counter(s)`
        {
            let gcp = ts.checkpoint();
            let count = if ts.eat_phrase(&["an", "additional"])
                || ts.eat_any_word(&["another", "a", "an"])
            {
                Some(ValueExpr::Const(1))
            } else {
                try_parse(ts, parse_value_expr).ok()
            };
            if let Some(count) = count
                && let Ok(kind) = try_parse(ts, parse_counter_kind)
                && ts.eat_any_word(&["counter", "counters"])
            {
                return Ok((vec![gain_counters(kind, count)], ()));
            }
            ts.restore(gcp);
        }
        return Err(ts.err("expected emblem, energy, or counter after `get(s)`"));
    }

    // 3. `play(s) ...` (additional land plays, zone permissions, hand revealed, and play permissions)
    if ts.eat_any_word(&["play", "plays"]) {
        if let Some(res) = super::player_verbs_ext::try_parse_play_ext(ts, actor) {
            return res;
        }
        if ts.eat_any_phrase(&[
            &[
                "with", "the", "top", "card", "of", "your", "library", "revealed",
            ],
            &[
                "with", "the", "top", "card", "of", "their", "library", "revealed",
            ],
        ]) {
            let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
            return Ok((
                vec![apply_continuous(
                    StaticAbility::VisibilityRule {
                        player: actor,
                        kind: crate::v2::ir::VisibilityKind::PlayWithTopRevealed,
                    },
                    duration,
                )],
                (),
            ));
        }
        if ts.eat_any_phrase(&[
            &["with", "their", "hand", "revealed"],
            &["with", "your", "hand", "revealed"],
        ]) {
            let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
            return Ok((
                vec![apply_continuous(
                    StaticAbility::PlayerRestriction {
                        player: actor,
                        restriction: PlayerRestrictionKind::PlaysWithHandRevealed,
                        condition: None,
                    },
                    duration,
                )],
                (),
            ));
        }
        let subj = {
            let pcp = ts.checkpoint();
            if ts.eat_phrase(&["up", "to"])
                && let Ok(cnt) = try_parse(ts, parse_value_expr)
                && ts.eat_any_phrase(&[
                    &["of", "those", "cards"],
                    &["of", "the", "exiled", "cards"],
                    &["of", "them"],
                ])
            {
                SubjectRef::Counted {
                    filter: Box::new(ObjectFilter {
                        any_card: true,
                        predicates: vec![crate::v2::ir::FilterPredicate::AmongPriorCards],
                        ..Default::default()
                    }),
                    count: CountSpec {
                        count: cnt,
                        up_to: true,
                        any_number: false,
                    },
                }
            } else if ts.eat_any_phrase(&[
                &["one", "of", "the", "exiled", "cards"],
                &["one", "of", "those", "cards"],
            ]) {
                SubjectRef::OneOfThem(ValueExpr::Const(1))
            } else {
                ts.restore(pcp);
                parse_subject_ref(ts)?
            }
        };
        let mut from_zones = Vec::new();
        let mut top_only = false;
        {
            let f_outer = ts.checkpoint();
            if ts.eat_word("from") {
                if let Some((z_opt, ext_top)) =
                    super::player_verbs_ext::eat_extended_cast_source(ts)
                {
                    top_only |= ext_top;
                    if let Some(z) = z_opt {
                        from_zones.push(z);
                    }
                } else if ts.eat_word("among") && try_parse(ts, parse_subject_ref).is_ok() {
                    // `from among <cards>`
                } else if let Ok(z) = try_parse(ts, parse_zone_ref) {
                    from_zones.push(z);
                } else {
                    ts.restore(f_outer);
                }
            }
        }
        let _ = ts.eat_phrase(&["this", "way"]);
        let eat_free = |s: &mut TokenStream<'_>| {
            s.eat_any_phrase(&[
                &["without", "paying", "its", "mana", "cost"],
                &["without", "paying", "their", "mana", "costs"],
            ])
        };
        let mut free = eat_free(ts);
        let dur = parse_trailing_duration(ts).unwrap_or(Duration::Instant);
        if !free {
            free = eat_free(ts);
        }
        let mut out = vec![build_play_permission_effect(
            actor,
            subj,
            false,
            free,
            &from_zones,
            top_only,
            dur.clone(),
        )];
        super::player_verbs_ext::parse_trailing_play_mana_rider(ts, actor, dur, &mut out);
        return Ok((out, ()));
    }

    // 3b0. `can't play cards from their/your hand`
    if ts.eat_any_phrase(&[
        &["can't", "play", "cards", "from", "their", "hand"],
        &["can't", "play", "cards", "from", "your", "hand"],
    ]) {
        return Ok((
            vec![apply_continuous(
                StaticAbility::PlayerRestriction {
                    player: actor,
                    restriction: PlayerRestrictionKind::CantPlayFromHand,
                    condition: None,
                },
                Duration::UntilEndOfTurn,
            )],
            (),
        ));
    }

    // 3b. `can't ...` player restrictions (cast spells, cast <flt>, play lands, attack <subj>, activate abilities, gain life, win/lose)
    {
        let cant_cp = ts.checkpoint();
        if ts.eat_word("can't") {
            if ts.eat_word("attack")
                && ts.eat_comma()
                && ts.eat_word("block")
                && ts.eat_comma()
                && ts.eat_phrase(&["cast", "spells"])
                && {
                    let _ = ts.eat_comma();
                    true
                }
                && ts.eat_phrase(&["or", "activate", "abilities"])
            {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
                return Ok((
                    vec![
                        apply_continuous(
                            StaticAbility::PlayerRestriction {
                                player: actor,
                                restriction: PlayerRestrictionKind::CantAttack,
                                condition: None,
                            },
                            duration.clone(),
                        ),
                        apply_continuous(
                            StaticAbility::PlayerRestriction {
                                player: actor,
                                restriction: PlayerRestrictionKind::CantBlock,
                                condition: None,
                            },
                            duration.clone(),
                        ),
                        apply_continuous(
                            StaticAbility::PlayerRestriction {
                                player: actor,
                                restriction: PlayerRestrictionKind::CantCastSpells,
                                condition: None,
                            },
                            duration.clone(),
                        ),
                        apply_continuous(
                            StaticAbility::PlayerRestriction {
                                player: actor,
                                restriction: PlayerRestrictionKind::CantActivateAbilities {
                                    except_mana: false,
                                },
                                condition: None,
                            },
                            duration,
                        ),
                    ],
                    (),
                ));
            }
            ts.restore(cant_cp);
            if ts.eat_word("can't")
                && ts.eat_phrase(&["cast", "spells"])
                && !ts.peek_word().is_some_and(|w| {
                    matches!(
                        w.to_ascii_lowercase().as_str(),
                        "with" | "from" | "of" | "that"
                    )
                })
            {
                let has_loyalty = ts.eat_any_phrase(&[
                    &["or", "activate", "planeswalkers'", "loyalty", "abilities"],
                    &["or", "activate", "loyalty", "abilities"],
                ]);
                let has_activate = !has_loyalty && ts.eat_phrase(&["or", "activate", "abilities"]);
                let except_mana = if has_activate {
                    crate::v2::static_ability::eat_except_mana_abilities(ts)
                } else {
                    false
                };
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                let mut out = vec![apply_continuous(
                    StaticAbility::PlayerRestriction {
                        player: actor,
                        restriction: PlayerRestrictionKind::CantCastSpells,
                        condition: None,
                    },
                    duration.clone(),
                )];
                if has_loyalty {
                    out.push(apply_continuous(
                        StaticAbility::PlayerRestriction {
                            player: actor,
                            restriction: PlayerRestrictionKind::CantActivateLoyaltyAbilities,
                            condition: None,
                        },
                        duration,
                    ));
                } else if has_activate {
                    out.push(apply_continuous(
                        StaticAbility::PlayerRestriction {
                            player: actor,
                            restriction: PlayerRestrictionKind::CantActivateAbilities {
                                except_mana,
                            },
                            condition: None,
                        },
                        duration,
                    ));
                }
                return Ok((out, ()));
            }
            ts.restore(cant_cp);
            if ts.eat_any_phrase(&[
                &[
                    "can't",
                    "activate",
                    "planeswalkers'",
                    "loyalty",
                    "abilities",
                ],
                &["can't", "activate", "loyalty", "abilities"],
            ]) {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                return Ok((
                    vec![apply_continuous(
                        StaticAbility::PlayerRestriction {
                            player: actor,
                            restriction: PlayerRestrictionKind::CantActivateLoyaltyAbilities,
                            condition: None,
                        },
                        duration,
                    )],
                    (),
                ));
            }
            ts.restore(cant_cp);
            if ts.eat_phrase(&["can't", "activate", "abilities"]) {
                let except_mana = crate::v2::static_ability::eat_except_mana_abilities(ts);
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                return Ok((
                    vec![apply_continuous(
                        StaticAbility::PlayerRestriction {
                            player: actor,
                            restriction: PlayerRestrictionKind::CantActivateAbilities {
                                except_mana,
                            },
                            condition: None,
                        },
                        duration,
                    )],
                    (),
                ));
            }
            ts.restore(cant_cp);
            if ts.eat_phrase(&["can't", "gain", "life"]) {
                let also_lose = ts.eat_phrase(&["or", "lose", "life"]);
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                let mut out = vec![apply_continuous(
                    StaticAbility::PlayerRestriction {
                        player: actor,
                        restriction: PlayerRestrictionKind::CantGainLife,
                        condition: None,
                    },
                    duration.clone(),
                )];
                if also_lose {
                    out.push(apply_continuous(
                        StaticAbility::PlayerRestriction {
                            player: actor,
                            restriction: PlayerRestrictionKind::CantLoseLife,
                            condition: None,
                        },
                        duration,
                    ));
                }
                return Ok((out, ()));
            }
            ts.restore(cant_cp);
            if ts.eat_phrase(&["can't", "lose", "life"]) {
                let also_gain = ts.eat_phrase(&["or", "gain", "life"]);
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                let mut out = vec![apply_continuous(
                    StaticAbility::PlayerRestriction {
                        player: actor,
                        restriction: PlayerRestrictionKind::CantLoseLife,
                        condition: None,
                    },
                    duration.clone(),
                )];
                if also_gain {
                    out.push(apply_continuous(
                        StaticAbility::PlayerRestriction {
                            player: actor,
                            restriction: PlayerRestrictionKind::CantGainLife,
                            condition: None,
                        },
                        duration,
                    ));
                }
                return Ok((out, ()));
            }
            ts.restore(cant_cp);
            if ts.eat_phrase(&["can't", "play", "lands", "or", "cast", "spells", "from"])
                && (ts.eat_phrase(&["their", "graveyards"])
                    || ts.eat_phrase(&["their", "graveyard"])
                    || ts.eat_phrase(&["your", "graveyard"])
                    || ts.eat_word("graveyards"))
            {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                return Ok((
                    vec![
                        apply_continuous(
                            StaticAbility::PlayerRestriction {
                                player: actor,
                                restriction: PlayerRestrictionKind::CantPlayLandsFromGraveyard,
                                condition: None,
                            },
                            duration.clone(),
                        ),
                        apply_continuous(
                            StaticAbility::PlayerRestriction {
                                player: actor,
                                restriction: PlayerRestrictionKind::CantCastSpellsFromGraveyard,
                                condition: None,
                            },
                            duration,
                        ),
                    ],
                    (),
                ));
            }
            ts.restore(cant_cp);
            if ts.eat_phrase(&["can't", "play", "lands"]) {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                let icp = ts.checkpoint();
                let cond = if ts.eat_word("if") {
                    if let Ok(c) = try_parse(ts, parse_condition) {
                        Some(c)
                    } else {
                        ts.restore(icp);
                        None
                    }
                } else {
                    None
                };
                return Ok((
                    vec![apply_continuous(
                        StaticAbility::PlayerRestriction {
                            player: actor,
                            restriction: PlayerRestrictionKind::CantPlayLands,
                            condition: cond,
                        },
                        duration,
                    )],
                    (),
                ));
            }
            ts.restore(cant_cp);
            if ts.eat_phrase(&["can't", "become", "the", "monarch"]) {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                return Ok((
                    vec![apply_continuous(
                        StaticAbility::PlayerRestriction {
                            player: actor,
                            restriction: PlayerRestrictionKind::CantBecomeMonarch,
                            condition: None,
                        },
                        duration,
                    )],
                    (),
                ));
            }
            ts.restore(cant_cp);
            if ts.eat_phrase(&["can't", "block", "with", "more", "than"])
                && ts.eat_phrase(&["one", "creature"])
            {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfCombat);
                return Ok((
                    vec![apply_continuous(
                        StaticAbility::PlayerRestriction {
                            player: actor,
                            restriction: PlayerRestrictionKind::CantBlockWithMoreThanOne,
                            condition: None,
                        },
                        duration,
                    )],
                    (),
                ));
            }
            ts.restore(cant_cp);
            if ts.eat_phrase(&["can't", "sacrifice"])
                && let Ok(subj) = try_parse(ts, parse_subject_ref)
            {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                return Ok((
                    vec![apply_continuous(
                        StaticAbility::PlayerCantSacrificeSubject {
                            player: actor,
                            subject: Box::new(subj),
                            condition: None,
                        },
                        duration,
                    )],
                    (),
                ));
            }
            ts.restore(cant_cp);
            if ts.eat_phrase(&["can't", "cast"])
                && let Ok(flt) = try_parse(ts, parse_object_filter)
                && !flt.is_empty()
            {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                if ts.eat_word("if")
                    && let Ok(cond) = try_parse(ts, parse_condition)
                {
                    return Ok((
                        vec![apply_continuous(
                            StaticAbility::CantCastSpellsMatching {
                                player: actor,
                                filter: flt,
                                condition: Some(cond),
                            },
                            duration,
                        )],
                        (),
                    ));
                }
            }
            ts.restore(cant_cp);
            let is_cant_win = ts.eat_phrase(&["can't", "win", "the", "game"]);
            if is_cant_win || ts.eat_phrase(&["can't", "lose", "the", "game"]) {
                let also_other = if is_cant_win {
                    ts.eat_phrase(&["or", "lose", "the", "game"])
                } else {
                    ts.eat_phrase(&["or", "win", "the", "game"])
                };
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                let (first_r, second_r) = if is_cant_win {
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
                        player: actor,
                        restriction: first_r,
                        condition: None,
                    },
                    duration.clone(),
                )];
                if also_other {
                    out.push(apply_continuous(
                        StaticAbility::PlayerRestriction {
                            player: actor,
                            restriction: second_r,
                            condition: None,
                        },
                        duration,
                    ));
                }
                return Ok((out, ()));
            }
            ts.restore(cant_cp);
        }
    }

    // 3c. `cast(s) <flt> [this turn] as though they had flash` OR `cast(s) (~|this spell) as though it had flash [by/if <cost>]` OR `cast(s) <subj> [from <zone>] [without paying its mana cost] [dur]`
    if ts.eat_any_word(&["cast", "casts"]) {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["a", "copy", "of", "a", "spell", "with", "that", "name"]) {
            let mut any_type_mana = false;
            let mcp = ts.checkpoint();
            if ts.eat_comma() && ts.eat_word("and") {
                let any_type_ok = ts.eat_phrase(&["mana", "of", "any", "type"])
                    && ts.eat_phrase(&["can", "be", "spent", "to", "cast"])
                    && (ts.eat_word("it")
                        || ts.eat_phrase(&["that", "spell"])
                        || ts.eat_phrase(&["that", "copy"]));
                if any_type_ok {
                    any_type_mana = true;
                } else {
                    ts.restore(mcp);
                }
            } else {
                ts.restore(mcp);
            }
            return Ok((
                vec![Effect::CastCopyOfNamedSpell {
                    player: actor,
                    duration: Duration::Instant,
                    any_type_mana,
                }],
                (),
            ));
        }
        ts.restore(cp);
        if (ts.eat_tilde() || ts.eat_phrase(&["this", "spell"]))
            && ts.eat_phrase(&["as", "though", "it", "had", "flash"])
        {
            let extra_cost = if ts.eat_word("by") {
                if ts.eat_word("tapping")
                    && let Ok(count) = try_parse(ts, parse_value_expr)
                    && ts.eat_word("untapped")
                    && let Ok(flt) = try_parse(ts, parse_object_filter)
                    && ts.eat_in_addition_to_other_costs()
                {
                    Some(Some(Box::new(Cost::TapUntapped { count, filter: flt })))
                } else if let Ok(c) = try_parse(ts, parse_cost_atom)
                    && ts.eat_in_addition_to_other_costs()
                {
                    Some(Some(Box::new(c)))
                } else {
                    None
                }
            } else if ts.eat_phrase(&["if", "you"]) {
                if ts.eat_word("behold")
                    && let Ok(flt) = try_parse(ts, parse_object_filter)
                    && ts.eat_phrase(&["as", "an", "additional", "cost", "to", "cast", "it"])
                {
                    Some(Some(Box::new(Cost::Behold(flt))))
                } else if let Ok(c) = try_parse(ts, parse_cost_atom)
                    && ts.eat_phrase(&["as", "an", "additional", "cost", "to", "cast", "it"])
                {
                    Some(Some(Box::new(c)))
                } else {
                    None
                }
            } else {
                Some(None)
            };
            if let Some(extra_cost) = extra_cost {
                return Ok((
                    vec![apply_continuous(
                        StaticAbility::ZoneCastPermission {
                            player: actor,
                            filter: None,
                            subject: Some(SubjectRef::SelfObject),
                            zone: None,
                            mode: CastPermissionMode::AsThoughFlash { extra_cost },
                            condition: None,
                        },
                        Duration::Permanent,
                    )],
                    (),
                ));
            }
        }
        ts.restore(cp);
        if let Ok(filter) = try_parse(ts, parse_object_filter) {
            let _ = ts.eat_phrase(&["this", "turn"]);
            if ts.eat_phrase(&["as", "though", "they", "had", "flash"]) {
                let _ = ts.eat_phrase(&["this", "turn"]);
                return Ok((
                    vec![apply_continuous(
                        StaticAbility::ZoneCastPermission {
                            player: actor,
                            filter: Some(filter),
                            subject: None,
                            zone: None,
                            mode: CastPermissionMode::AsThoughFlash { extra_cost: None },
                            condition: None,
                        },
                        Duration::UntilEndOfTurn,
                    )],
                    (),
                ));
            }
        }
        ts.restore(cp);
        // `cast [any number of | up to <val> of] [the] copies [without paying their mana costs]`
        {
            let acp = ts.checkpoint();
            let copy_subj = if ts.eat_phrase(&["any", "number", "of"])
                && ts.eat_any_phrase(&[&["the", "copies"], &["copies"]])
            {
                Some(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::TheCopies))
            } else if ts.eat_phrase(&["up", "to"])
                && let Ok(val) = try_parse(ts, parse_value_expr)
                && ts.eat_any_phrase(&[&["of", "the", "copies"], &["of", "copies"]])
            {
                Some(SubjectRef::Counted {
                    filter: Box::new(ObjectFilter {
                        any_spell: true,
                        predicates: vec![crate::v2::ir::FilterPredicate::AmongPriorCards],
                        ..Default::default()
                    }),
                    count: CountSpec {
                        count: val,
                        up_to: true,
                        any_number: false,
                    },
                })
            } else {
                None
            };
            if let Some(copy_subj) = copy_subj {
                let free = ts.eat_any_phrase(&[
                    &["without", "paying", "their", "mana", "costs"],
                    &["without", "paying", "its", "mana", "cost"],
                ]);
                return Ok((
                    vec![mutate_player(
                        actor,
                        PlayerMutation::GrantPlayPermission {
                            cast_only: true,
                            subject: Box::new(copy_subj),
                            free,
                        },
                        Duration::UntilEndOfTurn,
                    )],
                    (),
                ));
            }
            ts.restore(acp);
        }
        let cp2 = ts.checkpoint();
        let subj_opt =
            if ts.eat_any_phrase(&[&["the", "other", "cards"], &["the", "other", "card"]]) {
                Some(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::OtherPile))
            } else if ts.eat_any_phrase(&[
                &["one", "of", "those", "two", "cards"],
                &["one", "of", "those", "three", "cards"],
                &["one", "of", "those", "cards"],
            ]) {
                Some(SubjectRef::OneOfThem(ValueExpr::Const(1)))
            } else {
                try_parse(ts, parse_subject_ref).ok()
            };
        if let Some(subj) = subj_opt {
            let mut from_zones = Vec::new();
            let mut top_only = false;
            {
                let f_outer = ts.checkpoint();
                if ts.eat_word("from") {
                    let mut matched_any = false;
                    loop {
                        let f1_cp = ts.checkpoint();
                        if let Some((z_opt, ext_top)) =
                            super::player_verbs_ext::eat_extended_cast_source(ts)
                        {
                            matched_any = true;
                            top_only |= ext_top;
                            if let Some(z) = z_opt {
                                from_zones.push(z);
                            }
                        } else if ts.eat_word("among") {
                            let acp = ts.checkpoint();
                            if ts.eat_phrase(&["cards", "you", "own", "outside", "the", "game"]) {
                                matched_any = true;
                                from_zones.push(ZoneRef {
                                    zone: ZoneKind::OutsideTheGame,
                                    owner: ZoneOwner::You,
                                });
                            } else if ts.eat_phrase(&["cards", "outside", "the", "game"]) {
                                matched_any = true;
                                from_zones.push(ZoneRef {
                                    zone: ZoneKind::OutsideTheGame,
                                    owner: ZoneOwner::Default,
                                });
                            } else if ts
                                .eat_any_phrase(&[&["cards", "you", "own", "in"], &["cards", "in"]])
                                && let Ok(z) = try_parse(ts, parse_zone_ref)
                            {
                                matched_any = true;
                                from_zones.push(z);
                            } else {
                                ts.restore(acp);
                                if try_parse(ts, parse_subject_ref).is_ok() {
                                    matched_any = true;
                                    let fz_cp = ts.checkpoint();
                                    if ts.eat_word("from") {
                                        if let Ok(z) = try_parse(ts, parse_zone_ref) {
                                            from_zones.push(z);
                                        } else {
                                            ts.restore(fz_cp);
                                        }
                                    }
                                } else {
                                    ts.restore(f1_cp);
                                    break;
                                }
                            }
                        } else if let Ok(z) = try_parse(ts, parse_zone_ref) {
                            matched_any = true;
                            from_zones.push(z);
                        } else {
                            ts.restore(f1_cp);
                            break;
                        }
                        let fcp = ts.checkpoint();
                        let _ = ts.eat_comma();
                        let _ = ts.eat_any_word(&["or", "and"]);
                        if ts.eat_word("from") {
                            continue;
                        }
                        ts.restore(fcp);
                        break;
                    }
                    if !matched_any {
                        ts.restore(f_outer);
                    }
                }
            }
            let as_adventure = ts.eat_phrase(&["as", "an", "adventure"]);
            let face_down_pt = {
                let fd_cp = ts.checkpoint();
                if ts.eat_phrase(&["face", "down", "as", "a"])
                    && let Some((p, t)) = ts.next_base_pt()
                    && ts.eat_word("creature")
                {
                    let _ = ts.eat_word("spell");
                    Some((p, t))
                } else {
                    ts.restore(fd_cp);
                    None
                }
            };
            let _ = ts.eat_phrase(&["this", "way"]);
            let _ = ts.eat_phrase(&["if", "able"]);
            let timing_cond = if ts.eat_phrase(&["during", "your", "turn"]) {
                Some(crate::v2::ir::ConditionExpr::Flag(
                    crate::v2::ir::ConditionFlag::IsYourTurn,
                ))
            } else if ts.eat_phrase(&["during", "their", "turn"]) {
                Some(crate::v2::ir::ConditionExpr::Flag(
                    crate::v2::ir::ConditionFlag::IsTheirTurn,
                ))
            } else {
                None
            };
            let eat_free = |s: &mut TokenStream<'_>| {
                s.eat_any_phrase(&[
                    &["without", "paying", "its", "mana", "cost"],
                    &["without", "paying", "their", "mana", "costs"],
                ])
            };
            let mut free = eat_free(ts);
            let mut is_additional_cost = false;
            let alt_costs = if !free && ts.eat_word("by") {
                let costs = if ts.eat_phrase(&["paying", "an", "amount", "of"])
                    && matches!(
                        ts.peek().map(|t| &t.kind),
                        Some(TokenKind::Mana(ManaSymbol::Energy))
                    )
                    && {
                        ts.next_tok();
                        ts.eat_phrase(&["equal", "to"])
                    }
                    && let Ok(val) = try_parse(ts, parse_value_expr)
                {
                    vec![Cost::PayEnergy(val)]
                } else if ts.eat_word("foraging") {
                    vec![Cost::Forage]
                } else if ts.eat_word("waterbending")
                    && let Some(mc) = ts.eat_mana_cost()
                {
                    vec![Cost::Waterbend(mc)]
                } else {
                    crate::v2::cost::parse_cost_list(ts).unwrap_or_default()
                };
                if ts.eat_in_addition_to_other_costs() {
                    is_additional_cost = true;
                } else {
                    let _ = ts.eat_any_phrase(&[
                        &["rather", "than", "paying", "its", "mana", "cost"],
                        &["rather", "than", "paying", "their", "mana", "costs"],
                    ]);
                }
                costs
            } else {
                Vec::new()
            };
            let dur = parse_trailing_duration(ts).unwrap_or(Duration::Instant);
            if !free {
                free = eat_free(ts);
            }
            let _ = ts.eat_phrase(&["if", "able"]);
            let mut consumed_alt_in_primary = false;
            let primary = if let Some((power, toughness)) = face_down_pt {
                if !free || !from_zones.is_empty() || !alt_costs.is_empty() || timing_cond.is_some()
                {
                    ts.restore(cp2);
                    return Err(ts.err("unsupported paid or zone-restricted face-down cast"));
                }
                mutate_player(
                    actor,
                    PlayerMutation::CastFaceDownAsCreatureWithoutPaying {
                        subject: Box::new(subj),
                        power,
                        toughness,
                        turn_up_replacement: false,
                    },
                    dur.clone(),
                )
            } else if as_adventure {
                apply_continuous(
                    StaticAbility::ZoneCastPermission {
                        player: actor,
                        filter: Some(ObjectFilter {
                            flags: crate::v2::ir::FilterFlags::HAS_ADVENTURE,
                            ..Default::default()
                        }),
                        subject: Some(subj),
                        zone: from_zones.first().copied(),
                        mode: CastPermissionMode::CastFromZone,
                        condition: timing_cond,
                    },
                    dur.clone(),
                )
            } else if timing_cond.is_some() || (!alt_costs.is_empty() && !is_additional_cost) {
                let mode = if !alt_costs.is_empty() && !is_additional_cost {
                    consumed_alt_in_primary = true;
                    CastPermissionMode::AlternativeCost(alt_costs.clone())
                } else if free {
                    CastPermissionMode::WithoutPaying
                } else {
                    CastPermissionMode::CastFromZone
                };
                apply_continuous(
                    StaticAbility::ZoneCastPermission {
                        player: actor,
                        filter: None,
                        subject: Some(subj),
                        zone: from_zones.first().copied(),
                        mode,
                        condition: timing_cond,
                    },
                    dur.clone(),
                )
            } else {
                build_play_permission_effect(
                    actor,
                    subj,
                    true,
                    free,
                    &from_zones,
                    top_only,
                    dur.clone(),
                )
            };
            let mut out = vec![primary];
            if !alt_costs.is_empty() && !consumed_alt_in_primary {
                let cost_static = if is_additional_cost {
                    StaticAbility::AdditionalCost {
                        costs: alt_costs,
                        optional: false,
                        spell_filter: None,
                    }
                } else {
                    StaticAbility::AlternativeCost(alt_costs)
                };
                out.push(apply_continuous(cost_static, dur.clone()));
            }
            super::player_verbs_ext::parse_trailing_play_mana_rider(ts, actor, dur, &mut out);
            return Ok((out, ()));
        }
        ts.restore(cp2);
    }

    // 3d0. `switch(es) [the power and toughness of [each of] <subj> | <subj>'s power and toughness] [until end of turn]`
    if ts.eat_any_word(&["switch", "switches"]) {
        if ts.eat_phrase(&["the", "power", "and", "toughness", "of"]) {
            let _ = ts.eat_phrase(&["each", "of"]);
            let subj = parse_subject_ref(ts)?;
            let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
            return Ok((
                vec![mutate_obj(
                    subj,
                    ObjectMutation::StateAction(ObjectStateAction::SwitchPowerAndToughness),
                    duration,
                )],
                (),
            ));
        }
        let subj = if ts.eat_phrase(&["target", "creature's"]) {
            SubjectRef::TargetObject {
                filter: Box::new(ObjectFilter {
                    any_types: crate::ast::CardTypeMask::CREATURE,
                    ..Default::default()
                }),
                count: crate::v2::ir::TargetCount::Exact(1),
                another: false,
            }
        } else if ts.eat_phrase(&["each", "creature's"]) {
            SubjectRef::Each(Box::new(ObjectFilter {
                any_types: crate::ast::CardTypeMask::CREATURE,
                ..Default::default()
            }))
        } else if ts.eat_phrase(&["that", "creature's"]) {
            SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::ThatCreature)
        } else if ts.eat_phrase(&["enchanted", "creature's"]) {
            SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::EnchantedCreature)
        } else if ts.eat_phrase(&["equipped", "creature's"]) {
            SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::EquippedCreature)
        } else if ts.eat_word("its") {
            SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It)
        } else {
            let s = parse_subject_ref(ts)?;
            let _ = ts.eat_word("'s");
            s
        };
        if ts.eat_phrase(&["power", "and", "toughness"]) {
            let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
            return Ok((
                vec![mutate_obj(
                    subj,
                    ObjectMutation::StateAction(ObjectStateAction::SwitchPowerAndToughness),
                    duration,
                )],
                (),
            ));
        }
        return Err(ts.err("expected `power and toughness` after `switch`"));
    }

    // 3d1. `remove(s) (both of them | <subj>) from combat`
    {
        let rcp = ts.checkpoint();
        if ts.eat_any_word(&["remove", "removes"]) {
            let subj_opt = if ts.eat_phrase(&["both", "of", "them"]) {
                Some(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::Them))
            } else {
                try_parse(ts, parse_subject_ref).ok()
            };
            if let Some(subj) = subj_opt {
                if ts.eat_phrase(&["from", "combat"]) {
                    return Ok((
                        vec![mutate_obj(
                            subj,
                            ObjectMutation::StateAction(ObjectStateAction::RemoveFromCombat),
                            Duration::Instant,
                        )],
                        (),
                    ));
                }
                if ts.eat_phrase(&["from", "the", "match"]) {
                    return Ok((vec![Effect::RemoveFromMatch { subject: subj }], ()));
                }
            }
        }
        ts.restore(rcp);
    }

    // 3d2. `take(s) the initiative` (placed BEFORE `take an extra turn` so `take` never shadows it!)
    if ts.eat_any_phrase(&[
        &["take", "the", "initiative"],
        &["takes", "the", "initiative"],
    ]) {
        return Ok((
            vec![player_action(
                actor,
                PlayerActionKind::TakeInitiative,
                Duration::Instant,
            )],
            (),
        ));
    }

    // 3d. `have no maximum hand size [dur]` OR `have <subj> deal/fight/become/get ...`
    if ts.eat_any_word(&["have", "has"]) {
        if let Some(res) = super::player_verbs_ext::try_parse_have_ext(ts, actor) {
            return res;
        }
        if ts.eat_phrase(&["no", "maximum", "hand", "size"]) {
            let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilYourNextTurn);
            return Ok((
                vec![player_action(
                    actor,
                    PlayerActionKind::NoMaxHandSize,
                    duration,
                )],
                (),
            ));
        }
        if ts.eat_phrase(&["your", "life", "total", "become"]) {
            let _ = ts.eat_phrase(&["equal", "to"]);
            let amount = parse_value_expr(ts)?;
            return Ok((
                vec![Effect::AdjustLife {
                    player: actor,
                    amount,
                    op: LifeOp::Set,
                }],
                (),
            ));
        }
        let set_base_pt = |subject, power, toughness, duration| {
            mutate_obj(
                subject,
                ObjectMutation::SetDynamicBasePT {
                    power,
                    toughness,
                    add_types: crate::ast::CardTypeMask::EMPTY,
                    keep_existing_types: true,
                },
                duration,
            )
        };
        // `have <subj>'s base power and toughness become <P>/<T> [or <P2>/<T2>] [dur]`
        {
            let bpt_cp = ts.checkpoint();
            let poss_subj = if ts.eat_phrase(&["that", "creature's"]) {
                Some(SubjectRef::Anaphora(
                    crate::v2::ir::AnaphoraRef::ThatCreature,
                ))
            } else if ts.eat_phrase(&["that", "permanent's"]) {
                Some(SubjectRef::Anaphora(
                    crate::v2::ir::AnaphoraRef::ThatPermanent,
                ))
            } else if ts.eat_phrase(&["target", "creature's"]) {
                Some(SubjectRef::TargetObject {
                    filter: Box::new(ObjectFilter {
                        any_types: crate::ast::CardTypeMask::CREATURE,
                        ..Default::default()
                    }),
                    count: crate::v2::ir::TargetCount::Exact(1),
                    another: false,
                })
            } else if ts.eat_word("its") {
                Some(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It))
            } else if let Ok(s) = try_parse(ts, parse_subject_ref)
                && ts.eat_word("'s")
            {
                Some(s)
            } else {
                None
            };
            if let Some(subj) = poss_subj
                && ts.eat_phrase(&[
                    "base",
                    "power",
                    "and",
                    "toughness",
                    "each",
                    "become",
                    "equal",
                    "to",
                ])
                && let Ok(val) = try_parse(ts, parse_value_expr)
            {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
                return Ok((vec![set_base_pt(subj, val.clone(), val, duration)], ()));
            }
            ts.restore(bpt_cp);
            let poss_subj = if ts.eat_phrase(&["that", "creature's"]) {
                Some(SubjectRef::Anaphora(
                    crate::v2::ir::AnaphoraRef::ThatCreature,
                ))
            } else if ts.eat_phrase(&["that", "permanent's"]) {
                Some(SubjectRef::Anaphora(
                    crate::v2::ir::AnaphoraRef::ThatPermanent,
                ))
            } else if ts.eat_phrase(&["target", "creature's"]) {
                Some(SubjectRef::TargetObject {
                    filter: Box::new(ObjectFilter {
                        any_types: crate::ast::CardTypeMask::CREATURE,
                        ..Default::default()
                    }),
                    count: crate::v2::ir::TargetCount::Exact(1),
                    another: false,
                })
            } else if ts.eat_word("its") {
                Some(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It))
            } else if let Ok(s) = try_parse(ts, parse_subject_ref)
                && ts.eat_word("'s")
            {
                Some(s)
            } else {
                None
            };
            if let Some(subj) = poss_subj
                && ts.eat_phrase(&["base", "power", "and", "toughness", "become"])
                && let Some((p1, t1)) = ts.next_base_pt()
            {
                let alt_pt = if ts.eat_word("or") {
                    ts.next_base_pt()
                } else {
                    None
                };
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                let eff1 = set_base_pt(
                    subj.clone(),
                    ValueExpr::Const(p1),
                    ValueExpr::Const(t1),
                    duration.clone(),
                );
                if let Some((p2, t2)) = alt_pt {
                    let eff2 =
                        set_base_pt(subj, ValueExpr::Const(p2), ValueExpr::Const(t2), duration);
                    return Ok((
                        vec![prompt_choice(
                            actor,
                            ChoiceKind::ChooseBranch(vec![vec![eff1], vec![eff2]]),
                        )],
                        (),
                    ));
                }
                return Ok((vec![eff1], ()));
            }
            ts.restore(bpt_cp);
        }
        // `have the base power [and toughness] of <subj> become [equal to] (<P>/<T> | <val>) [dur]`
        {
            let bp_cp = ts.checkpoint();
            if ts.eat_any_phrase(&[
                &["the", "base", "power", "and", "toughness", "of"],
                &["the", "base", "power", "of"],
            ]) && let Ok(subj) = try_parse(ts, parse_subject_ref)
                && ts.eat_any_word(&["become", "becomes"])
            {
                let _ = ts.eat_phrase(&["equal", "to"]);
                let pt_vals = if let Some((p, t)) = ts.next_base_pt() {
                    Some((ValueExpr::Const(p), ValueExpr::Const(t)))
                } else if let Ok(p_val) = try_parse(ts, parse_value_expr) {
                    if matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Slash)) {
                        ts.next_tok();
                        try_parse(ts, parse_value_expr)
                            .ok()
                            .map(|t_val| (p_val, t_val))
                    } else {
                        Some((p_val.clone(), p_val))
                    }
                } else {
                    None
                };
                if let Some((p_val, t_val)) = pt_vals {
                    let _ = ts.eat_phrase(&["and", "toughness"]);
                    let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                    return Ok((vec![set_base_pt(subj, p_val, t_val, duration)], ()));
                }
            }
            ts.restore(bp_cp);
        }
        // `have <subj>'s base power [and toughness] become [equal to] (<other>'s power and toughness | <P>/<T> | <val>) [dur]`
        {
            let sp_cp = ts.checkpoint();
            if let Ok(subj) = try_parse(ts, parse_subject_ref)
                && ts.eat_word("'s")
                && ts.eat_any_phrase(&[
                    &["base", "power", "and", "toughness"],
                    &["base", "power"],
                    &["base", "toughness"],
                ])
                && ts.eat_any_word(&["become", "becomes"])
            {
                let _ = ts.eat_phrase(&["equal", "to"]);
                let other_cp = ts.checkpoint();
                if let Some(other) = try_parse_possessive_pt_owner(ts) {
                    let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                    return Ok((
                        vec![set_base_pt(
                            subj,
                            ValueExpr::ObjectStat {
                                subject: Box::new(other.clone()),
                                stat: crate::ast::StatKind::Power,
                            },
                            ValueExpr::ObjectStat {
                                subject: Box::new(other),
                                stat: crate::ast::StatKind::Toughness,
                            },
                            duration,
                        )],
                        (),
                    ));
                }
                ts.restore(other_cp);
                let pt_vals = if let Some((p, t)) = ts.next_base_pt() {
                    Some((ValueExpr::Const(p), ValueExpr::Const(t)))
                } else if let Ok(p_val) = try_parse(ts, parse_value_expr) {
                    if matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Slash)) {
                        ts.next_tok();
                        try_parse(ts, parse_value_expr)
                            .ok()
                            .map(|t_val| (p_val, t_val))
                    } else {
                        Some((p_val.clone(), p_val))
                    }
                } else {
                    None
                };
                if let Some((p_val, t_val)) = pt_vals {
                    let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                    return Ok((vec![set_base_pt(subj, p_val, t_val, duration)], ()));
                }
            }
            ts.restore(sp_cp);
        }
        // `have two target players exchange life totals`
        if ts.eat_phrase(&["two", "target", "players", "exchange", "life", "totals"]) {
            let set_to = |player, src| Effect::AdjustLife {
                player,
                amount: ValueExpr::PlayerStat {
                    player: src,
                    stat: crate::ast::PlayerStatKind::LifeTotal,
                },
                op: LifeOp::Set,
            };
            return Ok((
                vec![
                    set_to(PlayerRef::TargetPlayer, PlayerRef::ThatPlayer),
                    set_to(PlayerRef::ThatPlayer, PlayerRef::TargetPlayer),
                ],
                (),
            ));
        }
        // Compositional delegation: `have <player> <player_verb_frame>` OR `have <player_subj> <player_verb_frame>` OR `have <subj> <subject_verb_frame>`
        {
            let pv_cp = ts.checkpoint();
            if let Ok(sub_actor) = try_parse(ts, parse_player_ref)
                && let Ok((effs, ())) = try_parse(ts, |s| parse_player_verb_frame(s, sub_actor))
            {
                return Ok((effs, ()));
            }
            ts.restore(pv_cp);
        }
        {
            let ps_cp = ts.checkpoint();
            if let Ok(
                subj @ (SubjectRef::PlayerOtherThanController { .. }
                | SubjectRef::PlayerWhoControls { .. }
                | SubjectRef::PlayerWithCondition { .. }
                | SubjectRef::TargetPlayer { .. }),
            ) = try_parse(ts, parse_subject_ref)
                && let Ok((effs, ())) =
                    try_parse(ts, |s| parse_player_verb_frame(s, PlayerRef::ThatPlayer))
            {
                return Ok((
                    vec![Effect::ForEach {
                        over: ForEachDomain::PlayersMatching(Box::new(subj)),
                        body: effs,
                    }],
                    (),
                ));
            }
            ts.restore(ps_cp);
        }
        {
            let sv_cp = ts.checkpoint();
            if let Ok(effs) = try_parse(
                ts,
                crate::v2::clause::subject_verbs::parse_subject_verb_frame,
            ) {
                return Ok((effs, ()));
            }
            ts.restore(sv_cp);
        }
        let cp = ts.checkpoint();
        if let Ok(source) = try_parse(ts, parse_subject_ref) {
            if ts.eat_any_word(&["deal", "deals"]) {
                let dcp = ts.checkpoint();
                if ts.eat_phrase(&["that", "damage", "to"])
                    && let Ok(target) = try_parse(ts, parse_subject_ref)
                {
                    let is_instead = ts.eat_word("instead");
                    let dmg = Effect::DealDamage {
                        source,
                        target,
                        amount: ValueExpr::Var(crate::v2::ir::VarName::X),
                        divided_by: None,
                    };
                    return Ok((
                        vec![if is_instead {
                            Effect::ReplacePrevious(vec![dmg])
                        } else {
                            dmg
                        }],
                        (),
                    ));
                }
                ts.restore(dcp);
                if ts.eat_phrase(&["damage", "to"])
                    && let Ok(target) = try_parse(ts, parse_subject_ref)
                    && ts.eat_phrase(&["equal", "to"])
                    && let Ok(amount) = try_parse(ts, parse_value_expr)
                {
                    return Ok((
                        vec![Effect::DealDamage {
                            source,
                            target,
                            amount,
                            divided_by: None,
                        }],
                        (),
                    ));
                }
                ts.restore(dcp);
                if let Ok(amount) = try_parse(ts, parse_value_expr)
                    && ts.eat_phrase(&["damage", "to"])
                    && let Ok(target) = try_parse(ts, parse_subject_ref)
                {
                    return Ok((
                        vec![Effect::DealDamage {
                            source,
                            target,
                            amount,
                            divided_by: None,
                        }],
                        (),
                    ));
                }
                ts.restore(dcp);
            }
            if ts.eat_any_word(&["fight", "fights"])
                && let Ok(target) = try_parse(ts, parse_subject_ref)
            {
                return Ok((
                    vec![mutate_obj(
                        source,
                        ObjectMutation::Fight(Box::new(target)),
                        Duration::Instant,
                    )],
                    (),
                ));
            }
            if ts.eat_any_word(&["get", "gets"])
                && let Some((power, toughness)) = ts.next_pt_mod()
            {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                return Ok((
                    vec![mutate_obj(
                        source,
                        ObjectMutation::ModifyPT {
                            power,
                            toughness,
                            scale: None,
                        },
                        duration,
                    )],
                    (),
                ));
            }
            if ts.eat_any_phrase(&[
                &["become", "a", "copy", "of"],
                &["becomes", "a", "copy", "of"],
            ]) && let Ok(copy_src) = try_parse(ts, parse_subject_ref)
            {
                let exceptions = crate::v2::clause::tokens::parse_copy_exceptions(ts);
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
                return Ok((
                    vec![mutate_obj(
                        source,
                        ObjectMutation::BecomeCopy {
                            source: Box::new(copy_src),
                            exceptions,
                        },
                        duration,
                    )],
                    (),
                ));
            }
            if ts.eat_any_word(&["deal", "deals"]) {
                let amount = if ts.eat_phrase(&["damage", "equal", "to"]) {
                    Some(parse_value_expr(ts)?)
                } else if let Ok(amt) = try_parse(ts, parse_value_expr)
                    && ts.eat_word("damage")
                {
                    Some(amt)
                } else {
                    None
                };
                if let Some(amount) = amount
                    && ts.eat_word("to")
                    && let Ok(target) = try_parse(ts, parse_subject_ref)
                {
                    return Ok((
                        vec![Effect::DealDamage {
                            source,
                            target,
                            amount,
                            divided_by: None,
                        }],
                        (),
                    ));
                }
            }
        }
        ts.restore(cp);
    }

    // 3e. `roll a d20` / `roll a d6` / `roll a six-sided die` / `roll <K> d<N>`
    if ts.eat_any_word(&["roll", "rolls"]) {
        if let Some(res) = super::player_verbs_ext::try_parse_roll_ext(ts, actor) {
            return res;
        }
        let count = if ts.eat_any_word(&["a", "an"]) {
            1u8
        } else {
            ts.next_number(false)
                .and_then(|n| u8::try_from(n).ok())
                .unwrap_or(1)
        };
        let sides = if ts.eat_any_phrase(&[&["six-sided", "die"], &["six-sided", "dice"]]) {
            Some(6u8)
        } else if let Some(w) = ts.peek_word()
            && let Some(rest) = w.strip_prefix('d').or_else(|| w.strip_prefix('D'))
            && let Ok(s) = rest.parse::<u8>()
        {
            ts.next_word();
            Some(s)
        } else {
            None
        };
        if let Some(sides) = sides {
            return Ok((
                vec![mutate_player(
                    actor,
                    PlayerMutation::RollDie { sides, count },
                    Duration::Instant,
                )],
                (),
            ));
        }
        return Err(ts.err("expected die specification after `roll`"));
    }

    // 3f. `copy(ies) <subj> [twice | <N> times] [for each <expr>] [, except ...]`
    if ts.eat_any_word(&["copy", "copies"]) {
        // `copy the next loyalty ability <player> activate(s) this turn when <player> activate(s) it` (`Jaya's Phoenix`)
        {
            let lcp = ts.checkpoint();
            if ts.eat_phrase(&["the", "next", "loyalty", "ability"])
                && let Ok(activator) = try_parse(ts, parse_player_ref)
                && ts.eat_any_word(&["activate", "activates"])
                && let Some(dur) = parse_trailing_duration(ts)
                && ts.eat_word("when")
                && let Ok(when_player) = try_parse(ts, parse_player_ref)
                && when_player == activator
                && ts.eat_any_phrase(&[&["activate", "it"], &["activates", "it"]])
            {
                let dt = Effect::DelayedTrigger {
                    trigger: crate::v2::ir::DelayedTriggerKind::NextAction {
                        player: activator,
                        event: Box::new(crate::v2::ir::TriggerEvent::PlayerAction {
                            player: activator,
                            action: crate::v2::ir::PlayerTriggerKind::LoyaltyAbilityActivated,
                        }),
                    },
                    body: vec![Effect::CopyObject {
                        actor,
                        subject: SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::ThatObject),
                        count: ValueExpr::Const(1),
                        modifiers: EntryModifiers::default(),
                        exceptions: Vec::new(),
                    }],
                };
                let eff = if dur == Duration::Permanent {
                    dt
                } else {
                    Effect::ScopedDuration {
                        duration: dur,
                        body: vec![dt],
                    }
                };
                return Ok((vec![eff], ()));
            }
            ts.restore(lcp);
        }
        // `copy the next <flt> [you cast] this turn when you cast it`
        {
            let ncp = ts.checkpoint();
            if ts.eat_phrase(&["the", "next"])
                && let Ok(flt) = try_parse(ts, parse_object_filter)
                && ts.eat_any_phrase(&[
                    &["you", "cast", "this", "turn", "when", "you", "cast", "it"],
                    &["this", "turn", "when", "you", "cast", "it"],
                ])
            {
                return Ok((
                    vec![Effect::DelayedTrigger {
                        trigger: crate::v2::ir::DelayedTriggerKind::Event(
                            crate::v2::ir::TriggerSpec {
                                events: vec![crate::v2::ir::TriggerEvent::SpellCast {
                                    caster: actor,
                                    spell: Some(flt),
                                    from_outside_hand: false,
                                }],
                                intervening_if: None,
                                trigger_time_cond: None,
                            },
                        ),
                        body: vec![Effect::CopyObject {
                            actor,
                            subject: SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::ThatSpell),
                            count: ValueExpr::Const(1),
                            modifiers: EntryModifiers::default(),
                            exceptions: Vec::new(),
                        }],
                    }],
                    (),
                ));
            }
            ts.restore(ncp);
        }
        let each_of_those = {
            let ecp = ts.checkpoint();
            if ts.eat_phrase(&["each", "of", "those"])
                && let Ok(flt) = try_parse(ts, parse_object_filter)
            {
                Some(flt)
            } else {
                ts.restore(ecp);
                None
            }
        };
        let subject = if ts.eat_phrase(&["that", "spell", "or", "ability"]) {
            SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::ThatObject)
        } else if each_of_those.is_some()
            || ts.eat_phrase(&["the", "spell", "countered", "this", "way"])
        {
            SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::ThatSpell)
        } else {
            parse_subject_ref(ts)?
        };
        if each_of_those.is_none()
            && let Some((filter, include_players)) =
                super::player_verbs_ext::try_eat_copy_for_each_other_filter(ts)
        {
            return Ok((
                vec![Effect::CopyForEachOther {
                    subject,
                    filter,
                    include_players,
                }],
                (),
            ));
        }
        let count = if ts.eat_word("twice") {
            ValueExpr::Const(2)
        } else if ts.eat_phrase(&["an", "additional", "time"]) {
            ValueExpr::Const(1)
        } else if ts.eat_phrase(&["once", "plus", "an", "additional", "time"])
            && let Some(fe) = opt(ts, parse_for_each_expr)
        {
            ValueExpr::Add(Box::new(ValueExpr::Const(1)), Box::new(fe))
        } else {
            let ncp = ts.checkpoint();
            let v_opt = if let Some(n) = ts.next_number(false) {
                Some(ValueExpr::Const(n))
            } else if ts.eat_word("x") {
                Some(ValueExpr::Var(crate::v2::ir::VarName::X))
            } else {
                None
            };
            if let Some(v) = v_opt
                && ts.eat_word("times")
            {
                v
            } else {
                ts.restore(ncp);
                opt(ts, parse_for_each_expr).unwrap_or(ValueExpr::Const(1))
            }
        };
        let exceptions = crate::v2::clause::tokens::parse_copy_exceptions(ts);
        let copy_eff = Effect::CopyObject {
            actor,
            subject,
            count,
            modifiers: EntryModifiers::default(),
            exceptions,
        };
        let mut out = if let Some(mut flt) = each_of_those {
            let pred = if flt.any_spell {
                crate::v2::ir::FilterPredicate::AffectedByPriorAction(
                    crate::v2::ir::PriorActionKind::CastThisWay,
                )
            } else {
                crate::v2::ir::FilterPredicate::AmongPriorCards
            };
            flt.predicates.push(pred);
            vec![Effect::ForEach {
                over: ForEachDomain::Object(Box::new(flt)),
                body: vec![copy_eff],
            }]
        } else {
            vec![copy_eff]
        };
        // Optional trailing `[,] and [you] may choose new targets for the copy/copies`
        {
            let rcp = ts.checkpoint();
            let _ = ts.eat_comma();
            if ts.eat_word("and") {
                let _ = ts.eat_word("you");
                let copy_anaph = if ts.eat_any_phrase(&[
                    &["may", "choose", "new", "targets", "for", "the", "copy"],
                    &["may", "choose", "a", "new", "target", "for", "the", "copy"],
                ]) {
                    Some(crate::v2::ir::AnaphoraRef::TheCopy)
                } else if ts
                    .eat_phrase(&["may", "choose", "new", "targets", "for", "the", "copies"])
                {
                    Some(crate::v2::ir::AnaphoraRef::TheCopies)
                } else {
                    None
                };
                if let Some(anaph) = copy_anaph {
                    let _ = ts.eat_any_phrase(&[&["they", "control"], &["you", "control"]]);
                    out.push(Effect::Optional {
                        actor,
                        body: vec![mutate_player(
                            actor,
                            PlayerMutation::Retarget {
                                subject: Box::new(SubjectRef::Anaphora(anaph)),
                                new_target: None,
                            },
                            Duration::Instant,
                        )],
                    });
                } else {
                    ts.restore(rcp);
                }
            } else {
                ts.restore(rcp);
            }
        }
        return Ok((out, ()));
    }

    // 3f3. `change the text of <subj> by replacing all instances of ...`
    if ts.eat_any_phrase(&[
        &["change", "the", "text", "of"],
        &["changes", "the", "text", "of"],
    ]) {
        let subject = parse_subject_ref(ts)?;
        if ts.eat_phrase(&["by", "replacing", "all", "instances", "of"]) {
            let mut kinds = Vec::new();
            if ts.eat_phrase(&["one", "color", "word", "with", "another"]) {
                kinds.push(CharacteristicKind::ColorWord);
                if ts.eat_phrase(&["or", "one", "basic", "land", "type", "with", "another"]) {
                    kinds.push(CharacteristicKind::BasicLandType);
                }
            } else if ts.eat_phrase(&["one", "basic", "land", "type", "with", "another"]) {
                kinds.push(CharacteristicKind::BasicLandType);
            } else if ts.eat_phrase(&["one", "creature", "type", "with"]) {
                if ts.eat_word("another") {
                    kinds.push(CharacteristicKind::CreatureType);
                } else if let Some(w) = ts.peek_word()
                    && ts.vocab.lookup_subtype(&w.to_ascii_lowercase()).is_some()
                {
                    ts.next_word();
                    kinds.push(CharacteristicKind::CreatureType);
                } else {
                    return Err(ts.err("expected creature type replacement target"));
                }
            } else {
                return Err(ts.err("expected text-change characteristic kind"));
            }
            let _ = ts.eat_phrase(&["of", "your", "choice"]);
            let duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
            if kinds.len() == 2 {
                let branches = kinds
                    .into_iter()
                    .map(|k| {
                        vec![mutate_obj(
                            subject.clone(),
                            ObjectMutation::ChangeText(k),
                            duration.clone(),
                        )]
                    })
                    .collect();
                return Ok((
                    vec![prompt_choice(actor, ChoiceKind::ChooseBranch(branches))],
                    (),
                ));
            }
            let kind = if kinds[0] == CharacteristicKind::ColorWord {
                CharacteristicKind::Color
            } else {
                kinds[0]
            };
            return Ok((
                vec![mutate_obj(
                    subject,
                    ObjectMutation::ChangeText(kind),
                    duration,
                )],
                (),
            ));
        }
    }

    // 3f2. `change(s) [the | a | any | that spell's | its] target(s) [of <subj>] [to <new_tgt>] [if able]`
    if ts.eat_any_phrase(&[
        &["change", "that", "spell's", "target"],
        &["changes", "that", "spell's", "target"],
        &["change", "that", "spell's", "targets"],
        &["change", "its", "target"],
        &["change", "its", "targets"],
    ]) {
        let new_target = if ts.eat_word("to") {
            Some(Box::new(parse_subject_ref(ts)?))
        } else {
            None
        };
        let _ = ts.eat_phrase(&["if", "able"]);
        return Ok((
            vec![mutate_player(
                actor,
                PlayerMutation::Retarget {
                    subject: Box::new(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::ThatSpell)),
                    new_target,
                },
                Duration::Instant,
            )],
            (),
        ));
    }
    if ts.eat_any_phrase(&[
        &["change", "the", "target", "to"],
        &["changes", "the", "target", "to"],
    ]) {
        let new_target = parse_subject_ref(ts)?;
        let _ = ts.eat_phrase(&["if", "able"]);
        return Ok((
            vec![mutate_player(
                actor,
                PlayerMutation::Retarget {
                    subject: Box::new(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::ThatSpell)),
                    new_target: Some(Box::new(new_target)),
                },
                Duration::Instant,
            )],
            (),
        ));
    }
    if ts.eat_any_phrase(&[
        &["change", "the", "target", "of"],
        &["changes", "the", "target", "of"],
        &["change", "the", "targets", "of"],
        &["change", "a", "target", "of"],
        &["change", "any", "targets", "of"],
    ]) {
        let subject = parse_subject_ref(ts)?;
        let new_target = if ts.eat_word("to") {
            Some(Box::new(parse_subject_ref(ts)?))
        } else {
            None
        };
        return Ok((
            vec![mutate_player(
                actor,
                PlayerMutation::Retarget {
                    subject: Box::new(subject),
                    new_target,
                },
                Duration::Instant,
            )],
            (),
        ));
    }

    // 3g. `flip(s) a coin / <val> coins ...`
    if let Some(res) = super::player_verbs_ext::try_parse_flip_ext(ts, actor) {
        return res;
    }

    // 3h. `become(s) the monarch` / `take(s) an extra turn [after this one]`
    if ts.eat_any_word(&["become", "becomes"]) && ts.eat_phrase(&["the", "monarch"]) {
        return Ok((
            vec![player_action(
                actor,
                PlayerActionKind::BecomeMonarch,
                Duration::Instant,
            )],
            (),
        ));
    }
    if ts.eat_any_word(&["take", "takes"]) {
        if ts.eat_phrase(&["an", "extra", "turn"]) {
            let _ = ts.eat_phrase(&["after", "this", "one"]);
            let extra = player_action(actor, PlayerActionKind::ExtraTurn, Duration::Instant);
            if let Some(fe) = opt(ts, parse_for_each_expr) {
                return Ok((
                    vec![Effect::ForEach {
                        over: ForEachDomain::Count(fe),
                        body: vec![extra],
                    }],
                    (),
                ));
            }
            return Ok((vec![extra], ()));
        }
        let xcp = ts.checkpoint();
        if let Ok(cnt) = try_parse(ts, parse_value_expr)
            && ts.eat_phrase(&["extra", "turns"])
        {
            let _ = ts.eat_phrase(&["after", "this", "one"]);
            return Ok((
                vec![Effect::ForEach {
                    over: ForEachDomain::Count(cnt),
                    body: vec![player_action(
                        actor,
                        PlayerActionKind::ExtraTurn,
                        Duration::Instant,
                    )],
                }],
                (),
            ));
        }
        ts.restore(xcp);
    }

    // 3i. `double(s) the number of [<kind>] counters on <subj>` OR `double(s) <subj>'s power [and toughness] [<val> times] [until end of turn]`
    if ts.eat_any_word(&["double", "doubles"]) {
        if ts.eat_phrase(&["the", "number", "of"]) {
            let kind = if ts.eat_any_word(&["counters", "counter"]) {
                None
            } else {
                let ck = parse_counter_kind(ts)?;
                if !ts.eat_any_word(&["counters", "counter"]) {
                    return Err(ts.err("expected `counters` in double counters"));
                }
                Some(ck)
            };
            if !ts.eat_word("on") {
                return Err(ts.err("expected `on` in double counters"));
            }
            let subject = parse_subject_ref(ts)?;
            return Ok((
                vec![mutate_obj(
                    subject,
                    ObjectMutation::DoubleCounters { kind },
                    Duration::Instant,
                )],
                (),
            ));
        }
        let dcp = ts.checkpoint();
        let subj = if ts.eat_phrase(&["target", "creature's"]) {
            Some(SubjectRef::TargetObject {
                filter: Box::new(ObjectFilter {
                    any_types: crate::ast::CardTypeMask::CREATURE,
                    ..Default::default()
                }),
                count: crate::v2::ir::TargetCount::Exact(1),
                another: false,
            })
        } else if ts.eat_phrase(&["that", "creature's"]) {
            Some(SubjectRef::Anaphora(
                crate::v2::ir::AnaphoraRef::ThatCreature,
            ))
        } else if ts.eat_phrase(&["equipped", "creature's"]) {
            Some(SubjectRef::Anaphora(
                crate::v2::ir::AnaphoraRef::EquippedCreature,
            ))
        } else if ts.eat_phrase(&["enchanted", "creature's"]) {
            Some(SubjectRef::Anaphora(
                crate::v2::ir::AnaphoraRef::EnchantedCreature,
            ))
        } else if ts.eat_word("its") {
            Some(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It))
        } else if ts.eat_tilde() && ts.eat_word("'s") {
            Some(SubjectRef::SelfObject)
        } else {
            None
        };
        if let Some(subject) = subj {
            let both = ts.eat_phrase(&["power", "and", "toughness"]);
            let only_p = !both && ts.eat_word("power");
            let only_t = !both && !only_p && ts.eat_word("toughness");
            if both || only_p || only_t {
                let times = {
                    let tcp = ts.checkpoint();
                    if let Ok(v) = try_parse(ts, parse_value_expr)
                        && ts.eat_any_word(&["times", "time"])
                    {
                        Some(v)
                    } else {
                        ts.restore(tcp);
                        None
                    }
                };
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                let mut eff = mutate_obj(
                    subject.clone(),
                    ObjectMutation::ModifyPT {
                        power: if both || only_p {
                            crate::v2::ir::PtDelta::PlusX
                        } else {
                            crate::v2::ir::PtDelta::Fixed(0)
                        },
                        toughness: if both || only_t {
                            crate::v2::ir::PtDelta::PlusX
                        } else {
                            crate::v2::ir::PtDelta::Fixed(0)
                        },
                        scale: Some(Box::new(ValueExpr::ObjectStat {
                            subject: Box::new(subject),
                            stat: if only_t {
                                crate::ast::StatKind::Toughness
                            } else {
                                crate::ast::StatKind::Power
                            },
                        })),
                    },
                    duration,
                );
                if let Some(t) = times {
                    eff = Effect::ForEach {
                        over: ForEachDomain::Count(t),
                        body: vec![eff],
                    };
                }
                return Ok((vec![eff], ()));
            }
        }
        ts.restore(dcp);
        return Err(ts.err("expected counters or power/toughness after `double`"));
    }

    // 3i1. `multiply(ies) <subj>'s power [and toughness] by [-]<N> [until end of turn]`
    {
        let mcp = ts.checkpoint();
        if ts.eat_any_word(&["multiply", "multiplies"]) {
            let subj = if ts.eat_phrase(&["target", "creature's"]) {
                Some(SubjectRef::TargetObject {
                    filter: Box::new(ObjectFilter {
                        any_types: crate::ast::CardTypeMask::CREATURE,
                        ..Default::default()
                    }),
                    count: crate::v2::ir::TargetCount::Exact(1),
                    another: false,
                })
            } else if ts.eat_phrase(&["that", "creature's"]) {
                Some(SubjectRef::Anaphora(
                    crate::v2::ir::AnaphoraRef::ThatCreature,
                ))
            } else if ts.eat_phrase(&["equipped", "creature's"]) {
                Some(SubjectRef::Anaphora(
                    crate::v2::ir::AnaphoraRef::EquippedCreature,
                ))
            } else if ts.eat_phrase(&["enchanted", "creature's"]) {
                Some(SubjectRef::Anaphora(
                    crate::v2::ir::AnaphoraRef::EnchantedCreature,
                ))
            } else if ts.eat_word("its") {
                Some(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It))
            } else if ts.eat_tilde() && ts.eat_word("'s") {
                Some(SubjectRef::SelfObject)
            } else {
                None
            };
            if let Some(subject) = subj {
                let both = ts.eat_phrase(&["power", "and", "toughness"]);
                let only_p = !both && ts.eat_word("power");
                let only_t = !both && !only_p && ts.eat_word("toughness");
                if (both || only_p || only_t) && ts.eat_word("by") {
                    let neg = if matches!(
                        ts.peek().map(|t| &t.kind),
                        Some(crate::v2::lexer::TokenKind::Minus)
                    ) {
                        ts.pos += 1;
                        true
                    } else {
                        false
                    };
                    if let Some(mag) = ts.next_number(false) {
                        let signed = if neg { -mag } else { mag };
                        if let Ok(factor) = i8::try_from(signed) {
                            let duration =
                                parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
                            return Ok((
                                vec![mutate_obj(
                                    subject,
                                    ObjectMutation::ScaleStat {
                                        power: both || only_p,
                                        toughness: both || only_t,
                                        factor,
                                    },
                                    duration,
                                )],
                                (),
                            ));
                        }
                    }
                }
            }
            ts.restore(mcp);
        }
    }

    // 3i2. `triple(s) <subj>'s power [and toughness]` / `triple(s) the power [and toughness] of <subj>` (`Tifa's Limit Break`)
    {
        let tcp = ts.checkpoint();
        if ts.eat_any_word(&["triple", "triples"]) {
            let of_spec = if ts.eat_phrase(&["the", "power", "and", "toughness", "of"]) {
                Some((true, true))
            } else if ts.eat_phrase(&["the", "power", "of"]) {
                Some((true, false))
            } else if ts.eat_phrase(&["the", "toughness", "of"]) {
                Some((false, true))
            } else {
                None
            };
            if let Some((power, toughness)) = of_spec
                && let Ok(subject) = try_parse(ts, parse_subject_ref)
            {
                let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                return Ok((
                    vec![mutate_obj(
                        subject,
                        ObjectMutation::TripleStat { power, toughness },
                        duration,
                    )],
                    (),
                ));
            }
            if let Some(subject) = try_parse_possessive_subject(ts) {
                let both = ts.eat_phrase(&["power", "and", "toughness"]);
                let only_p = !both && ts.eat_word("power");
                let only_t = !both && !only_p && ts.eat_word("toughness");
                if both || only_p || only_t {
                    let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                    return Ok((
                        vec![mutate_obj(
                            subject,
                            ObjectMutation::TripleStat {
                                power: both || only_p,
                                toughness: both || only_t,
                            },
                            duration,
                        )],
                        (),
                    ));
                }
            }
        }
        ts.restore(tcp);
    }

    // 3j. `exchange ...` (control, life totals, life total with stat, zones)
    if ts.eat_any_word(&["exchange", "exchanges"]) {
        // `exchange ownership of <subj1> and <subj2>` (CR 407)
        {
            let ow_cp = ts.checkpoint();
            if ts.eat_phrase(&["ownership", "of"])
                && let Ok(first) = try_parse(ts, parse_subject_ref)
            {
                match first {
                    SubjectRef::Compound(mut parts) if parts.len() == 2 => {
                        if let (Some(second), Some(first)) = (parts.pop(), parts.pop()) {
                            return Ok((
                                vec![Effect::ExchangeOwnership {
                                    first: Box::new(first),
                                    second: Box::new(second),
                                }],
                                (),
                            ));
                        }
                    }
                    other => {
                        if ts.eat_word("and")
                            && let Ok(second) = try_parse(ts, parse_subject_ref)
                        {
                            return Ok((
                                vec![Effect::ExchangeOwnership {
                                    first: Box::new(other),
                                    second: Box::new(second),
                                }],
                                (),
                            ));
                        }
                    }
                }
            }
            ts.restore(ow_cp);
        }
        // `exchange control of <subj1> [and <subj2>] [the same way]`
        if ts.eat_phrase(&["control", "of"])
            && let Ok(first) = try_parse(ts, parse_subject_ref)
        {
            let acp = ts.checkpoint();
            let subject = if ts.eat_word("and")
                && let Ok(second) = try_parse(ts, parse_subject_ref)
            {
                SubjectRef::Compound(vec![first, second])
            } else {
                ts.restore(acp);
                first
            };
            if ts.eat_phrase(&["the", "same", "way"]) {
                return Ok((
                    vec![mutate_player(
                        actor,
                        PlayerMutation::RepeatProcessSameWay {
                            actions: vec![same_way_kind_from_subject(&subject)],
                        },
                        Duration::Instant,
                    )],
                    (),
                ));
            }
            return Ok((vec![Effect::ExchangeControl { subject }], ()));
        }
        // `exchange life totals [with <player>]`
        if ts.eat_phrase(&["life", "totals"]) {
            let other = if ts.eat_word("with") {
                parse_player_ref(ts)?
            } else {
                PlayerRef::TargetPlayer
            };
            return Ok((
                vec![Effect::ExchangeLifeTotals {
                    player_a: actor,
                    player_b: other,
                }],
                (),
            ));
        }
        // `exchange <player>'s life total with <subj>'s power/toughness`
        {
            let lcp = ts.checkpoint();
            const LIFE_TOTAL_OWNER: &[(&[&str], PlayerRef)] = &[
                (&["your", "life", "total"], PlayerRef::You),
                (
                    &["target", "opponent's", "life", "total"],
                    PlayerRef::TargetOpponent,
                ),
                (
                    &["target", "player's", "life", "total"],
                    PlayerRef::TargetPlayer,
                ),
                (&["their", "life", "total"], PlayerRef::ThatPlayer),
                (
                    &["that", "player's", "life", "total"],
                    PlayerRef::ThatPlayer,
                ),
            ];
            let life_p = LIFE_TOTAL_OWNER
                .iter()
                .find_map(|&(p, who)| ts.eat_phrase(p).then_some(who));
            if let Some(lp) = life_p
                && ts.eat_word("with")
                && let Ok(subj) = try_parse(ts, parse_subject_ref)
                && ts.eat_word("'s")
            {
                let stat_opt = if ts.eat_word("toughness") {
                    Some(crate::ast::StatKind::Toughness)
                } else if ts.eat_word("power") {
                    Some(crate::ast::StatKind::Power)
                } else {
                    None
                };
                if let Some(stat) = stat_opt {
                    let stat_val = ValueExpr::ObjectStat {
                        subject: Box::new(subj.clone()),
                        stat,
                    };
                    let life_val = ValueExpr::PlayerStat {
                        player: lp,
                        stat: crate::ast::PlayerStatKind::LifeTotal,
                    };
                    let (p_expr, t_expr) = if stat == crate::ast::StatKind::Toughness {
                        (
                            ValueExpr::ObjectStat {
                                subject: Box::new(subj.clone()),
                                stat: crate::ast::StatKind::Power,
                            },
                            life_val,
                        )
                    } else {
                        (
                            life_val,
                            ValueExpr::ObjectStat {
                                subject: Box::new(subj.clone()),
                                stat: crate::ast::StatKind::Toughness,
                            },
                        )
                    };
                    return Ok((
                        vec![
                            Effect::AdjustLife {
                                player: lp,
                                amount: stat_val,
                                op: LifeOp::Set,
                            },
                            mutate_obj(
                                subj,
                                ObjectMutation::SetDynamicBasePT {
                                    power: p_expr,
                                    toughness: t_expr,
                                    add_types: crate::ast::CardTypeMask::EMPTY,
                                    keep_existing_types: true,
                                },
                                Duration::Permanent,
                            ),
                        ],
                        (),
                    ));
                }
            }
            ts.restore(lcp);
        }
        // `exchange your/their <zone1> and <zone2>`
        {
            let zcp = ts.checkpoint();
            if let Ok(z1) = try_parse(ts, parse_zone_ref)
                && ts.eat_word("and")
            {
                let z2_opt = if let Ok(z2) = try_parse(ts, parse_zone_ref) {
                    Some(z2)
                } else {
                    [
                        ("library", ZoneKind::Library),
                        ("graveyard", ZoneKind::Graveyard),
                        ("hand", ZoneKind::Hand),
                    ]
                    .into_iter()
                    .find_map(|(w, zone)| {
                        ts.eat_word(w).then_some(ZoneRef {
                            zone,
                            owner: z1.owner,
                        })
                    })
                };
                if let Some(z2) = z2_opt {
                    let swap = |from_z: ZoneRef, to_z: ZoneRef| {
                        simple_zone_op(
                            actor,
                            ZoneOpKind::Move,
                            all_zone_cards_subject(from_z),
                            vec![from_z],
                            Some(simple_zone_dest(to_z.zone, to_z.owner)),
                        )
                    };
                    return Ok((vec![swap(z1, z2), swap(z2, z1)], ()));
                }
            }
            ts.restore(zcp);
        }
        // `exchange the text boxes of <subj1> [and <subj2>]`
        {
            let tb_cp = ts.checkpoint();
            if ts.eat_phrase(&["the", "text", "boxes", "of"])
                && let Ok(subject1) = try_parse(ts, parse_subject_ref)
            {
                let acp = ts.checkpoint();
                let subject2 = if ts.eat_word("and")
                    && let Ok(s2) = try_parse(ts, parse_subject_ref)
                {
                    Some(s2)
                } else {
                    ts.restore(acp);
                    None
                };
                let is_pair_subject = matches!(
                    &subject1,
                    SubjectRef::TargetObject {
                        count: crate::v2::ir::TargetCount::Exact(2),
                        ..
                    } | SubjectRef::Counted {
                        count: crate::v2::ir::CountSpec {
                            count: ValueExpr::Const(2),
                            ..
                        },
                        ..
                    } | SubjectRef::Anaphora(
                        crate::v2::ir::AnaphoraRef::ThoseCreatures
                            | crate::v2::ir::AnaphoraRef::ThosePermanents
                            | crate::v2::ir::AnaphoraRef::Them
                    )
                );
                if subject2.is_some() || is_pair_subject {
                    return Ok((vec![Effect::ExchangeTextBox { subject1, subject2 }], ()));
                }
            }
            ts.restore(tb_cp);
        }
        // `exchange <subj1>'s (power|toughness|text box) and ...`
        {
            let ex_cp = ts.checkpoint();
            if let Some(subject1) = try_parse_possessive_subject(ts) {
                if ts.eat_phrase(&["text", "box"]) && ts.eat_word("and") {
                    let s2_opt = if ts.eat_phrase(&["the", "text", "box", "of"]) {
                        try_parse(ts, parse_subject_ref).ok()
                    } else if let Some(s2) = try_parse_possessive_subject(ts) {
                        let _ = ts.eat_phrase(&["text", "box"]);
                        Some(s2)
                    } else {
                        None
                    };
                    if let Some(subject2) = s2_opt {
                        return Ok((
                            vec![Effect::ExchangeTextBox {
                                subject1,
                                subject2: Some(subject2),
                            }],
                            (),
                        ));
                    }
                } else {
                    let stat1_opt = if ts.eat_word("power") {
                        Some(crate::ast::StatKind::Power)
                    } else if ts.eat_word("toughness") {
                        Some(crate::ast::StatKind::Toughness)
                    } else {
                        None
                    };
                    if let Some(stat1) = stat1_opt
                        && ts.eat_word("and")
                    {
                        let s2_stat2_opt = if ts.eat_phrase(&["the", "power", "of"]) {
                            try_parse(ts, parse_subject_ref)
                                .ok()
                                .map(|s2| (s2, crate::ast::StatKind::Power))
                        } else if ts.eat_phrase(&["the", "toughness", "of"]) {
                            try_parse(ts, parse_subject_ref)
                                .ok()
                                .map(|s2| (s2, crate::ast::StatKind::Toughness))
                        } else if let Some(s2) = try_parse_possessive_subject(ts) {
                            if ts.eat_word("power") {
                                Some((s2, crate::ast::StatKind::Power))
                            } else if ts.eat_word("toughness") {
                                Some((s2, crate::ast::StatKind::Toughness))
                            } else {
                                None
                            }
                        } else {
                            None
                        };
                        if let Some((subject2, stat2)) = s2_stat2_opt {
                            let duration =
                                parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
                            return Ok((
                                vec![Effect::ExchangeStat {
                                    subject1,
                                    stat1,
                                    subject2,
                                    stat2,
                                    duration,
                                }],
                                (),
                            ));
                        }
                    }
                }
            }
            ts.restore(ex_cp);
        }
        // `exchange <subj1> with <subj2>` (`Darkpact`: `Exchange that card with the top card of your library.`)
        {
            let ex_cp = ts.checkpoint();
            if let Ok(first) = try_parse(ts, parse_subject_ref)
                && ts.eat_word("with")
                && let Ok(second) = try_parse(ts, parse_subject_ref)
            {
                return Ok((
                    vec![Effect::ExchangeZones {
                        first: Box::new(first),
                        second: Box::new(second),
                    }],
                    (),
                ));
            }
            ts.restore(ex_cp);
        }
        return Err(ts.err("expected target after `exchange`"));
    }

    // 3j2. CR 407: `<player> own(s) <subj>` (`Darkpact`, `Bronze Tablet`)
    {
        let ocp = ts.checkpoint();
        if ts.eat_any_word(&["own", "owns"])
            && let Ok(subject) = try_parse(ts, parse_subject_ref)
        {
            return Ok((
                vec![Effect::ChangeOwnership {
                    new_owner: actor,
                    subject: Box::new(subject),
                }],
                (),
            ));
        }
        ts.restore(ocp);
    }

    // 3j3. Conjure: `conjure(s) <count> card(s) named <Name...> [at random] (into <zone> | onto the battlefield [attached to <subj>]) [and reveal (it|them)]`
    {
        let ccp = ts.checkpoint();
        if ts.eat_any_word(&["conjure", "conjures"]) {
            let count = if ts.eat_any_word(&["a", "an"]) {
                Some(ValueExpr::Const(1))
            } else {
                try_parse(ts, parse_value_expr).ok()
            };
            if let Some(count) = count
                && ts.eat_any_word(&["card", "cards"])
                && ts.eat_word("named")
                && let Some(first_tok) = ts.peek()
            {
                let name_start = first_tok.span.start;
                let mut name_end = name_start;
                let mut hit_boundary = false;
                while !ts.is_eof() {
                    if ts.peek_phrase(&["at", "random"])
                        || ts
                            .peek_word()
                            .is_some_and(|w| w.eq_ignore_ascii_case("into"))
                        || ts.peek_phrase(&["onto", "the", "battlefield"])
                    {
                        hit_boundary = true;
                        break;
                    }
                    if let Some(tok) = ts.next_tok() {
                        name_end = tok.span.end;
                    }
                }
                let raw_names = ts.source.get(name_start..name_end).unwrap_or("").trim();
                let random = ts.eat_phrase(&["at", "random"]);
                let dest_and_attach = if ts.eat_word("into") {
                    try_parse(ts, parse_zone_ref)
                        .ok()
                        .map(|z| (simple_zone_dest(z.zone, z.owner), None))
                } else if ts.eat_phrase(&["onto", "the", "battlefield"]) {
                    if ts.eat_phrase(&["attached", "to"]) {
                        try_parse(ts, parse_subject_ref).ok().map(|s| {
                            (
                                simple_zone_dest(ZoneKind::Battlefield, ZoneOwner::Default),
                                Some(Box::new(s)),
                            )
                        })
                    } else {
                        Some((
                            simple_zone_dest(ZoneKind::Battlefield, ZoneOwner::Default),
                            None,
                        ))
                    }
                } else {
                    None
                };
                if hit_boundary
                    && !raw_names.is_empty()
                    && let Some((destination, attached_to)) = dest_and_attach
                {
                    let reveal =
                        ts.eat_any_phrase(&[&["and", "reveal", "it"], &["and", "reveal", "them"]]);
                    let card_names: Vec<String> = if random {
                        raw_names
                            .split(", or ")
                            .flat_map(|part| part.split(", "))
                            .map(|s| s.trim().trim_start_matches("or ").trim().to_string())
                            .filter(|s| !s.is_empty())
                            .collect()
                    } else {
                        vec![raw_names.to_string()]
                    };
                    if !card_names.is_empty() {
                        return Ok((
                            vec![Effect::Conjure {
                                actor,
                                count,
                                card_names,
                                random,
                                destination,
                                attached_to,
                                reveal,
                            }],
                            (),
                        ));
                    }
                }
            }
        }
        ts.restore(ccp);
    }

    // 3j4. Unstable Contraptions: `assemble(s) (a | <val> | a number of) Contraption(s) [equal to <val>]`
    {
        let acp = ts.checkpoint();
        if ts.eat_any_word(&["assemble", "assembles"]) {
            let count = if ts.eat_phrase(&["a", "number", "of", "contraptions", "equal", "to"])
                || ts.eat_phrase(&["a", "number", "of", "contraption", "equal", "to"])
            {
                try_parse(ts, parse_value_expr).ok()
            } else if ts.eat_phrase(&["a", "contraption"]) {
                Some(ValueExpr::Const(1))
            } else if let Ok(v) = try_parse(ts, parse_value_expr)
                && ts.eat_any_word(&["contraption", "contraptions"])
            {
                Some(v)
            } else {
                None
            };
            if let Some(count) = count {
                return Ok((
                    vec![mutate_player(
                        actor,
                        PlayerMutation::AssembleContraptions { count },
                        Duration::Instant,
                    )],
                    (),
                ));
            }
        }
        ts.restore(acp);
    }

    // 3j5. Unstable Contraptions: `reassemble(s) <subj>`
    {
        let rcp = ts.checkpoint();
        if ts.eat_any_word(&["reassemble", "reassembles"])
            && let Ok(target) = try_parse(ts, parse_subject_ref)
        {
            return Ok((
                vec![mutate_obj(
                    target,
                    ObjectMutation::ReassembleContraption { assembler: None },
                    Duration::Instant,
                )],
                (),
            ));
        }
        ts.restore(rcp);
    }

    // 3k. `control(s) <player> (during <turn|combat> | until ~ finishes resolving | while <subj> is resolving)`
    {
        let ccp = ts.checkpoint();
        if ts.eat_any_word(&["control", "controls"]) {
            let target_opt = if ts.eat_phrase(&["the", "player"]) {
                Some(PlayerRef::ThatPlayer)
            } else {
                try_parse(ts, parse_player_ref).ok()
            };
            if let Some(target_p) = target_opt {
                if ts.eat_word("during") {
                    let combat_owner = if ts.eat_phrase(&["their", "next", "combat", "phase"]) {
                        Some(target_p)
                    } else if ts.eat_phrase(&["that", "player's", "next", "combat", "phase"]) {
                        Some(PlayerRef::ThatPlayer)
                    } else if ts.eat_phrase(&["your", "next", "combat", "phase"]) {
                        Some(PlayerRef::You)
                    } else {
                        None
                    };
                    if let Some(owner) = combat_owner {
                        return Ok((
                            vec![mutate_player(
                                actor,
                                PlayerMutation::ControlPlayerDuring {
                                    target: target_p,
                                    duration: Duration::DuringNextCombatOf(owner),
                                },
                                Duration::Instant,
                            )],
                            (),
                        ));
                    }
                    if let Some(turn_owner) =
                        super::eat_possessive_next_turn_owner(ts).or_else(|| {
                            if ts.eat_phrase(&["the", "second", "player's", "next", "turn"]) {
                                Some(PlayerRef::SecondPlayer)
                            } else if ts.eat_phrase(&["the", "first", "player's", "next", "turn"]) {
                                Some(PlayerRef::FirstPlayer)
                            } else {
                                None
                            }
                        })
                    {
                        return Ok((
                            vec![Effect::ControlPlayerNextTurn {
                                controller: actor,
                                target: target_p,
                                turn_owner,
                            }],
                            (),
                        ));
                    }
                } else if ts.eat_word("until")
                    && ts.eat_tilde()
                    && ts.eat_phrase(&["finishes", "resolving"])
                {
                    return Ok((
                        vec![mutate_player(
                            actor,
                            PlayerMutation::ControlPlayerDuring {
                                target: target_p,
                                duration: Duration::UntilSourceFinishesResolving,
                            },
                            Duration::Instant,
                        )],
                        (),
                    ));
                } else if ts.eat_word("while")
                    && let Ok(spell) = try_parse(ts, parse_subject_ref)
                    && ts.eat_phrase(&["is", "resolving"])
                {
                    return Ok((
                        vec![mutate_player(
                            actor,
                            PlayerMutation::ControlPlayerDuring {
                                target: target_p,
                                duration: Duration::WhileSpellIsResolving(Box::new(spell)),
                            },
                            Duration::Instant,
                        )],
                        (),
                    ));
                }
            }
        }
        ts.restore(ccp);
    }

    // 4. `pay(s) <cost>`
    if ts.eat_any_word(&["pay", "pays"]) {
        if ts.eat_phrase(&[
            "its", "suspend", "cost", "rather", "than", "its", "mana", "cost",
        ]) {
            return Ok((
                vec![mutate_player(
                    actor,
                    PlayerMutation::PaySuspendCostInsteadOfManaCost,
                    Duration::Instant,
                )],
                (),
            ));
        }
        let is_energy = |s: &TokenStream<'_>| {
            matches!(
                s.peek().map(|t| &t.kind),
                Some(TokenKind::Mana(ManaSymbol::Energy))
            )
        };
        let cost = if ts.eat_phrase(&["any", "amount", "of", "mana"]) {
            Cost::PayAnyAmountMana
        } else if ts.eat_phrase(&["any", "amount", "of", "life"]) {
            Cost::PayAnyAmountLife
        } else if ts.eat_phrase(&["that", "much", "life"]) {
            let _ = ts.eat_word("again");
            Cost::PayLife(ValueExpr::PriorActionCount(
                crate::v2::ir::PriorActionKind::ThatMany,
            ))
        } else if ts.eat_any_phrase(&[
            &["half", "their", "life", "total"],
            &["half", "your", "life", "total"],
            &["half", "their", "life"],
            &["half", "your", "life"],
        ]) {
            let rounding = eat_rounding(ts, crate::ast::Rounding::Up);
            Cost::PayLife(ValueExpr::Div {
                expr: Box::new(ValueExpr::PlayerStat {
                    player: actor,
                    stat: crate::ast::PlayerStatKind::LifeTotal,
                }),
                denom: 2,
                rounding,
            })
        } else if ts.eat_any_phrase(&[&["any", "amount", "of"], &["one", "or", "more"]])
            && is_energy(ts)
        {
            ts.next_tok();
            Cost::PayEnergy(ValueExpr::Var(crate::v2::ir::VarName::X))
        } else if ts.eat_phrase(&["life", "equal", "to"]) {
            Cost::PayLife(parse_value_expr(ts)?)
        } else if ts.eat_phrase(&["an", "amount", "of"]) && is_energy(ts) {
            ts.next_tok();
            if !ts.eat_phrase(&["equal", "to"]) {
                return Err(ts.err("expected `equal to` after `an amount of {E}`"));
            }
            Cost::PayEnergy(parse_value_expr(ts)?)
        } else if let Some(mc) = ts.eat_mana_cost() {
            Cost::Mana(mc)
        } else if let Some(subject) = super::player_actions::eat_subject_possessive_mana_cost(ts) {
            Cost::PayObjectManaCost {
                subject,
                reduction: None,
            }
        } else {
            let amt = parse_value_expr(ts)?;
            if ts.eat_word("life") {
                let _ = ts.eat_word("again");
                Cost::PayLife(amt)
            } else if is_energy(ts) {
                ts.next_tok();
                Cost::PayEnergy(amt)
            } else {
                return Err(ts.err("expected `life`, energy, or mana after `pay`"));
            }
        };
        let mut cost = cost;
        loop {
            let ocp = ts.checkpoint();
            let had_comma = ts.eat_comma();
            let had_or = ts.eat_word("or");
            if had_comma || had_or {
                let alt = if let Some(mc2) = ts.eat_mana_cost() {
                    Some(Cost::Mana(mc2))
                } else if had_or && let Ok(amt2) = try_parse(ts, parse_value_expr) {
                    if ts.eat_word("life") {
                        Some(Cost::PayLife(amt2))
                    } else if is_energy(ts) {
                        ts.next_tok();
                        Some(Cost::PayEnergy(amt2))
                    } else {
                        None
                    }
                } else {
                    None
                };
                if let Some(c2) = alt {
                    cost = Cost::Or(Box::new(cost), Box::new(c2));
                    continue;
                }
            }
            ts.restore(ocp);
            break;
        }
        let up_to_times = {
            let tcp = ts.checkpoint();
            if ts.eat_phrase(&["up", "to"])
                && let Ok(n) = try_parse(ts, parse_value_expr)
                && ts.eat_word("times")
            {
                Some(n)
            } else {
                ts.restore(tcp);
                None
            }
        };
        let any_times = ts.eat_phrase(&["any", "number", "of", "times"]);
        let cost = if any_times {
            Cost::PayCostAnyNumberOfTimes(Box::new(cost))
        } else {
            cost
        };
        let pay_eff = mutate_player(actor, PlayerMutation::PayCost(cost), Duration::Instant);
        let mut out = if let Some(n) = up_to_times {
            vec![Effect::ForEach {
                over: crate::v2::ir::ForEachDomain::Count(n),
                body: vec![Effect::Optional {
                    actor,
                    body: vec![pay_eff],
                }],
            }]
        } else {
            vec![pay_eff]
        };
        // Support compound `pay {M} and <N> life`
        {
            let acp = ts.checkpoint();
            if ts.eat_word("and")
                && let Ok(amt) = try_parse(ts, parse_value_expr)
                && ts.eat_word("life")
            {
                out.push(mutate_player(
                    actor,
                    PlayerMutation::PayCost(Cost::PayLife(amt)),
                    Duration::Instant,
                ));
            } else {
                ts.restore(acp);
            }
        }
        return Ok((out, ()));
    }

    // 5. `gain(s) control of <subj> [dur]`
    if ts.eat_any_phrase(&[&["gain", "control", "of"], &["gains", "control", "of"]]) {
        let gcp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["each", "permanent", "for", "which"],
            &["the", "permanent", "for", "which"],
        ]) && ts.eat_any_phrase(&[
            &["they", "were", "chosen"],
            &["you", "were", "chosen"],
            &["that", "player", "was", "chosen"],
        ]) {
            return Ok((
                vec![Effect::GainControlOfChosenPermanent { player: actor }],
                (),
            ));
        }
        ts.restore(gcp);
        let subject = {
            let ocp = ts.checkpoint();
            if ts.eat_phrase(&["one", "of", "those"])
                && let Ok(mut flt) = try_parse(ts, parse_object_filter)
            {
                let _ = ts.eat_any_phrase(&[&["of", "their", "choice"], &["of", "your", "choice"]]);
                flt.predicates
                    .push(crate::v2::ir::FilterPredicate::AmongPriorCards);
                SubjectRef::Counted {
                    filter: Box::new(flt),
                    count: exact_count(ValueExpr::Const(1)),
                }
            } else {
                ts.restore(ocp);
                parse_subject_ref(ts)?
            }
        };
        let duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
        return Ok((
            vec![mutate_obj(
                subject,
                ObjectMutation::GainControl { controller: actor },
                duration,
            )],
            (),
        ));
    }

    // 6. `gain(s) / lose(s) life ...`
    if let Some(op) = if ts.eat_any_word(&["gain", "gains"]) {
        Some(LifeOp::Gain)
    } else if ts.eat_any_word(&["lose", "loses"]) {
        Some(LifeOp::Lose)
    } else {
        None
    } {
        if op == LifeOp::Lose && ts.eat_phrase(&["all", "unspent", "mana"]) {
            return Ok((
                vec![player_action(
                    actor,
                    PlayerActionKind::LoseAllUnspentMana,
                    Duration::Instant,
                )],
                (),
            ));
        }
        if op == LifeOp::Lose && ts.eat_phrase(&["the", "game"]) {
            return Ok((
                vec![player_action(
                    actor,
                    PlayerActionKind::LoseGame,
                    Duration::Instant,
                )],
                (),
            ));
        }
        if op == LifeOp::Lose
            && ts.eat_any_phrase(&[
                &["half", "their", "life", "total"],
                &["half", "your", "life", "total"],
                &["half", "their", "life"],
                &["half", "your", "life"],
            ])
        {
            let rounding = eat_rounding(ts, crate::ast::Rounding::Down);
            return Ok((
                vec![Effect::AdjustLife {
                    player: actor,
                    amount: ValueExpr::Div {
                        expr: Box::new(ValueExpr::PlayerStat {
                            player: actor,
                            stat: crate::ast::PlayerStatKind::LifeTotal,
                        }),
                        denom: 2,
                        rounding,
                    },
                    op: LifeOp::Lose,
                }],
                (),
            ));
        }
        if op == LifeOp::Gain
            && ts.eat_any_phrase(&[
                &["life", "and", "draw", "cards", "equal", "to"],
                &["life", "and", "draws", "cards", "equal", "to"],
            ])
        {
            return super::player_verbs_ext::parse_gain_life_and_draw_tail(ts, actor);
        }
        // Paired `loses life and discards cards equal to <val>`
        if op == LifeOp::Lose
            && ts.eat_any_phrase(&[
                &["life", "and", "discards", "cards", "equal", "to"],
                &["life", "and", "discard", "cards", "equal", "to"],
            ])
        {
            let val = parse_value_expr(ts)?;
            return Ok((
                vec![Effect::ForEach {
                    over: ForEachDomain::Player(actor),
                    body: vec![
                        Effect::AdjustLife {
                            player: PlayerRef::ThatPlayer,
                            amount: val.clone(),
                            op: LifeOp::Lose,
                        },
                        counted_zone_op(
                            PlayerRef::ThatPlayer,
                            ZoneOpKind::Discard {
                                hand: false,
                                random: false,
                            },
                            SubjectRef::Group(Box::new(ObjectFilter {
                                any_card: true,
                                ..Default::default()
                            })),
                            vec![ZoneRef {
                                zone: ZoneKind::Hand,
                                owner: ZoneOwner::ThatPlayer,
                            }],
                            None,
                            Some(exact_count(val)),
                        ),
                    ],
                }],
                (),
            ));
        }

        if ts.eat_phrase(&["life", "equal", "to"]) {
            let amount = parse_value_expr(ts)?;
            return Ok((
                vec![Effect::AdjustLife {
                    player: actor,
                    amount,
                    op,
                }],
                (),
            ));
        }
        let base = parse_value_expr(ts)?;
        if ts.eat_word("life") {
            let mut amount = if let Some(fe) = opt(ts, parse_for_each_expr) {
                if base == ValueExpr::Const(1) {
                    fe
                } else {
                    ValueExpr::Mul(Box::new(base), Box::new(fe))
                }
            } else {
                base
            };
            // Optional `plus [an additional] <val2> life [for each <expr>]` (`Devouring Greed`, `Taste of Paradise`)
            {
                let pcp = ts.checkpoint();
                if ts.eat_word("plus") {
                    let _ = ts.eat_phrase(&["an", "additional"]);
                    if let Ok(extra_base) = try_parse(ts, parse_value_expr)
                        && ts.eat_word("life")
                    {
                        let extra = if let Some(fe) = opt(ts, parse_for_each_expr) {
                            if extra_base == ValueExpr::Const(1) {
                                fe
                            } else {
                                ValueExpr::Mul(Box::new(extra_base), Box::new(fe))
                            }
                        } else {
                            extra_base
                        };
                        amount = ValueExpr::Add(Box::new(amount), Box::new(extra));
                    } else {
                        ts.restore(pcp);
                    }
                }
            }
            let first_eff = Effect::AdjustLife {
                player: actor,
                amount,
                op,
            };
            // Optional `and a <counter> counter` (`Radiation`: `you lose 1 life and a rad counter`)
            if op == LifeOp::Lose {
                let rcp = ts.checkpoint();
                if ts.eat_word("and")
                    && ts.eat_any_word(&["a", "an"])
                    && let Ok(ck) = try_parse(ts, parse_counter_kind)
                    && ts.eat_any_word(&["counter", "counters"])
                {
                    return Ok((
                        vec![
                            first_eff,
                            mutate_obj(
                                SubjectRef::Player(actor),
                                ObjectMutation::RemoveCounters {
                                    kind: ck,
                                    count: Some(ValueExpr::Const(1)),
                                    all: false,
                                },
                                Duration::Instant,
                            ),
                        ],
                        (),
                    ));
                }
                ts.restore(rcp);
            }
            // Optional chained `if <c1> and <val2> life if <c2>` (`Dawnglow Infusion`)
            {
                let icp = ts.checkpoint();
                if ts.eat_word("if")
                    && let Ok(c1) = try_parse(ts, crate::v2::condition::parse_condition)
                    && ts.eat_word("and")
                    && let Ok(v2) = try_parse(ts, parse_value_expr)
                    && ts.eat_word("life")
                    && ts.eat_word("if")
                    && let Ok(c2) = try_parse(ts, crate::v2::condition::parse_condition)
                {
                    return Ok((
                        vec![
                            Effect::BranchCondition {
                                condition: c1,
                                then_body: vec![first_eff],
                                else_body: Vec::new(),
                            },
                            Effect::BranchCondition {
                                condition: c2,
                                then_body: vec![Effect::AdjustLife {
                                    player: actor,
                                    amount: v2,
                                    op,
                                }],
                                else_body: Vec::new(),
                            },
                        ],
                        (),
                    ));
                }
                ts.restore(icp);
            }
            return Ok((vec![first_eff], ()));
        }
        return Err(ts.err("expected `life` after gain/lose"));
    }

    if let Some(res) = super::zone_verbs::try_parse_zone_verb_frame(ts, actor) {
        return res;
    }

    // 21. `choose(s) <new targets for <subj> | characteristic | target>`
    if ts.eat_any_word(&["choose", "chooses", "select", "selects"]) {
        // `choose(s) <trivia_cat>, <trivia_cat>, or <trivia_cat>` (`Trivia Contest`)
        {
            let tcp = ts.checkpoint();
            if let Some(categories) = parse_trivia_category_list(ts) {
                return Ok((
                    vec![Effect::ChooseTriviaCategory {
                        chooser: actor,
                        categories,
                    }],
                    (),
                ));
            }
            ts.restore(tcp);
        }
        if let Some(res) = super::player_verbs_ext::try_parse_choose_ext(ts, actor) {
            return res;
        }
        if ts.eat_phrase(&["a", "person", "outside", "the", "game"]) {
            return Ok((
                vec![Effect::ChoosePersonOutsideTheGame { chooser: actor }],
                (),
            ));
        }
        // `choose(s) one of <owner>'s (fingers|hands)` (`Gluetius Maximus`, `Volrath's Motion Sensor`)
        {
            let bcp = ts.checkpoint();
            if ts.eat_phrase(&["one", "of"]) {
                let owner_opt = if ts.eat_word("your") {
                    Some(PlayerRef::You)
                } else if ts.eat_phrase(&["enchanted", "player's"]) {
                    Some(PlayerRef::EnchantedPlayer)
                } else if ts.eat_phrase(&["that", "player's"]) {
                    Some(PlayerRef::ThatPlayer)
                } else {
                    None
                };
                if let Some(owner) = owner_opt {
                    let part_opt = if ts.eat_any_word(&["fingers", "finger"]) {
                        Some(crate::v2::ir::ChosenBodyPart::Finger)
                    } else if ts.eat_any_word(&["hands", "hand"]) {
                        Some(crate::v2::ir::ChosenBodyPart::Hand)
                    } else {
                        None
                    };
                    if let Some(part) = part_opt {
                        return Ok((
                            vec![Effect::ChooseBodyPart {
                                chooser: actor,
                                owner,
                                part,
                            }],
                            (),
                        ));
                    }
                }
            }
            ts.restore(bcp);
        }
        // `choose(s) a keyword you haven't chosen for a card named ~ today that's been printed on a creature card` (`Modular Monstrosity`)
        {
            let mcp = ts.checkpoint();
            if ts.eat_phrase(&["a", "keyword"])
                && parse_unchosen_for_named_self_today(ts)
                && ts.eat_phrase(&["that's", "been", "printed", "on"])
                && ts.eat_any_word(&["a", "an"])
                && let Ok(flt) = try_parse(ts, parse_object_filter)
                && flt.any_types == crate::ast::CardTypeMask::CREATURE
            {
                return Ok((
                    vec![Effect::ChooseUnchosenCreatureKeywordToday { chooser: actor }],
                    (),
                ));
            }
            ts.restore(mcp);
        }
        {
            let qcp = ts.checkpoint();
            if let Some(first) = ts.next_quoted() {
                let mut options = vec![first.to_owned()];
                while {
                    let lcp = ts.checkpoint();
                    let _ = ts.eat_comma();
                    let _ = ts.eat_word("or");
                    if let Some(next_q) = ts.next_quoted() {
                        options.push(next_q.to_owned());
                        true
                    } else {
                        ts.restore(lcp);
                        false
                    }
                } {}
                if options.len() >= 2 {
                    let at_random = ts.eat_phrase(&["at", "random"]);
                    return Ok((
                        vec![Effect::ChooseQuotedOption {
                            chooser: actor,
                            options,
                            at_random,
                        }],
                        (),
                    ));
                }
            }
            ts.restore(qcp);
        }
        if ts.eat_any_phrase(&[&["new", "targets", "for"], &["a", "new", "target", "for"]]) {
            let mut subj = if ts.eat_phrase(&["the", "copy"]) {
                let _ = ts.eat_any_phrase(&[&["you", "control"], &["they", "control"]]);
                SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::TheCopy)
            } else if ts.eat_phrase(&["the", "copies"]) {
                let _ = ts.eat_any_phrase(&[&["you", "control"], &["they", "control"]]);
                SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::TheCopies)
            } else {
                parse_subject_ref(ts)?
            };
            if ts.eat_any_phrase(&[&["or", "ability"], &["or", "abilities"]]) {
                subj = SubjectRef::Compound(vec![
                    subj,
                    SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::ThatObject),
                ]);
            }
            return Ok((
                vec![mutate_player(
                    actor,
                    PlayerMutation::Retarget {
                        subject: Box::new(subj),
                        new_target: None,
                    },
                    Duration::Instant,
                )],
                (),
            ));
        }
        let choose_char = |kind| {
            Ok((
                vec![prompt_choice(actor, ChoiceKind::ChooseCharacteristic(kind))],
                (),
            ))
        };
        // Compound `<char1> and <char2>` (`Vision Charm`, `Mindblaze`, `Scrying Glass`)
        {
            let ccp = ts.checkpoint();
            if let Some(k1) = try_eat_single_characteristic(ts)
                && ts.eat_word("and")
                && let Some(k2) = try_eat_single_characteristic(ts)
            {
                return Ok((
                    vec![
                        prompt_choice(actor, ChoiceKind::ChooseCharacteristic(k1)),
                        prompt_choice(actor, ChoiceKind::ChooseCharacteristic(k2)),
                    ],
                    (),
                ));
            }
            ts.restore(ccp);
        }
        if ts.eat_phrase(&["a", "letter"]) {
            return choose_char(CharacteristicKind::Letter);
        }
        if ts.eat_phrase(&["a", "consonant"]) {
            return choose_char(CharacteristicKind::Consonant);
        }
        // `choose beginning phase, first main phase, combat phase, postcombat main phase, or ending phase` (`Clocknapper`)
        {
            let pcp = ts.checkpoint();
            const PHASE_NAMES: &[&[&str]] = &[
                &["beginning", "phase"],
                &["first", "main", "phase"],
                &["combat", "phase"],
                &["postcombat", "main", "phase"],
                &["ending", "phase"],
            ];
            let mut count = 0usize;
            for (idx, phase) in PHASE_NAMES.iter().enumerate() {
                if idx > 0 {
                    let _ = ts.eat_comma();
                    if idx + 1 == PHASE_NAMES.len() {
                        let _ = ts.eat_word("or");
                    }
                }
                if ts.eat_phrase(phase) {
                    count += 1;
                } else {
                    break;
                }
            }
            if count == PHASE_NAMES.len() {
                return choose_char(CharacteristicKind::TurnPhase);
            }
            ts.restore(pcp);
        }
        // `choose an artist [other than <Artist Name>]`
        if ts.eat_phrase(&["an", "artist"]) {
            let ecp = ts.checkpoint();
            if ts.eat_phrase(&["other", "than"]) {
                let mut name_parts = Vec::new();
                while let Some(w) = ts.peek_word() {
                    if w.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
                        name_parts.push(w.to_string());
                        ts.next_tok();
                    } else {
                        break;
                    }
                }
                if !name_parts.is_empty() {
                    return Ok((
                        vec![prompt_choice(
                            actor,
                            ChoiceKind::ChooseArtistExcluding(name_parts.join(" ")),
                        )],
                        (),
                    ));
                }
                ts.restore(ecp);
            }
            return choose_char(CharacteristicKind::Artist);
        }
        if ts.eat_phrase(&["a", "watermark"]) {
            return choose_char(CharacteristicKind::Watermark);
        }
        if ts.eat_phrase(&["a", "rarity"]) {
            return choose_char(CharacteristicKind::Rarity);
        }
        if ts.eat_phrase(&["white-bordered", "or", "silver-bordered"]) {
            return Ok((
                vec![prompt_choice(
                    actor,
                    ChoiceKind::ChooseBorderFrom(vec![
                        crate::v2::ir::CardBorder::White,
                        crate::v2::ir::CardBorder::Silver,
                    ]),
                )],
                (),
            ));
        }
        if ts.eat_phrase(&[
            "any", "kind", "of", "counter", "a", "printed", "card", "refers", "to",
        ]) {
            return choose_char(CharacteristicKind::PrintedCounterKind);
        }
        if ts.eat_phrase(&["an", "additional", "mode"]) {
            return Ok((
                vec![mutate_player(
                    actor,
                    PlayerMutation::ChooseAdditionalMode,
                    Duration::Instant,
                )],
                (),
            ));
        }
        if ts.eat_phrase(&["which", "creatures", "attack"]) {
            let dur = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
            return Ok((
                vec![mutate_player(
                    actor,
                    PlayerMutation::ChooseWhichCreaturesAttack,
                    dur,
                )],
                (),
            ));
        }
        if ts.eat_phrase(&["odd", "or", "even"]) {
            return choose_char(CharacteristicKind::OddOrEven);
        }
        if ts.eat_phrase(&["left", "or", "right"]) {
            return choose_char(CharacteristicKind::Direction);
        }
        const BINARY_MODE_PAIRS: &[(&str, &str)] = &[
            ("khans", "dragons"),
            ("dragons", "khans"),
            ("abzan", "mardu"),
            ("temur", "sultai"),
            ("jeskai", "abzan"),
            ("mardu", "temur"),
            ("sultai", "jeskai"),
            ("sultai", "abzan"),
            ("abzan", "sultai"),
            ("war", "peace"),
            ("friend", "foe"),
            ("friends", "foes"),
            ("land", "nonland"),
        ];
        for &(a, b) in BINARY_MODE_PAIRS {
            let bcp = ts.checkpoint();
            if let Some(w1) = ts.peek_word()
                && w1.eq_ignore_ascii_case(a)
            {
                ts.next_word();
                if ts.eat_word("or")
                    && let Some(w2) = ts.peek_word()
                    && w2.eq_ignore_ascii_case(b)
                {
                    ts.next_word();
                    return Ok((
                        vec![prompt_choice(
                            actor,
                            ChoiceKind::ChooseNamedOptions(vec![w1.to_string(), w2.to_string()]),
                        )],
                        (),
                    ));
                }
            }
            ts.restore(bcp);
        }
        // Canonical multi-word binary named option pairs (`chooses green anchor or red waterfall.`).
        {
            const MULTI_WORD_BINARY_MODE_PAIRS: &[(&[&str], &str, &[&str], &str)] = &[(
                &["green", "anchor"],
                "green anchor",
                &["red", "waterfall"],
                "red waterfall",
            )];
            for &(p1, l1, p2, l2) in MULTI_WORD_BINARY_MODE_PAIRS {
                let ncp = ts.checkpoint();
                if ts.eat_phrase(p1) && ts.eat_word("or") && ts.eat_phrase(p2) {
                    return Ok((
                        vec![prompt_choice(
                            actor,
                            ChoiceKind::ChooseNamedOptions(vec![l1.to_owned(), l2.to_owned()]),
                        )],
                        (),
                    ));
                }
                ts.restore(ncp);
            }
        }
        {
            let bcp = ts.checkpoint();
            if let Some(n) = ts.next_number(false)
                && ts.eat_phrase(&["basic", "land", "types"])
            {
                return choose_char(CharacteristicKind::BasicLandTypes(
                    u8::try_from(n.max(1)).unwrap_or(2),
                ));
            }
            ts.restore(bcp);
        }
        if ts.eat_phrase(&["a", "creature", "type"]) {
            if ts.eat_phrase(&["other", "than"])
                && let Some(w) = ts.peek_word()
                && ts.vocab.lookup_subtype(&w.to_ascii_lowercase()).is_some()
            {
                ts.next_word();
            }
            return choose_char(CharacteristicKind::CreatureType);
        }
        if ts.eat_phrase(&["a", "card", "type"]) {
            if ts.eat_phrase(&["other", "than"]) {
                while let Some(w) = ts.peek_word() {
                    if crate::vocab::lookup_card_type(&w.to_ascii_lowercase()).is_some() {
                        ts.next_word();
                        let _ = ts.eat_comma();
                        let _ = ts.eat_any_word(&["or", "and"]);
                    } else {
                        break;
                    }
                }
            }
            return choose_char(CharacteristicKind::CardType);
        }
        // Bare card-type list without article (e.g. Turnabout: "Choose artifact, creature, or land.").
        {
            let ct_cp = ts.checkpoint();
            let mut mask = crate::ast::CardTypeMask::EMPTY;
            let mut count = 0usize;
            let mut saw_or = false;
            while let Some(w) = ts.peek_word() {
                let low = w.to_ascii_lowercase();
                let Some(bit) = crate::vocab::lookup_card_type(&low) else {
                    break;
                };
                // Only singular bare card type names (never plural "artifacts", "creatures", etc.).
                if low.ends_with('s') {
                    break;
                }
                ts.next_word();
                mask.0 |= bit.0;
                count += 1;
                let had_comma = ts.eat_comma();
                if ts.eat_word("or") {
                    saw_or = true;
                    continue;
                }
                if had_comma {
                    continue;
                }
                break;
            }
            let at_boundary = ts.is_eof() || {
                let b_cp = ts.checkpoint();
                let ok = ts.eat_period()
                    || ts.eat_semicolon()
                    || (ts.eat_comma()
                        && ts
                            .peek_word()
                            .is_some_and(|w| w.eq_ignore_ascii_case("then")));
                ts.restore(b_cp);
                ok
            };
            if count >= 2 && saw_or && at_boundary {
                return choose_char(CharacteristicKind::CardTypeFrom(mask));
            }
            ts.restore(ct_cp);
        }
        if ts.eat_phrase(&["a", "permanent", "type"]) {
            return choose_char(CharacteristicKind::PermanentType);
        }
        if ts.eat_phrase(&["a", "color"]) {
            let of_cp = ts.checkpoint();
            if ts.eat_word("of")
                && let Ok(flt) = try_parse(ts, parse_object_filter)
                && !flt.is_empty()
            {
                return Ok((
                    vec![prompt_choice(
                        actor,
                        ChoiceKind::ChooseColorOfFilter(Box::new(flt)),
                    )],
                    (),
                ));
            }
            ts.restore(of_cp);
            if ts.eat_phrase(&["other", "than"]) {
                while let Some(w) = ts.peek_word() {
                    if crate::vocab::lookup_color(&w.to_ascii_lowercase()).is_some() {
                        ts.next_word();
                        let _ = ts.eat_comma();
                        let _ = ts.eat_any_word(&["or", "and"]);
                    } else {
                        break;
                    }
                }
            }
            return choose_char(CharacteristicKind::Color);
        }
        {
            let blk_cp = ts.checkpoint();
            if ts.eat_phrase(&["which", "creatures", "block"]) {
                let mut dur = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfCombat);
                let mut how_block = false;
                let mut subject = None;
                let how_cp = ts.checkpoint();
                if ts.eat_phrase(&["and", "how"])
                    && let Ok(blk_subj) = try_parse(ts, parse_subject_ref)
                    && !matches!(blk_subj, SubjectRef::Player(_))
                    && ts.eat_word("block")
                {
                    how_block = true;
                    subject = Some(blk_subj);
                    if let Some(d2) = parse_trailing_duration(ts) {
                        dur = d2;
                    }
                } else {
                    ts.restore(how_cp);
                }
                return Ok((
                    vec![Effect::ChooseBlockersRule {
                        player: actor,
                        which_block: true,
                        how_block,
                        subject,
                        duration: dur,
                    }],
                    (),
                ));
            }
            ts.restore(blk_cp);
            if ts.eat_word("how")
                && let Ok(blk_subj) = try_parse(ts, parse_subject_ref)
                && !matches!(blk_subj, SubjectRef::Player(_))
                && ts.eat_word("block")
            {
                let dur = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfCombat);
                return Ok((
                    vec![Effect::ChooseBlockersRule {
                        player: actor,
                        which_block: false,
                        how_block: true,
                        subject: Some(blk_subj),
                        duration: dur,
                    }],
                    (),
                ));
            }
            ts.restore(blk_cp);
            if ts.eat_phrase(&["how", "each", "player", "votes"]) {
                let dur = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
                return Ok((
                    vec![player_action(
                        actor,
                        PlayerActionKind::ChooseHowPlayersVote,
                        dur,
                    )],
                    (),
                ));
            }
            ts.restore(blk_cp);
        }
        {
            let nb_cp = ts.checkpoint();
            if ts.eat_phrase(&["a", "card", "name"])
                && ts.eat_phrase(&["other", "than"])
                && let Ok(excl) = try_parse(ts, parse_object_filter)
                && (excl.required_supertypes.0 & crate::ast::SupertypeMask::BASIC.0) != 0
                && (excl.any_types.0 & crate::ast::CardTypeMask::LAND.0) != 0
                && ts.eat_word("name")
            {
                return choose_char(CharacteristicKind::NonbasicLandCardName);
            }
            ts.restore(nb_cp);
        }
        {
            let cr_cp = ts.checkpoint();
            if ts.eat_phrase(&["a", "creature", "card", "name"])
                && !ts.peek_word().is_some_and(|w| {
                    w.eq_ignore_ascii_case("with") || w.eq_ignore_ascii_case("that")
                })
            {
                return choose_char(CharacteristicKind::CreatureCardName);
            }
            ts.restore(cr_cp);
        }
        if ts.eat_phrase(&["an", "artifact", "card", "name"]) {
            return choose_char(CharacteristicKind::ArtifactCardName);
        }
        if ts.eat_phrase(&["an", "enchantment", "card", "name"]) {
            return choose_char(CharacteristicKind::EnchantmentCardName);
        }
        if ts.eat_phrase(&["an", "instant", "or", "sorcery", "card", "name"]) {
            return choose_char(CharacteristicKind::InstantOrSorceryCardName);
        }
        if ts.eat_phrase(&["a", "land", "card", "name"]) {
            return choose_char(CharacteristicKind::LandCardName);
        }
        {
            let na_cp = ts.checkpoint();
            if ts.eat_phrase(&["a", "nonartifact"]) {
                let _ = ts.eat_comma();
                if ts.eat_phrase(&["nonland", "card", "name"]) {
                    return choose_char(CharacteristicKind::NonartifactNonlandCardName);
                }
            }
            ts.restore(na_cp);
        }
        {
            let nc_cp = ts.checkpoint();
            if ts.eat_phrase(&["a", "nonland", "card", "name"])
                || (ts.eat_phrase(&["a", "noncreature"]) && {
                    let _ = ts.eat_comma();
                    ts.eat_phrase(&["nonland", "card", "name"])
                })
            {
                return choose_char(CharacteristicKind::NonlandCardName);
            }
            ts.restore(nc_cp);
        }
        let is_card_name_choice =
            ts.eat_any_phrase(&[&["a", "card", "name"], &["any", "card", "name"]]) || {
                let ncp = ts.checkpoint();
                if ts.eat_phrase(&["the", "name", "of"])
                    && let Ok(flt) = try_parse(ts, parse_object_filter)
                    && !flt.is_empty()
                {
                    true
                } else {
                    ts.restore(ncp);
                    false
                }
            };
        if is_card_name_choice {
            let fcp = ts.checkpoint();
            if ts.eat_phrase(&["that", "hasn't", "been", "chosen", "from", "among"])
                && let Some(options) = parse_proper_name_option_list(ts)
            {
                return Ok((
                    vec![mutate_player(
                        actor,
                        PlayerMutation::ChooseFromNamedOptions {
                            options,
                            secret: false,
                            unique_not_chosen: true,
                        },
                        Duration::Instant,
                    )],
                    (),
                ));
            }
            ts.restore(fcp);
            return choose_char(CharacteristicKind::CardName);
        }
        // Random filtered card-name choice (`choose a random nonland Magic card name`)
        {
            let rcn_cp = ts.checkpoint();
            if ts.eat_phrase(&["a", "random"])
                && let Ok(flt) = try_parse(ts, parse_object_filter)
                && !flt.is_empty()
                && ts.eat_phrase(&["magic", "card", "name"])
            {
                return Ok((
                    vec![mutate_player(
                        actor,
                        PlayerMutation::ChooseRandomCardName {
                            filter: Box::new(flt),
                        },
                        Duration::Instant,
                    )],
                    (),
                ));
            }
            ts.restore(rcn_cp);
        }
        if ts.eat_phrase(&["a", "word"]) {
            return choose_char(CharacteristicKind::Word);
        }
        // Filtered card-name choice (`choose a legendary creature card name with the same mana value as that card`)
        {
            let fcn_cp = ts.checkpoint();
            if let Ok(mut flt) = try_parse(ts, parse_object_filter)
                && !flt.is_empty()
                && ts.eat_word("name")
            {
                let _ =
                    crate::v2::filter::post_modifiers::parse_filter_post_modifiers(ts, &mut flt);
                return Ok((
                    vec![mutate_player(
                        actor,
                        PlayerMutation::ChooseFilteredCardName {
                            filter: Box::new(flt),
                        },
                        Duration::Instant,
                    )],
                    (),
                ));
            }
            ts.restore(fcn_cp);
        }
        if ts.eat_phrase(&["a", "nonbasic", "land", "type"]) {
            return choose_char(CharacteristicKind::NonbasicLandType);
        }
        if ts.eat_phrase(&["a", "basic", "land", "type"]) {
            return choose_char(CharacteristicKind::BasicLandType);
        }
        if ts.eat_phrase(&["a", "land", "type"]) {
            return choose_char(CharacteristicKind::LandType);
        }
        if ts.eat_phrase(&["a", "planeswalker", "type"]) {
            return choose_char(CharacteristicKind::PlaneswalkerType);
        }
        {
            let mcp = ts.checkpoint();
            let modal_cnt = if ts.eat_word("both") {
                Some(crate::v2::ir::ChoiceCount::Exact(2))
            } else if ts.eat_phrase(&["one", "or", "both"]) {
                Some(crate::v2::ir::ChoiceCount::OneOrBoth)
            } else if ts.eat_phrase(&["one", "or", "more"]) {
                Some(crate::v2::ir::ChoiceCount::OneOrMore)
            } else if ts.eat_phrase(&["all", "three"]) {
                Some(crate::v2::ir::ChoiceCount::Exact(3))
            } else if ts.eat_phrase(&["all", "four"]) {
                Some(crate::v2::ir::ChoiceCount::Exact(4))
            } else if ts.eat_phrase(&["any", "number"]) {
                Some(crate::v2::ir::ChoiceCount::AnyNumber)
            } else {
                None
            };
            if let Some(count) = modal_cnt
                && (ts.is_eof()
                    || ts
                        .peek_word()
                        .is_some_and(|w| w.eq_ignore_ascii_case("instead")))
            {
                return Ok((
                    vec![prompt_choice(
                        actor,
                        ChoiceKind::Modal {
                            count,
                            modes: Vec::new(),
                        },
                    )],
                    (),
                ));
            }
            ts.restore(mcp);
        }
        {
            let ex_cp = ts.checkpoint();
            if ts.eat_phrase(&["a", "card", "that's", "exactly"])
                && ts.eat_phrase(&["those", "colors"])
            {
                let from_among = ts.eat_phrase(&["from", "among", "them"])
                    || ts.eat_phrase(&["from", "among", "those", "cards"]);
                let mut preds = vec![crate::v2::ir::FilterPredicate::ExactlyThoseColors];
                if from_among {
                    preds.push(crate::v2::ir::FilterPredicate::AmongPriorCards);
                }
                return Ok((
                    vec![prompt_choice(
                        actor,
                        ChoiceKind::ChooseObject(SubjectRef::Group(Box::new(ObjectFilter {
                            any_card: true,
                            predicates: preds,
                            ..Default::default()
                        }))),
                    )],
                    (),
                ));
            }
            ts.restore(ex_cp);
        }
        {
            let one_cp = ts.checkpoint();
            if ts.eat_phrase(&["one", "of", "the"]) {
                let is_revealed = ts.eat_word("revealed");
                if let Ok(mut flt) = try_parse(ts, parse_object_filter)
                    && !flt.is_empty()
                {
                    if is_revealed {
                        flt.predicates
                            .push(crate::v2::ir::FilterPredicate::AffectedByPriorAction(
                                crate::v2::ir::PriorActionKind::RevealedThisWay,
                            ));
                    }
                    flt.predicates
                        .push(crate::v2::ir::FilterPredicate::AmongPriorCards);
                    return Ok((
                        vec![prompt_choice(
                            actor,
                            ChoiceKind::ChooseObject(SubjectRef::Counted {
                                filter: Box::new(flt),
                                count: exact_count(ValueExpr::Const(1)),
                            }),
                        )],
                        (),
                    ));
                }
            }
            ts.restore(one_cp);
        }
        let mut subj = match try_parse(ts, parse_subject_ref) {
            Ok(s) => s,
            Err(orig_err) => {
                if let Some(options) = try_parse_named_choice_options(ts) {
                    return Ok((
                        vec![mutate_player(
                            actor,
                            PlayerMutation::ChooseFromNamedOptions {
                                options,
                                secret: false,
                                unique_not_chosen: false,
                            },
                            Duration::Instant,
                        )],
                        (),
                    ));
                }
                return Err(orig_err);
            }
        };
        if ts.eat_phrase(&["from", "among", "them"])
            || ts.eat_phrase(&["from", "among", "those", "cards"])
        {
            let attached = match &mut subj {
                SubjectRef::Group(f)
                | SubjectRef::Counted { filter: f, .. }
                | SubjectRef::All(f)
                | SubjectRef::Each(f)
                | SubjectRef::TargetObject { filter: f, .. } => {
                    f.predicates
                        .push(crate::v2::ir::FilterPredicate::AmongPriorCards);
                    true
                }
                _ => false,
            };
            if !attached {
                return Err(ts.err("cannot attach `from among them` to non-filter subject"));
            }
        }
        if ts.eat_any_phrase(&[
            &["from", "each", "of", "those", "hands"],
            &["from", "each", "of", "their", "hands"],
        ]) {
            let hand_zone = crate::v2::ir::ZoneRef {
                zone: ZoneKind::Hand,
                owner: ZoneOwner::ThatPlayer,
            };
            let attached = match &mut subj {
                SubjectRef::Group(f)
                | SubjectRef::Counted { filter: f, .. }
                | SubjectRef::All(f)
                | SubjectRef::Each(f)
                | SubjectRef::TargetObject { filter: f, .. } => {
                    f.zones.push(hand_zone);
                    true
                }
                _ => false,
            };
            if !attached {
                return Err(
                    ts.err("cannot attach `from each of those hands` to non-filter subject")
                );
            }
            return Ok((
                vec![Effect::ForEach {
                    over: ForEachDomain::Player(PlayerRef::ThosePlayers),
                    body: vec![prompt_choice(actor, ChoiceKind::ChooseObject(subj))],
                }],
                (),
            ));
        }
        let subj = if let Some(fe) = opt(ts, parse_for_each_expr) {
            match subj {
                SubjectRef::Group(f)
                | SubjectRef::Counted { filter: f, .. }
                | SubjectRef::All(f)
                | SubjectRef::Each(f) => SubjectRef::Counted {
                    filter: f,
                    count: exact_count(fe),
                },
                other => other,
            }
        } else {
            subj
        };
        let at_random = ts.eat_phrase(&["at", "random"]);
        let choice_kind = match subj {
            SubjectRef::Player(p) if at_random => ChoiceKind::ChoosePlayerAtRandom(p),
            mut other => {
                if at_random {
                    match &mut other {
                        SubjectRef::Group(f)
                        | SubjectRef::Counted { filter: f, .. }
                        | SubjectRef::All(f)
                        | SubjectRef::Each(f) => {
                            f.flags = f.flags.union(crate::v2::ir::FilterFlags::AT_RANDOM);
                        }
                        _ => {}
                    }
                }
                ChoiceKind::ChooseObject(other)
            }
        };
        return Ok((vec![prompt_choice(actor, choice_kind)], ()));
    }

    // 22. `tap or untap <subj>` / `untap(s) <subj>` / `tap(s) <subj>`
    if ts.eat_any_phrase(&[&["tap", "or", "untap"], &["taps", "or", "untaps"]]) {
        let subject = parse_subject_ref(ts)?;
        return Ok((
            vec![prompt_choice(
                actor,
                ChoiceKind::ChooseBranch(vec![
                    vec![mutate_obj(
                        subject.clone(),
                        ObjectMutation::Tap,
                        Duration::Instant,
                    )],
                    vec![mutate_obj(
                        subject,
                        ObjectMutation::Untap,
                        Duration::Instant,
                    )],
                ]),
            )],
            (),
        ));
    }
    if ts.eat_any_word(&["untap", "untaps"]) {
        let compound_action = try_eat_and_object_state_verb(ts);
        let first = parse_subject_ref(ts)?;
        let subject = {
            let ucp = ts.checkpoint();
            if ts.eat_word("and")
                && let Ok(second) = try_parse(ts, parse_subject_ref)
                && (ts.is_eof()
                    || matches!(
                        ts.peek().map(|t| &t.kind),
                        Some(TokenKind::Period | TokenKind::Comma)
                    ))
            {
                SubjectRef::Compound(vec![first, second])
            } else {
                ts.restore(ucp);
                first
            }
        };
        let mut out = vec![mutate_obj(
            subject.clone(),
            ObjectMutation::Untap,
            Duration::Instant,
        )];
        if let Some((action, dur)) = compound_action {
            out.push(mutate_obj(
                subject,
                ObjectMutation::StateAction(action),
                dur,
            ));
        }
        return Ok((out, ()));
    }
    if ts.eat_any_word(&["tap", "taps"]) {
        let m_cp = ts.checkpoint();
        if let Ok(flt) = try_parse(ts, parse_object_filter)
            && ((flt.all_types.0 | flt.any_types.0) & crate::ast::CardTypeMask::LAND.0) != 0
            && ts.eat_phrase(&["for", "mana"])
        {
            let dur = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
            return Ok((
                vec![Effect::TapFilterForMana {
                    player: actor,
                    filter: flt,
                    duration: dur,
                }],
                (),
            ));
        }
        ts.restore(m_cp);
        let compound_action = try_eat_and_object_state_verb(ts);
        let subject = parse_subject_ref(ts)?;
        let mut out = vec![mutate_obj(
            subject.clone(),
            ObjectMutation::Tap,
            Duration::Instant,
        )];
        if let Some((action, dur)) = compound_action {
            out.push(mutate_obj(
                subject,
                ObjectMutation::StateAction(action),
                dur,
            ));
        }
        // Optional `, or untap <subj2>` (`Turnabout`)
        {
            let ocp = ts.checkpoint();
            let _ = ts.eat_comma();
            if ts.eat_any_phrase(&[&["or", "untap"], &["or", "untaps"]])
                && let Ok(alt_subj) = try_parse(ts, parse_subject_ref)
            {
                return Ok((
                    vec![prompt_choice(
                        actor,
                        ChoiceKind::ChooseBranch(vec![
                            out,
                            vec![mutate_obj(
                                alt_subj,
                                ObjectMutation::Untap,
                                Duration::Instant,
                            )],
                        ]),
                    )],
                    (),
                ));
            }
            ts.restore(ocp);
        }
        return Ok((out, ()));
    }

    // 23. `turn(s) face up <subj>` / `turn(s) a pile of your choice face up` / `turn(s) <subj> face up|down`
    if ts.eat_any_word(&["turn", "turns"]) {
        if ts.eat_any_phrase(&[
            &["a", "pile", "of", "your", "choice", "face", "up"],
            &["a", "pile", "of", "their", "choice", "face", "up"],
        ]) {
            return Ok((
                vec![mutate_player(
                    actor,
                    PlayerMutation::TurnChosenPileFaceUp,
                    Duration::Instant,
                )],
                (),
            ));
        }
        if ts.eat_phrase(&["face", "up"]) {
            let subject = parse_subject_ref(ts)?;
            return Ok((
                vec![mutate_obj(
                    subject,
                    ObjectMutation::StateAction(ObjectStateAction::TurnFaceUp),
                    Duration::Instant,
                )],
                (),
            ));
        }
        let subject = parse_subject_ref(ts)?;
        if ts.eat_phrase(&["face", "up"]) {
            return Ok((
                vec![mutate_obj(
                    subject,
                    ObjectMutation::StateAction(ObjectStateAction::TurnFaceUp),
                    Duration::Instant,
                )],
                (),
            ));
        }
        if ts.eat_phrase(&["face", "down"]) {
            return Ok((
                vec![mutate_obj(
                    subject,
                    ObjectMutation::StateAction(ObjectStateAction::TurnFaceDown),
                    Duration::Instant,
                )],
                (),
            ));
        }
    }

    // 24. `counter <subj> [or ability] [unless ...]`
    if ts.eat_word("counter") {
        let subject = if ts.eat_phrase(&["the", "chosen", "spell"]) {
            SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::ThatSpell)
        } else if ts.eat_phrase(&["target", "loyalty", "ability"]) {
            let _ = ts.eat_phrase(&["of", "a", "planeswalker"]);
            SubjectRef::TargetObject {
                filter: Box::new(ObjectFilter {
                    is_ability: true,
                    predicates: vec![crate::v2::ir::FilterPredicate::LoyaltyAbility],
                    ..Default::default()
                }),
                count: crate::v2::ir::TargetCount::Exact(1),
                another: false,
            }
        } else {
            parse_subject_ref(ts)?
        };
        let _ = ts.eat_phrase(&["or", "ability"]);
        let counter_op = |subj, unless_pay| {
            simple_zone_op(
                actor,
                ZoneOpKind::CounterSpell { unless_pay },
                subj,
                vec![ZoneRef {
                    zone: ZoneKind::Stack,
                    owner: ZoneOwner::Default,
                }],
                None,
            )
        };
        {
            let ucp = ts.checkpoint();
            if ts.eat_word("unless") {
                if ts.eat_phrase(&["its", "controller", "pays"]) {
                    let final_cost = if ts.eat_phrase(&["mana", "equal", "to"]) {
                        let scale = parse_value_expr(ts)?;
                        Cost::ScaledMana {
                            base: crate::v2::ir::ManaCost {
                                symbols: vec![ManaSymbol::Generic(1)],
                            },
                            scale,
                        }
                    } else if ts.eat_word("twice")
                        && let Some(mc) = ts.eat_mana_cost()
                    {
                        Cost::ScaledMana {
                            base: mc,
                            scale: ValueExpr::Const(2),
                        }
                    } else {
                        let base_cost = parse_cost_atom(ts)?;
                        match base_cost {
                            Cost::Mana(mc) => {
                                let pcp = ts.checkpoint();
                                if ts.eat_phrase(&["plus", "an", "additional"])
                                    && let Some(add_mc) = ts.eat_mana_cost()
                                    && let Some(fe) = opt(ts, parse_for_each_expr)
                                {
                                    let base_n = match mc.symbols.as_slice() {
                                        [ManaSymbol::Generic(n)] => i32::from(*n),
                                        _ => 1,
                                    };
                                    let add_n = match add_mc.symbols.as_slice() {
                                        [ManaSymbol::Generic(n)] => i32::from(*n),
                                        _ => 1,
                                    };
                                    let extra = if add_n == 1 {
                                        fe
                                    } else {
                                        ValueExpr::Mul(
                                            Box::new(ValueExpr::Const(add_n)),
                                            Box::new(fe),
                                        )
                                    };
                                    Cost::ScaledMana {
                                        base: crate::v2::ir::ManaCost {
                                            symbols: vec![ManaSymbol::Generic(1)],
                                        },
                                        scale: ValueExpr::Add(
                                            Box::new(ValueExpr::Const(base_n)),
                                            Box::new(extra),
                                        ),
                                    }
                                } else {
                                    ts.restore(pcp);
                                    if let Some(scale) = opt(ts, parse_for_each_expr) {
                                        Cost::ScaledMana { base: mc, scale }
                                    } else {
                                        Cost::Mana(mc)
                                    }
                                }
                            }
                            other => other,
                        }
                    };
                    return Ok((vec![counter_op(subject, Some(Box::new(final_cost)))], ()));
                }
                if let Ok(payer) = try_parse(ts, parse_player_ref)
                    && let Ok((alt_body, _)) = try_parse(ts, |t| parse_player_verb_frame(t, payer))
                    && !alt_body.is_empty()
                {
                    return Ok((
                        vec![Effect::UnlessEffect {
                            body: vec![counter_op(subject, None)],
                            unless: alt_body,
                        }],
                        (),
                    ));
                }
            }
            ts.restore(ucp);
        }
        return Ok((vec![counter_op(subject, None)], ()));
    }

    // 25. `mill(s) [half their/your library, rounded up/down | cards equal to <val> | <N> card(s)]`
    if ts.eat_any_word(&["mill", "mills"]) {
        let final_cnt = if ts.eat_any_phrase(&[
            &["half", "their", "library"],
            &["half", "your", "library"],
            &["half", "that", "player's", "library"],
        ]) {
            let rounding = eat_rounding(ts, crate::ast::Rounding::Down);
            ValueExpr::Div {
                expr: Box::new(ValueExpr::PlayerStat {
                    player: actor,
                    stat: crate::ast::PlayerStatKind::CardsInLibrary,
                }),
                denom: 2,
                rounding,
            }
        } else if ts.eat_phrase(&["cards", "equal", "to"]) {
            parse_value_expr(ts)?
        } else {
            let count = if ts.eat_word("a") {
                ValueExpr::Const(1)
            } else {
                parse_value_expr(ts)?
            };
            if !ts.eat_any_word(&["card", "cards"]) {
                return Err(ts.err("expected `card(s)` after `mill`"));
            }
            if let Some(fe) = opt(ts, parse_for_each_expr) {
                if count == ValueExpr::Const(1) {
                    fe
                } else {
                    ValueExpr::Mul(Box::new(count), Box::new(fe))
                }
            } else {
                count
            }
        };
        return Ok((
            vec![counted_zone_op(
                actor,
                ZoneOpKind::Mill,
                SubjectRef::Player(actor),
                vec![ZoneRef {
                    zone: ZoneKind::Library,
                    owner: ZoneOwner::Default,
                }],
                Some(simple_zone_dest(ZoneKind::Graveyard, ZoneOwner::Default)),
                Some(exact_count(final_cnt)),
            )],
            (),
        ));
    }

    // 26. `regenerate(s) <subj>` / `transform(s) <subj>` / `attach(es) <subj> to <host>` / `remove(s) ...`
    if ts.eat_any_word(&["regenerate", "regenerates"]) {
        let subject = parse_subject_ref(ts)?;
        return Ok((
            vec![mutate_obj(
                subject,
                ObjectMutation::StateAction(ObjectStateAction::Regenerate),
                Duration::UntilEndOfTurn,
            )],
            (),
        ));
    }
    if ts.eat_any_word(&["transform", "transforms"]) {
        let subject = parse_subject_ref(ts)?;
        return Ok((
            vec![mutate_obj(
                subject,
                ObjectMutation::StateAction(ObjectStateAction::Transform),
                Duration::Instant,
            )],
            (),
        ));
    }
    if ts.eat_any_word(&["attach", "attaches"]) {
        // `attach to <target> any number of <flt1> [and you may put <dest> attached to <target2> any number of <flt2> [from <zones>]]` (`Bruna`)
        {
            let bcp = ts.checkpoint();
            if ts.eat_word("to")
                && let Ok(target) = try_parse(ts, parse_subject_ref)
                && ts.eat_phrase(&["any", "number", "of"])
                && let Ok(from_battlefield) = try_parse(ts, parse_object_filter)
            {
                let acp = ts.checkpoint();
                if ts.eat_word("and") {
                    let _ = ts.eat_any_phrase(&[&["you", "may"], &["they", "may"]]);
                    if ts.eat_any_word(&["put", "puts"])
                        && let Ok((dest, _mods)) = try_parse(ts, crate::v2::filter::parse_zone_dest)
                        && dest.zone == ZoneKind::Battlefield
                        && ts.eat_phrase(&["attached", "to"])
                        && let Ok(t2) = try_parse(ts, parse_subject_ref)
                        && (t2 == target
                            || matches!(t2, SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It)))
                        && ts.eat_phrase(&["any", "number", "of"])
                        && let Ok(zone_filter) = try_parse(ts, parse_object_filter)
                    {
                        let from_zones = super::parse_from_zone_list(ts).unwrap_or_default();
                        return Ok((
                            vec![Effect::PutAndAttachMany {
                                actor,
                                target,
                                from_battlefield,
                                from_zones,
                                zone_filter,
                            }],
                            (),
                        ));
                    }
                }
                ts.restore(acp);
                return Ok((
                    vec![mutate_obj(
                        SubjectRef::Counted {
                            filter: Box::new(from_battlefield),
                            count: crate::v2::ir::CountSpec {
                                count: ValueExpr::Const(0),
                                up_to: true,
                                any_number: true,
                            },
                        },
                        ObjectMutation::AttachTo(Box::new(target)),
                        Duration::Permanent,
                    )],
                    (),
                ));
            }
            ts.restore(bcp);
        }
        let subject = {
            let acp = ts.checkpoint();
            if ts.eat_word("all")
                && let Ok(mut flt) = try_parse(ts, parse_object_filter)
                && ts.eat_word("enchanting")
                && let Ok(enchanted_host) = try_parse(ts, parse_subject_ref)
            {
                flt.predicates
                    .push(crate::v2::ir::FilterPredicate::AttachedTo(Box::new(
                        enchanted_host,
                    )));
                SubjectRef::All(Box::new(flt))
            } else {
                ts.restore(acp);
                parse_subject_ref(ts)?
            }
        };
        if !ts.eat_word("to") {
            return Err(ts.err("expected `to` in attach clause"));
        }
        let host = if ts.eat_any_phrase(&[
            &["another", "one", "of", "your", "opponents"],
            &["one", "of", "your", "opponents"],
        ]) {
            let _ = ts.eat_phrase(&["chosen", "at", "random"]);
            SubjectRef::Player(PlayerRef::AnyOpponent)
        } else if ts.eat_phrase(&["the", "amassed", "army"]) {
            SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::ThatCreature)
        } else {
            let hcp = ts.checkpoint();
            if ts.eat_word("another")
                && let Ok(mut flt) = try_parse(ts, parse_object_filter)
                && ts.eat_phrase(&["with", "the", "same", "controller"])
            {
                flt.predicates
                    .push(crate::v2::ir::FilterPredicate::SameController);
                flt.predicates
                    .push(crate::v2::ir::FilterPredicate::Exclude(Box::new(
                        SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::ThatPermanent),
                    )));
                SubjectRef::Counted {
                    filter: Box::new(flt),
                    count: exact_count(ValueExpr::Const(1)),
                }
            } else {
                ts.restore(hcp);
                parse_subject_ref(ts)?
            }
        };
        return Ok((
            vec![mutate_obj(
                subject,
                ObjectMutation::AttachTo(Box::new(host)),
                Duration::Permanent,
            )],
            (),
        ));
    }
    if ts.eat_any_word(&["remove", "removes"]) {
        // `remove that counter from <subj> [or card] [or <player_verb_frame>]` (`Clockspinning`)
        {
            let ccp = ts.checkpoint();
            if ts.eat_phrase(&["that", "counter", "from"])
                && let Ok(mut subj) = try_parse(ts, parse_subject_ref)
            {
                if ts.eat_phrase(&["or", "card"]) {
                    subj = SubjectRef::Compound(vec![
                        subj,
                        SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::ThatCard),
                    ]);
                }
                let rem = mutate_obj(subj, ObjectMutation::RemoveChosenCounter, Duration::Instant);
                let ocp = ts.checkpoint();
                if ts.eat_word("or")
                    && let Ok((alt, ())) = try_parse(ts, |s| parse_player_verb_frame(s, actor))
                {
                    return Ok((
                        vec![prompt_choice(
                            actor,
                            ChoiceKind::ChooseBranch(vec![vec![rem], alt]),
                        )],
                        (),
                    ));
                }
                ts.restore(ocp);
                return Ok((vec![rem], ()));
            }
            ts.restore(ccp);
        }
        // `remove a number of <kind> counters equal to <val> from <subj>` (`Jace, Mirror Mage`)
        {
            let ncp = ts.checkpoint();
            if ts.eat_phrase(&["a", "number", "of"])
                && let Ok(kind) = try_parse(ts, parse_counter_kind)
                && ts.eat_any_word(&["counters", "counter"])
                && ts.eat_phrase(&["equal", "to"])
                && let Ok(cnt) = try_parse(ts, parse_value_expr)
                && ts.eat_word("from")
                && let Ok(subject) = try_parse(ts, parse_subject_ref)
            {
                return Ok((
                    vec![mutate_obj(
                        subject,
                        ObjectMutation::RemoveCounters {
                            kind,
                            count: Some(cnt),
                            all: false,
                        },
                        Duration::Instant,
                    )],
                    (),
                ));
            }
            ts.restore(ncp);
        }
        if ts.eat_phrase(&["all", "damage", "marked", "on"])
            && let Ok(subj) = try_parse(ts, parse_subject_ref)
        {
            return Ok((
                vec![mutate_obj(
                    subj,
                    ObjectMutation::StateAction(ObjectStateAction::RemoveAllMarkedDamage),
                    Duration::Instant,
                )],
                (),
            ));
        }
        if ts.eat_any_phrase(&[
            &["those", "counters"],
            &["those", "counter"],
            &["all", "of", "them"],
            &["them", "all"],
            &["them"],
        ]) {
            let subject = if ts.eat_word("from") {
                parse_subject_ref(ts)?
            } else {
                SubjectRef::SelfObject
            };
            return Ok((
                vec![mutate_obj(
                    subject,
                    ObjectMutation::RemoveCounters {
                        kind: CounterKind::Any,
                        count: None,
                        all: true,
                    },
                    Duration::Instant,
                )],
                (),
            ));
        }
        let _ = ts.eat_phrase(&["up", "to"]);
        let deferred_equal_to = ts.eat_phrase(&["a", "number", "of"]);
        let (all, mut count) = if deferred_equal_to {
            (false, None)
        } else if ts.eat_phrase(&["all", "but"]) {
            (false, Some(parse_value_expr(ts)?))
        } else if ts.eat_phrase(&["any", "number", "of"]) {
            (false, Some(ValueExpr::Const(0)))
        } else if ts.eat_word("all") {
            (true, None)
        } else if ts.eat_any_word(&["a", "an"]) {
            (false, Some(ValueExpr::Const(1)))
        } else {
            (false, Some(parse_value_expr(ts)?))
        };
        let kind = if ts.eat_any_word(&["counter", "counters"]) {
            CounterKind::Any
        } else {
            let ck = parse_counter_kind(ts)?;
            if !ts.eat_any_word(&["counter", "counters"]) {
                return Err(ts.err("expected `counter(s)` after counter kind in remove"));
            }
            ck
        };
        if !ts.eat_word("from") {
            return Err(ts.err("expected `from` in remove counters"));
        }
        let _ = ts.eat_word("among");
        let subject = parse_subject_ref(ts)?;
        if deferred_equal_to {
            if !ts.eat_phrase(&["equal", "to"]) {
                return Err(ts.err("expected `equal to <val>` after `a number of counters`"));
            }
            count = Some(parse_value_expr(ts)?);
        }
        let count = if let Some(fe) = opt(ts, parse_for_each_expr) {
            match count {
                Some(ValueExpr::Const(1)) | None => Some(fe),
                Some(base) => Some(ValueExpr::Mul(Box::new(base), Box::new(fe))),
            }
        } else {
            count
        };
        return Ok((
            vec![mutate_obj(
                subject,
                ObjectMutation::RemoveCounters { kind, count, all },
                Duration::Instant,
            )],
            (),
        ));
    }

    // 26b. `give <subj> another counter of that kind`
    {
        let gcp = ts.checkpoint();
        if ts.eat_any_word(&["give", "gives"])
            && let Ok(subject) = try_parse(ts, parse_subject_ref)
            && ts.eat_any_phrase(&[
                &["another", "counter", "of", "that", "kind"],
                &["a", "counter", "of", "that", "kind"],
            ])
        {
            return Ok((
                vec![mutate_obj(
                    subject,
                    ObjectMutation::PutCounters {
                        kind: CounterKind::Any,
                        count: ValueExpr::Const(1),
                    },
                    Duration::Instant,
                )],
                (),
            ));
        }
        ts.restore(gcp);
    }

    // 27. `prevent ... damage ...`
    if ts.eat_any_word(&["prevent", "prevents"]) {
        return Ok((vec![parse_prevent_damage(ts)?], ()));
    }

    // 28. Extended player verbs (voting, meld, convert, unattach, reselect, manifest, planeswalk, repeat, etc.)
    if let Some(res) = super::player_verbs_ext::try_parse_player_verb_ext(ts, actor) {
        return res;
    }

    // 29. Standalone keyword action verbs (`proliferate`, `investigate`, `populate`, `amass`, `adapt`, `goad`, etc.)
    if let Some(eff) = opt(ts, |s| parse_keyword_action_verb(s, actor)) {
        return Ok((vec![eff], ()));
    }

    // `store that result on it` / `store that result on ~` (`Goblin Girder Gang`)
    {
        let scp = ts.checkpoint();
        if ts.eat_phrase(&["store", "that", "result", "on"])
            && (ts.eat_word("it") || ts.eat_tilde())
        {
            return Ok((vec![Effect::StoreDieRollResultOnSource], ()));
        }
        ts.restore(scp);
    }

    // `fold <subj> in half` (`Contortionist`, `Octo Opus`)
    {
        let fcp = ts.checkpoint();
        if ts.eat_any_word(&["fold", "folds"])
            && let Ok(subj) = try_parse(ts, parse_subject_ref)
            && ts.eat_phrase(&["in", "half"])
        {
            return Ok((
                vec![Effect::FoldInHalf {
                    subject: Box::new(subj),
                }],
                (),
            ));
        }
        ts.restore(fcp);
    }

    // `reset(s) your/their coolness` (`Rainbow Dash`)
    {
        let rcp = ts.checkpoint();
        if ts.eat_any_word(&["reset", "resets"])
            && ts.eat_any_word(&["your", "their"])
            && ts.eat_word("coolness")
        {
            return Ok((vec![Effect::ResetCoolness { player: actor }], ()));
        }
        ts.restore(rcp);
    }

    // Vocal/spoken action effect (`Infernius Spawnington III`, `Impounding Lot-Bot`, `Ow`, `Loose Lips`, `An Incident Has Occurred`, `Miss Demeanor`, `Carnivorous Death-Parrot`, `Rod of Spanking`, `Red-Hot Hottie`, `Chivalrous Chevalier`, `Mother of Goons`, `Toy Boat`)
    if let Some(action) = crate::v2::cost::parse_vocal_action_spec(ts) {
        let rep_cp = ts.checkpoint();
        let repeat = if ts.eat_word("once")
            && let Some(fe) = opt(ts, parse_for_each_expr)
        {
            Some(fe)
        } else {
            ts.restore(rep_cp);
            None
        };
        return Ok((
            vec![Effect::PerformVocalAction {
                player: actor,
                action,
                repeat,
            }],
            (),
        ));
    }

    Err(ts.err("expected player verb frame"))
}

fn try_parse_tabletop_player_verb(
    ts: &mut TokenStream<'_>,
    actor: PlayerRef,
) -> Option<Vec<Effect>> {
    let cp = ts.checkpoint();

    // `becomes your teammate` (`Better Than One`)
    if ts.eat_phrase(&["becomes", "your", "teammate"]) {
        return Some(vec![Effect::BecomeTeammate {
            actor,
            of: PlayerRef::You,
        }]);
    }
    ts.restore(cp);

    // `ask(s) a person outside the game ...`
    if ts.eat_any_word(&["ask", "asks"])
        && ts.eat_phrase(&["a", "person", "outside", "the", "game"])
    {
        if let Some(q) = ts.next_quoted() {
            let mut out = vec![Effect::AskPersonOutsideTheGame {
                prompt: crate::v2::ir::BystanderPromptKind::YesNoQuoted(q.to_owned()),
            }];
            let follow_cp = ts.checkpoint();
            if ts.eat_phrase(&["if", "they", "do"])
                && ts.eat_comma()
                && let Ok(then_body) = try_parse(ts, super::parse_sentence_top)
            {
                out.push(Effect::BranchCondition {
                    condition: crate::v2::ir::ConditionExpr::BystanderAnswered { expected: true },
                    then_body,
                    else_body: Vec::new(),
                });
            } else {
                ts.restore(follow_cp);
            }
            return Some(out);
        }
        if ts.eat_phrase(&["if", "the", "story", "of", "what"])
            && ts.eat_phrase(&["will", "happen", "makes", "sense"])
        {
            return Some(vec![Effect::AskPersonOutsideTheGame {
                prompt: crate::v2::ir::BystanderPromptKind::YesNoQuestion(
                    crate::v2::ir::BystanderYesNoQuestion::StoryMakesSense,
                ),
            }]);
        }
        if ts.eat_word("if")
            && let Ok(subj) = try_parse(ts, parse_subject_ref)
            && ts.eat_phrase(&["looks", "dangerous", "to", "them"])
        {
            return Some(vec![Effect::AskPersonOutsideTheGame {
                prompt: crate::v2::ir::BystanderPromptKind::YesNoQuestion(
                    crate::v2::ir::BystanderYesNoQuestion::LooksDangerous(Box::new(subj)),
                ),
            }]);
        }
        if ts.eat_phrase(&["to", "high-five"])
            && let Ok(target) = try_parse(ts, parse_player_ref)
        {
            return Some(vec![Effect::AskPersonOutsideTheGame {
                prompt: crate::v2::ir::BystanderPromptKind::YesNoQuestion(
                    crate::v2::ir::BystanderYesNoQuestion::HighFive(target),
                ),
            }]);
        }
        if ts.eat_word("which")
            && let Ok(filter) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["is", "most", "deserving", "of"])
            && ts.eat_phrase(&["a", "blue", "ribbon"])
        {
            return Some(vec![Effect::AskPersonOutsideTheGame {
                prompt: crate::v2::ir::BystanderPromptKind::ChooseObject {
                    filter: Box::new(filter),
                    criteria: crate::v2::ir::BystanderSelectionCriteria::MostDeservingOfBlueRibbon,
                },
            }]);
        }
        if ts.eat_phrase(&["to", "choose", "which", "of", "them"])
            && eat_most_like_rock_band_tail(ts)
        {
            return Some(vec![Effect::AskPersonOutsideTheGame {
                prompt: crate::v2::ir::BystanderPromptKind::ChooseObject {
                    filter: Box::new(ObjectFilter::default()),
                    criteria: crate::v2::ir::BystanderSelectionCriteria::MostLikeRockBand,
                },
            }]);
        }
        if ts.eat_phrase(&["to", "choose"])
            && let Ok(filter) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["that", "best", "fits", "the", "chosen", "criteria"])
        {
            return Some(vec![Effect::AskPersonOutsideTheGame {
                prompt: crate::v2::ir::BystanderPromptKind::ChooseObject {
                    filter: Box::new(filter),
                    criteria: crate::v2::ir::BystanderSelectionCriteria::BestFitsChosenCriteria,
                },
            }]);
        }
        if ts.eat_phrase(&["to", "rate"])
            && let Ok(subject) = try_parse(ts, |s| {
                if s.eat_phrase(&["its", "new", "art"]) {
                    Ok(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It))
                } else {
                    parse_subject_ref(s)
                }
            })
            && ts.eat_phrase(&["on", "a", "scale", "from"])
            && let Some(min) = ts.next_number(false)
            && ts.eat_word("to")
            && let Some(max) = ts.next_number(false)
        {
            let tail_cp = ts.checkpoint();
            if !(ts.eat_comma()
                && ts.eat_word("where")
                && ts.next_number(false) == Some(max)
                && ts.eat_phrase(&["is", "the", "best"]))
            {
                ts.restore(tail_cp);
            }
            if let (Ok(min_u), Ok(max_u)) = (u32::try_from(min), u32::try_from(max)) {
                return Some(vec![Effect::AskPersonOutsideTheGame {
                    prompt: crate::v2::ir::BystanderPromptKind::RateArtOnScale {
                        subject: Box::new(subject),
                        min: min_u,
                        max: max_u,
                    },
                }]);
            }
        }
    }
    ts.restore(cp);

    // `give(s) <bystander> a one-word clue not on <subj>` (`Guess Your Fate`)
    if ts.eat_any_word(&["give", "gives"])
        && matches!(
            try_parse(ts, parse_player_ref),
            Ok(PlayerRef::PersonOutsideTheGame)
        )
        && ts.eat_phrase(&["a", "one-word", "clue", "not", "on"])
        && let Ok(card) = try_parse(ts, parse_subject_ref)
    {
        return Some(vec![Effect::AskPersonOutsideTheGame {
            prompt: crate::v2::ir::BystanderPromptKind::GiveOneWordClue {
                card: Box::new(card),
            },
        }]);
    }
    ts.restore(cp);

    // `put(s) an art sticker on the empty side of the balancing pole` (`Focused Funambulist`)
    if ts.eat_any_word(&["put", "puts"])
        && ts.eat_phrase(&["an", "art", "sticker", "on"])
        && eat_balancing_pole_empty_side(ts)
    {
        return Some(vec![Effect::PutArtStickerOnBalancingPole { player: actor }]);
    }
    ts.restore(cp);

    // `call(s) someone and ask(s) them to choose one` (`Phone a Friend`)
    if ts.eat_any_word(&["call", "calls"])
        && ts.eat_phrase(&["someone", "and"])
        && ts.eat_any_word(&["ask", "asks"])
        && ts.eat_phrase(&["them", "to", "choose", "one"])
    {
        return Some(vec![Effect::AskPersonOutsideTheGame {
            prompt: crate::v2::ir::BystanderPromptKind::CallAndChooseMode,
        }]);
    }
    ts.restore(cp);

    // Physical dexterity flip (`Chaos Orb`, `Falling Star`, `Orcish Paratroopers`):
    // `flip(s) <subj> [onto (the battlefield|the playing area)] from a height of at least <N> (foot|feet)`
    if ts.eat_any_word(&["flip", "flips"])
        && let Ok(object) = try_parse(ts, parse_subject_ref)
    {
        let onto = if ts.eat_phrase(&["onto", "the", "battlefield"]) {
            Some(crate::v2::ir::PhysicalSurface::Battlefield)
        } else if ts.eat_phrase(&["onto", "the", "playing", "area"]) {
            Some(crate::v2::ir::PhysicalSurface::PlayingArea)
        } else {
            None
        };
        if ts.eat_phrase(&["from", "a", "height", "of", "at", "least"])
            && let Some(n) = ts.next_number(false)
            && let Ok(min_height_feet) = u32::try_from(n)
            && ts.eat_any_word(&["foot", "feet"])
        {
            return Some(vec![Effect::PhysicalFlip {
                object: Box::new(object),
                onto,
                min_height_feet,
            }]);
        }
    }
    ts.restore(cp);

    // `tear(s) <subj> into pieces` (`Chaos Confetti`)
    if ts.eat_any_word(&["tear", "tears"])
        && let Ok(object) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["into", "pieces"])
    {
        return Some(vec![Effect::TearIntoPieces {
            object: Box::new(object),
        }]);
    }
    ts.restore(cp);

    // `throw(s) the pieces onto (the battlefield|the playing area) from a distance of at least <N> feet` (`Chaos Confetti`)
    if ts.eat_any_word(&["throw", "throws"]) && ts.eat_phrase(&["the", "pieces", "onto"]) {
        let onto_opt = if ts.eat_phrase(&["the", "battlefield"]) {
            Some(crate::v2::ir::PhysicalSurface::Battlefield)
        } else if ts.eat_phrase(&["the", "playing", "area"]) {
            Some(crate::v2::ir::PhysicalSurface::PlayingArea)
        } else {
            None
        };
        if let Some(onto) = onto_opt
            && ts.eat_phrase(&["from", "a", "distance", "of", "at", "least"])
            && let Some(n) = ts.next_number(false)
            && let Ok(min_distance_feet) = u32::try_from(n)
            && ts.eat_any_word(&["feet", "foot"])
        {
            return Some(vec![Effect::ThrowPieces {
                onto,
                min_distance_feet,
            }]);
        }
    }
    ts.restore(cp);

    // `remove(s) the pieces from the game` (`Chaos Confetti`)
    if ts.eat_any_word(&["remove", "removes"])
        && ts.eat_phrase(&["the", "pieces", "from", "the", "game"])
    {
        return Some(vec![Effect::RemovePiecesFromGame]);
    }
    ts.restore(cp);

    // `balance(s) (<subj> | a card from outside the game) on (your head | the back of that hand | your body | one of your fingertips)`
    // (`Charm School`, `Volrath's Motion Sensor`, `Phyrexian Librarian`, `Plate Spinning`)
    if ts.eat_any_word(&["balance", "balances"]) {
        let obj_opt = if ts.eat_phrase(&["a", "card", "from", "outside", "the", "game"]) {
            Some(SubjectRef::CardFromOutsideGame)
        } else {
            try_parse(ts, parse_subject_ref).ok()
        };
        if let Some(object) = obj_opt
            && ts.eat_word("on")
        {
            let loc_opt = if ts.eat_phrase(&["your", "head"]) {
                Some(crate::v2::ir::BalanceLocation::YourHead)
            } else if ts.eat_phrase(&["the", "back", "of", "that", "hand"]) {
                Some(crate::v2::ir::BalanceLocation::BackOfChosenHand)
            } else if ts.eat_phrase(&["your", "body"]) {
                Some(crate::v2::ir::BalanceLocation::YourBody)
            } else if ts.eat_phrase(&["one", "of", "your", "fingertips"]) {
                Some(crate::v2::ir::BalanceLocation::OneOfYourFingertips)
            } else {
                None
            };
            if let Some(location) = loc_opt {
                return Some(vec![Effect::BalanceOnBodyPart {
                    player: actor,
                    object: Box::new(object),
                    location,
                }]);
            }
        }
    }
    ts.restore(cp);

    // Physical posture actions (`Working Stiff`, `Skull Saucer`, `Get Your Head in the Game`)
    if ts.eat_any_word(&["straighten", "straightens"])
        && ts.eat_any_phrase(&[&["your", "arms"], &["their", "arms"]])
    {
        return Some(vec![Effect::PhysicalPostureAction {
            player: actor,
            action: crate::v2::ir::PhysicalPostureSetup::StraightenArms,
        }]);
    }
    ts.restore(cp);
    if ts.eat_any_word(&["put", "puts"]) && ts.eat_phrase(&["your", "head", "on", "the", "table"]) {
        return Some(vec![Effect::PhysicalPostureAction {
            player: actor,
            action: crate::v2::ir::PhysicalPostureSetup::PutHeadOnTable,
        }]);
    }
    ts.restore(cp);
    if ts.eat_any_word(&["touch", "touches"])
        && let Ok(subj) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["to", "your", "head"])
    {
        return Some(vec![Effect::PhysicalPostureAction {
            player: actor,
            action: crate::v2::ir::PhysicalPostureSetup::TouchObjectToHead(Box::new(subj)),
        }]);
    }
    ts.restore(cp);

    // `move(s) <flt> to touch <target> [and no other permanents]` (`Cramped Bunker`)
    if ts.eat_any_word(&["move", "moves"])
        && let Ok(filter) = try_parse(ts, parse_object_filter)
        && !filter.is_empty()
        && ts.eat_phrase(&["to", "touch"])
        && let Ok(target) = try_parse(ts, parse_subject_ref)
    {
        let exclusive = ts.eat_phrase(&["and", "no", "other", "permanents"]);
        return Some(vec![Effect::MovePermanentToTouch {
            player: actor,
            filter: Box::new(filter),
            target: Box::new(target),
            exclusive,
        }]);
    }
    ts.restore(cp);

    // `stack(s) <val> dice on top of <target>` (`Boomstacker`)
    if ts.eat_any_word(&["stack", "stacks"])
        && let Ok(count) = try_parse(ts, parse_value_expr)
        && ts.eat_any_word(&["dice", "die"])
        && ts.eat_phrase(&["on", "top", "of"])
        && let Ok(target) = try_parse(ts, parse_subject_ref)
    {
        return Some(vec![Effect::StackDiceOn {
            player: actor,
            count,
            target: Box::new(target),
        }]);
    }
    ts.restore(cp);

    // Timed actions (`Scavenger Hunt`, `Trivia Contest`, `Hot Fix`, `Carnival Barker`, `Modular Monstrosity`):
    // `have/has <N> seconds to <action>`
    if ts.eat_any_word(&["have", "has"])
        && let Some(n) = ts.next_number(false)
        && let Ok(seconds) = u32::try_from(n)
        && ts.eat_any_word(&["seconds", "second"])
        && ts.eat_word("to")
        && let Ok(action) = try_parse(ts, super::parse_sentence_top)
    {
        return Some(vec![Effect::TimedAction {
            player: actor,
            seconds,
            action,
        }]);
    }
    ts.restore(cp);

    // `name(s) something from the chosen category that starts with the same letter as <subj>` (`Trivia Contest`)
    if ts.eat_any_word(&["name", "names"])
        && ts.eat_phrase(&["something", "from", "the", "chosen", "category"])
        && let Some(subj) = parse_same_starting_letter_subject(ts)
    {
        return Some(vec![Effect::NameFromChosenCategory {
            player: actor,
            same_first_letter_as: Box::new(subj),
        }]);
    }
    ts.restore(cp);

    // `[stand up and] say [in a deep, booming voice,] "<phrase>" and (the name of a creature card | <subj>'s name)` (`"Ach! Hans, Run!"`, `Emcee`)
    {
        let stand_up =
            ts.eat_phrase(&["stand", "up", "and"]) || ts.eat_phrase(&["stands", "up", "and"]);
        if ts.eat_any_word(&["say", "says"]) {
            let deep_booming_voice = ts.eat_phrase(&["in", "a", "deep"])
                && ts.eat_comma()
                && ts.eat_phrase(&["booming", "voice"])
                && {
                    let _ = ts.eat_comma();
                    true
                };
            if let Some(phrase) = ts.next_quoted()
                && ts.eat_word("and")
            {
                let target_opt = if ts.eat_phrase(&["the", "name", "of", "a", "creature", "card"]) {
                    Some(crate::v2::ir::SayNameTarget::AnyCreatureCardName)
                } else if ts.eat_phrase(&["that", "creature's", "name"]) {
                    Some(crate::v2::ir::SayNameTarget::SubjectName(Box::new(
                        SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::ThatCreature),
                    )))
                } else {
                    None
                };
                if let Some(name_target) = target_opt {
                    return Some(vec![Effect::SayPhraseWithName {
                        player: actor,
                        phrase: phrase.to_owned(),
                        name_target,
                        stand_up,
                        deep_booming_voice,
                    }]);
                }
            }
        }
    }
    ts.restore(cp);

    // `yell(s) "<phrase>"` (`Exit Through the Grift Shop`, `Surprise Party`)
    if ts.eat_any_word(&["yell", "yells"])
        && let Some(phrase) = ts.next_quoted()
    {
        return Some(vec![Effect::SayPhrase {
            player: actor,
            phrase: phrase.to_owned(),
            yelled: true,
        }]);
    }
    ts.restore(cp);

    // `announce(s) the name of <flt>` (`Exit Through the Grift Shop`)
    if ts.eat_any_word(&["announce", "announces"])
        && ts.eat_phrase(&["the", "name", "of"])
        && let Ok(filter) = try_parse(ts, parse_object_filter)
    {
        return Some(vec![Effect::AnnounceCardName {
            player: actor,
            filter: Box::new(filter),
        }]);
    }
    ts.restore(cp);

    // `is/are turned to stone [until end of turn]` (`Stone-Cold Basilisk`)
    if ts.eat_any_phrase(&[
        &["is", "turned", "to", "stone"],
        &["are", "turned", "to", "stone"],
    ]) {
        let duration = parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
        return Some(vec![mutate_player(
            actor,
            PlayerMutation::TurnedToStone,
            duration,
        )]);
    }
    ts.restore(cp);

    // `choose(s) an inanimate object you own from outside the game` (`Animate Object`)
    if ts.eat_any_word(&["choose", "chooses"])
        && ts.eat_phrase(&[
            "an",
            "inanimate",
            "object",
            "you",
            "own",
            "from",
            "outside",
            "the",
            "game",
        ])
    {
        return Some(vec![Effect::ChooseExternalObject {
            chooser: actor,
            kind: crate::v2::ir::ExternalObjectKind::InanimateObject,
        }]);
    }
    ts.restore(cp);

    // `put(s) onto the battlefield any number of printed <subtypes> tokens ...` (`Surprise Party`)
    if ts.eat_any_word(&["put", "puts"])
        && ts.eat_phrase(&["onto", "the", "battlefield"])
        && ts.eat_phrase(&["any", "number", "of", "printed"])
    {
        let mut subtypes = Vec::new();
        while let Some(w) = ts.peek_word() {
            if w.eq_ignore_ascii_case("tokens") || w.eq_ignore_ascii_case("token") {
                break;
            }
            if let Some(sub) = ts.vocab.lookup_subtype(&w.to_ascii_lowercase()) {
                subtypes.push(sub.to_string());
                ts.next_word();
            } else {
                break;
            }
        }
        if !subtypes.is_empty()
            && ts.eat_any_word(&["tokens", "token"])
            && eat_hidden_token_qualifiers(ts)
        {
            return Some(vec![Effect::PutHiddenPhysicalTokensOntoBattlefield {
                player: actor,
                subtypes,
                non_touching: true,
                hidden_before_cast: true,
                unspotted_before_cast: true,
            }]);
        }
    }
    ts.restore(cp);

    // `lose(s) a finger [until ~ leaves the battlefield]` (`Sly Spy`)
    if ts.eat_any_phrase(&[&["lose", "a", "finger"], &["loses", "a", "finger"]]) {
        let duration = parse_trailing_duration(ts).unwrap_or(Duration::Permanent);
        return Some(vec![mutate_player(
            actor,
            PlayerMutation::LoseFinger,
            duration,
        )]);
    }
    ts.restore(cp);

    // `sign(s) <subj>` (`Letter Bomb`)
    if ts.eat_any_word(&["sign", "signs"])
        && let Ok(target) = try_parse(ts, parse_subject_ref)
    {
        return Some(vec![Effect::SignCard {
            player: actor,
            target: Box::new(target),
        }]);
    }
    ts.restore(cp);

    // `reveal(s) each card they draw until they draw <subj>` (`Letter Bomb`)
    if ts.eat_any_word(&["reveal", "reveals"])
        && ts.eat_phrase(&["each", "card", "they", "draw", "until", "they", "draw"])
        && let Ok(card) = try_parse(ts, parse_subject_ref)
    {
        return Some(vec![Effect::RevealDrawsUntilCard {
            player: actor,
            card: Box::new(card),
        }]);
    }
    ts.restore(cp);

    // `remove(s) an arm or a leg from <subj>` (`The Fallen Apart`)
    if ts.eat_any_word(&["remove", "removes"])
        && ts.eat_phrase(&["an", "arm", "or", "a", "leg", "from"])
        && let Ok(target) = try_parse(ts, parse_subject_ref)
    {
        return Some(vec![Effect::RemoveBodyPart {
            target: Box::new(target),
            choices: vec![
                crate::v2::ir::BodyPartKind::Arm,
                crate::v2::ir::BodyPartKind::Leg,
            ],
        }]);
    }
    ts.restore(cp);

    // `put(s) a toy you own onto the battlefield as a <P>/<T> creature token with that toy's name, colors, and creature types` (`Applejack`)
    if ts.eat_any_word(&["put", "puts"])
        && ts.eat_phrase(&["a", "toy", "you", "own", "onto", "the", "battlefield"])
        && ts.eat_phrase(&["as", "a"])
        && let Some((power, toughness)) = parse_slash_pt_u32(ts)
        && ts.eat_phrase(&["creature", "token"])
        && eat_toy_characteristics_tail(ts)
    {
        return Some(vec![Effect::PutExternalObjectAsToken {
            player: actor,
            object_kind: crate::v2::ir::ExternalObjectKind::Toy,
            power: Some(power),
            toughness: Some(toughness),
            copy_characteristics: true,
        }]);
    }
    ts.restore(cp);

    // `stare(s) down <target> [until end of turn]` (`Fluttershy`)
    if ts.eat_any_word(&["stare", "stares"])
        && ts.eat_word("down")
        && let Ok(target) = try_parse(ts, parse_subject_ref)
    {
        let duration =
            super::subject_verbs::parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
        return Some(vec![Effect::StareDown {
            player: actor,
            target: Box::new(target),
            duration,
        }]);
    }
    ts.restore(cp);

    // `get(s) you target drink` (`Ashnod's Coupon`)
    if ts.eat_any_word(&["get", "gets"]) && ts.eat_phrase(&["you", "target", "drink"]) {
        return Some(vec![Effect::FetchRealWorldItem {
            actor,
            recipient: PlayerRef::You,
            item: crate::v2::ir::RealWorldItem::Drink,
        }]);
    }
    ts.restore(cp);

    // `pay(s) any costs for the drink` (`Ashnod's Coupon`)
    if ts.eat_any_word(&["pay", "pays"]) && ts.eat_phrase(&["any", "costs", "for", "the", "drink"])
    {
        return Some(vec![Effect::PayRealWorldCosts {
            player: actor,
            item: crate::v2::ir::RealWorldItem::Drink,
        }]);
    }
    ts.restore(cp);

    // `introduce(s) <subj> using an introduction you haven't used this game` (`In Residence`)
    if ts.eat_any_word(&["introduce", "introduces"])
        && let Ok(subject) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&[
            "using",
            "an",
            "introduction",
            "you",
            "haven't",
            "used",
            "this",
            "game",
        ])
    {
        return Some(vec![Effect::IntroduceCard {
            player: actor,
            subject: Box::new(subject),
            unique_this_game: true,
        }]);
    }
    ts.restore(cp);

    // `choose(s) <N> of those results` (`Souvenir T-Shirt`)
    if ts.eat_any_word(&["choose", "chooses"])
        && let Some(n) = ts.next_number(false)
        && let Ok(count) = u32::try_from(n)
        && ts.eat_phrase(&["of", "those", "results"])
    {
        return Some(vec![Effect::ChooseDieResults {
            player: actor,
            count,
        }]);
    }
    ts.restore(cp);

    // `roll(s) <count> six-sided dice onto the battlefield from a height of at least <val> inches` (`Ol' Buzzbark`)
    if ts.eat_any_word(&["roll", "rolls"])
        && let Ok(count) = try_parse(ts, parse_value_expr)
        && ts.eat_phrase(&["six-sided", "dice"])
        && let Some(surface) = parse_onto_physical_surface(ts)
        && ts.eat_phrase(&["from", "a", "height", "of", "at", "least"])
        && let Ok(min_height_inches) = try_parse(ts, parse_value_expr)
        && ts.eat_any_word(&["inch", "inches"])
    {
        return Some(vec![Effect::RollDiceOntoSurface {
            player: actor,
            count,
            sides: 6,
            surface,
            min_height_inches,
        }]);
    }
    ts.restore(cp);

    // `drop(s) (<N> cards you own from outside the game | those cards)[,] [one at a time[,]] onto the playing area from a height of at least <N> foot/feet`
    // (`Cover the Spot`, `Landfill`)
    if ts.eat_any_word(&["drop", "drops"]) {
        let src_opt = if ts.eat_phrase(&["those", "cards"]) {
            Some(crate::v2::ir::PhysicalCardSource::ThoseCards)
        } else {
            parse_outside_game_card_count(ts).map(crate::v2::ir::PhysicalCardSource::OutsideGame)
        };
        if let Some(source) = src_opt {
            let _ = ts.eat_comma();
            let one_at_a_time = ts.eat_phrase(&["one", "at", "a", "time"]);
            let _ = ts.eat_comma();
            if let Some(onto) = parse_onto_physical_surface(ts)
                && ts.eat_phrase(&["from", "a", "height", "of", "at", "least"])
                && let Some(h) = ts.next_number(true)
                && let Ok(min_height_feet) = u32::try_from(h)
                && ts.eat_any_word(&["foot", "feet"])
            {
                return Some(vec![Effect::PhysicalDropCards {
                    player: actor,
                    source,
                    onto,
                    one_at_a_time,
                    min_height_feet,
                }]);
            }
        }
    }
    ts.restore(cp);

    // `throw(s) <N> card(s) you own from outside the game onto the playing area from a distance of [at least] <N> feet` (`Dart Throw`, `Knife and Death`)
    if ts.eat_any_word(&["throw", "throws"])
        && let Some((source, onto, min_distance_feet)) = parse_throw_outside_cards_tail(ts)
    {
        return Some(vec![Effect::PhysicalThrowCards {
            player: actor,
            source,
            onto,
            one_at_a_time: false,
            min_distance_feet,
        }]);
    }
    ts.restore(cp);

    // `stack(s) dice on top of one another` (`Squirrel Stack`)
    if ts.eat_any_word(&["stack", "stacks"])
        && ts.eat_phrase(&["dice", "on", "top", "of", "one", "another"])
    {
        return Some(vec![Effect::StackDiceOnOneAnother { player: actor }]);
    }
    ts.restore(cp);

    // `jump(s) <obj> over any number of <flt>` (`Devil K. Nevil`)
    if ts.eat_any_word(&["jump", "jumps"])
        && let Ok(object) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["over", "any", "number", "of"])
        && let Ok(filter) = try_parse(ts, parse_object_filter)
    {
        return Some(vec![Effect::PhysicalJumpOver {
            player: actor,
            object: Box::new(object),
            filter: Box::new(filter),
        }]);
    }
    ts.restore(cp);

    // `spin(s) <obj> in the middle of the table so that it rotates completely at least once` (`Pointy Finger of Doom`)
    if ts.eat_any_word(&["spin", "spins"])
        && let Ok(object) = try_parse(ts, parse_subject_ref)
        && ts.eat_phrase(&["in", "the", "middle", "of", "the", "table"])
        && eat_spin_rotates_completely_tail(ts)
    {
        return Some(vec![Effect::SpinObject {
            player: actor,
            object: Box::new(object),
            min_rotations: 1,
        }]);
    }
    ts.restore(cp);

    // `sing(s) at least <N> words of a song, at least one of which is the chosen word` (`Clam Session`)
    if ts.eat_any_word(&["sing", "sings"])
        && ts.eat_phrase(&["at", "least"])
        && let Some(n) = ts.next_number(false)
        && let Ok(min_words) = u32::try_from(n)
        && ts.eat_phrase(&["words", "of", "a", "song"])
        && eat_song_chosen_word_tail(ts)
    {
        return Some(vec![Effect::SingSongWithChosenWord {
            player: actor,
            min_words,
        }]);
    }
    ts.restore(cp);

    // `say(s) the flavor text on a card in your hand` (`Everythingamajig`, `My First Tome`)
    if ts.eat_any_word(&["say", "says"])
        && ts.eat_phrase(&[
            "the", "flavor", "text", "on", "a", "card", "in", "your", "hand",
        ])
    {
        return Some(vec![Effect::SayFlavorTextFromHand { player: actor }]);
    }
    ts.restore(cp);

    // `reveal(s) a card in your hand, covering the artist credit` (`Squirrel Farm`)
    if ts.eat_any_word(&["reveal", "reveals"])
        && ts.eat_phrase(&["a", "card", "in", "your", "hand"])
        && ts.eat_comma()
        && ts.eat_phrase(&["covering", "the", "artist", "credit"])
    {
        return Some(vec![Effect::RevealCardCoveringArtist { player: actor }]);
    }
    ts.restore(cp);

    // `guess(es) (that card's name | the artist | which it is)` (`Everythingamajig`, `My First Tome`, `Squirrel Farm`, `Blufferfish`)
    if ts.eat_any_word(&["guess", "guesses"]) {
        if ts.eat_phrase(&["that", "card's", "name"]) {
            return Some(vec![Effect::GuessCardAttribute {
                guesser: actor,
                attribute: crate::v2::ir::CardGuessAttribute::Name,
            }]);
        }
        if ts.eat_phrase(&["the", "artist"]) {
            return Some(vec![Effect::GuessCardAttribute {
                guesser: actor,
                attribute: crate::v2::ir::CardGuessAttribute::Artist,
            }]);
        }
        if ts.eat_phrase(&["which", "it", "is"]) {
            return Some(vec![Effect::GuessTruthValue { guesser: actor }]);
        }
    }
    ts.restore(cp);

    // `tell(s) you a statement about themselves and secretly notes whether it's true or false` (`Blufferfish`)
    if ts.eat_any_word(&["tell", "tells"])
        && let Ok(listener) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["a", "statement", "about", "themselves"])
        && eat_secretly_notes_truth_tail(ts)
    {
        return Some(vec![Effect::TellStatementAndNoteTruth {
            speaker: actor,
            listener,
        }]);
    }
    ts.restore(cp);

    // `look(s) at the top card of your library and chooses a word on that card` (`Spelling Bee`)
    if ts.eat_any_word(&["look", "looks"])
        && ts.eat_word("at")
        && ts.eat_phrase(&["the", "top", "card", "of", "your", "library"])
        && eat_chooses_word_on_that_card_tail(ts)
    {
        return Some(vec![Effect::ChooseWordOnTopLibraryCard {
            chooser: actor,
            library_owner: PlayerRef::You,
        }]);
    }
    ts.restore(cp);

    // `spell(s) that word` (`Spelling Bee`)
    if ts.eat_any_word(&["spell", "spells"]) && ts.eat_phrase(&["that", "word"]) {
        return Some(vec![Effect::SpellChosenWord { speller: actor }]);
    }
    ts.restore(cp);

    // `ask(s) <target_player> a yes-or-no question` (`Frankie Peanuts`)
    if ts.eat_any_word(&["ask", "asks"])
        && let Ok(target) = try_parse(ts, parse_player_ref)
        && ts.eat_phrase(&["a", "yes-or-no", "question"])
    {
        return Some(vec![Effect::AskYesOrNoQuestion {
            asker: actor,
            target,
        }]);
    }
    ts.restore(cp);

    // `answer(s) the question truthfully and abides by that answer if able [until end of turn]` (`Frankie Peanuts`)
    if ts.eat_any_word(&["answer", "answers"])
        && ts.eat_phrase(&["the", "question", "truthfully"])
        && eat_abides_by_answer_tail(ts)
    {
        let duration =
            super::subject_verbs::parse_trailing_duration(ts).unwrap_or(Duration::UntilEndOfTurn);
        return Some(vec![Effect::AnswerTruthfullyAndAbide {
            player: actor,
            duration,
        }]);
    }
    ts.restore(cp);

    // `head(s) to <host>.com and click(s) <label>` (`Urza, Academy Headmaster`, `Urza's Fun House`)
    if ts.eat_any_word(&["head", "heads"])
        && ts.eat_word("to")
        && let Some(host) = ts.next_word()
        && ts.eat_period()
        && let Some(tld) = ts.next_word()
        && ts.eat_word("and")
        && ts.eat_any_word(&["click", "clicks"])
    {
        let mut label_parts: Vec<String> = Vec::new();
        while !ts.is_eof() {
            match ts.peek().map(|t| &t.kind) {
                Some(TokenKind::Period) => break,
                Some(TokenKind::Plus) => {
                    ts.next_tok();
                    if let Some(n) = ts.next_number(false) {
                        label_parts.push(format!("+{n}"));
                    }
                }
                Some(TokenKind::Minus) => {
                    ts.next_tok();
                    if let Some(n) = ts.next_number(false) {
                        label_parts.push(format!("-{n}"));
                    }
                }
                Some(TokenKind::Tilde) => {
                    ts.next_tok();
                    label_parts.push("~".to_string());
                }
                Some(TokenKind::Word(_)) => {
                    if let Some(w) = ts.next_word() {
                        label_parts.push(w.to_string());
                    }
                }
                _ => break,
            }
        }
        if !label_parts.is_empty() {
            return Some(vec![Effect::ConsultExternalWebsite {
                url: format!("{host}.{tld}"),
                button_label: label_parts.join(" "),
            }]);
        }
    }
    ts.restore(cp);

    // `use(s) a unique item that completely fits on ~ for each knickknack counter` (`Tchotchke Elemental`)
    if ts.eat_any_word(&["use", "uses"])
        && ts.eat_phrase(&["a", "unique", "item", "that", "completely", "fits", "on"])
        && let Ok(subject) = try_parse(ts, parse_subject_ref)
        && eat_for_each_knickknack_counter(ts)
    {
        return Some(vec![Effect::RequirePhysicalRepresentation {
            subject: Box::new(subject),
            representation: crate::v2::ir::PhysicalRepresentation::UniqueItemFittingOnSelf,
            cease_to_exist_otherwise: false,
        }]);
    }
    ts.restore(cp);

    // `look(s) at and rearrange(s) the cards in your library` (`Hot Fix`)
    if ts.eat_any_phrase(&[
        &["look", "at", "and", "rearrange"],
        &["looks", "at", "and", "rearranges"],
    ]) && ts.eat_phrase(&["the", "cards", "in", "your", "library"])
    {
        return Some(vec![Effect::LookAndRearrangeLibrary { player: actor }]);
    }
    ts.restore(cp);

    // `laud(s) <flt> to any people outside the game` (`Carnival Barker`)
    if ts.eat_any_word(&["laud", "lauds"])
        && let Ok(filter) = try_parse(ts, parse_object_filter)
        && !filter.is_empty()
        && ts.eat_phrase(&["to", "any", "people", "outside", "the", "game"])
    {
        return Some(vec![Effect::LaudObjectToOutsidePeople {
            player: actor,
            filter: Box::new(filter),
        }]);
    }
    ts.restore(cp);

    None
}

fn parse_unchosen_for_named_self_today(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["you", "haven't", "chosen", "for", "a", "card", "named"])
        && (ts.eat_tilde() || super::exotic_patterns::parse_proper_name_string(ts).is_some())
        && ts.eat_word("today")
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_most_like_rock_band_tail(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["is", "most", "like", "a", "rock", "band"])
}

fn eat_balancing_pole_empty_side(ts: &mut TokenStream<'_>) -> bool {
    ts.eat_phrase(&["the", "empty", "side", "of", "the", "balancing", "pole"])
}

fn parse_same_starting_letter_subject(ts: &mut TokenStream<'_>) -> Option<SubjectRef> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["that", "starts", "with", "the", "same", "letter", "as"])
        && let Ok(subj) = try_parse(ts, parse_subject_ref)
    {
        return Some(subj);
    }
    ts.restore(cp);
    None
}

/// Parse possessive object reference (`its`, `~'s`, `target creature's`, `that creature's`, `<subj> 's`).
fn try_parse_possessive_subject(ts: &mut TokenStream<'_>) -> Option<SubjectRef> {
    let cp = ts.checkpoint();
    if ts.eat_word("its") {
        return Some(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It));
    }
    if ts.eat_tilde() && ts.eat_word("'s") {
        return Some(SubjectRef::SelfObject);
    }
    if ts.eat_phrase(&["another", "target", "creature's"]) {
        return Some(SubjectRef::TargetObject {
            filter: Box::new(ObjectFilter {
                any_types: crate::ast::CardTypeMask::CREATURE,
                ..Default::default()
            }),
            count: crate::v2::ir::TargetCount::Exact(1),
            another: true,
        });
    }
    if ts.eat_phrase(&["target", "creature's"]) {
        return Some(SubjectRef::TargetObject {
            filter: Box::new(ObjectFilter {
                any_types: crate::ast::CardTypeMask::CREATURE,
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
    if ts.eat_phrase(&["that", "permanent's"]) {
        return Some(SubjectRef::Anaphora(
            crate::v2::ir::AnaphoraRef::ThatPermanent,
        ));
    }
    if ts.eat_phrase(&["equipped", "creature's"]) {
        return Some(SubjectRef::Anaphora(
            crate::v2::ir::AnaphoraRef::EquippedCreature,
        ));
    }
    if ts.eat_phrase(&["enchanted", "creature's"]) {
        return Some(SubjectRef::Anaphora(
            crate::v2::ir::AnaphoraRef::EnchantedCreature,
        ));
    }
    if ts.eat_phrase(&["the", "chosen", "creature's"]) {
        return Some(SubjectRef::Anaphora(
            crate::v2::ir::AnaphoraRef::ThatCreature,
        ));
    }
    if let Ok(s) = try_parse(ts, parse_subject_ref)
        && ts.eat_word("'s")
    {
        return Some(s);
    }
    ts.restore(cp);
    None
}

/// Parse `<other>'s power and toughness` (handling `its`, `~'s`, `that creature's`, `that permanent's`,
/// or `<subj> 's`), returning `<other>`.
pub(super) fn try_parse_possessive_pt_owner(ts: &mut TokenStream<'_>) -> Option<SubjectRef> {
    let cp = ts.checkpoint();
    let owner = if ts.eat_word("its") {
        Some(SubjectRef::Anaphora(crate::v2::ir::AnaphoraRef::It))
    } else if ts.eat_tilde() && ts.eat_word("'s") {
        Some(SubjectRef::SelfObject)
    } else if ts.eat_phrase(&["that", "creature's"]) {
        Some(SubjectRef::Anaphora(
            crate::v2::ir::AnaphoraRef::ThatCreature,
        ))
    } else if ts.eat_phrase(&["that", "permanent's"]) {
        Some(SubjectRef::Anaphora(
            crate::v2::ir::AnaphoraRef::ThatPermanent,
        ))
    } else if ts.eat_phrase(&["the", "chosen", "creature's"]) {
        Some(SubjectRef::Anaphora(
            crate::v2::ir::AnaphoraRef::ThatCreature,
        ))
    } else if let Ok(s) = try_parse(ts, parse_subject_ref)
        && ts.eat_word("'s")
    {
        Some(s)
    } else {
        None
    };
    if let Some(subj) = owner
        && ts.eat_phrase(&["power", "and", "toughness"])
    {
        return Some(subj);
    }
    ts.restore(cp);
    None
}

fn try_eat_and_object_state_verb(
    ts: &mut TokenStream<'_>,
) -> Option<(ObjectStateAction, Duration)> {
    let cp = ts.checkpoint();
    if ts.eat_word("and") {
        let res = if ts.eat_any_word(&["goad", "goads"]) {
            Some((ObjectStateAction::Goad, Duration::UntilYourNextTurn))
        } else if ts.eat_any_word(&["suspect", "suspects"]) {
            Some((ObjectStateAction::Suspect, Duration::Permanent))
        } else if ts.eat_any_word(&["detain", "detains"]) {
            Some((ObjectStateAction::Detain, Duration::UntilYourNextTurn))
        } else if ts.eat_any_word(&["exert", "exerts"]) {
            Some((ObjectStateAction::Exert, Duration::Instant))
        } else if ts.eat_any_word(&["transform", "transforms"]) {
            Some((ObjectStateAction::Transform, Duration::Instant))
        } else {
            None
        };
        if res.is_some() {
            return res;
        }
    }
    ts.restore(cp);
    None
}

fn try_eat_single_characteristic(ts: &mut TokenStream<'_>) -> Option<CharacteristicKind> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["a", "letter"]) {
        return Some(CharacteristicKind::Letter);
    }
    if ts.eat_phrase(&["an", "artist"]) {
        return Some(CharacteristicKind::Artist);
    }
    if ts.eat_phrase(&["a", "watermark"]) {
        return Some(CharacteristicKind::Watermark);
    }
    if ts.eat_phrase(&["a", "rarity"]) {
        return Some(CharacteristicKind::Rarity);
    }
    if ts.eat_phrase(&["a", "number"]) {
        let gcp = ts.checkpoint();
        if ts.eat_phrase(&["greater", "than"])
            && let Some(n) = ts.next_number(false)
        {
            let min = u8::try_from(n.saturating_add(1).max(0)).unwrap_or(1);
            return Some(CharacteristicKind::NumberAtLeast(min));
        }
        ts.restore(gcp);
        let ocp = ts.checkpoint();
        if let Some(n) = ts.next_number(false) {
            let v = u8::try_from(n.max(0)).unwrap_or(0);
            if ts.eat_phrase(&["or", "greater"]) {
                return Some(CharacteristicKind::NumberAtLeast(v));
            }
            if ts.eat_phrase(&["or", "less"]) {
                return Some(CharacteristicKind::NumberAtMost(v));
            }
        }
        ts.restore(ocp);
        let bcp = ts.checkpoint();
        if ts.eat_word("between")
            && let Some(lo) = ts.next_number(false)
            && ts.eat_word("and")
            && let Some(hi) = ts.next_number(false)
        {
            let exclude_previously_chosen = ts
                .eat_phrase(&["that", "hasn't", "been", "chosen", "yet"])
                || ts.eat_phrase(&["that", "hasn't", "been", "chosen"]);
            return Some(CharacteristicKind::NumberInRange {
                min: u8::try_from(lo.max(0)).unwrap_or(0),
                max: u8::try_from(hi.max(0)).unwrap_or(0),
                exclude_previously_chosen,
            });
        }
        ts.restore(bcp);
        return Some(CharacteristicKind::Number);
    }
    if ts.eat_phrase(&["a", "nonbasic", "land", "type"]) {
        return Some(CharacteristicKind::NonbasicLandType);
    }
    if ts.eat_phrase(&["a", "basic", "land", "type"]) {
        return Some(CharacteristicKind::BasicLandType);
    }
    if ts.eat_phrase(&["a", "land", "type"]) {
        return Some(CharacteristicKind::LandType);
    }
    if ts.eat_phrase(&["a", "creature", "type"]) {
        return Some(CharacteristicKind::CreatureType);
    }
    if ts.eat_phrase(&["a", "card", "type"]) {
        return Some(CharacteristicKind::CardType);
    }
    if ts.eat_phrase(&["a", "permanent", "type"]) {
        return Some(CharacteristicKind::PermanentType);
    }
    if ts.eat_phrase(&["a", "color"]) {
        return Some(CharacteristicKind::Color);
    }
    if ts.eat_phrase(&["a", "nonland", "card", "name"]) {
        return Some(CharacteristicKind::NonlandCardName);
    }
    if ts.eat_phrase(&["a", "card", "name"]) {
        return Some(CharacteristicKind::CardName);
    }
    ts.restore(cp);
    None
}

fn parse_proper_name_option_list(ts: &mut TokenStream<'_>) -> Option<Vec<String>> {
    let cp = ts.checkpoint();
    let mut items = Vec::new();
    loop {
        let mut words = Vec::new();
        while let Some(w) = ts.peek_word() {
            if w.eq_ignore_ascii_case("and") || w.eq_ignore_ascii_case("or") {
                break;
            }
            let first_upper = w.chars().next().is_some_and(char::is_uppercase);
            let connector = !words.is_empty()
                && matches!(w, "of" | "the" | "to" | "in" | "for" | "from" | "on");
            if first_upper || connector {
                ts.next_word();
                words.push(w.to_string());
            } else {
                break;
            }
        }
        if words.is_empty() {
            break;
        }
        items.push(words.join(" "));
        let sep_cp = ts.checkpoint();
        let had_comma = ts.eat_comma();
        let had_conj = ts.eat_any_word(&["and", "or"]);
        if !had_comma && !had_conj {
            ts.restore(sep_cp);
            break;
        }
    }
    if items.len() >= 2 {
        Some(items)
    } else {
        ts.restore(cp);
        None
    }
}

fn try_parse_named_choice_options(ts: &mut TokenStream<'_>) -> Option<Vec<String>> {
    let cp = ts.checkpoint();
    // 1. Quoted option list: `"left" or "right."` (`Raging River`)
    if let Some(first_q) = ts.next_quoted() {
        let mut opts = vec![first_q.trim_end_matches('.').to_string()];
        let mut saw_or = false;
        loop {
            let lcp = ts.checkpoint();
            let had_comma = ts.eat_comma();
            let had_or = ts.eat_word("or");
            if (had_comma || had_or)
                && let Some(next_q) = ts.next_quoted()
            {
                saw_or |= had_or;
                opts.push(next_q.trim_end_matches('.').to_string());
                continue;
            }
            ts.restore(lcp);
            break;
        }
        if opts.len() >= 2 && saw_or {
            return Some(opts);
        }
        ts.restore(cp);
    }
    // 2. Unquoted 1-2 word option list with `or` (`draw step, main phase, or combat phase`, `fame or fortune`, `money, friends, or secrets`)
    let mut opts = Vec::new();
    let mut saw_or = false;
    loop {
        let mut words = Vec::new();
        while words.len() < 2
            && let Some(w) = ts.peek_word()
        {
            if w.eq_ignore_ascii_case("or")
                || w.eq_ignore_ascii_case("and")
                || w.eq_ignore_ascii_case("then")
                || w.eq_ignore_ascii_case("if")
                || w.eq_ignore_ascii_case("unless")
            {
                break;
            }
            ts.next_word();
            words.push(w.to_ascii_lowercase());
        }
        if words.is_empty() {
            break;
        }
        opts.push(words.join(" "));
        let lcp = ts.checkpoint();
        let had_comma = ts.eat_comma();
        let had_or = ts.eat_word("or");
        if had_or {
            saw_or = true;
            continue;
        }
        if had_comma {
            continue;
        }
        ts.restore(lcp);
        break;
    }
    if opts.len() >= 2
        && saw_or
        && (ts.is_eof()
            || matches!(
                ts.peek().map(|t| &t.kind),
                Some(TokenKind::Period | TokenKind::Comma | TokenKind::Semicolon)
            ))
    {
        return Some(opts);
    }
    ts.restore(cp);
    None
}

fn same_way_kind_from_subject(subject: &SubjectRef) -> crate::v2::ir::SameWayKind {
    use crate::ast::CardTypeMask;
    use crate::v2::ir::SameWayKind;

    let mask = match subject {
        SubjectRef::All(f)
        | SubjectRef::Group(f)
        | SubjectRef::Each(f)
        | SubjectRef::Counted { filter: f, .. }
        | SubjectRef::TargetObject { filter: f, .. } => f.all_types.union(f.any_types),
        _ => CardTypeMask::EMPTY,
    };
    if mask == CardTypeMask::ARTIFACT {
        SameWayKind::ExchangeArtifacts
    } else {
        SameWayKind::ExchangeFilter(mask)
    }
}

fn parse_trivia_category_atom(ts: &mut TokenStream<'_>) -> Option<crate::v2::ir::TriviaCategory> {
    use crate::v2::ir::TriviaCategory;
    let cp = ts.checkpoint();
    let cat = if ts.eat_phrase(&["white", "card"]) {
        Some(TriviaCategory::WhiteCard)
    } else if ts.eat_phrase(&["blue", "card"]) {
        Some(TriviaCategory::BlueCard)
    } else if ts.eat_phrase(&["black", "card"]) {
        Some(TriviaCategory::BlackCard)
    } else if ts.eat_phrase(&["red", "card"]) {
        Some(TriviaCategory::RedCard)
    } else if ts.eat_phrase(&["green", "card"]) {
        Some(TriviaCategory::GreenCard)
    } else if ts.eat_phrase(&["artifact", "card"]) {
        Some(TriviaCategory::ArtifactCard)
    } else if ts.eat_phrase(&["enchantment", "card"]) {
        Some(TriviaCategory::EnchantmentCard)
    } else if ts.eat_phrase(&["instant", "card"]) {
        Some(TriviaCategory::InstantCard)
    } else if ts.eat_phrase(&["sorcery", "card"]) {
        Some(TriviaCategory::SorceryCard)
    } else if ts.eat_phrase(&["creature", "card"]) {
        Some(TriviaCategory::CreatureCard)
    } else if ts.eat_phrase(&["land", "card"]) {
        Some(TriviaCategory::LandCard)
    } else if ts.eat_phrase(&["planeswalker", "card"]) {
        Some(TriviaCategory::PlaneswalkerCard)
    } else if ts.eat_phrase(&["creature", "type"]) {
        Some(TriviaCategory::CreatureType)
    } else if ts.eat_phrase(&["named", "mechanic"]) {
        Some(TriviaCategory::NamedMechanic)
    } else if ts.eat_phrase(&["legendary", "card"]) {
        Some(TriviaCategory::LegendaryCard)
    } else if ts.eat_word("expansion") {
        Some(TriviaCategory::Expansion)
    } else {
        None
    };
    if cat.is_none() {
        ts.restore(cp);
    }
    cat
}

fn parse_trivia_category_list(
    ts: &mut TokenStream<'_>,
) -> Option<Vec<crate::v2::ir::TriviaCategory>> {
    let cp = ts.checkpoint();
    let mut cats = Vec::new();
    let first = parse_trivia_category_atom(ts)?;
    cats.push(first);
    let mut saw_or = false;
    loop {
        let item_cp = ts.checkpoint();
        let had_comma = ts.eat_comma();
        let had_or = ts.eat_word("or");
        if !had_comma && !had_or {
            ts.restore(item_cp);
            break;
        }
        if had_or {
            saw_or = true;
        }
        if let Some(next_cat) = parse_trivia_category_atom(ts) {
            cats.push(next_cat);
            if had_or {
                break;
            }
        } else {
            ts.restore(item_cp);
            break;
        }
    }
    if cats.len() >= 2 && saw_or {
        Some(cats)
    } else {
        ts.restore(cp);
        None
    }
}

fn parse_slash_pt_u32(ts: &mut TokenStream<'_>) -> Option<(u32, u32)> {
    let cp = ts.checkpoint();
    if let Some((p, t)) = ts.next_base_pt()
        && let (Ok(pu), Ok(tu)) = (u32::try_from(p), u32::try_from(t))
    {
        return Some((pu, tu));
    }
    ts.restore(cp);
    None
}

fn parse_onto_physical_surface(ts: &mut TokenStream<'_>) -> Option<crate::v2::ir::PhysicalSurface> {
    if ts.eat_phrase(&["onto", "the", "battlefield"]) {
        Some(crate::v2::ir::PhysicalSurface::Battlefield)
    } else if ts.eat_phrase(&["onto", "the", "playing", "area"]) {
        Some(crate::v2::ir::PhysicalSurface::PlayingArea)
    } else {
        None
    }
}

fn parse_outside_game_card_count(ts: &mut TokenStream<'_>) -> Option<u32> {
    let cp = ts.checkpoint();
    if let Some(n) = ts.next_number(true)
        && let Ok(cnt) = u32::try_from(n)
        && ts.eat_any_word(&["card", "cards"])
        && ts.eat_phrase(&["you", "own", "from", "outside", "the", "game"])
    {
        return Some(cnt);
    }
    ts.restore(cp);
    None
}

pub(super) fn parse_throw_outside_cards_tail(
    ts: &mut TokenStream<'_>,
) -> Option<(
    crate::v2::ir::PhysicalCardSource,
    crate::v2::ir::PhysicalSurface,
    u32,
)> {
    let cp = ts.checkpoint();
    if let Some(cnt) = parse_outside_game_card_count(ts)
        && let Some(onto) = parse_onto_physical_surface(ts)
        && ts.eat_phrase(&["from", "a", "distance", "of"])
    {
        let _ = ts.eat_phrase(&["at", "least"]);
        if let Some(d) = ts.next_number(true)
            && let Ok(min_distance_feet) = u32::try_from(d)
            && ts.eat_any_word(&["foot", "feet"])
        {
            return Some((
                crate::v2::ir::PhysicalCardSource::OutsideGame(cnt),
                onto,
                min_distance_feet,
            ));
        }
    }
    ts.restore(cp);
    None
}

fn eat_toy_characteristics_tail(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["with", "that", "toy's", "name"])
        && ts.eat_comma()
        && ts.eat_word("colors")
        && ts.eat_comma()
        && ts.eat_phrase(&["and", "creature", "types"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_spin_rotates_completely_tail(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["so", "that", "it", "rotates", "completely"])
        && ts.eat_phrase(&["at", "least", "once"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_song_chosen_word_tail(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_comma()
        && ts.eat_phrase(&["at", "least", "one", "of", "which"])
        && ts.eat_phrase(&["is", "the", "chosen", "word"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_secretly_notes_truth_tail(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["and", "secretly", "notes", "whether"])
        && ts.eat_phrase(&["it's", "true", "or", "false"])
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_chooses_word_on_that_card_tail(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["and", "chooses", "a", "word", "on"]) && ts.eat_phrase(&["that", "card"]) {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_abides_by_answer_tail(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["and", "abides", "by", "that", "answer", "if", "able"]) {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_for_each_knickknack_counter(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["for", "each", "knickknack", "counter"]) {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_hidden_token_qualifiers(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["that", "aren't", "touching", "each", "other"])
        && ts.eat_comma()
        && eat_hid_before_cast_clause(ts)
        && ts.eat_comma()
        && eat_unspotted_before_cast_clause(ts)
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_hid_before_cast_clause(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_word("that")
        && matches!(try_parse(ts, parse_player_ref), Ok(PlayerRef::You))
        && ts.eat_phrase(&["hid", "on", "the", "battlefield"])
        && ts.eat_phrase(&["before", "you", "cast"])
        && ts.eat_tilde()
    {
        return true;
    }
    ts.restore(cp);
    false
}

fn eat_unspotted_before_cast_clause(ts: &mut TokenStream<'_>) -> bool {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["and", "that", "weren't", "spotted", "by"])
        && matches!(try_parse(ts, parse_player_ref), Ok(PlayerRef::AnyOpponent))
        && ts.eat_phrase(&["before", "you", "cast"])
        && ts.eat_tilde()
    {
        return true;
    }
    ts.restore(cp);
    false
}
