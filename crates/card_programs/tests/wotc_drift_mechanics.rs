//! End-to-end compilation & live `GameState` execution tests for general `*cycling`,
//! `Double team`, and `Intensity` primitives.

use std::collections::BTreeMap;
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::compile_v2_with_reason;
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_contracts::names::NameRules;
use spellwake_engine::{
    combat::{AttackDeclaration, CombatRules},
    effects::{DecisionReply, LibraryTopReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, NativeCandidate, RuleFrame},
    mana::{CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, GameObject, ObjectDestination, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::Program,
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members = vec![
        "Construct".to_string(),
        "Elemental".to_string(),
        "Goblin".to_string(),
        "Halfling".to_string(),
        "Human".to_string(),
        "Ranger".to_string(),
    ];
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("wotc-drift-test-vocab".to_string(), [7u8; 32], members)
            .expect("test vocab"),
    )
}

fn compile_card(
    vocab: &CreatureTypeVocabulary,
    name: &str,
    type_line: &str,
    mana_cost: Option<&str>,
    pt: Option<(&str, &str)>,
    oracle_text: &str,
) -> Program {
    let card = InventoryCard {
        scryfall_id: "00000000-0000-0000-0000-000000000000".to_string(),
        oracle_id: Some("00000000-0000-0000-0000-000000000001".to_string()),
        name: name.to_string(),
        layout: "normal".to_string(),
        faces: vec![CatalogFace {
            name: name.to_string(),
            type_line: Some(type_line.to_string()),
            oracle_text: Some(oracle_text.to_string()),
            mana_cost: mana_cost.map(str::to_string),
            power: pt.map(|(p, _)| p.to_string()),
            toughness: pt.map(|(_, t)| t.to_string()),
            color_indicator: None,
        }],
        legalities: BTreeMap::new(),
        eligible_formats: Vec::new(),
        required_by_base_formats: true,
        program_evidence: "wotc-drift-test",
    };
    let program = compile_v2_with_reason(&card, vocab)
        .unwrap_or_else(|e| panic!("failed to compile `{name}`: {e:?}"));
    program
        .validate(vocab)
        .unwrap_or_else(|e| panic!("failed to validate `{name}`: {e:?}"));
    program
}

fn start_game_at(
    vocab: Arc<CreatureTypeVocabulary>,
    cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
    step: Step,
) -> GameState {
    let battlefield_order = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "wotc-drift-test".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "wotc-drift-test-v1".into(),
        "wotc-drift-test".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let seed = GameSeed::with_uniform_life(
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
    );
    GameState::initialize_scheduled(GameId(1), context, seed, TurnStart { number: 1, step })
        .expect("init game")
        .into_state()
}

fn object(game: &GameState, card: u64) -> &GameObject {
    let cards = game.execution().window().cards();
    cards
        .get(cards.current_identity(CardId(card)).expect("card id"))
        .expect("object")
}

fn advance(game: &GameState, actor: SeatId, command: GameCommand) -> NativeCandidate {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command: command.clone(),
    })
    .unwrap_or_else(|e| panic!("command {command:?} failed: {e:?}"))
}

fn pass(game: &GameState) -> GameState {
    let WindowPhase::Priority(PriorityPhase::Ready { holder }) = game.execution().window().phase()
    else {
        panic!(
            "expected priority, got {:?}, pending={:?}",
            game.execution().window().phase(),
            game.pending_decision()
        );
    };
    advance(game, holder, GameCommand::Pass).into_state()
}

fn resolve_top(game: &GameState) -> GameState {
    let g = pass(game);
    pass(&g)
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

fn try_reply(
    game: &GameState,
    choice: DecisionReply,
) -> Result<NativeCandidate, spellwake_engine::game::GameError> {
    let pending = game.pending_decision().expect("expected pending decision");
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor: pending.chooser(),
        command: GameCommand::Reply {
            decision: pending.id(),
            choice,
        },
    })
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

fn first_activated_id(
    game: &GameState,
    card: u64,
) -> spellwake_engine::activated::ActivatedAbilityId {
    game.execution()
        .programs()
        .find(|&(c, _)| c == CardId(card))
        .expect("program")
        .1
        .activated
        .first()
        .expect("activated ability")
        .id
}

