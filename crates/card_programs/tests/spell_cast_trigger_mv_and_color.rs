//! End-to-end regression tests for Stage 3 bug cluster `12_spell_cast_trigger_mv_and_color`.
//!
//! Compiles real Scryfall Oracle texts through `spellwake-oracle-compiler` ->
//! `spellwake-card-programs` (`compile_custom_card`) -> live `GameState` execution,
//! verifying:
//! 1. `spell_cast_trigger_ignores_matches_source_entry_color` (Diamond Knight, Paradise Plume)
//! 2. `spell_cast_trigger_ignores_object_clause_mana_value` (Y'shtola, Night's Blessed; Radagast, Wizard of Wilds)
//! 3. `enters_trigger_ignores_matches_source_entry_type` (Dawn-Blessed Pennant, Bloodline Pretender)

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardCompiled, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{RulesInteger, creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    combat::CombatRules,
    effects::{DecisionReply, OptionalEffectChoice, Program, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState},
    land::EntryChoice,
    mana::{CastMode, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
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
        "spell-cast-trigger-mv-and-color-e2e".into(),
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
        GameId(2012),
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
    let decision = game
        .pending_decision()
        .expect("expected pending decision")
        .id();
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

fn cast_from_hand(
    game: &GameState,
    actor: SeatId,
    card_id: u64,
    payment: &[(ManaType, i64)],
) -> GameState {
    let object = obj(game, card_id);
    submit(
        game,
        actor,
        GameCommand::CastUntargeted {
            spell: object,
            payment: pay(payment),
        },
    )
}

fn life_of(game: &GameState, seat: SeatId) -> RulesInteger {
    game.execution()
        .life_total(seat)
        .expect("seat life")
        .clone()
}

fn plus_one_counters(game: &GameState, card_id: u64) -> RulesInteger {
    let oid = obj(game, card_id);
    game.execution()
        .power_toughness_counters(oid)
        .map_or_else(|| RulesInteger::from(0), |c| c.plus_one)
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

fn vanilla_spell(
    name: &str,
    mana_cost: &str,
    type_line: &str,
    pt: Option<(&str, &str)>,
) -> Program {
    compile_program(name, Some(mana_cost), type_line, "", pt)
}

#[test]
fn diamond_knight_triggers_only_on_chosen_color_spell_cast() {
    let diamond_knight = compile_program(
        "Diamond Knight",
        Some("{3}"),
        "Artifact Creature — Knight",
        "Vigilance\nAs Diamond Knight enters, choose a color.\nWhenever you cast a spell of the chosen color, put a +1/+1 counter on Diamond Knight.",
        Some(("1", "1")),
    );
    let blue_spell = compile_program(
        "Blue Cantrip",
        Some("{U}"),
        "Sorcery",
        "You gain 1 life.",
        None,
    );
    let red_spell = compile_program(
        "Red Cantrip",
        Some("{R}"),
        "Sorcery",
        "You gain 1 life.",
        None,
    );

    let mut game = setup_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, diamond_knight),
            seed(2, ALICE, ObjectDestination::Hand, blue_spell),
            seed(3, ALICE, ObjectDestination::Hand, red_spell),
        ],
        vec![
            floating(ALICE, ManaType::Colourless, 3),
            floating(ALICE, ManaType::Blue, 1),
            floating(ALICE, ManaType::Red, 1),
        ],
    );

    // Cast Diamond Knight and choose Red on entry.
    game = cast_from_hand(&game, ALICE, 1, &[(ManaType::Colourless, 3)]);
    game = resolve_stack(game);
    assert!(
        game.pending_decision().is_some(),
        "Diamond Knight must prompt for entry color choice"
    );
    game = reply(
        &game,
        ALICE,
        DecisionReply::EntryChoice(EntryChoice::Color(ManaType::Red)),
    );
    game = resolve_stack(game);
    assert_eq!(plus_one_counters(&game, 1), RulesInteger::from(0));

    // Casting a Blue spell must NOT trigger Diamond Knight (chosen color is Red).
    game = cast_from_hand(&game, ALICE, 2, &[(ManaType::Blue, 1)]);
    game = resolve_stack(game);
    assert_eq!(
        plus_one_counters(&game, 1),
        RulesInteger::from(0),
        "Blue spell must not trigger Diamond Knight when Red was chosen"
    );

    // Casting a Red spell MUST trigger Diamond Knight and add a +1/+1 counter.
    game = cast_from_hand(&game, ALICE, 3, &[(ManaType::Red, 1)]);
    game = resolve_stack(game);
    assert_eq!(
        plus_one_counters(&game, 1),
        RulesInteger::from(1),
        "Red spell must trigger Diamond Knight when Red was chosen"
    );
}

