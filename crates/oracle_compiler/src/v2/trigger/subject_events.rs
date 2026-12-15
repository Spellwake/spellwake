//! Subject-headed trigger verbs and post-subject trigger qualifiers for `v2`.

use crate::ast::{CardTypeMask, CombatState, CompareOp, ControllerRelation, PlayerStatKind};
use crate::v2::filter::{
    parse_counter_kind, parse_keyword_kind, parse_object_filter, parse_player_ref,
    parse_subject_ref, parse_zone_ref,
};
use crate::v2::ir::{
    AnaphoraRef, ConditionExpr, ConditionFlag, CountSpec, CounterTriggerKind, EventCheckKind,
    FilterConditionKind, FilterFlags, FilterPredicate, ObjectFilter, ObjectStateKind,
    PlayerConditionKind, PlayerObjectTriggerKind, PlayerRef, PlayerTriggerKind, PriorActionKind,
    SubjectConditionKind, SubjectRef, SubjectTriggerKind, TriggerCauseKind, TriggerEvent,
    ValueExpr, ZoneKind, ZoneOwner, ZoneRef,
};
use crate::v2::lexer::TokenKind;
use crate::v2::parser::{PResult, TokenStream, opt, try_parse};
use crate::v2::value::parse_value_expr;

fn subject_filter_mut(subject: &mut SubjectRef) -> Option<&mut ObjectFilter> {
    match subject {
        SubjectRef::Group(flt)
        | SubjectRef::All(flt)
        | SubjectRef::Each(flt)
        | SubjectRef::Counted { filter: flt, .. } => Some(flt),
        _ => None,
    }
}

/// Consume optional post-subject relative qualifiers before a subject-headed trigger verb
/// ONLY when they can be encoded faithfully into the subject's [`ObjectFilter`] or a
/// paired trigger condition.
pub(super) fn eat_subject_post_qualifiers(
    ts: &mut TokenStream<'_>,
    subject: &mut SubjectRef,
) -> Option<ConditionExpr> {
    let mut extra_cond: Option<ConditionExpr> = None;
    if matches!(subject, SubjectRef::Anaphora(AnaphoraRef::ThatCreature)) {
        let pcp = ts.checkpoint();
        if ts.eat_phrase(&["put", "onto", "the", "battlefield", "with"]) && ts.eat_tilde() {
            *subject = SubjectRef::Group(Box::new(ObjectFilter {
                any_types: CardTypeMask::CREATURE,
                predicates: vec![FilterPredicate::AffectedByPriorAction(
                    PriorActionKind::ReturnedThisWay,
                )],
                ..Default::default()
            }));
        } else {
            ts.restore(pcp);
        }
    }
    while let Some(flt) = subject_filter_mut(subject) {
        if ts.eat_phrase(&["that's", "enchanted"]) {
            flt.flags = flt.flags.union(FilterFlags::ENCHANTED);
            continue;
        }
        if ts.eat_phrase(&["that's", "equipped"]) {
            flt.flags = flt.flags.union(FilterFlags::EQUIPPED);
            continue;
        }
        if ts.eat_phrase(&["but", "don't", "control"]) {
            flt.controller = Some(ControllerRelation::NotYou);
            continue;
        }
        if flt.any_spell && ts.eat_phrase(&["you've", "cast"]) {
            extra_cond = Some(super::merge_cond(
                extra_cond,
                ConditionExpr::Flag(ConditionFlag::YouCastIt),
            ));
            continue;
        }
        {
            let pcp = ts.checkpoint();
            if ts.eat_phrase(&["put", "onto", "the", "battlefield", "with"]) && ts.eat_tilde() {
                flt.predicates.push(FilterPredicate::AffectedByPriorAction(
                    PriorActionKind::ReturnedThisWay,
                ));
                continue;
            }
            ts.restore(pcp);
        }
        if flt.flags.contains(FilterFlags::DEALT_DAMAGE_THIS_TURN)
            && eat_dealt_damage_by_source(ts, flt, true)
        {
            continue;
        }
        {
            let dcp = ts.checkpoint();
            if ts.eat_phrase(&["dealt", "damage"]) {
                let saw_turn_first = ts.eat_phrase(&["this", "turn"]);
                if eat_dealt_damage_by_source(ts, flt, saw_turn_first) {
                    continue;
                }
            }
            ts.restore(dcp);
        }
        {
            let ecp = ts.checkpoint();
            if ts.eat_phrase(&["with", "a", "name", "originally", "printed", "in", "the"])
                && let Some(expansion) =
                    crate::v2::static_ability::cond_ext::parse_card_name_words(ts)
                && ts.eat_word("expansion")
            {
                flt.predicates
                    .push(FilterPredicate::OriginallyPrintedInExpansion(expansion));
                continue;
            }
            ts.restore(ecp);
        }
        break;
    }
    extra_cond
}

fn eat_dealt_damage_by_source(
    ts: &mut TokenStream<'_>,
    flt: &mut ObjectFilter,
    saw_turn_already: bool,
) -> bool {
    let cp = ts.checkpoint();
    if !ts.eat_word("by") {
        return false;
    }
    if ts.eat_tilde() {
        let saw_turn_after = ts.eat_phrase(&["this", "turn"]);
        if saw_turn_already || saw_turn_after {
            flt.flags = flt.flags.union(FilterFlags::DEALT_DAMAGE_THIS_TURN);
            flt.predicates
                .push(FilterPredicate::DealtDamageBySelfThisTurn);
            return true;
        }
        ts.restore(cp);
        return false;
    }
    let src_opt = if ts.eat_phrase(&["equipped", "creature"]) {
        Some(ObjectFilter {
            any_types: CardTypeMask::CREATURE,
            flags: FilterFlags::EQUIPPED,
            ..Default::default()
        })
    } else if ts.eat_phrase(&["enchanted", "creature"]) {
        Some(ObjectFilter {
            any_types: CardTypeMask::CREATURE,
            flags: FilterFlags::ENCHANTED,
            ..Default::default()
        })
    } else if let Ok(mut src) = try_parse(ts, parse_object_filter) {
        if src.controller.is_none() && ts.eat_phrase(&["you", "controlled"]) {
            src.controller = Some(ControllerRelation::You);
            src.flags = src.flags.union(FilterFlags::LKI_PAST_TENSE);
        }
        Some(src)
    } else {
        None
    };
    if let Some(source) = src_opt {
        let saw_turn_after = ts.eat_phrase(&["this", "turn"]);
        if saw_turn_already || saw_turn_after {
            flt.flags = flt.flags.union(FilterFlags::DEALT_DAMAGE_THIS_TURN);
            flt.predicates.push(FilterPredicate::DealtDamageBy {
                source: Box::new(source),
                combat_only: false,
                this_turn: true,
            });
            return true;
        }
    }
    ts.restore(cp);
    false
}

fn subject_to_object_filter(subject: &SubjectRef) -> Option<ObjectFilter> {
    match subject {
        SubjectRef::Group(flt)
        | SubjectRef::All(flt)
        | SubjectRef::Each(flt)
        | SubjectRef::Counted { filter: flt, .. } => Some((**flt).clone()),
        SubjectRef::SelfObject => Some(ObjectFilter {
            predicates: vec![FilterPredicate::NamedSelf],
            ..Default::default()
        }),
        SubjectRef::Anaphora(AnaphoraRef::EquippedCreature) => Some(ObjectFilter {
            any_types: CardTypeMask::CREATURE,
            flags: FilterFlags::EQUIPPED,
            ..Default::default()
        }),
        SubjectRef::Anaphora(AnaphoraRef::EnchantedCreature) => Some(ObjectFilter {
            any_types: CardTypeMask::CREATURE,
            flags: FilterFlags::ENCHANTED,
            ..Default::default()
        }),
        _ => None,
    }
}

