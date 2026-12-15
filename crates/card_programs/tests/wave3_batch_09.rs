//! End-to-end regression tests for Wave 3 Stage 3 CR bug batch `28_wave3_batch_09`.
//!
//! Compiles real Oracle texts through `spellwake-oracle-compiler` ->
//! `spellwake-card-programs` (`compile_custom_card`) -> live `GameState` execution,
//! verifying all 3 bug tags:
//! 1. `escalate_extra_costs_not_enforced_or_payable` (Collective Brutality, Collective Effort)
//! 2. `gift_mechanic_unimplemented_in_engine` (Scrapshooter, Perch Protection, token gift)
//! 3. `graveyard_ability_extra_cost_unactivatable` (Jarad, Golgari Lich Lord, Otharri, Suns' Glory)

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardCompiled, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{RulesInteger, creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    activated::SourceCost,
    combat::CombatRules,
    effects::{DecisionReply, EffectError, Program, SeedCard},
    game::{GameCommand, GameContext, GameError, GameId, GameInput, GameState, RuleFrame},
    mana::{
        CastMode, CastResource, CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType,
    },
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::GiftKind,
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

fn start_game(
    active: SeatId,
    mut cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
) -> GameState {
    let next_id = cards
        .iter()
        .map(|c| c.card.0)
        .max()
        .unwrap_or(0)
        .saturating_add(100);
    for i in 0..6 {
        cards.push(seed(
            next_id + i,
            ALICE,
            ObjectDestination::LibraryBottom,
            Program::creature(None, 1.into(), 1.into(), Default::default()),
        ));
        cards.push(seed(
            next_id + 100 + i,
            BOB,
            ObjectDestination::LibraryBottom,
            Program::creature(None, 1.into(), 1.into(), Default::default()),
        ));
    }
    let vocab = load_vocab();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "release".into(),
        vocab.rules_revision().into(),
        "catalogue".into(),
        "programs".into(),
        "wave3-batch-09-e2e".into(),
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
        GameId(9309),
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
        .map(|out| out.into_state())
}

fn submit(state: &GameState, actor: SeatId, command: GameCommand) -> GameState {
    try_submit(state, actor, command.clone()).unwrap_or_else(|e| {
        panic!(
            "command {command:?} by {actor:?} failed: {e:?} (phase={:?}, pending={:?})",
            state.execution().window().phase(),
            state.pending_decision()
        )
    })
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

fn reply_decision(state: &GameState, actor: SeatId, choice: DecisionReply) -> GameState {
    let decision = state.pending_decision().expect("pending decision").id();
    submit(state, actor, GameCommand::Reply { decision, choice })
}

fn resolve_all(mut state: GameState) -> GameState {
    for _ in 0..80 {
        if let Some(pending) = state.pending_decision() {
            let chooser = pending.chooser();
            let reply = match pending.frame() {
                RuleFrame::TimestampOrder(order) => {
                    let ids = order.members().iter().map(|m| m.member).collect();
                    DecisionReply::TimestampOrder(ids)
                }
                RuleFrame::Triggers(order) => {
                    DecisionReply::OrderTriggers(order.instances().to_vec())
                }
                RuleFrame::TriggerTarget(frame) => {
                    let target = frame
                        .domain()
                        .first()
                        .copied()
                        .expect("legal trigger target");
                    DecisionReply::TriggerTarget(target)
                }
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

// =========================================================================
// Tag 1: escalate_extra_costs_not_enforced_or_payable
// =========================================================================

#[test]
fn collective_brutality_enforces_and_accepts_escalate_discard_costs() {
    let brutality = compile_program(
        "Collective Brutality",
        Some("{1}{B}"),
        "Sorcery",
        "Escalate—Discard a card. (Pay this cost for each mode chosen beyond the first.)\n\
         Choose one or more —\n\
         • Target opponent reveals their hand. You choose an instant or sorcery card from it. That player discards that card.\n\
         • Target creature gets -2/-2 until end of turn.\n\
         • Target opponent loses 2 life and you gain 2 life.",
        None,
    );
    let filler_a = compile_program(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );
    let filler_b = compile_program(
        "Runeclaw Bear",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );
    let bob_giant = compile_program(
        "Hill Giant",
        Some("{3}{R}"),
        "Creature — Giant",
        "",
        Some(("3", "3")),
    );

    let state = start_game(
        ALICE,
        vec![
            seed(1, ALICE, ObjectDestination::Hand, brutality),
            seed(2, ALICE, ObjectDestination::Hand, filler_a),
            seed(3, ALICE, ObjectDestination::Hand, filler_b),
            seed(4, BOB, bf(BOB), bob_giant),
        ],
        &[(ALICE, ManaType::Black, 2)],
    );

    let spell_id = obj(&state, 1);
    let discard_1 = obj(&state, 2);
    let discard_2 = obj(&state, 3);
    let giant_id = obj(&state, 4);

    let three_modes = vec![
        CastMode {
            mode: 0,
            target: Some(TargetRef::Player(BOB)),
            targets: vec![],
        },
        CastMode {
            mode: 1,
            target: Some(TargetRef::Object(giant_id)),
            targets: vec![],
        },
        CastMode {
            mode: 2,
            target: Some(TargetRef::Player(BOB)),
            targets: vec![],
        },
    ];

    // 1. Casting all 3 modes with 0 discards MUST be rejected (CR 702.120a).
    let err_zero = try_submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell_id,
            target: None,
            payment: CastingPayment {
                modes: three_modes.clone(),
                mana: Some(pay(&[(ManaType::Black, 2)])),
                ..Default::default()
            },
        },
    )
    .expect_err("3 modes with 0 discards must fail");
    assert_eq!(
        err_zero,
        GameError::Effect(EffectError::InvalidCastResource)
    );

    // 2. Casting all 3 modes with only 1 discard MUST also be rejected.
    let err_one = try_submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell_id,
            target: None,
            payment: CastingPayment {
                modes: three_modes.clone(),
                mana: Some(pay(&[(ManaType::Black, 2)])),
                objects: vec![CastResource::ExtraCost(discard_1)],
                ..Default::default()
            },
        },
    )
    .expect_err("3 modes with only 1 discard must fail");
    assert_eq!(err_one, GameError::Effect(EffectError::InvalidCastResource));

    // 3. Casting 1 mode with an unrequested ExtraCost discard MUST be rejected.
    let err_extra = try_submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell_id,
            target: None,
            payment: CastingPayment {
                modes: vec![CastMode {
                    mode: 2,
                    target: Some(TargetRef::Player(BOB)),
                    targets: vec![],
                }],
                mana: Some(pay(&[(ManaType::Black, 2)])),
                objects: vec![CastResource::ExtraCost(discard_1)],
                ..Default::default()
            },
        },
    )
    .expect_err("1 mode with unrequested extra discard must fail");
    assert_eq!(
        err_extra,
        GameError::Effect(EffectError::InvalidCastResource)
    );

    // 4. Casting all 3 modes with 2 CastResource::ExtraCost hand cards MUST succeed!
    let cast = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell_id,
            target: None,
            payment: CastingPayment {
                modes: three_modes,
                mana: Some(pay(&[(ManaType::Black, 2)])),
                objects: vec![
                    CastResource::ExtraCost(discard_1),
                    CastResource::ExtraCost(discard_2),
                ],
                ..Default::default()
            },
        },
    );

    assert_eq!(card_zone(&cast, 2), ObjectZone::Graveyard(ALICE));
    assert_eq!(card_zone(&cast, 3), ObjectZone::Graveyard(ALICE));

    let resolved = resolve_all(cast);
    assert_eq!(
        resolved.execution().life_total(ALICE),
        Some(&RulesInteger::from(22))
    );
    assert_eq!(
        resolved.execution().life_total(BOB),
        Some(&RulesInteger::from(18))
    );
    assert_eq!(pt_of(&resolved, obj(&resolved, 4)), (1.into(), 1.into()));
}

