//! End-to-end regression tests for Wave 3 batch `31_wave3_batch_12`:
//! 1. `max_speed_trigger_missing_condition` (Mendicant Core, Guidelight; Aether Syphon)
//! 2. `one_or_more_leaves_graveyard_triggers_per_card` (Dredger's Insight; Teval, the Balanced Scale)
//! 3. `prohibit_casting_ignores_same_name_as_linked_exile_flag` (Ashiok's Erasure; Circu, Dimir Lobotomist)

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    combat::CombatRules,
    effects::{DecisionReply, OptionalEffectChoice, ResolutionPaymentReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, NativeCandidate, RuleFrame},
    mana::{CastingPayment, FloatingMana, ManaAbilityRef, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, GameObject, ObjectDestination, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{Program, TriggerEvent, TriggerGrouping},
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);

#[derive(Deserialize)]
struct FixtureVocabularySource {
    sha256: String,
    rules_revision: String,
}

#[derive(Deserialize)]
struct FixtureVocabularyEntry {
    canonical_label: String,
}

#[derive(Deserialize)]
struct FixtureVocabularyInput {
    source: FixtureVocabularySource,
    entries: Vec<FixtureVocabularyEntry>,
}

fn load_vocab() -> Arc<CreatureTypeVocabulary> {
    let bytes = include_bytes!("../../content/tests/fixtures/creature-vocabulary.input.json");
    let fixture: FixtureVocabularyInput =
        serde_json::from_slice(bytes).expect("parse creature vocabulary fixture");
    let members: Vec<String> = fixture
        .entries
        .into_iter()
        .map(|e| e.canonical_label)
        .collect();
    let mut sha = [0u8; 32];
    for (i, slot) in sha.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&fixture.source.sha256[i * 2..i * 2 + 2], 16).expect("hex byte");
    }
    Arc::new(
        CreatureTypeVocabulary::new(fixture.source.rules_revision, sha, members)
            .expect("construct CreatureTypeVocabulary"),
    )
}

fn compile_single(
    name: &str,
    mana_cost: Option<&str>,
    type_line: &str,
    oracle_text: &str,
    pt: Option<(&str, &str)>,
) -> Program {
    let input = CustomCardCompileInput {
        layout: "normal".to_owned(),
        rarity: "rare".to_owned(),
        faces: vec![CustomCardFaceRules {
            name: name.to_owned(),
            mana_cost: mana_cost.map(str::to_owned),
            type_line: type_line.to_owned(),
            oracle_text: oracle_text.to_owned(),
            power: pt.map(|(p, _)| p.to_owned()),
            toughness: pt.map(|(_, t)| t.to_owned()),
            loyalty: None,
            defense: None,
            color_indicator: None,
        }],
        set_plugin: None,
    };
    let vocab = load_vocab();
    let compiled = std::thread::Builder::new()
        .stack_size(32 * 1024 * 1024)
        .spawn(move || compile_custom_card(&input, &vocab))
        .expect("spawn compiler thread")
        .join()
        .expect("join compiler thread");
    assert!(
        compiled.program.is_some(),
        "expected {name} to compile cleanly, got report={:?}",
        compiled.report
    );
    *compiled.program.expect("compiled program")
}

fn try_advance(
    game: &GameState,
    actor: SeatId,
    command: GameCommand,
) -> Result<NativeCandidate, spellwake_engine::game::GameError> {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command,
    })
}

fn advance(game: &GameState, actor: SeatId, command: GameCommand) -> NativeCandidate {
    try_advance(game, actor, command.clone())
        .unwrap_or_else(|e| panic!("command {command:?} failed: {e:?}"))
}

