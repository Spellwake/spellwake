//! Live `GameState` E2E regression suite for the 1,089-case Keeping It Casual CR audit.
//!
//! Every test compiles real MTG Oracle wording through `compile_custom_card` ->
//! `oracle_compiler` -> `v2_lowering` -> `Program::validate` and verifies exact 2026
//! Comprehensive Rules semantics in live `GameState` execution. Zero per-card shortcuts;
//! every case locks in a generic CR primitive or systemic engine fix.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use spellwake_card_programs::catalog_support::vocabulary_with_extra_subtypes;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::RulesInteger;
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_contracts::names::NameRules;
use spellwake_engine::{
    combat::{
        AttackDeclaration, BlockDeclaration, CombatDamageAssignment, CombatDecision, CombatRules,
    },
    damage::DamageRecipient,
    effects::{CounterKind, DecisionReply, LibraryTopReply, OptionalEffectChoice, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    mana::{CastResource, CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{CardType, Program},
    setup::{GameSeed, StartingLife},
    stack_window::WindowPhase,
    targets::TargetRef,
    toolbox::PromptChoiceReply,
    turn::{Step, TurnStart},
};

#[path = "../../../crates/engine/test_support/creature_vocabulary.rs"]
mod test_vocabulary;

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);

fn with_large_stack(f: impl FnOnce() + Send + 'static) {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(f)
        .expect("spawn thread");
    handle.join().expect("thread join");
}

fn full_vocab() -> Arc<CreatureTypeVocabulary> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/domains/rules-engine/benchmarks/reported-cards/creature-vocabulary-20261106.json");
    let base = test_vocabulary::load_vocabulary(&path).expect("pinned benchmark vocabulary");
    Arc::new(vocabulary_with_extra_subtypes(&base))
}

#[allow(clippy::too_many_arguments)]
fn compile_card(
    vocab: &CreatureTypeVocabulary,
    name: &str,
    mana_cost: Option<&str>,
    type_line: &str,
    oracle_text: &str,
    power: Option<&str>,
    toughness: Option<&str>,
    loyalty: Option<&str>,
) -> Program {
    let input = CustomCardCompileInput {
        layout: "normal".to_owned(),
        rarity: "rare".to_owned(),
        faces: vec![CustomCardFaceRules {
            name: name.to_owned(),
            mana_cost: mana_cost.map(str::to_owned),
            type_line: type_line.to_owned(),
            oracle_text: oracle_text.to_owned(),
            power: power.map(str::to_owned),
            toughness: toughness.map(str::to_owned),
            loyalty: loyalty.map(str::to_owned),
            defense: None,
            color_indicator: None,
        }],
        set_plugin: None,
    };
    let compiled = compile_custom_card(&input, vocab);
    let prog = compiled
        .program
        .unwrap_or_else(|| panic!("compile {name} failed: {:?}", compiled.report));
    prog.validate(vocab)
        .unwrap_or_else(|e| panic!("validate {name} failed: {e:?}"));
    *prog
}

fn vanilla(
    vocab: &CreatureTypeVocabulary,
    name: &str,
    cost: &str,
    subtype: &str,
    p: &str,
    t: &str,
) -> Program {
    compile_card(
        vocab,
        name,
        Some(cost),
        &format!("Creature — {subtype}"),
        "",
        Some(p),
        Some(t),
        None,
    )
}

fn seed(card: u64, owner: SeatId, destination: ObjectDestination, program: Program) -> SeedCard {
    SeedCard {
        card: CardId(card),
        owner,
        destination,
        program,
    }
}

