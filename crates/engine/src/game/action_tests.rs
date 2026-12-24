//! Faults at the actual root boundary, inaccessible to production callers.
use super::*;
use crate::combat::CombatRules;
use crate::program::{BodyTarget, ExecutableBody};
use crate::setup::GameSeed;
use crate::{
    effects::Program,
    mana::{ManaAbility, ManaCost, ManaOutput, ManaType},
    object_identity::{CardId, ObjectDestination},
    turn::Step,
};

const A: SeatId = SeatId(0);
const B: SeatId = SeatId(1);

#[cfg(debug_assertions)]
mod developer;

fn fixture() -> GameState {
    fixture_with_planes(false)
}
fn fixture_with_planes(with_planes: bool) -> GameState {
    planar_fixture(with_planes, vec![])
}
fn planar_fixture(
    with_planes: bool,
    mut modifiers: Vec<crate::characteristics::StaticContinuousAbility>,
) -> GameState {
    let mut cards: Vec<_> = (1..=2)
        .map(|id| SeedCard {
            card: CardId(id),
            owner: A,
            destination: ObjectDestination::Hand,
            program: Program::land(
                std::collections::BTreeSet::new(),
                vec![ManaAbility {
                    id: ManaAbilityId(0),
                    output: ManaOutput::Fixed(BTreeMap::from([(ManaType::Red, 1.into())])),
                }],
            ),
        })
        .collect();
    cards.push(SeedCard {
        card: CardId(3),
        owner: A,
        destination: ObjectDestination::Hand,
        program: Program::sorcery(
            ManaCost::one(ManaType::Red),
            ExecutableBody::new(
                BodyTarget::SINGLE_CREATURE,
                vec![crate::program::Instruction::DealDamage(Box::new(
                    crate::toolbox::DealDamageSpec {
                        source: crate::toolbox::DamageSourceQuery::EntrySource,
                        recipients: crate::toolbox::DamageTargetQuery::Targets,
                        amount: crate::program::DamageAmountSpec::Expr(
                            crate::program::ValueExpr::Literal(1.into()),
                        ),
                        exile_if_dies: crate::toolbox::ExileIfDiesMode::None,
                    },
                ))],
            ),
        ),
    });
    cards.push(SeedCard {
        card: CardId(4),
        owner: B,
        destination: ObjectDestination::Battlefield { controller: B },
        program: Program::creature(None, 3.into(), 3.into(), std::collections::BTreeSet::new()),
    });
    let source = &mut cards.last_mut().unwrap().program;
    source.continuous = modifiers.pop().map(Box::new);
    source.additional_battlefield_abilities = modifiers;
    let planar = if with_planes {
        let deck = [5, 7, 6]
            .into_iter()
            .map(|id| {
                let mut program = Program::land(Default::default(), vec![]);
                program.card_types = std::collections::BTreeSet::from([if id == 7 {
                    crate::program::CardType::Phenomenon
                } else {
                    crate::program::CardType::Plane
                }]);
                (
                    SeedCard {
                        card: CardId(id),
                        owner: A,
                        destination: ObjectDestination::Command,
                        program,
                    },
                    format!("Plane {id}"),
                )
            })
            .collect();
        Some(deck)
    } else {
        None
    };
    GameState::initialize_scheduled(
        GameId(7),
        GameContext::new(
            "r".into(),
            "cr".into(),
            "cat".into(),
            "p".into(),
            "individual".into(),
            crate::test_support::creature_types::synthetic_vocabulary_for_rules("cr").id(),
            spellwake_contracts::names::NameRules::literal_names().id(),
        )
        .unwrap(),
        {
            let mut seed = GameSeed::with_uniform_life(
                vec![A, B],
                A,
                cards,
                vec![CardId(4)],
                vec![
                    FloatingMana {
                        player: A,
                        mana_type: ManaType::Red,
                        amount: 7.into(),
                    },
                    FloatingMana {
                        player: B,
                        mana_type: ManaType::Blue,
                        amount: 11.into(),
                    },
                ],
                20.into(),
                CombatRules::UnrestrictedFreeForAll,
                crate::test_support::creature_types::synthetic_vocabulary_for_rules("cr"),
                std::sync::Arc::new(spellwake_contracts::names::NameRules::literal_names()),
            );
            if let Some(deck) = planar {
                seed.install_planar_deck(deck).unwrap();
            }
            seed
        },
        TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
    )
    .unwrap()
    .into_state()
}
#[test]
fn planar_choice_keeps_one_result_then_bottoms_one_card_without_rerolling() {
    use crate::characteristics::{
        ReplaceableEvent, StaticAbilityId, StaticContinuousAbility, StaticReplacementAction,
    };
    use crate::program::AffectedPlayers;
    let player = AffectedPlayers::EachPlayer;
    let modifiers = vec![
        StaticContinuousAbility::EventReplacement {
            id: StaticAbilityId(1),
            event: ReplaceableEvent::RollDice {
                player,
                planar: true,
                sides: None,
            },
            condition: None,
            action: StaticReplacementAction::RollExtraDieIgnoreChosen,
        },
        StaticContinuousAbility::EventReplacement {
            id: StaticAbilityId(2),
            event: ReplaceableEvent::Planeswalk { player },
            condition: None,
            action: StaticReplacementAction::PlaneswalkLookReorder { look: 2, bottom: 1 },
        },
    ];
    let roll = |state: &GameState| {
        state
            .advance(GameInput {
                basis: state.basis.clone(),
                actor: A,
                command: GameCommand::RollPlanarDie,
            })
            .unwrap()
            .into_state()
    };
    let choose = |state: &GameState, actor, index| {
        state.advance(GameInput {
            basis: state.basis.clone(),
            actor,
            command: GameCommand::Reply {
                decision: state.pending_decision().unwrap().id(),
                choice: DecisionReply::OptionIndex(index),
            },
        })
    };
    // A modified blank must be presented as chaos, just as it will resolve.
    let mut altered = modifiers.clone();
    altered.push(StaticContinuousAbility::Modifier {
        id: StaticAbilityId(3),
        rule: crate::characteristics::StaticModifierRule::PlanarDieBlankIsChaos,
    });
    let modified = roll(&planar_fixture(true, altered).with_entropy(EntropyTape::new(vec![2, 0])));
    let RuleFrame::OptionIndex(options) = modified.pending_decision().unwrap().frame() else {
        panic!()
    };
    assert_eq!(options.labels(), ["Keep chaos", "Keep planeswalk"]);

    let mut game = planar_fixture(true, modifiers).with_entropy(EntropyTape::new(vec![2, 3, 0, 1]));
    // Both faces blank. No meaningless prompt.
    game = roll(&game);
    assert!(game.pending_decision().is_none());
    game = roll(&game);
    assert_eq!(game.entropy().unwrap().position(), 4);
    assert_eq!(game.execution().mana(A, ManaType::Red), 6.into());
    let RuleFrame::OptionIndex(faces) = game.pending_decision().unwrap().frame() else {
        panic!()
    };
    assert_eq!(faces.labels(), ["Keep chaos", "Keep planeswalk"]);
    let original = game.clone();
    assert!(choose(&game, B, 1).is_err());
    assert!(choose(&game, A, 2).is_err());
    assert_eq!(game, original);
    let chaos = choose(&game, A, 0).unwrap().into_state();
    assert_eq!(
        chaos.planechase().unwrap().last_roll(),
        Some(crate::variants::PlanarDieOutcome::Chaos)
    );
    assert_eq!(
        chaos.planechase().unwrap().active_plane().unwrap().name,
        "Plane 5"
    );
    game = choose(&game, A, 1).unwrap().into_state();
    let RuleFrame::OptionIndex(order) = game.pending_decision().unwrap().frame() else {
        panic!()
    };
    assert_eq!(
        order.labels(),
        ["Put Plane 7 on bottom", "Put Plane 6 on bottom"]
    );
    assert!(choose(&game, B, 0).is_err());
    game = choose(&game, A, 0).unwrap().into_state();
    assert!(game.pending_decision().is_none());
    assert_eq!(
        game.planechase().unwrap().active_plane().unwrap().name,
        "Plane 6"
    );
    assert_eq!(game.planechase().unwrap().next_roll_generic_cost(), 2);
    assert_eq!(game.execution().mana(A, ManaType::Red), 6.into());
    assert_eq!(game.entropy().unwrap().position(), 4);
}

