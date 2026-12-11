//! End-to-end regression tests for Wave 3 batch `30_wave3_batch_11`:
//! 1. `kicker_etb_branch_reads_trigger_entry_kicker_choices` (Goblin Ruinblaster, Gigantiform)
//! 2. `mana_of_any_type_rejects_colorless_cost` (Vulcan Mind-Meld, Heartless Conscription + any-color negative control)
//! 3. `max_speed_activated_ability_missing_restriction` (Kickoff Celebrations, Starting Column)

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    characteristics::KeywordAbility,
    combat::CombatRules,
    effects::{DecisionReply, LibraryTopReply, OptionalEffectChoice, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, NativeCandidate, RuleFrame},
    mana::{CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, GameObject, ObjectDestination, ObjectZone},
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

fn pass(game: &GameState) -> GameState {
    match game.execution().window().phase() {
        WindowPhase::Priority(PriorityPhase::Ready { holder }) => {
            advance(game, holder, GameCommand::Pass).into_state()
        }
        WindowPhase::Priority(PriorityPhase::RequiresChecks { candidate }) => {
            advance(game, candidate, GameCommand::Pass).into_state()
        }
        other => panic!(
            "expected priority, got {other:?}, pending={:?}",
            game.pending_decision()
        ),
    }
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

fn object(game: &GameState, card: u64) -> &GameObject {
    let cards = game.execution().window().cards();
    cards
        .get(cards.current_identity(CardId(card)).expect("card id"))
        .expect("object")
}

fn pay_mana(items: &[(ManaType, i64)]) -> Option<ManaPayment> {
    Some(ManaPayment {
        from_lots: Default::default(),
        spend: items
            .iter()
            .map(|&(mana_type, amount)| ManaSpend {
                mana_type,
                amount: amount.into(),
            })
            .collect(),
    })
}

fn resolve_all(mut game: GameState) -> GameState {
    for _ in 0..40 {
        if let Some(pending) = game.pending_decision() {
            match pending.frame() {
                RuleFrame::TimestampOrder(order) => {
                    let members = order.members().iter().map(|m| m.member).collect();
                    game = reply(&game, DecisionReply::TimestampOrder(members));
                    continue;
                }
                RuleFrame::Triggers(order) => {
                    let ids = order.instances().to_vec();
                    game = reply(&game, DecisionReply::OrderTriggers(ids));
                    continue;
                }
                _ => break,
            }
        }
        if game.execution().window().entries().is_empty() {
            break;
        }
        game = pass(&game);
    }
    game
}

fn advance_to_next_alice_main(mut game: GameState) -> GameState {
    let start_turn = game.turn().expect("turn").position().number;
    for _ in 0..120 {
        let pos = game.turn().expect("turn").position();
        if pos.number > start_turn
            && game.execution().window().active_player() == ALICE
            && pos.step == Step::PrecombatMain
            && game.execution().window().entries().is_empty()
            && game.pending_decision().is_none()
        {
            return game;
        }
        if let Some(pending) = game.pending_decision() {
            match pending.frame() {
                RuleFrame::Combat(_) => {
                    game = reply(&game, DecisionReply::DeclareAttackers(vec![]));
                    continue;
                }
                RuleFrame::TimestampOrder(order) => {
                    let members = order.members().iter().map(|m| m.member).collect();
                    game = reply(&game, DecisionReply::TimestampOrder(members));
                    continue;
                }
                RuleFrame::Triggers(order) => {
                    let ids = order.instances().to_vec();
                    game = reply(&game, DecisionReply::OrderTriggers(ids));
                    continue;
                }
                _ => panic!(
                    "unexpected decision while advancing turn: {:?}",
                    pending.frame()
                ),
            }
        }
        game = pass(&game);
    }
    panic!("did not reach Alice's next PrecombatMain");
}

fn start_game(cards: Vec<SeedCard>, mana: &[(SeatId, ManaType, i64)], step: Step) -> GameState {
    let vocab = load_vocab();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "wave3-batch-11-test".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "wave3-batch-11-v1".into(),
        "wave3-batch-11-test".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let battlefield_order: Vec<CardId> = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    GameState::initialize_scheduled(
        GameId(3011),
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
        TurnStart { number: 2, step },
    )
    .expect("init game")
    .into_state()
}

fn seed(card: u64, owner: SeatId, destination: ObjectDestination, program: Program) -> SeedCard {
    SeedCard {
        card: CardId(card),
        owner,
        destination,
        program,
    }
}

// ============================================================================
// 1. kicker_etb_branch_reads_trigger_entry_kicker_choices
// ============================================================================

#[test]
fn goblin_ruinblaster_kicked_etb_destroys_nonbasic_land_and_unkicked_does_not() {
    let ruinblaster = compile_single(
        "Goblin Ruinblaster",
        Some("{2}{R}"),
        "Creature — Goblin Shaman",
        "Kicker {R} (You may pay an additional {R} as you cast this spell.)\nHaste\nWhen this creature enters, if it was kicked, destroy target nonbasic land.",
        Some(("2", "1")),
    );
    let nonbasic = compile_single("Wastes of Testing", None, "Land", "{T}: Add {C}.", None);

    // Kicked case: destroys Bob's nonbasic land.
    let mut game = start_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, ruinblaster.clone()),
            seed(
                2,
                BOB,
                ObjectDestination::Battlefield { controller: BOB },
                nonbasic.clone(),
            ),
        ],
        &[(ALICE, ManaType::Red, 4)],
        Step::PrecombatMain,
    );

    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 4)]),
                additional: [(0, 1.into())].into_iter().collect(),
                ..Default::default()
            },
        },
    )
    .into_state();

    for _ in 0..10 {
        if game.pending_decision().is_some() {
            break;
        }
        game = pass(&game);
    }
    let land_id = object(&game, 2).id();
    game = reply(
        &game,
        DecisionReply::TriggerTarget(TargetRef::Object(land_id)),
    );
    game = resolve_all(game);

    assert_eq!(
        object(&game, 2).zone(),
        ObjectZone::Graveyard(BOB),
        "kicked Goblin Ruinblaster ETB trigger must destroy the targeted nonbasic land"
    );

    // Unkicked case: nonbasic land survives.
    let mut game2 = start_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, ruinblaster),
            seed(
                2,
                BOB,
                ObjectDestination::Battlefield { controller: BOB },
                nonbasic,
            ),
        ],
        &[(ALICE, ManaType::Red, 3)],
        Step::PrecombatMain,
    );

    game2 = advance(
        &game2,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game2, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 3)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game2 = resolve_all(game2);

    assert_eq!(
        object(&game2, 2).zone(),
        ObjectZone::Battlefield,
        "unkicked Goblin Ruinblaster must NOT destroy the nonbasic land"
    );
}

