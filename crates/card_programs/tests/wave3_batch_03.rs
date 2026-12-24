//! End-to-end regression tests for Wave 3 Stage 3 CR bug batch `22_wave3_batch_03`.
//!
//! Compiles real Oracle texts through `spellwake-oracle-compiler` ->
//! `spellwake-card-programs` (`compile_custom_card`) -> live `GameState` execution,
//! verifying all 3 bug tags:
//! 1. `token_explicit_name_dropped` (Semester Foreseer // Peer Review,
//!    Ingris Stingerquill, Temporal Anomaly)
//! 2. `until_end_of_next_turn_expires_at_turn_start` (Captive Weird // Compleated Conjurer,
//!    Moonstone, Harsh Mistress, Crimson Operative)
//! 3. `any_of_etb_trigger_resume_stack_overflow` (Quantum Entanglement, Goblin Marshal)

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardCompiled, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    combat::{CombatDecision, CombatRules},
    effects::{DecisionReply, OptionalEffectChoice, Program, ResolutionPaymentReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    land::LandType,
    mana::{CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::TriggerEvent,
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

fn compile_faces(layout: &str, faces: Vec<CustomCardFaceRules>) -> CustomCardCompiled {
    let input = CustomCardCompileInput {
        layout: layout.to_owned(),
        rarity: "rare".to_owned(),
        faces,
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

fn compile_single(
    name: &str,
    mana_cost: Option<&str>,
    type_line: &str,
    oracle_text: &str,
    pt: Option<(&str, &str)>,
) -> CustomCardCompiled {
    compile_faces(
        "normal",
        vec![CustomCardFaceRules {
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
    )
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

fn start_game_at(
    cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
    turn_start: TurnStart,
) -> GameState {
    let vocab = load_vocab();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "release".into(),
        vocab.rules_revision().into(),
        "catalogue".into(),
        "programs".into(),
        "wave3-batch-03-e2e".into(),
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
    GameState::initialize_scheduled(GameId(9203), context, seed, turn_start)
        .expect("init")
        .into_state()
        .with_entropy(spellwake_engine::shuffle::EntropyTape::new(vec![1; 64]))
}

fn start_game(cards: Vec<SeedCard>, mana: &[(SeatId, ManaType, i64)]) -> GameState {
    start_game_at(
        cards,
        mana,
        TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
    )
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

fn pass_both(mut state: GameState) -> GameState {
    state = pass(&state);
    if state.pending_decision().is_none()
        && matches!(
            state.execution().window().phase(),
            WindowPhase::Priority(PriorityPhase::Ready { .. })
        )
    {
        state = pass(&state);
    }
    state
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

fn object_of(state: &GameState, card: u64) -> ObjectId {
    state
        .execution()
        .window()
        .cards()
        .current_identity(CardId(card))
        .unwrap_or_else(|| panic!("missing card {card}"))
}

fn pay(spends: &[(ManaType, i64)]) -> Option<ManaPayment> {
    Some(ManaPayment {
        spend: spends
            .iter()
            .map(|&(mana_type, amount)| ManaSpend {
                mana_type,
                amount: amount.into(),
            })
            .collect(),
        ..ManaPayment::default()
    })
}

fn battlefield_tokens(state: &GameState) -> Vec<ObjectId> {
    state
        .execution()
        .evaluated_characteristics()
        .expect("evaluated characteristics")
        .objects
        .iter()
        .filter(|(_, c)| c.zone == ObjectZone::Battlefield && c.is_token)
        .map(|(&id, _)| id)
        .collect()
}

fn plain_land() -> Program {
    Program::land(std::collections::BTreeSet::new(), Vec::new())
}

// =========================================================================
// Tag 1: token_explicit_name_dropped (CR 111.4)
// =========================================================================

#[test]
fn peer_review_spell_creates_token_explicitly_named_cadet() {
    let program = compile_program(
        "Peer Review",
        Some("{2}{W}"),
        "Sorcery",
        "Create a 2/2 colorless Wizard Soldier creature token named Cadet.",
        None,
    );
    let mut state = start_game(
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program,
        }],
        &[(ALICE, ManaType::White, 3)],
    );
    let spell = object_of(&state, 1);
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell,
            target: None,
            payment: CastingPayment {
                mana: pay(&[(ManaType::White, 3)]),
                ..CastingPayment::default()
            },
        },
    );
    state = pass_both(state);
    let tokens = battlefield_tokens(&state);
    assert_eq!(tokens.len(), 1, "expected 1 Cadet token on battlefield");
    let eval = state
        .execution()
        .evaluated_characteristics()
        .expect("evaluated characteristics");
    let token = eval.get(tokens[0]).expect("token characteristics");
    assert!(
        token.defined.names.iter().any(|n| n.as_str() == "Cadet"),
        "token must be explicitly named 'Cadet' per CR 111.4, got {:?}",
        token.defined.names
    );
    assert_eq!(token.defined.names.len(), 1);
}

#[test]
fn ingris_stingerquill_activated_ability_creates_token_explicitly_named_cadet() {
    let program = compile_program(
        "Ingris Stingerquill",
        Some("{2}{U}"),
        "Legendary Creature — Bird Wizard",
        "{4}: Create a 2/2 colorless Wizard Soldier creature token named Cadet.",
        Some(("2", "3")),
    );
    let ability_id = program.activated[0].id;
    let mut state = start_game(
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program,
        }],
        &[(ALICE, ManaType::Colourless, 4)],
    );
    let ingris = object_of(&state, 1);
    state = submit(
        &state,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: ingris,
            ability: ability_id,
            payment: pay(&[(ManaType::Colourless, 4)]),
        },
    );
    state = pass_both(state);
    let tokens = battlefield_tokens(&state);
    assert_eq!(tokens.len(), 1, "expected 1 Cadet token on battlefield");
    let eval = state
        .execution()
        .evaluated_characteristics()
        .expect("evaluated characteristics");
    let token = eval.get(tokens[0]).expect("token characteristics");
    assert!(
        token.defined.names.iter().any(|n| n.as_str() == "Cadet"),
        "activated ability token must be named 'Cadet' per CR 111.4, got {:?}",
        token.defined.names
    );
    assert_eq!(token.defined.names.len(), 1);
}

#[test]
fn temporal_anomaly_creates_tapped_planet_land_token_named_new_planet() {
    let program = compile_program(
        "Temporal Anomaly",
        Some("{3}"),
        "Artifact",
        "{T}: Add {C}.\nWhen this artifact enters, mill four cards. You may return a permanent card from your graveyard to your hand. If you don't, create a tapped colorless Planet land token named New Planet with \"{T}: Add one mana of any color.\"",
        None,
    );
    let mut cards = vec![SeedCard {
        card: CardId(1),
        owner: ALICE,
        destination: ObjectDestination::Hand,
        program,
    }];
    // Seed 6 lands in library so milling 4 doesn't deck Alice and provides graveyard cards.
    for id in 2..=7 {
        cards.push(SeedCard {
            card: CardId(id),
            owner: ALICE,
            destination: ObjectDestination::LibraryTop,
            program: plain_land(),
        });
    }
    let mut state = start_game(cards, &[(ALICE, ManaType::Colourless, 3)]);
    let anomaly = object_of(&state, 1);
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: anomaly,
            target: None,
            payment: CastingPayment {
                mana: pay(&[(ManaType::Colourless, 3)]),
                ..CastingPayment::default()
            },
        },
    );
    // Resolve artifact spell -> enters -> ETB trigger goes on stack
    state = pass_both(state);
    // Resolve ETB trigger -> mills 4, prompts optional permanent-to-hand
    state = pass_both(state);
    // Decline returning a permanent card from graveyard so the New Planet token is created.
    while let Some(pending) = state.pending_decision() {
        let id = pending.id();
        let chooser = pending.chooser();
        let reply = match pending.frame() {
            RuleFrame::OptionalEffect(_) => {
                DecisionReply::OptionalEffect(OptionalEffectChoice::Decline)
            }
            RuleFrame::ResolutionSelect(_) => DecisionReply::SelectResolution(Vec::new()),
            RuleFrame::ResolutionGraveyardOrder(frame) => {
                DecisionReply::OrderResolutionGraveyard(frame.domain().to_vec())
            }
            other => panic!("unexpected decision resolving Temporal Anomaly ETB: {other:?}"),
        };
        state = submit(
            &state,
            chooser,
            GameCommand::Reply {
                decision: id,
                choice: reply,
            },
        );
    }
    let tokens = battlefield_tokens(&state);
    assert_eq!(
        tokens.len(),
        1,
        "expected 1 New Planet token on battlefield"
    );
    let eval = state
        .execution()
        .evaluated_characteristics()
        .expect("evaluated characteristics");
    let token = eval.get(tokens[0]).expect("token characteristics");
    assert!(
        token
            .defined
            .names
            .iter()
            .any(|n| n.as_str() == "New Planet"),
        "token must be explicitly named 'New Planet' per CR 111.4, got {:?}",
        token.defined.names
    );
    assert_eq!(token.defined.names.len(), 1);
    assert!(
        token.defined.land_subtypes.contains(&LandType::Planet),
        "token must have Planet land subtype"
    );
    assert!(
        state
            .execution()
            .window()
            .cards()
            .get(tokens[0])
            .expect("token object")
            .tapped()
            == Some(true),
        "New Planet token must enter tapped"
    );
}