fn hand_cards(game: &GameState, seat: SeatId) -> Vec<GameObject> {
    game.execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Hand(seat))
        .cloned()
        .collect()
}

#[test]
fn affinitycycling_and_halflingcycling_execute_library_search_filters() {
    let vocab = test_vocab();
    let affinity_cycler = compile_card(
        &vocab,
        "Affinity Cycler",
        "Artifact Creature — Construct",
        Some("{3}"),
        Some(("2", "2")),
        "Affinitycycling {2}",
    );
    let halfling_cycler = compile_card(
        &vocab,
        "Halfling Cycler",
        "Creature — Halfling",
        Some("{3}"),
        Some(("2", "2")),
        "Halflingcycling {2}",
    );
    let frog = compile_card(
        &vocab,
        "Frogmite Test",
        "Artifact Creature — Construct",
        Some("{4}"),
        Some(("2", "2")),
        "Affinity for artifacts",
    );
    let halfling = compile_card(
        &vocab,
        "Shire Friend",
        "Creature — Halfling",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let goblin = compile_card(
        &vocab,
        "Vanilla Goblin",
        "Creature — Goblin",
        Some("{1}{R}"),
        Some(("2", "2")),
        "",
    );

    // 1. Affinitycycling {2} admits Frogmite (has Affinity) and rejects Vanilla Goblin.
    let game = start_game_at(
        vocab.clone(),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: affinity_cycler,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: frog,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: goblin.clone(),
            },
        ],
        &[(ALICE, ManaType::Colourless, 2)],
        Step::PrecombatMain,
    );

    let act = advance(
        &game,
        ALICE,
        GameCommand::Cycle {
            source: object(&game, 1).id(),
            ability: first_activated_id(&game, 1),
            payment: pay_mana(&[(ManaType::Colourless, 2)]),
        },
    )
    .into_state();
    let searching = resolve_top(&act);

    let frog_obj = object(&searching, 2).id();
    let goblin_obj = object(&searching, 3).id();

    assert!(
        try_reply(
            &searching,
            DecisionReply::LibraryTop(LibraryTopReply::Search {
                selected: Some(goblin_obj),
            }),
        )
        .is_err(),
        "Affinitycycling must reject non-Affinity cards"
    );

    let done = reply(
        &searching,
        DecisionReply::LibraryTop(LibraryTopReply::Search {
            selected: Some(frog_obj),
        }),
    );
    assert!(
        hand_cards(&done, ALICE)
            .iter()
            .any(|o| o.card_id() == Some(CardId(2))),
        "Affinitycycling should put the Affinity card into hand"
    );

    // 2. Halflingcycling {2} admits Shire Friend (Halfling) and rejects Vanilla Goblin.
    let game2 = start_game_at(
        vocab,
        vec![
            SeedCard {
                card: CardId(10),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: halfling_cycler,
            },
            SeedCard {
                card: CardId(11),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: halfling,
            },
            SeedCard {
                card: CardId(12),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: goblin,
            },
        ],
        &[(ALICE, ManaType::Colourless, 2)],
        Step::PrecombatMain,
    );

    let act2 = advance(
        &game2,
        ALICE,
        GameCommand::Cycle {
            source: object(&game2, 10).id(),
            ability: first_activated_id(&game2, 10),
            payment: pay_mana(&[(ManaType::Colourless, 2)]),
        },
    )
    .into_state();
    let searching2 = resolve_top(&act2);

    let half_obj = object(&searching2, 11).id();
    let gob_obj = object(&searching2, 12).id();

    assert!(
        try_reply(
            &searching2,
            DecisionReply::LibraryTop(LibraryTopReply::Search {
                selected: Some(gob_obj),
            }),
        )
        .is_err(),
        "Halflingcycling must reject Goblin"
    );

    let done2 = reply(
        &searching2,
        DecisionReply::LibraryTop(LibraryTopReply::Search {
            selected: Some(half_obj),
        }),
    );
    assert!(
        hand_cards(&done2, ALICE)
            .iter()
            .any(|o| o.card_id() == Some(CardId(11))),
        "Halflingcycling should put the Halfling card into hand"
    );
}

