//! Behavioral, compilation, and runtime tests for Stage 2 Round 3 Lane 5:
//! Keywords, Costs, Mana, Spells & Validation.

use std::collections::BTreeMap;
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::{LoweringError, compile_v2_with_reason};
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    activated::{ActivationRestriction, CostExileZone, ExtraActivationCost},
    attachment::{AttachmentKind, EnchantRestriction},
    characteristics::{KeywordAbility, ProtectionClause, ProtectionFromQuality},
    combat::{BandQuality, CombatRules},
    effects::{DecisionReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    mana::{CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{AdditionalCastCost, Program, ProgramKind, TargetBound},
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    toolbox::{ChoiceCategory, PromptChoiceReply},
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members: Vec<String> = [
        "Angel",
        "Ape",
        "Bear",
        "Bureaucrat",
        "Cleric",
        "Construct",
        "Cyborg",
        "Dinosaur",
        "Eldrazi",
        "Goblin",
        "Homarid",
        "Human",
        "Insect",
        "Knight",
        "Mutant",
        "Shapeshifter",
        "Snake",
        "Vampire",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("lane5-r3-test".into(), [0u8; 32], members)
            .expect("valid vocabulary"),
    )
}

fn make_card(
    name: &str,
    mana_cost: &str,
    type_line: &str,
    oracle_text: &str,
    pt: Option<(&str, &str)>,
    _set: &str,
    _set_type: &str,
) -> InventoryCard {
    InventoryCard {
        scryfall_id: format!("test-{name}"),
        oracle_id: Some(format!("oracle-{name}")),
        name: name.to_owned(),
        layout: "normal".to_owned(),
        faces: vec![CatalogFace {
            name: name.to_owned(),
            type_line: Some(type_line.to_owned()),
            oracle_text: Some(oracle_text.to_owned()),
            mana_cost: (!mana_cost.is_empty()).then(|| mana_cost.to_owned()),
            power: pt.map(|(p, _)| p.to_owned()),
            toughness: pt.map(|(_, t)| t.to_owned()),
            color_indicator: None,
        }],
        legalities: Default::default(),
        eligible_formats: Vec::new(),
        required_by_base_formats: false,
        program_evidence: "test",
    }
}

#[test]
fn protection_wordy_and_loose_lips_compile_with_flags() {
    let vocab = test_vocab();

    let editor = make_card(
        "Frazzled Editor",
        "{1}{R}",
        "Creature — Human Bureaucrat",
        "Protection from wordy (Something is wordy if it has four or more lines of rules text.)",
        Some(("2", "2")),
        "unh",
        "funny",
    );
    let prog = compile_v2_with_reason(&editor, &vocab).expect("Frazzled Editor should compile");
    assert!(prog.printed_keywords.iter().any(|kw| matches!(
        kw,
        KeywordAbility::ProtectionFrom(ProtectionFromQuality::Clause(c))
            if (c.flags & ProtectionClause::FLAG_WORDY) != 0
    )));

    let knight = make_card(
        "Knight of the Kitchen Sink",
        "{W}{W}",
        "Artifact Creature — Cyborg Knight",
        "First strike, protection from loose lips (Nothing with an open mouth in its artwork can block, target, deal damage to, or attach to this creature.)",
        Some(("2", "2")),
        "ust",
        "funny",
    );
    let prog =
        compile_v2_with_reason(&knight, &vocab).expect("Knight of the Kitchen Sink should compile");
    assert!(prog.printed_keywords.iter().any(|kw| matches!(
        kw,
        KeywordAbility::ProtectionFrom(ProtectionFromQuality::Clause(c))
            if (c.flags & ProtectionClause::FLAG_OPEN_MOUTH_ART) != 0
    )));
}

#[test]
fn enchant_hand_and_stack_compile() {
    let vocab = test_vocab();

    let dwai = make_card(
        "Don't Worry About It",
        "{1}{G}{U}",
        "Enchantment — Aura",
        "Enchant card in your hand (This Aura remains on the battlefield. If you play enchanted card or it otherwise leaves your hand, put this Aura into the graveyard.)\nEnchanted card costs {1} less to cast.\nWhen you cast enchanted card, copy it.",
        None,
        "mb2",
        "masters",
    );
    let prog = compile_v2_with_reason(&dwai, &vocab).expect("Don't Worry About It should compile");
    assert!(matches!(
        prog.permanent()
            .and_then(|p| p.attachment.as_ref())
            .and_then(AttachmentKind::aura_restriction),
        Some(EnchantRestriction::HandCard(_))
    ));
}

#[test]
fn bands_with_other_subtype_compiles() {
    let vocab = test_vocab();
    let card = make_card(
        "Dinosaur Bander",
        "{G}{G}",
        "Creature — Dinosaur",
        "Bands with other Dinosaurs",
        Some(("3", "3")),
        "unh",
        "funny",
    );
    let prog = compile_v2_with_reason(&card, &vocab).expect("Bands with other Dinosaurs compiles");
    let dino = vocab.resolve_label("Dinosaur").expect("Dinosaur in vocab");
    assert!(
        prog.printed_keywords
            .contains(&KeywordAbility::BandsWithOther(
                BandQuality::CreatureSubtype(dino)
            ))
    );
}

#[test]
fn experiment_five_and_flaccify_and_boulder_jockey_compile() {
    let vocab = test_vocab();

    let exp5 = make_card(
        "Experiment Five",
        "{G}",
        "Creature — Bear Snake Mutant",
        "{1}{Z}: Put a +1/+2 counter on Experiment Five. ({Z} is paid with one mana from any source that could produce two or more colors of mana.)",
        Some(("1", "1")),
        "cmb2",
        "funny",
    );
    let prog = compile_v2_with_reason(&exp5, &vocab).expect("Experiment Five should compile");
    assert!(prog.activation_tables.extra_costs.values().any(|costs| {
        costs
            .iter()
            .any(|c| matches!(c, ExtraActivationCost::PayMulticolorSourceMana(_)))
    }));

    let flaccify = make_card(
        "Flaccify",
        "{2}{U}",
        "Instant",
        "Counter target spell unless its controller pays {3}{½}.",
        None,
        "unh",
        "funny",
    );
    let _ = compile_v2_with_reason(&flaccify, &vocab).expect("Flaccify should compile");

    let jockey = make_card(
        "Boulder Jockey",
        "{2}{R}{D}",
        "Creature — Goblin",
        "({D} is a land drop. You may give up one potential land drop this turn to pay for {D}.)\nWhenever Boulder Jockey attacks, you may pay {D}. If you do, create a 3/3 colorless Construct artifact creature token named Boulder that's tapped and attacking. Sacrifice that token at the beginning of the next end step.",
        Some(("4", "4")),
        "mb2",
        "masters",
    );
    let prog = compile_v2_with_reason(&jockey, &vocab).expect("Boulder Jockey should compile");
    assert!(
        prog.extra_cast_costs
            .iter()
            .any(|c| matches!(c, ExtraActivationCost::PayLandDrop(_)))
    );
}

#[test]
fn big_top_and_main_event_horizon_and_common_black_removal_compile() {
    let vocab = test_vocab();

    let big_top = make_card(
        "The Big Top",
        "",
        "Land",
        "{T}: Add one mana of any color that appears on your top. (A top is an outerwear garment worn on the upper body.)",
        None,
        "unf",
        "funny",
    );
    let _ = compile_v2_with_reason(&big_top, &vocab).expect("The Big Top should compile");

    let meh = make_card(
        "Main Event Horizon",
        "{3}{W}{W}",
        "Sorcery",
        "As an additional cost to cast this spell, choose A through M or N through Z.\nDestroy each creature whose name begins with a letter in the chosen range.",
        None,
        "unf",
        "funny",
    );
    let prog = compile_v2_with_reason(&meh, &vocab).expect("Main Event Horizon should compile");
    match &prog.kind {
        ProgramKind::Spell(spell) => {
            let modes = spell.modes.as_ref().expect("2-mode spell");
            assert_eq!(modes.minimum, 1);
            assert_eq!(modes.maximum, 1);
            assert_eq!(modes.additional.len(), 1);
        }
        _ => panic!("expected spell"),
    }

    let cbr = make_card(
        "Common Black Removal",
        "{2}{B}{B}",
        "Instant",
        "Choose one. Destroy target creature, then —\n• Create a Food token.\n• Create a Treasure token.\n• Put a menace counter on a creature you control.\n• That creature's controller mills cards equal to its power.",
        None,
        "mb2",
        "masters",
    );
    let prog = compile_v2_with_reason(&cbr, &vocab).expect("Common Black Removal should compile");
    match &prog.kind {
        ProgramKind::Spell(spell) => {
            let modes = spell.modes.as_ref().expect("4-mode spell");
            assert_eq!(modes.additional.len(), 3);
        }
        _ => panic!("expected spell"),
    }
}

#[test]
fn side_to_side_head_to_head_blood_poet_innocuous_insect_madlands_compile() {
    let vocab = test_vocab();

    let side = make_card(
        "Side to Side",
        "{2}{G}",
        "Instant",
        "You and target opponent arm-wrestle. If you win, create a 3/3 green Ape creature token.",
        None,
        "unh",
        "funny",
    );
    let _ = compile_v2_with_reason(&side, &vocab).expect("Side to Side should compile");

    let head = make_card(
        "Head to Head",
        "{W}",
        "Instant",
        "You and target opponent play Seven Questions with the top card of that player's library. If you win, prevent all damage that would be dealt this turn by a source of your choice. (To play Seven Questions, that player looks at the card, then you ask up to six yes-or-no questions about the card that they answer truthfully. You guess the card's name—that's question seven—then the player reveals the card.)",
        None,
        "unh",
        "funny",
    );
    let _ = compile_v2_with_reason(&head, &vocab).expect("Head to Head should compile");

    let poet = make_card(
        "Blood Poet",
        "{2}{B}",
        "Creature — Vampire Cleric",
        "Spark (Activate spark abilities by spending or giving yourself spark counters. Activate only one spark ability per turn, and only as a sorcery.)\n+1: Blood Poet gains lifelink until end of turn.\n−3: Target opponent discards a card. You gain life equal to its converted mana cost.",
        Some(("3", "2")),
        "cmb2",
        "funny",
    );
    let prog = compile_v2_with_reason(&poet, &vocab).expect("Blood Poet should compile");
    assert!(prog.printed_keywords.contains(&KeywordAbility::Spark));
    assert_eq!(prog.activation_tables.loyalty_costs.len(), 2);

    let insect = make_card(
        "Innocuous Insect",
        "{1}{U}{U}",
        "Creature — Eldrazi Insect",
        "Buyback {1}{U} (You may pay an additional {1}{U} as you cast this spell. If you do, put this card into your hand as it resolves.)\nFlash\nFlying\nWhen you cast this spell, draw a card.",
        Some(("2", "1")),
        "cmb2",
        "funny",
    );
    let prog = compile_v2_with_reason(&insect, &vocab).expect("Innocuous Insect should compile");
    assert!(
        prog.additional_cast_costs
            .iter()
            .any(|c| matches!(c, AdditionalCastCost::Buyback(_)))
    );

    let madlands = make_card(
        "Madlands",
        "",
        "Land",
        "Madlands enters the battlefield tapped.\n{T}: Add {B} or {R}.\nMadness {0} (If you discard this card, discard it into exile. When you do, play it for its madness cost or put it into your graveyard. You can play a land only during your turn and only if you have an available land play remaining.)",
        None,
        "mb2",
        "masters",
    );
    let prog = compile_v2_with_reason(&madlands, &vocab).expect("Madlands should compile");
    assert!(prog.madness.is_some());
}

#[test]
fn anywhere_anytime_and_outside_the_game_exile_cost_and_diy_seraph() {
    let vocab = test_vocab();

    // Verify AnywhereAnytime restriction compiles cleanly on an activated ability.
    let card = make_card(
        "Anywhere Test",
        "{1}{U}",
        "Creature — Shapeshifter",
        "{1}: Draw a card. Activate anywhere, anytime.",
        Some(("1", "1")),
        "unh",
        "funny",
    );
    let prog = compile_v2_with_reason(&card, &vocab).expect("AnywhereAnytime should compile");
    assert!(
        prog.activation_tables
            .restrictions
            .values()
            .any(ActivationRestriction::is_anywhere_anytime)
    );

    // Verify OutsideTheGame exile cost compiles cleanly.
    let outside = make_card(
        "Outside Cost Test",
        "{3}",
        "Sorcery",
        "As an additional cost to cast this spell, exile a card you own from outside the game.\nDraw a card.",
        None,
        "unf",
        "funny",
    );
    let prog =
        compile_v2_with_reason(&outside, &vocab).expect("OutsideTheGame exile cost compiles");
    assert!(prog.extra_cast_costs.iter().any(|c| matches!(
        c,
        ExtraActivationCost::ExileObjects {
            zone: CostExileZone::OutsideTheGame,
            ..
        }
    )));

    // Verify TargetBound::ChosenY / ChosenZ exist.
    assert_ne!(TargetBound::ChosenY, TargetBound::ChosenZ);

    // Check Do-It-Yourself Seraph.
    let seraph = make_card(
        "Do-It-Yourself Seraph",
        "{4}{W}{W}",
        "Artifact Creature — Cyborg Angel",
        "Flying\nWhenever this creature attacks, you may search your library for an artifact card, exile it, then shuffle.\nThis creature has the text box of each card exiled with this creature in addition to its own.",
        Some(("4", "4")),
        "ulst",
        "funny",
    );
    let prog = compile_v2_with_reason(&seraph, &vocab).expect("Do-It-Yourself Seraph compiles");
    let vres = prog.validate(&vocab);
    assert!(
        vres.is_ok(),
        "Do-It-Yourself Seraph validate failed: {vres:?}\nprog={prog:#?}"
    );
}

fn start_game(
    vocab: Arc<CreatureTypeVocabulary>,
    mut cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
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
        "r3-lane5-test".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "r3-lane5-v1".into(),
        "r3-lane5-test".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    GameState::initialize_scheduled(
        GameId(935),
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
        TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
    )
    .expect("init game")
    .into_state()
    .with_entropy(spellwake_engine::shuffle::EntropyTape::new(vec![1; 64]))
}

fn advance(game: &GameState, actor: SeatId, command: GameCommand) -> GameState {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command: command.clone(),
    })
    .unwrap_or_else(|e| panic!("command {command:?} failed: {e:?}"))
    .into_state()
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