#[test]
fn collective_effort_enforces_and_accepts_escalate_tap_creature_costs() {
    let effort = compile_program(
        "Collective Effort",
        Some("{1}{W}{W}"),
        "Sorcery",
        "Escalate—Tap an untapped creature you control. (Pay this cost for each mode chosen beyond the first.)\n\
         Choose one or more —\n\
         • Destroy target creature with power 4 or greater.\n\
         • Destroy target enchantment.\n\
         • Put a +1/+1 counter on each creature target player controls.",
        None,
    );
    let soldier_1 = compile_program(
        "Savannah Lions",
        Some("{W}"),
        "Creature — Cat",
        "",
        Some(("2", "1")),
    );
    let soldier_2 = compile_program(
        "Squire",
        Some("{1}{W}"),
        "Creature — Human Soldier",
        "",
        Some(("1", "2")),
    );
    let bob_fatty = compile_program(
        "Craw Wurm",
        Some("{4}{G}{G}"),
        "Creature — Wurm",
        "",
        Some(("6", "4")),
    );
    let bob_ench = compile_program(
        "Glorious Anthem",
        Some("{1}{W}{W}"),
        "Enchantment",
        "",
        None,
    );

    // 1. With 0 creatures controlled, casting 3 modes MUST be rejected.
    let state_empty = start_game(
        ALICE,
        vec![
            seed(1, ALICE, ObjectDestination::Hand, effort.clone()),
            seed(4, BOB, bf(BOB), bob_fatty.clone()),
            seed(5, BOB, bf(BOB), bob_ench.clone()),
        ],
        &[(ALICE, ManaType::White, 3)],
    );
    let empty_modes = vec![
        CastMode {
            mode: 0,
            target: Some(TargetRef::Object(obj(&state_empty, 4))),
            targets: vec![],
        },
        CastMode {
            mode: 1,
            target: Some(TargetRef::Object(obj(&state_empty, 5))),
            targets: vec![],
        },
        CastMode {
            mode: 2,
            target: Some(TargetRef::Player(ALICE)),
            targets: vec![],
        },
    ];
    let err_no_creatures = try_submit(
        &state_empty,
        ALICE,
        GameCommand::CastWithResources {
            spell: obj(&state_empty, 1),
            target: None,
            payment: CastingPayment {
                modes: empty_modes,
                mana: Some(pay(&[(ManaType::White, 3)])),
                ..Default::default()
            },
        },
    )
    .expect_err("3 modes with 0 creatures tapped must fail");
    assert_eq!(
        err_no_creatures,
        GameError::Effect(EffectError::InvalidCastResource)
    );

    // 2. With 2 untapped creatures controlled by Alice, tapping both pays for 3 modes!
    let state = start_game(
        ALICE,
        vec![
            seed(1, ALICE, ObjectDestination::Hand, effort),
            seed(2, ALICE, bf(ALICE), soldier_1),
            seed(3, ALICE, bf(ALICE), soldier_2),
            seed(4, BOB, bf(BOB), bob_fatty),
            seed(5, BOB, bf(BOB), bob_ench),
        ],
        &[(ALICE, ManaType::White, 3)],
    );
    let c1 = obj(&state, 2);
    let c2 = obj(&state, 3);
    let modes = vec![
        CastMode {
            mode: 0,
            target: Some(TargetRef::Object(obj(&state, 4))),
            targets: vec![],
        },
        CastMode {
            mode: 1,
            target: Some(TargetRef::Object(obj(&state, 5))),
            targets: vec![],
        },
        CastMode {
            mode: 2,
            target: Some(TargetRef::Player(ALICE)),
            targets: vec![],
        },
    ];
    let cast = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: obj(&state, 1),
            target: None,
            payment: CastingPayment {
                modes,
                mana: Some(pay(&[(ManaType::White, 3)])),
                objects: vec![CastResource::ExtraCost(c1), CastResource::ExtraCost(c2)],
                ..Default::default()
            },
        },
    );

    assert_eq!(
        cast.execution()
            .window()
            .cards()
            .get(c1)
            .and_then(|o| o.tapped()),
        Some(true)
    );
    assert_eq!(
        cast.execution()
            .window()
            .cards()
            .get(c2)
            .and_then(|o| o.tapped()),
        Some(true)
    );

    let resolved = resolve_all(cast);
    assert_eq!(card_zone(&resolved, 4), ObjectZone::Graveyard(BOB));
    assert_eq!(card_zone(&resolved, 5), ObjectZone::Graveyard(BOB));
}