#[allow(clippy::too_many_arguments)]
fn setup_game_with_life(
    vocab: Arc<CreatureTypeVocabulary>,
    seats: Vec<SeatId>,
    active: SeatId,
    life_totals: BTreeMap<SeatId, RulesInteger>,
    cards: Vec<SeedCard>,
    mana: Vec<(SeatId, Vec<(ManaType, i64)>)>,
    step: Step,
) -> GameState {
    let battlefield_order = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let names = Arc::new(NameRules::literal_names());
    let ctx = GameContext::new(
        "kic-e2e".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "kic-e2e-v1".into(),
        "kic-e2e".into(),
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
    let mut game_seed = GameSeed::with_uniform_life(
        seats.clone(),
        active,
        cards,
        battlefield_order,
        floating,
        RulesInteger::from(20),
        CombatRules::UnrestrictedFreeForAll,
        vocab,
        names,
    );
    game_seed.life = seats
        .iter()
        .map(|&player| StartingLife {
            player,
            total: life_totals
                .get(&player)
                .cloned()
                .unwrap_or_else(|| 20.into()),
        })
        .collect();
    GameState::initialize_scheduled_with_setup(
        GameId(202),
        ctx,
        game_seed,
        TurnStart { number: 6, step },
        |game| {
            for &seat in &seats {
                game.seed_turn_start_control(seat)?;
            }
            Ok(())
        },
    )
    .expect("initialize game")
    .into_state()
    .with_entropy(spellwake_engine::shuffle::EntropyTape::new(vec![1; 128]))
}

fn setup_duel(
    vocab: Arc<CreatureTypeVocabulary>,
    cards: Vec<SeedCard>,
    mana: Vec<(SeatId, Vec<(ManaType, i64)>)>,
    step: Step,
) -> GameState {
    setup_game_with_life(
        vocab,
        vec![ALICE, BOB],
        ALICE,
        BTreeMap::from([(ALICE, 20.into()), (BOB, 20.into())]),
        cards,
        mana,
        step,
    )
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

fn find_card_zone(game: &GameState, card_id: CardId) -> ObjectZone {
    game.execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.card_id() == Some(card_id))
        .unwrap_or_else(|| panic!("missing card {card_id:?}"))
        .zone()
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
    .map(spellwake_engine::game::NativeCandidate::into_state)
}

fn advance(game: &GameState, actor: SeatId, command: GameCommand) -> GameState {
    let dbg = format!("{command:?}");
    try_advance(game, actor, command).unwrap_or_else(|e| panic!("command {dbg} failed: {e:?}"))
}

fn spend(colors: &[(ManaType, i64)]) -> ManaPayment {
    ManaPayment {
        spend: colors
            .iter()
            .map(|&(mana_type, amount)| ManaSpend {
                mana_type,
                amount: RulesInteger::from(amount),
            })
            .collect(),
        from_lots: BTreeMap::new(),
    }
}

fn priority_holder(game: &GameState) -> Option<SeatId> {
    match game.execution().window().phase() {
        WindowPhase::Priority(PriorityPhase::Ready { holder }) => Some(holder),
        _ => None,
    }
}

fn pass_priority(game: &GameState) -> GameState {
    let holder = priority_holder(game).expect("expected open priority");
    advance(game, holder, GameCommand::Pass)
}

fn counters_of(game: &GameState, obj: ObjectId, kind: CounterKind) -> RulesInteger {
    game.execution().permanent_counter_count(obj, kind)
}

fn resolve_stack(mut game: GameState) -> GameState {
    for _ in 0..80 {
        if let Some(dec) = game.pending_decision() {
            let chooser = dec.chooser();
            let id = dec.id();
            let reply = match dec.frame() {
                RuleFrame::Triggers(t) => DecisionReply::OrderTriggers(t.instances().to_vec()),
                RuleFrame::TimestampOrder(t) => {
                    DecisionReply::TimestampOrder(t.members().iter().map(|m| m.member).collect())
                }
                RuleFrame::OptionalEffect(_) => {
                    DecisionReply::OptionalEffect(OptionalEffectChoice::Take)
                }
                RuleFrame::LibraryTop(lt) => {
                    if let Some(&first) = lt.domain_top_first().first() {
                        DecisionReply::LibraryTop(LibraryTopReply::Scry {
                            top_first: vec![],
                            bottom_top_first: vec![first],
                        })
                    } else {
                        DecisionReply::LibraryTop(LibraryTopReply::Scry {
                            top_first: vec![],
                            bottom_top_first: vec![],
                        })
                    }
                }
                RuleFrame::TriggerTarget(tt) => {
                    if let Some((min, _)) = tt.permanent_target_bounds() {
                        DecisionReply::TriggerPermanentTargets(
                            tt.domain().iter().copied().take(min).collect(),
                        )
                    } else {
                        DecisionReply::TriggerTarget(tt.domain()[0])
                    }
                }
                other => panic!("unexpected decision during resolve_stack: {other:?}"),
            };
            game = advance(
                &game,
                chooser,
                GameCommand::Reply {
                    decision: id,
                    choice: reply,
                },
            );
            continue;
        }
        if game.execution().window().entries().is_empty() {
            break;
        }
        game = pass_priority(&game);
    }
    assert!(
        game.execution().window().entries().is_empty() && game.pending_decision().is_none(),
        "stack did not clear"
    );
    game
}

// ===========================================================================
// 1. CR 704.5y + CR 613.7d/e: Role SBA keeps newest attachment timestamp, NOT max ObjectId
// ===========================================================================

#[test]
fn kic_cr704_5y_role_sba_keeps_newest_attachment_timestamp_over_object_id() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let bear_a = vanilla(&vocab, "Bear Alpha", "{1}{G}", "Bear", "2", "2");
        let bear_b = vanilla(&vocab, "Bear Beta", "{1}{G}", "Bear", "2", "2");
        let role_1 = compile_card(
            &vocab,
            "Monster Role Aura",
            Some("{G}"),
            "Enchantment — Aura Role",
            "Enchant creature\nEnchanted creature gets +1/+1 and has trample.",
            None,
            None,
            None,
        );
        let role_2 = compile_card(
            &vocab,
            "Wicked Role Aura",
            Some("{B}"),
            "Enchantment — Aura Role",
            "Enchant creature\nEnchanted creature gets +1/+1.",
            None,
            None,
            None,
        );
        let move_aura = compile_card(
            &vocab,
            "Aura Finesse Spell",
            Some("{U}"),
            "Instant",
            "Attach target Aura you control to target creature.",
            None,
            None,
            None,
        );

        let mut game = setup_duel(
            Arc::clone(&vocab),
            vec![
                // CardId(1) = Role 1 (OLDER ObjectId!), CardId(2) = Role 2 (NEWER ObjectId!)
                seed(1, ALICE, ObjectDestination::Hand, role_1),
                seed(2, ALICE, ObjectDestination::Hand, role_2),
                seed(
                    4,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear_a,
                ),
                seed(
                    5,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear_b,
                ),
                seed(6, ALICE, ObjectDestination::Hand, move_aura),
            ],
            vec![(
                ALICE,
                vec![
                    (ManaType::Green, 2),
                    (ManaType::Black, 2),
                    (ManaType::Blue, 2),
                ],
            )],
            Step::PrecombatMain,
        );

        let bear_a_id = find_card(&game, CardId(4));
        let bear_b_id = find_card(&game, CardId(5));

        // 1. Cast Role 1 (older ObjectId) onto Bear Alpha.
        let r1_hand = find_card(&game, CardId(1));
        game = advance(
            &game,
            ALICE,
            GameCommand::CastPaid {
                spell: r1_hand,
                target: TargetRef::Object(bear_a_id),
                payment: spend(&[(ManaType::Green, 1)]),
            },
        );
        game = resolve_stack(game);
        let r1_bf = find_card(&game, CardId(1));

        // 2. Cast Role 2 (newer ObjectId) onto Bear Beta.
        let r2_hand = find_card(&game, CardId(2));
        game = advance(
            &game,
            ALICE,
            GameCommand::CastPaid {
                spell: r2_hand,
                target: TargetRef::Object(bear_b_id),
                payment: spend(&[(ManaType::Black, 1)]),
            },
        );
        game = resolve_stack(game);
        let r2_bf = find_card(&game, CardId(2));
        assert!(
            r1_bf < r2_bf,
            "test precondition: Role 1 ({r1_bf:?}) must have smaller ObjectId than Role 2 ({r2_bf:?})"
        );

        // 3. Move Role 1 onto Bear Beta -> CR 613.7d/e gives Role 1 a NEWER attachment timestamp!
        let finesse = find_card(&game, CardId(6));
        game = advance(
            &game,
            ALICE,
            GameCommand::CastWithResources {
                spell: finesse,
                target: None,
                payment: CastingPayment {
                    mana: Some(spend(&[(ManaType::Blue, 1)])),
                    fixed_targets: vec![TargetRef::Object(r1_bf), TargetRef::Object(bear_b_id)],
                    ..Default::default()
                },
            },
        );
        game = resolve_stack(game);

        // CR 704.5y: Role 1 (newer attachment timestamp despite smaller ObjectId!) MUST SURVIVE,
        // and Role 2 (older attachment timestamp despite larger ObjectId!) MUST be in Alice's graveyard!
        assert_eq!(
            find_card_zone(&game, CardId(1)),
            ObjectZone::Battlefield,
            "CR 704.5y + 613.7e: re-attached Role 1 has newer timestamp and MUST stay on battlefield"
        );
        assert_eq!(
            find_card_zone(&game, CardId(2)),
            ObjectZone::Graveyard(ALICE),
            "CR 704.5y + 613.7e: older-timestamp Role 2 MUST go to Alice's graveyard"
        );
        assert_eq!(
            game.execution().attached_to(find_card(&game, CardId(1))),
            Some(TargetRef::Object(bear_b_id))
        );
    });
}

// ===========================================================================
// 2. CR 603.10a: Library-zone look-back trigger (Wan Shi Tong + Sway of the Stars) vs Scry
// ===========================================================================

#[test]
fn kic_cr603_10a_library_zone_lookback_on_simultaneous_shuffle_and_scry_no_trigger() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let watcher = compile_card(
            &vocab,
            "Library Owl",
            Some("{2}{U}"),
            "Creature — Bird Spirit",
            "Whenever one or more cards are put into a library from anywhere, you gain 3 life.",
            Some("2"),
            Some("2"),
            None,
        );
        let sway = compile_card(
            &vocab,
            "Star Shuffle",
            Some("{U}"),
            "Sorcery",
            "Each player shuffles their hand, graveyard, and all permanents they own into their library.",
            None,
            None,
            None,
        );
        let scry_spell = compile_card(
            &vocab,
            "Opt Scry",
            Some("{U}"),
            "Instant",
            "Scry 1.",
            None,
            None,
            None,
        );
        let bear = vanilla(&vocab, "Grizzly Bears", "{1}{G}", "Bear", "2", "2");

        let mut game = setup_duel(
            Arc::clone(&vocab),
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    watcher,
                ),
                seed(2, ALICE, ObjectDestination::Hand, scry_spell),
                seed(3, ALICE, ObjectDestination::Hand, sway),
                seed(4, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(
                    5,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    bear,
                ),
            ],
            vec![(ALICE, vec![(ManaType::Blue, 5)])],
            Step::PrecombatMain,
        );

        // Part A: Scry 1 (moving top card to bottom of library) MUST NOT trigger Library Owl!
        let scry_id = find_card(&game, CardId(2));
        game = advance(
            &game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: scry_id,
                payment: Some(spend(&[(ManaType::Blue, 1)])),
            },
        );
        game = resolve_stack(game);
        assert_eq!(
            game.execution().life_total(ALICE).cloned(),
            Some(20.into()),
            "CR 401.2 / Wan Shi Tong ruling: Scry moves cards within library and MUST NOT trigger PutIntoLibrary"
        );

        // Part B: Simultaneous shuffle of all permanents (including Library Owl itself owned by
        // active player ALICE, AND Bob's Grizzly Bears!) into their owners' libraries MUST move
        // all cards simultaneously (CR 608.2f), look back in time under CR 603.10a, and trigger
        // ONCE PER LIBRARY (CR 401.1 + CR 603.2c) -> 2 triggers (+6 life -> 26 life), symmetrically
        // even when the active player owns Library Owl!
        let sway_id = find_card(&game, CardId(3));
        game = advance(
            &game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: sway_id,
                payment: Some(spend(&[(ManaType::Blue, 1)])),
            },
        );
        game = resolve_stack(game);
        assert_eq!(
            find_card_zone(&game, CardId(1)),
            ObjectZone::Library(ALICE),
            "Library Owl itself was shuffled into Alice's library"
        );
        assert_eq!(
            game.execution().life_total(ALICE).cloned(),
            Some(26.into()),
            "CR 603.10a + CR 401.1 + CR 608.2f: PutIntoLibrary trigger MUST look back in time symmetrically across BOTH Alice's and Bob's libraries (2 triggers -> 26 life)!"
        );
    });
}