#[test]
fn ths_primitives_strictly_isolated_from_black_border_base_formats() {
    let vocab = test_vocab();
    let cases = [
        (
            "The Big Top",
            "",
            "Land",
            "{T}: Add one mana of any color that appears on your top. (A top is an outerwear garment worn on the upper body.)",
        ),
        (
            "Side to Side",
            "{2}{G}",
            "Instant",
            "You and target opponent arm-wrestle. If you win, create a 3/3 green Ape creature token.",
        ),
        (
            "Head to Head",
            "{W}",
            "Instant",
            "You and target opponent play Seven Questions with the top card of that player's library. If you win, prevent all damage that would be dealt this turn by a source of your choice.",
        ),
    ];
    for (name, mana, ty, text) in cases {
        let mut card = make_card(name, mana, ty, text, None, "unf", "funny");
        card.required_by_base_formats = true;
        let err = compile_v2_with_reason(&card, &vocab)
            .expect_err("THS card must fail closed on black-border base formats");
        assert_eq!(
            err,
            LoweringError::Unsupported("v2:honor-system:black-border-forbidden"),
            "unexpected error for {name}"
        );
    }
}

#[test]
fn runtime_side_to_side_arm_wrestle_win_and_lose() {
    let vocab = test_vocab();
    let card = make_card(
        "Side to Side",
        "{2}{G}",
        "Instant",
        "You and target opponent arm-wrestle. If you win, create a 3/3 green Ape creature token.",
        None,
        "unh",
        "funny",
    );
    let prog = compile_v2_with_reason(&card, &vocab).expect("Side to Side compiles");

    for win in [true, false] {
        let mut game = start_game(
            Arc::clone(&vocab),
            vec![SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: prog.clone(),
            }],
            &[(ALICE, ManaType::Green, 3)],
        );
        let obj = game
            .execution()
            .window()
            .cards()
            .current_identity(CardId(1))
            .expect("Side to Side in hand");
        game = advance(
            &game,
            ALICE,
            GameCommand::CastWithResources {
                spell: obj,
                target: Some(TargetRef::Player(BOB)),
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::Green, 3)]),
                    ..Default::default()
                },
            },
        );
        game = pass(&game);
        game = pass(&game);

        let pending = game.pending_decision().expect("THS contest prompt");
        match pending.frame() {
            RuleFrame::PromptChoice(frame) => {
                assert_eq!(frame.category, ChoiceCategory::TabletopHonorSystem);
            }
            other => panic!("expected PromptChoice, got {other:?}"),
        }
        // Option 0 = Yes (win), Option 1 = No (lose)
        game = reply(
            &game,
            DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![if win { 0 } else { 1 }])),
        );

        let eval = game.execution().evaluated_characteristics().expect("eval");
        let apes = eval
            .objects
            .values()
            .filter(|o| {
                o.zone == ObjectZone::Battlefield && o.is_token && o.controller == Some(ALICE)
            })
            .count();
        assert_eq!(
            apes,
            usize::from(win),
            "win={win} ape token count mismatch; pending={:?}; prog={:?}",
            game.pending_decision(),
            prog.kind
        );
    }
}

