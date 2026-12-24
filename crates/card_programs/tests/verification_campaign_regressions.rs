//! Live `GameState` E2E regression tests for systemic CR bugs uncovered by the
//! Rules Engine verification campaign (no-op sweep, stall replay, and blind audit).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use spellwake_card_programs::catalog_support::vocabulary_with_extra_subtypes;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::RulesInteger;
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_contracts::names::NameRules;
use spellwake_engine::{
    combat::CombatRules,
    effects::{CounterKind, DecisionReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    land::EntryChoice,
    mana::{CastResource, CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{Program, ProgramKind},
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    toolbox::{PromptChoiceReply, ResolvedPromptDomain},
    turn::{Step, TurnStart},
};

#[path = "../../../crates/engine/test_support/creature_vocabulary.rs"]
mod test_vocabulary;

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);

fn with_large_stack(f: impl FnOnce() + Send + 'static) {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(f)
        .expect("spawn thread");
    handle.join().expect("thread join");
}

fn full_vocab() -> Arc<CreatureTypeVocabulary> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/domains/rules-engine/benchmarks/reported-cards/creature-vocabulary-20261106.json");
    let base = test_vocabulary::load_vocabulary(&path).expect("pinned benchmark vocabulary");
    Arc::new(vocabulary_with_extra_subtypes(&base))
}

fn compile_card(
    vocab: &CreatureTypeVocabulary,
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
    let compiled = compile_custom_card(&input, vocab);
    let prog = compiled
        .program
        .unwrap_or_else(|| panic!("compile {name} failed: {:?}", compiled.report));
    prog.validate(vocab)
        .unwrap_or_else(|e| panic!("validate {name} failed: {e:?}"));
    *prog
}

fn init_game(
    vocab: Arc<CreatureTypeVocabulary>,
    seats: Vec<SeatId>,
    active: SeatId,
    cards: Vec<SeedCard>,
    floating: Vec<FloatingMana>,
    life: i64,
    step: Step,
) -> GameState {
    let battlefield_order = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let names = Arc::new(NameRules::literal_names());
    let ctx = GameContext::new(
        "verify-reg".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "verify-reg-v1".into(),
        "verify-reg".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let seed = GameSeed::with_uniform_life(
        seats,
        active,
        cards,
        battlefield_order,
        floating,
        RulesInteger::from(life),
        CombatRules::UnrestrictedFreeForAll,
        vocab,
        names,
    );
    GameState::initialize_scheduled(GameId(1), ctx, seed, TurnStart { number: 3, step })
        .expect("initialize_scheduled")
        .into_state()
}

fn start_main_phase(
    vocab: Arc<CreatureTypeVocabulary>,
    cards: Vec<SeedCard>,
    alice_mana: Vec<(ManaType, i64)>,
) -> GameState {
    let battlefield_order = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let names = Arc::new(NameRules::literal_names());
    let ctx = GameContext::new(
        "verify-reg".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "verify-reg-v1".into(),
        "verify-reg".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let floating: Vec<FloatingMana> = alice_mana
        .into_iter()
        .map(|(mana_type, amount)| FloatingMana {
            player: ALICE,
            mana_type,
            amount: RulesInteger::from(amount),
        })
        .collect();
    let seed = GameSeed::with_uniform_life(
        vec![ALICE, BOB],
        ALICE,
        cards,
        battlefield_order,
        floating,
        RulesInteger::from(20),
        CombatRules::UnrestrictedFreeForAll,
        vocab,
        names,
    );
    GameState::initialize_scheduled(
        GameId(901),
        ctx,
        seed,
        TurnStart {
            number: 3,
            step: Step::PrecombatMain,
        },
    )
    .expect("initialize_scheduled")
    .into_state()
}

fn find_obj(game: &GameState, card: CardId) -> ObjectId {
    game.execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.card_id() == Some(card))
        .unwrap_or_else(|| panic!("missing {card:?}"))
        .id()
}

fn pass_both(mut game: GameState) -> GameState {
    for _ in 0..8 {
        if game.pending_decision().is_some() {
            break;
        }
        let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
            game.execution().window().phase()
        else {
            break;
        };
        if game.execution().window().entries().is_empty() {
            break;
        }
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: holder,
                command: GameCommand::Pass,
            })
            .expect("pass")
            .into_state();
    }
    game
}

#[test]
fn cr_613_7a_swirl_the_mists_with_static_anthem_never_collides_timestamps() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let swirl = compile_card(
            &vocab,
            "Swirl the Mists",
            Some("{2}{U}{U}"),
            "Enchantment",
            "As this enchantment enters, choose a color word.\nAll instances of color words in the text of spells and permanents are changed to the chosen color word.",
            None,
        );
        let anthem = compile_card(
            &vocab,
            "Glorious Anthem",
            Some("{1}{W}{W}"),
            "Enchantment",
            "Creatures you control get +1/+1.",
            None,
        );
        let bear = compile_card(
            &vocab,
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            Some(("2", "2")),
        );

        let mut game = start_main_phase(
            Arc::clone(&vocab),
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: swirl,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: anthem,
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: bear,
                },
            ],
            vec![(ManaType::Blue, 4)],
        );

        let swirl_id = find_obj(&game, CardId(1));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: swirl_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::Blue,
                                amount: 4.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Swirl the Mists")
            .into_state();

        game = pass_both(game);
        let dec = game
            .pending_decision()
            .expect("expected EntryChoice(ChooseColor) for Swirl the Mists")
            .clone();
        assert!(matches!(dec.frame(), RuleFrame::EntryChoice(_)));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::Reply {
                    decision: dec.id(),
                    choice: DecisionReply::EntryChoice(EntryChoice::Color(ManaType::Green)),
                },
            })
            .expect("CR 613.7a: Swirl the Mists must not trigger DuplicateTimestamp")
            .into_state();

        let eval = game
            .execution()
            .evaluated_characteristics()
            .expect("evaluated_characteristics must succeed with Swirl + Anthem on battlefield");
        let swirl_bf = find_obj(&game, CardId(1));
        let bear_bf = find_obj(&game, CardId(3));
        assert_eq!(
            game.execution()
                .window()
                .cards()
                .get(swirl_bf)
                .unwrap()
                .zone(),
            ObjectZone::Battlefield
        );
        let bear_pt = eval
            .objects
            .get(&bear_bf)
            .and_then(|o| o.power_toughness.as_ref())
            .expect("bear P/T");
        assert_eq!(bear_pt.derived.power, 3.into());
        assert_eq!(bear_pt.derived.toughness, 3.into());
    });
}

#[test]
fn cr_603_3d_mausoleum_turnkey_opponent_chooses_controller_graveyard_target() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let turnkey = compile_card(
            &vocab,
            "Mausoleum Turnkey",
            Some("{3}{B}"),
            "Creature — Ogre Rogue",
            "When this creature enters, return target creature card of an opponent's choice from your graveyard to your hand.",
            Some(("3", "2")),
        );
        let bear = compile_card(
            &vocab,
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            Some(("2", "2")),
        );

        let mut game = start_main_phase(
            Arc::clone(&vocab),
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: turnkey,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Graveyard,
                    program: bear,
                },
            ],
            vec![(ManaType::Black, 4)],
        );

        let turnkey_id = find_obj(&game, CardId(1));
        let gy_bear_id = find_obj(&game, CardId(2));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: turnkey_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::Black,
                                amount: 4.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Mausoleum Turnkey")
            .into_state();

        game = pass_both(game);
        let dec = game
            .pending_decision()
            .expect("expected TriggerTarget for Bob to choose from Alice's graveyard")
            .clone();
        assert_eq!(
            dec.chooser(),
            BOB,
            "opponent (Bob) must be the chooser for Mausoleum Turnkey's trigger"
        );
        let RuleFrame::TriggerTarget(frame) = dec.frame() else {
            panic!("expected TriggerTarget, got {:?}", dec.frame());
        };
        assert!(
            frame.domain().contains(&TargetRef::Object(gy_bear_id)),
            "domain must contain Alice's graveyard creature"
        );

        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: BOB,
                command: GameCommand::Reply {
                    decision: dec.id(),
                    choice: DecisionReply::TriggerSlotTargets {
                        slot_targets: vec![vec![TargetRef::Object(gy_bear_id)]],
                        target_division: Vec::new(),
                    },
                },
            })
            .expect("CR 603.3d: validating Bob's choice must resolve 'your graveyard' relative to trigger controller Alice")
            .into_state();

        game = pass_both(game);
        let bear_after = find_obj(&game, CardId(2));
        assert_eq!(
            game.execution()
                .window()
                .cards()
                .get(bear_after)
                .unwrap()
                .zone(),
            ObjectZone::Hand(ALICE),
            "Grizzly Bears must return from Alice's graveyard to Alice's hand"
        );
    });
}

#[test]
fn cr_115_1a_aberrant_return_requires_minimum_one_graveyard_target() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let aberrant = compile_card(
            &vocab,
            "Aberrant Return",
            Some("{4}{B}{B}"),
            "Sorcery",
            "Put one, two, or three target creature cards from graveyards onto the battlefield under your control. Each of them enters with an additional -1/-1 counter on it.",
            None,
        );
        let ProgramKind::Spell(spell) = &aberrant.kind else {
            panic!("expected Spell");
        };
        assert_eq!(
            spell.body.graveyard_target_bounds(),
            Some((1, 3)),
            "CR 115.1a: 'one, two, or three target creature cards' must require minimum 1 target"
        );

        let bear = compile_card(
            &vocab,
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            Some(("2", "2")),
        );

        let mut game = start_main_phase(
            Arc::clone(&vocab),
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: aberrant,
                },
                SeedCard {
                    card: CardId(2),
                    owner: BOB,
                    destination: ObjectDestination::Graveyard,
                    program: bear,
                },
            ],
            vec![(ManaType::Black, 6)],
        );

        let spell_id = find_obj(&game, CardId(1));
        let gy_bear_id = find_obj(&game, CardId(2));
        let pay = CastingPayment {
            mana: Some(ManaPayment {
                spend: vec![ManaSpend {
                    mana_type: ManaType::Black,
                    amount: 6.into(),
                }],
                from_lots: BTreeMap::new(),
            }),
            ..Default::default()
        };

        // Attempting to cast with 0 targets must be rejected.
        let zero_attempt = game.advance(GameInput {
            basis: game.basis().clone(),
            actor: ALICE,
            command: GameCommand::CastWithResources {
                spell: spell_id,
                target: None,
                payment: pay.clone(),
            },
        });
        assert!(
            zero_attempt.is_err(),
            "CR 115.1a: Aberrant Return must reject 0 targets"
        );

        // Casting with 1 graveyard creature target succeeds and reanimates with a -1/-1 counter.
        let mut pay_one = pay;
        pay_one.permanent_targets = vec![TargetRef::Object(gy_bear_id)];
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: spell_id,
                    target: None,
                    payment: pay_one,
                },
            })
            .expect("cast Aberrant Return with 1 target")
            .into_state();

        game = pass_both(game);
        let bear_bf = find_obj(&game, CardId(2));
        let bear_obj = game.execution().window().cards().get(bear_bf).unwrap();
        assert_eq!(bear_obj.zone(), ObjectZone::Battlefield);
        assert_eq!(bear_obj.controller(), Some(ALICE));
        assert_eq!(
            game.execution()
                .permanent_counter_count(bear_bf, CounterKind::MinusOne),
            1.into(),
            "reanimated creature must enter with a -1/-1 counter"
        );
    });
}

