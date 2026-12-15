//! End-to-end regression tests for Stage 3 CR bug cluster `18_class_max_speed_exhaust_endure`.
//!
//! Compiles real Scryfall Oracle texts through `spellwake-oracle-compiler` ->
//! `spellwake-card-programs` (`compile_custom_card`) -> live `GameState` execution,
//! verifying:
//! 1. `class_level_static_ability_missing_level_condition` (Barbarian Class, Alchemist's Talent)
//! 2. `max_speed_activation_restriction_dropped` (Goblin Surveyor, Gas Guzzler)
//! 3. `exhaust_activation_never_emits_exhausted_trigger` (Rangers' Aetherhive, Pit Automaton)
//! 4. `endure_off_battlefield_still_prompts_counters` (Anafenza, Unyielding Lineage; Krumar Initiate)

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardCompiled, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{RulesInteger, creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    activated::ActivationOrigin,
    characteristics::KeywordAbility,
    combat::CombatRules,
    effects::{CounterKind, DecisionReply, Program, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    mana::{FloatingMana, ManaAbilityRef, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    toolbox::PromptChoiceReply,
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
        "class-max-speed-exhaust-endure-e2e".into(),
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
        GameId(2018),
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

fn try_submit(
    game: &GameState,
    actor: SeatId,
    command: GameCommand,
) -> Result<GameState, spellwake_engine::game::GameError> {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command,
    })
    .map(|t| t.into_state())
}

fn pass_both(game: GameState) -> GameState {
    let holder = priority_holder(&game);
    let game = submit(&game, holder, GameCommand::Pass);
    let holder = priority_holder(&game);
    submit(&game, holder, GameCommand::Pass)
}

fn resolve_all_no_prompts(mut state: GameState) -> GameState {
    for _ in 0..32 {
        if state.pending_decision().is_some() || state.execution().window().entries().is_empty() {
            return state;
        }
        state = pass_both(state);
    }
    state
}

fn advance_to_next_alice_main(mut state: GameState) -> GameState {
    let start_turn = state.turn().expect("turn").position().number;
    for _ in 0..200 {
        let pos = state.turn().expect("turn").position();
        if pos.number > start_turn
            && state.execution().window().active_player() == ALICE
            && pos.step == Step::PrecombatMain
            && matches!(
                state.execution().window().phase(),
                WindowPhase::Priority(PriorityPhase::Ready { holder }) if holder == ALICE
            )
        {
            return state;
        }
        if let Some(decision) = state.pending_decision() {
            let id = decision.id();
            let chooser = decision.chooser();
            match decision.frame() {
                RuleFrame::Combat(_) => {
                    state = submit(
                        &state,
                        chooser,
                        GameCommand::Reply {
                            decision: id,
                            choice: DecisionReply::DeclareAttackers(vec![]),
                        },
                    );
                    continue;
                }
                other => panic!("unexpected decision during turn advance: {other:?}"),
            }
        }
        let holder = priority_holder(&state);
        state = submit(&state, holder, GameCommand::Pass);
    }
    panic!(
        "failed to advance to next Alice PrecombatMain; turn={:?} phase={:?}",
        state.turn(),
        state.execution().window().phase()
    );
}

// ============================================================================
// 1. class_level_static_ability_missing_level_condition
// ============================================================================

#[test]
fn barbarian_class_level_3_haste_is_gated_on_class_level_3() {
    let barbarian_class = compile_program(
        "Barbarian Class",
        Some("{R}"),
        "Enchantment — Class",
        "(Gain the next level as a sorcery to add its ability.)\nIf you would roll one or more dice, instead roll that many dice plus one and ignore the lowest roll.\n{1}{R}: Level 2\nWhenever you roll one or more dice, target creature you control gets +2/+0 and gains menace until end of turn.\n{2}{R}: Level 3\nCreatures you control have haste.",
        None,
    );
    assert!(
        !barbarian_class.static_conditions.is_empty(),
        "Barbarian Class must gate its Level 3 static ability in static_conditions"
    );
    let level2_id = barbarian_class.activated[0].id;
    let level3_id = barbarian_class.activated[1].id;

    let bear = compile_program(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );

    let state = setup_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                barbarian_class,
            ),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                bear,
            ),
        ],
        vec![floating(ALICE, ManaType::Red, 10)],
    );

    let class_obj = obj(&state, 1);
    let bear_obj = obj(&state, 2);

    // At Level 1: Bear must NOT have Haste (CR 716.2a).
    let eval_l1 = state
        .execution()
        .evaluated_characteristics()
        .expect("eval l1");
    assert!(
        !eval_l1
            .get(bear_obj)
            .expect("bear")
            .has_keyword(KeywordAbility::Haste),
        "At Class Level 1, creatures you control must NOT have haste"
    );

    // Advance to Level 2 ({1}{R}): Bear must STILL NOT have Haste.
    let state = submit(
        &state,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: class_obj,
            ability: level2_id,
            payment: Some(pay(&[(ManaType::Red, 2)])),
        },
    );
    let state = pass_both(state);
    let eval_l2 = state
        .execution()
        .evaluated_characteristics()
        .expect("eval l2");
    assert!(
        !eval_l2
            .get(bear_obj)
            .expect("bear")
            .has_keyword(KeywordAbility::Haste),
        "At Class Level 2, creatures you control must still NOT have haste"
    );

    // Advance to Level 3 ({2}{R}): NOW Bear MUST have Haste!
    let state = submit(
        &state,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: class_obj,
            ability: level3_id,
            payment: Some(pay(&[(ManaType::Red, 3)])),
        },
    );
    let state = pass_both(state);
    let eval_l3 = state
        .execution()
        .evaluated_characteristics()
        .expect("eval l3");
    assert!(
        eval_l3
            .get(bear_obj)
            .expect("bear")
            .has_keyword(KeywordAbility::Haste),
        "At Class Level 3, creatures you control MUST have haste"
    );
}