#[test]
fn gigantiform_kicked_etb_searches_library_for_second_gigantiform() {
    let gigantiform = compile_single(
        "Gigantiform",
        Some("{3}{G}{G}"),
        "Enchantment — Aura",
        "Kicker {4}\nEnchant creature\nEnchanted creature has base power and toughness 8/8 and has trample.\nWhen this Aura enters, if it was kicked, you may search your library for a card named Gigantiform, put it onto the battlefield, then shuffle.",
        None,
    );
    let bear = compile_single(
        "Runeclaw Bear",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );

    let mut game = start_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, gigantiform.clone()),
            seed(2, ALICE, ObjectDestination::LibraryTop, gigantiform),
            seed(
                3,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                bear.clone(),
            ),
            seed(
                4,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                bear,
            ),
        ],
        &[(ALICE, ManaType::Green, 9)],
        Step::PrecombatMain,
    );

    let bear1_id = object(&game, 3).id();
    let bear2_id = object(&game, 4).id();
    let gig2_id = object(&game, 2).id();

    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: Some(TargetRef::Object(bear1_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 9)]),
                additional: [(0, 1.into())].into_iter().collect(),
                ..Default::default()
            },
        },
    )
    .into_state();

    for _ in 0..20 {
        if let Some(pending) = game.pending_decision() {
            match pending.frame() {
                RuleFrame::OptionalEffect(_) => {
                    game = reply(
                        &game,
                        DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
                    );
                }
                RuleFrame::ResolutionSelect(choice) => {
                    let pick = if choice.domain().contains(&gig2_id) {
                        vec![gig2_id]
                    } else if choice.domain().contains(&bear2_id) {
                        vec![bear2_id]
                    } else {
                        choice.domain().first().copied().into_iter().collect()
                    };
                    game = reply(&game, DecisionReply::SelectResolution(pick));
                }
                RuleFrame::LibraryTop(_) => {
                    game = reply(
                        &game,
                        DecisionReply::LibraryTop(LibraryTopReply::Search {
                            selected: Some(gig2_id),
                        }),
                    );
                }
                RuleFrame::LinkedAuraChoice(_) => {
                    game = reply(
                        &game,
                        DecisionReply::LinkedAuraChoice(TargetRef::Object(bear2_id)),
                    );
                }
                RuleFrame::PromptChoice(choice) => {
                    let ResolvedPromptDomain::Objects { candidates, .. } = &choice.domain else {
                        panic!("unexpected prompt domain: {:?}", choice.domain);
                    };
                    let pick = if candidates.contains(&gig2_id) {
                        vec![gig2_id]
                    } else if candidates.contains(&bear2_id) {
                        vec![bear2_id]
                    } else {
                        candidates.first().copied().into_iter().collect()
                    };
                    game = reply(
                        &game,
                        DecisionReply::PromptChoice(PromptChoiceReply::Objects(pick)),
                    );
                }
                RuleFrame::TimestampOrder(order) => {
                    let members = order.members().iter().map(|m| m.member).collect();
                    game = reply(&game, DecisionReply::TimestampOrder(members));
                }
                RuleFrame::Triggers(order) => {
                    let ids = order.instances().to_vec();
                    game = reply(&game, DecisionReply::OrderTriggers(ids));
                }
                other => panic!("unexpected decision during Gigantiform resolution: {other:?}"),
            }
            continue;
        }
        if game.execution().window().entries().is_empty() {
            break;
        }
        game = pass(&game);
    }

    assert_eq!(
        object(&game, 2).zone(),
        ObjectZone::Battlefield,
        "kicked Gigantiform ETB trigger must put the second Gigantiform from library onto the battlefield"
    );
}

