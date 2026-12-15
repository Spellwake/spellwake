//! End-to-end regression tests for Wave 4 batch `42_wave4_batch_08`:
//! 1. `linked_exile_missing_link_to_source`:
//!    - Izzet Chemister: `{R}, {T}: Exile target instant or sorcery card from your graveyard.`
//!      links the exiled card to Izzet Chemister so `{1}{R}, {T}, Sacrifice this creature: Cast
//!      any number of cards exiled with this creature without paying their mana costs.` presents
//!      the exiled spell as a candidate and casts it for free (CR 607.2a).
//!    - Muse Vessel: `{3}, {T}: Target player exiles a card from their hand. Activate only as a
//!      sorcery.` links the exiled card to Muse Vessel so `{1}: Choose a card exiled with this
//!      artifact. You may play that card this turn.` finds the exiled card and grants play
//!      permission for it (CR 607.2a).
//! 2. `max_speed_activated_restriction_dropped`:
//!    - Hour of Victory: `Max speed — {1}{B}, Sacrifice this enchantment: Search your library
//!      for a card, put it into your hand, then shuffle. Activate only as a sorcery.` is rejected
//!      at speed 1 and succeeds at speed 4 (CR 702.179e).
//!    - Amonkhet Raceway: `Max speed — {T}: Target creature gains haste until end of turn.` is
//!      rejected at speed 1 and succeeds at speed 4 (CR 702.179d-e).
//! 3. `meld_intervening_if_missing_self_owner_check`:
//!    - Vanille, Cheerful l'Cie: PrecombatMain meld trigger must NOT trigger when Alice controls
//!      a Bob-owned Vanille alongside Alice's own Fang, Fearless l'Cie, and MUST trigger when
//!      Alice both owns and controls both (CR 603.4).
//!    - Gisela, the Broken Blade: End-step meld trigger must NOT trigger when Alice controls a
//!      Bob-owned Gisela alongside Alice's own Bruna, the Fading Light, and MUST trigger when
//!      Alice both owns and controls both (CR 603.4).

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    characteristics::KeywordAbility,
    combat::{CombatDecision, CombatRules},
    effects::{DecisionReply, SeedCard},
    game::{GameCommand, GameContext, GameError, GameId, GameInput, GameState, RuleFrame},
    mana::{CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, GameObject, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::Program,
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
        "wave4-batch-08-e2e".into(),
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
    GameState::initialize_scheduled(GameId(4208), context, seed, TurnStart { number: 1, step })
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

fn reply_objects(state: &GameState, objects: Vec<ObjectId>) -> GameState {
    let decision = state.pending_decision().expect("pending decision");
    let choice = match decision.frame() {
        RuleFrame::ResolutionSelect(_) => DecisionReply::SelectResolution(objects),
        RuleFrame::PromptChoice(_) => {
            DecisionReply::PromptChoice(PromptChoiceReply::Objects(objects))
        }
        other => panic!("expected object selection decision, got {other:?}"),
    };
    reply(state, choice)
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

fn advance_to_next_alice_main(state: GameState) -> GameState {
    let cur = state.turn().expect("turn state").position().number;
    let next_alice_turn = if cur % 2 == 1 { cur + 2 } else { cur + 1 };
    advance_to_turn_and_step(state, next_alice_turn, Step::PrecombatMain)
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

// ============================================================================
// 1. linked_exile_missing_link_to_source (CR 607.2a)
// ============================================================================

#[test]
fn izzet_chemister_links_exiled_spell_and_casts_it_without_paying_mana_cost() {
    let chemister = compile_single(
        "Izzet Chemister",
        Some("{2}{R}"),
        "Creature — Goblin Wizard",
        "Haste\n{R}, {T}: Exile target instant or sorcery card from your graveyard.\n{1}{R}, {T}, Sacrifice this creature: Cast any number of cards exiled with this creature without paying their mana costs.",
        Some(("1", "3")),
    );
    let bolt = compile_single(
        "Lava Spike",
        Some("{R}"),
        "Sorcery — Arcane",
        "Lava Spike deals 3 damage to target player or planeswalker.",
        None,
    );
    let untap = compile_single(
        "Refocus",
        Some("{U}"),
        "Instant",
        "Untap target creature.",
        None,
    );

    assert_eq!(chemister.activated.len(), 2);
    let exile_ab = chemister.activated[0].id;
    let cast_ab = chemister.activated[1].id;

    let mut game = start_game_at_step(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                chemister,
            ),
            seed(2, ALICE, ObjectDestination::Graveyard, bolt),
            seed(3, ALICE, ObjectDestination::Hand, untap),
        ],
        &[(ALICE, ManaType::Red, 4), (ALICE, ManaType::Blue, 1)],
        3,
        Step::PrecombatMain,
    );

    let chemister_id = obj_id(&game, 1);
    let bolt_id = obj_id(&game, 2);

    // Activate {R}, {T}: Exile target instant or sorcery card from your graveyard.
    game = submit(
        &game,
        ALICE,
        GameCommand::ActivateAbility {
            source: chemister_id,
            ability: exile_ab,
            target: TargetRef::Object(bolt_id),
            payment: pay_mana(&[(ManaType::Red, 1)]),
        },
    );
    game = resolve_stack(game);

    assert_eq!(
        object_of_card(&game, 2).zone(),
        ObjectZone::Exile,
        "Lava Spike must be exiled by Izzet Chemister's first ability"
    );

    // Untap Izzet Chemister so we can activate its second ability.
    let untap_id = obj_id(&game, 3);
    game = submit(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: untap_id,
            target: Some(TargetRef::Object(chemister_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    );
    game = resolve_stack(game);

    // Activate {1}{R}, {T}, Sacrifice Izzet Chemister.
    game = submit(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: chemister_id,
            ability: cast_ab,
            payment: pay_mana(&[(ManaType::Red, 2)]),
        },
    );
    game = resolve_stack(game);

    // CR 607.2a: The linked exile query MUST present Lava Spike as a candidate!
    let pending = game
        .pending_decision()
        .expect("Izzet Chemister's second ability must prompt to cast linked exiled card(s)");
    let exiled_bolt_id = obj_id(&game, 2);
    match pending.frame() {
        RuleFrame::PromptChoice(frame) => {
            match &frame.domain {
                spellwake_engine::toolbox::ResolvedPromptDomain::Objects { candidates, .. } => {
                    assert!(
                        candidates.contains(&exiled_bolt_id),
                        "linked exiled Lava Spike must appear in Izzet Chemister's cast candidates; got {candidates:?}"
                    );
                }
                other => panic!("expected Objects domain for Izzet Chemister, got {other:?}"),
            }
            game = reply(
                &game,
                DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![exiled_bolt_id])),
            );
        }
        other => panic!("expected PromptChoice decision for Izzet Chemister, got {other:?}"),
    }

    // Target Bob with the free-cast Lava Spike.
    while let Some(pending) = game.pending_decision() {
        match pending.frame() {
            RuleFrame::PromptChoice(_) => {
                game = reply(
                    &game,
                    DecisionReply::PromptChoice(PromptChoiceReply::Targets(vec![
                        TargetRef::Player(BOB),
                    ])),
                );
            }
            other => panic!("unexpected follow-up decision for Lava Spike: {other:?}"),
        }
    }
    game = resolve_stack(game);

    assert_eq!(
        game.execution().life_total(BOB).cloned(),
        Some(17.into()),
        "casting exiled Lava Spike via Izzet Chemister must deal 3 damage to Bob"
    );
}