// ===========================================================================
// 3. CR 406.7 + CR 406.2: Exile-to-Exile (Pull from Eternity + Rest in Peace)
//    becomes a new object "that has just been exiled", rotating ObjectId AND
//    triggering The War Doctor ("put into exile from anywhere")!
// ===========================================================================

#[test]
fn kic_cr406_7_exile_to_exile_rest_in_peace_rotates_identity_and_triggers_war_doctor() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let war_doctor = compile_card(
            &vocab,
            "Exile Watcher",
            Some("{2}{R}{W}"),
            "Legendary Creature — Time Lord Doctor",
            "Whenever one or more other cards are put into exile from anywhere, put a time counter on Exile Watcher.",
            Some("3"),
            Some("5"),
            None,
        );
        let rip = compile_card(
            &vocab,
            "Rest in Peace",
            Some("{1}{W}"),
            "Enchantment",
            "If a card or token would be put into a graveyard from anywhere, exile it instead.",
            None,
            None,
            None,
        );
        let pull = compile_card(
            &vocab,
            "Pull from Eternity",
            Some("{W}"),
            "Instant",
            "Put target face-up exiled card into its owner's graveyard.",
            None,
            None,
            None,
        );
        let pull_perm = compile_card(
            &vocab,
            "Eternity Engine",
            Some("{2}"),
            "Artifact",
            "{T}: Put target face-up exiled card into its owner's graveyard.",
            None,
            None,
            None,
        );
        let bear = vanilla(&vocab, "Exiled Bear", "{1}{G}", "Bear", "2", "2");

        let mut game = setup_duel(
            Arc::clone(&vocab),
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    war_doctor,
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    rip,
                ),
                seed(3, ALICE, ObjectDestination::Exile, bear),
                seed(
                    4,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    pull_perm,
                ),
                seed(5, ALICE, ObjectDestination::Hand, pull),
            ],
            vec![(ALICE, vec![(ManaType::White, 2)])],
            Step::PrecombatMain,
        );

        // Part A: Activated ability moves exiled Bear -> graveyard (replaced by Rest in Peace with Exile).
        // Under CR 406.7 + CR 406.2, Bear becomes a new object "that has just been exiled",
        // rotating its ObjectId AND triggering War Doctor once (1 time counter)!
        let before_exile_id = find_card(&game, CardId(3));
        let engine_id = find_card(&game, CardId(4));
        let engine_ab = game
            .execution()
            .evaluated_characteristics()
            .expect("eval")
            .get(engine_id)
            .expect("engine")
            .abilities
            .activated[0];
        game = advance(
            &game,
            ALICE,
            GameCommand::ActivateAbility {
                source: engine_id,
                ability: engine_ab,
                target: TargetRef::Object(before_exile_id),
                payment: None,
            },
        );
        game = resolve_stack(game);

        let mid_exile_id = find_card(&game, CardId(3));
        assert_eq!(find_card_zone(&game, CardId(3)), ObjectZone::Exile);
        assert_ne!(
            before_exile_id, mid_exile_id,
            "CR 406.7: re-exiled card MUST become a new object in exile"
        );
        let doctor_id = find_card(&game, CardId(1));
        assert_eq!(
            counters_of(&game, doctor_id, CounterKind::Time),
            RulesInteger::from(1),
            "CR 406.7 + 406.2: re-exiled Bear becomes a new object that has just been exiled, triggering War Doctor (1 time counter)!"
        );

        // Part B: Casting Pull from Eternity (Instant) re-exiles Bear again (+1 trigger)
        // AND Pull from Eternity itself goes Stack -> Exile via Rest in Peace (+1 trigger) -> 3 total!
        let pull_id = find_card(&game, CardId(5));
        game = advance(
            &game,
            ALICE,
            GameCommand::CastPaid {
                spell: pull_id,
                target: TargetRef::Object(mid_exile_id),
                payment: spend(&[(ManaType::White, 1)]),
            },
        );
        game = resolve_stack(game);
        let after_exile_id = find_card(&game, CardId(3));
        assert_ne!(mid_exile_id, after_exile_id);
        assert_eq!(
            counters_of(&game, doctor_id, CounterKind::Time),
            RulesInteger::from(3),
            "CR 406.7 + 608.2n: Pull from Eternity triggers War Doctor for BOTH re-exiled Bear and exiled Pull from Eternity (+2 -> 3 total)"
        );
    });
}

// ===========================================================================
// 4. CR 702.176a: Normally cast Impending creature receiving a time counter
//    MUST stay a creature & NOT shed counters, while Impending-paid cast DOES!
// ===========================================================================

#[test]
fn kic_cr702_176a_normal_cast_impending_with_time_counter_stays_creature_while_impending_paid_ticks_down()
 {
    with_large_stack(|| {
        let vocab = full_vocab();
        let overlord = compile_card(
            &vocab,
            "Test Overlord",
            Some("{3}{G}{G}"),
            "Enchantment Creature — Avatar Horror",
            "Impending 3—{1}{G}",
            Some("5"),
            Some("5"),
            None,
        );
        let add_time = compile_card(
            &vocab,
            "Clockmaker Touch",
            Some("{U}"),
            "Instant",
            "Put a time counter on target permanent.",
            None,
            None,
            None,
        );

        let mut game = setup_duel(
            Arc::clone(&vocab),
            vec![
                seed(1, ALICE, ObjectDestination::Hand, overlord.clone()),
                seed(2, ALICE, ObjectDestination::Hand, overlord),
                seed(3, ALICE, ObjectDestination::Hand, add_time),
            ],
            vec![(ALICE, vec![(ManaType::Green, 10), (ManaType::Blue, 2)])],
            Step::PrecombatMain,
        );

        // 1. Cast CardId(1) NORMALLY (NOT for Impending) -> enters as 5/5 Enchantment Creature.
        let o1_hand = find_card(&game, CardId(1));
        game = advance(
            &game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: o1_hand,
                payment: Some(spend(&[(ManaType::Green, 5)])),
            },
        );
        game = resolve_stack(game);
        let o1_bf = find_card(&game, CardId(1));

        // Put a time counter on normally-cast CardId(1) via Clockmaker Touch.
        let touch_id = find_card(&game, CardId(3));
        game = advance(
            &game,
            ALICE,
            GameCommand::CastPaid {
                spell: touch_id,
                target: TargetRef::Object(o1_bf),
                payment: spend(&[(ManaType::Blue, 1)]),
            },
        );
        game = resolve_stack(game);
        assert_eq!(
            counters_of(&game, o1_bf, CounterKind::Time),
            RulesInteger::from(1)
        );
        let eval1 = game.execution().evaluated_characteristics().expect("eval");
        assert!(
            eval1.get(o1_bf).expect("o1").has_type(CardType::Creature),
            "CR 702.176a: normally cast Overlord with a time counter MUST STILL be a creature!"
        );

        // 2. Cast CardId(2) FOR ITS IMPENDING COST ({1}{G}) -> enters as noncreature with 3 time counters.
        let o2_hand = find_card(&game, CardId(2));
        game = advance(
            &game,
            ALICE,
            GameCommand::CastWithResources {
                spell: o2_hand,
                target: None,
                payment: CastingPayment {
                    mana: Some(spend(&[(ManaType::Green, 2)])),
                    use_alternative: true,
                    ..Default::default()
                },
            },
        );
        game = resolve_stack(game);
        let o2_bf = find_card(&game, CardId(2));
        assert_eq!(
            counters_of(&game, o2_bf, CounterKind::Time),
            RulesInteger::from(3)
        );
        let eval2 = game.execution().evaluated_characteristics().expect("eval");
        assert!(
            !eval2.get(o2_bf).expect("o2").has_type(CardType::Creature),
            "CR 702.176a: Impending-paid Overlord with 3 time counters MUST NOT be a creature!"
        );

        // 3. Advance through Alice's End Step -> Impending-paid CardId(2) sheds 1 counter (3 -> 2),
        //    while normally-cast CardId(1) MUST KEEP its 1 time counter!
        for _ in 0..40 {
            if game.execution().window().active_player() == BOB {
                break;
            }
            if let Some(dec) = game.pending_decision() {
                if matches!(dec.frame(), RuleFrame::Combat(CombatDecision::Attackers(_))) {
                    let did = dec.id();
                    let chooser = dec.chooser();
                    game = advance(
                        &game,
                        chooser,
                        GameCommand::Reply {
                            decision: did,
                            choice: DecisionReply::DeclareAttackers(vec![]),
                        },
                    );
                } else {
                    game = resolve_stack(game);
                }
            } else {
                game = pass_priority(&game);
            }
        }
        assert_eq!(
            counters_of(&game, o2_bf, CounterKind::Time),
            RulesInteger::from(2),
            "CR 702.176a: Impending-paid Overlord MUST shed 1 time counter at controller's end step"
        );
        assert_eq!(
            counters_of(&game, o1_bf, CounterKind::Time),
            RulesInteger::from(1),
            "CR 702.176a: normally cast Overlord MUST NOT trigger Impending end-step counter removal!"
        );
    });
}

