//! Shared declarations preserve each teammate's legal attacks and payments.
use super::super::projection::project_test;
use super::*;
use crate::player_wire::{AttackerAssignment, PlayerCombatExtraCost, PlayerDecision, PlayerDomain};
use spellwake_engine::{
    combat::{CombatError, CombatRules},
    effects::SeedCard,
    setup::GameSeed,
    turn::{Step, TurnStart},
    variants::{TableVariant, TeamId},
};

const SEATS: [SeatId; 4] = [SeatId(0), SeatId(1), SeatId(2), SeatId(3)];
const ROSTER: [Uuid; 4] = [
    Uuid::from_u128(101),
    Uuid::from_u128(102),
    Uuid::from_u128(103),
    Uuid::from_u128(104),
];
const COMPULSORY: &str = "Haste\nThis creature attacks each combat if able.";
const ONLY_ALONE: &str = "This creature can only attack or block alone.";
const SINGLE_ATTACKER: &str = "No more than one creature can attack each combat.\nNo more than one creature can block each combat.";

fn tied_attackers(only_alone: bool, capped: bool) -> GameState {
    let attacker = combat_fixture_program(COMPULSORY);
    let second = if only_alone {
        combat_fixture_program(&format!("{COMPULSORY}\n{ONLY_ALONE}"))
    } else {
        attacker.clone()
    };
    let opponent = if capped {
        combat_fixture_program(SINGLE_ATTACKER)
    } else {
        Program::artifact(None, vec![])
    };
    team_combat(attacker, second, opponent, false)
}

fn permanent(id: u64, controller: SeatId, program: Program) -> SeedCard {
    card(
        id,
        controller,
        ObjectDestination::Battlefield { controller },
        program,
    )
}

fn forest(id: u64) -> SeedCard {
    permanent(
        id,
        SEATS[1],
        Program::land(BTreeSet::from([LandType::Forest]), vec![]),
    )
}

fn team_combat(first: Program, second: Program, opponent: Program, with_forest: bool) -> GameState {
    let mut cards = vec![
        permanent(1, SEATS[0], first),
        permanent(2, SEATS[1], second),
        permanent(3, SEATS[2], opponent),
    ];
    if with_forest {
        cards.push(forest(4));
    }
    team_position(cards)
}

fn team_position(cards: Vec<SeedCard>) -> GameState {
    team_position_with_life(cards, 30)
}

fn team_position_with_life(cards: Vec<SeedCard>, life: i64) -> GameState {
    let order = cards.iter().map(|card| card.card).collect();
    let mut seed = GameSeed::with_uniform_life(
        SEATS.to_vec(),
        SEATS[0],
        cards,
        order,
        vec![],
        life.into(),
        CombatRules::UnrestrictedFreeForAll,
        vocabulary(),
        std::sync::Arc::new(NameRules::literal_names()),
    );
    seed.table_variant = TableVariant::TwoHeadedGiant;
    seed.seat_teams = BTreeMap::from([
        (SEATS[0], TeamId(0)),
        (SEATS[1], TeamId(0)),
        (SEATS[2], TeamId(1)),
        (SEATS[3], TeamId(1)),
    ]);
    let mut state = GameState::initialize_scheduled(
        GameId(80531),
        context(&seed.creature_vocabulary),
        seed,
        TurnStart {
            number: 1,
            step: Step::BeginningCombat,
        },
    )
    .unwrap()
    .into_state();
    while state.pending_decision().is_none() {
        let actor = state.execution().window().unpassed_priority_holders()[0];
        state = state
            .advance(GameInput {
                basis: state.basis().clone(),
                actor,
                command: GameCommand::Pass,
            })
            .unwrap()
            .into_state();
    }
    state
}

fn team_decision(state: &GameState, seat: usize) -> (NativeScope<'_>, PlayerDecision) {
    assert_eq!(state.pending_decision().unwrap().chooser(), SEATS[seat]);
    let scope_for = |viewer| {
        let seats = ROSTER
            .into_iter()
            .zip(SEATS)
            .map(|(seat_id, native_seat)| NativeSeatBinding {
                seat_id,
                native_seat,
            })
            .collect();
        let binding =
            NativeBinding::new(context_id(), state.basis().clone(), seats, viewer).unwrap();
        NativeScope::new(state, binding).unwrap()
    };
    for observer in ROSTER.into_iter().filter(|&id| id != ROSTER[seat]) {
        let snapshot = project_test(&mut scope_for(observer)).unwrap();
        assert!(snapshot.decisions.is_empty());
    }
    let mut view = scope_for(ROSTER[seat]);
    let snapshot = project_test(&mut view).unwrap();
    let [decision] = snapshot.decisions.as_slice() else {
        panic!("only the acting player receives a combat decision")
    };
    (view, decision.clone())
}

fn attack_decision(
    state: &GameState,
    seat: usize,
    mandatory: bool,
) -> (NativeScope<'_>, PlayerDecision) {
    let (view, decision) = team_decision(state, seat);
    let PlayerDomain::Attackers {
        required,
        requires_attack,
        staged_plan,
        ..
    } = &decision.domain
    else {
        panic!("attack declaration")
    };
    assert_eq!(*requires_attack, mandatory);
    if !mandatory {
        assert!(required.is_empty());
    }
    let skip = attack_command(state, &view, &decision, &[]);
    assert_eq!(
        decision
            .validate_response(&skip, ROSTER[seat], &ROSTER, &[])
            .is_ok(),
        !mandatory
    );
    if mandatory {
        assert!(view.propose(&skip).is_err());
        assert!(!staged_plan.is_empty());
        let witness = command(
            &view,
            PlayerAction::Choose {
                decision: decision.decision.clone(),
                response: PlayerChoice::Attackers {
                    assignments: staged_plan.clone(),
                },
            },
        );
        decision
            .validate_response(&witness, ROSTER[seat], &ROSTER, &[])
            .unwrap();
        view.propose(&witness).unwrap();
    } else {
        assert!(staged_plan.is_empty());
    }
    (view, decision)
}

fn attack_command(
    state: &GameState,
    view: &NativeScope<'_>,
    decision: &PlayerDecision,
    attacks: &[(u64, usize)],
) -> crate::player_wire::PlayerCommand {
    let PlayerDomain::Attackers { choices, .. } = &decision.domain else {
        panic!("attack declaration")
    };
    let assignments = attacks
        .iter()
        .map(|&(id, defender)| {
            let choice = choices
                .iter()
                .find(|choice| view.object(&choice.attacker).unwrap() == object(state, id))
                .expect("attacker offered to its controller");
            let target = PlayerTarget::Seat {
                seat_id: ROSTER[defender],
            };
            assert!(choice.defenders.contains(&target));
            AttackerAssignment {
                attacker: choice.attacker.clone(),
                defender: target,
                band: None,
            }
        })
        .collect();
    command(
        view,
        PlayerAction::Choose {
            decision: decision.decision.clone(),
            response: PlayerChoice::Attackers { assignments },
        },
    )
}

fn submit_attacks(
    state: &GameState,
    seat: usize,
    view: &NativeScope<'_>,
    decision: &PlayerDecision,
    attacks: &[(u64, usize)],
) -> GameState {
    let selected = attack_command(state, view, decision, attacks);
    decision
        .validate_response(&selected, ROSTER[seat], &ROSTER, &[])
        .unwrap();
    view.propose(&selected).unwrap().into_parts().3.into_state()
}

