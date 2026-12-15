//! End-to-end regression tests for Wave 4 batch `39_wave4_batch_05`:
//! 1. `delayed_trigger_global_tag_collision`:
//!    - Purphoros's Intervention + Clockwork Vorrac (EndCombat delayed trigger on Clockwork Vorrac
//!      must not clear Purphoros's Intervention's Elemental token delayed-sacrifice tag, CR 603.7c)
//! 2. `delayed_trigger_shared_static_tag_collides`:
//!    - Manaform Hellkite (casting an Instant in response to Turn 1 End-step delayed exile trigger
//!      creates Token B for Turn 2 End step; resolving Turn 1 trigger must exile ONLY Token A, CR 513.2)
//!    - Treacherous Urge (casting a second Treacherous Urge in response to Turn 1 End-step delayed
//!      sacrifice trigger steals Bear B for Turn 2 End step; resolving Turn 1 trigger must sacrifice
//!      ONLY Bear A, CR 513.2)
//! 3. `dies_damaged_by_source_wrong_grouping`:
//!    - Repentant Vampire (double-blocked by two 1/1 Flyers dying simultaneously stacks 2 triggers
//!      and puts 2 +1/+1 counters on Repentant Vampire, CR 603.2c)
//!    - Vampiric Dragon (pings two 2/2 creatures, then Pyroclasm kills both simultaneously; stacks
//!      2 triggers and puts 2 +1/+1 counters on Vampiric Dragon, CR 603.2c)

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    combat::{
        AttackDeclaration, BlockDeclaration, CombatDamageAssignment, CombatDecision, CombatRules,
    },
    damage::DamageRecipient,
    effects::{CounterKind, DecisionReply, OptionalEffectChoice, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    land::BasicLandType,
    mana::{
        CastMode, CastingPayment, FloatingMana, ManaAbilityRef, ManaPayment, ManaSpend, ManaType,
    },
    object_identity::{CardId, GameObject, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::Program,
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

fn forest_program() -> Program {
    compile_single("Forest", None, "Basic Land — Forest", "", None)
}

fn start_game(mut cards: Vec<SeedCard>, mana: &[(SeatId, ManaType, i64)]) -> GameState {
    let filler = forest_program();
    let mut next_id = 9000u64;
    for owner in [ALICE, BOB] {
        for _ in 0..10 {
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
        "wave4-batch-05-e2e".into(),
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
        GameId(4005),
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

fn pass_until_empty_stack(mut state: GameState) -> GameState {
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
                RuleFrame::OptionalEffect(_) => {
                    state = reply(
                        &state,
                        DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
                    );
                    continue;
                }
                other => panic!("unexpected decision in pass_until_empty_stack: {other:?}"),
            }
        }
        if state.execution().window().entries().is_empty() {
            return state;
        }
        state = pass(&state);
    }
    assert!(
        state.execution().window().entries().is_empty(),
        "stack should be empty, got {:?}",
        state.execution().window().entries()
    );
    state
}

fn advance_to_turn_step(mut state: GameState, target_turn: u64, target_step: Step) -> GameState {
    for _ in 0..240 {
        let pos = state.turn().expect("turn state").position();
        if pos.number == target_turn && pos.step == target_step {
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

fn advance_to_attackers_prompt_for(mut state: GameState, attacker_seat: SeatId) -> GameState {
    for _ in 0..120 {
        if let Some(decision) = state.pending_decision() {
            match decision.frame() {
                RuleFrame::Combat(CombatDecision::Attackers(_))
                    if decision.chooser() == attacker_seat =>
                {
                    return state;
                }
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
                other => panic!("unexpected decision while advancing to attackers: {other:?}"),
            }
            continue;
        }
        state = pass(&state);
    }
    panic!("never reached attackers prompt for {attacker_seat:?}");
}

fn object_of_card(state: &GameState, card: u64) -> GameObject {
    state
        .execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.card_id() == Some(CardId(card)))
        .unwrap_or_else(|| panic!("missing CardId({card})"))
        .clone()
}

fn obj_id(state: &GameState, card: u64) -> ObjectId {
    object_of_card(state, card).id()
}

fn card_zone(state: &GameState, card: u64) -> ObjectZone {
    object_of_card(state, card).zone()
}

fn battlefield_tokens(state: &GameState) -> Vec<ObjectId> {
    state
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Battlefield && o.card_id().is_none())
        .map(GameObject::id)
        .collect()
}

/// Tag 1: `delayed_trigger_global_tag_collision`
/// Purphoros's Intervention (Mode 1, End step sacrifice) + Clockwork Vorrac (EndCombat counter
/// removal). Clockwork Vorrac's EndCombat trigger MUST NOT clear Purphoros's Intervention's
/// delayed tag; the Elemental token MUST still be sacrificed at the beginning of the End step
/// (CR 603.7c).
#[test]
fn delayed_trigger_global_tag_collision_purphoros_and_clockwork_vorrac() {
    let purphoros = compile_single(
        "Purphoros's Intervention",
        Some("{X}{R}"),
        "Sorcery",
        "Choose one —\n• Create an X/1 red Elemental creature token with trample and haste. Sacrifice it at the beginning of the next end step.\n• Purphoros's Intervention deals twice X damage to target creature or planeswalker.",
        None,
    );
    let vorrac = compile_single(
        "Clockwork Vorrac",
        Some("{5}"),
        "Artifact Creature — Boar Beast",
        "Trample\nClockwork Vorrac enters with four +1/+1 counters on it.\nWhenever Clockwork Vorrac attacks or blocks, remove a +1/+1 counter from it at end of combat.\n{T}: Put a +1/+1 counter on Clockwork Vorrac. Activate only as a sorcery.",
        Some(("0", "0")),
    );

    // Seed Clockwork Vorrac in hand so we cast it on Turn 1 (entering with four +1/+1 counters),
    // then on Turn 3 (no summoning sickness) cast Purphoros's Intervention and attack with Vorrac!
    let mut state = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: purphoros,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: vorrac,
            },
            SeedCard {
                card: CardId(10),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: compile_single("Mountain", None, "Basic Land — Mountain", "", None),
            },
            SeedCard {
                card: CardId(11),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: compile_single("Mountain", None, "Basic Land — Mountain", "", None),
            },
            SeedCard {
                card: CardId(12),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: compile_single("Mountain", None, "Basic Land — Mountain", "", None),
            },
            SeedCard {
                card: CardId(13),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: compile_single("Mountain", None, "Basic Land — Mountain", "", None),
            },
        ],
        &[(ALICE, ManaType::Red, 5)],
    );

    // Cast Clockwork Vorrac on Turn 1 so its "enters with four +1/+1 counters" replacement runs.
    let vorrac_hand = obj_id(&state, 2);
    state = submit(
        &state,
        ALICE,
        GameCommand::CastUntargeted {
            spell: vorrac_hand,
            payment: pay_mana(&[(ManaType::Red, 5)]),
        },
    );
    state = pass_until_empty_stack(state);
    let vorrac_id = obj_id(&state, 2);
    assert_eq!(
        state
            .execution()
            .counters_of_kind(vorrac_id, CounterKind::PlusOne),
        4.into(),
        "Clockwork Vorrac must enter with four +1/+1 counters"
    );

    // Advance to Turn 3 PrecombatMain (Alice's next turn, Vorrac has no summoning sickness).
    state = advance_to_turn_step(state, 3, Step::PrecombatMain);

    // Tap 4 Mountains for {R}{R}{R}{R} and cast Purphoros's Intervention (Mode 0, X = 3).
    for c in 10..=13u64 {
        let m_id = obj_id(&state, c);
        state = submit(
            &state,
            ALICE,
            GameCommand::ActivateMana {
                source: m_id,
                ability: ManaAbilityRef::BasicLand(BasicLandType::Mountain),
            },
        );
    }
    let purphoros_id = obj_id(&state, 1);
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: purphoros_id,
            target: None,
            payment: CastingPayment {
                chosen_x: Some(3.into()),
                modes: vec![CastMode {
                    mode: 0,
                    target: None,
                    targets: Vec::new(),
                }],
                mana: pay_mana(&[(ManaType::Red, 4)]),
                ..CastingPayment::default()
            },
        },
    );
    state = pass_until_empty_stack(state);

    let tokens_after_cast = battlefield_tokens(&state);
    assert_eq!(
        tokens_after_cast.len(),
        1,
        "Purphoros's Intervention Mode 1 should create 1 Elemental token"
    );

    // Advance to DeclareAttackers on Turn 3 and attack with Clockwork Vorrac.
    state = advance_to_attackers_prompt_for(state, ALICE);
    state = reply(
        &state,
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker: vorrac_id,
            defender: BOB,
            defending_planeswalker: None,
        }]),
    );
    // Resolve Clockwork Vorrac's "Whenever Clockwork Vorrac attacks" trigger (schedules EndCombat).
    state = pass_until_empty_stack(state);

    // Advance through DeclareBlockers (no blockers) and EndCombat (resolving Vorrac's EndCombat trigger).
    state = advance_to_turn_step(state, 3, Step::EndCombat);
    state = pass_until_empty_stack(state);

    // Clockwork Vorrac lost 1 +1/+1 counter (4 -> 3), and Elemental token is STILL alive before End step.
    assert_eq!(
        state
            .execution()
            .counters_of_kind(vorrac_id, CounterKind::PlusOne),
        3.into(),
        "Clockwork Vorrac EndCombat delayed trigger must remove 1 +1/+1 counter (4 -> 3)"
    );
    assert_eq!(
        battlefield_tokens(&state).len(),
        1,
        "Elemental token must still be on battlefield after EndCombat"
    );

    // Advance to End step on Turn 3 and resolve Purphoros's Intervention's delayed sacrifice trigger.
    state = advance_to_turn_step(state, 3, Step::End);
    state = pass_until_empty_stack(state);

    assert!(
        battlefield_tokens(&state).is_empty(),
        "Purphoros's Intervention's End-step delayed trigger must sacrifice the Elemental token (CR 603.7c)"
    );
    assert_eq!(
        state
            .execution()
            .counters_of_kind(vorrac_id, CounterKind::PlusOne),
        3.into(),
        "Clockwork Vorrac must remain untouched at 3 +1/+1 counters"
    );
}

