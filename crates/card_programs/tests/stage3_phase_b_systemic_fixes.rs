//! Live `GameState` regression tests for Phase B systemic CR fixes discovered in Stage 3
//! Phase A (`tier1_simple` / `tier2_medium` / `silent-demotion`) and Waves 6-7.
//!
//! Every test compiles real Oracle text through `v2 -> v2_lowering -> Program::validate`
//! and executes live `spellwake_engine::GameState` gameplay assertions.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::compile_v2_with_reason;
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_contracts::names::NameRules;
use spellwake_engine::{
    activated::ActivationOrigin,
    combat::{AttackDeclaration, BlockDeclaration, CombatRules},
    effects::{DecisionReply, OptionalEffectChoice, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, NativeCandidate},
    land::EntryChoice,
    mana::{
        CastingPayment, FloatingMana, ManaAbilityRef, ManaCost, ManaPayment, ManaSpend, ManaType,
    },
    object_identity::{CardId, GameObject, ObjectDestination, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{CardType, Program},
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);
const CHARLIE: SeatId = SeatId(2);

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members = vec![
        "Angel", "Bear", "Bird", "Dinosaur", "Elf", "Goblin", "Halfling", "Human", "Merfolk",
        "Peasant", "Rogue", "Soldier", "Troll", "Vampire", "Warrior", "Wizard", "Wurm",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect::<Vec<_>>();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("stage3-phase-b-fixes".into(), [11u8; 32], members)
            .expect("vocab"),
    )
}

fn compile_card(
    vocab: &CreatureTypeVocabulary,
    name: &str,
    type_line: &str,
    mana_cost: Option<&str>,
    pt: Option<(&str, &str)>,
    loyalty: Option<&str>,
    oracle_text: &str,
) -> Program {
    let mut card = InventoryCard {
        scryfall_id: "00000000-0000-0000-0000-000000000000".to_string(),
        oracle_id: Some("00000000-0000-0000-0000-000000000002".to_string()),
        name: name.to_string(),
        layout: "normal".to_string(),
        faces: vec![CatalogFace {
            name: name.to_string(),
            type_line: Some(type_line.to_string()),
            oracle_text: Some(oracle_text.to_string()),
            mana_cost: mana_cost.map(str::to_string),
            power: pt.map(|(p, _)| p.to_string()),
            toughness: pt.map(|(_, t)| t.to_string()),
            color_indicator: None,
        }],
        legalities: BTreeMap::new(),
        eligible_formats: Vec::new(),
        required_by_base_formats: true,
        program_evidence: "stage3-phase-b-fixes",
    };
    let _ = &mut card;
    let mut program = compile_v2_with_reason(&card, vocab)
        .unwrap_or_else(|e| panic!("failed to compile {name}: {e:?}"));
    if let Some(l) = loyalty {
        program.printed_loyalty = Some(l.parse::<i64>().expect("loyalty").into());
    }
    program
        .validate(vocab)
        .unwrap_or_else(|e| panic!("failed to validate {name}: {e:?}"));
    program
}

