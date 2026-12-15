//! Live `GameState` E2E regression suite for Wave 7 systemic CR, compiler, lowering, and
//! hostile stress-board fixes across `oracle_compiler`, `card_programs`, and `engine`:
//!
//! - `Solemnity` entering-counter lookahead guard (no `objects[id]` panic on `Vivid Creek` / `Necrogen Censer`)
//! - `Grafdigger's Cage` same-zone replacement no-op guard (`Reanimate` / `Chaos Warp`)
//! - CR 701.54a `TimeTravel` 3-pile independent partition across controlled battlefield permanents
//!   and own exiled suspended cards, emitting `TimeCounterRemoved` to trigger Suspend cast
//! - CR 115.3 repeated `"target creature"` across separate statements (`Seeds of Strength`)
//!   without over-splitting compound-verb single targets (`Neurok Transmuter`)
//! - CR 502.3 `UntapKeepTappedFrame` validation & deterministic sampling (`Winter Orb`)

use std::collections::BTreeMap;
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::compile_v2_with_reason;
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::RulesInteger;
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_contracts::names::NameRules;
use spellwake_engine::{
    combat::CombatRules,
    effects::{CounterKind, DecisionReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    mana::{
        CastingPayment, FloatingMana, ManaAbilityId, ManaAbilityRef, ManaPayment, ManaSpend,
        ManaType,
    },
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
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

fn with_large_stack(f: impl FnOnce() + Send + 'static) {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(f)
        .expect("spawn thread");
    handle.join().expect("thread join");
}

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members = vec![
        "Bear", "Elf", "Goblin", "Human", "Illusion", "Plant", "Shaman", "Wizard", "Zombie",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect::<Vec<_>>();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("systemic-semantic-wave7".into(), [77u8; 32], members)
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
        oracle_id: Some("00000000-0000-0000-0000-000000000077".to_string()),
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
        program_evidence: "wave7-e2e-test",
    };
    let prog = compile_v2_with_reason(&card, vocab)
        .unwrap_or_else(|e| panic!("failed to compile '{name}': {e:?}"));
    prog.validate(vocab)
        .unwrap_or_else(|e| panic!("failed to validate '{name}': {e:?}"));
    prog
}

fn seed(card: u64, owner: SeatId, destination: ObjectDestination, program: Program) -> SeedCard {
    SeedCard {
        card: CardId(card),
        owner,
        destination,
        program,
    }
}

fn setup_game(
    vocab: Arc<CreatureTypeVocabulary>,
    cards: Vec<SeedCard>,
    mana: Vec<(SeatId, Vec<(ManaType, i64)>)>,
    step: Step,
) -> GameState {
    let seats = vec![ALICE, BOB];
    let battlefield_order = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let names = Arc::new(NameRules::literal_names());
    let ctx = GameContext::new(
        "wave7-test".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "wave7-test-v1".into(),
        "wave7-test".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let mut floating = Vec::new();
    for (seat, colors) in mana {
        for (mana_type, amount) in colors {
            floating.push(FloatingMana {
                player: seat,
                mana_type,
                amount: RulesInteger::from(amount),
            });
        }
    }
    let game_seed = GameSeed::with_uniform_life(
        seats.clone(),
        ALICE,
        cards,
        battlefield_order,
        floating,
        RulesInteger::from(20),
        CombatRules::UnrestrictedFreeForAll,
        vocab,
        names,
    );
    GameState::initialize_scheduled_with_setup(
        GameId(77),
        ctx,
        game_seed,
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

fn find_card(game: &GameState, card_id: CardId) -> ObjectId {
    game.execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.card_id() == Some(card_id))
        .unwrap_or_else(|| panic!("missing card {card_id:?}"))
        .id()
}

fn priority_holder(game: &GameState) -> Option<SeatId> {
    match game.execution().window().phase() {
        WindowPhase::Priority(PriorityPhase::Ready { holder })
        | WindowPhase::Priority(PriorityPhase::RequiresChecks { candidate: holder }) => {
            Some(holder)
        }
        _ => None,
    }
}

fn advance(game: &GameState, actor: SeatId, command: GameCommand) -> GameState {
    let dbg = format!("{command:?}");
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command,
    })
    .unwrap_or_else(|e| panic!("command {dbg} failed: {e:?}"))
    .into_state()
}

fn resolve_stack(mut game: GameState) -> GameState {
    for _ in 0..40 {
        if game.pending_decision().is_some() {
            break;
        }
        if game.execution().window().entries().is_empty() {
            break;
        }
        let Some(holder) = priority_holder(&game) else {
            break;
        };
        game = advance(&game, holder, GameCommand::Pass);
    }
    game
}

fn mana_payment(spends: &[(ManaType, i64)]) -> ManaPayment {
    ManaPayment {
        spend: spends
            .iter()
            .map(|&(mana_type, n)| ManaSpend {
                mana_type,
                amount: RulesInteger::from(n),
            })
            .collect(),
        from_lots: BTreeMap::new(),
    }
}

fn basic_forest(vocab: &CreatureTypeVocabulary) -> Program {
    compile_card(
        vocab,
        "Forest",
        "Basic Land — Forest",
        None,
        None,
        "{T}: Add {G}.",
    )
}

#[test]
fn solemnity_prevents_entering_counters_without_panicking() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let solemnity = compile_card(
            &vocab,
            "Solemnity",
            "Enchantment",
            Some("{2}{W}"),
            None,
            "Players can't get counters.\nCounters can't be put on artifacts, creatures, enchantments, or lands.",
        );
        let vivid_creek = compile_card(
            &vocab,
            "Vivid Creek",
            "Land",
            None,
            None,
            "This land enters tapped with two charge counters on it.\n{T}: Add {U}.\n{T}, Remove a charge counter from this land: Add one mana of any color.",
        );
        let censer = compile_card(
            &vocab,
            "Necrogen Censer",
            "Artifact",
            Some("{3}"),
            None,
            "This artifact enters with two charge counters on it.\n{T}, Remove a charge counter from this artifact: Target player loses 2 life.",
        );
        let game = setup_game(
            vocab,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    solemnity,
                ),
                seed(2, ALICE, ObjectDestination::Hand, vivid_creek),
                seed(3, ALICE, ObjectDestination::Hand, censer),
            ],
            vec![(ALICE, vec![(ManaType::Colourless, 3)])],
            Step::PrecombatMain,
        );

        let land_id = find_card(&game, CardId(2));
        let game = advance(&game, ALICE, GameCommand::PlayLand { land: land_id });
        let land_bf = find_card(&game, CardId(2));
        assert_eq!(
            game.execution()
                .window()
                .cards()
                .get(land_bf)
                .expect("vivid creek")
                .zone(),
            ObjectZone::Battlefield
        );
        assert_eq!(
            game.execution()
                .counters_of_kind(land_bf, CounterKind::Charge),
            RulesInteger::from(0),
            "Solemnity prevents entering charge counters on Vivid Creek without panicking"
        );

        let censer_id = find_card(&game, CardId(3));
        let game = advance(
            &game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: censer_id,
                payment: Some(mana_payment(&[(ManaType::Colourless, 3)])),
            },
        );
        let game = resolve_stack(game);
        let censer_bf = find_card(&game, CardId(3));
        assert_eq!(
            game.execution()
                .window()
                .cards()
                .get(censer_bf)
                .expect("censer")
                .zone(),
            ObjectZone::Battlefield
        );
        assert_eq!(
            game.execution()
                .counters_of_kind(censer_bf, CounterKind::Charge),
            RulesInteger::from(0),
            "Solemnity prevents entering charge counters on Necrogen Censer without panicking"
        );
    });
}