// =========================================================================
// Tag 2: gift_mechanic_unimplemented_in_engine
// =========================================================================

#[test]
fn scrapshooter_gift_card_draws_for_opponent_and_triggers_etb_destroy() {
    let scrapshooter = compile_program(
        "Scrapshooter",
        Some("{1}{G}{G}"),
        "Creature — Raccoon Archer",
        "Gift a card (You may promise an opponent a gift as you cast this spell. If you do, when it enters, they draw a card.)\n\
         Reach\n\
         When this creature enters, if the gift was promised, destroy target artifact or enchantment an opponent controls.",
        Some(("4", "4")),
    );
    assert_eq!(scrapshooter.gift, Some(GiftKind::Card));

    let bob_artifact = compile_program("Sol Ring", Some("{1}"), "Artifact", "", None);
    let vanilla = compile_program(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );

    let state = start_game(
        ALICE,
        vec![
            seed(1, ALICE, ObjectDestination::Hand, scrapshooter),
            seed(2, ALICE, ObjectDestination::Hand, vanilla),
            seed(3, BOB, bf(BOB), bob_artifact),
        ],
        &[(ALICE, ManaType::Green, 5)],
    );

    // 1. Promising a gift to yourself MUST be rejected.
    let err_self = try_submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: obj(&state, 1),
            target: None,
            payment: CastingPayment {
                mana: Some(pay(&[(ManaType::Green, 3)])),
                gift_recipient: Some(ALICE),
                ..Default::default()
            },
        },
    )
    .expect_err("cannot promise gift to self");
    assert_eq!(
        err_self,
        GameError::Effect(EffectError::InvalidCastResource)
    );

    // 2. Promising a gift on a spell without Gift MUST be rejected.
    let err_no_gift = try_submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: obj(&state, 2),
            target: None,
            payment: CastingPayment {
                mana: Some(pay(&[(ManaType::Green, 2)])),
                gift_recipient: Some(BOB),
                ..Default::default()
            },
        },
    )
    .expect_err("cannot promise gift on non-gift spell");
    assert_eq!(
        err_no_gift,
        GameError::Effect(EffectError::InvalidCastResource)
    );

    // 3. Casting Scrapshooter WITHOUT promising a gift: Bob draws 0, artifact survives.
    let bob_hand_before = state
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Hand(BOB))
        .count();
    let cast_no_gift = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: obj(&state, 1),
            target: None,
            payment: CastingPayment {
                mana: Some(pay(&[(ManaType::Green, 3)])),
                ..Default::default()
            },
        },
    );
    let resolved_no_gift = resolve_all(cast_no_gift);
    let bob_hand_no_gift = resolved_no_gift
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Hand(BOB))
        .count();
    assert_eq!(
        bob_hand_no_gift, bob_hand_before,
        "Bob must not draw without gift"
    );
    assert_eq!(card_zone(&resolved_no_gift, 3), ObjectZone::Battlefield);

    // 4. Casting Scrapshooter WITH gift promised to BOB:
    //    Bob draws 1 card AND Scrapshooter's ETB destroys Bob's artifact!
    let cast_with_gift = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: obj(&state, 1),
            target: None,
            payment: CastingPayment {
                mana: Some(pay(&[(ManaType::Green, 3)])),
                gift_recipient: Some(BOB),
                ..Default::default()
            },
        },
    );
    let resolved_with_gift = resolve_all(cast_with_gift);
    let bob_hand_after = resolved_with_gift
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Hand(BOB))
        .count();
    assert_eq!(
        bob_hand_after,
        bob_hand_before + 1,
        "Bob must draw 1 card from promised Gift a card"
    );
    assert_eq!(
        card_zone(&resolved_with_gift, 3),
        ObjectZone::Graveyard(BOB),
        "Scrapshooter's ETB must destroy Bob's artifact when gift was promised"
    );
}