fn start_game_with_seats(
    vocab: Arc<CreatureTypeVocabulary>,
    seats: Vec<SeatId>,
    mut cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
) -> GameState {
    for (idx, &seat) in seats.iter().enumerate() {
        let base = 1000u64 * (idx as u64 + 1);
        for i in 0..6u64 {
            cards.push(SeedCard {
                card: CardId(base + i),
                owner: seat,
                destination: ObjectDestination::LibraryBottom,
                program: Program::artifact(None, vec![]),
            });
        }
    }
    let battlefield_order = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "stage3-phase-b-fixes".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "stage3-phase-b-fixes-v1".into(),
        "stage3-phase-b-fixes".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let seed = GameSeed::with_uniform_life(
        seats,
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

fn start_game(
    vocab: Arc<CreatureTypeVocabulary>,
    cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
) -> GameState {
    start_game_with_seats(vocab, vec![ALICE, BOB], cards, mana)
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
    let count = game.execution().window().participants().len();
    let mut g = game.clone();
    for _ in 0..count {
        g = pass(&g);
    }
    g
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

fn advance_to_step(mut game: GameState, target_step: Step) -> GameState {
    for _ in 0..80 {
        let pos = game.turn().expect("scheduled turn").position();
        if pos.step == target_step {
            return game;
        }
        if let Some(pending) = game.pending_decision() {
            let dbg = format!("{pending:?}");
            if dbg.contains("Attackers") {
                game = reply(&game, DecisionReply::DeclareAttackers(Vec::new()));
                continue;
            }
            if dbg.contains("Blockers") {
                game = reply(&game, DecisionReply::DeclareBlockers(Vec::new()));
                continue;
            }
            panic!("unexpected pending decision while advancing to {target_step:?}: {dbg}");
        }
        game = pass(&game);
    }
    panic!("did not reach step {target_step:?}");
}

fn advance_to_turn_and_step(mut game: GameState, target_turn: u64, target_step: Step) -> GameState {
    for _ in 0..200 {
        let pos = game.turn().expect("scheduled turn").position();
        if pos.number == target_turn && pos.step == target_step {
            return game;
        }
        if let Some(pending) = game.pending_decision() {
            let dbg = format!("{pending:?}");
            if dbg.contains("Attackers") {
                game = reply(&game, DecisionReply::DeclareAttackers(Vec::new()));
                continue;
            }
            if dbg.contains("Blockers") {
                game = reply(&game, DecisionReply::DeclareBlockers(Vec::new()));
                continue;
            }
            panic!(
                "unexpected pending decision while advancing to turn {target_turn} {target_step:?}: {dbg}"
            );
        }
        game = pass(&game);
    }
    panic!("did not reach turn {target_turn} step {target_step:?}");
}

#[test]
fn terror_bypasses_active_regeneration_shield() {
    let vocab = test_vocab();
    let terror = compile_card(
        &vocab,
        "Terror",
        "Instant",
        Some("{1}{B}"),
        None,
        None,
        "Destroy target nonartifact, nonblack creature. It can't be regenerated.",
    );
    let troll = compile_card(
        &vocab,
        "Cudgel Troll",
        "Creature — Troll",
        Some("{2}{G}{G}"),
        Some(("4", "3")),
        None,
        "{G}: Regenerate this creature.",
    );
    let game = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: terror,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: troll,
            },
        ],
        &[(ALICE, ManaType::Black, 2), (BOB, ManaType::Green, 1)],
    );
    let terror_id = object(&game, 1).id();
    let troll_id = object(&game, 2).id();
    let regen_ab = game
        .execution()
        .copiable_program(troll_id)
        .unwrap()
        .activated[0]
        .id;

    // Give Bob priority to activate Regenerate shield on Cudgel Troll.
    let mut game = pass(&game);
    game = advance(
        &game,
        BOB,
        GameCommand::ActivateUntargetedAbility {
            source: troll_id,
            ability: regen_ab,
            payment: pay_mana(&[(ManaType::Green, 1)]),
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(object(&game, 2).zone(), ObjectZone::Battlefield);

    // Cast Terror targeting Cudgel Troll: regeneration shield must NOT save it.
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: terror_id,
            target: Some(TargetRef::Object(troll_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 2).zone(),
        ObjectZone::Graveyard(BOB),
        "Terror ('It can't be regenerated') must destroy a creature with an active regeneration shield"
    );
}

#[test]
fn provoke_decline_does_not_force_block_and_targets_defending_player_only() {
    let vocab = test_vocab();
    let grappler = compile_card(
        &vocab,
        "Goblin Grappler",
        "Creature — Goblin",
        Some("{R}"),
        Some(("1", "1")),
        None,
        "Provoke",
    );
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        None,
        "",
    );
    let game = start_game_with_seats(
        vocab,
        vec![ALICE, BOB, CHARLIE],
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: grappler,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: CHARLIE,
                destination: ObjectDestination::Battlefield {
                    controller: CHARLIE,
                },
                program: bear,
            },
        ],
        &[],
    );
    // Advance to Turn 4 (Alice's second turn in 3-player) so Goblin Grappler is not summoning sick.
    let mut game = advance_to_turn_and_step(game, 4, Step::DeclareAttackers);
    let grappler_id = object(&game, 1).id();
    let bob_bear_id = object(&game, 2).id();
    let charlie_bear_id = object(&game, 3).id();
    game = reply(
        &game,
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker: grappler_id,
            defender: BOB,
            defending_planeswalker: None,
        }]),
    );

    // Provoke must reject Charlie's creature (not defending player Bob).
    let pending = game.pending_decision().expect("provoke target choice");
    assert!(
        game.advance(GameInput {
            basis: game.basis().clone(),
            actor: ALICE,
            command: GameCommand::Reply {
                decision: pending.id(),
                choice: DecisionReply::TriggerTarget(TargetRef::Object(charlie_bear_id)),
            },
        })
        .is_err(),
        "Provoke must not allow targeting non-defending opponent Charlie's creature"
    );

    // Choose Bob's creature, then decline the optional untap + must-block sequence.
    game = reply(
        &game,
        DecisionReply::TriggerTarget(TargetRef::Object(bob_bear_id)),
    );
    game = resolve_top(&game);
    game = reply(
        &game,
        DecisionReply::OptionalEffect(OptionalEffectChoice::Decline),
    );

    // Advance to Declare Blockers: Bob must be allowed to declare 0 blockers!
    game = advance_to_step(game, Step::DeclareBlockers);
    game = reply(
        &game,
        DecisionReply::DeclareBlockers(Vec::<BlockDeclaration>::new()),
    );
    assert_eq!(object(&game, 2).zone(), ObjectZone::Battlefield);
}

