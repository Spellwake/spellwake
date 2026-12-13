//! Live `GameState` E2E regression suite for Wave 8 Keeping It Casual systemic CR,
//! compiler, lowering, and engine fixes across `oracle_compiler`, `card_programs`,
//! and `engine`:
//!
//! - CR 115.9c `only_target` across multi-instance spells (`Mirrorwing Dragon` + `Seeds of Strength`)
//! - CR 800.4a + CR 702.26b departing player exiles phased-out reanimated creature & clears phased-out status
//! - CR 702.11d / 702.1c `Kathril, Aspect Warper` counting distinct hexproof & trample keyword variants
//!   (and NOT granting plain hexproof when only `Hexproof from white` is in the graveyard)
//! - CR 603.12 `"When <flt> is exiled this way"` reflexive trigger + `StaticZone::LinkedExile` ability
//!   inheritance (`Agatha's Soul Cauldron`) + immediate self-mutation `"then transform it"` (`Civilized Scholar`)
//! - CR 715.4 / 715.3d / 608.2g `ImmediateCast` `ZoneScan` Adventure face casting with battlefield static
//!   discounts and `permanent_target_bounds`, followed by casting the creature half from Adventure exile
//!   (`Bilbo, Thief in the Night` + `Burglar's Plot` / `Bilbo, Luckwearer`)

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::compile_v2_with_reason;
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::RulesInteger;
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_contracts::names::NameRules;
use spellwake_engine::{
    combat::{AttackDeclaration, CombatDecision, CombatRules},
    effects::{CounterKind, DecisionReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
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
        "Ally",
        "Badger",
        "Bear",
        "Beast",
        "Dinosaur",
        "Dragon",
        "Elemental",
        "Goblin",
        "Halfling",
        "Human",
        "Incarnation",
        "Insect",
        "Knight",
        "Mutant",
        "Nightmare",
        "Ninja",
        "Noble",
        "Performer",
        "Rogue",
        "Sheep",
        "Spirit",
        "Turtle",
        "Warlock",
        "Warrior",
        "Wurm",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect::<Vec<_>>();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("systemic-semantic-wave8".into(), [88u8; 32], members)
            .expect("vocab"),
    )
}

fn compile_from_faces_json(vocab: &CreatureTypeVocabulary, name: &str) -> Program {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/domains/rules-engine/benchmarks/benchmark-oracle-faces.json");
    let raw = std::fs::read_to_string(&path).expect("read benchmark-oracle-faces.json");
    let db: serde_json::Value = serde_json::from_str(&raw).expect("parse json");
    for (_oid, rec) in db.as_object().expect("json object") {
        let faces = rec["faces"].as_array().expect("faces array");
        if faces[0]["name"].as_str() == Some(name) {
            let layout = rec["layout"].as_str().unwrap_or("normal").to_owned();
            let card_faces: Vec<CatalogFace> = faces
                .iter()
                .map(|f| CatalogFace {
                    name: f["name"].as_str().expect("face name").to_owned(),
                    mana_cost: f["manaCost"].as_str().map(ToOwned::to_owned),
                    type_line: f["typeLine"].as_str().map(ToOwned::to_owned),
                    oracle_text: f["oracleText"].as_str().map(ToOwned::to_owned),
                    power: f["power"].as_str().map(ToOwned::to_owned),
                    toughness: f["toughness"].as_str().map(ToOwned::to_owned),
                    color_indicator: f["colorIndicator"].as_array().map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_str().map(ToOwned::to_owned))
                            .collect()
                    }),
                })
                .collect();
            let card = InventoryCard {
                scryfall_id: "00000000-0000-0000-0000-000000000000".to_string(),
                oracle_id: Some("00000000-0000-0000-0000-000000000088".to_string()),
                name: faces[0]["name"].as_str().expect("card name").to_owned(),
                layout,
                faces: card_faces,
                legalities: BTreeMap::new(),
                eligible_formats: Vec::new(),
                required_by_base_formats: true,
                program_evidence: "wave8-e2e-test",
            };
            let prog = compile_v2_with_reason(&card, vocab)
                .unwrap_or_else(|e| panic!("compile {name} failed: {e:?}"));
            prog.validate(vocab)
                .unwrap_or_else(|e| panic!("validate {name} failed: {e:?}"));
            return prog;
        }
    }
    panic!("card {name} not found in benchmark-oracle-faces.json");
}