fn pass(game: &GameState) -> GameState {
    match game.execution().window().phase() {
        WindowPhase::Priority(PriorityPhase::Ready { holder }) => {
            advance(game, holder, GameCommand::Pass).into_state()
        }
        WindowPhase::Priority(PriorityPhase::RequiresChecks { candidate }) => {
            advance(game, candidate, GameCommand::Pass).into_state()
        }
        other => panic!(
            "expected priority, got {other:?}, pending={:?}",
            game.pending_decision()
        ),
    }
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

fn seed(card: u64, owner: SeatId, destination: ObjectDestination, program: Program) -> SeedCard {
    SeedCard {
        card: CardId(card),
        owner,
        destination,
        program,
    }
}

fn object(game: &GameState, card: u64) -> &GameObject {
    let cards = game.execution().window().cards();
    cards
        .get(cards.current_identity(CardId(card)).expect("card id"))
        .expect("object")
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

fn start_game(cards: Vec<SeedCard>, mana: &[(SeatId, ManaType, i64)], step: Step) -> GameState {
    let vocab = load_vocab();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "wave3-batch-12-test".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "wave3-batch-12-v1".into(),
        "wave3-batch-12-test".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let battlefield_order: Vec<CardId> = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let mut g = GameState::initialize_scheduled(
        GameId(3012),
        context,
        GameSeed::with_uniform_life(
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
        ),
        TurnStart { number: 2, step },
    )
    .expect("init game")
    .into_state();
    g = resolve_pending_non_interactive(g);
    g
}

fn resolve_pending_non_interactive(mut game: GameState) -> GameState {
    for _ in 0..32 {
        let Some(pending) = game.pending_decision() else {
            break;
        };
        match pending.frame() {
            RuleFrame::TimestampOrder(order) => {
                let members = order.members().iter().map(|m| m.member).collect();
                game = reply(&game, DecisionReply::TimestampOrder(members));
            }
            RuleFrame::Triggers(order) => {
                let ids = order.instances().to_vec();
                game = reply(&game, DecisionReply::OrderTriggers(ids));
            }
            _ => break,
        }
    }
    game
}

fn resolve_all(mut game: GameState) -> GameState {
    for _ in 0..64 {
        game = resolve_pending_non_interactive(game);
        if game.pending_decision().is_some() {
            panic!(
                "unexpected interactive decision: {:?}",
                game.pending_decision()
            );
        }
        if game.execution().window().entries().is_empty() {
            break;
        }
        game = pass(&game);
    }
    assert!(
        game.execution().window().entries().is_empty(),
        "stack should be empty after resolve_all"
    );
    game
}

fn advance_to_next_alice_main(mut game: GameState) -> GameState {
    let start_turn = game.turn().expect("turn").position().number;
    for _ in 0..160 {
        let pos = game.turn().expect("turn").position();
        if pos.number > start_turn
            && game.execution().window().active_player() == ALICE
            && pos.step == Step::PrecombatMain
            && game.execution().window().entries().is_empty()
            && game.pending_decision().is_none()
        {
            return game;
        }
        if let Some(pending) = game.pending_decision() {
            match pending.frame() {
                RuleFrame::Combat(_) => {
                    game = reply(&game, DecisionReply::DeclareAttackers(vec![]));
                    continue;
                }
                RuleFrame::TimestampOrder(order) => {
                    let members = order.members().iter().map(|m| m.member).collect();
                    game = reply(&game, DecisionReply::TimestampOrder(members));
                    continue;
                }
                RuleFrame::Triggers(order) => {
                    let ids = order.instances().to_vec();
                    game = reply(&game, DecisionReply::OrderTriggers(ids));
                    continue;
                }
                _ => panic!(
                    "unexpected decision while advancing turn: {:?}",
                    pending.frame()
                ),
            }
        }
        game = pass(&game);
    }
    panic!("did not reach Alice's next PrecombatMain");
}

fn assert_life(game: &GameState, seat: SeatId, expected: i64, msg: &str) {
    assert_eq!(
        game.execution().life_total(seat),
        Some(&expected.into()),
        "{msg}"
    );
}

// ============================================================================
// 1. max_speed_trigger_missing_condition (CR 702.179a/e)
// ============================================================================

#[test]
fn mendicant_core_max_speed_copy_trigger_requires_speed_4() {
    let mendicant = compile_single(
        "Mendicant Core, Guidelight",
        Some("{W}{U}"),
        "Legendary Artifact Creature — Robot",
        "Start your engines! (If you have no speed, it starts at 1. It increases once on each of your turns when an opponent loses life. Max speed is 4.)\nMendicant Core, Guidelight's power is equal to the number of artifacts you control.\nMax speed — Whenever you cast an artifact spell, you may pay {1}. If you do, copy it. (The copy becomes a token.)",
        Some(("*", "3")),
    );
    let copy_trig = mendicant
        .triggered
        .iter()
        .find(|t| matches!(&*t.condition.event, TriggerEvent::SpellCast { .. }))
        .expect("Mendicant Core must have an artifact SpellCast trigger");
    assert!(
        copy_trig.condition.intervening_if.is_some(),
        "Mendicant Core's Max speed trigger must have an intervening_if speed condition"
    );
    assert!(
        copy_trig.condition.recheck_on_resolution,
        "Mendicant Core's Max speed trigger must recheck_on_resolution"
    );

    let sol_ring = compile_single(
        "Sol Ring",
        Some("{1}"),
        "Artifact",
        "{T}: Add {C}{C}.",
        None,
    );
    let sol_mana_ab = sol_ring.mana[0].id;
    let ping = compile_single(
        "Ping",
        Some("{0}"),
        "Sorcery",
        "Ping deals 1 damage to target player.",
        None,
    );
    let mountain = compile_single(
        "Mountain",
        None,
        "Basic Land — Mountain",
        "{T}: Add {R}.",
        None,
    );

    let mut game = start_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, mendicant),
            seed(2, ALICE, ObjectDestination::Hand, sol_ring.clone()),
            seed(3, ALICE, ObjectDestination::Hand, sol_ring),
            seed(4, ALICE, ObjectDestination::Hand, ping.clone()),
            seed(5, ALICE, ObjectDestination::Hand, ping.clone()),
            seed(6, ALICE, ObjectDestination::Hand, ping),
            seed(7, ALICE, ObjectDestination::LibraryTop, mountain.clone()),
            seed(8, ALICE, ObjectDestination::LibraryTop, mountain.clone()),
            seed(9, ALICE, ObjectDestination::LibraryTop, mountain.clone()),
            seed(10, BOB, ObjectDestination::LibraryTop, mountain.clone()),
            seed(11, BOB, ObjectDestination::LibraryTop, mountain.clone()),
            seed(12, BOB, ObjectDestination::LibraryTop, mountain),
        ],
        &[
            (ALICE, ManaType::White, 1),
            (ALICE, ManaType::Blue, 1),
            (ALICE, ManaType::Colourless, 1),
        ],
        Step::PrecombatMain,
    );

    // Cast Mendicant Core -> enters battlefield -> speed becomes 1.
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1), (ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_all(game);
    assert_eq!(game.execution().speed(ALICE), 1);

    // At speed 1, casting Sol Ring MUST NOT stack the Max speed copy trigger!
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 2).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    assert_eq!(
        game.execution().window().entries().len(),
        1,
        "at speed 1, casting Sol Ring must stack only Sol Ring (no Max speed copy trigger)"
    );
    game = resolve_all(game);
    let sol_ring_count_at_speed_1 = game
        .execution()
        .evaluated_characteristics()
        .expect("evaluated")
        .objects
        .values()
        .filter(|o| {
            o.zone == ObjectZone::Battlefield
                && o.current_names.iter().any(|n| n.as_str() == "Sol Ring")
        })
        .count();
    assert_eq!(sol_ring_count_at_speed_1, 1);

    // Increase Alice's speed from 1 -> 2 -> 3 -> 4 across 3 turns.
    for ping_id in [4u64, 5, 6] {
        game = advance(
            &game,
            ALICE,
            GameCommand::Cast {
                spell: object(&game, ping_id).id(),
                target: TargetRef::Player(BOB),
            },
        )
        .into_state();
        game = resolve_all(game);
        if ping_id < 6 {
            game = advance_to_next_alice_main(game);
        }
    }
    assert_eq!(game.execution().speed(ALICE), 4);

    // Tap the first Sol Ring for {C}{C} so Alice has {2} to cast the second Sol Ring and pay {1} to copy it.
    let first_sol_ring_id = object(&game, 2).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateMana {
            source: first_sol_ring_id,
            ability: ManaAbilityRef::Printed(sol_mana_ab),
        },
    )
    .into_state();

    // At speed 4, casting the second Sol Ring MUST stack the Max speed copy trigger!
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 3).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    assert_eq!(
        game.execution().window().entries().len(),
        2,
        "at speed 4, casting Sol Ring must stack Sol Ring + Mendicant Core's copy trigger"
    );

    // Pass priority to resolve the copy trigger and pay {1}.
    for _ in 0..32 {
        game = resolve_pending_non_interactive(game);
        if let Some(pending) = game.pending_decision() {
            match pending.frame() {
                RuleFrame::ResolutionPayment(_) => {
                    game = reply(
                        &game,
                        DecisionReply::ResolutionPayment(ResolutionPaymentReply::Pay(
                            pay_mana(&[(ManaType::Colourless, 1)]).unwrap(),
                        )),
                    );
                }
                RuleFrame::OptionalEffect(_) => {
                    game = reply(
                        &game,
                        DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
                    );
                }
                other => panic!("unexpected decision during copy trigger: {other:?}"),
            }
            continue;
        }
        if game.execution().window().entries().is_empty() {
            break;
        }
        game = pass(&game);
    }

    let sol_ring_count_at_speed_4 = game
        .execution()
        .evaluated_characteristics()
        .expect("evaluated")
        .objects
        .values()
        .filter(|o| {
            o.zone == ObjectZone::Battlefield
                && o.current_names.iter().any(|n| n.as_str() == "Sol Ring")
        })
        .count();
    assert_eq!(
        sol_ring_count_at_speed_4, 3,
        "at speed 4, paying {{1}} must copy Sol Ring (1 original + 1 cast + 1 token copy = 3)"
    );
}