#[test]
fn thoughtseize_discards_only_chosen_nonland_card_not_entire_hand() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let thoughtseize = compile_card(
            &vocab,
            "Thoughtseize",
            Some("{B}"),
            "Sorcery",
            "Target player reveals their hand. You choose a nonland card from it. That player discards that card. You lose 2 life.",
            None,
        );
        let swamp = compile_card(&vocab, "Swamp", None, "Basic Land — Swamp", "", None);
        let bear = compile_card(
            &vocab,
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            Some(("2", "2")),
        );
        let elf = compile_card(
            &vocab,
            "Llanowar Elves",
            Some("{G}"),
            "Creature — Elf Druid",
            "{T}: Add {G}.",
            Some(("1", "1")),
        );

        let mut game = start_main_phase(
            Arc::clone(&vocab),
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: thoughtseize,
                },
                SeedCard {
                    card: CardId(2),
                    owner: BOB,
                    destination: ObjectDestination::Hand,
                    program: swamp,
                },
                SeedCard {
                    card: CardId(3),
                    owner: BOB,
                    destination: ObjectDestination::Hand,
                    program: bear,
                },
                SeedCard {
                    card: CardId(4),
                    owner: BOB,
                    destination: ObjectDestination::Hand,
                    program: elf,
                },
            ],
            vec![(ManaType::Black, 1)],
        );

        let ts_id = find_obj(&game, CardId(1));
        let swamp_id = find_obj(&game, CardId(2));
        let bear_id = find_obj(&game, CardId(3));
        let elf_id = find_obj(&game, CardId(4));

        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: ts_id,
                    target: Some(TargetRef::Player(BOB)),
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::Black,
                                amount: 1.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Thoughtseize")
            .into_state();

        game = pass_both(game);
        let dec = game
            .pending_decision()
            .expect("Thoughtseize must prompt Alice to choose a nonland card")
            .clone();
        let RuleFrame::PromptChoice(frame) = dec.frame() else {
            panic!("expected PromptChoice, got {:?}", dec.frame());
        };
        assert_eq!(frame.chooser, ALICE);
        let ResolvedPromptDomain::Objects { candidates, .. } = &frame.domain else {
            panic!("expected Objects domain, got {:?}", frame.domain);
        };
        assert!(
            !candidates.contains(&swamp_id),
            "land card must not be a legal nonland Thoughtseize choice"
        );
        assert!(candidates.contains(&bear_id) && candidates.contains(&elf_id));

        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::Reply {
                    decision: dec.id(),
                    choice: DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![bear_id])),
                },
            })
            .expect("reply with chosen Grizzly Bears")
            .into_state();

        assert_eq!(
            game.execution()
                .window()
                .cards()
                .get(find_obj(&game, CardId(3)))
                .unwrap()
                .zone(),
            ObjectZone::Graveyard(BOB),
            "chosen nonland card (Grizzly Bears) must be discarded"
        );
        assert_eq!(
            game.execution()
                .window()
                .cards()
                .get(find_obj(&game, CardId(2)))
                .unwrap()
                .zone(),
            ObjectZone::Hand(BOB),
            "unpicked Swamp must remain in Bob's hand"
        );
        assert_eq!(
            game.execution()
                .window()
                .cards()
                .get(find_obj(&game, CardId(4)))
                .unwrap()
                .zone(),
            ObjectZone::Hand(BOB),
            "unpicked Llanowar Elves must remain in Bob's hand"
        );
        assert_eq!(
            game.execution().life_total(ALICE),
            Some(&RulesInteger::from(18)),
            "Alice must lose 2 life from Thoughtseize"
        );
    });
}

#[test]
fn cr_202_3b_fatal_push_uses_front_face_mana_value_for_transformed_tdfc() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let fatal_push = compile_card(
            &vocab,
            "Fatal Push",
            Some("{B}"),
            "Instant",
            "Destroy target creature if it has mana value 2 or less.\nRevolt — Destroy that creature if it has mana value 4 or less instead if a permanent left the battlefield under your control this turn.",
            None,
        );
        // A transforming DFC whose front face has MV 3 ({2}{G}) and back face has no mana cost.
        let tdfc_input = CustomCardCompileInput {
            layout: "transform".to_owned(),
            rarity: "uncommon".to_owned(),
            faces: vec![
                CustomCardFaceRules {
                    name: "Front Werewolf".to_owned(),
                    mana_cost: Some("{2}{G}".to_owned()),
                    type_line: "Creature — Human Werewolf".to_owned(),
                    oracle_text: "{0}: Transform this creature.".to_owned(),
                    power: Some("2".to_owned()),
                    toughness: Some("2".to_owned()),
                    loyalty: None,
                    defense: None,
                    color_indicator: None,
                },
                CustomCardFaceRules {
                    name: "Back Werewolf".to_owned(),
                    mana_cost: None,
                    type_line: "Creature — Werewolf".to_owned(),
                    oracle_text: "".to_owned(),
                    power: Some("4".to_owned()),
                    toughness: Some("4".to_owned()),
                    loyalty: None,
                    defense: None,
                    color_indicator: Some(vec!["G".to_owned()]),
                },
            ],
            set_plugin: None,
        };
        let compiled_tdfc = compile_custom_card(&tdfc_input, &vocab);
        let tdfc = *compiled_tdfc
            .program
            .unwrap_or_else(|| panic!("compile TDFC failed: {:?}", compiled_tdfc.report));
        let sac_fodder = compile_card(
            &vocab,
            "Sacrifice Fodder",
            Some("{0}"),
            "Artifact",
            "Sacrifice this artifact: You gain 1 life.",
            None,
        );
        let transform_ab = tdfc.activated[0].id;
        let sac_ab = sac_fodder.activated[0].id;

        let mut game = start_main_phase(
            Arc::clone(&vocab),
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: fatal_push.clone(),
                },
                SeedCard {
                    card: CardId(2),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: tdfc,
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: fatal_push,
                },
                SeedCard {
                    card: CardId(4),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: sac_fodder,
                },
            ],
            vec![(ManaType::Black, 2)],
        );

        // Pass priority to Bob so Bob transforms Front Werewolf into Back Werewolf.
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::Pass,
            })
            .expect("Alice passes to Bob")
            .into_state();
        let wolf_id = find_obj(&game, CardId(2));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: BOB,
                command: GameCommand::ActivateUntargetedAbility {
                    source: wolf_id,
                    ability: transform_ab,
                    payment: None,
                },
            })
            .expect("Bob activates transform")
            .into_state();
        game = pass_both(game);
        assert!(
            game.execution()
                .window()
                .cards()
                .get(wolf_id)
                .unwrap()
                .transformed(),
            "TDFC must be transformed to its back face"
        );

        // Without Revolt, Fatal Push must NOT destroy Back Werewolf (CR 202.3b: MV is 3 > 2).
        let push1_id = find_obj(&game, CardId(1));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: push1_id,
                    target: Some(TargetRef::Object(wolf_id)),
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::Black,
                                amount: 1.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("cast first Fatal Push without Revolt")
            .into_state();
        game = pass_both(game);
        assert_eq!(
            game.execution()
                .window()
                .cards()
                .get(wolf_id)
                .unwrap()
                .zone(),
            ObjectZone::Battlefield,
            "CR 202.3b: transformed TDFC with front MV 3 must survive Fatal Push without Revolt"
        );

        // Now trigger Revolt by sacrificing Alice's artifact, then cast second Fatal Push (MV 3 <= 4).
        let fodder_id = find_obj(&game, CardId(4));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::ActivateUntargetedAbility {
                    source: fodder_id,
                    ability: sac_ab,
                    payment: None,
                },
            })
            .expect("Alice sacrifices fodder for Revolt")
            .into_state();
        game = pass_both(game);

        let push2_id = find_obj(&game, CardId(3));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: push2_id,
                    target: Some(TargetRef::Object(wolf_id)),
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::Black,
                                amount: 1.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("cast second Fatal Push with Revolt")
            .into_state();
        game = pass_both(game);
        assert_eq!(
            game.execution()
                .window()
                .cards()
                .get(find_obj(&game, CardId(2)))
                .unwrap()
                .zone(),
            ObjectZone::Graveyard(BOB),
            "with Revolt enabled, Fatal Push must destroy transformed TDFC with front MV 3 <= 4"
        );
    });
}

#[test]
fn orcish_bowmasters_does_not_trigger_on_first_draw_step_card_after_upkeep_draw() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let bowmasters = compile_card(
            &vocab,
            "Orcish Bowmasters",
            Some("{1}{B}"),
            "Creature — Orc Archer",
            "Flash\nWhen this creature enters and whenever an opponent draws a card except the first one they draw in each of their draw steps, this creature deals 1 damage to any target. Then amass Orcs 1.",
            Some(("1", "1")),
        );
        let draw_instant = compile_card(
            &vocab,
            "Quick Draw",
            Some("{U}"),
            "Instant",
            "Draw a card.",
            None,
        );
        let island = compile_card(&vocab, "Island", None, "Basic Land — Island", "", None);

        let cards = vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bowmasters,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: draw_instant,
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: island.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: island,
            },
        ];
        let battlefield_order = vec![CardId(1)];
        let names = Arc::new(NameRules::literal_names());
        let ctx = GameContext::new(
            "verify-bowmasters".into(),
            vocab.rules_revision().into(),
            "0000000000000000000000000000000000000000000000000000000000000000".into(),
            "verify-bowmasters-v1".into(),
            "verify-bowmasters".into(),
            vocab.id(),
            names.id(),
        )
        .expect("context");
        let seed = GameSeed::with_uniform_life(
            vec![ALICE, BOB],
            BOB,
            cards,
            battlefield_order,
            vec![FloatingMana {
                player: BOB,
                mana_type: ManaType::Blue,
                amount: 1.into(),
            }],
            RulesInteger::from(20),
            CombatRules::UnrestrictedFreeForAll,
            Arc::clone(&vocab),
            names,
        );
        let mut game = GameState::initialize_scheduled(
            GameId(902),
            ctx,
            seed,
            TurnStart {
                number: 3,
                step: Step::Upkeep,
            },
        )
        .expect("init upkeep")
        .into_state();

        // In Bob's Upkeep, Bob casts Quick Draw -> draws a card -> Bowmasters MUST trigger once.
        let spell_id = find_obj(&game, CardId(2));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: BOB,
                command: GameCommand::CastWithResources {
                    spell: spell_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::Blue,
                                amount: 1.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("Bob casts Quick Draw in upkeep")
            .into_state();
        game = pass_both(game);

        // Bowmasters trigger should now prompt Alice for a target.
        let dec = game
            .pending_decision()
            .expect("Bowmasters must trigger on upkeep draw")
            .clone();
        assert!(matches!(dec.frame(), RuleFrame::TriggerTarget(_)));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::Reply {
                    decision: dec.id(),
                    choice: DecisionReply::TriggerTarget(TargetRef::Player(BOB)),
                },
            })
            .expect("Alice targets Bob with Bowmasters trigger")
            .into_state();
        game = pass_both(game);
        assert_eq!(
            game.execution().life_total(BOB),
            Some(&RulesInteger::from(19)),
            "Bowmasters upkeep trigger must deal 1 damage to Bob"
        );

        // Pass priority out of Upkeep -> enter Bob's Draw step and perform Bob's first draw-step draw.
        for _ in 0..4 {
            if game.turn().map(|t| t.position().step) == Some(Step::Draw) {
                break;
            }
            let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
                game.execution().window().phase()
            else {
                break;
            };
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: holder,
                    command: GameCommand::Pass,
                })
                .expect("advance to Draw step")
                .into_state();
        }
        assert_eq!(game.turn().map(|t| t.position().step), Some(Step::Draw));
        assert!(
            game.pending_decision().is_none(),
            "Bowmasters MUST NOT trigger on Bob's first draw-step draw even after an upkeep draw"
        );
        assert!(
            game.execution().window().entries().is_empty(),
            "stack must be empty after Bob's first regular draw-step draw"
        );
        assert_eq!(
            game.execution().life_total(BOB),
            Some(&RulesInteger::from(19))
        );
    });
}

