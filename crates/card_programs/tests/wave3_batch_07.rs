//! End-to-end regression tests for Wave 3 Stage 3 CR bug batch `26_wave3_batch_07`.
//!
//! Compiles real Oracle texts through `spellwake-oracle-compiler` ->
//! `spellwake-card-programs` (`compile_custom_card`) -> live `GameState` execution,
//! verifying all 3 bug tags:
//! 1. `die_roll_trigger_exact_instead_of_at_least` (Steel Squirrel, Willing Test Subject)
//! 2. `died_this_turn_count_scans_battlefield_returns_zero` (Spoils of Blood, Vile Redeemer)
//! 3. `dies_trigger_ability_source_power_missing_lki` (Raffine's Silencer, Nested Shambler)

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardCompiled, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{RulesInteger, creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    combat::CombatRules,
    effects::{Program, ResolutionPaymentReply, SeedCard},
    game::{DecisionReply, GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    mana::{CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{DieRollTriggerFilter, PlayerTriggerAction, TriggerEvent},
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
        "wave3-batch-07-e2e".into(),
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
        GameId(9307),
        context,
        seed,
        TurnStart {
            number: 2,
            step: Step::PrecombatMain,
        },
    )
    .expect("initialize game")
    .into_state()
    .with_entropy(EntropyTape::new(vec![1; 64]))
}

fn pay_mana_payment(spends: &[(ManaType, i64)]) -> ManaPayment {
    let items: Vec<ManaSpend> = spends
        .iter()
        .map(|&(mana_type, amount)| ManaSpend {
            mana_type,
            amount: amount.into(),
        })
        .collect();
    ManaPayment {
        spend: items,
        from_lots: std::collections::BTreeMap::new(),
    }
}

fn pay_casting(spends: &[(ManaType, i64)]) -> CastingPayment {
    CastingPayment {
        mana: Some(pay_mana_payment(spends)),
        ..CastingPayment::default()
    }
}

fn object_id(g: &GameState, card: u64) -> ObjectId {
    g.execution()
        .window()
        .cards()
        .iter()
        .find(|c| c.card_id() == Some(CardId(card)))
        .map(|c| c.id())
        .unwrap_or_else(|| panic!("CardId({card}) not found in game"))
}

fn pt_of(g: &GameState, id: ObjectId) -> (RulesInteger, RulesInteger) {
    let ev = g.execution().evaluated_characteristics().expect("eval");
    let ch = ev.get(id).expect("object characteristics");
    let pt = ch.power_toughness.as_ref().expect("creature P/T");
    (pt.derived.power.clone(), pt.derived.toughness.clone())
}

fn submit(state: &GameState, actor: SeatId, command: GameCommand) -> GameState {
    state
        .advance(GameInput {
            basis: state.basis().clone(),
            actor,
            command: command.clone(),
        })
        .unwrap_or_else(|err| {
            panic!(
                "command {command:?} by {actor:?} failed: {err:?} (turn={:?}, phase={:?}, pending={:?})",
                state.turn().map(|t| t.position()),
                state.execution().window().phase(),
                state.pending_decision()
            )
        })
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

fn resolve_top(state: &GameState) -> GameState {
    let mut g = state.clone();
    let initial_top = g
        .execution()
        .window()
        .entries()
        .last()
        .expect("expected a stack entry to resolve")
        .id();
    for _ in 0..8 {
        if g.pending_decision().is_some()
            || g.execution().window().entries().last().map(|e| e.id()) != Some(initial_top)
        {
            return g;
        }
        g = pass(&g);
    }
    panic!("stack top did not resolve after passing priority");
}

fn reply_decision(state: &GameState, actor: SeatId, choice: DecisionReply) -> GameState {
    let decision = state
        .pending_decision()
        .expect("expected pending decision")
        .id();
    submit(state, actor, GameCommand::Reply { decision, choice })
}

fn finish_timestamp_order(mut g: GameState) -> GameState {
    while let Some(pending) = g.pending_decision() {
        let RuleFrame::TimestampOrder(order) = pending.frame().clone() else {
            break;
        };
        let chooser = order.chooser();
        let members = order.members().iter().map(|m| m.member).collect();
        g = reply_decision(&g, chooser, DecisionReply::TimestampOrder(members));
    }
    g
}

fn battlefield_tokens(game: &GameState, controller: SeatId) -> Vec<ObjectId> {
    let eval = game
        .execution()
        .evaluated_characteristics()
        .expect("evaluated characteristics");
    eval.objects
        .iter()
        .filter(|(_, o)| {
            o.zone == ObjectZone::Battlefield
                && o.controller == Some(controller)
                && game
                    .execution()
                    .window()
                    .cards()
                    .get(o.object)
                    .is_some_and(|obj| obj.card_id().is_none())
        })
        .map(|(&id, _)| id)
        .collect()
}

// ---------------------------------------------------------------------------
// 1. die_roll_trigger_exact_instead_of_at_least
// ---------------------------------------------------------------------------

#[test]
fn steel_squirrel_triggers_on_5_and_6_not_1_through_4() {
    let squirrel = compile_program(
        "Steel Squirrel",
        Some("{2}"),
        "Artifact Creature — Squirrel",
        "Whenever you roll a 5 or higher on a die, Steel Squirrel gets +X/+X until end of turn, where X is the result.\n{6}: Roll a six-sided die.",
        Some(("1", "1")),
    );

    assert!(
        squirrel.triggered.iter().any(|t| matches!(
            *t.condition.event,
            TriggerEvent::PlayerAction {
                action: PlayerTriggerAction::RolledDie {
                    filter: Some(DieRollTriggerFilter::AtLeast(5))
                },
                ..
            }
        )),
        "Steel Squirrel must lower to DieRollTriggerFilter::AtLeast(5), got {:?}",
        squirrel.triggered
    );

    let roll_d6 = compile_program(
        "Roll Six Probe",
        Some("{R}"),
        "Instant",
        "Roll a six-sided die.",
        None,
    );

    let mut seeds = vec![SeedCard {
        card: CardId(1),
        owner: ALICE,
        destination: ObjectDestination::Battlefield { controller: ALICE },
        program: squirrel,
    }];
    for cid in 2..=7 {
        seeds.push(SeedCard {
            card: CardId(cid),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: roll_d6.clone(),
        });
    }

    let mut game = start_game(ALICE, seeds, &[(ALICE, ManaType::Red, 10)])
        .with_entropy(EntropyTape::new(vec![0, 1, 2, 3, 4, 5]));

    let sq_id = object_id(&game, 1);

    // Rolls 1, 2, 3, 4 must NOT trigger Steel Squirrel.
    for cid in 2..=5 {
        let spell = object_id(&game, cid);
        game = submit(
            &game,
            ALICE,
            GameCommand::CastWithResources {
                spell,
                target: None,
                payment: pay_casting(&[(ManaType::Red, 1)]),
            },
        );
        game = resolve_top(&game);
        assert!(
            game.execution().window().entries().is_empty(),
            "roll {} must NOT trigger Steel Squirrel",
            cid - 1
        );
        assert_eq!(pt_of(&game, sq_id), (1.into(), 1.into()));
    }

    // Roll 5 -> triggers Steel Squirrel (+5/+5 -> 6/6).
    let spell5 = object_id(&game, 6);
    game = submit(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell5,
            target: None,
            payment: pay_casting(&[(ManaType::Red, 1)]),
        },
    );
    game = resolve_top(&game);
    assert_eq!(
        game.execution().window().entries().len(),
        1,
        "rolling 5 must trigger Steel Squirrel"
    );
    game = resolve_top(&game);
    assert_eq!(pt_of(&game, sq_id), (6.into(), 6.into()));

    // Roll 6 -> ALSO triggers Steel Squirrel (+6/+6 -> 12/12).
    let spell6 = object_id(&game, 7);
    game = submit(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell6,
            target: None,
            payment: pay_casting(&[(ManaType::Red, 1)]),
        },
    );
    game = resolve_top(&game);
    assert_eq!(
        game.execution().window().entries().len(),
        1,
        "rolling 6 must ALSO trigger Steel Squirrel (5 or higher)"
    );
    game = resolve_top(&game);
    assert_eq!(pt_of(&game, sq_id), (12.into(), 12.into()));
}

