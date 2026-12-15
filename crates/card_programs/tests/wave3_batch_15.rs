//! End-to-end regression tests for Wave 3 batch `34_wave3_batch_15`:
//! 1. `while_attack_condition_compiled_as_intervening_if`:
//!    - Bridled Bighorn ("Whenever this creature attacks while saddled, create a 1/1 white Sheep creature token.")
//!    - Kirk, Enterprising Captain ("Whenever Kirk attacks while creatures you control have total power 8 or greater, ...")
//!    - Contrast tests verifying explicit `, if <cond>` intervening-if clauses STILL recheck on resolution (CR 603.4)
//!      and combined `while <cond>, if <cond>` triggers recheck ONLY the `, if <cond>` clause.

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    combat::{AttackDeclaration, CombatDecision, CombatRules},
    effects::{DecisionReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    mana::{FloatingMana, ManaAbilityRef, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, GameObject, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{Instruction, Program},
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
) -> Program {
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
    let compiled = std::thread::Builder::new()
        .stack_size(32 * 1024 * 1024)
        .spawn(move || compile_custom_card(&input, &vocab))
        .expect("spawn compile thread")
        .join()
        .expect("join compile thread");
    *compiled.program.unwrap_or_else(|| {
        panic!(
            "{name} must compile and lower cleanly; report={:?}",
            compiled.report
        )
    })
}

fn start_game(mut cards: Vec<SeedCard>, mana: &[(SeatId, ManaType, i64)]) -> GameState {
    // Seed filler libraries (bottom of library) so neither player decks out when advancing to Turn 3
    // (needed so seeded creatures lose summoning sickness under CR 302.6).
    let filler = forest_program();
    let mut next_id = 1000u64;
    for owner in [ALICE, BOB] {
        for _ in 0..8 {
            cards.push(SeedCard {
                card: CardId(next_id),
                owner,
                destination: ObjectDestination::LibraryBottom,
                program: filler.clone(),
            });
            next_id += 1;
        }
    }
    // Put one throwaway card on top of Alice's library so Turn 3's draw step draws it
    // instead of any test-seeded `LibraryTop` card (such as card 10).
    cards.push(SeedCard {
        card: CardId(next_id),
        owner: ALICE,
        destination: ObjectDestination::LibraryTop,
        program: filler,
    });
    let vocab = load_vocab();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "release".into(),
        vocab.rules_revision().into(),
        "catalogue".into(),
        "programs".into(),
        "wave3-batch-15-e2e".into(),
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
        ALICE,
        cards,
        battlefield_order,
        floating,
        20.into(),
        CombatRules::UnrestrictedFreeForAll,
        vocab,
        names,
    );
    let state = GameState::initialize_scheduled(
        GameId(3015),
        context,
        seed,
        TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
    )
    .expect("init")
    .into_state()
    .with_entropy(spellwake_engine::shuffle::EntropyTape::new(vec![1; 64]));
    advance_until(state, 3, Step::PrecombatMain)
}

fn advance_until(mut state: GameState, target_turn: u64, target_step: Step) -> GameState {
    for _ in 0..500 {
        let pos = state.turn().expect("turn active").position();
        if pos.number == target_turn
            && pos.step == target_step
            && state.pending_decision().is_none()
            && matches!(
                state.execution().window().phase(),
                WindowPhase::Priority(PriorityPhase::Ready { .. })
            )
        {
            return state;
        }
        if let Some(decision) = state.pending_decision() {
            let reply = match decision.frame() {
                RuleFrame::Combat(CombatDecision::Attackers(_)) => {
                    DecisionReply::DeclareAttackers(Vec::new())
                }
                RuleFrame::Combat(CombatDecision::Blockers(_)) => {
                    DecisionReply::DeclareBlockers(Vec::new())
                }
                other => panic!("unexpected decision while advancing turns: {other:?}"),
            };
            state = submit(
                &state,
                decision.chooser(),
                GameCommand::Reply {
                    decision: decision.id(),
                    choice: reply,
                },
            );
        } else {
            state = pass(&state);
        }
    }
    panic!(
        "did not reach turn {target_turn} step {target_step:?}; stuck at {:?}",
        state.turn().map(|t| t.position())
    );
}

