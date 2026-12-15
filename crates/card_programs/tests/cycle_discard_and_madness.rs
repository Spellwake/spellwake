//! End-to-end regression tests for Stage 3 CR bug cluster `15_cycle_discard_and_madness`.
//!
//! Compiles real Scryfall Oracle texts through `spellwake-oracle-compiler` ->
//! `spellwake-card-programs` (`compile_custom_card`) -> live `GameState` execution,
//! verifying:
//! 1. `cycle_or_discard_trigger_double_fires_on_cycle` (Archfiend of Ifnir, Ruthless Sniper)
//! 2. `discard_to_battlefield_replacement_missing_timestamp` (Wilt-Leaf Liege, Nullhide Ferox)
//! 3. `madness_discard_exiles_without_cast_trigger` (Anje's Ravager, Curse of Fool's Wisdom)

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardCompiled, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{RulesInteger, creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    activated::{HandDiscardKeyword, SourceCost},
    combat::CombatRules,
    effects::{DecisionReply, ExileCastAbility, OptionalEffectChoice, Program, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    mana::{CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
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
        "cycle-discard-and-madness-e2e".into(),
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
        GameId(2015),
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

fn advance_to_idle_or_decision(mut game: GameState) -> GameState {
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
    game
}

fn vanilla_creature(name: &str, cost: &str, p: &str, t: &str) -> Program {
    compile_program(name, Some(cost), "Creature — Bear", "", Some((p, t)))
}

fn cycling_card() -> Program {
    compile_program(
        "Drifting Meadow",
        None,
        "Land",
        "Drifting Meadow enters tapped.\n{T}: Add {W}.\nCycling {2} ({2}, Discard this card: Draw a card.)",
        None,
    )
}

fn faithless_looting() -> Program {
    compile_program(
        "Faithless Looting",
        Some("{R}"),
        "Sorcery",
        "Draw two cards, then discard two cards.\nFlashback {2}{R}",
        None,
    )
}

// ============================================================================
// 1. cycle_or_discard_trigger_double_fires_on_cycle
// ============================================================================

#[test]
fn archfiend_of_ifnir_triggers_only_once_on_cycle() {
    let archfiend = compile_program(
        "Archfiend of Ifnir",
        Some("{3}{B}{B}"),
        "Creature — Demon",
        "Flying\nWhenever you cycle or discard another card, put a -1/-1 counter on each creature your opponents control.\nCycling {2} ({2}, Discard this card: Draw a card.)",
        Some(("5", "4")),
    );
    let opp_bear = vanilla_creature("Hill Giant", "{3}{R}", "3", "3");
    let cycler = cycling_card();
    let filler = vanilla_creature("Grizzly Bears", "{1}{G}", "2", "2");

    let state = setup_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                archfiend,
            ),
            seed(
                2,
                BOB,
                ObjectDestination::Battlefield { controller: BOB },
                opp_bear,
            ),
            seed(3, ALICE, ObjectDestination::Hand, cycler),
            seed(4, ALICE, ObjectDestination::LibraryTop, filler),
        ],
        vec![floating(ALICE, ManaType::Colourless, 2)],
    );

    let cycler_id = obj(&state, 3);
    let cycle_ability = state
        .execution()
        .current_characteristics(cycler_id)
        .unwrap()
        .unwrap()
        .printed_text
        .activated
        .iter()
        .find(|a| {
            matches!(
                a.source_cost,
                SourceCost::HandDiscardSelf(HandDiscardKeyword::Cycling)
            )
        })
        .expect("cycling ability on Drifting Meadow")
        .id;

    let state = submit(
        &state,
        ALICE,
        GameCommand::Cycle {
            source: cycler_id,
            ability: cycle_ability,
            payment: Some(pay(&[(ManaType::Colourless, 2)])),
        },
    );

    // Must NOT prompt TriggerOrder with 2 Archfiend instances on a single cycle!
    assert!(
        state.pending_decision().is_none(),
        "single cycle must not produce two simultaneous Archfiend triggers; pending={:?}",
        state.pending_decision().map(|p| p.frame().clone())
    );
    // Stack should have exactly 2 entries: the cycling ability and ONE Archfiend trigger.
    assert_eq!(
        state.execution().window().entries().len(),
        2,
        "stack should contain cycling ability + exactly 1 Archfiend trigger"
    );

    let state = advance_to_idle_or_decision(state);
    assert!(state.pending_decision().is_none());
    assert!(state.execution().window().entries().is_empty());

    // Bob's 3/3 creature should have exactly ONE -1/-1 counter (2/2, NOT 1/1).
    let opp_id = obj(&state, 2);
    let pt = state
        .execution()
        .current_characteristics(opp_id)
        .unwrap()
        .unwrap()
        .power_toughness
        .unwrap()
        .derived;
    assert_eq!(
        (pt.power, pt.toughness),
        (2.into(), 2.into()),
        "Archfiend of Ifnir must put exactly one -1/-1 counter per cycle (CR 702.29c)"
    );
}

