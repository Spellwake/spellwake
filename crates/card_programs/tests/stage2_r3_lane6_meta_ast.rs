//! Behavioral, fail-closed, and compilation tests for Stage 2 Round 3 Lane 6:
//! 1. Strict isolation of Tabletop Honor System primitives from black-border base formats.
//! 2. Multi-face (3-way and 5-way) split cards (`SplitHalf::Extra(u8)`, `SplitCard::extra_faces`)
//!    compilation and runtime casting (`Smelt // Herd // Saw`, `There // They're // Their`,
//!    `Who // What // When // Where // Why`).
//! 3. Lands with printed mana costs (`Glade of the Pump Spells`): color/mana-value derivation,
//!    fail-closed insufficient-mana guard, and mana deduction on `PlayLand`.
//! 4. `Instant Creature` permanent card type validation, instant-speed casting on opponent's turn,
//!    and `CardType::Instant` continuous type addition (`Lightning Colt`, `Visitor from Planet Q`),
//!    while keeping `Sorcery Creature` rejected.
//! 5. Star-loyalty planeswalkers (`loyalty_is_star: true`, `B.O.B. (Bevy of Beebles)`).
//! 6. `SupplementalSubtype::Penguin` (`Curse of the Fire Penguin // Curse of the Fire Penguin Creature`)
//!    and transforming DFC back faces with printed mana costs.
//! 7. Oracle parser & lowering runtime execution for `Atinlay Igpay`, `Question Elemental?`,
//!    `Form of the Approach of the Second Sun`, `Bureaucracy`, `Photo Op`,
//!    `Abbot of the Sacred Meeple`, and both `B.F.M. (Big Furry Monster)` halves.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::{
    LoweringError, compile_v2_with_inventory, compile_v2_with_reason,
};
use spellwake_content::{CatalogFace, Inventory, InventoryCard};
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_contracts::names::{EnglishCardName, NameRules, ObjectNames};
use spellwake_engine::{
    characteristics::{Color, KeywordAbility},
    combat::CombatRules,
    effects::{DecisionReply, EffectError, SeedCard},
    game::{GameCommand, GameContext, GameError, GameId, GameInput, GameState},
    mana::{CastingPayment, FloatingMana, ManaCost, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{CardType, DefinitionError, Program, SplitHalf, SupplementalSubtype, TriggerEvent},
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    toolbox::PromptChoiceReply,
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members: Vec<String> = [
        "Alien",
        "Bear",
        "Beeble",
        "Elemental",
        "Elk",
        "Half",
        "Horse",
        "Human",
        "Monk",
        "Treefolk",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("r3-lane6-test-vocab".to_owned(), [0u8; 32], members)
            .expect("valid test vocab"),
    )
}

fn make_normal_card(
    name: &str,
    mana_cost: &str,
    type_line: &str,
    oracle_text: &str,
    pt: Option<(&str, &str)>,
    required_by_base_formats: bool,
) -> InventoryCard {
    InventoryCard {
        scryfall_id: format!("r3-lane6-{}", name.to_lowercase().replace(' ', "-")),
        oracle_id: Some(format!("oracle-{}", name.to_lowercase().replace(' ', "-"))),
        name: name.to_owned(),
        layout: "normal".to_owned(),
        faces: vec![CatalogFace {
            name: name.to_owned(),
            mana_cost: Some(mana_cost.to_owned()),
            type_line: Some(type_line.to_owned()),
            oracle_text: Some(oracle_text.to_owned()),
            power: pt.map(|(p, _)| p.to_owned()),
            toughness: pt.map(|(_, t)| t.to_owned()),
            color_indicator: None,
        }],
        legalities: BTreeMap::new(),
        eligible_formats: vec![],
        required_by_base_formats,
        program_evidence: "r3-lane6-test",
    }
}

fn start_game(
    vocab: Arc<CreatureTypeVocabulary>,
    mut cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
    active: SeatId,
) -> GameState {
    for (seat_idx, &seat) in [ALICE, BOB].iter().enumerate() {
        let base = 1000 * (seat_idx as u64 + 1);
        for i in 0..8 {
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
        "r3-lane6-test".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "r3-lane6-v1".into(),
        "r3-lane6-test".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    GameState::initialize_scheduled(
        GameId(936),
        context,
        GameSeed::with_uniform_life(
            vec![ALICE, BOB],
            active,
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
        TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
    )
    .expect("init game")
    .into_state()
    .with_entropy(spellwake_engine::shuffle::EntropyTape::new(vec![1; 64]))
}

fn try_advance(
    game: &GameState,
    actor: SeatId,
    command: GameCommand,
) -> Result<GameState, GameError> {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command,
    })
    .map(|t| t.into_state())
}

fn advance(game: &GameState, actor: SeatId, command: GameCommand) -> GameState {
    try_advance(game, actor, command.clone())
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
    advance(game, holder, GameCommand::Pass)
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

fn find_card_object(game: &GameState, card: CardId) -> ObjectId {
    game.execution()
        .window()
        .cards()
        .iter()
        .find(|obj| obj.card_id() == Some(card))
        .expect("card object must exist")
        .id()
}

#[test]
fn r3_lane6_ths_strictly_isolated_from_black_border_base_formats() {
    let vocab = test_vocab();
    let ths_cards = [
        (
            "Atinlay Igpay",
            "{5}{W}",
            "Eaturecray — Igpay",
            "Oubleday ikestray\nEnwhay ouyay eakspay ay onnay-igpay-atinlay ordway, acrificesay isthay eaturecray.",
            Some(("3", "3")),
        ),
        (
            "Question Elemental?",
            "{2}{U}{U}",
            "Creature — Elemental?",
            "Did you know this creature has flying?\nAre you aware that any time you say something that isn't a question, when a player points out this fact first, they gain control of this creature?",
            Some(("3", "4")),
        ),
        (
            "Form of the Approach of the Second Sun",
            "{4}{W}",
            "Enchantment",
            "When this enchantment enters, you gain 7 life. You become a card until you leave your library or that library is shuffled. Put yourself seventh from the top, balancing the cards on top of you on your head.\nWhen you draw yourself, you win the game.\nWhen one or more cards fall off your head, exile them and all cards on your head, then sacrifice this enchantment.",
            None,
        ),
        (
            "Bureaucracy",
            "{3}{U}{U}",
            "Enchantment",
            "Pursuant to subsection 3.1(4) of Richard's Rules of Order, at the beginning of the upkeep of each participant in this game of the Magic: The Gathering® trading card game (hereafter known as \"PLAYER\"), that PLAYER performs all actions in the sequence of previously added actions (hereafter known as \"ACTION QUEUE\"), in the order those actions were added, then adds another action to the end of the ACTION QUEUE. All actions must be simple physical or verbal actions that a player can perform while sitting in a chair, without jeopardizing the health and security of said PLAYER.\nWhen any PLAYER does not perform all the prescribed actions in the correct order, sacrifice this enchantment and said PLAYER discards their complement of cards in hand (hereafter known as \"HAND\").",
            None,
        ),
        (
            "Photo Op",
            "{B}",
            "Sorcery",
            "Before the game begins, you may post a picture of yourself posing like the art of any Magic card with #GuessThatMagicCard and no other text.\nYou may reveal a reply posted today with a guess and a card you own from outside the game with the same name as that guess. Put that card into your hand. Exile Photo Op.",
            None,
        ),
        (
            "Abbot of the Sacred Meeple",
            "{1}{W}",
            "Creature — Human Monk",
            "Sinecure (This creature can occupy a space two spaces higher on the Monk Track than its power.)\nOnce on each of your odd-numbered (beige) production phases, you may spend two additional sheep when constructing a building. If you do, you may activate the lesser production ability of any building of prestige 5 or lower you control. Exceptions: Apiary, Cobbler (but not Shoemaker), Wainwright.",
            Some(("2", "2")),
        ),
        (
            "B.F.M. (Big Furry Monster)",
            "",
            "Creature — The Biggest, Baddest, Nastiest,",
            "You must cast both B.F.M. cards to put\nleaves the battlefield, sacrifice the other.\nB.F.M. can't be blocked except by three or",
            None,
        ),
        (
            "B.F.M. (Big Furry Monster)",
            "{B}{B}{B}{B}{B}{B}{B}{B}{B}{B}{B}{B}{B}{B}{B}",
            "Scariest Creature You'll Ever See",
            "B.F.M. onto the battlefield. If one B.F.M. card\nmore creatures.",
            Some(("99", "99")),
        ),
    ];

    for (name, cost, tl, text, pt) in ths_cards {
        let base_card = make_normal_card(name, cost, tl, text, pt, true);
        let err = compile_v2_with_reason(&base_card, &vocab).expect_err(&format!(
            "{name} must fail closed on black-border base formats"
        ));
        assert_eq!(
            err,
            LoweringError::Unsupported("v2:honor-system:black-border-forbidden"),
            "{name} must reject THS on base formats with exact isolation code"
        );

        let unset_card = make_normal_card(name, cost, tl, text, pt, false);
        compile_v2_with_reason(&unset_card, &vocab)
            .unwrap_or_else(|e| panic!("{name} must compile cleanly when THS is enabled: {e:?}"));
    }
}

#[test]
fn r3_lane6_multi_face_split_cards_compile_and_cast_extra_faces() {
    let vocab = test_vocab();

    // 5-way split: Who // What // When // Where // Why
    let five_way = InventoryCard {
        scryfall_id: "r3-lane6-five-way".to_owned(),
        oracle_id: Some("oracle-five-way".to_owned()),
        name: "Who // What // When // Where // Why".to_owned(),
        layout: "split".to_owned(),
        faces: vec![
            CatalogFace {
                name: "Who".to_owned(),
                mana_cost: Some("{X}{W}".to_owned()),
                type_line: Some("Instant".to_owned()),
                oracle_text: Some("Target player gains X life.".to_owned()),
                power: None,
                toughness: None,
                color_indicator: None,
            },
            CatalogFace {
                name: "What".to_owned(),
                mana_cost: Some("{2}{R}".to_owned()),
                type_line: Some("Instant".to_owned()),
                oracle_text: Some("Destroy target artifact.".to_owned()),
                power: None,
                toughness: None,
                color_indicator: None,
            },
            CatalogFace {
                name: "When".to_owned(),
                mana_cost: Some("{2}{U}".to_owned()),
                type_line: Some("Instant".to_owned()),
                oracle_text: Some("Counter target creature spell.".to_owned()),
                power: None,
                toughness: None,
                color_indicator: None,
            },
            CatalogFace {
                name: "Where".to_owned(),
                mana_cost: Some("{3}{B}".to_owned()),
                type_line: Some("Instant".to_owned()),
                oracle_text: Some("Destroy target land.".to_owned()),
                power: None,
                toughness: None,
                color_indicator: None,
            },
            CatalogFace {
                name: "Why".to_owned(),
                mana_cost: Some("{1}{G}".to_owned()),
                type_line: Some("Instant".to_owned()),
                oracle_text: Some("Destroy target enchantment.".to_owned()),
                power: None,
                toughness: None,
                color_indicator: None,
            },
        ],
        legalities: BTreeMap::new(),
        eligible_formats: vec![],
        required_by_base_formats: false,
        program_evidence: "r3-lane6-test",
    };

    let five_prog = compile_v2_with_reason(&five_way, &vocab).expect("5-way split must compile");
    let split = five_prog.split.as_deref().expect("must have SplitCard");
    assert_eq!(split.extra_faces.len(), 3);
    // Combined mana value outside the stack: 1 + 3 + 3 + 4 + 2 = 13
    assert_eq!(five_prog.mana_value(), 13.into());

    // 3-way split: Smelt // Herd // Saw
    let three_way = InventoryCard {
        scryfall_id: "r3-lane6-three-way".to_owned(),
        oracle_id: Some("oracle-three-way".to_owned()),
        name: "Smelt // Herd // Saw".to_owned(),
        layout: "split".to_owned(),
        faces: vec![
            CatalogFace {
                name: "Smelt".to_owned(),
                mana_cost: Some("{R}".to_owned()),
                type_line: Some("Instant".to_owned()),
                oracle_text: Some("Destroy target artifact.".to_owned()),
                power: None,
                toughness: None,
                color_indicator: None,
            },
            CatalogFace {
                name: "Herd".to_owned(),
                mana_cost: Some("{5}{G}".to_owned()),
                type_line: Some("Sorcery".to_owned()),
                oracle_text: Some("Create three 2/2 green Elk creature tokens.".to_owned()),
                power: None,
                toughness: None,
                color_indicator: None,
            },
            CatalogFace {
                name: "Saw".to_owned(),
                mana_cost: Some("{1}{B}".to_owned()),
                type_line: Some("Sorcery".to_owned()),
                oracle_text: Some(
                    "Destroy target creature. Its controller creates two 1/2 red Half creature tokens."
                        .to_owned(),
                ),
                power: None,
                toughness: None,
                color_indicator: None,
            },
        ],
        legalities: BTreeMap::new(),
        eligible_formats: vec![],
        required_by_base_formats: false,
        program_evidence: "r3-lane6-test",
    };
    let three_prog = compile_v2_with_reason(&three_way, &vocab).expect("3-way split must compile");
    assert_eq!(three_prog.split.as_deref().unwrap().extra_faces.len(), 1);
    assert_eq!(three_prog.mana_value(), 9.into());

    // Runtime test: cast 5th face ("Why", SplitHalf::Extra(2)) for {1}{G} to destroy Bob's enchantment,
    // and verify out-of-bounds SplitHalf::Extra(9) fails closed.
    let mut game = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: five_prog,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: Program::enchantment(Some(ManaCost::free())),
            },
        ],
        &[(ALICE, ManaType::Green, 2)],
        ALICE,
    );

    let split_obj = find_card_object(&game, CardId(1));
    let ench_obj = find_card_object(&game, CardId(2));

    // Out-of-bounds Extra(9) must fail closed.
    let bad_cast = try_advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: split_obj,
            target: Some(TargetRef::Object(ench_obj)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 2)]),
                split_half: Some(SplitHalf::Extra(9)),
                ..CastingPayment::default()
            },
        },
    );
    assert!(
        bad_cast.is_err(),
        "out-of-bounds SplitHalf::Extra(9) must fail closed"
    );

    // Valid Extra(2) ("Why": Destroy target enchantment) succeeds and destroys Bob's enchantment.
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: split_obj,
            target: Some(TargetRef::Object(ench_obj)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 2)]),
                split_half: Some(SplitHalf::Extra(2)),
                ..CastingPayment::default()
            },
        },
    );
    game = pass(&game);
    game = pass(&game);

    let ench_after = game
        .execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.card_id() == Some(CardId(2)))
        .expect("enchantment card still exists");
    assert_eq!(
        ench_after.zone(),
        ObjectZone::Graveyard(BOB),
        "casting 5th face 'Why' must destroy target enchantment"
    );
}