#[test]
fn willing_test_subject_triggers_on_4_5_and_6() {
    let subject = compile_program(
        "Willing Test Subject",
        Some("{2}{G}"),
        "Creature — Squirrel",
        "Whenever you roll a 4 or higher on a die, put a +1/+1 counter on Willing Test Subject.\n{3}{G}: Roll a six-sided die.",
        Some(("2", "2")),
    );

    assert!(
        subject.triggered.iter().any(|t| matches!(
            *t.condition.event,
            TriggerEvent::PlayerAction {
                action: PlayerTriggerAction::RolledDie {
                    filter: Some(DieRollTriggerFilter::AtLeast(4))
                },
                ..
            }
        )),
        "Willing Test Subject must lower to DieRollTriggerFilter::AtLeast(4), got {:?}",
        subject.triggered
    );

    let roll_d6 = compile_program(
        "Roll Six Probe",
        Some("{R}"),
        "Instant",
        "Roll a six-sided die.",
        None,
    );

    let mut seeds = vec![SeedCard {
        card: CardId(1),
        owner: ALICE,
        destination: ObjectDestination::Battlefield { controller: ALICE },
        program: subject,
    }];
    for cid in 2..=7 {
        seeds.push(SeedCard {
            card: CardId(cid),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: roll_d6.clone(),
        });
    }

    let mut game = start_game(ALICE, seeds, &[(ALICE, ManaType::Red, 10)])
        .with_entropy(EntropyTape::new(vec![0, 1, 2, 3, 4, 5]));

    let subj_id = object_id(&game, 1);

    for (idx, cid) in (2..=7).enumerate() {
        let roll = idx + 1;
        let spell = object_id(&game, cid);
        game = submit(
            &game,
            ALICE,
            GameCommand::CastWithResources {
                spell,
                target: None,
                payment: pay_casting(&[(ManaType::Red, 1)]),
            },
        );
        game = resolve_top(&game);
        if roll >= 4 {
            assert_eq!(
                game.execution().window().entries().len(),
                1,
                "roll {roll} must trigger Willing Test Subject"
            );
            game = resolve_top(&game);
        } else {
            assert!(
                game.execution().window().entries().is_empty(),
                "roll {roll} must NOT trigger Willing Test Subject"
            );
        }
    }

    assert_eq!(
        pt_of(&game, subj_id),
        (5.into(), 5.into()),
        "Willing Test Subject must be 5/5 (3 +1/+1 counters from rolls 4, 5, 6)"
    );
}