fn declare(
    state: &GameState,
    seat: usize,
    mandatory: bool,
    defender: Option<usize>,
    capped: bool,
    defenders: &[usize],
) -> GameState {
    let (view, decision) = attack_decision(state, seat, mandatory);
    let PlayerDomain::Attackers {
        choices,
        required,
        single_attacker,
        ..
    } = &decision.domain
    else {
        panic!("attack declaration")
    };
    assert_eq!(*single_attacker, capped);
    assert_eq!(choices.len(), usize::from(!defenders.is_empty()));
    if !defenders.is_empty() {
        assert_eq!(choices[0].defenders.len(), defenders.len());
        for &id in defenders {
            assert!(choices[0].defenders.contains(&PlayerTarget::Seat {
                seat_id: ROSTER[id]
            }));
        }
        let handle = &choices[0].attacker;
        assert_eq!(view.object(handle).unwrap(), object(state, seat as u64 + 1));
        if mandatory && capped {
            assert!(required.as_slice() == std::slice::from_ref(handle));
        }
    }
    let attacks = defender.map(|id| (seat as u64 + 1, id));
    submit_attacks(state, seat, &view, &decision, attacks.as_slice())
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn tied_team_attackers_under_silent_arbiter_can_defer_to_either_seat() {
    for (only_alone, capped) in [(false, true), (true, true), (true, false)] {
        let state = tied_attackers(only_alone, capped);
        for first_attacks in [false, true] {
            let staged = declare(
                &state,
                0,
                false,
                first_attacks.then_some(2),
                capped,
                &[2, 3],
            );
            let done = if first_attacks {
                declare(&staged, 1, false, None, capped, &[])
            } else {
                declare(&staged, 1, true, Some(2), capped, &[2, 3])
            };
            let combat = done.execution().combat().unwrap();
            assert_eq!(combat.attackers().count(), 1);
            let chosen = object(&state, if first_attacks { 1 } else { 2 });
            assert!(combat.attacker(chosen).is_some());
        }
    }
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn a_teammate_barred_from_odd_attacks_cannot_take_the_single_attack_slot() {
    let state = team_combat(
        combat_fixture_program(COMPULSORY),
        combat_fixture_program(&format!(
            "{COMPULSORY}\nYou can't attack with an odd number of creatures."
        )),
        combat_fixture_program(SINGLE_ATTACKER),
        false,
    );
    let done = declare(&state, 0, true, Some(2), true, &[2, 3]);
    assert!(done.pending_decision().is_none());
    let combat = done.execution().combat().unwrap();
    assert_eq!(combat.attackers().count(), 1);
    assert!(combat.attacker(object(&state, 1)).is_some());
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn absent_cost_object_cannot_stand_in_for_a_free_attack() {
    for single in [false, true] {
        let state = team_combat(
            combat_fixture_program(COMPULSORY),
            combat_fixture_program(&format!(
                "{SACRIFICE_TO_ATTACK}\nThis creature attacks each combat if able.\n{ONLY_ALONE}"
            )),
            if single {
                combat_fixture_program(SINGLE_ATTACKER)
            } else {
                Program::artifact(None, vec![])
            },
            false,
        );
        let done = declare(&state, 0, true, Some(2), single, &[2, 3]);
        let combat = done.execution().combat().unwrap();
        assert_eq!(combat.attackers().count(), 1);
        assert!(combat.attacker(object(&state, 1)).is_some());
    }
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn teammate_can_volunteer_a_paid_solo_attack_instead_of_the_free_attack() {
    let state = team_combat(
        combat_fixture_program(COMPULSORY),
        combat_fixture_program(&format!(
            "{SACRIFICE_TO_ATTACK}\nThis creature attacks each combat if able.\n{ONLY_ALONE}"
        )),
        Program::artifact(None, vec![]),
        true,
    );
    let forest = object(&state, 4);
    let free = declare(&state, 0, false, Some(2), false, &[2, 3]);
    let done = declare(&free, 1, false, None, false, &[]);
    let combat = done.execution().combat().unwrap();
    assert_eq!(combat.attackers().count(), 1);
    assert!(combat.attacker(object(&state, 1)).is_some());
    assert_eq!(object(&done, 4), forest);

    // Once the free attacker has been omitted, skipping again would satisfy
    // neither requirement. The teammate can instead pay to satisfy one.
    let staged = declare(&state, 0, false, None, false, &[2, 3]);
    let paying = declare(&staged, 1, true, Some(2), false, &[2, 3]);
    let paid = sacrifice_forests(&paying, &[4]);
    let combat = paid.execution().combat().unwrap();
    assert_eq!(combat.attackers().count(), 1);
    assert!(combat.attacker(object(&state, 2)).is_some());
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn staged_team_life_is_reserved_before_the_second_phyrexian_payment() {
    use crate::ai_runtime::{
        affordances::probe_priority_affordances,
        compact::{
            AiActionPlan, compact_prompt_with_affordances, compact_reply_schema_for_snapshot,
        },
    };
    let attacker = combat_fixture_program("Haste");
    let tax = combat_fixture_program(
        "Creatures can't attack you or planeswalkers you control unless their controller pays {W/P} for each of those creatures.",
    );
    let state = team_position_with_life(
        vec![
            permanent(1, SEATS[0], attacker.clone()),
            permanent(2, SEATS[1], attacker),
            permanent(3, SEATS[2], tax),
            permanent(
                4,
                SEATS[1],
                Program::land(BTreeSet::from([LandType::Plains]), vec![]),
            ),
        ],
        3,
    );
    let first = declare(&state, 0, false, Some(2), false, &[2, 3]);
    // A possible tax is not a payment window. The same Plains is legal below
    // once both teammates have declared and the payer has a locked price.
    let before = first.clone();
    let plains = object(&first, 4);
    let ability = ManaAbilityRef::BasicLand(BasicLandType::Plains);
    assert!(
        first
            .advance(GameInput {
                basis: first.basis().clone(),
                actor: SEATS[1],
                command: GameCommand::ActivateMana {
                    source: plains,
                    ability
                },
            })
            .is_err()
    );
    assert!(
        first
            .execution()
            .begin_mana_activation(first.execution().revision(), SEATS[1], plains, ability,)
            .is_err()
    );
    assert_eq!(first, before);
    let mut current = declare(&first, 1, false, Some(2), false, &[2, 3]);
    for (seat, budget) in [(0, 3), (1, 1)] {
        let (view, decision) = team_decision(&current, seat);
        let PlayerDomain::AttackCost {
            life_budget,
            white_phyrexian,
            ..
        } = &decision.domain
        else {
            panic!("expected a payment decision");
        };
        assert!(life_budget.as_ref() == Some(&count(budget)));
        assert!(*white_phyrexian == count(1));
        assert_eq!(current.execution().life_total(SEATS[seat]), Some(&3.into()));
        let pay = command(
            &view,
            PlayerAction::Choose {
                decision: decision.decision.clone(),
                response: PlayerChoice::PayAttackCost {
                    selected_objects: vec![],
                    life_symbols: count(1),
                    payment: serde_json::from_value(serde_json::json!({"spend":[]})).unwrap(),
                },
            },
        );
        let valid = decision.validate_response(&pay, ROSTER[seat], &ROSTER, &[]);
        if seat == 0 {
            valid.unwrap();
            current = view.propose(&pay).unwrap().into_parts().3.into_state();
        } else {
            assert!(valid.is_err());
            assert!(view.propose(&pay).is_err());
            assert_eq!(current.execution().life_total(SEATS[seat]), Some(&3.into()));
        }
    }
    let (mut view, _) = team_decision(&current, 1);
    let snapshot = project_test(&mut view).unwrap();
    let schema = compact_reply_schema_for_snapshot(&snapshot).to_string();
    assert!(schema.contains("\"activate-mana\"") && schema.contains("\"pay-attack-cost\""));
    assert!(!schema.contains("\"pass\"") && !schema.contains("\"cast-batch\""));
    let aff = probe_priority_affordances(&view, &snapshot).unwrap();
    let (prompt, codec) = compact_prompt_with_affordances(&snapshot, &aff, &[], None).unwrap();
    let state: serde_json::Value =
        serde_json::from_str(prompt.split_once("\nSTATE:\n").unwrap().1).unwrap();
    assert_eq!(state["decisions"][0]["domain"]["lifeBudget"], "1");
    let mut tap = state["can_tap_for_mana"][0].clone();
    tap["kind"] = "activate-mana".into();
    let reply = codec
        .expand_reply(
            &serde_json::json!({"action":tap}).to_string(),
            &snapshot.basis,
        )
        .unwrap();
    let AiActionPlan::Single(cmd) = reply.plan else {
        panic!("expected a single tap");
    };
    let funded = view.propose(&cmd).unwrap().into_parts().3.into_state();
    let (mut view, _) = team_decision(&funded, 1);
    let snapshot = project_test(&mut view).unwrap();
    let aff = probe_priority_affordances(&view, &snapshot).unwrap();
    let (prompt, codec) = compact_prompt_with_affordances(&snapshot, &aff, &[], None).unwrap();
    let state: serde_json::Value =
        serde_json::from_str(prompt.split_once("\nSTATE:\n").unwrap().1).unwrap();
    assert_eq!(
        state["payment_pool"],
        serde_json::json!([{"color":"white","amount":"1"}])
    );
    let choose = |response: serde_json::Value| {
        let action = serde_json::json!({"kind":"choose","decision":"d1","response":response});
        let reply = codec
            .expand_reply(
                &serde_json::json!({"action":action}).to_string(),
                &snapshot.basis,
            )
            .unwrap();
        let AiActionPlan::Single(cmd) = reply.plan else {
            panic!("expected a single decision");
        };
        view.propose(&cmd).unwrap().into_parts().3.into_state()
    };
    let undone = choose(serde_json::json!({"kind":"redeclare-reversing-mana","activations":[0]}));
    assert_eq!(undone.execution().life_total(SEATS[0]), Some(&3.into()));
    assert_eq!(
        undone
            .execution()
            .window()
            .cards()
            .get(object(&undone, 4))
            .unwrap()
            .tapped(),
        Some(false)
    );
    let paid = choose(serde_json::json!({
        "kind":"pay-attack-cost","lifeSymbols":"0","selectedObjects":[],
        "payment":{"spend":[{"color":"white","amount":"1"}]},
    }));
    for player in [SEATS[0], SEATS[1]] {
        assert_eq!(paid.execution().life_total(player), Some(&1.into()));
    }
    assert_eq!(paid.execution().combat().unwrap().attackers().count(), 2);
}

fn sacrifice_forests(paying: &GameState, forests: &[u64]) -> GameState {
    let (view, decision) = team_decision(paying, 1);
    let PlayerDomain::AttackCost { extra_costs, .. } = &decision.domain else {
        panic!("expected attack payment")
    };
    assert_eq!(extra_costs.len(), forests.len());
    let mut selected_objects = Vec::new();
    for (cost, &id) in extra_costs.iter().zip(forests) {
        let PlayerCombatExtraCost::Sacrifice {
            count: 1,
            candidates: Some(lands),
        } = cost
        else {
            panic!("expected one land sacrifice per paid attacker")
        };
        assert_eq!(lands.len(), forests.len());
        let land = lands
            .iter()
            .find(|land| view.object(land).unwrap() == object(paying, id))
            .expect("offered Forest");
        selected_objects.push(land.clone());
    }
    let paid = pay_attack_cost(&view, &decision, selected_objects);
    for &id in forests {
        assert_ne!(object(&paid, id), object(paying, id));
    }
    paid
}

fn pay_attack_cost(
    view: &NativeScope<'_>,
    decision: &PlayerDecision,
    selected_objects: Vec<PlayerHandle>,
) -> GameState {
    let pay = command(
        view,
        PlayerAction::Choose {
            decision: decision.decision.clone(),
            response: PlayerChoice::PayAttackCost {
                selected_objects,
                life_symbols: count(0),
                payment: serde_json::from_value(serde_json::json!({"spend":[]})).unwrap(),
            },
        },
    );
    decision
        .validate_response(&pay, decision.responding_seat_ids[0], &ROSTER, &[])
        .unwrap();
    view.propose(&pay).unwrap().into_parts().3.into_state()
}

fn capped_team_with_paid_attackers(cost: &str, forests: &[u64]) -> GameState {
    let free = combat_fixture_program(COMPULSORY);
    let paid = combat_fixture_program(&format!(
        "{cost}\nThis creature attacks each combat if able."
    ));
    let cap = combat_fixture_program(
        "No more than two creatures can attack each combat.\nNo more than two creatures can block each combat.",
    );
    let mut cards = vec![
        permanent(1, SEATS[0], free.clone()),
        permanent(2, SEATS[1], paid.clone()),
        permanent(3, SEATS[2], cap),
        permanent(5, SEATS[0], free),
        permanent(6, SEATS[1], paid),
    ];
    cards.extend(forests.iter().copied().map(forest));
    team_position(cards)
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn compound_team_prices_reserve_both_helpers_and_lands() {
    let free = combat_fixture_program(COMPULSORY);
    let paid = combat_fixture_program(
        "Haste\nThis creature can't attack unless you sacrifice a land.\nThis creature can't attack or block unless you tap an untapped creature you control not declared as an attacking or blocking creature this combat.\nThis creature attacks each combat if able.",
    );
    let cap = combat_fixture_program(
        "No more than two creatures can attack each combat.\nNo more than two creatures can block each combat.",
    );
    for (helpers, lands) in [(1, 2), (2, 1), (2, 2)] {
        let mut cards = vec![
            permanent(1, SEATS[0], free.clone()),
            permanent(2, SEATS[0], free.clone()),
            permanent(3, SEATS[2], cap.clone()),
            permanent(4, SEATS[1], paid.clone()),
            permanent(5, SEATS[1], paid.clone()),
        ];
        for id in 6..6 + helpers {
            cards.push(permanent(
                id,
                SEATS[1],
                combat_fixture_program("This creature can't attack."),
            ));
        }
        cards.extend((8..8 + lands).map(forest));
        let state = team_position(cards);
        let both = helpers == 2 && lands == 2;
        let (view, decision) = attack_decision(&state, 0, !both);
        let first = if both { vec![] } else { vec![(1, 2)] };
        let staged = submit_attacks(&state, 0, &view, &decision, &first);
        let (view, decision) = attack_decision(&staged, 1, true);
        let PlayerDomain::Attackers {
            choices, prices, ..
        } = &decision.domain
        else {
            panic!("expected declaration")
        };
        assert!(prices.is_empty());
        assert_eq!(choices.len(), 2);
        for choice in choices {
            assert_eq!(choice.prices.len(), choice.defenders.len());
            for price in &choice.prices {
                assert_eq!(price.extra_costs.len(), 2);
                assert!(price.extra_costs.iter().any(|c| matches!(
                    c,
                    PlayerCombatExtraCost::Tap {
                        count: 1,
                        candidates: None
                    }
                )));
                assert!(price.extra_costs.iter().any(|c| matches!(
                    c,
                    PlayerCombatExtraCost::Sacrifice {
                        count: 1,
                        candidates: None
                    }
                )));
            }
        }
        let second = if both {
            vec![(4, 2), (5, 2)]
        } else {
            vec![(4, 2)]
        };
        let paying = submit_attacks(&staged, 1, &view, &decision, &second);
        let (view, decision) = team_decision(&paying, 1);
        let PlayerDomain::AttackCost { extra_costs, .. } = &decision.domain else {
            panic!("payment")
        };
        assert_eq!(extra_costs.len(), 2 * second.len());
        let mut selected = Vec::new();
        let ids = if both { vec![7, 6, 9, 8] } else { vec![6, 8] };
        for (index, (cost, &id)) in extra_costs.iter().zip(&ids).enumerate() {
            let offered = match cost {
                PlayerCombatExtraCost::Tap {
                    count: 1,
                    candidates: Some(ids),
                } if index < second.len() => ids,
                PlayerCombatExtraCost::Sacrifice {
                    count: 1,
                    candidates: Some(ids),
                } if index >= second.len() => ids,
                _ => panic!("taps must precede removals"),
            };
            let handle = offered
                .iter()
                .find(|h| view.object(h).unwrap() == object(&paying, id))
                .unwrap();
            selected.push(handle.clone());
        }
        let paid = pay_attack_cost(&view, &decision, selected);
        for id in 6..6 + helpers {
            let helper = object(&state, id);
            assert_eq!(
                paid.execution()
                    .window()
                    .cards()
                    .get(helper)
                    .unwrap()
                    .tapped(),
                Some(ids.contains(&id))
            );
        }
        for id in 8..8 + lands {
            assert_eq!(object(&paid, id) != object(&state, id), ids.contains(&id));
        }
        assert_eq!(paid.execution().combat().unwrap().attackers().count(), 2);
    }
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn collective_attack_fallback_skips_paid_attacker_for_free_alternative() {
    let state = team_position(vec![
        permanent(1, SEATS[0], combat_fixture_program(SACRIFICE_TO_ATTACK)),
        permanent(2, SEATS[0], combat_fixture_program("Haste")),
        permanent(
            3,
            SEATS[2],
            combat_fixture_program(
                "Each opponent must attack with at least one creature each combat if able.",
            ),
        ),
        permanent(
            4,
            SEATS[0],
            Program::land(BTreeSet::from([LandType::Forest]), vec![]),
        ),
    ]);
    let (mut view, decision) = attack_decision(&state, 0, true);
    let PlayerDomain::Attackers { choices, .. } = &decision.domain else {
        panic!("declaration")
    };
    assert_eq!(choices.len(), 2);
    let snapshot = project_test(&mut view).unwrap();
    let fallback = crate::ai_runtime::affordances::fallback_command(&snapshot).unwrap();
    let after = view.propose(&fallback).unwrap().into_parts().3.into_state();
    let combat = after.execution().combat().expect("no payment prompt");
    assert_eq!(combat.attackers().count(), 1);
    assert!(combat.attacker(object(&state, 2)).is_some());
    assert_eq!(object(&state, 4), object(&after, 4));
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn collective_blocks_keep_the_engine_witness_for_multiple_distinct_obligations() {
    for acting in [2, 3] {
        let must_block = "Haste\nThis creature must be blocked if able.";
        let attacking = team_position(vec![
            permanent(1, SEATS[0], combat_fixture_program(must_block)),
            permanent(2, SEATS[0], combat_fixture_program(must_block)),
            permanent(3, SEATS[acting], combat_fixture_program("Haste")),
            permanent(4, SEATS[acting], combat_fixture_program("Haste")),
            permanent(5, SEATS[acting], combat_fixture_program("Haste")),
        ]);
        let (view, decision) = attack_decision(&attacking, 0, false);
        let mut state = submit_attacks(&attacking, 0, &view, &decision, &[(1, 2), (2, 3)]);
        while state.pending_decision().is_none() {
            let actor = state.execution().window().unpassed_priority_holders()[0];
            state = state
                .advance(GameInput {
                    basis: state.basis().clone(),
                    actor,
                    command: GameCommand::Pass,
                })
                .unwrap()
                .into_state();
        }
        let (mut view, decision) = team_decision(&state, acting);
        let PlayerDomain::Blockers {
            requires_block: true,
            staged_plan,
            required,
            staged_attackers,
            ..
        } = &decision.domain
        else {
            panic!("expected a collective obligation");
        };
        assert!(required.is_empty());
        assert!(staged_attackers.is_empty());
        assert_eq!(staged_plan.len(), 2);
        let targets = staged_plan
            .iter()
            .flat_map(|row| &row.attackers)
            .map(|handle| view.object(handle).unwrap())
            .collect::<BTreeSet<_>>();
        assert_eq!(targets, [object(&state, 1), object(&state, 2)].into());
        let incomplete = command(
            &view,
            PlayerAction::Choose {
                decision: decision.decision.clone(),
                response: PlayerChoice::Blockers {
                    assignments: staged_plan[..1].to_vec(),
                },
            },
        );
        assert!(view.propose(&incomplete).is_err());
        let snapshot = project_test(&mut view).unwrap();
        let fallback = crate::ai_runtime::affordances::fallback_command(&snapshot).unwrap();
        assert!(
            matches!(&fallback.action, PlayerAction::Choose {response:PlayerChoice::Blockers {assignments}, .. } if assignments == staged_plan)
        );
        let after = view.propose(&fallback).unwrap().into_parts().3.into_state();
        let combat = after.execution().combat().unwrap();
        assert_eq!(combat.blockers().count(), 2);
    }
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn collective_block_fallback_chooses_a_free_block_and_preserves_the_helper() {
    let tax = "This creature can't attack or block unless you tap an untapped creature you control not declared as an attacking or blocking creature this combat.";
    let state = team_position(vec![
        permanent(
            1,
            SEATS[0],
            combat_fixture_program("Haste\nThis creature must be blocked if able."),
        ),
        permanent(2, SEATS[2], combat_fixture_program(tax)),
        permanent(3, SEATS[2], combat_fixture_program("Haste")),
        permanent(4, SEATS[2], combat_fixture_program("Haste")),
        permanent(
            5,
            SEATS[3],
            combat_fixture_program("This creature can't block."),
        ),
    ]);
    let (view, decision) = attack_decision(&state, 0, false);
    let mut blocking = submit_attacks(&state, 0, &view, &decision, &[(1, 2)]);
    while blocking.pending_decision().is_none() {
        let actor = blocking.execution().window().unpassed_priority_holders()[0];
        blocking = blocking
            .advance(GameInput {
                basis: blocking.basis().clone(),
                actor,
                command: GameCommand::Pass,
            })
            .unwrap()
            .into_state();
    }
    let (mut view, decision) = team_decision(&blocking, 2);
    let PlayerDomain::Blockers {
        choices,
        staged_plan,
        requires_block: true,
        required,
        ..
    } = &decision.domain
    else {
        panic!("expected a collective blocking requirement");
    };
    assert!(required.is_empty());
    let free = choices
        .iter()
        .find(|row| row.free_single_block.is_some())
        .unwrap();
    assert_eq!(staged_plan.len(), 1);
    assert!(staged_plan[0].blocker == free.blocker);
    assert!(staged_plan[0].attackers.as_slice() == free.free_single_block.as_slice());
    let chosen = view.object(&free.blocker).unwrap();
    assert!([3, 4].iter().any(|&id| object(&state, id) == chosen));
    let snapshot = project_test(&mut view).unwrap();
    let fallback = crate::ai_runtime::affordances::fallback_command(&snapshot).unwrap();
    assert!(matches!(
        &fallback.action,
        PlayerAction::Choose { response: PlayerChoice::Blockers { assignments }, .. }
            if assignments == staged_plan
    ));
    let after = view.propose(&fallback).unwrap().into_parts().3.into_state();
    let combat = after.execution().combat().unwrap();
    assert_eq!(combat.blockers().count(), 1);
    assert!(combat.blocker(chosen).is_some());
    for id in [2, 3, 4] {
        assert_eq!(
            after
                .execution()
                .window()
                .cards()
                .get(object(&state, id))
                .unwrap()
                .tapped(),
            Some(false)
        );
    }
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn per_attacker_block_caps_follow_both_heads_without_restricting_other_attackers() {
    use crate::player_wire::BlockerAssignment;
    for (cap, number) in [(2, "two"), (3, "three")] {
        for first_count in [3, 4] {
            let text =
                format!("Haste\nThis creature can't be blocked by more than {number} creatures.");
            let mut cards = vec![
                permanent(1, SEATS[0], combat_fixture_program(&text)),
                permanent(2, SEATS[0], combat_fixture_program("Haste")),
            ];
            for n in 0..7 {
                let seat = if n < first_count { 2 } else { 3 };
                cards.push(permanent(
                    3 + n,
                    SEATS[seat],
                    combat_fixture_program("Haste"),
                ));
            }
            let attacking = team_position(cards);
            let (view, decision) = attack_decision(&attacking, 0, false);
            let mut state = submit_attacks(&attacking, 0, &view, &decision, &[(1, 2), (2, 3)]);
            while state.pending_decision().is_none() {
                let actor = state.execution().window().unpassed_priority_holders()[0];
                state = state
                    .advance(GameInput {
                        basis: state.basis().clone(),
                        actor,
                        command: GameCommand::Pass,
                    })
                    .unwrap()
                    .into_state();
            }
            // One place remains in either order, after different numbers
            // of earlier blockers. After saturation only the other target remains.
            for used in [cap - 1, cap] {
                let (view, decision) = team_decision(&state, 2);
                let PlayerDomain::Blockers {
                    block_limits,
                    choices,
                    ..
                } = &decision.domain
                else {
                    panic!("block declaration");
                };
                let [limit] = block_limits.as_slice() else {
                    panic!("one capped attacker")
                };
                assert_eq!(usize::from(limit.maximum), cap);
                assert_eq!(view.object(&limit.attacker).unwrap(), object(&state, 1));
                assert!(choices.len() >= used);
                let start = command(
                    &view,
                    PlayerAction::Choose {
                        decision: decision.decision.clone(),
                        response: PlayerChoice::Blockers {
                            assignments: choices
                                .iter()
                                .rev()
                                .take(used)
                                .map(|choice| BlockerAssignment {
                                    blocker: choice.blocker.clone(),
                                    attackers: vec![limit.attacker.clone()],
                                })
                                .collect(),
                        },
                    },
                );
                decision
                    .validate_response(&start, ROSTER[2], &ROSTER, &[])
                    .unwrap();
                let staged = view.propose(&start).unwrap().into_parts().3.into_state();
                let (view, decision) = team_decision(&staged, 3);
                let PlayerDomain::Blockers {
                    at_most_one_blocker,
                    choices,
                    block_limits,
                    ..
                } = &decision.domain
                else {
                    panic!("teammate's declaration");
                };
                assert!(block_limits.is_empty());
                assert_eq!(at_most_one_blocker.len(), cap - used);
                assert!(choices.len() >= 2);
                for choice in choices {
                    assert_eq!(choice.attackers.len(), 1 + cap - used);
                    assert!(
                        choice
                            .attackers
                            .iter()
                            .any(|h| view.object(h).unwrap() == object(&staged, 2))
                    );
                }
                if used == cap {
                    continue;
                }
                let select = |count| {
                    command(
                        &view,
                        PlayerAction::Choose {
                            decision: decision.decision.clone(),
                            response: PlayerChoice::Blockers {
                                assignments: choices
                                    .iter()
                                    .rev()
                                    .take(count)
                                    .map(|choice| BlockerAssignment {
                                        blocker: choice.blocker.clone(),
                                        attackers: at_most_one_blocker.clone(),
                                    })
                                    .collect(),
                            },
                        },
                    )
                };
                let invalid = select(2);
                assert!(
                    decision
                        .validate_response(&invalid, ROSTER[3], &ROSTER, &[])
                        .is_err()
                );
                assert!(view.propose(&invalid).is_err());
                let legal = select(1);
                decision
                    .validate_response(&legal, ROSTER[3], &ROSTER, &[])
                    .unwrap();
                let done = view.propose(&legal).unwrap().into_parts().3.into_state();
                assert_eq!(done.execution().combat().unwrap().blockers().count(), cap);
            }
        }
    }
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn shared_block_limit_and_staged_group_survive_projection_and_fallback() {
    use crate::player_wire::BlockerAssignment;
    let attacking = team_position(vec![
        permanent(1, SEATS[0], combat_fixture_program("Haste\nMenace")),
        permanent(2, SEATS[0], combat_fixture_program("Haste")),
        permanent(
            3,
            SEATS[2],
            combat_fixture_program(
                "No more than two creatures can attack each combat.\nNo more than two creatures can block each combat.",
            ),
        ),
        permanent(4, SEATS[3], combat_fixture_program("Haste")),
        permanent(5, SEATS[3], combat_fixture_program("Haste")),
    ]);
    let (view, decision) = attack_decision(&attacking, 0, false);
    let mut blocking = submit_attacks(&attacking, 0, &view, &decision, &[(1, 2), (2, 3)]);
    while blocking.pending_decision().is_none() {
        let actor = blocking.execution().window().unpassed_priority_holders()[0];
        blocking = blocking
            .advance(GameInput {
                basis: blocking.basis().clone(),
                actor,
                command: GameCommand::Pass,
            })
            .unwrap()
            .into_state();
    }
    let (view, decision) = team_decision(&blocking, 2);
    let PlayerDomain::Blockers {
        max_blockers: Some(2),
        staged_attackers,
        choices,
        ..
    } = &decision.domain
    else {
        panic!("first head's budget");
    };
    assert!(staged_attackers.is_empty());
    let [first] = choices.as_slice() else {
        panic!("one blocker")
    };
    let menace = first
        .attackers
        .iter()
        .find(|h| view.object(h).unwrap() == object(&blocking, 1))
        .unwrap();
    // Spending the first slot elsewhere leaves no legal way to start a
    // fresh menace group, even though both remaining bodies could block.
    let other = first.attackers.iter().find(|h| *h != menace).unwrap();
    let elsewhere = command(
        &view,
        PlayerAction::Choose {
            decision: decision.decision.clone(),
            response: PlayerChoice::Blockers {
                assignments: vec![BlockerAssignment {
                    blocker: first.blocker.clone(),
                    attackers: vec![other.clone()],
                }],
            },
        },
    );
    let reduced = view
        .propose(&elsewhere)
        .unwrap()
        .into_parts()
        .3
        .into_state();
    let (reduced_view, reduced_offer) = team_decision(&reduced, 3);
    let PlayerDomain::Blockers {
        max_blockers: Some(1),
        choices,
        ..
    } = &reduced_offer.domain
    else {
        panic!("one place remains");
    };
    assert_eq!(choices.len(), 2);
    for choice in choices {
        assert_eq!(choice.attackers.len(), 1);
        assert_eq!(
            reduced_view.object(&choice.attackers[0]).unwrap(),
            object(&reduced, 2)
        );
    }
    let start = command(
        &view,
        PlayerAction::Choose {
            decision: decision.decision.clone(),
            response: PlayerChoice::Blockers {
                assignments: vec![BlockerAssignment {
                    blocker: first.blocker.clone(),
                    attackers: vec![menace.clone()],
                }],
            },
        },
    );
    decision
        .validate_response(&start, ROSTER[2], &ROSTER, &[])
        .unwrap();
    let staged = view.propose(&start).unwrap().into_parts().3.into_state();
    let (mut view, decision) = team_decision(&staged, 3);
    let PlayerDomain::Blockers {
        single_blocker: false,
        max_blockers: Some(1),
        requires_block: true,
        allow_restart: true,
        staged_attackers,
        staged_plan,
        choices,
        ..
    } = &decision.domain
    else {
        panic!("one slot remains for the final head")
    };
    assert_eq!(staged_attackers.len(), 1);
    assert_eq!(
        view.object(&staged_attackers[0]).unwrap(),
        object(&staged, 1)
    );
    assert_eq!(choices.len(), 2);
    assert_eq!(staged_plan.len(), 1);
    let choose = |links: &[(usize, u64)]| {
        command(
            &view,
            PlayerAction::Choose {
                decision: decision.decision.clone(),
                response: PlayerChoice::Blockers {
                    assignments: links
                        .iter()
                        .map(|&(i, attacker)| {
                            let choice = &choices[i];
                            let target = choice
                                .attackers
                                .iter()
                                .find(|h| view.object(h).unwrap() == object(&staged, attacker))
                                .unwrap();
                            BlockerAssignment {
                                blocker: choice.blocker.clone(),
                                attackers: vec![target.clone()],
                            }
                        })
                        .collect(),
                },
            },
        )
    };
    for invalid in [choose(&[]), choose(&[(0, 2)]), choose(&[(0, 1), (1, 2)])] {
        assert!(
            decision
                .validate_response(&invalid, ROSTER[3], &ROSTER, &[])
                .is_err()
        );
        assert!(view.propose(&invalid).is_err());
    }
    for i in 0..2 {
        let valid = choose(&[(i, 1)]);
        decision
            .validate_response(&valid, ROSTER[3], &ROSTER, &[])
            .unwrap();
        assert!(view.propose(&valid).is_ok());
    }
    let fallback =
        crate::ai_runtime::affordances::fallback_command(&project_test(&mut view).unwrap())
            .unwrap();
    decision
        .validate_response(&fallback, ROSTER[3], &ROSTER, &[])
        .unwrap();
    let done = view.propose(&fallback).unwrap().into_parts().3.into_state();
    let combat = done.execution().combat().unwrap();
    assert_eq!(combat.blockers().count(), 2);
    assert!(
        combat
            .blockers()
            .all(|b| b.attackers().contains(&object(&staged, 1)))
    );
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn shared_menace_groups_need_distinct_helpers_in_either_teammate_order() {
    use crate::player_wire::BlockerAssignment;
    let tax = "This creature can't attack or block unless you tap an untapped creature you control not declared as an attacking or blocking creature this combat.";
    for (payer, helpers) in [(2, 1), (3, 1), (2, 2), (3, 2)] {
        let mut cards = vec![];
        for n in 0..2 {
            cards.push(permanent(
                n + 1,
                SEATS[0],
                combat_fixture_program("Haste\nMenace"),
            ));
            for seat in [2, 3] {
                cards.push(permanent(
                    2 * seat as u64 + n,
                    SEATS[seat],
                    combat_fixture_program(if seat == payer { tax } else { "Haste" }),
                ));
            }
        }
        for n in 0..helpers {
            cards.push(permanent(
                8 + n,
                SEATS[payer],
                combat_fixture_program("This creature can't block."),
            ));
        }
        let attacking = team_position(cards);
        let (view, decision) = attack_decision(&attacking, 0, false);
        let mut state = submit_attacks(&attacking, 0, &view, &decision, &[(1, 2), (2, 3)]);
        while state.pending_decision().is_none() {
            let actor = state.execution().window().unpassed_priority_holders()[0];
            state = state
                .advance(GameInput {
                    basis: state.basis().clone(),
                    actor,
                    command: GameCommand::Pass,
                })
                .unwrap()
                .into_state();
        }
        for seat in [2, 3] {
            let (mut view, decision) = team_decision(&state, seat);
            if seat == 3 {
                let PlayerDomain::Blockers {
                    staged_attackers,
                    staged_plan,
                    ..
                } = &decision.domain
                else {
                    panic!("final block completion");
                };
                assert_eq!(staged_attackers.len(), 2);
                assert_eq!(staged_plan.len(), 2);
                let incomplete = command(
                    &view,
                    PlayerAction::Choose {
                        decision: decision.decision.clone(),
                        response: PlayerChoice::Blockers {
                            assignments: staged_plan[..1].to_vec(),
                        },
                    },
                );
                assert!(
                    decision
                        .validate_response(&incomplete, ROSTER[seat], &ROSTER, &[])
                        .is_err()
                );
                assert!(view.propose(&incomplete).is_err());
                let fallback = crate::ai_runtime::affordances::fallback_command(
                    &project_test(&mut view).unwrap(),
                )
                .unwrap();
                decision
                    .validate_response(&fallback, ROSTER[seat], &ROSTER, &[])
                    .unwrap();
                assert!(
                    matches!(&fallback.action, PlayerAction::Choose {response: PlayerChoice::Blockers { assignments }, .. } if assignments == staged_plan)
                );
                assert!(view.propose(&fallback).is_ok());
            }
            let mut handle = |id| {
                view.issue(NativeReference::Object(object(&state, id)))
                    .unwrap()
            };
            let assignments = (0..2)
                .map(|n| BlockerAssignment {
                    blocker: handle(2 * seat as u64 + n),
                    attackers: vec![handle(n + 1)],
                })
                .collect();
            let block = command(
                &view,
                PlayerAction::Choose {
                    decision: decision.decision.clone(),
                    response: PlayerChoice::Blockers { assignments },
                },
            );
            decision
                .validate_response(&block, ROSTER[seat], &ROSTER, &[])
                .unwrap();
            let snapshot = project_test(&mut view).unwrap();
            assert_eq!(
                crate::api::probe_test(
                    &view,
                    &snapshot,
                    serde_json::json!({
                        "viewerSeatId": ROSTER[seat], "command": block
                    })
                ),
                Some(serde_json::json!({
                    "basis": snapshot.basis,
                    "viewerSeatId": ROSTER[seat],
                    "requestId": block.request_id,
                    "decision": decision.decision,
                    "canSubmit": helpers==2,
                })),
            );
            if helpers == 1 {
                // Each Warrior can tap the other in isolation. Neither can
                // do so when both must block to complete the two groups.
                assert_eq!(seat, 2);
                assert!(matches!(
                    view.propose(&block),
                    Err(NativeBridgeError::Native(_))
                ));
                assert_eq!(state.pending_decision().unwrap().chooser(), SEATS[2]);
                break;
            }
            state = view.propose(&block).unwrap().into_parts().3.into_state();
        }
        if helpers == 1 {
            continue;
        }
        let (view, decision) = team_decision(&state, payer);
        let PlayerDomain::AttackCost { extra_costs, .. } = &decision.domain else {
            panic!("expected payment for the blockers")
        };
        assert_eq!(extra_costs.len(), 2);
        let mut selected = Vec::new();
        for (cost, id) in extra_costs.iter().zip([9, 8]) {
            let PlayerCombatExtraCost::Tap {
                count: 1,
                candidates: Some(choices),
            } = cost
            else {
                panic!("one helper each")
            };
            assert_eq!(choices.len(), 2);
            selected.push(
                choices
                    .iter()
                    .find(|h| view.object(h).unwrap() == object(&state, id))
                    .unwrap()
                    .clone(),
            );
        }
        let paid = pay_attack_cost(&view, &decision, selected);
        assert_eq!(paid.execution().combat().unwrap().blockers().count(), 4);
        for id in 4..=9 {
            assert_eq!(
                paid.execution()
                    .window()
                    .cards()
                    .get(object(&state, id))
                    .unwrap()
                    .tapped(),
                Some(id >= 8)
            );
        }
    }
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn one_forest_cannot_cover_both_teammate_attack_costs() {
    let state = capped_team_with_paid_attackers(SACRIFICE_TO_ATTACK, &[4]);
    // Both free attackers could attack. One Forest can only replace one of them.
    let (view, decision) = attack_decision(&state, 0, true);
    let both = submit_attacks(&state, 0, &view, &decision, &[(1, 2), (5, 2)]);
    let free = declare(&both, 1, false, None, false, &[]);
    assert_eq!(object(&free, 4), object(&state, 4));
    let combat = free.execution().combat().unwrap();
    assert_eq!(combat.attackers().count(), 2);
    for id in [1, 5] {
        assert!(combat.attacker(object(&state, id)).is_some());
    }

    let one = submit_attacks(&state, 0, &view, &decision, &[(5, 2)]);
    let (view, decision) = attack_decision(&one, 1, true);
    assert!(matches!(
        decision.domain,
        PlayerDomain::Attackers {
            max_attackers: Some(1),
            ..
        }
    ));
    let both_paid = attack_command(&one, &view, &decision, &[(2, 2), (6, 2)]);
    assert!(
        decision
            .validate_response(&both_paid, ROSTER[1], &ROSTER, &[])
            .is_err()
    );
    assert!(view.propose(&both_paid).is_err());
    let paying = submit_attacks(&one, 1, &view, &decision, &[(6, 2)]);
    let paid = sacrifice_forests(&paying, &[4]);
    let combat = paid.execution().combat().unwrap();
    assert_eq!(combat.attackers().count(), 2);
    for id in [5, 6] {
        assert!(combat.attacker(object(&state, id)).is_some());
    }
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn two_forests_let_the_teammate_pay_for_both_attacks() {
    let state = capped_team_with_paid_attackers(SACRIFICE_TO_ATTACK, &[4, 7]);
    let (view, decision) = attack_decision(&state, 0, false);
    let staged = submit_attacks(&state, 0, &view, &decision, &[]);
    let (view, decision) = attack_decision(&staged, 1, true);
    let paying = submit_attacks(&staged, 1, &view, &decision, &[(2, 2), (6, 2)]);
    let paid = sacrifice_forests(&paying, &[4, 7]);
    let combat = paid.execution().combat().unwrap();
    assert_eq!(combat.attackers().count(), 2);
    for id in [2, 6] {
        assert!(combat.attacker(object(&state, id)).is_some());
    }
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn two_paid_attackers_cannot_tap_each_other_as_undeclared_creatures() {
    let state = capped_team_with_paid_attackers(
        "Haste\nThis creature can't attack or block unless you tap an untapped creature you control not declared as an attacking or blocking creature this combat.",
        &[],
    );
    // The second seat needs one creature left out of combat to pay for the other.
    let (view, decision) = attack_decision(&state, 0, true);
    let staged = submit_attacks(&state, 0, &view, &decision, &[(1, 2)]);
    let (view, decision) = attack_decision(&staged, 1, true);
    let paying = submit_attacks(&staged, 1, &view, &decision, &[(2, 2)]);
    let (view, decision) = team_decision(&paying, 1);
    let PlayerDomain::AttackCost { extra_costs, .. } = &decision.domain else {
        panic!("expected a tap payment")
    };
    let [
        PlayerCombatExtraCost::Tap {
            count: 1,
            candidates: Some(helpers),
        },
    ] = extra_costs.as_slice()
    else {
        panic!("expected one untapped creature")
    };
    let helper = object(&state, 6);
    assert_eq!(helpers.len(), 1);
    assert_eq!(view.object(&helpers[0]).unwrap(), helper);
    let paid = pay_attack_cost(&view, &decision, helpers.clone());
    let combat = paid.execution().combat().unwrap();
    assert_eq!(combat.attackers().count(), 2);
    for id in [1, 2] {
        assert!(combat.attacker(object(&state, id)).is_some());
    }
    assert_eq!(
        paid.execution()
            .window()
            .cards()
            .get(helper)
            .unwrap()
            .tapped(),
        Some(true)
    );
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn odd_attack_count_is_rejected_before_passing_to_the_unrestricted_teammate() {
    let state = team_position(vec![
        permanent(
            1,
            SEATS[0],
            combat_fixture_program("Haste\nYou can't attack with an odd number of creatures."),
        ),
        permanent(2, SEATS[1], combat_fixture_program("Haste")),
        permanent(3, SEATS[0], combat_fixture_program("Haste")),
    ]);
    let (view, decision) = attack_decision(&state, 0, false);
    for id in [1, 3] {
        let odd = attack_command(&state, &view, &decision, &[(id, 2)]);
        assert!(matches!(
            decision.domain,
            PlayerDomain::Attackers {
                forbid_odd_attack_count: Some(true),
                ..
            }
        ));
        assert!(
            decision
                .validate_response(&odd, ROSTER[0], &ROSTER, &[])
                .is_err()
        );
        assert!(view.propose(&odd).is_err());
    }
    for attacks in [&[][..], &[(1, 2), (3, 2)][..]] {
        let staged = submit_attacks(&state, 0, &view, &decision, attacks);
        let done = declare(&staged, 1, false, Some(2), false, &[2, 3]);
        let combat = done.execution().combat().unwrap();
        assert_eq!(combat.attackers().count(), attacks.len() + 1);
        assert!(combat.attacker(object(&state, 2)).is_some());
    }
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn each_opponent_must_attack_requires_both_uncapped_teammates_to_attack() {
    let attacker = combat_fixture_program("Haste");
    let state = team_combat(
        attacker.clone(),
        attacker,
        combat_fixture_program(
            "Each opponent must attack with at least one creature each combat if able.",
        ),
        false,
    );
    let staged = declare(&state, 0, true, Some(2), false, &[2, 3]);
    let done = declare(&staged, 1, true, Some(2), false, &[2, 3]);
    let combat = done.execution().combat().unwrap();
    assert_eq!(combat.attackers().count(), 2);
    for id in [1, 2] {
        assert!(combat.attacker(object(&state, id)).is_some());
    }
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn occupied_defender_cap_leaves_the_other_opponent_available_to_the_teammate() {
    let attacker = combat_fixture_program("Haste");
    let state = team_combat(
        attacker.clone(),
        attacker,
        combat_fixture_program("No more than one creature can attack you each combat."),
        false,
    );
    let staged = declare(&state, 0, false, Some(2), false, &[2, 3]);
    let done = declare(&staged, 1, false, Some(3), false, &[3]);
    let combat = done.execution().combat().unwrap();
    assert_eq!(combat.attackers().count(), 2);
    for (id, defender) in [(1, SEATS[2]), (2, SEATS[3])] {
        assert_eq!(
            combat.attacker(object(&state, id)).unwrap().defender(),
            defender
        );
    }
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn partially_occupied_defender_cap_allows_only_one_more_attacker_at_that_seat() {
    let attacker = combat_fixture_program("Haste");
    let state = team_position(vec![
        permanent(1, SEATS[0], attacker.clone()),
        permanent(2, SEATS[1], attacker.clone()),
        permanent(
            3,
            SEATS[2],
            combat_fixture_program("No more than two creatures can attack you each combat."),
        ),
        permanent(4, SEATS[1], attacker),
    ]);
    let staged = declare(&state, 0, false, Some(2), false, &[2, 3]);
    let (view, decision) = attack_decision(&staged, 1, false);
    let PlayerDomain::Attackers { attack_limits, .. } = &decision.domain else {
        panic!("attack declaration")
    };
    let [limit] = attack_limits.as_slice() else {
        panic!("only one defender has a limit")
    };
    assert!(limit.defender == PlayerTarget::Seat { seat_id: ROSTER[2] });
    assert_eq!(limit.maximum, 1);
    let excess = attack_command(&staged, &view, &decision, &[(2, 2), (4, 2)]);
    assert!(
        decision
            .validate_response(&excess, ROSTER[1], &ROSTER, &[])
            .is_err()
    );
    let Err(rejection) = view.propose(&excess) else {
        panic!("the engine allowed a third attacker at the capped defender")
    };
    assert!(matches!(
        rejection.native_error(),
        Some(GameError::Effect(EffectError::Combat(
            CombatError::IllegalDefender
        )))
    ));
    let done = submit_attacks(&staged, 1, &view, &decision, &[(2, 2), (4, 3)]);
    let combat = done.execution().combat().unwrap();
    assert_eq!(combat.attackers().count(), 3);
    for (id, defender) in [(1, SEATS[2]), (2, SEATS[2]), (4, SEATS[3])] {
        assert_eq!(
            combat.attacker(object(&state, id)).unwrap().defender(),
            defender
        );
    }
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn a_voluntary_solo_attack_still_needs_a_legal_partner() {
    let state = team_position(vec![
        permanent(
            1,
            SEATS[0],
            combat_fixture_program("Haste\nThis creature can't attack alone."),
        ),
        permanent(
            2,
            SEATS[1],
            combat_fixture_program("Haste\nYou can't attack with an odd number of creatures."),
        ),
    ]);
    let (view, decision) = attack_decision(&state, 0, false);
    assert!(
        matches!(&decision.domain, PlayerDomain::Attackers { choices, .. } if choices.is_empty())
    );
    let first = command(
        &view,
        PlayerAction::Choose {
            decision: decision.decision.clone(),
            response: PlayerChoice::Attackers {
                assignments: vec![AttackerAssignment {
                    attacker: view.handle_of_object(object(&state, 1)).unwrap(),
                    defender: PlayerTarget::Seat { seat_id: ROSTER[2] },
                    band: None,
                }],
            },
        },
    );
    assert!(
        decision
            .validate_response(&first, ROSTER[0], &ROSTER, &[])
            .is_err()
    );
    assert!(view.propose(&first).is_err());
    let staged = submit_attacks(&state, 0, &view, &decision, &[]);
    let (view, decision) = attack_decision(&staged, 1, false);
    assert!(
        matches!(&decision.domain, PlayerDomain::Attackers { choices, .. } if choices.is_empty())
    );
    let done = submit_attacks(&staged, 1, &view, &decision, &[]);
    assert!(
        done.execution()
            .combat()
            .is_none_or(|c| c.attackers().count() == 0)
    );
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn conflicting_attack_parities_leave_only_the_unrestricted_teammate() {
    for [left, right] in [["even", "odd"], ["odd", "even"]] {
        let restriction = |count| {
            combat_fixture_program(&format!(
                "Haste\nYou can't attack with an {count} number of creatures."
            ))
        };
        let state = team_position(vec![
            permanent(1, SEATS[0], restriction(left)),
            permanent(2, SEATS[1], combat_fixture_program("Haste")),
            permanent(3, SEATS[0], restriction(right)),
        ]);
        let done = declare(&state, 1, false, Some(2), false, &[2, 3]);
        assert_eq!(done.execution().combat().unwrap().attackers().count(), 1);
    }
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn interchangeable_attack_helpers_limit_the_team_without_enumerating_pairings() {
    let free = combat_fixture_program(COMPULSORY);
    let paid=combat_fixture_program("Haste
This creature can't attack or block unless you tap an untapped creature you control not declared as an attacking or blocking creature this combat.
This creature attacks each combat if able.");
    let cap = combat_fixture_program("No more than one creature can attack you each combat.");
    let mut cards = vec![permanent(1, SEATS[0], free), permanent(3, SEATS[2], cap)];
    cards.extend((10..34).map(|id| permanent(id, SEATS[1], paid.clone())));
    let state = team_position(cards);
    let (view, decision) = attack_decision(&state, 0, false);
    let staged = submit_attacks(&state, 0, &view, &decision, &[]);
    let (_, decision) = attack_decision(&staged, 1, true);
    assert!(matches!(
        decision.domain,
        PlayerDomain::Attackers {
            max_attackers: Some(12),
            ..
        }
    ));
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn first_seat_cannot_stage_two_payments_with_one_land() {
    let paid = combat_fixture_program(SACRIFICE_TO_ATTACK);
    for count in 1..=2 {
        let mut cards = vec![
            permanent(1, SEATS[0], paid.clone()),
            permanent(2, SEATS[0], paid.clone()),
            permanent(3, SEATS[1], combat_fixture_program("Haste")),
        ];
        cards.extend((4..4 + count).map(|id| {
            permanent(
                id,
                SEATS[0],
                Program::land(BTreeSet::from([LandType::Forest]), vec![]),
            )
        }));
        let state = team_position(cards);
        let (view, decision) = attack_decision(&state, 0, false);
        let both = attack_command(&state, &view, &decision, &[(1, 2), (2, 3)]);
        assert_eq!(
            decision
                .validate_response(&both, ROSTER[0], &ROSTER, &[])
                .is_ok(),
            count == 2
        );
        assert_eq!(view.propose(&both).is_ok(), count == 2);
        let staged = submit_attacks(&state, 0, &view, &decision, &[(1, 2)]);
        let _ = attack_decision(&staged, 1, false);
    }
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn staged_blocker_needs_a_companion_or_all_eligible_teammates() {
    use crate::player_wire::BlockerAssignment;
    let all = "Haste\nThis creature can't be blocked unless all creatures defending player controls block it.";
    let tax = "This creature can't attack or block unless you tap an untapped creature you control not declared as an attacking or blocking creature this combat.";
    for (attack, first, later, possible, needed) in [
        (
            "Haste",
            "This creature can't block alone.",
            "Haste",
            true,
            1,
        ),
        (all, "Haste", "Haste", true, 2),
        (all, "Haste", tax, false, 0),
    ] {
        let attacking = team_position(vec![
            permanent(1, SEATS[0], combat_fixture_program(attack)),
            permanent(2, SEATS[2], combat_fixture_program(first)),
            permanent(3, SEATS[3], combat_fixture_program(later)),
            permanent(4, SEATS[3], combat_fixture_program(later)),
        ]);
        let (view, decision) = attack_decision(&attacking, 0, false);
        let mut state = submit_attacks(&attacking, 0, &view, &decision, &[(1, 2)]);
        while state.pending_decision().is_none() {
            let actor = state.execution().window().unpassed_priority_holders()[0];
            state = state
                .advance(GameInput {
                    basis: state.basis().clone(),
                    actor,
                    command: GameCommand::Pass,
                })
                .unwrap()
                .into_state();
        }
        let (view, decision) = team_decision(&state, 2);
        let PlayerDomain::Blockers { choices, .. } = &decision.domain else {
            panic!("expected first defender")
        };
        assert_eq!(choices.len(), 1);
        let block = command(
            &view,
            PlayerAction::Choose {
                decision: decision.decision.clone(),
                response: PlayerChoice::Blockers {
                    assignments: vec![BlockerAssignment {
                        blocker: choices[0].blocker.clone(),
                        attackers: choices[0].attackers.clone(),
                    }],
                },
            },
        );
        let proposal = view.propose(&block);
        assert_eq!(proposal.is_ok(), possible);
        if !possible {
            // Each of the later creatures can tap the other to block
            // alone. Neither remains available to pay for a joint block.
            let skip = command(
                &view,
                PlayerAction::Choose {
                    decision: decision.decision.clone(),
                    response: PlayerChoice::Blockers {
                        assignments: vec![],
                    },
                },
            );
            assert!(view.propose(&skip).is_ok());
            continue;
        }
        let staged = proposal.unwrap().into_parts().3.into_state();
        let (mut view, decision) = team_decision(&staged, 3);
        let PlayerDomain::Blockers {
            requires_block: true,
            staged_plan,
            allow_restart: true,
            ..
        } = &decision.domain
        else {
            panic!("expected compulsory continuation")
        };
        assert_eq!(staged_plan.len(), needed);
        let skip = command(
            &view,
            PlayerAction::Choose {
                decision: decision.decision.clone(),
                response: PlayerChoice::Blockers {
                    assignments: vec![],
                },
            },
        );
        assert!(
            decision
                .validate_response(&skip, ROSTER[3], &ROSTER, &[])
                .is_err()
        );
        assert!(view.propose(&skip).is_err());
        let fallback =
            crate::ai_runtime::affordances::fallback_command(&project_test(&mut view).unwrap())
                .unwrap();
        let done = view.propose(&fallback).unwrap().into_parts().3.into_state();
        assert_eq!(
            done.execution().combat().unwrap().blockers().count(),
            needed + 1
        );
    }
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn combat_probe_binds_the_actor_decision_and_basis_without_advancing() {
    use crate::api::probe_test;
    use serde_json::json;
    let state = capped_team_with_paid_attackers(SACRIFICE_TO_ATTACK, &[4]);
    let (mut view, decision) = attack_decision(&state, 0, true);
    let snapshot = project_test(&mut view).unwrap();
    let declare = attack_command(&state, &view, &decision, &[(1, 2)]);
    let request = json!({"viewerSeatId": ROSTER[0],"command":declare});
    let result = json!({"basis":snapshot.basis, "viewerSeatId":ROSTER[0], "requestId":declare.request_id, "decision":decision.decision, "canSubmit":true});
    for _ in 0..2 {
        assert_eq!(
            probe_test(&view, &snapshot, request.clone()),
            Some(result.clone())
        );
    }
    let skip = attack_command(&state, &view, &decision, &[]);
    let mut declined = result.clone();
    declined["canSubmit"] = json!(false);
    declined["requestId"] = json!(skip.request_id);
    assert_eq!(
        probe_test(
            &view,
            &snapshot,
            json!({"viewerSeatId":ROSTER[0],"command":skip})
        ),
        Some(declined)
    );
    let mut stale = request.clone();
    stale["command"]["basis"]["contextId"] = json!(Uuid::new_v4());
    let mut foreign = request.clone();
    foreign["command"]["action"]["decision"] = json!("foreign");
    let mut duplicate = request.clone();
    let rows = duplicate["command"]["action"]["response"]["assignments"]
        .as_array_mut()
        .unwrap();
    rows.push(rows[0].clone());
    let mut other = request.clone();
    other["command"]["action"] = json!({"kind":"pass"});
    for rejected in [
        stale,
        foreign,
        duplicate,
        other,
        json!({"viewerSeatId": ROSTER[1],"command":declare}),
    ] {
        assert!(probe_test(&view, &snapshot, rejected).is_none());
    }
    let next = view.propose(&declare).unwrap().into_parts().3.into_state();
    let (mut mate, _) = team_decision(&next, 1);
    let later = project_test(&mut mate).unwrap();
    assert!(probe_test(&mate, &later, request.clone()).is_none());
    assert!(probe_test(&mate, &snapshot, request.clone()).is_none());
    assert_eq!(probe_test(&view, &snapshot, request), Some(result));
}

#[test]
#[ignore = "requires explicitly supplied source-qualified creature vocabulary"]
fn a_staged_minimum_and_another_requirement_need_a_single_payable_team_declaration() {
    use crate::player_wire::BlockerAssignment;
    let tax = "This creature can't attack or block unless you tap an untapped creature you control not declared as an attacking or blocking creature this combat.";
    for spare in [false, true] {
        let mut cards = vec![
            permanent(1, SEATS[0], combat_fixture_program("Haste\nMenace")),
            permanent(
                2,
                SEATS[0],
                combat_fixture_program("Haste\nThis creature must be blocked if able."),
            ),
            permanent(3, SEATS[2], combat_fixture_program("Haste")),
            permanent(4, SEATS[3], combat_fixture_program("Haste")),
            permanent(5, SEATS[3], combat_fixture_program(tax)),
        ];
        if spare {
            cards.push(permanent(
                6,
                SEATS[3],
                combat_fixture_program("This creature can't block."),
            ));
        }
        let attacking = team_position(cards);
        let (view, decision) = attack_decision(&attacking, 0, false);
        let mut state = submit_attacks(&attacking, 0, &view, &decision, &[(1, 2), (2, 3)]);
        while state.pending_decision().is_none() {
            let actor = state.execution().window().unpassed_priority_holders()[0];
            state = state
                .advance(GameInput {
                    basis: state.basis().clone(),
                    actor,
                    command: GameCommand::Pass,
                })
                .unwrap()
                .into_state();
        }
        // The free blocker in the second seat must cover the other attacker.
        // The taxed creature cannot simultaneously tap that blocker.
        let (mut view, decision) = team_decision(&state, 2);
        let blocker = view
            .issue(NativeReference::Object(object(&state, 3)))
            .unwrap();
        let menace = view
            .issue(NativeReference::Object(object(&state, 1)))
            .unwrap();
        let block = command(
            &view,
            PlayerAction::Choose {
                decision: decision.decision.clone(),
                response: PlayerChoice::Blockers {
                    assignments: vec![BlockerAssignment {
                        blocker,
                        attackers: vec![menace],
                    }],
                },
            },
        );
        let snapshot = project_test(&mut view).unwrap();
        decision
            .validate_response(&block, ROSTER[2], &ROSTER, &[])
            .unwrap();
        let read = crate::api::probe_test(
            &view,
            &snapshot,
            serde_json::json!({"viewerSeatId":ROSTER[2],"command":block}),
        )
        .unwrap();
        assert_eq!(read["canSubmit"], spare);
        let accepted = view.propose(&block);
        if !spare {
            assert!(matches!(accepted, Err(NativeBridgeError::Native(_))));
            assert_eq!(state.pending_decision().unwrap().chooser(), SEATS[2]);
            continue;
        }
        let staged = accepted.unwrap().into_parts().3.into_state();
        let (mut view, decision) = team_decision(&staged, 3);
        let PlayerDomain::Blockers { staged_plan, .. } = &decision.domain else {
            panic!("expected both obligations");
        };
        assert_eq!(staged_plan.len(), 2);
        let free = view
            .issue(NativeReference::Object(object(&staged, 4)))
            .unwrap();
        let menace = view
            .issue(NativeReference::Object(object(&staged, 1)))
            .unwrap();
        let lost = command(
            &view,
            PlayerAction::Choose {
                decision: decision.decision.clone(),
                response: PlayerChoice::Blockers {
                    assignments: vec![BlockerAssignment {
                        blocker: free,
                        attackers: vec![menace],
                    }],
                },
            },
        );
        assert!(view.propose(&lost).is_err());
        let fallback =
            crate::ai_runtime::affordances::fallback_command(&project_test(&mut view).unwrap())
                .unwrap();
        let pending = view.propose(&fallback).unwrap().into_parts().3.into_state();
        let (view, decision) = team_decision(&pending, 3);
        let PlayerDomain::AttackCost { extra_costs, .. } = &decision.domain else {
            panic!("expected tap payment");
        };
        let [
            PlayerCombatExtraCost::Tap {
                count: 1,
                candidates: Some(choices),
            },
        ] = extra_costs.as_slice()
        else {
            panic!("one helper");
        };
        assert_eq!(choices.len(), 1);
        assert_eq!(view.object(&choices[0]).unwrap(), object(&state, 6));
        let after = pay_attack_cost(&view, &decision, choices.clone());
        let combat = after.execution().combat().unwrap();
        assert_eq!(combat.blockers().count(), 3);
        for (blocker, target) in [(3, 1), (4, 2), (5, 1)] {
            assert_eq!(
                combat.blocker(object(&state, blocker)).unwrap().attackers(),
                &BTreeSet::from([object(&state, target)])
            );
        }
        for id in 3..=6 {
            assert_eq!(
                after
                    .execution()
                    .window()
                    .cards()
                    .get(object(&state, id))
                    .unwrap()
                    .tapped(),
                Some(id == 6)
            );
        }
    }
}

#[test]
fn block_payment_reversal_preserves_cap_exhausted_teammate_in_two_headed_giant() {
    use crate::player_wire::BlockerAssignment;
    // Silent Arbiter (single_blocker) + P2 has a paid blocker + P3 has a free blocker.
    // P2 stages the paid blocker -> P3 is cap-exhausted -> P2 gets AttackCost payment prompt ->
    // P2 cancels/redeclares -> P3 MUST remain in later_teammates and receive a Blockers prompt
    // when P2 subsequently submits No Blocks!
    let tax = "This creature can't block unless you pay {2}.";
    let attacking = team_position(vec![
        permanent(1, SEATS[0], combat_fixture_program("Haste")),
        permanent(2, SEATS[0], combat_fixture_program(SINGLE_ATTACKER)),
        permanent(3, SEATS[2], combat_fixture_program(tax)),
        permanent(4, SEATS[3], combat_fixture_program("Haste")),
    ]);
    let (view, decision) = attack_decision(&attacking, 0, false);
    let mut state = submit_attacks(&attacking, 0, &view, &decision, &[(1, 2)]);
    while state.pending_decision().is_none() {
        let actor = state.execution().window().unpassed_priority_holders()[0];
        state = state
            .advance(GameInput {
                basis: state.basis().clone(),
                actor,
                command: GameCommand::Pass,
            })
            .unwrap()
            .into_state();
    }
    // P2 declares the paid blocker, exhausting the team's single_blocker cap.
    let (view, decision) = team_decision(&state, 2);
    let PlayerDomain::Blockers {
        single_blocker: true,
        choices,
        ..
    } = &decision.domain
    else {
        panic!("expected P2 blockers under Silent Arbiter");
    };
    let stage_paid = command(
        &view,
        PlayerAction::Choose {
            decision: decision.decision.clone(),
            response: PlayerChoice::Blockers {
                assignments: vec![BlockerAssignment {
                    blocker: choices[0].blocker.clone(),
                    attackers: vec![choices[0].attackers[0].clone()],
                }],
            },
        },
    );
    let pending_payment = view
        .propose(&stage_paid)
        .unwrap()
        .into_parts()
        .3
        .into_state();
    // P3 was cap-exhausted, so P2 is immediately asked to pay the blocking tax.
    let (view, decision) = team_decision(&pending_payment, 2);
    assert!(
        matches!(decision.domain, PlayerDomain::AttackCost { .. }),
        "expected P2 block-tax payment prompt"
    );
    // P2 cancels/redeclares.
    let cancel = command(
        &view,
        PlayerAction::Choose {
            decision: decision.decision.clone(),
            response: PlayerChoice::RedeclareReversingMana {
                activations: Vec::new(),
            },
        },
    );
    let reversed = view.propose(&cancel).unwrap().into_parts().3.into_state();
    // P2 now declines to block.
    let (view, decision) = team_decision(&reversed, 2);
    assert!(matches!(decision.domain, PlayerDomain::Blockers { .. }));
    let decline = command(
        &view,
        PlayerAction::Choose {
            decision: decision.decision.clone(),
            response: PlayerChoice::Blockers {
                assignments: Vec::new(),
            },
        },
    );
    let after_decline = view.propose(&decline).unwrap().into_parts().3.into_state();
    // P3 MUST NOT be dropped — P3 must now receive the Blockers decision with their free blocker!
    let (view, p3_decision) = team_decision(&after_decline, 3);
    let PlayerDomain::Blockers { choices, .. } = &p3_decision.domain else {
        panic!("P3 must still be prompted for blockers after P2 reversed and declined");
    };
    assert_eq!(choices.len(), 1);
    assert_eq!(
        view.object(&choices[0].blocker).unwrap(),
        object(&after_decline, 4)
    );
}