#[test]
fn muse_vessel_links_exiled_card_and_allows_playing_it_this_turn() {
    let muse_vessel = compile_single(
        "Muse Vessel",
        Some("{4}"),
        "Artifact",
        "{3}, {T}: Target player exiles a card from their hand. Activate only as a sorcery.\n{1}: Choose a card exiled with this artifact. You may play that card this turn.",
        None,
    );
    let bear = compile_single(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );

    assert_eq!(muse_vessel.activated.len(), 2);
    let exile_ab = muse_vessel.activated[0].id;
    let choose_ab = muse_vessel.activated[1].id;

    let mut game = start_game_at_step(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                muse_vessel,
            ),
            seed(2, BOB, ObjectDestination::Hand, bear),
        ],
        &[
            (ALICE, ManaType::Colourless, 5),
            (ALICE, ManaType::Green, 2),
        ],
        3,
        Step::PrecombatMain,
    );

    let vessel_id = obj_id(&game, 1);

    // Activate {3}, {T}: Target player (Bob) exiles a card from their hand.
    game = submit(
        &game,
        ALICE,
        GameCommand::ActivateAbility {
            source: vessel_id,
            ability: exile_ab,
            target: TargetRef::Player(BOB),
            payment: pay_mana(&[(ManaType::Colourless, 3)]),
        },
    );
    game = resolve_stack(game);

    if game.pending_decision().is_some() {
        let bear_id = obj_id(&game, 2);
        game = reply_objects(&game, vec![bear_id]);
    }
    game = resolve_stack(game);

    assert_eq!(
        object_of_card(&game, 2).zone(),
        ObjectZone::Exile,
        "Grizzly Bears must be exiled from Bob's hand by Muse Vessel"
    );

    // Activate {1}: Choose a card exiled with this artifact. You may play that card this turn.
    game = submit(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: vessel_id,
            ability: choose_ab,
            payment: pay_mana(&[(ManaType::Colourless, 1)]),
        },
    );
    game = resolve_stack(game);

    let exiled_bear_id = obj_id(&game, 2);
    if let Some(pending) = game.pending_decision() {
        match pending.frame() {
            RuleFrame::ResolutionSelect(spec) => {
                assert!(
                    spec.domain().contains(&exiled_bear_id),
                    "linked exiled Grizzly Bears must be selectable by Muse Vessel; got {:?}",
                    spec.domain()
                );
                game = reply(&game, DecisionReply::SelectResolution(vec![exiled_bear_id]));
            }
            RuleFrame::PromptChoice(_) => {
                game = reply(
                    &game,
                    DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![exiled_bear_id])),
                );
            }
            other => panic!("unexpected pending decision for Muse Vessel: {other:?}"),
        }
    }
    game = resolve_stack(game);

    // Alice must now be able to cast the exiled Grizzly Bears from exile!
    game = submit(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: exiled_bear_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Colourless, 1), (ManaType::Green, 1)]),
                ..Default::default()
            },
        },
    );
    game = resolve_stack(game);

    assert_eq!(
        object_of_card(&game, 2).zone(),
        ObjectZone::Battlefield,
        "Alice must be able to cast the linked exiled card chosen with Muse Vessel"
    );
    assert_eq!(
        object_of_card(&game, 2).controller(),
        Some(ALICE),
        "Grizzly Bears cast by Alice via Muse Vessel must enter under Alice's control"
    );
}