#[test]
fn grafdiggers_cage_blocks_reanimate_without_same_zone_error() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let cage = compile_card(
            &vocab,
            "Grafdigger's Cage",
            "Artifact",
            Some("{1}"),
            None,
            "Creature cards in graveyards and libraries can't enter the battlefield.\nPlayers can't cast spells from graveyards or libraries.",
        );
        let bear = compile_card(
            &vocab,
            "Grizzly Bears",
            "Creature — Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            "",
        );
        let reanimate = compile_card(
            &vocab,
            "Reanimate",
            "Sorcery",
            Some("{B}"),
            None,
            "Put target creature card from a graveyard onto the battlefield under your control. You lose life equal to its mana value.",
        );
        let game = setup_game(
            vocab,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    cage,
                ),
                seed(2, ALICE, ObjectDestination::Graveyard, bear),
                seed(3, ALICE, ObjectDestination::Hand, reanimate),
            ],
            vec![(ALICE, vec![(ManaType::Black, 1)])],
            Step::PrecombatMain,
        );

        let reanimate_id = find_card(&game, CardId(3));
        let bear_gy = find_card(&game, CardId(2));
        let game = advance(
            &game,
            ALICE,
            GameCommand::CastPaid {
                spell: reanimate_id,
                target: TargetRef::Object(bear_gy),
                payment: mana_payment(&[(ManaType::Black, 1)]),
            },
        );
        let game = resolve_stack(game);
        let bear_after = find_card(&game, CardId(2));
        assert_eq!(
            game.execution()
                .window()
                .cards()
                .get(bear_after)
                .expect("bear")
                .zone(),
            ObjectZone::Graveyard(ALICE),
            "Grafdigger's Cage keeps Reanimate's target in the graveyard without a SameZone crash"
        );
    });
}

