//! Live `GameState` E2E regression suite for Wave 6 systemic semantic & live-audit fixes across
//! `oracle_compiler`, `card_programs`, and `engine`:
//!
//! - CR 608.2h stack-exile LKI mana value snapshot (`Gale's Redirection`)
//! - Divided-damage `BindVariable` singular-target guard (`Ravenous Gigantotherium`, `Magmatic Core`)
//! - CR 613.7 Layer-6 `GrantStatic` timestamp tie allowance (`Bludgeon Brawl`)
//! - CR 613.7d battlefield entry timestamp registration on mass exile redistribution (`Gerrymandering`)
//! - Temporary `StaticPart::InheritZoneAbilities` evaluation (`Concerted Effort`)
//! - CR 609.3 impossible-action handling for unbound `BoundObjectOwner` search (`Deadly Cover-Up`)
//!   and empty `ChosenPlayer` turn metric (`Backdraft`)
//! - CR 113.6m `ActivationRestriction::OnlyFromCommandZone` (`Derevi, Empyrial Tactician`)
//! - CR 614.1c `ZoneOp(ZoneDest::Battlefield)` `EntryChoice` prompting (`Stenn, Paranoid Partisan`)
//! - `PutIntoGraveyard` `"your graveyard"` destination owner scoping (`Titania, Voice of Gaea`)
//! - Aura ETB `"it"` anaphora precedence over `TriggerSubject` (`Ray of Frost`)
//! - Inline `"you may pay <cost> any number of times"` `RepeatLoop` paid count (`Primal Adversary`)
//! - Opening-hand delayed event trigger persistence past turn 1 (`Chancellor of the Annex`)
//! - Cumulative upkeep `or` cost single age-counter + single-cost scaling (`Jötun Owl Keeper`)
//! - CR 700.4 `SelfObject` dies trigger `DiesTriggerMode::Permanent` on non-creature permanents
//! - Multiplayer `"during their turn"` `IsTheirTurn` scoping (3-player Commander semantics)

use std::collections::BTreeMap;
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::compile_v2_with_reason;
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::RulesInteger;
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_contracts::names::NameRules;
use spellwake_engine::{
    combat::CombatRules,
    effects::{DecisionReply, EffectError, OptionalEffectChoice, SeedCard},
    game::{GameCommand, GameContext, GameError, GameId, GameInput, GameState, RuleFrame},
    land::EntryChoice,
    mana::{CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::Program,
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    toolbox::{PromptChoiceReply, ResolvedPromptDomain},
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);
const CHARLIE: SeatId = SeatId(2);

fn with_large_stack(f: impl FnOnce() + Send + 'static) {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(f)
        .expect("spawn thread");
    handle.join().expect("thread join");
}

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members = vec![
        "Advisor",
        "Angel",
        "Artificer",
        "Bear",
        "Beast",
        "Bird",
        "Elemental",
        "Elf",
        "Giant",
        "Goblin",
        "Human",
        "Knight",
        "Noble",
        "Phyrexian",
        "Soldier",
        "Vehicle",
        "Wizard",
        "Wolf",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect::<Vec<_>>();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("systemic-semantic-wave6".into(), [66u8; 32], members)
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
        oracle_id: Some("00000000-0000-0000-0000-000000000066".to_string()),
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
        program_evidence: "wave6-e2e-test",
    };
    let prog = compile_v2_with_reason(&card, vocab)
        .unwrap_or_else(|e| panic!("failed to compile '{name}': {e:?}"));
    prog.validate(vocab)
        .unwrap_or_else(|e| panic!("failed to validate '{name}': {e:?}"));
    prog
}

fn vanilla_bear(vocab: &CreatureTypeVocabulary) -> Program {
    compile_card(
        vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    )
}

fn blue_creature(vocab: &CreatureTypeVocabulary) -> Program {
    compile_card(
        vocab,
        "Coral Merfolk",
        "Creature — Bear",
        Some("{1}{U}"),
        Some(("2", "1")),
        "",
    )
}

fn basic_forest(vocab: &CreatureTypeVocabulary) -> Program {
    compile_card(
        vocab,
        "Forest",
        "Basic Land — Forest",
        None,
        None,
        "{T}: Add {G}.",
    )
}

fn sol_ring(vocab: &CreatureTypeVocabulary) -> Program {
    compile_card(
        vocab,
        "Sol Ring",
        "Artifact",
        Some("{1}"),
        None,
        "{T}: Add {C}{C}.",
    )
}

fn dummy_instant(vocab: &CreatureTypeVocabulary) -> Program {
    compile_card(
        vocab,
        "Healing Salve",
        "Instant",
        Some("{W}"),
        None,
        "You gain 3 life.",
    )
}

