//! End-to-end compile -> lower -> execute regression tests for Stage 3 cluster
//! `08_graveyard_target_and_exile_replacement`:
//! - `single_graveyard_target_constraint_missing`:
//!   `Feral Deathgorger`, `Ebony Charm`, `Qutrub Forayer`, `Pestilent Cauldron`
//!   must enforce that all chosen targets come from a single graveyard.
//! - `exile_replacement_wrong_subject`:
//!   `Halo Forager`, `Dire Fleet Daredevil`, `Quistis Trepe`
//!   must attach the graveyard-to-exile replacement to the cast spell rather than
//!   attaching `ExileReplacement { subject: AbilitySource, trigger: LeavesBattlefield }`
//!   to the creature with the ability.

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    activated::ActivatedAbilityId,
    combat::CombatRules,
    effects::{DecisionReply, EffectError, SeedCard},
    game::{GameCommand, GameContext, GameError, GameId, GameInput, GameState, RuleFrame},
    mana::{CastMode, CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{
        BodyTarget, ExecutableBody, Instruction, Program, ProgramKind, TargetZone,
        TemporaryRuleKind,
    },
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    toolbox::{ContinuousPayload, StackOpKind},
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
        .expect("spawn compiler thread")
        .join()
        .expect("join compiler thread");
    *compiled
        .program
        .unwrap_or_else(|| panic!("{name} failed to compile/lower: {:?}", compiled.report))
}

fn vanilla_creature(name: &str) -> Program {
    compile_single(
        name,
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    )
}

fn simple_instant(name: &str) -> Program {
    compile_single(
        name,
        Some("{R}"),
        "Instant",
        "Target player gains 2 life.",
        None,
    )
}

fn start_main1(seeds: Vec<SeedCard>, mana: Vec<FloatingMana>) -> GameState {
    let vocab = load_vocab();
    let names = Arc::new(NameRules::literal_names());
    let ctx = GameContext::new(
        "release".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "programs".into(),
        "cluster-08-e2e".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let battlefield_order: Vec<CardId> = seeds
        .iter()
        .filter(|s| matches!(s.destination, ObjectDestination::Battlefield { .. }))
        .map(|s| s.card)
        .collect();
    let mut game = GameState::initialize_scheduled(
        GameId(8),
        ctx,
        GameSeed::with_uniform_life(
            vec![ALICE, BOB],
            ALICE,
            seeds,
            battlefield_order,
            mana,
            20.into(),
            CombatRules::UnrestrictedFreeForAll,
            vocab,
            names,
        ),
        TurnStart {
            number: 2,
            step: Step::PrecombatMain,
        },
    )
    .expect("seed game")
    .into_state();
    for _ in 0..8 {
        match game.execution().window().phase() {
            WindowPhase::Priority(PriorityPhase::Ready { holder }) if holder == ALICE => break,
            WindowPhase::Priority(PriorityPhase::RequiresChecks { candidate }) => {
                game = advance(&game, candidate, GameCommand::Pass);
            }
            _ => break,
        }
    }
    game
}

fn pay(mana_type: ManaType, amount: i64) -> ManaPayment {
    ManaPayment {
        spend: vec![ManaSpend {
            mana_type,
            amount: amount.into(),
        }],
        from_lots: Default::default(),
    }
}

fn advance(game: &GameState, actor: SeatId, command: GameCommand) -> GameState {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command: command.clone(),
    })
    .unwrap_or_else(|e| panic!("command {command:?} by {actor:?} failed: {e:?}"))
    .into_state()
}

fn try_advance(
    game: &GameState,
    actor: SeatId,
    command: GameCommand,
) -> Result<GameState, GameError> {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command,
    })
    .map(|c| c.into_state())
}

fn pass_priority(game: &GameState) -> GameState {
    match game.execution().window().phase() {
        WindowPhase::Priority(PriorityPhase::Ready { holder }) => {
            advance(game, holder, GameCommand::Pass)
        }
        WindowPhase::Priority(PriorityPhase::RequiresChecks { candidate }) => {
            advance(game, candidate, GameCommand::Pass)
        }
        other => panic!(
            "expected priority, got {other:?}, pending={:?}",
            game.pending_decision()
        ),
    }
}