#[test]
fn extinction_event_exiles_creatures_matching_chosen_odd_or_even_parity() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let extinction = compile_card(
            &vocab,
            "Extinction Event",
            Some("{3}{B}"),
            "Sorcery",
            "Choose odd or even. Exile each creature with mana value of the chosen quality.",
            None,
        );
        let mv0 = compile_card(
            &vocab,
            "Ornithopter",
            Some("{0}"),
            "Artifact Creature — Thopter",
            "Flying",
            Some(("0", "2")),
        );
        let mv1 = compile_card(
            &vocab,
            "Llanowar Elves",
            Some("{G}"),
            "Creature — Elf Druid",
            "{T}: Add {G}.",
            Some(("1", "1")),
        );
        let mv2 = compile_card(
            &vocab,
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            Some(("2", "2")),
        );
        let mv3 = compile_card(
            &vocab,
            "Alpine Grizzly",
            Some("{2}{G}"),
            "Creature — Bear",
            "",
            Some(("4", "2")),
        );

        let run_case = |choose_idx: u8| -> [ObjectZone; 4] {
            let mut game = start_main_phase(
                Arc::clone(&vocab),
                vec![
                    SeedCard {
                        card: CardId(1),
                        owner: ALICE,
                        destination: ObjectDestination::Hand,
                        program: extinction.clone(),
                    },
                    SeedCard {
                        card: CardId(2),
                        owner: BOB,
                        destination: ObjectDestination::Battlefield { controller: BOB },
                        program: mv0.clone(),
                    },
                    SeedCard {
                        card: CardId(3),
                        owner: BOB,
                        destination: ObjectDestination::Battlefield { controller: BOB },
                        program: mv1.clone(),
                    },
                    SeedCard {
                        card: CardId(4),
                        owner: BOB,
                        destination: ObjectDestination::Battlefield { controller: BOB },
                        program: mv2.clone(),
                    },
                    SeedCard {
                        card: CardId(5),
                        owner: BOB,
                        destination: ObjectDestination::Battlefield { controller: BOB },
                        program: mv3.clone(),
                    },
                ],
                vec![(ManaType::Black, 4)],
            );
            let spell_id = find_obj(&game, CardId(1));
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: ALICE,
                    command: GameCommand::CastWithResources {
                        spell: spell_id,
                        target: None,
                        payment: CastingPayment {
                            mana: Some(ManaPayment {
                                spend: vec![ManaSpend {
                                    mana_type: ManaType::Black,
                                    amount: 4.into(),
                                }],
                                from_lots: BTreeMap::new(),
                            }),
                            ..Default::default()
                        },
                    },
                })
                .expect("cast Extinction Event")
                .into_state();
            game = pass_both(game);
            let dec = game
                .pending_decision()
                .expect("Extinction Event must prompt Odd/Even")
                .clone();
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: ALICE,
                    command: GameCommand::Reply {
                        decision: dec.id(),
                        choice: DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![
                            choose_idx,
                        ])),
                    },
                })
                .expect("reply Odd/Even")
                .into_state();
            [CardId(2), CardId(3), CardId(4), CardId(5)].map(|cid| {
                game.execution()
                    .window()
                    .cards()
                    .get(find_obj(&game, cid))
                    .unwrap()
                    .zone()
            })
        };

        // Option 0 = Odd: MV 1 & MV 3 exiled; MV 0 & MV 2 survive.
        let odd_zones = run_case(0);
        assert_eq!(
            odd_zones,
            [
                ObjectZone::Battlefield,
                ObjectZone::Exile,
                ObjectZone::Battlefield,
                ObjectZone::Exile,
            ],
            "Choosing Odd must exile MV 1 & MV 3 and spare MV 0 & MV 2"
        );

        // Option 1 = Even: MV 0 (0 is even!) & MV 2 exiled; MV 1 & MV 3 survive.
        let even_zones = run_case(1);
        assert_eq!(
            even_zones,
            [
                ObjectZone::Exile,
                ObjectZone::Battlefield,
                ObjectZone::Exile,
                ObjectZone::Battlefield,
            ],
            "Choosing Even must exile MV 0 & MV 2 and spare MV 1 & MV 3"
        );
    });
}

#[test]
fn cr_122_5_counter_move_does_not_remove_counters_when_placement_prohibited() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let black_panther = compile_card(
            &vocab,
            "Black Panther, Wakandan King",
            Some("{G}{W}"),
            "Legendary Creature — Human Noble Hero",
            "First strike\nSurvey the Realm — Whenever Black Panther or another creature you control enters, put a +1/+1 counter on target land you control.\nMine Vibranium — {3}: Move all +1/+1 counters from target land you control onto target creature. If one or more +1/+1 counters are moved this way, you gain that much life and draw a card.",
            Some(("2", "2")),
        );
        let forest = compile_card(&vocab, "Forest", None, "Basic Land — Forest", "", None);
        let bear = compile_card(
            &vocab,
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            Some(("2", "2")),
        );
        let solemnity = compile_card(
            &vocab,
            "Solemnity",
            Some("{2}{W}"),
            "Enchantment",
            "Players can't get counters.\nCounters can't be put on artifacts, creatures, enchantments, or lands.",
            None,
        );
        let plains = compile_card(&vocab, "Plains", None, "Basic Land — Plains", "", None);

        let move_ab = black_panther.activated[0].id;
        let mut game = start_main_phase(
            Arc::clone(&vocab),
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: black_panther,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: forest,
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: bear,
                },
                SeedCard {
                    card: CardId(4),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: solemnity,
                },
                SeedCard {
                    card: CardId(5),
                    owner: ALICE,
                    destination: ObjectDestination::LibraryTop,
                    program: plains,
                },
            ],
            vec![(ManaType::Green, 2), (ManaType::White, 6)],
        );

        let bp_id = find_obj(&game, CardId(1));
        let forest_id = find_obj(&game, CardId(2));
        let bear_hand_id = find_obj(&game, CardId(3));
        let sol_id = find_obj(&game, CardId(4));

        // Cast Grizzly Bears so Black Panther's Survey the Realm puts a +1/+1 counter on Forest.
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: bear_hand_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::Green,
                                amount: 2.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("Alice casts Grizzly Bears")
            .into_state();
        game = pass_both(game);
        let dec = game
            .pending_decision()
            .expect("Black Panther ETB trigger must prompt target land")
            .clone();
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::Reply {
                    decision: dec.id(),
                    choice: DecisionReply::TriggerTarget(TargetRef::Object(forest_id)),
                },
            })
            .expect("target Forest with Black Panther trigger")
            .into_state();
        game = pass_both(game);
        let bear_id = find_obj(&game, CardId(3));
        assert_eq!(
            game.execution()
                .permanent_counter_count(forest_id, CounterKind::PlusOne),
            1.into(),
            "Forest must start with 1 +1/+1 counter from Black Panther's trigger"
        );

        // Cast Solemnity so counters can't be put on creatures.
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: sol_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::White,
                                amount: 3.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Solemnity")
            .into_state();
        game = pass_both(game);

        // Activate Black Panther's {3} move ability targeting Forest and Grizzly Bears.
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::ActivateSlotTargets {
                    source: bp_id,
                    ability: move_ab,
                    slot_targets: vec![
                        vec![TargetRef::Object(forest_id)],
                        vec![TargetRef::Object(bear_id)],
                    ],
                    payment: Some(ManaPayment {
                        spend: vec![ManaSpend {
                            mana_type: ManaType::White,
                            amount: 3.into(),
                        }],
                        from_lots: BTreeMap::new(),
                    }),
                },
            })
            .expect("activate Black Panther move counters")
            .into_state();
        game = pass_both(game);

        // CR 122.5: Since Solemnity prevents placing counters on Grizzly Bears, Forest MUST keep
        // its +1/+1 counter, Grizzly Bears gets 0 counters, Alice gains 0 life, and draws 0 cards.
        assert_eq!(
            game.execution()
                .permanent_counter_count(forest_id, CounterKind::PlusOne),
            1.into(),
            "CR 122.5: Forest must retain its counter when placement on destination is prohibited"
        );
        assert_eq!(
            game.execution()
                .permanent_counter_count(bear_id, CounterKind::PlusOne),
            0.into(),
            "Grizzly Bears must receive 0 counters under Solemnity"
        );
        assert_eq!(
            game.execution().life_total(ALICE),
            Some(&RulesInteger::from(20)),
            "Alice must not gain life when 0 counters were moved"
        );
        assert!(
            game.execution()
                .window()
                .cards()
                .iter()
                .all(|o| o.zone() != ObjectZone::Hand(ALICE)),
            "Alice must not draw a card when 0 counters were moved"
        );
    });
}

// ============================================================================
// Deep Audit Campaign — 6 Step-3 `silent-demotion` Systemic Root-Cause Locks
// ============================================================================

#[test]
fn swallow_whole_puts_counters_on_cost_tapped_creature_not_exiled_target() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let swallow = compile_card(
            &vocab,
            "Swallow Whole",
            Some("{W}"),
            "Sorcery",
            "As an additional cost to cast this spell, tap an untapped creature you control.\nExile target tapped creature. Put a +1/+1 counter on the creature tapped to pay this spell's additional cost.",
            None,
        );
        let bears = compile_card(
            &vocab,
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            Some(("2", "2")),
        );
        let target_creature = compile_card(
            &vocab,
            "Hill Giant",
            Some("{3}{R}"),
            "Creature — Giant",
            "",
            Some(("3", "3")),
        );

        let mut game = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: swallow,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: bears,
                },
                SeedCard {
                    card: CardId(3),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: target_creature,
                },
            ],
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::White,
                amount: 1.into(),
            }],
            20,
            Step::PrecombatMain,
        );
        let swallow_id = find_obj(&game, CardId(1));
        let bear_id = find_obj(&game, CardId(2));
        let giant_id = find_obj(&game, CardId(3));
        game.seed_permanent_tapped(giant_id, true)
            .expect("tap Hill Giant");

        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: swallow_id,
                    target: Some(TargetRef::Object(giant_id)),
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::White,
                                amount: 1.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        objects: vec![CastResource::ExtraCost(bear_id)],
                        ..Default::default()
                    },
                },
            })
            .expect("cast Swallow Whole tapping Grizzly Bears")
            .into_state();
        game = pass_both(game);

        assert_eq!(
            game.execution()
                .window()
                .cards()
                .get(find_obj(&game, CardId(3)))
                .unwrap()
                .zone(),
            ObjectZone::Exile,
            "Hill Giant must be exiled by Swallow Whole"
        );
        assert_eq!(
            game.execution()
                .permanent_counter_count(bear_id, CounterKind::PlusOne),
            1.into(),
            "Grizzly Bears (cost-tapped creature) must receive the +1/+1 counter, not the exiled target!"
        );
    });
}