fn seed(id: u64, owner: SeatId, dest: ObjectDestination, program: Program) -> SeedCard {
    SeedCard {
        card: CardId(id),
        owner,
        destination: dest,
        program,
    }
}

fn bf(owner: SeatId) -> ObjectDestination {
    ObjectDestination::Battlefield { controller: owner }
}

fn pay_mana(spends: &[(ManaType, i64)]) -> ManaPayment {
    ManaPayment {
        spend: spends
            .iter()
            .map(|&(mana_type, amount)| ManaSpend {
                mana_type,
                amount: amount.into(),
            })
            .collect(),
        ..ManaPayment::default()
    }
}

fn submit(state: &GameState, actor: SeatId, command: GameCommand) -> GameState {
    state
        .advance(GameInput {
            basis: state.basis().clone(),
            actor,
            command: command.clone(),
        })
        .unwrap_or_else(|err| panic!("command {command:?} by {actor:?} failed: {err:?}"))
        .into_state()
}

fn pass(state: &GameState) -> GameState {
    let actor = match state.execution().window().phase() {
        WindowPhase::Priority(PriorityPhase::Ready { holder })
        | WindowPhase::Priority(PriorityPhase::RequiresChecks { candidate: holder }) => holder,
        other => panic!(
            "expected priority window, got {other:?}, pending={:?}",
            state.pending_decision()
        ),
    };
    submit(state, actor, GameCommand::Pass)
}

fn resolve_all(mut state: GameState) -> GameState {
    for _ in 0..64 {
        if let Some(decision) = state.pending_decision() {
            let reply = match decision.frame() {
                RuleFrame::TimestampOrder(order) => DecisionReply::TimestampOrder(
                    order.members().iter().map(|m| m.member).collect(),
                ),
                other => panic!("unexpected decision while resolving stack: {other:?}"),
            };
            state = submit(
                &state,
                decision.chooser(),
                GameCommand::Reply {
                    decision: decision.id(),
                    choice: reply,
                },
            );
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
        state = pass(&state);
    }
    state
}

fn object(state: &GameState, card_id: u64) -> GameObject {
    state
        .execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.card_id() == Some(CardId(card_id)))
        .cloned()
        .unwrap_or_else(|| panic!("card {card_id} not found"))
}

fn obj(state: &GameState, card_id: u64) -> ObjectId {
    object(state, card_id).id()
}

fn card_zone(state: &GameState, card_id: u64) -> ObjectZone {
    object(state, card_id).zone()
}

fn bf_token_count(state: &GameState, controller: SeatId) -> usize {
    state
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| {
            o.zone() == ObjectZone::Battlefield
                && o.controller() == Some(controller)
                && o.is_token()
        })
        .count()
}

fn vanilla_creature(name: &str, p: &str, t: &str) -> Program {
    compile_single(name, Some("{2}"), "Creature — Bear", "", Some((p, t)))
}

fn murder_program() -> Program {
    compile_single(
        "Murder",
        Some("{1}{B}{B}"),
        "Instant",
        "Destroy target creature.",
        None,
    )
}

fn forest_program() -> Program {
    compile_single("Forest", None, "Basic Land — Forest", "{T}: Add {G}.", None)
}

fn swamp_program() -> Program {
    compile_single("Swamp", None, "Basic Land — Swamp", "{T}: Add {B}.", None)
}

fn mountain_program() -> Program {
    compile_single(
        "Mountain",
        None,
        "Basic Land — Mountain",
        "{T}: Add {R}.",
        None,
    )
}

fn stone_rain_instant() -> Program {
    compile_single(
        "Instant Land Destruction",
        Some("{1}{R}"),
        "Instant",
        "Destroy target land.",
        None,
    )
}

fn tap_lands_for_mana(mut state: GameState, player: SeatId, land_cards: &[u64]) -> GameState {
    for &card_id in land_cards {
        let land_id = obj(&state, card_id);
        let mana_ab = state
            .execution()
            .evaluated_characteristics()
            .expect("eval")
            .get(land_id)
            .expect("land")
            .printed_text
            .mana[0]
            .id;
        state = submit(
            &state,
            player,
            GameCommand::ActivateMana {
                source: land_id,
                ability: ManaAbilityRef::Printed(mana_ab),
            },
        );
    }
    state
}

