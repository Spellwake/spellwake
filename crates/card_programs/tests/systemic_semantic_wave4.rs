//! Live `GameState` E2E regression suite for Wave 4 systemic semantic fixes across
//! `oracle_compiler`, `card_programs`, and `engine`:
//!
//! - `trigger_time_cond` routing (CR 603.4: `during your turn` / `during combat` do not set
//!   spurious `recheck_on_resolution`, while genuine `if ...` intervening-if clauses still do)
//! - `OneOrMoreByPlayer` multi-player target partitioning (prevents `InvalidTriggerCauses` crash
//!   when simultaneous multi-player events feed a related-player target filter)
//! - Dynamic `BindResolutionX` target bounds (`Mogis's Marauder` devotion ETB trigger and
//!   `Aether Burst` graveyard count spell targeting)
//! - `ReplaceTokensWith` CR 111.4 token materialization (`Academy Manufactor` x2 creates 3 Clue,
//!   3 Food, and 3 Treasure tokens with proper CR 111.4 names and no infinite loop)
//! - `ZoneCastExt` alternative costs (`Bolas's Citadel` top-of-library pay-life casting and
//!   `One with the Multiverse` once-per-turn free casting from hand)
//! - Aura/Equipment `AttachedHost` anaphora (`Reality Acid` LTB sacrifice of enchanted permanent
//!   and `Honest Work`-style ETB tap + freeze targeting the enchanted creature, not the Aura)
//! - `SuperHaste` Un-set keyword parity (`Rocket-Powered Turbo Slug` attacks immediately without
//!   summoning sickness)

use std::collections::BTreeMap;
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::compile_v2_with_reason;
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::RulesInteger;
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_contracts::names::NameRules;
use spellwake_engine::{
    characteristics::KeywordAbility,
    combat::{AttackDeclaration, CombatRules},
    effects::{DecisionReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    mana::{CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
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
const CHARLIE: SeatId = SeatId(2);

fn with_large_stack(f: impl FnOnce() + Send + 'static) {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(f)
        .expect("spawn thread");
    handle.join().expect("thread join");
}

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members = vec![
        "Assembly-Worker",
        "Bear",
        "Berserker",
        "Citizen",
        "Elf",
        "Goblin",
        "Human",
        "Minotaur",
        "Slug",
        "Soldier",
        "Zombie",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect::<Vec<_>>();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("systemic-semantic-wave4".into(), [44u8; 32], members)
            .expect("vocab"),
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
        oracle_id: Some("00000000-0000-0000-0000-000000000045".to_string()),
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
        program_evidence: "systemic-semantic-wave4",
    };
    let program = compile_v2_with_reason(&card, vocab)
        .unwrap_or_else(|e| panic!("failed to compile {name}: {e:?}"));
    program
        .validate(vocab)
        .unwrap_or_else(|e| panic!("failed to validate {name}: {e:?}"));
    program
}

fn vanilla_creature(
    vocab: &CreatureTypeVocabulary,
    name: &str,
    mana_cost: &str,
    subtype: &str,
    p: &str,
    t: &str,
) -> Program {
    compile_card(
        vocab,
        name,
        &format!("Creature \u{2014} {subtype}"),
        Some(mana_cost),
        Some((p, t)),
        "",
    )
}

fn start_game(
    vocab: Arc<CreatureTypeVocabulary>,
    seats: Vec<SeatId>,
    active: SeatId,
    step: Step,
    starting_life: i64,
    mut cards: Vec<SeedCard>,
    floating: &[(SeatId, ManaType, i64)],
) -> GameState {
    for (idx, &seat) in seats.iter().enumerate() {
        for i in 0..25 {
            cards.push(SeedCard {
                card: CardId(10_000 * (idx as u64 + 1) + i as u64),
                owner: seat,
                destination: ObjectDestination::LibraryBottom,
                program: Program::artifact(None, vec![]),
            });
        }
    }
    let battlefield_order = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "systemic-semantic-wave4".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "systemic-semantic-wave4-v1".into(),
        "systemic-semantic-wave4".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let pools: Vec<FloatingMana> = floating
        .iter()
        .map(|&(player, mana_type, amount)| FloatingMana {
            player,
            mana_type,
            amount: amount.into(),
        })
        .collect();
    let seed = GameSeed::with_uniform_life(
        seats.clone(),
        active,
        cards,
        battlefield_order,
        pools,
        starting_life.into(),
        CombatRules::UnrestrictedFreeForAll,
        vocab,
        names,
    );
    GameState::initialize_scheduled_with_setup(
        GameId(9700),
        context,
        seed,
        TurnStart { number: 1, step },
        |game| {
            for &seat in &seats {
                game.seed_turn_start_control(seat)?;
            }
            Ok(())
        },
    )
    .expect("initialize game")
    .into_state()
    .with_entropy(spellwake_engine::shuffle::EntropyTape::new(vec![1; 32]))
}

#[track_caller]
fn advance(game: GameState, actor: SeatId, command: GameCommand) -> GameState {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command,
    })
    .unwrap_or_else(|e| panic!("advance failed for {actor:?}: {e:?}"))
    .into_state()
}