#[test]
fn gideons_triumph_with_gideon_still_requires_attacked_or_blocked_this_turn() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let triumph = compile_card(
            &vocab,
            "Gideon's Triumph",
            Some("{1}{W}"),
            "Instant",
            "Target opponent sacrifices a creature that attacked or blocked this turn. If you control a Gideon planeswalker, that player sacrifices two of those creatures instead.",
            None,
        );
        let gideon = *compile_custom_card(
            &CustomCardCompileInput {
                layout: "normal".to_owned(),
                rarity: "mythic".to_owned(),
                faces: vec![CustomCardFaceRules {
                    name: "Gideon Jura".to_owned(),
                    mana_cost: Some("{3}{W}{W}".to_owned()),
                    type_line: "Legendary Planeswalker — Gideon".to_owned(),
                    oracle_text: "".to_owned(),
                    power: None,
                    toughness: None,
                    loyalty: Some("6".to_owned()),
                    defense: None,
                    color_indicator: None,
                }],
                set_plugin: None,
            },
            &vocab,
        )
        .program
        .expect("compile Gideon Jura");
        let bears = compile_card(
            &vocab,
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            Some(("2", "2")),
        );

        // Bob has 2 creatures on the battlefield, NEITHER of which attacked or blocked this turn.
        // Alice controls Gideon Jura. Casting Gideon's Triumph must NOT force Bob to sacrifice
        // creatures that did not attack or block this turn!
        let mut game = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: triumph,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: gideon,
                },
                SeedCard {
                    card: CardId(3),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: bears.clone(),
                },
                SeedCard {
                    card: CardId(4),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: bears,
                },
            ],
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::White,
                amount: 2.into(),
            }],
            20,
            Step::PrecombatMain,
        );
        let triumph_id = find_obj(&game, CardId(1));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: triumph_id,
                    target: Some(TargetRef::Player(BOB)),
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::White,
                                amount: 2.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Gideon's Triumph")
            .into_state();
        game = pass_both(game);

        assert_eq!(
            game.execution()
                .window()
                .cards()
                .get(find_obj(&game, CardId(3)))
                .unwrap()
                .zone(),
            ObjectZone::Battlefield,
            "Bob's non-attacking/non-blocking Bear 1 must NOT be sacrificed even when Alice controls a Gideon"
        );
        assert_eq!(
            game.execution()
                .window()
                .cards()
                .get(find_obj(&game, CardId(4)))
                .unwrap()
                .zone(),
            ObjectZone::Battlefield,
            "Bob's non-attacking/non-blocking Bear 2 must NOT be sacrificed even when Alice controls a Gideon"
        );
    });
}

#[test]
fn white_plume_adventurer_without_completed_dungeon_untaps_only_one_creature() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let wpa = compile_card(
            &vocab,
            "White Plume Adventurer",
            Some("{2}{W}"),
            "Creature — Orc Cleric",
            "At the beginning of each opponent's upkeep, untap a creature you control. If you've completed a dungeon, untap all creatures you control instead.",
            Some(("3", "3")),
        );
        let bears = compile_card(
            &vocab,
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            Some(("2", "2")),
        );

        let mut game = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            BOB,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: wpa,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: bears.clone(),
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: bears,
                },
            ],
            vec![],
            20,
            Step::Untap,
        );
        let wpa_id = find_obj(&game, CardId(1));
        let bear1_id = find_obj(&game, CardId(2));
        let bear2_id = find_obj(&game, CardId(3));
        game.seed_permanent_tapped(wpa_id, true).unwrap();
        game.seed_permanent_tapped(bear1_id, true).unwrap();
        game.seed_permanent_tapped(bear2_id, true).unwrap();

        // Advance into Bob's Upkeep -> White Plume Adventurer triggers.
        game = pass_both(game);
        assert!(
            !game.execution().window().entries().is_empty(),
            "White Plume Adventurer upkeep trigger must be on the stack"
        );
        // Resolve the trigger -> without a completed dungeon, Alice MUST be prompted to choose 1 creature!
        game = pass_both(game);
        let dec = game
            .pending_decision()
            .expect("White Plume Adventurer must prompt Alice to choose ONE creature to untap")
            .clone();
        let reply = match dec.frame() {
            RuleFrame::PromptChoice(_) => DecisionReply::PromptChoice(
                spellwake_engine::toolbox::PromptChoiceReply::Objects(vec![bear1_id]),
            ),
            RuleFrame::ResolutionSelect(_) => DecisionReply::SelectResolution(vec![bear1_id]),
            other => panic!("Unexpected choice frame for White Plume Adventurer: {other:?}"),
        };
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::Reply {
                    decision: dec.id(),
                    choice: reply,
                },
            })
            .expect("choose Bear 1 to untap")
            .into_state();

        assert_eq!(
            game.execution()
                .window()
                .cards()
                .get(bear1_id)
                .unwrap()
                .tapped(),
            Some(false),
            "Chosen Bear 1 must untap"
        );
        assert_eq!(
            game.execution()
                .window()
                .cards()
                .get(bear2_id)
                .unwrap()
                .tapped(),
            Some(true),
            "Unchosen Bear 2 must stay tapped (not untap all!)"
        );
        assert_eq!(
            game.execution()
                .window()
                .cards()
                .get(wpa_id)
                .unwrap()
                .tapped(),
            Some(true),
            "Unchosen White Plume Adventurer must stay tapped"
        );
    });
}

#[test]
fn behind_the_mask_with_collect_evidence_still_animates_artifact_into_1_1_artifact_creature() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let btm = compile_card(
            &vocab,
            "Behind the Mask",
            Some("{U}"),
            "Instant",
            "As an additional cost to cast this spell, you may collect evidence 6.\nUntil end of turn, target artifact or creature becomes an artifact creature with base power and toughness 4/3. If evidence was collected, it has base power and toughness 1/1 instead.",
            None,
        );
        let sol_ring = compile_card(
            &vocab,
            "Sol Ring",
            Some("{1}"),
            "Artifact",
            "{T}: Add {C}{C}.",
            None,
        );
        let big_card = compile_card(
            &vocab,
            "Colossal Dreadmaw",
            Some("{4}{G}{G}"),
            "Creature — Dinosaur",
            "Trample",
            Some(("6", "6")),
        );

        let mut game = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: btm,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: sol_ring,
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Graveyard,
                    program: big_card,
                },
            ],
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::Blue,
                amount: 1.into(),
            }],
            20,
            Step::PrecombatMain,
        );
        let btm_id = find_obj(&game, CardId(1));
        let ring_id = find_obj(&game, CardId(2));
        let maw_id = find_obj(&game, CardId(3));

        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: btm_id,
                    target: Some(TargetRef::Object(ring_id)),
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::Blue,
                                amount: 1.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        additional: BTreeMap::from([(0usize, RulesInteger::from(1))]),
                        objects: vec![CastResource::ExtraCost(maw_id)],
                        ..Default::default()
                    },
                },
            })
            .expect("cast Behind the Mask collecting evidence 6 on Sol Ring")
            .into_state();
        game = pass_both(game);

        let eval = game.execution().evaluated_characteristics().expect("eval");
        let ring_view = eval.get(ring_id).expect("Sol Ring view");
        assert!(
            ring_view.is_creature(),
            "CR 208.3: Behind the Mask with collect evidence MUST still turn Sol Ring into an Artifact Creature!"
        );
        let pt = ring_view
            .power_toughness
            .as_ref()
            .expect("animated Sol Ring must have P/T");
        assert_eq!(pt.derived.power, RulesInteger::from(1));
        assert_eq!(pt.derived.toughness, RulesInteger::from(1));
    });
}

#[test]
fn mirror_sheen_can_copy_spell_targeting_controller_but_rejects_spell_targeting_opponent() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let mirror_sheen = compile_card(
            &vocab,
            "Mirror Sheen",
            Some("{1}{U/R}{U/R}"),
            "Enchantment",
            "{1}{U/R}{U/R}: Copy target instant or sorcery spell that targets you. You may choose new targets for the copy.",
            None,
        );
        let bolt = compile_card(
            &vocab,
            "Lightning Bolt",
            Some("{R}"),
            "Instant",
            "Lightning Bolt deals 3 damage to any target.",
            None,
        );
        let copy_ab = mirror_sheen.activated[0].id;

        let mut game = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: mirror_sheen,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: bolt.clone(),
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: bolt,
                },
            ],
            vec![
                FloatingMana {
                    player: ALICE,
                    mana_type: ManaType::Red,
                    amount: 5.into(),
                },
                FloatingMana {
                    player: ALICE,
                    mana_type: ManaType::Blue,
                    amount: 4.into(),
                },
            ],
            20,
            Step::PrecombatMain,
        );
        let sheen_id = find_obj(&game, CardId(1));
        let bolt_at_bob = find_obj(&game, CardId(2));
        let bolt_at_alice = find_obj(&game, CardId(3));

        // 1. Cast Lightning Bolt targeting BOB (opponent). Mirror Sheen MUST REJECT targeting it!
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: bolt_at_bob,
                    target: Some(TargetRef::Player(BOB)),
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::Red,
                                amount: 1.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Bolt at Bob")
            .into_state();
        let bolt_bob_entry = game.execution().window().entries().last().unwrap().id();
        let illegal = game.advance(GameInput {
            basis: game.basis().clone(),
            actor: ALICE,
            command: GameCommand::ActivateAbility {
                source: sheen_id,
                ability: copy_ab,
                target: TargetRef::Stack(bolt_bob_entry),
                payment: Some(ManaPayment {
                    spend: vec![ManaSpend {
                        mana_type: ManaType::Blue,
                        amount: 3.into(),
                    }],
                    from_lots: BTreeMap::new(),
                }),
            },
        });
        assert!(
            illegal.is_err(),
            "Mirror Sheen MUST reject targeting a spell that targets Bob instead of Alice!"
        );

        // 2. Now cast Lightning Bolt targeting ALICE ("you"). Mirror Sheen MUST ACCEPT it!
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: bolt_at_alice,
                    target: Some(TargetRef::Player(ALICE)),
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::Red,
                                amount: 1.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Bolt at Alice")
            .into_state();
        let bolt_alice_entry = game.execution().window().entries().last().unwrap().id();
        let legal = game.advance(GameInput {
            basis: game.basis().clone(),
            actor: ALICE,
            command: GameCommand::ActivateAbility {
                source: sheen_id,
                ability: copy_ab,
                target: TargetRef::Stack(bolt_alice_entry),
                payment: Some(ManaPayment {
                    spend: vec![ManaSpend {
                        mana_type: ManaType::Blue,
                        amount: 3.into(),
                    }],
                    from_lots: BTreeMap::new(),
                }),
            },
        });
        assert!(
            legal.is_ok(),
            "Mirror Sheen MUST accept targeting a spell that targets Alice ('you'): {:?}",
            legal.err()
        );
    });
}

#[test]
fn devouring_greed_counts_sacrificed_cast_cost_spirits_for_life_drain() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let greed = compile_card(
            &vocab,
            "Devouring Greed",
            Some("{2}{B}{B}"),
            "Sorcery — Arcane",
            "As an additional cost to cast this spell, you may sacrifice any number of Spirits.\nTarget player loses 2 life plus 2 life for each Spirit sacrificed this way. You gain that much life.",
            None,
        );
        let spirit = compile_card(
            &vocab,
            "Kami of False Hope",
            Some("{W}"),
            "Creature — Spirit",
            "",
            Some(("1", "1")),
        );

        let mut game = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: greed,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: spirit.clone(),
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: spirit,
                },
            ],
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::Black,
                amount: 4.into(),
            }],
            20,
            Step::PrecombatMain,
        );
        let greed_id = find_obj(&game, CardId(1));
        let sp1_id = find_obj(&game, CardId(2));
        let sp2_id = find_obj(&game, CardId(3));

        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: greed_id,
                    target: Some(TargetRef::Player(BOB)),
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::Black,
                                amount: 4.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        chosen_x: Some(2.into()),
                        additional: BTreeMap::from([(0usize, RulesInteger::from(1))]),
                        objects: vec![
                            CastResource::ExtraCost(sp1_id),
                            CastResource::ExtraCost(sp2_id),
                        ],
                        ..Default::default()
                    },
                },
            })
            .expect("cast Devouring Greed sacrificing 2 Spirits")
            .into_state();
        game = pass_both(game);

        // 2 + 2*2 = 6 life drained!
        assert_eq!(
            game.execution().life_total(BOB),
            Some(&RulesInteger::from(14)),
            "Bob must lose 2 + 2*2 = 6 life (20 -> 14) when 2 Spirits are sacrificed to Devouring Greed"
        );
        assert_eq!(
            game.execution().life_total(ALICE),
            Some(&RulesInteger::from(26)),
            "Alice must gain 6 life (20 -> 26) from Devouring Greed"
        );
    });
}