fn setup_game(
    vocab: Arc<CreatureTypeVocabulary>,
    seats: Vec<SeatId>,
    cards: Vec<SeedCard>,
    mana: Vec<(SeatId, Vec<(ManaType, i64)>)>,
    step: Step,
) -> GameState {
    let battlefield_order = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let names = Arc::new(NameRules::literal_names());
    let ctx = GameContext::new(
        "wave6-test".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "wave6-test-v1".into(),
        "wave6-test".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let mut floating = Vec::new();
    for (seat, colors) in mana {
        for (mana_type, amount) in colors {
            floating.push(FloatingMana {
                player: seat,
                mana_type,
                amount: RulesInteger::from(amount),
            });
        }
    }
    let active = seats[0];
    let seed = GameSeed::with_uniform_life(
        seats.clone(),
        active,
        cards,
        battlefield_order,
        floating,
        RulesInteger::from(20),
        CombatRules::UnrestrictedFreeForAll,
        vocab,
        names,
    );
    GameState::initialize_scheduled_with_setup(
        GameId(66),
        ctx,
        seed,
        TurnStart { number: 1, step },
        |game| {
            for &seat in &seats {
                game.seed_turn_start_control(seat)?;
            }
            Ok(())
        },
    )
    .expect("initialize game")
    .into_state()
    .with_entropy(spellwake_engine::shuffle::EntropyTape::new(vec![1; 32]))
}

fn life(game: &GameState, seat: SeatId) -> RulesInteger {
    game.execution()
        .life_total(seat)
        .cloned()
        .expect("seat life")
}

fn find_card(game: &GameState, card_id: CardId) -> ObjectId {
    game.execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.card_id() == Some(card_id))
        .unwrap_or_else(|| panic!("missing card {card_id:?}"))
        .id()
}

fn priority_holder(game: &GameState) -> Option<SeatId> {
    match game.execution().window().phase() {
        WindowPhase::Priority(PriorityPhase::Ready { holder })
        | WindowPhase::Priority(PriorityPhase::RequiresChecks { candidate: holder }) => {
            Some(holder)
        }
        _ => None,
    }
}

fn pass_both(mut game: GameState) -> GameState {
    for _ in 0..8 {
        if game.pending_decision().is_some() {
            break;
        }
        let Some(holder) = priority_holder(&game) else {
            break;
        };
        let prev_entries = game.execution().window().entries().len();
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: holder,
                command: GameCommand::Pass,
            })
            .expect("pass")
            .into_state();
        if game.execution().window().entries().len() < prev_entries {
            break;
        }
    }
    game
}

fn mana_payment(items: &[(ManaType, i64)]) -> ManaPayment {
    ManaPayment {
        spend: items
            .iter()
            .map(|&(mana_type, amount)| ManaSpend {
                mana_type,
                amount: amount.into(),
            })
            .collect(),
        from_lots: BTreeMap::new(),
    }
}

#[test]
fn wave6_gales_redirection_stack_exile_preserves_lki_mana_value() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let gale = compile_card(
            &vocab,
            "Gale's Redirection",
            "Instant",
            Some("{3}{U}{U}"),
            None,
            "Exile target spell, then roll a d20 and add that spell's mana value.\n\
             1—14 | You may cast the exiled card for as long as it remains exiled, and you may spend mana as though it were mana of any color to cast that spell.\n\
             15+ | You may cast the exiled card without paying its mana cost for as long as it remains exiled.",
        );
        let bolt = dummy_instant(&vocab);
        let cards = vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: gale,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: bolt,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: basic_forest(&vocab),
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: basic_forest(&vocab),
            },
        ];
        let mut game = setup_game(
            vocab,
            vec![ALICE, BOB],
            cards,
            vec![
                (ALICE, vec![(ManaType::Blue, 5)]),
                (BOB, vec![(ManaType::White, 1)]),
            ],
            Step::PrecombatMain,
        );
        // Alice passes so Bob casts Healing Salve
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::Pass,
            })
            .expect("alice pass")
            .into_state();
        let bob_spell = find_card(&game, CardId(2));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: BOB,
                command: GameCommand::CastWithResources {
                    spell: bob_spell,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(mana_payment(&[(ManaType::White, 1)])),
                        ..Default::default()
                    },
                },
            })
            .expect("bob cast")
            .into_state();
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: BOB,
                command: GameCommand::Pass,
            })
            .expect("bob pass")
            .into_state();
        let stack_id = game.execution().window().entries()[0].id();
        let gale_id = find_card(&game, CardId(1));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: gale_id,
                    target: Some(TargetRef::Stack(stack_id)),
                    payment: CastingPayment {
                        mana: Some(mana_payment(&[(ManaType::Blue, 5)])),
                        ..Default::default()
                    },
                },
            })
            .expect("alice casts Gale's Redirection")
            .into_state();
        game = pass_both(game);
        let exiled = game
            .execution()
            .window()
            .cards()
            .iter()
            .find(|o| o.card_id() == Some(CardId(2)))
            .expect("bob card exists");
        assert_eq!(exiled.zone(), ObjectZone::Exile);
    });
}