// ---------------------------------------------------------------------------
// 2. died_this_turn_count_scans_battlefield_returns_zero
// ---------------------------------------------------------------------------

#[test]
fn spoils_of_blood_counts_creatures_that_died_this_turn() {
    let spoils = compile_program(
        "Spoils of Blood",
        Some("{B}"),
        "Instant",
        "Create an X/X black Horror creature token, where X is the number of creatures that died this turn.",
        None,
    );
    let murder = compile_program(
        "Murder",
        Some("{1}{B}{B}"),
        "Instant",
        "Destroy target creature.",
        None,
    );
    let bear = compile_program(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );

    let mut game = start_game(
        ALICE,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: spoils,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: murder.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: murder,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(5),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear,
            },
        ],
        &[(ALICE, ManaType::Black, 10)],
    );

    // Destroy Alice's bear and Bob's bear so 2 creatures died this turn.
    for (spell_cid, target_cid) in [(2, 4), (3, 5)] {
        let spell = object_id(&game, spell_cid);
        let target = object_id(&game, target_cid);
        game = submit(
            &game,
            ALICE,
            GameCommand::CastWithResources {
                spell,
                target: Some(TargetRef::Object(target)),
                payment: pay_casting(&[(ManaType::Black, 3)]),
            },
        );
        game = resolve_top(&game);
    }

    // Cast Spoils of Blood -> must create a 2/2 Horror token!
    let spoils_id = object_id(&game, 1);
    game = submit(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: spoils_id,
            target: None,
            payment: pay_casting(&[(ManaType::Black, 1)]),
        },
    );
    game = resolve_top(&game);

    let tokens = battlefield_tokens(&game, ALICE);
    assert_eq!(
        tokens.len(),
        1,
        "Spoils of Blood must create 1 surviving Horror token when 2 creatures died this turn"
    );
    assert_eq!(
        pt_of(&game, tokens[0]),
        (2.into(), 2.into()),
        "Horror token must be 2/2 for the 2 creatures that died this turn"
    );
}

