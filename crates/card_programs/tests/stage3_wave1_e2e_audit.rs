//! Independent End-to-End Verification Audit for Wave 1 Stage 3 bug-fix commits.
//!
//! Compiles real Scryfall Oracle text through `spellwake-oracle-compiler` ->
//! `spellwake-card-programs` (`compile_custom_card`) -> live `GameState` execution.

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardCompiled, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{RulesInteger, creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    activated::ActivationOrigin,
    combat::{CombatDecision, CombatRules},
    effects::{DecisionReply, Program, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    land::{BasicLandType, EntryChoice},
    mana::{FloatingMana, ManaAbilityRef, ManaPayment, ManaSpend, ManaType},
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

fn plain_land(name: &str) -> Program {
    compile_program(name, None, "Basic Land — Forest", "{T}: Add {G}.", None)
}

fn plain_mountain(name: &str) -> Program {
    compile_program(name, None, "Basic Land — Mountain", "{T}: Add {R}.", None)
}

fn plain_creature(name: &str, cost: &str, pt: (&str, &str)) -> Program {
    compile_program(name, Some(cost), "Creature — Bear", "", Some(pt))
}

fn setup_game(cards: Vec<SeedCard>, mana: Vec<FloatingMana>) -> GameState {
    let vocab = load_vocab();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "release".into(),
        vocab.rules_revision().into(),
        "catalogue".into(),
        "programs".into(),
        "stage3-wave1-e2e-audit".into(),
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
        GameId(1001),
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
        .unwrap_or_else(|| panic!("card {card} not found"))
}

fn zone_of(game: &GameState, card: u64) -> Option<ObjectZone> {
    let id = obj(game, card);
    game.execution().window().cards().get(id).map(|o| o.zone())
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
    .map(|c| c.into_state())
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

fn pool(game: &GameState, seat: SeatId, kind: ManaType) -> RulesInteger {
    game.execution().mana(seat, kind)
}

fn floating(player: SeatId, mana_type: ManaType, amount: i64) -> FloatingMana {
    FloatingMana {
        player,
        mana_type,
        amount: amount.into(),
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

fn step_forward(game: &GameState) -> GameState {
    if let Some(decision) = game.pending_decision() {
        let choice = match decision.frame() {
            RuleFrame::Combat(CombatDecision::Attackers(_)) => {
                DecisionReply::DeclareAttackers(Vec::new())
            }
            RuleFrame::Combat(CombatDecision::Blockers(_)) => {
                DecisionReply::DeclareBlockers(Vec::new())
            }
            other => panic!("unexpected pending decision while stepping: {other:?}"),
        };
        submit(
            game,
            decision.chooser(),
            GameCommand::Reply {
                decision: decision.id(),
                choice,
            },
        )
    } else {
        let holder = priority_holder(game);
        submit(game, holder, GameCommand::Pass)
    }
}

fn advance_until(mut game: GameState, target_turn: u64, target_step: Step) -> GameState {
    for _ in 0..400 {
        let pos = game.turn().expect("turn active").position();
        if pos.number == target_turn
            && pos.step == target_step
            && game.pending_decision().is_none()
            && game.execution().window().entries().is_empty()
            && matches!(
                game.execution().window().phase(),
                WindowPhase::Priority(PriorityPhase::Ready { .. })
            )
        {
            return game;
        }
        game = step_forward(&game);
    }
    panic!(
        "timed out advancing to turn {target_turn} {target_step:?}; stuck at {:?}",
        game.turn().map(|t| t.position())
    );
}

fn resolve_stack(mut game: GameState) -> GameState {
    for _ in 0..50 {
        if game.execution().window().entries().is_empty() && game.pending_decision().is_none() {
            return game;
        }
        game = step_forward(&game);
    }
    panic!("stack did not resolve");
}

fn filler_libraries(start_card: u64) -> Vec<SeedCard> {
    let mut cards = Vec::new();
    let mut id = start_card;
    for seat in [ALICE, BOB] {
        for _ in 0..10 {
            cards.push(seed(
                id,
                seat,
                ObjectDestination::LibraryBottom,
                plain_land("Filler Forest"),
            ));
            id += 1;
        }
    }
    cards
}

// ============================================================================
// CLUSTER 1: 01_mana_ability_uses_stack (CR 605.1a / 605.1b)
// ============================================================================

#[test]
fn e2e_cluster01_axebane_guardian_mana_ability_bypasses_stack() {
    let axebane = compile_program(
        "Axebane Guardian",
        Some("{2}{G}"),
        "Creature — Human Druid",
        "Defender\n{T}: Add X mana in any combination of colors, where X is the number of creatures with defender you control.",
        Some(("0", "3")),
    );
    let wall = compile_program(
        "Wall of Wood",
        Some("{G}"),
        "Creature — Wall",
        "Defender",
        Some(("0", "3")),
    );
    assert_eq!(
        axebane.activated.len(),
        1,
        "Axebane Guardian should have 1 activated ability, got {:?}",
        axebane.activated
    );
    let ab_id = axebane.activated[0].id;
    assert!(
        axebane.activated[0].is_mana_ability(false),
        "Axebane Guardian's compiled activated ability must be classified as a mana ability; body={:?}",
        axebane.activated[0].body
    );

    let mut cards = vec![
        seed(
            1,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            axebane,
        ),
        seed(
            2,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            wall,
        ),
    ];
    cards.extend(filler_libraries(100));
    let mut game = advance_until(setup_game(cards, vec![]), 3, Step::PrecombatMain);
    // Activate Axebane Guardian (2 defenders -> X = 2 mana in any combination of colors).
    game = submit(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: obj(&game, 1),
            ability: ab_id,
            payment: None,
        },
    );
    assert!(
        game.execution().window().entries().is_empty(),
        "CR 605.1a: Axebane Guardian's mana ability must NOT use the stack"
    );
    // Choose 2 colors (Green, then Blue).
    if let Some(pending) = game.pending_decision() {
        let chooser = pending.chooser();
        game = reply(&game, chooser, DecisionReply::ManaColor(ManaType::Green));
    }
    assert!(
        game.execution().window().entries().is_empty(),
        "CR 605.1a: stack must remain empty during Axebane Guardian color choice"
    );
    if let Some(pending) = game.pending_decision() {
        let chooser = pending.chooser();
        game = reply(&game, chooser, DecisionReply::ManaColor(ManaType::Blue));
    }
    assert!(game.pending_decision().is_none());
    assert!(game.execution().window().entries().is_empty());
    assert_eq!(pool(&game, ALICE, ManaType::Green), 1.into());
    assert_eq!(pool(&game, ALICE, ManaType::Blue), 1.into());
}

#[test]
fn e2e_cluster01_vivid_creek_mana_abilities_bypass_stack() {
    let vivid = compile_program(
        "Vivid Creek",
        None,
        "Land",
        "Vivid Creek enters tapped with two charge counters on it.\n{T}: Add {U}.\n{T}, Remove a charge counter from Vivid Creek: Add one mana of any color.",
        None,
    );
    assert!(
        !vivid.activated.is_empty(),
        "Vivid Creek should have an activated ability for the charge counter mana ability"
    );
    let any_color_ab = vivid
        .activated
        .iter()
        .find(|ab| ab.is_mana_ability(false))
        .unwrap_or_else(|| {
            panic!(
                "Vivid Creek's charge-counter ability must be a mana ability: {:?}",
                vivid.activated
            )
        })
        .id;

    let mut cards = vec![seed(1, ALICE, ObjectDestination::Hand, vivid)];
    cards.extend(filler_libraries(100));
    let mut game = setup_game(cards, vec![]);
    game = submit(
        &game,
        ALICE,
        GameCommand::PlayLand {
            land: obj(&game, 1),
        },
    );
    // Advance to Turn 3 PrecombatMain (ALICE's next turn, Vivid Creek is untapped with 2 charge counters).
    game = advance_until(game, 3, Step::PrecombatMain);

    game = submit(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: obj(&game, 1),
            ability: any_color_ab,
            payment: None,
        },
    );
    assert!(
        game.execution().window().entries().is_empty(),
        "CR 605.1a: Vivid Creek's charge-counter mana ability must NOT use the stack"
    );
    if let Some(pending) = game.pending_decision() {
        let chooser = pending.chooser();
        game = reply(&game, chooser, DecisionReply::ManaColor(ManaType::Red));
    }
    assert!(game.pending_decision().is_none());
    assert!(game.execution().window().entries().is_empty());
    assert_eq!(pool(&game, ALICE, ManaType::Red), 1.into());
}

#[test]
fn e2e_cluster01_saltcrusted_steppe_storage_mana_ability_bypasses_stack() {
    let steppe = compile_program(
        "Saltcrusted Steppe",
        None,
        "Land",
        "{T}: Add {C}.\n{1}, {T}: Put a storage counter on Saltcrusted Steppe.\n{1}, Remove X storage counters from Saltcrusted Steppe: Add X mana in any combination of {G} and/or {W}.",
        None,
    );
    assert!(
        steppe.activated.len() >= 2,
        "Saltcrusted Steppe should have storage-add and storage-mana abilities: {:?}",
        steppe.activated
    );
    let add_counter_ab = steppe
        .activated
        .iter()
        .find(|ab| !ab.is_mana_ability(false))
        .expect("storage counter ability")
        .id;
    let mana_ab = steppe
        .activated
        .iter()
        .find(|ab| ab.is_mana_ability(false))
        .unwrap_or_else(|| {
            panic!(
                "Saltcrusted Steppe's Remove X storage counters ability must be classified as a mana ability: {:?}",
                steppe.activated
            )
        })
        .id;

    let mut game = setup_game(
        vec![seed(
            1,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            steppe,
        )],
        vec![floating(ALICE, ManaType::Colourless, 2)],
    );

    // Put a storage counter on Saltcrusted Steppe (NOT a mana ability -> uses stack).
    game = submit(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: obj(&game, 1),
            ability: add_counter_ab,
            payment: pay(&[(ManaType::Colourless, 1)]),
        },
    );
    assert_eq!(
        game.execution().window().entries().len(),
        1,
        "putting a storage counter is NOT a mana ability and must use the stack"
    );
    game = resolve_stack(game);

    // Activate "{1}, Remove X storage counters: Add X mana in any combination of {G} and/or {W}" with X = 1.
    game = submit(
        &game,
        ALICE,
        GameCommand::ActivateWithRestrictedMana {
            source: obj(&game, 1),
            ability: mana_ab,
            granting_effect: None,
            origin: ActivationOrigin::Untargeted,
            chosen_x: Some(1.into()),
            payment: pay(&[(ManaType::Colourless, 1)]),
            restricted_mana: vec![],
        },
    );
    assert!(
        game.execution().window().entries().is_empty(),
        "CR 605.1a: Saltcrusted Steppe's storage mana ability must NOT use the stack"
    );
    if let Some(pending) = game.pending_decision() {
        let chooser = pending.chooser();
        game = reply(&game, chooser, DecisionReply::SplitMana(1.into()));
    }
    assert!(game.pending_decision().is_none());
    assert!(game.execution().window().entries().is_empty());
    assert_eq!(pool(&game, ALICE, ManaType::Green), 1.into());
}

#[test]
fn e2e_cluster01_gauntlet_of_power_and_wild_growth_triggered_mana_abilities_bypass_stack() {
    let gauntlet = compile_program(
        "Gauntlet of Power",
        Some("{5}"),
        "Artifact",
        "As Gauntlet of Power enters, choose a color.\nCreatures of the chosen color get +1/+1.\nWhenever a basic land is tapped for mana of the chosen color, its controller adds an additional one mana of that color.",
        None,
    );
    assert!(
        gauntlet.triggered.iter().any(|t| t.is_mana_ability()),
        "CR 605.1b: Gauntlet of Power's triggered ability must be classified as a triggered mana ability; triggered={:?}",
        gauntlet.triggered
    );

    let leyline = compile_program(
        "Leyline of Abundance",
        Some("{2}{G}{G}"),
        "Enchantment",
        "If Leyline of Abundance is in your opening hand, you may begin the game with it on the battlefield.\nWhenever you tap a creature for mana, add an additional {G}.\n{6}{G}{G}: Put a +1/+1 counter on each creature you control.",
        None,
    );
    assert!(
        leyline.triggered.iter().any(|t| t.is_mana_ability()),
        "CR 605.1b: Leyline of Abundance's triggered ability must be classified as a triggered mana ability; triggered={:?}",
        leyline.triggered
    );

    let mountain = plain_mountain("Mountain");

    let mut game = setup_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, gauntlet),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                mountain,
            ),
        ],
        vec![floating(ALICE, ManaType::Colourless, 5)],
    );
    game = submit(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: obj(&game, 1),
            payment: pay(&[(ManaType::Colourless, 5)]),
        },
    );
    for _ in 0..20 {
        if let Some(pending) = game.pending_decision() {
            let chooser = pending.chooser();
            game = reply(
                &game,
                chooser,
                DecisionReply::EntryChoice(EntryChoice::Color(ManaType::Red)),
            );
            continue;
        }
        if game.execution().window().entries().is_empty() {
            break;
        }
        game = step_forward(&game);
    }
    assert!(game.execution().window().entries().is_empty());

    game = submit(
        &game,
        ALICE,
        GameCommand::ActivateMana {
            source: obj(&game, 2),
            ability: ManaAbilityRef::BasicLand(BasicLandType::Mountain),
        },
    );
    assert!(
        game.execution().window().entries().is_empty(),
        "CR 605.1b: Gauntlet of Power's triggered mana ability must NOT use the stack"
    );
    assert_eq!(
        pool(&game, ALICE, ManaType::Red),
        2.into(),
        "Mountain + Gauntlet of Power must produce 2 Red immediately"
    );
}