#[test]
fn enlist_excludes_summoning_sick_creatures_without_haste() {
    let vocab = test_vocab();
    let crusher = compile_card(
        &vocab,
        "Barkweave Crusher",
        "Creature — Wurm",
        Some("{2}{G}"),
        Some(("2", "5")),
        None,
        "Haste\nEnlist",
    );
    let fresh_bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        None,
        "",
    );
    let game = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: crusher,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: fresh_bear,
            },
        ],
        &[(ALICE, ManaType::Green, 2)],
    );
    let crusher_id = object(&game, 1).id();
    let bear_id = object(&game, 2).id();

    // Cast Bear on Turn 1 so it has summoning sickness (not controlled continuously since turn start).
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
    game = resolve_top(&game);

    game = advance_to_step(game, Step::DeclareAttackers);
    game = reply(
        &game,
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker: crusher_id,
            defender: BOB,
            defending_planeswalker: None,
        }]),
    );
    if !game.execution().window().entries().is_empty() {
        game = resolve_top(&game);
    }
    assert!(
        game.pending_decision().is_none(),
        "Enlist must not offer a summoning-sick creature without Haste"
    );
}

#[test]
fn true_name_nemesis_gains_protection_from_chosen_player() {
    let vocab = test_vocab();
    let tnn = compile_card(
        &vocab,
        "True-Name Nemesis",
        "Creature — Merfolk Rogue",
        Some("{1}{U}{U}"),
        Some(("3", "1")),
        None,
        "As this creature enters, choose a player.\nThis creature has protection from the chosen player.",
    );
    let bolt = compile_card(
        &vocab,
        "Lightning Bolt",
        "Instant",
        Some("{R}"),
        None,
        None,
        "Lightning Bolt deals 3 damage to any target.",
    );
    let game = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: tnn,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: bolt,
            },
        ],
        &[(ALICE, ManaType::Blue, 3), (BOB, ManaType::Red, 1)],
    );
    let tnn_id = object(&game, 1).id();
    let bolt_id = object(&game, 2).id();

    let mut game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: tnn_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 3)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    // Choose Bob as the protected player on entry.
    if game.pending_decision().is_some() {
        game = reply(
            &game,
            DecisionReply::EntryChoice(EntryChoice::Opponent(BOB)),
        );
    }
    let tnn_bf = object(&game, 1).id();
    assert_eq!(object(&game, 1).zone(), ObjectZone::Battlefield);

    // Pass priority to Bob: Bob must NOT be allowed to target True-Name Nemesis with Bolt.
    game = pass(&game);
    assert!(
        game.advance(GameInput {
            basis: game.basis().clone(),
            actor: BOB,
            command: GameCommand::CastWithResources {
                spell: bolt_id,
                target: Some(TargetRef::Object(tnn_bf)),
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::Red, 1)]),
                    ..Default::default()
                },
            },
        })
        .is_err(),
        "Chosen player Bob must not be able to target True-Name Nemesis"
    );
}