// ============================================================================
// 2. max_speed_activated_restriction_dropped (CR 702.179d-e)
// ============================================================================

#[test]
fn hour_of_victory_max_speed_tutor_blocked_at_speed_1_and_allowed_at_speed_4() {
    let hour_of_victory = compile_single(
        "Hour of Victory",
        Some("{2}{B}"),
        "Enchantment",
        "Start your engines! (If you have no speed, it starts at 1. It increases once on each of your turns when an opponent loses life. Max speed is 4.)\nWhen this enchantment enters, create a 2/2 black Zombie creature token.\nMax speed — {1}{B}, Sacrifice this enchantment: Search your library for a card, put it into your hand, then shuffle. Activate only as a sorcery.",
        None,
    );
    let ping = compile_single(
        "Ping",
        Some("{0}"),
        "Sorcery",
        "Ping deals 1 damage to target player.",
        None,
    );
    let target_card = compile_single(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );
    let swamp = compile_single("Swamp", None, "Basic Land — Swamp", "{T}: Add {B}.", None);

    let tutor_ab = hour_of_victory.activated[0].id;
    assert!(
        hour_of_victory
            .activation_tables
            .restrictions
            .contains_key(&tutor_ab),
        "Hour of Victory's Max speed tutor ability must have restrictions"
    );

    let mut game = start_game_at_step(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, hour_of_victory),
            seed(2, ALICE, ObjectDestination::Hand, ping.clone()),
            seed(3, ALICE, ObjectDestination::Hand, ping.clone()),
            seed(4, ALICE, ObjectDestination::Hand, ping),
            seed(
                8,
                ALICE,
                ObjectDestination::LibraryBottom,
                mountain_program(),
            ),
            seed(
                9,
                ALICE,
                ObjectDestination::LibraryBottom,
                mountain_program(),
            ),
            seed(
                10,
                ALICE,
                ObjectDestination::LibraryBottom,
                mountain_program(),
            ),
            seed(5, ALICE, ObjectDestination::LibraryBottom, target_card),
            seed(
                6,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                swamp.clone(),
            ),
            seed(
                7,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                swamp,
            ),
        ],
        &[(ALICE, ManaType::Black, 5)],
        6,
        Step::PrecombatMain,
    );

    // Cast Hour of Victory -> Start your engines! sets Alice's speed to 1, ETB makes a 2/2 Zombie.
    game = submit(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: obj_id(&game, 1),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 3)]),
                ..Default::default()
            },
        },
    );
    game = resolve_stack(game);

    assert_eq!(game.execution().speed(ALICE), 1);

    // At speed 1, activating the Max speed tutor MUST be rejected!
    let hov_id = obj_id(&game, 1);
    let rejected = try_submit(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: hov_id,
            ability: tutor_ab,
            payment: pay_mana(&[(ManaType::Black, 2)]),
        },
    );
    assert!(
        rejected.is_err(),
        "CR 702.179e: Hour of Victory's Max speed tutor must NOT be activatable at speed 1"
    );

    // Raise Alice's speed from 1 -> 2 -> 3 -> 4 across three Alice turns.
    for ping_card_id in [2u64, 3, 4] {
        game = submit(
            &game,
            ALICE,
            GameCommand::Cast {
                spell: obj_id(&game, ping_card_id),
                target: TargetRef::Player(BOB),
            },
        );
        game = resolve_stack(game);
        if ping_card_id < 4 {
            game = advance_to_next_alice_main(game);
        }
    }
    assert_eq!(
        game.execution().speed(ALICE),
        4,
        "Alice must reach max speed 4"
    );

    // Tap both Swamps for {B}{B} and activate the Max speed tutor at speed 4 -> MUST succeed!
    for swamp_card_id in [6u64, 7] {
        let sid = obj_id(&game, swamp_card_id);
        game = submit(
            &game,
            ALICE,
            GameCommand::ActivateMana {
                source: sid,
                ability: spellwake_engine::mana::ManaAbilityRef::BasicLand(
                    spellwake_engine::land::BasicLandType::Swamp,
                ),
            },
        );
    }

    game = submit(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: hov_id,
            ability: tutor_ab,
            payment: pay_mana(&[(ManaType::Black, 2)]),
        },
    );
    game = resolve_stack(game);

    if let Some(pending) = game.pending_decision() {
        let target_id = obj_id(&game, 5);
        match pending.frame() {
            RuleFrame::LibraryTop(_) => {
                game = reply(
                    &game,
                    DecisionReply::LibraryTop(spellwake_engine::effects::LibraryTopReply::Search {
                        selected: Some(target_id),
                    }),
                );
            }
            other => {
                panic!("expected LibraryTop search decision for Hour of Victory, got {other:?}")
            }
        }
    }
    game = resolve_stack(game);

    assert_eq!(
        object_of_card(&game, 5).zone(),
        ObjectZone::Hand(ALICE),
        "Hour of Victory's Max speed tutor must put the searched card into Alice's hand at speed 4"
    );
}