#[test]
fn paradise_plume_triggers_only_on_chosen_color_spell_cast() {
    let paradise_plume = compile_program(
        "Paradise Plume",
        Some("{4}"),
        "Artifact",
        "As Paradise Plume enters, choose a color.\nWhenever a player casts a spell of the chosen color, you may gain 1 life.\n{T}: Add one mana of the chosen color.",
        None,
    );
    let green_creature = vanilla_spell("Green Bear", "{1}{G}", "Creature — Bear", Some(("2", "2")));
    let red_creature = vanilla_spell("Red Goblin", "{R}", "Creature — Goblin", Some(("1", "1")));

    let mut game = setup_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, paradise_plume),
            seed(2, ALICE, ObjectDestination::Hand, green_creature),
            seed(3, ALICE, ObjectDestination::Hand, red_creature),
        ],
        vec![
            floating(ALICE, ManaType::Colourless, 5),
            floating(ALICE, ManaType::Green, 1),
            floating(ALICE, ManaType::Red, 1),
        ],
    );

    // Cast Paradise Plume and choose Red.
    game = cast_from_hand(&game, ALICE, 1, &[(ManaType::Colourless, 4)]);
    game = resolve_stack(game);
    assert!(
        game.pending_decision().is_some(),
        "Paradise Plume must prompt for entry color choice"
    );
    game = reply(
        &game,
        ALICE,
        DecisionReply::EntryChoice(EntryChoice::Color(ManaType::Red)),
    );
    game = resolve_stack(game);
    assert_eq!(life_of(&game, ALICE), RulesInteger::from(20));

    // Cast a Green spell: Paradise Plume must NOT trigger.
    game = cast_from_hand(
        &game,
        ALICE,
        2,
        &[(ManaType::Colourless, 1), (ManaType::Green, 1)],
    );
    game = resolve_stack(game);
    assert!(
        game.pending_decision().is_none(),
        "Green spell must not trigger Paradise Plume when Red was chosen"
    );
    assert_eq!(life_of(&game, ALICE), RulesInteger::from(20));

    // Cast a Red spell: Paradise Plume MUST trigger ("you may gain 1 life").
    game = cast_from_hand(&game, ALICE, 3, &[(ManaType::Red, 1)]);
    game = resolve_stack(game);
    if game.pending_decision().is_some() {
        game = reply(
            &game,
            ALICE,
            DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
        );
        game = resolve_stack(game);
    }
    assert_eq!(
        life_of(&game, ALICE),
        RulesInteger::from(21),
        "Red spell must trigger Paradise Plume when Red was chosen"
    );
}

#[test]
fn yshtola_triggers_only_on_noncreature_spell_with_mv_3_or_greater() {
    let yshtola = compile_program(
        "Y'shtola, Night's Blessed",
        Some("{1}{W}{U}{B}"),
        "Legendary Creature — Cat Warlock",
        "Vigilance\nAt the beginning of each end step, if a player lost 4 or more life this turn, you draw a card.\nWhenever you cast a noncreature spell with mana value 3 or greater, Y'shtola deals 2 damage to each opponent and you gain 2 life.",
        Some(("2", "4")),
    );
    let mv2_artifact = vanilla_spell("Cheap Relic", "{2}", "Artifact", None);
    let mv3_artifact = vanilla_spell("Costly Relic", "{3}", "Artifact", None);
    let mv3_creature = vanilla_spell(
        "Big Beast",
        "{3}",
        "Artifact Creature — Construct",
        Some(("3", "3")),
    );

    let mut game = setup_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                yshtola,
            ),
            seed(2, ALICE, ObjectDestination::Hand, mv2_artifact),
            seed(3, ALICE, ObjectDestination::Hand, mv3_artifact),
            seed(4, ALICE, ObjectDestination::Hand, mv3_creature),
        ],
        vec![floating(ALICE, ManaType::Colourless, 8)],
    );

    // Cast MV 2 noncreature spell: must NOT trigger Y'shtola.
    game = cast_from_hand(&game, ALICE, 2, &[(ManaType::Colourless, 2)]);
    game = resolve_stack(game);
    assert_eq!(life_of(&game, ALICE), RulesInteger::from(20));
    assert_eq!(
        life_of(&game, BOB),
        RulesInteger::from(20),
        "MV 2 noncreature spell must not trigger Y'shtola"
    );

    // Cast MV 3 noncreature spell: MUST trigger Y'shtola (+2 Alice, -2 Bob).
    game = cast_from_hand(&game, ALICE, 3, &[(ManaType::Colourless, 3)]);
    game = resolve_stack(game);
    assert_eq!(
        life_of(&game, ALICE),
        RulesInteger::from(22),
        "MV 3 noncreature spell must gain Alice 2 life"
    );
    assert_eq!(
        life_of(&game, BOB),
        RulesInteger::from(18),
        "MV 3 noncreature spell must deal 2 damage to Bob"
    );

    // Cast MV 3 creature spell: must NOT trigger Y'shtola.
    game = cast_from_hand(&game, ALICE, 4, &[(ManaType::Colourless, 3)]);
    game = resolve_stack(game);
    assert_eq!(life_of(&game, ALICE), RulesInteger::from(22));
    assert_eq!(
        life_of(&game, BOB),
        RulesInteger::from(18),
        "MV 3 creature spell must not trigger Y'shtola"
    );
}