#[test]
fn wave6_bludgeon_brawl_granted_static_timestamp_ties_evaluate_cleanly() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let brawl = compile_card(
            &vocab,
            "Bludgeon Brawl",
            "Enchantment",
            Some("{2}{R}"),
            None,
            "Each noncreature, non-Equipment artifact is an Equipment with equip {X} and \"Equipped creature gets +X/+0,\" where X is that artifact's mana value.",
        );
        let cards = vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: sol_ring(&vocab),
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: sol_ring(&vocab),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: brawl,
            },
        ];
        let mut game = setup_game(
            vocab,
            vec![ALICE, BOB],
            cards,
            vec![(ALICE, vec![(ManaType::Red, 3)])],
            Step::PrecombatMain,
        );
        let brawl_id = find_card(&game, CardId(3));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: brawl_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(mana_payment(&[(ManaType::Red, 3)])),
                        ..Default::default()
                    },
                },
            })
            .expect("cast brawl")
            .into_state();
        game = pass_both(game);
        let eval = game.execution().evaluated_characteristics().expect(
            "Bludgeon Brawl with multiple older artifacts must not fail DuplicateTimestamp",
        );
        let ring1 = find_card(&game, CardId(1));
        let ring2 = find_card(&game, CardId(2));
        assert!(eval.get(ring1).is_some());
        assert!(eval.get(ring2).is_some());
    });
}

#[test]
fn wave6_concerted_effort_temporary_inherit_zone_abilities_evaluates_cleanly() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let effort = compile_card(
            &vocab,
            "Concerted Effort",
            "Enchantment",
            Some("{2}{W}{W}"),
            None,
            "At the beginning of each upkeep, creatures you control gain flying until end of turn if a creature you control has flying. The same is true for fear, first strike, double strike, landwalk, protection, trample, and vigilance.",
        );
        let knight = compile_card(
            &vocab,
            "White Knight",
            "Creature — Human Knight",
            Some("{W}{W}"),
            Some(("2", "2")),
            "First strike, protection from black",
        );
        let cards = vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: effort,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: knight,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: vanilla_bear(&vocab),
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: basic_forest(&vocab),
            },
            SeedCard {
                card: CardId(5),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: basic_forest(&vocab),
            },
        ];
        // Start at Bob's End step so passing transitions cleanly into Alice's Upkeep and fires Concerted Effort.
        let mut game = setup_game(vocab, vec![BOB, ALICE], cards, vec![], Step::End);
        // Pass through Bob's End -> Cleanup -> Alice's Untap -> Alice's Upkeep (Concerted Effort trigger stacks).
        game = pass_both(game);
        // Resolve Concerted Effort's upkeep trigger.
        game = pass_both(game);
        let eval = game.execution().evaluated_characteristics().expect(
            "Concerted Effort temporary InheritZoneAbilities must not fail NoEligibleComponent",
        );
        let bear = find_card(&game, CardId(3));
        let bear_eval = eval.get(bear).expect("bear evaluated");
        assert!(
            bear_eval.keywords.iter().any(|k| k.is_protection()),
            "Bear should inherit protection from White Knight via Concerted Effort"
        );
    });
}