fn try_parse_triggered_ability_caused_by(
    ts: &mut TokenStream<'_>,
    subject: &SubjectRef,
) -> Option<TriggerEvent> {
    let cp = ts.checkpoint();
    let cause = if ts.eat_word("entering") {
        let _ = ts.eat_phrase(&["the", "battlefield"]);
        TriggerCauseKind::Entering
    } else if ts.eat_word("attacking") {
        TriggerCauseKind::Attacking
    } else if ts.eat_phrase(&["turning", "face", "up"])
        || ts.eat_phrase(&["being", "turned", "face", "up"])
    {
        TriggerCauseKind::TurningFaceUp
    } else {
        return None;
    };
    let Some(mut permanent_filter) = subject_to_object_filter(subject) else {
        ts.restore(cp);
        return None;
    };
    if permanent_filter.controller.is_none() {
        if ts.eat_phrase(&["under", "your", "control"]) {
            permanent_filter.controller = Some(ControllerRelation::You);
        } else if ts.eat_phrase(&["under", "an", "opponent's", "control"]) {
            permanent_filter.controller = Some(ControllerRelation::Opponent);
        } else if ts.eat_phrase(&["under", "their", "control"]) {
            permanent_filter.controller = Some(ControllerRelation::ThatPlayer);
        }
    }
    if !ts.eat_phrase(&["causes", "a", "triggered", "ability"]) {
        ts.restore(cp);
        return None;
    }
    let self_ability_only =
        ts.eat_any_phrase(&[&["of", "that", "creature"], &["of", "that", "permanent"]]);
    if !ts.eat_phrase(&["to", "trigger"]) {
        ts.restore(cp);
        return None;
    }
    Some(TriggerEvent::TriggeredAbilityCausedBy {
        cause,
        permanent_filter,
        self_ability_only,
    })
}

fn eat_bare_zone_kind(ts: &mut TokenStream<'_>) -> Option<ZoneKind> {
    if ts.eat_phrase(&["the", "battlefield"]) {
        Some(ZoneKind::Battlefield)
    } else if ts.eat_any_word(&["graveyard", "graveyards"]) {
        Some(ZoneKind::Graveyard)
    } else if ts.eat_any_word(&["library", "libraries"]) {
        Some(ZoneKind::Library)
    } else if ts.eat_any_word(&["hand", "hands"]) {
        Some(ZoneKind::Hand)
    } else if ts.eat_word("exile") {
        Some(ZoneKind::Exile)
    } else {
        None
    }
}

fn eat_optional_from_zones(
    ts: &mut TokenStream<'_>,
    allow_bare_anywhere: bool,
) -> (Vec<ZoneKind>, Vec<ZoneKind>) {
    {
        let cp = ts.checkpoint();
        if ts.eat_phrase(&["from", "anywhere", "other", "than"])
            && let Ok(z) = try_parse(ts, parse_zone_ref)
        {
            let mut exclude_from = vec![z.zone];
            loop {
                let or_cp = ts.checkpoint();
                let had_sep = if ts.eat_comma() {
                    let _ = ts.eat_word("or");
                    true
                } else {
                    ts.eat_word("or")
                };
                if !had_sep {
                    ts.restore(or_cp);
                    break;
                }
                if let Ok(z2) = try_parse(ts, parse_zone_ref) {
                    exclude_from.push(z2.zone);
                } else if let Some(z2_kind) = eat_bare_zone_kind(ts) {
                    exclude_from.push(z2_kind);
                } else {
                    ts.restore(or_cp);
                    break;
                }
            }
            return (Vec::new(), exclude_from);
        }
        ts.restore(cp);
    }
    if allow_bare_anywhere && ts.eat_phrase(&["from", "anywhere"]) {
        return (Vec::new(), Vec::new());
    }
    let cp = ts.checkpoint();
    if ts.eat_word("from")
        && let Ok(z) = try_parse(ts, parse_zone_ref)
    {
        let mut zones = vec![z.zone];
        let ocp = ts.checkpoint();
        if ts.eat_any_word(&["or", "and/or"]) {
            if let Ok(z2) = try_parse(ts, parse_zone_ref) {
                zones.push(z2.zone);
            } else if let Some(z2_kind) = eat_bare_zone_kind(ts) {
                zones.push(z2_kind);
            } else {
                ts.restore(ocp);
            }
        }
        return (zones, Vec::new());
    }
    ts.restore(cp);
    (Vec::new(), Vec::new())
}

fn eat_optional_from_zone(
    ts: &mut TokenStream<'_>,
    allow_bare_anywhere: bool,
) -> (Option<ZoneKind>, Vec<ZoneKind>) {
    let cp = ts.checkpoint();
    let (zones, excl) = eat_optional_from_zones(ts, allow_bare_anywhere);
    if zones.len() > 1 {
        ts.restore(cp);
        return (None, Vec::new());
    }
    (zones.into_iter().next(), excl)
}

fn build_zone_change_events(
    from_zones: Vec<ZoneKind>,
    exclude_from: Vec<ZoneKind>,
    to: Option<ZoneKind>,
    subject: SubjectRef,
    entered_tapped: Option<bool>,
) -> Vec<TriggerEvent> {
    if exclude_from.len() >= 2 {
        if from_zones.is_empty() {
            vec![TriggerEvent::ZoneChangeExcluding {
                subject,
                from: None,
                exclude_from,
                to,
                entered_tapped,
            }]
        } else {
            from_zones
                .into_iter()
                .map(|from| TriggerEvent::ZoneChangeExcluding {
                    subject: subject.clone(),
                    from: Some(from),
                    exclude_from: exclude_from.clone(),
                    to,
                    entered_tapped,
                })
                .collect()
        }
    } else {
        let single_excl = exclude_from.into_iter().next();
        if from_zones.is_empty() {
            vec![TriggerEvent::ZoneChange {
                from: None,
                exclude_from: single_excl,
                to,
                subject,
                by_controller_spell_or_ability: false,
                entered_tapped,
            }]
        } else {
            from_zones
                .into_iter()
                .map(|from| TriggerEvent::ZoneChange {
                    from: Some(from),
                    exclude_from: single_excl,
                    to,
                    subject: subject.clone(),
                    by_controller_spell_or_ability: false,
                    entered_tapped,
                })
                .collect()
        }
    }
}

fn eat_damage_threshold(ts: &mut TokenStream<'_>) -> Option<(CompareOp, i32)> {
    let cp = ts.checkpoint();
    if ts.eat_word("exactly")
        && let Some(n) = ts.next_number(false)
        && n >= 1
    {
        return Some((CompareOp::Eq, n));
    }
    ts.restore(cp);
    if let Some(n) = ts.next_number(false)
        && n >= 1
        && ts.eat_phrase(&["or", "more"])
    {
        return Some((CompareOp::Ge, n));
    }
    ts.restore(cp);
    None
}