// ===========================================================================
// 5. CR 115.9a vs CR 115.9b: Single Target (Bolt Bend) vs Only Single Object
//    (Precursor Golem, Radiate) with Seeds of Strength
// ===========================================================================

#[test]
fn kic_cr115_9_single_target_vs_only_target_seeds_precursor_golem_bolt_bend_radiate() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let precursor = compile_card(
            &vocab,
            "Golem Watcher",
            Some("{5}"),
            "Artifact Creature — Golem",
            "Whenever a player casts an instant or sorcery spell that targets only a single Golem, you gain 5 life.",
            Some("3"),
            Some("3"),
            None,
        );
        let golem_2 = vanilla(&vocab, "Second Golem", "{2}", "Golem", "3", "3");
        let seeds = compile_card(
            &vocab,
            "Seeds of Strength",
            Some("{G}{W}"),
            "Instant",
            "Target creature gets +1/+1 until end of turn. Target creature gets +1/+1 until end of turn. Target creature gets +1/+1 until end of turn.",
            None,
            None,
            None,
        );
        let bolt_bend = compile_card(
            &vocab,
            "Bolt Bend",
            Some("{3}{R}"),
            "Instant",
            "Change the target of target spell or ability with a single target.",
            None,
            None,
            None,
        );
        let radiate = compile_card(
            &vocab,
            "Radiant Check",
            Some("{R}"),
            "Instant",
            "Counter target instant or sorcery spell that targets only a single permanent or player.",
            None,
            None,
            None,
        );

        let mut game = setup_duel(
            Arc::clone(&vocab),
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    precursor,
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    golem_2,
                ),
                seed(3, ALICE, ObjectDestination::Hand, seeds.clone()),
                seed(4, ALICE, ObjectDestination::Hand, seeds),
                seed(5, BOB, ObjectDestination::Hand, bolt_bend),
                seed(6, BOB, ObjectDestination::Hand, radiate),
            ],
            vec![
                (ALICE, vec![(ManaType::Green, 4), (ManaType::White, 4)]),
                (BOB, vec![(ManaType::Red, 8)]),
            ],
            Step::PrecombatMain,
        );

        let g1 = find_card(&game, CardId(1));
        let g2 = find_card(&game, CardId(2));

        // Case A: Cast Seeds targeting TWO DIFFERENT Golems (g1, g1, g2) ->
        // CR 115.9b: Precursor Golem ("targets only a single Golem") MUST NOT trigger!
        let seeds_1 = find_card(&game, CardId(3));
        game = advance(
            &game,
            ALICE,
            GameCommand::CastWithResources {
                spell: seeds_1,
                target: None,
                payment: CastingPayment {
                    mana: Some(spend(&[(ManaType::Green, 1), (ManaType::White, 1)])),
                    slot_targets: vec![
                        vec![TargetRef::Object(g1)],
                        vec![TargetRef::Object(g1)],
                        vec![TargetRef::Object(g2)],
                    ],
                    ..Default::default()
                },
            },
        );
        game = resolve_stack(game);
        assert_eq!(
            game.execution().life_total(ALICE).cloned(),
            Some(20.into()),
            "CR 115.9b: spell targeting TWO DIFFERENT Golems MUST NOT match TargetingOnlyObject (Precursor Golem)!"
        );

        // Case B: Cast Seeds targeting the SAME Golem g1 THREE TIMES (g1, g1, g1):
        // - Precursor Golem ("targets only a single Golem") MUST trigger (+5 life)!
        // - Bolt Bend ("with a single target", CR 115.9a) MUST REJECT Seeds (3 target instances)!
        // - Radiant Check ("targets only a single permanent or player", CR 115.9b) MUST ACCEPT Seeds!
        let seeds_2 = find_card(&game, CardId(4));
        game = advance(
            &game,
            ALICE,
            GameCommand::CastWithResources {
                spell: seeds_2,
                target: None,
                payment: CastingPayment {
                    mana: Some(spend(&[(ManaType::Green, 1), (ManaType::White, 1)])),
                    slot_targets: vec![
                        vec![TargetRef::Object(g1)],
                        vec![TargetRef::Object(g1)],
                        vec![TargetRef::Object(g1)],
                    ],
                    ..Default::default()
                },
            },
        );
        assert_eq!(
            game.execution().window().entries().len(),
            2,
            "CR 115.9b: Seeds targeting the same Golem 3x MUST trigger Precursor Golem!"
        );
        let seeds_entry_id = game.execution().window().entries()[0].id();

        // Alice passes priority to Bob.
        game = pass_priority(&game);

        // Bob tries Bolt Bend ("with a single target") on Seeds_2 -> MUST FAIL (3 target instances, CR 115.9a)!
        let bend_id = find_card(&game, CardId(5));
        let bend_res = try_advance(
            &game,
            BOB,
            GameCommand::CastPaid {
                spell: bend_id,
                target: TargetRef::Stack(seeds_entry_id),
                payment: spend(&[(ManaType::Red, 4)]),
            },
        );
        assert!(
            bend_res.is_err(),
            "CR 115.9a: Bolt Bend ('with a single target') MUST reject Seeds targeting one creature 3 times!"
        );

        // Bob casts Radiant Check ("targets only a single permanent or player") on Seeds_2 -> MUST SUCCEED (CR 115.9b)!
        let rad_id = find_card(&game, CardId(6));
        game = advance(
            &game,
            BOB,
            GameCommand::CastPaid {
                spell: rad_id,
                target: TargetRef::Stack(seeds_entry_id),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        game = resolve_stack(game);
        assert_eq!(
            game.execution().life_total(ALICE).cloned(),
            Some(25.into()),
            "Precursor Golem trigger resolved for +5 life"
        );
    });
}

