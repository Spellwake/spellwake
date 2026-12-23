use super::*;
use crate::variants::{KingdomsRole, KingdomsState, TableVariant};

const SEATS: [SeatId; 6] = [A, B, C, SeatId(8), SeatId(5), SeatId(7)];

fn assert_shared_cut(game: &GameState) {
    let first = game.execution().evaluated_characteristics_shared().unwrap();
    let second = game.execution().evaluated_characteristics_shared().unwrap();
    assert!(std::sync::Arc::ptr_eq(&first, &second));
}

#[test]
fn kingdoms_commander_opening_requires_fifty_life_only_for_the_king() {
    let seats = &SEATS[..5];
    let cards = seats
        .iter()
        .flat_map(|&owner| {
            (0..100).map(move |n| {
                let zone = if n == 0 {
                    ObjectDestination::Command
                } else {
                    ObjectDestination::LibraryBottom
                };
                card(
                    1 + u64::from(owner.0) * 100 + n,
                    owner,
                    zone,
                    Program::artifact(None, vec![]),
                )
            })
        })
        .collect();
    let (context, mut setup) = seed(cards, seats.to_vec(), &[40; 5]);
    setup.table_variant = TableVariant::Kingdoms;
    let roles = KingdomsState::assign_deterministic(seats, 123).unwrap();
    let king = roles.king_seat().unwrap();
    setup.kingdoms = Some(roles);
    let mut opening = OpeningSetup {
        seed: setup,
        entropy: EntropyTape::new(vec![42; 500]),
    };
    assert!(
        GameState::initialize_commander_opening(GameId(420), context.clone(), opening.clone())
            .is_err()
    );
    opening
        .seed
        .life
        .iter_mut()
        .find(|life| life.player == king)
        .unwrap()
        .total = 50.into();
    let identities = seats.iter().map(|&seat| (seat, BTreeSet::new())).collect();
    let admitted = GameState::initialize_commander_opening_with_identities(
        GameId(420),
        context.clone(),
        opening.clone(),
        identities,
    )
    .unwrap();
    assert_shared_cut(admitted.state());
    let game = GameState::initialize_commander_opening(GameId(420), context, opening)
        .unwrap()
        .into_state();
    assert_shared_cut(&game);
    assert!(game.pending_decision().is_some());
    assert_eq!(game.execution().life_total(king), Some(&50.into()));
}

fn kingdoms_game(count: usize, damage: i64) -> GameState {
    let spell = card(
        1,
        A,
        ObjectDestination::Hand,
        Program::instant(
            ManaCost::free(),
            ExecutableBody::new(
                BodyTarget::SINGLE_PLAYER,
                vec![Instruction::DealDamage(Box::new(
                    crate::toolbox::DealDamageSpec {
                        source: crate::toolbox::DamageSourceQuery::EntrySource,
                        recipients: crate::toolbox::DamageTargetQuery::Targets,
                        amount: crate::program::DamageAmountSpec::Expr(
                            crate::program::ValueExpr::Literal(damage.into()),
                        ),
                        exile_if_dies: crate::toolbox::ExileIfDiesMode::None,
                    },
                ))],
            ),
        ),
    );
    let seats = &SEATS[..count];
    let (context, mut setup) = seed(vec![spell], seats.to_vec(), &[20; 6]);
    let roles = (0..1024)
        .map(|word| KingdomsState::assign_deterministic(seats, word).unwrap())
        .find(|roles| {
            roles.king_seat() == Some(B)
                && (count == 5 || roles.role_of(A) == Some(KingdomsRole::Usurper))
        })
        .unwrap();
    for row in &mut setup.life {
        row.total = roles.starting_life_for(row.player, row.total.clone());
    }
    setup.table_variant = TableVariant::Kingdoms;
    setup.kingdoms = Some(roles);
    GameState::initialize(GameId(419), context, setup)
        .unwrap()
        .into_state()
}

#[test]
fn kingdoms_private_roles_reveal_on_departure_and_credit_both_bandits() {
    let state = kingdoms_game(5, 1);
    let roles = state.kingdoms().unwrap();
    let mut bandits = BTreeSet::new();
    for (&seat, &role) in roles.roles() {
        assert_eq!(roles.visible_role(seat, Some(seat), false), Some(role));
        assert_eq!(
            roles.visible_role(seat, None, false),
            (seat == B).then_some(role)
        );
        assert_eq!(
            roles.visible_role(seat, Some(B), false),
            (seat == B).then_some(role)
        );
        if role == KingdomsRole::Bandit {
            bandits.insert(seat);
        }
    }
    let departed = *bandits.first().unwrap();
    let before = state
        .execution()
        .evaluated_characteristics_shared()
        .unwrap();
    let state = step(&state, departed, GameCommand::Concede);
    assert_shared_cut(&state);
    assert!(!std::sync::Arc::ptr_eq(
        &before,
        &state
            .execution()
            .evaluated_characteristics_shared()
            .unwrap()
    ));
    assert_eq!(
        state
            .kingdoms()
            .unwrap()
            .visible_role(departed, None, false),
        Some(KingdomsRole::Bandit)
    );
    let state = step(&state, B, GameCommand::Concede);
    let losers: BTreeSet<_> = state.conclusion().unwrap().losing_players().collect();
    for seat in &SEATS[..5] {
        assert_ne!(losers.contains(seat), bandits.contains(seat));
    }
}

#[test]
fn kingdoms_lethal_spell_swaps_the_crown_only_once_and_keeps_six_players() {
    let state = kingdoms_game(6, 50);
    assert_eq!(state.execution().life_total(B), Some(&50.into()));
    let state = step(
        &state,
        A,
        GameCommand::Cast {
            spell: object(&state, 1),
            target: TargetRef::Player(B),
        },
    );
    let state = SEATS
        .into_iter()
        .fold(state, |s, actor| step(&s, actor, GameCommand::Pass));
    assert_shared_cut(&state);
    assert_eq!(state.outcome(), None);
    assert_eq!(state.execution().life_total(B), Some(&1.into()));
    assert_eq!(state.execution().window().participants().len(), 6);
    let roles = state.kingdoms().unwrap();
    assert_eq!(roles.visible_role(A, None, false), Some(KingdomsRole::King));
    assert_eq!(
        roles.visible_role(B, None, false),
        Some(KingdomsRole::Usurper)
    );
    assert!(roles.usurper_swapped());
    let state = step(&state, A, GameCommand::Concede);
    assert!(state.conclusion().is_some());
}