#[allow(clippy::too_many_lines)]
pub(super) fn parse_subject_trigger_verb(
    ts: &mut TokenStream<'_>,
    mut subject: SubjectRef,
) -> PResult<(Vec<TriggerEvent>, Option<ConditionExpr>)> {
    // `<subj> enter(s) or leave(s) enchanted zone` (`Zone of Flame`)
    if ts.eat_any_phrase(&[
        &["enter", "or", "leave", "enchanted", "zone"],
        &["enters", "or", "leaves", "enchanted", "zone"],
    ]) {
        return Ok((
            vec![
                TriggerEvent::ZoneChange {
                    from: None,
                    exclude_from: None,
                    to: Some(ZoneKind::EnchantedZone),
                    subject: subject.clone(),
                    by_controller_spell_or_ability: false,
                    entered_tapped: None,
                },
                TriggerEvent::ZoneChange {
                    from: Some(ZoneKind::EnchantedZone),
                    exclude_from: None,
                    to: None,
                    subject,
                    by_controller_spell_or_ability: false,
                    entered_tapped: None,
                },
            ],
            None,
        ));
    }
    if ts.eat_any_phrase(&[
        &["enters", "the", "battlefield"],
        &["enter", "the", "battlefield"],
        &["enters"],
        &["enter"],
    ]) {
        if let Some(flt) = subject_filter_mut(&mut subject)
            && flt.controller.is_none()
        {
            if ts.eat_phrase(&["under", "your", "control"]) {
                flt.controller = Some(ControllerRelation::You);
            } else if ts.eat_phrase(&["under", "an", "opponent's", "control"]) {
                flt.controller = Some(ControllerRelation::Opponent);
            } else if ts.eat_phrase(&["under", "their", "control"]) {
                flt.controller = Some(ControllerRelation::ThatPlayer);
            } else if ts.eat_any_phrase(&[
                &["under", "enchanted", "player's", "control"],
                &["under", "enchanted", "opponent's", "control"],
            ]) {
                flt.controller = Some(ControllerRelation::EnchantedPlayer);
            }
        } else if let SubjectRef::Compound(ref mut items) = subject {
            let ctrl = if ts.eat_phrase(&["under", "your", "control"]) {
                Some(ControllerRelation::You)
            } else if ts.eat_phrase(&["under", "an", "opponent's", "control"]) {
                Some(ControllerRelation::Opponent)
            } else if ts.eat_phrase(&["under", "their", "control"]) {
                Some(ControllerRelation::ThatPlayer)
            } else {
                None
            };
            if let Some(c) = ctrl {
                for item in items.iter_mut() {
                    if let Some(flt) = subject_filter_mut(item)
                        && flt.controller.is_none()
                    {
                        flt.controller = Some(c);
                    }
                }
            }
        }
        let (from, exclude_from) = eat_optional_from_zone(ts, false);
        let mut entry_cond: Option<ConditionExpr> = None;
        let tapped_opt = if ts.eat_word("untapped") {
            Some(false)
        } else if ts.eat_word("tapped") {
            Some(true)
        } else {
            None
        };
        let mut entered_tapped: Option<bool> = None;
        if let Some(is_tapped) = tapped_opt {
            if let Some(flt) = subject_filter_mut(&mut subject)
                && flt.tapped.is_none()
            {
                flt.tapped = Some(is_tapped);
            } else {
                entered_tapped = Some(is_tapped);
            }
        }
        if ts.eat_word("transformed") {
            if let Some(flt) = subject_filter_mut(&mut subject) {
                flt.flags = flt.flags.union(FilterFlags::TRANSFORMED);
            } else {
                let cond_subj = if matches!(subject, SubjectRef::SelfObject) {
                    SubjectRef::SelfObject
                } else {
                    SubjectRef::Anaphora(AnaphoraRef::It)
                };
                let tr_cond = ConditionExpr::SubjectMatches {
                    subject: Box::new(cond_subj),
                    filter: Box::new(ObjectFilter {
                        flags: FilterFlags::TRANSFORMED,
                        ..Default::default()
                    }),
                };
                entry_cond = Some(super::merge_cond(entry_cond, tr_cond));
            }
        }
        if ts.eat_word("attacking") {
            if let Some(flt) = subject_filter_mut(&mut subject)
                && flt.combat.is_none()
            {
                flt.combat = Some(CombatState::Attacking);
            } else {
                let cond_subj = if matches!(subject, SubjectRef::SelfObject) {
                    SubjectRef::SelfObject
                } else {
                    SubjectRef::Anaphora(AnaphoraRef::It)
                };
                let atk_cond = ConditionExpr::SubjectState {
                    subject: Box::new(cond_subj),
                    state: ObjectStateKind::Attacking,
                };
                entry_cond = Some(super::merge_cond(entry_cond, atk_cond));
            }
        }
        {
            let acp = ts.checkpoint();
            if ts.eat_phrase(&["attached", "to"])
                && let Ok(attach_flt) = try_parse(ts, parse_object_filter)
            {
                let cond_subj = if matches!(subject, SubjectRef::SelfObject) {
                    SubjectRef::SelfObject
                } else {
                    SubjectRef::Anaphora(AnaphoraRef::It)
                };
                let att_cond = ConditionExpr::SubjectAttachedTo {
                    subject: Box::new(cond_subj),
                    target: Box::new(attach_flt),
                };
                entry_cond = Some(super::merge_cond(entry_cond, att_cond));
            } else {
                ts.restore(acp);
            }
        }
        if ts.eat_phrase(&["without", "being", "played"]) {
            let not_played = ConditionExpr::Not(Box::new(ConditionExpr::SubjectCheck {
                subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::It)),
                kind: SubjectConditionKind::WasCast,
            }));
            entry_cond = Some(super::merge_cond(entry_cond, not_played));
        }
        let from_zones = from.into_iter().collect();
        return Ok((
            build_zone_change_events(
                from_zones,
                exclude_from,
                Some(ZoneKind::Battlefield),
                subject,
                entered_tapped,
            ),
            entry_cond,
        ));
    }
    if let Some(ev) = try_parse_triggered_ability_caused_by(ts, &subject) {
        return Ok((vec![ev], None));
    }
    if ts.eat_any_word(&["leaves", "leave"]) {
        if ts.eat_phrase(&["the", "battlefield"]) {
            let without_dying = ts.eat_phrase(&["without", "dying"]);
            let extra = without_dying.then(|| {
                ConditionExpr::Not(Box::new(ConditionExpr::InZone {
                    subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::It)),
                    zone: ZoneRef {
                        zone: ZoneKind::Graveyard,
                        owner: ZoneOwner::Any,
                    },
                }))
            });
            return Ok((
                vec![TriggerEvent::ZoneChange {
                    from: Some(ZoneKind::Battlefield),
                    exclude_from: None,
                    to: None,
                    subject,
                    by_controller_spell_or_ability: false,
                    entered_tapped: None,
                }],
                extra,
            ));
        }
        if let Ok(z) = try_parse(ts, parse_zone_ref) {
            let mut subject = subject;
            let req_owner = match z.owner {
                ZoneOwner::You => Some(ControllerRelation::OwnerYou),
                ZoneOwner::Opponent | ZoneOwner::Opponents => {
                    Some(ControllerRelation::OwnerOpponent)
                }
                _ => None,
            };
            if let Some(req_owner) = req_owner {
                match &mut subject {
                    SubjectRef::Group(flt)
                    | SubjectRef::All(flt)
                    | SubjectRef::Each(flt)
                    | SubjectRef::Counted { filter: flt, .. } => {
                        if flt.owner.is_none() {
                            flt.owner = Some(req_owner);
                        }
                    }
                    SubjectRef::Compound(parts) => {
                        for part in parts {
                            if let SubjectRef::Group(flt)
                            | SubjectRef::All(flt)
                            | SubjectRef::Each(flt)
                            | SubjectRef::Counted { filter: flt, .. } = part
                                && flt.owner.is_none()
                            {
                                flt.owner = Some(req_owner);
                            }
                        }
                    }
                    _ => {}
                }
            }
            return Ok((
                vec![TriggerEvent::ZoneChange {
                    from: Some(z.zone),
                    exclude_from: None,
                    to: None,
                    subject,
                    by_controller_spell_or_ability: false,
                    entered_tapped: None,
                }],
                None,
            ));
        }
    }
    if ts.eat_phrase(&["becomes", "unattached"]) {
        let ucp = ts.checkpoint();
        if !(ts.eat_phrase(&["from", "a", "permanent"])
            || ts.eat_phrase(&["from", "a", "creature"]))
        {
            ts.restore(ucp);
        }
        return Ok((
            vec![TriggerEvent::SubjectState {
                subject,
                event: SubjectTriggerKind::BecomesUnattached,
            }],
            None,
        ));
    }
    if ts.eat_phrase(&["becomes", "attached", "to"]) {
        if ts.eat_tilde() {
            return Ok((
                vec![TriggerEvent::BecomesAttached {
                    subject,
                    target: ObjectFilter {
                        any_permanent: true,
                        ..Default::default()
                    },
                }],
                None,
            ));
        }
        let _ = ts.eat_any_word(&["a", "an"]);
        if let Ok(target) = try_parse(ts, parse_object_filter) {
            return Ok((
                vec![TriggerEvent::BecomesAttached { subject, target }],
                None,
            ));
        }
    }
    const SUBJ_STATE_1: &[(&[&str], SubjectTriggerKind)] = &[
        (&["phases", "in"], SubjectTriggerKind::PhasesIn),
        (&["phase", "in"], SubjectTriggerKind::PhasesIn),
        (&["phases", "out"], SubjectTriggerKind::PhasesOut),
        (&["phase", "out"], SubjectTriggerKind::PhasesOut),
        (&["mutates"], SubjectTriggerKind::Mutates),
        (&["mutate"], SubjectTriggerKind::Mutates),
        (&["evolves"], SubjectTriggerKind::Evolves),
        (&["evolve"], SubjectTriggerKind::Evolves),
        (&["crews", "a", "vehicle"], SubjectTriggerKind::CrewsVehicle),
        (&["crew", "a", "vehicle"], SubjectTriggerKind::CrewsVehicle),
        (&["connives"], SubjectTriggerKind::Connives),
        (&["connive"], SubjectTriggerKind::Connives),
        (&["trains"], SubjectTriggerKind::Trains),
        (&["train"], SubjectTriggerKind::Trains),
        (&["is", "milled"], SubjectTriggerKind::IsMilled),
        (&["are", "milled"], SubjectTriggerKind::IsMilled),
        (&["fights"], SubjectTriggerKind::Fights),
        (&["fight"], SubjectTriggerKind::Fights),
        (
            &["is", "countered", "or", "fizzles"],
            SubjectTriggerKind::IsCounteredOrFizzles,
        ),
        (&["is", "countered"], SubjectTriggerKind::IsCountered),
        (&["are", "countered"], SubjectTriggerKind::IsCountered),
        (&["mentors", "a", "creature"], SubjectTriggerKind::Mentors),
        (&["mentor", "a", "creature"], SubjectTriggerKind::Mentors),
        (
            &["mentors", "another", "creature"],
            SubjectTriggerKind::Mentors,
        ),
        (
            &["mentor", "another", "creature"],
            SubjectTriggerKind::Mentors,
        ),
        (
            &["is", "sacrificed", "or", "destroyed"],
            SubjectTriggerKind::IsSacrificedOrDestroyed,
        ),
        (
            &["are", "sacrificed", "or", "destroyed"],
            SubjectTriggerKind::IsSacrificedOrDestroyed,
        ),
        (
            &["is", "destroyed", "or", "sacrificed"],
            SubjectTriggerKind::IsSacrificedOrDestroyed,
        ),
        (
            &["are", "destroyed", "or", "sacrificed"],
            SubjectTriggerKind::IsSacrificedOrDestroyed,
        ),
    ];
    if let Some(event) = super::eat_table(ts, SUBJ_STATE_1) {
        return Ok((vec![TriggerEvent::SubjectState { subject, event }], None));
    }
    if ts.eat_any_word(&["explores", "explore"]) {
        let extra = if !ts.is_eof()
            && !matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Comma))
            && !ts.peek_word().is_some_and(|w| {
                w.eq_ignore_ascii_case("or")
                    || w.eq_ignore_ascii_case("and")
                    || w.eq_ignore_ascii_case("during")
                    || w.eq_ignore_ascii_case("for")
                    || w.eq_ignore_ascii_case("this")
                    || w.eq_ignore_ascii_case("each")
            })
            && let Ok(card_flt) = try_parse(ts, parse_object_filter)
        {
            Some(ConditionExpr::FilterCheck {
                filter: Box::new(card_flt),
                kind: FilterConditionKind::RevealedThisWay,
                value: 1,
            })
        } else {
            None
        };
        return Ok((
            vec![TriggerEvent::SubjectState {
                subject,
                event: SubjectTriggerKind::Explores,
            }],
            extra,
        ));
    }
    if ts.eat_any_phrase(&[
        &["saddles", "a", "mount", "or", "crews", "a", "vehicle"],
        &["saddle", "a", "mount", "or", "crew", "a", "vehicle"],
    ]) {
        return Ok((
            vec![TriggerEvent::PlayerAction {
                player: PlayerRef::You,
                action: PlayerTriggerKind::SaddlesOrCrews,
            }],
            None,
        ));
    }
    {
        let rcp = ts.checkpoint();
        if ts.eat_any_phrase(&[&["is", "returned", "to"], &["are", "returned", "to"]])
            && ts.eat_any_phrase(&[
                &["your", "hand"],
                &["its", "owner's", "hand"],
                &["their", "owners'", "hands"],
                &["a", "player's", "hand"],
                &["hand"],
            ])
        {
            let (from_zones, exclude_from) = eat_optional_from_zones(ts, false);
            return Ok((
                build_zone_change_events(
                    from_zones,
                    exclude_from,
                    Some(ZoneKind::Hand),
                    subject,
                    None,
                ),
                None,
            ));
        }
        ts.restore(rcp);
    }
    if ts.eat_any_phrase(&[&["is", "exiled"], &["are", "exiled"]]) {
        let (from_zones, exclude_from) = eat_optional_from_zones(ts, false);
        let _ = ts.eat_phrase(&["this", "way"]);
        return Ok((
            build_zone_change_events(
                from_zones,
                exclude_from,
                Some(ZoneKind::Exile),
                subject,
                None,
            ),
            None,
        ));
    }
    {
        let ccp = ts.checkpoint();
        if ts.eat_any_phrase(&[&["is", "championed"], &["are", "championed"]]) {
            let wcp = ts.checkpoint();
            if ts.eat_word("with") && !ts.eat_tilde() {
                ts.restore(wcp);
            }
            return Ok((
                vec![TriggerEvent::SubjectState {
                    subject,
                    event: SubjectTriggerKind::IsChampioned,
                }],
                None,
            ));
        }
        ts.restore(ccp);
    }
    {
        let dcp = ts.checkpoint();
        if ts.eat_any_word(&["destroys", "destroy"]) {
            let batch = ts.eat_phrase(&["one", "or", "more"]);
            if let Some(source) = subject_to_object_filter(&subject)
                && let Ok(target) = try_parse(ts, parse_object_filter)
            {
                return Ok((
                    vec![TriggerEvent::Destroys {
                        source,
                        target,
                        batch,
                    }],
                    None,
                ));
            }
        }
        ts.restore(dcp);
    }
    {
        let hcp = ts.checkpoint();
        if ts.eat_any_phrase(&[&["has", "no"], &["have", "no"]])
            && let Ok(kind) = try_parse(ts, parse_counter_kind)
            && ts.eat_any_word(&["counters", "counter"])
            && ts.eat_any_phrase(&[&["on", "it"], &["on", "them"]])
        {
            return Ok((
                vec![TriggerEvent::CounterEvent {
                    subject,
                    kind,
                    event: CounterTriggerKind::HasNone,
                }],
                None,
            ));
        }
        ts.restore(hcp);
        if ts.eat_any_word(&["has", "have"])
            && let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["or", "more"])
            && let Ok(kind) = try_parse(ts, parse_counter_kind)
            && ts.eat_any_word(&["counters", "counter"])
            && ts.eat_any_phrase(&[
                &["on", "it"],
                &["on", "them"],
                &["on", "him"],
                &["on", "her"],
            ])
        {
            return Ok((
                vec![TriggerEvent::CounterEvent {
                    subject,
                    kind,
                    event: CounterTriggerKind::Threshold {
                        min_count: u16::try_from(n.max(1)).unwrap_or(1),
                    },
                }],
                None,
            ));
        }
        ts.restore(hcp);
    }
    const SUBJ_STATE_2: &[(&[&str], SubjectTriggerKind)] = &[
        (
            &[
                "becomes", "saddled", "for", "the", "first", "time", "each", "turn",
            ],
            SubjectTriggerKind::BecomesSaddledFirstTime,
        ),
        (
            &[
                "become", "saddled", "for", "the", "first", "time", "each", "turn",
            ],
            SubjectTriggerKind::BecomesSaddledFirstTime,
        ),
        (&["becomes", "crewed"], SubjectTriggerKind::BecomesCrewed),
        (&["becomes", "plotted"], SubjectTriggerKind::BecomesPlotted),
        (&["become", "plotted"], SubjectTriggerKind::BecomesPlotted),
        (
            &["becomes", "monstrous"],
            SubjectTriggerKind::BecomesMonstrous,
        ),
        (
            &["becomes", "renowned"],
            SubjectTriggerKind::BecomesRenowned,
        ),
        (&["become", "renowned"], SubjectTriggerKind::BecomesRenowned),
        (
            &["enlists", "a", "creature"],
            SubjectTriggerKind::EnlistsCreature,
        ),
        (
            &["enlist", "a", "creature"],
            SubjectTriggerKind::EnlistsCreature,
        ),
    ];
    if let Some(event) = super::eat_table(ts, SUBJ_STATE_2) {
        return Ok((vec![TriggerEvent::SubjectState { subject, event }], None));
    }
    if ts.eat_phrase(&["becomes", "level"])
        && let Some(level) = ts.next_number(false).and_then(|n| u8::try_from(n).ok())
    {
        return Ok((vec![TriggerEvent::ClassBecomesLevel { level }], None));
    }
    if ts.eat_any_word(&["transforms", "transform"]) {
        let tcp = ts.checkpoint();
        let mut transform_cond = None;
        if ts.eat_word("into") {
            if ts.eat_tilde() {
                // `transforms into ~`
            } else if let Ok(into_flt) = try_parse(ts, parse_object_filter) {
                transform_cond = Some(ConditionExpr::SubjectMatches {
                    subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::It)),
                    filter: Box::new(into_flt),
                });
            } else {
                ts.restore(tcp);
            }
        }
        return Ok((
            vec![TriggerEvent::SubjectState {
                subject,
                event: SubjectTriggerKind::Transforms,
            }],
            transform_cond,
        ));
    }
    if ts.eat_any_word(&["exploits", "exploit"]) {
        if ts.eat_phrase(&["a", "creature"]) {
            return Ok((
                vec![TriggerEvent::SubjectState {
                    subject,
                    event: SubjectTriggerKind::Exploits,
                }],
                None,
            ));
        }
        if let Ok(exploited_flt) = try_parse(ts, parse_object_filter) {
            let cond = ConditionExpr::SubjectMatches {
                subject: Box::new(SubjectRef::Anaphora(AnaphoraRef::SacrificedObject)),
                filter: Box::new(exploited_flt),
            };
            return Ok((
                vec![TriggerEvent::SubjectState {
                    subject,
                    event: SubjectTriggerKind::Exploits,
                }],
                Some(cond),
            ));
        }
    }
    if ts.eat_any_phrase(&[&["is", "cast"], &["are", "cast"]]) {
        let spell = match subject {
            SubjectRef::Group(f)
            | SubjectRef::All(f)
            | SubjectRef::Each(f)
            | SubjectRef::Counted { filter: f, .. } => Some(*f),
            _ => None,
        };
        return Ok((
            vec![TriggerEvent::SpellCast {
                caster: PlayerRef::AnyPlayer,
                spell,
                from_outside_hand: false,
            }],
            None,
        ));
    }
    if ts.eat_any_phrase(&[
        &["is", "put", "onto", "the", "stack"],
        &["are", "put", "onto", "the", "stack"],
    ]) {
        return Ok((
            vec![TriggerEvent::ZoneChange {
                from: None,
                exclude_from: None,
                to: Some(ZoneKind::Stack),
                subject,
                by_controller_spell_or_ability: false,
                entered_tapped: None,
            }],
            None,
        ));
    }
    if ts.eat_any_word(&["dies", "die"]) {
        return Ok((vec![TriggerEvent::Dies { subject }], None));
    }
    if ts.eat_any_phrase(&[&["is", "put", "into"], &["are", "put", "into"]]) {
        let z = if ts.eat_phrase(&["a", "player's", "graveyard"]) {
            ZoneRef {
                zone: ZoneKind::Graveyard,
                owner: ZoneOwner::Any,
            }
        } else {
            parse_zone_ref(ts)?
        };
        let from_cp = ts.checkpoint();
        let from_owner = if ts.eat_word("from") {
            try_parse(ts, parse_zone_ref).ok().map(|zr| zr.owner)
        } else {
            None
        };
        ts.restore(from_cp);
        let (from_zones, exclude_from) = eat_optional_from_zones(ts, true);
        let mut subject = subject;
        if let SubjectRef::Group(ref mut flt)
        | SubjectRef::Each(ref mut flt)
        | SubjectRef::All(ref mut flt) = subject
            && flt.owner.is_none()
        {
            match z.owner {
                ZoneOwner::You => flt.owner = Some(ControllerRelation::OwnerYou),
                ZoneOwner::Opponent => flt.owner = Some(ControllerRelation::OwnerOpponent),
                _ if from_zones.len() == 1 && from_owner == Some(ZoneOwner::You) => {
                    flt.owner = Some(ControllerRelation::OwnerYou);
                }
                _ => {}
            }
        }
        return Ok((
            build_zone_change_events(from_zones, exclude_from, Some(z.zone), subject, None),
            None,
        ));
    }
    if ts.eat_any_phrase(&[
        &["attacks", "and", "isn't", "blocked"],
        &["attack", "and", "aren't", "blocked"],
    ]) {
        return Ok((
            vec![TriggerEvent::SubjectState {
                subject,
                event: SubjectTriggerKind::AttacksAndNotBlocked,
            }],
            None,
        ));
    }
    if ts.eat_any_word(&["attacks", "attack"]) {
        let mut alone = ts.eat_word("alone");
        let mut attacked_player = None;
        let mut or_planeswalker = false;
        let mut who_cond: Option<ConditionExpr> = None;
        if !ts.is_eof()
            && !matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Comma))
            && !ts.peek_word().is_some_and(|w| {
                w.eq_ignore_ascii_case("or")
                    || w.eq_ignore_ascii_case("and")
                    || w.eq_ignore_ascii_case("while")
                    || w.eq_ignore_ascii_case("during")
                    || w.eq_ignore_ascii_case("for")
            })
        {
            let pcp = ts.checkpoint();
            if let Some(same_target) = super::eat_multi_attack_same_target(ts) {
                if let SubjectRef::Counted {
                    filter,
                    count:
                        crate::v2::ir::CountSpec {
                            count: ValueExpr::Const(n),
                            ..
                        },
                } = &subject
                    && *n >= 2
                {
                    return Ok((
                        vec![TriggerEvent::MultiAttackTargetRelation {
                            filter: filter.as_ref().clone(),
                            min_count: u8::try_from(*n).unwrap_or(u8::MAX),
                            same_target,
                        }],
                        None,
                    ));
                }
                ts.restore(pcp);
            } else if ts.eat_phrase(&["the", "monarch"]) {
                who_cond = Some(ConditionExpr::PlayerCheck {
                    player: PlayerRef::DefendingPlayer,
                    kind: PlayerConditionKind::IsMonarch,
                });
            } else if ts.eat_phrase(&["a", "battle"]) {
                who_cond = Some(ConditionExpr::SubjectCheck {
                    subject: Box::new(subject.clone()),
                    kind: SubjectConditionKind::AttackedBattleThisTurn,
                });
            } else if ts.eat_phrase(&["one", "or", "more", "players"]) {
                attacked_player = Some(PlayerRef::AnyPlayer);
            } else if ts.eat_any_phrase(&[
                &["one", "or", "more", "of", "your", "opponents"],
                &["another", "one", "of", "your", "opponents"],
                &["one", "or", "more", "opponents"],
            ]) {
                attacked_player = Some(PlayerRef::AnyOpponent);
            } else if let Ok(p) = try_parse(ts, parse_player_ref) {
                if ts.eat_any_phrase(&[
                    &["or", "a", "planeswalker", "you", "control"],
                    &["and/or", "a", "planeswalker", "you", "control"],
                    &[
                        "and/or",
                        "one",
                        "or",
                        "more",
                        "planeswalkers",
                        "you",
                        "control",
                    ],
                    &["or", "one", "or", "more", "planeswalkers", "you", "control"],
                    &["or", "a", "planeswalker", "they", "control"],
                    &["and/or", "a", "planeswalker", "they", "control"],
                    &[
                        "and/or",
                        "one",
                        "or",
                        "more",
                        "planeswalkers",
                        "they",
                        "control",
                    ],
                    &["or", "a", "planeswalker", "that", "player", "controls"],
                    &["or", "a", "planeswalker", "an", "opponent", "controls"],
                ]) {
                    attacked_player = Some(p);
                    or_planeswalker = true;
                } else if ts
                    .peek_word()
                    .is_some_and(|w| w.eq_ignore_ascii_case("who"))
                {
                    if let Some(wc) = try_parse_player_who_cond(ts, PlayerRef::DefendingPlayer) {
                        attacked_player = Some(p);
                        who_cond = Some(wc);
                    } else {
                        ts.restore(pcp);
                    }
                } else if ts
                    .peek_word()
                    .is_some_and(|w| w.eq_ignore_ascii_case("and/or"))
                {
                    ts.restore(pcp);
                } else {
                    attacked_player = Some(p);
                }
            }
        }
        if !alone && ts.eat_word("alone") {
            alone = true;
        }
        let alone_cond = alone.then(|| ConditionExpr::SubjectState {
            subject: Box::new(subject.clone()),
            state: ObjectStateKind::AttackingAlone,
        });
        let attack_cond = match (alone_cond, who_cond) {
            (Some(a), Some(w)) => Some(super::merge_cond(Some(a), w)),
            (a, w) => a.or(w),
        };
        {
            let bcp = ts.checkpoint();
            if ts.eat_phrase(&["in", "a", "band"]) {
                let band_spec = match &subject {
                    SubjectRef::Counted { filter, count } => match count.count {
                        crate::v2::ir::ValueExpr::Const(n) if n >= 2 => u16::try_from(n)
                            .ok()
                            .map(|min_count| ((**filter).clone(), min_count)),
                        _ => None,
                    },
                    SubjectRef::Group(filter)
                    | SubjectRef::Each(filter)
                    | SubjectRef::All(filter) => Some(((**filter).clone(), 2)),
                    _ => None,
                };
                if let Some((flt, min_count)) = band_spec {
                    return Ok((
                        vec![TriggerEvent::AttackInBand {
                            filter: flt,
                            min_count,
                        }],
                        attack_cond,
                    ));
                }
            }
            ts.restore(bcp);
        }
        if ts.eat_any_phrase(&[&["and", "isn't", "blocked"], &["and", "aren't", "blocked"]]) {
            return Ok((
                vec![TriggerEvent::SubjectState {
                    subject,
                    event: SubjectTriggerKind::AttacksAndNotBlocked,
                }],
                attack_cond,
            ));
        }
        return Ok((
            vec![TriggerEvent::Attacks {
                subject: Some(subject),
                player: attacked_player,
                or_planeswalker,
            }],
            attack_cond,
        ));
    }
    if ts.eat_any_phrase(&[&["becomes", "blocked"], &["become", "blocked"]]) {
        let by = if ts.eat_word("by") {
            let ncp = ts.checkpoint();
            if let Some(n) = ts.next_number(false)
                && n >= 1
                && ts.eat_phrase(&["or", "more"])
                && let Ok(flt) = try_parse(ts, parse_object_filter)
            {
                Some(Box::new(SubjectRef::Counted {
                    filter: Box::new(flt),
                    count: CountSpec {
                        count: ValueExpr::Const(n),
                        up_to: false,
                        any_number: false,
                    },
                }))
            } else {
                ts.restore(ncp);
                opt(ts, parse_subject_ref).map(Box::new)
            }
        } else {
            None
        };
        return Ok((vec![TriggerEvent::BecomesBlocked { subject, by }], None));
    }
    if ts.eat_any_word(&["blocks", "block"]) {
        let blocked = if ts.is_eof()
            || matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Comma))
            || ts.peek_phrase(&["or", "becomes", "blocked"])
            || ts.peek_phrase(&["or", "become", "blocked"])
        {
            None
        } else {
            let ncp = ts.checkpoint();
            if let Some(n) = ts.next_number(false)
                && n >= 1
                && ts.eat_phrase(&["or", "more"])
                && let Ok(flt) = try_parse(ts, parse_object_filter)
            {
                Some(Box::new(SubjectRef::Counted {
                    filter: Box::new(flt),
                    count: CountSpec {
                        count: ValueExpr::Const(n),
                        up_to: false,
                        any_number: false,
                    },
                }))
            } else {
                ts.restore(ncp);
                opt(ts, parse_subject_ref).map(Box::new)
            }
        };
        return Ok((vec![TriggerEvent::Blocks { subject, blocked }], None));
    }
    if ts.eat_any_phrase(&[
        &["is", "turned", "face", "up"],
        &["are", "turned", "face", "up"],
    ]) {
        return Ok((
            vec![TriggerEvent::SubjectState {
                subject,
                event: SubjectTriggerKind::TurnedFaceUp,
            }],
            None,
        ));
    }
    if ts.eat_any_phrase(&[
        &["is", "tapped", "for", "mana"],
        &["are", "tapped", "for", "mana"],
    ]) {
        let mut flt = match subject {
            SubjectRef::Group(f)
            | SubjectRef::All(f)
            | SubjectRef::Each(f)
            | SubjectRef::Counted { filter: f, .. } => *f,
            SubjectRef::Anaphora(
                AnaphoraRef::EnchantedPermanent
                | AnaphoraRef::EnchantedCreature
                | AnaphoraRef::EquippedCreature,
            ) => ObjectFilter {
                predicates: vec![FilterPredicate::IsAttachedHost],
                ..Default::default()
            },
            _ => ObjectFilter::default(),
        };
        if ts.eat_phrase(&["of", "the", "chosen", "color"]) {
            flt.predicates.push(FilterPredicate::OfChosenColor);
        }
        return Ok((
            vec![TriggerEvent::PlayerObjectEvent {
                player: PlayerRef::AnyPlayer,
                kind: PlayerObjectTriggerKind::TappedForMana,
                filter: Some(flt),
            }],
            None,
        ));
    }
    if ts.eat_any_phrase(&[&["becomes", "tapped"], &["become", "tapped"]]) {
        let tap_cond = {
            let tcp = ts.checkpoint();
            if ts.eat_phrase(&["to", "pay"])
                && ts.eat_any_word(&["a", "an"])
                && let Ok(kw) = try_parse(ts, parse_keyword_kind)
                && ts.eat_word("cost")
            {
                Some(ConditionExpr::EventCheck(EventCheckKind::KeywordCostPaid(
                    kw,
                )))
            } else {
                ts.restore(tcp);
                None
            }
        };
        return Ok((
            vec![TriggerEvent::SubjectState {
                subject,
                event: SubjectTriggerKind::BecomesTapped,
            }],
            tap_cond,
        ));
    }
    if ts.eat_any_phrase(&[&["becomes", "untapped"], &["become", "untapped"]]) {
        return Ok((
            vec![TriggerEvent::SubjectState {
                subject,
                event: SubjectTriggerKind::BecomesUntapped,
            }],
            None,
        ));
    }
    if ts.eat_any_phrase(&[&["is", "dealt"], &["are", "dealt"]]) {
        let excess = ts.eat_word("excess");
        let threshold = if !excess {
            eat_damage_threshold(ts)
        } else {
            None
        };
        let combat_only = ts.eat_word("combat");
        let noncombat_only = !combat_only && ts.eat_word("noncombat");
        if ts.eat_word("damage") {
            let extra_cond = threshold.map(|(op, n)| ConditionExpr::Compare {
                lhs: Box::new(ValueExpr::PriorActionCount(
                    PriorActionKind::DealtDamageThisWay,
                )),
                op,
                rhs: Box::new(ValueExpr::Const(n)),
            });
            let source_opt = {
                let bcp = ts.checkpoint();
                if ts.eat_word("by") {
                    if ts.eat_phrase(&["a", "single", "source"]) {
                        Some(SubjectRef::Group(Box::default()))
                    } else {
                        let is_one_or_more_src = ts.eat_phrase(&["one", "or", "more"]);
                        if let Ok(src) = try_parse(ts, parse_subject_ref) {
                            Some(super::apply_trigger_subject_grouping(
                                src,
                                is_one_or_more_src,
                            ))
                        } else {
                            ts.restore(bcp);
                            None
                        }
                    }
                } else {
                    None
                }
            };
            if excess {
                return Ok((
                    vec![TriggerEvent::DealsExcessDamage {
                        combat_only,
                        noncombat_only,
                        source: source_opt,
                        target: Some(subject),
                    }],
                    extra_cond,
                ));
            }
            if noncombat_only || source_opt.is_some() {
                return Ok((
                    vec![TriggerEvent::DealsDamage {
                        combat_only,
                        noncombat_only,
                        source: source_opt,
                        target: Some(subject),
                    }],
                    extra_cond,
                ));
            }
            return Ok((
                vec![TriggerEvent::DealtDamage {
                    subject,
                    combat_only,
                }],
                extra_cond,
            ));
        }
    }
    if ts.eat_any_phrase(&[
        &["becomes", "the", "target", "of"],
        &["become", "the", "target", "of"],
    ]) {
        let acp = ts.checkpoint();
        if ts.eat_phrase(&["an", "ability", "of"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
        {
            return Ok((
                vec![TriggerEvent::BecomesTarget {
                    subject,
                    source: flt,
                }],
                None,
            ));
        }
        ts.restore(acp);
        if ts.eat_any_word(&["a", "an"])
            && let Ok(kw) = try_parse(ts, parse_keyword_kind)
            && ts.eat_word("ability")
        {
            return Ok((
                vec![TriggerEvent::BecomesTarget {
                    subject,
                    source: ObjectFilter {
                        is_ability: true,
                        predicates: vec![FilterPredicate::HasNamedAbility(kw)],
                        ..Default::default()
                    },
                }],
                None,
            ));
        }
        ts.restore(acp);
        let source = parse_object_filter(ts)?;
        return Ok((vec![TriggerEvent::BecomesTarget { subject, source }], None));
    }
    {
        let dcp = ts.checkpoint();
        if ts.eat_word("deals") || ts.eat_word("deal") {
            let excess = ts.eat_word("excess");
            let threshold = if !excess {
                eat_damage_threshold(ts)
            } else {
                None
            };
            let combat_only = ts.eat_word("combat");
            let noncombat_only = !combat_only && ts.eat_word("noncombat");
            if ts.eat_word("damage") {
                let threshold_u16 = threshold.and_then(|(op, n)| {
                    u16::try_from(n).ok().map(|amt| (op == CompareOp::Eq, amt))
                });
                let mut dmg_who_cond: Option<ConditionExpr> = if threshold_u16.is_some() {
                    None
                } else {
                    threshold.map(|(op, n)| ConditionExpr::Compare {
                        lhs: Box::new(ValueExpr::PriorActionCount(
                            PriorActionKind::DealtDamageThisWay,
                        )),
                        op,
                        rhs: Box::new(ValueExpr::Const(n)),
                    })
                };
                let target = if ts.eat_word("to") {
                    let _ = ts.eat_phrase(&["one", "or", "more", "of"])
                        || ts.eat_phrase(&["one", "or", "more"]);
                    if ts.eat_phrase(&["permanents", "and/or", "players"]) || ts.eat_word("players")
                    {
                        Some(SubjectRef::Player(PlayerRef::EachPlayer))
                    } else if ts.eat_phrase(&["the", "player", "who", "cast"]) && ts.eat_tilde() {
                        Some(SubjectRef::Player(PlayerRef::ThatPlayer))
                    } else {
                        let first_t = parse_subject_ref(ts)?;
                        let ccp = ts.checkpoint();
                        let tgt = if ts.eat_word("or") {
                            if let Ok(second_t) = try_parse(ts, parse_subject_ref) {
                                SubjectRef::Compound(vec![first_t, second_t])
                            } else if ts.eat_word("opponent") {
                                SubjectRef::Compound(vec![
                                    first_t,
                                    SubjectRef::Player(PlayerRef::AnyOpponent),
                                ])
                            } else if ts.eat_word("player") {
                                SubjectRef::Compound(vec![
                                    first_t,
                                    SubjectRef::Player(PlayerRef::AnyPlayer),
                                ])
                            } else if ts.eat_word("planeswalker") {
                                SubjectRef::Compound(vec![
                                    first_t,
                                    SubjectRef::Group(Box::new(ObjectFilter {
                                        any_types: CardTypeMask::PLANESWALKER,
                                        ..Default::default()
                                    })),
                                ])
                            } else {
                                ts.restore(ccp);
                                first_t
                            }
                        } else {
                            ts.restore(ccp);
                            first_t
                        };
                        if matches!(tgt, SubjectRef::Player(_))
                            && ts
                                .peek_word()
                                .is_some_and(|w| w.eq_ignore_ascii_case("who"))
                            && let Some(who) = try_parse_player_who_cond(ts, PlayerRef::ThatPlayer)
                        {
                            dmg_who_cond = Some(super::merge_cond(dmg_who_cond, who));
                        }
                        Some(tgt)
                    }
                } else {
                    None
                };
                {
                    let eq_cp = ts.checkpoint();
                    if ts.eat_phrase(&["equal", "to"])
                        && let Ok(val) = try_parse(ts, parse_value_expr)
                    {
                        let eq_cond = ConditionExpr::Compare {
                            lhs: Box::new(ValueExpr::PriorActionCount(
                                PriorActionKind::DealtDamageThisWay,
                            )),
                            op: CompareOp::Eq,
                            rhs: Box::new(val),
                        };
                        dmg_who_cond = Some(super::merge_cond(dmg_who_cond, eq_cond));
                    } else {
                        ts.restore(eq_cp);
                    }
                }
                let ev = if excess {
                    TriggerEvent::DealsExcessDamage {
                        combat_only,
                        noncombat_only,
                        source: Some(subject),
                        target,
                    }
                } else if let Some((exact, amount)) = threshold_u16 {
                    TriggerEvent::DealsThresholdDamage {
                        combat_only,
                        noncombat_only,
                        source: Some(subject),
                        target,
                        exact,
                        amount,
                    }
                } else {
                    TriggerEvent::DealsDamage {
                        combat_only,
                        noncombat_only,
                        source: Some(subject),
                        target,
                    }
                };
                return Ok((vec![ev], dmg_who_cond));
            }
        }
        ts.restore(dcp);
    }

    {
        let bf_cp = ts.checkpoint();
        if ts.eat_any_phrase(&[
            &["are", "on", "the", "battlefield"],
            &["is", "on", "the", "battlefield"],
        ]) && let Some(flt) = subject_to_object_filter(&subject)
        {
            let min_count = match subject {
                SubjectRef::Counted { count, .. } => Some(count),
                _ => None,
            };
            return Ok((
                vec![TriggerEvent::PermanentsOnBattlefield {
                    filter: Box::new(flt),
                    min_count,
                }],
                None,
            ));
        }
        ts.restore(bf_cp);
    }

    // Playtest (`Toofer, Keeper of the Full Grip`): `a spell you control causes you to gain card advantage`
    if let SubjectRef::Group(ref flt) | SubjectRef::Each(ref flt) = subject
        && flt.any_spell
        && ts.eat_phrase(&["causes", "you", "to", "gain", "card", "advantage"])
    {
        return Ok((
            vec![TriggerEvent::SpellCausesCardAdvantage {
                spell_filter: flt.clone(),
            }],
            None,
        ));
    }

    // Playtest (`Tax Taker`): `<player> pays a tax from <filter>`
    if let SubjectRef::Player(payer) = subject {
        let tcp = ts.checkpoint();
        if ts.eat_phrase(&["pays", "a", "tax", "from"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && !flt.is_empty()
        {
            return Ok((
                vec![TriggerEvent::PlayerPaysTax {
                    payer,
                    source: Box::new(flt),
                }],
                None,
            ));
        }
        ts.restore(tcp);
    }

    Err(ts.err("expected trigger event verb"))
}

fn try_parse_player_who_cond(ts: &mut TokenStream<'_>, player: PlayerRef) -> Option<ConditionExpr> {
    let cp = ts.checkpoint();
    if ts.eat_phrase(&["who", "controls"]) {
        let ncp = ts.checkpoint();
        if let Some(n) = ts.next_number(false)
            && ts.eat_phrase(&["or", "more"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
        {
            return Some(ConditionExpr::Controls {
                player,
                filter: Box::new(flt),
                min_count: u16::try_from(n.max(1)).unwrap_or(1),
            });
        }
        ts.restore(ncp);
        if ts.eat_word("more")
            && let Ok(flt) = try_parse(ts, parse_object_filter)
            && ts.eat_phrase(&["than", "you"])
        {
            return Some(ConditionExpr::ControlsMoreThan {
                player,
                other: PlayerRef::You,
                filter: Box::new(flt),
            });
        }
        ts.restore(cp);
        return None;
    }
    if ts.eat_phrase(&["who", "has", "more", "life", "than", "you"]) {
        return Some(ConditionExpr::Compare {
            lhs: Box::new(ValueExpr::PlayerStat {
                player,
                stat: PlayerStatKind::LifeTotal,
            }),
            op: CompareOp::Gt,
            rhs: Box::new(ValueExpr::PlayerStat {
                player: PlayerRef::You,
                stat: PlayerStatKind::LifeTotal,
            }),
        });
    }
    if ts.eat_any_phrase(&[
        &["who", "doesn't", "have"],
        &["who", "does", "not", "have"],
        &["who", "don't", "have"],
        &["who", "do", "not", "have"],
    ]) {
        let _ = ts.eat_any_word(&["a", "an", "any"]);
        if let Ok(kind) = try_parse(ts, parse_counter_kind)
            && ts.eat_any_word(&["counter", "counters"])
        {
            return Some(ConditionExpr::Not(Box::new(
                ConditionExpr::PlayerHasCounters {
                    player,
                    kind,
                    min_count: 1,
                },
            )));
        }
        ts.restore(cp);
        return None;
    }
    if ts.eat_any_phrase(&[&["who", "has"], &["who", "have"]]) {
        let _ = ts.eat_any_word(&["a", "an", "any"]);
        if let Ok(kind) = try_parse(ts, parse_counter_kind)
            && ts.eat_any_word(&["counter", "counters"])
        {
            return Some(ConditionExpr::PlayerHasCounters {
                player,
                kind,
                min_count: 1,
            });
        }
        ts.restore(cp);
        return None;
    }
    if ts.eat_phrase(&["who", "is", "afraid", "of", "you"]) {
        return Some(ConditionExpr::PlayerAfraidOf {
            player,
            of: PlayerRef::You,
        });
    }
    ts.restore(cp);
    None
}
