//! End-to-end regression tests for Wave 4 batch `41_wave4_batch_07`:
//! 1. `impulse_until_end_of_next_turn_expires_on_turn_start`:
//!    - Molly Hayes, Runaway: Power-up cost reduction on entry turn, once-only restriction,
//!      +2 +1/+1 counters, and "Until the end of your next turn, you may play that card"
//!      persisting through Alice's next turn (Turn 3) and expiring after Turn 3.
//!    - Commune with Lava: X=2 exiles 2 cards; playing one on Turn 1 and the second on Alice's
//!      next turn (Turn 3) succeeds; an unplayed exiled card expires after Turn 3.
//! 2. `kicked_etb_trigger_kicker_count_reads_empty_trigger_entry`:
//!    - Waterspout Elemental: casting kicked triggers ETB returning all other creatures to owners'
//!      hands and skipping controller's next turn; casting unkicked does neither.
//!    - Heartstabber Mosquito: casting kicked triggers ETB destroying target creature; casting
//!      unkicked does not trigger.
//! 3. `leaves_graveyard_one_or_more_triggers_per_card`:
//!    - Hardened Academic: "Whenever one or more cards leave your graveyard" uses batch grouping
//!      and triggers once (not once per card) when 2 cards are exiled simultaneously from Alice's
//!      graveyard, and does not trigger for Bob's graveyard.
//!    - Owlin Historian: "Whenever one or more cards leave your graveyard" triggers once (+1/+1,
//!      not +3/+3) when 3 cards are exiled simultaneously from Alice's graveyard, and does not
//!      trigger for Bob's graveyard.

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    activated::ActivatedAbilityId,
    combat::{CombatDecision, CombatRules},
    effects::{DecisionReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    mana::{CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, GameObject, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{Program, TriggerEvent, TriggerGrouping},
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

fn mountain_program() -> Program {
    compile_single("Mountain", None, "Basic Land — Mountain", "", None)
}

fn grizzly_bears_program() -> Program {
    compile_single(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    )
}

fn start_game(
    mut cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
    filler_per_player: usize,
) -> GameState {
    let filler = mountain_program();
    let mut next_id = 9000u64;
    for owner in [ALICE, BOB] {
        for _ in 0..filler_per_player {
            cards.push(SeedCard {
                card: CardId(next_id),
                owner,
                destination: ObjectDestination::LibraryBottom,
                program: filler.clone(),
            });
            next_id += 1;
        }
    }
    let vocab = load_vocab();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "release".into(),
        vocab.rules_revision().into(),
        "catalogue".into(),
        "programs".into(),
        "wave4-batch-07-e2e".into(),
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
    GameState::initialize_scheduled(
        GameId(4007),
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

fn pay_mana(spends: &[(ManaType, i64)]) -> Option<ManaPayment> {
    Some(ManaPayment {
        spend: spends
            .iter()
            .map(|&(mana_type, amount)| ManaSpend {
                mana_type,
                amount: amount.into(),
            })
            .collect(),
        from_lots: std::collections::BTreeMap::new(),
    })
}

fn submit(state: &GameState, actor: SeatId, command: GameCommand) -> GameState {
    state
        .advance(GameInput {
            basis: state.basis().clone(),
            actor,
            command: command.clone(),
        })
        .unwrap_or_else(|e| panic!("command {command:?} failed for {actor:?}: {e:?}"))
        .into_state()
}

fn try_submit(
    state: &GameState,
    actor: SeatId,
    command: GameCommand,
) -> Result<GameState, spellwake_engine::game::GameError> {
    state
        .advance(GameInput {
            basis: state.basis().clone(),
            actor,
            command,
        })
        .map(|t| t.into_state())
}

fn reply(state: &GameState, choice: DecisionReply) -> GameState {
    let decision = state.pending_decision().expect("pending decision");
    submit(
        state,
        decision.chooser(),
        GameCommand::Reply {
            decision: decision.id(),
            choice,
        },
    )
}

fn priority_holder(state: &GameState) -> SeatId {
    match state.execution().window().phase() {
        WindowPhase::Priority(PriorityPhase::Ready { holder })
        | WindowPhase::Priority(PriorityPhase::RequiresChecks { candidate: holder }) => holder,
        other => panic!(
            "expected priority ready, got {other:?}, pending={:?}",
            state.pending_decision()
        ),
    }
}

fn pass(state: &GameState) -> GameState {
    let holder = priority_holder(state);
    submit(state, holder, GameCommand::Pass)
}

fn resolve_stack(mut state: GameState) -> GameState {
    for _ in 0..80 {
        if let Some(decision) = state.pending_decision() {
            match decision.frame() {
                RuleFrame::TimestampOrder(order) => {
                    let choice = DecisionReply::TimestampOrder(
                        order.members().iter().map(|m| m.member).collect(),
                    );
                    state = reply(&state, choice);
                    continue;
                }
                RuleFrame::Triggers(order) => {
                    let choice = DecisionReply::OrderTriggers(order.instances().to_vec());
                    state = reply(&state, choice);
                    continue;
                }
                RuleFrame::Checks(spellwake_engine::checks::CheckDecision::GraveyardOrder(
                    domain,
                )) => {
                    state = reply(
                        &state,
                        DecisionReply::OrderGraveyard(domain.domain().to_vec()),
                    );
                    continue;
                }
                other => panic!("unexpected decision while resolving stack: {other:?}"),
            }
        }
        if state.execution().window().entries().is_empty() {
            return state;
        }
        state = pass(&state);
    }
    panic!("stack did not empty");
}

fn advance_to_turn_and_step(
    mut state: GameState,
    target_turn: u64,
    target_step: Step,
) -> GameState {
    for _ in 0..300 {
        let pos = state.turn().expect("turn state").position();
        if pos.number == target_turn
            && pos.step == target_step
            && state.pending_decision().is_none()
        {
            return state;
        }
        if let Some(decision) = state.pending_decision() {
            match decision.frame() {
                RuleFrame::Combat(CombatDecision::Attackers(_)) => {
                    state = reply(&state, DecisionReply::DeclareAttackers(vec![]));
                }
                RuleFrame::Combat(CombatDecision::Blockers(_)) => {
                    state = reply(&state, DecisionReply::DeclareBlockers(vec![]));
                }
                RuleFrame::TimestampOrder(order) => {
                    let ids = order.members().iter().map(|m| m.member).collect();
                    state = reply(&state, DecisionReply::TimestampOrder(ids));
                }
                RuleFrame::Triggers(order) => {
                    let ids = order.instances().to_vec();
                    state = reply(&state, DecisionReply::OrderTriggers(ids));
                }
                other => panic!("unexpected decision while advancing: {other:?}"),
            }
            continue;
        }
        state = pass(&state);
    }
    let pos = state.turn().expect("turn state").position();
    panic!(
        "did not reach (turn {target_turn}, {target_step:?}); currently at (turn {}, {:?})",
        pos.number, pos.step
    );
}

fn object_of_card(state: &GameState, card: u64) -> GameObject {
    state
        .execution()
        .window()
        .cards()
        .iter()
        .find(|obj| obj.card_id() == Some(CardId(card)))
        .unwrap_or_else(|| panic!("missing CardId({card})"))
        .clone()
}

fn obj_id(state: &GameState, card: u64) -> ObjectId {
    object_of_card(state, card).id()
}

fn pt_of(
    state: &GameState,
    obj: ObjectId,
) -> (
    spellwake_contracts::RulesInteger,
    spellwake_contracts::RulesInteger,
) {
    let eval = state
        .execution()
        .power_toughness(obj)
        .expect("power_toughness")
        .expect("creature P/T");
    (eval.derived.power, eval.derived.toughness)
}

// =============================================================================
// 1. impulse_until_end_of_next_turn_expires_on_turn_start
// =============================================================================

#[test]
fn molly_hayes_runaway_impulse_exile_persists_through_controllers_next_turn() {
    let molly = compile_single(
        "Molly Hayes, Runaway",
        Some("{2}{R}"),
        "Legendary Creature — Mutant Hero",
        "Power-up — {5}{R}: Put two +1/+1 counters on Molly Hayes. Exile the top card of your library. Until the end of your next turn, you may play that card. (Activate each power-up ability only once. Reduce the cost by her mana cost if she entered this turn.)",
        Some(("3", "3")),
    );
    let power_up_id: ActivatedAbilityId = molly
        .activated
        .first()
        .expect("Molly Hayes must have a power-up activated ability")
        .id;

    // Seed Molly Hayes in Alice's hand and an identifiable Mountain on top of Alice's library.
    let mut state = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: molly,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: mountain_program(),
            },
        ],
        &[(ALICE, ManaType::Red, 6)],
        6,
    );

    // Turn 1: Alice casts Molly Hayes for {2}{R}.
    let molly_hand = obj_id(&state, 1);
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: molly_hand,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 3)]),
                ..CastingPayment::default()
            },
        },
    );
    state = resolve_stack(state);
    let molly_bf = obj_id(&state, 1);
    assert_eq!(object_of_card(&state, 1).zone(), ObjectZone::Battlefield);

    // Turn 1: Activate Power-up for reduced cost {3} (since she entered this turn).
    state = submit(
        &state,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: molly_bf,
            ability: power_up_id,
            payment: pay_mana(&[(ManaType::Red, 3)]),
        },
    );
    state = resolve_stack(state);

    // Verify +2 +1/+1 counters and CardId(2) exiled.
    assert_eq!(
        pt_of(&state, molly_bf),
        (5.into(), 5.into()),
        "Molly Hayes should be 5/5"
    );
    let exiled_mtn = obj_id(&state, 2);
    assert_eq!(object_of_card(&state, 2).zone(), ObjectZone::Exile);
    assert!(
        state.execution().may_play_from_exile(exiled_mtn, ALICE),
        "Turn 1: exiled card should be playable"
    );

    // Once-only restriction: second activation must fail.
    let second_try = try_submit(
        &state,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: molly_bf,
            ability: power_up_id,
            payment: pay_mana(&[(ManaType::Red, 3)]),
        },
    );
    assert!(
        second_try.is_err(),
        "Power-up must not be activatable a second time"
    );

    // Advance through Bob's turn (Turn 2) to Alice's next turn (Turn 3, PrecombatMain).
    state = advance_to_turn_and_step(state, 3, Step::PrecombatMain);
    assert_eq!(state.execution().window().active_player(), ALICE);

    let exiled_mtn_t3 = obj_id(&state, 2);
    assert!(
        state.execution().may_play_from_exile(exiled_mtn_t3, ALICE),
        "Turn 3 (Alice's next turn): exiled card must still be playable (CR 611.2a)"
    );

    // Branch A: Playing the exiled Mountain on Turn 3 succeeds.
    let played = submit(
        &state,
        ALICE,
        GameCommand::PlayLand {
            land: exiled_mtn_t3,
        },
    );
    assert_eq!(
        object_of_card(&played, 2).zone(),
        ObjectZone::Battlefield,
        "Alice must be able to play the exiled Mountain on Turn 3"
    );

    // Branch B: If not played on Turn 3, permission expires after Turn 3 (Turn 4 Bob / Turn 5 Alice).
    let state_t4 = advance_to_turn_and_step(state, 4, Step::PrecombatMain);
    assert_eq!(state_t4.execution().window().active_player(), BOB);
    let exiled_mtn_t4 = obj_id(&state_t4, 2);
    assert!(
        !state_t4
            .execution()
            .may_play_from_exile(exiled_mtn_t4, ALICE),
        "Turn 4: permission must have expired at end of Alice's Turn 3"
    );
    let state_t5 = advance_to_turn_and_step(state_t4, 5, Step::PrecombatMain);
    let exiled_mtn_t5 = obj_id(&state_t5, 2);
    assert!(
        try_submit(
            &state_t5,
            ALICE,
            GameCommand::PlayLand {
                land: exiled_mtn_t5
            }
        )
        .is_err(),
        "Turn 5: playing expired exiled land must fail"
    );
}

