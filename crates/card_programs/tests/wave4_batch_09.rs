//! End-to-end regression tests for Wave 4 batch `43_wave4_batch_09`:
//! 1. `mill_replacement_ignored_by_zone_op_mill`:
//!    - Bruvac the Grandiloquent: static mill-doubling replacement effect doubles opponent mill
//!      caused by v2-compiled `ZoneOp(GraveyardSemantics::Mill)` spells/abilities while leaving
//!      controller's own mill unaffected (CR 614.1 / 701.13).
//!    - The Water Crystal: static mill `+ 4` replacement effect lowers to `ModifyAmount { add: 4,
//!      multiply: 1 }` and adds 4 cards to opponent mill (both from mill spells and from The Water
//!      Crystal's own activated ability), while not replacing 0-card mills (CR 614.1a).
//! 2. `missing_up_to_x_counter_choice`:
//!    - Clockwork Swarm: `{X}, {T}: Put up to X +1/+0 counters on Clockwork Swarm. This ability
//!      can't cause the total number of +1/+0 counters on Clockwork Swarm to be greater than four.`
//!      prompts the controller to choose `0..=min(X, max(0, 4 - current))` on resolution (CR 608.2d).
//!    - Clockwork Beast: `{X}, {T}: Put up to X +1/+0 counters on Clockwork Beast. This ability
//!      can't cause the total number of +1/+0 counters on Clockwork Beast to be greater than seven.`
//!      prompts the controller to choose `0..=min(X, max(0, 7 - current))` on resolution (CR 608.2d).
//! 3. `morbid_missing_creature_type_filter`:
//!    - Cackling Prowler: Morbid end-step trigger does NOT trigger when only a noncreature artifact
//!      goes from battlefield to graveyard, and DOES trigger when a creature dies (CR 700.4).
//!    - Wardens of the Cycle: Morbid end-step modal trigger does NOT trigger when only a
//!      noncreature artifact goes from battlefield to graveyard, and DOES trigger when a creature
//!      dies (CR 700.4).

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{RulesInteger, creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    activated::ActivationOrigin,
    combat::{CombatDecision, CombatRules},
    effects::{DecisionReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    mana::{CastMode, CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, GameObject, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::Program,
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    toolbox::{PromptChoiceReply, ResolvedPromptDomain},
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

fn island_program() -> Program {
    compile_single("Island", None, "Basic Land — Island", "", None)
}

fn seed(id: u64, owner: SeatId, dest: ObjectDestination, program: Program) -> SeedCard {
    SeedCard {
        card: CardId(id),
        owner,
        destination: dest,
        program,
    }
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

fn start_game_at_step(
    mut cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
    filler_per_player: usize,
    step: Step,
) -> GameState {
    let filler = island_program();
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
        "wave4-batch-09-e2e".into(),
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
    GameState::initialize_scheduled(GameId(4309), context, seed, TurnStart { number: 1, step })
        .expect("init")
        .into_state()
        .with_entropy(spellwake_engine::shuffle::EntropyTape::new(vec![1; 64]))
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
                RuleFrame::ResolutionGraveyardOrder(frame) => {
                    state = reply(
                        &state,
                        DecisionReply::OrderResolutionGraveyard(frame.domain().to_vec()),
                    );
                    continue;
                }
                _ => return state,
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

fn graveyard_count(state: &GameState, owner: SeatId) -> usize {
    state.execution().window().cards().graveyard(owner).len()
}

fn library_count(state: &GameState, owner: SeatId) -> usize {
    state.execution().window().cards().library(owner).len()
}

fn plus_one_counters(state: &GameState, obj: ObjectId) -> RulesInteger {
    state
        .execution()
        .power_toughness_counters(obj)
        .map(|c| c.plus_one)
        .unwrap_or_else(|| 0.into())
}

fn current_pt(state: &GameState, obj: ObjectId) -> (RulesInteger, RulesInteger) {
    let eval = state
        .execution()
        .power_toughness(obj)
        .expect("power_toughness")
        .expect("creature P/T");
    (eval.derived.power, eval.derived.toughness)
}

fn bruvac_program() -> Program {
    compile_single(
        "Bruvac the Grandiloquent",
        Some("{2}{U}"),
        "Legendary Creature — Human Advisor",
        "If an opponent would mill one or more cards, they mill twice that many cards instead.",
        Some(("1", "4")),
    )
}

fn water_crystal_program() -> Program {
    compile_single(
        "The Water Crystal",
        Some("{2}{U}{U}"),
        "Legendary Artifact",
        "Blue spells you cast cost {1} less to cast.\n\
         If an opponent would mill one or more cards, they mill that many cards plus four instead.\n\
         {4}{U}{U}, {T}: Each opponent mills cards equal to the number of cards in your hand.",
        None,
    )
}

fn mill_two_spell_program() -> Program {
    compile_single(
        "Tome Scour",
        Some("{U}"),
        "Sorcery",
        "Target player mills two cards.",
        None,
    )
}

fn clockwork_swarm_program() -> Program {
    compile_single(
        "Clockwork Swarm",
        Some("{4}"),
        "Artifact Creature — Insect",
        "Clockwork Swarm enters with four +1/+0 counters on it.\n\
         Clockwork Swarm can't be blocked by Walls.\n\
         Whenever Clockwork Swarm attacks or blocks, remove a +1/+0 counter from it at end of combat.\n\
         {X}, {T}: Put up to X +1/+0 counters on Clockwork Swarm. This ability can't cause the total number of +1/+0 counters on Clockwork Swarm to be greater than four. Activate only during your upkeep.",
        Some(("0", "3")),
    )
}

fn clockwork_beast_program() -> Program {
    compile_single(
        "Clockwork Beast",
        Some("{6}"),
        "Artifact Creature — Beast",
        "Clockwork Beast enters with seven +1/+0 counters on it.\n\
         Whenever Clockwork Beast attacks or blocks, remove a +1/+0 counter from it at end of combat.\n\
         {X}, {T}: Put up to X +1/+0 counters on Clockwork Beast. This ability can't cause the total number of +1/+0 counters on Clockwork Beast to be greater than seven. Activate only during your upkeep.",
        Some(("0", "4")),
    )
}

fn cackling_prowler_program() -> Program {
    compile_single(
        "Cackling Prowler",
        Some("{3}{G}"),
        "Creature — Hyena Rogue",
        "Ward {2}\n\
         Morbid — At the beginning of your end step, if a creature died this turn, put a +1/+1 counter on this creature.",
        Some(("4", "3")),
    )
}

fn wardens_of_the_cycle_program() -> Program {
    compile_single(
        "Wardens of the Cycle",
        Some("{1}{B}{G}{G}"),
        "Creature — Elf Warlock",
        "Morbid — At the beginning of your end step, if a creature died this turn, choose one —\n\
         • You gain 2 life.\n\
         • You draw a card and you lose 1 life.",
        Some(("3", "4")),
    )
}

fn sol_ring_program() -> Program {
    compile_single(
        "Sol Ring",
        Some("{1}"),
        "Artifact",
        "{T}: Add {C}{C}.",
        None,
    )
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

fn destroy_artifact_program() -> Program {
    compile_single(
        "Shatter",
        Some("{1}{R}"),
        "Instant",
        "Destroy target artifact.",
        None,
    )
}

fn destroy_creature_program() -> Program {
    compile_single(
        "Murder",
        Some("{1}{B}{B}"),
        "Instant",
        "Destroy target creature.",
        None,
    )
}

// ---------------------------------------------------------------------------
// 1. mill_replacement_ignored_by_zone_op_mill
// ---------------------------------------------------------------------------

#[test]
fn bruvac_doubles_opponent_zone_op_mill_but_not_controller_mill() {
    let state = start_game_at_step(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                bruvac_program(),
            ),
            seed(2, ALICE, ObjectDestination::Hand, mill_two_spell_program()),
            seed(3, ALICE, ObjectDestination::Hand, mill_two_spell_program()),
        ],
        &[(ALICE, ManaType::Blue, 2)],
        10,
        Step::PrecombatMain,
    );

    assert_eq!(library_count(&state, BOB), 10);
    assert_eq!(graveyard_count(&state, BOB), 0);

    // Cast "Target player mills two cards." targeting opponent Bob -> Bruvac doubles to 4.
    let spell_bob = obj_id(&state, 2);
    let state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell_bob,
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    );
    let state = resolve_stack(state);

    assert_eq!(
        graveyard_count(&state, BOB),
        4,
        "Bruvac must double opponent mill from 2 to 4 via ZoneOp(GraveyardSemantics::Mill)"
    );
    assert_eq!(library_count(&state, BOB), 6);

    // Cast "Target player mills two cards." targeting Alice (Bruvac's controller) -> still 2.
    let alice_gy_before = graveyard_count(&state, ALICE);
    let spell_alice = obj_id(&state, 3);
    let state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell_alice,
            target: Some(TargetRef::Player(ALICE)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    );
    let state = resolve_stack(state);

    // +1 for the resolved sorcery itself, +2 for the 2 milled cards = +3.
    assert_eq!(
        graveyard_count(&state, ALICE) - alice_gy_before,
        3,
        "Bruvac must NOT double controller's own mill (2 milled + 1 spell = 3)"
    );
    assert_eq!(library_count(&state, ALICE), 8);
}

#[test]
fn water_crystal_adds_four_to_opponent_mill_from_spell_and_activated_ability() {
    let crystal_prog = water_crystal_program();
    let crystal_ability = crystal_prog.activated[0].id;

    let state = start_game_at_step(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                crystal_prog,
            ),
            seed(2, ALICE, ObjectDestination::Hand, mill_two_spell_program()),
            seed(3, ALICE, ObjectDestination::Hand, island_program()),
            seed(4, ALICE, ObjectDestination::Hand, island_program()),
        ],
        &[(ALICE, ManaType::Blue, 7)],
        20,
        Step::PrecombatMain,
    );

    // 1. Cast "Target player mills two cards." targeting Bob -> 2 + 4 = 6 milled.
    let spell_id = obj_id(&state, 2);
    let state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell_id,
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    );
    let state = resolve_stack(state);
    assert_eq!(
        graveyard_count(&state, BOB),
        6,
        "The Water Crystal must add 4 cards to opponent mill from a spell (2 + 4 = 6)"
    );

    // 2. Activate The Water Crystal's {4}{U}{U}, {T} while Alice has 2 cards in hand -> 2 + 4 = 6 more milled.
    let crystal_id = obj_id(&state, 1);
    let state = submit(
        &state,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: crystal_id,
            ability: crystal_ability,
            payment: pay_mana(&[(ManaType::Blue, 6)]),
        },
    );
    let state = resolve_stack(state);
    assert_eq!(
        graveyard_count(&state, BOB),
        12,
        "The Water Crystal's activated ability with 2 cards in hand must mill 2 + 4 = 6 cards (total 12)"
    );
}

