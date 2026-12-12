//! End-to-end regression tests for Wave 3 batch `33_wave3_batch_14`:
//! 1. `suspend_x_nonzero_blocks_normal_cast`
//!    (Roiling Horror; Aeon Chronicler)
//! 2. `token_explicit_name_missing`
//!    (Prossh, Skyraider of Kher; Doctor Doom)
//! 3. `until_end_of_your_next_turn_expires_on_opponent_turn`
//!    (The Madcap Jester; Showdown of the Skalds)

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    combat::{AttackDeclaration, CombatDecision, CombatRules},
    effects::{CounterKind, DecisionReply, EffectError, SeedCard},
    game::{GameCommand, GameContext, GameError, GameId, GameInput, GameState, RuleFrame},
    mana::{FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, GameObject, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{ExileAction, Program},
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
        "wave3-batch-14-e2e".into(),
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
    GameState::initialize_scheduled(GameId(3014), context, seed, turn_start)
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

fn pay_mana(spends: &[(ManaType, i64)]) -> Option<ManaPayment> {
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

fn try_submit(
    state: &GameState,
    actor: SeatId,
    command: GameCommand,
) -> Result<GameState, GameError> {
    state
        .advance(GameInput {
            basis: state.basis().clone(),
            actor,
            command,
        })
        .map(|adv| adv.into_state())
}

fn submit(state: &GameState, actor: SeatId, command: GameCommand) -> GameState {
    try_submit(state, actor, command.clone())
        .unwrap_or_else(|err| panic!("command {command:?} by {actor:?} failed: {err:?}"))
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

fn resolve_stack(mut state: GameState) -> GameState {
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

fn advance_until_attackers_prompt(mut state: GameState, target_turn: u64) -> GameState {
    for _ in 0..500 {
        let pos = state.turn().expect("turn active").position();
        if pos.number == target_turn
            && matches!(
                state.pending_decision().map(|d| d.frame()),
                Some(RuleFrame::Combat(CombatDecision::Attackers(_)))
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
                other => panic!("unexpected decision while advancing to attackers: {other:?}"),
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
    panic!("did not reach attackers prompt on turn {target_turn}");
}

fn plain_land() -> Program {
    compile_single(
        "Mountain",
        None,
        "Basic Land — Mountain",
        "{T}: Add {R}.",
        None,
    )
}

fn filler_libraries(start_id: u64) -> Vec<SeedCard> {
    let mut cards = Vec::new();
    let mut id = start_id;
    for owner in [ALICE, BOB] {
        for _ in 0..10 {
            cards.push(SeedCard {
                card: CardId(id),
                owner,
                destination: ObjectDestination::LibraryBottom,
                program: plain_land(),
            });
            id += 1;
        }
    }
    cards
}

// ============================================================================
// 1. suspend_x_nonzero_blocks_normal_cast
// ============================================================================

#[test]
fn roiling_horror_normal_cast_succeeds_and_suspend_x_zero_still_rejected() {
    let horror_prog = compile_single(
        "Roiling Horror",
        Some("{3}{B}{B}"),
        "Creature — Horror",
        "Roiling Horror's power and toughness are each equal to your life total minus the life total of an opponent with the most life.\nSuspend X—{X}{B}{B}{B}. X can't be 0.",
        Some(("*", "*")),
    );

    assert_eq!(
        horror_prog.cast_timing, None,
        "Suspend X's 'X can't be 0' must NOT set Program.cast_timing on a non-X mana cost"
    );
    assert!(
        matches!(
            horror_prog.exile_action,
            Some(ExileAction::SuspendX {
                x_non_zero: true,
                ..
            })
        ),
        "Roiling Horror must record x_non_zero: true on ExileAction::SuspendX; got {:?}",
        horror_prog.exile_action
    );

    // 1a. Normal cast from hand for {3}{B}{B} MUST succeed!
    // Give Alice higher life via opponent starting at 20 and Alice casting normally:
    // Actually both start at 20, so Roiling Horror enters as 0/0 and dies to SBAs unless
    // we give Alice more life — or we check that casting itself succeeds (enters stack & resolves)!
    let mut game = start_game(
        vec![SeedCard {
            card: CardId(10),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: horror_prog.clone(),
        }],
        &[
            (ALICE, ManaType::Black, 2),
            (ALICE, ManaType::Colourless, 3),
        ],
    );
    let horror_id = object(&game, 10).id();
    game = submit(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: horror_id,
            payment: pay_mana(&[(ManaType::Black, 2), (ManaType::Colourless, 3)]),
        },
    );
    assert_eq!(
        object(&game, 10).zone(),
        ObjectZone::Stack,
        "Roiling Horror must be castable normally onto the stack for {{3}}{{B}}{{B}}"
    );
    game = resolve_stack(game);
    assert_ne!(
        object(&game, 10).zone(),
        ObjectZone::Hand(ALICE),
        "Roiling Horror must resolve after normal casting"
    );

    // 1b. Suspending with X = 0 ({B}{B}{B}) MUST be rejected with InvalidCastResource!
    let suspend_game = start_game(
        vec![SeedCard {
            card: CardId(11),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: horror_prog,
        }],
        &[
            (ALICE, ManaType::Black, 3),
            (ALICE, ManaType::Colourless, 2),
        ],
    );
    let suspend_id = object(&suspend_game, 11).id();
    let err = try_submit(
        &suspend_game,
        ALICE,
        GameCommand::Suspend {
            source: suspend_id,
            payment: pay_mana(&[(ManaType::Black, 3)]),
        },
    )
    .expect_err("Suspend X with X = 0 must be rejected");
    assert!(
        matches!(err, GameError::Effect(EffectError::InvalidCastResource)),
        "expected InvalidCastResource for Suspend X=0, got {err:?}"
    );

    // 1c. Suspending with X = 2 ({2}{B}{B}{B}) MUST succeed and place 2 time counters!
    let suspended = submit(
        &suspend_game,
        ALICE,
        GameCommand::Suspend {
            source: suspend_id,
            payment: pay_mana(&[(ManaType::Black, 3), (ManaType::Colourless, 2)]),
        },
    );
    let exiled = object(&suspended, 11);
    assert_eq!(exiled.zone(), ObjectZone::Exile);
    assert_eq!(
        suspended
            .execution()
            .counters_of_kind(exiled.id(), CounterKind::Time),
        2.into(),
        "Roiling Horror suspended for {{2}}{{B}}{{B}}{{B}} must have 2 time counters"
    );
}

#[test]
fn aeon_chronicler_normal_cast_succeeds_and_suspend_x_zero_still_rejected() {
    let chronicler_prog = compile_single(
        "Aeon Chronicler",
        Some("{3}{U}{U}"),
        "Creature — Wizard",
        "Aeon Chronicler's power and toughness are each equal to the number of cards in your hand.\nSuspend X—{X}{3}{U}. X can't be 0.\nWhenever a time counter is removed from this card while it's exiled, draw a card.",
        Some(("*", "*")),
    );

    assert_eq!(
        chronicler_prog.cast_timing, None,
        "Aeon Chronicler must NOT set Program.cast_timing to XNonZero"
    );
    assert!(
        matches!(
            chronicler_prog.exile_action,
            Some(ExileAction::SuspendX {
                x_non_zero: true,
                ..
            })
        ),
        "Aeon Chronicler must record x_non_zero: true on ExileAction::SuspendX; got {:?}",
        chronicler_prog.exile_action
    );

    // Normal cast from hand for {3}{U}{U} MUST succeed!
    let mut game = start_game(
        vec![
            SeedCard {
                card: CardId(10),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: chronicler_prog.clone(),
            },
            // Keep a card in hand so Aeon Chronicler enters as 1/1 and survives SBAs.
            SeedCard {
                card: CardId(11),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: plain_land(),
            },
        ],
        &[(ALICE, ManaType::Blue, 2), (ALICE, ManaType::Colourless, 3)],
    );
    let chronicler_id = object(&game, 10).id();
    game = submit(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: chronicler_id,
            payment: pay_mana(&[(ManaType::Blue, 2), (ManaType::Colourless, 3)]),
        },
    );
    game = resolve_stack(game);
    assert_eq!(
        object(&game, 10).zone(),
        ObjectZone::Battlefield,
        "Aeon Chronicler must resolve onto the battlefield when cast normally for {{3}}{{U}}{{U}}"
    );

    // Suspending with X = 0 ({3}{U}) MUST be rejected!
    let suspend_game = start_game(
        vec![SeedCard {
            card: CardId(12),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: chronicler_prog,
        }],
        &[(ALICE, ManaType::Blue, 1), (ALICE, ManaType::Colourless, 5)],
    );
    let suspend_id = object(&suspend_game, 12).id();
    let err = try_submit(
        &suspend_game,
        ALICE,
        GameCommand::Suspend {
            source: suspend_id,
            payment: pay_mana(&[(ManaType::Blue, 1), (ManaType::Colourless, 3)]),
        },
    )
    .expect_err("Aeon Chronicler Suspend X=0 must be rejected");
    assert!(
        matches!(err, GameError::Effect(EffectError::InvalidCastResource)),
        "expected InvalidCastResource for Suspend X=0, got {err:?}"
    );
}

// ============================================================================
// 2. token_explicit_name_missing
// ============================================================================

#[test]
fn prossh_cast_trigger_creates_tokens_named_kobolds_of_kher_keep() {
    let prossh_prog = compile_single(
        "Prossh, Skyraider of Kher",
        Some("{3}{B}{R}{G}"),
        "Legendary Creature — Dragon",
        "Flying\nWhen you cast this spell, create X 0/1 red Kobold creature tokens named Kobolds of Kher Keep, where X is the amount of mana spent to cast this spell.\nSacrifice another creature: Prossh gets +1/+0 until end of turn.",
        Some(("5", "5")),
    );

    let mut game = start_game(
        vec![SeedCard {
            card: CardId(10),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: prossh_prog,
        }],
        &[
            (ALICE, ManaType::Black, 1),
            (ALICE, ManaType::Red, 1),
            (ALICE, ManaType::Green, 1),
            (ALICE, ManaType::Colourless, 3),
        ],
    );
    let prossh_id = object(&game, 10).id();
    game = submit(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: prossh_id,
            payment: pay_mana(&[
                (ManaType::Black, 1),
                (ManaType::Red, 1),
                (ManaType::Green, 1),
                (ManaType::Colourless, 3),
            ]),
        },
    );
    game = resolve_stack(game);

    let world = game
        .execution()
        .evaluated_characteristics()
        .expect("evaluated characteristics");
    let tokens: Vec<_> = world
        .objects
        .values()
        .filter(|obj| obj.zone == ObjectZone::Battlefield && obj.is_token)
        .collect();
    assert_eq!(
        tokens.len(),
        6,
        "Prossh cast for 6 mana must create 6 Kobold tokens"
    );
    for tok in &tokens {
        assert!(
            tok.defined
                .names
                .iter()
                .any(|n| n.as_str() == "Kobolds of Kher Keep"),
            "Prossh token must be explicitly named 'Kobolds of Kher Keep' (CR 111.4), got {:?}",
            tok.defined.names
        );
        assert_eq!(tok.defined.names.len(), 1);
    }
}

#[test]
fn doctor_doom_etb_creates_two_tokens_named_doombot() {
    let doom_prog = compile_single(
        "Doctor Doom",
        Some("{4}{U}{B}"),
        "Legendary Creature — Human Villain",
        "When Doctor Doom enters, create two 3/3 colorless Robot Villain artifact creature tokens named Doombot.",
        Some(("4", "4")),
    );

    let mut game = start_game(
        vec![SeedCard {
            card: CardId(10),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: doom_prog,
        }],
        &[
            (ALICE, ManaType::Blue, 1),
            (ALICE, ManaType::Black, 1),
            (ALICE, ManaType::Colourless, 4),
        ],
    );
    let doom_id = object(&game, 10).id();
    game = submit(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: doom_id,
            payment: pay_mana(&[
                (ManaType::Blue, 1),
                (ManaType::Black, 1),
                (ManaType::Colourless, 4),
            ]),
        },
    );
    game = resolve_stack(game);

    let world = game
        .execution()
        .evaluated_characteristics()
        .expect("evaluated characteristics");
    let tokens: Vec<_> = world
        .objects
        .values()
        .filter(|obj| obj.zone == ObjectZone::Battlefield && obj.is_token)
        .collect();
    assert_eq!(
        tokens.len(),
        2,
        "Doctor Doom ETB must create 2 Doombot tokens"
    );
    for tok in &tokens {
        assert!(
            tok.defined.names.iter().any(|n| n.as_str() == "Doombot"),
            "Doctor Doom token must be explicitly named 'Doombot' (CR 111.4), got {:?}",
            tok.defined.names
        );
        assert_eq!(tok.defined.names.len(), 1);
    }
}

// ============================================================================
// 3. until_end_of_your_next_turn_expires_on_opponent_turn
// ============================================================================

#[test]
fn showdown_of_the_skalds_chapter_one_lasts_through_controller_next_turn() {
    let saga_prog = compile_single(
        "Showdown of the Skalds",
        Some("{2}{R}{W}"),
        "Enchantment — Saga",
        "I — Exile the top four cards of your library. Until the end of your next turn, you may play those cards.\nII, III — Whenever you cast a spell this turn, put a +1/+1 counter on target creature you control.",
        None,
    );

    let mut cards = vec![
        SeedCard {
            card: CardId(10),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: saga_prog,
        },
        SeedCard {
            card: CardId(20),
            owner: ALICE,
            destination: ObjectDestination::LibraryBottom,
            program: plain_land(),
        },
        SeedCard {
            card: CardId(21),
            owner: ALICE,
            destination: ObjectDestination::LibraryBottom,
            program: plain_land(),
        },
        SeedCard {
            card: CardId(22),
            owner: ALICE,
            destination: ObjectDestination::LibraryBottom,
            program: plain_land(),
        },
        SeedCard {
            card: CardId(23),
            owner: ALICE,
            destination: ObjectDestination::LibraryBottom,
            program: plain_land(),
        },
    ];
    cards.extend(filler_libraries(100));

    let mut game = start_game(
        cards,
        &[
            (ALICE, ManaType::Red, 1),
            (ALICE, ManaType::White, 1),
            (ALICE, ManaType::Colourless, 2),
        ],
    );

    let saga_id = object(&game, 10).id();
    game = submit(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: saga_id,
            payment: pay_mana(&[
                (ManaType::Red, 1),
                (ManaType::White, 1),
                (ManaType::Colourless, 2),
            ]),
        },
    );
    game = resolve_stack(game);

    let exiled_ids: Vec<ObjectId> = [20, 21, 22, 23]
        .into_iter()
        .map(|cid| {
            let o = object(&game, cid);
            assert_eq!(o.zone(), ObjectZone::Exile);
            o.id()
        })
        .collect();

    // Turn 1 (Alice): playable.
    for &oid in &exiled_ids {
        assert!(game.execution().may_play_from_exile(oid, ALICE));
    }

    // Turn 2 (Bob): still playable.
    game = advance_until(game, 2, Step::PrecombatMain);
    for &oid in &exiled_ids {
        assert!(game.execution().may_play_from_exile(oid, ALICE));
    }

    // Turn 3 (Alice's next turn): MUST STILL be playable!
    game = advance_until(game, 3, Step::PrecombatMain);
    game = resolve_stack(game);
    for &oid in &exiled_ids {
        assert!(
            game.execution().may_play_from_exile(oid, ALICE),
            "Showdown of the Skalds exiled card must remain playable on Alice's next turn (Turn 3)"
        );
    }

    // Play one exiled land on Turn 3.
    game = submit(
        &game,
        ALICE,
        GameCommand::PlayLand {
            land: exiled_ids[0],
        },
    );
    assert_eq!(object(&game, 20).zone(), ObjectZone::Battlefield);

    // Still playable during Turn 3 End Step.
    game = advance_until(game, 3, Step::End);
    assert!(game.execution().may_play_from_exile(exiled_ids[1], ALICE));

    // Turn 4 (Bob's turn): MUST have expired at the end of Turn 3.
    game = advance_until(game, 4, Step::PrecombatMain);
    for &oid in &exiled_ids[1..] {
        assert!(
            !game.execution().may_play_from_exile(oid, ALICE),
            "Showdown of the Skalds impulse permission must expire after Turn 3 ends"
        );
    }
}

#[test]
fn the_madcap_jester_exile_play_permission_lasts_through_controller_next_turn() {
    let jester_prog = compile_single(
        "The Madcap Jester",
        Some("{1}{U}{R}"),
        "Legendary Creature — Clown Wizard",
        "Whenever The Madcap Jester attacks, each opponent exiles the top card of their library.\nWhenever a spell or ability you control causes one or more cards to be exiled from an opponent's library, you may play those cards until the end of your next turn. Mana of any type can be spent to cast spells this way.",
        Some(("2", "3")),
    );

    let mut cards = vec![
        SeedCard {
            card: CardId(10),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: jester_prog,
        },
        SeedCard {
            card: CardId(30),
            owner: BOB,
            destination: ObjectDestination::LibraryBottom,
            program: plain_land(),
        },
    ];
    cards.extend(filler_libraries(100));

    // Advance to Turn 3 (Alice's turn, no summoning sickness) so The Madcap Jester can attack.
    let mut game = start_game_at(
        cards,
        &[],
        TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
    );
    game = advance_until_attackers_prompt(game, 3);

    let jester_id = object(&game, 10).id();
    let dec = game.pending_decision().expect("attackers prompt");
    game = submit(
        &game,
        dec.chooser(),
        GameCommand::Reply {
            decision: dec.id(),
            choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                attacker: jester_id,
                defender: BOB,
                defending_planeswalker: None,
            }]),
        },
    );
    game = resolve_stack(game);

    // Find the card exiled from Bob's library.
    let exiled_card = game
        .execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.zone() == ObjectZone::Exile && o.owner() == BOB)
        .expect("Bob's top library card must be exiled by The Madcap Jester's attack trigger")
        .id();

    // Turn 3 (Alice): playable.
    assert!(
        game.execution().may_play_from_exile(exiled_card, ALICE),
        "exiled card must be playable on Turn 3"
    );

    // Turn 4 (Bob): still playable.
    game = advance_until(game, 4, Step::PrecombatMain);
    assert!(
        game.execution().may_play_from_exile(exiled_card, ALICE),
        "exiled card must remain playable on Turn 4 (opponent's turn)"
    );

    // Turn 5 (Alice's next turn): MUST STILL be playable!
    game = advance_until(game, 5, Step::PrecombatMain);
    assert!(
        game.execution().may_play_from_exile(exiled_card, ALICE),
        "The Madcap Jester impulse permission must persist through Turn 5 (Alice's next turn)"
    );

    // Turn 6 (Bob's turn): MUST have expired at the end of Turn 5.
    game = advance_until(game, 6, Step::PrecombatMain);
    assert!(
        !game.execution().may_play_from_exile(exiled_card, ALICE),
        "The Madcap Jester impulse permission must expire after Turn 5 ends"
    );
}