#[test]
fn time_travel_independently_adds_removes_and_triggers_suspend_cast() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let rift_bolt = compile_card(
            &vocab,
            "Rift Bolt",
            "Sorcery",
            Some("{2}{R}"),
            None,
            "Rift Bolt deals 3 damage to any target.\nSuspend 1—{R}",
        );
        let chronozoa = compile_card(
            &vocab,
            "Chronozoa",
            "Creature — Illusion",
            Some("{3}{U}"),
            Some(("3", "3")),
            "Flying\nVanishing 3 (This creature enters with three time counters on it. At the beginning of your upkeep, remove a time counter from it. When the last is removed, sacrifice it.)",
        );
        let time_travel_spell = compile_card(
            &vocab,
            "Wibbly-wobbly, Timey-wimey",
            "Sorcery",
            Some("{1}{U}"),
            None,
            "Time travel.",
        );
        let game = setup_game(
            vocab,
            vec![
                seed(1, ALICE, ObjectDestination::Hand, rift_bolt),
                seed(2, ALICE, ObjectDestination::Hand, chronozoa),
                seed(3, ALICE, ObjectDestination::Hand, time_travel_spell),
            ],
            vec![(
                ALICE,
                vec![
                    (ManaType::Red, 1),
                    (ManaType::Blue, 2),
                    (ManaType::Colourless, 4),
                ],
            )],
            Step::PrecombatMain,
        );

        // Cast Chronozoa so it enters the battlefield with 3 time counters via Vanishing 3.
        let chrono_hand = find_card(&game, CardId(2));
        let game = advance(
            &game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: chrono_hand,
                payment: Some(mana_payment(&[
                    (ManaType::Blue, 1),
                    (ManaType::Colourless, 3),
                ])),
            },
        );
        let game = resolve_stack(game);

        // Suspend Rift Bolt (exiled with 1 time counter).
        let rift_hand = find_card(&game, CardId(1));
        let game = advance(
            &game,
            ALICE,
            GameCommand::Suspend {
                source: rift_hand,
                payment: Some(mana_payment(&[(ManaType::Red, 1)])),
            },
        );
        let rift_exile = find_card(&game, CardId(1));
        let chrono_bf = find_card(&game, CardId(2));
        assert_eq!(
            game.execution()
                .counters_of_kind(rift_exile, CounterKind::Time),
            RulesInteger::from(1)
        );
        assert_eq!(
            game.execution()
                .counters_of_kind(chrono_bf, CounterKind::Time),
            RulesInteger::from(3)
        );

        // Cast Time Travel sorcery.
        let tt_id = find_card(&game, CardId(3));
        let game = advance(
            &game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: tt_id,
                payment: Some(mana_payment(&[
                    (ManaType::Blue, 1),
                    (ManaType::Colourless, 1),
                ])),
            },
        );
        let game = resolve_stack(game);

        // Must pause on a 3-pile Partition prompt containing BOTH Chronozoa (battlefield)
        // and Rift Bolt (suspended in exile).
        let pending = game
            .pending_decision()
            .expect("CR 701.54a Time Travel partition prompt");
        let RuleFrame::PromptChoice(frame) = pending.frame() else {
            panic!("expected PromptChoice frame, got {:?}", pending.frame());
        };
        let ResolvedPromptDomain::Partition {
            candidates,
            pile_count,
            ..
        } = &frame.domain
        else {
            panic!("expected Partition domain, got {:?}", frame.domain);
        };
        assert_eq!(*pile_count, 3);
        assert!(
            candidates.contains(&chrono_bf) && candidates.contains(&rift_exile),
            "Time Travel must include both controlled battlefield time-counter permanents and own suspended exiled cards"
        );

        // Pile 0 = add time counter (Chronozoa: 3 -> 4), Pile 1 = remove time counter (Rift Bolt: 1 -> 0).
        let game = advance(
            &game,
            ALICE,
            GameCommand::Reply {
                decision: pending.id(),
                choice: DecisionReply::PromptChoice(PromptChoiceReply::Partition(vec![
                    vec![chrono_bf],
                    vec![rift_exile],
                    vec![],
                ])),
            },
        );

        assert_eq!(
            game.execution()
                .counters_of_kind(chrono_bf, CounterKind::Time),
            RulesInteger::from(4),
            "Chronozoa gained 1 time counter from pile 0"
        );
        assert_eq!(
            game.execution()
                .counters_of_kind(rift_exile, CounterKind::Time),
            RulesInteger::from(0),
            "Rift Bolt lost its last time counter from pile 1"
        );
        assert!(
            !game.execution().window().entries().is_empty(),
            "Removing the last time counter from suspended Rift Bolt via Time Travel must trigger Suspend cast (CR 702.62a)"
        );
    });
}