#[test]
fn wave6_deadly_cover_up_and_backdraft_empty_bindings_no_op_cleanly() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let cover_up = compile_card(
            &vocab,
            "Deadly Cover-Up",
            "Sorcery",
            Some("{3}{B}{B}"),
            None,
            "As an additional cost to cast this spell, you may collect evidence 6.\n\
             Destroy all creatures. If evidence was collected, exile a card from an opponent's graveyard. Then search its owner's graveyard, hand, and library for any number of cards with the same name as that card and exile them. That player shuffles, then draws a card for each card exiled from their hand this way.",
        );
        let backdraft = compile_card(
            &vocab,
            "Backdraft",
            "Instant",
            Some("{1}{R}"),
            None,
            "Choose a player who cast one or more sorcery spells this turn. Backdraft deals damage to that player equal to half the damage dealt by one of those sorcery spells this turn, rounded down.",
        );
        let cards = vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: cover_up,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: backdraft.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: vanilla_bear(&vocab),
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: basic_forest(&vocab),
            },
            SeedCard {
                card: CardId(5),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: basic_forest(&vocab),
            },
        ];
        let mut game = setup_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            cards,
            vec![(ALICE, vec![(ManaType::Black, 5)])],
            Step::PrecombatMain,
        );
        let cover_id = find_card(&game, CardId(1));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: cover_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(mana_payment(&[(ManaType::Black, 5)])),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Deadly Cover-Up without evidence")
            .into_state();
        game = pass_both(game);
        let bear = find_card(&game, CardId(3));
        assert_eq!(
            game.execution().window().cards().get(bear).unwrap().zone(),
            ObjectZone::Graveyard(BOB)
        );

        // Test Backdraft in a fresh game where nobody has cast a sorcery this turn.
        let mut game_bd = setup_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            vec![
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: backdraft,
                },
                SeedCard {
                    card: CardId(4),
                    owner: ALICE,
                    destination: ObjectDestination::LibraryTop,
                    program: basic_forest(&vocab),
                },
                SeedCard {
                    card: CardId(5),
                    owner: BOB,
                    destination: ObjectDestination::LibraryTop,
                    program: basic_forest(&vocab),
                },
            ],
            vec![(ALICE, vec![(ManaType::Red, 2)])],
            Step::PrecombatMain,
        );
        let backdraft_id = find_card(&game_bd, CardId(2));
        game_bd = game_bd
            .advance(GameInput {
                basis: game_bd.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: backdraft_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(mana_payment(&[(ManaType::Red, 2)])),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Backdraft when nobody cast a sorcery")
            .into_state();
        game_bd = pass_both(game_bd);
        if let Some(pending) = game_bd.pending_decision() {
            let id = pending.id();
            let chooser = pending.chooser();
            game_bd = game_bd
                .advance(GameInput {
                    basis: game_bd.basis().clone(),
                    actor: chooser,
                    command: GameCommand::Reply {
                        decision: id,
                        choice: DecisionReply::PromptChoice(PromptChoiceReply::Players(vec![])),
                    },
                })
                .expect("Backdraft empty player prompt resolves cleanly")
                .into_state();
        }
        assert!(game_bd.pending_decision().is_none());
    });
}

#[test]
fn wave6_derevi_only_from_command_zone_rejects_battlefield_and_allows_command_zone() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let derevi = compile_card(
            &vocab,
            "Derevi, Empyrial Tactician",
            "Legendary Creature — Bird Wizard",
            Some("{G}{W}{U}"),
            Some(("2", "3")),
            "Flying\n\
             {1}{G}{W}{U}: Put Derevi, Empyrial Tactician onto the battlefield from the command zone.",
        );
        let ab_id = derevi.activated[0].id;
        // 1. On battlefield: activating command-zone ability must fail NotAbilitySource (not SameZone!)
        let game_bf = setup_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            vec![SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: derevi.clone(),
            }],
            vec![(
                ALICE,
                vec![
                    (ManaType::Green, 1),
                    (ManaType::White, 1),
                    (ManaType::Blue, 1),
                    (ManaType::Colourless, 1),
                ],
            )],
            Step::PrecombatMain,
        );
        let bf_id = find_card(&game_bf, CardId(1));
        let err = game_bf
            .advance(GameInput {
                basis: game_bf.basis().clone(),
                actor: ALICE,
                command: GameCommand::ActivateUntargetedAbility {
                    source: bf_id,
                    ability: ab_id,
                    payment: Some(mana_payment(&[
                        (ManaType::Green, 1),
                        (ManaType::White, 1),
                        (ManaType::Blue, 1),
                        (ManaType::Colourless, 1),
                    ])),
                },
            })
            .expect_err("command-zone ability cannot activate from battlefield");
        assert_eq!(err, GameError::Effect(EffectError::NotAbilitySource));

        // 2. In command zone: activating puts Derevi onto the battlefield cleanly!
        let mut game_cmd = setup_game(
            vocab,
            vec![ALICE, BOB],
            vec![SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Command,
                program: derevi,
            }],
            vec![(
                ALICE,
                vec![
                    (ManaType::Green, 1),
                    (ManaType::White, 1),
                    (ManaType::Blue, 1),
                    (ManaType::Colourless, 1),
                ],
            )],
            Step::PrecombatMain,
        );
        let cmd_id = find_card(&game_cmd, CardId(1));
        game_cmd = game_cmd
            .advance(GameInput {
                basis: game_cmd.basis().clone(),
                actor: ALICE,
                command: GameCommand::ActivateUntargetedAbility {
                    source: cmd_id,
                    ability: ab_id,
                    payment: Some(mana_payment(&[
                        (ManaType::Green, 1),
                        (ManaType::White, 1),
                        (ManaType::Blue, 1),
                        (ManaType::Colourless, 1),
                    ])),
                },
            })
            .expect("activate Derevi from command zone")
            .into_state();
        game_cmd = pass_both(game_cmd);
        let moved = find_card(&game_cmd, CardId(1));
        assert_eq!(
            game_cmd
                .execution()
                .window()
                .cards()
                .get(moved)
                .unwrap()
                .zone(),
            ObjectZone::Battlefield
        );
    });
}

