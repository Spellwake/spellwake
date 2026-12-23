//! Prepared combat-owner units; these are not ordinary/reference trajectory evidence.
use super::*;
use crate::{
    occurrence::{RulesRecord, TriggerError},
    program::ExecutableBody,
    turn::{Step, TurnStart},
};

const A: SeatId = SeatId(17);
const B: SeatId = SeatId(4);

fn object(state: &EffectWindow, id: u64) -> ObjectId {
    state.window.cards().current_identity(CardId(id)).unwrap()
}

fn prepared(power: i64, shield: bool) -> (EffectWindow, TurnScheduler) {
    let mut cards = [(1, A, power), (2, B, 1), (3, B, 1)]
        .into_iter()
        .map(|(id, owner, power)| SeedCard {
            card: CardId(id),
            owner,
            destination: ObjectDestination::Battlefield { controller: owner },
            program: Program::creature(
                None,
                power.into(),
                10.into(),
                std::collections::BTreeSet::new(),
            ),
        })
        .collect::<Vec<_>>();
    if shield {
        cards.push(SeedCard {
            card: CardId(4),
            owner: A,
            destination: ObjectDestination::Hand,
            program: Program::instant(
                ManaCost::free(),
                ExecutableBody::new(
                    BodyTarget::SINGLE_CREATURE,
                    vec![Instruction::ApplyContinuous(Box::new(
                        crate::toolbox::ApplyContinuousSpec {
                            selector: None,
                            payload: crate::toolbox::ContinuousPayload::TargetPreventionShield {
                                amount: 1.into(),
                            },
                            duration: crate::characteristics::ResolvedDuration::UntilEndOfTurn,
                            condition: None,
                            one_shot: true,
                            as_emblem: None,
                            emblem_label: None,
                            record_chosen_player: None,
                        },
                    ))],
                ),
            ),
        });
    }
    let mut state = EffectWindow::new({
        // Fixture premise: seeded BF timestamps follow this authored card sequence.
        let initial_battlefield_order = cards
            .iter()
            .filter(|card| {
                matches!(
                    card.destination,
                    crate::object_identity::ObjectDestination::Battlefield { .. }
                )
            })
            .map(|card| card.card)
            .collect();
        GameSeed::with_uniform_life(
            vec![B, A],
            A,
            cards,
            initial_battlefield_order,
            vec![],
            20.into(),
            CombatRules::UnrestrictedFreeForAll,
            crate::test_support::creature_types::synthetic_vocabulary(),
            std::sync::Arc::new(spellwake_contracts::names::NameRules::literal_names()),
        )
    })
    .unwrap();
    if shield {
        state = state.settle_checks(state.revision()).unwrap();
        state = state
            .cast(
                state.revision(),
                A,
                object(&state, 4),
                TargetRef::Object(object(&state, 1)),
            )
            .unwrap();
        state = state.settle_checks(state.revision()).unwrap();
        for player in [A, B] {
            state = state.pass(state.revision(), player).unwrap();
            if matches!(
                state.window.phase(),
                WindowPhase::Priority(PriorityPhase::RequiresChecks { .. })
            ) {
                state = state.settle_checks(state.revision()).unwrap();
            }
        }
        state = state.resolve_top(state.revision()).unwrap();
        state = state.settle_checks(state.revision()).unwrap();
        for player in [A, B] {
            state = state.pass(state.revision(), player).unwrap();
            if matches!(
                state.window.phase(),
                WindowPhase::Priority(PriorityPhase::RequiresChecks { .. })
            ) {
                state = state.settle_checks(state.revision()).unwrap();
            }
        }
    }
    state.window = state
        .window
        .enter_turn_step(state.window.revision(), A, false)
        .unwrap();
    let attacker =
        Combatant::from_object(state.window.cards().get(object(&state, 1)).unwrap()).unwrap();
    let blockers = [2, 3]
        .into_iter()
        .map(|id| {
            (
                Combatant::from_object(state.window.cards().get(object(&state, id)).unwrap())
                    .unwrap(),
                attacker.object(),
            )
        })
        .collect();
    let mut combat = CombatState::new(vec![(attacker, B)]).unwrap();
    combat.declare_blocks(B, blockers).unwrap();
    state.combat = Some(combat);
    let turn = TurnScheduler::new(
        TurnStart {
            number: 3,
            step: Step::CombatDamage,
        },
        false,
    )
    .unwrap();
    (state, turn)
}

fn assignment_frame(
    state: &EffectWindow,
    turn: &TurnScheduler,
) -> (EffectWindow, DamageAssignmentsDecision) {
    let (next, result, append) = state
        .begin_combat_damage(state.revision(), turn)
        .unwrap()
        .into_parts();
    assert!(append.records.is_empty());
    let RuleResult::Pending {
        frame: EffectDecision::Combat(CombatDecision::DamageAssignments(frame)),
        ..
    } = result
    else {
        panic!("active multi-recipient assignment")
    };
    (next, frame)
}