#[test]
fn ruthless_sniper_triggers_only_once_on_cycle() {
    let sniper = compile_program(
        "Ruthless Sniper",
        Some("{B}"),
        "Creature — Human Archer",
        "Whenever you cycle or discard a card, you may pay {1}. If you do, put a -1/-1 counter on target creature.",
        Some(("1", "2")),
    );
    let opp_bear = vanilla_creature("Hill Giant", "{3}{R}", "3", "3");
    let cycler = cycling_card();
    let filler = vanilla_creature("Grizzly Bears", "{1}{G}", "2", "2");

    let state = setup_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                sniper,
            ),
            seed(
                2,
                BOB,
                ObjectDestination::Battlefield { controller: BOB },
                opp_bear,
            ),
            seed(3, ALICE, ObjectDestination::Hand, cycler),
            seed(4, ALICE, ObjectDestination::LibraryTop, filler),
        ],
        vec![floating(ALICE, ManaType::Colourless, 3)],
    );

    let cycler_id = obj(&state, 3);
    let cycle_ability = state
        .execution()
        .current_characteristics(cycler_id)
        .unwrap()
        .unwrap()
        .printed_text
        .activated
        .iter()
        .find(|a| {
            matches!(
                a.source_cost,
                SourceCost::HandDiscardSelf(HandDiscardKeyword::Cycling)
            )
        })
        .expect("cycling ability")
        .id;

    let state = submit(
        &state,
        ALICE,
        GameCommand::Cycle {
            source: cycler_id,
            ability: cycle_ability,
            payment: Some(pay(&[(ManaType::Colourless, 2)])),
        },
    );

    // Must NOT ask for trigger ordering with 2 instances; Ruthless Sniper targets Bob's creature ONCE.
    let state = if let Some(pending) = state.pending_decision() {
        assert!(
            matches!(pending.frame(), RuleFrame::TriggerTarget(_)),
            "single cycle must queue exactly one Ruthless Sniper TriggerTarget (not trigger ordering); got {:?}",
            pending.frame()
        );
        let opp_id = obj(&state, 2);
        submit(
            &state,
            ALICE,
            GameCommand::Reply {
                decision: pending.id(),
                choice: DecisionReply::TriggerTarget(TargetRef::Object(opp_id)),
            },
        )
    } else {
        state
    };

    assert_eq!(
        state.execution().window().entries().len(),
        2,
        "stack should contain cycling ability + exactly 1 Ruthless Sniper trigger"
    );
}

// ============================================================================
// 2. discard_to_battlefield_replacement_missing_timestamp
// ============================================================================

