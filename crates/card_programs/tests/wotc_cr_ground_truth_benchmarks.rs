//! Step 1 — External Ground-Truth WotC Comprehensive Rules & Gatherer Benchmark Suite.
//!
//! Each test encodes an official WotC Comprehensive Rules (CR) / Gatherer / Judge-exam ruling,
//! compiles real MTG oracle text through the Stage 1 + Stage 2 compiler (`compile_v2_with_reason`),
//! and verifies live `GameState` behavior end-to-end.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use spellwake_card_programs::{
    custom_card::{CustomCardCompileInput, CustomCardFaceRules, compile_custom_card},
    v2_lowering::compile_v2_with_reason,
};
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    checks::CheckDecision,
    combat::{
        AttackDeclaration, BlockDeclaration, CombatDamageAssignment, CombatDecision, CombatRules,
    },
    damage::DamageRecipient,
    draw::GameOutcome,
    effects::{
        CopyTargetChoice, CounterKind, DamageDecision, DecisionReply, EffectError, SeedCard,
        ZoneReplacementReply, ZoneReplacementRequest,
    },
    game::{GameCommand, GameContext, GameError, GameId, GameInput, GameState, RuleFrame},
    land::LandType,
    mana::{FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::Program,
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    turn::{Step, TurnStart},
    variants::{TableVariant, TeamId},
};

const P0: SeatId = SeatId(0);
const P1: SeatId = SeatId(1);
const P2: SeatId = SeatId(2);
const P3: SeatId = SeatId(3);

fn with_large_stack<F: FnOnce() + Send + 'static>(f: F) {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(f)
        .expect("spawn 64 MiB stack thread");
    handle.join().expect("thread join");
}

fn vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members: Vec<String> = [
        "Bear", "Dryad", "Elf", "Giant", "Goblin", "Human", "Knight", "Nymph", "Soldier", "Wizard",
        "Zombie",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    members.sort();
    Arc::new(CreatureTypeVocabulary::new("wotc-cr-benchmarks".into(), [93u8; 32], members).unwrap())
}

struct CardSpec {
    name: &'static str,
    type_line: &'static str,
    mana_cost: Option<&'static str>,
    pt: Option<(&'static str, &'static str)>,
    oracle_text: &'static str,
}

fn compile_spec(v: &CreatureTypeVocabulary, spec: &CardSpec) -> Program {
    let card = InventoryCard {
        scryfall_id: "00000000-0000-0000-0000-000000000000".to_string(),
        oracle_id: Some("00000000-0000-0000-0000-000000000093".to_string()),
        name: spec.name.to_string(),
        layout: "normal".to_string(),
        faces: vec![CatalogFace {
            name: spec.name.to_string(),
            type_line: Some(spec.type_line.to_string()),
            oracle_text: Some(spec.oracle_text.to_string()),
            mana_cost: spec.mana_cost.map(str::to_string),
            power: spec.pt.map(|(p, _)| p.to_string()),
            toughness: spec.pt.map(|(_, t)| t.to_string()),
            color_indicator: None,
        }],
        legalities: BTreeMap::new(),
        eligible_formats: Vec::new(),
        required_by_base_formats: true,
        program_evidence: "wotc-cr-benchmarks",
    };
    let program = compile_v2_with_reason(&card, v)
        .unwrap_or_else(|e| panic!("failed to compile {}: {e:?}", spec.name));
    program
        .validate(v)
        .unwrap_or_else(|e| panic!("failed to validate {}: {e:?}", spec.name));
    program
}

fn plains(v: &CreatureTypeVocabulary) -> Program {
    compile_spec(
        v,
        &CardSpec {
            name: "Plains",
            type_line: "Basic Land \u{2014} Plains",
            mana_cost: None,
            pt: None,
            oracle_text: "{T}: Add {W}.",
        },
    )
}

fn bear(v: &CreatureTypeVocabulary, name: &'static str) -> Program {
    compile_spec(
        v,
        &CardSpec {
            name,
            type_line: "Creature \u{2014} Bear",
            mana_cost: Some("{1}{G}"),
            pt: Some(("2", "2")),
            oracle_text: "",
        },
    )
}

fn spend(mana: &[(ManaType, i64)]) -> ManaPayment {
    ManaPayment {
        spend: mana
            .iter()
            .map(|&(mana_type, amount)| ManaSpend {
                mana_type,
                amount: amount.into(),
            })
            .collect(),
        from_lots: Default::default(),
    }
}

fn find_card(game: &GameState, cid: CardId) -> ObjectId {
    game.execution()
        .window()
        .cards()
        .current_identity(cid)
        .unwrap_or_else(|| panic!("missing card {cid:?}"))
}

fn hand_count(game: &GameState, seat: SeatId) -> usize {
    game.execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Hand(seat))
        .count()
}

fn zone_of(game: &GameState, cid: CardId) -> Option<ObjectZone> {
    let oid = game.execution().window().cards().current_identity(cid)?;
    game.execution().window().cards().get(oid).map(|o| o.zone())
}

fn pass_one(game: &GameState) -> GameState {
    let holders = game.execution().window().unpassed_priority_holders();
    let actor = *holders.first().unwrap_or_else(|| {
        panic!(
            "expected priority holder, phase={:?}, pending={:?}",
            game.execution().window().phase(),
            game.pending_decision().map(|d| d.frame())
        )
    });
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command: GameCommand::Pass,
    })
    .expect("pass priority")
    .into_state()
}

fn resolve_stack(mut game: GameState) -> GameState {
    for _ in 0..64 {
        if let Some(dec) = game.pending_decision() {
            let actor = dec.chooser();
            let id = dec.id();
            let choice = match dec.frame() {
                RuleFrame::Triggers(order) => {
                    DecisionReply::OrderTriggers(order.instances().to_vec())
                }
                other => panic!("unexpected decision during resolve_stack: {other:?}"),
            };
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor,
                    command: GameCommand::Reply {
                        decision: id,
                        choice,
                    },
                })
                .expect("reply during resolve_stack")
                .into_state();
            continue;
        }
        if game.execution().window().entries().is_empty() {
            return game;
        }
        game = pass_one(&game);
    }
    panic!("stack did not empty");
}

fn pass_to_step(mut game: GameState, target_turn: u64, target_step: Step) -> GameState {
    for _ in 0..500 {
        if let Some(turn) = game.turn()
            && turn.position().number == target_turn
            && turn.position().step == target_step
            && game.pending_decision().is_none()
            && matches!(
                game.execution().window().phase(),
                WindowPhase::Priority(PriorityPhase::Ready { .. })
            )
        {
            return game;
        }
        if let Some(dec) = game.pending_decision() {
            let actor = dec.chooser();
            let id = dec.id();
            let choice = match dec.frame() {
                RuleFrame::Combat(CombatDecision::Attackers(_)) => {
                    DecisionReply::DeclareAttackers(vec![])
                }
                RuleFrame::Combat(CombatDecision::Blockers(_)) => {
                    DecisionReply::DeclareBlockers(vec![])
                }
                RuleFrame::Checks(
                    CheckDecision::CleanupDiscard(d) | CheckDecision::CleanupSelect(d),
                ) => {
                    let count = d.required();
                    DecisionReply::Discard(d.domain().iter().take(count).copied().collect())
                }
                RuleFrame::Triggers(order) => {
                    DecisionReply::OrderTriggers(order.instances().to_vec())
                }
                other => panic!("unexpected decision while advancing: {other:?}"),
            };
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor,
                    command: GameCommand::Reply {
                        decision: id,
                        choice,
                    },
                })
                .expect("auto-reply")
                .into_state();
        } else {
            game = pass_one(&game);
        }
    }
    panic!(
        "did not reach turn {target_turn} step {target_step:?}; at {:?}",
        game.turn().map(|t| t.position())
    );
}

#[allow(clippy::too_many_arguments)]
fn build_ffa_game(
    v: &Arc<CreatureTypeVocabulary>,
    seats: Vec<SeatId>,
    cards: Vec<SeedCard>,
    initial_battlefield: Vec<CardId>,
    mana: Vec<FloatingMana>,
    life: i64,
    start: TurnStart,
    roi: Option<u8>,
) -> GameState {
    let names = Arc::new(NameRules::literal_names());
    let mut seed = GameSeed::with_uniform_life(
        seats,
        P0,
        cards,
        initial_battlefield,
        mana,
        life.into(),
        CombatRules::UnrestrictedFreeForAll,
        Arc::clone(v),
        Arc::clone(&names),
    );
    seed.range_of_influence = roi;
    let context = GameContext::new(
        "wotc-cr".into(),
        v.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "wotc-cr".into(),
        "commander".into(),
        v.id(),
        names.id(),
    )
    .expect("context");
    GameState::initialize_scheduled(GameId(93001u64.into()), context, seed, start)
        .expect("init ffa")
        .into_state()
}

fn build_2hg_game(
    v: &Arc<CreatureTypeVocabulary>,
    cards: Vec<SeedCard>,
    initial_battlefield: Vec<CardId>,
    mana: Vec<FloatingMana>,
    start: TurnStart,
) -> GameState {
    let names = Arc::new(NameRules::literal_names());
    let mut seed = GameSeed::with_uniform_life(
        vec![P0, P1, P2, P3],
        P0,
        cards,
        initial_battlefield,
        mana,
        30.into(),
        CombatRules::UnrestrictedFreeForAll,
        Arc::clone(v),
        Arc::clone(&names),
    );
    seed.table_variant = TableVariant::TwoHeadedGiant;
    seed.seat_teams = BTreeMap::from([
        (P0, TeamId(0)),
        (P1, TeamId(0)),
        (P2, TeamId(1)),
        (P3, TeamId(1)),
    ]);
    let context = GameContext::new(
        "wotc-cr-2hg".into(),
        v.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "wotc-cr-2hg".into(),
        "two_headed_giant".into(),
        v.id(),
        names.id(),
    )
    .expect("context");
    GameState::initialize_scheduled(GameId(93002u64.into()), context, seed, start)
        .expect("init 2hg")
        .into_state()
}

