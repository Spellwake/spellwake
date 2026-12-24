//! End-to-end regression tests for Wave 3 batch `32_wave3_batch_13`:
//! 1. `role_token_attach_ignores_target_and_missing_aura_subtype`
//!    (Charmed Clothier; The Witch's Vanity)
//! 2. `search_library_ignores_matches_chosen_name`
//!    (Stain the Mind; The Stone Brain)
//! 3. `station_threshold_trigger_not_gated`
//!    (Starship Enterprise; U.S.S. Stargazer, Here and There)

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    characteristics::{KeywordAbility, StaticContinuousAbility, StaticPart},
    combat::{AttackDeclaration, CombatRules},
    effects::{DecisionReply, LibraryTopReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, NativeCandidate, RuleFrame},
    mana::{CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, GameObject, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{EnchantmentSubtype, Program},
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    toolbox::PromptChoiceReply,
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
    assert!(
        compiled.program.is_some(),
        "expected {name} to compile cleanly, got report={:?}",
        compiled.report
    );
    *compiled.program.expect("compiled program")
}

fn try_advance(
    game: &GameState,
    actor: SeatId,
    command: GameCommand,
) -> Result<NativeCandidate, spellwake_engine::game::GameError> {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command,
    })
}

fn advance(game: &GameState, actor: SeatId, command: GameCommand) -> NativeCandidate {
    try_advance(game, actor, command.clone())
        .unwrap_or_else(|e| panic!("command {command:?} failed: {e:?}"))
}

fn reply(game: &GameState, choice: DecisionReply) -> GameState {
    let pending = game.pending_decision().expect("expected pending decision");
    advance(
        game,
        pending.chooser(),
        GameCommand::Reply {
            decision: pending.id(),
            choice,
        },
    )
    .into_state()
}

fn resolve_pending_non_interactive(mut game: GameState) -> GameState {
    for _ in 0..32 {
        let Some(pending) = game.pending_decision() else {
            break;
        };
        match pending.frame() {
            RuleFrame::TimestampOrder(order) => {
                let members = order.members().iter().map(|m| m.member).collect();
                game = reply(&game, DecisionReply::TimestampOrder(members));
            }
            RuleFrame::Triggers(order) => {
                let ids = order.instances().to_vec();
                game = reply(&game, DecisionReply::OrderTriggers(ids));
            }
            _ => break,
        }
    }
    game
}