#[test]
fn wilt_leaf_liege_opponent_discard_enters_battlefield_with_timestamp() {
    let opp_instant_discard = compile_program(
        "Funeral Charm",
        Some("{B}"),
        "Instant",
        "Target player discards a card.",
        None,
    );
    let liege = compile_program(
        "Wilt-Leaf Liege",
        Some("{1}{G/W}{G/W}{G/W}"),
        "Creature — Elf Knight",
        "Other green creatures you control get +1/+1.\nOther white creatures you control get +1/+1.\nIf a spell or ability an opponent controls causes you to discard Wilt-Leaf Liege, put it onto the battlefield instead of putting it into your graveyard.",
        Some(("4", "4")),
    );
    let watchwolf = compile_program(
        "Watchwolf",
        Some("{G}{W}"),
        "Creature — Wolf",
        "",
        Some(("3", "3")),
    );

    let state = setup_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, liege),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                watchwolf,
            ),
            seed(3, BOB, ObjectDestination::Hand, opp_instant_discard),
        ],
        vec![floating(BOB, ManaType::Black, 1)],
    );

    // Alice passes priority to Bob.
    let state = submit(&state, ALICE, GameCommand::Pass);
    let spell_id = obj(&state, 3);
    let state = submit(
        &state,
        BOB,
        GameCommand::CastPaid {
            spell: spell_id,
            target: TargetRef::Player(ALICE),
            payment: pay(&[(ManaType::Black, 1)]),
        },
    );

    // Resolve the opponent's discard spell. Must NOT crash with MissingBattlefieldTimestamp!
    let state = advance_to_idle_or_decision(state);
    let state = if let Some(pending) = state.pending_decision() {
        let liege_id = obj(&state, 1);
        let state = submit(
            &state,
            ALICE,
            GameCommand::Reply {
                decision: pending.id(),
                choice: DecisionReply::SelectResolution(vec![liege_id]),
            },
        );
        advance_to_idle_or_decision(state)
    } else {
        state
    };

    assert_eq!(
        card_zone(&state, 1),
        ObjectZone::Battlefield,
        "Wilt-Leaf Liege must be put onto the battlefield instead of the graveyard"
    );

    // Static abilities must evaluate cleanly (requiring a valid battlefield timestamp)
    // and buff Watchwolf (green + white) from 3/3 to 5/5!
    let wolf_id = obj(&state, 2);
    let pt = state
        .execution()
        .current_characteristics(wolf_id)
        .expect("characteristics evaluation must succeed with valid battlefield timestamp")
        .unwrap()
        .power_toughness
        .unwrap()
        .derived;
    assert_eq!(
        (pt.power, pt.toughness),
        (5.into(), 5.into()),
        "Wilt-Leaf Liege on battlefield must grant +1/+1 for green and +1/+1 for white to Watchwolf"
    );
}

#[test]
fn nullhide_ferox_opponent_discard_enters_battlefield_with_timestamp() {
    let ferox = compile_program(
        "Nullhide Ferox",
        Some("{2}{G}{G}"),
        "Creature — Beast",
        "Hexproof\nYou can't cast noncreature spells.\n{2}: Nullhide Ferox loses all abilities until end of turn. Any player may activate this ability.\nIf a spell or ability an opponent controls causes you to discard Nullhide Ferox, put it onto the battlefield instead of putting it into your graveyard.",
        Some(("6", "6")),
    );
    let opp_instant_discard = compile_program(
        "Funeral Charm",
        Some("{B}"),
        "Instant",
        "Target player discards a card.",
        None,
    );

    let state = setup_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, ferox),
            seed(2, BOB, ObjectDestination::Hand, opp_instant_discard),
        ],
        vec![floating(BOB, ManaType::Black, 1)],
    );

    let state = submit(&state, ALICE, GameCommand::Pass);
    let spell_id = obj(&state, 2);
    let state = submit(
        &state,
        BOB,
        GameCommand::CastPaid {
            spell: spell_id,
            target: TargetRef::Player(ALICE),
            payment: pay(&[(ManaType::Black, 1)]),
        },
    );

    let state = advance_to_idle_or_decision(state);
    let state = if let Some(pending) = state.pending_decision() {
        let ferox_id = obj(&state, 1);
        let state = submit(
            &state,
            ALICE,
            GameCommand::Reply {
                decision: pending.id(),
                choice: DecisionReply::SelectResolution(vec![ferox_id]),
            },
        );
        advance_to_idle_or_decision(state)
    } else {
        state
    };

    assert_eq!(
        card_zone(&state, 1),
        ObjectZone::Battlefield,
        "Nullhide Ferox must be put onto the battlefield instead of the graveyard"
    );
    let ferox_id = obj(&state, 1);
    let chars = state
        .execution()
        .current_characteristics(ferox_id)
        .expect("characteristics evaluation must succeed with valid battlefield timestamp")
        .unwrap();
    let pt = chars.power_toughness.unwrap().derived;
    assert_eq!((pt.power, pt.toughness), (6.into(), 6.into()));
}

// ============================================================================
// 3. madness_discard_exiles_without_cast_trigger
// ============================================================================