#[test]
fn amonkhet_raceway_max_speed_haste_blocked_at_speed_1_and_allowed_at_speed_4() {
    let raceway = compile_single(
        "Amonkhet Raceway",
        None,
        "Land",
        "Start your engines! (If you have no speed, it starts at 1. It increases once on each of your turns when an opponent loses life. Max speed is 4.)\n{T}: Add {C}.\nMax speed — {T}: Target creature gains haste until end of turn.",
        None,
    );
    let bear = compile_single(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );
    let ping = compile_single(
        "Ping",
        Some("{0}"),
        "Sorcery",
        "Ping deals 1 damage to target player.",
        None,
    );

    let haste_ab = raceway
        .activated
        .iter()
        .find(|ab| !ab.is_mana_ability(false))
        .expect("Amonkhet Raceway must have a non-mana haste activated ability")
        .id;
    assert!(
        raceway
            .activation_tables
            .restrictions
            .contains_key(&haste_ab),
        "Amonkhet Raceway's Max speed haste ability must have a restriction"
    );

    let mut game = start_game_at_step(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, raceway),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                bear,
            ),
            seed(3, ALICE, ObjectDestination::Hand, ping.clone()),
            seed(4, ALICE, ObjectDestination::Hand, ping.clone()),
            seed(5, ALICE, ObjectDestination::Hand, ping),
        ],
        &[],
        6,
        Step::PrecombatMain,
    );

    // Play Amonkhet Raceway -> Start your engines! sets Alice's speed to 1.
    game = submit(
        &game,
        ALICE,
        GameCommand::PlayLand {
            land: obj_id(&game, 1),
        },
    );
    game = resolve_stack(game);
    assert_eq!(game.execution().speed(ALICE), 1);

    let raceway_id = obj_id(&game, 1);
    let bear_id = obj_id(&game, 2);

    // At speed 1, activating the Max speed haste ability MUST be rejected!
    let rejected = try_submit(
        &game,
        ALICE,
        GameCommand::ActivateAbility {
            source: raceway_id,
            ability: haste_ab,
            target: TargetRef::Object(bear_id),
            payment: None,
        },
    );
    assert!(
        rejected.is_err(),
        "CR 702.179d-e: Amonkhet Raceway's Max speed haste ability must NOT be activatable at speed 1"
    );

    // Raise Alice's speed from 1 -> 2 -> 3 -> 4 across three Alice turns.
    for ping_card_id in [3u64, 4, 5] {
        game = submit(
            &game,
            ALICE,
            GameCommand::Cast {
                spell: obj_id(&game, ping_card_id),
                target: TargetRef::Player(BOB),
            },
        );
        game = resolve_stack(game);
        if ping_card_id < 5 {
            game = advance_to_next_alice_main(game);
        }
    }
    assert_eq!(
        game.execution().speed(ALICE),
        4,
        "Alice must reach max speed 4"
    );

    // At speed 4, activating the Max speed haste ability MUST succeed!
    game = submit(
        &game,
        ALICE,
        GameCommand::ActivateAbility {
            source: raceway_id,
            ability: haste_ab,
            target: TargetRef::Object(bear_id),
            payment: None,
        },
    );
    game = resolve_stack(game);

    let eval = game
        .execution()
        .evaluated_characteristics()
        .expect("evaluated characteristics");
    assert!(
        eval.objects[&bear_id]
            .keywords
            .contains(&KeywordAbility::Haste),
        "Amonkhet Raceway's Max speed ability must grant haste to Grizzly Bears at speed 4"
    );
}