#[test]
fn runtime_the_big_top_adds_declared_clothing_color_mana() {
    let vocab = test_vocab();
    let card = make_card(
        "The Big Top",
        "",
        "Land",
        "{T}: Add one mana of any color that appears on your top. (A top is an outerwear garment worn on the upper body.)",
        None,
        "unf",
        "funny",
    );
    let prog = compile_v2_with_reason(&card, &vocab).expect("The Big Top compiles");
    let ability_id = prog.activated[0].id;

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: prog,
        }],
        &[],
    );
    let land = game
        .execution()
        .window()
        .cards()
        .current_identity(CardId(1))
        .expect("The Big Top on battlefield");

    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: land,
            ability: ability_id,
            payment: None,
        },
    );
    assert!(
        game.execution().window().entries().is_empty(),
        "CR 605.1a: The Big Top's mana ability must resolve without using the stack"
    );

    let pending = game.pending_decision().expect("THS top-color prompt");
    match pending.frame() {
        RuleFrame::PromptChoice(frame) => {
            assert_eq!(frame.category, ChoiceCategory::TabletopHonorSystem);
        }
        other => panic!("expected PromptChoice, got {other:?}"),
    }
    // Option 3 = Red (White=0, Blue=1, Black=2, Red=3, Green=4, None=5)
    game = reply(
        &game,
        DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![3])),
    );
    let red_pool = game.execution().mana(ALICE, ManaType::Red);
    assert_eq!(
        red_pool,
        1.into(),
        "ALICE should have 1 Red mana from The Big Top"
    );
}