#[test]
fn anjes_ravager_madness_discard_queues_trigger_and_casts_or_moves_to_graveyard() {
    let ravager = compile_program(
        "Anje's Ravager",
        Some("{2}{R}"),
        "Creature — Raccoon",
        "Anje's Ravager attacks each combat if able.\nWhenever Anje's Ravager attacks, discard your hand, then draw three cards.\nMadness {1}{R} (If you discard this card, discard it into exile. When you do, cast it for its madness cost or put it into your graveyard.)",
        Some(("3", "3")),
    );
    let looting = faithless_looting();
    let filler1 = vanilla_creature("Bear A", "{1}{G}", "2", "2");
    let filler2 = vanilla_creature("Bear B", "{1}{G}", "2", "2");

    // Part A: Discard Anje's Ravager to Faithless Looting and cast it for its Madness cost {1}{R}.
    let state = setup_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, ravager.clone()),
            seed(2, ALICE, ObjectDestination::Hand, looting.clone()),
            seed(3, ALICE, ObjectDestination::LibraryTop, filler1.clone()),
            seed(4, ALICE, ObjectDestination::LibraryTop, filler2.clone()),
        ],
        vec![
            floating(ALICE, ManaType::Red, 2),
            floating(ALICE, ManaType::Colourless, 1),
        ],
    );

    let looting_id = obj(&state, 2);
    let state = submit(
        &state,
        ALICE,
        GameCommand::CastUntargeted {
            spell: looting_id,
            payment: Some(pay(&[(ManaType::Red, 1)])),
        },
    );

    // Resolve Faithless Looting until the discard selection prompt.
    let state = advance_to_idle_or_decision(state);
    let pending = state
        .pending_decision()
        .expect("Faithless Looting must prompt to discard 2 cards");
    let ravager_id = obj(&state, 1);
    let filler_id = obj(&state, 3);
    let state = submit(
        &state,
        ALICE,
        GameCommand::Reply {
            decision: pending.id(),
            choice: DecisionReply::SelectResolution(vec![ravager_id, filler_id]),
        },
    );

    // Anje's Ravager must be in Exile AND the Madness trigger MUST be on the stack!
    assert_eq!(card_zone(&state, 1), ObjectZone::Exile);
    assert_eq!(
        state.execution().window().entries().len(),
        1,
        "Madness discard must queue the Madness cast-or-graveyard trigger onto the stack (CR 702.35a)"
    );

    // Resolve the Madness trigger -> OptionalEffect(Madness) offer.
    let state = advance_to_idle_or_decision(state);
    let pending = state
        .pending_decision()
        .expect("Madness trigger must offer to cast Anje's Ravager");
    assert!(
        matches!(
            pending.frame(),
            RuleFrame::OptionalEffect(frame)
                if frame
                    .exile_cast()
                    .is_some_and(|offer| offer.ability == ExileCastAbility::Madness)
        ),
        "expected Madness OptionalEffect frame, got {:?}",
        pending.frame()
    );

    let state = submit(
        &state,
        ALICE,
        GameCommand::Reply {
            decision: pending.id(),
            choice: DecisionReply::MadnessCast {
                target: None,
                payment: CastingPayment {
                    mana: Some(pay(&[(ManaType::Red, 1), (ManaType::Colourless, 1)])),
                    ..Default::default()
                },
                mana_abilities: vec![],
            },
        },
    );
    assert_eq!(card_zone(&state, 1), ObjectZone::Stack);

    let state = advance_to_idle_or_decision(state);
    assert_eq!(
        card_zone(&state, 1),
        ObjectZone::Battlefield,
        "Anje's Ravager cast via Madness must resolve onto the battlefield"
    );

    // Part B: Decline Madness -> Anje's Ravager must move from Exile to Graveyard (not stranded in Exile).
    let state = setup_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, ravager),
            seed(2, ALICE, ObjectDestination::Hand, looting),
            seed(3, ALICE, ObjectDestination::LibraryTop, filler1),
            seed(4, ALICE, ObjectDestination::LibraryTop, filler2),
        ],
        vec![floating(ALICE, ManaType::Red, 1)],
    );
    let looting_id = obj(&state, 2);
    let state = submit(
        &state,
        ALICE,
        GameCommand::CastUntargeted {
            spell: looting_id,
            payment: Some(pay(&[(ManaType::Red, 1)])),
        },
    );
    let state = advance_to_idle_or_decision(state);
    let pending = state.pending_decision().expect("discard prompt");
    let ravager_id = obj(&state, 1);
    let filler_id = obj(&state, 3);
    let state = submit(
        &state,
        ALICE,
        GameCommand::Reply {
            decision: pending.id(),
            choice: DecisionReply::SelectResolution(vec![ravager_id, filler_id]),
        },
    );
    assert_eq!(card_zone(&state, 1), ObjectZone::Exile);
    assert_eq!(state.execution().window().entries().len(), 1);

    let state = advance_to_idle_or_decision(state);
    let pending = state.pending_decision().expect("Madness offer");
    let state = submit(
        &state,
        ALICE,
        GameCommand::Reply {
            decision: pending.id(),
            choice: DecisionReply::OptionalEffect(OptionalEffectChoice::Decline),
        },
    );
    let state = advance_to_idle_or_decision(state);
    assert_eq!(
        card_zone(&state, 1),
        ObjectZone::Graveyard(ALICE),
        "declining Madness must put the exiled card into its owner's graveyard (CR 702.35a)"
    );
}