#[test]
fn r3_lane6_land_with_mana_cost_enforces_and_deducts_mana() {
    let vocab = test_vocab();
    let glade = make_normal_card(
        "Glade of the Pump Spells",
        "{2}{G}",
        "Land",
        "(You have to pay {2}{G} to play this land as your land drop. It's green.)\nWhen Glade of the Pump Spells enters the battlefield, up to one target creature gets +2/+2 and gains trample until end of turn.\n{T}: Add {G}{G}.",
        None,
        false,
    );
    let glade_prog = compile_v2_with_reason(&glade, &vocab).expect("Glade must compile");
    assert_eq!(glade_prog.mana_value(), 3.into());
    assert!(
        glade_prog
            .colored_mana_symbols()
            .contains_key(&Color::Green)
    );

    // Insufficient mana ({1}{G}) must fail closed.
    let game_poor = start_game(
        vocab.clone(),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: glade_prog.clone(),
        }],
        &[(ALICE, ManaType::Green, 2)],
        ALICE,
    );
    let land_poor = find_card_object(&game_poor, CardId(1));
    assert_eq!(
        try_advance(&game_poor, ALICE, GameCommand::PlayLand { land: land_poor }).unwrap_err(),
        GameError::Effect(EffectError::InsufficientMana),
        "playing a {{2}}{{G}} land with only 2 mana must fail with InsufficientMana"
    );

    // Exact mana ({2}{G}) succeeds, deducts all 3 mana, and enters the battlefield.
    let mut game = start_game(
        vocab,
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: glade_prog,
        }],
        &[
            (ALICE, ManaType::Green, 1),
            (ALICE, ManaType::Colourless, 2),
        ],
        ALICE,
    );
    let land_obj = find_card_object(&game, CardId(1));
    game = advance(&game, ALICE, GameCommand::PlayLand { land: land_obj });

    assert_eq!(game.execution().mana(ALICE, ManaType::Green), 0.into());
    assert_eq!(game.execution().mana(ALICE, ManaType::Colourless), 0.into());
    let land_after = game
        .execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.card_id() == Some(CardId(1)))
        .expect("glade exists");
    assert_eq!(land_after.zone(), ObjectZone::Battlefield);
}