#[test]
fn perch_protection_gift_extra_turn_grants_turn_and_executes_promised_branch() {
    let perch = compile_program(
        "Perch Protection",
        Some("{4}{W}{W}"),
        "Instant",
        "Gift an extra turn (You may promise an opponent a gift as you cast this spell. If you do, they take an extra turn after this one.)\n\
         Create four 2/2 blue Bird creature tokens with flying.\n\
         If the gift was promised, all permanents you control phase out, and until your next turn, your life total can't change and you gain protection from everything.",
        None,
    );
    assert_eq!(perch.gift, Some(GiftKind::ExtraTurn));

    let alice_bear = compile_program(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );

    let state = start_game(
        ALICE,
        vec![
            seed(1, ALICE, ObjectDestination::Hand, perch),
            seed(2, ALICE, bf(ALICE), alice_bear),
        ],
        &[(ALICE, ManaType::White, 6)],
    );

    // 1. Cast without gift: 4 Birds created, Alice's Bear does NOT phase out, no extra turn queued.
    let cast_no_gift = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: obj(&state, 1),
            target: None,
            payment: CastingPayment {
                mana: Some(pay(&[(ManaType::White, 6)])),
                ..Default::default()
            },
        },
    );
    let resolved_no_gift = resolve_all(cast_no_gift);
    let birds_no_gift = resolved_no_gift
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Battlefield && o.card_id().is_none())
        .count();
    assert_eq!(birds_no_gift, 4, "must create 4 Bird tokens without gift");
    assert_eq!(
        resolved_no_gift
            .execution()
            .window()
            .cards()
            .phased_out_under(obj(&resolved_no_gift, 2)),
        None,
        "Alice's permanents must NOT phase out when gift is not promised"
    );

    // 2. Cast WITH gift promised to BOB:
    //    - Bob receives a queued extra turn (so turns 3 AND 4 are both Bob's turns!)
    //    - 4 Bird tokens are created
    //    - "If the gift was promised" branch runs -> all permanents Alice controls phase out!
    let cast_with_gift = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: obj(&state, 1),
            target: None,
            payment: CastingPayment {
                mana: Some(pay(&[(ManaType::White, 6)])),
                gift_recipient: Some(BOB),
                ..Default::default()
            },
        },
    );
    let resolved_with_gift = resolve_all(cast_with_gift);
    assert_eq!(
        resolved_with_gift
            .execution()
            .window()
            .cards()
            .phased_out_under(obj(&resolved_with_gift, 2)),
        Some(ALICE),
        "Alice's permanents must phase out when gift was promised"
    );
    // Advance from Alice's turn 2 to turn 3 (Bob's extra turn) and then to turn 4 (Bob's regular turn).
    let mut cur = resolved_with_gift;
    let mut turn3_active = None;
    let mut turn4_active = None;
    for _ in 0..200 {
        let turn_num = cur.turn().expect("turn").position().number;
        if turn_num == 3 && turn3_active.is_none() {
            turn3_active = Some(cur.execution().window().active_player());
        }
        if turn_num == 4 {
            turn4_active = Some(cur.execution().window().active_player());
            break;
        }
        let holder = priority_holder(&cur);
        cur = submit(&cur, holder, GameCommand::Pass);
    }
    assert_eq!(turn3_active, Some(BOB), "Turn 3 must be Bob's extra turn");
    assert_eq!(
        turn4_active,
        Some(BOB),
        "Turn 4 must still be Bob's regular turn after Bob's extra turn"
    );
}