#[test]
fn alchemists_talent_level_2_treasure_ability_is_gated_on_class_level_2() {
    let alchemists_talent = compile_program(
        "Alchemist's Talent",
        Some("{3}{R}"),
        "Enchantment — Class",
        "(Gain the next level as a sorcery to add its ability.)\nWhen this Class enters, create two tapped Treasure tokens.\n{2}{R}: Level 2\nTreasures you control have \"{T}, Sacrifice this artifact: Add two mana of any one color.\"\n{4}{R}: Level 3\nWhenever you cast a spell, if mana from a Treasure was spent to cast it, this Class deals damage equal to that spell's mana value to each opponent.",
        None,
    );
    assert!(
        !alchemists_talent.static_conditions.is_empty(),
        "Alchemist's Talent must gate its Level 2 static ability in static_conditions"
    );
    let level2_id = alchemists_talent.activated[0].id;

    let treasure = compile_program(
        "Treasure",
        None,
        "Artifact — Treasure",
        "{T}, Sacrifice this artifact: Add one mana of any color.",
        None,
    );

    let state = setup_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                alchemists_talent,
            ),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                treasure,
            ),
        ],
        vec![floating(ALICE, ManaType::Red, 10)],
    );

    let class_obj = obj(&state, 1);
    let treasure_obj = obj(&state, 2);

    // At Level 1: Treasure must NOT have any granted mana ability from Alchemist's Talent.
    let eval_l1 = state
        .execution()
        .evaluated_characteristics()
        .expect("eval l1");
    assert!(
        eval_l1
            .get(treasure_obj)
            .expect("treasure")
            .inherited_mana
            .is_empty(),
        "At Class Level 1, Treasure must NOT have Alchemist's Talent's Level 2 mana ability"
    );

    // Advance to Level 2 ({2}{R}): NOW Treasure MUST have the granted two-mana ability.
    let state = submit(
        &state,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: class_obj,
            ability: level2_id,
            payment: Some(pay(&[(ManaType::Red, 3)])),
        },
    );
    let state = pass_both(state);
    let eval_l2 = state
        .execution()
        .evaluated_characteristics()
        .expect("eval l2");
    assert!(
        !eval_l2
            .get(treasure_obj)
            .expect("treasure")
            .inherited_mana
            .is_empty(),
        "At Class Level 2, Treasure MUST have Alchemist's Talent's granted two-mana ability"
    );
}