#[test]
fn aether_syphon_max_speed_draw_mill_trigger_requires_speed_4() {
    let syphon = compile_single(
        "Aether Syphon",
        Some("{1}{U}{U}"),
        "Artifact",
        "Start your engines! (If you have no speed, it starts at 1. It increases once on each of your turns when an opponent loses life. Max speed is 4.)\n{2}, {T}: Draw a card.\nMax speed — Whenever you draw a card, each opponent mills two cards.",
        None,
    );
    let draw_trig = syphon
        .triggered
        .iter()
        .find(|t| matches!(&*t.condition.event, TriggerEvent::PlayerAction { .. }))
        .expect("Aether Syphon must have a draw trigger");
    assert!(
        draw_trig.condition.intervening_if.is_some(),
        "Aether Syphon's Max speed trigger must have an intervening_if speed condition"
    );
    assert!(
        draw_trig.condition.recheck_on_resolution,
        "Aether Syphon's Max speed trigger must recheck_on_resolution"
    );
    let draw_ab = syphon.activated[0].id;

    let ping = compile_single(
        "Ping",
        Some("{0}"),
        "Sorcery",
        "Ping deals 1 damage to target player.",
        None,
    );
    let sol_ring = compile_single(
        "Sol Ring",
        Some("{1}"),
        "Artifact",
        "{T}: Add {C}{C}.",
        None,
    );
    let sol_ab = sol_ring.mana[0].id;
    let island = compile_single("Island", None, "Basic Land — Island", "{T}: Add {U}.", None);

    let mut cards = vec![
        seed(1, ALICE, ObjectDestination::Hand, syphon),
        seed(
            2,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            sol_ring,
        ),
        seed(3, ALICE, ObjectDestination::Hand, ping.clone()),
        seed(4, ALICE, ObjectDestination::Hand, ping.clone()),
        seed(5, ALICE, ObjectDestination::Hand, ping),
    ];
    for id in 10..20 {
        cards.push(seed(
            id,
            ALICE,
            ObjectDestination::LibraryTop,
            island.clone(),
        ));
        cards.push(seed(
            id + 20,
            BOB,
            ObjectDestination::LibraryTop,
            island.clone(),
        ));
    }

    let mut game = start_game(cards, &[(ALICE, ManaType::Blue, 3)], Step::PrecombatMain);

    // Cast Aether Syphon -> enters -> speed becomes 1.
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 3)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_all(game);
    assert_eq!(game.execution().speed(ALICE), 1);

    // Tap Sol Ring for {C}{C} and activate Aether Syphon's {2}, {T}: Draw a card at speed 1.
    let sol_id = object(&game, 2).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateMana {
            source: sol_id,
            ability: ManaAbilityRef::Printed(sol_ab),
        },
    )
    .into_state();
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: object(&game, 1).id(),
            ability: draw_ab,
            payment: pay_mana(&[(ManaType::Colourless, 2)]),
        },
    )
    .into_state();
    game = resolve_all(game);

    assert_eq!(
        game.execution().window().cards().graveyard(BOB).len(),
        0,
        "at speed 1, Aether Syphon must NOT mill opponent on draw"
    );

    // Raise Alice's speed from 1 -> 2 -> 3 -> 4 across 3 turns.
    for ping_id in [3u64, 4, 5] {
        game = advance(
            &game,
            ALICE,
            GameCommand::Cast {
                spell: object(&game, ping_id).id(),
                target: TargetRef::Player(BOB),
            },
        )
        .into_state();
        game = resolve_all(game);
        if ping_id < 5 {
            game = advance_to_next_alice_main(game);
        }
    }
    assert_eq!(game.execution().speed(ALICE), 4);
    assert_eq!(
        game.execution().window().cards().graveyard(BOB).len(),
        0,
        "Bob's graveyard should still be 0 before drawing at speed 4"
    );

    // Now at speed 4, activate Aether Syphon's {2}, {T}: Draw a card -> Bob MUST mill 2!
    let sol_id = object(&game, 2).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateMana {
            source: sol_id,
            ability: ManaAbilityRef::Printed(sol_ab),
        },
    )
    .into_state();
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: object(&game, 1).id(),
            ability: draw_ab,
            payment: pay_mana(&[(ManaType::Colourless, 2)]),
        },
    )
    .into_state();
    game = resolve_all(game);

    assert_eq!(
        game.execution().window().cards().graveyard(BOB).len(),
        2,
        "at speed 4, drawing a card must trigger Aether Syphon and mill Bob for 2"
    );
}