#[test]
fn double_team_conjures_duplicate_into_hand_and_strips_double_team_from_both() {
    let vocab = test_vocab();
    let dt_creature = compile_card(
        &vocab,
        "Baldur's Gate Ranger",
        "Creature — Human Ranger",
        Some("{1}{R}"),
        Some(("2", "2")),
        "Haste\nDouble team",
    );

    let mut game = start_game_at(
        vocab,
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: dt_creature,
        }],
        &[],
        Step::BeginningCombat,
    );

    for _ in 0..10 {
        if matches!(
            game.pending_decision().map(|d| d.frame()),
            Some(RuleFrame::Combat(_))
        ) {
            break;
        }
        game = pass(&game);
    }

    let attacker = object(&game, 1).id();
    assert!(hand_cards(&game, ALICE).is_empty());

    let declared = reply(
        &game,
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker,
            defender: BOB,
            defending_planeswalker: None,
        }]),
    );

    // Double team trigger is on the stack; resolve it.
    assert!(
        !declared.execution().window().entries().is_empty(),
        "Double team trigger should be on stack"
    );
    let resolved = resolve_top(&declared);

    let hand = hand_cards(&resolved, ALICE);
    assert_eq!(
        hand.len(),
        1,
        "Double team should conjure exactly 1 duplicate card into controller's hand"
    );
    let conjured_cid = hand[0]
        .card_id()
        .expect("conjured duplicate is a real card");
    assert_ne!(conjured_cid, CardId(1));

    // Verify neither the original nor the conjured duplicate still has the Double team trigger.
    let orig_prog = resolved
        .execution()
        .programs()
        .find(|&(c, _)| c == CardId(1))
        .expect("original program")
        .1;
    let dup_prog = resolved
        .execution()
        .programs()
        .find(|&(c, _)| c == conjured_cid)
        .expect("duplicate program")
        .1;
    assert!(
        orig_prog.triggered.is_empty(),
        "original card should perpetually lose Double team"
    );
    assert!(
        dup_prog.triggered.is_empty(),
        "conjured duplicate should perpetually lose Double team"
    );
}

#[test]
fn intensity_persists_across_zone_changes_and_drives_effects() {
    let vocab = test_vocab();
    let flame = compile_card(
        &vocab,
        "Intensifying Flame",
        "Creature — Elemental",
        Some("{R}"),
        Some(("1", "1")),
        "Starting intensity 1\nWhen Intensifying Flame enters, perpetually increase Intensifying Flame's intensity by 2.",
    );
    let unsummon = compile_card(
        &vocab,
        "Bounce Test",
        "Instant",
        Some("{U}"),
        None,
        "Return target creature to its owner's hand.",
    );

    let game = start_game_at(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: flame,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: unsummon,
            },
        ],
        &[(ALICE, ManaType::Red, 2), (ALICE, ManaType::Blue, 1)],
        Step::PrecombatMain,
    );

    // 1. Cast Intensifying Flame: starting intensity 1 -> ETB increases by 2 -> intensity 3.
    let cast1 = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let entered1 = resolve_top(&cast1);
    let after_etb1 = resolve_top(&entered1);

    let chars1 = after_etb1
        .execution()
        .current_characteristics(object(&after_etb1, 1).id())
        .expect("eval")
        .expect("present");
    assert_eq!(
        chars1.intensity, 3,
        "intensity should be 1 (starting) + 2 (ETB) = 3"
    );

    // 2. Bounce Intensifying Flame to hand, then recast it: intensity persists (3 -> 5)!
    let bounce = advance(
        &after_etb1,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&after_etb1, 2).id(),
            target: Some(TargetRef::Object(object(&after_etb1, 1).id())),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let bounced = resolve_top(&bounce);
    assert_eq!(object(&bounced, 1).zone(), ObjectZone::Hand(ALICE));

    let cast2 = advance(
        &bounced,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&bounced, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let entered2 = resolve_top(&cast2);
    let after_etb2 = resolve_top(&entered2);

    let chars2 = after_etb2
        .execution()
        .current_characteristics(object(&after_etb2, 1).id())
        .expect("eval")
        .expect("present");
    assert_eq!(
        chars2.intensity, 5,
        "intensity should persist across zone changes (3 in hand -> +2 on second ETB = 5)"
    );
}