fn reply_decision(game: &GameState, actor: SeatId, choice: DecisionReply) -> GameState {
    let decision = game
        .pending_decision()
        .expect("expected pending decision")
        .id();
    advance(game, actor, GameCommand::Reply { decision, choice })
}

fn try_reply_decision(
    game: &GameState,
    actor: SeatId,
    choice: DecisionReply,
) -> Result<GameState, GameError> {
    let decision = game
        .pending_decision()
        .expect("expected pending decision")
        .id();
    try_advance(game, actor, GameCommand::Reply { decision, choice })
}

fn obj(game: &GameState, card: u64) -> ObjectId {
    game.execution()
        .window()
        .cards()
        .current_identity(CardId(card))
        .expect("card identity")
}

fn card_zone(game: &GameState, card: u64) -> ObjectZone {
    let id = obj(game, card);
    game.execution()
        .window()
        .cards()
        .get(id)
        .expect("card object")
        .zone()
}

fn body_has_wrong_self_exile_replacement(body: &ExecutableBody) -> bool {
    body.instructions.iter().any(|ins| match ins {
        Instruction::ApplyContinuous(spec) => matches!(
            &spec.payload,
            ContinuousPayload::TemporaryRule(rule)
                if matches!(
                    rule.as_ref(),
                    TemporaryRuleKind::ExileReplacement {
                        subject: Some(subj),
                        ..
                    } if **subj == spellwake_engine::program::EffectSubject::AbilitySource
                )
        ),
        Instruction::EmitReflexiveTrigger { body }
        | Instruction::ForEach { body, .. }
        | Instruction::ForEachPlayerQuery { body, .. }
        | Instruction::FixedTargetClause(body)
        | Instruction::ScheduleDelayedEventTrigger { body, .. }
        | Instruction::ScheduleDelayedStepTrigger { body, .. } => {
            body_has_wrong_self_exile_replacement(body)
        }
        Instruction::RepeatLoop(spec) => body_has_wrong_self_exile_replacement(&spec.body),
        _ => false,
    })
}

fn body_has_cast_exile_on_gy(body: &ExecutableBody) -> bool {
    body.instructions.iter().any(|ins| match ins {
        Instruction::StackOp(spec) => matches!(
            &spec.op,
            StackOpKind::ImmediateCast(imm) if imm.exile_if_would_go_to_graveyard
        ),
        Instruction::ApplyContinuous(spec) => match &spec.payload {
            ContinuousPayload::PlayPermission {
                exile_if_would_go_to_graveyard: true,
                ..
            } => true,
            ContinuousPayload::TemporaryRule(rule) => matches!(
                rule.as_ref(),
                TemporaryRuleKind::ZoneCastPermission {
                    exile_if_would_go_to_graveyard: true,
                    ..
                }
            ),
            _ => false,
        },
        Instruction::EmitReflexiveTrigger { body }
        | Instruction::ForEach { body, .. }
        | Instruction::ForEachPlayerQuery { body, .. }
        | Instruction::FixedTargetClause(body)
        | Instruction::ScheduleDelayedEventTrigger { body, .. }
        | Instruction::ScheduleDelayedStepTrigger { body, .. } => body_has_cast_exile_on_gy(body),
        Instruction::RepeatLoop(spec) => body_has_cast_exile_on_gy(&spec.body),
        _ => false,
    })
}

// ============================================================================
// Part 1: single_graveyard_target_constraint_missing
// ============================================================================