#[test]
fn water_crystal_does_not_replace_zero_card_mill_and_stacks_with_bruvac() {
    // Part A: With 0 cards in hand, activating The Water Crystal's ability tries to mill 0 cards.
    // CR 614.1a: "If an opponent would mill one or more cards" must NOT replace milling 0 cards.
    let crystal_prog = water_crystal_program();
    let crystal_ability = crystal_prog.activated[0].id;

    let state_zero = start_game_at_step(
        vec![seed(
            1,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            crystal_prog.clone(),
        )],
        &[(ALICE, ManaType::Blue, 6)],
        10,
        Step::PrecombatMain,
    );
    let crystal_id = obj_id(&state_zero, 1);
    let state_zero = submit(
        &state_zero,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: crystal_id,
            ability: crystal_ability,
            payment: pay_mana(&[(ManaType::Blue, 6)]),
        },
    );
    let state_zero = resolve_stack(state_zero);
    assert_eq!(
        graveyard_count(&state_zero, BOB),
        0,
        "Milling 0 cards must NOT be replaced by The Water Crystal's 'one or more cards' replacement"
    );

    // Part B: Bruvac + The Water Crystal both on Alice's battlefield -> (2 + 4) * 2 = 12 cards.
    let state_both = start_game_at_step(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                bruvac_program(),
            ),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                crystal_prog,
            ),
            seed(3, ALICE, ObjectDestination::Hand, mill_two_spell_program()),
        ],
        &[(ALICE, ManaType::Blue, 1)],
        15,
        Step::PrecombatMain,
    );
    let spell_id = obj_id(&state_both, 3);
    let state_both = submit(
        &state_both,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell_id,
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    );
    let state_both = resolve_stack(state_both);
    assert_eq!(
        graveyard_count(&state_both, BOB),
        12,
        "Bruvac + The Water Crystal must combine cleanly on ZoneOp mill ((2 + 4) * 2 = 12)"
    );
}