#[test]
fn doubling_season_doubles_planeswalker_entry_loyalty() {
    let vocab = test_vocab();
    let ds = compile_card(
        &vocab,
        "Doubling Season",
        "Enchantment",
        Some("{4}{G}"),
        None,
        None,
        "If an effect would create one or more tokens under your control, it creates twice that many of those tokens instead.\nIf an effect would put one or more counters on a permanent you control, it puts twice that many of those counters on that permanent instead.",
    );
    let mut pw = Program::artifact(Some(ManaCost::specific(ManaType::Blue, 3.into())), vec![]);
    pw.card_types = BTreeSet::from([CardType::Planeswalker]);
    pw.printed_loyalty = Some(3.into());
    pw.validate(&vocab).expect("planeswalker validates");
    let game = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: ds,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: pw,
            },
        ],
        &[(ALICE, ManaType::Blue, 3)],
    );
    let pw_id = object(&game, 2).id();
    let mut game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: pw_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 3)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    let pw_bf = object(&game, 2).id();
    assert_eq!(
        game.execution()
            .counters_of_kind(pw_bf, spellwake_engine::effects::CounterKind::Loyalty),
        6.into(),
        "Planeswalker with printed loyalty 3 must enter with 6 loyalty under Doubling Season (CR 306.5b)"
    );
}

#[test]
fn sadistic_skymarcher_pay_extra_mana_branch_succeeds() {
    let vocab = test_vocab();
    let skymarcher = compile_card(
        &vocab,
        "Sadistic Skymarcher",
        "Creature — Vampire Soldier",
        Some("{2}{B}"),
        Some(("2", "2")),
        None,
        "As an additional cost to cast this spell, reveal a Vampire card from your hand or pay {1}.\nFlying, lifelink",
    );
    let game = start_game(
        vocab,
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: skymarcher,
        }],
        &[(ALICE, ManaType::Black, 4)],
    );
    let card_id = object(&game, 1).id();
    let mut game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: card_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 3)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 1).zone(),
        ObjectZone::Battlefield,
        "Sadistic Skymarcher must be castable via the 'or pay {{1}}' branch without a Vampire in hand"
    );
    assert_eq!(
        game.execution().mana(ALICE, ManaType::Black),
        0.into(),
        "Casting Sadistic Skymarcher via 'or pay {{1}}' must spend all 4 mana (base 3 + extra 1)"
    );
    // Insufficient mana (only 3 Black, no Vampire in hand) must fail cleanly.
    let low_mana_game = start_game(
        test_vocab(),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: compile_card(
                &test_vocab(),
                "Sadistic Skymarcher",
                "Creature — Vampire Soldier",
                Some("{2}{B}"),
                Some(("2", "2")),
                None,
                "As an additional cost to cast this spell, reveal a Vampire card from your hand or pay {1}.\nFlying, lifelink",
            ),
        }],
        &[(ALICE, ManaType::Black, 3)],
    );
    let low_id = object(&low_mana_game, 1).id();
    assert!(
        low_mana_game
            .advance(GameInput {
                basis: low_mana_game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: low_id,
                    target: None,
                    payment: CastingPayment {
                        mana: pay_mana(&[(ManaType::Black, 3)]),
                        ..Default::default()
                    },
                },
            })
            .is_err(),
        "Casting Sadistic Skymarcher with only 3 mana and no Vampire must fail"
    );
}