// ============================================================================
// 3. meld_intervening_if_missing_self_owner_check (CR 603.4)
// ============================================================================

#[test]
fn vanille_meld_trigger_requires_owning_and_controlling_vanille() {
    let vanille = compile_single(
        "Vanille, Cheerful l'Cie",
        Some("{3}{G}"),
        "Legendary Creature — Human Cleric",
        "When Vanille enters, mill two cards, then return a permanent card from your graveyard to your hand.\nAt the beginning of your first main phase, if you both own and control Vanille and a creature named Fang, Fearless l'Cie, you may pay {3}{B}{G}. If you do, exile them, then meld them into Ragnarok, Divine Deliverance.",
        Some(("3", "2")),
    );
    let fang = compile_single(
        "Fang, Fearless l'Cie",
        Some("{2}{B}"),
        "Legendary Creature — Human Warrior",
        "",
        Some(("2", "3")),
    );

    // Case A: Bob OWNS Vanille, Alice CONTROLS Vanille + owns & controls Fang.
    // Under CR 603.4, Vanille's PrecombatMain trigger must NOT stack!
    let mut game_borrowed = start_game_at_step(
        vec![
            seed(
                1,
                BOB,
                ObjectDestination::Battlefield { controller: ALICE },
                vanille.clone(),
            ),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                fang.clone(),
            ),
        ],
        &[],
        3,
        Step::Upkeep,
    );
    game_borrowed = advance_to_turn_and_step(game_borrowed, 1, Step::PrecombatMain);
    assert!(
        game_borrowed.execution().window().entries().is_empty(),
        "CR 603.4: Vanille's meld trigger must NOT stack when Alice controls a Bob-owned Vanille; entries={:?}",
        game_borrowed.execution().window().entries()
    );

    // Case B: Alice BOTH owns and controls Vanille and Fang -> trigger MUST stack!
    let mut game_owned = start_game_at_step(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                vanille,
            ),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                fang,
            ),
        ],
        &[],
        3,
        Step::Upkeep,
    );
    game_owned = advance_to_turn_and_step(game_owned, 1, Step::PrecombatMain);
    assert_eq!(
        game_owned.execution().window().entries().len(),
        1,
        "CR 603.4: Vanille's meld trigger MUST stack when Alice both owns and controls Vanille and Fang"
    );
}