fn try_advance(
    game: &GameState,
    actor: SeatId,
    command: GameCommand,
) -> Result<GameState, spellwake_engine::game::GameError> {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command,
    })
    .map(|o| o.into_state())
}

fn mana_payment(entries: &[(ManaType, i64)]) -> ManaPayment {
    ManaPayment {
        spend: entries
            .iter()
            .map(|&(mana_type, amount)| ManaSpend {
                mana_type,
                amount: amount.into(),
            })
            .collect(),
        from_lots: BTreeMap::new(),
    }
}

fn obj(game: &GameState, card: CardId) -> &GameObject {
    let cards = game.execution().window().cards();
    let id = cards.current_identity(card).expect("card identity");
    cards.get(id).expect("object")
}

fn oid(game: &GameState, card: CardId) -> ObjectId {
    obj(game, card).id()
}

fn life(game: &GameState, seat: SeatId) -> RulesInteger {
    game.execution()
        .life_total(seat)
        .cloned()
        .expect("seat life")
}

fn resolve_stack(mut game: GameState) -> GameState {
    for _ in 0..80 {
        if let Some(d) = game.pending_decision() {
            if let RuleFrame::TimestampOrder(order) = d.frame() {
                let did = d.id();
                let chooser = order.chooser();
                let members = order.members().iter().map(|m| m.member).collect();
                game = advance(
                    game,
                    chooser,
                    GameCommand::Reply {
                        decision: did,
                        choice: DecisionReply::TimestampOrder(members),
                    },
                );
                continue;
            }
            if let RuleFrame::Triggers(order) = d.frame() {
                let did = d.id();
                let chooser = order.chooser();
                let ids = order.instances().to_vec();
                game = advance(
                    game,
                    chooser,
                    GameCommand::Reply {
                        decision: did,
                        choice: DecisionReply::OrderTriggers(ids),
                    },
                );
                continue;
            }
            if let RuleFrame::Checks(spellwake_engine::checks::CheckDecision::GraveyardOrder(f)) =
                d.frame()
            {
                let did = d.id();
                let chooser = f.chooser();
                let order = f.domain().to_vec();
                game = advance(
                    game,
                    chooser,
                    GameCommand::Reply {
                        decision: did,
                        choice: DecisionReply::OrderGraveyard(order),
                    },
                );
                continue;
            }
            break;
        }
        if game.execution().window().entries().is_empty()
            && game.execution().window().resolving().is_none()
        {
            break;
        }
        let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
            game.execution().window().phase()
        else {
            break;
        };
        game = advance(game, holder, GameCommand::Pass);
    }
    game
}

/// Cluster 4A: CR 603.4 trigger-time conditions (`during your turn`, `during combat`,
/// `during an opponent's turn`) must not set spurious `recheck_on_resolution`, while true
/// intervening-if (`if ...`) clauses must still recheck on resolution.
#[test]
fn wave4_trigger_time_during_clauses_do_not_set_recheck_on_resolution() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let during_your_turn = compile_card(
            &vocab,
            "Turn Watcher",
            "Creature \u{2014} Human",
            Some("{1}{W}"),
            Some(("2", "2")),
            "Whenever a creature dies during your turn, you gain 2 life.",
        );
        assert_eq!(during_your_turn.triggered.len(), 1);
        assert!(
            during_your_turn.triggered[0]
                .condition
                .intervening_if
                .is_some(),
            "during your turn must still gate trigger time"
        );
        assert!(
            !during_your_turn.triggered[0]
                .condition
                .recheck_on_resolution,
            "during your turn is a trigger-time condition, not a CR 603.4 intervening-if"
        );

        let genuine_intervening_if = compile_card(
            &vocab,
            "Life Watcher",
            "Creature \u{2014} Human",
            Some("{1}{W}"),
            Some(("2", "2")),
            "Whenever a creature dies, if you have 20 or more life, draw a card.",
        );
        assert_eq!(genuine_intervening_if.triggered.len(), 1);
        assert!(
            genuine_intervening_if.triggered[0]
                .condition
                .recheck_on_resolution,
            "genuine intervening-if clause must still enable CR 603.4 recheck_on_resolution"
        );
    });
}