// ============================================================================
// 2. mana_of_any_type_rejects_colorless_cost (CR 106.1b)
// ============================================================================

#[test]
fn vulcan_mind_meld_allows_colored_mana_for_explicit_colorless_costs() {
    let meld = compile_single(
        "Vulcan Mind-Meld",
        Some("{U}"),
        "Sorcery",
        "Target opponent looks at the top card of your library, then exiles it face down. \
         You look at the top two cards of their library, then exile them face down. \
         For each card exiled this way, the player who exiled it may play it for as long as it remains exiled. \
         Mana of any type can be spent to cast spells this way.",
        None,
    );
    let matter_reshaper = compile_single(
        "Matter Reshaper",
        Some("{2}{C}"),
        "Creature — Eldrazi",
        "",
        Some(("3", "2")),
    );
    let colorless_instant =
        compile_single("Void Pulse", Some("{C}"), "Instant", "Draw a card.", None);
    let island = compile_single("Island", None, "Basic Land — Island", "{T}: Add {U}.", None);

    let mut game = start_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, meld),
            seed(2, ALICE, ObjectDestination::LibraryTop, island.clone()),
            seed(5, ALICE, ObjectDestination::LibraryTop, island),
            seed(3, BOB, ObjectDestination::LibraryTop, matter_reshaper),
            seed(4, BOB, ObjectDestination::LibraryTop, colorless_instant),
        ],
        &[(ALICE, ManaType::Blue, 5)],
        Step::PrecombatMain,
    );

    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_all(game);

    assert_eq!(
        object(&game, 3).zone(),
        ObjectZone::Exile,
        "Matter Reshaper must be exiled by Vulcan Mind-Meld"
    );
    assert_eq!(
        object(&game, 4).zone(),
        ObjectZone::Exile,
        "Void Pulse must be exiled by Vulcan Mind-Meld"
    );

    // CR 106.1b: Alice casts Bob's exiled 2C creature using UUU.
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 3).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 3)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_all(game);
    assert_eq!(
        object(&game, 3).zone(),
        ObjectZone::Battlefield,
        "Alice must be able to cast exiled 2C creature with UUU via 'mana of any type'"
    );

    // CR 106.1b: Alice casts Bob's exiled C instant using U.
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 4).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_all(game);
    assert_eq!(
        object(&game, 4).zone(),
        ObjectZone::Graveyard(BOB),
        "Alice must be able to cast exiled C instant with U via 'mana of any type'"
    );
}