// ---------------------------------------------------------------------------
// 2. missing_up_to_x_counter_choice
// ---------------------------------------------------------------------------

#[test]
fn clockwork_swarm_prompts_up_to_x_counter_choice_and_respects_four_counter_cap() {
    let swarm_prog = clockwork_swarm_program();
    let ability_id = swarm_prog.activated[0].id;
    let ring_prog = sol_ring_program();
    let ring_mana_ab = ring_prog.mana[0].id;

    let state = start_game_at_step(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                swarm_prog,
            ),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                ring_prog,
            ),
        ],
        &[],
        5,
        Step::End,
    );
    // Advance to Alice's next upkeep (Turn 3) so Clockwork Swarm no longer has summoning sickness.
    let state = advance_to_turn_and_step(state, 3, Step::Upkeep);

    let swarm_id = obj_id(&state, 1);
    let ring_id = obj_id(&state, 2);
    assert_eq!(current_pt(&state, swarm_id), (0.into(), 3.into()));

    // Tap Sol Ring for {C}{C}.
    let state = submit(
        &state,
        ALICE,
        GameCommand::ActivateMana {
            source: ring_id,
            ability: spellwake_engine::mana::ManaAbilityRef::Printed(ring_mana_ab),
        },
    );

    // Activate {X}, {T} with X = 2 at 0 counters during upkeep.
    let state = submit(
        &state,
        ALICE,
        GameCommand::ActivateWithRestrictedMana {
            source: swarm_id,
            ability: ability_id,
            granting_effect: None,
            origin: ActivationOrigin::Untargeted,
            chosen_x: Some(RulesInteger::from(2)),
            payment: pay_mana(&[(ManaType::Colourless, 2)]),
            restricted_mana: vec![],
        },
    );
    let state = resolve_stack(state);

    // Must pause for an interactive Number choice in 0..=2 (CR 608.2d).
    let decision = state
        .pending_decision()
        .expect("Clockwork Swarm must prompt controller for 'up to X' counters on resolution");
    match decision.frame() {
        RuleFrame::PromptChoice(frame) => {
            assert_eq!(frame.chooser, ALICE);
            assert_eq!(
                frame.domain,
                ResolvedPromptDomain::Number {
                    min: RulesInteger::from(0),
                    max: RulesInteger::from(2),
                },
                "Clockwork Swarm X=2 at 0 counters must offer 0..=2"
            );
        }
        other => panic!("expected PromptChoice(Number), got {other:?}"),
    }

    // Choose 1 (strictly less than X=2).
    let state = reply(
        &state,
        DecisionReply::PromptChoice(PromptChoiceReply::Number(RulesInteger::from(1))),
    );
    let state = resolve_stack(state);

    assert_eq!(
        current_pt(&state, swarm_id),
        (1.into(), 3.into()),
        "Choosing 1 of up to 2 must add exactly 1 +1/+0 counter (P/T 1/3)"
    );
}