fn start_game(cards: Vec<SeedCard>, mana: &[(SeatId, ManaType, i64)]) -> GameState {
    let vocab = load_vocab();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "wave3-batch-13-test".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "wave3-batch-13-v1".into(),
        "wave3-batch-13-test".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let battlefield_order: Vec<CardId> = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let g = GameState::initialize_scheduled(
        GameId(3013),
        context,
        GameSeed::with_uniform_life(
            vec![ALICE, BOB],
            ALICE,
            cards,
            battlefield_order,
            mana.iter()
                .map(|&(player, mana_type, amount)| FloatingMana {
                    player,
                    mana_type,
                    amount: amount.into(),
                })
                .collect(),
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
    .expect("init game")
    .into_state();
    resolve_pending_non_interactive(g)
}

fn object_of(state: &GameState, card: u64) -> ObjectId {
    state
        .execution()
        .window()
        .cards()
        .current_identity(CardId(card))
        .unwrap_or_else(|| panic!("missing card {card}"))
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
    advance(state, actor, GameCommand::Pass).into_state()
}

fn resolve_stack_no_token_aura_choice(mut state: GameState) -> GameState {
    for _ in 0..32 {
        if let Some(dec) = state.pending_decision() {
            assert!(
                !matches!(*dec.frame(), RuleFrame::TokenAuraChoice(_)),
                "CreateAuraAttached must NOT prompt TokenAuraChoice when target host was already chosen, got {:?}",
                dec.frame()
            );
            return state;
        }
        if state.execution().window().entries().is_empty() {
            return state;
        }
        state = pass(&state);
    }
    panic!("stack did not empty");
}

fn pay(spends: &[(ManaType, i64)]) -> Option<ManaPayment> {
    Some(ManaPayment {
        from_lots: Default::default(),
        spend: spends
            .iter()
            .map(|&(mana_type, amount)| ManaSpend {
                mana_type,
                amount: amount.into(),
            })
            .collect(),
    })
}

fn vanilla_creature(name: &str, cost: &str, type_line: &str, p: &str, t: &str) -> Program {
    compile_single(name, Some(cost), type_line, "", Some((p, t)))
}

fn basic_land(name: &str, subtype: &str) -> Program {
    compile_single(name, None, &format!("Basic Land — {subtype}"), "", None)
}

fn advance_to_step(mut state: GameState, target_turn: u64, target_step: Step) -> GameState {
    for _ in 0..300 {
        let pos = state.turn().expect("turn scheduler").position();
        if pos.number == target_turn && pos.step == target_step {
            return state;
        }
        if let Some(dec) = state.pending_decision() {
            match dec.frame() {
                RuleFrame::Combat(spellwake_engine::combat::CombatDecision::Attackers(_)) => {
                    state = reply(&state, DecisionReply::DeclareAttackers(Vec::new()));
                    continue;
                }
                RuleFrame::Combat(spellwake_engine::combat::CombatDecision::Blockers(_)) => {
                    state = reply(&state, DecisionReply::DeclareBlockers(Vec::new()));
                    continue;
                }
                RuleFrame::TimestampOrder(order) => {
                    let members = order.members().iter().map(|m| m.member).collect();
                    state = reply(&state, DecisionReply::TimestampOrder(members));
                    continue;
                }
                RuleFrame::Triggers(order) => {
                    let ids = order.instances().to_vec();
                    state = reply(&state, DecisionReply::OrderTriggers(ids));
                    continue;
                }
                other => panic!("unexpected pending decision while advancing: {other:?}"),
            }
        }
        match state.execution().window().phase() {
            WindowPhase::Priority(_) => state = pass(&state),
            other => {
                panic!(
                    "unexpected phase {other:?} while advancing to ({target_turn}, {target_step:?})"
                )
            }
        }
    }
    panic!("failed to reach turn {target_turn} step {target_step:?}");
}

// ============================================================================
// 1. role_token_attach_ignores_target_and_missing_aura_subtype
// ============================================================================

#[test]
fn charmed_clothier_attaches_royal_role_to_chosen_target_without_prompt_and_has_aura_subtype() {
    let clothier = compile_single(
        "Charmed Clothier",
        Some("{4}{W}"),
        "Creature — Faerie Advisor",
        "Flying\nWhen Charmed Clothier enters, create a Royal Role token attached to another target creature you control.",
        Some(("3", "3")),
    );
    let bear = vanilla_creature("Grizzly Bears", "{1}{G}", "Creature — Bear", "2", "2");
    let giant = vanilla_creature("Hill Giant", "{3}{R}", "Creature — Giant", "3", "3");

    let mut g = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: clothier,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear,
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: giant,
            },
        ],
        &[(ALICE, ManaType::White, 5)],
    );

    let clothier_hand = object_of(&g, 1);
    let bear_id = object_of(&g, 2);

    g = advance(
        &g,
        ALICE,
        GameCommand::CastWithResources {
            spell: clothier_hand,
            target: None,
            payment: CastingPayment {
                mana: pay(&[(ManaType::White, 5)]),
                ..Default::default()
            },
        },
    )
    .into_state();

    // Resolve Charmed Clothier -> ETB trigger prompts for target.
    g = pass(&g);
    g = pass(&g);

    let clothier_bf = object_of(&g, 1);
    let dec = g
        .pending_decision()
        .expect("Charmed Clothier ETB must prompt for target");
    let RuleFrame::TriggerTarget(ref frame) = *dec.frame() else {
        panic!("expected TriggerTarget, got {:?}", dec.frame());
    };
    assert_eq!(
        frame.domain(),
        &[TargetRef::Object(bear_id)],
        "only Alice's other creature (Bear) should be targetable, not Charmed Clothier itself or Bob's creature"
    );

    // Choose Alice's Bear and resolve the ETB trigger: must NOT prompt TokenAuraChoice!
    g = reply(&g, DecisionReply::TriggerTarget(TargetRef::Object(bear_id)));
    g = resolve_stack_no_token_aura_choice(g);
    assert!(
        g.pending_decision().is_none(),
        "no pending decision expected after Royal Role ETB resolves"
    );

    let eval = g
        .execution()
        .evaluated_characteristics()
        .expect("evaluated characteristics");
    let tokens: Vec<&GameObject> = g
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Battlefield && o.is_token())
        .collect();
    assert_eq!(tokens.len(), 1, "exactly one Royal Role token must exist");
    let role_view = eval.get(tokens[0].id()).expect("role token view");
    assert_eq!(
        role_view.attached_to,
        Some(TargetRef::Object(bear_id)),
        "Royal Role token must be attached to the chosen target (Bear), not Charmed Clothier ({clothier_bf:?})"
    );
    assert!(
        role_view
            .current_enchantment_subtypes
            .contains(&EnchantmentSubtype::Aura),
        "Royal Role token must have EnchantmentSubtype::Aura (CR 111.10s / 303.7), got {:?}",
        role_view.current_enchantment_subtypes
    );
    assert!(
        role_view
            .current_enchantment_subtypes
            .contains(&EnchantmentSubtype::Role),
        "Royal Role token must have EnchantmentSubtype::Role, got {:?}",
        role_view.current_enchantment_subtypes
    );
    let bear_view = eval.get(bear_id).expect("bear view");
    assert_eq!(
        bear_view
            .power_toughness
            .as_ref()
            .map(|pt| (pt.derived.power.clone(), pt.derived.toughness.clone())),
        Some((3.into(), 3.into()))
    );
}