/// Tag 2a: `delayed_trigger_shared_static_tag_collides`
/// Manaform Hellkite: Token A created in Turn 1 PrecombatMain (exile at Turn 1 End step), then
/// an Instant is cast in response to Turn 1 End-step delayed trigger creating Token B (exile at
/// Turn 2 End step per CR 513.2). Resolving Turn 1 delayed trigger must exile ONLY Token A.
#[test]
fn delayed_trigger_shared_static_tag_collides_manaform_hellkite() {
    let mountain = compile_single("Mountain", None, "Basic Land — Mountain", "", None);
    let hellkite = compile_single(
        "Manaform Hellkite",
        Some("{2}{R}{R}"),
        "Creature — Dragon",
        "Flying\nWhenever you cast a noncreature spell, create an X/X red Dragon Illusion creature token with flying and haste, where X is the amount of mana spent to cast that spell. Exile that token at the beginning of the next end step.",
        Some(("4", "4")),
    );
    let spell_a = compile_single(
        "Tormenting Spark",
        Some("{1}{R}"),
        "Sorcery",
        "You gain 1 life.",
        None,
    );
    let spell_b = compile_single(
        "Quick Spark",
        Some("{R}"),
        "Instant",
        "You gain 1 life.",
        None,
    );

    let mut state = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: hellkite,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: spell_a,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: spell_b,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: mountain,
            },
        ],
        &[(ALICE, ManaType::Red, 2)],
    );

    // 1. Cast Sorcery ({1}{R}) in Turn 1 PrecombatMain -> Token A created.
    let spell_a_id = obj_id(&state, 2);
    state = submit(
        &state,
        ALICE,
        GameCommand::CastUntargeted {
            spell: spell_a_id,
            payment: pay_mana(&[(ManaType::Red, 2)]),
        },
    );
    state = pass_until_empty_stack(state);
    let tokens_after_a = battlefield_tokens(&state);
    assert_eq!(tokens_after_a.len(), 1);
    let token_a = tokens_after_a[0];

    // 2. Advance to Turn 1 End step -> Turn 1 delayed exile trigger is on stack.
    state = advance_to_turn_step(state, 1, Step::End);
    assert!(
        !state.execution().window().entries().is_empty(),
        "Turn 1 End-step delayed exile trigger must be on stack"
    );

    // Tap Mountain for {R} and cast Quick Spark in response!
    let mountain_id = obj_id(&state, 4);
    state = submit(
        &state,
        ALICE,
        GameCommand::ActivateMana {
            source: mountain_id,
            ability: ManaAbilityRef::BasicLand(BasicLandType::Mountain),
        },
    );
    let spell_b_id = obj_id(&state, 3);
    state = submit(
        &state,
        ALICE,
        GameCommand::CastUntargeted {
            spell: spell_b_id,
            payment: pay_mana(&[(ManaType::Red, 1)]),
        },
    );

    // Resolve everything on the stack:
    // - Manaform Hellkite trigger -> creates Token B (scheduled for Turn 2 End step)
    // - Quick Spark -> gains 1 life
    // - Turn 1 End-step delayed trigger -> must exile ONLY Token A, NOT Token B!
    state = pass_until_empty_stack(state);

    let remaining = battlefield_tokens(&state);
    assert_eq!(
        remaining.len(),
        1,
        "Turn 1 End-step delayed trigger must exile ONLY Token A; Token B must survive (CR 513.2)"
    );
    assert_ne!(
        remaining[0], token_a,
        "Surviving token must be Token B, not Token A"
    );
    let token_b = remaining[0];

    // 3. Advance to Turn 2 End step -> Token B is now exiled!
    state = advance_to_turn_step(state, 2, Step::End);
    state = pass_until_empty_stack(state);

    assert!(
        battlefield_tokens(&state).is_empty(),
        "Token B ({token_b:?}) must be exiled at Turn 2 End step"
    );
}