// ============================================================================
// 2. max_speed_activation_restriction_dropped
// ============================================================================

#[test]
fn goblin_surveyor_max_speed_graveyard_ability_requires_speed_4() {
    let surveyor = compile_program(
        "Goblin Surveyor",
        Some("{2}{R}"),
        "Creature — Goblin Scout",
        "Start your engines! (If you have no speed, it starts at 1. It increases once on each of your turns when an opponent loses life. Max speed is 4.)\nMax speed — {3}, Exile this card from your graveyard: Draw a card.",
        Some(("3", "2")),
    );
    let ab_id = surveyor.activated[0].id;
    assert!(
        surveyor.activation_tables.restrictions.contains_key(&ab_id),
        "Goblin Surveyor's Max speed activated ability must have a restriction in activation_tables.restrictions"
    );

    let speed_starter = compile_program(
        "Speed Starter",
        Some("{0}"),
        "Artifact",
        "Start your engines!",
        None,
    );
    let ping = compile_program(
        "Ping Opponent",
        Some("{0}"),
        "Sorcery",
        "Target opponent loses 1 life.",
        None,
    );
    let mana_rock = compile_program(
        "Red Lotus",
        Some("{0}"),
        "Artifact",
        "{T}: Add {R}{R}{R}.",
        None,
    );
    let rock_mana_id = mana_rock.mana[0].id;
    let mountain = compile_program("Mountain", None, "Basic Land — Mountain", "", None);

    let mut cards = vec![
        seed(1, ALICE, ObjectDestination::Graveyard, surveyor),
        seed(2, ALICE, ObjectDestination::Hand, speed_starter),
        seed(3, ALICE, ObjectDestination::Hand, ping.clone()),
        seed(4, ALICE, ObjectDestination::Hand, ping.clone()),
        seed(5, ALICE, ObjectDestination::Hand, ping),
        seed(
            6,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            mana_rock,
        ),
    ];
    for n in 10..20 {
        cards.push(seed(
            n,
            ALICE,
            ObjectDestination::LibraryBottom,
            mountain.clone(),
        ));
        cards.push(seed(
            n + 20,
            BOB,
            ObjectDestination::LibraryBottom,
            mountain.clone(),
        ));
    }
    let state = setup_game(cards, vec![floating(ALICE, ManaType::Red, 3)]);

    let surveyor_obj = obj(&state, 1);

    // At speed 0 (< 4): activation MUST fail (CR 702.179d/e).
    assert!(
        try_submit(
            &state,
            ALICE,
            GameCommand::ActivateUntargetedAbility {
                source: surveyor_obj,
                ability: ab_id,
                payment: Some(pay(&[(ManaType::Red, 3)])),
            },
        )
        .is_err(),
        "Goblin Surveyor's Max speed ability must NOT be activatable at speed 0"
    );

    // Start engines (speed 1) + ping opponent on 2 separate Alice turns -> speed 3: STILL must fail!
    let mut state = state;
    let starter = obj(&state, 2);
    state = submit(
        &state,
        ALICE,
        GameCommand::CastUntargeted {
            spell: starter,
            payment: None,
        },
    );
    state = pass_both(state);
    assert_eq!(state.execution().speed(ALICE), 1);

    for card_num in [3u64, 4] {
        let spell = obj(&state, card_num);
        state = submit(
            &state,
            ALICE,
            GameCommand::Cast {
                spell,
                target: TargetRef::Player(BOB),
            },
        );
        state = resolve_all_no_prompts(state);
        state = advance_to_next_alice_main(state);
    }
    assert_eq!(state.execution().speed(ALICE), 3);

    // Tap Red Lotus for {R}{R}{R} and verify speed 3 STILL cannot activate!
    let rock_obj = obj(&state, 6);
    state = submit(
        &state,
        ALICE,
        GameCommand::ActivateMana {
            source: rock_obj,
            ability: ManaAbilityRef::Printed(rock_mana_id),
        },
    );
    assert!(
        try_submit(
            &state,
            ALICE,
            GameCommand::ActivateUntargetedAbility {
                source: surveyor_obj,
                ability: ab_id,
                payment: Some(pay(&[(ManaType::Red, 3)])),
            },
        )
        .is_err(),
        "Goblin Surveyor's Max speed ability must NOT be activatable at speed 3"
    );

    // Ping once more -> speed 4 (max speed): activation MUST succeed and draw a card!
    let ping3 = obj(&state, 5);
    state = submit(
        &state,
        ALICE,
        GameCommand::Cast {
            spell: ping3,
            target: TargetRef::Player(BOB),
        },
    );
    state = resolve_all_no_prompts(state);
    assert_eq!(state.execution().speed(ALICE), 4);

    let hand_before = state
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Hand(ALICE))
        .count();
    state = submit(
        &state,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: surveyor_obj,
            ability: ab_id,
            payment: Some(pay(&[(ManaType::Red, 3)])),
        },
    );
    state = pass_both(state);
    let hand_after = state
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Hand(ALICE))
        .count();
    assert_eq!(
        hand_after,
        hand_before + 1,
        "Alice must have drawn 1 card from Goblin Surveyor"
    );
}

