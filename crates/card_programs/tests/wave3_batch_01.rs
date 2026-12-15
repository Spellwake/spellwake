//! End-to-end regression tests for Wave 3 Stage 3 CR bug batch `20_wave3_batch_01`.
//!
//! Compiles real Scryfall Oracle texts through `spellwake-oracle-compiler` ->
//! `spellwake-card-programs` (`compile_custom_card`) -> live `GameState` execution,
//! verifying all 3 bug tags:
//! 1. `pilot_token_missing_saddle_power_bonus` (Roadside Assistance, Foul Roads)
//! 2. `dies_trigger_power_ignores_lki` (Stratagem Emulator, Lifeblood Hydra, Dreadhorde Butcher)
//! 3. `mana_ability_lowered_as_stack_activated_ability` (Tendo Ice Bridge, Lake of the Dead, Baldur's Gate)

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardCompiled, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{RulesInteger, creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    combat::CombatRules,
    effects::{DecisionReply, Program, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState},
    mana::{CastingPayment, FloatingMana, ManaAbilityRef, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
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
) -> CustomCardCompiled {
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

fn compile_program(
    name: &str,
    mana_cost: Option<&str>,
    type_line: &str,
    oracle_text: &str,
    pt: Option<(&str, &str)>,
) -> Program {
    let compiled = compile_single(name, mana_cost, type_line, oracle_text, pt);
    *compiled.program.unwrap_or_else(|| {
        panic!(
            "{name} must compile and lower cleanly; report={:?}",
            compiled.report
        )
    })
}

fn setup_game(cards: Vec<SeedCard>, mana: Vec<FloatingMana>) -> GameState {
    let vocab = load_vocab();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "release".into(),
        vocab.rules_revision().into(),
        "catalogue".into(),
        "programs".into(),
        "wave3-batch-01-e2e".into(),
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
        GameId(9201),
        context,
        seed,
        TurnStart {
            number: 2,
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

fn obj(game: &GameState, card: u64) -> ObjectId {
    game.execution()
        .window()
        .cards()
        .current_identity(CardId(card))
        .unwrap_or_else(|| panic!("CardId({card}) not found"))
}

fn zone_of(game: &GameState, card: u64) -> ObjectZone {
    let oid = obj(game, card);
    game.execution()
        .window()
        .cards()
        .get(oid)
        .expect("object exists")
        .zone()
}

fn floating(player: SeatId, mana_type: ManaType, amount: i64) -> FloatingMana {
    FloatingMana {
        player,
        mana_type,
        amount: RulesInteger::from(amount),
    }
}

fn pay(entries: &[(ManaType, i64)]) -> ManaPayment {
    let spend = entries
        .iter()
        .map(|&(mana_type, amount)| ManaSpend {
            mana_type,
            amount: RulesInteger::from(amount),
        })
        .collect();
    ManaPayment {
        spend,
        from_lots: Default::default(),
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

fn submit(game: &GameState, actor: SeatId, command: GameCommand) -> GameState {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command: command.clone(),
    })
    .unwrap_or_else(|e| panic!("command {command:?} by {actor:?} failed: {e:?}"))
    .into_state()
}

fn reply(game: &GameState, choice: DecisionReply) -> GameState {
    let pending = game
        .pending_decision()
        .expect("expected pending decision for reply");
    let id = pending.id();
    let chooser = pending.chooser();
    submit(
        game,
        chooser,
        GameCommand::Reply {
            decision: id,
            choice,
        },
    )
}

fn pass_until_decision_or_empty_stack(mut game: GameState) -> GameState {
    for _ in 0..32 {
        if game.pending_decision().is_some() {
            return game;
        }
        if game.execution().window().entries().is_empty() {
            return game;
        }
        let holder = priority_holder(&game);
        game = submit(&game, holder, GameCommand::Pass);
    }
    panic!(
        "stack did not empty: {:?}",
        game.execution().window().entries()
    );
}

fn battlefield_ids_by_name(game: &GameState, owner: SeatId, name: &str) -> Vec<ObjectId> {
    let eval = game.execution().evaluated_characteristics().expect("eval");
    let token_name = format!("{name} Token");
    eval.objects
        .values()
        .filter(|o| {
            o.zone == ObjectZone::Battlefield
                && o.controller == Some(owner)
                && o.current_names
                    .iter()
                    .any(|n| n.as_str() == name || n.as_str() == token_name)
        })
        .map(|o| o.object)
        .collect()
}

fn mana_pool_amount(game: &GameState, player: SeatId, mana_type: ManaType) -> RulesInteger {
    game.execution().mana(player, mana_type)
}

fn is_tapped(game: &GameState, id: ObjectId) -> bool {
    game.execution()
        .window()
        .cards()
        .get(id)
        .and_then(|c| c.tapped())
        .unwrap_or(false)
}

fn charge_counter_count(game: &GameState, id: ObjectId) -> RulesInteger {
    game.execution()
        .charge_counters()
        .get(&id)
        .cloned()
        .unwrap_or_else(|| 0.into())
}

// ============================================================================
// 1. pilot_token_missing_saddle_power_bonus
// ============================================================================

#[test]
fn roadside_assistance_pilot_token_saddles_mount_and_crews_vehicle() {
    let roadside = compile_program(
        "Roadside Assistance",
        Some("{2}{W}"),
        "Enchantment — Aura",
        "Enchant creature or Vehicle\nWhen this Aura enters, create a 1/1 colorless Pilot creature token with \"This token saddles Mounts and crews Vehicles as though its power were 2 greater.\"\nEnchanted permanent gets +1/+1 and has lifelink.",
        None,
    );
    let bear = compile_program(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );
    let mount = compile_program(
        "Test Mount",
        Some("{2}{W}"),
        "Creature — Horse Mount",
        "Saddle 3",
        Some(("3", "3")),
    );
    let vehicle = compile_program(
        "Test Vehicle",
        Some("{3}"),
        "Artifact — Vehicle",
        "Crew 3",
        Some(("4", "4")),
    );

    let mount_saddle_id = mount.activated[0].id;
    let vehicle_crew_id = vehicle.activated[0].id;

    let state = setup_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, roadside),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                bear,
            ),
            seed(
                3,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                mount,
            ),
            seed(
                4,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                vehicle,
            ),
        ],
        vec![
            floating(ALICE, ManaType::White, 1),
            floating(ALICE, ManaType::Colourless, 2),
        ],
    );

    // Cast Roadside Assistance targeting Grizzly Bears.
    let state = submit(
        &state,
        ALICE,
        GameCommand::CastPaid {
            spell: obj(&state, 1),
            target: TargetRef::Object(obj(&state, 2)),
            payment: pay(&[(ManaType::White, 1), (ManaType::Colourless, 2)]),
        },
    );
    let state = pass_until_decision_or_empty_stack(state);

    let pilots = battlefield_ids_by_name(&state, ALICE, "Pilot");
    assert_eq!(pilots.len(), 1, "expected 1 Pilot token on battlefield");
    let pilot_id = pilots[0];

    // 1. Verify the 1/1 Pilot token can saddle the Saddle 3 Mount alone (1 + 2 >= 3).
    let after_saddle = submit(
        &state,
        ALICE,
        GameCommand::ActivateWithCreatures {
            source: obj(&state, 3),
            ability: mount_saddle_id,
            creatures: vec![pilot_id],
        },
    );
    let after_saddle = pass_until_decision_or_empty_stack(after_saddle);
    assert!(
        is_tapped(&after_saddle, pilot_id),
        "Pilot token should be tapped after saddling Mount"
    );

    // 2. From the pre-saddle state, verify the same 1/1 Pilot token also crews the Crew 3 Vehicle (1 + 2 >= 3).
    let after_crew = submit(
        &state,
        ALICE,
        GameCommand::ActivateWithCreatures {
            source: obj(&state, 4),
            ability: vehicle_crew_id,
            creatures: vec![pilot_id],
        },
    );
    let after_crew = pass_until_decision_or_empty_stack(after_crew);
    let eval = after_crew
        .execution()
        .evaluated_characteristics()
        .expect("eval");
    assert!(
        eval.get(obj(&after_crew, 4)).unwrap().is_creature(),
        "Vehicle should become a creature after being crewed by the 1/1 Pilot token"
    );
}