#[test]
fn league_guildmage_copies_mv_x_spell_on_stack() {
    let vocab = test_vocab();
    let guildmage = compile_card(
        &vocab,
        "League Guildmage",
        "Creature — Human Wizard",
        Some("{U}{R}"),
        Some(("2", "2")),
        None,
        "Haste\n{3}{U}, {T}: Draw a card.\n{X}{R}, {T}: Copy target instant or sorcery spell you control with mana value X. You may choose new targets for the copy.",
    );
    let bolt = compile_card(
        &vocab,
        "Lightning Bolt",
        "Instant",
        Some("{R}"),
        None,
        None,
        "Lightning Bolt deals 3 damage to any target.",
    );
    let game = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: guildmage,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bolt,
            },
        ],
        &[(ALICE, ManaType::Red, 3)],
    );
    let gm_id = object(&game, 1).id();
    let bolt_id = object(&game, 2).id();
    let copy_ab = game.execution().copiable_program(gm_id).unwrap().activated[1].id;

    let mut game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: bolt_id,
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let bolt_stack_id = game.execution().window().entries()[0].id();

    // Wrong X (X = 2 targeting MV-1 Lightning Bolt) must be rejected.
    assert!(
        game.advance(GameInput {
            basis: game.basis().clone(),
            actor: ALICE,
            command: GameCommand::ActivateWithRestrictedMana {
                source: gm_id,
                ability: copy_ab,
                granting_effect: None,
                origin: ActivationOrigin::Targeted(TargetRef::Stack(bolt_stack_id)),
                chosen_x: Some(2.into()),
                payment: pay_mana(&[(ManaType::Red, 3)]),
                restricted_mana: Vec::new(),
            },
        })
        .is_err(),
        "League Guildmage with X=2 must reject targeting MV-1 Lightning Bolt"
    );

    // Activate {X}{R}, {T} with X = 1 targeting MV-1 Lightning Bolt on stack.
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateWithRestrictedMana {
            source: gm_id,
            ability: copy_ab,
            granting_effect: None,
            origin: ActivationOrigin::Targeted(TargetRef::Stack(bolt_stack_id)),
            chosen_x: Some(1.into()),
            payment: pay_mana(&[(ManaType::Red, 2)]),
            restricted_mana: Vec::new(),
        },
    )
    .into_state();
    assert_eq!(game.execution().window().entries().len(), 2);
}

#[test]
fn samwise_graveyard_target_enforces_died_this_turn() {
    let vocab = test_vocab();
    let samwise = compile_card(
        &vocab,
        "Samwise the Stouthearted",
        "Legendary Creature — Halfling Peasant",
        Some("{1}{W}"),
        Some(("2", "1")),
        None,
        "Flash\nWhen Samwise the Stouthearted enters, choose up to one target permanent card in your graveyard that was put there from the battlefield this turn. Return it to your hand. Then the Ring tempts you.",
    );
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        None,
        "",
    );
    let bolt = compile_card(
        &vocab,
        "Lightning Bolt",
        "Instant",
        Some("{R}"),
        None,
        None,
        "Lightning Bolt deals 3 damage to any target.",
    );
    let game = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: samwise,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bolt,
            },
        ],
        &[(ALICE, ManaType::White, 2), (ALICE, ManaType::Red, 1)],
    );
    let sam_id = object(&game, 1).id();
    let old_gy_bear_id = object(&game, 2).id();
    let bf_bear_id = object(&game, 3).id();
    let bolt_id = object(&game, 4).id();

    // Kill CardId(3) from the battlefield so it legitimately died this turn.
    let mut game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: bolt_id,
            target: Some(TargetRef::Object(bf_bear_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    let died_gy_bear_id = object(&game, 3).id();
    assert_eq!(object(&game, 3).zone(), ObjectZone::Graveyard(ALICE));

    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: sam_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);

    // Trigger target prompt MUST appear; old seeded graveyard card must be rejected while died-this-turn card is accepted and returned to hand.
    let pending = game
        .pending_decision()
        .expect("Samwise must prompt for a graveyard target when a permanent died this turn");
    assert!(
        game.advance(GameInput {
            basis: game.basis().clone(),
            actor: ALICE,
            command: GameCommand::Reply {
                decision: pending.id(),
                choice: DecisionReply::TriggerPermanentTargets(vec![TargetRef::Object(
                    old_gy_bear_id
                )]),
            },
        })
        .is_err(),
        "Samwise must reject a graveyard card that was not put there from the battlefield this turn"
    );
    game = reply(
        &game,
        DecisionReply::TriggerPermanentTargets(vec![TargetRef::Object(died_gy_bear_id)]),
    );
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 3).zone(),
        ObjectZone::Hand(ALICE),
        "Samwise must return the permanent that died this turn to Alice's hand"
    );
}