// =========================================================================
// Tag 2: until_end_of_next_turn_expires_at_turn_start (CR 514.2)
// =========================================================================

#[test]
fn captive_weird_compleated_conjurer_transform_impulse_persists_through_turn_3() {
    let compiled = compile_faces(
        "transform",
        vec![
            CustomCardFaceRules {
                name: "Captive Weird".to_owned(),
                mana_cost: Some("{U}".to_owned()),
                type_line: "Creature — Weird".to_owned(),
                oracle_text: "Defender\n{3}{R/P}: Transform Captive Weird. Activate only as a sorcery."
                    .to_owned(),
                power: Some("1".to_owned()),
                toughness: Some("3".to_owned()),
                loyalty: None,
                defense: None,
                color_indicator: None,
            },
            CustomCardFaceRules {
                name: "Compleated Conjurer".to_owned(),
                mana_cost: None,
                type_line: "Creature — Phyrexian Weird".to_owned(),
                oracle_text: "When this creature transforms into Compleated Conjurer, exile the top card of your library. Until the end of your next turn, you may play that card."
                    .to_owned(),
                power: Some("3".to_owned()),
                toughness: Some("3".to_owned()),
                loyalty: None,
                defense: None,
                color_indicator: Some(vec!["U".to_owned(), "R".to_owned()]),
            },
        ],
    );
    let program = *compiled.program.unwrap_or_else(|| {
        panic!(
            "Captive Weird // Compleated Conjurer must compile; report={:?}",
            compiled.report
        )
    });
    let transform_ability = program.activated[0].id;
    // Seed plenty of library cards so nobody decks over 4 turns.
    let mut cards = vec![SeedCard {
        card: CardId(1),
        owner: ALICE,
        destination: ObjectDestination::Battlefield { controller: ALICE },
        program,
    }];
    // CardId(2) will be top of Alice's library (exiled by Compleated Conjurer).
    for id in (2..=12).rev() {
        cards.push(SeedCard {
            card: CardId(id),
            owner: ALICE,
            destination: ObjectDestination::LibraryTop,
            program: plain_land(),
        });
    }
    for id in 20..=30 {
        cards.push(SeedCard {
            card: CardId(id),
            owner: BOB,
            destination: ObjectDestination::LibraryTop,
            program: plain_land(),
        });
    }
    let mut state = start_game(
        cards,
        &[(ALICE, ManaType::Colourless, 3), (ALICE, ManaType::Red, 1)],
    );
    let weird = object_of(&state, 1);
    state = submit(
        &state,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: weird,
            ability: transform_ability,
            payment: pay(&[(ManaType::Colourless, 3), (ManaType::Red, 1)]),
        },
    );
    // Resolve transform activation -> transforms -> back-face trigger goes on stack
    state = pass_both(state);
    // Resolve Compleated Conjurer trigger -> exiles CardId(2)
    state = pass_both(state);

    let exiled = object_of(&state, 2);
    assert_eq!(
        state
            .execution()
            .window()
            .cards()
            .get(exiled)
            .expect("exiled card")
            .zone(),
        ObjectZone::Exile
    );
    assert!(
        state.execution().may_play_from_exile(exiled, ALICE),
        "Turn 1 (Alice): exiled card must be playable"
    );

    // Turn 2 (Bob)
    state = advance_until(state, 2, Step::PrecombatMain);
    assert!(
        state.execution().may_play_from_exile(exiled, ALICE),
        "Turn 2 (Bob): exiled card permission must persist"
    );

    // Turn 3 (Alice's next turn) — MUST still be playable!
    state = advance_until(state, 3, Step::PrecombatMain);
    assert!(
        state.execution().may_play_from_exile(exiled, ALICE),
        "Turn 3 (Alice's next turn): exiled card must remain playable until end of turn"
    );

    // Turn 3 End Step — still playable!
    state = advance_until(state, 3, Step::End);
    assert!(
        state.execution().may_play_from_exile(exiled, ALICE),
        "Turn 3 End Step: exiled card must remain playable"
    );

    // Turn 4 (Bob) — expired after Turn 3 cleanup!
    state = advance_until(state, 4, Step::PrecombatMain);
    assert!(
        !state.execution().may_play_from_exile(exiled, ALICE),
        "Turn 4 (Bob): exiled card permission must expire after Turn 3 ends"
    );
}