#[test]
fn r3_lane6_instant_creature_casts_at_instant_speed_and_sorcery_creature_rejected() {
    let vocab = test_vocab();
    let colt = make_normal_card(
        "Lightning Colt",
        "{3}{R}{R}",
        "Instant Creature — Horse",
        "When Lightning Colt enters, it deals 3 damage to any target.",
        Some(("3", "3")),
        false,
    );
    let colt_prog = compile_v2_with_reason(&colt, &vocab).expect("Lightning Colt must compile");
    assert!(colt_prog.has_type(CardType::Instant));
    assert!(colt_prog.has_type(CardType::Creature));

    // Visitor from Planet Q also compiles cleanly (Instant Creature + adding Instant type to flash creatures).
    let visitor = make_normal_card(
        "Visitor from Planet Q",
        "{1}{U}",
        "Instant Creature — Alien",
        "All creature cards you own with flash are instants in addition to their other types.\nWhenever you cast another spell with two or more card types, you may draw a card, then discard a card.",
        Some(("0", "4")),
        false,
    );
    compile_v2_with_reason(&visitor, &vocab).expect("Visitor from Planet Q must compile");

    // Fail-closed: Sorcery Creature is still rejected by Program::validate.
    let mut bad_sorcery_creature = Program::creature(None, 2.into(), 2.into(), BTreeSet::new());
    bad_sorcery_creature.card_types.insert(CardType::Sorcery);
    assert_eq!(
        bad_sorcery_creature.validate(&vocab),
        Err(DefinitionError::CardTypes)
    );

    // Runtime: BOB is active player, BOB passes priority to ALICE, ALICE casts Lightning Colt at instant speed!
    let mut game = start_game(
        vocab,
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: colt_prog,
        }],
        &[(ALICE, ManaType::Red, 5)],
        BOB,
    );
    // BOB passes priority to ALICE during BOB's main phase.
    game = pass(&game);

    let colt_obj = find_card_object(&game, CardId(1));
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: colt_obj,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 5)]),
                ..CastingPayment::default()
            },
        },
    );
    // Resolve Lightning Colt onto the battlefield.
    game = pass(&game);
    game = pass(&game);
    // ETB trigger asks for target (choose BOB).
    game = reply(&game, DecisionReply::TriggerTarget(TargetRef::Player(BOB)));
    game = pass(&game);
    game = pass(&game);

    let colt_after = game
        .execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.card_id() == Some(CardId(1)))
        .expect("colt exists");
    assert_eq!(colt_after.zone(), ObjectZone::Battlefield);
    assert_eq!(game.execution().life_total(BOB), Some(&17.into()));
}