#[test]
fn curse_of_fools_wisdom_madness_discard_queues_trigger_and_casts_onto_opponent() {
    let curse = compile_program(
        "Curse of Fool's Wisdom",
        Some("{4}{B}{B}"),
        "Enchantment — Aura Curse",
        "Enchant player\nWhenever enchanted player draws a card, they lose 2 life and you gain 2 life.\nMadness {3}{B} (If you discard this card, discard it into exile. When you do, cast it for its madness cost or put it into your graveyard.)",
        None,
    );
    let looting = faithless_looting();
    let filler1 = vanilla_creature("Bear A", "{1}{G}", "2", "2");
    let filler2 = vanilla_creature("Bear B", "{1}{G}", "2", "2");

    let state = setup_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, curse),
            seed(2, ALICE, ObjectDestination::Hand, looting),
            seed(3, ALICE, ObjectDestination::LibraryTop, filler1),
            seed(4, ALICE, ObjectDestination::LibraryTop, filler2),
        ],
        vec![
            floating(ALICE, ManaType::Red, 1),
            floating(ALICE, ManaType::Black, 1),
            floating(ALICE, ManaType::Colourless, 3),
        ],
    );

    let looting_id = obj(&state, 2);
    let state = submit(
        &state,
        ALICE,
        GameCommand::CastUntargeted {
            spell: looting_id,
            payment: Some(pay(&[(ManaType::Red, 1)])),
        },
    );

    let state = advance_to_idle_or_decision(state);
    let pending = state.pending_decision().expect("discard prompt");
    let curse_id = obj(&state, 1);
    let filler_id = obj(&state, 3);
    let state = submit(
        &state,
        ALICE,
        GameCommand::Reply {
            decision: pending.id(),
            choice: DecisionReply::SelectResolution(vec![curse_id, filler_id]),
        },
    );

    assert_eq!(card_zone(&state, 1), ObjectZone::Exile);
    assert_eq!(
        state.execution().window().entries().len(),
        1,
        "Madness discard of Curse of Fool's Wisdom must queue Madness trigger onto stack"
    );

    let state = advance_to_idle_or_decision(state);
    let pending = state.pending_decision().expect("Madness offer");
    let state = submit(
        &state,
        ALICE,
        GameCommand::Reply {
            decision: pending.id(),
            choice: DecisionReply::MadnessCast {
                target: Some(TargetRef::Player(BOB)),
                payment: CastingPayment {
                    mana: Some(pay(&[(ManaType::Black, 1), (ManaType::Colourless, 3)])),
                    ..Default::default()
                },
                mana_abilities: vec![],
            },
        },
    );
    assert_eq!(card_zone(&state, 1), ObjectZone::Stack);

    let state = advance_to_idle_or_decision(state);
    assert_eq!(
        card_zone(&state, 1),
        ObjectZone::Battlefield,
        "Curse of Fool's Wisdom cast via Madness must resolve onto the battlefield"
    );
    let curse_bf_id = obj(&state, 1);
    assert_eq!(
        state.execution().attached_to(curse_bf_id),
        Some(TargetRef::Player(BOB)),
        "Curse of Fool's Wisdom must be attached to Bob"
    );
}