/// Cluster 4B: A grouped (`OneOrMoreTogether`) trigger whose target filter binds `RelatedPlayer`
/// partitions simultaneous multi-player events via `OneOrMoreByPlayer` instead of crashing with
/// `TriggerError::InvalidTriggerCauses`.
#[test]
fn wave4_related_player_grouped_trigger_partitions_multiplayer_events_cleanly() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let watcher = compile_card(
            &vocab,
            "Multi-Player Watcher",
            "Enchantment",
            Some("{2}{W}"),
            None,
            "Whenever one or more creatures an opponent controls die, put a +1/+1 counter on target creature that player controls.",
        );
        let wrath = compile_card(
            &vocab,
            "Twin Snuff",
            "Sorcery",
            Some("{2}{B}"),
            None,
            "Destroy all creatures with power 2 or less.",
        );
        let bob_small = vanilla_creature(&vocab, "Bob Cub", "{1}{G}", "Bear", "2", "2");
        let bob_big = vanilla_creature(&vocab, "Bob Giant", "{4}{G}", "Bear", "5", "5");
        let charlie_small = vanilla_creature(&vocab, "Charlie Cub", "{1}{G}", "Bear", "2", "2");
        let charlie_big = vanilla_creature(&vocab, "Charlie Giant", "{4}{G}", "Bear", "5", "5");

        let c_watch = CardId(1);
        let c_wrath = CardId(2);
        let c_bs = CardId(3);
        let c_bb = CardId(4);
        let c_cs = CardId(5);
        let c_cb = CardId(6);

        let mut game = start_game(
            vocab,
            vec![ALICE, BOB, CHARLIE],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: c_watch,
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: watcher,
                },
                SeedCard {
                    card: c_wrath,
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: wrath,
                },
                SeedCard {
                    card: c_bs,
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: bob_small,
                },
                SeedCard {
                    card: c_bb,
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: bob_big,
                },
                SeedCard {
                    card: c_cs,
                    owner: CHARLIE,
                    destination: ObjectDestination::Battlefield {
                        controller: CHARLIE,
                    },
                    program: charlie_small,
                },
                SeedCard {
                    card: c_cb,
                    owner: CHARLIE,
                    destination: ObjectDestination::Battlefield {
                        controller: CHARLIE,
                    },
                    program: charlie_big,
                },
            ],
            &[(ALICE, ManaType::Black, 3)],
        );

        let wrath_id = oid(&game, c_wrath);
        let bob_big_id = oid(&game, c_bb);
        let charlie_big_id = oid(&game, c_cb);

        game = advance(
            game,
            ALICE,
            GameCommand::CastWithResources {
                spell: wrath_id,
                target: None,
                payment: CastingPayment {
                    mana: Some(mana_payment(&[(ManaType::Black, 3)])),
                    ..CastingPayment::default()
                },
            },
        );
        // Resolve the sweep; both Bob's and Charlie's 2/2s die simultaneously without
        // triggering `TriggerError::InvalidTriggerCauses`.
        let mut trigger_targets_chosen = 0usize;
        for _ in 0..40 {
            if let Some(d) = game.pending_decision() {
                let did = d.id();
                match d.frame() {
                    RuleFrame::Triggers(order) => {
                        let chooser = order.chooser();
                        let ids = order.instances().to_vec();
                        game = advance(
                            game,
                            chooser,
                            GameCommand::Reply {
                                decision: did,
                                choice: DecisionReply::OrderTriggers(ids),
                            },
                        );
                        continue;
                    }
                    RuleFrame::TriggerTarget(choice) => {
                        let chooser = choice.chooser();
                        let target = choice.domain()[0];
                        trigger_targets_chosen += 1;
                        game = advance(
                            game,
                            chooser,
                            GameCommand::Reply {
                                decision: did,
                                choice: DecisionReply::TriggerTarget(target),
                            },
                        );
                        continue;
                    }
                    _ => break,
                }
            }
            if game.execution().window().entries().is_empty()
                && game.execution().window().resolving().is_none()
            {
                break;
            }
            let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
                game.execution().window().phase()
            else {
                break;
            };
            game = advance(game, holder, GameCommand::Pass);
        }

        assert_eq!(obj(&game, c_bs).zone(), ObjectZone::Graveyard(BOB));
        assert_eq!(obj(&game, c_cs).zone(), ObjectZone::Graveyard(CHARLIE));
        assert_eq!(
            trigger_targets_chosen, 2,
            "simultaneous opponent deaths must partition into 2 separate per-player triggers"
        );
        assert_eq!(
            game.execution()
                .counters_of_kind(bob_big_id, spellwake_engine::effects::CounterKind::PlusOne),
            RulesInteger::from(1)
        );
        assert_eq!(
            game.execution().counters_of_kind(
                charlie_big_id,
                spellwake_engine::effects::CounterKind::PlusOne
            ),
            RulesInteger::from(1)
        );
    });
}