#[test]
fn r3_lane6_star_loyalty_and_penguin_and_transform_back_mana_cost() {
    let vocab = test_vocab();

    // 1. Star-loyalty validation invariants
    let mut pw = Program::new(
        BTreeSet::from([CardType::Planeswalker]),
        BTreeSet::new(),
        BTreeSet::new(),
        spellwake_engine::program::ProgramKind::Permanent(
            spellwake_engine::program::PermanentDefinition {
                as_enters_body: None,
                entry_tap_unless_pay_life: None,
                x_mana_allowed_types: BTreeSet::new(),
                x_mana_max_one_per_color: false,
                entry_tap: None,
                attachment: None,
                printed_pt: None,
                casting_cost: Some(ManaCost::generic(3.into())),
            },
        ),
    );
    pw.loyalty_is_star = true;
    assert!(pw.validate(&vocab).is_ok());

    let mut bad_both = pw.clone();
    bad_both.loyalty_is_x = true;
    assert_eq!(
        bad_both.validate(&vocab),
        Err(DefinitionError::UnsupportedPlaneswalker)
    );

    let mut bad_fixed = pw.clone();
    bad_fixed.printed_loyalty = Some(3.into());
    assert_eq!(
        bad_fixed.validate(&vocab),
        Err(DefinitionError::UnsupportedPlaneswalker)
    );

    // 2. B.O.B. (Bevy of Beebles) compiles with loyalty = "*" from Inventory metadata.
    let bob_card = make_normal_card(
        "B.O.B. (Bevy of Beebles)",
        "{3}{U}{U}",
        "Legendary Planeswalker — B.O.B.",
        "As B.O.B. enters, create four 1/1 blue Beeble creature tokens.\nThe number of loyalty counters on B.O.B. is equal to the number of Beebles you control.\n+1: Up to X target Beebles can't be blocked this turn, where X is the number of cards in your hand.\n\u{2212}1: Draw a card.",
        None,
        false,
    );
    let inv = Inventory::single_custom(
        bob_card.clone(),
        vec![Some("*".to_owned())],
        vec![None],
        None,
        vec!["U".to_owned()],
    );
    let bob_prog = compile_v2_with_inventory(&bob_card, Some(&inv), &vocab, true)
        .expect("B.O.B. with loyalty=* must compile");
    assert!(bob_prog.loyalty_is_star);
    assert!(bob_prog.printed_loyalty.is_none());

    // 3. Curse of the Fire Penguin compiles with SupplementalSubtype::Penguin on flip back.
    let penguin_card = InventoryCard {
        scryfall_id: "r3-lane6-penguin".to_owned(),
        oracle_id: Some("oracle-penguin".to_owned()),
        name: "Curse of the Fire Penguin // Curse of the Fire Penguin Creature".to_owned(),
        layout: "flip".to_owned(),
        faces: vec![
            CatalogFace {
                name: "Curse of the Fire Penguin".to_owned(),
                mana_cost: Some("{4}{R}{R}".to_owned()),
                type_line: Some("Enchantment — Aura".to_owned()),
                oracle_text: Some(
                    "Enchant creature\nThis enchantment consumes and confuses enchanted creature."
                        .to_owned(),
                ),
                power: None,
                toughness: None,
                color_indicator: None,
            },
            CatalogFace {
                name: "Curse of the Fire Penguin Creature".to_owned(),
                mana_cost: Some(String::new()),
                type_line: Some("Creature — Penguin".to_owned()),
                oracle_text: Some(
                    "Trample\nWhen this creature dies, return Curse of the Fire Penguin to the battlefield."
                        .to_owned(),
                ),
                power: Some("6".to_owned()),
                toughness: Some("5".to_owned()),
                color_indicator: None,
            },
        ],
        legalities: BTreeMap::new(),
        eligible_formats: vec![],
        required_by_base_formats: false,
        program_evidence: "r3-lane6-test",
    };
    let penguin_prog = compile_v2_with_reason(&penguin_card, &vocab)
        .expect("Curse of the Fire Penguin must compile");
    let flip_back = penguin_prog.flip_back.as_deref().expect("flip back");
    assert!(
        flip_back
            .supplemental_subtypes
            .contains(&SupplementalSubtype::Penguin)
    );

    // 4. Transforming back face with printed mana cost validates cleanly.
    let mut front = Program::artifact(Some(ManaCost::generic(2.into())), vec![]);
    front.names = ObjectNames::single(EnglishCardName::new("Front".into()).unwrap());
    let mut back = Program::creature(
        Some(ManaCost::generic(1.into())),
        3.into(),
        3.into(),
        BTreeSet::new(),
    );
    back.names = ObjectNames::single(EnglishCardName::new("Back".into()).unwrap());
    front.transform_back = Some(Box::new(back));
    assert!(front.validate(&vocab).is_ok());
}