#[test]
fn crimson_operative_exiled_land_actually_playable_on_turn_3() {
    let program = compile_program(
        "Crimson Operative",
        Some("{1}{R}"),
        "Creature — Human Rogue",
        "Prowess\nWhen this creature enters, exile the top card of your library. Until the end of your next turn, you may play that card.",
        Some(("2", "1")),
    );
    let mut cards = vec![SeedCard {
        card: CardId(1),
        owner: ALICE,
        destination: ObjectDestination::Hand,
        program,
    }];
    for id in (2..=12).rev() {
        cards.push(SeedCard {
            card: CardId(id),
            owner: ALICE,
            destination: ObjectDestination::LibraryTop,
            program: plain_land(),
        });
    }
    for id in 20..=30 {
        cards.push(SeedCard {
            card: CardId(id),
            owner: BOB,
            destination: ObjectDestination::LibraryTop,
            program: plain_land(),
        });
    }
    let mut state = start_game(cards, &[(ALICE, ManaType::Red, 2)]);
    let spell = object_of(&state, 1);
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell,
            target: None,
            payment: CastingPayment {
                mana: pay(&[(ManaType::Red, 2)]),
                ..CastingPayment::default()
            },
        },
    );
    state = pass_both(state);
    state = pass_both(state);

    let exiled = object_of(&state, 2);
    state = advance_until(state, 3, Step::PrecombatMain);
    assert!(state.execution().may_play_from_exile(exiled, ALICE));
    // Actually play the exiled land on Alice's Turn 3.
    state = submit(&state, ALICE, GameCommand::PlayLand { land: exiled });
    let played = object_of(&state, 2);
    assert_eq!(
        state
            .execution()
            .window()
            .cards()
            .get(played)
            .expect("played land")
            .zone(),
        ObjectZone::Battlefield,
        "exiled land must actually enter the battlefield when played on Turn 3"
    );
}

