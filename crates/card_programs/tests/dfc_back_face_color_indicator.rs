//! End-to-end regression tests for Stage 3 bug cluster `13_dfc_back_face_color_indicator`.
//!
//! Compiles real Scryfall Oracle texts through `spellwake-oracle-compiler` ->
//! `spellwake-card-programs` (`compile_v2_with_reason` and `compile_custom_card`) ->
//! live `GameState` execution, verifying that transforming, disturb, and
//! daybound/nightbound back faces preserve their printed color indicators (CR 204.1 / 712):
//! 1. `Dennick, Pious Apprentice // Dennick, Pious Apparition` (Disturb, `{White, Blue}`)
//! 2. `Huntmaster of the Fells // Ravager of the Fells` (Transform, `{Red, Green}`)
//! 3. `Ambitious Farmhand // Seasoned Cathar` (Transform, `{White}`)
//! 4. `Suspicious Stowaway // Seafaring Werewolf` (Daybound/Nightbound, `{Blue}`)
//! 5. `Burly Breaker // Dire-Strain Demolisher` (Daybound/Nightbound, `{Green}`)
//! 6. `Tavern Ruffian // Tavern Smasher` (Daybound/Nightbound, `{Red}`)

use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;
use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardCompiled, CustomCardFaceRules, compile_custom_card,
};
use spellwake_card_programs::v2_lowering::compile_v2_with_reason;
use spellwake_content::{BulkMetadata, CatalogFace, InventoryCard, inventory};
use spellwake_contracts::{RulesInteger, creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    characteristics::Color,
    combat::{CombatDecision, CombatRules},
    day_night::DayNight,
    effects::{DecisionReply, OptionalEffectChoice, Program, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    mana::{CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId},
    priority::{PriorityPhase, SeatId},
    setup::GameSeed,
    stack_window::WindowPhase,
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

fn compile_dfc_v2(oracle_id: &str, front: CatalogFace, back: CatalogFace) -> Program {
    let card = InventoryCard {
        scryfall_id: oracle_id.to_owned(),
        oracle_id: Some(oracle_id.to_owned()),
        name: format!("{} // {}", front.name, back.name),
        layout: "transform".to_owned(),
        faces: vec![front, back],
        legalities: BTreeMap::new(),
        eligible_formats: Vec::new(),
        required_by_base_formats: false,
        program_evidence: "test",
    };
    let vocab = load_vocab();
    std::thread::Builder::new()
        .stack_size(32 * 1024 * 1024)
        .spawn(move || compile_v2_with_reason(&card, &vocab))
        .expect("spawn compiler thread")
        .join()
        .expect("join compiler thread")
        .expect("DFC must compile through v2_lowering")
}

fn compile_dfc_custom(front: CustomCardFaceRules, back: CustomCardFaceRules) -> CustomCardCompiled {
    let input = CustomCardCompileInput {
        layout: "transform".to_owned(),
        rarity: "rare".to_owned(),
        faces: vec![front, back],
        set_plugin: None,
    };
    let vocab = load_vocab();
    std::thread::Builder::new()
        .stack_size(32 * 1024 * 1024)
        .spawn(move || compile_custom_card(&input, &vocab))
        .expect("spawn compiler thread")
        .join()
        .expect("join compiler thread")
}

fn setup_game(cards: Vec<SeedCard>, mana: Vec<FloatingMana>) -> GameState {
    let vocab = load_vocab();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "release".into(),
        vocab.rules_revision().into(),
        "catalogue".into(),
        "programs".into(),
        "dfc-back-face-color-indicator-e2e".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let battlefield_order = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let seed = GameSeed::with_uniform_life(
        vec![ALICE, BOB],
        ALICE,
        cards,
        battlefield_order,
        mana,
        20.into(),
        CombatRules::UnrestrictedFreeForAll,
        vocab,
        names,
    );
    GameState::initialize_scheduled(
        GameId(2013),
        context,
        seed,
        TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
    )
    .expect("init")
    .into_state()
    .with_entropy(spellwake_engine::shuffle::EntropyTape::new(vec![1; 64]))
}

fn seed(card: u64, owner: SeatId, destination: ObjectDestination, program: Program) -> SeedCard {
    SeedCard {
        card: CardId(card),
        owner,
        destination,
        program,
    }
}

fn filler_deck(start_id: u64, owner: SeatId, count: u64) -> Vec<SeedCard> {
    (0..count)
        .map(|i| {
            seed(
                start_id + i,
                owner,
                ObjectDestination::LibraryTop,
                Program::creature(
                    Some(spellwake_engine::mana::ManaCost::free()),
                    1.into(),
                    1.into(),
                    BTreeSet::new(),
                ),
            )
        })
        .collect()
}

fn obj(game: &GameState, card: u64) -> ObjectId {
    game.execution()
        .window()
        .cards()
        .current_identity(CardId(card))
        .unwrap_or_else(|| panic!("CardId({card}) not found"))
}

fn submit(game: &GameState, actor: SeatId, command: GameCommand) -> GameState {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command: command.clone(),
    })
    .unwrap_or_else(|e| panic!("command {command:?} by {actor:?} failed: {e:?}"))
    .into_state()
}