// ===========================================================================
// 6. CR 119.7 + CR 608.2d: Reverse the Sands & ExchangeWithStat Prohibitions
// ===========================================================================

#[test]
fn kic_cr119_7_reverse_the_sands_and_exchange_with_stat_prohibitions() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let reverse = compile_card(
            &vocab,
            "Reverse the Sands",
            Some("{6}{W}{W}"),
            "Sorcery",
            "Redistribute any number of players' life totals.",
            None,
            None,
            None,
        );
        let erebos = compile_card(
            &vocab,
            "No Gain Enchantment",
            Some("{3}{B}"),
            "Enchantment",
            "Your opponents can't gain life.",
            None,
            None,
            None,
        );
        let emperion = compile_card(
            &vocab,
            "Platinum Emperion",
            Some("{8}"),
            "Artifact Creature — Golem",
            "Your life total can't change.",
            Some("8"),
            Some("8"),
            None,
        );
        let tree = compile_card(
            &vocab,
            "Tree of Perdition",
            Some("{3}{B}"),
            "Creature — Plant",
            "Defender\n{T}: Exchange target opponent's life total with this creature's toughness.",
            Some("0"),
            Some("13"),
            None,
        );

        // Part A: Reverse the Sands with Alice at 10 (under Bob's "opponents can't gain life")
        // and Bob at 40: assigning [BOB, ALICE] (Alice<-40, Bob<-10) MUST be rejected!
        let mut game = setup_game_with_life(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            BTreeMap::from([(ALICE, 10.into()), (BOB, 40.into())]),
            vec![
                seed(1, ALICE, ObjectDestination::Hand, reverse),
                seed(
                    2,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    erebos,
                ),
            ],
            vec![(ALICE, vec![(ManaType::White, 8)])],
            Step::PrecombatMain,
        );
        let rev_id = find_card(&game, CardId(1));
        game = advance(
            &game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: rev_id,
                payment: Some(spend(&[(ManaType::White, 8)])),
            },
        );
        for _ in 0..4 {
            if game.pending_decision().is_some() {
                break;
            }
            game = pass_priority(&game);
        }
        let dec = game
            .pending_decision()
            .expect("Reverse the Sands permutation prompt");
        let did = dec.id();
        // Illegal swap: Alice gets Bob's 40 (forbidden gain!) and Bob gets Alice's 10.
        let illegal_swap = try_advance(
            &game,
            ALICE,
            GameCommand::Reply {
                decision: did,
                choice: DecisionReply::PromptChoice(PromptChoiceReply::Players(vec![BOB, ALICE])),
            },
        );
        assert!(
            illegal_swap.is_err(),
            "CR 119.7 + 608.2d: Reverse the Sands MUST reject assigning a higher life total to a can't-gain-life player!"
        );
        // Identity permutation [ALICE, BOB] is legal and leaves totals unchanged (10, 40).
        game = advance(
            &game,
            ALICE,
            GameCommand::Reply {
                decision: did,
                choice: DecisionReply::PromptChoice(PromptChoiceReply::Players(vec![ALICE, BOB])),
            },
        );
        assert_eq!(game.execution().life_total(ALICE).cloned(), Some(10.into()));
        assert_eq!(game.execution().life_total(BOB).cloned(), Some(40.into()));

        // Part B: Tree of Perdition (0/13) vs Bob at 20 controlling Platinum Emperion ("Your life total can't change"):
        // CR 119.7 / 701.10a: Exchange MUST fail atomically (Bob stays at 20 AND Tree stays 0/13!).
        let mut game2 = setup_game_with_life(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            BTreeMap::from([(ALICE, 20.into()), (BOB, 20.into())]),
            vec![
                seed(
                    10,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    tree,
                ),
                seed(
                    11,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    emperion,
                ),
            ],
            vec![],
            Step::PrecombatMain,
        );
        let tree_id = find_card(&game2, CardId(10));
        let ability = game2
            .execution()
            .evaluated_characteristics()
            .expect("eval")
            .get(tree_id)
            .expect("tree")
            .abilities
            .activated[0];
        game2 = advance(
            &game2,
            ALICE,
            GameCommand::ActivateAbility {
                source: tree_id,
                ability,
                target: TargetRef::Player(BOB),
                payment: None,
            },
        );
        game2 = resolve_stack(game2);
        assert_eq!(game2.execution().life_total(BOB).cloned(), Some(20.into()));
        let tree_tgh = game2
            .execution()
            .evaluated_characteristics()
            .expect("eval")
            .get(tree_id)
            .expect("tree")
            .power_toughness
            .as_ref()
            .map(|pt| pt.derived.toughness.clone());
        assert_eq!(
            tree_tgh,
            Some(RulesInteger::from(13)),
            "CR 119.7 + 701.10a: blocked life/toughness exchange MUST NOT alter Tree's toughness!"
        );
    });
}

// ===========================================================================
// 7. CR 616.1b + CR 111.2: Crafty Cutpurse steals control, applies stealer's
//    bonus-token replacement (Peregrin Took), and preserves Alice as owner!
// ===========================================================================

#[test]
fn kic_cr616_1b_crafty_cutpurse_uses_stealer_bonus_tokens_and_preserves_owner() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let cutpurse = compile_card(
            &vocab,
            "Crafty Cutpurse",
            Some("{3}{U}"),
            "Creature — Human Pirate",
            "Flash\nWhen Crafty Cutpurse enters, each token that would be created under an opponent's control this turn is created under your control instead.",
            Some("2"),
            Some("2"),
            None,
        );
        let peregrin = compile_card(
            &vocab,
            "Peregrin Took",
            Some("{2}{G}"),
            "Legendary Creature — Halfling Citizen",
            "If one or more tokens would be created under your control, those tokens plus an additional Food token are created instead.",
            Some("2"),
            Some("3"),
            None,
        );
        let raise = compile_card(
            &vocab,
            "Raise the Alarm",
            Some("{1}{W}"),
            "Instant",
            "Create two 1/1 white Soldier creature tokens.",
            None,
            None,
            None,
        );

        let mut game = setup_duel(
            Arc::clone(&vocab),
            vec![
                seed(1, BOB, ObjectDestination::Hand, cutpurse),
                seed(
                    2,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    peregrin,
                ),
                seed(3, ALICE, ObjectDestination::Hand, raise),
            ],
            vec![
                (ALICE, vec![(ManaType::White, 2)]),
                (BOB, vec![(ManaType::Blue, 4)]),
            ],
            Step::PrecombatMain,
        );

        // Alice passes priority so Bob flashes in Crafty Cutpurse and resolves its ETB.
        game = pass_priority(&game);
        let cp_id = find_card(&game, CardId(1));
        game = advance(
            &game,
            BOB,
            GameCommand::CastUntargeted {
                spell: cp_id,
                payment: Some(spend(&[(ManaType::Blue, 4)])),
            },
        );
        game = resolve_stack(game);

        // Now Alice casts Raise the Alarm -> Crafty Cutpurse redirects control to Bob,
        // and Bob's Peregrin Took MUST add +1 Food token under Bob's control!
        let raise_id = find_card(&game, CardId(3));
        game = advance(
            &game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: raise_id,
                payment: Some(spend(&[(ManaType::White, 2)])),
            },
        );
        game = resolve_stack(game);

        let eval = game.execution().evaluated_characteristics().expect("eval");
        let tokens: Vec<_> = game
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|o| o.is_token() && o.zone() == ObjectZone::Battlefield)
            .collect();
        assert_eq!(
            tokens.len(),
            3,
            "CR 616.1b: Crafty Cutpurse redirects Raise the Alarm's 2 Soldiers to Bob, enabling Bob's Peregrin Took to add +1 Food (3 total tokens)"
        );
        for tok in &tokens {
            let ctrl = eval.get(tok.id()).and_then(|v| v.controller);
            assert_eq!(
                ctrl,
                Some(BOB),
                "All 3 tokens must enter under Bob's control"
            );
            assert_eq!(
                tok.owner(),
                ALICE,
                "CR 111.2: Alice created the tokens, so Alice remains their owner!"
            );
        }
    });
}