#[test]
fn e2e_cluster01_undermountain_adventurer_mana_ability_bypasses_stack() {
    let adventurer = compile_program(
        "Undermountain Adventurer",
        Some("{3}{G}"),
        "Creature — Giant Warrior",
        "Vigilance\nWhen Undermountain Adventurer enters, you take the initiative.\n{T}: Add two mana of any one color. If you've completed a dungeon, add six mana of any one color instead.",
        Some(("3", "4")),
    );
    assert_eq!(
        adventurer.activated.len(),
        1,
        "Undermountain Adventurer should have 1 activated ability: {:?}",
        adventurer.activated
    );
    let ab_id = adventurer.activated[0].id;
    assert!(
        adventurer.activated[0].is_mana_ability(false),
        "CR 605.1a: Undermountain Adventurer's tap ability must be a mana ability; body={:?}",
        adventurer.activated[0].body
    );

    let mut cards = vec![seed(
        1,
        ALICE,
        ObjectDestination::Battlefield { controller: ALICE },
        adventurer,
    )];
    cards.extend(filler_libraries(100));
    let mut game = advance_until(setup_game(cards, vec![]), 3, Step::PrecombatMain);
    game = submit(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: obj(&game, 1),
            ability: ab_id,
            payment: None,
        },
    );
    assert!(
        game.execution().window().entries().is_empty(),
        "CR 605.1a: Undermountain Adventurer's mana ability must NOT use the stack"
    );
    if let Some(pending) = game.pending_decision() {
        let chooser = pending.chooser();
        game = reply(&game, chooser, DecisionReply::ManaColor(ManaType::Green));
    }
    assert!(game.pending_decision().is_none());
    assert!(game.execution().window().entries().is_empty());
    assert_eq!(pool(&game, ALICE, ManaType::Green), 2.into());
}