fn pay(entries: &[(ManaType, i64)]) -> Option<ManaPayment> {
    let spend = entries
        .iter()
        .map(|&(mana_type, amount)| ManaSpend {
            mana_type,
            amount: RulesInteger::from(amount),
        })
        .collect();
    Some(ManaPayment {
        spend,
        from_lots: Default::default(),
    })
}

fn floating(player: SeatId, mana_type: ManaType, amount: i64) -> FloatingMana {
    FloatingMana {
        player,
        mana_type,
        amount: RulesInteger::from(amount),
    }
}

fn priority_holder(game: &GameState) -> SeatId {
    match game.execution().window().phase() {
        WindowPhase::Priority(PriorityPhase::Ready { holder })
        | WindowPhase::Priority(PriorityPhase::RequiresChecks { candidate: holder }) => holder,
        other => panic!(
            "expected priority, got {other:?}, pending={:?}",
            game.pending_decision()
        ),
    }
}

fn step_decision(game: &GameState) -> GameState {
    let pending = game.pending_decision().expect("pending decision");
    let choice = match pending.frame() {
        RuleFrame::Combat(CombatDecision::Attackers(_)) => {
            DecisionReply::DeclareAttackers(Vec::new())
        }
        RuleFrame::Combat(CombatDecision::Blockers(_)) => {
            DecisionReply::DeclareBlockers(Vec::new())
        }
        RuleFrame::TriggerTarget(_) => DecisionReply::TriggerSlotTargets {
            slot_targets: vec![
                vec![spellwake_engine::targets::TargetRef::Player(BOB)],
                vec![],
            ],
            target_division: vec![],
        },
        RuleFrame::OptionalEffect { .. } => {
            DecisionReply::OptionalEffect(OptionalEffectChoice::Decline)
        }
        other => panic!("unexpected decision frame: {other:?}"),
    };
    submit(
        game,
        pending.chooser(),
        GameCommand::Reply {
            decision: pending.id(),
            choice,
        },
    )
}

fn resolve_stack(mut game: GameState) -> GameState {
    for _ in 0..80 {
        if game.pending_decision().is_some() {
            game = step_decision(&game);
            continue;
        }
        if game.execution().window().entries().is_empty()
            && matches!(
                game.execution().window().phase(),
                WindowPhase::Priority(PriorityPhase::Ready { .. })
            )
        {
            return game;
        }
        let holder = priority_holder(&game);
        game = submit(&game, holder, GameCommand::Pass);
    }
    panic!("stack did not drain within 80 passes");
}

fn advance_to_main(mut game: GameState, target_turn: u64) -> GameState {
    for _ in 0..400 {
        let pos = game.turn().expect("scheduled turn").position();
        if pos.number >= target_turn
            && pos.step == Step::PrecombatMain
            && game.execution().window().entries().is_empty()
            && game.pending_decision().is_none()
            && matches!(
                game.execution().window().phase(),
                WindowPhase::Priority(PriorityPhase::Ready { .. })
            )
        {
            return game;
        }
        if game.pending_decision().is_some() {
            game = step_decision(&game);
            continue;
        }
        let holder = priority_holder(&game);
        game = submit(&game, holder, GameCommand::Pass);
    }
    let pos = game.turn().expect("scheduled turn").position();
    panic!(
        "failed to reach turn {target_turn} main; at turn {} step {:?}",
        pos.number, pos.step
    );
}