#[test]
fn gift_tapped_fish_creates_tapped_blue_fish_for_opponent() {
    let spell = compile_program(
        "Long River's Pull",
        Some("{U}{U}"),
        "Instant",
        "Gift a tapped Fish (You may promise an opponent a gift as you cast this spell. If you do, they create a tapped 1/1 blue Fish creature token before its other effects.)\n\
         Draw a card.",
        None,
    );
    assert_eq!(spell.gift, Some(GiftKind::TappedFish));

    let state = start_game(
        ALICE,
        vec![seed(1, ALICE, ObjectDestination::Hand, spell)],
        &[(ALICE, ManaType::Blue, 2)],
    );

    let cast = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: obj(&state, 1),
            target: None,
            payment: CastingPayment {
                mana: Some(pay(&[(ManaType::Blue, 2)])),
                gift_recipient: Some(BOB),
                ..Default::default()
            },
        },
    );
    let resolved = resolve_all(cast);
    let bob_tokens: Vec<_> = resolved
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| {
            o.zone() == ObjectZone::Battlefield
                && o.card_id().is_none()
                && o.controller() == Some(BOB)
        })
        .collect();
    assert_eq!(bob_tokens.len(), 1, "Bob must receive 1 Fish token");
    assert_eq!(
        bob_tokens[0].tapped(),
        Some(true),
        "Fish token must enter tapped"
    );
}