// ============================================================================
// 2. one_or_more_leaves_graveyard_triggers_per_card (CR 603.2c)
// ============================================================================

#[test]
fn dredgers_insight_one_or_more_leaves_graveyard_triggers_once_per_batch() {
    let insight = compile_single(
        "Dredger's Insight",
        Some("{1}{G}"),
        "Enchantment",
        "When this enchantment enters, mill four cards. You may put an artifact, creature, or land card from among them into your hand.\nWhenever one or more artifact and/or creature cards leave your graveyard, you gain 1 life.",
        None,
    );
    let lg_trig = insight
        .triggered
        .iter()
        .find(|t| matches!(&*t.condition.event, TriggerEvent::LeavesGraveyard { .. }))
        .expect("Dredger's Insight must have a LeavesGraveyard trigger");
    assert_eq!(
        lg_trig.grouping,
        TriggerGrouping::OneOrMoreByPlayer,
        "Dredger's Insight LeavesGraveyard trigger must use OneOrMoreByPlayer"
    );

    let crypt = compile_single(
        "Tormod's Crypt",
        Some("{0}"),
        "Artifact",
        "{T}, Sacrifice Tormod's Crypt: Exile target player's graveyard.",
        None,
    );
    let crypt_ab = crypt.activated[0].id;
    let bear = compile_single(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );
    let ornithopter = compile_single(
        "Ornithopter",
        Some("{0}"),
        "Artifact Creature — Thopter",
        "Flying",
        Some(("0", "2")),
    );

    let mut game = start_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                insight,
            ),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                crypt,
            ),
            seed(3, ALICE, ObjectDestination::Graveyard, bear),
            seed(4, ALICE, ObjectDestination::Graveyard, ornithopter),
        ],
        &[],
        Step::PrecombatMain,
    );

    assert_life(&game, ALICE, 20, "Alice starts at 20 life");

    // Exile both creature/artifact cards from Alice's graveyard simultaneously via Tormod's Crypt.
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateAbility {
            source: object(&game, 2).id(),
            ability: crypt_ab,
            target: TargetRef::Player(ALICE),
            payment: None,
        },
    )
    .into_state();
    // Pass to resolve Tormod's Crypt; Dredger's Insight must put ONLY ONE trigger on the stack.
    game = pass(&game);
    game = pass(&game);
    game = resolve_pending_non_interactive(game);
    assert_eq!(
        game.execution().window().entries().len(),
        1,
        "exiling 2 artifact/creature cards simultaneously must stack exactly 1 Dredger's Insight trigger"
    );
    game = resolve_all(game);
    assert_life(
        &game,
        ALICE,
        21,
        "Dredger's Insight must gain 1 life (not 2) when 2 cards leave graveyard simultaneously",
    );
}