#[test]
fn dennick_disturb_back_face_has_white_blue_color_indicator_in_gamestate() {
    let front_face = CatalogFace {
        name: "Dennick, Pious Apprentice".to_owned(),
        type_line: Some("Legendary Creature — Human Soldier".to_owned()),
        oracle_text: Some(
            "Lifelink\nCards in graveyards can't be the targets of spells or abilities.\nDisturb {2}{W}{U}"
                .to_owned(),
        ),
        mana_cost: Some("{W}{U}".to_owned()),
        power: Some("2".to_owned()),
        toughness: Some("3".to_owned()),
        color_indicator: None,
    };
    let back_face = CatalogFace {
        name: "Dennick, Pious Apparition".to_owned(),
        type_line: Some("Legendary Creature — Spirit Soldier".to_owned()),
        oracle_text: Some(
            "Flying\nWhenever one or more creature cards are put into graveyards from anywhere, investigate. This ability triggers only once each turn.\nIf Dennick, Pious Apparition would be put into a graveyard from anywhere, exile it instead."
                .to_owned(),
        ),
        mana_cost: Some(String::new()),
        power: Some("3".to_owned()),
        toughness: Some("2".to_owned()),
        color_indicator: Some(vec!["W".to_owned(), "U".to_owned()]),
    };

    // 1. Verify v2_lowering without Inventory populates disturb.back.color_indicator.
    let v2_prog = compile_dfc_v2(
        "45802eb2-6848-416c-95e0-c1c1ea0620d0",
        front_face,
        back_face,
    );
    let expected = BTreeSet::from([Color::White, Color::Blue]);
    assert_eq!(
        v2_prog
            .disturb
            .as_ref()
            .expect("Dennick must have disturb")
            .back
            .color_indicator,
        Some(expected.clone())
    );

    // 2. Verify full Profile::Current pipeline (`compile_custom_card`) -> live GameState.
    let compiled = compile_dfc_custom(
        CustomCardFaceRules {
            name: "Dennick, Pious Apprentice".to_owned(),
            mana_cost: Some("{W}{U}".to_owned()),
            type_line: "Legendary Creature — Human Soldier".to_owned(),
            oracle_text: "Lifelink\nCards in graveyards can't be the targets of spells or abilities.\nDisturb {2}{W}{U}"
                .to_owned(),
            power: Some("2".to_owned()),
            toughness: Some("3".to_owned()),
            loyalty: None,
            defense: None,
            color_indicator: None,
        },
        CustomCardFaceRules {
            name: "Dennick, Pious Apparition".to_owned(),
            mana_cost: None,
            type_line: "Legendary Creature — Spirit Soldier".to_owned(),
            oracle_text: "Flying\nWhenever one or more creature cards are put into graveyards from anywhere, investigate. This ability triggers only once each turn.\nIf Dennick, Pious Apparition would be put into a graveyard from anywhere, exile it instead."
                .to_owned(),
            power: Some("3".to_owned()),
            toughness: Some("2".to_owned()),
            loyalty: None,
            defense: None,
            color_indicator: Some(vec!["W".to_owned(), "U".to_owned()]),
        },
    );
    let dennick = *compiled.program.expect("Dennick must compile cleanly");
    assert_eq!(
        dennick.disturb.as_ref().unwrap().back.color_indicator,
        Some(expected.clone())
    );

    let mut cards = vec![seed(1, ALICE, ObjectDestination::Graveyard, dennick)];
    cards.extend(filler_deck(100, ALICE, 10));
    cards.extend(filler_deck(200, BOB, 10));
    let mut game = setup_game(
        cards,
        vec![
            floating(ALICE, ManaType::Colourless, 2),
            floating(ALICE, ManaType::White, 1),
            floating(ALICE, ManaType::Blue, 1),
        ],
    );

    let dennick_gy = obj(&game, 1);
    game = submit(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: dennick_gy,
            target: None,
            payment: CastingPayment {
                disturb: true,
                mana: pay(&[
                    (ManaType::Colourless, 2),
                    (ManaType::White, 1),
                    (ManaType::Blue, 1),
                ]),
                ..CastingPayment::default()
            },
        },
    );
    game = resolve_stack(game);

    let bf_id = obj(&game, 1);
    let chars = game
        .execution()
        .current_characteristics(bf_id)
        .expect("characteristics evaluation")
        .expect("Dennick, Pious Apparition on battlefield");
    assert_eq!(chars.defined.colors, expected);
    assert_eq!(chars.current_colors, expected);
}