#[test]
fn commune_with_lava_impulse_exile_persists_through_controllers_next_turn() {
    let commune = compile_single(
        "Commune with Lava",
        Some("{X}{R}{R}"),
        "Instant",
        "Exile the top X cards of your library. Until the end of your next turn, you may play those cards.",
        None,
    );

    // Seed Commune with Lava in Alice's hand and two Mountains on top of Alice's library.
    let mut state = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: commune,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: mountain_program(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: mountain_program(),
            },
        ],
        &[(ALICE, ManaType::Red, 4)],
        6,
    );

    // Turn 1: Cast Commune with Lava for X=2 ({2}{R}{R}).
    let commune_id = obj_id(&state, 1);
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: commune_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 4)]),
                chosen_x: Some(2.into()),
                ..CastingPayment::default()
            },
        },
    );
    state = resolve_stack(state);

    assert_eq!(object_of_card(&state, 2).zone(), ObjectZone::Exile);
    assert_eq!(object_of_card(&state, 3).zone(), ObjectZone::Exile);

    // Play the first exiled Mountain on Turn 1.
    let mtn1 = obj_id(&state, 2);
    state = submit(&state, ALICE, GameCommand::PlayLand { land: mtn1 });
    assert_eq!(object_of_card(&state, 2).zone(), ObjectZone::Battlefield);

    // Advance to Turn 3 (Alice's next turn).
    state = advance_to_turn_and_step(state, 3, Step::PrecombatMain);
    assert_eq!(state.execution().window().active_player(), ALICE);

    let mtn2_t3 = obj_id(&state, 3);
    assert!(
        state.execution().may_play_from_exile(mtn2_t3, ALICE),
        "Turn 3: second exiled card from Commune with Lava must still be playable"
    );
    let played = submit(&state, ALICE, GameCommand::PlayLand { land: mtn2_t3 });
    assert_eq!(
        object_of_card(&played, 3).zone(),
        ObjectZone::Battlefield,
        "Alice must be able to play the second exiled Mountain on Turn 3"
    );

    // If not played on Turn 3, expires after Turn 3.
    let state_t4 = advance_to_turn_and_step(state, 4, Step::PrecombatMain);
    let mtn2_t4 = obj_id(&state_t4, 3);
    assert!(
        !state_t4.execution().may_play_from_exile(mtn2_t4, ALICE),
        "Turn 4: Commune with Lava permission must have expired after Turn 3"
    );
}