/// 1. CR 608.2b: Partial fizzle vs total fizzle.
/// - Two-target spell where one target becomes illegal still resolves for the remaining legal target.
/// - Single-target spell whose sole target becomes illegal does NOT resolve (its untargeted rider
///   must NOT happen).
#[test]
fn cr_608_2b_partial_fizzle_vs_total_fizzle_and_target_legality() {
    with_large_stack(|| {
        let v = vocab();
        let pl = plains(&v);

        let two_target = compile_spec(
            &v,
            &CardSpec {
                name: "Shatter and Slay",
                type_line: "Instant",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Destroy target creature and target artifact.",
            },
        );
        let one_target_rider = compile_spec(
            &v,
            &CardSpec {
                name: "Kill and Gain",
                type_line: "Instant",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Destroy target creature. You gain 5 life.",
            },
        );
        let instant_kill = compile_spec(
            &v,
            &CardSpec {
                name: "Instant Murder",
                type_line: "Instant",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Destroy target creature.",
            },
        );
        let artifact = compile_spec(
            &v,
            &CardSpec {
                name: "Relic",
                type_line: "Artifact",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "",
            },
        );

        let mut cards = Vec::new();
        let mut cid = 1u64;
        for seat in [P0, P1] {
            for _ in 0..4 {
                cards.push(SeedCard {
                    card: CardId(cid),
                    owner: seat,
                    destination: ObjectDestination::LibraryTop,
                    program: pl.clone(),
                });
                cid += 1;
            }
        }
        let bear1_c = CardId(cid);
        cid += 1;
        let bear2_c = CardId(cid);
        cid += 1;
        let art_c = CardId(cid);
        cid += 1;
        let two_tgt_c = CardId(cid);
        cid += 1;
        let rider_c = CardId(cid);
        cid += 1;
        let kill1_c = CardId(cid);
        cid += 1;
        let kill2_c = CardId(cid);

        cards.extend([
            SeedCard {
                card: bear1_c,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: bear(&v, "Bear 1"),
            },
            SeedCard {
                card: bear2_c,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: bear(&v, "Bear 2"),
            },
            SeedCard {
                card: art_c,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: artifact,
            },
            SeedCard {
                card: two_tgt_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: two_target,
            },
            SeedCard {
                card: rider_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: one_target_rider,
            },
            SeedCard {
                card: kill1_c,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: instant_kill.clone(),
            },
            SeedCard {
                card: kill2_c,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: instant_kill,
            },
        ]);

        let mut g = build_ffa_game(
            &v,
            vec![P0, P1],
            cards,
            vec![bear1_c, bear2_c, art_c],
            vec![],
            20,
            TurnStart {
                number: 1,
                step: Step::PrecombatMain,
            },
            None,
        );

        // Case A (Partial fizzle): P0 casts two-target spell targeting Bear 1 and Relic.
        // P1 responds by destroying Bear 1 -> Relic MUST still be destroyed on resolution!
        let b1 = find_card(&g, bear1_c);
        let art = find_card(&g, art_c);
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastWithResources {
                    spell: find_card(&g, two_tgt_c),
                    target: None,
                    payment: spellwake_engine::mana::CastingPayment {
                        slot_targets: vec![
                            vec![TargetRef::Object(b1)],
                            vec![TargetRef::Object(art)],
                        ],
                        ..spellwake_engine::mana::CastingPayment::default()
                    },
                },
            })
            .expect("cast two-target spell")
            .into_state();
        g = pass_one(&g); // P0 passes to P1
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P1,
                command: GameCommand::CastPaid {
                    spell: find_card(&g, kill1_c),
                    target: TargetRef::Object(b1),
                    payment: spend(&[]),
                },
            })
            .expect("P1 kills Bear 1 in response")
            .into_state();
        g = resolve_stack(g);
        assert_eq!(
            zone_of(&g, art_c),
            Some(ObjectZone::Graveyard(P1)),
            "CR 608.2b: Relic must still be destroyed when only Bear 1 became illegal"
        );

        // Case B (Total fizzle): P0 casts "Destroy target creature. You gain 5 life." targeting Bear 2.
        // P1 responds by destroying Bear 2 -> entire spell fizzles; P0 MUST remain at 20 life!
        let b2 = find_card(&g, bear2_c);
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&g, rider_c),
                    target: TargetRef::Object(b2),
                    payment: spend(&[]),
                },
            })
            .expect("cast single-target spell with life-gain rider")
            .into_state();
        g = pass_one(&g); // P0 passes to P1
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P1,
                command: GameCommand::CastPaid {
                    spell: find_card(&g, kill2_c),
                    target: TargetRef::Object(b2),
                    payment: spend(&[]),
                },
            })
            .expect("P1 kills Bear 2 in response")
            .into_state();
        g = resolve_stack(g);
        assert_eq!(
            g.execution().life_total(P0).cloned(),
            Some(20.into()),
            "CR 608.2b: when all targets become illegal, spell does not resolve and untargeted life gain MUST NOT happen"
        );
    });
}

/// 2. CR 603.4: Intervening-if triggered abilities are checked BOTH at trigger time AND at
///    resolution time.
#[test]
fn cr_603_4_intervening_if_checked_at_trigger_and_resolution() {
    with_large_stack(|| {
        let v = vocab();
        let pl = plains(&v);

        let watcher = compile_spec(
            &v,
            &CardSpec {
                name: "Lifethreshold Watcher",
                type_line: "Enchantment",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "At the beginning of your upkeep, if you have 30 or more life, draw a card.",
            },
        );
        let gain_ten = compile_spec(
            &v,
            &CardSpec {
                name: "Surge Ten",
                type_line: "Instant",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "You gain 10 life.",
            },
        );
        let lose_ten = compile_spec(
            &v,
            &CardSpec {
                name: "Drain Ten",
                type_line: "Instant",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Target player loses 10 life.",
            },
        );

        // Case A: Start at 25 life (Turn 1 PrecombatMain -> advance to Turn 3 Upkeep so the real
        // beginning-of-upkeep transition runs!) -> trigger does NOT even go on the stack.
        let mut cards_a = Vec::new();
        let mut cid = 1u64;
        for seat in [P0, P1] {
            for _ in 0..6 {
                cards_a.push(SeedCard {
                    card: CardId(cid),
                    owner: seat,
                    destination: ObjectDestination::LibraryTop,
                    program: pl.clone(),
                });
                cid += 1;
            }
        }
        let w_c = CardId(cid);
        cid += 1;
        let g10_c = CardId(cid);
        cards_a.extend([
            SeedCard {
                card: w_c,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: watcher.clone(),
            },
            SeedCard {
                card: g10_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: gain_ten,
            },
        ]);
        let mut ga = build_ffa_game(
            &v,
            vec![P0, P1],
            cards_a,
            vec![w_c],
            vec![],
            25,
            TurnStart {
                number: 1,
                step: Step::End,
            },
            None,
        );
        ga = pass_to_step(ga, 3, Step::Upkeep);
        assert!(
            ga.execution().window().entries().is_empty(),
            "CR 603.4: intervening-if false at trigger time (25 < 30) MUST NOT put trigger on stack"
        );
        let hand_before_a = hand_count(&ga, P0);
        // Gaining 10 life during upkeep does NOT retroactively trigger it.
        ga = ga
            .advance(GameInput {
                basis: ga.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&ga, g10_c),
                    payment: None,
                },
            })
            .expect("cast Surge Ten")
            .into_state();
        ga = resolve_stack(ga);
        assert_eq!(
            hand_count(&ga, P0),
            hand_before_a - 1,
            "CR 603.4: casting Surge Ten leaves hand at hand_before_a - 1 (no retroactive draw)"
        );

        // Case B: Start at 35 life -> Turn 3 Upkeep puts trigger on stack; P1 responds dropping
        // P0 to 25 -> trigger resolves and draws 0 cards!
        let mut cards_b = Vec::new();
        let mut cid = 1u64;
        for seat in [P0, P1] {
            for _ in 0..6 {
                cards_b.push(SeedCard {
                    card: CardId(cid),
                    owner: seat,
                    destination: ObjectDestination::LibraryTop,
                    program: pl.clone(),
                });
                cid += 1;
            }
        }
        let wb_c = CardId(cid);
        cid += 1;
        let l10_c = CardId(cid);
        cards_b.extend([
            SeedCard {
                card: wb_c,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: watcher.clone(),
            },
            SeedCard {
                card: l10_c,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: lose_ten,
            },
        ]);
        let mut gb = build_ffa_game(
            &v,
            vec![P0, P1],
            cards_b,
            vec![wb_c],
            vec![],
            35,
            TurnStart {
                number: 1,
                step: Step::End,
            },
            None,
        );
        gb = pass_to_step(gb, 3, Step::Upkeep);
        assert_eq!(
            gb.execution().window().entries().len(),
            1,
            "CR 603.4: trigger goes on stack at 35 >= 30"
        );
        let hand_before_b = hand_count(&gb, P0);
        gb = pass_one(&gb); // P0 passes to P1
        gb = gb
            .advance(GameInput {
                basis: gb.basis().clone(),
                actor: P1,
                command: GameCommand::CastPaid {
                    spell: find_card(&gb, l10_c),
                    target: TargetRef::Player(P0),
                    payment: spend(&[]),
                },
            })
            .expect("P1 casts Drain Ten in response")
            .into_state();
        gb = resolve_stack(gb);
        assert_eq!(gb.execution().life_total(P0).cloned(), Some(25.into()));
        assert_eq!(
            hand_count(&gb, P0),
            hand_before_b,
            "CR 603.4: intervening-if false on resolution (25 < 30) MUST do nothing"
        );

        // Case C: Start at 35 life and stay >= 30 -> Turn 3 Upkeep trigger resolves and draws 1 card!
        let mut cards_c = Vec::new();
        let mut cid = 1u64;
        for seat in [P0, P1] {
            for _ in 0..6 {
                cards_c.push(SeedCard {
                    card: CardId(cid),
                    owner: seat,
                    destination: ObjectDestination::LibraryTop,
                    program: pl.clone(),
                });
                cid += 1;
            }
        }
        let wc_c = CardId(cid);
        cards_c.push(SeedCard {
            card: wc_c,
            owner: P0,
            destination: ObjectDestination::Battlefield { controller: P0 },
            program: watcher,
        });
        let mut gc = build_ffa_game(
            &v,
            vec![P0, P1],
            cards_c,
            vec![wc_c],
            vec![],
            35,
            TurnStart {
                number: 1,
                step: Step::End,
            },
            None,
        );
        gc = pass_to_step(gc, 3, Step::Upkeep);
        let hand_before_c = hand_count(&gc, P0);
        gc = resolve_stack(gc);
        assert_eq!(
            hand_count(&gc, P0),
            hand_before_c + 1,
            "CR 603.4: intervening-if true at both trigger and resolution MUST draw 1 card"
        );
    });
}