// ============================================================================
// CLUSTER 2: 02_impulse_next_turn_expiry
// ============================================================================

#[test]
fn e2e_cluster02_light_up_the_stage_impulse_persists_through_next_turn() {
    let luts = compile_program(
        "Light Up the Stage",
        Some("{2}{R}"),
        "Sorcery",
        "Spectacle {R} (You may cast this spell for its spectacle cost rather than its mana cost if an opponent lost life this turn.)\nExile the top two cards of your library. Until the end of your next turn, you may play those cards.",
        None,
    );
    let exiled_forest = plain_land("Exiled Forest");
    let mut cards = vec![
        seed(1, ALICE, ObjectDestination::Hand, luts),
        // LibraryBottom seeded first => top of library.
        seed(3, ALICE, ObjectDestination::LibraryBottom, exiled_forest),
        seed(
            2,
            ALICE,
            ObjectDestination::LibraryBottom,
            plain_creature("Exiled Bear", "{G}", ("2", "2")),
        ),
    ];
    cards.extend(filler_libraries(100));

    let mut game = setup_game(cards, vec![floating(ALICE, ManaType::Red, 3)]);

    // Turn 1 PrecombatMain: Cast Light Up the Stage.
    game = submit(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: obj(&game, 1),
            payment: pay(&[(ManaType::Red, 3)]),
        },
    );
    game = resolve_stack(game);

    assert_eq!(zone_of(&game, 2), Some(ObjectZone::Exile));
    assert_eq!(zone_of(&game, 3), Some(ObjectZone::Exile));

    // Advance to Turn 3 PrecombatMain (ALICE's next turn): both cards must STILL be playable!
    game = advance_until(game, 3, Step::PrecombatMain);
    game = submit(
        &game,
        ALICE,
        GameCommand::PlayLand {
            land: obj(&game, 3),
        },
    );
    assert_eq!(
        zone_of(&game, 3),
        Some(ObjectZone::Battlefield),
        "Light Up the Stage exiled land must be playable on controller's next turn (Turn 3)"
    );

    game = submit(
        &game,
        ALICE,
        GameCommand::ActivateMana {
            source: obj(&game, 3),
            ability: ManaAbilityRef::BasicLand(BasicLandType::Forest),
        },
    );
    game = submit(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: obj(&game, 2),
            payment: pay(&[(ManaType::Green, 1)]),
        },
    );
    game = resolve_stack(game);
    assert_eq!(
        zone_of(&game, 2),
        Some(ObjectZone::Battlefield),
        "Light Up the Stage exiled creature must be castable on controller's next turn (Turn 3)"
    );
}