#[test]
fn clockwork_beast_prompts_up_to_x_counter_choice_and_clamps_max_to_seven() {
    let beast_prog = clockwork_beast_program();
    let ability_id = beast_prog.activated[0].id;
    let ring_prog = sol_ring_program();
    let ring_mana_ab = ring_prog.mana[0].id;

    let mut cards = vec![seed(
        1,
        ALICE,
        ObjectDestination::Battlefield { controller: ALICE },
        beast_prog,
    )];
    for i in 2..=6 {
        cards.push(seed(
            i,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            ring_prog.clone(),
        ));
    }
    let state = start_game_at_step(cards, &[], 5, Step::End);
    let mut state = advance_to_turn_and_step(state, 3, Step::Upkeep);

    let beast_id = obj_id(&state, 1);
    assert_eq!(current_pt(&state, beast_id), (0.into(), 4.into()));

    // Tap 5 Sol Rings for 10 colourless mana.
    for i in 2..=6 {
        let ring_id = obj_id(&state, i);
        state = submit(
            &state,
            ALICE,
            GameCommand::ActivateMana {
                source: ring_id,
                ability: spellwake_engine::mana::ManaAbilityRef::Printed(ring_mana_ab),
            },
        );
    }

    // Activate {X}, {T} with X = 10 at 0 counters -> cap is 7, so prompt must be 0..=7.
    let state = submit(
        &state,
        ALICE,
        GameCommand::ActivateWithRestrictedMana {
            source: beast_id,
            ability: ability_id,
            granting_effect: None,
            origin: ActivationOrigin::Untargeted,
            chosen_x: Some(RulesInteger::from(10)),
            payment: pay_mana(&[(ManaType::Colourless, 10)]),
            restricted_mana: vec![],
        },
    );
    let state = resolve_stack(state);

    let decision = state
        .pending_decision()
        .expect("Clockwork Beast must prompt controller for 'up to X' counters on resolution");
    match decision.frame() {
        RuleFrame::PromptChoice(frame) => {
            assert_eq!(frame.chooser, ALICE);
            assert_eq!(
                frame.domain,
                ResolvedPromptDomain::Number {
                    min: RulesInteger::from(0),
                    max: RulesInteger::from(7),
                },
                "Clockwork Beast X=10 at 0 counters must clamp upper bound to 7"
            );
        }
        other => panic!("expected PromptChoice(Number), got {other:?}"),
    }

    // Choose 0 counters (valid under "up to X").
    let state = reply(
        &state,
        DecisionReply::PromptChoice(PromptChoiceReply::Number(RulesInteger::from(0))),
    );
    let state = resolve_stack(state);

    assert_eq!(
        current_pt(&state, beast_id),
        (0.into(), 4.into()),
        "Choosing 0 of up to 7 must add 0 counters (P/T 0/4)"
    );
}