#[test]
fn heartless_conscription_allows_colored_mana_for_colorless_cost_while_any_color_rejects_it() {
    let conscription = compile_single(
        "Heartless Conscription",
        Some("{6}{B}{B}"),
        "Sorcery",
        "Exile all creatures. For each card exiled this way, you may play it for as long as it remains exiled, and mana of any type can be spent to cast spells this way. Exile Heartless Conscription.",
        None,
    );
    let matter_reshaper = compile_single(
        "Matter Reshaper",
        Some("{2}{C}"),
        "Creature — Eldrazi",
        "",
        Some(("3", "2")),
    );

    let mut game = start_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, conscription),
            seed(
                2,
                BOB,
                ObjectDestination::Battlefield { controller: BOB },
                matter_reshaper.clone(),
            ),
        ],
        &[(ALICE, ManaType::Black, 11)],
        Step::PrecombatMain,
    );

    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 8)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_all(game);
    assert_eq!(
        object(&game, 2).zone(),
        ObjectZone::Exile,
        "Heartless Conscription must exile Matter Reshaper"
    );

    // Spend BBB to cast exiled 2C Matter Reshaper.
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 2).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 3)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_all(game);
    assert_eq!(
        object(&game, 2).zone(),
        ObjectZone::Battlefield,
        "Heartless Conscription ('mana of any type') must allow casting 2C with BBB"
    );

    // Negative control (CR 106.1a): "mana of any color" MUST still reject paying C with B.
    let any_color_exile = compile_single(
        "Color Only Theft",
        Some("{1}{B}"),
        "Sorcery",
        "Exile target creature. For as long as it remains exiled, you may cast it, and you may spend mana as though it were mana of any color to cast it.",
        None,
    );
    let mut game2 = start_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, any_color_exile),
            seed(
                2,
                BOB,
                ObjectDestination::Battlefield { controller: BOB },
                matter_reshaper,
            ),
        ],
        &[(ALICE, ManaType::Black, 5)],
        Step::PrecombatMain,
    );

    let reshaper_id2 = object(&game2, 2).id();
    game2 = advance(
        &game2,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game2, 1).id(),
            target: Some(TargetRef::Object(reshaper_id2)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game2 = resolve_all(game2);
    assert_eq!(object(&game2, 2).zone(), ObjectZone::Exile);

    assert!(
        try_advance(
            &game2,
            ALICE,
            GameCommand::CastWithResources {
                spell: object(&game2, 2).id(),
                target: None,
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::Black, 3)]),
                    ..Default::default()
                },
            },
        )
        .is_err(),
        "'mana of any color' (CR 106.1a) must still reject paying C with colored mana B"
    );
}

// ============================================================================
// 3. max_speed_activated_ability_missing_restriction (CR 702.179e)
// ============================================================================