/// Tag 2b: `delayed_trigger_shared_static_tag_collides`
/// Treacherous Urge: casting a second Treacherous Urge in response to Turn 1 End-step delayed
/// sacrifice trigger steals Bear B (scheduled for Turn 2 End step per CR 513.2); resolving Turn 1
/// trigger must sacrifice ONLY Bear A.
#[test]
fn delayed_trigger_shared_static_tag_collides_treacherous_urge() {
    let urge = compile_single(
        "Treacherous Urge",
        Some("{4}{B}"),
        "Instant",
        "Target opponent reveals their hand. You may put a creature card from it onto the battlefield under your control. That creature gains haste. Sacrifice it at the beginning of the next end step.",
        None,
    );
    let bear_a = compile_single(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );
    let bear_b = compile_single(
        "Runeclaw Bear",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );
    let swamp = compile_single("Swamp", None, "Basic Land — Swamp", "", None);

    let mut cards = vec![
        SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: urge.clone(),
        },
        SeedCard {
            card: CardId(2),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: urge,
        },
        SeedCard {
            card: CardId(3),
            owner: BOB,
            destination: ObjectDestination::Hand,
            program: bear_a,
        },
        SeedCard {
            card: CardId(4),
            owner: BOB,
            destination: ObjectDestination::Hand,
            program: bear_b,
        },
    ];
    for i in 0..5u64 {
        cards.push(SeedCard {
            card: CardId(10 + i),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: swamp.clone(),
        });
    }

    let mut state = start_game(cards, &[(ALICE, ManaType::Black, 5)]);

    // 1. Turn 1 PrecombatMain: cast Treacherous Urge #1 targeting Bob -> put Bear A onto battlefield.
    let urge1_id = obj_id(&state, 1);
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: urge1_id,
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 5)]),
                ..CastingPayment::default()
            },
        },
    );
    // Resolve Urge #1: select Bear A (CardId(3)) from Bob's revealed hand.
    for _ in 0..20 {
        if state.execution().window().entries().is_empty() && state.pending_decision().is_none() {
            break;
        }
        if let Some(decision) = state.pending_decision() {
            let bear_a_id = obj_id(&state, 3);
            let choice = match decision.frame() {
                RuleFrame::ResolutionSelect(_) => DecisionReply::SelectResolution(vec![bear_a_id]),
                RuleFrame::PromptChoice(_) => DecisionReply::PromptChoice(
                    spellwake_engine::toolbox::PromptChoiceReply::Objects(vec![bear_a_id]),
                ),
                RuleFrame::OptionalEffect(_) => {
                    DecisionReply::OptionalEffect(OptionalEffectChoice::Take)
                }
                RuleFrame::TimestampOrder(order) => DecisionReply::TimestampOrder(
                    order.members().iter().map(|m| m.member).collect(),
                ),
                other => panic!("unexpected Urge #1 decision: {other:?}"),
            };
            state = reply(&state, choice);
        } else {
            state = pass(&state);
        }
    }
    assert_eq!(card_zone(&state, 3), ObjectZone::Battlefield);
    assert_eq!(card_zone(&state, 4), ObjectZone::Hand(BOB));

    // 2. Advance to Turn 1 End step -> Urge #1's delayed sacrifice trigger is on the stack.
    state = advance_to_turn_step(state, 1, Step::End);
    assert!(
        !state.execution().window().entries().is_empty(),
        "Urge #1 End-step delayed sacrifice trigger must be on stack"
    );

    // Tap 5 Swamps for {B}{B}{B}{B}{B} and cast Treacherous Urge #2 in response!
    for i in 0..5u64 {
        let swamp_id = obj_id(&state, 10 + i);
        state = submit(
            &state,
            ALICE,
            GameCommand::ActivateMana {
                source: swamp_id,
                ability: ManaAbilityRef::BasicLand(BasicLandType::Swamp),
            },
        );
    }
    let urge2_id = obj_id(&state, 2);
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: urge2_id,
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 5)]),
                ..CastingPayment::default()
            },
        },
    );

    // Resolve Urge #2 (stealing Bear B) and then Urge #1's End-step delayed trigger.
    for _ in 0..40 {
        if state.execution().window().entries().is_empty() && state.pending_decision().is_none() {
            break;
        }
        if let Some(decision) = state.pending_decision() {
            let bear_b_id = obj_id(&state, 4);
            let choice = match decision.frame() {
                RuleFrame::ResolutionSelect(_) => DecisionReply::SelectResolution(vec![bear_b_id]),
                RuleFrame::PromptChoice(_) => DecisionReply::PromptChoice(
                    spellwake_engine::toolbox::PromptChoiceReply::Objects(vec![bear_b_id]),
                ),
                RuleFrame::OptionalEffect(_) => {
                    DecisionReply::OptionalEffect(OptionalEffectChoice::Take)
                }
                RuleFrame::TimestampOrder(order) => DecisionReply::TimestampOrder(
                    order.members().iter().map(|m| m.member).collect(),
                ),
                other => panic!("unexpected Urge #2 decision: {other:?}"),
            };
            state = reply(&state, choice);
        } else {
            state = pass(&state);
        }
    }

    assert_eq!(
        card_zone(&state, 3),
        ObjectZone::Graveyard(BOB),
        "Bear A must be sacrificed by Turn 1 End-step delayed trigger"
    );
    assert_eq!(
        card_zone(&state, 4),
        ObjectZone::Battlefield,
        "Bear B must survive Turn 1 End-step delayed trigger (CR 513.2)"
    );

    // 3. Advance to Turn 2 End step -> Urge #2's delayed sacrifice trigger sacrifices Bear B.
    state = advance_to_turn_step(state, 2, Step::End);
    state = pass_until_empty_stack(state);
    assert_eq!(
        card_zone(&state, 4),
        ObjectZone::Graveyard(BOB),
        "Bear B must be sacrificed at Turn 2 End step"
    );
}

