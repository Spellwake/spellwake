use super::*;
use crate::effects::{CounterKind, developer::DeveloperAction};
use crate::object_identity::{DeveloperPrinting, ObjectZone};

fn change(state: &GameState, change: DeveloperAction) -> GameInput {
    GameInput {
        command: GameCommand::Developer(change),
        ..play(state)
    }
}

// Match the application's native worker stack for the complete state-based action path.
fn on_game_thread(test: fn()) {
    std::thread::Builder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(test)
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn developer_mana_counters_and_losses_use_priority_and_checks() {
    on_game_thread(check_adjustments);
}

fn check_adjustments() {
    let state = fixture();
    let before = state.clone();
    let mut mana = change(
        &state,
        DeveloperAction::AddMana([1, 2, 3, 4, 5, 6].map(Into::into)),
    );
    mana.actor = B;
    assert!(state.advance(mana.clone()).is_err());
    assert_eq!(state, before);
    assert!(!state.developer_adjusted());
    mana.actor = A;
    let mut game = state.advance(mana).unwrap().into_state();
    assert!(game.developer_adjusted());
    for (kind, amount) in ManaType::ALL.into_iter().zip([1, 2, 3, 11, 5, 6]) {
        assert_eq!(game.execution.mana(A, kind), amount.into());
    }
    assert_eq!(game.execution.mana(B, ManaType::Blue), 11.into());
    for kind in [
        CounterKind::Poison,
        CounterKind::Energy,
        CounterKind::Experience,
    ] {
        for n in [1, 2] {
            game = game
                .advance(change(
                    &game,
                    DeveloperAction::AddCounters {
                        kind,
                        amount: 1.into(),
                    },
                ))
                .unwrap()
                .into_state();
            assert_eq!(game.execution.player_counters_of_kind(A, kind), n.into());
            assert_eq!(game.execution.player_counters_of_kind(B, kind), 0.into());
        }
    }
    for loss in [
        DeveloperAction::SetLife(0.into()),
        DeveloperAction::AddCounters {
            kind: CounterKind::Poison,
            amount: 8.into(),
        },
    ] {
        assert!(
            game.advance(change(&game, loss))
                .unwrap()
                .state()
                .outcome()
                .is_some()
        );
    }
}

#[test]
fn developer_card_replays_and_keeps_its_printing_when_played() {
    on_game_thread(check_card);
}

fn check_card() {
    let mut state = fixture();
    let printing = DeveloperPrinting {
        definition: [1; 16],
        printing: [2; 16],
    };
    let give = DeveloperAction::GiveCard {
        name: "Forest".into(),
        printing,
    };
    let before = state.clone();
    assert!(state.advance(change(&state, give.clone())).is_err());
    assert_eq!(state, before);
    state
        .register_conjure_card("Forest", Program::land(Default::default(), vec![]))
        .unwrap();
    let input = change(&state, give);
    let given = state.advance(input.clone()).unwrap().into_state();
    assert_eq!(given, state.advance(input).unwrap().into_state());
    let land = object(&given, 5);
    let card = given.execution.window().cards().get(land).unwrap();
    assert_eq!(card.owner(), A);
    assert_eq!(card.zone(), ObjectZone::Hand(A));
    let played = given
        .advance(GameInput {
            command: GameCommand::PlayLand { land },
            ..play(&given)
        })
        .unwrap()
        .into_state();
    assert!(played.developer_adjusted());
    let permanent = played
        .execution
        .window()
        .cards()
        .get(object(&played, 5))
        .unwrap();
    assert_eq!(permanent.zone(), ObjectZone::Battlefield);
    assert_eq!(permanent.developer_printing(), Some(&printing));
}