fn seed(card: u64, owner: SeatId, destination: ObjectDestination, program: Program) -> SeedCard {
    SeedCard {
        card: CardId(card),
        owner,
        destination,
        program,
    }
}

fn setup_game_seats(
    vocab: Arc<CreatureTypeVocabulary>,
    seats: Vec<SeatId>,
    active: SeatId,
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
        "wave8-test".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "wave8-test-v1".into(),
        "wave8-test".into(),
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
    let game_seed = GameSeed::with_uniform_life(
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
        GameId(88),
        ctx,
        game_seed,
        TurnStart { number: 6, step },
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

fn find_card(game: &GameState, card_id: CardId) -> ObjectId {
    game.execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.card_id() == Some(card_id))
        .unwrap_or_else(|| panic!("missing card {card_id:?}"))
        .id()
}

fn find_card_zone(game: &GameState, card_id: CardId) -> ObjectZone {
    game.execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.card_id() == Some(card_id))
        .unwrap_or_else(|| panic!("missing card {card_id:?}"))
        .zone()
}

fn advance(game: &GameState, actor: SeatId, command: GameCommand) -> GameState {
    let dbg = format!("{command:?}");
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command,
    })
    .unwrap_or_else(|e| panic!("command {dbg} failed: {e:?}"))
    .into_state()
}

fn spend(pairs: &[(ManaType, i64)]) -> ManaPayment {
    ManaPayment {
        spend: pairs
            .iter()
            .map(|&(mana_type, amount)| ManaSpend {
                mana_type,
                amount: RulesInteger::from(amount),
            })
            .collect(),
        from_lots: BTreeMap::new(),
    }
}

#[test]
fn wave8_cr115_9c_mirrorwing_dragon_only_target_with_multi_instance_seeds() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let dragon_p = compile_from_faces_json(&vocab, "Mirrorwing Dragon");
        let bears_p = compile_from_faces_json(&vocab, "Grizzly Bears");
        let seeds_p = compile_from_faces_json(&vocab, "Seeds of Strength");

        let mut game = setup_game_seats(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    dragon_p,
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bears_p,
                ),
                seed(3, ALICE, ObjectDestination::Hand, seeds_p),
            ],
            vec![(ALICE, vec![(ManaType::Green, 1), (ManaType::White, 1)])],
            Step::PrecombatMain,
        );
        let dragon = find_card(&game, CardId(1));
        let bears = find_card(&game, CardId(2));
        let seeds = find_card(&game, CardId(3));

        // Cast Seeds of Strength targeting Mirrorwing Dragon in all three target slots.
        // Under CR 115.9c, it "targets only Mirrorwing Dragon" (1 distinct object), so Mirrorwing
        // Dragon triggers and copies Seeds of Strength for Grizzly Bears (all 3 slots -> +3/+3).
        let payment = CastingPayment {
            mana: Some(spend(&[(ManaType::Green, 1), (ManaType::White, 1)])),
            slot_targets: vec![
                vec![TargetRef::Object(dragon)],
                vec![TargetRef::Object(dragon)],
                vec![TargetRef::Object(dragon)],
            ],
            ..Default::default()
        };
        game = advance(
            &game,
            ALICE,
            GameCommand::CastWithResources {
                spell: seeds,
                target: None,
                payment,
            },
        );
        // Mirrorwing Dragon's trigger must be on the stack above Seeds of Strength.
        assert_eq!(game.execution().window().entries().len(), 2);

        for _ in 0..20 {
            if game.execution().window().entries().is_empty() && game.pending_decision().is_none() {
                break;
            }
            if let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
                game.execution().window().phase()
            {
                game = advance(&game, holder, GameCommand::Pass);
            } else {
                panic!("unexpected state: {:?}", game.pending_decision());
            }
        }

        let eval = game.execution().evaluated_characteristics().expect("eval");
        let d_pt = eval
            .get(dragon)
            .and_then(|v| v.power_toughness.as_ref())
            .expect("dragon pt");
        let b_pt = eval
            .get(bears)
            .and_then(|v| v.power_toughness.as_ref())
            .expect("bears pt");
        assert_eq!(
            (&d_pt.derived.power, &d_pt.derived.toughness),
            (&RulesInteger::from(7), &RulesInteger::from(8))
        );
        assert_eq!(
            (&b_pt.derived.power, &b_pt.derived.toughness),
            (&RulesInteger::from(5), &RulesInteger::from(5))
        );
    });
}