/// Tag 3a: `dies_damaged_by_source_wrong_grouping`
/// Repentant Vampire double-blocked by two 1/1 Flyers dying simultaneously must trigger TWICE
/// (EachOccurrence, CR 603.2c) and receive two +1/+1 counters.
#[test]
fn dies_damaged_by_source_each_occurrence_repentant_vampire() {
    let vampire = compile_single(
        "Repentant Vampire",
        Some("{3}{B}{B}"),
        "Creature — Vampire",
        "Flying\nWhenever a creature dealt damage by Repentant Vampire this turn dies, put a +1/+1 counter on Repentant Vampire.\nThreshold — As long as seven or more cards are in your graveyard, Repentant Vampire is white and has \"{T}: Destroy target black creature.\"",
        Some(("3", "3")),
    );
    let flyer = compile_single(
        "Suntail Hawk",
        Some("{W}"),
        "Creature — Bird",
        "Flying",
        Some(("1", "1")),
    );

    let mut state = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: vampire,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: flyer.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: flyer,
            },
        ],
        &[],
    );

    let vamp_id = obj_id(&state, 1);
    let flyer_a = obj_id(&state, 2);
    let flyer_b = obj_id(&state, 3);

    state = advance_to_attackers_prompt_for(state, ALICE);
    state = reply(
        &state,
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker: vamp_id,
            defender: BOB,
            defending_planeswalker: None,
        }]),
    );
    while !matches!(
        state.pending_decision().map(|d| d.frame()),
        Some(RuleFrame::Combat(CombatDecision::Blockers(_)))
    ) {
        state = pass(&state);
    }
    state = reply(
        &state,
        DecisionReply::DeclareBlockers(vec![
            BlockDeclaration {
                blocker: flyer_a,
                attacker: vamp_id,
            },
            BlockDeclaration {
                blocker: flyer_b,
                attacker: vamp_id,
            },
        ]),
    );

    // Advance to CombatDamage assignment prompt and assign lethal damage (1 to flyer_a, 2 to flyer_b).
    while !matches!(
        state.pending_decision().map(|d| d.frame()),
        Some(RuleFrame::Combat(CombatDecision::DamageAssignments(_)))
    ) {
        state = pass(&state);
    }
    state = reply(
        &state,
        DecisionReply::AssignCombatDamage(vec![
            CombatDamageAssignment {
                source: vamp_id,
                target: DamageRecipient::Creature(flyer_a),
                amount: 1.into(),
            },
            CombatDamageAssignment {
                source: vamp_id,
                target: DamageRecipient::Creature(flyer_b),
                amount: 2.into(),
            },
        ]),
    );
    if matches!(
        state.pending_decision().map(|d| d.frame()),
        Some(RuleFrame::Combat(CombatDecision::DamageAssignments(_)))
    ) {
        state = reply(
            &state,
            DecisionReply::AssignCombatDamage(vec![
                CombatDamageAssignment {
                    source: flyer_a,
                    target: DamageRecipient::Creature(vamp_id),
                    amount: 1.into(),
                },
                CombatDamageAssignment {
                    source: flyer_b,
                    target: DamageRecipient::Creature(vamp_id),
                    amount: 1.into(),
                },
            ]),
        );
    }

    // Both flyers died simultaneously; resolve both Repentant Vampire triggers.
    state = pass_until_empty_stack(state);

    assert_eq!(card_zone(&state, 2), ObjectZone::Graveyard(BOB));
    assert_eq!(card_zone(&state, 3), ObjectZone::Graveyard(BOB));
    assert_eq!(
        state
            .execution()
            .counters_of_kind(vamp_id, CounterKind::PlusOne),
        2.into(),
        "Repentant Vampire must trigger once per dying creature dealt damage by it (CR 603.2c) and get 2 +1/+1 counters"
    );
}