#[test]
fn crimson_operative_and_moonstone_impulse_persists_through_controllers_next_turn() {
    for (name, mana_cost, type_line, oracle, pt) in [
        (
            "Crimson Operative",
            "{1}{R}",
            "Creature — Human Rogue",
            "Prowess\nWhen this creature enters, exile the top card of your library. Until the end of your next turn, you may play that card.",
            Some(("2", "1")),
        ),
        (
            "Moonstone, Harsh Mistress",
            "{2}{R}",
            "Legendary Creature — Human Warlock",
            "When Moonstone, Harsh Mistress enters, exile the top card of your library. Until the end of your next turn, you may play that card.",
            Some(("3", "2")),
        ),
    ] {
        let program = compile_program(name, Some(mana_cost), type_line, oracle, pt);
        let mut cards = vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program,
        }];
        for id in (2..=12).rev() {
            cards.push(SeedCard {
                card: CardId(id),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: plain_land(),
            });
        }
        for id in 20..=30 {
            cards.push(SeedCard {
                card: CardId(id),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: plain_land(),
            });
        }
        let mut state = start_game(cards, &[(ALICE, ManaType::Red, 3)]);
        let spell = object_of(&state, 1);
        let spend = if mana_cost == "{1}{R}" { 2 } else { 3 };
        state = submit(
            &state,
            ALICE,
            GameCommand::CastWithResources {
                spell,
                target: None,
                payment: CastingPayment {
                    mana: pay(&[(ManaType::Red, spend)]),
                    ..CastingPayment::default()
                },
            },
        );
        // Resolve creature spell -> ETB trigger
        state = pass_both(state);
        // Resolve ETB trigger -> exiles CardId(2)
        state = pass_both(state);

        let exiled = object_of(&state, 2);
        assert!(
            state.execution().may_play_from_exile(exiled, ALICE),
            "{name} Turn 1: exiled card must be playable"
        );
        state = advance_until(state, 2, Step::PrecombatMain);
        assert!(
            state.execution().may_play_from_exile(exiled, ALICE),
            "{name} Turn 2: exiled card permission must persist"
        );
        state = advance_until(state, 3, Step::PrecombatMain);
        assert!(
            state.execution().may_play_from_exile(exiled, ALICE),
            "{name} Turn 3 (controller's next turn): exiled card must remain playable"
        );
        state = advance_until(state, 4, Step::PrecombatMain);
        assert!(
            !state.execution().may_play_from_exile(exiled, ALICE),
            "{name} Turn 4: exiled card permission must expire after Turn 3 ends"
        );
    }
}