// =============================================================================
// 2. kicked_etb_trigger_kicker_count_reads_empty_trigger_entry
// =============================================================================

#[test]
fn waterspout_elemental_kicked_etb_bounces_other_creatures_and_skips_next_turn() {
    let waterspout = compile_single(
        "Waterspout Elemental",
        Some("{3}{U}{U}"),
        "Creature — Elemental",
        "Kicker {U}\nFlying\nWhen Waterspout Elemental enters, if it was kicked, return all other creatures to their owners' hands and you skip your next turn.",
        Some(("3", "4")),
    );

    // Part A: Kicked cast bounces all other creatures and skips Alice's next turn.
    let mut state = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: waterspout.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: grizzly_bears_program(),
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: grizzly_bears_program(),
            },
        ],
        &[(ALICE, ManaType::Blue, 6)],
        6,
    );

    let ws_hand = obj_id(&state, 1);
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: ws_hand,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 6)]),
                additional: [(0, 1.into())].into_iter().collect(),
                ..CastingPayment::default()
            },
        },
    );
    // Resolve creature spell -> enters -> kicked ETB triggers -> resolve ETB.
    state = resolve_stack(state);

    assert_eq!(
        object_of_card(&state, 1).zone(),
        ObjectZone::Battlefield,
        "Waterspout Elemental stays on battlefield"
    );
    assert_eq!(
        object_of_card(&state, 2).zone(),
        ObjectZone::Hand(ALICE),
        "Alice's Grizzly Bears must be returned to Alice's hand"
    );
    assert_eq!(
        object_of_card(&state, 3).zone(),
        ObjectZone::Hand(BOB),
        "Bob's Grizzly Bears must be returned to Bob's hand"
    );

    // Verify Alice skips her next turn: Turn 2 is Bob, Turn 3 must also be Bob (Alice's Turn skipped).
    state = advance_to_turn_and_step(state, 2, Step::PrecombatMain);
    assert_eq!(state.execution().window().active_player(), BOB);
    state = advance_to_turn_and_step(state, 3, Step::PrecombatMain);
    assert_eq!(
        state.execution().window().active_player(),
        BOB,
        "Alice's next turn must be skipped after kicked Waterspout Elemental ETB"
    );

    // Part B: Unkicked cast does NOT bounce other creatures and does NOT skip Alice's next turn.
    let mut unkicked = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: waterspout,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: grizzly_bears_program(),
            },
        ],
        &[(ALICE, ManaType::Blue, 5)],
        6,
    );
    let ws_unkicked = obj_id(&unkicked, 1);
    unkicked = submit(
        &unkicked,
        ALICE,
        GameCommand::CastWithResources {
            spell: ws_unkicked,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 5)]),
                ..CastingPayment::default()
            },
        },
    );
    unkicked = resolve_stack(unkicked);
    assert_eq!(
        object_of_card(&unkicked, 2).zone(),
        ObjectZone::Battlefield,
        "Unkicked Waterspout Elemental must not bounce other creatures"
    );
    unkicked = advance_to_turn_and_step(unkicked, 3, Step::PrecombatMain);
    assert_eq!(
        unkicked.execution().window().active_player(),
        ALICE,
        "Unkicked Waterspout Elemental must not skip Alice's next turn"
    );
}