// ---------------------------------------------------------------------------
// 3. morbid_missing_creature_type_filter
// ---------------------------------------------------------------------------

#[test]
fn cackling_prowler_morbid_ignores_noncreature_artifact_and_triggers_on_creature_death() {
    // Part A: Noncreature artifact (Sol Ring) destroyed -> Morbid must NOT trigger at end step.
    let state_art = start_game_at_step(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                cackling_prowler_program(),
            ),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                sol_ring_program(),
            ),
            seed(
                3,
                ALICE,
                ObjectDestination::Hand,
                destroy_artifact_program(),
            ),
        ],
        &[(ALICE, ManaType::Red, 2)],
        5,
        Step::PrecombatMain,
    );

    let prowler_id = obj_id(&state_art, 1);
    let ring_id = obj_id(&state_art, 2);
    let shatter_id = obj_id(&state_art, 3);

    let state_art = submit(
        &state_art,
        ALICE,
        GameCommand::CastWithResources {
            spell: shatter_id,
            target: Some(TargetRef::Object(ring_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 2)]),
                ..Default::default()
            },
        },
    );
    let state_art = resolve_stack(state_art);
    assert_eq!(
        object_of_card(&state_art, 2).zone(),
        ObjectZone::Graveyard(ALICE)
    );

    let state_art = advance_to_turn_and_step(state_art, 1, Step::End);
    let state_art = resolve_stack(state_art);
    assert_eq!(
        plus_one_counters(&state_art, prowler_id),
        0.into(),
        "Cackling Prowler Morbid must NOT trigger when only a noncreature artifact died"
    );

    // Part B: A creature dies -> Morbid DOES trigger at end step and adds a +1/+1 counter.
    let state_cr = start_game_at_step(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                cackling_prowler_program(),
            ),
            seed(
                2,
                BOB,
                ObjectDestination::Battlefield { controller: BOB },
                grizzly_bears_program(),
            ),
            seed(
                3,
                ALICE,
                ObjectDestination::Hand,
                destroy_creature_program(),
            ),
        ],
        &[(ALICE, ManaType::Black, 3)],
        5,
        Step::PrecombatMain,
    );

    let prowler_id = obj_id(&state_cr, 1);
    let bear_id = obj_id(&state_cr, 2);
    let murder_id = obj_id(&state_cr, 3);

    let state_cr = submit(
        &state_cr,
        ALICE,
        GameCommand::CastWithResources {
            spell: murder_id,
            target: Some(TargetRef::Object(bear_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 3)]),
                ..Default::default()
            },
        },
    );
    let state_cr = resolve_stack(state_cr);
    let state_cr = advance_to_turn_and_step(state_cr, 1, Step::End);
    let state_cr = resolve_stack(state_cr);

    assert_eq!(
        plus_one_counters(&state_cr, prowler_id),
        1.into(),
        "Cackling Prowler Morbid must put a +1/+1 counter on itself when a creature died this turn"
    );
}

