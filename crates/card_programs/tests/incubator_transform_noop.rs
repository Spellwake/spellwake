//! End-to-end regression tests for Stage 3 bug cluster `10_incubator_transform_noop`.
//!
//! Compiles real Scryfall Oracle text through `spellwake-oracle-compiler` ->
//! `spellwake-card-programs` (`compile_custom_card`) -> live `GameState` execution,
//! verifying that Incubator tokens (and transforming tokens generally) properly
//! transform via their own `{2}: Transform this token` ability and via external
//! transform effects (CR 701.28, CR 111.10i).

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardCompiled, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{RulesInteger, creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    activated::{ActivatedAbilityId, PowerAbility},
    combat::CombatRules,
    effects::{CounterKind, DecisionReply, Program, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    mana::{CastMode, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    occurrence::{RulesOccurrence, RulesRecord},
    priority::{PriorityPhase, SeatId},
    program::{ArtifactSubtype, CardType},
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
        "incubator-transform-noop-e2e".into(),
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
        GameId(2010),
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

fn reply(game: &GameState, actor: SeatId, choice: DecisionReply) -> GameState {
    let decision = game.pending_decision().expect("pending decision").id();
    submit(game, actor, GameCommand::Reply { decision, choice })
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

fn resolve_stack_with_journal(mut game: GameState) -> (GameState, Vec<RulesOccurrence>) {
    let mut occurrences = Vec::new();
    for _ in 0..40 {
        if game.pending_decision().is_none()
            && game.execution().window().entries().is_empty()
            && matches!(
                game.execution().window().phase(),
                WindowPhase::Priority(PriorityPhase::Ready { .. })
            )
        {
            return (game, occurrences);
        }
        let holder = priority_holder(&game);
        let transition = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: holder,
                command: GameCommand::Pass,
            })
            .unwrap_or_else(|e| panic!("Pass by {holder:?} failed: {e:?}"));
        for record in &transition.rules_journal().records {
            if let RulesRecord::Event(event) = record {
                for occ in &event.occurrences {
                    occurrences.push(occ.value.clone());
                }
            }
        }
        game = transition.into_state();
    }
    panic!("stack did not drain within 40 passes");
}

fn resolve_stack(game: GameState) -> GameState {
    resolve_stack_with_journal(game).0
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

#[test]
fn marauding_dreadship_incubator_token_transforms_and_crews() {
    let vocab = load_vocab();
    let phyrexian = vocab.resolve_label("Phyrexian").expect("Phyrexian subtype");

    let dreadship = compile_program(
        "Marauding Dreadship",
        Some("{2}{R}"),
        "Artifact — Vehicle",
        "Haste\nWhen Marauding Dreadship enters, incubate 2. (Create an Incubator token with two +1/+1 counters on it and \"{2}: Transform this token.\" It transforms into a 0/0 Phyrexian artifact creature.)\nCrew 2",
        Some(("4", "1")),
    );
    let crew_ability_id = dreadship
        .activated
        .iter()
        .find(|a| a.source_cost.power_cost() == Some((PowerAbility::Crew, 2)))
        .expect("Marauding Dreadship must have a Crew 2 activated ability")
        .id;

    let mut game = setup_game(
        vec![seed(1, ALICE, ObjectDestination::Hand, dreadship)],
        vec![
            floating(ALICE, ManaType::Red, 1),
            floating(ALICE, ManaType::Colourless, 4),
        ],
    );

    let dreadship_id = obj(&game, 1);
    game = submit(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: dreadship_id,
            payment: pay(&[(ManaType::Red, 1), (ManaType::Colourless, 2)]),
        },
    );
    game = resolve_stack(game);

    let tokens = find_battlefield_tokens(&game);
    assert_eq!(
        tokens.len(),
        1,
        "ETB Incubate 2 must create 1 Incubator token"
    );
    let token_id = tokens[0];

    // Before transforming: untransformed Artifact — Incubator with two +1/+1 counters, no P/T.
    let physical_before = game
        .execution()
        .window()
        .cards()
        .get(token_id)
        .expect("token");
    assert!(!physical_before.transformed());
    let chars_before = game
        .execution()
        .evaluated_characteristics()
        .expect("eval")
        .get(token_id)
        .expect("token chars")
        .clone();
    assert!(chars_before.has_type(CardType::Artifact));
    assert!(!chars_before.has_type(CardType::Creature));
    assert!(
        chars_before
            .current_artifact_subtypes
            .contains(&ArtifactSubtype::Incubator)
    );
    assert_eq!(chars_before.power_toughness, None);
    assert_eq!(
        game.execution()
            .counters_of_kind(token_id, CounterKind::PlusOne),
        RulesInteger::from(2)
    );

    // Activate `{2}: Transform this token` on the Incubator token.
    game = submit(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: token_id,
            ability: ActivatedAbilityId(1),
            payment: pay(&[(ManaType::Colourless, 2)]),
        },
    );
    let (next_game, occurrences) = resolve_stack_with_journal(game);
    game = next_game;

    // After transforming: transformed 0/0 Phyrexian Artifact Creature with two +1/+1 counters -> 2/2.
    let physical_after = game
        .execution()
        .window()
        .cards()
        .get(token_id)
        .expect("token");
    assert!(
        physical_after.transformed(),
        "Incubator token must have transformed=true after activating {{2}}: Transform this token"
    );
    let chars_after = game
        .execution()
        .evaluated_characteristics()
        .expect("eval")
        .get(token_id)
        .expect("token chars")
        .clone();
    assert!(chars_after.has_type(CardType::Artifact));
    assert!(chars_after.has_type(CardType::Creature));
    assert!(chars_after.current_creature_subtypes.contains(&phyrexian));
    assert!(
        !chars_after
            .current_artifact_subtypes
            .contains(&ArtifactSubtype::Incubator)
    );
    let pt = chars_after
        .power_toughness
        .as_ref()
        .expect("transformed Phyrexian token must have P/T");
    assert_eq!(pt.derived.power, RulesInteger::from(2));
    assert_eq!(pt.derived.toughness, RulesInteger::from(2));
    assert_eq!(
        game.execution().permanent_mana_value(token_id),
        Some(RulesInteger::from(0))
    );
    assert!(
        occurrences
            .iter()
            .any(|o| matches!(o, RulesOccurrence::Transformed { .. })),
        "transforming an Incubator token must emit RulesOccurrence::Transformed"
    );

    // Now crew Marauding Dreadship (Crew 2) with the transformed 2/2 Phyrexian token!
    let dreadship_bf = obj(&game, 1);
    game = submit(
        &game,
        ALICE,
        GameCommand::ActivateWithCreatures {
            source: dreadship_bf,
            ability: crew_ability_id,
            creatures: vec![token_id],
        },
    );
    game = resolve_stack(game);

    let dreadship_chars = game
        .execution()
        .evaluated_characteristics()
        .expect("eval")
        .get(dreadship_bf)
        .expect("dreadship chars")
        .clone();
    assert!(
        dreadship_chars.has_type(CardType::Creature),
        "Marauding Dreadship must become a creature after being crewed by the 2/2 Phyrexian token"
    );
}

#[test]
fn seedpod_caretaker_mode1_transforms_incubator_token() {
    let vocab = load_vocab();
    let phyrexian = vocab.resolve_label("Phyrexian").expect("Phyrexian subtype");

    let caretaker = compile_program(
        "Seedpod Caretaker",
        Some("{3}{G}"),
        "Creature — Phyrexian Elk",
        "Whenever a creature enters under your control, choose one —\n• Put a +1/+1 counter on target artifact or creature you control.\n• Transform target Incubator token you control.",
        Some(("3", "4")),
    );
    let incubator_maker = compile_program(
        "Incubate Helper",
        Some("{1}"),
        "Sorcery",
        "Incubate 2.",
        None,
    );
    let bear = compile_program(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );

    let mut game = setup_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                caretaker,
            ),
            seed(2, ALICE, ObjectDestination::Hand, incubator_maker),
            seed(3, ALICE, ObjectDestination::Hand, bear),
        ],
        vec![
            floating(ALICE, ManaType::Green, 1),
            floating(ALICE, ManaType::Colourless, 2),
        ],
    );

    // Cast Incubate Helper to create an Incubator token with two +1/+1 counters.
    let helper_id = obj(&game, 2);
    game = submit(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: helper_id,
            payment: pay(&[(ManaType::Colourless, 1)]),
        },
    );
    game = resolve_stack(game);

    let tokens = find_battlefield_tokens(&game);
    assert_eq!(tokens.len(), 1);
    let token_id = tokens[0];
    assert!(
        !game
            .execution()
            .window()
            .cards()
            .get(token_id)
            .expect("token")
            .transformed()
    );

    // Cast Grizzly Bears -> triggers Seedpod Caretaker.
    let bear_id = obj(&game, 3);
    game = submit(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: bear_id,
            payment: pay(&[(ManaType::Green, 1), (ManaType::Colourless, 1)]),
        },
    );

    // Pass priority until Grizzly Bears resolves and Seedpod Caretaker's modal trigger asks for a choice.
    let mut chose_mode1 = false;
    for _ in 0..10 {
        if let Some(decision) = game.pending_decision() {
            match decision.frame() {
                RuleFrame::TriggerTarget(_) => {
                    let chooser = decision.chooser();
                    game = reply(
                        &game,
                        chooser,
                        DecisionReply::TriggerModes(vec![CastMode {
                            mode: 1,
                            target: Some(TargetRef::Object(token_id)),
                            targets: Vec::new(),
                        }]),
                    );
                    chose_mode1 = true;
                    break;
                }
                other => panic!("unexpected pending frame for Seedpod Caretaker: {other:?}"),
            }
        }
        let holder = priority_holder(&game);
        game = submit(&game, holder, GameCommand::Pass);
    }
    assert!(
        chose_mode1,
        "Seedpod Caretaker trigger must prompt for modal target selection"
    );

    game = resolve_stack(game);

    // Verify Seedpod Caretaker's Mode 1 transformed the Incubator token into a 2/2 Phyrexian artifact creature!
    let physical = game
        .execution()
        .window()
        .cards()
        .get(token_id)
        .expect("token");
    assert!(
        physical.transformed(),
        "Seedpod Caretaker mode 1 must transform target Incubator token"
    );
    let chars = game
        .execution()
        .evaluated_characteristics()
        .expect("eval")
        .get(token_id)
        .expect("token chars")
        .clone();
    assert!(chars.has_type(CardType::Artifact));
    assert!(chars.has_type(CardType::Creature));
    assert!(chars.current_creature_subtypes.contains(&phyrexian));
    let pt = chars
        .power_toughness
        .as_ref()
        .expect("transformed Phyrexian token must have P/T");
    assert_eq!(pt.derived.power, RulesInteger::from(2));
    assert_eq!(pt.derived.toughness, RulesInteger::from(2));
}