#[test]
fn radagast_triggers_only_on_spell_with_mv_5_or_greater() {
    let radagast = compile_program(
        "Radagast, Wizard of Wilds",
        Some("{2}{G}{U}"),
        "Legendary Creature — Avatar Wizard",
        "Ward {1}\nWhenever you cast a spell with mana value 5 or greater, choose one —\n• Create a 1/1 blue Bird creature token with flying.\n• Create a 3/3 green Beast creature token.",
        Some(("2", "5")),
    );
    let mv4_spell = vanilla_spell("Four-Drop Relic", "{4}", "Artifact", None);
    let mv5_spell = vanilla_spell("Five-Drop Relic", "{5}", "Artifact", None);

    let mut game = setup_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                radagast,
            ),
            seed(2, ALICE, ObjectDestination::Hand, mv4_spell),
            seed(3, ALICE, ObjectDestination::Hand, mv5_spell),
        ],
        vec![floating(ALICE, ManaType::Colourless, 9)],
    );

    // Cast MV 4 spell: must NOT trigger Radagast.
    game = cast_from_hand(&game, ALICE, 2, &[(ManaType::Colourless, 4)]);
    game = resolve_stack(game);
    assert!(
        find_battlefield_tokens(&game).is_empty(),
        "MV 4 spell must not trigger Radagast (requires MV >= 5)"
    );

    // Cast MV 5 spell: MUST trigger Radagast and create a token after mode selection.
    game = cast_from_hand(&game, ALICE, 3, &[(ManaType::Colourless, 5)]);
    if game.pending_decision().is_some() {
        game = reply(
            &game,
            ALICE,
            DecisionReply::TriggerModes(vec![CastMode {
                mode: 0,
                target: None,
                targets: Vec::new(),
            }]),
        );
    }
    game = resolve_stack(game);
    assert_eq!(
        find_battlefield_tokens(&game).len(),
        1,
        "MV 5 spell must trigger Radagast and create 1 token"
    );
}