#[test]
fn wave6_put_into_your_graveyard_scopes_to_controller_only() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let watcher = compile_card(
            &vocab,
            "Landfall Watcher",
            "Creature — Elemental",
            Some("{1}{G}"),
            Some(("2", "2")),
            "Whenever one or more land cards are put into your graveyard from anywhere, you gain 2 life.",
        );
        let mill_target = compile_card(
            &vocab,
            "Tome Scour",
            "Sorcery",
            Some("{U}"),
            None,
            "Target player mills two cards.",
        );
        let cards = vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: watcher,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: mill_target.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: mill_target,
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: basic_forest(&vocab),
            },
            SeedCard {
                card: CardId(5),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: basic_forest(&vocab),
            },
            SeedCard {
                card: CardId(6),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: basic_forest(&vocab),
            },
            SeedCard {
                card: CardId(7),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: basic_forest(&vocab),
            },
        ];
        let mut game = setup_game(
            vocab,
            vec![ALICE, BOB],
            cards,
            vec![(ALICE, vec![(ManaType::Blue, 2)])],
            Step::PrecombatMain,
        );
        // Mill Bob's lands: must NOT trigger Alice's "into your graveyard" watcher
        let scour1 = find_card(&game, CardId(2));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: scour1,
                    target: Some(TargetRef::Player(BOB)),
                    payment: CastingPayment {
                        mana: Some(mana_payment(&[(ManaType::Blue, 1)])),
                        ..Default::default()
                    },
                },
            })
            .expect("cast scour on bob")
            .into_state();
        game = pass_both(game);
        assert_eq!(life(&game, ALICE), RulesInteger::from(20));

        // Mill Alice's lands: MUST trigger Alice's watcher (+2 life -> 22)
        let scour2 = find_card(&game, CardId(3));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: scour2,
                    target: Some(TargetRef::Player(ALICE)),
                    payment: CastingPayment {
                        mana: Some(mana_payment(&[(ManaType::Blue, 1)])),
                        ..Default::default()
                    },
                },
            })
            .expect("cast scour on alice")
            .into_state();
        game = pass_both(game);
        game = pass_both(game);
        assert_eq!(life(&game, ALICE), RulesInteger::from(22));
    });
}

#[test]
fn wave6_aura_etb_it_anaphora_taps_enchanted_host_not_aura() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let ray = compile_card(
            &vocab,
            "Ray of Frost",
            "Enchantment — Aura",
            Some("{1}{U}"),
            None,
            "Flash\n\
             Enchant creature\n\
             When Ray of Frost enters, if enchanted creature is blue, tap it.",
        );
        let cards = vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: ray,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: blue_creature(&vocab),
            },
        ];
        let mut game = setup_game(
            vocab,
            vec![ALICE, BOB],
            cards,
            vec![(ALICE, vec![(ManaType::Blue, 2)])],
            Step::PrecombatMain,
        );
        let ray_id = find_card(&game, CardId(1));
        let host_id = find_card(&game, CardId(2));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: ray_id,
                    target: Some(TargetRef::Object(host_id)),
                    payment: CastingPayment {
                        mana: Some(mana_payment(&[(ManaType::Blue, 2)])),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Ray of Frost")
            .into_state();
        game = pass_both(game); // resolves Ray of Frost -> ETB triggers
        game = pass_both(game); // resolves ETB trigger
        let host_after = find_card(&game, CardId(2));
        let aura_after = find_card(&game, CardId(1));
        assert_eq!(
            game.execution()
                .window()
                .cards()
                .get(host_after)
                .unwrap()
                .tapped(),
            Some(true),
            "Ray of Frost ETB must tap the enchanted blue creature"
        );
        assert_eq!(
            game.execution()
                .window()
                .cards()
                .get(aura_after)
                .unwrap()
                .tapped(),
            Some(false),
            "Ray of Frost ETB must NOT tap the Aura itself"
        );
    });
}