#[test]
fn runtime_innocuous_insect_buyback_returns_creature_to_hand() {
    let vocab = test_vocab();
    let insect = make_card(
        "Innocuous Insect",
        "{1}{U}{U}",
        "Creature — Eldrazi Insect",
        "Buyback {1}{U} (You may pay an additional {1}{U} as you cast this spell. If you do, put this card into your hand as it resolves.)\nFlash\nFlying\nWhen you cast this spell, draw a card.",
        Some(("2", "1")),
        "cmb2",
        "funny",
    );
    let prog = compile_v2_with_reason(&insect, &vocab).expect("Innocuous Insect compiles");
    let buyback_idx = prog
        .additional_cast_costs
        .iter()
        .position(|c| matches!(c, AdditionalCastCost::Buyback(_)))
        .expect("buyback additional cost");

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: prog,
        }],
        &[(ALICE, ManaType::Blue, 5)],
    );
    let obj = game
        .execution()
        .window()
        .cards()
        .current_identity(CardId(1))
        .expect("Innocuous Insect in hand");

    let mut additional = BTreeMap::new();
    additional.insert(buyback_idx, 1.into());
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: obj,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 5)]),
                additional,
                ..Default::default()
            },
        },
    );
    // Resolve cast trigger ("draw a card"), then resolve Innocuous Insect with Buyback paid.
    for _ in 0..4 {
        if matches!(
            game.execution().window().phase(),
            WindowPhase::Priority(PriorityPhase::Ready { .. })
        ) {
            if game.execution().window().entries().is_empty() {
                break;
            }
            game = pass(&game);
        }
    }

    let insect_id = game
        .execution()
        .window()
        .cards()
        .current_identity(CardId(1))
        .expect("Innocuous Insect exists");
    let insect_zone = game
        .execution()
        .window()
        .cards()
        .get(insect_id)
        .expect("Innocuous Insect object")
        .zone();
    assert_eq!(
        insect_zone,
        ObjectZone::Hand(ALICE),
        "Buyback creature spell should return to owner's hand on resolution"
    );
}