/// 3. CR 704.5f / 704.5g / 704.5q / 704.8 (Gatherer Undying + -1/-1 counters):
/// - Indestructible survives lethal damage (704.5g) but dies to 0 toughness (704.5f).
/// - Undying creature with a +1/+1 counter receiving enough -1/-1 counters to hit 0 toughness
///   simultaneously dies BEFORE counter annihilation removes the +1/+1 counter -> does NOT return!
/// - Undying creature with a +1/+1 counter receiving ONE -1/-1 counter survives as a 2/2 with 0
///   counters after 704.5q annihilation, so later lethal damage DOES trigger Undying!
#[test]
fn cr_704_5_sba_indestructible_zero_toughness_and_undying_counter_annihilation() {
    with_large_stack(|| {
        let v = vocab();
        let pl = plains(&v);

        let indestr = compile_spec(
            &v,
            &CardSpec {
                name: "Darksteel Bear",
                type_line: "Creature \u{2014} Bear",
                mana_cost: Some("{2}"),
                pt: Some(("2", "2")),
                oracle_text: "Indestructible",
            },
        );
        let undying_bear = compile_spec(
            &v,
            &CardSpec {
                name: "Undying Bear",
                type_line: "Creature \u{2014} Bear",
                mana_cost: Some("{1}{G}"),
                pt: Some(("2", "2")),
                oracle_text: "Undying",
            },
        );
        let bolt2 = compile_spec(
            &v,
            &CardSpec {
                name: "Shock Free",
                type_line: "Instant",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "This spell deals 2 damage to target creature.",
            },
        );
        let shrink2 = compile_spec(
            &v,
            &CardSpec {
                name: "Disfigure Free",
                type_line: "Instant",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Target creature gets -2/-2 until end of turn.",
            },
        );
        let add_plus1 = compile_spec(
            &v,
            &CardSpec {
                name: "Add Plus Counter",
                type_line: "Instant",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Put a +1/+1 counter on target creature.",
            },
        );
        let add_one_minus = compile_spec(
            &v,
            &CardSpec {
                name: "Add One Minus Counter",
                type_line: "Instant",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Put a -1/-1 counter on target creature.",
            },
        );
        let add_three_minus = compile_spec(
            &v,
            &CardSpec {
                name: "Add Three Minus Counters",
                type_line: "Instant",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Put three -1/-1 counters on target creature.",
            },
        );

        let mut cards = Vec::new();
        let mut cid = 1u64;
        for seat in [P0, P1] {
            for _ in 0..4 {
                cards.push(SeedCard {
                    card: CardId(cid),
                    owner: seat,
                    destination: ObjectDestination::LibraryTop,
                    program: pl.clone(),
                });
                cid += 1;
            }
        }
        let ind_c = CardId(cid);
        cid += 1;
        let u1_c = CardId(cid);
        cid += 1;
        let u2_c = CardId(cid);
        cid += 1;
        let bolt1_c = CardId(cid);
        cid += 1;
        let bolt2_c = CardId(cid);
        cid += 1;
        let shrink_c = CardId(cid);
        cid += 1;
        let p1a_c = CardId(cid);
        cid += 1;
        let p1b_c = CardId(cid);
        cid += 1;
        let m3_c = CardId(cid);
        cid += 1;
        let m1_c = CardId(cid);

        cards.extend([
            SeedCard {
                card: ind_c,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: indestr,
            },
            SeedCard {
                card: u1_c,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: undying_bear.clone(),
            },
            SeedCard {
                card: u2_c,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: undying_bear,
            },
            SeedCard {
                card: bolt1_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: bolt2.clone(),
            },
            SeedCard {
                card: bolt2_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: bolt2,
            },
            SeedCard {
                card: shrink_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: shrink2,
            },
            SeedCard {
                card: p1a_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: add_plus1.clone(),
            },
            SeedCard {
                card: p1b_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: add_plus1,
            },
            SeedCard {
                card: m3_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: add_three_minus,
            },
            SeedCard {
                card: m1_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: add_one_minus,
            },
        ]);

        let mut g = build_ffa_game(
            &v,
            vec![P0, P1],
            cards,
            vec![ind_c, u1_c, u2_c],
            vec![],
            20,
            TurnStart {
                number: 1,
                step: Step::PrecombatMain,
            },
            None,
        );

        // Case A: Indestructible survives 2 damage (704.5g), then dies to -2/-2 (704.5f).
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&g, bolt1_c),
                    target: TargetRef::Object(find_card(&g, ind_c)),
                    payment: spend(&[]),
                },
            })
            .expect("shock indestructible bear")
            .into_state();
        g = resolve_stack(g);
        assert_eq!(
            zone_of(&g, ind_c),
            Some(ObjectZone::Battlefield),
            "CR 704.5g: Indestructible survives lethal damage"
        );
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&g, shrink_c),
                    target: TargetRef::Object(find_card(&g, ind_c)),
                    payment: spend(&[]),
                },
            })
            .expect("give indestructible bear -2/-2")
            .into_state();
        g = resolve_stack(g);
        assert_eq!(
            zone_of(&g, ind_c),
            Some(ObjectZone::Graveyard(P1)),
            "CR 704.5f: Indestructible dies to 0 toughness"
        );

        // Case B1: u1 gets +1/+1 counter (now 3/3), then three -1/-1 counters (0 toughness simultaneously
        // with +1/+1 counter still present in LKI -> Undying MUST NOT trigger!).
        for (spell_c, tgt_c) in [(p1a_c, u1_c), (m3_c, u1_c)] {
            g = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor: P0,
                    command: GameCommand::CastPaid {
                        spell: find_card(&g, spell_c),
                        target: TargetRef::Object(find_card(&g, tgt_c)),
                        payment: spend(&[]),
                    },
                })
                .expect("cast counter spell on u1")
                .into_state();
            g = resolve_stack(g);
        }
        assert_eq!(
            zone_of(&g, u1_c),
            Some(ObjectZone::Graveyard(P1)),
            "CR 704.5q + 704.8 (Undying Gatherer ruling): +1/+1 counter + three -1/-1 counters kills u1 with +1/+1 counter in LKI -> stays in graveyard!"
        );

        // Case B2: u2 gets +1/+1 counter, then ONE -1/-1 counter (annihilates to 0 counters on SBA pass),
        // then 2 lethal damage -> Undying MUST trigger and return u2 to battlefield as 3/3!
        for (spell_c, tgt_c) in [(p1b_c, u2_c), (m1_c, u2_c), (bolt2_c, u2_c)] {
            g = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor: P0,
                    command: GameCommand::CastPaid {
                        spell: find_card(&g, spell_c),
                        target: TargetRef::Object(find_card(&g, tgt_c)),
                        payment: spend(&[]),
                    },
                })
                .expect("cast spell on u2")
                .into_state();
            g = resolve_stack(g);
        }
        assert_eq!(
            zone_of(&g, u2_c),
            Some(ObjectZone::Battlefield),
            "CR 704.5q: after +1/+1 and -1/-1 cancel, u2 has no +1/+1 counter and MUST return via Undying"
        );
        let eval = g.execution().evaluated_characteristics().unwrap();
        let u2_pt = eval
            .get(find_card(&g, u2_c))
            .and_then(|o| o.power_toughness.as_ref())
            .expect("u2 P/T");
        assert_eq!(u2_pt.derived.power, 3.into());
        assert_eq!(u2_pt.derived.toughness, 3.into());
    });
}

/// 4. CR 613.6 / 613.7 / 613.8 Layers, Dependencies, and Timestamps:
/// - Blood Moon + Urborg, Tomb of Yawgmoth: dependency ensures nonbasics are ONLY Mountains
///   regardless of entry timestamp order.
/// - Blood Moon + Dryad of the Ilysian Grove: independent Layer 4 effects -> timestamp order wins!
/// - Humility + Magus of the Moon: Layer 4 applies BEFORE Layer 6 -> nonbasics stay Mountains
///   even after Magus loses all abilities in Layer 6!
#[test]
fn cr_613_8_layers_blood_moon_urborg_dependency_dryad_timestamps_and_humility_magus() {
    with_large_stack(|| {
        let v = vocab();
        let pl = plains(&v);

        let blood_moon = compile_spec(
            &v,
            &CardSpec {
                name: "Blood Moon",
                type_line: "Enchantment",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Nonbasic lands are Mountains.",
            },
        );
        let urborg = compile_spec(
            &v,
            &CardSpec {
                name: "Urborg, Tomb of Yawgmoth",
                type_line: "Legendary Land",
                mana_cost: None,
                pt: None,
                oracle_text: "Each land is a Swamp in addition to its other land types.",
            },
        );
        let dryad = compile_spec(
            &v,
            &CardSpec {
                name: "Dryad of the Ilysian Grove",
                type_line: "Enchantment Creature \u{2014} Nymph Dryad",
                mana_cost: Some("{0}"),
                pt: Some(("2", "4")),
                oracle_text: "Lands you control are every basic land type in addition to their other types.",
            },
        );
        let magus = compile_spec(
            &v,
            &CardSpec {
                name: "Magus of the Moon",
                type_line: "Creature \u{2014} Human Wizard",
                mana_cost: Some("{0}"),
                pt: Some(("2", "2")),
                oracle_text: "Nonbasic lands are Mountains.",
            },
        );
        let humility = compile_spec(
            &v,
            &CardSpec {
                name: "Humility",
                type_line: "Enchantment",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "All creatures lose all abilities and have base power and toughness 1/1.",
            },
        );
        let nonbasic = compile_spec(
            &v,
            &CardSpec {
                name: "Wastes Nonbasic",
                type_line: "Land",
                mana_cost: None,
                pt: None,
                oracle_text: "{T}: Add {C}.",
            },
        );

        // Case A: Urborg + Blood Moon in BOTH timestamp orders -> dependency makes Blood Moon win!
        for bm_first in [true, false] {
            let mut cards = vec![
                SeedCard {
                    card: CardId(1),
                    owner: P0,
                    destination: ObjectDestination::LibraryTop,
                    program: pl.clone(),
                },
                SeedCard {
                    card: CardId(2),
                    owner: P1,
                    destination: ObjectDestination::LibraryTop,
                    program: pl.clone(),
                },
                SeedCard {
                    card: CardId(3),
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: nonbasic.clone(),
                },
                SeedCard {
                    card: CardId(4),
                    owner: P0,
                    destination: ObjectDestination::Hand,
                    program: blood_moon.clone(),
                },
                SeedCard {
                    card: CardId(5),
                    owner: P0,
                    destination: ObjectDestination::Hand,
                    program: urborg.clone(),
                },
            ];
            let mut g = build_ffa_game(
                &v,
                vec![P0, P1],
                std::mem::take(&mut cards),
                vec![CardId(3)],
                vec![],
                20,
                TurnStart {
                    number: 1,
                    step: Step::PrecombatMain,
                },
                None,
            );
            if bm_first {
                g = g
                    .advance(GameInput {
                        basis: g.basis().clone(),
                        actor: P0,
                        command: GameCommand::CastUntargeted {
                            spell: find_card(&g, CardId(4)),
                            payment: None,
                        },
                    })
                    .unwrap()
                    .into_state();
                g = resolve_stack(g);
                g = g
                    .advance(GameInput {
                        basis: g.basis().clone(),
                        actor: P0,
                        command: GameCommand::PlayLand {
                            land: find_card(&g, CardId(5)),
                        },
                    })
                    .unwrap()
                    .into_state();
            } else {
                g = g
                    .advance(GameInput {
                        basis: g.basis().clone(),
                        actor: P0,
                        command: GameCommand::PlayLand {
                            land: find_card(&g, CardId(5)),
                        },
                    })
                    .unwrap()
                    .into_state();
                g = g
                    .advance(GameInput {
                        basis: g.basis().clone(),
                        actor: P0,
                        command: GameCommand::CastUntargeted {
                            spell: find_card(&g, CardId(4)),
                            payment: None,
                        },
                    })
                    .unwrap()
                    .into_state();
                g = resolve_stack(g);
            }
            let eval = g.execution().evaluated_characteristics().unwrap();
            let nb = eval.get(find_card(&g, CardId(3))).unwrap();
            assert!(
                nb.current_land_subtypes.contains(&LandType::Mountain),
                "CR 613.8 (bm_first={bm_first}): nonbasic must be a Mountain"
            );
            assert!(
                !nb.current_land_subtypes.contains(&LandType::Swamp),
                "CR 613.8 (bm_first={bm_first}): Blood Moon removes Urborg's ability in Layer 4, so nonbasic MUST NOT be a Swamp"
            );
        }

        // Case B: Blood Moon + Dryad of the Ilysian Grove (independent Layer 4 -> timestamp wins!).
        for bm_first in [true, false] {
            let mut g = build_ffa_game(
                &v,
                vec![P0, P1],
                vec![
                    SeedCard {
                        card: CardId(1),
                        owner: P0,
                        destination: ObjectDestination::LibraryTop,
                        program: pl.clone(),
                    },
                    SeedCard {
                        card: CardId(2),
                        owner: P1,
                        destination: ObjectDestination::LibraryTop,
                        program: pl.clone(),
                    },
                    SeedCard {
                        card: CardId(3),
                        owner: P0,
                        destination: ObjectDestination::Battlefield { controller: P0 },
                        program: nonbasic.clone(),
                    },
                    SeedCard {
                        card: CardId(4),
                        owner: P0,
                        destination: ObjectDestination::Hand,
                        program: blood_moon.clone(),
                    },
                    SeedCard {
                        card: CardId(5),
                        owner: P0,
                        destination: ObjectDestination::Hand,
                        program: dryad.clone(),
                    },
                ],
                vec![CardId(3)],
                vec![],
                20,
                TurnStart {
                    number: 1,
                    step: Step::PrecombatMain,
                },
                None,
            );
            let order = if bm_first {
                [CardId(4), CardId(5)]
            } else {
                [CardId(5), CardId(4)]
            };
            for c in order {
                g = g
                    .advance(GameInput {
                        basis: g.basis().clone(),
                        actor: P0,
                        command: GameCommand::CastUntargeted {
                            spell: find_card(&g, c),
                            payment: None,
                        },
                    })
                    .unwrap()
                    .into_state();
                g = resolve_stack(g);
            }
            let eval = g.execution().evaluated_characteristics().unwrap();
            let nb = eval.get(find_card(&g, CardId(3))).unwrap();
            assert!(nb.current_land_subtypes.contains(&LandType::Mountain));
            if bm_first {
                assert!(
                    nb.current_land_subtypes.contains(&LandType::Island)
                        && nb.current_land_subtypes.contains(&LandType::Forest),
                    "CR 613.7: Blood Moon first, Dryad second -> nonbasic has ALL 5 basic land types; got {:?}",
                    nb.current_land_subtypes
                );
            } else {
                assert!(
                    !nb.current_land_subtypes.contains(&LandType::Island)
                        && !nb.current_land_subtypes.contains(&LandType::Forest),
                    "CR 613.7: Dryad first, Blood Moon second -> nonbasic is ONLY a Mountain; got {:?}",
                    nb.current_land_subtypes
                );
            }
        }

        // Case C: Humility + Magus of the Moon (Layer 4 runs before Layer 6 -> nonbasics stay Mountains!).
        let mut g = build_ffa_game(
            &v,
            vec![P0, P1],
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: P0,
                    destination: ObjectDestination::LibraryTop,
                    program: pl.clone(),
                },
                SeedCard {
                    card: CardId(2),
                    owner: P1,
                    destination: ObjectDestination::LibraryTop,
                    program: pl,
                },
                SeedCard {
                    card: CardId(3),
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: nonbasic,
                },
                SeedCard {
                    card: CardId(4),
                    owner: P0,
                    destination: ObjectDestination::Hand,
                    program: humility,
                },
                SeedCard {
                    card: CardId(5),
                    owner: P0,
                    destination: ObjectDestination::Hand,
                    program: magus,
                },
            ],
            vec![CardId(3)],
            vec![],
            20,
            TurnStart {
                number: 1,
                step: Step::PrecombatMain,
            },
            None,
        );
        // Even with Humility entering FIRST, Magus of the Moon's Layer 4 ability STILL applies before Layer 6!
        for c in [CardId(4), CardId(5)] {
            g = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor: P0,
                    command: GameCommand::CastUntargeted {
                        spell: find_card(&g, c),
                        payment: None,
                    },
                })
                .unwrap()
                .into_state();
            g = resolve_stack(g);
        }
        let eval = g.execution().evaluated_characteristics().unwrap();
        let nb = eval.get(find_card(&g, CardId(3))).unwrap();
        assert!(
            nb.current_land_subtypes.contains(&LandType::Mountain),
            "CR 613.6: Magus of the Moon turns nonbasics into Mountains in Layer 4 before Humility removes its abilities in Layer 6"
        );
        let magus_pt = eval
            .get(find_card(&g, CardId(5)))
            .and_then(|o| o.power_toughness.as_ref())
            .unwrap();
        assert_eq!(magus_pt.derived.power, 1.into());
        assert_eq!(magus_pt.derived.toughness, 1.into());
    });
}