/// Cluster 4C (part 1): Dynamic `BindResolutionX` target bounds on ETB trigger
/// (`Mogis's Marauder`: devotion to black = 3 -> can target up to 3 creatures, rejects 4).
#[test]
fn wave4_mogiss_marauder_etb_bind_resolution_x_target_bounds() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let marauder = compile_card(
            &vocab,
            "Mogis's Marauder",
            "Creature \u{2014} Human Berserker",
            Some("{2}{B}"),
            Some(("2", "2")),
            "When Mogis's Marauder enters, up to X target creatures each gain intimidate and haste until end of turn, where X is your devotion to black.",
        );
        let black_two = vanilla_creature(&vocab, "Night Knight", "{B}{B}", "Human", "2", "2");
        let bear_a = vanilla_creature(&vocab, "Bear A", "{1}{G}", "Bear", "2", "2");
        let bear_b = vanilla_creature(&vocab, "Bear B", "{1}{G}", "Bear", "2", "2");

        let c_mar = CardId(10);
        let c_nk = CardId(11);
        let c_a = CardId(12);
        let c_b = CardId(13);

        let mut game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: c_mar,
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: marauder,
                },
                SeedCard {
                    card: c_nk,
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: black_two,
                },
                SeedCard {
                    card: c_a,
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: bear_a,
                },
                SeedCard {
                    card: c_b,
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: bear_b,
                },
            ],
            &[(ALICE, ManaType::Black, 3)],
        );

        let mar_id = oid(&game, c_mar);
        let nk_id = oid(&game, c_nk);
        let a_id = oid(&game, c_a);
        let b_id = oid(&game, c_b);

        game = advance(
            game,
            ALICE,
            GameCommand::CastWithResources {
                spell: mar_id,
                target: None,
                payment: CastingPayment {
                    mana: Some(mana_payment(&[(ManaType::Black, 3)])),
                    ..CastingPayment::default()
                },
            },
        );
        // Pass priority so Mogis's Marauder resolves and puts its ETB trigger target prompt up.
        game = resolve_stack(game);
        let d = game
            .pending_decision()
            .expect("expected TriggerTarget prompt for Mogis's Marauder ETB");
        let did = d.id();
        let RuleFrame::TriggerTarget(_choice) = d.frame() else {
            panic!("expected TriggerTarget, got {:?}", d.frame());
        };
        let mar_bf_id = oid(&game, c_mar);
        // Reject 4 targets (> devotion 3).
        let over = try_advance(
            &game,
            ALICE,
            GameCommand::Reply {
                decision: did,
                choice: DecisionReply::TriggerPermanentTargets(vec![
                    TargetRef::Object(mar_bf_id),
                    TargetRef::Object(nk_id),
                    TargetRef::Object(a_id),
                    TargetRef::Object(b_id),
                ]),
            },
        );
        assert!(
            over.is_err(),
            "targeting 4 creatures when devotion to black is 3 must be rejected"
        );
        // Accept 3 targets and verify all 3 receive haste + intimidate!
        game = advance(
            game,
            ALICE,
            GameCommand::Reply {
                decision: did,
                choice: DecisionReply::TriggerPermanentTargets(vec![
                    TargetRef::Object(mar_bf_id),
                    TargetRef::Object(a_id),
                    TargetRef::Object(b_id),
                ]),
            },
        );
        game = resolve_stack(game);
        let eval = game.execution().evaluated_characteristics().expect("eval");
        for target_id in [mar_bf_id, a_id, b_id] {
            let view = eval.get(target_id).expect("target view");
            assert!(view.has_keyword(KeywordAbility::Haste));
            assert!(view.has_keyword(KeywordAbility::Intimidate));
        }
    });
}

