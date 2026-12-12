//! End-to-end regression tests for Wave 4 batch `45_wave4_batch_11`:
//! 1. `opponent_put_onto_battlefield_wrong_controller` (CR 110.2a):
//!    - Wumpus Aberration: `"When you cast this spell, if {C} wasn't spent to cast it, target
//!      opponent may put a creature card from their hand onto the battlefield."` When Bob puts
//!      a creature from his hand onto the battlefield, it must enter under Bob's control, not
//!      Alice's.
//!    - Guild Feud: `"At the beginning of your upkeep, target opponent reveals the top three cards
//!      of their library, may put a creature card from among them onto the battlefield, then puts
//!      the rest into their graveyard. You do the same with the top three cards of your library.
//!      If two creatures are put onto the battlefield this way, those creatures fight each other."`
//!      Bob's chosen creature must enter under Bob's control (and remain under Bob's control if it
//!      survives the fight), while Alice's enters under Alice's control.
//! 2. `reflexive_trigger_drops_parent_related_player` (CR 603.12):
//!    - Kappa Tech-Wrecker: `"Kappa Tech-Wrecker enters with a deathtouch counter on it. Whenever
//!      Kappa Tech-Wrecker deals combat damage to a player, you may remove a deathtouch counter
//!      from it. When you do, exile target artifact or enchantment that player controls."`
//!      Removing the deathtouch counter must emit a reflexive trigger that inherits the damaged
//!      player (Bob) as `related_player`, targeting Bob's artifact (not Alice's) and exiling it.
//!    - Leatherhead, Swamp Stalker: `"Leatherhead enters with a hexproof counter on it. Whenever
//!      Leatherhead deals combat damage to a player, you may remove a hexproof counter from it.
//!      When you do, destroy target artifact or enchantment that player controls."`
//!      Removing the hexproof counter must stack the reflexive trigger targeting Bob's artifact
//!      and destroy it.
//! 3. `sacrifice_cost_lki_counters_zero` (CR 608.2h):
//!    - Midsummer Revel: `"At the beginning of your upkeep, you may put a verse counter on this
//!      enchantment. {G}, Sacrifice this enchantment: Create X 3/3 green Beast creature tokens,
//!      where X is the number of verse counters on this enchantment."`
//!      Sacrificing Midsummer Revel with 2 verse counters must create 2 Beast tokens via LKI.
//!    - Discordant Dirge: `"At the beginning of your upkeep, you may put a verse counter on this
//!      enchantment. {B}, Sacrifice this enchantment: Look at target opponent's hand and choose up
//!      to X cards from it, where X is the number of verse counters on this enchantment. That
//!      player discards those cards."`
//!      Sacrificing Discordant Dirge with 2 verse counters must open PromptChoice with max 2 via
//!      LKI and make Bob discard the 2 chosen cards.

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    combat::{AttackDeclaration, CombatDecision, CombatRules},
    effects::{DecisionReply, OptionalEffectChoice, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    land::BasicLandType,
    mana::{FloatingMana, ManaAbilityRef, ManaPayment, ManaSpend, ManaType},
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

fn start_game(
    active: SeatId,
    step: Step,
    mut cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
) -> GameState {
    let basic = compile_single("Forest", None, "Basic Land \u{2014} Forest", "", None);
    for i in 0..10u64 {
        cards.push(SeedCard {
            card: CardId(10_000 + i),
            owner: ALICE,
            destination: ObjectDestination::LibraryBottom,
            program: basic.clone(),
        });
        cards.push(SeedCard {
            card: CardId(20_000 + i),
            owner: BOB,
            destination: ObjectDestination::LibraryBottom,
            program: basic.clone(),
        });
    }
    let vocab = load_vocab();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "release".into(),
        vocab.rules_revision().into(),
        "catalogue".into(),
        "programs".into(),
        "wave4-batch-11-e2e".into(),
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
    GameState::initialize_scheduled(GameId(4511), context, seed, TurnStart { number: 1, step })
        .expect("init game")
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

fn obj_by_card(state: &GameState, card: u64) -> &GameObject {
    state
        .execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.card_id() == Some(CardId(card)))
        .unwrap_or_else(|| panic!("card {card} not found"))
}

fn obj_id(state: &GameState, card: u64) -> ObjectId {
    obj_by_card(state, card).id()
}

fn advance_to_attackers(mut state: GameState) -> GameState {
    for _ in 0..80 {
        if let Some(d) = state.pending_decision() {
            if matches!(
                d.frame(),
                RuleFrame::Combat(CombatDecision::Attackers { .. })
            ) {
                return state;
            }
            panic!("unexpected decision before attackers: {:?}", d.frame());
        }
        state = pass(&state);
    }
    panic!("never reached DeclareAttackers");
}

// ============================================================================
// 1. opponent_put_onto_battlefield_wrong_controller (CR 110.2a)
// ============================================================================

#[test]
fn wumpus_aberration_opponent_put_enters_under_opponents_control() {
    let wumpus = compile_single(
        "Wumpus Aberration",
        Some("{3}{G}"),
        "Creature \u{2014} Eldrazi Beast",
        "Devoid (This card has no color.)\nWhen you cast this spell, if {C} wasn't spent to cast it, target opponent may put a creature card from their hand onto the battlefield.",
        Some(("6", "6")),
    );
    let bear = compile_single(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature \u{2014} Bear",
        "",
        Some(("2", "2")),
    );

    let mut s = start_game(
        ALICE,
        Step::PrecombatMain,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: wumpus,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: bear,
            },
        ],
        &[(ALICE, ManaType::Green, 4)],
    );

    let wumpus_id = obj_id(&s, 1);
    let bear_id = obj_id(&s, 2);

    // Alice casts Wumpus Aberration spending {G}{G}{G}{G} (no {C} spent!).
    s = submit(
        &s,
        ALICE,
        GameCommand::CastUntargeted {
            spell: wumpus_id,
            payment: pay_mana(&[(ManaType::Green, 4)]),
        },
    );

    // Cast trigger fires -> target opponent (Bob) -> Bob chooses Take -> picks Grizzly Bears.
    let mut saw_trigger_target = false;
    let mut saw_bob_optional = false;
    let mut saw_bob_prompt = false;
    for _ in 0..30 {
        if let Some(d) = s.pending_decision() {
            match d.frame() {
                RuleFrame::TriggerTarget(_) => {
                    saw_trigger_target = true;
                    s = reply(&s, DecisionReply::TriggerTarget(TargetRef::Player(BOB)));
                }
                RuleFrame::OptionalEffect(_) => {
                    assert_eq!(d.chooser(), BOB, "Bob must decide the optional put");
                    saw_bob_optional = true;
                    s = reply(
                        &s,
                        DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
                    );
                }
                RuleFrame::PromptChoice(choice) => {
                    assert_eq!(
                        d.chooser(),
                        BOB,
                        "Bob must choose the creature from his hand"
                    );
                    saw_bob_prompt = true;
                    let ResolvedPromptDomain::Objects { candidates, .. } = &choice.domain else {
                        panic!("expected Objects prompt, got {:?}", choice.domain);
                    };
                    assert!(candidates.contains(&bear_id));
                    s = reply(
                        &s,
                        DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![bear_id])),
                    );
                }
                other => panic!(
                    "unexpected decision (saw_trigger={saw_trigger_target}, saw_opt={saw_bob_optional}, saw_prompt={saw_bob_prompt}): {other:?}"
                ),
            }
            continue;
        }
        if saw_trigger_target && s.execution().window().entries().is_empty() {
            break;
        }
        s = pass(&s);
    }

    assert!(
        saw_trigger_target,
        "cast trigger must prompt for target opponent"
    );
    assert!(saw_bob_optional, "Bob must get optional effect prompt");
    assert!(saw_bob_prompt, "Bob must pick creature card from hand");

    let bear_obj = obj_by_card(&s, 2);
    assert_eq!(
        bear_obj.zone(),
        ObjectZone::Battlefield,
        "Bob's Grizzly Bears must be on the battlefield"
    );
    assert_eq!(
        bear_obj.controller(),
        Some(BOB),
        "CR 110.2a: Grizzly Bears put onto the battlefield by Bob must enter under Bob's control, not Alice's"
    );
    assert_eq!(
        obj_by_card(&s, 1).zone(),
        ObjectZone::Battlefield,
        "Wumpus Aberration must resolve onto the battlefield"
    );
    assert_eq!(obj_by_card(&s, 1).controller(), Some(ALICE));
}