#[test]
fn heron_of_hope_modifies_lifelink_life_gain() {
    let vocab = test_vocab();
    let heron = compile_card(
        &vocab,
        "Heron of Hope",
        "Creature — Bird",
        Some("{3}{W}"),
        Some(("2", "3")),
        None,
        "Flying\nIf you would gain life, you gain that much life plus 1 instead.\n{1}{W}: This creature gains lifelink until end of turn.",
    );
    let healer = compile_card(
        &vocab,
        "Healer's Hawk",
        "Creature — Bird",
        Some("{W}"),
        Some(("1", "1")),
        None,
        "Flying, lifelink",
    );
    let game = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: heron,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: healer,
            },
        ],
        &[],
    );
    let mut game = advance_to_turn_and_step(game, 3, Step::DeclareAttackers);
    let hawk_id = object(&game, 2).id();
    game = reply(
        &game,
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker: hawk_id,
            defender: BOB,
            defending_planeswalker: None,
        }]),
    );
    game = advance_to_step(game, Step::DeclareBlockers);
    if game.pending_decision().is_some() {
        game = reply(&game, DecisionReply::DeclareBlockers(Vec::new()));
    }
    game = advance_to_step(game, Step::PostcombatMain);
    assert_eq!(
        game.execution().life_total(ALICE),
        Some(&22.into()),
        "1-damage lifelink with Heron of Hope must gain 1 + 1 = 2 life (20 -> 22)"
    );
}