/// Cluster 4C (part 2): Dynamic `BindResolutionX` target bounds on spells
/// (`Aether Burst`: 1 copy in graveyard -> X = 2 -> bounces 2 target creatures, rejects 3).
#[test]
fn wave4_aether_burst_spell_bind_resolution_x_target_bounds() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let burst = compile_card(
            &vocab,
            "Aether Burst",
            "Instant",
            Some("{1}{U}"),
            None,
            "Return up to X target creatures to their owners' hands, where X is one plus the number of cards named Aether Burst in all graveyards.",
        );
        let b1 = vanilla_creature(&vocab, "Bear One", "{1}{G}", "Bear", "2", "2");
        let b2 = vanilla_creature(&vocab, "Bear Two", "{1}{G}", "Bear", "2", "2");
        let b3 = vanilla_creature(&vocab, "Bear Three", "{1}{G}", "Bear", "2", "2");

        let c_cast = CardId(20);
        let c_gy = CardId(21);
        let c_b1 = CardId(22);
        let c_b2 = CardId(23);
        let c_b3 = CardId(24);

        let mut game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: c_cast,
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: burst.clone(),
                },
                SeedCard {
                    card: c_gy,
                    owner: ALICE,
                    destination: ObjectDestination::Graveyard,
                    program: burst,
                },
                SeedCard {
                    card: c_b1,
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: b1,
                },
                SeedCard {
                    card: c_b2,
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: b2,
                },
                SeedCard {
                    card: c_b3,
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: b3,
                },
            ],
            &[(ALICE, ManaType::Blue, 2)],
        );

        let cast_id = oid(&game, c_cast);
        let b1_id = oid(&game, c_b1);
        let b2_id = oid(&game, c_b2);
        let b3_id = oid(&game, c_b3);

        // 3 targets exceeds X = 1 + 1 = 2 -> must reject.
        let over = try_advance(
            &game,
            ALICE,
            GameCommand::CastWithResources {
                spell: cast_id,
                target: None,
                payment: CastingPayment {
                    mana: Some(mana_payment(&[(ManaType::Blue, 2)])),
                    permanent_targets: vec![
                        TargetRef::Object(b1_id),
                        TargetRef::Object(b2_id),
                        TargetRef::Object(b3_id),
                    ],
                    ..CastingPayment::default()
                },
            },
        );
        assert!(over.is_err(), "Aether Burst with X=2 must reject 3 targets");

        // 2 targets succeeds and bounces both creatures to Bob's hand!
        game = advance(
            game,
            ALICE,
            GameCommand::CastWithResources {
                spell: cast_id,
                target: None,
                payment: CastingPayment {
                    mana: Some(mana_payment(&[(ManaType::Blue, 2)])),
                    permanent_targets: vec![TargetRef::Object(b1_id), TargetRef::Object(b2_id)],
                    ..CastingPayment::default()
                },
            },
        );
        game = resolve_stack(game);
        assert_eq!(obj(&game, c_b1).zone(), ObjectZone::Hand(BOB));
        assert_eq!(obj(&game, c_b2).zone(), ObjectZone::Hand(BOB));
        assert_eq!(obj(&game, c_b3).zone(), ObjectZone::Battlefield);
    });
}