#[test]
fn kickoff_celebrations_max_speed_sacrifice_ability_requires_speed_4() {
    let kickoff = compile_single(
        "Kickoff Celebrations",
        Some("{1}{R}"),
        "Enchantment",
        "Start your engines! (If you have no speed, it starts at 1. It increases once on each of your turns when an opponent loses life. Max speed is 4.)\nWhen this enchantment enters, you may discard a card. If you do, draw two cards.\nMax speed — Sacrifice this enchantment: Creatures and Vehicles you control gain haste until end of turn.",
        None,
    );
    let ab_id = kickoff.activated[0].id;
    assert!(
        kickoff.activation_tables.restrictions.contains_key(&ab_id),
        "Kickoff Celebrations' Max speed activated ability must have a restriction in activation_tables.restrictions"
    );

    let ping = compile_single(
        "Ping",
        Some("{0}"),
        "Sorcery",
        "Ping deals 1 damage to target player.",
        None,
    );
    let bear = compile_single(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );
    let filler = compile_single(
        "Mountain",
        None,
        "Basic Land — Mountain",
        "{T}: Add {R}.",
        None,
    );

    let mut game = start_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, kickoff),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                bear,
            ),
            seed(3, ALICE, ObjectDestination::Hand, ping.clone()),
            seed(4, ALICE, ObjectDestination::Hand, ping.clone()),
            seed(5, ALICE, ObjectDestination::Hand, ping),
            seed(6, ALICE, ObjectDestination::LibraryTop, filler.clone()),
            seed(7, ALICE, ObjectDestination::LibraryTop, filler.clone()),
            seed(8, ALICE, ObjectDestination::LibraryTop, filler.clone()),
            seed(9, BOB, ObjectDestination::LibraryTop, filler.clone()),
            seed(10, BOB, ObjectDestination::LibraryTop, filler.clone()),
            seed(11, BOB, ObjectDestination::LibraryTop, filler),
        ],
        &[(ALICE, ManaType::Red, 2)],
        Step::PrecombatMain,
    );

    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    // Resolve Kickoff Celebrations + decline optional discard on ETB.
    for _ in 0..16 {
        if let Some(pending) = game.pending_decision() {
            match pending.frame() {
                RuleFrame::OptionalEffect(_) => {
                    game = reply(
                        &game,
                        DecisionReply::OptionalEffect(OptionalEffectChoice::Decline),
                    );
                }
                RuleFrame::TimestampOrder(order) => {
                    let members = order.members().iter().map(|m| m.member).collect();
                    game = reply(&game, DecisionReply::TimestampOrder(members));
                }
                RuleFrame::Triggers(order) => {
                    let ids = order.instances().to_vec();
                    game = reply(&game, DecisionReply::OrderTriggers(ids));
                }
                other => panic!("unexpected decision: {other:?}"),
            }
            continue;
        }
        if game.execution().window().entries().is_empty() {
            break;
        }
        game = pass(&game);
    }
    assert_eq!(game.execution().speed(ALICE), 1);

    let kickoff_id = object(&game, 1).id();
    let bear_id = object(&game, 2).id();

    // At speed 1, Max speed sacrifice ability MUST be rejected!
    assert!(
        try_advance(
            &game,
            ALICE,
            GameCommand::ActivateUntargetedAbility {
                source: kickoff_id,
                ability: ab_id,
                payment: None,
            },
        )
        .is_err(),
        "Kickoff Celebrations' Max speed ability must NOT be activatable at speed 1"
    );

    // Increase speed from 1 -> 2 -> 3 -> 4 across 3 of Alice's turns.
    for ping_card_id in [3u64, 4, 5] {
        game = advance(
            &game,
            ALICE,
            GameCommand::Cast {
                spell: object(&game, ping_card_id).id(),
                target: TargetRef::Player(BOB),
            },
        )
        .into_state();
        game = resolve_all(game);
        if ping_card_id < 5 {
            game = advance_to_next_alice_main(game);
        }
    }
    assert_eq!(game.execution().speed(ALICE), 4);

    // At speed 4 (max speed), activation MUST succeed and grant haste to Bear!
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: kickoff_id,
            ability: ab_id,
            payment: None,
        },
    )
    .into_state();
    game = resolve_all(game);

    assert_eq!(
        object(&game, 1).zone(),
        ObjectZone::Graveyard(ALICE),
        "Kickoff Celebrations must be sacrificed as cost at max speed"
    );
    let eval = game
        .execution()
        .evaluated_characteristics()
        .expect("evaluated");
    assert!(
        eval.get(bear_id)
            .is_some_and(|v| v.keywords.contains(&KeywordAbility::Haste)),
        "Bear must gain haste from Kickoff Celebrations at max speed"
    );
}

