//! End-to-end regression tests for Stage 3 bug cluster `11_remove_all_counters_cost`.
//!
//! Compiles real Scryfall Oracle texts through `spellwake-oracle-compiler` ->
//! `spellwake-card-programs` (`compile_custom_card`) -> live `GameState` execution,
//! verifying that `Remove all <kind> counters from ~` activation costs lower to
//! `CounterCostDelta::RemoveAll` (not `RemoveX`), reject illegal partial `chosen_x`
//! removals, accept normal activation without `chosen_x`, remove all counters of that
//! kind, and bind `PaidNamedCounters` to the total number of counters removed.

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardCompiled, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{RulesInteger, creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    activated::{ActivatedAbilityId, ActivationOrigin, CounterCostDelta, SourceCost},
    combat::CombatRules,
    effects::{CounterKind, DecisionReply, Program, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState},
    mana::{FloatingMana, ManaPayment, ManaSpend, ManaType},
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
        "remove-all-counters-cost-e2e".into(),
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
        GameId(2011),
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

fn try_submit(game: &GameState, actor: SeatId, command: GameCommand) -> Result<GameState, String> {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command,
    })
    .map(|outcome| outcome.into_state())
    .map_err(|e| format!("{e:?}"))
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

fn resolve_stack(mut game: GameState) -> GameState {
    for _ in 0..40 {
        if game.pending_decision().is_some() {
            return game;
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
    panic!("stack did not drain within 40 passes");
}

fn find_battlefield_tokens(game: &GameState) -> Vec<ObjectId> {
    game.execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Battlefield && o.is_token())
        .map(|o| o.id())
        .collect()
}

fn pt_of(game: &GameState, id: ObjectId) -> (RulesInteger, RulesInteger) {
    let eval = game.execution().evaluated_characteristics().expect("eval");
    let pt = eval
        .get(id)
        .expect("object view")
        .power_toughness
        .as_ref()
        .expect("creature P/T");
    (pt.derived.power.clone(), pt.derived.toughness.clone())
}

fn vanilla_creature(name: &str, pt: (&str, &str)) -> Program {
    compile_program(name, Some("{2}"), "Creature — Bear", "", Some(pt))
}

fn plain_land(name: &str) -> Program {
    compile_program(name, None, "Basic Land — Forest", "{T}: Add {G}.", None)
}

#[test]
fn vish_kal_remove_all_plus_one_counters_e2e() {
    let vish_kal = compile_program(
        "Vish Kal, Blood Arbiter",
        Some("{4}{W}{B}{B}"),
        "Legendary Creature — Vampire",
        "Flying, lifelink\nSacrifice a creature: Put X +1/+1 counters on Vish Kal, Blood Arbiter, where X is the sacrificed creature's power.\nRemove all +1/+1 counters from Vish Kal: Target creature gets -X/-X until end of turn, where X is the number of +1/+1 counters removed this way.",
        Some(("5", "5")),
    );

    // Verify IR lowering uses CounterCostDelta::RemoveAll (not RemoveX).
    let remove_ability = vish_kal
        .activated
        .iter()
        .find(|ab| {
            matches!(
                ab.source_cost,
                SourceCost::Counter {
                    kind: CounterKind::PlusOne,
                    delta: CounterCostDelta::RemoveAll,
                    tap_source: false,
                    sacrifice_source: false,
                }
            )
        })
        .expect("Vish Kal must lower 'Remove all +1/+1 counters' to CounterCostDelta::RemoveAll");
    let remove_id = remove_ability.id;

    let sac_ability = vish_kal
        .activated
        .iter()
        .find(|ab| ab.id != remove_id)
        .expect("Vish Kal sacrifice ability");
    let sac_id = sac_ability.id;

    let fodder = vanilla_creature("Fodder", ("3", "3"));
    let target_creature = vanilla_creature("Target Beast", ("5", "5"));

    let mut game = setup_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                vish_kal,
            ),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                fodder,
            ),
            seed(
                3,
                BOB,
                ObjectDestination::Battlefield { controller: BOB },
                target_creature,
            ),
        ],
        vec![],
    );

    let vish_id = obj(&game, 1);
    let fodder_id = obj(&game, 2);
    let target_id = obj(&game, 3);

    // First, sacrifice the 3/3 fodder to put 3 +1/+1 counters on Vish Kal (5/5 -> 8/8).
    game = submit(
        &game,
        ALICE,
        GameCommand::ActivateWithCostObjects {
            source: vish_id,
            ability: sac_id,
            granting_effect: None,
            target: None,
            objects: vec![fodder_id],
            payment: None,
        },
    );
    game = resolve_stack(game);

    assert_eq!(pt_of(&game, vish_id), (8.into(), 8.into()));
    assert_eq!(
        game.execution()
            .counters_of_kind(vish_id, CounterKind::PlusOne),
        RulesInteger::from(3),
    );

    // Partial removal via chosen_x = 1 must be rejected.
    let partial_err = try_submit(
        &game,
        ALICE,
        GameCommand::ActivateWithRestrictedMana {
            source: vish_id,
            ability: remove_id,
            granting_effect: None,
            origin: ActivationOrigin::Targeted(TargetRef::Object(target_id)),
            payment: None,
            chosen_x: Some(RulesInteger::from(1)),
            restricted_mana: vec![],
        },
    );
    assert!(
        partial_err.is_err(),
        "partial chosen_x removal must be rejected for RemoveAll cost"
    );

    // Normal ActivateAbility without chosen_x succeeds and removes all 3 counters.
    game = submit(
        &game,
        ALICE,
        GameCommand::ActivateAbility {
            source: vish_id,
            ability: remove_id,
            target: TargetRef::Object(target_id),
            payment: None,
        },
    );
    assert_eq!(
        game.execution()
            .counters_of_kind(vish_id, CounterKind::PlusOne),
        RulesInteger::from(0),
        "all +1/+1 counters must be removed as cost"
    );
    game = resolve_stack(game);

    assert_eq!(pt_of(&game, vish_id), (5.into(), 5.into()));
    assert_eq!(
        pt_of(&game, target_id),
        (2.into(), 2.into()),
        "target 5/5 must get -3/-3 -> 2/2"
    );

    // CR 118.3 / ruling: activating with 0 +1/+1 counters is also legal (X = 0).
    game = submit(
        &game,
        ALICE,
        GameCommand::ActivateAbility {
            source: vish_id,
            ability: remove_id,
            target: TargetRef::Object(target_id),
            payment: None,
        },
    );
    game = resolve_stack(game);
    assert_eq!(pt_of(&game, target_id), (2.into(), 2.into()));
}