#[test]
fn gas_guzzler_max_speed_sacrifice_ability_requires_speed_4() {
    let gas_guzzler = compile_program(
        "Gas Guzzler",
        Some("{B}"),
        "Creature — Vampire Rogue",
        "Start your engines!\nThis creature enters tapped.\nMax speed — {B}, Sacrifice another creature or Vehicle: Draw a card.",
        Some(("2", "1")),
    );
    let ab_id = gas_guzzler.activated[0].id;
    assert!(
        gas_guzzler
            .activation_tables
            .restrictions
            .contains_key(&ab_id),
        "Gas Guzzler's Max speed activated ability must have a restriction in activation_tables.restrictions"
    );

    let fodder = compile_program(
        "Fodder Goblin",
        Some("{R}"),
        "Creature — Goblin",
        "",
        Some(("1", "1")),
    );
    let ping = compile_program(
        "Ping Opponent",
        Some("{0}"),
        "Sorcery",
        "Target opponent loses 1 life.",
        None,
    );
    let mana_rock = compile_program("Black Rock", Some("{0}"), "Artifact", "{T}: Add {B}.", None);
    let rock_mana_id = mana_rock.mana[0].id;
    let swamp = compile_program("Swamp", None, "Basic Land — Swamp", "", None);

    let mut cards = vec![
        seed(
            1,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            gas_guzzler,
        ),
        seed(
            2,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            fodder,
        ),
        seed(3, ALICE, ObjectDestination::Hand, ping.clone()),
        seed(4, ALICE, ObjectDestination::Hand, ping.clone()),
        seed(5, ALICE, ObjectDestination::Hand, ping),
        seed(
            6,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            mana_rock,
        ),
    ];
    for n in 10..20 {
        cards.push(seed(
            n,
            ALICE,
            ObjectDestination::LibraryBottom,
            swamp.clone(),
        ));
        cards.push(seed(
            n + 20,
            BOB,
            ObjectDestination::LibraryBottom,
            swamp.clone(),
        ));
    }
    let state = setup_game(cards, vec![floating(ALICE, ManaType::Black, 1)]);

    let guzzler_obj = obj(&state, 1);
    let fodder_obj = obj(&state, 2);

    // Gas Guzzler is on battlefield so speed starts at 1 (< 4): activation MUST fail!
    assert_eq!(state.execution().speed(ALICE), 1);
    assert!(
        try_submit(
            &state,
            ALICE,
            GameCommand::ActivateWithCostObjects {
                source: guzzler_obj,
                ability: ab_id,
                granting_effect: None,
                target: None,
                objects: vec![fodder_obj],
                payment: Some(pay(&[(ManaType::Black, 1)])),
            },
        )
        .is_err(),
        "Gas Guzzler's Max speed ability must NOT be activatable at speed 1"
    );

    // Ping opponent across 3 Alice turns -> speed 4 (max speed): activation MUST succeed and draw!
    let mut state = state;
    for (idx, card_num) in [3u64, 4, 5].into_iter().enumerate() {
        let spell = obj(&state, card_num);
        state = submit(
            &state,
            ALICE,
            GameCommand::Cast {
                spell,
                target: TargetRef::Player(BOB),
            },
        );
        state = resolve_all_no_prompts(state);
        if idx < 2 {
            state = advance_to_next_alice_main(state);
        }
    }
    assert_eq!(state.execution().speed(ALICE), 4);

    let rock_obj = obj(&state, 6);
    state = submit(
        &state,
        ALICE,
        GameCommand::ActivateMana {
            source: rock_obj,
            ability: ManaAbilityRef::Printed(rock_mana_id),
        },
    );
    let hand_before = state
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Hand(ALICE))
        .count();
    state = submit(
        &state,
        ALICE,
        GameCommand::ActivateWithCostObjects {
            source: guzzler_obj,
            ability: ab_id,
            granting_effect: None,
            target: None,
            objects: vec![fodder_obj],
            payment: Some(pay(&[(ManaType::Black, 1)])),
        },
    );
    state = pass_both(state);
    let hand_after = state
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Hand(ALICE))
        .count();
    assert_eq!(
        hand_after,
        hand_before + 1,
        "Alice must have drawn 1 card from Gas Guzzler"
    );
}