#[test]
fn heartstabber_mosquito_kicked_etb_destroys_target_creature() {
    let mosquito = compile_single(
        "Heartstabber Mosquito",
        Some("{3}{B}"),
        "Creature — Insect",
        "Kicker {2}{B}\nFlying\nWhen Heartstabber Mosquito enters, if it was kicked, destroy target creature.",
        Some(("2", "2")),
    );

    // Part A: Kicked cast triggers ETB and destroys Bob's Grizzly Bears.
    let mut state = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: mosquito.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: grizzly_bears_program(),
            },
        ],
        &[(ALICE, ManaType::Black, 7)],
        6,
    );

    let mosq_hand = obj_id(&state, 1);
    let bears_bf = obj_id(&state, 2);
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: mosq_hand,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 7)]),
                additional: [(0, 1.into())].into_iter().collect(),
                ..CastingPayment::default()
            },
        },
    );
    // Pass both players to resolve Heartstabber Mosquito; kicked ETB prompts for target.
    for _ in 0..10 {
        if state.pending_decision().is_some() {
            break;
        }
        state = pass(&state);
    }

    assert!(
        matches!(
            state.pending_decision().map(|d| d.frame()),
            Some(RuleFrame::TriggerTarget(_))
        ),
        "kicked Heartstabber Mosquito ETB must prompt for target creature, got {:?}",
        state.pending_decision()
    );
    state = reply(
        &state,
        DecisionReply::TriggerTarget(TargetRef::Object(bears_bf)),
    );
    state = resolve_stack(state);

    assert_eq!(
        object_of_card(&state, 1).zone(),
        ObjectZone::Battlefield,
        "Heartstabber Mosquito remains on battlefield"
    );
    assert_eq!(
        object_of_card(&state, 2).zone(),
        ObjectZone::Graveyard(BOB),
        "Kicked Heartstabber Mosquito ETB must destroy target creature"
    );

    // Part B: Unkicked cast does not trigger or destroy Grizzly Bears.
    let mut unkicked = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: mosquito,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: grizzly_bears_program(),
            },
        ],
        &[(ALICE, ManaType::Black, 4)],
        6,
    );
    let mosq_unkicked = obj_id(&unkicked, 1);
    unkicked = submit(
        &unkicked,
        ALICE,
        GameCommand::CastWithResources {
            spell: mosq_unkicked,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 4)]),
                ..CastingPayment::default()
            },
        },
    );
    unkicked = resolve_stack(unkicked);
    assert_eq!(
        object_of_card(&unkicked, 2).zone(),
        ObjectZone::Battlefield,
        "Unkicked Heartstabber Mosquito must leave Grizzly Bears alive"
    );
}