#[test]
fn guild_feud_opponent_creature_enters_under_opponents_control() {
    let guild_feud = compile_single(
        "Guild Feud",
        Some("{5}{R}"),
        "Enchantment",
        "At the beginning of your upkeep, target opponent reveals the top three cards of their library, may put a creature card from among them onto the battlefield, then puts the rest into their graveyard. You do the same with the top three cards of your library. If two creatures are put onto the battlefield this way, those creatures fight each other.",
        None,
    );
    // Make Bob's creature a 4/4 so it survives fighting Alice's 2/2 and we can directly inspect
    // its controller on the battlefield!
    let baloth = compile_single(
        "Rumbling Baloth",
        Some("{2}{G}{G}"),
        "Creature \u{2014} Beast",
        "",
        Some(("4", "4")),
    );
    let bear = compile_single(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature \u{2014} Bear",
        "",
        Some(("2", "2")),
    );
    let mountain = compile_single("Mountain", None, "Basic Land \u{2014} Mountain", "", None);

    let mut s = start_game(
        BOB,
        Step::End,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: guild_feud,
            },
            // Bob's top 3: Rumbling Baloth (4/4) + 2 Mountains
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::LibraryBottom,
                program: baloth,
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::LibraryBottom,
                program: mountain.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::LibraryBottom,
                program: mountain.clone(),
            },
            // Alice's top 3: Grizzly Bears (2/2) + 2 Mountains
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::LibraryBottom,
                program: bear,
            },
            SeedCard {
                card: CardId(6),
                owner: ALICE,
                destination: ObjectDestination::LibraryBottom,
                program: mountain.clone(),
            },
            SeedCard {
                card: CardId(7),
                owner: ALICE,
                destination: ObjectDestination::LibraryBottom,
                program: mountain,
            },
        ],
        &[],
    );

    let mut saw_trigger_target = false;
    for _ in 0..40 {
        if let Some(d) = s.pending_decision() {
            match d.frame() {
                RuleFrame::TriggerTarget(_) => {
                    saw_trigger_target = true;
                    s = reply(&s, DecisionReply::TriggerTarget(TargetRef::Player(BOB)));
                }
                RuleFrame::OptionalEffect(_) => {
                    s = reply(
                        &s,
                        DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
                    );
                }
                RuleFrame::PromptChoice(choice) => {
                    let ResolvedPromptDomain::Objects { candidates, .. } = &choice.domain else {
                        panic!("expected Objects prompt, got {:?}", choice.domain);
                    };
                    let pick = candidates[0];
                    s = reply(
                        &s,
                        DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![pick])),
                    );
                }
                other => panic!("unexpected decision during Guild Feud: {other:?}"),
            }
            continue;
        }
        if saw_trigger_target && s.execution().window().entries().is_empty() {
            break;
        }
        s = pass(&s);
    }

    assert!(
        saw_trigger_target,
        "Guild Feud must trigger on Alice's upkeep"
    );
    let baloth_obj = obj_by_card(&s, 2);
    assert_eq!(
        baloth_obj.zone(),
        ObjectZone::Battlefield,
        "Bob's 4/4 Rumbling Baloth must survive fighting Alice's 2/2 Grizzly Bears"
    );
    assert_eq!(
        baloth_obj.controller(),
        Some(BOB),
        "CR 110.2a: Rumbling Baloth put onto the battlefield by Bob must be controlled by Bob, not Alice"
    );
    assert_eq!(
        obj_by_card(&s, 5).zone(),
        ObjectZone::Graveyard(ALICE),
        "Alice's 2/2 Grizzly Bears must die in the fight"
    );
}