#[test]
fn feral_deathgorger_enforces_single_graveyard_targets() {
    let gorger = compile_single(
        "Feral Deathgorger",
        Some("{5}{B}"),
        "Creature — Dragon",
        "Flying\nWhen this creature enters, exile up to two target cards from a single graveyard. Put a +1/+1 counter on this creature.",
        Some(("3", "5")),
    );
    assert!(
        gorger.triggered.iter().any(|t| matches!(
            *t.body.target,
            BodyTarget::Object {
                zone: TargetZone::AnyGraveyard {
                    opponents_only: false,
                    single_graveyard: true,
                },
                ..
            }
        )),
        "Feral Deathgorger ETB must lower with single_graveyard: true, got: {:#?}",
        gorger.triggered
    );

    let bear = vanilla_creature("Bear");
    let mut game = start_main1(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: gorger,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: bear,
            },
        ],
        vec![FloatingMana {
            player: ALICE,
            mana_type: ManaType::Black,
            amount: 6.into(),
        }],
    );

    let gorger_obj = obj(&game, 1);
    let alice_gy_obj = obj(&game, 2);
    let bob_gy1_obj = obj(&game, 3);
    let bob_gy2_obj = obj(&game, 4);

    game = advance(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: gorger_obj,
            payment: Some(pay(ManaType::Black, 6)),
        },
    );
    game = pass_priority(&game);
    game = pass_priority(&game);

    assert!(
        matches!(
            game.pending_decision().map(|d| d.frame()),
            Some(RuleFrame::TriggerTarget(_))
        ),
        "expected TriggerTarget frame, got {:?}",
        game.pending_decision()
    );

    // Split targets across Alice's graveyard and Bob's graveyard must be rejected.
    let split_err = try_reply_decision(
        &game,
        ALICE,
        DecisionReply::TriggerPermanentTargets(vec![
            TargetRef::Object(alice_gy_obj),
            TargetRef::Object(bob_gy1_obj),
        ]),
    )
    .expect_err("split targets across two graveyards must be rejected");
    assert_eq!(split_err, GameError::Effect(EffectError::IllegalTarget));

    // Two targets from the same graveyard (Bob's) must succeed.
    game = reply_decision(
        &game,
        ALICE,
        DecisionReply::TriggerPermanentTargets(vec![
            TargetRef::Object(bob_gy1_obj),
            TargetRef::Object(bob_gy2_obj),
        ]),
    );
    game = pass_priority(&game);
    game = pass_priority(&game);

    assert_eq!(card_zone(&game, 3), ObjectZone::Exile);
    assert_eq!(card_zone(&game, 4), ObjectZone::Exile);
    assert_eq!(card_zone(&game, 2), ObjectZone::Graveyard(ALICE));
}

#[test]
fn ebony_charm_mode2_enforces_single_graveyard_targets() {
    let charm = compile_single(
        "Ebony Charm",
        Some("{B}"),
        "Instant",
        "Choose one —\n• Target opponent loses 1 life and you gain 1 life.\n• Exile up to three target cards from a single graveyard.\n• Target creature gains fear until end of turn.",
        None,
    );
    let ProgramKind::Spell(spell) = &charm.kind else {
        panic!("expected spell program");
    };
    let modes = spell.modes.as_ref().expect("expected modal spell");
    assert!(
        matches!(
            *modes.additional[0].target,
            BodyTarget::Object {
                zone: TargetZone::AnyGraveyard {
                    opponents_only: false,
                    single_graveyard: true,
                },
                ..
            }
        ),
        "Ebony Charm mode 2 must have single_graveyard: true, got: {:#?}",
        modes.additional[0].target
    );

    let bear = vanilla_creature("Bear");
    let mut game = start_main1(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: charm,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: bear,
            },
        ],
        vec![FloatingMana {
            player: ALICE,
            mana_type: ManaType::Black,
            amount: 1.into(),
        }],
    );

    let charm_obj = obj(&game, 1);
    let alice_gy_obj = obj(&game, 2);
    let bob_gy1_obj = obj(&game, 3);
    let bob_gy2_obj = obj(&game, 4);

    // Split targets across Alice's and Bob's graveyards must be rejected.
    let split_payment = CastingPayment {
        modes: vec![CastMode {
            mode: 1,
            target: None,
            targets: vec![
                TargetRef::Object(alice_gy_obj),
                TargetRef::Object(bob_gy1_obj),
            ],
        }],
        ..CastingPayment::default()
    };
    let split_err = try_advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: charm_obj,
            target: None,
            payment: split_payment,
        },
    )
    .expect_err("Ebony Charm mode 2 must reject targets from two different graveyards");
    assert_eq!(split_err, GameError::Effect(EffectError::IllegalTarget));

    // Same-graveyard targets must succeed.
    let same_payment = CastingPayment {
        modes: vec![CastMode {
            mode: 1,
            target: None,
            targets: vec![
                TargetRef::Object(bob_gy1_obj),
                TargetRef::Object(bob_gy2_obj),
            ],
        }],
        ..CastingPayment::default()
    };
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: charm_obj,
            target: None,
            payment: same_payment,
        },
    );
    game = pass_priority(&game);
    game = pass_priority(&game);

    assert_eq!(card_zone(&game, 3), ObjectZone::Exile);
    assert_eq!(card_zone(&game, 4), ObjectZone::Exile);
    assert_eq!(card_zone(&game, 2), ObjectZone::Graveyard(ALICE));
}