// ============================================================================
// 3. exhaust_activation_never_emits_exhausted_trigger
// ============================================================================

#[test]
fn rangers_aetherhive_triggers_on_non_mana_exhaust_activation() {
    let aetherhive = compile_program(
        "Rangers' Aetherhive",
        Some("{1}{G}{U}"),
        "Artifact — Vehicle",
        "Vigilance\nWhenever you activate an exhaust ability, create a 1/1 colorless Thopter artifact creature token with flying.\nCrew 1",
        Some(("3", "5")),
    );
    let exhaust_creature = compile_program(
        "Exhaust Runner",
        Some("{1}{G}"),
        "Creature — Elf Scout",
        "Exhaust — {2}: Put a +1/+1 counter on this creature. (Activate each exhaust ability only once.)",
        Some(("2", "2")),
    );
    let exhaust_ab_id = exhaust_creature.activated[0].id;

    let state = setup_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                aetherhive,
            ),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                exhaust_creature,
            ),
        ],
        vec![floating(ALICE, ManaType::Green, 4)],
    );

    let runner_obj = obj(&state, 2);

    let state = submit(
        &state,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: runner_obj,
            ability: exhaust_ab_id,
            payment: Some(pay(&[(ManaType::Green, 2)])),
        },
    );

    // Rangers' Aetherhive trigger + exhaust ability should both be on the stack (2 entries).
    assert_eq!(
        state.execution().window().entries().len(),
        2,
        "Rangers' Aetherhive must trigger when activating a non-mana exhaust ability"
    );

    let state = resolve_all_no_prompts(state);
    let thopter_count = state
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Battlefield && o.card_id().is_none())
        .count();
    assert_eq!(
        thopter_count, 1,
        "Rangers' Aetherhive must create one 1/1 Thopter token"
    );
}

