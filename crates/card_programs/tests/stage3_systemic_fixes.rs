//! Live `GameState` regression tests for systemic Stage 3 CR fixes.
//!
//! Each test compiles real Oracle text through `v2 -> v2_lowering -> Program::validate`
//! and executes live `spellwake_engine::GameState` gameplay assertions.

use std::collections::BTreeMap;
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::compile_v2_with_reason;
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_contracts::names::NameRules;
use spellwake_engine::{
    combat::CombatRules,
    effects::{DecisionReply, OptionalEffectChoice, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, NativeCandidate},
    mana::{CastResource, CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, GameObject, ObjectDestination, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::Program,
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members = vec![
        "Bear", "Beast", "Fractal", "Goblin", "Human", "Knight", "Soldier", "Turtle", "Warrior",
        "Wizard",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect::<Vec<_>>();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("stage3-systemic-fixes".into(), [9u8; 32], members)
            .expect("vocab"),
    )
}

fn compile_card(
    vocab: &CreatureTypeVocabulary,
    name: &str,
    type_line: &str,
    mana_cost: Option<&str>,
    pt: Option<(&str, &str)>,
    oracle_text: &str,
) -> Program {
    let card = InventoryCard {
        scryfall_id: "00000000-0000-0000-0000-000000000000".to_string(),
        oracle_id: Some("00000000-0000-0000-0000-000000000001".to_string()),
        name: name.to_string(),
        layout: "normal".to_string(),
        faces: vec![CatalogFace {
            name: name.to_string(),
            type_line: Some(type_line.to_string()),
            oracle_text: Some(oracle_text.to_string()),
            mana_cost: mana_cost.map(str::to_string),
            power: pt.map(|(p, _)| p.to_string()),
            toughness: pt.map(|(_, t)| t.to_string()),
        }],
        legalities: BTreeMap::new(),
        eligible_formats: Vec::new(),
        required_by_base_formats: true,
        program_evidence: "stage3-systemic-fixes",
    };
    let program = compile_v2_with_reason(&card, vocab)
        .unwrap_or_else(|e| panic!("failed to compile {name}: {e:?}"));
    program
        .validate(vocab)
        .unwrap_or_else(|e| panic!("failed to validate {name}: {e:?}"));
    program
}

fn start_game(
    vocab: Arc<CreatureTypeVocabulary>,
    mut cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
) -> GameState {
    for i in 0..8u64 {
        cards.push(SeedCard {
            card: CardId(1000 + i),
            owner: ALICE,
            destination: ObjectDestination::LibraryBottom,
            program: Program::artifact(None, vec![]),
        });
        cards.push(SeedCard {
            card: CardId(2000 + i),
            owner: BOB,
            destination: ObjectDestination::LibraryBottom,
            program: Program::artifact(None, vec![]),
        });
    }
    let battlefield_order = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "stage3-systemic-fixes".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "stage3-systemic-fixes-v1".into(),
        "stage3-systemic-fixes".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let seed = GameSeed::with_uniform_life(
        vec![ALICE, BOB],
        ALICE,
        cards,
        battlefield_order,
        mana.iter()
            .map(|&(player, mana_type, amount)| FloatingMana {
                player,
                mana_type,
                amount: amount.into(),
            })
            .collect(),
        20.into(),
        CombatRules::UnrestrictedFreeForAll,
        vocab,
        names,
    );
    GameState::initialize_scheduled(
        GameId(1),
        context,
        seed,
        TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
    )
    .expect("init game")
    .into_state()
}

fn object(game: &GameState, card: u64) -> &GameObject {
    let cards = game.execution().window().cards();
    cards
        .get(cards.current_identity(CardId(card)).expect("card id"))
        .expect("object")
}

fn advance(game: &GameState, actor: SeatId, command: GameCommand) -> NativeCandidate {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command: command.clone(),
    })
    .unwrap_or_else(|e| panic!("command {command:?} failed: {e:?}"))
}

fn pass(game: &GameState) -> GameState {
    let WindowPhase::Priority(PriorityPhase::Ready { holder }) = game.execution().window().phase()
    else {
        panic!(
            "expected priority, got {:?}, pending={:?}",
            game.execution().window().phase(),
            game.pending_decision()
        );
    };
    advance(game, holder, GameCommand::Pass).into_state()
}

fn resolve_top(game: &GameState) -> GameState {
    let g = pass(game);
    pass(&g)
}