#[test]
fn the_witchs_vanity_chapter_iii_attaches_wicked_role_to_chosen_target_without_prompt_and_has_aura_subtype()
 {
    let vanity = compile_single(
        "The Witch's Vanity",
        Some("{1}{B}"),
        "Enchantment — Saga",
        "I — Destroy target creature an opponent controls with mana value 2 or less.\nII — Create a Food token.\nIII — Create a Wicked Role token attached to target creature you control.",
        None,
    );
    let bear = vanilla_creature("Grizzly Bears", "{1}{G}", "Creature — Bear", "2", "2");
    let giant = vanilla_creature("Hill Giant", "{3}{R}", "Creature — Giant", "3", "3");
    let plains = basic_land("Plains", "Plains");

    let mut seeds = vec![
        SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: vanity,
        },
        SeedCard {
            card: CardId(2),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: bear,
        },
        SeedCard {
            card: CardId(3),
            owner: BOB,
            destination: ObjectDestination::Battlefield { controller: BOB },
            program: giant,
        },
    ];
    for cid in 10..20 {
        seeds.push(SeedCard {
            card: CardId(cid),
            owner: ALICE,
            destination: ObjectDestination::LibraryTop,
            program: plains.clone(),
        });
        seeds.push(SeedCard {
            card: CardId(cid + 20),
            owner: BOB,
            destination: ObjectDestination::LibraryTop,
            program: plains.clone(),
        });
    }

    let mut g = start_game(seeds, &[(ALICE, ManaType::Black, 2)]);
    let vanity_hand = object_of(&g, 1);
    let bear_id = object_of(&g, 2);

    // Turn 2: Cast The Witch's Vanity (Chapter I has no legal target since Hill Giant is MV 4).
    g = advance(
        &g,
        ALICE,
        GameCommand::CastWithResources {
            spell: vanity_hand,
            target: None,
            payment: CastingPayment {
                mana: pay(&[(ManaType::Black, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    g = resolve_stack_no_token_aura_choice(g);

    // Advance to Turn 4 (Alice's next turn): Chapter II triggers at PrecombatMain -> Food token.
    g = advance_to_step(g, 4, Step::PrecombatMain);
    g = resolve_stack_no_token_aura_choice(g);

    // Advance to Turn 6 (Alice's third turn): Chapter III triggers at PrecombatMain.
    g = advance_to_step(g, 6, Step::PrecombatMain);

    let dec = g
        .pending_decision()
        .expect("The Witch's Vanity Chapter III must prompt for target");
    let choice = match *dec.frame() {
        RuleFrame::TriggerTarget(ref frame) => {
            assert_eq!(frame.domain(), &[TargetRef::Object(bear_id)]);
            DecisionReply::TriggerTarget(TargetRef::Object(bear_id))
        }
        ref other => panic!("expected trigger target frame, got {other:?}"),
    };

    // Choose Alice's Bear and resolve Chapter III: must NOT prompt TokenAuraChoice!
    g = reply(&g, choice);
    g = resolve_stack_no_token_aura_choice(g);
    assert!(
        g.pending_decision().is_none(),
        "no TokenAuraChoice or other decision expected after Chapter III resolves"
    );

    let eval = g
        .execution()
        .evaluated_characteristics()
        .expect("evaluated characteristics");
    let role_tokens: Vec<_> = g
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| {
            o.zone() == ObjectZone::Battlefield
                && o.is_token()
                && eval.get(o.id()).is_some_and(|v| {
                    v.current_enchantment_subtypes
                        .contains(&EnchantmentSubtype::Role)
                })
        })
        .collect();
    assert_eq!(
        role_tokens.len(),
        1,
        "exactly one Wicked Role token must exist"
    );
    let role_view = eval.get(role_tokens[0].id()).expect("wicked role view");
    assert_eq!(
        role_view.attached_to,
        Some(TargetRef::Object(bear_id)),
        "Wicked Role token must be attached to Alice's Bear"
    );
    assert!(
        role_view
            .current_enchantment_subtypes
            .contains(&EnchantmentSubtype::Aura),
        "Wicked Role token must have EnchantmentSubtype::Aura (CR 111.10s / 303.7), got {:?}",
        role_view.current_enchantment_subtypes
    );
    let bear_view = eval.get(bear_id).expect("bear view");
    assert_eq!(
        bear_view
            .power_toughness
            .as_ref()
            .map(|pt| (pt.derived.power.clone(), pt.derived.toughness.clone())),
        Some((3.into(), 3.into()))
    );
}

// ============================================================================
// 2. search_library_ignores_matches_chosen_name
// ============================================================================

#[test]
fn stain_the_mind_search_only_marks_chosen_name_cards_eligible() {
    let stain = compile_single(
        "Stain the Mind",
        Some("{4}{B}"),
        "Sorcery",
        "Convoke\nChoose a nonland card name. Search target player's graveyard, hand, and library for any number of cards with that name and exile them. Then that player shuffles.",
        None,
    );
    let bear = vanilla_creature("Grizzly Bears", "{1}{G}", "Creature — Bear", "2", "2");
    let bolt = compile_single(
        "Lightning Bolt",
        Some("{R}"),
        "Instant",
        "Lightning Bolt deals 3 damage to any target.",
        None,
    );
    let ring = compile_single(
        "Sol Ring",
        Some("{1}"),
        "Artifact",
        "{T}: Add {C}{C}.",
        None,
    );

    let mut g = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: stain,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: bear.clone(),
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
                destination: ObjectDestination::LibraryTop,
                program: bear,
            },
            SeedCard {
                card: CardId(5),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: bolt.clone(),
            },
            SeedCard {
                card: CardId(6),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: bolt,
            },
            SeedCard {
                card: CardId(7),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: ring,
            },
        ],
        &[(ALICE, ManaType::Black, 5)],
    );

    let stain_id = object_of(&g, 1);
    let bear_gy = object_of(&g, 2);
    let bear_hand = object_of(&g, 3);
    let bear_lib = object_of(&g, 4);
    let bolt_gy = object_of(&g, 5);
    let bolt_hand = object_of(&g, 6);
    let ring_lib = object_of(&g, 7);

    g = advance(
        &g,
        ALICE,
        GameCommand::CastWithResources {
            spell: stain_id,
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay(&[(ManaType::Black, 5)]),
                ..Default::default()
            },
        },
    )
    .into_state();

    // Resolve Stain the Mind -> prompts CardName choice.
    g = pass(&g);
    g = pass(&g);

    g = reply(
        &g,
        DecisionReply::PromptChoice(PromptChoiceReply::CardName("Grizzly Bears".to_owned())),
    );

    // Next frame must be LibraryTop (multi-zone search) with ONLY the 3 Grizzly Bears eligible!
    let search_dec = g
        .pending_decision()
        .expect("Stain the Mind must prompt multi-zone search");
    let search_dec_id = search_dec.id();
    let RuleFrame::LibraryTop(ref frame) = *search_dec.frame() else {
        panic!("expected LibraryTop frame, got {:?}", search_dec.frame());
    };
    let eligible: Vec<ObjectId> = frame.eligible_results().to_vec();
    assert_eq!(
        eligible.len(),
        3,
        "only the 3 Grizzly Bears should be eligible, got {eligible:?}"
    );
    assert!(eligible.contains(&bear_gy));
    assert!(eligible.contains(&bear_hand));
    assert!(eligible.contains(&bear_lib));
    assert!(!eligible.contains(&bolt_gy));
    assert!(!eligible.contains(&bolt_hand));
    assert!(!eligible.contains(&ring_lib));

    // Attempting to exile Lightning Bolt must fail.
    let illegal = try_advance(
        &g,
        ALICE,
        GameCommand::Reply {
            decision: search_dec_id,
            choice: DecisionReply::LibraryTop(LibraryTopReply::SearchWithEntryColors {
                selected: vec![bolt_hand],
                colors: Vec::new(),
            }),
        },
    );
    assert!(
        illegal.is_err(),
        "selecting a card that does not match the chosen name must be rejected"
    );

    // Exiling all 3 Grizzly Bears succeeds and leaves non-matching cards intact.
    g = reply(
        &g,
        DecisionReply::LibraryTop(LibraryTopReply::SearchWithEntryColors {
            selected: vec![bear_gy, bear_hand, bear_lib],
            colors: Vec::new(),
        }),
    );

    for cid in [2, 3, 4] {
        let obj = g
            .execution()
            .window()
            .cards()
            .get(object_of(&g, cid))
            .expect("bear object");
        assert_eq!(
            obj.zone(),
            ObjectZone::Exile,
            "Grizzly Bears #{cid} must be exiled"
        );
    }
    assert_eq!(
        g.execution()
            .window()
            .cards()
            .get(object_of(&g, 5))
            .unwrap()
            .zone(),
        ObjectZone::Graveyard(BOB)
    );
    assert_eq!(
        g.execution()
            .window()
            .cards()
            .get(object_of(&g, 6))
            .unwrap()
            .zone(),
        ObjectZone::Hand(BOB)
    );
    assert_eq!(
        g.execution()
            .window()
            .cards()
            .get(object_of(&g, 7))
            .unwrap()
            .zone(),
        ObjectZone::Library(BOB)
    );
}