/// Tag 3b: `dies_damaged_by_source_wrong_grouping`
/// Vampiric Dragon pings two 2/2 creatures, then Pyroclasm kills both simultaneously; must
/// trigger TWICE (EachOccurrence, CR 603.2c) and put 2 +1/+1 counters on Vampiric Dragon.
#[test]
fn dies_damaged_by_source_each_occurrence_vampiric_dragon() {
    let dragon = compile_single(
        "Vampiric Dragon",
        Some("{6}{B}{R}"),
        "Creature — Vampire Dragon",
        "Flying\nWhenever a creature dealt damage by Vampiric Dragon this turn dies, put a +1/+1 counter on Vampiric Dragon.\n{1}{R}: Vampiric Dragon deals 1 damage to target creature.",
        Some(("5", "5")),
    );
    let bear = compile_single(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );
    let pyroclasm = compile_single(
        "Pyroclasm",
        Some("{1}{R}"),
        "Sorcery",
        "Pyroclasm deals 2 damage to each creature.",
        None,
    );

    let ping_ability_id = dragon
        .activated
        .first()
        .expect("Vampiric Dragon must have {1}{R} ping activated ability")
        .id;

    let mut state = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: dragon,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: pyroclasm,
            },
        ],
        &[(ALICE, ManaType::Red, 6)],
    );

    let dragon_id = obj_id(&state, 1);
    let bear_a = obj_id(&state, 2);
    let bear_b = obj_id(&state, 3);

    // Ping Bear A and Bear B for 1 damage each with Vampiric Dragon.
    for target in [bear_a, bear_b] {
        state = submit(
            &state,
            ALICE,
            GameCommand::ActivateAbility {
                source: dragon_id,
                ability: ping_ability_id,
                target: TargetRef::Object(target),
                payment: pay_mana(&[(ManaType::Red, 2)]),
            },
        );
        state = pass_until_empty_stack(state);
    }

    // Cast Pyroclasm to kill both damaged bears simultaneously.
    let pyro_id = obj_id(&state, 4);
    state = submit(
        &state,
        ALICE,
        GameCommand::CastUntargeted {
            spell: pyro_id,
            payment: pay_mana(&[(ManaType::Red, 2)]),
        },
    );
    state = pass_until_empty_stack(state);

    assert_eq!(card_zone(&state, 2), ObjectZone::Graveyard(BOB));
    assert_eq!(card_zone(&state, 3), ObjectZone::Graveyard(BOB));
    assert_eq!(
        state
            .execution()
            .counters_of_kind(dragon_id, CounterKind::PlusOne),
        2.into(),
        "Vampiric Dragon must trigger once per dying creature dealt damage by it (CR 603.2c) and get 2 +1/+1 counters"
    );
}