// =========================================================================
// Tag 3: any_of_etb_trigger_resume_stack_overflow
// =========================================================================

#[test]
fn goblin_marshal_etb_timestamp_order_resume_does_not_overflow() {
    let program = compile_program(
        "Goblin Marshal",
        Some("{4}{R}{R}"),
        "Creature — Goblin Warrior",
        "Echo {4}{R}{R}\nWhen Goblin Marshal enters or dies, create two 1/1 red Goblin creature tokens.",
        Some(("3", "3")),
    );
    assert!(
        program
            .triggered
            .iter()
            .any(|t| matches!(&*t.condition.event, TriggerEvent::AnyOf(_))),
        "expected Goblin Marshal to lower with TriggerEvent::AnyOf, got {:?}",
        program.triggered
    );
    // Run on a bounded 16MB stack to catch any recursive stack blowup on AnyOf ETB resume.
    std::thread::Builder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(move || {
            let mut state = start_game_at(
                vec![SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program,
                }],
                &[(ALICE, ManaType::Red, 6)],
                TurnStart {
                    number: 2,
                    step: Step::PrecombatMain,
                },
            );
            let marshal_obj = object_of(&state, 1);
            state = submit(
                &state,
                ALICE,
                GameCommand::CastWithResources {
                    spell: marshal_obj,
                    target: None,
                    payment: CastingPayment {
                        mana: pay(&[(ManaType::Red, 6)]),
                        ..CastingPayment::default()
                    },
                },
            );
            // Resolve Goblin Marshal spell -> enters battlefield -> ETB trigger goes on stack
            state = pass_both(state);
            // Resolve ETB trigger -> prompts TimestampOrder for two 1/1 Goblin tokens
            state = pass_both(state);
            let pending = state
                .pending_decision()
                .expect("expected TimestampOrder prompt for 2 Goblin tokens");
            let decision_id = pending.id();
            let chooser = pending.chooser();
            let RuleFrame::TimestampOrder(frame) = pending.frame() else {
                panic!("expected TimestampOrder frame, got {:?}", pending.frame());
            };
            let order: Vec<_> = frame.members().iter().map(|m| m.member).collect();
            state = submit(
                &state,
                chooser,
                GameCommand::Reply {
                    decision: decision_id,
                    choice: DecisionReply::TimestampOrder(order),
                },
            );
            assert!(
                state.pending_decision().is_none(),
                "expected trigger resolution to finish cleanly"
            );
            assert_eq!(
                battlefield_tokens(&state).len(),
                2,
                "expected 2 Goblin tokens on battlefield"
            );
        })
        .expect("spawn bounded-stack thread")
        .join()
        .expect("Goblin Marshal ETB resume must not overflow stack");
}