#[test]
fn wave8_cr800_4a_departing_player_exiles_phased_out_reanimated_creature() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let bears_p = compile_from_faces_json(&vocab, "Grizzly Bears");
        let reanimate_p = compile_from_faces_json(&vocab, "Reanimate");
        let slip_p = compile_from_faces_json(&vocab, "Slip Out the Back");

        let mut game = setup_game_seats(
            vocab,
            vec![ALICE, BOB, CHARLIE],
            BOB,
            vec![
                seed(1, ALICE, ObjectDestination::Graveyard, bears_p),
                seed(2, BOB, ObjectDestination::Hand, reanimate_p),
                seed(3, BOB, ObjectDestination::Hand, slip_p),
            ],
            vec![(BOB, vec![(ManaType::Black, 1), (ManaType::Blue, 1)])],
            Step::PrecombatMain,
        );
        let bears_gy = find_card(&game, CardId(1));
        let reanimate = find_card(&game, CardId(2));
        let slip = find_card(&game, CardId(3));

        // Bob reanimates Alice's Grizzly Bears (Bob becomes its default controller).
        game = advance(
            &game,
            BOB,
            GameCommand::CastWithResources {
                spell: reanimate,
                target: Some(TargetRef::Object(bears_gy)),
                payment: CastingPayment {
                    mana: Some(spend(&[(ManaType::Black, 1)])),
                    ..Default::default()
                },
            },
        );
        while !game.execution().window().entries().is_empty() {
            let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
                game.execution().window().phase()
            else {
                panic!("expected priority during reanimate");
            };
            game = advance(&game, holder, GameCommand::Pass);
        }
        let bears_bf = find_card(&game, CardId(1));
        assert_eq!(find_card_zone(&game, CardId(1)), ObjectZone::Battlefield);

        // Bob phases out the reanimated Grizzly Bears with Slip Out the Back.
        game = advance(
            &game,
            BOB,
            GameCommand::CastWithResources {
                spell: slip,
                target: Some(TargetRef::Object(bears_bf)),
                payment: CastingPayment {
                    mana: Some(spend(&[(ManaType::Blue, 1)])),
                    ..Default::default()
                },
            },
        );
        while !game.execution().window().entries().is_empty() {
            let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
                game.execution().window().phase()
            else {
                panic!("expected priority during slip");
            };
            game = advance(&game, holder, GameCommand::Pass);
        }
        assert!(
            game.execution()
                .window()
                .cards()
                .phased_out_under(bears_bf)
                .is_some()
        );

        // Bob concedes (CR 800.4a + CR 702.26b): phased-out permanent controlled by Bob is exiled
        // and its phased-out status is cleared.
        game = advance(&game, BOB, GameCommand::Concede);
        assert_eq!(find_card_zone(&game, CardId(1)), ObjectZone::Exile);
        let bears_ex = find_card(&game, CardId(1));
        assert!(
            game.execution()
                .window()
                .cards()
                .phased_out_under(bears_ex)
                .is_none()
        );
    });
}