// ============================================================================
// 2. reflexive_trigger_drops_parent_related_player (CR 603.12)
// ============================================================================

#[test]
fn kappa_tech_wrecker_reflexive_trigger_inherits_damaged_player_and_exiles_their_artifact() {
    let kappa = compile_single(
        "Kappa Tech-Wrecker",
        Some("{1}{G}"),
        "Creature \u{2014} Turtle Ninja",
        "Ninjutsu {1}{G}\nKappa Tech-Wrecker enters with a deathtouch counter on it.\nWhenever Kappa Tech-Wrecker deals combat damage to a player, you may remove a deathtouch counter from it. When you do, exile target artifact or enchantment that player controls.",
        Some(("1", "3")),
    );
    let sol_ring = compile_single(
        "Sol Ring",
        Some("{1}"),
        "Artifact",
        "{T}: Add {C}{C}.",
        None,
    );

    let mut s = start_game(
        ALICE,
        Step::PrecombatMain,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: kappa,
            },
            // Alice also controls an artifact to prove the reflexive trigger targets BOB's
            // artifact (damaged player), NOT Alice's!
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: sol_ring.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: sol_ring,
            },
        ],
        &[(ALICE, ManaType::Green, 2)],
    );

    let kappa_hand_id = obj_id(&s, 1);
    let alice_ring_id = obj_id(&s, 2);
    let bob_ring_id = obj_id(&s, 3);

    // Cast Kappa Tech-Wrecker on Turn 1 so it enters with a deathtouch counter.
    s = submit(
        &s,
        ALICE,
        GameCommand::CastUntargeted {
            spell: kappa_hand_id,
            payment: pay_mana(&[(ManaType::Green, 2)]),
        },
    );
    while !s.execution().window().entries().is_empty() || s.pending_decision().is_some() {
        if let Some(d) = s.pending_decision() {
            match d.frame() {
                RuleFrame::TimestampOrder(order) => {
                    let ids = order.members().iter().map(|m| m.member).collect();
                    s = reply(&s, DecisionReply::TimestampOrder(ids));
                    continue;
                }
                other => panic!("unexpected decision during Midsummer Revel resolution: {other:?}"),
            }
        }
        s = pass(&s);
    }

    // Advance to Turn 3 DeclareAttackers so Kappa has no summoning sickness.
    while s.turn().expect("turn").position().number < 3
        || s.turn().expect("turn").position().step != Step::PrecombatMain
    {
        s = pass(&s);
    }
    s = advance_to_attackers(s);

    let kappa_bf_id = obj_id(&s, 1);
    s = reply(
        &s,
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker: kappa_bf_id,
            defender: BOB,
            defending_planeswalker: None,
        }]),
    );

    let mut saw_optional_remove = false;
    let mut saw_reflexive_target = false;
    for _ in 0..50 {
        if let Some(d) = s.pending_decision() {
            match d.frame() {
                RuleFrame::Combat(CombatDecision::Blockers { .. }) => {
                    s = reply(&s, DecisionReply::DeclareBlockers(vec![]));
                }
                RuleFrame::OptionalEffect(_) => {
                    saw_optional_remove = true;
                    s = reply(
                        &s,
                        DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
                    );
                }
                RuleFrame::TriggerTarget(_) => {
                    saw_reflexive_target = true;
                    // Trying to target Alice's artifact must be rejected because Bob was the
                    // damaged player (RelatedPlayer = BOB).
                    let illegal = s.advance(GameInput {
                        basis: s.basis().clone(),
                        actor: d.chooser(),
                        command: GameCommand::Reply {
                            decision: d.id(),
                            choice: DecisionReply::TriggerTarget(TargetRef::Object(alice_ring_id)),
                        },
                    });
                    assert!(
                        illegal.is_err(),
                        "reflexive trigger must reject Alice's artifact (not controlled by damaged player Bob)"
                    );
                    s = reply(
                        &s,
                        DecisionReply::TriggerTarget(TargetRef::Object(bob_ring_id)),
                    );
                }
                other => panic!(
                    "unexpected decision during Kappa Tech-Wrecker combat (saw_opt={saw_optional_remove}, saw_refl={saw_reflexive_target}): {other:?}"
                ),
            }
            continue;
        }
        if saw_reflexive_target
            && s.execution().window().entries().is_empty()
            && matches!(s.execution().window().phase(), WindowPhase::Priority(_))
        {
            break;
        }
        s = pass(&s);
    }

    assert!(
        saw_optional_remove,
        "combat damage trigger must offer optional counter removal"
    );
    assert!(
        saw_reflexive_target,
        "CR 603.12: reflexive trigger must inherit damaged player (Bob) and prompt for target"
    );
    assert_eq!(
        obj_by_card(&s, 3).zone(),
        ObjectZone::Exile,
        "Bob's Sol Ring must be exiled by Kappa Tech-Wrecker's reflexive trigger"
    );
    assert_eq!(
        obj_by_card(&s, 2).zone(),
        ObjectZone::Battlefield,
        "Alice's Sol Ring must remain untouched on the battlefield"
    );
}