#[test]
fn foul_roads_pilot_token_saddles_mount() {
    let foul_roads = compile_program(
        "Foul Roads",
        None,
        "Land",
        "This land enters tapped unless you control a Mount or Vehicle.\n{T}: Add {B}.\n{2}{B}, {T}, Sacrifice this land: Create a 1/1 colorless Pilot creature token with \"This token saddles Mounts and crews Vehicles as though its power were 2 greater.\" Activate only as a sorcery.",
        None,
    );
    let mount = compile_program(
        "Test Mount",
        Some("{2}{W}"),
        "Creature — Horse Mount",
        "Saddle 3",
        Some(("3", "3")),
    );

    let foul_roads_token_ability = foul_roads.activated[0].id;
    let mount_saddle_id = mount.activated[0].id;

    let state = setup_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                foul_roads,
            ),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                mount,
            ),
        ],
        vec![
            floating(ALICE, ManaType::Black, 1),
            floating(ALICE, ManaType::Colourless, 2),
        ],
    );

    // Activate Foul Roads' sacrifice ability to create the 1/1 Pilot token.
    let state = submit(
        &state,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: obj(&state, 1),
            ability: foul_roads_token_ability,
            payment: Some(pay(&[(ManaType::Black, 1), (ManaType::Colourless, 2)])),
        },
    );
    let state = pass_until_decision_or_empty_stack(state);

    let pilots = battlefield_ids_by_name(&state, ALICE, "Pilot");
    assert_eq!(pilots.len(), 1, "expected 1 Pilot token from Foul Roads");
    let pilot_id = pilots[0];

    let state = submit(
        &state,
        ALICE,
        GameCommand::ActivateWithCreatures {
            source: obj(&state, 2),
            ability: mount_saddle_id,
            creatures: vec![pilot_id],
        },
    );
    let state = pass_until_decision_or_empty_stack(state);
    assert!(
        is_tapped(&state, pilot_id),
        "Pilot token from Foul Roads should saddle Saddle 3 Mount"
    );
}