fn advance_to_declare_attackers_and_attack(
    mut state: GameState,
    attackers: Vec<ObjectId>,
) -> GameState {
    for _ in 0..32 {
        if let Some(decision) = state.pending_decision() {
            match decision.frame() {
                RuleFrame::Combat(CombatDecision::Attackers(_)) => {
                    let decls = attackers
                        .iter()
                        .map(|&attacker| AttackDeclaration {
                            attacker,
                            defender: BOB,
                            defending_planeswalker: None,
                        })
                        .collect();
                    return submit(
                        &state,
                        decision.chooser(),
                        GameCommand::Reply {
                            decision: decision.id(),
                            choice: DecisionReply::DeclareAttackers(decls),
                        },
                    );
                }
                other => panic!("unexpected decision before DeclareAttackers: {other:?}"),
            }
        }
        state = pass(&state);
    }
    panic!("did not reach DeclareAttackers decision");
}

#[test]
fn bridled_bighorn_attacks_while_saddled_resolves_if_destroyed_in_response() {
    let bighorn = compile_single(
        "Bridled Bighorn",
        Some("{3}{W}"),
        "Creature — Sheep Mount",
        "Vigilance\nWhenever this creature attacks while saddled, create a 1/1 white Sheep creature token.\nSaddle 2",
        Some(("3", "4")),
    );

    // Verify IR: trigger-time-only condition (CR 702.171a / CR 603.4), NOT intervening-if!
    assert_eq!(bighorn.triggered.len(), 1);
    let trig = &bighorn.triggered[0];
    assert!(
        trig.condition.intervening_if.is_some(),
        "Bridled Bighorn attack trigger must have a trigger-time saddled condition"
    );
    assert!(
        !trig.condition.recheck_on_resolution,
        "attacks while saddled MUST NOT set recheck_on_resolution (CR 702.171a, CR 603.4)"
    );
    assert!(
        !matches!(
            trig.body.instructions.first(),
            Some(Instruction::BranchCondition { .. })
        ),
        "attacks while saddled MUST NOT prepend a resolution BranchCondition guard; got {:?}",
        trig.body.instructions
    );

    // Case A: Bridled Bighorn is saddled, attacks, and is destroyed by Murder in response.
    // The Sheep token MUST still be created on resolution!
    let swamp = swamp_program();
    let state = start_game(
        vec![
            seed(1, ALICE, bf(ALICE), bighorn.clone()),
            seed(
                2,
                ALICE,
                bf(ALICE),
                vanilla_creature("Rider Bear", "2", "2"),
            ),
            seed(3, BOB, ObjectDestination::Hand, murder_program()),
            seed(4, BOB, bf(BOB), swamp.clone()),
            seed(5, BOB, bf(BOB), swamp.clone()),
            seed(6, BOB, bf(BOB), swamp),
        ],
        &[],
    );
    let bighorn_id = obj(&state, 1);
    let rider_id = obj(&state, 2);
    let saddle_ab = state
        .execution()
        .evaluated_characteristics()
        .expect("eval characteristics")
        .get(bighorn_id)
        .expect("bighorn")
        .printed_text
        .activated[0]
        .id;

    let state = resolve_all(submit(
        &state,
        ALICE,
        GameCommand::ActivateWithCreatures {
            source: bighorn_id,
            ability: saddle_ab,
            creatures: vec![rider_id],
        },
    ));

    // Attack with saddled Bridled Bighorn.
    let state = advance_to_declare_attackers_and_attack(state, vec![bighorn_id]);
    assert_eq!(
        state.execution().window().entries().len(),
        1,
        "Saddled Bridled Bighorn attack trigger must be on the stack"
    );

    // Alice passes priority to Bob; Bob destroys Bridled Bighorn in response.
    let state = pass(&state);
    let state = tap_lands_for_mana(state, BOB, &[4, 5, 6]);
    let murder_id = obj(&state, 3);
    let state = submit(
        &state,
        BOB,
        GameCommand::CastPaid {
            spell: murder_id,
            target: TargetRef::Object(bighorn_id),
            payment: pay_mana(&[(ManaType::Black, 3)]),
        },
    );
    assert_eq!(state.execution().window().entries().len(), 2);

    // Resolve Murder first (Bridled Bighorn dies), then resolve Bridled Bighorn's attack trigger.
    let state = resolve_all(state);
    assert_eq!(
        card_zone(&state, 1),
        ObjectZone::Graveyard(ALICE),
        "Bridled Bighorn should have been destroyed by Murder"
    );
    assert_eq!(
        bf_token_count(&state, ALICE),
        1,
        "Destroying Bridled Bighorn in response MUST NOT fizzle its 'attacks while saddled' trigger (1 Sheep token expected)"
    );

    // Case B: Unsaddled Bridled Bighorn attacks -> trigger MUST NOT fire.
    let state_unsaddled = start_game(vec![seed(1, ALICE, bf(ALICE), bighorn)], &[]);
    let bighorn_b = obj(&state_unsaddled, 1);
    let state_unsaddled = advance_to_declare_attackers_and_attack(state_unsaddled, vec![bighorn_b]);
    assert_eq!(
        state_unsaddled.execution().window().entries().len(),
        0,
        "Unsaddled Bridled Bighorn must NOT trigger its 'attacks while saddled' ability"
    );
    assert_eq!(bf_token_count(&state_unsaddled, ALICE), 0);
}