#[test]
fn seeds_of_strength_targets_same_creature_three_times() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let bear = compile_card(
            &vocab,
            "Grizzly Bears",
            "Creature — Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            "",
        );
        let seeds = compile_card(
            &vocab,
            "Seeds of Strength",
            "Instant",
            Some("{G}{W}"),
            None,
            "Target creature gets +1/+1 until end of turn.\nTarget creature gets +1/+1 until end of turn.\nTarget creature gets +1/+1 until end of turn.",
        );
        let game = setup_game(
            vocab,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear,
                ),
                seed(2, ALICE, ObjectDestination::Hand, seeds),
            ],
            vec![(ALICE, vec![(ManaType::Green, 1), (ManaType::White, 1)])],
            Step::PrecombatMain,
        );

        let bear_id = find_card(&game, CardId(1));
        let seeds_id = find_card(&game, CardId(2));
        let mut payment = CastingPayment {
            mana: Some(mana_payment(&[(ManaType::Green, 1), (ManaType::White, 1)])),
            ..CastingPayment::default()
        };
        payment.slot_targets = vec![
            vec![TargetRef::Object(bear_id)],
            vec![TargetRef::Object(bear_id)],
            vec![TargetRef::Object(bear_id)],
        ];
        let game = advance(
            &game,
            ALICE,
            GameCommand::CastWithResources {
                spell: seeds_id,
                target: None,
                payment,
            },
        );
        let game = resolve_stack(game);
        let eval = game.execution().evaluated_characteristics().expect("eval");
        let bear_view = eval.get(bear_id).expect("bear view");
        let pt = bear_view.power_toughness.as_ref().expect("bear p/t");
        assert_eq!(pt.derived.power, RulesInteger::from(5));
        assert_eq!(pt.derived.toughness, RulesInteger::from(5));
    });
}