#[test]
fn teval_balanced_scale_one_or_more_leaves_graveyard_triggers_once_per_batch() {
    let teval = compile_single(
        "Teval, the Balanced Scale",
        Some("{1}{B}{G}{U}"),
        "Legendary Creature — Spirit Dragon",
        "Flying\nWhenever Teval attacks, mill three cards. Then you may return a land card from your graveyard to the battlefield tapped.\nWhenever one or more cards leave your graveyard, create a 2/2 black Zombie Druid creature token.",
        Some(("4", "4")),
    );
    let lg_trig = teval
        .triggered
        .iter()
        .find(|t| matches!(&*t.condition.event, TriggerEvent::LeavesGraveyard { .. }))
        .expect("Teval must have a LeavesGraveyard trigger");
    assert_eq!(
        lg_trig.grouping,
        TriggerGrouping::OneOrMoreByPlayer,
        "Teval LeavesGraveyard trigger must use OneOrMoreByPlayer"
    );

    let crypt = compile_single(
        "Tormod's Crypt",
        Some("{0}"),
        "Artifact",
        "{T}, Sacrifice Tormod's Crypt: Exile target player's graveyard.",
        None,
    );
    let crypt_ab = crypt.activated[0].id;
    let forest = compile_single("Forest", None, "Basic Land — Forest", "{T}: Add {G}.", None);

    let mut game = start_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                teval,
            ),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                crypt,
            ),
            seed(3, ALICE, ObjectDestination::Graveyard, forest.clone()),
            seed(4, ALICE, ObjectDestination::Graveyard, forest),
        ],
        &[],
        Step::PrecombatMain,
    );

    // Exile both cards from Alice's graveyard simultaneously.
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateAbility {
            source: object(&game, 2).id(),
            ability: crypt_ab,
            target: TargetRef::Player(ALICE),
            payment: None,
        },
    )
    .into_state();
    game = pass(&game);
    game = pass(&game);
    game = resolve_pending_non_interactive(game);
    assert_eq!(
        game.execution().window().entries().len(),
        1,
        "exiling 2 cards simultaneously must stack exactly 1 Teval trigger"
    );
    game = resolve_all(game);

    let zombie_tokens = game
        .execution()
        .evaluated_characteristics()
        .expect("evaluated")
        .objects
        .values()
        .filter(|o| o.zone == ObjectZone::Battlefield && o.is_token)
        .count();
    assert_eq!(
        zombie_tokens, 1,
        "Teval must create 1 Zombie Druid token (not 2) for a simultaneous 2-card graveyard exile"
    );
}