/// 5. CR 702.16 (Protection DEBT) + CR 615.12 (Unpreventable Damage):
/// - Protection from red blocks targeting by a red spell and prevents non-targeted red Pyroclasm.
/// - "Damage can't be prevented this turn" overrides Protection's damage prevention (CR 615.12).
/// - Non-targeted, non-damage red edict STILL forces sacrifice despite Protection from red.
#[test]
fn cr_702_16_protection_debt_vs_non_targeted_wrath_and_cr_615_12_unpreventable() {
    with_large_stack(|| {
        let v = vocab();
        let pl = plains(&v);

        let pro_red = compile_spec(
            &v,
            &CardSpec {
                name: "White Knight Pro Red",
                type_line: "Creature \u{2014} Human Knight",
                mana_cost: Some("{W}{W}"),
                pt: Some(("2", "2")),
                oracle_text: "Protection from red",
            },
        );
        let red_bolt = compile_spec(
            &v,
            &CardSpec {
                name: "Red Bolt",
                type_line: "Instant",
                mana_cost: Some("{R}"),
                pt: None,
                oracle_text: "Red Bolt deals 3 damage to target creature.",
            },
        );
        let pyroclasm = compile_spec(
            &v,
            &CardSpec {
                name: "Pyroclasm Free",
                type_line: "Sorcery",
                mana_cost: Some("{R}"),
                pt: None,
                oracle_text: "Pyroclasm Free deals 2 damage to each creature.",
            },
        );
        let skullcrack = compile_spec(
            &v,
            &CardSpec {
                name: "No Prevent",
                type_line: "Instant",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Damage can't be prevented this turn.",
            },
        );
        let red_edict = compile_spec(
            &v,
            &CardSpec {
                name: "Red Edict",
                type_line: "Sorcery",
                mana_cost: Some("{R}"),
                pt: None,
                oracle_text: "Each opponent sacrifices a creature.",
            },
        );

        let mut g = build_ffa_game(
            &v,
            vec![P0, P1],
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: P0,
                    destination: ObjectDestination::LibraryTop,
                    program: pl.clone(),
                },
                SeedCard {
                    card: CardId(2),
                    owner: P1,
                    destination: ObjectDestination::LibraryTop,
                    program: pl.clone(),
                },
                SeedCard {
                    card: CardId(3),
                    owner: P1,
                    destination: ObjectDestination::Battlefield { controller: P1 },
                    program: pro_red.clone(),
                },
                SeedCard {
                    card: CardId(4),
                    owner: P0,
                    destination: ObjectDestination::Hand,
                    program: red_bolt,
                },
                SeedCard {
                    card: CardId(5),
                    owner: P0,
                    destination: ObjectDestination::Hand,
                    program: pyroclasm.clone(),
                },
                SeedCard {
                    card: CardId(6),
                    owner: P0,
                    destination: ObjectDestination::Hand,
                    program: skullcrack,
                },
                SeedCard {
                    card: CardId(7),
                    owner: P0,
                    destination: ObjectDestination::Hand,
                    program: pyroclasm,
                },
            ],
            vec![CardId(3)],
            vec![FloatingMana {
                player: P0,
                mana_type: ManaType::Red,
                amount: 5.into(),
            }],
            20,
            TurnStart {
                number: 1,
                step: Step::PrecombatMain,
            },
            None,
        );

        // 1) Red targeted spell CANNOT target Protection from red (CR 702.16b).
        let pro_err = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&g, CardId(4)),
                    target: TargetRef::Object(find_card(&g, CardId(3))),
                    payment: spend(&[(ManaType::Red, 1)]),
                },
            })
            .expect_err("CR 702.16b: Red Bolt cannot target creature with Protection from red");
        assert!(
            matches!(pro_err, GameError::Effect(EffectError::IllegalTarget)),
            "CR 702.16b: expected IllegalTarget, got {pro_err:?}"
        );

        // 2) Pyroclasm damage is prevented by Protection from red (CR 702.16e) -> survives!
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g, CardId(5)),
                    payment: Some(spend(&[(ManaType::Red, 1)])),
                },
            })
            .expect("cast Pyroclasm 1")
            .into_state();
        g = resolve_stack(g);
        assert_eq!(
            zone_of(&g, CardId(3)),
            Some(ObjectZone::Battlefield),
            "CR 702.16e: Pyroclasm damage must be prevented by Protection from red"
        );

        // 3) With "Damage can't be prevented this turn" (CR 615.12), Pyroclasm kills the creature!
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g, CardId(6)),
                    payment: None,
                },
            })
            .expect("cast No Prevent")
            .into_state();
        g = resolve_stack(g);
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g, CardId(7)),
                    payment: Some(spend(&[(ManaType::Red, 1)])),
                },
            })
            .expect("cast Pyroclasm 2 under unpreventable")
            .into_state();
        g = resolve_stack(g);
        assert_eq!(
            zone_of(&g, CardId(3)),
            Some(ObjectZone::Graveyard(P1)),
            "CR 615.12 + 702.16e: unpreventable Pyroclasm MUST kill Protection from red creature"
        );

        // 4) Non-targeted, non-damage red edict STILL sacrifices a Protection from red creature!
        let mut g2 = build_ffa_game(
            &v,
            vec![P0, P1],
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: P0,
                    destination: ObjectDestination::LibraryTop,
                    program: pl.clone(),
                },
                SeedCard {
                    card: CardId(2),
                    owner: P1,
                    destination: ObjectDestination::LibraryTop,
                    program: pl,
                },
                SeedCard {
                    card: CardId(3),
                    owner: P1,
                    destination: ObjectDestination::Battlefield { controller: P1 },
                    program: pro_red,
                },
                SeedCard {
                    card: CardId(4),
                    owner: P0,
                    destination: ObjectDestination::Hand,
                    program: red_edict,
                },
            ],
            vec![CardId(3)],
            vec![FloatingMana {
                player: P0,
                mana_type: ManaType::Red,
                amount: 1.into(),
            }],
            20,
            TurnStart {
                number: 1,
                step: Step::PrecombatMain,
            },
            None,
        );
        g2 = g2
            .advance(GameInput {
                basis: g2.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g2, CardId(4)),
                    payment: Some(spend(&[(ManaType::Red, 1)])),
                },
            })
            .expect("cast Red Edict")
            .into_state();
        g2 = resolve_stack(g2);
        assert_eq!(
            zone_of(&g2, CardId(3)),
            Some(ObjectZone::Graveyard(P1)),
            "CR 702.16: Protection does NOT prevent non-targeted sacrifice edict"
        );
    });
}