#[test]
fn pit_automaton_ignores_exhaust_mana_ability_and_copies_non_mana_exhaust_ability() {
    let pit_automaton = compile_program(
        "Pit Automaton",
        Some("{2}"),
        "Artifact Creature — Construct",
        "Defender\n{T}: Add {C}{C}. Spend this mana only to activate abilities.\n{2}, {T}: When you next activate an exhaust ability that isn't a mana ability this turn, copy it. You may choose new targets for the copy.",
        Some(("0", "4")),
    );
    let copy_ab_id = pit_automaton.activated[0].id;

    let exhaust_mana_creature = compile_program(
        "Exhaust Mana Dork",
        Some("{1}{G}"),
        "Creature — Elf Druid",
        "Exhaust — {T}: Add {G}{G}.",
        Some(("1", "1")),
    );
    let exhaust_mana_id = exhaust_mana_creature.mana[0].id;

    let exhaust_non_mana_creature = compile_program(
        "Exhaust Striker",
        Some("{1}{R}"),
        "Creature — Goblin",
        "Exhaust — {1}: Put a +1/+1 counter on this creature.",
        Some(("2", "2")),
    );
    let exhaust_non_mana_id = exhaust_non_mana_creature.activated[0].id;

    let mana_rock = compile_program(
        "Red Vault",
        Some("{0}"),
        "Artifact",
        "{T}: Add {R}{R}{R}.",
        None,
    );
    let rock_mana_id = mana_rock.mana[0].id;
    let mountain = compile_program("Mountain", None, "Basic Land — Mountain", "", None);

    let mut cards = vec![
        seed(
            1,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            pit_automaton,
        ),
        seed(
            2,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            exhaust_mana_creature,
        ),
        seed(
            3,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            exhaust_non_mana_creature,
        ),
        seed(
            4,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            mana_rock,
        ),
    ];
    for n in 10..15 {
        cards.push(seed(
            n,
            ALICE,
            ObjectDestination::LibraryBottom,
            mountain.clone(),
        ));
        cards.push(seed(
            n + 20,
            BOB,
            ObjectDestination::LibraryBottom,
            mountain.clone(),
        ));
    }
    let state = setup_game(cards, vec![]);
    // Advance to Alice's next turn so Pit Automaton and Exhaust Mana Dork lose summoning sickness.
    let state = advance_to_next_alice_main(state);

    let pit_obj = obj(&state, 1);
    let mana_dork_obj = obj(&state, 2);
    let striker_obj = obj(&state, 3);
    let rock_obj = obj(&state, 4);
    let state = submit(
        &state,
        ALICE,
        GameCommand::ActivateMana {
            source: rock_obj,
            ability: ManaAbilityRef::Printed(rock_mana_id),
        },
    );

    // 1. Activate Pit Automaton's {2}, {T} delayed trigger and resolve it.
    let state = submit(
        &state,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: pit_obj,
            ability: copy_ab_id,
            payment: Some(pay(&[(ManaType::Red, 2)])),
        },
    );
    let state = pass_both(state);
    assert!(state.execution().window().entries().is_empty());

    // 2. Activate an exhaust MANA ability: Pit Automaton's delayed trigger must NOT fire or be consumed.
    let state = submit(
        &state,
        ALICE,
        GameCommand::ActivateMana {
            source: mana_dork_obj,
            ability: ManaAbilityRef::Printed(exhaust_mana_id),
        },
    );
    assert!(
        state.execution().window().entries().is_empty(),
        "Pit Automaton must NOT trigger on an exhaust mana ability"
    );

    // 3. Activate a NON-MANA exhaust ability: Pit Automaton's delayed trigger MUST fire and copy it!
    let state = submit(
        &state,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: striker_obj,
            ability: exhaust_non_mana_id,
            payment: Some(pay(&[(ManaType::Red, 1)])),
        },
    );
    assert_eq!(
        state.execution().window().entries().len(),
        2,
        "Pit Automaton's delayed trigger must fire on a non-mana exhaust ability"
    );

    let state = resolve_all_no_prompts(state);
    assert_eq!(
        state
            .execution()
            .counters_of_kind(striker_obj, CounterKind::PlusOne),
        2.into(),
        "Original exhaust ability + Pit Automaton's copy must put 2 +1/+1 counters on Exhaust Striker"
    );
}

// ============================================================================
// 4. endure_off_battlefield_still_prompts_counters
// ============================================================================