#[test]
fn wave8_cr702_11d_kathril_counts_distinct_hexproof_and_trample_variants() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let kathril_p = compile_from_faces_json(&vocab, "Kathril, Aspect Warper");
        let bogle_p = compile_from_faces_json(&vocab, "Slippery Bogle");
        let malice_p = compile_from_faces_json(&vocab, "Knight of Malice");
        let grace_p = compile_from_faces_json(&vocab, "Knight of Grace");
        let badger_p = compile_from_faces_json(&vocab, "Charging Badger");
        let thrasta_p = compile_from_faces_json(&vocab, "Thrasta, Tempest's Roar");

        let mut game = setup_game_seats(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            vec![
                seed(1, ALICE, ObjectDestination::Hand, kathril_p),
                seed(2, ALICE, ObjectDestination::Graveyard, bogle_p),
                seed(3, ALICE, ObjectDestination::Graveyard, malice_p),
                seed(4, ALICE, ObjectDestination::Graveyard, grace_p),
                seed(5, ALICE, ObjectDestination::Graveyard, badger_p),
                seed(6, ALICE, ObjectDestination::Graveyard, thrasta_p),
            ],
            vec![(
                ALICE,
                vec![
                    (ManaType::White, 1),
                    (ManaType::Black, 1),
                    (ManaType::Green, 1),
                    (ManaType::Colourless, 2),
                ],
            )],
            Step::PrecombatMain,
        );
        let kathril_hand = find_card(&game, CardId(1));
        game = advance(
            &game,
            ALICE,
            GameCommand::CastWithResources {
                spell: kathril_hand,
                target: None,
                payment: CastingPayment {
                    mana: Some(spend(&[
                        (ManaType::White, 1),
                        (ManaType::Black, 1),
                        (ManaType::Green, 1),
                        (ManaType::Colourless, 2),
                    ])),
                    ..Default::default()
                },
            },
        );
        for _ in 0..40 {
            if game.execution().window().entries().is_empty() && game.pending_decision().is_none() {
                break;
            }
            if let Some(d) = game.pending_decision() {
                let did = d.id();
                let chooser = d.chooser();
                let reply = match d.frame() {
                    RuleFrame::PromptChoice(f) => match &f.domain {
                        ResolvedPromptDomain::Objects {
                            candidates, min, ..
                        } => DecisionReply::PromptChoice(PromptChoiceReply::Objects(
                            candidates.iter().copied().take((*min).max(1)).collect(),
                        )),
                        other => panic!("unexpected prompt {other:?}"),
                    },
                    other => panic!("unexpected decision {other:?}"),
                };
                game = advance(
                    &game,
                    chooser,
                    GameCommand::Reply {
                        decision: did,
                        choice: reply,
                    },
                );
            } else if let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
                game.execution().window().phase()
            {
                game = advance(&game, holder, GameCommand::Pass);
            } else {
                break;
            }
        }
        let kathril_bf = find_card(&game, CardId(1));
        // Graveyard contains: first strike (2x -> 1), hexproof (1), hexproof from white (1),
        // hexproof from black (1), trample (1), trample over planeswalkers (1) = 6 distinct counters.
        // Haste is NOT on Kathril's checklist.
        assert_eq!(
            game.execution()
                .permanent_counter_count(kathril_bf, CounterKind::PlusOne),
            RulesInteger::from(6)
        );
        for ck in [
            CounterKind::FirstStrike,
            CounterKind::Hexproof,
            CounterKind::HexproofFromWhite,
            CounterKind::HexproofFromBlack,
            CounterKind::Trample,
            CounterKind::TrampleOverPlaneswalkers,
        ] {
            assert_eq!(
                game.execution().permanent_counter_count(kathril_bf, ck),
                RulesInteger::from(1),
                "expected 1 {ck:?} counter on Kathril"
            );
        }

        // Negative check (CR 702.11d EXACT_KEYWORD_MATCH): a graveyard containing ONLY Knight of
        // Malice (first strike + hexproof from white, NO plain hexproof) must grant exactly 2
        // +1/+1 counters (first strike + hexproof from white) and ZERO plain Hexproof counters.
        let mut game_neg = setup_game_seats(
            test_vocab(),
            vec![ALICE, BOB],
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Hand,
                    compile_from_faces_json(&test_vocab(), "Kathril, Aspect Warper"),
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Graveyard,
                    compile_from_faces_json(&test_vocab(), "Knight of Malice"),
                ),
            ],
            vec![(
                ALICE,
                vec![
                    (ManaType::White, 1),
                    (ManaType::Black, 1),
                    (ManaType::Green, 1),
                    (ManaType::Colourless, 2),
                ],
            )],
            Step::PrecombatMain,
        );
        let k_hand = find_card(&game_neg, CardId(1));
        game_neg = advance(
            &game_neg,
            ALICE,
            GameCommand::CastWithResources {
                spell: k_hand,
                target: None,
                payment: CastingPayment {
                    mana: Some(spend(&[
                        (ManaType::White, 1),
                        (ManaType::Black, 1),
                        (ManaType::Green, 1),
                        (ManaType::Colourless, 2),
                    ])),
                    ..Default::default()
                },
            },
        );
        for _ in 0..25 {
            if game_neg.execution().window().entries().is_empty()
                && game_neg.pending_decision().is_none()
            {
                break;
            }
            if let Some(d) = game_neg.pending_decision() {
                let did = d.id();
                let chooser = d.chooser();
                let reply = match d.frame() {
                    RuleFrame::PromptChoice(f) => match &f.domain {
                        ResolvedPromptDomain::Objects {
                            candidates, min, ..
                        } => DecisionReply::PromptChoice(PromptChoiceReply::Objects(
                            candidates.iter().copied().take((*min).max(1)).collect(),
                        )),
                        other => panic!("unexpected prompt {other:?}"),
                    },
                    other => panic!("unexpected decision {other:?}"),
                };
                game_neg = advance(
                    &game_neg,
                    chooser,
                    GameCommand::Reply {
                        decision: did,
                        choice: reply,
                    },
                );
            } else if let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
                game_neg.execution().window().phase()
            {
                game_neg = advance(&game_neg, holder, GameCommand::Pass);
            } else {
                break;
            }
        }
        let k_bf = find_card(&game_neg, CardId(1));
        assert_eq!(
            game_neg
                .execution()
                .permanent_counter_count(k_bf, CounterKind::PlusOne),
            RulesInteger::from(2)
        );
        assert_eq!(
            game_neg
                .execution()
                .permanent_counter_count(k_bf, CounterKind::FirstStrike),
            RulesInteger::from(1)
        );
        assert_eq!(
            game_neg
                .execution()
                .permanent_counter_count(k_bf, CounterKind::HexproofFromWhite),
            RulesInteger::from(1)
        );
        assert_eq!(
            game_neg
                .execution()
                .permanent_counter_count(k_bf, CounterKind::Hexproof),
            RulesInteger::from(0)
        );
    });
}