#[test]
fn kirk_attacks_while_total_power_8_resolves_when_power_drops_in_response() {
    let kirk = compile_single(
        "Kirk, Enterprising Captain",
        Some("{2}{R}{W}"),
        "Legendary Creature — Human Soldier",
        "Whenever Kirk, Enterprising Captain attacks while creatures you control have total power 8 or greater, exile the top card of your library. Until the end of your next turn, you may play that card.",
        Some(("4", "4")),
    );

    // Verify IR: trigger-time-only condition (CR 603.4), NOT intervening-if!
    assert_eq!(kirk.triggered.len(), 1);
    let trig = &kirk.triggered[0];
    assert!(
        trig.condition.intervening_if.is_some(),
        "Kirk attack trigger must have a trigger-time total-power condition"
    );
    assert!(
        !trig.condition.recheck_on_resolution,
        "attacks while total power >= 8 MUST NOT set recheck_on_resolution (CR 603.4)"
    );
    assert!(
        !matches!(
            trig.body.instructions.first(),
            Some(Instruction::BranchCondition { .. })
        ),
        "attacks while total power >= 8 MUST NOT prepend a resolution BranchCondition guard; got {:?}",
        trig.body.instructions
    );

    // Case A: Alice controls Kirk (4/4) + First Officer (4/4) = total power 8.
    // Kirk attacks -> trigger stacks -> Bob destroys First Officer with Murder (total power drops to 4 < 8)
    // -> trigger MUST STILL resolve and exile card 10 from the top of Alice's library!
    let swamp = swamp_program();
    let state = start_game(
        vec![
            seed(1, ALICE, bf(ALICE), kirk.clone()),
            seed(
                2,
                ALICE,
                bf(ALICE),
                vanilla_creature("First Officer", "4", "4"),
            ),
            seed(10, ALICE, ObjectDestination::LibraryTop, forest_program()),
            seed(3, BOB, ObjectDestination::Hand, murder_program()),
            seed(4, BOB, bf(BOB), swamp.clone()),
            seed(5, BOB, bf(BOB), swamp.clone()),
            seed(6, BOB, bf(BOB), swamp),
        ],
        &[],
    );
    let kirk_id = obj(&state, 1);
    let ally_id = obj(&state, 2);

    let state = advance_to_declare_attackers_and_attack(state, vec![kirk_id]);
    assert_eq!(
        state.execution().window().entries().len(),
        1,
        "Kirk's attack trigger must stack when total power is 8"
    );

    let state = pass(&state);
    let state = tap_lands_for_mana(state, BOB, &[4, 5, 6]);
    let murder_id = obj(&state, 3);
    let state = resolve_all(submit(
        &state,
        BOB,
        GameCommand::CastPaid {
            spell: murder_id,
            target: TargetRef::Object(ally_id),
            payment: pay_mana(&[(ManaType::Black, 3)]),
        },
    ));

    assert_eq!(
        card_zone(&state, 2),
        ObjectZone::Graveyard(ALICE),
        "First Officer must be in graveyard"
    );
    assert_eq!(
        card_zone(&state, 10),
        ObjectZone::Exile,
        "Dropping total power below 8 in response MUST NOT fizzle Kirk's 'attacks while ...' trigger (top card must be exiled)"
    );

    // Case B: Alice controls only Kirk (total power 4 < 8) -> trigger MUST NOT fire.
    let state_low = start_game(
        vec![
            seed(1, ALICE, bf(ALICE), kirk),
            seed(10, ALICE, ObjectDestination::LibraryTop, forest_program()),
        ],
        &[],
    );
    let kirk_low = obj(&state_low, 1);
    let state_low = advance_to_declare_attackers_and_attack(state_low, vec![kirk_low]);
    assert_eq!(
        state_low.execution().window().entries().len(),
        0,
        "Kirk must NOT trigger when total power is below 8"
    );
    assert_eq!(card_zone(&state_low, 10), ObjectZone::Library(ALICE));
}