#[test]
fn anafenza_endure_off_battlefield_creates_spirit_token_without_prompt() {
    let anafenza = compile_program(
        "Anafenza, Unyielding Lineage",
        Some("{2}{W}"),
        "Legendary Creature — Spirit Soldier",
        "Flash\nFirst strike\nWhenever another nontoken creature you control dies, Anafenza, Unyielding Lineage endures 2.",
        Some(("2", "2")),
    );
    let ally = compile_program(
        "Silvercoat Lion",
        Some("{1}{W}"),
        "Creature — Cat",
        "",
        Some(("2", "2")),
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
                anafenza,
            ),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                ally,
            ),
            seed(3, ALICE, ObjectDestination::Hand, murder.clone()),
            seed(4, ALICE, ObjectDestination::Hand, murder),
        ],
        vec![floating(ALICE, ManaType::Black, 6)],
    );

    let anafenza_obj = obj(&state, 1);
    let ally_obj = obj(&state, 2);
    let murder1 = obj(&state, 3);
    let murder2 = obj(&state, 4);

    // Kill the ally -> Anafenza's Endure 2 trigger goes on the stack.
    let state = submit(
        &state,
        ALICE,
        GameCommand::CastPaid {
            spell: murder1,
            target: TargetRef::Object(ally_obj),
            payment: pay(&[(ManaType::Black, 3)]),
        },
    );
    let state = pass_both(state);
    assert_eq!(
        state.execution().window().entries().len(),
        1,
        "Anafenza's Endure 2 trigger must be on the stack"
    );

    // In response to Endure 2, kill Anafenza before Endure 2 resolves.
    let state = submit(
        &state,
        ALICE,
        GameCommand::CastPaid {
            spell: murder2,
            target: TargetRef::Object(anafenza_obj),
            payment: pay(&[(ManaType::Black, 3)]),
        },
    );
    let state = pass_both(state); // Murder resolves -> Anafenza dies

    // Now resolve Anafenza's Endure 2 trigger: under CR 701.63a, since Anafenza is off the
    // battlefield, it MUST NOT prompt for counters — it must immediately create a 2/2 Spirit token!
    let state = pass_both(state);
    assert!(
        state.pending_decision().is_none(),
        "Off-battlefield Endure must NOT prompt for counters vs Spirit token (CR 701.63a)"
    );
    let eval = state.execution().evaluated_characteristics().expect("eval");
    let spirits: Vec<_> = state
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Battlefield && o.card_id().is_none())
        .collect();
    assert_eq!(
        spirits.len(),
        1,
        "Off-battlefield Anafenza Endure 2 must create 1 Spirit token"
    );
    let spirit_pt = eval
        .get(spirits[0].id())
        .expect("spirit eval")
        .power_toughness
        .as_ref()
        .expect("spirit pt");
    assert_eq!(spirit_pt.derived.power, 2.into());
    assert_eq!(spirit_pt.derived.toughness, 2.into());
}

#[test]
fn anafenza_endure_on_battlefield_still_prompts_choice() {
    let anafenza = compile_program(
        "Anafenza, Unyielding Lineage",
        Some("{2}{W}"),
        "Legendary Creature — Spirit Soldier",
        "Flash\nFirst strike\nWhenever another nontoken creature you control dies, Anafenza, Unyielding Lineage endures 2.",
        Some(("2", "2")),
    );
    let ally = compile_program(
        "Silvercoat Lion",
        Some("{1}{W}"),
        "Creature — Cat",
        "",
        Some(("2", "2")),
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
                anafenza,
            ),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                ally,
            ),
            seed(3, ALICE, ObjectDestination::Hand, murder),
        ],
        vec![floating(ALICE, ManaType::Black, 3)],
    );

    let anafenza_obj = obj(&state, 1);
    let ally_obj = obj(&state, 2);
    let murder_obj = obj(&state, 3);

    let state = submit(
        &state,
        ALICE,
        GameCommand::CastPaid {
            spell: murder_obj,
            target: TargetRef::Object(ally_obj),
            payment: pay(&[(ManaType::Black, 3)]),
        },
    );
    let state = pass_both(state); // Murder resolves -> Endure 2 on stack
    let state = pass_both(state); // Endure 2 resolves -> MUST prompt since Anafenza is on battlefield

    let decision = state
        .pending_decision()
        .expect("On-battlefield Endure must prompt controller for counters vs Spirit token")
        .id();
    let state = submit(
        &state,
        ALICE,
        GameCommand::Reply {
            decision,
            choice: DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![0])),
        },
    );
    assert_eq!(
        state
            .execution()
            .counters_of_kind(anafenza_obj, CounterKind::PlusOne),
        2.into(),
        "Choosing option 0 while on battlefield must put 2 +1/+1 counters on Anafenza"
    );
}