// ===========================================================================
// 8. CR 601.2h vs 601.2i: Sacrificing Oppression to cost suppresses cast trigger
// ===========================================================================

#[test]
fn kic_cr601_2h_sacrificing_cast_trigger_source_during_payment_suppresses_trigger() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let oppression = compile_card(
            &vocab,
            "Oppression",
            Some("{1}{B}{B}"),
            "Enchantment",
            "Whenever a player casts a spell, that player discards a card.",
            None,
            None,
            None,
        );
        let spell = compile_card(
            &vocab,
            "Bargain Gain",
            Some("{1}{B}"),
            "Sorcery",
            "Bargain\nYou gain 2 life.",
            None,
            None,
            None,
        );
        let filler = vanilla(&vocab, "Hand Card", "{G}", "Bear", "2", "2");

        let mut game = setup_duel(
            Arc::clone(&vocab),
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    oppression,
                ),
                seed(2, ALICE, ObjectDestination::Hand, spell),
                seed(3, ALICE, ObjectDestination::Hand, filler),
            ],
            vec![(ALICE, vec![(ManaType::Black, 2)])],
            Step::PrecombatMain,
        );

        let opp_id = find_card(&game, CardId(1));
        let spell_id = find_card(&game, CardId(2));
        game = advance(
            &game,
            ALICE,
            GameCommand::CastWithResources {
                spell: spell_id,
                target: None,
                payment: CastingPayment {
                    mana: Some(spend(&[(ManaType::Black, 2)])),
                    objects: vec![CastResource::Bargain(opp_id)],
                    ..Default::default()
                },
            },
        );
        game = resolve_stack(game);

        assert_eq!(
            find_card_zone(&game, CardId(1)),
            ObjectZone::Graveyard(ALICE)
        );
        assert_eq!(
            find_card_zone(&game, CardId(3)),
            ObjectZone::Hand(ALICE),
            "CR 601.2h->601.2i: Oppression left battlefield during cost payment before cast completed, so Alice MUST NOT discard!"
        );
        assert_eq!(game.execution().life_total(ALICE).cloned(), Some(22.into()));
    });
}

// ===========================================================================
// 9. CR 702.15b + CR 510.2: Rain of Gore ignores combat lifelink, inverts spell lifelink
// ===========================================================================

#[test]
fn kic_cr702_15b_rain_of_gore_ignores_combat_lifelink_and_inverts_spell_lifelink() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let rain = compile_card(
            &vocab,
            "Rain of Gore",
            Some("{B}{R}"),
            "Enchantment",
            "If a spell or ability would cause its controller to gain life, that player loses that much life instead.",
            None,
            None,
            None,
        );
        let angel = compile_card(
            &vocab,
            "Lifelink Angel",
            Some("{3}{W}"),
            "Creature — Angel",
            "Flying, lifelink",
            Some("4"),
            Some("4"),
            None,
        );
        let bite = compile_card(
            &vocab,
            "Soul Punch",
            Some("{1}{R}"),
            "Sorcery",
            "Target creature you control deals damage equal to its power to target opponent.",
            None,
            None,
            None,
        );

        let mut game = setup_duel(
            Arc::clone(&vocab),
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    rain,
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    angel,
                ),
                seed(3, ALICE, ObjectDestination::Hand, bite),
            ],
            vec![(ALICE, vec![(ManaType::Red, 2)])],
            Step::PrecombatMain,
        );

        // Part A: Spell-caused lifelink (Soul Punch) -> Rain of Gore INVERTS Alice's +4 life gain into -4 life loss!
        let angel_id = find_card(&game, CardId(2));
        let bite_id = find_card(&game, CardId(3));
        game = advance(
            &game,
            ALICE,
            GameCommand::CastWithResources {
                spell: bite_id,
                target: None,
                payment: CastingPayment {
                    mana: Some(spend(&[(ManaType::Red, 2)])),
                    slot_targets: vec![
                        vec![TargetRef::Object(angel_id)],
                        vec![TargetRef::Player(BOB)],
                    ],
                    ..Default::default()
                },
            },
        );
        game = resolve_stack(game);
        assert_eq!(game.execution().life_total(BOB).cloned(), Some(16.into()));
        assert_eq!(
            game.execution().life_total(ALICE).cloned(),
            Some(16.into()),
            "CR 702.15b: spell-caused lifelink MUST be inverted by Rain of Gore (20 -> 16)!"
        );

        // Part B: Combat-damage lifelink (turn-based action, CR 510.2) -> Rain of Gore MUST NOT invert it (16 -> 20)!
        for _ in 0..10 {
            if let Some(dec) = game.pending_decision()
                && matches!(dec.frame(), RuleFrame::Combat(CombatDecision::Attackers(_)))
            {
                break;
            }
            game = pass_priority(&game);
        }
        let atk_did = game.pending_decision().expect("attackers").id();
        game = advance(
            &game,
            ALICE,
            GameCommand::Reply {
                decision: atk_did,
                choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                    attacker: angel_id,
                    defender: BOB,
                    defending_planeswalker: None,
                }]),
            },
        );
        for _ in 0..20 {
            if game
                .turn()
                .is_some_and(|t| t.position().step == Step::PostcombatMain)
            {
                break;
            }
            game = pass_priority(&game);
        }
        assert_eq!(game.execution().life_total(BOB).cloned(), Some(12.into()));
        assert_eq!(
            game.execution().life_total(ALICE).cloned(),
            Some(20.into()),
            "CR 510.2 + 702.15b: combat lifelink is a turn-based action, NOT a spell/ability, so Alice GAINS 4 (16 -> 20)!"
        );
    });
}

// ===========================================================================
// 10. CR 702.2c + CR 702.19b: Double Strike + Deathtouch + Trample vs Indestructible
//     MUST assign 1 deathtouch damage AGAIN in regular combat damage step (4 + 4 = 8, not 9)!
// ===========================================================================