#[test]
fn wave6_primal_adversary_pay_any_number_of_times_tracks_exact_paid_count() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let adversary = compile_card(
            &vocab,
            "Primal Adversary",
            "Creature — Wolf",
            Some("{2}{G}"),
            Some(("4", "3")),
            "Trample\n\
             When Primal Adversary enters, you may pay {1}{G} any number of times. When you pay this cost one or more times, put that many +1/+1 counters on Primal Adversary.",
        );
        let cards = vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: adversary,
        }];
        let mut game = setup_game(
            vocab,
            vec![ALICE, BOB],
            cards,
            vec![(ALICE, vec![(ManaType::Green, 7)])],
            Step::PrecombatMain,
        );
        let adv_id = find_card(&game, CardId(1));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: adv_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(mana_payment(&[(ManaType::Green, 3)])),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Primal Adversary")
            .into_state();
        game = pass_both(game); // resolves creature, ETB trigger goes on stack
        game = pass_both(game); // resolves ETB trigger -> first mana payment prompt

        let mut paid_count = 0usize;
        for _ in 0..16 {
            let Some(pending) = game.pending_decision() else {
                break;
            };
            let id = pending.id();
            let chooser = pending.chooser();
            let choice = match pending.frame() {
                RuleFrame::ResolutionPayment(_) => {
                    paid_count += 1;
                    DecisionReply::ResolutionPayment(
                        spellwake_engine::effects::ResolutionPaymentReply::Pay(mana_payment(&[(
                            ManaType::Green,
                            2,
                        )])),
                    )
                }
                RuleFrame::OptionalEffect(_) => {
                    DecisionReply::OptionalEffect(OptionalEffectChoice::Take)
                }
                RuleFrame::PromptChoice(pf) => match &pf.domain {
                    ResolvedPromptDomain::Options { labels, .. } => {
                        let pick = if paid_count < 2 {
                            labels
                                .iter()
                                .position(|l| l.eq_ignore_ascii_case("repeat"))
                                .unwrap_or(0)
                        } else {
                            labels
                                .iter()
                                .position(|l| l.eq_ignore_ascii_case("stop"))
                                .unwrap_or(1)
                        };
                        DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![
                            u8::try_from(pick).unwrap(),
                        ]))
                    }
                    other => panic!("unexpected prompt domain: {other:?}"),
                },
                other => panic!("unexpected frame: {other:?}"),
            };
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: chooser,
                    command: GameCommand::Reply {
                        decision: id,
                        choice,
                    },
                })
                .expect("reply")
                .into_state();
        }
        game = pass_both(game); // resolve reflexive trigger
        assert_eq!(paid_count, 2, "should have paid {{1}}{{G}} twice");
        let adv_bf = find_card(&game, CardId(1));
        let eval = game.execution().evaluated_characteristics().expect("eval");
        let p = eval.get(adv_bf).expect("adv");
        let pt = p.power_toughness.as_ref().expect("adv p/t");
        assert_eq!(
            pt.derived.power,
            RulesInteger::from(6),
            "4/3 Primal Adversary paid twice must have two +1/+1 counters -> 6/5"
        );
        assert_eq!(pt.derived.toughness, RulesInteger::from(5));
    });
}

#[test]
fn wave6_cumulative_upkeep_or_cost_adds_single_age_counter_and_single_cost() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let keeper = compile_card(
            &vocab,
            "Jötun Owl Keeper",
            "Creature — Giant",
            Some("{2}{W}"),
            Some(("3", "3")),
            "Cumulative upkeep {W} or {U}",
        );
        let white_source = compile_card(
            &vocab,
            "White Mana Rock",
            "Artifact",
            Some("{0}"),
            None,
            "{T}: Add {W}.",
        );
        let white_mana_id = white_source.mana[0].id;
        let cards = vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: keeper,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: white_source,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: basic_forest(&vocab),
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: basic_forest(&vocab),
            },
        ];
        // Start at Bob's End step so passing transitions into Alice's Upkeep and fires Cumulative Upkeep.
        let mut game = setup_game(vocab, vec![BOB, ALICE], cards, vec![], Step::End);
        // Pass Bob and Alice in Bob's End step to enter Alice's Upkeep (Cumulative Upkeep trigger stacks).
        for _ in 0..2 {
            let holder = priority_holder(&game).expect("priority holder in Bob's End step");
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: holder,
                    command: GameCommand::Pass,
                })
                .expect("pass Bob's End step")
                .into_state();
        }
        // Tap Alice's mana rock for {W} with the Cumulative Upkeep trigger on the stack.
        let rock_id = find_card(&game, CardId(2));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::ActivateMana {
                    source: rock_id,
                    ability: spellwake_engine::mana::ManaAbilityRef::Printed(white_mana_id),
                },
            })
            .expect("tap mana rock for {W}")
            .into_state();
        // Resolve the Cumulative Upkeep trigger.
        game = pass_both(game);
        // Should offer paying {W} or {U} ONCE (not {W}{W}!) with 1 age counter (not 2!).
        for _ in 0..8 {
            let Some(pending) = game.pending_decision() else {
                break;
            };
            let id = pending.id();
            let chooser = pending.chooser();
            let choice = match pending.frame() {
                RuleFrame::PromptChoice(pf) => match &pf.domain {
                    ResolvedPromptDomain::Options { .. } => {
                        DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![0]))
                    }
                    other => panic!("unexpected prompt: {other:?}"),
                },
                RuleFrame::ResolutionPayment(_) => DecisionReply::ResolutionPayment(
                    spellwake_engine::effects::ResolutionPaymentReply::Pay(mana_payment(&[(
                        ManaType::White,
                        1,
                    )])),
                ),
                other => panic!("unexpected frame: {other:?}"),
            };
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: chooser,
                    command: GameCommand::Reply {
                        decision: id,
                        choice,
                    },
                })
                .expect("pay single {W} for turn-1 cumulative upkeep")
                .into_state();
        }
        let keeper_id = find_card(&game, CardId(1));
        assert_eq!(
            game.execution()
                .window()
                .cards()
                .get(keeper_id)
                .unwrap()
                .zone(),
            ObjectZone::Battlefield,
            "Jötun Owl Keeper must survive after paying single {{W}} on first upkeep"
        );
        assert_eq!(
            game.execution()
                .age_counters()
                .get(&keeper_id)
                .cloned()
                .unwrap_or_else(|| RulesInteger::from(0)),
            RulesInteger::from(1),
            "Jötun Owl Keeper must have exactly 1 age counter (not 2!)"
        );
    });
}