// ============================================================================
// 2. dies_trigger_power_ignores_lki
// ============================================================================

#[test]
fn stratagem_emulator_dies_trigger_uses_lki_power() {
    let emulator = compile_program(
        "Stratagem Emulator",
        Some("{3}"),
        "Artifact Creature — Construct",
        "When this creature dies, create X 1/1 colorless Servo artifact creature tokens, where X is its power.",
        Some(("2", "1")),
    );
    let giant_growth = compile_program(
        "Giant Growth",
        Some("{G}"),
        "Instant",
        "Target creature gets +3/+3 until end of turn.",
        None,
    );
    let murder = compile_program(
        "Murder",
        Some("{1}{B}{B}"),
        "Instant",
        "Destroy target creature.",
        None,
    );

    let state = setup_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                emulator,
            ),
            seed(2, ALICE, ObjectDestination::Hand, giant_growth),
            seed(3, ALICE, ObjectDestination::Hand, murder),
        ],
        vec![
            floating(ALICE, ManaType::Green, 1),
            floating(ALICE, ManaType::Black, 2),
            floating(ALICE, ManaType::Colourless, 1),
        ],
    );

    // Pump Stratagem Emulator (2/1 -> 5/4) with Giant Growth.
    let state = submit(
        &state,
        ALICE,
        GameCommand::CastPaid {
            spell: obj(&state, 2),
            target: TargetRef::Object(obj(&state, 1)),
            payment: pay(&[(ManaType::Green, 1)]),
        },
    );
    let state = pass_until_decision_or_empty_stack(state);

    // Destroy Stratagem Emulator with Murder.
    let state = submit(
        &state,
        ALICE,
        GameCommand::CastPaid {
            spell: obj(&state, 3),
            target: TargetRef::Object(obj(&state, 1)),
            payment: pay(&[(ManaType::Black, 2), (ManaType::Colourless, 1)]),
        },
    );
    let state = pass_until_decision_or_empty_stack(state);
    // Creating multiple tokens simultaneously prompts for timestamp ordering (CR 613.7m).
    let state = if let Some(pending) = state.pending_decision() {
        if let spellwake_engine::game::RuleFrame::TimestampOrder(order) = pending.frame() {
            let ids = order.members().iter().map(|m| m.member).collect();
            reply(&state, DecisionReply::TimestampOrder(ids))
        } else {
            panic!("unexpected pending decision: {pending:?}");
        }
    } else {
        state
    };
    let state = pass_until_decision_or_empty_stack(state);

    let servos = battlefield_ids_by_name(&state, ALICE, "Servo");
    assert_eq!(
        servos.len(),
        5,
        "Stratagem Emulator dying as a 5/4 must create 5 tokens using battlefield LKI power (CR 608.2h)"
    );
}