#[test]
fn starting_column_max_speed_sacrifice_ability_requires_speed_4() {
    let column = compile_single(
        "Starting Column",
        Some("{3}"),
        "Artifact",
        "Start your engines! (If you have no speed, it starts at 1. It increases once on each of your turns when an opponent loses life. Max speed is 4.)\n{T}: Add one mana of any color.\nMax speed — {T}, Sacrifice this artifact: Draw two cards, then discard a card.",
        None,
    );
    let ab_id = column.activated[0].id;
    assert!(
        column.activation_tables.restrictions.contains_key(&ab_id),
        "Starting Column's Max speed activated ability must have a restriction in activation_tables.restrictions"
    );

    let ping = compile_single(
        "Ping",
        Some("{0}"),
        "Sorcery",
        "Ping deals 1 damage to target player.",
        None,
    );
    let filler = compile_single("Forest", None, "Basic Land — Forest", "{T}: Add {G}.", None);

    let mut game = start_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, column),
            seed(2, ALICE, ObjectDestination::Hand, ping.clone()),
            seed(3, ALICE, ObjectDestination::Hand, ping.clone()),
            seed(4, ALICE, ObjectDestination::Hand, ping),
            seed(5, ALICE, ObjectDestination::LibraryTop, filler.clone()),
            seed(6, ALICE, ObjectDestination::LibraryTop, filler.clone()),
            seed(7, ALICE, ObjectDestination::LibraryTop, filler.clone()),
            seed(8, ALICE, ObjectDestination::LibraryTop, filler.clone()),
            seed(9, ALICE, ObjectDestination::LibraryTop, filler.clone()),
            seed(10, BOB, ObjectDestination::LibraryTop, filler.clone()),
            seed(11, BOB, ObjectDestination::LibraryTop, filler.clone()),
            seed(12, BOB, ObjectDestination::LibraryTop, filler),
        ],
        &[(ALICE, ManaType::Colourless, 3)],
        Step::PrecombatMain,
    );

    // Cast Starting Column -> speed becomes 1.
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Colourless, 3)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_all(game);
    assert_eq!(game.execution().speed(ALICE), 1);

    let col_id = object(&game, 1).id();

    // At speed 1, Max speed ability MUST be rejected!
    assert!(
        try_advance(
            &game,
            ALICE,
            GameCommand::ActivateUntargetedAbility {
                source: col_id,
                ability: ab_id,
                payment: None,
            },
        )
        .is_err(),
        "Starting Column's Max speed ability must NOT be activatable at speed 1"
    );

    // Increase speed to 4 across 3 of Alice's turns.
    for ping_card_id in [2u64, 3, 4] {
        game = advance(
            &game,
            ALICE,
            GameCommand::Cast {
                spell: object(&game, ping_card_id).id(),
                target: TargetRef::Player(BOB),
            },
        )
        .into_state();
        game = resolve_all(game);
        if ping_card_id < 4 {
            game = advance_to_next_alice_main(game);
        }
    }
    assert_eq!(game.execution().speed(ALICE), 4);

    // At speed 4, activation MUST succeed (draw 2, discard 1)!
    let hand_before = game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Hand(ALICE))
        .count();
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: col_id,
            ability: ab_id,
            payment: None,
        },
    )
    .into_state();
    for _ in 0..10 {
        if let Some(pending) = game.pending_decision() {
            match pending.frame() {
                RuleFrame::ResolutionSelect(choice) => {
                    game = reply(
                        &game,
                        DecisionReply::SelectResolution(vec![choice.domain()[0]]),
                    );
                }
                RuleFrame::PromptChoice(choice) => {
                    let ResolvedPromptDomain::Objects { candidates, .. } = &choice.domain else {
                        panic!("unexpected prompt domain: {:?}", choice.domain);
                    };
                    game = reply(
                        &game,
                        DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![
                            candidates[0],
                        ])),
                    );
                }
                other => panic!("unexpected discard decision: {other:?}"),
            }
            continue;
        }
        if game.execution().window().entries().is_empty() {
            break;
        }
        game = pass(&game);
    }
    let hand_after = game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Hand(ALICE))
        .count();
    assert_eq!(
        hand_after,
        hand_before + 1,
        "Starting Column at max speed must draw 2 and discard 1 (net +1 card)"
    );
}