#[test]
fn planar_roll_spends_only_after_first_and_preserves_rejected_state() {
    let roll = |state: &GameState, actor| {
        state.advance(GameInput {
            basis: state.basis.clone(),
            actor,
            command: GameCommand::RollPlanarDie,
        })
    };
    assert!(roll(&fixture().with_entropy(EntropyTape::new(vec![0])), A).is_err());
    let mut game = fixture_with_planes(true).with_entropy(EntropyTape::new(vec![2, 0, 1, 3, 4]));
    assert!(roll(&game, B).is_err());
    assert_eq!(game.entropy().unwrap().position(), 0);
    for (cost, mana) in [(0, 7), (1, 6), (2, 4), (3, 1)] {
        assert_eq!(game.planechase().unwrap().next_roll_generic_cost(), cost);
        game = roll(&game, A).unwrap().into_state();
        assert_eq!(game.execution().mana(A, ManaType::Red), mana.into());
    }
    assert_eq!(
        game.planechase().unwrap().active_plane().unwrap().name,
        "Plane 6"
    );
    let original = game.clone();
    assert!(roll(&game, A).is_err());
    assert_eq!(game, original);
}

fn object(state: &GameState, id: u64) -> ObjectId {
    state
        .execution
        .window()
        .cards()
        .current_identity(CardId(id))
        .unwrap()
}
fn play(state: &GameState) -> GameInput {
    GameInput {
        basis: state.basis.clone(),
        actor: A,
        command: GameCommand::PlayLand {
            land: object(state, 1),
        },
    }
}
#[test]
fn land_immediate_and_late_faults_preserve_cards_count_priority_and_resources() {
    for fault in 0..9 {
        let mut state = fixture();
        match fault {
            0 => state.basis.revision = u64::MAX,
            1 => state.execution.set_test_revision(u64::MAX),
            2 => state.execution.set_test_window_revision(u64::MAX),
            3 => state.execution.set_test_priority_revision(u64::MAX),
            4 => state.execution.set_test_object_allocator(u64::MAX, false),
            5 => state.execution.set_test_object_allocator(u64::MAX, true),
            6 => state.execution.set_test_revision(u64::MAX - 1),
            7 => state.execution.set_test_window_revision(u64::MAX - 1),
            8 => state.execution.set_test_priority_revision(u64::MAX - 1),
            _ => unreachable!(),
        }
        let before = state.clone();
        assert!(state.advance(play(&state)).is_err(), "fault {fault}");
        assert_eq!(state, before, "fault {fault}");
        assert_eq!(state.turn().unwrap().lands_played(), &0.into());
        assert_eq!(state.execution.mana(A, ManaType::Red), 7.into());
        assert_eq!(state.execution.mana(B, ManaType::Blue), 11.into());
        assert!(state.execution.window().entries().is_empty());
    }
}
#[test]
fn land_does_not_need_a_stack_entry_identity() {
    let mut state = fixture();
    state.execution.set_test_stack_next_entry(u64::MAX);
    let played = state.advance(play(&state)).unwrap();
    assert!(played.land_play().is_some());
    assert!(played.mana_payment().is_none());
    assert!(played.state().execution.window().entries().is_empty());
    assert_eq!(played.state().turn().unwrap().lands_played(), &1.into());
}
#[test]
fn failed_later_sorcery_retains_accepted_land_and_count_without_debit() {
    let state = fixture();
    let paid = state.advance(play(&state)).unwrap().into_state();
    for fault in 0..4 {
        let mut state = paid.clone();
        match fault {
            0 => state.execution.set_test_stack_next_entry(u64::MAX),
            1 => state.execution.set_test_revision(u64::MAX - 1),
            2 => state.execution.set_test_window_revision(u64::MAX - 1),
            3 => state.execution.set_test_priority_revision(u64::MAX - 1),
            _ => unreachable!(),
        }
        let before = state.clone();
        let input = GameInput {
            basis: state.basis.clone(),
            actor: A,
            command: GameCommand::Cast {
                spell: object(&state, 3),
                target: TargetRef::Object(object(&state, 4)),
            },
        };
        assert!(state.advance(input).is_err(), "fault {fault}");
        assert_eq!(state, before);
        assert_eq!(state.turn().unwrap().lands_played(), &1.into());
        assert_eq!(state.execution.mana(A, ManaType::Red), 7.into());
        assert_eq!(
            state
                .execution
                .window()
                .cards()
                .get(object(&state, 1))
                .unwrap()
                .zone(),
            ObjectZone::Battlefield
        );
    }
}