#[test]
fn lifeblood_hydra_dies_trigger_uses_lki_power_with_counters() {
    let hydra = compile_program(
        "Lifeblood Hydra",
        Some("{X}{G}{G}{G}"),
        "Creature — Hydra",
        "Trample\nThis creature enters with X +1/+1 counters on it.\nWhen this creature dies, you gain life and draw cards equal to its power.",
        Some(("0", "0")),
    );
    let murder = compile_program(
        "Murder",
        Some("{1}{B}{B}"),
        "Instant",
        "Destroy target creature.",
        None,
    );
    let forest = compile_program("Forest", None, "Basic Land — Forest", "{T}: Add {G}.", None);

    let state = setup_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, hydra),
            seed(2, ALICE, ObjectDestination::Hand, murder),
            seed(3, ALICE, ObjectDestination::LibraryTop, forest.clone()),
            seed(4, ALICE, ObjectDestination::LibraryTop, forest.clone()),
            seed(5, ALICE, ObjectDestination::LibraryTop, forest.clone()),
            seed(6, ALICE, ObjectDestination::LibraryTop, forest),
        ],
        vec![
            floating(ALICE, ManaType::Green, 3),
            floating(ALICE, ManaType::Black, 2),
            floating(ALICE, ManaType::Colourless, 4),
        ],
    );

    // Cast Lifeblood Hydra with X = 3 -> enters as 3/3 with three +1/+1 counters.
    let state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: obj(&state, 1),
            target: None,
            payment: CastingPayment {
                mana: Some(pay(&[(ManaType::Green, 3), (ManaType::Colourless, 3)])),
                chosen_x: Some(3.into()),
                ..CastingPayment::default()
            },
        },
    );
    let state = pass_until_decision_or_empty_stack(state);

    let hydra_bf = battlefield_ids_by_name(&state, ALICE, "Lifeblood Hydra");
    assert_eq!(hydra_bf.len(), 1);
    let hydra_id = hydra_bf[0];

    let hand_before = state
        .execution()
        .evaluated_characteristics()
        .expect("eval")
        .objects
        .values()
        .filter(|o| o.zone == ObjectZone::Hand(ALICE))
        .count();

    // Destroy the 3/3 Lifeblood Hydra with Murder.
    let state = submit(
        &state,
        ALICE,
        GameCommand::CastPaid {
            spell: obj(&state, 2),
            target: TargetRef::Object(hydra_id),
            payment: pay(&[(ManaType::Black, 2), (ManaType::Colourless, 1)]),
        },
    );
    let state = pass_until_decision_or_empty_stack(state);

    let hand_after = state
        .execution()
        .evaluated_characteristics()
        .expect("eval")
        .objects
        .values()
        .filter(|o| o.zone == ObjectZone::Hand(ALICE))
        .count();

    assert_eq!(
        state.execution().life_total(ALICE),
        Some(&RulesInteger::from(23)),
        "Lifeblood Hydra dying as a 3/3 must gain 3 life using LKI power"
    );
    assert_eq!(
        hand_after,
        hand_before - 1 + 3,
        "Lifeblood Hydra dying as a 3/3 must draw 3 cards using LKI power"
    );
}