#[test]
fn vile_redeemer_counts_only_your_nontoken_creatures_that_died_this_turn() {
    let redeemer = compile_program(
        "Vile Redeemer",
        Some("{2}{G}"),
        "Creature — Eldrazi",
        "Flash\nDevoid (This card has no color.)\nWhen you cast this spell, you may pay {C}. If you do, create a 1/1 colorless Eldrazi Scion creature token for each nontoken creature that died under your control this turn. They have \"Sacrifice this creature: Add {C}.\"",
        Some(("3", "3")),
    );
    let murder = compile_program(
        "Murder",
        Some("{1}{B}{B}"),
        "Instant",
        "Destroy target creature.",
        None,
    );
    let bear = compile_program(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );

    let mut game = start_game(
        ALICE,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: redeemer,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: murder.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: murder.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: murder,
            },
            // Two nontoken creatures controlled by Alice
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(6),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear.clone(),
            },
            // One nontoken creature controlled by Bob (must NOT be counted)
            SeedCard {
                card: CardId(7),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear,
            },
        ],
        &[
            (ALICE, ManaType::Black, 10),
            (ALICE, ManaType::Green, 4),
            (ALICE, ManaType::Colourless, 2),
        ],
    );

    // Kill all 3 creatures (2 Alice nontoken, 1 Bob nontoken).
    for (spell_cid, target_cid) in [(2, 5), (3, 6), (4, 7)] {
        let spell = object_id(&game, spell_cid);
        let target = object_id(&game, target_cid);
        game = submit(
            &game,
            ALICE,
            GameCommand::CastWithResources {
                spell,
                target: Some(TargetRef::Object(target)),
                payment: pay_casting(&[(ManaType::Black, 3)]),
            },
        );
        game = resolve_top(&game);
    }

    // Cast Vile Redeemer -> cast trigger goes on stack above Vile Redeemer.
    let redeemer_id = object_id(&game, 1);
    game = submit(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: redeemer_id,
            target: None,
            payment: pay_casting(&[(ManaType::Green, 3)]),
        },
    );

    // Begin resolving cast trigger; pay {C} when prompted.
    game = resolve_top(&game);
    if game.pending_decision().is_some() {
        game = reply_decision(
            &game,
            ALICE,
            DecisionReply::ResolutionPayment(ResolutionPaymentReply::Pay(pay_mana_payment(&[(
                ManaType::Colourless,
                1,
            )]))),
        );
    }
    game = finish_timestamp_order(game);

    // Resolve Vile Redeemer itself.
    if !game.execution().window().entries().is_empty() {
        game = resolve_top(&game);
    }

    let tokens = battlefield_tokens(&game, ALICE);
    assert_eq!(
        tokens.len(),
        2,
        "Vile Redeemer must create exactly 2 Eldrazi Scion tokens for Alice's 2 dead nontoken creatures (excluding Bob's)"
    );
    for tok in tokens {
        assert_eq!(pt_of(&game, tok), (1.into(), 1.into()));
    }
}

// ---------------------------------------------------------------------------
// 3. dies_trigger_ability_source_power_missing_lki
// ---------------------------------------------------------------------------

#[test]
fn nested_shambler_dies_trigger_uses_lki_power_unbuffed_and_buffed() {
    let shambler = compile_program(
        "Nested Shambler",
        Some("{B}"),
        "Creature — Zombie",
        "When Nested Shambler dies, create X 1/1 green Squirrel creature tokens, where X is Nested Shambler's power.",
        Some(("1", "1")),
    );
    let giant_growth = compile_program(
        "Giant Growth",
        Some("{G}"),
        "Instant",
        "Target creature gets +3/+3 until end of turn.",
        None,
    );
    let murder = compile_program(
        "Murder",
        Some("{1}{B}{B}"),
        "Instant",
        "Destroy target creature.",
        None,
    );

    // Case A: Unbuffed 1/1 Nested Shambler dies -> creates 1 Squirrel token.
    let mut game = start_game(
        ALICE,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: shambler.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: murder.clone(),
            },
        ],
        &[(ALICE, ManaType::Black, 4)],
    );

    let shambler_id = object_id(&game, 1);
    let murder_id = object_id(&game, 2);
    game = submit(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: murder_id,
            target: Some(TargetRef::Object(shambler_id)),
            payment: pay_casting(&[(ManaType::Black, 3)]),
        },
    );
    game = resolve_top(&game); // Murder resolves, Nested Shambler dies, trigger goes on stack
    game = resolve_top(&game); // Dies trigger resolves

    let tokens_unbuffed = battlefield_tokens(&game, ALICE);
    assert_eq!(
        tokens_unbuffed.len(),
        1,
        "Unbuffed 1/1 Nested Shambler dying must create 1 Squirrel token via LKI power"
    );

    // Case B: Giant-Growth-buffed 4/4 Nested Shambler dies -> creates 4 Squirrel tokens.
    let mut game2 = start_game(
        ALICE,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: shambler,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: giant_growth,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: murder,
            },
        ],
        &[(ALICE, ManaType::Black, 4), (ALICE, ManaType::Green, 2)],
    );

    let shambler_id2 = object_id(&game2, 1);
    let growth_id = object_id(&game2, 2);
    let murder_id2 = object_id(&game2, 3);

    // Cast Giant Growth on Nested Shambler -> 4/4.
    game2 = submit(
        &game2,
        ALICE,
        GameCommand::CastWithResources {
            spell: growth_id,
            target: Some(TargetRef::Object(shambler_id2)),
            payment: pay_casting(&[(ManaType::Green, 1)]),
        },
    );
    game2 = resolve_top(&game2);
    assert_eq!(pt_of(&game2, shambler_id2), (4.into(), 4.into()));

    // Destroy 4/4 Nested Shambler -> dies trigger creates 4 Squirrel tokens!
    game2 = submit(
        &game2,
        ALICE,
        GameCommand::CastWithResources {
            spell: murder_id2,
            target: Some(TargetRef::Object(shambler_id2)),
            payment: pay_casting(&[(ManaType::Black, 3)]),
        },
    );
    game2 = resolve_top(&game2); // Murder resolves
    game2 = resolve_top(&game2); // Dies trigger resolves
    game2 = finish_timestamp_order(game2);

    let tokens_buffed = battlefield_tokens(&game2, ALICE);
    assert_eq!(
        tokens_buffed.len(),
        4,
        "Giant-Growth-buffed 4/4 Nested Shambler dying must create 4 Squirrel tokens via LKI power"
    );
}

