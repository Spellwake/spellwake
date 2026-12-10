//! End-to-end compile -> lower -> execute regression tests for Stage 3 cluster
//! `07_forecast_and_defiler_discounts`:
//! - Forecast cards (`Writ of Passage`, `Sky Hussar`, `Plumes of Peace`, `Pride of the Clouds`):
//!   CR 702.57a-b restricts Forecast to controller's upkeep and once each turn.
//! - Defiler cycle (`Defiler of Vigor`, `Defiler of Flesh`, `Defiler of Instinct`,
//!   `Defiler of Faith`, `Defiler of Dreams`): `OptionalPayLifeColorDiscount` allows paying
//!   2 life to reduce one colored mana pip on matching permanent spells.

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    activated::ActivatedAbilityId,
    combat::CombatRules,
    effects::{EffectError, SeedCard},
    game::{GameCommand, GameContext, GameError, GameId, GameInput, GameState},
    mana::{FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId},
    priority::{PriorityPhase, SeatId},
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
) -> spellwake_card_programs::custom_card::CustomCardCompiled {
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
    std::thread::Builder::new()
        .stack_size(32 * 1024 * 1024)
        .spawn(move || compile_custom_card(&input, &vocab))
        .expect("spawn compiler thread")
        .join()
        .expect("join compiler thread")
}