fn allocation(state: &EffectWindow) -> Vec<CombatDamageAssignment> {
    [2, 3]
        .into_iter()
        .map(|id| CombatDamageAssignment {
            source: object(state, 1),
            target: DamageRecipient::Creature(object(state, id)),
            amount: 2.into(),
        })
        .collect()
}

fn events(append: &RulesJournal) -> Vec<&crate::occurrence::RulesEvent> {
    append
        .records
        .iter()
        .filter_map(|row| match row {
            RulesRecord::Event(event) => Some(event),
            _ => None,
        })
        .collect()
}

fn assignment_actors(append: &RulesJournal) -> Vec<(SeatId, AssignmentOrigin)> {
    events(append)
        .into_iter()
        .filter_map(|event| match event.cause {
            EventCause::CombatDamageAssigned { actor, origin, .. } => Some((actor, origin)),
            _ => None,
        })
        .collect()
}

#[test]
fn actor_allocation_rejects_atomically_then_precedes_actual_forced_later_actor_and_damage() {
    let (state, turn) = prepared(4, false);
    let (pending, frame) = assignment_frame(&state, &turn);
    let saved = pending.clone();
    let mut invalid = allocation(&pending);
    invalid[1].amount = 1.into();
    assert_eq!(
        pending.resume_combat_damage_assignments(pending.revision(), &frame, A, invalid, &turn),
        Err(EffectError::Combat(CombatError::IncorrectDamageTotal))
    );
    assert_eq!(pending, saved);
    let window_revision = pending.window.revision();
    let card_revision = pending.window.cards().revision();
    let (next, result, append) = pending
        .resume_combat_damage_assignments(
            pending.revision(),
            &frame,
            A,
            allocation(&pending),
            &turn,
        )
        .unwrap()
        .into_parts();
    assert_eq!(
        assignment_actors(&append),
        vec![
            (A, AssignmentOrigin::PlayerReply),
            (B, AssignmentOrigin::Forced)
        ]
    );
    let actual = events(&append);
    for event in actual.iter().take(2) {
        assert_eq!(event.occurrences.len(), 2);
        assert!(
            event
                .occurrences
                .iter()
                .all(|row| matches!(row.value, RulesOccurrence::CombatDamageAssigned(_)))
        );
    }
    let RuleResult::Complete {
        journal,
        assignments,
        ..
    } = result
    else {
        panic!("shared damage complete")
    };
    assert_eq!(journal.batches.len(), 1);
    assert_eq!(journal.applied.len(), 4);
    assert_eq!(assignments.len(), 2);
    assert_eq!(
        next.creature(object(&next, 1)).unwrap().unwrap().damage,
        2.into()
    );
    assert_eq!(
        next.creature(object(&next, 2)).unwrap().unwrap().damage,
        2.into()
    );
    assert_eq!(
        next.creature(object(&next, 3)).unwrap().unwrap().damage,
        2.into()
    );
    assert_eq!(next.window.revision(), window_revision);
    assert_eq!(next.window.cards().revision(), card_revision);
    assert_eq!(next.revision(), pending.revision() + 1);
}

#[test]
fn assignment_prefix_survives_damage_allocation_pending_and_reply_emits_only_suffix() {
    let (state, turn) = prepared(4, true);
    let (pending, frame) = assignment_frame(&state, &turn);
    let (accepted, result, append) = pending
        .resume_combat_damage_assignments(
            pending.revision(),
            &frame,
            A,
            allocation(&pending),
            &turn,
        )
        .unwrap()
        .into_parts();
    assert_eq!(
        assignment_actors(&append),
        vec![
            (A, AssignmentOrigin::PlayerReply),
            (B, AssignmentOrigin::Forced)
        ]
    );
    let RuleResult::Pending {
        frame: EffectDecision::Damage(DamageDecision::Allocation(frame)),
        journal,
        ..
    } = result
    else {
        panic!("one shield must allocate among two actual blocker sources")
    };
    assert!(journal.applied.is_empty());
    assert_eq!(
        accepted
            .creature(object(&accepted, 1))
            .unwrap()
            .unwrap()
            .damage,
        0.into()
    );
    let saved = accepted.clone();
    let decision = EffectDecision::Damage(DamageDecision::Allocation(frame.clone()));
    assert!(
        accepted
            .resume_rule(
                accepted.revision(),
                &decision,
                A,
                DecisionReply::AllocatePrevention(vec![]),
                Some(&turn)
            )
            .is_err()
    );
    assert_eq!(accepted, saved);
    let (_, result, suffix) = accepted
        .resume_rule(
            accepted.revision(),
            &decision,
            A,
            DecisionReply::AllocatePrevention(vec![DamageAllocation {
                attempt: frame.eligible()[0].attempt(),
                amount: 1.into(),
            }]),
            Some(&turn),
        )
        .unwrap()
        .into_parts();
    assert!(matches!(result, RuleResult::Complete { .. }));
    assert!(assignment_actors(&suffix).is_empty());
}