#[test]
fn dreadhorde_butcher_dies_trigger_deals_lki_power_damage() {
    let butcher = compile_program(
        "Dreadhorde Butcher",
        Some("{B}{R}"),
        "Creature — Zombie Warrior",
        "Menace, haste\nWhenever this creature deals combat damage to a player or planeswalker, put a +1/+1 counter on it.\nWhen this creature dies, it deals damage equal to its power to any target.",
        Some(("1", "1")),
    );
    let giant_growth = compile_program(
        "Giant Growth",
        Some("{G}"),
        "Instant",
        "Target creature gets +3/+3 until end of turn.",
        None,
    );
    let murder = compile_program(
        "Murder",
        Some("{1}{B}{B}"),
        "Instant",
        "Destroy target creature.",
        None,
    );

    let state = setup_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                butcher,
            ),
            seed(2, ALICE, ObjectDestination::Hand, giant_growth),
            seed(3, ALICE, ObjectDestination::Hand, murder),
        ],
        vec![
            floating(ALICE, ManaType::Green, 1),
            floating(ALICE, ManaType::Black, 2),
            floating(ALICE, ManaType::Colourless, 1),
        ],
    );

    // Pump Dreadhorde Butcher from 1/1 to 4/4.
    let state = submit(
        &state,
        ALICE,
        GameCommand::CastPaid {
            spell: obj(&state, 2),
            target: TargetRef::Object(obj(&state, 1)),
            payment: pay(&[(ManaType::Green, 1)]),
        },
    );
    let state = pass_until_decision_or_empty_stack(state);

    // Murder Dreadhorde Butcher -> dies trigger prompts for target.
    let state = submit(
        &state,
        ALICE,
        GameCommand::CastPaid {
            spell: obj(&state, 3),
            target: TargetRef::Object(obj(&state, 1)),
            payment: pay(&[(ManaType::Black, 2), (ManaType::Colourless, 1)]),
        },
    );
    let state = pass_until_decision_or_empty_stack(state);

    // Choose Bob as the target for Dreadhorde Butcher's dies trigger.
    let state = if state.pending_decision().is_some() {
        reply(&state, DecisionReply::TriggerTarget(TargetRef::Player(BOB)))
    } else {
        state
    };
    let state = pass_until_decision_or_empty_stack(state);

    assert_eq!(
        state.execution().life_total(BOB),
        Some(&RulesInteger::from(16)),
        "Dreadhorde Butcher dying as a 4/4 must deal 4 damage to Bob using LKI power (not printed 1)"
    );
}

// ============================================================================
// 3. mana_ability_lowered_as_stack_activated_ability
// ============================================================================

#[test]
fn tendo_ice_bridge_second_ability_is_mana_ability_without_stack() {
    let tendo = compile_program(
        "Tendo Ice Bridge",
        None,
        "Land",
        "This land enters with a charge counter on it.\n{T}: Add {C}.\n{T}, Remove a charge counter from this land: Add one mana of any color.",
        None,
    );

    assert_eq!(
        tendo.mana.len(),
        2,
        "Tendo Ice Bridge should have 2 mana abilities, got mana={:?}, activated={:?}",
        tendo.mana,
        tendo.activated
    );
    assert!(
        tendo.activated.is_empty(),
        "Tendo Ice Bridge should have 0 stack-based activated abilities"
    );

    let any_color_ability = ManaAbilityRef::Printed(tendo.mana[1].id);

    let state = setup_game(vec![seed(1, ALICE, ObjectDestination::Hand, tendo)], vec![]);

    // Play Tendo Ice Bridge from hand -> enters with 1 charge counter.
    let state = submit(
        &state,
        ALICE,
        GameCommand::PlayLand {
            land: obj(&state, 1),
        },
    );
    let tendo_bf = obj(&state, 1);
    assert_eq!(
        charge_counter_count(&state, tendo_bf),
        RulesInteger::from(1),
        "Tendo Ice Bridge should enter with 1 charge counter"
    );

    // Activate second mana ability ({T}, Remove a charge counter: Add one mana of any color).
    let state = submit(
        &state,
        ALICE,
        GameCommand::ActivateMana {
            source: tendo_bf,
            ability: any_color_ability,
        },
    );
    // Must not use the stack (CR 605.3b).
    assert!(
        state.execution().window().entries().is_empty(),
        "Tendo Ice Bridge mana ability must not use the stack"
    );
    let state = reply(&state, DecisionReply::ManaColor(ManaType::Blue));

    assert!(
        state.execution().window().entries().is_empty(),
        "stack must remain empty after mana color choice"
    );
    assert_eq!(
        mana_pool_amount(&state, ALICE, ManaType::Blue),
        RulesInteger::from(1),
        "Alice should have 1 Blue mana"
    );
    assert_eq!(
        charge_counter_count(&state, tendo_bf),
        RulesInteger::from(0),
        "charge counter should be removed"
    );
    assert!(
        is_tapped(&state, tendo_bf),
        "Tendo Ice Bridge should be tapped"
    );
}