/// Cluster 4D: `ReplaceTokensWith` materializes CR 111.4 token names; two `Academy Manufactor`s
/// each apply once (CR 614.5) to turn 1 Treasure creation into 3 Clue, 3 Food, and 3 Treasure
/// tokens (9 total, properly named).
#[test]
fn wave4_academy_manufactor_x2_materializes_named_clue_food_treasure_tokens() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let manufactor = compile_card(
            &vocab,
            "Academy Manufactor",
            "Artifact Creature \u{2014} Assembly-Worker",
            Some("{3}"),
            Some(("1", "3")),
            "If you would create a Clue, Food, or Treasure token, instead create one of each.",
        );
        let maker = compile_card(
            &vocab,
            "Strike It Rich",
            "Sorcery",
            Some("{R}"),
            None,
            "Create a Treasure token.",
        );

        let c_m1 = CardId(30);
        let c_m2 = CardId(31);
        let c_mk = CardId(32);

        let mut game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: c_m1,
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: manufactor.clone(),
                },
                SeedCard {
                    card: c_m2,
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: manufactor,
                },
                SeedCard {
                    card: c_mk,
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: maker,
                },
            ],
            &[(ALICE, ManaType::Red, 1)],
        );

        let mk_id = oid(&game, c_mk);
        game = advance(
            game,
            ALICE,
            GameCommand::CastWithResources {
                spell: mk_id,
                target: None,
                payment: CastingPayment {
                    mana: Some(mana_payment(&[(ManaType::Red, 1)])),
                    ..CastingPayment::default()
                },
            },
        );
        game = resolve_stack(game);

        let eval = game.execution().evaluated_characteristics().expect("eval");
        let count_named = |needle: &str| {
            game.execution()
                .window()
                .cards()
                .iter()
                .filter(|o| {
                    o.zone() == ObjectZone::Battlefield
                        && o.is_token()
                        && o.controller() == Some(ALICE)
                        && eval.get(o.id()).is_some_and(|v| {
                            v.current_names
                                .iter()
                                .any(|n| n.as_str().to_ascii_lowercase().contains(needle))
                        })
                })
                .count()
        };
        assert_eq!(count_named("clue"), 3, "expected 3 named Clue tokens");
        assert_eq!(count_named("food"), 3, "expected 3 named Food tokens");
        assert_eq!(
            count_named("treasure"),
            3,
            "expected 3 named Treasure tokens"
        );
    });
}

/// Cluster 4E: `ZoneCastExt` alternative costs (`Bolas's Citadel` pays life equal to mana value
/// from top of library with 0 mana; `One with the Multiverse` casts free once per turn from hand).
#[test]
fn wave4_zone_cast_ext_bolass_citadel_and_one_with_multiverse() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let citadel = compile_card(
            &vocab,
            "Bolas's Citadel",
            "Legendary Artifact",
            Some("{3}{B}{B}{B}"),
            None,
            "You may look at the top card of your library any time.\nYou may play lands and cast spells from the top of your library. If you cast a spell this way, pay life equal to its mana value rather than pay its mana cost.",
        );
        let mv3_bear = vanilla_creature(&vocab, "Centaur Bear", "{2}{G}", "Bear", "3", "3");

        let c_cit = CardId(40);
        let c_top = CardId(41);

        let mut game = start_game(
            vocab.clone(),
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: c_cit,
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: citadel,
                },
                SeedCard {
                    card: c_top,
                    owner: ALICE,
                    destination: ObjectDestination::LibraryTop,
                    program: mv3_bear.clone(),
                },
            ],
            &[],
        );

        let top_id = oid(&game, c_top);
        game = advance(
            game,
            ALICE,
            GameCommand::CastWithResources {
                spell: top_id,
                target: None,
                payment: CastingPayment::default(),
            },
        );
        game = resolve_stack(game);

        assert_eq!(
            obj(&game, c_top).zone(),
            ObjectZone::Battlefield,
            "Centaur Bear must be cast off top of library via Bolas's Citadel"
        );
        assert_eq!(
            life(&game, ALICE),
            RulesInteger::from(17),
            "Bolas's Citadel must deduct life equal to mana value (20 - 3 = 17)"
        );

        // Part 2: One with the Multiverse free once-each-turn cast from hand.
        let owtm = compile_card(
            &vocab,
            "One with the Multiverse",
            "Enchantment",
            Some("{6}{U}{U}"),
            None,
            "You may look at the top card of your library any time.\nYou may play lands and cast spells from the top of your library.\nOnce during each of your turns, you may cast a spell from your hand or the top of your library without paying its mana cost.",
        );
        let c_owtm = CardId(42);
        let c_h1 = CardId(43);
        let c_h2 = CardId(44);
        let mut game2 = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: c_owtm,
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: owtm,
                },
                SeedCard {
                    card: c_h1,
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: mv3_bear.clone(),
                },
                SeedCard {
                    card: c_h2,
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: mv3_bear,
                },
            ],
            &[],
        );

        let owtm_id = oid(&game2, c_owtm);
        let h1_id = oid(&game2, c_h1);
        let h2_id = oid(&game2, c_h2);

        game2 = advance(
            game2,
            ALICE,
            GameCommand::CastWithResources {
                spell: h1_id,
                target: None,
                payment: CastingPayment {
                    alternative_cost_source: Some(owtm_id),
                    ..CastingPayment::default()
                },
            },
        );
        game2 = resolve_stack(game2);
        assert_eq!(
            obj(&game2, c_h1).zone(),
            ObjectZone::Battlefield,
            "first free spell from hand via One with the Multiverse must succeed"
        );
        // Second free spell in the same turn must be rejected.
        let second = try_advance(
            &game2,
            ALICE,
            GameCommand::CastWithResources {
                spell: h2_id,
                target: None,
                payment: CastingPayment {
                    alternative_cost_source: Some(owtm_id),
                    ..CastingPayment::default()
                },
            },
        );
        assert!(
            second.is_err(),
            "second free cast via One with the Multiverse in the same turn must be rejected"
        );
    });
}