fn start_at_step(
    seeds: Vec<SeedCard>,
    mana: Vec<FloatingMana>,
    active: SeatId,
    step: Step,
) -> GameState {
    let vocab = load_vocab();
    let names = Arc::new(NameRules::literal_names());
    let ctx = GameContext::new(
        "release".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "programs".into(),
        "forecast-and-defiler-e2e".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let battlefield_order: Vec<CardId> = seeds
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let mut game = GameState::initialize_scheduled(
        GameId(1),
        ctx,
        GameSeed::with_uniform_life(
            vec![ALICE, BOB],
            active,
            seeds,
            battlefield_order,
            mana,
            20.into(),
            CombatRules::UnrestrictedFreeForAll,
            vocab,
            names,
        ),
        TurnStart { number: 2, step },
    )
    .expect("seed game")
    .into_state();
    for _ in 0..8 {
        match game.execution().window().phase() {
            WindowPhase::Priority(PriorityPhase::Ready { holder }) if holder == active => break,
            WindowPhase::Priority(PriorityPhase::RequiresChecks { candidate }) => {
                game = game
                    .advance(GameInput {
                        basis: game.basis().clone(),
                        actor: candidate,
                        command: GameCommand::Pass,
                    })
                    .expect("pass checks")
                    .into_state();
            }
            _ => break,
        }
    }
    game
}

fn obj(game: &GameState, card: u64) -> ObjectId {
    game.execution()
        .window()
        .cards()
        .current_identity(CardId(card))
        .expect("card identity")
}

fn life_of(game: &GameState, seat: SeatId) -> spellwake_contracts::RulesInteger {
    game.execution()
        .life_total(seat)
        .expect("seat life total")
        .clone()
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
    .map(|c| c.into_state())
}

#[test]
fn forecast_cards_enforce_upkeep_only_and_once_each_turn_end_to_end() {
    let writ = *compile_single(
        "Writ of Passage",
        Some("{U}"),
        "Enchantment — Aura",
        "Enchant creature\nWhenever enchanted creature attacks, if its power is 2 or less, it can't be blocked this turn.\nForecast — {1}{U}, Reveal Writ of Passage from your hand: Target creature with power 2 or less can't be blocked this turn. (Activate only during your upkeep and only once each turn.)",
        None,
    )
    .program
    .expect("Writ of Passage compiles");
    let forecast_id: ActivatedAbilityId = writ.activated[0].id;
    let restriction = writ
        .activation_tables
        .restrictions
        .get(&forecast_id)
        .expect("Writ of Passage Forecast must have restrictions");
    assert!(
        restriction.has_once_each_turn(),
        "Writ of Passage Forecast must be once each turn: {restriction:?}"
    );

    let bear = *compile_single(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    )
    .program
    .expect("Grizzly Bears compiles");

    // 1. PrecombatMain: activating Writ of Passage's Forecast must fail.
    let main_game = start_at_step(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: writ.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear.clone(),
            },
        ],
        vec![FloatingMana {
            player: ALICE,
            mana_type: ManaType::Blue,
            amount: 2.into(),
        }],
        ALICE,
        Step::PrecombatMain,
    );
    assert!(
        matches!(
            try_advance(
                &main_game,
                ALICE,
                GameCommand::ActivateAbility {
                    source: obj(&main_game, 1),
                    ability: forecast_id,
                    target: TargetRef::Object(obj(&main_game, 2)),
                    payment: None,
                },
            ),
            Err(GameError::Effect(EffectError::ActivationConditionNotMet))
        ),
        "Forecast must not be activatable during PrecombatMain"
    );

    // 2. Controller's Upkeep: first activation succeeds, second activation in same turn fails.
    let upkeep_game = start_at_step(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: writ,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear,
            },
        ],
        vec![FloatingMana {
            player: ALICE,
            mana_type: ManaType::Blue,
            amount: 4.into(),
        }],
        ALICE,
        Step::Upkeep,
    );
    let forecast_pay = || {
        Some(ManaPayment {
            spend: vec![ManaSpend {
                mana_type: ManaType::Blue,
                amount: 2.into(),
            }],
            from_lots: std::collections::BTreeMap::new(),
        })
    };
    let after_first = try_advance(
        &upkeep_game,
        ALICE,
        GameCommand::ActivateAbility {
            source: obj(&upkeep_game, 1),
            ability: forecast_id,
            target: TargetRef::Object(obj(&upkeep_game, 2)),
            payment: forecast_pay(),
        },
    )
    .expect("first Forecast activation during own upkeep must succeed");

    assert!(
        matches!(
            try_advance(
                &after_first,
                ALICE,
                GameCommand::ActivateAbility {
                    source: obj(&after_first, 1),
                    ability: forecast_id,
                    target: TargetRef::Object(obj(&after_first, 2)),
                    payment: forecast_pay(),
                },
            ),
            Err(GameError::Effect(EffectError::ActivationConditionNotMet))
        ),
        "second Forecast activation in the same turn must fail"
    );

    // 3. Also verify Plumes of Peace, Pride of the Clouds, and Sky Hussar compile with restrictions.
    for (name, cost, ty, text, pt) in [
        (
            "Plumes of Peace",
            "{1}{W}{U}",
            "Enchantment — Aura",
            "Enchant creature\nEnchanted creature doesn't untap during its controller's untap step.\nForecast — {W}{U}, Reveal Plumes of Peace from your hand: Tap target creature. (Activate only during your upkeep and only once each turn.)",
            None,
        ),
        (
            "Pride of the Clouds",
            "{W}{U}",
            "Creature — Elemental Cat",
            "Flying\nPride of the Clouds gets +1/+1 for each other creature with flying on the battlefield.\nForecast — {2}{W}{U}, Reveal Pride of the Clouds from your hand: Create a 1/1 white and blue Bird creature token with flying. (Activate only during your upkeep and only once each turn.)",
            Some(("1", "1")),
        ),
        (
            "Sky Hussar",
            "{3}{W}{U}",
            "Creature — Human Knight",
            "Flying\nWhen Sky Hussar enters, untap all creatures you control.\nForecast — Tap two untapped white and/or blue creatures you control, Reveal Sky Hussar from your hand: Draw a card. (Activate only during your upkeep and only once each turn.)",
            Some(("4", "3")),
        ),
    ] {
        let prog = compile_single(name, Some(cost), ty, text, pt)
            .program
            .unwrap_or_else(|| panic!("{name} failed to lower"));
        let ab_id = prog.activated[0].id;
        let restr = prog
            .activation_tables
            .restrictions
            .get(&ab_id)
            .unwrap_or_else(|| panic!("{name}: missing Forecast activation restriction"));
        assert!(
            restr.has_once_each_turn(),
            "{name}: missing once-each-turn restriction: {restr:?}"
        );
    }
}