// ============================================================================
// Deep Audit Campaign — Step 5 Newly Discovered Systemic Engine & Compiler Locks
// ============================================================================

#[test]
fn rielle_draws_matching_discard_count_via_trigger_event_count() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let rielle = compile_card(
            &vocab,
            "Rielle, the Everwise",
            Some("{1}{U}{R}"),
            "Legendary Creature — Human Wizard",
            "Rielle gets +1/+0 for each instant and sorcery card in your graveyard.\nWhenever you discard one or more cards for the first time each turn, draw that many cards.",
            Some(("0", "3")),
        );
        let looting = compile_card(
            &vocab,
            "Faithless Looting",
            Some("{R}"),
            "Sorcery",
            "Draw two cards, then discard two cards.",
            None,
        );
        let island = compile_card(&vocab, "Island", None, "Basic Land — Island", "", None);

        let mut cards = vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: rielle,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: looting,
            },
        ];
        for i in 3..=8 {
            cards.push(SeedCard {
                card: CardId(i),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: island.clone(),
            });
        }
        let mut game = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            cards,
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::Red,
                amount: 1.into(),
            }],
            20,
            Step::PrecombatMain,
        );
        let looting_id = find_obj(&game, CardId(2));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: looting_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::Red,
                                amount: 1.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Faithless Looting")
            .into_state();
        game = pass_both(game);
        // Answer discard-2 choice with the 2 Islands just drawn.
        if let Some(dec) = game.pending_decision().cloned() {
            let hand_ids: Vec<ObjectId> = game
                .execution()
                .window()
                .cards()
                .iter()
                .filter(|o| o.zone() == ObjectZone::Hand(ALICE))
                .map(|o| o.id())
                .take(2)
                .collect();
            let reply = match dec.frame() {
                RuleFrame::PromptChoice(_) => {
                    DecisionReply::PromptChoice(PromptChoiceReply::Objects(hand_ids))
                }
                RuleFrame::ResolutionSelect(_) => DecisionReply::SelectResolution(hand_ids),
                other => panic!("unexpected discard decision: {other:?}"),
            };
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: ALICE,
                    command: GameCommand::Reply {
                        decision: dec.id(),
                        choice: reply,
                    },
                })
                .expect("discard 2 cards")
                .into_state();
        }
        // Resolve Rielle's triggered ability -> must draw 2 cards (not 0!).
        game = pass_both(game);
        let hand_count = game
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|o| o.zone() == ObjectZone::Hand(ALICE))
            .count();
        assert_eq!(
            hand_count, 2,
            "Rielle, the Everwise must draw 2 cards (TriggerEventCount) when 2 cards are discarded, not 0!"
        );
    });
}

#[test]
fn mythos_of_illuna_preserves_rg_granted_fight_trigger_in_instead_branch() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let mythos = compile_card(
            &vocab,
            "Mythos of Illuna",
            Some("{2}{U}{U}"),
            "Sorcery",
            "Create a token that's a copy of target permanent. If {R}{G} was spent to cast this spell, instead create a token that's a copy of that permanent, except the token has \"When this token enters, if it's a creature, it fights up to one target creature you don't control.\"",
            None,
        );
        let is_multi_target = matches!(
            &mythos.kind,
            spellwake_engine::program::ProgramKind::Spell(sp)
                if matches!(*sp.body.target, spellwake_engine::program::BodyTarget::MultiTarget(_))
        );
        let mythos_target_dbg = match &mythos.kind {
            spellwake_engine::program::ProgramKind::Spell(sp) => format!("{:?}", sp.body.target),
            _ => String::new(),
        };
        assert_ne!(
            mythos_target_dbg, "None",
            "Mythos of Illuna MUST have a target (not BodyTarget::None): {mythos:#?}"
        );
        let beast = compile_card(
            &vocab,
            "Ravenous Baloth Test",
            Some("{2}{G}{G}"),
            "Creature — Beast",
            "",
            Some(("4", "4")),
        );
        let bear = compile_card(
            &vocab,
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            Some(("2", "2")),
        );
        let mut game = start_main_phase(
            Arc::clone(&vocab),
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: beast,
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
                    program: mythos,
                },
            ],
            vec![
                (ManaType::Blue, 2),
                (ManaType::Red, 1),
                (ManaType::Green, 1),
            ],
        );
        let beast_id = find_obj(&game, CardId(1));
        let bear_id = find_obj(&game, CardId(2));
        let mythos_id = find_obj(&game, CardId(3));
        let mut payment = CastingPayment {
            mana: Some(ManaPayment {
                spend: vec![
                    ManaSpend {
                        mana_type: ManaType::Blue,
                        amount: 2.into(),
                    },
                    ManaSpend {
                        mana_type: ManaType::Red,
                        amount: 1.into(),
                    },
                    ManaSpend {
                        mana_type: ManaType::Green,
                        amount: 1.into(),
                    },
                ],
                from_lots: BTreeMap::new(),
            }),
            ..Default::default()
        };
        let cast_target = if is_multi_target {
            payment.slot_targets = vec![vec![TargetRef::Object(beast_id)]];
            None
        } else {
            Some(TargetRef::Object(beast_id))
        };
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: mythos_id,
                    target: cast_target,
                    payment,
                },
            })
            .unwrap_or_else(|e| panic!("cast Mythos of Illuna (target={mythos_target_dbg}): {e:?}"))
            .into_state();
        game = pass_both(game);
        let dec = game
            .pending_decision()
            .expect("Mythos of Illuna {R}{G} token copy must trigger granted Fight ETB!")
            .clone();
        let reply = match dec.frame() {
            RuleFrame::TriggerTarget(t) => {
                if t.permanent_target_bounds().is_some() {
                    DecisionReply::TriggerPermanentTargets(vec![TargetRef::Object(bear_id)])
                } else {
                    DecisionReply::TriggerTarget(TargetRef::Object(bear_id))
                }
            }
            other => panic!("expected granted Fight TriggerTarget, got {other:?}"),
        };
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: dec.chooser(),
                command: GameCommand::Reply {
                    decision: dec.id(),
                    choice: reply,
                },
            })
            .expect("target Bob's Bear with granted Fight ETB")
            .into_state();
        game = pass_both(game);
        let bob_bears_alive = game
            .execution()
            .window()
            .cards()
            .iter()
            .any(|o| o.card_id() == Some(CardId(2)) && o.zone() == ObjectZone::Battlefield);
        assert!(
            !bob_bears_alive,
            "Mythos of Illuna {{R}}{{G}} token's granted Fight trigger must kill Bob's 2/2 Bear!"
        );
    });
}

#[test]
fn cr_614_16_doubling_season_alone_does_not_double_saga_precombat_main_lore_counter() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let doubling_season = compile_card(
            &vocab,
            "Doubling Season",
            Some("{4}{G}"),
            "Enchantment",
            "If an effect would create one or more tokens under your control, it creates twice that many of those tokens instead.\nIf an effect would put one or more counters on a permanent you control, it puts twice that many of those counters on that permanent instead.",
            None,
        );
        let saga = compile_card(
            &vocab,
            "The Eldest Reborn",
            Some("{4}{B}"),
            "Enchantment — Saga",
            "(As this Saga enters and after your draw step, add a lore counter. Sacrifice after III.)\nI — Each opponent sacrifices a creature or planeswalker.\nII — Each opponent discards a card.\nIII — Put target creature or planeswalker card from a graveyard onto the battlefield under your control.",
            None,
        );
        let island = compile_card(&vocab, "Island", None, "Basic Land — Island", "", None);

        // Start in Alice's Draw step with Doubling Season + Saga (at 1 lore counter) already on
        // the battlefield. Advancing to PrecombatMain adds 1 TBA lore counter (NOT an effect!):
        // under CR 614.16 / 714.3c, Doubling Season alone MUST NOT double it (1 -> 2, NOT 3!).
        let mut game = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: doubling_season,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: saga,
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::LibraryTop,
                    program: island,
                },
            ],
            vec![],
            20,
            Step::Draw,
        );
        let saga_id = find_obj(&game, CardId(2));
        game.seed_permanent_counter(saga_id, CounterKind::Lore, 1.into())
            .expect("seed 1 lore counter");
        // Pass through Draw step (empty stack) into PrecombatMain -> TBA puts 1 lore counter on Saga.
        for _ in 0..4 {
            if game.turn().map(|t| t.position().step) == Some(Step::PrecombatMain) {
                break;
            }
            let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
                game.execution().window().phase()
            else {
                break;
            };
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: holder,
                    command: GameCommand::Pass,
                })
                .expect("advance from Draw to PrecombatMain")
                .into_state();
        }
        assert_eq!(
            game.turn().map(|t| t.position().step),
            Some(Step::PrecombatMain),
            "should have advanced into PrecombatMain"
        );
        let lore = game
            .execution()
            .permanent_counter_count(saga_id, CounterKind::Lore);
        assert_eq!(
            lore,
            RulesInteger::from(2),
            "CR 614.16 / 715.3c: Doubling Season alone must NOT double a Saga's non-effect precombat main TBA lore counter (1 + 1 = 2, not 3)!"
        );

        // Part 2: Doubling Season + opposing Vorinclex on a Saga's 1-lore-counter TBA:
        // Vorinclex halves 1 -> floor(1/2) = 0, so Doubling Season NEVER sees a positive
        // counter placement and must NOT turn it into 1! Saga stays at 1 lore counter.
        let vorinclex = compile_card(
            &vocab,
            "Vorinclex, Monstrous Raider",
            Some("{4}{G}{G}"),
            "Legendary Creature — Phyrexian Praetor",
            "Trample, haste\nIf you would put one or more counters on a permanent or player, put twice that many of each of those kinds of counters on that permanent or player instead.\nIf an opponent would put one or more counters on a permanent or player, they put half that many of each of those kinds of counters on that permanent or player instead, rounded down.",
            Some(("6", "6")),
        );
        let mut game2 = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: compile_card(
                        &vocab,
                        "Doubling Season",
                        Some("{4}{G}"),
                        "Enchantment",
                        "If an effect would create one or more tokens under your control, it creates twice that many of those tokens instead.\nIf an effect would put one or more counters on a permanent you control, it puts twice that many of those counters on that permanent instead.",
                        None,
                    ),
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: compile_card(
                        &vocab,
                        "The Eldest Reborn",
                        Some("{4}{B}"),
                        "Enchantment — Saga",
                        "(As this Saga enters and after your draw step, add a lore counter. Sacrifice after III.)\nI — Each opponent sacrifices a creature or planeswalker.\nII — Each opponent discards a card.\nIII — Put target creature or planeswalker card from a graveyard onto the battlefield under your control.",
                        None,
                    ),
                },
                SeedCard {
                    card: CardId(3),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: vorinclex,
                },
            ],
            vec![],
            20,
            Step::Draw,
        );
        let saga2_id = find_obj(&game2, CardId(2));
        game2
            .seed_permanent_counter(saga2_id, CounterKind::Lore, 1.into())
            .expect("seed 1 lore counter");
        for _ in 0..4 {
            if game2.turn().map(|t| t.position().step) == Some(Step::PrecombatMain) {
                break;
            }
            let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
                game2.execution().window().phase()
            else {
                break;
            };
            game2 = game2
                .advance(GameInput {
                    basis: game2.basis().clone(),
                    actor: holder,
                    command: GameCommand::Pass,
                })
                .expect("advance to PrecombatMain (with Vorinclex)")
                .into_state();
        }
        assert_eq!(
            game2
                .execution()
                .permanent_counter_count(saga2_id, CounterKind::Lore),
            RulesInteger::from(1),
            "CR 614.16 / 715.3c: Opposing Vorinclex halves 1 TBA lore counter to 0 before Doubling Season can apply (stays at 1, NOT 2)!"
        );
    });
}