#[test]
fn qutrub_forayer_modal_trigger_enforces_single_graveyard_targets() {
    let forayer = compile_single(
        "Qutrub Forayer",
        Some("{2}{B}"),
        "Creature — Zombie",
        "When this creature enters, choose one —\n• Target creature gets -2/-2 until end of turn.\n• Exile up to two target cards from a single graveyard.",
        Some(("2", "2")),
    );
    let trig = forayer.triggered.first().expect("expected ETB trigger");
    let modes = trig
        .body
        .triggered_modes()
        .expect("expected modal ETB trigger");
    assert!(
        matches!(
            *modes.options[1].target,
            BodyTarget::Object {
                zone: TargetZone::AnyGraveyard {
                    opponents_only: false,
                    single_graveyard: true,
                },
                ..
            }
        ),
        "Qutrub Forayer mode 2 must have single_graveyard: true, got: {:#?}",
        modes.options[1].target
    );

    let bear = vanilla_creature("Bear");
    let mut game = start_main1(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: forayer,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: bear,
            },
        ],
        vec![FloatingMana {
            player: ALICE,
            mana_type: ManaType::Black,
            amount: 3.into(),
        }],
    );

    let forayer_obj = obj(&game, 1);
    let alice_gy_obj = obj(&game, 2);
    let bob_gy1_obj = obj(&game, 3);
    let bob_gy2_obj = obj(&game, 4);

    game = advance(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: forayer_obj,
            payment: Some(pay(ManaType::Black, 3)),
        },
    );
    game = pass_priority(&game);
    game = pass_priority(&game);

    assert!(
        matches!(
            game.pending_decision().map(|d| d.frame()),
            Some(RuleFrame::TriggerTarget(_))
        ),
        "expected modal TriggerTarget frame, got {:?}",
        game.pending_decision()
    );

    // Split targets across two graveyards must be rejected.
    let split_err = try_reply_decision(
        &game,
        ALICE,
        DecisionReply::TriggerModes(vec![CastMode {
            mode: 1,
            target: None,
            targets: vec![
                TargetRef::Object(alice_gy_obj),
                TargetRef::Object(bob_gy1_obj),
            ],
        }]),
    )
    .expect_err("Qutrub Forayer mode 2 must reject targets from two different graveyards");
    assert_eq!(split_err, GameError::Effect(EffectError::IllegalTarget));

    // Same-graveyard targets must succeed.
    game = reply_decision(
        &game,
        ALICE,
        DecisionReply::TriggerModes(vec![CastMode {
            mode: 1,
            target: None,
            targets: vec![
                TargetRef::Object(bob_gy1_obj),
                TargetRef::Object(bob_gy2_obj),
            ],
        }]),
    );
    game = pass_priority(&game);
    game = pass_priority(&game);

    assert_eq!(card_zone(&game, 3), ObjectZone::Exile);
    assert_eq!(card_zone(&game, 4), ObjectZone::Exile);
    assert_eq!(card_zone(&game, 2), ObjectZone::Graveyard(ALICE));
}