// =========================================================================
// Tag 3: graveyard_ability_extra_cost_unactivatable
// =========================================================================

#[test]
fn jarad_graveyard_return_ability_activatable_with_cost_objects() {
    let jarad = compile_program(
        "Jarad, Golgari Lich Lord",
        Some("{B}{B}{G}{G}"),
        "Legendary Creature — Zombie Elf",
        "Jarad, Golgari Lich Lord gets +1/+1 for each creature card in your graveyard.\n\
         {1}{B}{G}, Sacrifice another creature: Each opponent loses life equal to the sacrificed creature's power.\n\
         Sacrifice a Swamp and a Forest: Return this card from your graveyard to your hand.",
        Some(("2", "2")),
    );
    let gy_ability_id = jarad
        .activated
        .iter()
        .find(|a| matches!(a.source_cost, SourceCost::GraveyardSelf { .. }))
        .map(|a| a.id)
        .expect("Jarad must have a GraveyardSelf activated ability");

    let swamp = compile_program("Swamp", None, "Basic Land — Swamp", "", None);
    let forest = compile_program("Forest", None, "Basic Land — Forest", "", None);

    let state = start_game(
        ALICE,
        vec![
            seed(1, ALICE, ObjectDestination::Graveyard, jarad),
            seed(2, ALICE, bf(ALICE), swamp),
            seed(3, ALICE, bf(ALICE), forest),
        ],
        &[],
    );
    let jarad_id = obj(&state, 1);
    let swamp_id = obj(&state, 2);
    let forest_id = obj(&state, 3);

    // 1. Untargeted activation without sacrificing Swamp + Forest MUST fail.
    let err = try_submit(
        &state,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: jarad_id,
            ability: gy_ability_id,
            payment: None,
        },
    )
    .expect_err("Jarad graveyard ability without cost objects must fail");
    assert_eq!(err, GameError::Effect(EffectError::InvalidCastResource));

    // 2. ActivateWithCostObjects supplying Swamp and Forest MUST succeed and return Jarad to hand!
    let activated = submit(
        &state,
        ALICE,
        GameCommand::ActivateWithCostObjects {
            source: jarad_id,
            ability: gy_ability_id,
            granting_effect: None,
            target: None,
            objects: vec![swamp_id, forest_id],
            payment: None,
        },
    );

    assert_eq!(card_zone(&activated, 2), ObjectZone::Graveyard(ALICE));
    assert_eq!(card_zone(&activated, 3), ObjectZone::Graveyard(ALICE));

    let resolved = resolve_all(activated);
    assert_eq!(card_zone(&resolved, 1), ObjectZone::Hand(ALICE));
}

#[test]
fn otharri_graveyard_return_ability_activatable_with_tap_rebel_cost() {
    let otharri = compile_program(
        "Otharri, Suns' Glory",
        Some("{3}{R}{W}"),
        "Legendary Creature — Phoenix",
        "Flying, lifelink, haste\n\
         Whenever Otharri, Suns' Glory attacks, you get an experience counter. Then create a 2/2 red Rebel creature token that's tapped and attacking for each experience counter you have.\n\
         {2}{R}{W}, Tap an untapped Rebel you control: Return this card from your graveyard to the battlefield tapped.",
        Some(("3", "3")),
    );
    let gy_ability_id = otharri
        .activated
        .iter()
        .find(|a| matches!(a.source_cost, SourceCost::GraveyardSelf { .. }))
        .map(|a| a.id)
        .expect("Otharri must have a GraveyardSelf activated ability");

    let rebel = compile_program(
        "Defiant Falcon",
        Some("{1}{W}"),
        "Creature — Bird Rebel",
        "",
        Some(("1", "1")),
    );

    let state = start_game(
        ALICE,
        vec![
            seed(1, ALICE, ObjectDestination::Graveyard, otharri),
            seed(2, ALICE, bf(ALICE), rebel),
        ],
        &[(ALICE, ManaType::Red, 2), (ALICE, ManaType::White, 2)],
    );

    let otharri_id = obj(&state, 1);
    let rebel_id = obj(&state, 2);

    // 1. Untargeted activation without tapping a Rebel MUST fail.
    let err = try_submit(
        &state,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: otharri_id,
            ability: gy_ability_id,
            payment: Some(pay(&[(ManaType::Red, 2), (ManaType::White, 2)])),
        },
    )
    .expect_err("Otharri graveyard ability without tapping a Rebel must fail");
    assert_eq!(err, GameError::Effect(EffectError::InvalidCastResource));

    // 2. ActivateWithCostObjects tapping the Rebel MUST succeed and return Otharri tapped!
    let activated = submit(
        &state,
        ALICE,
        GameCommand::ActivateWithCostObjects {
            source: otharri_id,
            ability: gy_ability_id,
            granting_effect: None,
            target: None,
            objects: vec![rebel_id],
            payment: Some(pay(&[(ManaType::Red, 2), (ManaType::White, 2)])),
        },
    );

    assert_eq!(
        activated
            .execution()
            .window()
            .cards()
            .get(rebel_id)
            .and_then(|o| o.tapped()),
        Some(true),
        "Rebel must be tapped to pay the extra cost"
    );

    let resolved = resolve_all(activated);
    assert_eq!(card_zone(&resolved, 1), ObjectZone::Battlefield);
    assert_eq!(
        resolved
            .execution()
            .window()
            .cards()
            .get(obj(&resolved, 1))
            .and_then(|o| o.tapped()),
        Some(true),
        "Otharri must enter the battlefield tapped"
    );
}