/// 6. CR 510.1c / 702.19b / 702.19d (Trample + Deathtouch vs Indestructible; Double Strike
///    with blocker killed in First Strike step):
/// - 5/5 Trample + Deathtouch blocked by 4/4 Indestructible assigns 1 to blocker + 4 trample
///   to defending player (blocker survives).
/// - 3/3 Double Strike (NO Trample) kills 2/2 blocker in First Strike -> 0 damage in regular step.
/// - 3/3 Double Strike + Trample kills 2/2 blocker in First Strike (2 blocker + 1 trample), then
///   deals 3 trample in regular step (4 total to defending player).
#[test]
fn cr_510_1c_702_19_trample_deathtouch_indestructible_and_double_strike_blocked_empty() {
    with_large_stack(|| {
        let v = vocab();
        let pl = plains(&v);

        let dt_trample = compile_spec(
            &v,
            &CardSpec {
                name: "Venom Crusher",
                type_line: "Creature \u{2014} Giant",
                mana_cost: Some("{3}{B}{G}"),
                pt: Some(("5", "5")),
                oracle_text: "Haste, deathtouch, trample",
            },
        );
        let ind_blocker = compile_spec(
            &v,
            &CardSpec {
                name: "Darksteel Wall",
                type_line: "Creature \u{2014} Giant",
                mana_cost: Some("{4}"),
                pt: Some(("4", "4")),
                oracle_text: "Indestructible",
            },
        );

        // Case A: 5/5 Deathtouch + Trample blocked by 4/4 Indestructible -> 1 to blocker, 4 to P1!
        let mut ga = build_ffa_game(
            &v,
            vec![P0, P1],
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: P0,
                    destination: ObjectDestination::LibraryTop,
                    program: pl.clone(),
                },
                SeedCard {
                    card: CardId(2),
                    owner: P1,
                    destination: ObjectDestination::LibraryTop,
                    program: pl.clone(),
                },
                SeedCard {
                    card: CardId(3),
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: dt_trample,
                },
                SeedCard {
                    card: CardId(4),
                    owner: P1,
                    destination: ObjectDestination::Battlefield { controller: P1 },
                    program: ind_blocker,
                },
            ],
            vec![CardId(3), CardId(4)],
            vec![],
            20,
            TurnStart {
                number: 1,
                step: Step::BeginningCombat,
            },
            None,
        );
        let atk_id = find_card(&ga, CardId(3));
        let blk_id = find_card(&ga, CardId(4));
        while ga.pending_decision().is_none() {
            ga = pass_one(&ga);
        }
        let d1 = ga.pending_decision().unwrap();
        ga = ga
            .advance(GameInput {
                basis: ga.basis().clone(),
                actor: P0,
                command: GameCommand::Reply {
                    decision: d1.id(),
                    choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                        attacker: atk_id,
                        defender: P1,
                        defending_planeswalker: None,
                    }]),
                },
            })
            .expect("declare Venom Crusher")
            .into_state();
        while ga.pending_decision().is_none() {
            ga = pass_one(&ga);
        }
        let d2 = ga.pending_decision().unwrap();
        ga = ga
            .advance(GameInput {
                basis: ga.basis().clone(),
                actor: P1,
                command: GameCommand::Reply {
                    decision: d2.id(),
                    choice: DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                        blocker: blk_id,
                        attacker: atk_id,
                    }]),
                },
            })
            .expect("declare Darksteel Wall")
            .into_state();
        while ga.pending_decision().is_none() {
            ga = pass_one(&ga);
        }
        let d3 = ga.pending_decision().unwrap();
        ga = ga
            .advance(GameInput {
                basis: ga.basis().clone(),
                actor: P0,
                command: GameCommand::Reply {
                    decision: d3.id(),
                    choice: DecisionReply::AssignCombatDamage(vec![
                        CombatDamageAssignment {
                            source: atk_id,
                            target: DamageRecipient::Creature(blk_id),
                            amount: 1.into(),
                        },
                        CombatDamageAssignment {
                            source: atk_id,
                            target: DamageRecipient::Player(P1),
                            amount: 4.into(),
                        },
                    ]),
                },
            })
            .expect("CR 702.19b + 702.2c: assign 1 lethal (deathtouch) to 4/4 indestructible + 4 trample to P1")
            .into_state();
        ga = pass_to_step(ga, 1, Step::PostcombatMain);
        assert_eq!(
            ga.execution().life_total(P1).cloned(),
            Some(16.into()),
            "P1 takes 4 trample damage (20 -> 16)"
        );
        assert_eq!(
            zone_of(&ga, CardId(4)),
            Some(ObjectZone::Battlefield),
            "4/4 Indestructible blocker survives 1 deathtouch damage"
        );

        // Case B: Double Strike (without vs with Trample) killing a 2/2 blocker in First Strike.
        for has_trample in [false, true] {
            let text = if has_trample {
                "Haste, double strike, trample"
            } else {
                "Haste, double strike"
            };
            let striker = compile_spec(
                &v,
                &CardSpec {
                    name: "Twin Striker",
                    type_line: "Creature \u{2014} Knight",
                    mana_cost: Some("{2}{W}"),
                    pt: Some(("3", "3")),
                    oracle_text: text,
                },
            );
            let mut gb = build_ffa_game(
                &v,
                vec![P0, P1],
                vec![
                    SeedCard {
                        card: CardId(1),
                        owner: P0,
                        destination: ObjectDestination::LibraryTop,
                        program: pl.clone(),
                    },
                    SeedCard {
                        card: CardId(2),
                        owner: P1,
                        destination: ObjectDestination::LibraryTop,
                        program: pl.clone(),
                    },
                    SeedCard {
                        card: CardId(3),
                        owner: P0,
                        destination: ObjectDestination::Battlefield { controller: P0 },
                        program: striker,
                    },
                    SeedCard {
                        card: CardId(4),
                        owner: P1,
                        destination: ObjectDestination::Battlefield { controller: P1 },
                        program: bear(&v, "Chump Bear"),
                    },
                ],
                vec![CardId(3), CardId(4)],
                vec![],
                20,
                TurnStart {
                    number: 1,
                    step: Step::BeginningCombat,
                },
                None,
            );
            let a_id = find_card(&gb, CardId(3));
            let b_id = find_card(&gb, CardId(4));
            while gb.pending_decision().is_none() {
                gb = pass_one(&gb);
            }
            let dec = gb.pending_decision().unwrap();
            gb = gb
                .advance(GameInput {
                    basis: gb.basis().clone(),
                    actor: P0,
                    command: GameCommand::Reply {
                        decision: dec.id(),
                        choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                            attacker: a_id,
                            defender: P1,
                            defending_planeswalker: None,
                        }]),
                    },
                })
                .unwrap()
                .into_state();
            while gb.pending_decision().is_none() {
                gb = pass_one(&gb);
            }
            let dec = gb.pending_decision().unwrap();
            gb = gb
                .advance(GameInput {
                    basis: gb.basis().clone(),
                    actor: P1,
                    command: GameCommand::Reply {
                        decision: dec.id(),
                        choice: DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                            blocker: b_id,
                            attacker: a_id,
                        }]),
                    },
                })
                .unwrap()
                .into_state();
            // Advance through both First Strike and Regular Combat Damage steps to PostcombatMain.
            for _ in 0..80 {
                if gb
                    .turn()
                    .is_some_and(|t| t.position().step == Step::PostcombatMain)
                {
                    break;
                }
                if let Some(dec) = gb.pending_decision() {
                    let id = dec.id();
                    let actor = dec.chooser();
                    if matches!(
                        dec.frame(),
                        RuleFrame::Combat(CombatDecision::DamageAssignments(_))
                    ) {
                        // First strike with trample: 2 lethal to bear + 1 trample to P1!
                        gb = gb
                            .advance(GameInput {
                                basis: gb.basis().clone(),
                                actor,
                                command: GameCommand::Reply {
                                    decision: id,
                                    choice: DecisionReply::AssignCombatDamage(vec![
                                        CombatDamageAssignment {
                                            source: a_id,
                                            target: DamageRecipient::Creature(b_id),
                                            amount: 2.into(),
                                        },
                                        CombatDamageAssignment {
                                            source: a_id,
                                            target: DamageRecipient::Player(P1),
                                            amount: 1.into(),
                                        },
                                    ]),
                                },
                            })
                            .expect("assign first-strike trample damage")
                            .into_state();
                        continue;
                    }
                    panic!("unexpected combat decision: {:?}", dec.frame());
                }
                gb = pass_one(&gb);
            }
            assert_eq!(zone_of(&gb, CardId(4)), Some(ObjectZone::Graveyard(P1)));
            if has_trample {
                assert_eq!(
                    gb.execution().life_total(P1).cloned(),
                    Some(16.into()),
                    "CR 702.19d: 3/3 Double Strike + Trample deals 1 (first strike) + 3 (regular) = 4 total (20 -> 16)"
                );
            } else {
                assert_eq!(
                    gb.execution().life_total(P1).cloned(),
                    Some(20.into()),
                    "CR 510.1c: 3/3 Double Strike WITHOUT Trample stays blocked and deals 0 to P1 in regular step"
                );
            }
        }
    });
}

/// 7. CR 707.2 & CR 707.10:
/// - Clone copies ONLY copiable values (not +1/+1 counters or Giant Growth continuous pump).
/// - Copying an X spell on the stack preserves X and does NOT trigger "Whenever you cast" triggers.
#[test]
fn cr_707_2_707_10_clone_copiable_values_and_fork_x_spell_no_cast_trigger() {
    with_large_stack(|| {
        let v = vocab();
        let pl = plains(&v);

        let clone_card = compile_spec(
            &v,
            &CardSpec {
                name: "Free Clone",
                type_line: "Creature \u{2014} Human",
                mana_cost: Some("{0}"),
                pt: Some(("0", "0")),
                oracle_text: "You may have this creature enter as a copy of any creature on the battlefield.",
            },
        );
        let pump_and_counter = compile_spec(
            &v,
            &CardSpec {
                name: "Pump and Counter",
                type_line: "Instant",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Put two +1/+1 counters on target creature. It gets +3/+3 until end of turn.",
            },
        );
        let cast_watcher = compile_spec(
            &v,
            &CardSpec {
                name: "Spellcast Lifegain",
                type_line: "Enchantment",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Whenever you cast an instant or sorcery spell, you gain 1 life.",
            },
        );
        let x_drain = compile_spec(
            &v,
            &CardSpec {
                name: "X Life Drain",
                type_line: "Instant",
                mana_cost: Some("{X}"),
                pt: None,
                oracle_text: "Target opponent loses X life.",
            },
        );
        let fork = compile_spec(
            &v,
            &CardSpec {
                name: "Free Fork",
                type_line: "Instant",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Copy target instant or sorcery spell.",
            },
        );

        let mut g = build_ffa_game(
            &v,
            vec![P0, P1],
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: P0,
                    destination: ObjectDestination::LibraryTop,
                    program: pl.clone(),
                },
                SeedCard {
                    card: CardId(2),
                    owner: P1,
                    destination: ObjectDestination::LibraryTop,
                    program: pl,
                },
                SeedCard {
                    card: CardId(3),
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: bear(&v, "Buffed Bear"),
                },
                SeedCard {
                    card: CardId(4),
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: cast_watcher,
                },
                SeedCard {
                    card: CardId(5),
                    owner: P0,
                    destination: ObjectDestination::Hand,
                    program: pump_and_counter,
                },
                SeedCard {
                    card: CardId(6),
                    owner: P0,
                    destination: ObjectDestination::Hand,
                    program: clone_card,
                },
                SeedCard {
                    card: CardId(7),
                    owner: P0,
                    destination: ObjectDestination::Hand,
                    program: x_drain,
                },
                SeedCard {
                    card: CardId(8),
                    owner: P0,
                    destination: ObjectDestination::Hand,
                    program: fork,
                },
            ],
            vec![CardId(3), CardId(4)],
            vec![FloatingMana {
                player: P0,
                mana_type: ManaType::Colourless,
                amount: 4.into(),
            }],
            20,
            TurnStart {
                number: 1,
                step: Step::PrecombatMain,
            },
            None,
        );

        // Case A: Buff Bear to 7/7 (2/2 + two +1/+1 counters + +3/+3), then Clone it -> Clone is 2/2!
        let bear_id = find_card(&g, CardId(3));
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&g, CardId(5)),
                    target: TargetRef::Object(bear_id),
                    payment: spend(&[]),
                },
            })
            .expect("cast pump_and_counter")
            .into_state();
        g = resolve_stack(g);
        let eval_before = g.execution().evaluated_characteristics().unwrap();
        assert_eq!(
            eval_before
                .get(bear_id)
                .and_then(|o| o.power_toughness.as_ref())
                .unwrap()
                .derived
                .power,
            7.into()
        );
        // Life after casting pump_and_counter (1 instant cast -> 20 + 1 = 21).
        assert_eq!(g.execution().life_total(P0).cloned(), Some(21.into()));

        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g, CardId(6)),
                    payment: None,
                },
            })
            .expect("cast Clone")
            .into_state();
        while g.pending_decision().is_none() {
            g = pass_one(&g);
        }
        let dec = g.pending_decision().unwrap();
        assert!(matches!(
            dec.frame(),
            RuleFrame::ZoneReplacement(frame)
                if matches!(frame.request(), ZoneReplacementRequest::EntryCopy { .. })
        ));
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::Reply {
                    decision: dec.id(),
                    choice: DecisionReply::ZoneReplacement(ZoneReplacementReply::EntryCopy(Some(
                        bear_id,
                    ))),
                },
            })
            .expect("Clone enters as copy of Buffed Bear")
            .into_state();
        let eval_after = g.execution().evaluated_characteristics().unwrap();
        let clone_pt = eval_after
            .get(find_card(&g, CardId(6)))
            .and_then(|o| o.power_toughness.as_ref())
            .expect("Clone P/T");
        assert_eq!(
            clone_pt.derived.power,
            2.into(),
            "CR 707.2: Clone must copy printed 2/2, NOT +1/+1 counters or +3/+3 pump"
        );
        assert_eq!(clone_pt.derived.toughness, 2.into());

        // Case B: Cast X Life Drain with X = 4, copy with Fork -> P1 loses 8 life, P0 gains +2 life
        // (1 for X Life Drain + 1 for Fork, NOT +3 for the SpellCopy!).
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastWithResources {
                    spell: find_card(&g, CardId(7)),
                    target: Some(TargetRef::Player(P1)),
                    payment: spellwake_engine::mana::CastingPayment {
                        chosen_x: Some(4.into()),
                        mana: Some(spend(&[(ManaType::Colourless, 4)])),
                        ..spellwake_engine::mana::CastingPayment::default()
                    },
                },
            })
            .expect("cast X Life Drain with X=4")
            .into_state();
        let drain_entry = g
            .execution()
            .window()
            .entries()
            .iter()
            .find(|e| {
                matches!(
                    e.kind(),
                    spellwake_engine::stack_window::StackKind::CardSpell(_)
                )
            })
            .unwrap()
            .id();
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&g, CardId(8)),
                    target: TargetRef::Stack(drain_entry),
                    payment: spend(&[]),
                },
            })
            .expect("cast Free Fork targeting X Life Drain")
            .into_state();
        // Resolve stack (retaining copy's target when prompted).
        for _ in 0..32 {
            if let Some(dec) = g.pending_decision() {
                let id = dec.id();
                let actor = dec.chooser();
                g = g
                    .advance(GameInput {
                        basis: g.basis().clone(),
                        actor,
                        command: GameCommand::Reply {
                            decision: id,
                            choice: DecisionReply::CopyTargets(CopyTargetChoice::Retain),
                        },
                    })
                    .expect("retain copy target")
                    .into_state();
                continue;
            }
            if g.execution().window().entries().is_empty() {
                break;
            }
            g = pass_one(&g);
        }
        assert_eq!(
            g.execution().life_total(P1).cloned(),
            Some(12.into()),
            "CR 707.10: original (X=4) + copy (X=4) must drain 8 life total (20 -> 12)"
        );
        assert_eq!(
            g.execution().life_total(P0).cloned(),
            Some(23.into()),
            "CR 707.10: SpellCopy MUST NOT trigger 'Whenever you cast' (21 + 1 for drain + 1 for Fork = 23, not 24)"
        );
    });
}