#[test]
fn the_stone_brain_search_only_marks_chosen_name_cards_eligible() {
    let stone_brain = compile_single(
        "The Stone Brain",
        Some("{2}"),
        "Legendary Artifact",
        "{2}, {T}, Exile The Stone Brain: Choose a card name. Search target opponent's graveyard, hand, and library for up to four cards with that name and exile them. That player shuffles, then draws a card for each card exiled from their hand this way. Activate only as a sorcery.",
        None,
    );
    let bear = vanilla_creature("Grizzly Bears", "{1}{G}", "Creature — Bear", "2", "2");
    let bolt = compile_single(
        "Lightning Bolt",
        Some("{R}"),
        "Instant",
        "Lightning Bolt deals 3 damage to any target.",
        None,
    );

    let mut g = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: stone_brain,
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
                destination: ObjectDestination::LibraryTop,
                program: bear,
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: bolt.clone(),
            },
            SeedCard {
                card: CardId(5),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: bolt,
            },
        ],
        &[(ALICE, ManaType::Colourless, 2)],
    );

    let brain_id = object_of(&g, 1);
    let bear_hand = object_of(&g, 2);
    let bear_lib = object_of(&g, 3);
    let bolt_hand = object_of(&g, 4);
    let bolt_lib = object_of(&g, 5);

    let ability_id = g
        .execution()
        .evaluated_characteristics()
        .expect("eval")
        .get(brain_id)
        .expect("brain view")
        .abilities
        .activated[0];

    g = advance(
        &g,
        ALICE,
        GameCommand::ActivateAbility {
            source: brain_id,
            ability: ability_id,
            target: TargetRef::Player(BOB),
            payment: pay(&[(ManaType::Colourless, 2)]),
        },
    )
    .into_state();

    // Resolve The Stone Brain's ability -> prompts CardName choice.
    g = pass(&g);
    g = pass(&g);

    g = reply(
        &g,
        DecisionReply::PromptChoice(PromptChoiceReply::CardName("Grizzly Bears".to_owned())),
    );

    let search_dec = g
        .pending_decision()
        .expect("The Stone Brain must prompt multi-zone search");
    let search_dec_id = search_dec.id();
    let RuleFrame::LibraryTop(ref frame) = *search_dec.frame() else {
        panic!("expected LibraryTop frame, got {:?}", search_dec.frame());
    };
    let eligible: Vec<ObjectId> = frame.eligible_results().to_vec();
    assert_eq!(
        eligible.len(),
        2,
        "only the 2 Grizzly Bears should be eligible, got {eligible:?}"
    );
    assert!(eligible.contains(&bear_hand));
    assert!(eligible.contains(&bear_lib));
    assert!(!eligible.contains(&bolt_hand));
    assert!(!eligible.contains(&bolt_lib));

    assert!(
        try_advance(
            &g,
            ALICE,
            GameCommand::Reply {
                decision: search_dec_id,
                choice: DecisionReply::LibraryTop(LibraryTopReply::SearchWithEntryColors {
                    selected: vec![bolt_hand],
                    colors: Vec::new(),
                }),
            },
        )
        .is_err(),
        "The Stone Brain must reject exiling Lightning Bolt when Grizzly Bears was named"
    );
}