#[test]
fn nocturnal_hunger_gift_promised_relocates_branch_jump_and_skips_life_loss() {
    let hunger = compile_program(
        "Nocturnal Hunger",
        Some("{2}{B}"),
        "Instant",
        "Gift a Food (You may promise an opponent a gift as you cast this spell. If you do, they create a Food token before its other effects.)\n\
         Destroy target creature. If the gift wasn't promised, you lose 2 life.",
        None,
    );
    assert_eq!(hunger.gift, Some(GiftKind::Food));

    let bob_bear = compile_program(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );

    let state = start_game(
        ALICE,
        vec![
            seed(1, ALICE, ObjectDestination::Hand, hunger),
            seed(2, BOB, bf(BOB), bob_bear),
        ],
        &[(ALICE, ManaType::Black, 3)],
    );

    // 1. Cast WITHOUT gift: Bob's creature dies, Bob gets 0 Food, Alice loses 2 life (20 -> 18).
    let cast_no_gift = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: obj(&state, 1),
            target: Some(TargetRef::Object(obj(&state, 2))),
            payment: CastingPayment {
                mana: Some(pay(&[(ManaType::Black, 3)])),
                ..Default::default()
            },
        },
    );
    let resolved_no_gift = resolve_all(cast_no_gift);
    assert_eq!(card_zone(&resolved_no_gift, 2), ObjectZone::Graveyard(BOB));
    assert_eq!(
        resolved_no_gift.execution().life_total(ALICE),
        Some(&RulesInteger::from(18)),
        "Alice must lose 2 life when gift wasn't promised"
    );

    // 2. Cast WITH gift promised to BOB:
    //    CR 702.174c prepends deliver_gift and MUST relocate absolute BranchCondition/Jump
    //    destinations so "If the gift wasn't promised, you lose 2 life" is cleanly skipped!
    let cast_with_gift = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: obj(&state, 1),
            target: Some(TargetRef::Object(obj(&state, 2))),
            payment: CastingPayment {
                mana: Some(pay(&[(ManaType::Black, 3)])),
                gift_recipient: Some(BOB),
                ..Default::default()
            },
        },
    );
    let resolved_with_gift = resolve_all(cast_with_gift);
    assert_eq!(
        card_zone(&resolved_with_gift, 2),
        ObjectZone::Graveyard(BOB)
    );
    assert_eq!(
        resolved_with_gift.execution().life_total(ALICE),
        Some(&RulesInteger::from(20)),
        "Alice must NOT lose 2 life when gift was promised (jump destination must be shifted)"
    );
    let bob_tokens = resolved_with_gift
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| {
            o.zone() == ObjectZone::Battlefield
                && o.controller() == Some(BOB)
                && o.card_id().is_none()
        })
        .count();
    assert_eq!(
        bob_tokens, 1,
        "Bob must receive 1 Food token from Gift a Food"
    );
}