/// 8. CR 616.1: Affected player chooses ordering of competing damage replacement effects
///    (Furnace of Rath x2 vs Torbran +2 -> `(1*2)+2 = 4` vs `(1+2)*2 = 6`).
#[test]
fn cr_616_1_competing_damage_replacement_ordering_by_affected_player() {
    with_large_stack(|| {
        let v = vocab();
        let pl = plains(&v);

        let furnace = compile_spec(
            &v,
            &CardSpec {
                name: "Furnace Double",
                type_line: "Enchantment",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "If a source would deal damage to a permanent or player, it deals double that damage to that permanent or player instead.",
            },
        );
        let torbran_like = compile_spec(
            &v,
            &CardSpec {
                name: "Red Boost Two",
                type_line: "Enchantment",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "If a red source you control would deal damage to an opponent or a permanent an opponent controls, it deals that much damage plus 2 instead.",
            },
        );
        let red_ping = compile_spec(
            &v,
            &CardSpec {
                name: "Red Spark",
                type_line: "Instant",
                mana_cost: Some("{R}"),
                pt: None,
                oracle_text: "Red Spark deals 1 damage to target player.",
            },
        );

        let mut observed_life_totals = BTreeSet::new();
        for pick_idx in [0usize, 1usize] {
            let mut g = build_ffa_game(
                &v,
                vec![P0, P1],
                vec![
                    SeedCard {
                        card: CardId(1),
                        owner: P0,
                        destination: ObjectDestination::LibraryTop,
                        program: pl.clone(),
                    },
                    SeedCard {
                        card: CardId(2),
                        owner: P1,
                        destination: ObjectDestination::LibraryTop,
                        program: pl.clone(),
                    },
                    SeedCard {
                        card: CardId(3),
                        owner: P0,
                        destination: ObjectDestination::Battlefield { controller: P0 },
                        program: furnace.clone(),
                    },
                    SeedCard {
                        card: CardId(4),
                        owner: P0,
                        destination: ObjectDestination::Battlefield { controller: P0 },
                        program: torbran_like.clone(),
                    },
                    SeedCard {
                        card: CardId(5),
                        owner: P0,
                        destination: ObjectDestination::Hand,
                        program: red_ping.clone(),
                    },
                ],
                vec![CardId(3), CardId(4)],
                vec![FloatingMana {
                    player: P0,
                    mana_type: ManaType::Red,
                    amount: 1.into(),
                }],
                20,
                TurnStart {
                    number: 1,
                    step: Step::PrecombatMain,
                },
                None,
            );
            g = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor: P0,
                    command: GameCommand::CastPaid {
                        spell: find_card(&g, CardId(5)),
                        target: TargetRef::Player(P1),
                        payment: spend(&[(ManaType::Red, 1)]),
                    },
                })
                .expect("cast Red Spark")
                .into_state();
            while g.pending_decision().is_none() {
                g = pass_one(&g);
            }
            let dec = g
                .pending_decision()
                .expect("CR 616.1 damage replacement choice");
            assert_eq!(
                dec.chooser(),
                P1,
                "CR 616.1: the affected player (P1, NOT P0) MUST choose damage replacement order"
            );
            let app = match dec.frame() {
                RuleFrame::Damage(DamageDecision::Order(frame)) => {
                    assert_eq!(frame.applications().len(), 2);
                    frame.applications()[pick_idx]
                }
                other => panic!("expected DamageDecision::Order, got {other:?}"),
            };
            g = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor: P1,
                    command: GameCommand::Reply {
                        decision: dec.id(),
                        choice: DecisionReply::DamageOrder(app),
                    },
                })
                .expect("P1 chooses replacement order")
                .into_state();
            let life = g.execution().life_total(P1).cloned().unwrap();
            observed_life_totals.insert(life);
        }
        assert_eq!(
            observed_life_totals,
            BTreeSet::from([14.into(), 16.into()]),
            "CR 616.1: the two orderings MUST produce 14 life ((1+2)*2=6 dmg) and 16 life ((1*2)+2=4 dmg)"
        );
    });
}

/// 9. CR 800.4a + CR 800.4j: Active player leaves a 3-player game during their own PrecombatMain.
/// - Banishing Light's one-shot return immediately returns P2's exiled creature to P2's control.
/// - P1's creature stolen by P0's control-change effect returns to P1's control.
/// - P0's continued turn advances cleanly through Combat & Cleanup into Turn 2 (P1's turn)
///   with zero `Combat(InvalidContext)` errors!
#[test]
fn cr_800_4a_4j_active_player_departure_returns_stolen_and_banishing_light_and_finishes_turn() {
    with_large_stack(|| {
        let v = vocab();
        let pl = plains(&v);

        let banishing_light = compile_spec(
            &v,
            &CardSpec {
                name: "Banishing Light Free",
                type_line: "Enchantment",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "When this enchantment enters, exile target nonland permanent an opponent controls until this enchantment leaves the battlefield.",
            },
        );
        let control_magic = compile_spec(
            &v,
            &CardSpec {
                name: "Steal Creature Free",
                type_line: "Sorcery",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Gain control of target creature.",
            },
        );

        let mut cards = Vec::new();
        let mut cid = 1u64;
        for seat in [P0, P1, P2] {
            for _ in 0..4 {
                cards.push(SeedCard {
                    card: CardId(cid),
                    owner: seat,
                    destination: ObjectDestination::LibraryTop,
                    program: pl.clone(),
                });
                cid += 1;
            }
        }
        let p1_bear_c = CardId(cid);
        cid += 1;
        let p2_bear_c = CardId(cid);
        cid += 1;
        let steal_c = CardId(cid);
        cid += 1;
        let blight_c = CardId(cid);
        cards.extend([
            SeedCard {
                card: p1_bear_c,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: bear(&v, "P1 Bear"),
            },
            SeedCard {
                card: p2_bear_c,
                owner: P2,
                destination: ObjectDestination::Battlefield { controller: P2 },
                program: bear(&v, "P2 Bear"),
            },
            SeedCard {
                card: steal_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: control_magic,
            },
            SeedCard {
                card: blight_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: banishing_light,
            },
        ]);

        let mut g = build_ffa_game(
            &v,
            vec![P0, P1, P2],
            cards,
            vec![p1_bear_c, p2_bear_c],
            vec![],
            40,
            TurnStart {
                number: 1,
                step: Step::PrecombatMain,
            },
            None,
        );

        // P0 steals P1's bear via control-change effect.
        let p1_b = find_card(&g, p1_bear_c);
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&g, steal_c),
                    target: TargetRef::Object(p1_b),
                    payment: spend(&[]),
                },
            })
            .expect("P0 steals P1's bear")
            .into_state();
        g = resolve_stack(g);
        assert_eq!(
            g.execution()
                .evaluated_characteristics()
                .unwrap()
                .get(find_card(&g, p1_bear_c))
                .and_then(|o| o.controller),
            Some(P0)
        );

        // P0 casts Banishing Light exiling P2's bear.
        let p2_b = find_card(&g, p2_bear_c);
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g, blight_c),
                    payment: None,
                },
            })
            .expect("P0 casts Banishing Light")
            .into_state();
        while g.pending_decision().is_none() {
            g = pass_one(&g);
        }
        let dec = g.pending_decision().expect("Banishing Light ETB target");
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::Reply {
                    decision: dec.id(),
                    choice: DecisionReply::TriggerTarget(TargetRef::Object(p2_b)),
                },
            })
            .expect("target P2's bear")
            .into_state();
        g = resolve_stack(g);
        assert_eq!(zone_of(&g, p2_bear_c), Some(ObjectZone::Exile));

        // Now active player P0 concedes during their own PrecombatMain (CR 800.4a + CR 800.4j)!
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::Concede,
            })
            .expect("P0 leaves game during own turn")
            .into_state();

        // CR 800.4a: P2's exiled bear immediately returns, and P1 regains control of P1's bear!
        assert_eq!(
            zone_of(&g, p2_bear_c),
            Some(ObjectZone::Battlefield),
            "CR 800.4a / 610.3: Banishing Light leaving with P0 must immediately return P2's bear"
        );
        assert_eq!(
            g.execution()
                .evaluated_characteristics()
                .unwrap()
                .get(find_card(&g, p1_bear_c))
                .and_then(|o| o.controller),
            Some(P1),
            "CR 800.4a: P0's control-change effect ends, returning P1's bear to P1"
        );

        // CR 800.4j: P0's continued turn MUST stay on Turn 1 with P0 still recorded as the
        // departed active player (absent from live participants) and priority passing in turn
        // order (P1 -> P2) through Turn 1's End Step before Turn 2 begins with P1!
        assert_eq!(g.turn().unwrap().position().number, 1);
        assert_eq!(g.execution().window().active_player(), P0);
        assert!(
            !g.execution().window().participants().contains(&P0),
            "CR 800.4a: departed P0 must be absent from live participants"
        );
        assert_eq!(
            g.execution().window().priority_holders(),
            vec![P1],
            "CR 800.4j: priority must immediately pass to next living seat P1"
        );

        g = pass_to_step(g, 1, Step::End);
        assert_eq!(g.turn().unwrap().position().number, 1);
        assert_eq!(g.turn().unwrap().position().step, Step::End);
        assert_eq!(
            g.execution().window().active_player(),
            P0,
            "CR 800.4j: Turn 1 End Step must still belong to departed active player P0"
        );
        assert!(!g.execution().window().participants().contains(&P0));
        assert_eq!(
            g.execution().window().priority_holders(),
            vec![P1],
            "CR 800.4j: P1 holds priority first in departed P0's Turn 1 End Step"
        );
        g = pass_one(&g);
        assert_eq!(
            g.execution().window().priority_holders(),
            vec![P2],
            "CR 800.4j: priority passes from P1 to P2 in Turn 1 End Step"
        );

        g = pass_to_step(g, 2, Step::PrecombatMain);
        assert_eq!(g.execution().window().active_player(), P1);
    });
}