// ============================================================================
// 3. prohibit_casting_ignores_same_name_as_linked_exile_flag
// ============================================================================

#[test]
fn ashioks_erasure_only_prohibits_spells_with_same_name_as_exiled_card() {
    let erasure = compile_single(
        "Ashiok's Erasure",
        Some("{2}{U}{U}"),
        "Enchantment",
        "Flash\nWhen Ashiok's Erasure enters, exile target spell.\nYour opponents can't cast spells with the same name as the exiled card.\nWhen Ashiok's Erasure leaves the battlefield, return the exiled card to its owner's hand.",
        None,
    );
    let shock = compile_single(
        "Shock",
        Some("{R}"),
        "Instant",
        "Shock deals 2 damage to any target.",
        None,
    );
    let disenchant = compile_single(
        "Disenchant",
        Some("{1}{W}"),
        "Instant",
        "Destroy target artifact or enchantment.",
        None,
    );

    let mut game = start_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, erasure),
            seed(2, ALICE, ObjectDestination::Hand, shock.clone()),
            seed(3, BOB, ObjectDestination::Hand, shock.clone()),
            seed(4, BOB, ObjectDestination::Hand, shock),
            seed(5, BOB, ObjectDestination::Hand, disenchant),
        ],
        &[
            (ALICE, ManaType::Blue, 4),
            (ALICE, ManaType::Red, 1),
            (BOB, ManaType::Red, 2),
            (BOB, ManaType::White, 2),
        ],
        Step::PrecombatMain,
    );

    // Alice passes priority so Bob can cast Shock (card 3).
    game = pass(&game);
    let shock_1_id = object(&game, 3).id();
    game = advance(
        &game,
        BOB,
        GameCommand::CastWithResources {
            spell: shock_1_id,
            target: Some(TargetRef::Player(ALICE)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    // Bob passes priority to Alice; Alice responds by flashing in Ashiok's Erasure.
    game = pass(&game);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 4)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    // Resolve Ashiok's Erasure -> ETB trigger targets Bob's Shock on the stack.
    game = pass(&game);
    game = pass(&game);
    let shock_entry = game.execution().window().entries()[0].id();
    if let Some(pending) = game.pending_decision() {
        assert!(
            matches!(pending.frame(), RuleFrame::TriggerTarget(_)),
            "expected ETB target prompt for Ashiok's Erasure, got {:?}",
            pending.frame()
        );
        game = reply(
            &game,
            DecisionReply::TriggerTarget(TargetRef::Stack(shock_entry)),
        );
    }
    game = resolve_all(game);
    assert_eq!(
        object(&game, 3).zone(),
        ObjectZone::Exile,
        "Bob's first Shock must be exiled by Ashiok's Erasure"
    );

    // Alice passes priority to Bob.
    game = pass(&game);

    // 1. Bob tries to cast another Shock (card 4) -> MUST be prohibited!
    let err = try_advance(
        &game,
        BOB,
        GameCommand::CastWithResources {
            spell: object(&game, 4).id(),
            target: Some(TargetRef::Player(ALICE)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    );
    assert!(
        err.is_err(),
        "Bob must NOT be allowed to cast Shock while Shock is exiled with Ashiok's Erasure"
    );

    // 2. Bob casts Disenchant (card 5, different name) targeting Ashiok's Erasure -> MUST succeed!
    let erasure_id = object(&game, 1).id();
    game = advance(
        &game,
        BOB,
        GameCommand::CastWithResources {
            spell: object(&game, 5).id(),
            target: Some(TargetRef::Object(erasure_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();

    // 3. Before Disenchant resolves, Alice (controller of Ashiok's Erasure) casts Shock (card 2) -> MUST succeed!
    game = pass(&game);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 2).id(),
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_all(game);
    assert_life(&game, BOB, 18, "Alice's Shock must deal 2 damage to Bob");
    assert_eq!(
        object(&game, 1).zone(),
        ObjectZone::Graveyard(ALICE),
        "Disenchant must have destroyed Ashiok's Erasure"
    );
}

#[test]
fn circu_dimir_lobotomist_only_prohibits_spells_with_same_name_as_exiled_cards() {
    let circu = compile_single(
        "Circu, Dimir Lobotomist",
        Some("{2}{U}{B}"),
        "Legendary Creature — Human Wizard",
        "Whenever you cast a blue spell, exile the top card of target player's library.\nWhenever you cast a black spell, exile the top card of target player's library.\nYour opponents can't cast spells with the same name as a card exiled with Circu.",
        Some(("2", "3")),
    );
    let opt = compile_single(
        "Reach Through Mists",
        Some("{U}"),
        "Instant — Arcane",
        "Draw a card.",
        None,
    );
    let shock = compile_single(
        "Shock",
        Some("{R}"),
        "Instant",
        "Shock deals 2 damage to any target.",
        None,
    );
    let murder = compile_single(
        "Murder",
        Some("{1}{B}{B}"),
        "Instant",
        "Destroy target creature.",
        None,
    );
    let island = compile_single("Island", None, "Basic Land — Island", "{T}: Add {U}.", None);

    let mut game = start_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                circu,
            ),
            seed(2, ALICE, ObjectDestination::Hand, opt),
            seed(3, ALICE, ObjectDestination::LibraryTop, island),
            seed(4, BOB, ObjectDestination::LibraryTop, shock.clone()),
            seed(5, BOB, ObjectDestination::Hand, shock),
            seed(6, BOB, ObjectDestination::Hand, murder),
        ],
        &[
            (ALICE, ManaType::Blue, 1),
            (BOB, ManaType::Red, 1),
            (BOB, ManaType::Black, 3),
        ],
        Step::PrecombatMain,
    );

    // Alice casts Reach Through Mists (blue spell) -> Circu triggers targeting Bob.
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 2).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    if let Some(pending) = game.pending_decision() {
        assert!(
            matches!(pending.frame(), RuleFrame::TriggerTarget(_)),
            "expected Circu trigger target prompt, got {:?}",
            pending.frame()
        );
        game = reply(&game, DecisionReply::TriggerTarget(TargetRef::Player(BOB)));
    }
    game = resolve_all(game);
    assert_eq!(
        object(&game, 4).zone(),
        ObjectZone::Exile,
        "Circu must have exiled Shock from top of Bob's library"
    );

    // Alice passes priority to Bob.
    game = pass(&game);

    // 1. Bob tries to cast Shock (card 5, same name as exiled card) -> MUST be prohibited!
    let err = try_advance(
        &game,
        BOB,
        GameCommand::CastWithResources {
            spell: object(&game, 5).id(),
            target: Some(TargetRef::Player(ALICE)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    );
    assert!(
        err.is_err(),
        "Bob must NOT be allowed to cast Shock while Shock is exiled with Circu"
    );

    // 2. Bob casts Murder (card 6, different name) targeting Circu -> MUST succeed!
    let circu_id = object(&game, 1).id();
    game = advance(
        &game,
        BOB,
        GameCommand::CastWithResources {
            spell: object(&game, 6).id(),
            target: Some(TargetRef::Object(circu_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 3)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_all(game);
    assert_eq!(
        object(&game, 1).zone(),
        ObjectZone::Graveyard(ALICE),
        "Bob's Murder must resolve and destroy Circu"
    );
}