#[test]
fn geometric_nexus_remove_all_charge_counters_e2e() {
    let nexus = compile_program(
        "Geometric Nexus",
        Some("{2}"),
        "Artifact",
        "Whenever a player casts an instant or sorcery spell, put a charge counter on Geometric Nexus.\n{6}, {T}, Remove all charge counters from Geometric Nexus: Create a 0/0 green and blue Fractal creature token. Put X +1/+1 counters on it, where X is the number of charge counters removed this way.",
        None,
    );

    let ability = nexus
        .activated
        .iter()
        .find(|ab| {
            matches!(
                ab.source_cost,
                SourceCost::Counter {
                    kind: CounterKind::Charge,
                    delta: CounterCostDelta::RemoveAll,
                    tap_source: true,
                    sacrifice_source: false,
                }
            )
        })
        .expect("Geometric Nexus must lower to CounterCostDelta::RemoveAll");
    let ability_id = ability.id;

    let cantrip = compile_program("Opt-Like", Some("{U}"), "Instant", "You gain 1 life.", None);

    let mut game = setup_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                nexus,
            ),
            seed(2, ALICE, ObjectDestination::Hand, cantrip.clone()),
            seed(3, ALICE, ObjectDestination::Hand, cantrip.clone()),
            seed(4, ALICE, ObjectDestination::Hand, cantrip),
        ],
        vec![
            floating(ALICE, ManaType::Blue, 3),
            floating(ALICE, ManaType::Colourless, 6),
        ],
    );

    let nexus_id = obj(&game, 1);

    // Cast 3 instants to put 3 charge counters on Geometric Nexus.
    for card_num in [2u64, 3, 4] {
        let spell_id = obj(&game, card_num);
        game = submit(
            &game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: spell_id,
                payment: pay(&[(ManaType::Blue, 1)]),
            },
        );
        game = resolve_stack(game);
    }
    assert_eq!(
        game.execution()
            .counters_of_kind(nexus_id, CounterKind::Charge),
        RulesInteger::from(3),
    );

    // Attempting partial removal with chosen_x = 1 must be rejected.
    let partial_err = try_submit(
        &game,
        ALICE,
        GameCommand::ActivateWithRestrictedMana {
            source: nexus_id,
            ability: ability_id,
            granting_effect: None,
            origin: ActivationOrigin::Untargeted,
            payment: pay(&[(ManaType::Colourless, 6)]),
            chosen_x: Some(RulesInteger::from(1)),
            restricted_mana: vec![],
        },
    );
    assert!(
        partial_err.is_err(),
        "Geometric Nexus must reject partial chosen_x removal"
    );

    // Normal ActivateUntargetedAbility succeeds, removes all 3 charge counters, creates a 3/3 Fractal.
    game = submit(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: nexus_id,
            ability: ability_id,
            payment: pay(&[(ManaType::Colourless, 6)]),
        },
    );
    assert_eq!(
        game.execution()
            .counters_of_kind(nexus_id, CounterKind::Charge),
        RulesInteger::from(0),
    );
    game = resolve_stack(game);

    let fractals = find_battlefield_tokens(&game);
    assert_eq!(fractals.len(), 1, "expected 1 Fractal token on battlefield");
    assert_eq!(pt_of(&game, fractals[0]), (3.into(), 3.into()));
}