#[test]
fn krumar_initiate_endure_x_off_battlefield_creates_x_x_spirit_without_prompt() {
    let krumar = compile_program(
        "Krumar Initiate",
        Some("{1}{B}"),
        "Creature — Orc Cleric",
        "{X}{B}, Pay X life, {T}: This creature endures X. Activate only as a sorcery.",
        Some(("2", "2")),
    );
    let endure_ab_id = krumar.activated[0].id;
    let murder = compile_program(
        "Murder",
        Some("{1}{B}{B}"),
        "Instant",
        "Destroy target creature.",
        None,
    );

    let mana_rock = compile_program(
        "Black Vault",
        Some("{0}"),
        "Artifact",
        "{T}: Add {B}{B}{B}{B}{B}{B}{B}.",
        None,
    );
    let rock_mana_id = mana_rock.mana[0].id;
    let swamp = compile_program("Swamp", None, "Basic Land — Swamp", "", None);

    let mut cards = vec![
        seed(
            1,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            krumar,
        ),
        seed(2, ALICE, ObjectDestination::Hand, murder),
        seed(
            3,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            mana_rock,
        ),
    ];
    for n in 10..15 {
        cards.push(seed(
            n,
            ALICE,
            ObjectDestination::LibraryBottom,
            swamp.clone(),
        ));
        cards.push(seed(
            n + 20,
            BOB,
            ObjectDestination::LibraryBottom,
            swamp.clone(),
        ));
    }
    let state = setup_game(cards, vec![]);
    // Advance to Alice's next turn so Krumar Initiate loses summoning sickness.
    let state = advance_to_next_alice_main(state);

    let krumar_obj = obj(&state, 1);
    let murder_obj = obj(&state, 2);
    let rock_obj = obj(&state, 3);
    let state = submit(
        &state,
        ALICE,
        GameCommand::ActivateMana {
            source: rock_obj,
            ability: ManaAbilityRef::Printed(rock_mana_id),
        },
    );

    // Activate Krumar Initiate with X = 3 ({3}{B}, Pay 3 life, {T}).
    let state = submit(
        &state,
        ALICE,
        GameCommand::ActivateWithRestrictedMana {
            source: krumar_obj,
            ability: endure_ab_id,
            granting_effect: None,
            origin: ActivationOrigin::SelectedCost {
                target: None,
                objects: vec![],
            },
            chosen_x: Some(3.into()),
            payment: Some(pay(&[(ManaType::Black, 4)])),
            restricted_mana: vec![],
        },
    );

    // Kill Krumar Initiate in response before Endure 3 resolves.
    let state = submit(
        &state,
        ALICE,
        GameCommand::CastPaid {
            spell: murder_obj,
            target: TargetRef::Object(krumar_obj),
            payment: pay(&[(ManaType::Black, 3)]),
        },
    );
    let state = pass_both(state); // Murder resolves -> Krumar dies

    // Resolve Endure X (X=3): must NOT prompt; must immediately create a 3/3 Spirit token!
    let state = pass_both(state);
    assert!(
        state.pending_decision().is_none(),
        "Off-battlefield Krumar Initiate Endure X must NOT prompt for counters (CR 701.63a)"
    );
    let eval = state.execution().evaluated_characteristics().expect("eval");
    let spirits: Vec<_> = state
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Battlefield && o.card_id().is_none())
        .collect();
    assert_eq!(
        spirits.len(),
        1,
        "Off-battlefield Krumar Initiate Endure 3 must create 1 Spirit token"
    );
    let spirit_pt = eval
        .get(spirits[0].id())
        .expect("spirit eval")
        .power_toughness
        .as_ref()
        .expect("spirit pt");
    assert_eq!(spirit_pt.derived.power, 3.into());
    assert_eq!(spirit_pt.derived.toughness, 3.into());
}