#[test]
fn e2e_cluster02_escape_to_the_wilds_impulse_persists_through_next_turn() {
    let escape = compile_program(
        "Escape to the Wilds",
        Some("{3}{R}{G}"),
        "Sorcery",
        "Exile the top five cards of your library. You may play cards exiled this way until the end of your next turn.\nYou may play an additional land this turn.",
        None,
    );
    let mut cards = vec![seed(1, ALICE, ObjectDestination::Hand, escape)];
    for id in 2..=6 {
        cards.push(seed(
            id,
            ALICE,
            ObjectDestination::LibraryBottom,
            plain_land(&format!("Escape Forest {id}")),
        ));
    }
    cards.extend(filler_libraries(100));

    let mut game = setup_game(
        cards,
        vec![
            floating(ALICE, ManaType::Red, 1),
            floating(ALICE, ManaType::Green, 4),
        ],
    );

    game = submit(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: obj(&game, 1),
            payment: pay(&[(ManaType::Red, 1), (ManaType::Green, 4)]),
        },
    );
    game = resolve_stack(game);

    assert_eq!(zone_of(&game, 2), Some(ObjectZone::Exile));

    // Advance to Turn 3 PrecombatMain (ALICE's next turn): must still be playable!
    game = advance_until(game, 3, Step::PrecombatMain);
    game = submit(
        &game,
        ALICE,
        GameCommand::PlayLand {
            land: obj(&game, 2),
        },
    );
    assert_eq!(
        zone_of(&game, 2),
        Some(ObjectZone::Battlefield),
        "Escape to the Wilds exiled card must be playable on Turn 3"
    );

    // Advance to Turn 5 PrecombatMain (after ALICE's next turn): permission must have expired!
    game = advance_until(game, 5, Step::PrecombatMain);
    let expired_res = try_submit(
        &game,
        ALICE,
        GameCommand::PlayLand {
            land: obj(&game, 3),
        },
    );
    assert!(
        expired_res.is_err(),
        "Escape to the Wilds impulse permission must expire after controller's next turn (Turn 5)"
    );
}