#[test]
fn kic_cr702_2c_double_strike_deathtouch_trample_vs_indestructible_requires_1_in_both_steps() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let abom = compile_card(
            &vocab,
            "Apex Trampler",
            Some("{4}{B}{G}"),
            "Creature — Beast",
            "Deathtouch, double strike, trample",
            Some("5"),
            Some("5"),
            None,
        );
        let colossus = compile_card(
            &vocab,
            "Darksteel Wall",
            Some("{11}"),
            "Artifact Creature — Golem",
            "Indestructible",
            Some("11"),
            Some("11"),
            None,
        );

        let mut game = setup_duel(
            Arc::clone(&vocab),
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    abom,
                ),
                seed(
                    2,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    colossus,
                ),
            ],
            vec![],
            Step::PrecombatMain,
        );

        let abom_id = find_card(&game, CardId(1));
        let col_id = find_card(&game, CardId(2));

        // Advance to Declare Attackers
        for _ in 0..10 {
            if let Some(dec) = game.pending_decision()
                && matches!(dec.frame(), RuleFrame::Combat(CombatDecision::Attackers(_)))
            {
                break;
            }
            game = pass_priority(&game);
        }
        let atk_did = game.pending_decision().expect("attackers").id();
        game = advance(
            &game,
            ALICE,
            GameCommand::Reply {
                decision: atk_did,
                choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                    attacker: abom_id,
                    defender: BOB,
                    defending_planeswalker: None,
                }]),
            },
        );

        // Advance to Declare Blockers -> Bob blocks with 11/11 Indestructible
        for _ in 0..10 {
            if let Some(dec) = game.pending_decision()
                && matches!(dec.frame(), RuleFrame::Combat(CombatDecision::Blockers(_)))
            {
                break;
            }
            game = pass_priority(&game);
        }
        let blk_did = game.pending_decision().expect("blockers").id();
        game = advance(
            &game,
            BOB,
            GameCommand::Reply {
                decision: blk_did,
                choice: DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                    blocker: col_id,
                    attacker: abom_id,
                }]),
            },
        );

        // Step 1 (First Strike Damage): assign 1 to Colossus + 4 to Bob.
        for _ in 0..10 {
            if let Some(dec) = game.pending_decision()
                && matches!(
                    dec.frame(),
                    RuleFrame::Combat(CombatDecision::DamageAssignments(_))
                )
            {
                break;
            }
            game = pass_priority(&game);
        }
        let dmg1_did = game.pending_decision().expect("first strike damage").id();
        game = advance(
            &game,
            ALICE,
            GameCommand::Reply {
                decision: dmg1_did,
                choice: DecisionReply::AssignCombatDamage(vec![
                    CombatDamageAssignment {
                        source: abom_id,
                        target: DamageRecipient::Creature(col_id),
                        amount: 1.into(),
                    },
                    CombatDamageAssignment {
                        source: abom_id,
                        target: DamageRecipient::Player(BOB),
                        amount: 4.into(),
                    },
                ]),
            },
        );
        assert_eq!(game.execution().life_total(BOB).cloned(), Some(16.into()));

        // Step 2 (Regular Combat Damage): Colossus has 1 marked (< 11 toughness) and survived via Indestructible.
        // CR 702.2c / 702.19b: Attempting to assign 0 to Colossus and 5 to Bob MUST BE REJECTED!
        for _ in 0..10 {
            if let Some(dec) = game.pending_decision()
                && matches!(
                    dec.frame(),
                    RuleFrame::Combat(CombatDecision::DamageAssignments(_))
                )
            {
                break;
            }
            game = pass_priority(&game);
        }
        let dmg2_did = game.pending_decision().expect("regular damage").id();
        let illegal_zero = try_advance(
            &game,
            ALICE,
            GameCommand::Reply {
                decision: dmg2_did,
                choice: DecisionReply::AssignCombatDamage(vec![CombatDamageAssignment {
                    source: abom_id,
                    target: DamageRecipient::Player(BOB),
                    amount: 5.into(),
                }]),
            },
        );
        assert!(
            illegal_zero.is_err(),
            "CR 702.2c + 702.19b: 1 marked deathtouch damage from first-strike step is NOT lethal in regular step; assigning 0 to 11/11 Indestructible blocker MUST fail!"
        );

        // Assigning 1 again to Colossus + 4 to Bob succeeds (Bob goes 16 -> 12, total 8 damage).
        game = advance(
            &game,
            ALICE,
            GameCommand::Reply {
                decision: dmg2_did,
                choice: DecisionReply::AssignCombatDamage(vec![
                    CombatDamageAssignment {
                        source: abom_id,
                        target: DamageRecipient::Creature(col_id),
                        amount: 1.into(),
                    },
                    CombatDamageAssignment {
                        source: abom_id,
                        target: DamageRecipient::Player(BOB),
                        amount: 4.into(),
                    },
                ]),
            },
        );
        assert_eq!(
            game.execution().life_total(BOB).cloned(),
            Some(12.into()),
            "Bob must take 4 + 4 = 8 total combat damage (20 -> 12)"
        );
    });
}

// ===========================================================================
// 11. CR 110.2a + CR 707.10: Semester's End returns stolen creature to OWNER,
//     while copying a delayed return without "owner's control" (Yorion) returns to COPIER!
// ===========================================================================

#[test]
fn kic_cr110_2a_delayed_flicker_owner_controls_vs_copied_delayed_return_to_copier() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let semesters_end = compile_card(
            &vocab,
            "Semester's End",
            Some("{3}{W}"),
            "Instant",
            "Exile any number of target creatures and/or planeswalkers you control. At the beginning of the next end step, return each of them to the battlefield under its owner's control. Each of them enters with an additional +1/+1 counter on it if it's a creature and an additional loyalty counter on it if it's a planeswalker.",
            None,
            None,
            None,
        );
        let yorion = compile_card(
            &vocab,
            "Sky Blink Bird",
            Some("{3}{W}{U}"),
            "Legendary Creature — Bird Serpent",
            "Flying\nWhen Sky Blink Bird enters, exile any number of other nonland permanents you own and control. Return those cards to the battlefield at the beginning of the next end step.",
            Some("4"),
            Some("5"),
            None,
        );
        let copy_trigger = compile_card(
            &vocab,
            "Mirror Trigger",
            Some("{1}{R}"),
            "Instant",
            "Copy target triggered ability. You may choose new targets for the copy.",
            None,
            None,
            None,
        );
        let bear = vanilla(&vocab, "Stolen Bear", "{1}{G}", "Bear", "2", "2");

        // Part A: Alice controls Bob's Bear and casts Semester's End -> must return under BOB's (owner's) control!
        let mut game_a = setup_duel(
            Arc::clone(&vocab),
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
                seed(2, ALICE, ObjectDestination::Hand, semesters_end),
            ],
            vec![(ALICE, vec![(ManaType::White, 4)])],
            Step::PrecombatMain,
        );
        let stolen_bear = find_card(&game_a, CardId(1));
        let sem_id = find_card(&game_a, CardId(2));
        game_a = advance(
            &game_a,
            ALICE,
            GameCommand::CastWithResources {
                spell: sem_id,
                target: None,
                payment: CastingPayment {
                    mana: Some(spend(&[(ManaType::White, 4)])),
                    permanent_targets: vec![TargetRef::Object(stolen_bear)],
                    ..Default::default()
                },
            },
        );
        game_a = resolve_stack(game_a);
        assert_eq!(find_card_zone(&game_a, CardId(1)), ObjectZone::Exile);

        // Advance to Alice's end step and let Semester's End's delayed return resolve.
        for _ in 0..40 {
            if find_card_zone(&game_a, CardId(1)) == ObjectZone::Battlefield {
                break;
            }
            if let Some(dec) = game_a.pending_decision() {
                if matches!(dec.frame(), RuleFrame::Combat(CombatDecision::Attackers(_))) {
                    let did = dec.id();
                    let chooser = dec.chooser();
                    game_a = advance(
                        &game_a,
                        chooser,
                        GameCommand::Reply {
                            decision: did,
                            choice: DecisionReply::DeclareAttackers(vec![]),
                        },
                    );
                } else {
                    game_a = resolve_stack(game_a);
                }
            } else {
                game_a = pass_priority(&game_a);
            }
        }
        let returned_bear = find_card(&game_a, CardId(1));
        let eval_a = game_a
            .execution()
            .evaluated_characteristics()
            .expect("eval");
        assert_eq!(
            eval_a.get(returned_bear).and_then(|o| o.controller),
            Some(BOB),
            "P0-1 / CR 110.2a: Semester's End ('under its owner's control') MUST return Bob's Bear under Bob's control!"
        );

        // Part B: Alice casts Sky Blink Bird (Yorion wording — NO "under its owner's control"),
        // exiling Alice's Bear; at end step Bob taps two Mountains and copies the delayed return
        // trigger -> Bear returns under BOB's (copier's) control per CR 110.2a + CR 707.10!
        let mountain = compile_card(
            &vocab,
            "Mountain",
            None,
            "Basic Land — Mountain",
            "",
            None,
            None,
            None,
        );
        let mut game_b = setup_duel(
            Arc::clone(&vocab),
            vec![
                seed(
                    10,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear,
                ),
                seed(11, ALICE, ObjectDestination::Hand, yorion),
                seed(12, BOB, ObjectDestination::Hand, copy_trigger),
                seed(
                    13,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    mountain.clone(),
                ),
                seed(
                    14,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    mountain,
                ),
            ],
            vec![(ALICE, vec![(ManaType::White, 4), (ManaType::Blue, 1)])],
            Step::PrecombatMain,
        );
        let yorion_hand = find_card(&game_b, CardId(11));
        let alice_bear = find_card(&game_b, CardId(10));
        game_b = advance(
            &game_b,
            ALICE,
            GameCommand::CastUntargeted {
                spell: yorion_hand,
                payment: Some(spend(&[(ManaType::White, 4), (ManaType::Blue, 1)])),
            },
        );
        // Resolve Yorion and select Alice's Bear on its ETB prompt.
        for _ in 0..20 {
            if find_card_zone(&game_b, CardId(10)) == ObjectZone::Exile {
                break;
            }
            if let Some(dec) = game_b.pending_decision() {
                let did = dec.id();
                let chooser = dec.chooser();
                match dec.frame() {
                    RuleFrame::PromptChoice(_) => {
                        game_b = advance(
                            &game_b,
                            chooser,
                            GameCommand::Reply {
                                decision: did,
                                choice: DecisionReply::PromptChoice(PromptChoiceReply::Objects(
                                    vec![alice_bear],
                                )),
                            },
                        );
                    }
                    _ => game_b = resolve_stack(game_b),
                }
            } else {
                game_b = pass_priority(&game_b);
            }
        }
        assert_eq!(find_card_zone(&game_b, CardId(10)), ObjectZone::Exile);

        // Advance to Alice's End step until Yorion's delayed return trigger is on the stack!
        for _ in 0..30 {
            if game_b
                .turn()
                .is_some_and(|t| t.position().step == Step::End)
                && !game_b.execution().window().entries().is_empty()
            {
                break;
            }
            if let Some(dec) = game_b.pending_decision() {
                if matches!(dec.frame(), RuleFrame::Combat(CombatDecision::Attackers(_))) {
                    let did = dec.id();
                    let chooser = dec.chooser();
                    game_b = advance(
                        &game_b,
                        chooser,
                        GameCommand::Reply {
                            decision: did,
                            choice: DecisionReply::DeclareAttackers(vec![]),
                        },
                    );
                } else {
                    game_b = resolve_stack(game_b);
                }
            } else {
                game_b = pass_priority(&game_b);
            }
        }
        let delayed_trigger_id = game_b.execution().window().entries()[0].id();
        // Alice passes priority -> Bob taps 2 Mountains and copies the delayed return trigger!
        game_b = pass_priority(&game_b);
        for cid in [CardId(13), CardId(14)] {
            let m_id = find_card(&game_b, cid);
            game_b = advance(
                &game_b,
                BOB,
                GameCommand::ActivateMana {
                    source: m_id,
                    ability: spellwake_engine::mana::ManaAbilityRef::BasicLand(
                        spellwake_engine::land::BasicLandType::Mountain,
                    ),
                },
            );
        }
        let copy_id = find_card(&game_b, CardId(12));
        game_b = advance(
            &game_b,
            BOB,
            GameCommand::CastPaid {
                spell: copy_id,
                target: TargetRef::Stack(delayed_trigger_id),
                payment: spend(&[(ManaType::Red, 2)]),
            },
        );
        game_b = resolve_stack(game_b);

        let stolen_back = find_card(&game_b, CardId(10));
        let eval_b = game_b
            .execution()
            .evaluated_characteristics()
            .expect("eval");
        assert_eq!(
            eval_b.get(stolen_back).and_then(|o| o.controller),
            Some(BOB),
            "CR 110.2a + 707.10: Copying a delayed return trigger without 'under its owner's control' MUST return the exiled card under the COPIER's (Bob's) control!"
        );
    });
}