// =============================================================================
// 3. leaves_graveyard_one_or_more_triggers_per_card
// =============================================================================

#[test]
fn hardened_academic_leaves_graveyard_one_or_more_triggers_once_per_batch() {
    let academic = compile_single(
        "Hardened Academic",
        Some("{R}{W}"),
        "Creature — Bird Cleric",
        "Flying, haste\nDiscard a card: This creature gains lifelink until end of turn.\nWhenever one or more cards leave your graveyard, put a +1/+1 counter on target creature you control.",
        Some(("2", "1")),
    );
    let lg_trig = academic
        .triggered
        .iter()
        .find(|t| matches!(&*t.condition.event, TriggerEvent::LeavesGraveyard { .. }))
        .expect("Hardened Academic must have a LeavesGraveyard trigger");
    assert_eq!(
        lg_trig.grouping,
        TriggerGrouping::OneOrMoreByPlayer,
        "Hardened Academic LeavesGraveyard trigger must use OneOrMoreByPlayer"
    );

    let exile_gy = compile_single(
        "Graveyard Purge Test",
        Some("{W}"),
        "Instant",
        "Exile all cards from target player's graveyard.",
        None,
    );

    let mut state = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: academic,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: mountain_program(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: mountain_program(),
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: mountain_program(),
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: exile_gy.clone(),
            },
            SeedCard {
                card: CardId(6),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: exile_gy,
            },
        ],
        &[(ALICE, ManaType::White, 2)],
        6,
    );

    // First, exile Bob's graveyard: must NOT trigger Hardened Academic.
    let purge_bob = obj_id(&state, 6);
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: purge_bob,
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..CastingPayment::default()
            },
        },
    );
    state = resolve_stack(state);
    assert_eq!(object_of_card(&state, 4).zone(), ObjectZone::Exile);
    let academic_bf = obj_id(&state, 1);
    assert_eq!(
        pt_of(&state, academic_bf),
        (2.into(), 1.into()),
        "Exiling Bob's graveyard must not trigger Hardened Academic"
    );

    // Now exile BOTH cards from Alice's graveyard simultaneously.
    let purge_alice = obj_id(&state, 5);
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: purge_alice,
            target: Some(TargetRef::Player(ALICE)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..CastingPayment::default()
            },
        },
    );
    // Resolve the exile spell.
    for _ in 0..10 {
        if state.pending_decision().is_some() {
            break;
        }
        state = pass(&state);
    }

    // Must prompt for targets for a SINGLE trigger (not RuleFrame::Triggers order of 2 triggers!).
    assert!(
        matches!(
            state.pending_decision().map(|d| d.frame()),
            Some(RuleFrame::TriggerTarget(_))
        ),
        "Expected a single TriggerTarget decision (not TriggerOrder of 2 triggers), got {:?}",
        state.pending_decision()
    );
    state = reply(
        &state,
        DecisionReply::TriggerTarget(TargetRef::Object(academic_bf)),
    );
    assert_eq!(
        state.execution().window().entries().len(),
        1,
        "Exactly 1 trigger should be on the stack"
    );
    state = resolve_stack(state);

    assert_eq!(object_of_card(&state, 2).zone(), ObjectZone::Exile);
    assert_eq!(object_of_card(&state, 3).zone(), ObjectZone::Exile);
    assert_eq!(
        pt_of(&state, academic_bf),
        (3.into(), 2.into()),
        "Hardened Academic must get exactly one +1/+1 counter (3/2, not 4/3)"
    );
}