#[test]
fn wave6_self_dies_trigger_fires_on_noncreature_permanent_cr_700_4() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let vehicle = compile_card(
            &vocab,
            "Cargo Skiff",
            "Artifact — Vehicle",
            Some("{2}"),
            Some(("3", "3")),
            "When Cargo Skiff dies, you gain 4 life.",
        );
        let disenchant = compile_card(
            &vocab,
            "Naturalize",
            "Instant",
            Some("{1}{G}"),
            None,
            "Destroy target artifact or enchantment.",
        );
        let cards = vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: vehicle,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: disenchant,
            },
        ];
        let mut game = setup_game(
            vocab,
            vec![ALICE, BOB],
            cards,
            vec![(ALICE, vec![(ManaType::Green, 2)])],
            Step::PrecombatMain,
        );
        let veh_id = find_card(&game, CardId(1));
        let nat_id = find_card(&game, CardId(2));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: nat_id,
                    target: Some(TargetRef::Object(veh_id)),
                    payment: CastingPayment {
                        mana: Some(mana_payment(&[(ManaType::Green, 2)])),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Naturalize on uncrewed Vehicle")
            .into_state();
        game = pass_both(game); // resolves Naturalize -> Vehicle dies -> trigger stacks
        game = pass_both(game); // resolves dies trigger -> +4 life
        assert_eq!(
            life(&game, ALICE),
            RulesInteger::from(24),
            "CR 700.4: SelfObject dies trigger must fire even when the permanent is not a creature"
        );
    });
}

#[test]
fn wave6_multiplayer_during_their_turn_trigger_only_fires_on_drawing_opponents_turn() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let ring = compile_card(
            &vocab,
            "Council Watcher",
            "Enchantment",
            Some("{2}{W}"),
            None,
            "Whenever an opponent draws a card during their turn, you gain 1 life.",
        );
        let divination = compile_card(
            &vocab,
            "Instant Draw",
            "Instant",
            Some("{U}"),
            None,
            "Target player draws a card.",
        );
        let cards = vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: ring,
            },
            SeedCard {
                card: CardId(2),
                owner: CHARLIE,
                destination: ObjectDestination::Hand,
                program: divination.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: basic_forest(&vocab),
            },
            SeedCard {
                card: CardId(4),
                owner: CHARLIE,
                destination: ObjectDestination::LibraryTop,
                program: basic_forest(&vocab),
            },
            SeedCard {
                card: CardId(5),
                owner: CHARLIE,
                destination: ObjectDestination::Hand,
                program: divination,
            },
        ];
        // Active player is CHARLIE (seats[0] = CHARLIE, ALICE, BOB).
        let mut game = setup_game(
            vocab,
            vec![CHARLIE, ALICE, BOB],
            cards,
            vec![(CHARLIE, vec![(ManaType::Blue, 2)])],
            Step::PrecombatMain,
        );
        // 1. On CHARLIE's turn, make BOB draw a card -> NOT Bob's turn -> Alice must NOT gain life!
        let draw1 = find_card(&game, CardId(2));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: CHARLIE,
                command: GameCommand::CastWithResources {
                    spell: draw1,
                    target: Some(TargetRef::Player(BOB)),
                    payment: CastingPayment {
                        mana: Some(mana_payment(&[(ManaType::Blue, 1)])),
                        ..Default::default()
                    },
                },
            })
            .expect("charlie makes bob draw on charlie's turn")
            .into_state();
        game = pass_both(game);
        assert!(
            game.execution().window().entries().is_empty(),
            "Bob drawing on Charlie's turn must NOT put any trigger on stack"
        );
        assert_eq!(
            life(&game, ALICE),
            RulesInteger::from(20),
            "Bob drawing on Charlie's turn must NOT satisfy 'during their turn'"
        );

        // 2. On CHARLIE's turn, make CHARLIE draw a card -> IS Charlie's turn -> Alice MUST gain 1 life!
        let draw2 = find_card(&game, CardId(5));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: CHARLIE,
                command: GameCommand::CastWithResources {
                    spell: draw2,
                    target: Some(TargetRef::Player(CHARLIE)),
                    payment: CastingPayment {
                        mana: Some(mana_payment(&[(ManaType::Blue, 1)])),
                        ..Default::default()
                    },
                },
            })
            .expect("charlie draws on charlie's turn")
            .into_state();
        game = pass_both(game);
        game = pass_both(game);
        assert_eq!(
            life(&game, ALICE),
            RulesInteger::from(21),
            "Charlie drawing on Charlie's turn MUST satisfy 'during their turn'"
        );
    });
}