#[test]
fn late_assignment_publication_failure_retains_the_whole_accepted_choice() {
    let (state, turn) = prepared(4, false);
    let (mut pending, frame) = assignment_frame(&state, &turn);
    pending.triggers.set_test_next_event(u64::MAX - 1);
    let saved = pending.clone();
    assert_eq!(
        pending.resume_combat_damage_assignments(
            pending.revision(),
            &frame,
            A,
            allocation(&pending),
            &turn,
        ),
        Err(EffectError::Trigger(TriggerError::EventIdentityExhausted))
    );
    assert_eq!(pending, saved);
    assert!(matches!(pending.pending_work, Some(PendingWork::Combat(_))));
}

#[test]
fn zero_power_or_no_recipients_complete_without_assignment_or_batch() {
    for power in [0, 4] {
        let (mut state, turn) = prepared(power, false);
        if power == 0 {
            let attacker =
                Combatant::from_object(state.window.cards().get(object(&state, 1)).unwrap())
                    .unwrap();
            let mut combat = CombatState::new(vec![(attacker, B)]).unwrap();
            combat.declare_blocks(B, vec![]).unwrap();
            state.combat = Some(combat);
        } else {
            // Trusted membership unit: opposite departures leave this positive
            // attacker Blocked, with no current recipients or blocker sources.
            state
                .combat
                .as_mut()
                .unwrap()
                .reconcile(|combatant, _| combatant.controller() == A);
        }
        let (_, result, append) = state
            .begin_combat_damage(state.revision(), &turn)
            .unwrap()
            .into_parts();
        assert!(append.records.is_empty());
        let RuleResult::Complete {
            assignments,
            journal,
            ..
        } = result
        else {
            panic!("empty damage work")
        };
        assert!(assignments.is_empty());
        assert!(journal.batches.is_empty());
        assert!(journal.applied.is_empty());
    }
}

#[test]
fn trample_over_a_planeswalker_checks_two_distinct_damage_thresholds() {
    let (state, _) = prepared(7, false);
    let source = object(&state, 1);
    let blocker = object(&state, 2);
    let walker = object(&state, 3);
    let targets = [
        DamageRecipient::Creature(blocker),
        DamageRecipient::Planeswalker(walker),
        DamageRecipient::Player(B),
    ];
    let domain = DamageAssignmentDomain::new(source, 7.into(), targets.to_vec())
        .with_trample_lethal([(blocker, 2.into()), (walker, 3.into())].into());
    for blocked in 0_i64..=7 {
        for loyalty in 0..=7 - blocked {
            let player = 7 - blocked - loyalty;
            let rows = targets
                .into_iter()
                .zip([blocked, loyalty, player])
                .filter(|(_, n)| *n > 0)
                .map(|(target, n)| CombatDamageAssignment {
                    source,
                    target,
                    amount: n.into(),
                })
                .collect();
            let actual = validate_assignments(std::slice::from_ref(&domain), rows);
            let legal = blocked >= 2 && (player == 0 || loyalty >= 3);
            if legal {
                actual.unwrap();
            } else {
                assert_eq!(actual, Err(CombatError::InsufficientTrampleAssignment));
            }
        }
    }
}

#[test]
fn combat_assignment_preserves_each_point_above_native_integer_widths() {
    let (state, _) = prepared(7, false);
    let source = object(&state, 1);
    let blocker = object(&state, 2);
    let targets = [
        DamageRecipient::Creature(blocker),
        DamageRecipient::Player(B),
    ];
    let floor = RulesInteger::try_from("9007199254740993".to_owned()).unwrap();
    let excess =
        RulesInteger::try_from("10000000000000000000000000000000000000000".to_owned()).unwrap();
    let domain = DamageAssignmentDomain::new(source, floor.plus(&excess), targets.to_vec())
        .with_trample_lethal([(blocker, floor.clone())].into());
    for (blocked, player, expected) in [
        (floor.clone(), excess.clone(), None),
        (floor.plus(&1.into()), excess.minus(&1.into()), None),
        (
            floor.minus(&1.into()),
            excess.plus(&1.into()),
            Some(CombatError::InsufficientTrampleAssignment),
        ),
        (
            floor.clone(),
            excess.minus(&1.into()),
            Some(CombatError::IncorrectDamageTotal),
        ),
    ] {
        let rows = targets
            .into_iter()
            .zip([blocked, player])
            .map(|(target, amount)| CombatDamageAssignment {
                source,
                target,
                amount,
            })
            .collect();
        assert_eq!(
            validate_assignments(std::slice::from_ref(&domain), rows).err(),
            expected
        );
    }
}