#[test]
fn botanical_brawler_tracks_first_counter_placement_this_turn() {
    let vocab = test_vocab();
    let brawler = compile_card(
        &vocab,
        "Botanical Brawler",
        "Creature — Elf Warrior",
        Some("{G}{W}"),
        Some(("2", "2")),
        None,
        "Trample\nWhenever one or more +1/+1 counters are put on another permanent you control, if it's the first time +1/+1 counters have been put on that permanent this turn, put a +1/+1 counter on this creature.",
    );
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        None,
        "",
    );
    let pump = compile_card(
        &vocab,
        "Counter Spell Test",
        "Instant",
        Some("{G}"),
        None,
        None,
        "Put a +1/+1 counter on target creature you control.",
    );
    let game = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: brawler,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: pump.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: pump,
            },
        ],
        &[(ALICE, ManaType::Green, 2)],
    );
    let brawler_id = object(&game, 1).id();
    let bear_id = object(&game, 2).id();
    let pump1_id = object(&game, 3).id();
    let pump2_id = object(&game, 4).id();

    // First counter on Bear triggers Botanical Brawler.
    let mut game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: pump1_id,
            target: Some(TargetRef::Object(bear_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    while !game.execution().window().entries().is_empty() {
        game = resolve_top(&game);
    }
    assert_eq!(
        game.execution()
            .counters_of_kind(brawler_id, spellwake_engine::effects::CounterKind::PlusOne),
        1.into(),
        "First +1/+1 counter on Bear this turn must trigger Botanical Brawler"
    );

    // Second counter on Bear the same turn must NOT trigger Botanical Brawler again.
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: pump2_id,
            target: Some(TargetRef::Object(bear_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    while !game.execution().window().entries().is_empty() {
        game = resolve_top(&game);
    }
    assert_eq!(
        game.execution()
            .counters_of_kind(brawler_id, spellwake_engine::effects::CounterKind::PlusOne),
        1.into(),
        "Second +1/+1 counter on Bear the same turn must not trigger Botanical Brawler again"
    );
}

#[test]
fn terror_respects_non_regeneration_shield_counter_replacement() {
    let vocab = test_vocab();
    let terror = compile_card(
        &vocab,
        "Terror",
        "Instant",
        Some("{1}{B}"),
        None,
        None,
        "Destroy target nonartifact, nonblack creature. It can't be regenerated.",
    );
    let boon = compile_card(
        &vocab,
        "Shield Test",
        "Instant",
        Some("{W}"),
        None,
        None,
        "Put a shield counter on target creature.",
    );
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        None,
        "",
    );
    let game = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: terror,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear,
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: boon,
            },
        ],
        &[(ALICE, ManaType::Black, 2), (BOB, ManaType::White, 1)],
    );
    let terror_id = object(&game, 1).id();
    let bear_id = object(&game, 2).id();
    let boon_id = object(&game, 3).id();

    let mut game = pass(&game);
    game = advance(
        &game,
        BOB,
        GameCommand::CastWithResources {
            spell: boon_id,
            target: Some(TargetRef::Object(bear_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);

    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: terror_id,
            target: Some(TargetRef::Object(bear_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 2).zone(),
        ObjectZone::Battlefield,
        "A shield counter is not regeneration, so Terror must still consume the shield counter and leave the creature alive"
    );
}

#[test]
fn enlist_allows_controlled_since_turn_start_and_rejects_stolen_creature() {
    let vocab = test_vocab();
    let crusher = compile_card(
        &vocab,
        "Barkweave Crusher",
        "Creature — Wurm",
        Some("{2}{G}"),
        Some(("2", "5")),
        None,
        "Haste\nEnlist",
    );
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        None,
        "",
    );
    let steal = compile_card(
        &vocab,
        "Control Magic",
        "Enchantment — Aura",
        Some("{2}{U}{U}"),
        None,
        None,
        "Enchant creature\nYou control enchanted creature.",
    );

    // Part 1: positive case (creature controlled continuously since turn start is offered to Enlist).
    let pos_game = start_game(
        vocab.clone(),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: crusher.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear.clone(),
            },
        ],
        &[],
    );
    let mut pos_game = advance_to_turn_and_step(pos_game, 3, Step::DeclareAttackers);
    let pos_crusher_id = object(&pos_game, 1).id();
    pos_game = reply(
        &pos_game,
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker: pos_crusher_id,
            defender: BOB,
            defending_planeswalker: None,
        }]),
    );
    if !pos_game.execution().window().entries().is_empty() {
        pos_game = resolve_top(&pos_game);
    }
    assert!(
        pos_game.pending_decision().is_some(),
        "Enlist must offer a creature controlled continuously since turn start"
    );

    // Part 2: negative case (creature controlled by Bob since before Turn 3, then stolen by Alice on Turn 3 via Control Magic).
    let blue_rock = compile_card(
        &vocab,
        "Blue Mana Source",
        "Artifact",
        Some("{0}"),
        None,
        None,
        "{T}: Add {U}{U}{U}{U}.",
    );
    let neg_game = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: crusher,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: steal,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: blue_rock,
            },
        ],
        &[],
    );
    let mut neg_game = advance_to_turn_and_step(neg_game, 3, Step::PrecombatMain);
    let neg_crusher_id = object(&neg_game, 1).id();
    let bob_bear_id = object(&neg_game, 2).id();
    let steal_id = object(&neg_game, 3).id();
    let rock_id = object(&neg_game, 4).id();
    assert_eq!(
        object(&neg_game, 2).has_continuous_control_since_turn_start(),
        Some(true),
        "Bob's Bear must have continuous control since Turn 3 start before Alice steals it"
    );
    let rock_mana_id = neg_game.execution().copiable_program(rock_id).unwrap().mana[0].id;
    neg_game = advance(
        &neg_game,
        ALICE,
        GameCommand::ActivateMana {
            source: rock_id,
            ability: ManaAbilityRef::Printed(rock_mana_id),
        },
    )
    .into_state();
    neg_game = advance(
        &neg_game,
        ALICE,
        GameCommand::CastWithResources {
            spell: steal_id,
            target: Some(TargetRef::Object(bob_bear_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 4)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    neg_game = resolve_top(&neg_game);

    neg_game = advance_to_step(neg_game, Step::DeclareAttackers);
    neg_game = reply(
        &neg_game,
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker: neg_crusher_id,
            defender: BOB,
            defending_planeswalker: None,
        }]),
    );
    if !neg_game.execution().window().entries().is_empty() {
        neg_game = resolve_top(&neg_game);
    }
    assert!(
        neg_game.pending_decision().is_none(),
        "Enlist must reject a creature stolen from an opponent this turn without Haste (CR 702.154a)"
    );
}