/// Cluster 4F: Aura ETB/LTB `AttachedHost` anaphora (`Reality Acid` LTB sacrifices enchanted
/// permanent via LKI; `Freeze`-style Aura ETB taps enchanted creature and applies freeze to the
/// enchanted creature rather than the Aura itself).
#[test]
fn wave4_aura_etb_and_ltb_attached_host_anaphora() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let reality_acid = compile_card(
            &vocab,
            "Reality Acid",
            "Enchantment \u{2014} Aura",
            Some("{2}{U}"),
            None,
            "Enchant permanent\nVanishing 3\nWhen Reality Acid leaves the battlefield, enchanted permanent's controller sacrifices it.",
        );
        let disenchant = compile_card(
            &vocab,
            "Disenchant",
            "Instant",
            Some("{1}{W}"),
            None,
            "Destroy target artifact or enchantment.",
        );
        let target_bear = vanilla_creature(&vocab, "Bob Bear", "{1}{G}", "Bear", "2", "2");

        let c_acid = CardId(50);
        let c_dis = CardId(51);
        let c_bear = CardId(52);

        let mut game = start_game(
            vocab.clone(),
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: c_acid,
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: reality_acid,
                },
                SeedCard {
                    card: c_dis,
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: disenchant,
                },
                SeedCard {
                    card: c_bear,
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: target_bear.clone(),
                },
            ],
            &[(ALICE, ManaType::Blue, 3), (ALICE, ManaType::White, 2)],
        );

        let acid_id = oid(&game, c_acid);
        let bear_id = oid(&game, c_bear);
        let dis_id = oid(&game, c_dis);

        game = advance(
            game,
            ALICE,
            GameCommand::CastPaid {
                spell: acid_id,
                target: TargetRef::Object(bear_id),
                payment: mana_payment(&[(ManaType::Blue, 3)]),
            },
        );
        game = resolve_stack(game);
        let acid_bf_id = oid(&game, c_acid);

        // Destroy Reality Acid; its LTB trigger must force Bob to sacrifice Bob Bear!
        game = advance(
            game,
            ALICE,
            GameCommand::CastPaid {
                spell: dis_id,
                target: TargetRef::Object(acid_bf_id),
                payment: mana_payment(&[(ManaType::White, 2)]),
            },
        );
        game = resolve_stack(game);

        assert_eq!(obj(&game, c_acid).zone(), ObjectZone::Graveyard(ALICE));
        assert_eq!(
            obj(&game, c_bear).zone(),
            ObjectZone::Graveyard(BOB),
            "Reality Acid LTB must force enchanted permanent's controller to sacrifice the enchanted creature"
        );

        // Part 2: ETB tap + freeze Aura (`tap enchanted creature. It doesn't untap...`).
        let frost_aura = compile_card(
            &vocab,
            "Chilling Grasp",
            "Enchantment \u{2014} Aura",
            Some("{2}{U}"),
            None,
            "Enchant creature\nWhen Chilling Grasp enters, tap enchanted creature. It doesn't untap during its controller's next untap step.",
        );
        let c_frost = CardId(53);
        let c_bear2 = CardId(54);
        let mut game2 = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: c_frost,
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: frost_aura,
                },
                SeedCard {
                    card: c_bear2,
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: target_bear,
                },
            ],
            &[(ALICE, ManaType::Blue, 3)],
        );
        let frost_id = oid(&game2, c_frost);
        let bear2_id = oid(&game2, c_bear2);
        game2 = advance(
            game2,
            ALICE,
            GameCommand::CastPaid {
                spell: frost_id,
                target: TargetRef::Object(bear2_id),
                payment: mana_payment(&[(ManaType::Blue, 3)]),
            },
        );
        game2 = resolve_stack(game2);
        assert_eq!(
            obj(&game2, c_bear2).tapped(),
            Some(true),
            "enchanted creature must be tapped by ETB trigger"
        );
        // Advance to Bob's turn PrecombatMain (past Bob's Untap step) and verify Bob's Bear
        // stayed tapped while the Aura was not affected.
        for _ in 0..80 {
            if let Some(t) = game2.turn()
                && game2.execution().window().active_player() == BOB
                && t.position().step == Step::PrecombatMain
            {
                break;
            }
            if let Some(d) = game2.pending_decision() {
                if matches!(
                    d.frame(),
                    RuleFrame::Combat(spellwake_engine::combat::CombatDecision::Attackers(_))
                ) {
                    let did = d.id();
                    game2 = advance(
                        game2,
                        ALICE,
                        GameCommand::Reply {
                            decision: did,
                            choice: DecisionReply::DeclareAttackers(vec![]),
                        },
                    );
                    continue;
                }
                break;
            }
            let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
                game2.execution().window().phase()
            else {
                break;
            };
            game2 = advance(game2, holder, GameCommand::Pass);
        }
        assert_eq!(
            obj(&game2, c_bear2).tapped(),
            Some(true),
            "skip-next-untap ('It doesn't untap') must keep the enchanted creature tapped through Bob's untap step"
        );
    });
}