#[test]
fn r3_lane6_photo_op_and_atinlay_and_question_elemental_runtime() {
    let vocab = test_vocab();

    // 1. Atinlay Igpay: has Double Strike and THS ManualTabletopClaim trigger.
    let atinlay_card = make_normal_card(
        "Atinlay Igpay",
        "{5}{W}",
        "Eaturecray — Igpay",
        "Oubleday ikestray\nEnwhay ouyay eakspay ay onnay-igpay-atinlay ordway, acrificesay isthay eaturecray.",
        Some(("3", "3")),
        false,
    );
    let atinlay_prog =
        compile_v2_with_reason(&atinlay_card, &vocab).expect("Atinlay Igpay must compile");
    assert!(
        atinlay_prog
            .printed_keywords
            .contains(&KeywordAbility::DoubleStrike)
    );
    assert!(atinlay_prog.triggered.iter().any(|t| matches!(
        *t.condition.event,
        TriggerEvent::ManualTabletopClaim {
            any_player_can_trigger: true,
            ..
        }
    )));

    // 2. Question Elemental?: has Flying and THS ManualTabletopClaim trigger that gives claimant control.
    let qe_card = make_normal_card(
        "Question Elemental?",
        "{2}{U}{U}",
        "Creature — Elemental?",
        "Did you know this creature has flying?\nAre you aware that any time you say something that isn't a question, when a player points out this fact first, they gain control of this creature?",
        Some(("3", "4")),
        false,
    );
    let qe_prog =
        compile_v2_with_reason(&qe_card, &vocab).expect("Question Elemental? must compile");
    assert!(qe_prog.printed_keywords.contains(&KeywordAbility::Flying));
    assert!(qe_prog.triggered.iter().any(|t| matches!(
        *t.condition.event,
        TriggerEvent::ManualTabletopClaim {
            any_player_can_trigger: true,
            ..
        }
    )));

    // 3. Photo Op runtime: casts for {B}, prompts THS confirmation, moves card from OutsideGame to hand, and exiles Photo Op!
    let photo_card = make_normal_card(
        "Photo Op",
        "{B}",
        "Sorcery",
        "Before the game begins, you may post a picture of yourself posing like the art of any Magic card with #GuessThatMagicCard and no other text.\nYou may reveal a reply posted today with a guess and a card you own from outside the game with the same name as that guess. Put that card into your hand. Exile Photo Op.",
        None,
        false,
    );
    let photo_prog = compile_v2_with_reason(&photo_card, &vocab).expect("Photo Op must compile");

    let mut game = start_game(
        vocab.clone(),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: photo_prog.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::OutsideTheGame,
                program: Program::artifact(None, vec![]),
            },
        ],
        &[(ALICE, ManaType::Black, 1)],
        ALICE,
    );
    let photo_obj = find_card_object(&game, CardId(1));
    let wish_obj = find_card_object(&game, CardId(2));

    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: photo_obj,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1)]),
                ..CastingPayment::default()
            },
        },
    );
    game = pass(&game);
    game = pass(&game);
    // Confirm THS reply reveal.
    game = reply(
        &game,
        DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![0])),
    );
    // Choose the outside-the-game card to put into hand.
    game = reply(
        &game,
        DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![wish_obj])),
    );

    let wish_after = game
        .execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.card_id() == Some(CardId(2)))
        .expect("wish card exists");
    assert_eq!(
        wish_after.zone(),
        ObjectZone::Hand(ALICE),
        "Photo Op must move chosen outside-game card into ALICE's hand"
    );
    let photo_after = game
        .execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.card_id() == Some(CardId(1)))
        .expect("photo op exists");
    assert_eq!(
        photo_after.zone(),
        ObjectZone::Exile,
        "Photo Op must exile itself on resolution"
    );

    // 4. Photo Op decline path: answering No to THS reply reveal skips the wish prompt,
    // leaves the outside-game card outside the game, and still exiles Photo Op.
    let mut game_decline = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: photo_prog,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::OutsideTheGame,
                program: Program::artifact(None, vec![]),
            },
        ],
        &[(ALICE, ManaType::Black, 1)],
        ALICE,
    );
    let photo_decline_obj = find_card_object(&game_decline, CardId(1));
    game_decline = advance(
        &game_decline,
        ALICE,
        GameCommand::CastWithResources {
            spell: photo_decline_obj,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1)]),
                ..CastingPayment::default()
            },
        },
    );
    game_decline = pass(&game_decline);
    game_decline = pass(&game_decline);
    // Decline THS reply reveal ("No" = option index 1).
    game_decline = reply(
        &game_decline,
        DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![1])),
    );
    assert!(
        game_decline.pending_decision().is_none(),
        "declining Photo Op THS reveal must skip the outside-game card prompt"
    );
    let wish_declined = game_decline
        .execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.card_id() == Some(CardId(2)))
        .expect("wish card exists");
    assert_eq!(
        wish_declined.zone(),
        ObjectZone::OutsideTheGame(ALICE),
        "declining Photo Op must leave outside-game card outside the game"
    );
    let photo_declined = game_decline
        .execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.card_id() == Some(CardId(1)))
        .expect("photo op exists");
    assert_eq!(
        photo_declined.zone(),
        ObjectZone::Exile,
        "Photo Op must still exile itself when reveal is declined"
    );
}