#[test]
fn explicit_intervening_if_attack_still_rechecks_and_combined_while_plus_if_rechecks_only_if() {
    // 1. Pure explicit intervening-if: `, if creatures you control have total power 8 or greater,`
    //    MUST still recheck on resolution (CR 603.4) and fizzle if total power drops below 8!
    let intervening_attacker = compile_single(
        "Intervening Captain",
        Some("{2}{R}{W}"),
        "Creature — Human Soldier",
        "Whenever this creature attacks, if creatures you control have total power 8 or greater, draw a card.",
        Some(("4", "4")),
    );
    assert_eq!(intervening_attacker.triggered.len(), 1);
    assert!(
        intervening_attacker.triggered[0]
            .condition
            .recheck_on_resolution,
        "Explicit intervening-if (', if ...') MUST keep recheck_on_resolution: true (CR 603.4)"
    );

    let swamp = swamp_program();
    let state = start_game(
        vec![
            seed(1, ALICE, bf(ALICE), intervening_attacker),
            seed(2, ALICE, bf(ALICE), vanilla_creature("Ally", "4", "4")),
            seed(10, ALICE, ObjectDestination::LibraryTop, forest_program()),
            seed(3, BOB, ObjectDestination::Hand, murder_program()),
            seed(4, BOB, bf(BOB), swamp.clone()),
            seed(5, BOB, bf(BOB), swamp.clone()),
            seed(6, BOB, bf(BOB), swamp.clone()),
        ],
        &[],
    );
    let atk_id = obj(&state, 1);
    let ally_id = obj(&state, 2);
    let state = advance_to_declare_attackers_and_attack(state, vec![atk_id]);
    assert_eq!(state.execution().window().entries().len(), 1);
    let state = pass(&state);
    let state = tap_lands_for_mana(state, BOB, &[4, 5, 6]);
    let murder_id = obj(&state, 3);
    let state = resolve_all(submit(
        &state,
        BOB,
        GameCommand::CastPaid {
            spell: murder_id,
            target: TargetRef::Object(ally_id),
            payment: pay_mana(&[(ManaType::Black, 3)]),
        },
    ));
    assert_eq!(
        card_zone(&state, 10),
        ObjectZone::Library(ALICE),
        "Explicit intervening-if MUST fizzle when total power drops below 8 before resolution"
    );

    // 2. Combined `while saddled, if you control a Forest`:
    //    - Destroying the Mount in response (while Forest remains) -> STILL resolves (draws card).
    //    - Destroying the Forest in response -> FIZZLES (0 cards drawn).
    let combined = compile_single(
        "Forest Steed",
        Some("{3}{G}"),
        "Creature — Horse Mount",
        "Whenever this creature attacks while saddled, if you control a Forest, draw a card.\nSaddle 2",
        Some(("3", "3")),
    );
    assert_eq!(combined.triggered.len(), 1);
    assert!(
        !combined.triggered[0].condition.recheck_on_resolution,
        "Combined while + intervening-if must not auto-recheck the trigger_time_cond portion"
    );

    // Subcase 2a: Mount destroyed in response, Forest still controlled -> MUST draw!
    let state_a = start_game(
        vec![
            seed(1, ALICE, bf(ALICE), combined.clone()),
            seed(2, ALICE, bf(ALICE), vanilla_creature("Rider", "2", "2")),
            seed(7, ALICE, bf(ALICE), forest_program()),
            seed(10, ALICE, ObjectDestination::LibraryTop, forest_program()),
            seed(3, BOB, ObjectDestination::Hand, murder_program()),
            seed(4, BOB, bf(BOB), swamp.clone()),
            seed(5, BOB, bf(BOB), swamp.clone()),
            seed(6, BOB, bf(BOB), swamp),
        ],
        &[],
    );
    let steed_a = obj(&state_a, 1);
    let rider_a = obj(&state_a, 2);
    let saddle_ab_a = state_a
        .execution()
        .evaluated_characteristics()
        .expect("eval")
        .get(steed_a)
        .expect("steed")
        .printed_text
        .activated[0]
        .id;
    let state_a = resolve_all(submit(
        &state_a,
        ALICE,
        GameCommand::ActivateWithCreatures {
            source: steed_a,
            ability: saddle_ab_a,
            creatures: vec![rider_a],
        },
    ));
    let state_a = advance_to_declare_attackers_and_attack(state_a, vec![steed_a]);
    assert_eq!(state_a.execution().window().entries().len(), 1);
    let state_a = pass(&state_a);
    let state_a = tap_lands_for_mana(state_a, BOB, &[4, 5, 6]);
    let murder_a = obj(&state_a, 3);
    let state_a = resolve_all(submit(
        &state_a,
        BOB,
        GameCommand::CastPaid {
            spell: murder_a,
            target: TargetRef::Object(steed_a),
            payment: pay_mana(&[(ManaType::Black, 3)]),
        },
    ));
    assert_eq!(
        card_zone(&state_a, 10),
        ObjectZone::Hand(ALICE),
        "Destroying the saddled Mount while Forest remains MUST still resolve the draw"
    );

    // Subcase 2b: Forest destroyed in response -> MUST fizzle!
    let mountain = mountain_program();
    let state_b = start_game(
        vec![
            seed(1, ALICE, bf(ALICE), combined),
            seed(2, ALICE, bf(ALICE), vanilla_creature("Rider", "2", "2")),
            seed(7, ALICE, bf(ALICE), forest_program()),
            seed(10, ALICE, ObjectDestination::LibraryTop, forest_program()),
            seed(3, BOB, ObjectDestination::Hand, stone_rain_instant()),
            seed(4, BOB, bf(BOB), mountain.clone()),
            seed(5, BOB, bf(BOB), mountain),
        ],
        &[],
    );
    let steed_b = obj(&state_b, 1);
    let rider_b = obj(&state_b, 2);
    let forest_b = obj(&state_b, 7);
    let saddle_ab_b = state_b
        .execution()
        .evaluated_characteristics()
        .expect("eval")
        .get(steed_b)
        .expect("steed")
        .printed_text
        .activated[0]
        .id;
    let state_b = resolve_all(submit(
        &state_b,
        ALICE,
        GameCommand::ActivateWithCreatures {
            source: steed_b,
            ability: saddle_ab_b,
            creatures: vec![rider_b],
        },
    ));
    let state_b = advance_to_declare_attackers_and_attack(state_b, vec![steed_b]);
    assert_eq!(state_b.execution().window().entries().len(), 1);
    let state_b = pass(&state_b);
    let state_b = tap_lands_for_mana(state_b, BOB, &[4, 5]);
    let ld_b = obj(&state_b, 3);
    let state_b = resolve_all(submit(
        &state_b,
        BOB,
        GameCommand::CastPaid {
            spell: ld_b,
            target: TargetRef::Object(forest_b),
            payment: pay_mana(&[(ManaType::Red, 2)]),
        },
    ));
    assert_eq!(
        card_zone(&state_b, 10),
        ObjectZone::Library(ALICE),
        "Destroying the Forest before resolution MUST fizzle the ', if you control a Forest' clause"
    );
}