/// Cluster 4G: Un-set `SuperHaste` (`Rocket-Powered Turbo Slug`) grants haste semantics in combat
/// so the creature can attack immediately on the turn it enters the battlefield.
#[test]
fn wave4_rocket_powered_turbo_slug_super_haste_attacks_turn_entered() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let slug = compile_card(
            &vocab,
            "Rocket-Powered Turbo Slug",
            "Creature \u{2014} Slug",
            Some("{3}{R}"),
            Some(("3", "1")),
            "Super haste",
        );

        let c_slug = CardId(60);
        let mut game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![SeedCard {
                card: c_slug,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: slug,
            }],
            &[(ALICE, ManaType::Red, 4)],
        );

        let slug_hand_id = oid(&game, c_slug);
        game = advance(
            game,
            ALICE,
            GameCommand::CastWithResources {
                spell: slug_hand_id,
                target: None,
                payment: CastingPayment {
                    mana: Some(mana_payment(&[(ManaType::Red, 4)])),
                    ..CastingPayment::default()
                },
            },
        );
        game = resolve_stack(game);
        let slug_bf_id = oid(&game, c_slug);
        assert_eq!(obj(&game, c_slug).zone(), ObjectZone::Battlefield);

        // Advance to DeclareAttackers on the SAME turn and declare Rocket-Powered Turbo Slug!
        let mut declared = false;
        for _ in 0..20 {
            if let Some(d) = game.pending_decision() {
                if matches!(
                    d.frame(),
                    RuleFrame::Combat(spellwake_engine::combat::CombatDecision::Attackers(_))
                ) {
                    let did = d.id();
                    let _ = advance(
                        game,
                        ALICE,
                        GameCommand::Reply {
                            decision: did,
                            choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                                attacker: slug_bf_id,
                                defender: BOB,
                                defending_planeswalker: None,
                            }]),
                        },
                    );
                    declared = true;
                    break;
                }
                break;
            }
            let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
                game.execution().window().phase()
            else {
                break;
            };
            game = advance(game, holder, GameCommand::Pass);
        }
        assert!(
            declared,
            "Rocket-Powered Turbo Slug with Super haste must be legal to declare as an attacker on the turn it enters"
        );
    });
}