#[test]
fn leatherhead_reflexive_trigger_inherits_damaged_player_and_destroys_their_artifact() {
    let leatherhead = compile_single(
        "Leatherhead, Swamp Stalker",
        Some("{2}{G}"),
        "Legendary Creature \u{2014} Crocodile Mutant",
        "Leatherhead enters with a hexproof counter on it.\nWhenever Leatherhead deals combat damage to a player, you may remove a hexproof counter from it. When you do, destroy target artifact or enchantment that player controls.",
        Some(("3", "3")),
    );
    let sol_ring = compile_single(
        "Sol Ring",
        Some("{1}"),
        "Artifact",
        "{T}: Add {C}{C}.",
        None,
    );

    let mut s = start_game(
        ALICE,
        Step::PrecombatMain,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: leatherhead,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: sol_ring,
            },
        ],
        &[(ALICE, ManaType::Green, 3)],
    );

    let lh_hand_id = obj_id(&s, 1);
    let bob_ring_id = obj_id(&s, 2);

    s = submit(
        &s,
        ALICE,
        GameCommand::CastUntargeted {
            spell: lh_hand_id,
            payment: pay_mana(&[(ManaType::Green, 3)]),
        },
    );
    while !s.execution().window().entries().is_empty() || s.pending_decision().is_some() {
        if let Some(d) = s.pending_decision() {
            match d.frame() {
                RuleFrame::TimestampOrder(order) => {
                    let ids = order.members().iter().map(|m| m.member).collect();
                    s = reply(&s, DecisionReply::TimestampOrder(ids));
                    continue;
                }
                other => panic!("unexpected decision during Midsummer Revel resolution: {other:?}"),
            }
        }
        s = pass(&s);
    }

    while s.turn().expect("turn").position().number < 3
        || s.turn().expect("turn").position().step != Step::PrecombatMain
    {
        s = pass(&s);
    }
    s = advance_to_attackers(s);

    let lh_bf_id = obj_id(&s, 1);
    s = reply(
        &s,
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker: lh_bf_id,
            defender: BOB,
            defending_planeswalker: None,
        }]),
    );

    let mut saw_optional = false;
    let mut saw_reflexive_target = false;
    for _ in 0..50 {
        if let Some(d) = s.pending_decision() {
            match d.frame() {
                RuleFrame::Combat(CombatDecision::Blockers { .. }) => {
                    s = reply(&s, DecisionReply::DeclareBlockers(vec![]));
                }
                RuleFrame::OptionalEffect(_) => {
                    saw_optional = true;
                    s = reply(
                        &s,
                        DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
                    );
                }
                RuleFrame::TriggerTarget(_) => {
                    saw_reflexive_target = true;
                    s = reply(
                        &s,
                        DecisionReply::TriggerTarget(TargetRef::Object(bob_ring_id)),
                    );
                }
                other => panic!(
                    "unexpected decision during Leatherhead combat (saw_opt={saw_optional}, saw_refl={saw_reflexive_target}): {other:?}"
                ),
            }
            continue;
        }
        if saw_reflexive_target
            && s.execution().window().entries().is_empty()
            && matches!(s.execution().window().phase(), WindowPhase::Priority(_))
        {
            break;
        }
        s = pass(&s);
    }

    assert!(
        saw_optional,
        "Leatherhead combat damage trigger must prompt optional removal"
    );
    assert!(
        saw_reflexive_target,
        "Leatherhead reflexive trigger must stack and prompt target"
    );
    assert_eq!(
        obj_by_card(&s, 2).zone(),
        ObjectZone::Graveyard(BOB),
        "Bob's Sol Ring must be destroyed by Leatherhead's reflexive trigger"
    );
}