// ============================================================================
// 3. station_threshold_trigger_not_gated
// ============================================================================

#[test]
fn starship_enterprise_station_16_trigger_gated_by_charge_counters() {
    let enterprise = compile_single(
        "Starship Enterprise",
        Some("{5}"),
        "Legendary Artifact — Spacecraft",
        "Landfall — Whenever a land you control enters, put four charge counters on Starship Enterprise.\nStation (Tap another creature you control: Put charge counters equal to its power on this Spacecraft. Station only as a sorcery. It's an artifact creature at 16+.)\n16+ | Flying\nWhenever Starship Enterprise deals combat damage to a player, draw that many cards.",
        Some(("4", "6")),
    );

    // IR verification: top-level triggered must ONLY have Landfall (1 trigger);
    // the 16+ combat-damage draw trigger must be gated inside station_at: Some(16).
    assert_eq!(
        enterprise.triggered.len(),
        1,
        "Starship Enterprise must only have 1 top-level trigger (Landfall), not the 16+ combat-damage draw trigger"
    );
    let has_gated_trigger = enterprise
        .continuous
        .as_deref()
        .into_iter()
        .any(|c| match c {
            StaticContinuousAbility::Battlefield {
                selector, parts, ..
            } => {
                selector.station_at.map(|n| n.get()) == Some(16)
                    && parts
                        .0
                        .iter()
                        .any(|p| matches!(p, StaticPart::GrantTrigger(_)))
            }
            _ => false,
        });
    assert!(
        has_gated_trigger,
        "Starship Enterprise 16+ combat-damage trigger must be inside station_at: Some(16) StaticPart::GrantTrigger"
    );

    let ensoul = compile_single(
        "Ensoul Artifact",
        Some("{1}{U}"),
        "Enchantment — Aura",
        "Enchant artifact\nEnchanted artifact is a creature with base power and toughness 5/5 in addition to its other types.",
        None,
    );
    let plains = basic_land("Plains", "Plains");

    // Part A: Animated at 0 charge counters via Ensoul Artifact -> deals 5 combat damage,
    // must NOT trigger combat-damage draw!
    let mut seeds = vec![
        SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: enterprise.clone(),
        },
        SeedCard {
            card: CardId(2),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: ensoul,
        },
    ];
    for cid in 10..20 {
        seeds.push(SeedCard {
            card: CardId(cid),
            owner: ALICE,
            destination: ObjectDestination::LibraryTop,
            program: plains.clone(),
        });
        seeds.push(SeedCard {
            card: CardId(cid + 20),
            owner: BOB,
            destination: ObjectDestination::LibraryTop,
            program: plains.clone(),
        });
    }

    let mut g = start_game(seeds, &[(ALICE, ManaType::Blue, 2)]);
    let ent_id = object_of(&g, 1);
    let ensoul_id = object_of(&g, 2);

    g = advance(
        &g,
        ALICE,
        GameCommand::CastWithResources {
            spell: ensoul_id,
            target: Some(TargetRef::Object(ent_id)),
            payment: CastingPayment {
                mana: pay(&[(ManaType::Blue, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    g = resolve_stack_no_token_aura_choice(g);

    g = advance_to_step(g, 4, Step::DeclareAttackers);
    let hand_before = g
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Hand(ALICE))
        .count();

    g = reply(
        &g,
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker: ent_id,
            defender: BOB,
            defending_planeswalker: None,
        }]),
    );
    g = pass(&g);
    g = pass(&g);
    if matches!(
        g.pending_decision().map(|d| d.frame()),
        Some(RuleFrame::Combat(
            spellwake_engine::combat::CombatDecision::Blockers(_)
        ))
    ) {
        g = reply(&g, DecisionReply::DeclareBlockers(Vec::new()));
    }
    g = pass(&g);
    g = pass(&g);

    assert!(
        g.execution().window().entries().is_empty(),
        "Starship Enterprise at 0 charge counters must NOT trigger its 16+ draw ability on combat damage"
    );
    let hand_after = g
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Hand(ALICE))
        .count();
    assert_eq!(
        hand_after, hand_before,
        "Alice must draw 0 cards when Starship Enterprise deals combat damage at 0 charge counters"
    );

    // Part B: Station Starship Enterprise to 16+ charge counters -> becomes 4/6 Flying
    // and DOES trigger its draw ability on combat damage!
    let big_crew = vanilla_creature("Colossal Crew", "{8}", "Creature — Giant", "16", "16");
    let mut seeds_b = vec![
        SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: enterprise,
        },
        SeedCard {
            card: CardId(2),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: big_crew,
        },
    ];
    for cid in 10..25 {
        seeds_b.push(SeedCard {
            card: CardId(cid),
            owner: ALICE,
            destination: ObjectDestination::LibraryTop,
            program: plains.clone(),
        });
        seeds_b.push(SeedCard {
            card: CardId(cid + 30),
            owner: BOB,
            destination: ObjectDestination::LibraryTop,
            program: plains.clone(),
        });
    }

    let mut gb = start_game(seeds_b, &[]);
    let ent_b = object_of(&gb, 1);
    let crew_b = object_of(&gb, 2);
    let station_id = gb
        .execution()
        .evaluated_characteristics()
        .expect("eval")
        .get(ent_b)
        .expect("ent view")
        .abilities
        .activated[0];

    gb = advance(
        &gb,
        ALICE,
        GameCommand::ActivateWithCreatures {
            source: ent_b,
            ability: station_id,
            creatures: vec![crew_b],
        },
    )
    .into_state();
    gb = resolve_stack_no_token_aura_choice(gb);

    let eval_b = gb.execution().evaluated_characteristics().expect("eval");
    let ent_view = eval_b.get(ent_b).expect("enterprise view");
    assert!(
        ent_view.is_creature(),
        "Starship Enterprise must be a creature at 16 charge counters"
    );
    assert!(ent_view.keywords.contains(&KeywordAbility::Flying));

    gb = advance_to_step(gb, 4, Step::DeclareAttackers);
    let hand_before_b = gb
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Hand(ALICE))
        .count();

    gb = reply(
        &gb,
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker: ent_b,
            defender: BOB,
            defending_planeswalker: None,
        }]),
    );
    gb = pass(&gb);
    gb = pass(&gb);
    if matches!(
        gb.pending_decision().map(|d| d.frame()),
        Some(RuleFrame::Combat(
            spellwake_engine::combat::CombatDecision::Blockers(_)
        ))
    ) {
        gb = reply(&gb, DecisionReply::DeclareBlockers(Vec::new()));
    }
    gb = pass(&gb);
    gb = pass(&gb);

    assert_eq!(
        gb.execution().window().entries().len(),
        1,
        "Starship Enterprise at 16 charge counters must trigger its 16+ combat-damage draw ability"
    );
    gb = resolve_stack_no_token_aura_choice(gb);
    let hand_after_b = gb
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Hand(ALICE))
        .count();
    assert_eq!(
        hand_after_b,
        hand_before_b + 4,
        "Alice must draw 4 cards when 4/6 Starship Enterprise deals combat damage at 16 charge counters"
    );
}