/// 10. CR 801 (Range of Influence = 1) + CR 805 / 810 (Two-Headed Giant FAQ):
/// - CR 801.10-801.11: In 4p FFA with RoI = 1, P0's Wrath ("Destroy all creatures") and
///   "Each opponent loses 3 life" affect P1 & P3 (distance 1) and leave P2 (distance 2) untouched!
/// - 2HG FAQ + CR 810.9: "Each opponent loses 2 life" drains Team 1 for 4 shared life (30 -> 26),
///   and 2HG poison loss threshold is 15 (10 poison survives, 15 poison loses).
#[test]
fn cr_801_805_810_multiplayer_roi_and_2hg_faq_ground_truth() {
    with_large_stack(|| {
        let v = vocab();
        let pl = plains(&v);

        let wrath = compile_spec(
            &v,
            &CardSpec {
                name: "Free Wrath",
                type_line: "Sorcery",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Destroy all creatures.",
            },
        );
        let each_player_drain = compile_spec(
            &v,
            &CardSpec {
                name: "Free Global Drain",
                type_line: "Instant",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Each player loses 2 life.",
            },
        );
        let no_life_gain = compile_spec(
            &v,
            &CardSpec {
                name: "Free Erebos Lock",
                type_line: "Enchantment",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Players can't gain life.",
            },
        );
        let gain_three = compile_spec(
            &v,
            &CardSpec {
                name: "Free Salve",
                type_line: "Instant",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "You gain 3 life.",
            },
        );
        let count_creatures_cda = compile_spec(
            &v,
            &CardSpec {
                name: "RoI Creature Counter",
                type_line: "Creature \u{2014} Human",
                mana_cost: Some("{0}"),
                pt: Some(("*", "*")),
                oracle_text: "RoI Creature Counter's power and toughness are each equal to the number of creatures on the battlefield.",
            },
        );
        let battle_card = *compile_custom_card(
            &CustomCardCompileInput {
                layout: "transform".to_owned(),
                rarity: "rare".to_owned(),
                faces: vec![
                    CustomCardFaceRules {
                        name: "Distant Siege".to_owned(),
                        mana_cost: Some("{0}".to_owned()),
                        type_line: "Battle \u{2014} Siege".to_owned(),
                        oracle_text: String::new(),
                        power: None,
                        toughness: None,
                        loyalty: None,
                        defense: Some("5".to_owned()),
                        color_indicator: None,
                    },
                    CustomCardFaceRules {
                        name: "Siege Champion".to_owned(),
                        mana_cost: None,
                        type_line: "Creature \u{2014} Human".to_owned(),
                        oracle_text: String::new(),
                        power: Some("3".to_owned()),
                        toughness: Some("3".to_owned()),
                        loyalty: None,
                        defense: None,
                        color_indicator: Some(vec!["W".to_owned()]),
                    },
                ],
                set_plugin: None,
            },
            &v,
        )
        .program
        .expect("compile Distant Siege");
        let life_doubler = compile_spec(
            &v,
            &CardSpec {
                name: "Free Global Life Suppressor",
                type_line: "Enchantment",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "If a player would gain life, that player gains no life instead.",
            },
        );
        let dies_watcher = compile_spec(
            &v,
            &CardSpec {
                name: "Free Dies Watcher",
                type_line: "Enchantment",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Whenever a creature dies, you lose 1 life.",
            },
        );
        let destroy_creature = compile_spec(
            &v,
            &CardSpec {
                name: "Free Murder",
                type_line: "Instant",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Destroy target creature.",
            },
        );
        let destroy_enchantment = compile_spec(
            &v,
            &CardSpec {
                name: "Free Demystify",
                type_line: "Instant",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Destroy target enchantment.",
            },
        );
        let destroy_opp_perm = compile_spec(
            &v,
            &CardSpec {
                name: "Free Opp Vindicate",
                type_line: "Instant",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Destroy target permanent an opponent controls.",
            },
        );
        let drain_two = compile_spec(
            &v,
            &CardSpec {
                name: "Free Double Syphon",
                type_line: "Sorcery",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Each opponent loses 2 life.",
            },
        );
        let poison_ten = compile_spec(
            &v,
            &CardSpec {
                name: "Infect Ten",
                type_line: "Sorcery",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Target opponent gets ten poison counters.",
            },
        );
        let poison_four = compile_spec(
            &v,
            &CardSpec {
                name: "Infect Four",
                type_line: "Sorcery",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Target opponent gets four poison counters.",
            },
        );
        let poison_one = compile_spec(
            &v,
            &CardSpec {
                name: "Infect One",
                type_line: "Sorcery",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Target opponent gets a poison counter.",
            },
        );

        // Part A: 4p FFA with Range of Influence = 1 (CR 801.2c, 801.2d, 801.10, 801.11).
        let mut cards = Vec::new();
        let mut cid = 1u64;
        for seat in [P0, P1, P2, P3] {
            for _ in 0..4 {
                cards.push(SeedCard {
                    card: CardId(cid),
                    owner: seat,
                    destination: ObjectDestination::LibraryTop,
                    program: pl.clone(),
                });
                cid += 1;
            }
        }
        let b0 = CardId(cid);
        cid += 1;
        let b1 = CardId(cid);
        cid += 1;
        let b2 = CardId(cid);
        cid += 1;
        let b2_extra = CardId(cid);
        cid += 1;
        let b3 = CardId(cid);
        cid += 1;
        let cda_c = CardId(cid);
        cid += 1;
        let lock_c = CardId(cid);
        cid += 1;
        let doubler_c = CardId(cid);
        cid += 1;
        let dies_watcher_c = CardId(cid);
        cid += 1;
        let battle_c = CardId(cid);
        cid += 1;
        let wrath_c = CardId(cid);
        cid += 1;
        let ep_drain1_c = CardId(cid);
        cid += 1;
        let ep_drain2_c = CardId(cid);
        cid += 1;
        let ep_drain3_c = CardId(cid);
        cid += 1;
        let p1_salve_c = CardId(cid);
        cid += 1;
        let p1_salve2_c = CardId(cid);
        cid += 1;
        let p2_salve_c = CardId(cid);
        cid += 1;
        let p2_salve2_c = CardId(cid);
        cid += 1;
        let disenchant_c = CardId(cid);
        cid += 1;
        let p2_murder_c = CardId(cid);
        cid += 1;
        let vind1_c = CardId(cid);
        cid += 1;
        let vind2_c = CardId(cid);
        cid += 1;
        let humility_c = CardId(cid);
        let humility = compile_spec(
            &v,
            &CardSpec {
                name: "RoI Humility",
                type_line: "Enchantment",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "All creatures lose all abilities and have base power and toughness 1/1.",
            },
        );
        cards.extend([
            SeedCard {
                card: b0,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: bear(&v, "P0 Bear"),
            },
            SeedCard {
                card: b1,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: bear(&v, "P1 Bear"),
            },
            SeedCard {
                card: b2,
                owner: P2,
                destination: ObjectDestination::Battlefield { controller: P2 },
                program: bear(&v, "P2 Bear"),
            },
            SeedCard {
                card: b2_extra,
                owner: P2,
                destination: ObjectDestination::Battlefield { controller: P2 },
                program: bear(&v, "P2 Extra Bear"),
            },
            SeedCard {
                card: b3,
                owner: P3,
                destination: ObjectDestination::Battlefield { controller: P3 },
                program: bear(&v, "P3 Bear"),
            },
            SeedCard {
                card: cda_c,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: count_creatures_cda,
            },
            SeedCard {
                card: lock_c,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: no_life_gain,
            },
            SeedCard {
                card: doubler_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: life_doubler,
            },
            SeedCard {
                card: dies_watcher_c,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: dies_watcher,
            },
            SeedCard {
                card: battle_c,
                owner: P2,
                destination: ObjectDestination::Battlefield { controller: P2 },
                program: battle_card,
            },
            SeedCard {
                card: humility_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: humility,
            },
            SeedCard {
                card: wrath_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: wrath,
            },
            SeedCard {
                card: ep_drain1_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: each_player_drain.clone(),
            },
            SeedCard {
                card: ep_drain2_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: each_player_drain.clone(),
            },
            SeedCard {
                card: ep_drain3_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: each_player_drain,
            },
            SeedCard {
                card: p1_salve_c,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: gain_three.clone(),
            },
            SeedCard {
                card: p1_salve2_c,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: gain_three.clone(),
            },
            SeedCard {
                card: p2_salve_c,
                owner: P2,
                destination: ObjectDestination::Hand,
                program: gain_three.clone(),
            },
            SeedCard {
                card: p2_salve2_c,
                owner: P2,
                destination: ObjectDestination::Hand,
                program: gain_three,
            },
            SeedCard {
                card: disenchant_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: destroy_enchantment,
            },
            SeedCard {
                card: p2_murder_c,
                owner: P2,
                destination: ObjectDestination::Hand,
                program: destroy_creature,
            },
            SeedCard {
                card: vind1_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: destroy_opp_perm.clone(),
            },
            SeedCard {
                card: vind2_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: destroy_opp_perm,
            },
        ]);
        let names = Arc::new(NameRules::literal_names());
        let mut seed = GameSeed::with_uniform_life(
            vec![P0, P1, P2, P3],
            P0,
            cards,
            vec![
                b0,
                b1,
                b2,
                b2_extra,
                b3,
                cda_c,
                lock_c,
                dies_watcher_c,
                battle_c,
            ],
            vec![],
            40.into(),
            CombatRules::UnrestrictedFreeForAll,
            Arc::clone(&v),
            Arc::clone(&names),
        );
        seed.range_of_influence = Some(1);
        let context = GameContext::new(
            "wotc-cr-roi".into(),
            v.rules_revision().into(),
            "0000000000000000000000000000000000000000000000000000000000000000".into(),
            "wotc-cr".into(),
            "commander".into(),
            v.id(),
            names.id(),
        )
        .expect("context");
        let mut ga = GameState::initialize_scheduled_with_setup(
            GameId(93010u64.into()),
            context,
            seed,
            TurnStart {
                number: 1,
                step: Step::PrecombatMain,
            },
            |state| {
                // CR 801.2d: Battle controlled by P2 (distance 2) with protector P1 (distance 1).
                let battle_id = state
                    .execution()
                    .window()
                    .cards()
                    .current_identity(battle_c)
                    .expect("battle id");
                state.seed_permanent_counter(battle_id, CounterKind::Defense, 5.into())?;
                state.seed_battle_protector(battle_id, P1)?;
                Ok(())
            },
        )
        .expect("init roi")
        .into_state();

        // 1) CR 801.11 distance-sensitive count: 5 total creatures exist (b0, b1, b2, b3, cda_c),
        //    but b2 is controlled by P2 (distance 2, out of P0's RoI) -> cda_c MUST be 4/4 (not 5/5)!
        let eval_cda = ga.execution().evaluated_characteristics().unwrap();
        assert_eq!(
            eval_cda
                .get(find_card(&ga, cda_c))
                .and_then(|o| o.power_toughness.as_ref())
                .unwrap()
                .derived
                .power,
            4.into(),
            "CR 801.11: CDA creature count must see 4 in-range creatures (b0, b1, b3, cda_c) and exclude distant P2's bear"
        );

        // 2) CR 801.2d Battle protector: P0 CANNOT target P2's Bear (distance 2),
        //    but CAN target P2's Battle whose protector is P1 (distance 1)!
        let b2_err = ga
            .advance(GameInput {
                basis: ga.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&ga, vind1_c),
                    target: TargetRef::Object(find_card(&ga, b2)),
                    payment: spend(&[]),
                },
            })
            .expect_err("CR 801.7: P0 cannot target distant P2's Bear");
        assert!(matches!(
            b2_err,
            GameError::Effect(EffectError::IllegalTarget)
        ));
        ga = ga
            .advance(GameInput {
                basis: ga.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&ga, vind2_c),
                    target: TargetRef::Object(find_card(&ga, battle_c)),
                    payment: spend(&[]),
                },
            })
            .expect(
                "CR 801.2d: Battle controlled by P2 with in-range protector P1 IS targetable by P0",
            )
            .into_state();
        ga = resolve_stack(ga);
        assert_eq!(zone_of(&ga, battle_c), Some(ObjectZone::Graveyard(P2)));

        // 3) CR 801.10/801.11 Global "Players can't gain life" controlled by P0:
        //    P1 (in RoI) CANNOT gain life, while P2 (outside RoI) CAN still gain life!
        ga = pass_one(&ga); // P0 -> P1
        ga = ga
            .advance(GameInput {
                basis: ga.basis().clone(),
                actor: P1,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&ga, p1_salve_c),
                    payment: None,
                },
            })
            .expect("P1 casts Salve")
            .into_state();
        ga = resolve_stack(ga);
        assert_eq!(
            ga.execution().life_total(P1).cloned(),
            Some(40.into()),
            "CR 801.11: P1 (in P0's RoI) is blocked by P0's 'Players can't gain life'"
        );
        ga = pass_one(&ga); // P0 -> P1
        ga = pass_one(&ga); // P1 -> P2
        ga = ga
            .advance(GameInput {
                basis: ga.basis().clone(),
                actor: P2,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&ga, p2_salve_c),
                    payment: None,
                },
            })
            .expect("P2 casts Salve")
            .into_state();
        ga = resolve_stack(ga);
        assert_eq!(
            ga.execution().life_total(P2).cloned(),
            Some(43.into()),
            "CR 801.10/801.11: P2 (outside P0's RoI) MUST gain 3 life while only P0's prohibition ('Players can't gain life') is on the battlefield"
        );
        // 3a2) Now remove the prohibition (`lock_c`) and cast the `AnyParticipant` life-gain
        //      replacement (`doubler_c`) alone so neither masks the other!
        ga = ga
            .advance(GameInput {
                basis: ga.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&ga, disenchant_c),
                    target: TargetRef::Object(find_card(&ga, lock_c)),
                    payment: spend(&[]),
                },
            })
            .expect("P0 destroys own Players-cant-gain-life lock")
            .into_state();
        ga = resolve_stack(ga);
        assert_eq!(zone_of(&ga, lock_c), Some(ObjectZone::Graveyard(P0)));
        ga = ga
            .advance(GameInput {
                basis: ga.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&ga, doubler_c),
                    payment: None,
                },
            })
            .expect("P0 casts AnyParticipant life-gain replacement alone")
            .into_state();
        ga = resolve_stack(ga);
        assert_eq!(zone_of(&ga, doubler_c), Some(ObjectZone::Battlefield));
        ga = pass_one(&ga); // P0 -> P1
        ga = ga
            .advance(GameInput {
                basis: ga.basis().clone(),
                actor: P1,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&ga, p1_salve2_c),
                    payment: None,
                },
            })
            .expect("P1 casts second Salve under replacement alone")
            .into_state();
        ga = resolve_stack(ga);
        assert_eq!(
            ga.execution().life_total(P1).cloned(),
            Some(40.into()),
            "CR 801.10: P1 (in P0's RoI) MUST be suppressed by P0's AnyParticipant life-gain replacement alone"
        );
        ga = pass_one(&ga); // P0 -> P1
        ga = pass_one(&ga); // P1 -> P2
        ga = ga
            .advance(GameInput {
                basis: ga.basis().clone(),
                actor: P2,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&ga, p2_salve2_c),
                    payment: None,
                },
            })
            .expect("P2 casts second Salve under replacement alone")
            .into_state();
        ga = resolve_stack(ga);
        assert_eq!(
            ga.execution().life_total(P2).cloned(),
            Some(46.into()),
            "CR 801.10: P2 (outside P0's RoI) MUST still gain 3 life (43 -> 46) despite P0's AnyParticipant life-gain replacement"
        );
        // 3b) CR 801.7a: P2 destroys P2's own distant bear (b2_extra) -> P0's unrestricted
        //     "Whenever a creature dies, you lose 1 life." MUST NOT trigger!
        ga = pass_one(&ga); // P0 -> P1
        ga = pass_one(&ga); // P1 -> P2
        ga = ga
            .advance(GameInput {
                basis: ga.basis().clone(),
                actor: P2,
                command: GameCommand::CastPaid {
                    spell: find_card(&ga, p2_murder_c),
                    target: TargetRef::Object(find_card(&ga, b2_extra)),
                    payment: spend(&[]),
                },
            })
            .expect("P2 destroys own distant bear")
            .into_state();
        ga = resolve_stack(ga);
        assert_eq!(zone_of(&ga, b2_extra), Some(ObjectZone::Graveyard(P2)));
        assert_eq!(
            ga.execution().life_total(P0).cloned(),
            Some(40.into()),
            "CR 801.7a: P0's unrestricted dies trigger MUST NOT observe distant P2's creature dying!"
        );

        // 4) CR 801.10 Static continuous Humility + Wrath + EachPlayer drain!
        ga = ga
            .advance(GameInput {
                basis: ga.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&ga, humility_c),
                    payment: None,
                },
            })
            .expect("P0 casts Humility")
            .into_state();
        ga = resolve_stack(ga);
        let eval_roi = ga.execution().evaluated_characteristics().unwrap();
        assert_eq!(
            eval_roi
                .get(find_card(&ga, b1))
                .and_then(|o| o.power_toughness.as_ref())
                .unwrap()
                .derived
                .power,
            1.into(),
            "CR 801.10: P1's bear (distance 1) IS affected by P0's Humility (1/1)"
        );
        assert_eq!(
            eval_roi
                .get(find_card(&ga, b2))
                .and_then(|o| o.power_toughness.as_ref())
                .unwrap()
                .derived
                .power,
            2.into(),
            "CR 801.10: P2's bear (distance 2) is OUTSIDE P0's RoI=1 and stays 2/2 despite P0's Humility!"
        );
        for spell_c in [wrath_c, ep_drain1_c] {
            ga = ga
                .advance(GameInput {
                    basis: ga.basis().clone(),
                    actor: P0,
                    command: GameCommand::CastUntargeted {
                        spell: find_card(&ga, spell_c),
                        payment: None,
                    },
                })
                .expect("cast RoI global spell")
                .into_state();
            ga = resolve_stack(ga);
        }
        assert_eq!(zone_of(&ga, b0), Some(ObjectZone::Graveyard(P0)));
        assert_eq!(zone_of(&ga, b1), Some(ObjectZone::Graveyard(P1)));
        assert_eq!(
            zone_of(&ga, b2),
            Some(ObjectZone::Battlefield),
            "CR 801.10: P2 (distance 2) is outside P0's RoI=1 so P2's bear MUST survive P0's Wrath!"
        );
        assert_eq!(zone_of(&ga, b3), Some(ObjectZone::Graveyard(P3)));
        // Wrath killed 4 in-range creatures (b0, b1, b3, cda_c) -> P0's dies trigger fires 4 times (-4 life),
        // then ep_drain1_c deals -2 life -> 40 - 4 - 2 = 34!
        assert_eq!(ga.execution().life_total(P0).cloned(), Some(34.into()));
        assert_eq!(ga.execution().life_total(P1).cloned(), Some(38.into()));
        assert_eq!(
            ga.execution().life_total(P2).cloned(),
            Some(46.into()),
            "CR 801.11: P2 (distance 2) is outside P0's RoI=1 and MUST NOT lose life to P0's 'Each player loses 2 life'"
        );
        assert_eq!(ga.execution().life_total(P3).cloned(), Some(38.into()));

        // 5) CR 801.2c: P1 concedes mid-Turn 1 -> P0 MUST STILL be unable to affect P2 for the
        //    rest of Turn 1 (and opponents_of(P0) MUST NOT yet include P2)!
        //    Then on Turn 2 (new turn start), P0 CAN affect P2 and opponents_of(P0) includes P2!
        ga = ga
            .advance(GameInput {
                basis: ga.basis().clone(),
                actor: P1,
                command: GameCommand::Concede,
            })
            .expect("P1 concedes mid-Turn 1")
            .into_state();
        assert!(
            !ga.execution().opponents_of(P0).unwrap().contains(&P2),
            "CR 801.2c: opponents_of(P0) MUST NOT include P2 mid-turn after P1 concedes"
        );
        ga = ga
            .advance(GameInput {
                basis: ga.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&ga, ep_drain2_c),
                    payment: None,
                },
            })
            .expect("P0 casts Each player loses 2 life after P1 leaves mid-Turn 1")
            .into_state();
        ga = resolve_stack(ga);
        assert_eq!(
            ga.execution().life_total(P2).cloned(),
            Some(46.into()),
            "CR 801.2c: mid-turn departure of P1 MUST NOT bring P2 into P0's RoI until next turn begins!"
        );
        // Advance to Turn 2 (P2's turn): RoI refreshes to [P0, P2, P3] -> P0 and P2 are now distance 1!
        ga = pass_to_step(ga, 2, Step::PrecombatMain);
        assert!(
            ga.execution().opponents_of(P0).unwrap().contains(&P2),
            "CR 801.2c: opponents_of(P0) MUST include P2 once Turn 2 refreshes RoI"
        );
        ga = pass_one(&ga); // P2 -> P3
        ga = pass_one(&ga); // P3 -> P0
        ga = ga
            .advance(GameInput {
                basis: ga.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&ga, ep_drain3_c),
                    payment: None,
                },
            })
            .expect("P0 casts Each player loses 2 life on Turn 2")
            .into_state();
        ga = resolve_stack(ga);
        assert_eq!(
            ga.execution().life_total(P2).cloned(),
            Some(44.into()),
            "CR 801.2c: on Turn 2, RoI refreshed to [P0, P2, P3] so P0's drain NOW hits P2 (46 -> 44)"
        );

        // Part B: Two-Headed Giant FAQ ("Each opponent loses 2 life" = 4 shared life loss)
        // + CR 810.9 (10 poison survives, 15 poison loses!).
        let mut cards_b = Vec::new();
        let mut cid = 1u64;
        for seat in [P0, P1, P2, P3] {
            for _ in 0..4 {
                cards_b.push(SeedCard {
                    card: CardId(cid),
                    owner: seat,
                    destination: ObjectDestination::LibraryTop,
                    program: pl.clone(),
                });
                cid += 1;
            }
        }
        let d2_c = CardId(cid);
        cid += 1;
        let p10_c = CardId(cid);
        cid += 1;
        let p4_c = CardId(cid);
        cid += 1;
        let p1_c = CardId(cid);
        cards_b.extend([
            SeedCard {
                card: d2_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: drain_two,
            },
            SeedCard {
                card: p10_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: poison_ten,
            },
            SeedCard {
                card: p4_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: poison_four,
            },
            SeedCard {
                card: p1_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: poison_one,
            },
        ]);
        let mut gb = build_2hg_game(
            &v,
            cards_b,
            vec![],
            vec![],
            TurnStart {
                number: 1,
                step: Step::PrecombatMain,
            },
        );
        gb = gb
            .advance(GameInput {
                basis: gb.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&gb, d2_c),
                    payment: None,
                },
            })
            .expect("cast Each opponent loses 2 life in 2HG")
            .into_state();
        gb = resolve_stack(gb);
        assert_eq!(
            gb.execution().life_total(P2).cloned(),
            Some(26.into()),
            "2HG FAQ (CR 810.9): 'Each opponent loses 2 life' drains Team 1 for 4 total (2 for P2 + 2 for P3)"
        );
        assert_eq!(gb.execution().life_total(P3).cloned(), Some(26.into()));
        assert_eq!(gb.execution().life_total(P0).cloned(), Some(30.into()));

        // CR 810.8d & CR 704.6b: 10 poison on P2 -> Team 1 SURVIVES!
        gb = gb
            .advance(GameInput {
                basis: gb.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&gb, p10_c),
                    target: TargetRef::Player(P2),
                    payment: spend(&[]),
                },
            })
            .expect("give P2 10 poison counters")
            .into_state();
        gb = resolve_stack(gb);
        assert!(
            gb.outcome().is_none(),
            "CR 810.8d: Team 1 at 10 poison in 2HG MUST NOT lose (threshold is 15)"
        );
        // 4 more poison counters on P3 (team total 14) -> Team 1 STILL SURVIVES!
        gb = gb
            .advance(GameInput {
                basis: gb.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&gb, p4_c),
                    target: TargetRef::Player(P3),
                    payment: spend(&[]),
                },
            })
            .expect("give P3 4 poison counters (team total 14)")
            .into_state();
        gb = resolve_stack(gb);
        assert!(
            gb.outcome().is_none(),
            "CR 810.8d / 704.6b: Team 1 at 14 combined poison in 2HG MUST still survive"
        );
        // 1 more poison counter on P3 (team total 15) -> Team 1 ({P2, P3}) LOSES and Team 0 ({P0, P1}) WINS!
        gb = gb
            .advance(GameInput {
                basis: gb.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&gb, p1_c),
                    target: TargetRef::Player(P3),
                    payment: spend(&[]),
                },
            })
            .expect("give P3 1 more poison counter (team total 15)")
            .into_state();
        gb = resolve_stack(gb);
        let conclusion = gb.conclusion().expect(
            "CR 810.8d / 704.6b: Team 1 at 15 combined poison MUST lose immediately via SBA",
        );
        let losers: BTreeSet<SeatId> = conclusion.losing_players().collect();
        assert_eq!(
            losers,
            BTreeSet::from([P2, P3]),
            "CR 810.8d: both members of Team 1 (P2 & P3) must lose"
        );
        assert_eq!(
            conclusion.outcome(),
            GameOutcome::Winner(P0),
            "CR 810.8d: Team 0 (led by P0) must win"
        );
    });
}