// ============================================================================
// 3. sacrifice_cost_lki_counters_zero (CR 608.2h)
// ============================================================================

#[test]
fn midsummer_revel_sacrifice_cost_uses_lki_verse_counters() {
    let revel = compile_single(
        "Midsummer Revel",
        Some("{3}{G}{G}"),
        "Enchantment",
        "At the beginning of your upkeep, you may put a verse counter on this enchantment.\n{G}, Sacrifice this enchantment: Create X 3/3 green Beast creature tokens, where X is the number of verse counters on this enchantment.",
        None,
    );
    let sac_ability_id = revel.activated[0].id;
    let forest = compile_single("Forest", None, "Basic Land \u{2014} Forest", "", None);

    let mut s = start_game(
        BOB,
        Step::End,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: revel,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: forest,
            },
        ],
        &[],
    );

    // Accumulate 2 verse counters across Alice's Turn 2 and Turn 4 upkeeps.
    let mut verse_takes = 0usize;
    for _ in 0..160 {
        if let Some(d) = s.pending_decision() {
            if matches!(d.frame(), RuleFrame::OptionalEffect(_)) {
                verse_takes += 1;
                s = reply(
                    &s,
                    DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
                );
                continue;
            }
            panic!("unexpected decision: {:?}", d.frame());
        }
        let turn = s.turn().expect("turn");
        if verse_takes == 2
            && priority_holder(&s) == ALICE
            && turn.position().step == Step::PrecombatMain
            && s.execution().window().entries().is_empty()
        {
            break;
        }
        s = pass(&s);
    }
    assert_eq!(
        verse_takes, 2,
        "must have added 2 verse counters over 2 upkeeps"
    );

    // Tap Forest for {G}, then activate "{G}, Sacrifice this enchantment".
    let forest_id = obj_id(&s, 2);
    s = submit(
        &s,
        ALICE,
        GameCommand::ActivateMana {
            source: forest_id,
            ability: ManaAbilityRef::BasicLand(BasicLandType::Forest),
        },
    );

    let revel_id = obj_id(&s, 1);
    s = submit(
        &s,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: revel_id,
            ability: sac_ability_id,
            payment: pay_mana(&[(ManaType::Green, 1)]),
        },
    );
    assert_eq!(
        obj_by_card(&s, 1).zone(),
        ObjectZone::Graveyard(ALICE),
        "Midsummer Revel is sacrificed as a cost before resolution"
    );

    while !s.execution().window().entries().is_empty() || s.pending_decision().is_some() {
        if let Some(d) = s.pending_decision() {
            match d.frame() {
                RuleFrame::TimestampOrder(order) => {
                    let ids = order.members().iter().map(|m| m.member).collect();
                    s = reply(&s, DecisionReply::TimestampOrder(ids));
                    continue;
                }
                other => panic!("unexpected decision during Midsummer Revel resolution: {other:?}"),
            }
        }
        s = pass(&s);
    }

    let beast_tokens: Vec<_> = s
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| {
            o.zone() == ObjectZone::Battlefield && o.is_token() && o.controller() == Some(ALICE)
        })
        .collect();
    assert_eq!(
        beast_tokens.len(),
        2,
        "CR 608.2h: Midsummer Revel sacrificed with 2 verse counters must create 2 Beast tokens via LKI"
    );
}