#[test]
fn gisela_meld_trigger_requires_owning_and_controlling_gisela() {
    let gisela = compile_single(
        "Gisela, the Broken Blade",
        Some("{2}{W}{W}"),
        "Legendary Creature — Angel Horror",
        "Flying, first strike, lifelink\nAt the beginning of your end step, if you both own and control Gisela and a creature named Bruna, the Fading Light, exile them, then meld them into Brisela, Voice of Nightmares.",
        Some(("4", "3")),
    );
    let bruna = compile_single(
        "Bruna, the Fading Light",
        Some("{5}{W}{W}"),
        "Legendary Creature — Angel Horror",
        "Flying, vigilance",
        Some(("5", "7")),
    );

    // Case A: Bob OWNS Gisela, Alice CONTROLS Gisela + owns & controls Bruna.
    // Under CR 603.4, Gisela's end-step trigger must NOT stack!
    let mut game_borrowed = start_game_at_step(
        vec![
            seed(
                1,
                BOB,
                ObjectDestination::Battlefield { controller: ALICE },
                gisela.clone(),
            ),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                bruna.clone(),
            ),
        ],
        &[],
        3,
        Step::PostcombatMain,
    );
    game_borrowed = advance_to_turn_and_step(game_borrowed, 1, Step::End);
    assert!(
        game_borrowed.execution().window().entries().is_empty(),
        "CR 603.4: Gisela's meld trigger must NOT stack when Alice controls a Bob-owned Gisela; entries={:?}",
        game_borrowed.execution().window().entries()
    );

    // Case B: Alice BOTH owns and controls Gisela and Bruna -> trigger MUST stack!
    let mut game_owned = start_game_at_step(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                gisela,
            ),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                bruna,
            ),
        ],
        &[],
        3,
        Step::PostcombatMain,
    );
    game_owned = advance_to_turn_and_step(game_owned, 1, Step::End);
    assert_eq!(
        game_owned.execution().window().entries().len(),
        1,
        "CR 603.4: Gisela's meld trigger MUST stack when Alice both owns and controls Gisela and Bruna"
    );
}