#[test]
fn raffines_silencer_dies_trigger_uses_lki_power_after_connive() {
    let silencer = compile_program(
        "Raffine's Silencer",
        Some("{2}{B}"),
        "Creature — Vampire Assassin",
        "When Raffine's Silencer enters the battlefield, it connives. (Draw a card, then discard a card. If you discarded a nonland card, put a +1/+1 counter on this creature.)\nWhen Raffine's Silencer dies, target creature an opponent controls gets -X/-X until end of turn, where X is Raffine's Silencer's power.",
        Some(("1", "1")),
    );
    let murder = compile_program(
        "Murder",
        Some("{1}{B}{B}"),
        "Instant",
        "Destroy target creature.",
        None,
    );
    let hill_giant = compile_program(
        "Hill Giant",
        Some("{3}{R}"),
        "Creature — Giant",
        "",
        Some(("3", "3")),
    );
    let bear = compile_program(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );

    let mut game = start_game(
        ALICE,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: silencer,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: murder,
            },
            // Nonland card in Alice's library to draw and discard for connive
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: bear,
            },
            // Bob's 3/3 creature to target with -X/-X
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: hill_giant,
            },
        ],
        &[(ALICE, ManaType::Black, 8)],
    );

    // Cast Raffine's Silencer.
    let silencer_spell = object_id(&game, 1);
    game = submit(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: silencer_spell,
            target: None,
            payment: pay_casting(&[(ManaType::Black, 3)]),
        },
    );
    game = resolve_top(&game); // Enters battlefield -> connive trigger on stack

    // Resolve connive trigger (draws CardId(3), prompts Alice to discard a card).
    game = resolve_top(&game);
    if game.pending_decision().is_some() {
        let drawn_bear = object_id(&game, 3);
        game = reply_decision(
            &game,
            ALICE,
            DecisionReply::SelectResolution(vec![drawn_bear]),
        );
    }

    let silencer_bf = object_id(&game, 1);
    assert_eq!(
        pt_of(&game, silencer_bf),
        (2.into(), 2.into()),
        "Raffine's Silencer must be 2/2 after conniving a nonland card"
    );

    // Destroy Raffine's Silencer -> dies trigger targets Bob's 3/3 Hill Giant!
    let murder_id = object_id(&game, 2);
    let giant_id = object_id(&game, 4);
    game = submit(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: murder_id,
            target: Some(TargetRef::Object(silencer_bf)),
            payment: pay_casting(&[(ManaType::Black, 3)]),
        },
    );
    game = resolve_top(&game);
    if game.pending_decision().is_some() {
        game = reply_decision(
            &game,
            ALICE,
            DecisionReply::TriggerTarget(TargetRef::Object(giant_id)),
        );
    }

    // Resolve the dies trigger.
    game = resolve_top(&game);

    assert_eq!(
        pt_of(&game, giant_id),
        (1.into(), 1.into()),
        "Bob's 3/3 Hill Giant must get -2/-2 (to 1/1) using Raffine's Silencer's LKI power of 2"
    );
}