#[test]
fn e2e_cluster02_showdown_of_the_skalds_chapter1_impulse_persists_through_next_turn() {
    let showdown = compile_program(
        "Showdown of the Skalds",
        Some("{2}{R}{W}"),
        "Enchantment — Saga",
        "(As this Saga enters and after your draw step, add a lore counter. Sacrifice after III.)\nI — Exile the top four cards of your library. Until the end of your next turn, you may play those cards.\nII, III — Whenever you cast a spell this turn, put a +1/+1 counter on target creature you control.",
        None,
    );
    let mut cards = vec![seed(1, ALICE, ObjectDestination::Hand, showdown)];
    for id in 2..=5 {
        cards.push(seed(
            id,
            ALICE,
            ObjectDestination::LibraryBottom,
            plain_land(&format!("Skalds Forest {id}")),
        ));
    }
    cards.extend(filler_libraries(100));

    let mut game = setup_game(
        cards,
        vec![
            floating(ALICE, ManaType::Red, 2),
            floating(ALICE, ManaType::White, 2),
        ],
    );

    // Turn 1 PrecombatMain: Cast Showdown of the Skalds -> Chapter I triggers & resolves.
    game = submit(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: obj(&game, 1),
            payment: pay(&[(ManaType::Red, 2), (ManaType::White, 2)]),
        },
    );
    game = resolve_stack(game);

    assert_eq!(
        zone_of(&game, 2),
        Some(ObjectZone::Exile),
        "Showdown of the Skalds Chapter I must exile the top 4 cards"
    );

    // Advance to Turn 3 PrecombatMain (ALICE's next turn): exiled card must STILL be playable!
    game = advance_until(game, 3, Step::PrecombatMain);
    game = submit(
        &game,
        ALICE,
        GameCommand::PlayLand {
            land: obj(&game, 2),
        },
    );
    assert_eq!(
        zone_of(&game, 2),
        Some(ObjectZone::Battlefield),
        "Showdown of the Skalds Chapter I impulse permission must persist through Turn 3"
    );

    // Advance to Turn 5 PrecombatMain: permission must have expired!
    game = advance_until(game, 5, Step::PrecombatMain);
    let expired_res = try_submit(
        &game,
        ALICE,
        GameCommand::PlayLand {
            land: obj(&game, 3),
        },
    );
    assert!(
        expired_res.is_err(),
        "Showdown of the Skalds Chapter I impulse permission must expire after Turn 3"
    );
}