#[test]
fn cr_700_13_committed_crime_triggers_when_targeting_opponents_graveyard_card() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let watcher = compile_card(
            &vocab,
            "Freestrider Lookout",
            Some("{2}{G}"),
            "Creature — Lizard Rogue",
            "Whenever you commit a crime, you gain 1 life.",
            Some(("3", "3")),
        );
        let cremate = compile_card(
            &vocab,
            "Cremate",
            Some("{B}"),
            "Instant",
            "Exile target card from a graveyard.\nDraw a card.",
            None,
        );
        let bears = compile_card(
            &vocab,
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            Some(("2", "2")),
        );
        let island = compile_card(&vocab, "Island", None, "Basic Land — Island", "", None);

        let mut game = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            vec![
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
                    program: cremate,
                },
                SeedCard {
                    card: CardId(3),
                    owner: BOB,
                    destination: ObjectDestination::Graveyard,
                    program: bears,
                },
                SeedCard {
                    card: CardId(4),
                    owner: ALICE,
                    destination: ObjectDestination::LibraryTop,
                    program: island,
                },
            ],
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::Black,
                amount: 1.into(),
            }],
            20,
            Step::PrecombatMain,
        );
        let cremate_id = find_obj(&game, CardId(2));
        let bob_gy_bear = find_obj(&game, CardId(3));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: cremate_id,
                    target: Some(TargetRef::Object(bob_gy_bear)),
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::Black,
                                amount: 1.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Cremate targeting card in Bob's graveyard")
            .into_state();
        // Resolve crime trigger + Cremate!
        game = pass_both(game);
        game = pass_both(game);
        assert_eq!(
            game.execution().life_total(ALICE),
            Some(&RulesInteger::from(21)),
            "CR 700.13: Targeting a card in an opponent's graveyard MUST commit a crime!"
        );
    });
}

#[test]
fn cr_122_5_counter_move_enforces_shared_total_cap_across_mixed_counter_kinds() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let mover = compile_card(
            &vocab,
            "Fate Transfer Test",
            Some("{1}{U}"),
            "Instant",
            "Move a counter from target permanent onto another target permanent.",
            None,
        );
        let bears = compile_card(
            &vocab,
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            Some(("2", "2")),
        );

        let mut game = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: mover,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: bears.clone(),
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: bears,
                },
            ],
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::Blue,
                amount: 2.into(),
            }],
            20,
            Step::PrecombatMain,
        );
        let mover_id = find_obj(&game, CardId(1));
        let src_id = find_obj(&game, CardId(2));
        let dst_id = find_obj(&game, CardId(3));
        // Seed TWO DIFFERENT counter kinds on src_id (1 +1/+1 counter + 1 Charge counter = 2 total).
        game.seed_permanent_counter(src_id, CounterKind::PlusOne, 1.into())
            .unwrap();
        game.seed_permanent_counter(src_id, CounterKind::Charge, 1.into())
            .unwrap();

        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: mover_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::Blue,
                                amount: 2.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        slot_targets: vec![
                            vec![TargetRef::Object(src_id)],
                            vec![TargetRef::Object(dst_id)],
                        ],
                        ..Default::default()
                    },
                },
            })
            .expect("cast Move 1 counter spell")
            .into_state();
        game = pass_both(game);

        assert_eq!(
            game.execution().permanent_total_counters(dst_id),
            RulesInteger::from(1),
            "Moving 1 counter from a permanent with mixed counter kinds must move 1 total counter, NOT 1 of each kind!"
        );
        assert_eq!(
            game.execution().permanent_total_counters(src_id),
            RulesInteger::from(1),
            "Source permanent must retain its remaining 1 counter"
        );
    });
}

#[test]
fn cr_701_19b_ob_nixilis_triggers_on_fail_to_find_library_search() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let ob = compile_card(
            &vocab,
            "Ob Nixilis, Unshackled",
            Some("{4}{B}{B}"),
            "Legendary Creature — Demon",
            "Flying, trample\nWhenever an opponent searches their library, that player loses 10 life.",
            Some(("4", "4")),
        );
        let rampant = compile_card(
            &vocab,
            "Rampant Growth",
            Some("{1}{G}"),
            "Sorcery",
            "Search your library for a basic land card, put that card onto the battlefield tapped, then shuffle.",
            None,
        );
        let bears = compile_card(
            &vocab,
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            Some(("2", "2")),
        );

        // Bob searches their library (which contains only Grizzly Bears -> fail to find = 0 cards).
        // Under CR 701.19b, Bob STILL searched their library, so Alice's Ob Nixilis MUST trigger!
        let mut game = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            BOB,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: ob,
                },
                SeedCard {
                    card: CardId(2),
                    owner: BOB,
                    destination: ObjectDestination::Hand,
                    program: rampant,
                },
                SeedCard {
                    card: CardId(3),
                    owner: BOB,
                    destination: ObjectDestination::LibraryTop,
                    program: bears,
                },
            ],
            vec![FloatingMana {
                player: BOB,
                mana_type: ManaType::Green,
                amount: 2.into(),
            }],
            20,
            Step::PrecombatMain,
        );
        let rampant_id = find_obj(&game, CardId(2));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: BOB,
                command: GameCommand::CastWithResources {
                    spell: rampant_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::Green,
                                amount: 2.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("Bob casts Rampant Growth")
            .into_state();
        game = pass_both(game);
        if let Some(dec) = game.pending_decision().cloned() {
            let reply =
                match dec.frame() {
                    RuleFrame::LibraryTop(_) => DecisionReply::LibraryTop(
                        spellwake_engine::effects::LibraryTopReply::Search { selected: None },
                    ),
                    other => panic!("unexpected search decision: {other:?}"),
                };
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: BOB,
                    command: GameCommand::Reply {
                        decision: dec.id(),
                        choice: reply,
                    },
                })
                .expect("Bob fails to find")
                .into_state();
        }
        // Resolve Ob Nixilis trigger on fail-to-find -> Bob loses 10 life (20 -> 10).
        game = pass_both(game);
        assert_eq!(
            game.execution().life_total(BOB),
            Some(&RulesInteger::from(10)),
            "CR 701.23b: Ob Nixilis must trigger once even when Bob fails to find (0 cards moved)!"
        );

        // Part 2: Successful search (finding a Forest) must trigger Ob Nixilis EXACTLY ONCE (not twice!).
        let forest = compile_card(&vocab, "Forest", None, "Basic Land — Forest", "", None);
        let mut game_found = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            BOB,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: compile_card(
                        &vocab,
                        "Ob Nixilis, Unshackled",
                        Some("{4}{B}{B}"),
                        "Legendary Creature — Demon",
                        "Flying, trample\nWhenever an opponent searches their library, that player sacrifices a creature and loses 10 life.\nWhenever another creature dies, put a +1/+1 counter on Ob Nixilis, Unshackled.",
                        Some(("4", "4")),
                    ),
                },
                SeedCard {
                    card: CardId(2),
                    owner: BOB,
                    destination: ObjectDestination::Hand,
                    program: compile_card(
                        &vocab,
                        "Rampant Growth",
                        Some("{1}{G}"),
                        "Sorcery",
                        "Search your library for a basic land card, put that card onto the battlefield tapped, then shuffle.",
                        None,
                    ),
                },
                SeedCard {
                    card: CardId(3),
                    owner: BOB,
                    destination: ObjectDestination::LibraryTop,
                    program: forest,
                },
            ],
            vec![FloatingMana {
                player: BOB,
                mana_type: ManaType::Green,
                amount: 2.into(),
            }],
            20,
            Step::PrecombatMain,
        );
        let rampant2_id = find_obj(&game_found, CardId(2));
        let forest_id = find_obj(&game_found, CardId(3));
        game_found = game_found
            .advance(GameInput {
                basis: game_found.basis().clone(),
                actor: BOB,
                command: GameCommand::CastWithResources {
                    spell: rampant2_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::Green,
                                amount: 2.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("Bob casts Rampant Growth (found)")
            .into_state();
        game_found = pass_both(game_found);
        if let Some(dec) = game_found.pending_decision().cloned() {
            let reply = match dec.frame() {
                RuleFrame::LibraryTop(_) => {
                    DecisionReply::LibraryTop(spellwake_engine::effects::LibraryTopReply::Search {
                        selected: Some(forest_id),
                    })
                }
                other => panic!("unexpected search decision: {other:?}"),
            };
            game_found = game_found
                .advance(GameInput {
                    basis: game_found.basis().clone(),
                    actor: BOB,
                    command: GameCommand::Reply {
                        decision: dec.id(),
                        choice: reply,
                    },
                })
                .expect("Bob finds Forest")
                .into_state();
        }
        game_found = pass_both(game_found);
        assert_eq!(
            game_found.execution().life_total(BOB),
            Some(&RulesInteger::from(10)),
            "CR 701.23b: Successful library search must trigger Ob Nixilis EXACTLY ONCE (20 -> 10, NOT 0)!"
        );
    });
}

#[test]
fn cr_700_13_committed_crime_triggers_when_countering_opponents_stack_spell() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let watcher = compile_card(
            &vocab,
            "Freestrider Lookout",
            Some("{2}{G}"),
            "Creature — Lizard Rogue",
            "Whenever you commit a crime, you gain 1 life.",
            Some(("3", "3")),
        );
        let counterspell = compile_card(
            &vocab,
            "Counterspell",
            Some("{U}{U}"),
            "Instant",
            "Counter target spell.",
            None,
        );
        let bears = compile_card(
            &vocab,
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            Some(("2", "2")),
        );

        let mut game = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            BOB,
            vec![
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
                    program: counterspell,
                },
                SeedCard {
                    card: CardId(3),
                    owner: BOB,
                    destination: ObjectDestination::Hand,
                    program: bears,
                },
            ],
            vec![
                FloatingMana {
                    player: BOB,
                    mana_type: ManaType::Green,
                    amount: 2.into(),
                },
                FloatingMana {
                    player: ALICE,
                    mana_type: ManaType::Blue,
                    amount: 2.into(),
                },
            ],
            20,
            Step::PrecombatMain,
        );
        let bears_id = find_obj(&game, CardId(3));
        let counter_id = find_obj(&game, CardId(2));
        // Bob casts Grizzly Bears; Bob passes priority to Alice.
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: BOB,
                command: GameCommand::CastWithResources {
                    spell: bears_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::Green,
                                amount: 2.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("Bob casts Bears")
            .into_state();
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: BOB,
                command: GameCommand::Pass,
            })
            .expect("Bob passes")
            .into_state();
        let bears_entry_id = game
            .execution()
            .window()
            .entries()
            .last()
            .expect("Bears on stack")
            .id();
        // Alice counters Bob's spell on the stack -> CR 700.13 crime!
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: counter_id,
                    target: Some(TargetRef::Stack(bears_entry_id)),
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::Blue,
                                amount: 2.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("Alice casts Counterspell targeting Bob's stack spell")
            .into_state();
        game = pass_both(game);
        game = pass_both(game);
        assert_eq!(
            game.execution().life_total(ALICE),
            Some(&RulesInteger::from(21)),
            "CR 700.13: Targeting an opponent's spell on the stack MUST commit a crime!"
        );
    });
}