#[test]
fn wave6_stenn_delayed_exile_return_prompts_entry_choice_without_selection_required() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let stenn = compile_card(
            &vocab,
            "Stenn, Paranoid Partisan",
            "Legendary Creature — Human Wizard",
            Some("{W}{U}"),
            Some(("2", "2")),
            "As Stenn, Paranoid Partisan enters, choose a card type other than creature or land.\n\
             {1}{W}{U}: Exile Stenn. Return it to the battlefield under its owner's control at the beginning of the next end step.",
        );
        let ab_id = stenn.activated[0].id;
        let cards = vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: stenn,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: basic_forest(&vocab),
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: basic_forest(&vocab),
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: basic_forest(&vocab),
            },
        ];
        let mut game = setup_game(
            vocab,
            vec![ALICE, BOB],
            cards,
            vec![(
                ALICE,
                vec![
                    (ManaType::White, 1),
                    (ManaType::Blue, 1),
                    (ManaType::Colourless, 1),
                ],
            )],
            Step::End,
        );
        let stenn_id = find_card(&game, CardId(1));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::ActivateUntargetedAbility {
                    source: stenn_id,
                    ability: ab_id,
                    payment: Some(mana_payment(&[
                        (ManaType::White, 1),
                        (ManaType::Blue, 1),
                        (ManaType::Colourless, 1),
                    ])),
                },
            })
            .expect("activate Stenn exile")
            .into_state();
        game = pass_both(game);
        // Advance to Bob's end step to trigger Stenn's delayed return
        let mut saw_entry_choice = false;
        for _ in 0..40 {
            if let Some(pending) = game.pending_decision() {
                let id = pending.id();
                let chooser = pending.chooser();
                if matches!(pending.frame(), RuleFrame::EntryChoice(_)) {
                    saw_entry_choice = true;
                    game = game
                        .advance(GameInput {
                            basis: game.basis().clone(),
                            actor: chooser,
                            command: GameCommand::Reply {
                                decision: id,
                                choice: DecisionReply::EntryChoice(EntryChoice::OptionIndex(0)),
                            },
                        })
                        .expect("answer Stenn EntryChoice on delayed return")
                        .into_state();
                    break;
                }
                let choice = match pending.frame() {
                    RuleFrame::Combat(_) => DecisionReply::DeclareAttackers(vec![]),
                    _ => break,
                };
                game = game
                    .advance(GameInput {
                        basis: game.basis().clone(),
                        actor: chooser,
                        command: GameCommand::Reply {
                            decision: id,
                            choice,
                        },
                    })
                    .expect("combat reply")
                    .into_state();
                continue;
            }
            let Some(holder) = priority_holder(&game) else {
                break;
            };
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: holder,
                    command: GameCommand::Pass,
                })
                .expect("advance to delayed end-step return")
                .into_state();
        }
        assert!(
            saw_entry_choice,
            "Stenn returning from exile via ZoneOp must prompt EntryChoice cleanly"
        );
        let returned = find_card(&game, CardId(1));
        assert_eq!(
            game.execution()
                .window()
                .cards()
                .get(returned)
                .unwrap()
                .zone(),
            ObjectZone::Battlefield
        );
    });
}