// ============================================================================
// CLUSTER 1 NEGATIVE / INTERACTION CHECKS (CR 605.1a / 605.1b)
// ============================================================================

#[test]
fn e2e_cluster01_deathrite_shaman_targeted_ability_still_uses_stack() {
    let drs = compile_program(
        "Deathrite Shaman",
        Some("{B/G}"),
        "Creature — Elf Shaman",
        "{T}: Exile target land card from a graveyard. Add one mana of any color.\n{B}, {T}: Exile target instant or sorcery card from a graveyard. Each opponent loses 2 life.\n{G}, {T}: Exile target creature card from a graveyard. You gain 2 life.",
        Some(("1", "2")),
    );
    assert!(
        !drs.activated.is_empty(),
        "Deathrite Shaman must compile its activated abilities"
    );
    // CR 605.1a: None of Deathrite Shaman's abilities are mana abilities because all require targets!
    for ab in &drs.activated {
        assert!(
            !ab.is_mana_ability(false),
            "CR 605.1a: targeted ability {:?} on Deathrite Shaman must NOT be a mana ability",
            ab.id
        );
    }
}

#[test]
fn e2e_cluster01_axebane_plus_leyline_of_abundance_both_bypass_stack() {
    let axebane = compile_program(
        "Axebane Guardian",
        Some("{2}{G}"),
        "Creature — Human Druid",
        "Defender\n{T}: Add X mana in any combination of colors, where X is the number of creatures with defender you control.",
        Some(("0", "3")),
    );
    let leyline = compile_program(
        "Leyline of Abundance",
        Some("{2}{G}{G}"),
        "Enchantment",
        "If Leyline of Abundance is in your opening hand, you may begin the game with it on the battlefield.\nWhenever you tap a creature for mana, add an additional {G}.\n{6}{G}{G}: Put a +1/+1 counter on each creature you control.",
        None,
    );
    let ab_id = axebane.activated[0].id;
    let mut cards = vec![
        seed(
            1,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            axebane,
        ),
        seed(
            2,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            leyline,
        ),
    ];
    cards.extend(filler_libraries(100));
    let mut game = advance_until(setup_game(cards, vec![]), 3, Step::PrecombatMain);

    game = submit(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: obj(&game, 1),
            ability: ab_id,
            payment: None,
        },
    );
    assert!(
        game.execution().window().entries().is_empty(),
        "CR 605.1a: Axebane Guardian activation must not use the stack"
    );
    if let Some(pending) = game.pending_decision() {
        let chooser = pending.chooser();
        game = reply(&game, chooser, DecisionReply::ManaColor(ManaType::Blue));
    }
    assert!(
        game.execution().window().entries().is_empty(),
        "CR 605.1b: Leyline of Abundance triggered mana ability must resolve without using the stack"
    );
    assert!(game.pending_decision().is_none());
    assert_eq!(pool(&game, ALICE, ManaType::Blue), 1.into());
    assert_eq!(pool(&game, ALICE, ManaType::Green), 1.into());
}