#[test]
fn uss_stargazer_station_6_picard_maneuver_trigger_gated_by_charge_counters() {
    let stargazer = compile_single(
        "U.S.S. Stargazer, Here and There",
        Some("{3}"),
        "Legendary Artifact — Spacecraft",
        "Station (Tap another creature you control: Put charge counters equal to its power on this Spacecraft. Station only as a sorcery. It's an artifact creature at 6+.)\n6+ | Flying\nPicard Maneuver — Whenever U.S.S. Stargazer attacks, create a tapped and attacking 4/3 colorless Spacecraft Illusion artifact creature token with flying. Exile that token at end of combat.",
        Some(("4", "3")),
    );

    assert!(
        stargazer.triggered.is_empty(),
        "U.S.S. Stargazer must have 0 top-level triggers, got {:?}",
        stargazer.triggered
    );
    let has_gated_trigger = stargazer
        .continuous
        .as_deref()
        .into_iter()
        .any(|c| match c {
            StaticContinuousAbility::Battlefield {
                selector, parts, ..
            } => {
                selector.station_at.map(|n| n.get()) == Some(6)
                    && parts
                        .0
                        .iter()
                        .any(|p| matches!(p, StaticPart::GrantTrigger(_)))
            }
            _ => false,
        });
    assert!(
        has_gated_trigger,
        "U.S.S. Stargazer Picard Maneuver trigger must be inside station_at: Some(6) StaticPart::GrantTrigger"
    );

    let ensoul = compile_single(
        "Ensoul Artifact",
        Some("{1}{U}"),
        "Enchantment — Aura",
        "Enchant artifact\nEnchanted artifact is a creature with base power and toughness 5/5 in addition to its other types.",
        None,
    );
    let plains = basic_land("Plains", "Plains");

    // Part A: Animated at 0 charge counters -> attacking must NOT stack Picard Maneuver!
    let mut seeds = vec![
        SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: stargazer.clone(),
        },
        SeedCard {
            card: CardId(2),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: ensoul,
        },
    ];
    for cid in 10..20 {
        seeds.push(SeedCard {
            card: CardId(cid),
            owner: ALICE,
            destination: ObjectDestination::LibraryTop,
            program: plains.clone(),
        });
        seeds.push(SeedCard {
            card: CardId(cid + 20),
            owner: BOB,
            destination: ObjectDestination::LibraryTop,
            program: plains.clone(),
        });
    }

    let mut g = start_game(seeds, &[(ALICE, ManaType::Blue, 2)]);
    let star_id = object_of(&g, 1);
    let ensoul_id = object_of(&g, 2);

    g = advance(
        &g,
        ALICE,
        GameCommand::CastWithResources {
            spell: ensoul_id,
            target: Some(TargetRef::Object(star_id)),
            payment: CastingPayment {
                mana: pay(&[(ManaType::Blue, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    g = resolve_stack_no_token_aura_choice(g);

    g = advance_to_step(g, 4, Step::DeclareAttackers);
    g = reply(
        &g,
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker: star_id,
            defender: BOB,
            defending_planeswalker: None,
        }]),
    );
    assert!(
        g.execution().window().entries().is_empty(),
        "U.S.S. Stargazer at 0 charge counters must NOT trigger Picard Maneuver on attack"
    );

    // Part B: Station U.S.S. Stargazer to 6+ charge counters -> attacking DOES trigger Picard Maneuver!
    let crew = vanilla_creature("Bridge Crew", "{4}", "Creature — Human", "6", "6");
    let mut seeds_b = vec![
        SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: stargazer,
        },
        SeedCard {
            card: CardId(2),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: crew,
        },
    ];
    for cid in 10..20 {
        seeds_b.push(SeedCard {
            card: CardId(cid),
            owner: ALICE,
            destination: ObjectDestination::LibraryTop,
            program: plains.clone(),
        });
        seeds_b.push(SeedCard {
            card: CardId(cid + 20),
            owner: BOB,
            destination: ObjectDestination::LibraryTop,
            program: plains.clone(),
        });
    }

    let mut gb = start_game(seeds_b, &[]);
    let star_b = object_of(&gb, 1);
    let crew_b = object_of(&gb, 2);
    let station_id = gb
        .execution()
        .evaluated_characteristics()
        .expect("eval")
        .get(star_b)
        .expect("star view")
        .abilities
        .activated[0];

    gb = advance(
        &gb,
        ALICE,
        GameCommand::ActivateWithCreatures {
            source: star_b,
            ability: station_id,
            creatures: vec![crew_b],
        },
    )
    .into_state();
    gb = resolve_stack_no_token_aura_choice(gb);

    gb = advance_to_step(gb, 4, Step::DeclareAttackers);
    gb = reply(
        &gb,
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker: star_b,
            defender: BOB,
            defending_planeswalker: None,
        }]),
    );
    assert_eq!(
        gb.execution().window().entries().len(),
        1,
        "U.S.S. Stargazer at 6 charge counters must trigger Picard Maneuver on attack"
    );
    gb = resolve_stack_no_token_aura_choice(gb);
    let tokens: Vec<_> = gb
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Battlefield && o.is_token())
        .collect();
    assert_eq!(
        tokens.len(),
        1,
        "Picard Maneuver must create 1 Spacecraft Illusion token at 6+ charge counters"
    );
}