#[test]
fn cr_121_2_orcish_bowmasters_batched_multi_draw_in_draw_step_triggers_once() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let bowmasters = compile_card(
            &vocab,
            "Orcish Bowmasters",
            Some("{1}{B}"),
            "Creature — Orc Archer",
            "Flash\nWhen Orcish Bowmasters enters and whenever an opponent draws a card except the first one they draw in each of their draw steps, Orcish Bowmasters deals 1 damage to any target. Then amass Orcs 1.",
            Some(("1", "1")),
        );
        let thought_reflection = compile_card(
            &vocab,
            "Thought Reflection",
            Some("{4}{U}{U}{U}"),
            "Enchantment",
            "If you would draw a card, draw two cards instead.",
            None,
        );
        let island = compile_card(&vocab, "Island", None, "Basic Land — Island", "", None);

        // Start in Alice's Upkeep with Thought Reflection on Alice's board and Orcish Bowmasters
        // on Bob's board. Passing from Upkeep into Alice's Draw step executes the turn-based draw,
        // which Thought Reflection replaces with a batched 2-card draw:
        // CR 121.2: 1st card = first in draw step (no trigger), 2nd card = 2nd in draw step (1 trigger!).
        let mut game = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: thought_reflection,
                },
                SeedCard {
                    card: CardId(2),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: bowmasters,
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::LibraryTop,
                    program: island.clone(),
                },
                SeedCard {
                    card: CardId(4),
                    owner: ALICE,
                    destination: ObjectDestination::LibraryTop,
                    program: island.clone(),
                },
                SeedCard {
                    card: CardId(5),
                    owner: ALICE,
                    destination: ObjectDestination::LibraryTop,
                    program: island,
                },
            ],
            vec![],
            20,
            Step::Upkeep,
        );
        let mut bowmasters_target_prompts = 0usize;
        for _ in 0..12 {
            if let Some(dec) = game.pending_decision().cloned() {
                if matches!(dec.frame(), RuleFrame::TriggerTarget(_)) {
                    bowmasters_target_prompts += 1;
                    game = game
                        .advance(GameInput {
                            basis: game.basis().clone(),
                            actor: dec.chooser(),
                            command: GameCommand::Reply {
                                decision: dec.id(),
                                choice: DecisionReply::TriggerTarget(TargetRef::Player(ALICE)),
                            },
                        })
                        .expect("choose Alice for Bowmasters trigger")
                        .into_state();
                    continue;
                }
                panic!("unexpected decision: {:?}", dec.frame());
            }
            if game.turn().map(|t| t.position().step) == Some(Step::Draw)
                && game.execution().window().entries().is_empty()
                && bowmasters_target_prompts > 0
            {
                break;
            }
            let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
                game.execution().window().phase()
            else {
                break;
            };
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: holder,
                    command: GameCommand::Pass,
                })
                .expect("pass")
                .into_state();
        }
        assert_eq!(
            bowmasters_target_prompts, 1,
            "CR 121.2: Thought Reflection batched 2-card draw in Draw Step must trigger Orcish Bowmasters EXACTLY ONCE (not 0 and not 2)!"
        );
        assert_eq!(
            game.execution().life_total(ALICE),
            Some(&RulesInteger::from(19)),
            "Alice should take exactly 1 damage from the single Bowmasters trigger"
        );
    });
}

#[test]
fn captain_howler_scales_pump_by_discarded_count_via_trigger_event_count() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let howler = compile_card(
            &vocab,
            "Captain Howler, Sea Scourge",
            Some("{2}{U}{R}"),
            "Legendary Creature — Shark Pirate",
            "Ward—{2}, Pay 2 life.\nWhenever you discard one or more cards, target creature gets +2/+0 until end of turn for each card discarded this way. Whenever that creature deals combat damage to a player this turn, you draw a card.",
            Some(("5", "4")),
        );
        let careful_study = compile_card(
            &vocab,
            "Careful Study",
            Some("{U}"),
            "Sorcery",
            "Draw two cards, then discard two cards.",
            None,
        );
        let bears = compile_card(
            &vocab,
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            Some(("2", "2")),
        );
        let island = compile_card(&vocab, "Island", None, "Basic Land — Island", "", None);

        let mut game = start_main_phase(
            Arc::clone(&vocab),
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: howler,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: bears,
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: careful_study,
                },
                SeedCard {
                    card: CardId(4),
                    owner: ALICE,
                    destination: ObjectDestination::LibraryTop,
                    program: island.clone(),
                },
                SeedCard {
                    card: CardId(5),
                    owner: ALICE,
                    destination: ObjectDestination::LibraryTop,
                    program: island,
                },
            ],
            vec![(ManaType::Blue, 1)],
        );
        let study_id = find_obj(&game, CardId(3));
        let bears_id = find_obj(&game, CardId(2));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: study_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::Blue,
                                amount: 1.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Careful Study")
            .into_state();
        game = pass_both(game);
        // Handle discard prompt (2 cards) and Howler's TriggerTarget prompt.
        for _ in 0..8 {
            let Some(dec) = game.pending_decision().cloned() else {
                break;
            };
            let reply = match dec.frame() {
                RuleFrame::ResolutionSelect(f) => {
                    DecisionReply::SelectResolution(f.domain().iter().take(2).copied().collect())
                }
                RuleFrame::ResolutionGraveyardOrder(f) => {
                    DecisionReply::OrderResolutionGraveyard(f.domain().to_vec())
                }
                RuleFrame::PromptChoice(_) => {
                    let hand_ids: Vec<ObjectId> = game
                        .execution()
                        .window()
                        .cards()
                        .iter()
                        .filter(|o| o.zone() == ObjectZone::Hand(ALICE))
                        .take(2)
                        .map(|o| o.id())
                        .collect();
                    DecisionReply::PromptChoice(PromptChoiceReply::Objects(hand_ids))
                }
                RuleFrame::TriggerTarget(_) => {
                    DecisionReply::TriggerTarget(TargetRef::Object(bears_id))
                }
                other => panic!("unexpected decision: {other:?}"),
            };
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: dec.chooser(),
                    command: GameCommand::Reply {
                        decision: dec.id(),
                        choice: reply,
                    },
                })
                .expect("reply")
                .into_state();
        }
        game = pass_both(game);
        let eval = game.execution().evaluated_characteristics().expect("eval");
        let pt = eval
            .get(bears_id)
            .and_then(|o| o.power_toughness.as_ref())
            .expect("bears pt");
        assert_eq!(
            pt.derived.power,
            RulesInteger::from(6),
            "Captain Howler must give +2/+0 for EACH of the 2 discarded cards (2 + 4 = 6 power, not 2)!"
        );
    });
}

#[test]
fn the_wise_mothman_announcement_allows_targeting_up_to_milled_nonland_count() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let mothman = compile_card(
            &vocab,
            "The Wise Mothman",
            Some("{1}{B}{G}{U}"),
            "Legendary Creature — Insect Mutant",
            "Flying\nWhenever The Wise Mothman enters or attacks, each player gets a rad counter.\nWhenever one or more nonland cards are milled, put a +1/+1 counter on each of up to X target creatures, where X is the number of nonland cards milled this way.",
            Some(("3", "3")),
        );
        let mill_spell = compile_card(
            &vocab,
            "Thought Scour Test",
            Some("{U}"),
            "Instant",
            "Target player mills three cards.",
            None,
        );
        let bears = compile_card(
            &vocab,
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            Some(("2", "2")),
        );
        let island = compile_card(&vocab, "Island", None, "Basic Land — Island", "", None);

        let mut game = start_main_phase(
            Arc::clone(&vocab),
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: mothman,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: bears.clone(),
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: mill_spell,
                },
                // Top 3 of Bob's library: 2 nonland (Bears) + 1 land (Island) -> X = 2!
                SeedCard {
                    card: CardId(4),
                    owner: BOB,
                    destination: ObjectDestination::LibraryTop,
                    program: island,
                },
                SeedCard {
                    card: CardId(5),
                    owner: BOB,
                    destination: ObjectDestination::LibraryTop,
                    program: bears.clone(),
                },
                SeedCard {
                    card: CardId(6),
                    owner: BOB,
                    destination: ObjectDestination::LibraryTop,
                    program: bears,
                },
            ],
            vec![(ManaType::Blue, 1)],
        );
        let mothman_id = find_obj(&game, CardId(1));
        let bears_id = find_obj(&game, CardId(2));
        let mill_id = find_obj(&game, CardId(3));

        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: mill_id,
                    target: Some(TargetRef::Player(BOB)),
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::Blue,
                                amount: 1.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Thought Scour Test")
            .into_state();
        game = pass_both(game);

        // Handle mill graveyard order prompt first if presented, then Mothman's trigger target prompt!
        if let Some(dec) = game.pending_decision().cloned()
            && let RuleFrame::ResolutionGraveyardOrder(f) = dec.frame()
        {
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: dec.chooser(),
                    command: GameCommand::Reply {
                        decision: dec.id(),
                        choice: DecisionReply::OrderResolutionGraveyard(f.domain().to_vec()),
                    },
                })
                .expect("order milled cards")
                .into_state();
        }
        // Mothman's trigger must allow targeting UP TO 2 creatures (mothman_id + bears_id)!
        let dec = game
            .pending_decision()
            .expect("Mothman trigger must prompt for up to 2 target creatures")
            .clone();
        let reply = match dec.frame() {
            RuleFrame::TriggerTarget(t) => {
                if let Some(slots) = t.target_slots() {
                    assert_eq!(
                        slots[0].maximum, 2,
                        "Mothman trigger max targets must be 2 (number of nonland cards milled), not 0!"
                    );
                    DecisionReply::TriggerSlotTargets {
                        slot_targets: vec![vec![
                            TargetRef::Object(mothman_id),
                            TargetRef::Object(bears_id),
                        ]],
                        target_division: vec![],
                    }
                } else {
                    let (min_t, max_t) = t
                        .permanent_target_bounds()
                        .expect("Mothman trigger target bounds");
                    assert_eq!(min_t, 0, "Mothman trigger is 'up to X' (min = 0)");
                    assert_eq!(
                        max_t, 2,
                        "Mothman trigger max targets must be 2 (number of nonland cards milled), not 0!"
                    );
                    DecisionReply::TriggerPermanentTargets(vec![
                        TargetRef::Object(mothman_id),
                        TargetRef::Object(bears_id),
                    ])
                }
            }
            other => panic!("unexpected Mothman decision: {other:?}"),
        };
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: dec.chooser(),
                command: GameCommand::Reply {
                    decision: dec.id(),
                    choice: reply,
                },
            })
            .expect("choose 2 creatures for Mothman")
            .into_state();
        game = pass_both(game);
        assert_eq!(
            game.execution()
                .permanent_counter_count(mothman_id, CounterKind::PlusOne),
            RulesInteger::from(1)
        );
        assert_eq!(
            game.execution()
                .permanent_counter_count(bears_id, CounterKind::PlusOne),
            RulesInteger::from(1)
        );
    });
}