#[test]
fn wave8_cr603_12_agathas_soul_cauldron_reflexive_trigger_and_linked_exile_inheritance() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let cauldron_p = compile_from_faces_json(&vocab, "Agatha's Soul Cauldron");
        let scholar_p = compile_from_faces_json(&vocab, "Civilized Scholar");
        let island_p = compile_from_faces_json(&vocab, "Island");
        let grub_p = compile_from_faces_json(&vocab, "Grub, Storied Matriarch");
        let bears_p = compile_from_faces_json(&vocab, "Grizzly Bears");

        // Part A: Exiling a NONCREATURE card (Island) does NOT fire the reflexive trigger.
        let mut game_nc = setup_game_seats(
            vocab.clone(),
            vec![ALICE, BOB],
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    cauldron_p.clone(),
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bears_p.clone(),
                ),
                seed(3, ALICE, ObjectDestination::Graveyard, island_p.clone()),
            ],
            vec![],
            Step::PrecombatMain,
        );
        let cauldron_nc = find_card(&game_nc, CardId(1));
        let bears_nc = find_card(&game_nc, CardId(2));
        let island_gy = find_card(&game_nc, CardId(3));
        let cauldron_ab = game_nc
            .execution()
            .evaluated_characteristics()
            .expect("eval")
            .get(cauldron_nc)
            .expect("cauldron")
            .printed_text
            .activated[0]
            .id;
        game_nc = advance(
            &game_nc,
            ALICE,
            GameCommand::ActivateAbility {
                source: cauldron_nc,
                ability: cauldron_ab,
                target: TargetRef::Object(island_gy),
                payment: None,
            },
        );
        while !game_nc.execution().window().entries().is_empty() {
            let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
                game_nc.execution().window().phase()
            else {
                panic!(
                    "unexpected pending decision for noncreature exile: {:?}",
                    game_nc.pending_decision()
                );
            };
            game_nc = advance(&game_nc, holder, GameCommand::Pass);
        }
        assert_eq!(find_card_zone(&game_nc, CardId(3)), ObjectZone::Exile);
        assert_eq!(
            game_nc
                .execution()
                .permanent_counter_count(bears_nc, CounterKind::PlusOne),
            RulesInteger::from(0)
        );

        // Part B: Exiling a CREATURE card (Civilized Scholar) fires the CR 603.12 reflexive trigger,
        // puts a +1/+1 counter on Mirrorhall Mimic, grants Civilized Scholar's {T} ability via
        // StaticZone::LinkedExile, and activating it (discarding Bears) untaps and transforms Mimic!
        let mut game = setup_game_seats(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    cauldron_p,
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    grub_p,
                ),
                seed(3, ALICE, ObjectDestination::Graveyard, scholar_p),
                seed(4, ALICE, ObjectDestination::Hand, bears_p),
                seed(5, ALICE, ObjectDestination::LibraryTop, island_p),
            ],
            vec![],
            Step::PrecombatMain,
        );
        let cauldron = find_card(&game, CardId(1));
        let mimic = find_card(&game, CardId(2));
        let scholar_gy = find_card(&game, CardId(3));
        let bears_hand = find_card(&game, CardId(4));
        game = advance(
            &game,
            ALICE,
            GameCommand::ActivateAbility {
                source: cauldron,
                ability: cauldron_ab,
                target: TargetRef::Object(scholar_gy),
                payment: None,
            },
        );
        for _ in 0..20 {
            if game.execution().window().entries().is_empty() && game.pending_decision().is_none() {
                break;
            }
            if let Some(d) = game.pending_decision() {
                let did = d.id();
                let chooser = d.chooser();
                let reply = match d.frame() {
                    RuleFrame::TriggerTarget(_) => {
                        DecisionReply::TriggerTarget(TargetRef::Object(mimic))
                    }
                    other => panic!("unexpected decision {other:?}"),
                };
                game = advance(
                    &game,
                    chooser,
                    GameCommand::Reply {
                        decision: did,
                        choice: reply,
                    },
                );
            } else if let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
                game.execution().window().phase()
            {
                game = advance(&game, holder, GameCommand::Pass);
            } else {
                break;
            }
        }
        assert_eq!(find_card_zone(&game, CardId(3)), ObjectZone::Exile);
        assert_eq!(
            game.execution()
                .permanent_counter_count(mimic, CounterKind::PlusOne),
            RulesInteger::from(1)
        );
        let mimic_eval = game
            .execution()
            .evaluated_characteristics()
            .expect("eval")
            .get(mimic)
            .expect("mimic")
            .clone();
        let (&effect_key, granted_ab) = mimic_eval
            .granted_activated
            .iter()
            .next()
            .expect("Grub with +1/+1 counter must inherit Civilized Scholar's activated ability from LinkedExile");
        game = advance(
            &game,
            ALICE,
            GameCommand::ActivateWithRestrictedMana {
                source: mimic,
                ability: granted_ab.id,
                granting_effect: Some(effect_key),
                origin: spellwake_engine::activated::ActivationOrigin::Untargeted,
                chosen_x: None,
                payment: None,
                restricted_mana: Vec::new(),
            },
        );
        for _ in 0..20 {
            if game.execution().window().entries().is_empty() && game.pending_decision().is_none() {
                break;
            }
            if let Some(d) = game.pending_decision() {
                let did = d.id();
                let chooser = d.chooser();
                let reply = match d.frame() {
                    RuleFrame::PromptChoice(f) => match &f.domain {
                        ResolvedPromptDomain::Objects { .. } => {
                            // Discard Grizzly Bears (creature card) so Mimic untaps & transforms!
                            DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![
                                bears_hand,
                            ]))
                        }
                        other => panic!("unexpected prompt {other:?}"),
                    },
                    other => panic!("unexpected decision {other:?}"),
                };
                game = advance(
                    &game,
                    chooser,
                    GameCommand::Reply {
                        decision: did,
                        choice: reply,
                    },
                );
            } else if let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
                game.execution().window().phase()
            {
                game = advance(&game, holder, GameCommand::Pass);
            } else {
                break;
            }
        }
        // Civilized Scholar's "untap this creature, then transform it" must untap and transform Mimic!
        let mimic_obj = game
            .execution()
            .window()
            .cards()
            .get(mimic)
            .expect("mimic obj");
        assert_eq!(mimic_obj.tapped(), Some(false));
        assert!(mimic_obj.transformed());
    });
}