#[test]
fn pestilent_cauldron_activated_ability_enforces_single_graveyard_targets() {
    let cauldron = compile_single(
        "Pestilent Cauldron",
        Some("{2}{B}"),
        "Artifact",
        "{4}, {T}: Exile four target cards from a single graveyard. Draw a card.",
        None,
    );
    let ability = cauldron
        .activated
        .first()
        .expect("expected activated ability");
    assert!(
        matches!(
            *ability.body.target,
            BodyTarget::Object {
                zone: TargetZone::AnyGraveyard {
                    opponents_only: false,
                    single_graveyard: true,
                },
                ..
            }
        ),
        "Pestilent Cauldron ability must have single_graveyard: true, got: {:#?}",
        ability.body.target
    );
    let ability_id: ActivatedAbilityId = ability.id;

    let bear = vanilla_creature("Bear");
    let mut game = start_main1(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: cauldron,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(5),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(6),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(7),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(8),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: bear,
            },
        ],
        vec![FloatingMana {
            player: ALICE,
            mana_type: ManaType::Black,
            amount: 4.into(),
        }],
    );

    let cauldron_obj = obj(&game, 1);
    let alice_gy1_obj = obj(&game, 2);
    let alice_gy2_obj = obj(&game, 3);
    let bob_gy1_obj = obj(&game, 4);
    let bob_gy2_obj = obj(&game, 5);
    let bob_gy3_obj = obj(&game, 6);
    let bob_gy4_obj = obj(&game, 7);

    // Split 2+2 across Alice and Bob must be rejected.
    let split_err = try_advance(
        &game,
        ALICE,
        GameCommand::ActivatePermanentTargets {
            source: cauldron_obj,
            ability: ability_id,
            targets: vec![
                TargetRef::Object(alice_gy1_obj),
                TargetRef::Object(alice_gy2_obj),
                TargetRef::Object(bob_gy1_obj),
                TargetRef::Object(bob_gy2_obj),
            ],
            payment: Some(pay(ManaType::Black, 4)),
        },
    )
    .expect_err("Pestilent Cauldron must reject split graveyard targets");
    assert_eq!(split_err, GameError::Effect(EffectError::IllegalTarget));

    // All four from Bob's graveyard must succeed.
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivatePermanentTargets {
            source: cauldron_obj,
            ability: ability_id,
            targets: vec![
                TargetRef::Object(bob_gy1_obj),
                TargetRef::Object(bob_gy2_obj),
                TargetRef::Object(bob_gy3_obj),
                TargetRef::Object(bob_gy4_obj),
            ],
            payment: Some(pay(ManaType::Black, 4)),
        },
    );
    game = pass_priority(&game);
    game = pass_priority(&game);

    assert_eq!(card_zone(&game, 4), ObjectZone::Exile);
    assert_eq!(card_zone(&game, 5), ObjectZone::Exile);
    assert_eq!(card_zone(&game, 6), ObjectZone::Exile);
    assert_eq!(card_zone(&game, 7), ObjectZone::Exile);
    assert_eq!(card_zone(&game, 2), ObjectZone::Graveyard(ALICE));
    assert_eq!(card_zone(&game, 8), ObjectZone::Hand(ALICE));
}

// ============================================================================
// Part 2: exile_replacement_wrong_subject
// ============================================================================