#[test]
fn dawn_blessed_pennant_does_not_trigger_on_self_and_enforces_chosen_type() {
    let vocab = load_vocab();
    let elf_type = vocab.resolve_label("Elf").expect("Elf creature type");

    let pennant = compile_program(
        "Dawn-Blessed Pennant",
        Some("{1}{W}"),
        "Artifact",
        "As Dawn-Blessed Pennant enters, choose a creature type.\nWhenever a permanent of the chosen type you control enters, you gain 1 life.",
        None,
    );
    let goblin = vanilla_spell("Goblin Scout", "{R}", "Creature — Goblin", Some(("1", "1")));
    let elf = vanilla_spell("Elvish Scout", "{G}", "Creature — Elf", Some(("1", "1")));

    let mut game = setup_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, pennant),
            seed(2, ALICE, ObjectDestination::Hand, goblin),
            seed(3, ALICE, ObjectDestination::Hand, elf),
        ],
        vec![
            floating(ALICE, ManaType::Colourless, 1),
            floating(ALICE, ManaType::White, 1),
            floating(ALICE, ManaType::Red, 1),
            floating(ALICE, ManaType::Green, 1),
        ],
    );

    // Cast Dawn-Blessed Pennant and choose Elf: must NOT trigger on itself (it's an Artifact).
    game = cast_from_hand(
        &game,
        ALICE,
        1,
        &[(ManaType::Colourless, 1), (ManaType::White, 1)],
    );
    game = resolve_stack(game);
    assert!(
        game.pending_decision().is_some(),
        "Dawn-Blessed Pennant must prompt for entry creature type choice"
    );
    game = reply(
        &game,
        ALICE,
        DecisionReply::EntryChoice(EntryChoice::CreatureType(elf_type)),
    );
    game = resolve_stack(game);
    assert_eq!(
        life_of(&game, ALICE),
        RulesInteger::from(20),
        "Dawn-Blessed Pennant must not trigger its own ETB when it is not of the chosen type"
    );

    // Cast a Goblin: must NOT trigger (chosen type is Elf).
    game = cast_from_hand(&game, ALICE, 2, &[(ManaType::Red, 1)]);
    game = resolve_stack(game);
    assert_eq!(
        life_of(&game, ALICE),
        RulesInteger::from(20),
        "Goblin entering must not trigger Dawn-Blessed Pennant when Elf was chosen"
    );

    // Cast an Elf: MUST trigger and gain 1 life.
    game = cast_from_hand(&game, ALICE, 3, &[(ManaType::Green, 1)]);
    game = resolve_stack(game);
    assert_eq!(
        life_of(&game, ALICE),
        RulesInteger::from(21),
        "Elf entering must trigger Dawn-Blessed Pennant when Elf was chosen"
    );
}

#[test]
fn bloodline_pretender_triggers_only_on_other_creature_of_chosen_type() {
    let vocab = load_vocab();
    let goblin_type = vocab.resolve_label("Goblin").expect("Goblin creature type");

    let pretender = compile_program(
        "Bloodline Pretender",
        Some("{3}"),
        "Artifact Creature — Shapeshifter",
        "Changeling\nAs Bloodline Pretender enters, choose a creature type.\nWhenever another creature of the chosen type enters under your control, put a +1/+1 counter on Bloodline Pretender.",
        Some(("2", "2")),
    );
    let elf = vanilla_spell("Llanowar Scout", "{G}", "Creature — Elf", Some(("1", "1")));
    let goblin = vanilla_spell(
        "Raging Goblin",
        "{R}",
        "Creature — Goblin",
        Some(("1", "1")),
    );

    let mut game = setup_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, pretender),
            seed(2, ALICE, ObjectDestination::Hand, elf),
            seed(3, ALICE, ObjectDestination::Hand, goblin),
        ],
        vec![
            floating(ALICE, ManaType::Colourless, 3),
            floating(ALICE, ManaType::Green, 1),
            floating(ALICE, ManaType::Red, 1),
        ],
    );

    // Cast Bloodline Pretender and choose Goblin.
    game = cast_from_hand(&game, ALICE, 1, &[(ManaType::Colourless, 3)]);
    game = resolve_stack(game);
    assert!(
        game.pending_decision().is_some(),
        "Bloodline Pretender must prompt for entry creature type choice"
    );
    game = reply(
        &game,
        ALICE,
        DecisionReply::EntryChoice(EntryChoice::CreatureType(goblin_type)),
    );
    game = resolve_stack(game);
    assert_eq!(
        plus_one_counters(&game, 1),
        RulesInteger::from(0),
        "Bloodline Pretender must not trigger on itself"
    );

    // Cast an Elf: must NOT trigger Bloodline Pretender (chosen type is Goblin).
    game = cast_from_hand(&game, ALICE, 2, &[(ManaType::Green, 1)]);
    game = resolve_stack(game);
    assert_eq!(
        plus_one_counters(&game, 1),
        RulesInteger::from(0),
        "Elf entering must not trigger Bloodline Pretender when Goblin was chosen"
    );

    // Cast a Goblin: MUST trigger Bloodline Pretender and add a +1/+1 counter.
    game = cast_from_hand(&game, ALICE, 3, &[(ManaType::Red, 1)]);
    game = resolve_stack(game);
    assert_eq!(
        plus_one_counters(&game, 1),
        RulesInteger::from(1),
        "Goblin entering must trigger Bloodline Pretender when Goblin was chosen"
    );
}
