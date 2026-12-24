//! End-to-end regression tests for Wave 3 Stage 3 CR bug batch `27_wave3_batch_08`.
//!
//! Compiles real Oracle texts through `spellwake-oracle-compiler` ->
//! `spellwake-card-programs` (`compile_custom_card`) -> live `GameState` execution,
//! verifying all 3 bug tags:
//! 1. `enchanted_land_selector_missing_attached_to_source` (Guardian Zendikon, Lithoform Blight)
//! 2. `enters_trigger_ignores_mana_value_filter` (Doc Ock's Tentacles, Dragon Shadow)
//! 3. `enters_untapped_trigger_rechecks_untapped_on_resolution` (Q Continuum / Ni'Var Science Academy)

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardCompiled, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{RulesInteger, creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    characteristics::KeywordAbility,
    combat::CombatRules,
    effects::{DecisionReply, OptionalEffectChoice, Program, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    land::BasicLandType,
    mana::{CastMode, CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{ObjectFilter, SourceRelation, TriggerEvent},
    setup::GameSeed,
    shuffle::EntropyTape,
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
        .expect("spawn compile thread")
        .join()
        .expect("join compile thread")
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

fn start_game(active: SeatId, cards: Vec<SeedCard>, mana: &[(SeatId, ManaType, i64)]) -> GameState {
    let vocab = load_vocab();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "release".into(),
        vocab.rules_revision().into(),
        "catalogue".into(),
        "programs".into(),
        "wave3-batch-08-e2e".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let battlefield_order = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let floating: Vec<FloatingMana> = mana
        .iter()
        .map(|&(player, mana_type, amount)| FloatingMana {
            player,
            mana_type,
            amount: amount.into(),
        })
        .collect();
    let seed = GameSeed::with_uniform_life(
        vec![ALICE, BOB],
        active,
        cards,
        battlefield_order,
        floating,
        20.into(),
        CombatRules::UnrestrictedFreeForAll,
        vocab,
        names,
    );
    GameState::initialize_scheduled(
        GameId(9308),
        context,
        seed,
        TurnStart {
            number: 2,
            step: Step::PrecombatMain,
        },
    )
    .expect("init game")
    .into_state()
    .with_entropy(EntropyTape::new(vec![1; 64]))
}

fn seed(card: u64, owner: SeatId, destination: ObjectDestination, program: Program) -> SeedCard {
    SeedCard {
        card: CardId(card),
        owner,
        destination,
        program,
    }
}

fn bf(controller: SeatId) -> ObjectDestination {
    ObjectDestination::Battlefield { controller }
}

fn pay(entries: &[(ManaType, i64)]) -> ManaPayment {
    ManaPayment {
        spend: entries
            .iter()
            .map(|&(mana_type, amount)| ManaSpend {
                mana_type,
                amount: RulesInteger::from(amount),
            })
            .collect(),
        from_lots: Default::default(),
    }
}

fn obj(state: &GameState, card: u64) -> ObjectId {
    state
        .execution()
        .window()
        .cards()
        .current_identity(CardId(card))
        .unwrap_or_else(|| panic!("CardId({card}) not found"))
}

fn card_zone(state: &GameState, card: u64) -> ObjectZone {
    let id = obj(state, card);
    state
        .execution()
        .window()
        .cards()
        .get(id)
        .unwrap_or_else(|| panic!("card {card} not found"))
        .zone()
}

fn pt_of(state: &GameState, id: ObjectId) -> (RulesInteger, RulesInteger) {
    let ev = state
        .execution()
        .evaluated_characteristics()
        .expect("evaluated characteristics");
    let ch = ev.get(id).expect("object characteristics");
    let pt = ch.power_toughness.as_ref().expect("creature P/T");
    (pt.derived.power.clone(), pt.derived.toughness.clone())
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

fn submit(state: &GameState, actor: SeatId, command: GameCommand) -> GameState {
    state
        .advance(GameInput {
            basis: state.basis().clone(),
            actor,
            command: command.clone(),
        })
        .unwrap_or_else(|e| {
            panic!(
                "command {command:?} by {actor:?} failed: {e:?} (phase={:?}, pending={:?})",
                state.execution().window().phase(),
                state.pending_decision()
            )
        })
        .into_state()
}

fn reply_decision(state: &GameState, actor: SeatId, choice: DecisionReply) -> GameState {
    let decision = state.pending_decision().expect("pending decision").id();
    submit(state, actor, GameCommand::Reply { decision, choice })
}

fn resolve_all_with_may(mut state: GameState, accept_may: bool) -> GameState {
    for _ in 0..80 {
        if let Some(pending) = state.pending_decision() {
            let chooser = pending.chooser();
            let reply = match pending.frame() {
                RuleFrame::OptionalEffect(_) => DecisionReply::OptionalEffect(if accept_may {
                    OptionalEffectChoice::Take
                } else {
                    OptionalEffectChoice::Decline
                }),
                RuleFrame::Triggers(_) => DecisionReply::TriggerModes(vec![CastMode {
                    mode: 0,
                    target: None,
                    targets: Vec::new(),
                }]),
                other => panic!("unexpected pending decision frame: {other:?}"),
            };
            state = reply_decision(&state, chooser, reply);
            continue;
        }
        if state.execution().window().entries().is_empty()
            && matches!(
                state.execution().window().phase(),
                WindowPhase::Priority(PriorityPhase::Ready { .. })
            )
        {
            break;
        }
        let holder = priority_holder(&state);
        state = submit(&state, holder, GameCommand::Pass);
    }
    state
}

fn cast_targeted(
    state: GameState,
    actor: SeatId,
    spell_card: u64,
    target: ObjectId,
    mana: &[(ManaType, i64)],
) -> GameState {
    let spell = obj(&state, spell_card);
    let state = submit(
        &state,
        actor,
        GameCommand::CastWithResources {
            spell,
            target: Some(TargetRef::Object(target)),
            payment: CastingPayment {
                mana: Some(pay(mana)),
                ..CastingPayment::default()
            },
        },
    );
    resolve_all_with_may(state, true)
}

fn cast_untargeted(
    state: GameState,
    actor: SeatId,
    spell_card: u64,
    mana: &[(ManaType, i64)],
) -> GameState {
    let spell = obj(&state, spell_card);
    let state = submit(
        &state,
        actor,
        GameCommand::CastUntargeted {
            spell,
            payment: Some(pay(mana)),
        },
    );
    resolve_all_with_may(state, true)
}

fn forest_program() -> Program {
    compile_program(
        "Forest",
        None,
        "Basic Land — Forest",
        "({T}: Add {G}.)",
        None,
    )
}

fn wild_growth_program() -> Program {
    compile_program(
        "Wild Growth",
        Some("{G}"),
        "Enchantment — Aura",
        "Enchant land\nWhenever enchanted land is tapped for mana, its controller adds an additional {G}.",
        None,
    )
}

fn stone_rain_program() -> Program {
    compile_program(
        "Stone Rain",
        Some("{2}{R}"),
        "Sorcery",
        "Destroy target land.",
        None,
    )
}

// ============================================================================
// 1. enchanted_land_selector_missing_attached_to_source
// ============================================================================

#[test]
fn guardian_zendikon_animates_and_returns_only_its_own_enchanted_land() {
    let guardian_zendikon = compile_program(
        "Guardian Zendikon",
        Some("{2}{W}"),
        "Enchantment — Aura",
        "Enchant land\nEnchanted land is a 2/6 white Wall creature with defender. It's still a land.\nWhen enchanted land dies, return that card to its owner's hand.",
        None,
    );

    let state = start_game(
        ALICE,
        vec![
            seed(1, ALICE, ObjectDestination::Hand, guardian_zendikon),
            seed(2, ALICE, ObjectDestination::Hand, wild_growth_program()),
            seed(3, ALICE, bf(ALICE), forest_program()),
            seed(4, ALICE, bf(ALICE), forest_program()),
            seed(5, ALICE, ObjectDestination::Hand, stone_rain_program()),
            seed(6, ALICE, ObjectDestination::Hand, stone_rain_program()),
        ],
        &[
            (ALICE, ManaType::White, 3),
            (ALICE, ManaType::Green, 1),
            (ALICE, ManaType::Red, 6),
        ],
    );
    let forest1 = obj(&state, 3);
    let forest2 = obj(&state, 4);

    let state = cast_targeted(state, ALICE, 1, forest1, &[(ManaType::White, 3)]);
    let state = cast_targeted(state, ALICE, 2, forest2, &[(ManaType::Green, 1)]);

    let ev = state.execution().evaluated_characteristics().expect("eval");
    let f1 = ev.get(forest1).expect("forest1");
    let f2 = ev.get(forest2).expect("forest2");
    assert!(
        f1.is_creature(),
        "Forest1 enchanted by Guardian Zendikon must be a creature"
    );
    assert_eq!(
        pt_of(&state, forest1),
        (RulesInteger::from(2), RulesInteger::from(6))
    );
    assert!(f1.has_keyword(KeywordAbility::Defender));
    assert!(
        !f2.is_creature(),
        "Forest2 enchanted by Wild Growth must NOT be animated by Guardian Zendikon"
    );

    // Destroy Forest2 (enchanted by Wild Growth): Guardian Zendikon must NOT return it.
    let state = cast_targeted(state, ALICE, 5, forest2, &[(ManaType::Red, 3)]);
    assert_eq!(
        card_zone(&state, 4),
        ObjectZone::Graveyard(ALICE),
        "Forest2 must stay in graveyard when destroyed (not enchanted by Guardian Zendikon)"
    );

    // Destroy Forest1 (enchanted by Guardian Zendikon): must return to Alice's hand.
    let state = cast_targeted(state, ALICE, 6, forest1, &[(ManaType::Red, 3)]);
    assert_eq!(
        card_zone(&state, 3),
        ObjectZone::Hand(ALICE),
        "Forest1 must return to Alice's hand when it dies while enchanted by Guardian Zendikon"
    );
}

#[test]
fn lithoform_blight_strips_land_types_only_from_its_own_enchanted_land() {
    let lithoform_blight = compile_program(
        "Lithoform Blight",
        Some("{1}{B}"),
        "Enchantment — Aura",
        "Enchant land\nWhen this Aura enters, draw a card.\nEnchanted land loses all land types and abilities and has \"{T}: Add {C}\" and \"{T}, Pay 1 life: Add one mana of any color.\"",
        None,
    );

    let state = start_game(
        ALICE,
        vec![
            seed(1, ALICE, ObjectDestination::Hand, lithoform_blight),
            seed(2, ALICE, ObjectDestination::Hand, wild_growth_program()),
            seed(3, ALICE, bf(ALICE), forest_program()),
            seed(4, ALICE, bf(ALICE), forest_program()),
            seed(5, ALICE, ObjectDestination::LibraryTop, forest_program()),
        ],
        &[(ALICE, ManaType::Black, 2), (ALICE, ManaType::Green, 1)],
    );
    let forest1 = obj(&state, 3);
    let forest2 = obj(&state, 4);

    let state = cast_targeted(state, ALICE, 1, forest1, &[(ManaType::Black, 2)]);
    let state = cast_targeted(state, ALICE, 2, forest2, &[(ManaType::Green, 1)]);

    let ev = state.execution().evaluated_characteristics().expect("eval");
    let f1 = ev.get(forest1).expect("forest1");
    let f2 = ev.get(forest2).expect("forest2");
    assert!(
        f1.current_land_subtypes.is_empty(),
        "Forest1 enchanted by Lithoform Blight must lose all land types, got {:?}",
        f1.current_land_subtypes
    );
    let f2_basics: Vec<BasicLandType> = f2
        .current_land_subtypes
        .iter()
        .filter_map(|lt| lt.basic())
        .collect();
    assert_eq!(
        f2_basics,
        vec![BasicLandType::Forest],
        "Forest2 enchanted by Wild Growth must retain Forest subtype"
    );
}

// ============================================================================
// 2. enters_trigger_ignores_mana_value_filter
// ============================================================================

#[test]
fn doc_ocks_tentacles_only_triggers_for_mana_value_5_or_greater() {
    let tentacles = compile_program(
        "Doc Ock's Tentacles",
        Some("{1}"),
        "Artifact — Equipment",
        "Whenever a creature you control with mana value 5 or greater enters, attach this Equipment to it.\nEquipped creature gets +4/+4.\nEquip {4}",
        None,
    );
    let hill_giant = compile_program(
        "Hill Giant",
        Some("{3}{R}"),
        "Creature — Giant",
        "",
        Some(("3", "3")),
    );
    let air_elemental = compile_program(
        "Air Elemental",
        Some("{3}{U}{U}"),
        "Creature — Elemental",
        "Flying",
        Some(("4", "4")),
    );

    let state = start_game(
        ALICE,
        vec![
            seed(1, ALICE, bf(ALICE), tentacles),
            seed(2, ALICE, ObjectDestination::Hand, hill_giant),
            seed(3, ALICE, ObjectDestination::Hand, air_elemental),
        ],
        &[(ALICE, ManaType::Red, 4), (ALICE, ManaType::Blue, 5)],
    );

    // Cast MV 4 Hill Giant: Doc Ock's Tentacles must NOT trigger or attach.
    let state = cast_untargeted(state, ALICE, 2, &[(ManaType::Red, 4)]);
    let tentacles_id = obj(&state, 1);
    let giant_id = obj(&state, 2);
    assert_eq!(
        state.execution().attached_to(tentacles_id),
        None,
        "MV 4 Hill Giant must NOT trigger Doc Ock's Tentacles"
    );
    assert_eq!(
        pt_of(&state, giant_id),
        (RulesInteger::from(3), RulesInteger::from(3))
    );

    // Cast MV 5 Air Elemental: Doc Ock's Tentacles MUST trigger and attach (+4/+4 -> 8/8).
    let state = cast_untargeted(state, ALICE, 3, &[(ManaType::Blue, 5)]);
    let elemental_id = obj(&state, 3);
    assert_eq!(
        state.execution().attached_to(tentacles_id),
        Some(TargetRef::Object(elemental_id)),
        "MV 5 Air Elemental must trigger Doc Ock's Tentacles and attach"
    );
    assert_eq!(
        pt_of(&state, elemental_id),
        (RulesInteger::from(8), RulesInteger::from(8))
    );
}

#[test]
fn dragon_shadow_graveyard_trigger_only_fires_for_mana_value_6_or_greater() {
    let dragon_shadow = compile_program(
        "Dragon Shadow",
        Some("{1}{B}"),
        "Enchantment — Aura",
        "Enchant creature\nEnchanted creature gets +1/+0 and has fear.\nWhen a creature with mana value 6 or greater enters, you may return this card from your graveyard to the battlefield attached to that creature.",
        None,
    );
    let llanowar_elves = compile_program(
        "Llanowar Elves",
        Some("{G}"),
        "Creature — Elf Druid",
        "{T}: Add {G}.",
        Some(("1", "1")),
    );
    let air_elemental = compile_program(
        "Air Elemental",
        Some("{3}{U}{U}"),
        "Creature — Elemental",
        "Flying",
        Some(("4", "4")),
    );
    let craw_wurm = compile_program(
        "Craw Wurm",
        Some("{4}{G}{G}"),
        "Creature — Wurm",
        "",
        Some(("6", "4")),
    );

    let state = start_game(
        ALICE,
        vec![
            seed(1, ALICE, ObjectDestination::Graveyard, dragon_shadow),
            seed(2, ALICE, ObjectDestination::Hand, llanowar_elves),
            seed(3, ALICE, ObjectDestination::Hand, air_elemental),
            seed(4, ALICE, ObjectDestination::Hand, craw_wurm),
        ],
        &[(ALICE, ManaType::Green, 7), (ALICE, ManaType::Blue, 5)],
    );

    // MV 1 Llanowar Elves: Dragon Shadow stays in graveyard.
    let state = cast_untargeted(state, ALICE, 2, &[(ManaType::Green, 1)]);
    assert_eq!(
        card_zone(&state, 1),
        ObjectZone::Graveyard(ALICE),
        "MV 1 Llanowar Elves must NOT trigger Dragon Shadow from graveyard"
    );

    // MV 5 Air Elemental: Dragon Shadow stays in graveyard.
    let state = cast_untargeted(state, ALICE, 3, &[(ManaType::Blue, 5)]);
    assert_eq!(
        card_zone(&state, 1),
        ObjectZone::Graveyard(ALICE),
        "MV 5 Air Elemental must NOT trigger Dragon Shadow from graveyard"
    );

    // MV 6 Craw Wurm: Dragon Shadow triggers from graveyard and attaches to Craw Wurm!
    let state = cast_untargeted(state, ALICE, 4, &[(ManaType::Green, 6)]);
    assert_eq!(
        card_zone(&state, 1),
        ObjectZone::Battlefield,
        "MV 6 Craw Wurm must trigger Dragon Shadow and return it to the battlefield"
    );
    let shadow_id = obj(&state, 1);
    let wurm_id = obj(&state, 4);
    assert_eq!(
        state.execution().attached_to(shadow_id),
        Some(TargetRef::Object(wurm_id)),
        "Dragon Shadow must attach to Craw Wurm"
    );
    assert_eq!(
        pt_of(&state, wurm_id),
        (RulesInteger::from(7), RulesInteger::from(4))
    );
}

// ============================================================================
// 3. enters_untapped_trigger_rechecks_untapped_on_resolution
// ============================================================================

#[test]
fn enters_untapped_modal_land_resolves_when_tapped_in_response() {
    let modal_land = compile_program(
        "Science Outpost",
        None,
        "Land",
        "This land enters tapped unless you control two or more other lands.\nWhen this land enters untapped, choose one —\n• Draw a card.\n• You gain 2 life.\n{T}: Add {C}.",
        None,
    );

    // Verify IR structure: trigger condition is encoded on TriggerEvent::Enters (tapped: Some(false)),
    // NOT as an intervening-if with recheck_on_resolution.
    assert_eq!(modal_land.triggered.len(), 1);
    let trig = &modal_land.triggered[0];
    assert!(
        trig.condition.intervening_if.is_none(),
        "enters untapped must NOT emit an intervening_if; got {:?}",
        trig.condition.intervening_if
    );
    assert!(
        !trig.condition.recheck_on_resolution,
        "enters untapped must NOT set recheck_on_resolution (CR 603.4)"
    );
    assert!(
        matches!(
            *trig.condition.event,
            TriggerEvent::Enters {
                subject: ObjectFilter::Clause(c),
                ..
            } if c.source_relation == SourceRelation::SelfObject && c.tapped == Some(false)
        ),
        "expected Enters SelfObject with tapped == Some(false), got {:?}",
        trig.condition.event
    );

    // Case A: Alice controls 2 Forests, plays Science Outpost -> enters untapped -> trigger stacks.
    // Alice taps Science Outpost for {C} in response to the trigger -> trigger MUST STILL RESOLVE!
    let state = start_game(
        ALICE,
        vec![
            seed(1, ALICE, ObjectDestination::Hand, modal_land.clone()),
            seed(2, ALICE, bf(ALICE), forest_program()),
            seed(3, ALICE, bf(ALICE), forest_program()),
            seed(4, ALICE, ObjectDestination::LibraryTop, forest_program()),
        ],
        &[],
    );
    let land_hand = obj(&state, 1);
    let state = submit(&state, ALICE, GameCommand::PlayLand { land: land_hand });

    // Choose mode 0 ("Draw a card.") when putting the modal trigger on the stack, if prompted.
    let state = if let Some(pending) = state.pending_decision() {
        let chooser = pending.chooser();
        reply_decision(
            &state,
            chooser,
            DecisionReply::TriggerModes(vec![CastMode {
                mode: 0,
                target: None,
                targets: Vec::new(),
            }]),
        )
    } else {
        state
    };

    assert_eq!(
        state.execution().window().entries().len(),
        1,
        "ETB trigger must be on the stack when Science Outpost enters untapped"
    );

    // Tap Science Outpost for {C} in response to its own ETB trigger!
    let land_bf = obj(&state, 1);
    let mana_ability_id = spellwake_engine::mana::ManaAbilityRef::Printed(
        modal_land.mana.first().expect("land mana ability").id,
    );
    let state = submit(
        &state,
        ALICE,
        GameCommand::ActivateMana {
            source: land_bf,
            ability: mana_ability_id,
        },
    );
    assert_eq!(
        state
            .execution()
            .window()
            .cards()
            .get(land_bf)
            .expect("land")
            .tapped(),
        Some(true),
        "Science Outpost must now be tapped in response to its ETB trigger"
    );

    // Resolve the trigger: card 4 must be drawn into Alice's hand!
    let state = resolve_all_with_may(state, true);
    assert_eq!(
        card_zone(&state, 4),
        ObjectZone::Hand(ALICE),
        "Tapping Science Outpost in response must NOT cause its 'enters untapped' trigger to fizzle (CR 603.4)"
    );

    // Case B: Alice controls 0 other lands -> Science Outpost enters tapped -> trigger must NOT fire.
    let state_tapped = start_game(
        ALICE,
        vec![
            seed(1, ALICE, ObjectDestination::Hand, modal_land),
            seed(2, ALICE, ObjectDestination::LibraryTop, forest_program()),
        ],
        &[],
    );
    let land_hand_b = obj(&state_tapped, 1);
    let state_tapped = submit(
        &state_tapped,
        ALICE,
        GameCommand::PlayLand { land: land_hand_b },
    );
    assert_eq!(
        state_tapped.execution().window().entries().len(),
        0,
        "When Science Outpost enters tapped, its 'enters untapped' trigger must NOT fire"
    );
    assert_eq!(
        card_zone(&state_tapped, 2),
        ObjectZone::Library(ALICE),
        "No card should be drawn when Science Outpost enters tapped"
    );
}

#[test]
fn explicit_intervening_if_untapped_still_rechecks_on_resolution() {
    let intervening_land = compile_program(
        "Intervening Outpost",
        None,
        "Land",
        "When this land enters, if it's untapped, draw a card.\n{T}: Add {C}.",
        None,
    );

    assert_eq!(intervening_land.triggered.len(), 1);
    assert!(
        intervening_land.triggered[0]
            .condition
            .recheck_on_resolution,
        "Explicit intervening-if ('if it's untapped') MUST keep recheck_on_resolution: true (CR 603.4)"
    );

    let state = start_game(
        ALICE,
        vec![
            seed(1, ALICE, ObjectDestination::Hand, intervening_land.clone()),
            seed(2, ALICE, ObjectDestination::LibraryTop, forest_program()),
        ],
        &[],
    );
    let land_hand = obj(&state, 1);
    let state = submit(&state, ALICE, GameCommand::PlayLand { land: land_hand });
    assert_eq!(
        state.execution().window().entries().len(),
        1,
        "Intervening-if trigger must stack when land enters untapped"
    );

    // Tap the land in response -> intervening-if is now false -> trigger does nothing on resolution.
    let land_bf = obj(&state, 1);
    let mana_ability_id = spellwake_engine::mana::ManaAbilityRef::Printed(
        intervening_land.mana.first().expect("land mana ability").id,
    );
    let state = submit(
        &state,
        ALICE,
        GameCommand::ActivateMana {
            source: land_bf,
            ability: mana_ability_id,
        },
    );
    let state = resolve_all_with_may(state, true);
    assert_eq!(
        card_zone(&state, 2),
        ObjectZone::Library(ALICE),
        "Explicit intervening-if 'if it's untapped' MUST NOT draw when tapped in response (CR 603.4)"
    );
}