#[test]
fn wardens_of_the_cycle_morbid_ignores_noncreature_artifact_and_triggers_on_creature_death() {
    // Part A: Noncreature artifact (Sol Ring) destroyed -> Morbid must NOT trigger at end step.
    let state_art = start_game_at_step(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                wardens_of_the_cycle_program(),
            ),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                sol_ring_program(),
            ),
            seed(
                3,
                ALICE,
                ObjectDestination::Hand,
                destroy_artifact_program(),
            ),
        ],
        &[(ALICE, ManaType::Red, 2)],
        5,
        Step::PrecombatMain,
    );

    let ring_id = obj_id(&state_art, 2);
    let shatter_id = obj_id(&state_art, 3);

    let state_art = submit(
        &state_art,
        ALICE,
        GameCommand::CastWithResources {
            spell: shatter_id,
            target: Some(TargetRef::Object(ring_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 2)]),
                ..Default::default()
            },
        },
    );
    let state_art = resolve_stack(state_art);
    let state_art = advance_to_turn_and_step(state_art, 1, Step::End);
    assert!(
        state_art.pending_decision().is_none()
            && state_art.execution().window().entries().is_empty(),
        "Wardens of the Cycle Morbid must NOT trigger when only a noncreature artifact died"
    );
    assert_eq!(state_art.execution().life_total(ALICE), Some(&20.into()));

    // Part B: A creature dies -> Morbid DOES trigger at end step, offering modal choice.
    let state_cr = start_game_at_step(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                wardens_of_the_cycle_program(),
            ),
            seed(
                2,
                BOB,
                ObjectDestination::Battlefield { controller: BOB },
                grizzly_bears_program(),
            ),
            seed(
                3,
                ALICE,
                ObjectDestination::Hand,
                destroy_creature_program(),
            ),
        ],
        &[(ALICE, ManaType::Black, 3)],
        5,
        Step::PrecombatMain,
    );

    let bear_id = obj_id(&state_cr, 2);
    let murder_id = obj_id(&state_cr, 3);

    let state_cr = submit(
        &state_cr,
        ALICE,
        GameCommand::CastWithResources {
            spell: murder_id,
            target: Some(TargetRef::Object(bear_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 3)]),
                ..Default::default()
            },
        },
    );
    let state_cr = resolve_stack(state_cr);

    // Advance until Wardens of the Cycle's modal trigger prompts or enters the stack at End step.
    let mut state_cr = state_cr;
    for _ in 0..100 {
        let pos = state_cr.turn().expect("turn").position();
        if pos.step == Step::End
            && (state_cr.pending_decision().is_some()
                || !state_cr.execution().window().entries().is_empty())
        {
            break;
        }
        if let Some(decision) = state_cr.pending_decision() {
            match decision.frame() {
                RuleFrame::Combat(CombatDecision::Attackers(_)) => {
                    state_cr = reply(&state_cr, DecisionReply::DeclareAttackers(vec![]));
                }
                RuleFrame::Combat(CombatDecision::Blockers(_)) => {
                    state_cr = reply(&state_cr, DecisionReply::DeclareBlockers(vec![]));
                }
                _ => break,
            }
            continue;
        }
        state_cr = pass(&state_cr);
    }

    if let Some(decision) = state_cr.pending_decision() {
        match decision.frame() {
            RuleFrame::PromptChoice(_) => {
                // Choose mode 0: "You gain 2 life."
                state_cr = reply(
                    &state_cr,
                    DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![0])),
                );
            }
            RuleFrame::TriggerTarget(_) => {
                state_cr = reply(
                    &state_cr,
                    DecisionReply::TriggerModes(vec![CastMode {
                        mode: 0,
                        target: None,
                        targets: vec![],
                    }]),
                );
            }
            other => panic!("unexpected pending decision at End step: {other:?}"),
        }
    }
    let state_cr = resolve_stack(state_cr);
    assert_eq!(
        state_cr.execution().life_total(ALICE),
        Some(&22.into()),
        "Wardens of the Cycle Morbid mode 0 must gain 2 life when a creature died this turn"
    );
}