#[test]
fn huntmaster_transform_back_face_has_red_green_color_indicator_in_gamestate() {
    let front_face = CatalogFace {
        name: "Huntmaster of the Fells".to_owned(),
        type_line: Some("Creature — Human Werewolf".to_owned()),
        oracle_text: Some(
            "Whenever this creature enters or transforms into Huntmaster of the Fells, create a 2/2 green Wolf creature token and you gain 2 life.\nAt the beginning of each upkeep, if no spells were cast last turn, transform Huntmaster of the Fells."
                .to_owned(),
        ),
        mana_cost: Some("{2}{R}{G}".to_owned()),
        power: Some("2".to_owned()),
        toughness: Some("2".to_owned()),
        color_indicator: None,
    };
    let back_face = CatalogFace {
        name: "Ravager of the Fells".to_owned(),
        type_line: Some("Creature — Werewolf".to_owned()),
        oracle_text: Some(
            "Trample\nWhenever this creature transforms into Ravager of the Fells, it deals 2 damage to target opponent or planeswalker and 2 damage to up to one target creature that player or that planeswalker's controller controls.\nAt the beginning of each upkeep, if a player cast two or more spells last turn, transform Ravager of the Fells."
                .to_owned(),
        ),
        mana_cost: Some(String::new()),
        power: Some("4".to_owned()),
        toughness: Some("4".to_owned()),
        color_indicator: Some(vec!["R".to_owned(), "G".to_owned()]),
    };

    let expected = BTreeSet::from([Color::Red, Color::Green]);
    let v2_prog = compile_dfc_v2(
        "582328cd-660d-47a4-bb23-e91e80b9a907",
        front_face,
        back_face,
    );
    assert_eq!(
        v2_prog
            .transform_back
            .as_ref()
            .expect("Huntmaster must have transform_back")
            .color_indicator,
        Some(expected.clone())
    );

    let mut cards = vec![seed(
        1,
        ALICE,
        ObjectDestination::Battlefield { controller: ALICE },
        v2_prog,
    )];
    cards.extend(filler_deck(100, ALICE, 10));
    cards.extend(filler_deck(200, BOB, 10));
    let mut game = setup_game(cards, vec![]);
    // Advance through Turn 1 (no spells cast) into Turn 2 (Bob's turn) upkeep trigger -> transforms!
    game = advance_to_main(game, 2);

    let bf_id = obj(&game, 1);
    let chars = game
        .execution()
        .current_characteristics(bf_id)
        .expect("characteristics evaluation")
        .expect("Ravager of the Fells on battlefield");
    assert_eq!(chars.defined.colors, expected);
    assert_eq!(chars.current_colors, expected);
}