#[test]
fn defiler_cycle_optional_pay_life_color_discount_works_end_to_end() {
    let cases = [
        (
            "Defiler of Vigor",
            "{3}{G}{G}",
            "Creature — Phyrexian Wurm",
            "Trample\nAs an additional cost to cast green permanent spells, you may pay 2 life. Those spells cost {G} less to cast if you paid life this way. This effect reduces only the amount of green mana you pay.\nWhenever you cast a green permanent spell, put a +1/+1 counter on each creature you control.",
            ("6", "6"),
            "Llanowar Elves",
            "{G}",
            "Creature — Elf Druid",
            ("1", "1"),
        ),
        (
            "Defiler of Flesh",
            "{2}{B}{B}",
            "Creature — Phyrexian Horror",
            "Menace\nAs an additional cost to cast black permanent spells, you may pay 2 life. Those spells cost {B} less to cast if you paid life this way. This effect reduces only the amount of black mana you pay.\nWhenever you cast a black permanent spell, target creature you control gets +1/+1 and gains menace until end of turn.",
            ("4", "4"),
            "Typhoid Rats",
            "{B}",
            "Creature — Rat",
            ("1", "1"),
        ),
        (
            "Defiler of Instinct",
            "{2}{R}{R}",
            "Creature — Phyrexian Kavu",
            "First strike\nAs an additional cost to cast red permanent spells, you may pay 2 life. Those spells cost {R} less to cast if you paid life this way. This effect reduces only the amount of red mana you pay.\nWhenever you cast a red permanent spell, Defiler of Instinct deals 1 damage to any target.",
            ("4", "4"),
            "Raging Goblin",
            "{R}",
            "Creature — Goblin Berserker",
            ("1", "1"),
        ),
        (
            "Defiler of Faith",
            "{3}{W}{W}",
            "Creature — Phyrexian Human",
            "Vigilance\nAs an additional cost to cast white permanent spells, you may pay 2 life. Those spells cost {W} less to cast if you paid life this way. This effect reduces only the amount of white mana you pay.\nWhenever you cast a white permanent spell, create a 1/1 white Soldier creature token.",
            ("5", "5"),
            "Savannah Lions",
            "{W}",
            "Creature — Cat",
            ("2", "1"),
        ),
    ];

    for (d_name, d_cost, d_ty, d_text, d_pt, s_name, s_cost, s_ty, s_pt) in cases {
        let defiler = *compile_single(d_name, Some(d_cost), d_ty, d_text, Some(d_pt))
            .program
            .unwrap_or_else(|| panic!("{d_name} failed to lower"));
        let spell = *compile_single(s_name, Some(s_cost), s_ty, "", Some(s_pt))
            .program
            .unwrap_or_else(|| panic!("{s_name} failed to lower"));

        let game = start_at_step(
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: defiler,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: spell,
                },
            ],
            vec![],
            ALICE,
            Step::PrecombatMain,
        );

        let after_cast = try_advance(
            &game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: obj(&game, 2),
                payment: None,
            },
        )
        .unwrap_or_else(|e| panic!("{d_name}: casting {s_name} with 0 mana failed: {e:?}"));

        assert_eq!(
            life_of(&after_cast, ALICE),
            18.into(),
            "{d_name}: expected 2 life paid (20 -> 18)"
        );
    }

    // Defiler of Dreams: cast a {1}{U} blue creature by paying {1} explicitly + 2 life for {U}.
    let defiler_dreams = *compile_single(
        "Defiler of Dreams",
        Some("{3}{U}{U}"),
        "Creature — Phyrexian Sphinx",
        "Flying\nAs an additional cost to cast blue permanent spells, you may pay 2 life. Those spells cost {U} less to cast if you paid life this way. This effect reduces only the amount of blue mana you pay.\nWhenever you cast a blue permanent spell, draw a card.",
        Some(("4", "3")),
    )
    .program
    .expect("Defiler of Dreams compiles");
    let merfolk = *compile_single(
        "Coral Merfolk",
        Some("{1}{U}"),
        "Creature — Merfolk",
        "",
        Some(("2", "1")),
    )
    .program
    .expect("Coral Merfolk compiles");

    let game = start_at_step(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: defiler_dreams,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: merfolk,
            },
        ],
        vec![FloatingMana {
            player: ALICE,
            mana_type: ManaType::Colourless,
            amount: 1.into(),
        }],
        ALICE,
        Step::PrecombatMain,
    );

    let after_cast = try_advance(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: obj(&game, 2),
            payment: Some(ManaPayment {
                spend: vec![ManaSpend {
                    mana_type: ManaType::Colourless,
                    amount: 1.into(),
                }],
                from_lots: std::collections::BTreeMap::new(),
            }),
        },
    )
    .expect("Defiler of Dreams: casting {1}{U} creature with {C} + 2 life must succeed");

    assert_eq!(
        life_of(&after_cast, ALICE),
        18.into(),
        "Defiler of Dreams: expected 2 life paid (20 -> 18)"
    );
}