#[test]
fn untap_keep_tapped_frame_validates_and_samples_winter_orb() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let winter_orb = compile_card(
            &vocab,
            "Winter Orb",
            "Artifact",
            Some("{2}"),
            None,
            "As long as this artifact is untapped, players can't untap more than one land during their untap steps.",
        );
        let forest = basic_forest(&vocab);
        let mut cur = setup_game(
            vocab,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    winter_orb,
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    forest.clone(),
                ),
                seed(
                    3,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    forest.clone(),
                ),
                seed(
                    4,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    forest.clone(),
                ),
                seed(5, ALICE, ObjectDestination::LibraryTop, forest.clone()),
                seed(6, ALICE, ObjectDestination::LibraryTop, forest.clone()),
                seed(7, BOB, ObjectDestination::LibraryTop, forest.clone()),
                seed(8, BOB, ObjectDestination::LibraryTop, forest),
            ],
            vec![],
            Step::PrecombatMain,
        );

        // Tap all 3 of Alice's Forests for mana before passing through Bob's turn to Alice's next untap.
        for cid in [CardId(2), CardId(3), CardId(4)] {
            let oid = find_card(&cur, cid);
            let eval = cur.execution().evaluated_characteristics().expect("eval");
            let mana_ab = eval
                .get(oid)
                .expect("forest")
                .mana_abilities()
                .into_iter()
                .next()
                .unwrap_or(ManaAbilityRef::Printed(ManaAbilityId(0)));
            cur = advance(
                &cur,
                ALICE,
                GameCommand::ActivateMana {
                    source: oid,
                    ability: mana_ab,
                },
            );
        }

        let mut saw_untap_frame = false;
        for _ in 0..160 {
            if let Some(pending) = cur.pending_decision()
                && let RuleFrame::UntapKeepTapped(frame) = pending.frame()
            {
                saw_untap_frame = true;
                assert_eq!(frame.minimum_keep_tapped(), 2);
                assert!(
                    !frame.is_valid_keep_tapped(&[]),
                    "Untapping all 3 lands under Winter Orb must be rejected"
                );
                let sample = frame.sample_valid_keep_tapped();
                assert_eq!(
                    sample.len(),
                    2,
                    "Must keep exactly 2 of 3 tapped lands tapped"
                );
                assert!(frame.is_valid_keep_tapped(&sample));
                cur = advance(
                    &cur,
                    pending.chooser(),
                    GameCommand::Reply {
                        decision: pending.id(),
                        choice: DecisionReply::UntapKeepTapped(sample),
                    },
                );
                assert!(
                    cur.pending_decision().is_none(),
                    "Valid sample_valid_keep_tapped reply must resolve UntapKeepTapped cleanly"
                );
                break;
            }
            let Some(holder) = priority_holder(&cur) else {
                break;
            };
            cur = advance(&cur, holder, GameCommand::Pass);
        }
        assert!(
            saw_untap_frame,
            "Expected Winter Orb to raise UntapKeepTappedFrame during Alice's untap step"
        );
    });
}

#[test]
fn consign_to_memory_counters_triggered_not_activated_abilities() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let consign = compile_card(
            &vocab,
            "Consign to Memory",
            "Instant",
            Some("{U}"),
            None,
            "Replicate {1}\nCounter target triggered ability or colorless spell.",
        );
        let pinger = compile_card(
            &vocab,
            "Prodigal Sorcerer",
            "Creature — Human Wizard",
            Some("{2}{U}"),
            Some(("1", "1")),
            "{T}: This creature deals 1 damage to any target.",
        );
        let etb_draw = compile_card(
            &vocab,
            "Elvish Visionary",
            "Creature — Elf Shaman",
            Some("{1}{G}"),
            Some(("1", "1")),
            "When this creature enters, draw a card.",
        );
        let forest = basic_forest(&vocab);
        let game = setup_game(
            vocab,
            vec![
                seed(1, BOB, ObjectDestination::Hand, consign),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    pinger,
                ),
                seed(3, ALICE, ObjectDestination::Hand, etb_draw),
                seed(4, ALICE, ObjectDestination::LibraryTop, forest.clone()),
                seed(5, BOB, ObjectDestination::LibraryTop, forest),
            ],
            vec![
                (ALICE, vec![(ManaType::Green, 1), (ManaType::Colourless, 1)]),
                (BOB, vec![(ManaType::Blue, 2)]),
            ],
            Step::PrecombatMain,
        );

        let pinger_id = find_card(&game, CardId(2));
        let consign_id = find_card(&game, CardId(1));

        // 1. Alice activates Prodigal Sorcerer's activated ability targeting Bob.
        let pinger_prog = game
            .execution()
            .programs()
            .find(|(cid, _)| *cid == CardId(2))
            .expect("pinger program")
            .1;
        let act_ab = pinger_prog.activated[0].id;
        let game = advance(
            &game,
            ALICE,
            GameCommand::ActivateAbility {
                source: pinger_id,
                ability: act_ab,
                target: TargetRef::Player(BOB),
                payment: None,
            },
        );
        let game = advance(&game, ALICE, GameCommand::Pass);
        let activated_stack_id = game
            .execution()
            .window()
            .entries()
            .last()
            .expect("activated ability on stack")
            .id();

        // Consign to Memory MUST NOT legally target an activated ability on the stack!
        let rejected = game.advance(GameInput {
            basis: game.basis().clone(),
            actor: BOB,
            command: GameCommand::CastPaid {
                spell: consign_id,
                target: TargetRef::Stack(activated_stack_id),
                payment: mana_payment(&[(ManaType::Blue, 1)]),
            },
        });
        assert!(
            rejected.is_err(),
            "Consign to Memory (triggered_only) must reject targeting an activated ability"
        );

        // Let the ping resolve cleanly.
        let game = resolve_stack(game);
        assert_eq!(
            game.execution().life_total(BOB),
            Some(&RulesInteger::from(19))
        );

        // 2. Alice casts Elvish Visionary; its ETB triggered ability goes on the stack.
        let visionary_id = find_card(&game, CardId(3));
        let game = advance(
            &game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: visionary_id,
                payment: Some(mana_payment(&[
                    (ManaType::Green, 1),
                    (ManaType::Colourless, 1),
                ])),
            },
        );
        // Resolve the creature spell so its ETB trigger enters the stack.
        let game = advance(&game, ALICE, GameCommand::Pass);
        let game = advance(&game, BOB, GameCommand::Pass);
        let triggered_stack_id = game
            .execution()
            .window()
            .entries()
            .last()
            .expect("ETB triggered ability on stack")
            .id();

        let game = advance(&game, ALICE, GameCommand::Pass);
        let hand_before = game
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|o| o.zone() == ObjectZone::Hand(ALICE))
            .count();
        let consign_id = find_card(&game, CardId(1));
        let game = advance(
            &game,
            BOB,
            GameCommand::CastPaid {
                spell: consign_id,
                target: TargetRef::Stack(triggered_stack_id),
                payment: mana_payment(&[(ManaType::Blue, 1)]),
            },
        );
        let game = resolve_stack(game);
        let hand_after = game
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|o| o.zone() == ObjectZone::Hand(ALICE))
            .count();
        assert_eq!(
            hand_after, hand_before,
            "Consign to Memory must counter Elvish Visionary's ETB triggered ability"
        );
    });
}