#[test]
fn lake_of_the_dead_sacrifice_swamp_ability_is_mana_ability_without_stack() {
    let lake = compile_program(
        "Lake of the Dead",
        None,
        "Land",
        "If this land would enter, sacrifice a Swamp instead. If you do, put this land onto the battlefield. If you don't, put it into its owner's graveyard.\n{T}: Add {B}.\n{T}, Sacrifice a Swamp: Add {B}{B}{B}{B}.",
        None,
    );
    let swamp = compile_program("Swamp", None, "Basic Land — Swamp", "{T}: Add {B}.", None);

    assert_eq!(
        lake.mana.len(),
        2,
        "Lake of the Dead should have 2 mana abilities, got mana={:?}, activated={:?}",
        lake.mana,
        lake.activated
    );
    assert!(
        lake.activated.is_empty(),
        "Lake of the Dead should have 0 stack-based activated abilities"
    );

    let sac_swamp_ability = ManaAbilityRef::Printed(lake.mana[1].id);

    let state = setup_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                lake,
            ),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                swamp,
            ),
        ],
        vec![],
    );

    let state = submit(
        &state,
        ALICE,
        GameCommand::ActivateManaWithCostObjects {
            source: obj(&state, 1),
            ability: sac_swamp_ability,
            objects: vec![obj(&state, 2)],
        },
    );

    assert!(
        state.execution().window().entries().is_empty(),
        "Lake of the Dead's sacrifice-Swamp mana ability must not use the stack (CR 605.1a / 605.3b)"
    );
    assert_eq!(
        mana_pool_amount(&state, ALICE, ManaType::Black),
        RulesInteger::from(4),
        "Alice should have 4 Black mana"
    );
    assert!(
        is_tapped(&state, obj(&state, 1)),
        "Lake of the Dead should be tapped"
    );
    assert_eq!(
        zone_of(&state, 2),
        ObjectZone::Graveyard(ALICE),
        "sacrificed Swamp should be in Alice's graveyard"
    );
}

#[test]
fn baldurs_gate_second_ability_is_mana_ability_without_stack() {
    let baldurs_gate = compile_program(
        "Baldur's Gate",
        None,
        "Legendary Land — Gate",
        "{T}: Add {C}.\n{2}, {T}: Add X mana of any one color, where X is the number of other Gates you control.",
        None,
    );
    let other_gate = compile_program(
        "Azorius Guildgate",
        None,
        "Land — Gate",
        "{T}: Add {W} or {U}.",
        None,
    );

    assert_eq!(
        baldurs_gate.mana.len(),
        2,
        "Baldur's Gate should have 2 mana abilities, got mana={:?}, activated={:?}",
        baldurs_gate.mana,
        baldurs_gate.activated
    );
    assert!(
        baldurs_gate.activated.is_empty(),
        "Baldur's Gate should have 0 stack-based activated abilities"
    );

    let x_mana_ability = ManaAbilityRef::Printed(baldurs_gate.mana[1].id);

    let state = setup_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                baldurs_gate,
            ),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                other_gate.clone(),
            ),
            seed(
                3,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                other_gate,
            ),
        ],
        vec![floating(ALICE, ManaType::Colourless, 2)],
    );

    let state = submit(
        &state,
        ALICE,
        GameCommand::ActivateManaWithPayment {
            source: obj(&state, 1),
            ability: x_mana_ability,
            payment: pay(&[(ManaType::Colourless, 2)]),
        },
    );
    assert!(
        state.execution().window().entries().is_empty(),
        "Baldur's Gate mana ability must not use the stack (CR 605.1a / 605.3b)"
    );
    let state = reply(&state, DecisionReply::ManaColor(ManaType::Green));

    assert!(
        state.execution().window().entries().is_empty(),
        "stack must remain empty after mana color choice"
    );
    assert_eq!(
        mana_pool_amount(&state, ALICE, ManaType::Green),
        RulesInteger::from(2),
        "Baldur's Gate with 2 other Gates must add 2 Green mana (not counting itself)"
    );
    assert_eq!(
        mana_pool_amount(&state, ALICE, ManaType::Colourless),
        RulesInteger::from(0),
        "2 generic mana cost should have been paid"
    );
    assert!(
        is_tapped(&state, obj(&state, 1)),
        "Baldur's Gate should be tapped"
    );
}