// ============================================================================
// CLUSTER 3 & 4 LIVE GAMESTATE SPOT-CHECKS
// ============================================================================

#[test]
fn e2e_cluster03_partner_with_regna_finds_krav_in_live_game() {
    let regna = compile_program(
        "Regna, the Redeemer",
        Some("{5}{W}"),
        "Legendary Creature — Angel",
        "Partner with Krav, the Unredeemed (When this creature enters, target player may put Krav into their hand from their library, then shuffle.)\nFlying",
        Some(("4", "4")),
    );
    let krav = compile_program(
        "Krav, the Unredeemed",
        Some("{4}{B}"),
        "Legendary Creature — Demon",
        "Partner with Regna, the Redeemer",
        Some(("3", "3")),
    );
    let mut cards = vec![
        seed(1, ALICE, ObjectDestination::Hand, regna),
        seed(2, ALICE, ObjectDestination::LibraryBottom, krav),
    ];
    cards.extend(filler_libraries(100));

    let mut game = setup_game(cards, vec![floating(ALICE, ManaType::White, 6)]);
    game = submit(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: obj(&game, 1),
            payment: pay(&[(ManaType::White, 6)]),
        },
    );
    // Resolve Regna, then handle Partner With ETB trigger target / optional / library search decisions.
    for _ in 0..40 {
        if let Some(pending) = game.pending_decision() {
            let chooser = pending.chooser();
            let choice = match pending.frame() {
                RuleFrame::TriggerTarget(_) => DecisionReply::TriggerTarget(
                    spellwake_engine::targets::TargetRef::Player(ALICE),
                ),
                RuleFrame::OptionalEffect(_) => DecisionReply::OptionalEffect(
                    spellwake_engine::effects::OptionalEffectChoice::Take,
                ),
                RuleFrame::LibraryTop(_) => {
                    DecisionReply::LibraryTop(spellwake_engine::effects::LibraryTopReply::Search {
                        selected: Some(obj(&game, 2)),
                    })
                }
                other => panic!("unexpected decision during Regna Partner With: {other:?}"),
            };
            game = reply(&game, chooser, choice);
            continue;
        }
        if game.execution().window().entries().is_empty() {
            break;
        }
        game = step_forward(&game);
    }
    assert_eq!(
        zone_of(&game, 1),
        Some(ObjectZone::Battlefield),
        "Regna must be on the battlefield"
    );
    assert_eq!(
        zone_of(&game, 2),
        Some(ObjectZone::Hand(ALICE)),
        "Partner with Krav, the Unredeemed must find Krav (with preserved comma+space name) and put it into ALICE's hand"
    );
}

#[test]
fn e2e_cluster04_named_token_preserves_name_and_legendary_supertype_in_live_game() {
    let tolsimir = compile_program(
        "Tolsimir Wolfblood",
        Some("{4}{G}{W}"),
        "Legendary Creature — Elf Warrior",
        "Other green creatures you control get +1/+1.\nOther white creatures you control get +1/+1.\n{T}: Create Voja, a legendary 2/2 green and white Wolf creature token.",
        Some(("3", "4")),
    );
    assert_eq!(tolsimir.activated.len(), 1);
    let ab_id = tolsimir.activated[0].id;
    let mut cards = vec![seed(
        1,
        ALICE,
        ObjectDestination::Battlefield { controller: ALICE },
        tolsimir,
    )];
    cards.extend(filler_libraries(100));

    let mut game = advance_until(setup_game(cards, vec![]), 3, Step::PrecombatMain);
    game = submit(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: obj(&game, 1),
            ability: ab_id,
            payment: None,
        },
    );
    game = resolve_stack(game);

    let voja = game
        .execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.zone() == ObjectZone::Battlefield && o.is_token())
        .expect("Voja token must be created on the battlefield");
    let voja_id = voja.id();
    let voja_ch = game
        .execution()
        .current_characteristics(voja_id)
        .expect("characteristics query")
        .expect("Voja characteristics");
    let expected_name =
        spellwake_contracts::names::EnglishCardName::new("Voja".to_owned()).expect("Voja name");
    assert!(
        voja_ch.defined.names.iter().any(|n| n == &expected_name),
        "Voja token must preserve its explicit name, got {:?}",
        voja_ch.defined.names
    );
    assert!(
        voja_ch
            .defined
            .supertypes
            .contains(&spellwake_engine::program::Supertype::Legendary),
        "Voja token must preserve Supertype::Legendary, got {:?}",
        voja_ch.defined.supertypes
    );
}