#[test]
fn owlin_historian_leaves_graveyard_one_or_more_triggers_once_per_batch() {
    let historian = compile_single(
        "Owlin Historian",
        Some("{2}{W}"),
        "Creature — Bird Cleric",
        "Flying\nWhen this creature enters, surveil 1.\nWhenever one or more cards leave your graveyard, this creature gets +1/+1 until end of turn.",
        Some(("2", "3")),
    );
    let lg_trig = historian
        .triggered
        .iter()
        .find(|t| matches!(&*t.condition.event, TriggerEvent::LeavesGraveyard { .. }))
        .expect("Owlin Historian must have a LeavesGraveyard trigger");
    assert_eq!(
        lg_trig.grouping,
        TriggerGrouping::OneOrMoreByPlayer,
        "Owlin Historian LeavesGraveyard trigger must use OneOrMoreByPlayer"
    );

    let exile_gy = compile_single(
        "Graveyard Purge Test",
        Some("{W}"),
        "Instant",
        "Exile all cards from target player's graveyard.",
        None,
    );

    let mut state = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: historian,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: mountain_program(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: mountain_program(),
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: mountain_program(),
            },
            SeedCard {
                card: CardId(5),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: mountain_program(),
            },
            SeedCard {
                card: CardId(6),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: exile_gy.clone(),
            },
            SeedCard {
                card: CardId(7),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: exile_gy,
            },
        ],
        &[(ALICE, ManaType::White, 2)],
        6,
    );

    let hist_bf = obj_id(&state, 1);

    // Exiling Bob's graveyard must not trigger Owlin Historian.
    let purge_bob = obj_id(&state, 7);
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: purge_bob,
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..CastingPayment::default()
            },
        },
    );
    state = resolve_stack(state);
    assert_eq!(
        pt_of(&state, hist_bf),
        (2.into(), 3.into()),
        "Exiling Bob's graveyard must not trigger Owlin Historian"
    );

    // Exiling 3 cards from Alice's graveyard simultaneously must queue ONLY 1 trigger (+1/+1 -> 3/4).
    let purge_alice = obj_id(&state, 6);
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: purge_alice,
            target: Some(TargetRef::Player(ALICE)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..CastingPayment::default()
            },
        },
    );
    // Resolve the exile spell; exactly 1 trigger should be placed on the stack with no TriggerOrder prompt.
    state = pass(&state);
    state = pass(&state);
    assert!(
        state.pending_decision().is_none(),
        "Single Owlin Historian trigger must not produce a TriggerOrder decision; got {:?}",
        state.pending_decision()
    );
    assert_eq!(
        state.execution().window().entries().len(),
        1,
        "Exiling 3 cards simultaneously must put exactly 1 Owlin Historian trigger on the stack"
    );
    state = resolve_stack(state);

    assert_eq!(object_of_card(&state, 2).zone(), ObjectZone::Exile);
    assert_eq!(object_of_card(&state, 3).zone(), ObjectZone::Exile);
    assert_eq!(object_of_card(&state, 4).zone(), ObjectZone::Exile);
    assert_eq!(
        pt_of(&state, hist_bf),
        (3.into(), 4.into()),
        "Owlin Historian must be 3/4 (+1/+1), not 5/6 (+3/+3)"
    );
}