#[test]
fn ambitious_farmhand_transform_back_face_has_white_color_indicator_in_gamestate() {
    let front_face = CatalogFace {
        name: "Ambitious Farmhand".to_owned(),
        type_line: Some("Creature — Human Peasant".to_owned()),
        oracle_text: Some(
            "When this creature enters, you may search your library for a basic Plains card, reveal it, put it into your hand, then shuffle.\nCoven — {1}{W}{W}: Transform this creature. Activate only if you control three or more creatures with different powers."
                .to_owned(),
        ),
        mana_cost: Some("{1}{W}".to_owned()),
        power: Some("1".to_owned()),
        toughness: Some("1".to_owned()),
        color_indicator: None,
    };
    let back_face = CatalogFace {
        name: "Seasoned Cathar".to_owned(),
        type_line: Some("Creature — Human Knight".to_owned()),
        oracle_text: Some("Lifelink".to_owned()),
        mana_cost: Some(String::new()),
        power: Some("3".to_owned()),
        toughness: Some("3".to_owned()),
        color_indicator: Some(vec!["W".to_owned()]),
    };

    let expected = BTreeSet::from([Color::White]);
    let v2_prog = compile_dfc_v2(
        "b85e7ab2-6f57-4b65-8c16-034b342996f0",
        front_face,
        back_face,
    );
    assert_eq!(
        v2_prog
            .transform_back
            .as_ref()
            .expect("Ambitious Farmhand must have transform_back")
            .color_indicator,
        Some(expected.clone())
    );

    let ability_id = v2_prog
        .activated
        .first()
        .expect("Ambitious Farmhand must have activated transform ability")
        .id;

    // Seed Ambitious Farmhand (1/1) plus a 2/2 and a 3/3 so Coven (3 distinct powers) is satisfied.
    let mut cards = vec![
        seed(
            1,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            v2_prog,
        ),
        seed(
            2,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            Program::creature(
                Some(spellwake_engine::mana::ManaCost::free()),
                2.into(),
                2.into(),
                BTreeSet::new(),
            ),
        ),
        seed(
            3,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            Program::creature(
                Some(spellwake_engine::mana::ManaCost::free()),
                3.into(),
                3.into(),
                BTreeSet::new(),
            ),
        ),
    ];
    cards.extend(filler_deck(100, ALICE, 10));
    cards.extend(filler_deck(200, BOB, 10));
    let mut game = setup_game(
        cards,
        vec![
            floating(ALICE, ManaType::Colourless, 1),
            floating(ALICE, ManaType::White, 2),
        ],
    );

    let farmhand_id = obj(&game, 1);
    game = submit(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: farmhand_id,
            ability: ability_id,
            payment: pay(&[(ManaType::Colourless, 1), (ManaType::White, 2)]),
        },
    );
    game = resolve_stack(game);

    let chars = game
        .execution()
        .current_characteristics(farmhand_id)
        .expect("characteristics evaluation")
        .expect("Seasoned Cathar on battlefield");
    assert_eq!(chars.defined.colors, expected);
    assert_eq!(chars.current_colors, expected);
}

#[test]
fn daybound_nightbound_back_faces_have_printed_color_indicators_in_gamestate() {
    let cases = [
        (
            "da412474-1da8-409b-bd7b-87cbfc239fb0",
            CatalogFace {
                name: "Suspicious Stowaway".to_owned(),
                type_line: Some("Creature — Human Rogue Werewolf".to_owned()),
                oracle_text: Some(
                    "This creature can't be blocked.\nWhenever this creature deals combat damage to a player, draw a card, then discard a card.\nDaybound"
                        .to_owned(),
                ),
                mana_cost: Some("{1}{U}".to_owned()),
                power: Some("1".to_owned()),
                toughness: Some("1".to_owned()),
                color_indicator: None,
            },
            CatalogFace {
                name: "Seafaring Werewolf".to_owned(),
                type_line: Some("Creature — Werewolf".to_owned()),
                oracle_text: Some(
                    "This creature can't be blocked.\nWhenever this creature deals combat damage to a player, draw a card.\nNightbound"
                        .to_owned(),
                ),
                mana_cost: Some(String::new()),
                power: Some("2".to_owned()),
                toughness: Some("1".to_owned()),
                color_indicator: Some(vec!["U".to_owned()]),
            },
            BTreeSet::from([Color::Blue]),
        ),
        (
            "4cbfb898-e1ca-4e34-9cb2-11ba50272984",
            CatalogFace {
                name: "Burly Breaker".to_owned(),
                type_line: Some("Creature — Human Werewolf".to_owned()),
                oracle_text: Some("Ward {1}\nDaybound".to_owned()),
                mana_cost: Some("{3}{G}{G}".to_owned()),
                power: Some("6".to_owned()),
                toughness: Some("5".to_owned()),
                color_indicator: None,
            },
            CatalogFace {
                name: "Dire-Strain Demolisher".to_owned(),
                type_line: Some("Creature — Werewolf".to_owned()),
                oracle_text: Some("Ward {3}\nNightbound".to_owned()),
                mana_cost: Some(String::new()),
                power: Some("8".to_owned()),
                toughness: Some("7".to_owned()),
                color_indicator: Some(vec!["G".to_owned()]),
            },
            BTreeSet::from([Color::Green]),
        ),
        (
            "73a3b9a1-37a0-469a-9557-8c118a1ee78f",
            CatalogFace {
                name: "Tavern Ruffian".to_owned(),
                type_line: Some("Creature — Human Warrior Werewolf".to_owned()),
                oracle_text: Some("Daybound".to_owned()),
                mana_cost: Some("{3}{R}".to_owned()),
                power: Some("2".to_owned()),
                toughness: Some("5".to_owned()),
                color_indicator: None,
            },
            CatalogFace {
                name: "Tavern Smasher".to_owned(),
                type_line: Some("Creature — Werewolf".to_owned()),
                oracle_text: Some("Nightbound".to_owned()),
                mana_cost: Some(String::new()),
                power: Some("6".to_owned()),
                toughness: Some("5".to_owned()),
                color_indicator: Some(vec!["R".to_owned()]),
            },
            BTreeSet::from([Color::Red]),
        ),
    ];

    for (oracle_id, front, back, expected_colors) in cases {
        let name = back.name.clone();
        let prog = compile_dfc_v2(oracle_id, front, back);
        assert_eq!(
            prog.nightbound_back
                .as_ref()
                .expect("Daybound card must have nightbound_back")
                .color_indicator,
            Some(expected_colors.clone()),
            "{name} nightbound_back color_indicator"
        );

        let mut cards = vec![seed(
            1,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            prog,
        )];
        cards.extend(filler_deck(100, ALICE, 10));
        cards.extend(filler_deck(200, BOB, 10));
        let mut game = setup_game(cards, vec![]);
        // Daybound permanent on battlefield starts Day; passing Turn 1 with 0 spells cast transitions to Night on Turn 2!
        game = advance_to_main(game, 2);
        assert_eq!(
            game.execution().day_night(),
            DayNight::Night,
            "{name} should have transitioned to Night"
        );

        let bf_id = obj(&game, 1);
        let chars = game
            .execution()
            .current_characteristics(bf_id)
            .expect("characteristics evaluation")
            .expect("Nightbound back-face on battlefield");
        assert_eq!(
            chars.defined.colors, expected_colors,
            "{name} defined.colors"
        );
        assert_eq!(
            chars.current_colors, expected_colors,
            "{name} current_colors"
        );
    }
}