#[test]
fn e2e_cluster01_bloom_tender_and_nykthos_mana_abilities_bypass_stack() {
    let bloom_tender = compile_program(
        "Bloom Tender",
        Some("{1}{G}"),
        "Creature — Elf Druid",
        "{T}: For each color among permanents you control, add one mana of that color.",
        Some(("1", "1")),
    );
    assert_eq!(bloom_tender.activated.len(), 1);
    assert!(
        bloom_tender.activated[0].is_mana_ability(false),
        "CR 605.1a: Bloom Tender's tap ability must be classified as a mana ability; body={:?}",
        bloom_tender.activated[0].body
    );

    let nykthos = compile_program(
        "Nykthos, Shrine to Nyx",
        None,
        "Legendary Land",
        "{T}: Add {C}.\n{2}, {T}: Choose a color. Add an amount of mana of that color equal to your devotion to that color.",
        None,
    );
    let nykthos_ab = nykthos
        .activated
        .iter()
        .find(|ab| ab.is_mana_ability(false))
        .unwrap_or_else(|| {
            panic!(
                "CR 605.1a: Nykthos devotion ability must be classified as a mana ability; activated={:?}",
                nykthos.activated
            )
        })
        .id;

    let mut cards = vec![
        seed(
            1,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            bloom_tender,
        ),
        seed(
            2,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            nykthos,
        ),
    ];
    cards.extend(filler_libraries(100));
    let mut game = advance_until(setup_game(cards, vec![]), 3, Step::PrecombatMain);

    // Activate Bloom Tender -> adds {G} immediately without using stack!
    let bt_ab = spellwake_engine::activated::ActivatedAbilityId(1000);
    game = submit(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: obj(&game, 1),
            ability: bt_ab,
            payment: None,
        },
    );
    assert!(
        game.execution().window().entries().is_empty(),
        "CR 605.1a: Bloom Tender must resolve without using the stack"
    );
    assert_eq!(pool(&game, ALICE, ManaType::Green), 1.into());

    // Add 2 more mana via a second Bloom Tender? No, just verify Nykthos devotion ability classification
    // and execute Nykthos with seeded {C}{C} in a fresh setup.
    let nykthos_2 = compile_program(
        "Nykthos, Shrine to Nyx",
        None,
        "Legendary Land",
        "{T}: Add {C}.\n{2}, {T}: Choose a color. Add an amount of mana of that color equal to your devotion to that color.",
        None,
    );
    let bear = compile_program(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );
    let mut game2 = setup_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                nykthos_2,
            ),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                bear,
            ),
        ],
        vec![floating(ALICE, ManaType::Colourless, 2)],
    );
    game2 = submit(
        &game2,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: obj(&game2, 1),
            ability: nykthos_ab,
            payment: pay(&[(ManaType::Colourless, 2)]),
        },
    );
    assert!(
        game2.execution().window().entries().is_empty(),
        "CR 605.1a: Nykthos devotion mana ability must NOT use the stack"
    );
    if let Some(pending) = game2.pending_decision() {
        let chooser = pending.chooser();
        // Option index 4 = "Green" in ["White", "Blue", "Black", "Red", "Green"].
        game2 = reply(
            &game2,
            chooser,
            DecisionReply::PromptChoice(spellwake_engine::toolbox::PromptChoiceReply::Options(
                vec![4],
            )),
        );
    }
    assert!(game2.pending_decision().is_none());
    assert!(game2.execution().window().entries().is_empty());
    assert_eq!(pool(&game2, ALICE, ManaType::Green), 1.into());
}