#[test]
fn cr_616_1e_winding_constrictor_plus_doubling_season_and_hardened_scales_plus_vorinclex() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let constrictor = compile_card(
            &vocab,
            "Winding Constrictor",
            Some("{B}{G}"),
            "Creature — Snake",
            "If one or more counters would be put on an artifact or creature you control, that many plus one of each of those kinds of counters are put on that permanent instead.",
            Some(("2", "3")),
        );
        let doubling_season = compile_card(
            &vocab,
            "Doubling Season",
            Some("{4}{G}"),
            "Enchantment",
            "If an effect would create one or more tokens under your control, it creates twice that many of those tokens instead.\nIf an effect would put one or more counters on a permanent you control, it puts twice that many of those counters on that permanent instead.",
            None,
        );
        let goblet = compile_card(
            &vocab,
            "Everflowing Chalice",
            Some("{0}"),
            "Artifact",
            "",
            None,
        );
        let charge_spell = compile_card(
            &vocab,
            "Charge Test",
            Some("{U}"),
            "Sorcery",
            "Put a charge counter on target artifact.",
            None,
        );

        let mut game = start_main_phase(
            Arc::clone(&vocab),
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: constrictor,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: doubling_season,
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: goblet,
                },
                SeedCard {
                    card: CardId(4),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: charge_spell,
                },
            ],
            vec![(ManaType::Blue, 1)],
        );
        let goblet_id = find_obj(&game, CardId(3));
        let charge_id = find_obj(&game, CardId(4));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: charge_id,
                    target: Some(TargetRef::Object(goblet_id)),
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::Blue,
                                amount: 1.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Charge Test")
            .into_state();
        game = pass_both(game);
        assert_eq!(
            game.execution()
                .permanent_counter_count(goblet_id, CounterKind::Charge),
            RulesInteger::from(4),
            "CR 616.1e: Winding Constrictor (+1) before Doubling Season (x2) on 1 charge counter = (1 + 1) * 2 = 4 (not 2*1 + 1 = 3)!"
        );

        // Part 2: Hardened Scales + opposing Vorinclex, Monstrous Raider on 2 +1/+1 counters:
        // CR 616.1e: Alice (affected permanent's controller) legally chooses EITHER order:
        //   - ApplyCounterDoublersFirst(0): Hardened Scales first (2+1=3), then Vorinclex -> floor(3/2) = 1.
        //   - ApplyCounterDoublersFirst(1): Vorinclex first (floor(2/2)=1), then Hardened Scales -> 1+1 = 2.
        let scales = compile_card(
            &vocab,
            "Hardened Scales",
            Some("{G}"),
            "Enchantment",
            "If one or more +1/+1 counters would be put on a creature you control, that many plus one +1/+1 counters are put on it instead.",
            None,
        );
        let vorinclex = compile_card(
            &vocab,
            "Vorinclex, Monstrous Raider",
            Some("{4}{G}{G}"),
            "Legendary Creature — Phyrexian Praetor",
            "Trample, haste\nIf you would put one or more counters on a permanent or player, put twice that many of each of those kinds of counters on that permanent or player instead.\nIf an opponent would put one or more counters on a permanent or player, they put half that many of each of those kinds of counters on that permanent or player instead, rounded down.",
            Some(("6", "6")),
        );
        let bears = compile_card(
            &vocab,
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            Some(("2", "2")),
        );
        let bolster = compile_card(
            &vocab,
            "Two Counters Test",
            Some("{G}"),
            "Sorcery",
            "Put two +1/+1 counters on target creature.",
            None,
        );
        for (halves_first, expected_counters) in [(0usize, 1i64), (1usize, 2i64)] {
            let mut game2 = start_main_phase(
                Arc::clone(&vocab),
                vec![
                    SeedCard {
                        card: CardId(1),
                        owner: ALICE,
                        destination: ObjectDestination::Battlefield { controller: ALICE },
                        program: scales.clone(),
                    },
                    SeedCard {
                        card: CardId(2),
                        owner: BOB,
                        destination: ObjectDestination::Battlefield { controller: BOB },
                        program: vorinclex.clone(),
                    },
                    SeedCard {
                        card: CardId(3),
                        owner: ALICE,
                        destination: ObjectDestination::Battlefield { controller: ALICE },
                        program: bears.clone(),
                    },
                    SeedCard {
                        card: CardId(4),
                        owner: ALICE,
                        destination: ObjectDestination::Hand,
                        program: bolster.clone(),
                    },
                ],
                vec![(ManaType::Green, 1)],
            );
            let bears_id = find_obj(&game2, CardId(3));
            let bolster_id = find_obj(&game2, CardId(4));
            game2 = game2
                .advance(GameInput {
                    basis: game2.basis().clone(),
                    actor: ALICE,
                    command: GameCommand::CastWithResources {
                        spell: bolster_id,
                        target: Some(TargetRef::Object(bears_id)),
                        payment: CastingPayment {
                            mana: Some(ManaPayment {
                                spend: vec![ManaSpend {
                                    mana_type: ManaType::Green,
                                    amount: 1.into(),
                                }],
                                from_lots: BTreeMap::new(),
                            }),
                            ..Default::default()
                        },
                    },
                })
                .expect("cast Two Counters Test")
                .into_state();
            game2 = pass_both(game2);
            let dec = game2
                .pending_decision()
                .expect("CR 616.1e: Alice must be prompted to order Hardened Scales vs opposing Vorinclex")
                .clone();
            assert_eq!(dec.chooser(), ALICE);
            game2 = game2
                .advance(GameInput {
                    basis: game2.basis().clone(),
                    actor: ALICE,
                    command: GameCommand::Reply {
                        decision: dec.id(),
                        choice: DecisionReply::ApplyCounterDoublersFirst(halves_first),
                    },
                })
                .expect("reply counter replacement order")
                .into_state();
            game2 = pass_both(game2);
            assert_eq!(
                game2
                    .execution()
                    .permanent_counter_count(bears_id, CounterKind::PlusOne),
                RulesInteger::from(expected_counters),
                "CR 616.1e: halves_first={halves_first} must yield {expected_counters} +1/+1 counters!"
            );
        }
    });
}

#[test]
fn cr_402_2_praetors_counsel_followed_by_null_profusion_uses_timestamp_order() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let counsel = compile_card(
            &vocab,
            "No Limit Test",
            Some("{G}"),
            "Sorcery",
            "You have no maximum hand size for the rest of the game.",
            None,
        );
        let null_profusion = compile_card(
            &vocab,
            "Null Profusion",
            Some("{4}{B}{B}"),
            "Enchantment",
            "Skip your draw step.\nWhenever you play a card, draw a card.\nYour maximum hand size is two.",
            None,
        );

        let mut game = start_main_phase(
            Arc::clone(&vocab),
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: counsel,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: null_profusion,
                },
            ],
            vec![(ManaType::Green, 1), (ManaType::Black, 6)],
        );
        let counsel_id = find_obj(&game, CardId(1));
        let null_id = find_obj(&game, CardId(2));
        // Step 1: Resolve "You have no maximum hand size for the rest of the game."
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: counsel_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::Green,
                                amount: 1.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("cast No Limit Test")
            .into_state();
        game = pass_both(game);
        assert_eq!(
            game.execution()
                .effective_max_hand_size(ALICE)
                .expect("max hand size"),
            None,
            "After resolving no-max-hand-size spell, Alice has no maximum hand size"
        );
        // Step 2: Now cast and resolve Null Profusion (newer timestamp!) -> CR 402.2 / 613.11:
        // Null Profusion's later timestamp MUST override the earlier no-max-hand-size effect!
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: null_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::Black,
                                amount: 6.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Null Profusion")
            .into_state();
        game = pass_both(game);
        assert_eq!(
            game.execution()
                .effective_max_hand_size(ALICE)
                .expect("max hand size"),
            Some(2),
            "CR 402.2 / 613.11: Null Profusion entering AFTER 'no maximum hand size for the rest of the game' MUST set Alice's max hand size to 2!"
        );
    });
}

#[test]
fn cr_700_13_crime_recorded_on_battlefield_creature_without_watcher() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let bolt = compile_card(
            &vocab,
            "Lightning Bolt",
            Some("{R}"),
            "Instant",
            "Lightning Bolt deals 3 damage to any target.",
            None,
        );
        let bears = compile_card(
            &vocab,
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            Some(("2", "2")),
        );
        let crime_check = compile_card(
            &vocab,
            "Crime Check Test",
            Some("{W}"),
            "Sorcery",
            "You gain 1 life. If you committed a crime this turn, you gain 4 life instead.",
            None,
        );

        let mut game = start_main_phase(
            Arc::clone(&vocab),
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: bears,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: bolt,
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: crime_check,
                },
            ],
            vec![(ManaType::Red, 1), (ManaType::White, 1)],
        );
        let bear_id = find_obj(&game, CardId(1));
        let bolt_id = find_obj(&game, CardId(2));
        let check_id = find_obj(&game, CardId(3));

        // Cast Bolt targeting Bob's creature with NO crime watcher on the battlefield.
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: bolt_id,
                    target: Some(TargetRef::Object(bear_id)),
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::Red,
                                amount: 1.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Bolt targeting Bob's Bear")
            .into_state();
        game = pass_both(game);

        // Now cast Crime Check Test -> Alice must gain 4 life (20 -> 24, NOT 21)!
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: check_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::White,
                                amount: 1.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Crime Check Test")
            .into_state();
        game = pass_both(game);
        assert_eq!(
            game.execution().life_total(ALICE),
            Some(&RulesInteger::from(24)),
            "CR 700.13: Targeting an opposing battlefield creature with NO crime watcher on board must still record committed_crime_this_turn (24 life, not 21)!"
        );
    });
}

#[test]
fn cr_701_23b_failed_search_updates_searched_library_this_turn() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let rampant = compile_card(
            &vocab,
            "Rampant Growth",
            Some("{1}{G}"),
            "Sorcery",
            "Search your library for a basic land card, put that card onto the battlefield tapped, then shuffle.",
            None,
        );
        let bears = compile_card(
            &vocab,
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            Some(("2", "2")),
        );
        let search_check = compile_card(
            &vocab,
            "Search Check Test",
            Some("{W}"),
            "Instant",
            "You gain 1 life. If an opponent searched their library this turn, you gain 4 life instead.",
            None,
        );

        let mut game = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            BOB,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: BOB,
                    destination: ObjectDestination::Hand,
                    program: rampant,
                },
                SeedCard {
                    card: CardId(2),
                    owner: BOB,
                    destination: ObjectDestination::LibraryTop,
                    program: bears,
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: search_check,
                },
            ],
            vec![
                FloatingMana {
                    player: BOB,
                    mana_type: ManaType::Green,
                    amount: 2.into(),
                },
                FloatingMana {
                    player: ALICE,
                    mana_type: ManaType::White,
                    amount: 1.into(),
                },
            ],
            20,
            Step::PrecombatMain,
        );
        let rampant_id = find_obj(&game, CardId(1));
        let check_id = find_obj(&game, CardId(3));

        // Bob casts Rampant Growth and fails to find (0 cards moved).
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: BOB,
                command: GameCommand::CastWithResources {
                    spell: rampant_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::Green,
                                amount: 2.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("Bob casts Rampant Growth")
            .into_state();
        game = pass_both(game);
        if let Some(dec) = game.pending_decision().cloned() {
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: BOB,
                    command: GameCommand::Reply {
                        decision: dec.id(),
                        choice: DecisionReply::LibraryTop(
                            spellwake_engine::effects::LibraryTopReply::Search { selected: None },
                        ),
                    },
                })
                .expect("Bob fails to find")
                .into_state();
        }
        // Bob passes priority to Alice; Alice casts Search Check Test -> must gain 4 life (20 -> 24)!
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: BOB,
                command: GameCommand::Pass,
            })
            .expect("Bob passes priority to Alice")
            .into_state();
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: check_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::White,
                                amount: 1.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("Alice casts Search Check Test")
            .into_state();
        game = pass_both(game);
        assert_eq!(
            game.execution().life_total(ALICE),
            Some(&RulesInteger::from(24)),
            "CR 701.23b: Failed library search must update searched_library_this_turn so Alice gains 4 life (24, not 21)!"
        );
    });
}