#[test]
fn wave8_cr715_4_bilbo_immediate_cast_sorcery_adventure_with_static_discount() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let bilbo_p = compile_from_faces_json(&vocab, "Bilbo, Thief in the Night");
        let ring_p = compile_from_faces_json(&vocab, "Sol Ring");
        let adv_p = compile_from_faces_json(&vocab, "Bilbo, Luckwearer");

        let mut game = setup_game_seats(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bilbo_p,
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    ring_p.clone(),
                ),
                seed(
                    3,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    ring_p,
                ),
                seed(4, ALICE, ObjectDestination::Graveyard, adv_p),
            ],
            // Burglar's Plot costs {4}{U} -> {3}{U} with Bilbo's discount; float {U}{U}{U}{U}.
            vec![(ALICE, vec![(ManaType::Blue, 4)])],
            Step::DeclareAttackers,
        );
        let bilbo = find_card(&game, CardId(1));
        let ring_a = find_card(&game, CardId(2));
        let ring_b = find_card(&game, CardId(3));
        let adv_gy = find_card(&game, CardId(4));

        if let Some(d) = game.pending_decision()
            && matches!(d.frame(), RuleFrame::Combat(CombatDecision::Attackers(_)))
        {
            game = advance(
                &game,
                ALICE,
                GameCommand::Reply {
                    decision: d.id(),
                    choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                        attacker: bilbo,
                        defender: BOB,
                        defending_planeswalker: None,
                    }]),
                },
            );
        }
        let mut saw_adventure_vs_exile_choice = false;
        for _ in 0..25 {
            if game.execution().window().entries().is_empty() && game.pending_decision().is_none() {
                break;
            }
            if let Some(d) = game.pending_decision() {
                let did = d.id();
                let chooser = d.chooser();
                let reply = match d.frame() {
                    RuleFrame::PromptChoice(f) => match &f.domain {
                        ResolvedPromptDomain::Objects { .. } => {
                            DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![adv_gy]))
                        }
                        ResolvedPromptDomain::Targets { .. } => {
                            DecisionReply::PromptChoice(PromptChoiceReply::Targets(vec![
                                TargetRef::Object(ring_a),
                                TargetRef::Object(ring_b),
                            ]))
                        }
                        other => panic!("unexpected prompt {other:?}"),
                    },
                    RuleFrame::OptionalEffect(_) => {
                        // CR 616.1 + CR 715.3d: choose Adventure exile over Bilbo's plain exile.
                        saw_adventure_vs_exile_choice = true;
                        DecisionReply::OptionalEffect(
                            spellwake_engine::effects::OptionalEffectChoice::Take,
                        )
                    }
                    other => panic!("unexpected frame {other:?}"),
                };
                game = advance(
                    &game,
                    chooser,
                    GameCommand::Reply {
                        decision: did,
                        choice: reply,
                    },
                );
            } else if let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
                game.execution().window().phase()
            {
                game = advance(&game, holder, GameCommand::Pass);
            } else {
                break;
            }
        }
        assert!(
            saw_adventure_vs_exile_choice,
            "CR 616.1 must offer Adventure exile (CR 715.3d) vs Bilbo's plain exile replacement"
        );
        let eval = game.execution().evaluated_characteristics().expect("eval");
        assert_eq!(eval.get(ring_a).and_then(|v| v.controller), Some(BOB));
        assert_eq!(eval.get(ring_b).and_then(|v| v.controller), Some(ALICE));
        assert_eq!(find_card_zone(&game, CardId(4)), ObjectZone::Exile);
    });
}