// ===========================================================================
// 12. CR 119.5 + CR 701.12a: LifeOp::ExchangeWithStat applies life-gain replacements
// ===========================================================================

#[test]
fn kic_cr119_5_exchange_with_stat_applies_life_gain_replacement_effects() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let tree = compile_card(
            &vocab,
            "Tree of Redemption",
            Some("{3}{G}"),
            "Creature — Plant",
            "Defender\n{T}: Exchange your life total with this creature's toughness.",
            Some("0"),
            Some("13"),
            None,
        );
        let boon = compile_card(
            &vocab,
            "Boon Reflection",
            Some("{4}{W}"),
            "Enchantment",
            "If you would gain life, you gain twice that much life instead.",
            None,
            None,
            None,
        );

        let mut game = setup_game_with_life(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            BTreeMap::from([(ALICE, 5.into()), (BOB, 20.into())]),
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    tree,
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    boon,
                ),
            ],
            vec![],
            Step::PrecombatMain,
        );
        let tree_id = find_card(&game, CardId(1));
        let ab = game
            .execution()
            .evaluated_characteristics()
            .expect("eval")
            .get(tree_id)
            .expect("tree")
            .abilities
            .activated[0];
        game = advance(
            &game,
            ALICE,
            GameCommand::ActivateUntargetedAbility {
                source: tree_id,
                ability: ab,
                payment: None,
            },
        );
        game = resolve_stack(game);

        // Alice goes from 5 -> 13 (+8 life), doubled by Boon Reflection to +16 -> 5 + 16 = 21 life!
        // Tree's toughness becomes Alice's pre-exchange life total (5).
        assert_eq!(
            game.execution().life_total(ALICE).cloned(),
            Some(21.into()),
            "P1-2 / CR 119.5: Tree of Redemption life gain (+8) MUST be doubled by Boon Reflection (5 + 16 = 21)!"
        );
        let tree_tgh = game
            .execution()
            .evaluated_characteristics()
            .expect("eval")
            .get(tree_id)
            .expect("tree")
            .power_toughness
            .as_ref()
            .map(|pt| pt.derived.toughness.clone());
        assert_eq!(tree_tgh, Some(RulesInteger::from(5)));
    });
}

#[test]
fn catalog_triage_five_regression_cards_compile_cleanly() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let _ = compile_card(
            &vocab,
            "Forger's Foundry",
            Some("{2}{U}"),
            "Artifact",
            "{T}: Add {U}. When you spend this mana to cast an instant or sorcery spell with mana value 3 or less, you may exile that spell instead of putting it into its owner's graveyard as it resolves.\n{3}{U}{U}, {T}: You may cast any number of spells from among cards exiled with this artifact without paying their mana costs. Activate only as a sorcery.",
            None,
            None,
            None,
        );
        let _ = compile_card(
            &vocab,
            "Call the Spirit Dragons",
            Some("{W}{U}{B}{R}{G}"),
            "Enchantment",
            "Dragons you control have indestructible.\nAt the beginning of your upkeep, for each color, put a +1/+1 counter on a Dragon you control of that color. If you put +1/+1 counters on five Dragons this way, you win the game.",
            None,
            None,
            None,
        );
        let _ = compile_card(
            &vocab,
            "Promise of Loyalty",
            Some("{4}{W}"),
            "Sorcery",
            "Each player puts a vow counter on a creature they control and sacrifices the rest. Each of those creatures can't attack you or planeswalkers you control for as long as it has a vow counter on it.",
            None,
            None,
            None,
        );
        let _ = compile_card(
            &vocab,
            "Knife and Death",
            Some("{2}{B}{B}"),
            "Sorcery",
            "Just a second (As long as this spell is on the stack, players can't move permanents.)\nOne at a time, throw ten cards you own from outside the game onto the playing area from a distance of at least three feet (about one meter). For each of those cards, Knife and Death deals 1 damage to each creature or planeswalker you don't control that card is touching. You gain life equal to the damage dealt this way.",
            None,
            None,
            None,
        );
        let _ = compile_card(
            &vocab,
            "Chaotic Transformation",
            Some("{5}{R}"),
            "Sorcery",
            "Exile up to one target artifact, up to one target creature, up to one target enchantment, up to one target planeswalker, and/or up to one target land. For each permanent exiled this way, its controller reveals cards from the top of their library until they reveal a card that shares a card type with it, puts that card onto the battlefield, then shuffles.",
            None,
            None,
            None,
        );
    });
}