fn reply(game: &GameState, choice: DecisionReply) -> GameState {
    let pending = game.pending_decision().expect("expected pending decision");
    advance(
        game,
        pending.chooser(),
        GameCommand::Reply {
            decision: pending.id(),
            choice,
        },
    )
    .into_state()
}

fn pay_mana(items: &[(ManaType, i64)]) -> Option<ManaPayment> {
    Some(ManaPayment {
        from_lots: Default::default(),
        spend: items
            .iter()
            .map(|&(mana_type, amount)| ManaSpend {
                mana_type,
                amount: amount.into(),
            })
            .collect(),
    })
}

fn advance_to_turn_and_step(mut game: GameState, target_turn: u64, target_step: Step) -> GameState {
    for _ in 0..200 {
        let pos = game.turn().expect("scheduled turn").position();
        if pos.number == target_turn && pos.step == target_step {
            return game;
        }
        if let Some(pending) = game.pending_decision() {
            panic!("unexpected pending decision while advancing turns: {pending:?}");
        }
        game = pass(&game);
    }
    panic!("did not reach turn {target_turn} step {target_step:?}");
}

#[test]
fn pit_of_offerings_targets_opponent_graveyard() {
    let vocab = test_vocab();
    let pit = compile_card(
        &vocab,
        "Pit of Offerings",
        "Land — Cave",
        None,
        None,
        "This land enters tapped.\nWhen this land enters, exile up to three target cards from graveyards.\n{T}: Add {C}.\n{T}: Add one mana of any of the exiled cards' colors.",
    );
    let game = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: pit,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: Program::artifact(None, vec![]),
            },
        ],
        &[],
    );
    let pit_id = object(&game, 1).id();
    let opp_gy_id = object(&game, 2).id();

    let mut game = advance(&game, ALICE, GameCommand::PlayLand { land: pit_id }).into_state();
    if game.pending_decision().is_some() {
        game = reply(
            &game,
            DecisionReply::TriggerPermanentTargets(vec![TargetRef::Object(opp_gy_id)]),
        );
    }
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 2).zone(),
        ObjectZone::Exile,
        "Pit of Offerings must exile the targeted card from opponent's graveyard"
    );
}

#[test]
fn galvanic_relay_allows_playing_exiled_card_during_next_turn() {
    let vocab = test_vocab();
    let relay = compile_card(
        &vocab,
        "Galvanic Relay",
        "Sorcery",
        Some("{2}{R}"),
        None,
        "Exile the top card of your library. During your next turn, you may play that card.\nStorm",
    );
    let mountain = compile_card(
        &vocab,
        "Mountain",
        "Basic Land — Mountain",
        None,
        None,
        "{T}: Add {R}.",
    );
    let game = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: relay,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: mountain,
            },
        ],
        &[(ALICE, ManaType::Red, 3)],
    );
    let relay_id = object(&game, 1).id();
    let mut game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: relay_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 3)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    // Resolve Storm trigger + Galvanic Relay
    while !game.execution().window().entries().is_empty() {
        game = resolve_top(&game);
    }

    let exiled_land_id = object(&game, 2).id();
    assert_eq!(object(&game, 2).zone(), ObjectZone::Exile);

    // Same turn (Turn 1): cannot play yet.
    assert!(
        game.advance(GameInput {
            basis: game.basis().clone(),
            actor: ALICE,
            command: GameCommand::PlayLand {
                land: exiled_land_id,
            },
        })
        .is_err(),
        "must not be playable on Turn 1"
    );

    // Advance to Alice's next turn (Turn 3 PrecombatMain).
    let g2 = advance_to_turn_and_step(game, 2, Step::PrecombatMain);
    assert!(
        !g2.execution()
            .may_play_from_exile(object(&g2, 2).id(), ALICE),
        "must not be playable on Bob's turn (Turn 2)"
    );
    let game = advance_to_turn_and_step(g2, 3, Step::PrecombatMain);
    let exiled_land_id = object(&game, 2).id();
    let game = advance(
        &game,
        ALICE,
        GameCommand::PlayLand {
            land: exiled_land_id,
        },
    )
    .into_state();
    assert_eq!(object(&game, 2).zone(), ObjectZone::Battlefield);
}