#[test]
fn an_animated_defender_is_a_single_damage_recipient_even_with_two_roles() {
    let (state, _) = prepared(5, false);
    let source = object(&state, 1);
    let animated = object(&state, 2);
    let blocker = object(&state, 3);
    let creature = DamageRecipient::Creature(animated);
    let walker = DamageRecipient::Planeswalker(animated);
    let battle = DamageRecipient::Battle(animated);
    for (first, second) in [
        (creature, walker),
        (walker, creature),
        (creature, battle),
        (battle, creature),
    ] {
        let domain = DamageAssignmentDomain::new(
            source,
            5.into(),
            vec![first, DamageRecipient::Creature(blocker), second],
        );
        assert_eq!(
            domain.recipients(),
            &[first, DamageRecipient::Creature(blocker)]
        );
        let assignment = |target, amount: i64| CombatDamageAssignment {
            source,
            target,
            amount: amount.into(),
        };
        validate_assignments(std::slice::from_ref(&domain), vec![assignment(first, 5)]).unwrap();
        assert_eq!(
            validate_assignments(
                std::slice::from_ref(&domain),
                vec![assignment(first, 4), assignment(second, 1)]
            ),
            Err(CombatError::IllegalDamageRecipient)
        );
    }
    let blockers = DamageAssignmentDomain::new(
        source,
        5.into(),
        vec![creature, DamageRecipient::Creature(blocker)],
    )
    .with_trample_lethal([(animated, 1.into()), (blocker, 1.into())].into());
    assert!(blockers.trample_lethal().is_empty());
}

#[test]
fn an_unblocked_alternative_never_combines_incompatible_allocations() {
    let (state, _) = prepared(5, false);
    let source = object(&state, 1);
    let one = object(&state, 2);
    let two = object(&state, 3);
    let seat = DamageRecipient::Player(B);
    let targets = [
        DamageRecipient::Creature(one),
        DamageRecipient::Creature(two),
        seat,
    ];
    let bypass = DamageAssignmentDomain::new(source, 5.into(), vec![seat]);
    for trample in [false, true] {
        let ordinary = if trample {
            DamageAssignmentDomain::new(source, 5.into(), targets.to_vec())
                .with_trample_lethal([(one, 1.into()), (two, 2.into())].into())
        } else {
            DamageAssignmentDomain::new(source, 5.into(), targets[..2].to_vec())
        };
        let domain = ordinary.with_unblocked(bypass.clone());
        for a in 0_i64..=5 {
            for b in 0..=5 - a {
                let player = 5 - a - b;
                let rows = targets
                    .into_iter()
                    .zip([a, b, player])
                    .filter(|(_, amount)| *amount > 0)
                    .map(|(target, n)| CombatDamageAssignment {
                        source,
                        target,
                        amount: n.into(),
                    })
                    .collect();
                let legal = player == 0 || player == 5 || (trample && a >= 1 && b >= 2);
                assert_eq!(
                    validate_assignments(std::slice::from_ref(&domain), rows).is_ok(),
                    legal
                );
            }
        }
    }
}

#[test]
fn bypassing_blockers_does_not_bypass_planeswalker_loyalty() {
    let (state, _) = prepared(5, false);
    let source = object(&state, 1);
    let one = object(&state, 2);
    let two = object(&state, 3);
    let seat = DamageRecipient::Player(B);
    let walker = DamageRecipient::Planeswalker(two);
    let targets = [DamageRecipient::Creature(one), walker, seat];
    let ordinary = DamageAssignmentDomain::new(source, 5.into(), targets[..2].to_vec())
        .with_trample_lethal([(one, 3.into())].into());
    let bypass = DamageAssignmentDomain::new(source, 5.into(), vec![walker, seat])
        .with_trample_lethal([(two, 3.into())].into());
    let domain = ordinary.with_unblocked(bypass);
    for a in 0_i64..=5 {
        for b in 0..=5 - a {
            let player = 5 - a - b;
            let rows = targets
                .into_iter()
                .zip([a, b, player])
                .filter(|(_, amount)| *amount > 0)
                .map(|(target, n)| CombatDamageAssignment {
                    source,
                    target,
                    amount: n.into(),
                })
                .collect();
            let legal = (a == 0 && b >= 3) || (a >= 3 && player == 0);
            assert_eq!(
                validate_assignments(std::slice::from_ref(&domain), rows).is_ok(),
                legal
            );
        }
    }
}