#[test]
fn panther_pounce_and_wave7_regression_cards_compile_cleanly() {
    with_large_stack(|| {
        let mut members = vec![
            "Bear", "Dragon", "Elephant", "Elf", "Goblin", "Human", "Illusion", "Plant", "Shaman",
            "Sliver", "Spider", "Turtle", "Wizard", "Wurm", "Zombie",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();
        members.sort();
        members.dedup();
        let vocab = Arc::new(
            CreatureTypeVocabulary::new("wave7-regression-vocab".into(), [78u8; 32], members)
                .expect("vocab"),
        );
        for (name, tl, cost, oracle) in [
            (
                "Panther Pounce",
                "Instant",
                Some("{W}"),
                "Target player investigates. Target creature gets +1/+0 and gains flying until end of turn. Untap it.",
            ),
            (
                "Wild Shape",
                "Instant",
                Some("{G}"),
                "Choose one. Until end of turn, target creature you control has that base power and toughness, becomes that creature type, and gains that ability.\n• 1/3 Turtle with hexproof.\n• 1/5 Spider with reach.\n• 3/3 Elephant with trample.",
            ),
            (
                "Torrent of Lava",
                "Sorcery",
                Some("{X}{R}{R}"),
                "Torrent of Lava deals X damage to each creature without flying.\nAs long as Torrent of Lava is on the stack, each creature has \"{T}: Prevent the next 1 damage that would be dealt to this creature by Torrent of Lava this turn.\"",
            ),
            (
                "Archery Training",
                "Enchantment — Aura",
                Some("{W}"),
                "Enchant creature\nAt the beginning of your upkeep, you may put an arrow counter on this Aura.\nEnchanted creature has \"{T}: This creature deals X damage to target attacking or blocking creature, where X is the number of arrow counters on Archery Training.\"",
            ),
            (
                "Scale Up",
                "Sorcery",
                Some("{G}"),
                "Until end of turn, target creature you control becomes a green Wurm with base power and toughness 6/4.\nOverload {4}{G}{G}",
            ),
            (
                "Dragonshift",
                "Instant",
                Some("{1}{U}{R}"),
                "Until end of turn, target creature you control becomes a blue and red Dragon with base power and toughness 4/4, loses all abilities, and gains flying.\nOverload {3}{U}{U}{R}{R}",
            ),
            (
                "Hold for Ransom",
                "Enchantment — Aura",
                Some("{1}{W}"),
                "Enchant creature\nEnchanted creature can't attack or block and has \"{7}: Hold for Ransom's controller sacrifices it and draws a card. Activate only as a sorcery.\"",
            ),
        ] {
            let _ = compile_card(&vocab, name, tl, cost, None, oracle);
        }
    });
}