#[test]
fn discordant_dirge_sacrifice_cost_uses_lki_verse_counters() {
    let dirge = compile_single(
        "Discordant Dirge",
        Some("{3}{B}{B}"),
        "Enchantment",
        "At the beginning of your upkeep, you may put a verse counter on this enchantment.\n{B}, Sacrifice this enchantment: Look at target opponent's hand and choose up to X cards from it, where X is the number of verse counters on this enchantment. That player discards those cards.",
        None,
    );
    let sac_ability_id = dirge.activated[0].id;
    let swamp = compile_single("Swamp", None, "Basic Land \u{2014} Swamp", "", None);
    let bear = compile_single(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature \u{2014} Bear",
        "",
        Some(("2", "2")),
    );

    let mut s = start_game(
        BOB,
        Step::End,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: dirge,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: swamp,
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(5),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: bear,
            },
        ],
        &[],
    );

    // Accumulate 2 verse counters across Alice's Turn 2 and Turn 4 upkeeps, then skip Turn 6 upkeep.
    let mut upkeep_prompts = 0usize;
    for _ in 0..240 {
        if let Some(d) = s.pending_decision() {
            if matches!(d.frame(), RuleFrame::OptionalEffect(_)) {
                upkeep_prompts += 1;
                let choice = if upkeep_prompts <= 2 {
                    OptionalEffectChoice::Take
                } else {
                    OptionalEffectChoice::Decline
                };
                s = reply(&s, DecisionReply::OptionalEffect(choice));
                continue;
            }
            panic!("unexpected decision: {:?}", d.frame());
        }
        let turn = s.turn().expect("turn");
        if upkeep_prompts == 3
            && priority_holder(&s) == ALICE
            && turn.position().step == Step::PrecombatMain
            && s.execution().window().entries().is_empty()
        {
            break;
        }
        s = pass(&s);
    }
    assert_eq!(
        upkeep_prompts, 3,
        "must have seen 3 upkeep optional verse counter prompts"
    );

    // Tap Swamp for {B}, then activate "{B}, Sacrifice this enchantment" targeting Bob.
    let swamp_id = obj_id(&s, 2);
    s = submit(
        &s,
        ALICE,
        GameCommand::ActivateMana {
            source: swamp_id,
            ability: ManaAbilityRef::BasicLand(BasicLandType::Swamp),
        },
    );

    let dirge_id = obj_id(&s, 1);
    s = submit(
        &s,
        ALICE,
        GameCommand::ActivateAbility {
            source: dirge_id,
            ability: sac_ability_id,
            target: TargetRef::Player(BOB),
            payment: pay_mana(&[(ManaType::Black, 1)]),
        },
    );

    let card3_id = obj_id(&s, 3);
    let card4_id = obj_id(&s, 4);
    let mut saw_discard_prompt = false;
    for _ in 0..20 {
        if let Some(d) = s.pending_decision() {
            if let RuleFrame::PromptChoice(choice) = d.frame() {
                saw_discard_prompt = true;
                let ResolvedPromptDomain::Objects { min, max, .. } = &choice.domain else {
                    panic!("expected Objects prompt, got {:?}", choice.domain);
                };
                assert_eq!(*min, 0, "up to X must allow min 0");
                assert_eq!(
                    *max, 2,
                    "CR 608.2h: Discordant Dirge sacrificed with 2 verse counters must allow choosing up to 2 cards via LKI"
                );
                s = reply(
                    &s,
                    DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![
                        card3_id, card4_id,
                    ])),
                );
                continue;
            }
            panic!(
                "unexpected decision during Discordant Dirge: {:?}",
                d.frame()
            );
        }
        if saw_discard_prompt && s.execution().window().entries().is_empty() {
            break;
        }
        s = pass(&s);
    }

    assert!(
        saw_discard_prompt,
        "Discordant Dirge must prompt Alice to choose up to 2 cards from Bob's hand"
    );
    assert_eq!(obj_by_card(&s, 3).zone(), ObjectZone::Graveyard(BOB));
    assert_eq!(obj_by_card(&s, 4).zone(), ObjectZone::Graveyard(BOB));
    assert_eq!(obj_by_card(&s, 5).zone(), ObjectZone::Hand(BOB));
}