#[test]
fn jar_of_eyeballs_remove_all_eyeball_counters_e2e() {
    let jar = compile_program(
        "Jar of Eyeballs",
        Some("{3}"),
        "Artifact",
        "Whenever a creature you control dies, put two eyeball counters on Jar of Eyeballs.\n{3}, {T}, Remove all eyeball counters from Jar of Eyeballs: Look at the top X cards of your library, where X is the number of eyeball counters removed this way. Put one of them into your hand and the rest on the bottom of your library in any order.",
        None,
    );

    let ability = jar
        .activated
        .iter()
        .find(|ab| {
            matches!(
                ab.source_cost,
                SourceCost::Counter {
                    kind: CounterKind::Eyeball,
                    delta: CounterCostDelta::RemoveAll,
                    tap_source: true,
                    sacrifice_source: false,
                }
            )
        })
        .expect("Jar of Eyeballs must lower to CounterCostDelta::RemoveAll");
    let ability_id: ActivatedAbilityId = ability.id;

    let sac_outlet = compile_program(
        "Sac Outlet",
        Some("{1}"),
        "Artifact",
        "Sacrifice a creature: You gain 1 life.",
        None,
    );
    let sac_outlet_ab = sac_outlet.activated[0].id;
    let fodder = vanilla_creature("Fodder", ("1", "1"));
    let lib_card = plain_land("Forest");

    let mut game = setup_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                jar,
            ),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                sac_outlet,
            ),
            seed(
                3,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                fodder.clone(),
            ),
            seed(
                4,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                fodder,
            ),
            seed(10, ALICE, ObjectDestination::LibraryTop, lib_card.clone()),
            seed(11, ALICE, ObjectDestination::LibraryTop, lib_card.clone()),
            seed(12, ALICE, ObjectDestination::LibraryTop, lib_card.clone()),
            seed(13, ALICE, ObjectDestination::LibraryTop, lib_card.clone()),
            seed(14, ALICE, ObjectDestination::LibraryTop, lib_card),
        ],
        vec![floating(ALICE, ManaType::Colourless, 3)],
    );

    let jar_id = obj(&game, 1);
    let outlet_id = obj(&game, 2);

    // Sacrifice two creatures so Jar of Eyeballs accumulates 4 eyeball counters.
    for fodder_num in [3u64, 4] {
        let fid = obj(&game, fodder_num);
        game = submit(
            &game,
            ALICE,
            GameCommand::ActivateWithCostObjects {
                source: outlet_id,
                ability: sac_outlet_ab,
                granting_effect: None,
                target: None,
                objects: vec![fid],
                payment: None,
            },
        );
        game = resolve_stack(game);
    }
    assert_eq!(
        game.execution()
            .counters_of_kind(jar_id, CounterKind::Eyeball),
        RulesInteger::from(4),
    );

    // Partial removal with chosen_x = 2 must be rejected.
    let partial_err = try_submit(
        &game,
        ALICE,
        GameCommand::ActivateWithRestrictedMana {
            source: jar_id,
            ability: ability_id,
            granting_effect: None,
            origin: ActivationOrigin::Untargeted,
            payment: pay(&[(ManaType::Colourless, 3)]),
            chosen_x: Some(RulesInteger::from(2)),
            restricted_mana: vec![],
        },
    );
    assert!(
        partial_err.is_err(),
        "Jar of Eyeballs must reject partial chosen_x removal"
    );

    // Normal ActivateUntargetedAbility succeeds and removes all 4 eyeball counters.
    game = submit(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: jar_id,
            ability: ability_id,
            payment: pay(&[(ManaType::Colourless, 3)]),
        },
    );
    assert_eq!(
        game.execution()
            .counters_of_kind(jar_id, CounterKind::Eyeball),
        RulesInteger::from(0),
    );
    game = resolve_stack(game);

    // Resolution prompts Alice to choose 1 of the top 4 cards to put into hand.
    let decision = game
        .pending_decision()
        .expect("Jar of Eyeballs should prompt to choose 1 of the top 4 cards");
    let top4_card = obj(&game, 14);
    game = submit(
        &game,
        ALICE,
        GameCommand::Reply {
            decision: decision.id(),
            choice: DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![top4_card])),
        },
    );
    // Drain any bottom-ordering prompt if present.
    if let Some(order_dec) = game.pending_decision() {
        let rest = vec![obj(&game, 13), obj(&game, 12), obj(&game, 11)];
        game = submit(
            &game,
            ALICE,
            GameCommand::Reply {
                decision: order_dec.id(),
                choice: DecisionReply::PromptChoice(PromptChoiceReply::Objects(rest)),
            },
        );
    }
    game = resolve_stack(game);

    let hand_count = game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Hand(ALICE) && o.owner() == ALICE)
        .count();
    assert_eq!(
        hand_count, 1,
        "Alice must put 1 of the top 4 cards into hand"
    );
}

#[test]
fn remove_x_counters_cost_still_uses_chosen_x() {
    let prog = compile_program(
        "Variable Counter Engine",
        Some("{2}"),
        "Artifact",
        "{T}, Remove X charge counters from Variable Counter Engine: You gain X life.",
        None,
    );
    let has_remove_x = prog.activated.iter().any(|ab| {
        matches!(
            ab.source_cost,
            SourceCost::Counter {
                kind: CounterKind::Charge,
                delta: CounterCostDelta::RemoveX,
                tap_source: true,
                sacrifice_source: false,
            }
        )
    });
    assert!(
        has_remove_x,
        "'Remove X charge counters' must continue to lower to CounterCostDelta::RemoveX"
    );
}