#[test]
fn knight_errant_of_eos_binds_convoked_x_into_at_most_x_prompt() {
    let vocab = test_vocab();
    let knight = compile_card(
        &vocab,
        "Knight-Errant of Eos",
        "Creature — Human Knight",
        Some("{4}{W}"),
        Some(("4", "4")),
        "Convoke\nWhen this creature enters, look at the top six cards of your library. You may reveal up to two creature cards with mana value X or less from among them, where X is the number of creatures that convoked this spell. Put the revealed cards into your hand, then shuffle.",
    );
    let helper1 = compile_card(
        &vocab,
        "Helper A",
        "Creature — Human",
        Some("{W}"),
        Some(("1", "1")),
        "",
    );
    let helper2 = compile_card(
        &vocab,
        "Helper B",
        "Creature — Human",
        Some("{W}"),
        Some(("1", "1")),
        "",
    );
    let mv1 = compile_card(
        &vocab,
        "Bear One",
        "Creature — Bear",
        Some("{W}"),
        Some(("1", "1")),
        "",
    );
    let mv2 = compile_card(
        &vocab,
        "Bear Two",
        "Creature — Bear",
        Some("{1}{W}"),
        Some(("2", "2")),
        "",
    );
    let mv3 = compile_card(
        &vocab,
        "Bear Three",
        "Creature — Bear",
        Some("{2}{W}"),
        Some(("3", "3")),
        "",
    );

    let game = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: knight,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: helper1,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: helper2,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: mv3,
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: mv2,
            },
            SeedCard {
                card: CardId(6),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: mv1,
            },
        ],
        &[(ALICE, ManaType::White, 3)],
    );
    let knight_id = object(&game, 1).id();
    let h1 = object(&game, 2).id();
    let h2 = object(&game, 3).id();
    let mv1_id = object(&game, 6).id();
    let mv2_id = object(&game, 5).id();

    let mut game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: knight_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 3)]),
                objects: vec![
                    CastResource::Convoke {
                        creature: h1,
                        color: None,
                    },
                    CastResource::Convoke {
                        creature: h2,
                        color: None,
                    },
                ],
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game); // Knight-Errant resolves -> ETB stacks
    game = resolve_top(&game); // ETB resolves

    if let Some(pending) = game.pending_decision()
        && format!("{pending:?}").contains("OptionalEffect")
    {
        game = reply(
            &game,
            DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
        );
    }

    let pending = game
        .pending_decision()
        .expect("Knight-Errant must offer PromptChoice for MV <= 2 creatures");
    let pending_dbg = format!("{pending:?}");
    assert!(
        pending_dbg.contains(&format!("{mv1_id:?}"))
            && pending_dbg.contains(&format!("{mv2_id:?}")),
        "PromptChoice must include MV 1 and MV 2 creatures; got {pending_dbg}"
    );
    assert!(
        !pending_dbg.contains(&format!("{:?}", object(&game, 4).id())),
        "PromptChoice must exclude MV 3 creature; got {pending_dbg}"
    );
}

#[test]
fn ambitious_augmenter_transfers_counters_to_fractal_on_death() {
    let vocab = test_vocab();
    let augmenter = compile_card(
        &vocab,
        "Ambitious Augmenter",
        "Creature — Turtle Wizard",
        Some("{G}"),
        Some(("1", "1")),
        "Increment\nWhen this creature dies, create a 0/0 green and blue Fractal creature token and put its counters on that token.",
    );
    let bolt = compile_card(
        &vocab,
        "Lightning Bolt",
        "Instant",
        Some("{R}"),
        None,
        "Lightning Bolt deals 3 damage to any target.",
    );
    let two_drop = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let game = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: augmenter,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: two_drop,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bolt,
            },
        ],
        &[(ALICE, ManaType::Green, 2), (ALICE, ManaType::Red, 1)],
    );
    let aug_id = object(&game, 1).id();
    let bear_id = object(&game, 2).id();
    let bolt_id = object(&game, 3).id();

    let mut game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: bear_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game); // Increment resolves (+1/+1 counter on Augmenter)
    game = resolve_top(&game); // Bear resolves

    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: bolt_id,
            target: Some(TargetRef::Object(aug_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game); // Bolt resolves -> Augmenter dies -> dies trigger stacks
    game = resolve_top(&game); // dies trigger resolves

    let fractals: Vec<_> = game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Battlefield && o.is_token())
        .collect();
    assert_eq!(
        fractals.len(),
        1,
        "0/0 Fractal token must survive SBA by receiving Ambitious Augmenter's +1/+1 counter"
    );
}