#[test]
fn halo_forager_and_quistis_trepe_attach_exile_replacement_to_cast_spell_not_ability_source() {
    let halo = compile_single(
        "Halo Forager",
        Some("{1}{U}{B}"),
        "Creature — Faerie Rogue",
        "Flying\nWhen Halo Forager enters, you may pay {X}. When you do, you may cast target instant or sorcery card with mana value X from a graveyard without paying its mana cost. If that spell would be put into a graveyard, exile it instead.",
        Some(("3", "1")),
    );
    for trig in &halo.triggered {
        assert!(
            !body_has_wrong_self_exile_replacement(&trig.body),
            "Halo Forager must NOT emit AbilitySource LeavesBattlefield ExileReplacement: {:#?}",
            trig.body
        );
    }
    assert!(
        halo.triggered
            .iter()
            .any(|t| body_has_cast_exile_on_gy(&t.body)),
        "Halo Forager must set exile_if_would_go_to_graveyard on its cast instruction: {:#?}",
        halo.triggered
    );

    let quistis = compile_single(
        "Quistis Trepe",
        Some("{2}{U}"),
        "Legendary Creature — Human Advisor",
        "When Quistis Trepe enters, you may cast target instant or sorcery card from a graveyard, and mana of any type can be spent to cast that spell. If that spell would be put into a graveyard, exile it instead.",
        Some(("2", "2")),
    );
    for trig in &quistis.triggered {
        assert!(
            !body_has_wrong_self_exile_replacement(&trig.body),
            "Quistis Trepe must NOT emit AbilitySource LeavesBattlefield ExileReplacement: {:#?}",
            trig.body
        );
    }
    assert!(
        quistis
            .triggered
            .iter()
            .any(|t| body_has_cast_exile_on_gy(&t.body)),
        "Quistis Trepe must set exile_if_would_go_to_graveyard on its play permission: {:#?}",
        quistis.triggered
    );
}

#[test]
fn dire_fleet_daredevil_exiles_cast_spell_on_resolution_instead_of_self() {
    let daredevil = compile_single(
        "Dire Fleet Daredevil",
        Some("{1}{R}"),
        "Creature — Human Pirate",
        "First strike\nWhen Dire Fleet Daredevil enters, exile target instant or sorcery card from an opponent's graveyard. You may cast it this turn, and mana of any type can be spent to cast that spell. If that spell would be put into a graveyard, exile it instead.",
        Some(("2", "1")),
    );
    for trig in &daredevil.triggered {
        assert!(
            !body_has_wrong_self_exile_replacement(&trig.body),
            "Dire Fleet Daredevil must NOT emit AbilitySource LeavesBattlefield ExileReplacement: {:#?}",
            trig.body
        );
    }
    assert!(
        daredevil
            .triggered
            .iter()
            .any(|t| body_has_cast_exile_on_gy(&t.body)),
        "Dire Fleet Daredevil must set exile_if_would_go_to_graveyard on its PlayPermission: {:#?}",
        daredevil.triggered
    );

    let bob_spell = simple_instant("Healing Spark");
    let mut game = start_main1(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: daredevil,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: bob_spell,
            },
        ],
        vec![
            FloatingMana {
                player: ALICE,
                mana_type: ManaType::Red,
                amount: 2.into(),
            },
            FloatingMana {
                player: ALICE,
                mana_type: ManaType::Blue,
                amount: 1.into(),
            },
        ],
    );

    let daredevil_obj = obj(&game, 1);
    let spell_gy_obj = obj(&game, 2);

    // Cast Dire Fleet Daredevil and let it enter the battlefield.
    game = advance(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: daredevil_obj,
            payment: Some(pay(ManaType::Red, 2)),
        },
    );
    game = pass_priority(&game);
    game = pass_priority(&game);

    // Choose Bob's instant in graveyard as the ETB target and resolve the trigger.
    game = reply_decision(
        &game,
        ALICE,
        DecisionReply::TriggerTarget(TargetRef::Object(spell_gy_obj)),
    );
    game = pass_priority(&game);
    game = pass_priority(&game);

    assert_eq!(card_zone(&game, 2), ObjectZone::Exile);
    let spell_exile_obj = obj(&game, 2);

    // Cast the exiled spell using Blue mana (mana of any type) targeting Alice.
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell_exile_obj,
            target: Some(TargetRef::Player(ALICE)),
            payment: CastingPayment {
                mana: Some(pay(ManaType::Blue, 1)),
                ..CastingPayment::default()
            },
        },
    );
    game = pass_priority(&game);
    game = pass_priority(&game);

    // The cast spell must be exiled instead of put into Bob's graveyard!
    assert_eq!(
        card_zone(&game, 2),
        ObjectZone::Exile,
        "spell cast via Dire Fleet Daredevil must be exiled instead of going to graveyard"
    );
}