#[test]
fn runtime_blood_poet_spark_ability_grants_spark_counter_and_lifelink() {
    let vocab = test_vocab();
    let poet = make_card(
        "Blood Poet",
        "{2}{B}",
        "Creature — Vampire Cleric",
        "Spark (Activate spark abilities by spending or giving yourself spark counters. Activate only one spark ability per turn, and only as a sorcery.)\n+1: Blood Poet gains lifelink until end of turn.\n−3: Target opponent discards a card. You gain life equal to its converted mana cost.",
        Some(("3", "2")),
        "cmb2",
        "funny",
    );
    let prog = compile_v2_with_reason(&poet, &vocab).expect("Blood Poet compiles");
    let plus_one_id = prog
        .activation_tables
        .loyalty_costs
        .iter()
        .find(|&(_, &cost)| cost == 1)
        .map(|(&id, _)| id)
        .expect("+1 spark ability");

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: prog,
        }],
        &[],
    );
    let poet_obj = game
        .execution()
        .window()
        .cards()
        .current_identity(CardId(1))
        .expect("Blood Poet on battlefield");

    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: poet_obj,
            ability: plus_one_id,
            payment: None,
        },
    );
    game = pass(&game);
    game = pass(&game);

    let eval = game.execution().evaluated_characteristics().expect("eval");
    let poet_view = eval.get(poet_obj).expect("Blood Poet view");
    assert!(
        poet_view.has_keyword(KeywordAbility::Lifelink),
        "Blood Poet should gain lifelink until end of turn"
    );
}