#[test]
fn rain_of_gore_does_not_invert_combat_lifelink_while_heron_of_hope_modifies_it() {
    let vocab = test_vocab();
    let heron = compile_card(
        &vocab,
        "Heron of Hope",
        "Creature — Bird",
        Some("{3}{W}"),
        Some(("2", "3")),
        None,
        "Flying\nIf you would gain life, you gain that much life plus 1 instead.\n{1}{W}: This creature gains lifelink until end of turn.",
    );
    let rain_of_gore = compile_card(
        &vocab,
        "Rain of Gore",
        "Enchantment",
        Some("{B}{R}"),
        None,
        None,
        "If a spell or ability would cause its controller to gain life, that player loses that much life instead.",
    );
    let healer = compile_card(
        &vocab,
        "Healer's Hawk",
        "Creature — Bird",
        Some("{W}"),
        Some(("1", "1")),
        None,
        "Flying, lifelink",
    );
    let game = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: heron,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: healer,
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: rain_of_gore,
            },
        ],
        &[],
    );
    let mut game = advance_to_turn_and_step(game, 3, Step::DeclareAttackers);
    let hawk_id = object(&game, 2).id();
    game = reply(
        &game,
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker: hawk_id,
            defender: BOB,
            defending_planeswalker: None,
        }]),
    );
    game = advance_to_step(game, Step::DeclareBlockers);
    if game.pending_decision().is_some() {
        game = reply(&game, DecisionReply::DeclareBlockers(Vec::new()));
    }
    game = advance_to_step(game, Step::PostcombatMain);
    assert_eq!(
        game.execution().life_total(ALICE),
        Some(&22.into()),
        "Combat lifelink is not a spell or ability (CR 120.3f), so Rain of Gore must not invert it while Heron of Hope still adds +1 (20 -> 22)"
    );
}

#[test]
fn rain_of_gore_respects_spell_controller_on_fight_lifelink() {
    let vocab = test_vocab();
    let rain_of_gore = compile_card(
        &vocab,
        "Rain of Gore",
        "Enchantment",
        Some("{B}{R}"),
        None,
        None,
        "If a spell or ability would cause its controller to gain life, that player loses that much life instead.",
    );
    let prey_upon = compile_card(
        &vocab,
        "Prey Upon",
        "Sorcery",
        Some("{G}"),
        None,
        None,
        "Target creature you control fights target creature you don't control.",
    );
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        None,
        "",
    );
    let hawk = compile_card(
        &vocab,
        "Healer's Hawk",
        "Creature — Bird",
        Some("{W}"),
        Some(("1", "1")),
        None,
        "Flying, lifelink",
    );

    // Case 1: Alice casts Prey Upon (Alice's Bear fights Bob's lifelink Hawk).
    // Bob did NOT control Prey Upon, so Rain of Gore must NOT invert Bob's lifelink gain (20 -> 21).
    let mut game1 = start_game(
        vocab.clone(),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: prey_upon.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: hawk.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: rain_of_gore.clone(),
            },
        ],
        &[(ALICE, ManaType::Green, 1)],
    );
    let prey1_id = object(&game1, 1).id();
    let bear1_id = object(&game1, 2).id();
    let hawk1_id = object(&game1, 3).id();
    game1 = advance(
        &game1,
        ALICE,
        GameCommand::CastWithResources {
            spell: prey1_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1)]),
                fixed_targets: vec![TargetRef::Object(bear1_id), TargetRef::Object(hawk1_id)],
                ..Default::default()
            },
        },
    )
    .into_state();
    game1 = resolve_top(&game1);
    assert_eq!(
        game1.execution().life_total(BOB),
        Some(&21.into()),
        "Opponent Bob's lifelink creature fighting during Alice's Prey Upon must gain life (20 -> 21) because Bob did not control the spell"
    );

    // Case 2: Alice casts Prey Upon (Alice's lifelink Hawk fights Bob's Bear).
    // Alice DOES control Prey Upon, so Rain of Gore MUST invert Alice's lifelink gain into life loss (20 -> 19).
    let mut game2 = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: prey_upon,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: hawk,
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear,
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: rain_of_gore,
            },
        ],
        &[(ALICE, ManaType::Green, 1)],
    );
    let prey2_id = object(&game2, 1).id();
    let hawk2_id = object(&game2, 2).id();
    let bear2_id = object(&game2, 3).id();
    game2 = advance(
        &game2,
        ALICE,
        GameCommand::CastWithResources {
            spell: prey2_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1)]),
                fixed_targets: vec![TargetRef::Object(hawk2_id), TargetRef::Object(bear2_id)],
                ..Default::default()
            },
        },
    )
    .into_state();
    game2 = resolve_top(&game2);
    assert_eq!(
        game2.execution().life_total(ALICE),
        Some(&19.into()),
        "Alice's lifelink creature fighting during Alice's own Prey Upon must be inverted to life loss (20 -> 19) by Rain of Gore"
    );
}