#[test]
fn quantum_entanglement_etb_resolution_payment_resume_pay_and_decline() {
    let program = compile_program(
        "Quantum Entanglement",
        Some("{2}{W}"),
        "Enchantment",
        "When this enchantment enters and at the beginning of your end step, you may pay {1}{W}. When you do, create a 1/1 white Soldier creature token.",
        None,
    );
    assert!(
        program
            .triggered
            .iter()
            .any(|t| matches!(&*t.condition.event, TriggerEvent::AnyOf(_))),
        "expected Quantum Entanglement to lower with TriggerEvent::AnyOf, got {:?}",
        program.triggered
    );

    // Run both Pay and Decline branches on a bounded 16MB stack.
    std::thread::Builder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(move || {
            // Branch 1: Pay {1}{W}
            {
                let mut state = start_game_at(
                    vec![SeedCard {
                        card: CardId(1),
                        owner: ALICE,
                        destination: ObjectDestination::Hand,
                        program: program.clone(),
                    }],
                    &[(ALICE, ManaType::White, 5)],
                    TurnStart {
                        number: 2,
                        step: Step::PrecombatMain,
                    },
                );
                let qe_obj = object_of(&state, 1);
                state = submit(
                    &state,
                    ALICE,
                    GameCommand::CastWithResources {
                        spell: qe_obj,
                        target: None,
                        payment: CastingPayment {
                            mana: pay(&[(ManaType::White, 3)]),
                            ..CastingPayment::default()
                        },
                    },
                );
                state = pass_both(state);
                state = pass_both(state);
                let pending = state
                    .pending_decision()
                    .expect("expected ResolutionPayment prompt");
                let decision_id = pending.id();
                let chooser = pending.chooser();
                assert!(matches!(pending.frame(), RuleFrame::ResolutionPayment(_)));
                state = submit(
                    &state,
                    chooser,
                    GameCommand::Reply {
                        decision: decision_id,
                        choice: DecisionReply::ResolutionPayment(ResolutionPaymentReply::Pay(
                            pay(&[(ManaType::White, 2)]).unwrap(),
                        )),
                    },
                );
                // Resolve reflexive trigger
                state = pass_both(state);
                assert_eq!(
                    battlefield_tokens(&state).len(),
                    1,
                    "expected 1 Soldier token from reflexive trigger after paying"
                );
            }

            // Branch 2: Decline {1}{W}
            {
                let mut state = start_game_at(
                    vec![SeedCard {
                        card: CardId(1),
                        owner: ALICE,
                        destination: ObjectDestination::Hand,
                        program,
                    }],
                    &[(ALICE, ManaType::White, 3)],
                    TurnStart {
                        number: 2,
                        step: Step::PrecombatMain,
                    },
                );
                let qe_obj = object_of(&state, 1);
                state = submit(
                    &state,
                    ALICE,
                    GameCommand::CastWithResources {
                        spell: qe_obj,
                        target: None,
                        payment: CastingPayment {
                            mana: pay(&[(ManaType::White, 3)]),
                            ..CastingPayment::default()
                        },
                    },
                );
                state = pass_both(state);
                state = pass_both(state);
                let pending = state
                    .pending_decision()
                    .expect("expected ResolutionPayment prompt");
                let decision_id = pending.id();
                let chooser = pending.chooser();
                assert!(matches!(pending.frame(), RuleFrame::ResolutionPayment(_)));
                state = submit(
                    &state,
                    chooser,
                    GameCommand::Reply {
                        decision: decision_id,
                        choice: DecisionReply::ResolutionPayment(ResolutionPaymentReply::Decline),
                    },
                );
                assert!(state.pending_decision().is_none());
                assert_eq!(
                    battlefield_tokens(&state).len(),
                    0,
                    "expected 0 tokens when declining payment"
                );
            }
        })
        .expect("spawn bounded-stack thread")
        .join()
        .expect("Quantum Entanglement ETB resume must not overflow stack");
}