#[test]
fn scryfall_jsonl_inventory_card_compiles_with_back_color_indicator_without_inventory() {
    let raw = serde_json::json!({
        "object": "card",
        "id": "scry-tavern",
        "oracle_id": "73a3b9a1-37a0-469a-9557-8c118a1ee78f",
        "name": "Tavern Ruffian // Tavern Smasher",
        "layout": "transform",
        "card_faces": [
            {
                "name": "Tavern Ruffian",
                "mana_cost": "{3}{R}",
                "type_line": "Creature — Human Warrior Werewolf",
                "oracle_text": "Daybound",
                "power": "2",
                "toughness": "5"
            },
            {
                "name": "Tavern Smasher",
                "mana_cost": "",
                "type_line": "Creature — Werewolf",
                "oracle_text": "Nightbound",
                "power": "6",
                "toughness": "5",
                "color_indicator": ["R"]
            }
        ],
        "legalities": {
            "commander": "legal",
            "standard": "not_legal",
            "pioneer": "legal",
            "modern": "legal",
            "legacy": "legal",
            "vintage": "legal"
        }
    });
    let jsonl = format!("{raw}\n");
    let meta = BulkMetadata {
        object: "bulk_data".to_owned(),
        id: "test".to_owned(),
        kind: "oracle_cards".to_owned(),
        updated_at: "2026-12-11T00:00:00Z".to_owned(),
        jsonl_download_uri: "https://data.scryfall.io/oracle-cards/test.jsonl.gz".to_owned(),
        compressed_size: jsonl.len() as u64,
    };
    let inv = inventory(Cursor::new(jsonl.as_bytes()), meta, "0".repeat(64))
        .expect("parse Scryfall JSONL");
    let card = &inv.cards[0];
    assert_eq!(card.faces[1].color_indicator, Some(vec!["R".to_owned()]));

    // Compiling the InventoryCard alone (without passing &Inventory) still preserves Red!
    let vocab = load_vocab();
    let card_clone = card.clone();
    let prog = std::thread::Builder::new()
        .stack_size(32 * 1024 * 1024)
        .spawn(move || compile_v2_with_reason(&card_clone, &vocab))
        .expect("spawn compiler thread")
        .join()
        .expect("join compiler thread")
        .expect("Tavern Ruffian compiles");
    assert_eq!(
        prog.nightbound_back
            .as_ref()
            .expect("nightbound_back")
            .color_indicator,
        Some(BTreeSet::from([Color::Red]))
    );
}