#[test]
fn brimaz_blight_of_oreskos_incubator_token_transforms_and_loses_front_ability() {
    let vocab = load_vocab();
    let phyrexian = vocab.resolve_label("Phyrexian").expect("Phyrexian subtype");

    let brimaz = compile_program(
        "Brimaz, Blight of Oreskos",
        Some("{2}{W}{B}"),
        "Legendary Creature — Phyrexian Cat",
        "Whenever you cast a Phyrexian or artifact creature spell, incubate X, where X is that spell's mana value.\nAt the beginning of each end step, if a Phyrexian died under your control this turn, proliferate.",
        Some(("3", "4")),
    );
    let artifact_creature = compile_program(
        "Brass Man",
        Some("{3}"),
        "Artifact Creature — Construct",
        "",
        Some(("1", "3")),
    );

    let mut game = setup_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                brimaz,
            ),
            seed(2, ALICE, ObjectDestination::Hand, artifact_creature),
        ],
        vec![floating(ALICE, ManaType::Colourless, 5)],
    );

    // Cast the 3-mana artifact creature -> Brimaz triggers Incubate 3.
    let construct_id = obj(&game, 2);
    game = submit(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: construct_id,
            payment: pay(&[(ManaType::Colourless, 3)]),
        },
    );
    game = resolve_stack(game);

    let tokens = find_battlefield_tokens(&game);
    assert_eq!(
        tokens.len(),
        1,
        "Brimaz cast trigger must create 1 Incubator token"
    );
    let token_id = tokens[0];
    assert_eq!(
        game.execution()
            .counters_of_kind(token_id, CounterKind::PlusOne),
        RulesInteger::from(3)
    );

    // Activate `{2}: Transform this token` on Brimaz's Incubator token.
    game = submit(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: token_id,
            ability: ActivatedAbilityId(1),
            payment: pay(&[(ManaType::Colourless, 2)]),
        },
    );
    game = resolve_stack(game);

    let physical = game
        .execution()
        .window()
        .cards()
        .get(token_id)
        .expect("token");
    assert!(physical.transformed());
    let chars = game
        .execution()
        .evaluated_characteristics()
        .expect("eval")
        .get(token_id)
        .expect("token chars")
        .clone();
    assert!(chars.has_type(CardType::Artifact));
    assert!(chars.has_type(CardType::Creature));
    assert!(chars.current_creature_subtypes.contains(&phyrexian));
    let pt = chars
        .power_toughness
        .as_ref()
        .expect("transformed Phyrexian token must have P/T");
    assert_eq!(pt.derived.power, RulesInteger::from(3));
    assert_eq!(pt.derived.toughness, RulesInteger::from(3));
    // Transformed Phyrexian back face no longer has `{2}: Transform this token`.
    let base_prog = game
        .execution()
        .base_program(token_id)
        .expect("transformed token base program");
    assert!(
        base_prog.activated.is_empty(),
        "transformed Phyrexian back face must not retain the front face's transform ability"
    );
}
