//! Comprehensive CR 805 / 810 Shared Team Turns live `GameState` E2E test suite
//! (Two-Headed Giant 2v2 and Three-Headed Giant 3v3).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::compile_v2_with_reason;
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    checks::CheckDecision,
    combat::{AttackDeclaration, BlockDeclaration, BlockStatus, CombatDecision, CombatRules},
    effects::{DecisionReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    mana::{FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::Program,
    setup::GameSeed,
    stack_window::WindowPhase,
    turn::{Step, TurnStart},
    variants::{TableVariant, TeamId},
};

const P0: SeatId = SeatId(0);
const P1: SeatId = SeatId(1);
const P2: SeatId = SeatId(2);
const P3: SeatId = SeatId(3);
const P4: SeatId = SeatId(4);
const P5: SeatId = SeatId(5);

fn with_large_stack<F: FnOnce() + Send + 'static>(f: F) {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(f)
        .expect("spawn 64 MiB stack thread");
    handle.join().expect("thread join");
}

fn vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members: Vec<String> = [
        "Bear", "Elf", "Giant", "Goblin", "Human", "Knight", "Soldier", "Wizard",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    members.sort();
    Arc::new(CreatureTypeVocabulary::new("shared-team-turns".into(), [85u8; 32], members).unwrap())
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
        oracle_id: Some("00000000-0000-0000-0000-000000000085".to_string()),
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
        program_evidence: "shared-team-turns",
    };
    let program = compile_v2_with_reason(&card, v)
        .unwrap_or_else(|e| panic!("failed to compile {}: {e:?}", spec.name));
    program
        .validate(v)
        .unwrap_or_else(|e| panic!("failed to validate {}: {e:?}", spec.name));
    program
}

fn plain_land(v: &CreatureTypeVocabulary) -> Program {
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

fn bear(v: &CreatureTypeVocabulary) -> Program {
    compile_spec(
        v,
        &CardSpec {
            name: "Grizzly Bears",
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

fn pass_one(game: &GameState) -> GameState {
    let holders = game.execution().window().unpassed_priority_holders();
    let actor = *holders.first().unwrap_or_else(|| {
        panic!(
            "expected priority holder, phase={:?}",
            game.execution().window().phase()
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

fn pass_to_step(mut game: GameState, target_turn: u64, target_step: Step) -> GameState {
    for _ in 0..400 {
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
                other => panic!("unexpected pending decision while advancing: {other:?}"),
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
        "shared-team-2hg".into(),
        v.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "shared-team-2hg".into(),
        "two_headed_giant".into(),
        v.id(),
        names.id(),
    )
    .expect("context");
    GameState::initialize_scheduled(GameId(80501u64.into()), context, seed, start)
        .expect("init 2hg")
        .into_state()
}

#[test]
fn cr_805_shared_team_turn_rotation_draw_and_out_of_order_land_and_sorcery() {
    with_large_stack(|| {
        let v = vocab();
        let plains = plain_land(&v);
        let bear_p = bear(&v);
        let divination = compile_spec(
            &v,
            &CardSpec {
                name: "Team Study",
                type_line: "Sorcery",
                mana_cost: Some("{1}{U}"),
                pt: None,
                oracle_text: "Draw a card.",
            },
        );
        let own_turn_aura = compile_spec(
            &v,
            &CardSpec {
                name: "Team Vanguard",
                type_line: "Creature \u{2014} Human Soldier",
                mana_cost: Some("{1}{W}"),
                pt: Some(("2", "2")),
                oracle_text: "During your turn, Team Vanguard gets +2/+0.",
            },
        );

        let mut cards = Vec::new();
        let mut cid = 1u64;
        // 4 library cards per seat so no one decks out.
        for seat in [P0, P1, P2, P3] {
            for _ in 0..4 {
                cards.push(SeedCard {
                    card: CardId(cid),
                    owner: seat,
                    destination: ObjectDestination::LibraryTop,
                    program: plains.clone(),
                });
                cid += 1;
            }
        }
        // P0 and P1 each hold a Plains and a Sorcery.
        let p0_land = CardId(cid);
        cid += 1;
        let p1_land = CardId(cid);
        cid += 1;
        let p1_sorcery = CardId(cid);
        cid += 1;
        let p0_sorcery = CardId(cid);
        cid += 1;
        let p1_vanguard = CardId(cid);
        cid += 1;
        let p0_extra_land = CardId(cid);
        cards.extend([
            SeedCard {
                card: p0_land,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: plains.clone(),
            },
            SeedCard {
                card: p0_extra_land,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: plains.clone(),
            },
            SeedCard {
                card: p1_land,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: plains.clone(),
            },
            SeedCard {
                card: p1_sorcery,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: divination.clone(),
            },
            SeedCard {
                card: p0_sorcery,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: bear_p,
            },
            SeedCard {
                card: p1_vanguard,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: own_turn_aura,
            },
        ]);

        let mut game = build_2hg_game(
            &v,
            cards,
            vec![p1_vanguard],
            vec![
                FloatingMana {
                    player: P0,
                    mana_type: ManaType::Green,
                    amount: 2.into(),
                },
                FloatingMana {
                    player: P1,
                    mana_type: ManaType::Blue,
                    amount: 2.into(),
                },
            ],
            TurnStart {
                number: 1,
                step: Step::PrecombatMain,
            },
        );

        // 1. Both P0 and P1 are active seats and hold priority simultaneously (CR 805.4a, 805.5).
        assert_eq!(game.execution().active_team_seats(), vec![P0, P1]);
        assert_eq!(
            game.execution().window().unpassed_priority_holders(),
            vec![P0, P1]
        );

        // 2. P1's "During your turn, +2/+0" static is active on Team 0's turn even though P0 is lead seat.
        let eval = game.execution().evaluated_characteristics().unwrap();
        let van_id = find_card(&game, p1_vanguard);
        let van_pt = eval.get(van_id).unwrap().power_toughness.as_ref().unwrap();
        assert_eq!(van_pt.derived.power, 4.into());
        assert_eq!(van_pt.derived.toughness, 2.into());

        // 3. P1 (non-lead teammate!) plays a land BEFORE P0 acts or passes (CR 805.4c, 805.5a).
        let p1_land_obj = find_card(&game, p1_land);
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: P1,
                command: GameCommand::PlayLand { land: p1_land_obj },
            })
            .expect("P1 must legally play a land on shared Team 0 turn")
            .into_state();

        // 4. P1 casts a sorcery BEFORE P0 passes.
        let p1_sorc_obj = find_card(&game, p1_sorcery);
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: P1,
                command: GameCommand::CastUntargeted {
                    spell: p1_sorc_obj,
                    payment: Some(spend(&[(ManaType::Blue, 2)])),
                },
            })
            .expect("P1 must legally cast a sorcery on shared Team 0 turn")
            .into_state();
        for _ in 0..8 {
            if game.execution().window().entries().is_empty() {
                break;
            }
            game = pass_one(&game);
        }

        // 5. P0 STILL has their own land play allowance (CR 805.4c)!
        let p0_land_obj = find_card(&game, p0_land);
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: P0,
                command: GameCommand::PlayLand { land: p0_land_obj },
            })
            .expect("P0 must still have their own land play after teammate P1 played a land")
            .into_state();
        // P0 cannot play a second land in the same turn.
        let p0_extra_obj = find_card(&game, p0_extra_land);
        assert!(
            game.advance(GameInput {
                basis: game.basis().clone(),
                actor: P0,
                command: GameCommand::PlayLand { land: p0_extra_obj },
            })
            .is_err(),
            "P0 must not exceed their own 1-land-per-turn allowance"
        );

        // 6. Passing through Turn 1 advances to Turn 2 where Team 1 (P2 & P3) is active — NEVER P1!
        let p2_before = hand_count(&game, P2);
        let p3_before = hand_count(&game, P3);
        game = pass_to_step(game, 2, Step::PrecombatMain);
        assert_eq!(game.execution().active_team_seats(), vec![P2, P3]);
        // Both P2 and P3 drew a card during Team 1's Turn 2 Draw step (CR 805.4b)!
        assert_eq!(hand_count(&game, P2), p2_before + 1);
        assert_eq!(hand_count(&game, P3), p3_before + 1);
        // On Team 1's turn, P1's "During your turn" bonus turns off (back to 2/2).
        let eval2 = game.execution().evaluated_characteristics().unwrap();
        let van_pt2 = eval2.get(van_id).unwrap().power_toughness.as_ref().unwrap();
        assert_eq!(van_pt2.derived.power, 2.into());

        // 7. Turn 3 returns to Team 0 (P0 & P1) and BOTH P0 and P1 draw a card!
        let p0_before = hand_count(&game, P0);
        let p1_before = hand_count(&game, P1);
        game = pass_to_step(game, 3, Step::PrecombatMain);
        assert_eq!(game.execution().active_team_seats(), vec![P0, P1]);
        assert_eq!(hand_count(&game, P0), p0_before + 1);
        assert_eq!(hand_count(&game, P1), p1_before + 1);
    });
}

#[test]
fn cr_805_4d_step_triggers_distinguish_that_player_vs_team_once() {
    with_large_stack(|| {
        let v = vocab();
        let plains = plain_land(&v);
        let drain_each_opp = compile_spec(
            &v,
            &CardSpec {
                name: "Upkeep Leech",
                type_line: "Enchantment",
                mana_cost: Some("{1}{B}"),
                pt: None,
                oracle_text: "At the beginning of each opponent's upkeep, that player loses 1 life.",
            },
        );
        let gain_each_opp = compile_spec(
            &v,
            &CardSpec {
                name: "Upkeep Well",
                type_line: "Enchantment",
                mana_cost: Some("{1}{W}"),
                pt: None,
                oracle_text: "At the beginning of each opponent's upkeep, you gain 1 life.",
            },
        );
        let own_upkeep_p1 = compile_spec(
            &v,
            &CardSpec {
                name: "Partner Bell",
                type_line: "Enchantment",
                mana_cost: Some("{1}{W}"),
                pt: None,
                oracle_text: "At the beginning of your upkeep, you gain 3 life.",
            },
        );

        let mut cards = Vec::new();
        let mut cid = 1u64;
        for seat in [P0, P1, P2, P3] {
            for _ in 0..3 {
                cards.push(SeedCard {
                    card: CardId(cid),
                    owner: seat,
                    destination: ObjectDestination::LibraryTop,
                    program: plains.clone(),
                });
                cid += 1;
            }
        }
        let leech_cid = CardId(cid);
        cid += 1;
        let well_cid = CardId(cid);
        cid += 1;
        let bell_cid = CardId(cid);
        cards.extend([
            SeedCard {
                card: leech_cid,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: drain_each_opp,
            },
            SeedCard {
                card: well_cid,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: gain_each_opp,
            },
            SeedCard {
                card: bell_cid,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: own_upkeep_p1,
            },
        ]);

        let mut game = build_2hg_game(
            &v,
            cards,
            vec![leech_cid, well_cid, bell_cid],
            vec![],
            TurnStart {
                number: 1,
                step: Step::PrecombatMain,
            },
        );

        // Advance to Team 1's Turn 2 PrecombatMain (past Team 1's Upkeep triggers).
        game = pass_to_step(game, 2, Step::PrecombatMain);
        // Upkeep Leech refers to "that player" -> fires TWICE (P2 + P3) -> Team 1 loses 2 life (30 -> 28).
        assert_eq!(game.execution().life_total(P2).cloned(), Some(28.into()));
        assert_eq!(game.execution().life_total(P3).cloned(), Some(28.into()));
        // Upkeep Well does NOT refer to "that player" -> CR 805.4d fires ONCE -> Team 0 gains 1 life (30 -> 31).
        assert_eq!(game.execution().life_total(P0).cloned(), Some(31.into()));
        assert_eq!(game.execution().life_total(P1).cloned(), Some(31.into()));

        // Advance to Team 0's Turn 3 PrecombatMain -> Partner Bell controlled by P1 triggers on Team 0's upkeep!
        game = pass_to_step(game, 3, Step::PrecombatMain);
        assert_eq!(game.execution().life_total(P0).cloned(), Some(34.into()));
        assert_eq!(game.execution().life_total(P1).cloned(), Some(34.into()));
    });
}

#[test]
fn cr_805_10_simultaneous_team_attackers_blockers_and_multi_seat_cleanup_discard() {
    with_large_stack(|| {
        let v = vocab();
        let plains = plain_land(&v);
        let bear_p = bear(&v);

        let mut cards = Vec::new();
        let mut cid = 1u64;
        // Give BOTH P0 and P1 8 cards in hand to test multi-teammate Cleanup discard!
        for seat in [P0, P1] {
            for _ in 0..8 {
                cards.push(SeedCard {
                    card: CardId(cid),
                    owner: seat,
                    destination: ObjectDestination::Hand,
                    program: plains.clone(),
                });
                cid += 1;
            }
        }
        // Give each seat 2 library cards.
        for seat in [P0, P1, P2, P3] {
            for _ in 0..2 {
                cards.push(SeedCard {
                    card: CardId(cid),
                    owner: seat,
                    destination: ObjectDestination::LibraryTop,
                    program: plains.clone(),
                });
                cid += 1;
            }
        }
        let p0_bear_cid = CardId(cid);
        cid += 1;
        let p1_bear_cid = CardId(cid);
        cid += 1;
        let p3_blocker_cid = CardId(cid);
        cards.extend([
            SeedCard {
                card: p0_bear_cid,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: bear_p.clone(),
            },
            SeedCard {
                card: p1_bear_cid,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: bear_p.clone(),
            },
            SeedCard {
                card: p3_blocker_cid,
                owner: P3,
                destination: ObjectDestination::Battlefield { controller: P3 },
                program: bear_p,
            },
        ]);

        let mut game = build_2hg_game(
            &v,
            cards,
            vec![p0_bear_cid, p1_bear_cid, p3_blocker_cid],
            vec![],
            TurnStart {
                number: 1,
                step: Step::Untap,
            },
        );

        // Advance past Upkeep/PrecombatMain/BeginningCombat to Declare Attackers.
        // Starting at Turn 1 Untap verifies `record_turn_start` clears summoning sickness
        // for BOTH P0 and P1 simultaneously!
        for _ in 0..40 {
            if let Some(dec) = game.pending_decision()
                && matches!(dec.frame(), RuleFrame::Combat(CombatDecision::Attackers(_)))
            {
                break;
            }
            game = pass_one(&game);
        }
        let p0_bear = find_card(&game, p0_bear_cid);
        let p1_bear = find_card(&game, p1_bear_cid);
        let p3_blocker = find_card(&game, p3_blocker_cid);

        // P0 declares p0_bear attacking P2.
        let p0_dec = game.pending_decision().expect("P0 attackers");
        assert_eq!(p0_dec.chooser(), P0);
        let p0_did = p0_dec.id();
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: P0,
                command: GameCommand::Reply {
                    decision: p0_did,
                    choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                        attacker: p0_bear,
                        defender: P2,
                        defending_planeswalker: None,
                    }]),
                },
            })
            .expect("P0 attacks")
            .into_state();

        // P1 IMMEDIATELY gets a simultaneous Declare Attackers decision and attacks P3 with p1_bear!
        let p1_dec = game.pending_decision().expect("P1 simultaneous attackers");
        assert_eq!(p1_dec.chooser(), P1);
        let p1_did = p1_dec.id();
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: P1,
                command: GameCommand::Reply {
                    decision: p1_did,
                    choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                        attacker: p1_bear,
                        defender: P3,
                        defending_planeswalker: None,
                    }]),
                },
            })
            .expect("P1 attacks simultaneously")
            .into_state();

        // Both attackers exist in ONE combined CombatState!
        let combat = game.execution().combat().expect("combined team combat");
        assert!(combat.attacker(p0_bear).is_some());
        assert!(combat.attacker(p1_bear).is_some());

        // Advance to Declare Blockers: P3 can block P0's creature even though P0 attacked P2!
        for _ in 0..12 {
            if let Some(dec) = game.pending_decision()
                && matches!(dec.frame(), RuleFrame::Combat(CombatDecision::Blockers(_)))
            {
                break;
            }
            game = pass_one(&game);
        }
        let blk_dec = game.pending_decision().expect("P3 blockers");
        assert_eq!(blk_dec.chooser(), P3);
        let blk_did = blk_dec.id();
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: P3,
                command: GameCommand::Reply {
                    decision: blk_did,
                    choice: DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                        blocker: p3_blocker,
                        attacker: p0_bear,
                    }]),
                },
            })
            .expect("P3 blocks P0's attacker")
            .into_state();
        assert_eq!(
            game.execution()
                .combat()
                .unwrap()
                .attacker(p0_bear)
                .unwrap()
                .block_status(),
            BlockStatus::Blocked
        );
        assert_eq!(
            game.execution()
                .combat()
                .unwrap()
                .attacker(p1_bear)
                .unwrap()
                .block_status(),
            BlockStatus::Unblocked
        );

        // Pass through combat damage -> Team 1 takes 2 unblocked damage from p1_bear (30 -> 28),
        // then enters Cleanup where BOTH P0 and P1 must discard down to 7!
        let mut discard_choosers = Vec::new();
        for _ in 0..80 {
            if let Some(turn) = game.turn()
                && turn.position().number == 2
            {
                break;
            }
            if let Some(dec) = game.pending_decision() {
                let actor = dec.chooser();
                let id = dec.id();
                let RuleFrame::Checks(
                    CheckDecision::CleanupDiscard(d) | CheckDecision::CleanupSelect(d),
                ) = dec.frame()
                else {
                    panic!("unexpected decision: {:?}", dec.frame());
                };
                discard_choosers.push(actor);
                let count = d.required();
                let drop = d.domain().iter().take(count).copied().collect();
                game = game
                    .advance(GameInput {
                        basis: game.basis().clone(),
                        actor,
                        command: GameCommand::Reply {
                            decision: id,
                            choice: DecisionReply::Discard(drop),
                        },
                    })
                    .expect("cleanup discard")
                    .into_state();
            } else {
                game = pass_one(&game);
            }
        }
        assert_eq!(game.execution().life_total(P2).cloned(), Some(28.into()));
        assert_eq!(game.execution().life_total(P3).cloned(), Some(28.into()));
        assert_eq!(
            discard_choosers,
            vec![P0, P1],
            "Both active teammates over max hand size must discard during shared Cleanup"
        );
        assert_eq!(hand_count(&game, P0), 7);
        assert_eq!(hand_count(&game, P1), 7);
    });
}

#[test]
fn cr_810_three_headed_giant_turns_and_poison_thresholds_and_concession() {
    with_large_stack(|| {
        let v = vocab();
        let plains = plain_land(&v);
        let names = Arc::new(NameRules::literal_names());

        // 1. Verify Three-Headed Giant (3v3, 45 life, 20 poison threshold, 3-seat shared turns).
        let mut cards = Vec::new();
        let mut cid = 1u64;
        for seat in [P0, P1, P2, P3, P4, P5] {
            for _ in 0..3 {
                cards.push(SeedCard {
                    card: CardId(cid),
                    owner: seat,
                    destination: ObjectDestination::LibraryTop,
                    program: plains.clone(),
                });
                cid += 1;
            }
        }
        let mut seed = GameSeed::with_uniform_life(
            vec![P0, P1, P2, P3, P4, P5],
            P0,
            cards,
            vec![],
            vec![],
            45.into(),
            CombatRules::UnrestrictedFreeForAll,
            Arc::clone(&v),
            Arc::clone(&names),
        );
        seed.table_variant = TableVariant::ThreeHeadedGiant;
        seed.seat_teams = BTreeMap::from([
            (P0, TeamId(0)),
            (P1, TeamId(0)),
            (P2, TeamId(0)),
            (P3, TeamId(1)),
            (P4, TeamId(1)),
            (P5, TeamId(1)),
        ]);
        let context = GameContext::new(
            "shared-team-3hg".into(),
            v.rules_revision().into(),
            "0000000000000000000000000000000000000000000000000000000000000000".into(),
            "shared-team-3hg".into(),
            "three_headed_giant".into(),
            v.id(),
            names.id(),
        )
        .expect("context");
        let mut game = GameState::initialize_scheduled(
            GameId(80502u64.into()),
            context,
            seed,
            TurnStart {
                number: 1,
                step: Step::PrecombatMain,
            },
        )
        .expect("init 3hg")
        .into_state();

        assert_eq!(game.execution().active_team_seats(), vec![P0, P1, P2]);
        assert_eq!(
            game.execution().window().unpassed_priority_holders(),
            vec![P0, P1, P2]
        );
        // 15 poison does NOT kill in 3HG (threshold is 20 per CR 810.8d/3HG)!
        assert_eq!(TableVariant::TwoHeadedGiant.poison_loss_threshold(), 15);
        assert_eq!(TableVariant::ThreeHeadedGiant.poison_loss_threshold(), 20);

        // Turn 2 switches to Team 1 [P3, P4, P5] and all 3 draw a card.
        game = pass_to_step(game, 2, Step::PrecombatMain);
        assert_eq!(game.execution().active_team_seats(), vec![P3, P4, P5]);
        assert_eq!(hand_count(&game, P3), 1);
        assert_eq!(hand_count(&game, P4), 1);
        assert_eq!(hand_count(&game, P5), 1);

        // CR 810.8a/b: Conceding by P1 ends Team 0 and Team 1 wins!
        let concluded = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: P1,
                command: GameCommand::Concede,
            })
            .expect("P1 concedes in 3HG")
            .into_state();
        let conclusion = concluded
            .conclusion()
            .expect("Team 0 concession must conclude 3HG match");
        let losers: BTreeSet<SeatId> = conclusion.losing_players().collect();
        assert_eq!(losers, BTreeSet::from([P0, P1, P2]));
        assert_eq!(
            conclusion.outcome(),
            spellwake_engine::draw::GameOutcome::Winner(P3)
        );
    });
}

#[test]
fn cr_805_8_team_extra_turn_and_cr_810_10_shared_poison_threshold() {
    with_large_stack(|| {
        let v = vocab();
        let plains = plain_land(&v);
        let time_warp = compile_spec(
            &v,
            &CardSpec {
                name: "Time Warp",
                type_line: "Sorcery",
                mana_cost: Some("{3}{U}{U}"),
                pt: None,
                oracle_text: "Target player takes an extra turn after this one.",
            },
        );
        let poison_bolt = compile_spec(
            &v,
            &CardSpec {
                name: "Toxic Surge",
                type_line: "Sorcery",
                mana_cost: Some("{B}"),
                pt: None,
                oracle_text: "Target player gets five poison counters.",
            },
        );

        let mut cards = Vec::new();
        let mut cid = 1u64;
        for seat in [P0, P1, P2, P3] {
            for _ in 0..4 {
                cards.push(SeedCard {
                    card: CardId(cid),
                    owner: seat,
                    destination: ObjectDestination::LibraryTop,
                    program: plains.clone(),
                });
                cid += 1;
            }
        }
        let swamp = compile_spec(
            &v,
            &CardSpec {
                name: "Swamp",
                type_line: "Basic Land \u{2014} Swamp",
                mana_cost: None,
                pt: None,
                oracle_text: "{T}: Add {B}.",
            },
        );
        let warp_cid = CardId(cid);
        cid += 1;
        let p_bolt_1 = CardId(cid);
        cid += 1;
        let p_bolt_2 = CardId(cid);
        cid += 1;
        let p_bolt_3 = CardId(cid);
        cid += 1;
        let swamp_1 = CardId(cid);
        cid += 1;
        let swamp_2 = CardId(cid);
        cid += 1;
        let swamp_3 = CardId(cid);
        cards.extend([
            SeedCard {
                card: warp_cid,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: time_warp,
            },
            SeedCard {
                card: p_bolt_1,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: poison_bolt.clone(),
            },
            SeedCard {
                card: p_bolt_2,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: poison_bolt.clone(),
            },
            SeedCard {
                card: p_bolt_3,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: poison_bolt,
            },
            SeedCard {
                card: swamp_1,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: swamp.clone(),
            },
            SeedCard {
                card: swamp_2,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: swamp.clone(),
            },
            SeedCard {
                card: swamp_3,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: swamp,
            },
        ]);

        let mut game = build_2hg_game(
            &v,
            cards,
            vec![swamp_1, swamp_2, swamp_3],
            vec![FloatingMana {
                player: P1,
                mana_type: ManaType::Blue,
                amount: 5.into(),
            }],
            TurnStart {
                number: 1,
                step: Step::PrecombatMain,
            },
        );

        // 1. P1 casts Time Warp targeting P1 -> CR 805.8 grants Team 0 [P0, P1] an extra turn!
        let warp_obj = find_card(&game, warp_cid);
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: P1,
                command: GameCommand::CastPaid {
                    spell: warp_obj,
                    target: spellwake_engine::targets::TargetRef::Player(P1),
                    payment: spend(&[(ManaType::Blue, 5)]),
                },
            })
            .expect("P1 casts Time Warp")
            .into_state();
        for _ in 0..8 {
            if game.execution().window().entries().is_empty() {
                break;
            }
            game = pass_one(&game);
        }

        // Advance to Turn 2: MUST still be Team 0 [P0, P1], NOT Team 1 [P2, P3]!
        game = pass_to_step(game, 2, Step::PrecombatMain);
        assert_eq!(
            game.execution().active_team_seats(),
            vec![P0, P1],
            "CR 805.8: Extra turn granted to P1 must give Team 0 an extra turn"
        );

        // Tap P0's 3 Swamps on Turn 2 for {B}{B}{B}.
        for swamp_cid in [swamp_1, swamp_2, swamp_3] {
            let s_obj = find_card(&game, swamp_cid);
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P0,
                    command: GameCommand::ActivateMana {
                        source: s_obj,
                        ability: spellwake_engine::mana::ManaAbilityRef::BasicLand(
                            spellwake_engine::land::BasicLandType::Swamp,
                        ),
                    },
                })
                .expect("tap swamp for B")
                .into_state();
        }

        // 2. CR 810.10 / 810.8d: Give P2 5 poison, then 10 poison -> Team 1 survives at 10 poison
        //    (2HG poison threshold is 15), and BOTH P2 and P3 share the poison counters!
        for bolt_cid in [p_bolt_1, p_bolt_2] {
            let obj = find_card(&game, bolt_cid);
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P0,
                    command: GameCommand::CastPaid {
                        spell: obj,
                        target: spellwake_engine::targets::TargetRef::Player(P2),
                        payment: spend(&[(ManaType::Black, 1)]),
                    },
                })
                .expect("cast poison bolt")
                .into_state();
            for _ in 0..8 {
                if game.execution().window().entries().is_empty() {
                    break;
                }
                game = pass_one(&game);
            }
        }
        assert!(
            game.conclusion().is_none(),
            "CR 810.8d: 10 poison counters must NOT eliminate a 2HG team (threshold is 15)"
        );
        assert_eq!(game.execution().poison_counters(P2), 10.into());
        assert_eq!(
            game.execution().poison_counters(P3),
            10.into(),
            "CR 810.10: Teammate P3 must share poison counters with P2"
        );

        // 3. Third bolt brings Team 1 to 15 poison -> Team 1 loses and Team 0 wins!
        let bolt3 = find_card(&game, p_bolt_3);
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: bolt3,
                    target: spellwake_engine::targets::TargetRef::Player(P3),
                    payment: spend(&[(ManaType::Black, 1)]),
                },
            })
            .expect("cast 3rd poison bolt")
            .into_state();
        for _ in 0..8 {
            if game.conclusion().is_some() {
                break;
            }
            game = pass_one(&game);
        }
        let conclusion = game
            .conclusion()
            .expect("CR 810.8d: 15 poison counters must eliminate Team 1 in 2HG");
        let losers: BTreeSet<SeatId> = conclusion.losing_players().collect();
        assert_eq!(losers, BTreeSet::from([P2, P3]));
        assert_eq!(
            conclusion.outcome(),
            spellwake_engine::draw::GameOutcome::Winner(P0)
        );
    });
}

fn advance_to_combat_decision(mut game: GameState) -> GameState {
    for _ in 0..400 {
        if matches!(
            game.pending_decision().map(|d| d.frame()),
            Some(RuleFrame::Combat(_))
        ) {
            return game;
        }
        if let Some(dec) = game.pending_decision() {
            let actor = dec.chooser();
            let id = dec.id();
            let choice = match dec.frame() {
                RuleFrame::Triggers(order) => {
                    DecisionReply::OrderTriggers(order.instances().to_vec())
                }
                other => panic!("unexpected decision before combat: {other:?}"),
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
                .expect("reply non-combat")
                .into_state();
        } else {
            game = pass_one(&game);
        }
    }
    panic!("did not reach combat decision");
}

#[test]
fn simultaneous_team_prices_lock_before_either_player_activates_mana() {
    with_large_stack(|| {
        use spellwake_engine::mana::ManaAbilityRef;
        let v = vocab();
        let giant = compile_spec(
            &v,
            &CardSpec {
                name: "Toll Giant",
                type_line: "Creature — Giant",
                mana_cost: Some("{2}"),
                pt: Some(("2", "2")),
                oracle_text: "This creature can't attack or block unless you pay {1} for each untapped Elf on the battlefield.",
            },
        );
        let elf = compile_spec(
            &v,
            &CardSpec {
                name: "Hasty Mana Elf",
                type_line: "Creature — Elf",
                mana_cost: Some("{G}"),
                pt: Some(("1", "1")),
                // The defending team has not had an untap yet.
                oracle_text: "Haste\n{T}: Add {G}.",
            },
        );
        let reply = |game: &GameState, actor, choice| {
            let pending = game.pending_decision().unwrap();
            assert_eq!(pending.chooser(), actor);
            game.advance(GameInput {
                basis: game.basis().clone(),
                actor,
                command: GameCommand::Reply {
                    decision: pending.id(),
                    choice,
                },
            })
            .map(|progress| progress.into_state())
        };
        let check_price = |game: &GameState, actor| {
            let pending = game
                .pending_decision()
                .expect("still owes the original tax");
            assert_eq!(pending.chooser(), actor);
            let price = match pending.frame() {
                RuleFrame::Combat(CombatDecision::Attackers(f)) => f.payment(),
                RuleFrame::Combat(CombatDecision::Blockers(f)) => f.payment(),
                other => panic!("wrong decision: {other:?}"),
            };
            assert_eq!(price.unwrap().generic, 1.into());
        };
        let pay = |mana| DecisionReply::PayAttackCost {
            selected_objects: vec![],
            life_symbols: 0.into(),
            mana,
        };
        for (first, second) in [(P0, P1), (P2, P3)] {
            let plains = plain_land(&v);
            let mut board = vec![
                (first, giant.clone()),
                (second, giant.clone()),
                (first, elf.clone()),
                (second, plains.clone()),
            ];
            if first == P2 {
                board.push((P0, bear(&v)));
            }
            let mut cards = Vec::new();
            for (owner, program) in board {
                cards.push(SeedCard {
                    card: CardId(cards.len() as u64 + 1),
                    owner,
                    program,
                    destination: ObjectDestination::Battlefield { controller: owner },
                });
            }
            let battlefield = cards.iter().map(|c| c.card).collect();
            for owner in [P0, P1, P2, P3] {
                for _ in 0..3 {
                    cards.push(SeedCard {
                        card: CardId(cards.len() as u64 + 1),
                        owner,
                        program: plains.clone(),
                        destination: ObjectDestination::LibraryTop,
                    });
                }
            }
            let mut game = advance_to_combat_decision(build_2hg_game(
                &v,
                cards,
                battlefield,
                vec![],
                TurnStart {
                    number: 1,
                    step: Step::Untap,
                },
            ));
            let attack = |attacker| {
                DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                    attacker,
                    defender: P2,
                    defending_planeswalker: None,
                }])
            };
            if first == P2 {
                let attacker = find_card(&game, CardId(5));
                game = advance_to_combat_decision(reply(&game, P0, attack(attacker)).unwrap());
            }
            for (n, seat) in [(1, first), (2, second)] {
                let creature = find_card(&game, CardId(n));
                let choice = if first == P0 {
                    attack(creature)
                } else {
                    DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                        blocker: creature,
                        attacker: find_card(&game, CardId(5)),
                    }])
                };
                game = reply(&game, seat, choice).unwrap();
            }
            let elf_id = find_card(&game, CardId(3));
            let land_id = find_card(&game, CardId(4));
            let activate = |state: &GameState, actor, source, ability| {
                state
                    .advance(GameInput {
                        basis: state.basis().clone(),
                        actor,
                        command: GameCommand::ActivateMana { source, ability },
                    })
                    .unwrap()
                    .into_state()
            };
            check_price(&game, first);
            game = activate(
                &game,
                first,
                elf_id,
                ManaAbilityRef::Printed(elf.mana[0].id),
            );
            check_price(&game, first);
            game = reply(&game, first, pay(spend(&[(ManaType::Green, 1)]))).unwrap();
            // There are no untapped Elves now. Repricing the second
            // declaration here used to grant a free attack or block.
            check_price(&game, second);
            let before = game.clone();
            assert!(reply(&game, second, pay(ManaPayment::default())).is_err());
            assert_eq!(game, before);
            let undone = reply(&game, second, DecisionReply::RedeclareAttackers).unwrap();
            assert_eq!(undone.execution().mana(first, ManaType::Green), 0.into());
            assert_eq!(
                undone
                    .execution()
                    .window()
                    .cards()
                    .get(elf_id)
                    .unwrap()
                    .tapped(),
                Some(false)
            );
            game = activate(
                &game,
                second,
                land_id,
                ManaAbilityRef::BasicLand(spellwake_engine::land::BasicLandType::Plains),
            );
            game = reply(&game, second, pay(spend(&[(ManaType::White, 1)]))).unwrap();
            assert_eq!(game.execution().mana(first, ManaType::Green), 0.into());
            assert_eq!(game.execution().mana(second, ManaType::White), 0.into());
            for id in [elf_id, land_id] {
                assert_eq!(
                    game.execution().window().cards().get(id).unwrap().tapped(),
                    Some(true)
                );
            }
            let combat = game.execution().combat().unwrap();
            for n in [1, 2] {
                let id = find_card(&game, CardId(n));
                if first == P0 {
                    assert!(combat.attacker(id).is_some());
                } else {
                    assert!(combat.blocker(id).is_some());
                }
            }
        }
    });
}

#[test]
fn mandatory_blocks_use_free_two_headed_giant_completions() {
    with_large_stack(|| {
        let v = vocab();
        let plains = plain_land(&v);
        let ordinary = bear(&v);
        let creature = |name, oracle_text| {
            compile_spec(
                &v,
                &CardSpec {
                    name,
                    type_line: "Creature — Giant",
                    mana_cost: Some("{2}"),
                    pt: Some(("2", "2")),
                    oracle_text,
                },
            )
        };
        let paid = creature(
            "Paid Guard",
            "This creature can't attack or block unless you tap an untapped creature you control not declared as an attacking or blocking creature this combat.",
        );
        let helper = creature("Helper", "This creature can't block.");
        // P2 always controls exactly one free blocker. Vary P3's free
        // capacity independently of whether P3 can volunteer a payment.
        for (menace, free_later, first_required) in [
            (true, 1, true),
            (true, 2, false),
            (false, 0, true),
            (true, 0, false),
        ] {
            let demand = creature(
                "Demanding Giant",
                if menace {
                    "Menace\nThis creature must be blocked if able."
                } else {
                    "This creature must be blocked if able."
                },
            );
            let mut permanents = vec![(P0, demand), (P2, ordinary.clone())];
            if free_later == 0 {
                permanents.extend([(P3, paid.clone()), (P3, helper.clone())]);
            } else {
                permanents.extend(std::iter::repeat_n((P3, ordinary.clone()), free_later));
            }
            let mut cards = Vec::new();
            let mut battlefield = Vec::new();
            for (owner, program) in permanents {
                let card = CardId(cards.len() as u64 + 1);
                battlefield.push(card);
                cards.push(SeedCard {
                    card,
                    owner,
                    program,
                    destination: ObjectDestination::Battlefield { controller: owner },
                });
            }
            for owner in [P0, P1, P2, P3] {
                for _ in 0..3 {
                    cards.push(SeedCard {
                        card: CardId(cards.len() as u64 + 1),
                        owner,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                }
            }
            let game = advance_to_combat_decision(build_2hg_game(
                &v,
                cards,
                battlefield,
                vec![],
                TurnStart {
                    number: 1,
                    step: Step::Untap,
                },
            ));
            let reply = |game: &GameState, actor, choice| {
                let pending = game.pending_decision().unwrap();
                assert_eq!(pending.chooser(), actor);
                game.advance(GameInput {
                    basis: game.basis().clone(),
                    actor,
                    command: GameCommand::Reply {
                        decision: pending.id(),
                        choice,
                    },
                })
                .map(|progress| progress.into_state())
            };
            let attacker = find_card(&game, CardId(1));
            let game = reply(
                &game,
                P0,
                DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                    attacker,
                    defender: P2,
                    defending_planeswalker: None,
                }]),
            )
            .unwrap();
            let first = advance_to_combat_decision(game);
            let block = |indices: &[u64]| {
                DecisionReply::DeclareBlockers(
                    indices
                        .iter()
                        .map(|&id| BlockDeclaration {
                            blocker: find_card(&first, CardId(id)),
                            attacker,
                        })
                        .collect(),
                )
            };
            let check = |game: &GameState, required, indices: &[u64]| {
                let RuleFrame::Combat(CombatDecision::Blockers(frame)) =
                    game.pending_decision().unwrap().frame()
                else {
                    panic!("expected blockers")
                };
                assert_eq!(
                    frame.has_satisfiable_block_requirements(),
                    required,
                    "menace={menace}, free={free_later}"
                );
                assert_eq!(
                    frame.eligible_blockers(),
                    indices
                        .iter()
                        .map(|&id| find_card(game, CardId(id)))
                        .collect::<Vec<_>>()
                );
            };
            check(&first, first_required, &[2]);
            let before = first.clone();
            assert!(reply(&first, P2, block(&[3])).is_err());
            let skip = reply(&first, P2, block(&[]));
            assert_eq!(skip.is_err(), first_required);
            assert_eq!(first, before);
            let skip_first = free_later == 2;
            let second = if skip_first {
                skip.unwrap()
            } else {
                reply(&first, P2, block(&[2])).unwrap()
            };
            check(&second, menace, if skip_first { &[3, 4] } else { &[3] });
            if menace {
                assert!(reply(&second, P3, block(&[])).is_err());
            }
            let mut completed = reply(
                &second,
                P3,
                block(if skip_first {
                    &[3, 4]
                } else if menace {
                    &[3]
                } else {
                    &[]
                }),
            )
            .unwrap();
            if menace && free_later == 0 {
                let payer = find_card(&completed, CardId(4));
                assert_eq!(
                    completed.execution().combat_payment_candidates().unwrap(),
                    vec![vec![payer]]
                );
                completed = reply(
                    &completed,
                    P3,
                    DecisionReply::PayAttackCost {
                        life_symbols: 0.into(),
                        mana: ManaPayment::default(),
                        selected_objects: vec![payer],
                    },
                )
                .unwrap();
                assert_eq!(
                    completed
                        .execution()
                        .window()
                        .cards()
                        .get(payer)
                        .unwrap()
                        .tapped(),
                    Some(true)
                );
            }
            let blocked: BTreeSet<_> = completed
                .execution()
                .combat()
                .unwrap()
                .blockers()
                .filter(|b| b.attackers().contains(&attacker))
                .map(|b| b.combatant().object())
                .collect();
            let expected: &[u64] = if skip_first {
                &[3, 4]
            } else if menace {
                &[2, 3]
            } else {
                &[2]
            };
            assert_eq!(
                blocked,
                expected
                    .iter()
                    .map(|&id| find_card(&first, CardId(id)))
                    .collect()
            );
        }
    });
}

#[test]
fn review_v1_combined_team_attack_and_block_restrictions() {
    with_large_stack(|| {
        let v = vocab();
        let plains = plain_land(&v);
        let bear_p = bear(&v);
        let cant_attack_alone = compile_spec(
            &v,
            &CardSpec {
                name: "Team Charger",
                type_line: "Creature \u{2014} Human Soldier",
                mana_cost: Some("{1}{W}"),
                pt: Some(("3", "2")),
                oracle_text: "Team Charger can't attack alone.",
            },
        );
        let silent_arbiter = compile_spec(
            &v,
            &CardSpec {
                name: "Silent Arbiter",
                type_line: "Artifact Creature \u{2014} Giant",
                mana_cost: Some("{4}"),
                pt: Some(("1", "5")),
                oracle_text: "No more than one creature can attack each combat.\nNo more than one creature can block each combat.",
            },
        );
        let menace_attacker = compile_spec(
            &v,
            &CardSpec {
                name: "Menace Raider",
                type_line: "Creature \u{2014} Goblin",
                mana_cost: Some("{2}{R}"),
                pt: Some(("3", "2")),
                oracle_text: "Menace",
            },
        );
        let cant_block_alone = compile_spec(
            &v,
            &CardSpec {
                name: "Shy Guard",
                type_line: "Creature \u{2014} Human Soldier",
                mana_cost: Some("{1}{W}"),
                pt: Some(("2", "3")),
                oracle_text: "Shy Guard can't block alone.",
            },
        );
        let propaganda = compile_spec(
            &v,
            &CardSpec {
                name: "Propaganda",
                type_line: "Enchantment",
                mana_cost: Some("{2}{U}"),
                pt: None,
                oracle_text: "Creatures can't attack you unless their controller pays {2} for each creature they control that's attacking you.",
            },
        );

        // --- Subtest A (#2a + #3a): CannotAttackAlone paired across teammates + split-team Menace ---
        {
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1, P2, P3] {
                for _ in 0..3 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            let p0_charger = CardId(cid);
            cid += 1;
            let p1_menace = CardId(cid);
            cid += 1;
            let p2_bear = CardId(cid);
            cid += 1;
            let p3_bear = CardId(cid);
            cards.extend([
                SeedCard {
                    card: p0_charger,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: cant_attack_alone.clone(),
                },
                SeedCard {
                    card: p1_menace,
                    owner: P1,
                    destination: ObjectDestination::Battlefield { controller: P1 },
                    program: menace_attacker.clone(),
                },
                SeedCard {
                    card: p2_bear,
                    owner: P2,
                    destination: ObjectDestination::Battlefield { controller: P2 },
                    program: bear_p.clone(),
                },
                SeedCard {
                    card: p3_bear,
                    owner: P3,
                    destination: ObjectDestination::Battlefield { controller: P3 },
                    program: bear_p.clone(),
                },
            ]);
            let game = build_2hg_game(
                &v,
                cards,
                vec![p0_charger, p1_menace, p2_bear, p3_bear],
                vec![],
                TurnStart {
                    number: 1,
                    step: Step::Untap,
                },
            );
            let game = advance_to_combat_decision(game);
            let charger_id = find_card(&game, p0_charger);
            let menace_id = find_card(&game, p1_menace);
            let dec_p0 = game.pending_decision().expect("P0 declare attackers");
            assert_eq!(dec_p0.chooser(), P0);
            // P0 stages CannotAttackAlone creature.
            let after_p0 = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P0,
                    command: GameCommand::Reply {
                        decision: dec_p0.id(),
                        choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                            attacker: charger_id,
                            defender: P2,
                            defending_planeswalker: None,
                        }]),
                    },
                })
                .expect("P0 stages CannotAttackAlone while P1 can still attack")
                .into_state();
            let dec_p1 = after_p0.pending_decision().expect("P1 declare attackers");
            assert_eq!(dec_p1.chooser(), P1);
            // If P1 declines to attack, combined team has only the CannotAttackAlone creature -> REJECTED!
            assert!(
                after_p0
                    .advance(GameInput {
                        basis: after_p0.basis().clone(),
                        actor: P1,
                        command: GameCommand::Reply {
                            decision: dec_p1.id(),
                            choice: DecisionReply::DeclareAttackers(vec![]),
                        },
                    })
                    .is_err(),
                "CR 805.10b: CannotAttackAlone must be rejected when teammate declares no attacker"
            );
            // When P1 also attacks with Menace Raider, combined declaration succeeds!
            let after_attack = after_p0
                .advance(GameInput {
                    basis: after_p0.basis().clone(),
                    actor: P1,
                    command: GameCommand::Reply {
                        decision: dec_p1.id(),
                        choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                            attacker: menace_id,
                            defender: P2,
                            defending_planeswalker: None,
                        }]),
                    },
                })
                .expect("CR 805.10b: CannotAttackAlone paired with teammate attacker must succeed")
                .into_state();
            assert_eq!(
                after_attack
                    .execution()
                    .combat()
                    .unwrap()
                    .attackers()
                    .count(),
                2
            );

            // Advance to Declare Blockers for Team 1 (P2 + P3).
            let blk = advance_to_combat_decision(after_attack);
            let p2_bear_id = find_card(&blk, p2_bear);
            let p3_bear_id = find_card(&blk, p3_bear);
            let dec_p2 = blk.pending_decision().expect("P2 declare blockers");
            assert_eq!(dec_p2.chooser(), P2);
            // P2 stages blocking the Menace attacker with 1 Bear (split-team Menace).
            let after_p2 = blk
                .advance(GameInput {
                    basis: blk.basis().clone(),
                    actor: P2,
                    command: GameCommand::Reply {
                        decision: dec_p2.id(),
                        choice: DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                            blocker: p2_bear_id,
                            attacker: menace_id,
                        }]),
                    },
                })
                .expect("CR 805.10d: P2 may stage 1 blocker on Menace when P3 also has a blocker")
                .into_state();
            let dec_p3 = after_p2.pending_decision().expect("P3 declare blockers");
            assert_eq!(dec_p3.chooser(), P3);
            // If P3 fails to supply the second blocker on Menace -> REJECTED!
            assert!(
                after_p2
                    .advance(GameInput {
                        basis: after_p2.basis().clone(),
                        actor: P3,
                        command: GameCommand::Reply {
                            decision: dec_p3.id(),
                            choice: DecisionReply::DeclareBlockers(vec![]),
                        },
                    })
                    .is_err(),
                "CR 805.10d: solo blocker on Menace must be rejected when P3 declines to help block"
            );
            // When P3 also blocks Menace -> ACCEPTED!
            let after_block = after_p2
                .advance(GameInput {
                    basis: after_p2.basis().clone(),
                    actor: P3,
                    command: GameCommand::Reply {
                        decision: dec_p3.id(),
                        choice: DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                            blocker: p3_bear_id,
                            attacker: menace_id,
                        }]),
                    },
                })
                .expect("CR 805.10d: split-team Menace block (P2 + P3) must succeed")
                .into_state();
            let menace_att = after_block
                .execution()
                .combat()
                .unwrap()
                .attackers()
                .find(|a| a.combatant().object() == menace_id)
                .expect("menace attacker");
            assert_eq!(menace_att.block_status(), BlockStatus::Blocked);
            assert_eq!(
                after_block
                    .execution()
                    .combat()
                    .unwrap()
                    .blockers()
                    .filter(|b| b.attackers().contains(&menace_id))
                    .count(),
                2
            );
        }

        // --- Subtest B (#2b + #3b): Global Silent Arbiter + Split-team CannotBlockAlone ---
        {
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1, P2, P3] {
                for _ in 0..3 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            let p0_bear = CardId(cid);
            cid += 1;
            let p1_bear = CardId(cid);
            cid += 1;
            let arbiter_cid = CardId(cid);
            cards.extend([
                SeedCard {
                    card: p0_bear,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: bear_p.clone(),
                },
                SeedCard {
                    card: p1_bear,
                    owner: P1,
                    destination: ObjectDestination::Battlefield { controller: P1 },
                    program: bear_p.clone(),
                },
                SeedCard {
                    card: arbiter_cid,
                    owner: P2,
                    destination: ObjectDestination::Battlefield { controller: P2 },
                    program: silent_arbiter,
                },
            ]);
            let game = build_2hg_game(
                &v,
                cards,
                vec![p0_bear, p1_bear, arbiter_cid],
                vec![],
                TurnStart {
                    number: 1,
                    step: Step::Untap,
                },
            );
            let game = advance_to_combat_decision(game);
            let p0_b = find_card(&game, p0_bear);
            let p1_b = find_card(&game, p1_bear);
            let dec_p0 = game.pending_decision().expect("P0 declare attackers");
            let after_p0 = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P0,
                    command: GameCommand::Reply {
                        decision: dec_p0.id(),
                        choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                            attacker: p0_b,
                            defender: P2,
                            defending_planeswalker: None,
                        }]),
                    },
                })
                .expect("P0 stages 1 attacker")
                .into_state();
            let dec_p1 = after_p0.pending_decision().expect("P1 declare attackers");
            // Silent Arbiter forbids Team 0 from attacking with 2 creatures across P0 + P1!
            assert!(
                after_p0
                    .advance(GameInput {
                        basis: after_p0.basis().clone(),
                        actor: P1,
                        command: GameCommand::Reply {
                            decision: dec_p1.id(),
                            choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                                attacker: p1_b,
                                defender: P2,
                                defending_planeswalker: None,
                            }]),
                        },
                    })
                    .is_err(),
                "CR 805.10b: Silent Arbiter must forbid 1 attacker from P0 + 1 attacker from P1"
            );
            // Declaring 0 from P1 succeeds with 1 total attacker.
            let ok = after_p0
                .advance(GameInput {
                    basis: after_p0.basis().clone(),
                    actor: P1,
                    command: GameCommand::Reply {
                        decision: dec_p1.id(),
                        choice: DecisionReply::DeclareAttackers(vec![]),
                    },
                })
                .expect("1 combined attacker under Silent Arbiter succeeds")
                .into_state();
            assert_eq!(ok.execution().combat().unwrap().attackers().count(), 1);
        }

        // --- Subtest C (#2c + #3b): Attack-tax rollback leaves 0 leaked taps + CannotBlockAlone ---
        {
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1, P2, P3] {
                for _ in 0..3 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            let p0_bear = CardId(cid);
            cid += 1;
            let p1_bear = CardId(cid);
            cid += 1;
            let prop_cid = CardId(cid);
            cid += 1;
            let p2_shy = CardId(cid);
            cid += 1;
            let p3_bear = CardId(cid);
            cards.extend([
                SeedCard {
                    card: p0_bear,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: bear_p.clone(),
                },
                SeedCard {
                    card: p1_bear,
                    owner: P1,
                    destination: ObjectDestination::Battlefield { controller: P1 },
                    program: bear_p.clone(),
                },
                SeedCard {
                    card: prop_cid,
                    owner: P2,
                    destination: ObjectDestination::Battlefield { controller: P2 },
                    program: propaganda,
                },
                SeedCard {
                    card: p2_shy,
                    owner: P2,
                    destination: ObjectDestination::Battlefield { controller: P2 },
                    program: cant_block_alone,
                },
                SeedCard {
                    card: p3_bear,
                    owner: P3,
                    destination: ObjectDestination::Battlefield { controller: P3 },
                    program: bear_p,
                },
            ]);
            let game = build_2hg_game(
                &v,
                cards,
                vec![p0_bear, p1_bear, prop_cid, p2_shy, p3_bear],
                vec![],
                TurnStart {
                    number: 1,
                    step: Step::Untap,
                },
            );
            let game = advance_to_combat_decision(game);
            let p0_b = find_card(&game, p0_bear);
            let p1_b = find_card(&game, p1_bear);
            // P0 attacks P2 (taxed by Propaganda), P1 attacks P3 (untaxed).
            let dec_p0 = game.pending_decision().expect("P0 attackers");
            let after_p0 = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P0,
                    command: GameCommand::Reply {
                        decision: dec_p0.id(),
                        choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                            attacker: p0_b,
                            defender: P2,
                            defending_planeswalker: None,
                        }]),
                    },
                })
                .expect("P0 stages taxed attack")
                .into_state();
            // P0's bear must NOT be tapped before the full team declares!
            assert_eq!(
                after_p0
                    .execution()
                    .window()
                    .cards()
                    .get(p0_b)
                    .unwrap()
                    .tapped(),
                Some(false)
            );
            let dec_p1 = after_p0.pending_decision().expect("P1 attackers");
            let paying = after_p0
                .advance(GameInput {
                    basis: after_p0.basis().clone(),
                    actor: P1,
                    command: GameCommand::Reply {
                        decision: dec_p1.id(),
                        choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                            attacker: p1_b,
                            defender: P3,
                            defending_planeswalker: None,
                        }]),
                    },
                })
                .expect("triggers Propaganda payment for P0")
                .into_state();
            let pay_dec = paying.pending_decision().expect("attack payment prompt");
            assert_eq!(pay_dec.chooser(), P0);
            // P0 chooses RedeclareAttackers -> ENTIRE team declaration rolls back with ZERO leaked taps!
            let rolled_back = paying
                .advance(GameInput {
                    basis: paying.basis().clone(),
                    actor: P0,
                    command: GameCommand::Reply {
                        decision: pay_dec.id(),
                        choice: DecisionReply::RedeclareAttackers,
                    },
                })
                .expect("redeclare attackers rolls back full team")
                .into_state();
            assert_eq!(
                rolled_back
                    .execution()
                    .window()
                    .cards()
                    .get(p0_b)
                    .unwrap()
                    .tapped(),
                Some(false),
                "P0's creature must be untapped after team attack-tax rollback"
            );
            assert_eq!(
                rolled_back
                    .execution()
                    .window()
                    .cards()
                    .get(p1_b)
                    .unwrap()
                    .tapped(),
                Some(false),
                "P1's creature must be untapped after team attack-tax rollback"
            );
            // Now attack P3 cleanly so we can test CannotBlockAlone across P2 + P3.
            let dec_p0_retry = rolled_back.pending_decision().expect("P0 retry");
            let after_p0_retry = rolled_back
                .advance(GameInput {
                    basis: rolled_back.basis().clone(),
                    actor: P0,
                    command: GameCommand::Reply {
                        decision: dec_p0_retry.id(),
                        choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                            attacker: p0_b,
                            defender: P3,
                            defending_planeswalker: None,
                        }]),
                    },
                })
                .unwrap()
                .into_state();
            let dec_p1_retry = after_p0_retry.pending_decision().expect("P1 retry");
            let attacked = after_p0_retry
                .advance(GameInput {
                    basis: after_p0_retry.basis().clone(),
                    actor: P1,
                    command: GameCommand::Reply {
                        decision: dec_p1_retry.id(),
                        choice: DecisionReply::DeclareAttackers(vec![]),
                    },
                })
                .unwrap()
                .into_state();
            let blk = advance_to_combat_decision(attacked);
            let shy_id = find_card(&blk, p2_shy);
            let p3_b = find_card(&blk, p3_bear);
            let dec_p2 = blk.pending_decision().expect("P2 blockers");
            let after_p2 = blk
                .advance(GameInput {
                    basis: blk.basis().clone(),
                    actor: P2,
                    command: GameCommand::Reply {
                        decision: dec_p2.id(),
                        choice: DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                            blocker: shy_id,
                            attacker: p0_b,
                        }]),
                    },
                })
                .expect("P2 stages CannotBlockAlone")
                .into_state();
            let dec_p3 = after_p2.pending_decision().expect("P3 blockers");
            // P3 declaring no blockers leaves Shy Guard blocking alone -> REJECTED!
            assert!(
                after_p2
                    .advance(GameInput {
                        basis: after_p2.basis().clone(),
                        actor: P3,
                        command: GameCommand::Reply {
                            decision: dec_p3.id(),
                            choice: DecisionReply::DeclareBlockers(vec![]),
                        },
                    })
                    .is_err(),
                "CR 805.10d: CannotBlockAlone must be rejected if teammate does not also block"
            );
            // P3 also blocking satisfies CannotBlockAlone!
            let blocked = after_p2
                .advance(GameInput {
                    basis: after_p2.basis().clone(),
                    actor: P3,
                    command: GameCommand::Reply {
                        decision: dec_p3.id(),
                        choice: DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                            blocker: p3_b,
                            attacker: p0_b,
                        }]),
                    },
                })
                .expect("CR 805.10d: CannotBlockAlone paired with teammate blocker must succeed")
                .into_state();
            assert_eq!(blocked.execution().combat().unwrap().blockers().count(), 2);
        }
    });
}

#[test]
fn review_v1_team_cannot_lose_and_team_poison_prevention() {
    with_large_stack(|| {
        let v = vocab();
        let plains = plain_land(&v);
        let platinum_angel = compile_spec(
            &v,
            &CardSpec {
                name: "Platinum Angel",
                type_line: "Artifact Creature \u{2014} Giant",
                mana_cost: Some("{7}"),
                pt: Some(("4", "4")),
                oracle_text: "Flying\nYou can't lose the game and your opponents can't win the game.",
            },
        );
        let poison_shield = compile_spec(
            &v,
            &CardSpec {
                name: "Melira Shield",
                type_line: "Creature \u{2014} Human",
                mana_cost: Some("{1}{G}"),
                pt: Some(("2", "2")),
                oracle_text: "You can't get poison counters.",
            },
        );
        let lava_axe_30 = compile_spec(
            &v,
            &CardSpec {
                name: "Mega Drain",
                type_line: "Sorcery",
                mana_cost: Some("{B}"),
                pt: None,
                oracle_text: "Target player loses 30 life.",
            },
        );
        let poison_strike = compile_spec(
            &v,
            &CardSpec {
                name: "Venom Burst",
                type_line: "Sorcery",
                mana_cost: Some("{B}"),
                pt: None,
                oracle_text: "Target player gets five poison counters.",
            },
        );

        let mut cards = Vec::new();
        let mut cid = 1u64;
        for seat in [P0, P1, P2, P3] {
            for _ in 0..3 {
                cards.push(SeedCard {
                    card: CardId(cid),
                    owner: seat,
                    destination: ObjectDestination::LibraryTop,
                    program: plains.clone(),
                });
                cid += 1;
            }
        }
        let angel_cid = CardId(cid);
        cid += 1;
        let shield_cid = CardId(cid);
        cid += 1;
        let drain_cid = CardId(cid);
        cid += 1;
        let poison_cid = CardId(cid);
        cards.extend([
            SeedCard {
                card: angel_cid,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: platinum_angel,
            },
            SeedCard {
                card: shield_cid,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: poison_shield,
            },
            SeedCard {
                card: drain_cid,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: lava_axe_30,
            },
            SeedCard {
                card: poison_cid,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: poison_strike,
            },
        ]);

        let mut game = build_2hg_game(
            &v,
            cards,
            vec![angel_cid, shield_cid],
            vec![FloatingMana {
                player: P0,
                mana_type: ManaType::Black,
                amount: 2.into(),
            }],
            TurnStart {
                number: 1,
                step: Step::PrecombatMain,
            },
        );

        // 1. CR 810.8a: Target P1 (teammate of Platinum Angel's controller P0) to lose 30 life.
        //    Team 0 drops to 0 life, yet Platinum Angel on P0 prevents BOTH P0 and P1 from losing!
        let drain_obj = find_card(&game, drain_cid);
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: drain_obj,
                    target: spellwake_engine::targets::TargetRef::Player(P1),
                    payment: spend(&[(ManaType::Black, 1)]),
                },
            })
            .expect("cast 30 life loss on P1")
            .into_state();
        for _ in 0..8 {
            if game.execution().window().entries().is_empty() {
                break;
            }
            game = pass_one(&game);
        }
        assert_eq!(game.execution().life_total(P0).cloned(), Some(0.into()));
        assert_eq!(game.execution().life_total(P1).cloned(), Some(0.into()));
        assert!(
            game.conclusion().is_none(),
            "CR 810.8a: Platinum Angel controlled by P0 must protect the entire team at 0 life"
        );
        assert!(game.execution().window().participants().contains(&P0));
        assert!(game.execution().window().participants().contains(&P1));

        // 2. CR 810.10c: Target P1 (teammate of Melira Shield's controller P0) with 5 poison counters.
        //    Because P0 can't get poison counters, P1 cannot get poison counters either!
        let poison_obj = find_card(&game, poison_cid);
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: poison_obj,
                    target: spellwake_engine::targets::TargetRef::Player(P1),
                    payment: spend(&[(ManaType::Black, 1)]),
                },
            })
            .expect("cast 5 poison on P1")
            .into_state();
        for _ in 0..8 {
            if game.execution().window().entries().is_empty() {
                break;
            }
            game = pass_one(&game);
        }
        assert_eq!(
            game.execution().poison_counters(P0),
            0.into(),
            "CR 810.10c: P0 must receive 0 poison"
        );
        assert_eq!(
            game.execution().poison_counters(P1),
            0.into(),
            "CR 810.10c: Teammate P1 must also be protected from poison counters"
        );
    });
}

#[test]
fn review_v1_turn_skip_step_skip_dedup_and_living_skip_semantics() {
    with_large_stack(|| {
        let v = vocab();
        let plains = plain_land(&v);
        let skip_each_draw = compile_spec(
            &v,
            &CardSpec {
                name: "Collective Drought",
                type_line: "Sorcery",
                mana_cost: Some("{U}"),
                pt: None,
                oracle_text: "Each player skips their next draw step.",
            },
        );
        let skip_target_draw = compile_spec(
            &v,
            &CardSpec {
                name: "Single Drought",
                type_line: "Sorcery",
                mana_cost: Some("{U}"),
                pt: None,
                oracle_text: "Target player skips their next draw step.",
            },
        );
        let skip_target_turn = compile_spec(
            &v,
            &CardSpec {
                name: "Time Freeze",
                type_line: "Sorcery",
                mana_cost: Some("{U}"),
                pt: None,
                oracle_text: "Target player skips their next turn.",
            },
        );

        // --- Subtest A (#7): Single "Each player skips their next draw step" skips ONLY 1 draw step
        // per team, whereas TWO independent spells targeting P0 and P1 skip TWO draw steps! ---
        {
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1, P2, P3] {
                for _ in 0..8 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            let each_cid = CardId(cid);
            cards.push(SeedCard {
                card: each_cid,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: skip_each_draw,
            });
            let mut game = build_2hg_game(
                &v,
                cards,
                vec![],
                vec![FloatingMana {
                    player: P0,
                    mana_type: ManaType::Blue,
                    amount: 1.into(),
                }],
                TurnStart {
                    number: 1,
                    step: Step::PrecombatMain,
                },
            );
            let each_obj = find_card(&game, each_cid);
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P0,
                    command: GameCommand::CastPaid {
                        spell: each_obj,
                        target: spellwake_engine::targets::TargetRef::Player(P0),
                        payment: spend(&[(ManaType::Blue, 1)]),
                    },
                })
                .or_else(|_| {
                    game.advance(GameInput {
                        basis: game.basis().clone(),
                        actor: P0,
                        command: GameCommand::CastUntargeted {
                            spell: each_obj,
                            payment: Some(spend(&[(ManaType::Blue, 1)])),
                        },
                    })
                })
                .expect("cast Collective Drought")
                .into_state();
            for _ in 0..8 {
                if game.execution().window().entries().is_empty() {
                    break;
                }
                game = pass_one(&game);
            }
            // Turn 2 (Team 1): Team 1 skips Turn 2 draw step -> 0 cards in hand.
            game = pass_to_step(game, 2, Step::PrecombatMain);
            assert_eq!(game.execution().active_team_seats(), vec![P2, P3]);
            assert_eq!(hand_count(&game, P2), 0);
            assert_eq!(hand_count(&game, P3), 0);
            // Turn 3 (Team 0): Team 0 skips Turn 3 draw step -> 0 cards in hand.
            game = pass_to_step(game, 3, Step::PrecombatMain);
            assert_eq!(game.execution().active_team_seats(), vec![P0, P1]);
            assert_eq!(hand_count(&game, P0), 0);
            assert_eq!(hand_count(&game, P1), 0);
            // Turn 4 (Team 1): Single effect must NOT have skipped a 2nd draw step -> both draw!
            game = pass_to_step(game, 4, Step::PrecombatMain);
            assert_eq!(hand_count(&game, P2), 1);
            assert_eq!(hand_count(&game, P3), 1);
            // Turn 5 (Team 0): Both P0 and P1 draw!
            game = pass_to_step(game, 5, Step::PrecombatMain);
            assert_eq!(hand_count(&game, P0), 1);
            assert_eq!(hand_count(&game, P1), 1);
        }

        // --- Subtest B (#7 independent effects): Two separate "Target player skips their next draw step"
        // targeting P0 and P1 must skip TWO Team 0 draw steps (CR 614.10a)! ---
        {
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1, P2, P3] {
                for _ in 0..8 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            let s1 = CardId(cid);
            cid += 1;
            let s2 = CardId(cid);
            cards.extend([
                SeedCard {
                    card: s1,
                    owner: P0,
                    destination: ObjectDestination::Hand,
                    program: skip_target_draw.clone(),
                },
                SeedCard {
                    card: s2,
                    owner: P0,
                    destination: ObjectDestination::Hand,
                    program: skip_target_draw,
                },
            ]);
            let mut game = build_2hg_game(
                &v,
                cards,
                vec![],
                vec![FloatingMana {
                    player: P0,
                    mana_type: ManaType::Blue,
                    amount: 2.into(),
                }],
                TurnStart {
                    number: 1,
                    step: Step::PrecombatMain,
                },
            );
            for (scid, tgt) in [(s1, P0), (s2, P1)] {
                let obj = find_card(&game, scid);
                game = game
                    .advance(GameInput {
                        basis: game.basis().clone(),
                        actor: P0,
                        command: GameCommand::CastPaid {
                            spell: obj,
                            target: spellwake_engine::targets::TargetRef::Player(tgt),
                            payment: spend(&[(ManaType::Blue, 1)]),
                        },
                    })
                    .expect("cast Single Drought")
                    .into_state();
                for _ in 0..8 {
                    if game.execution().window().entries().is_empty() {
                        break;
                    }
                    game = pass_one(&game);
                }
            }
            // Turn 3 (Team 0's 1st next turn): draw skipped (1st effect consumed).
            game = pass_to_step(game, 3, Step::PrecombatMain);
            assert_eq!(hand_count(&game, P0), 0);
            assert_eq!(hand_count(&game, P1), 0);
            // Turn 5 (Team 0's 2nd next turn): draw ALSO skipped (2nd independent effect consumed)!
            game = pass_to_step(game, 5, Step::PrecombatMain);
            assert_eq!(hand_count(&game, P0), 0);
            assert_eq!(hand_count(&game, P1), 0);
            // Turn 7 (Team 0's 3rd next turn): both draw normally.
            game = pass_to_step(game, 7, Step::PrecombatMain);
            assert_eq!(hand_count(&game, P0), 1);
            assert_eq!(hand_count(&game, P1), 1);
        }

        // --- Subtest C (#6 + #8): Skipping Team 1's turn advances to Team 0 (not P3 on Team 1)
        // and does not mark living skipped players as departed in `skipped_turns` ---
        {
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1, P2, P3] {
                for _ in 0..6 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            let freeze_cid = CardId(cid);
            cards.push(SeedCard {
                card: freeze_cid,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: skip_target_turn,
            });
            let mut game = build_2hg_game(
                &v,
                cards,
                vec![],
                vec![FloatingMana {
                    player: P0,
                    mana_type: ManaType::Blue,
                    amount: 1.into(),
                }],
                TurnStart {
                    number: 1,
                    step: Step::PrecombatMain,
                },
            );
            let freeze_obj = find_card(&game, freeze_cid);
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P0,
                    command: GameCommand::CastPaid {
                        spell: freeze_obj,
                        target: spellwake_engine::targets::TargetRef::Player(P2),
                        payment: spend(&[(ManaType::Blue, 1)]),
                    },
                })
                .expect("cast Time Freeze on P2")
                .into_state();
            for _ in 0..8 {
                if game.execution().window().entries().is_empty() {
                    break;
                }
                game = pass_one(&game);
            }
            // Team 1's turn is skipped -> Turn 2 goes to Team 0 [P0, P1]!
            game = pass_to_step(game, 2, Step::PrecombatMain);
            assert_eq!(
                game.execution().active_team_seats(),
                vec![P0, P1],
                "CR 805.8: Skipping Team 1's turn must return to Team 0, never re-select Team 1"
            );
            // Turn 3 returns cleanly to Team 1 [P2, P3].
            game = pass_to_step(game, 3, Step::PrecombatMain);
            assert_eq!(game.execution().active_team_seats(), vec![P2, P3]);
        }
    });
}

#[test]
fn review_v1_apnap_triggers_step_multiplicity_entering_attacking_and_live_state() {
    with_large_stack(|| {
        let v = vocab();
        let plains = plain_land(&v);
        let bear_p = bear(&v);
        let p0_upkeep_gain = compile_spec(
            &v,
            &CardSpec {
                name: "Dawn Charm A",
                type_line: "Enchantment",
                mana_cost: Some("{W}"),
                pt: None,
                oracle_text: "At the beginning of your upkeep, you gain 1 life.",
            },
        );
        let p1_upkeep_gain = compile_spec(
            &v,
            &CardSpec {
                name: "Dawn Charm B",
                type_line: "Enchantment",
                mana_cost: Some("{W}"),
                pt: None,
                oracle_text: "At the beginning of your upkeep, you gain 2 life.",
            },
        );
        let opp_upkeep_source_only = compile_spec(
            &v,
            &CardSpec {
                name: "Watchful Relic",
                type_line: "Enchantment",
                mana_cost: Some("{W}"),
                pt: None,
                oracle_text: "At the beginning of each opponent's upkeep, you gain 1 life.",
            },
        );
        let opp_upkeep_that_player = compile_spec(
            &v,
            &CardSpec {
                name: "Painful Relic",
                type_line: "Enchantment",
                mana_cost: Some("{B}"),
                pt: None,
                oracle_text: "At the beginning of each opponent's upkeep, that player loses 1 life.",
            },
        );
        let squad_captain = compile_spec(
            &v,
            &CardSpec {
                name: "Squad Captain",
                type_line: "Creature \u{2014} Human Soldier",
                mana_cost: Some("{2}{W}"),
                pt: Some(("2", "2")),
                oracle_text: "Whenever Squad Captain attacks, create a 1/1 white Soldier creature token that's tapped and attacking.",
            },
        );

        let mut cards = Vec::new();
        let mut cid = 1u64;
        for seat in [P0, P1, P2, P3] {
            for _ in 0..4 {
                cards.push(SeedCard {
                    card: CardId(cid),
                    owner: seat,
                    destination: ObjectDestination::LibraryTop,
                    program: plains.clone(),
                });
                cid += 1;
            }
        }
        let charm_a = CardId(cid);
        cid += 1;
        let charm_b = CardId(cid);
        cid += 1;
        let watch_c = CardId(cid);
        cid += 1;
        let pain_c = CardId(cid);
        cid += 1;
        let captain_c = CardId(cid);
        cid += 1;
        let bear_c = CardId(cid);
        cards.extend([
            SeedCard {
                card: charm_a,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: p0_upkeep_gain,
            },
            SeedCard {
                card: charm_b,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: p1_upkeep_gain,
            },
            SeedCard {
                card: watch_c,
                owner: P2,
                destination: ObjectDestination::Battlefield { controller: P2 },
                program: opp_upkeep_source_only,
            },
            SeedCard {
                card: pain_c,
                owner: P2,
                destination: ObjectDestination::Battlefield { controller: P2 },
                program: opp_upkeep_that_player,
            },
            SeedCard {
                card: captain_c,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: squad_captain,
            },
            SeedCard {
                card: bear_c,
                owner: P2,
                destination: ObjectDestination::Battlefield { controller: P2 },
                program: bear_p,
            },
        ]);

        // Start at Turn 1 Untap -> verifies #15 (CR 103.8b Turn 1 draw skip), #9 (CR 805.7 team
        // trigger ordering), #10 (CR 805.4d step multiplicity), #14 (live shared_team_turn()),
        // and #11 (non-lead teammate P1 creating tapped-and-attacking token).
        let mut game = build_2hg_game(
            &v,
            cards,
            vec![charm_a, charm_b, watch_c, pain_c, captain_c, bear_c],
            vec![],
            TurnStart {
                number: 1,
                step: Step::Untap,
            },
        );

        // 1. #9: Team 0 (P0 + P1) has 2 simultaneous upkeep triggers (1 controlled by P0, 1 by P1).
        //    CR 805.7 must present BOTH in a SINGLE TriggerOrder decision for Team 0!
        let dec = game
            .pending_decision()
            .expect("CR 805.7 team trigger order decision at Turn 1 upkeep");
        let RuleFrame::Triggers(order) = dec.frame() else {
            panic!("expected TriggerOrder frame, got {:?}", dec.frame());
        };
        assert_eq!(
            order.instances().len(),
            2,
            "CR 805.7: P0 and P1 simultaneous triggers must be ordered together in one team frame"
        );
        // Put them in reverse order and submit!
        let mut rev = order.instances().to_vec();
        rev.reverse();
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: dec.chooser(),
                command: GameCommand::Reply {
                    decision: dec.id(),
                    choice: DecisionReply::OrderTriggers(rev),
                },
            })
            .expect("team trigger order succeeds")
            .into_state();

        // If Team 1 (P2) also has multiple triggers (Watchful Relic x1 + Painful Relic x2 = 3),
        // order them too!
        if let Some(dec2) = game.pending_decision() {
            let RuleFrame::Triggers(order2) = dec2.frame() else {
                panic!("expected P2 TriggerOrder frame, got {:?}", dec2.frame());
            };
            // #10: Watchful Relic ("you gain 1 life", no step-player ref) fires ONCE;
            //      Painful Relic ("that player loses 1 life") fires TWICE (once per active head) => 3 total!
            assert_eq!(
                order2.instances().len(),
                3,
                "CR 805.4d: 1 source-only upkeep trigger + 2 'that player' upkeep triggers = 3"
            );
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: dec2.chooser(),
                    command: GameCommand::Reply {
                        decision: dec2.id(),
                        choice: DecisionReply::OrderTriggers(order2.instances().to_vec()),
                    },
                })
                .expect("P2 orders opponent upkeep triggers")
                .into_state();
        }
        // Verify each Team 0 trigger preserved its actual individual controller (P0 and P1) on the stack!
        let stack_controllers: BTreeSet<SeatId> = game
            .execution()
            .window()
            .entries()
            .iter()
            .map(|e| e.controller())
            .collect();
        assert!(stack_controllers.contains(&P0));
        assert!(stack_controllers.contains(&P1));

        // 2. #14: Verify `game.shared_team_turn()` tracks live priority team across passes!
        assert_eq!(
            game.shared_team_turn().unwrap().priority_team(),
            Some(TeamId(0))
        );
        game = pass_one(&game); // P0 passes -> still Team 0
        assert_eq!(
            game.shared_team_turn().unwrap().priority_team(),
            Some(TeamId(0))
        );
        game = pass_one(&game); // P1 passes -> now Team 1!
        assert_eq!(
            game.shared_team_turn().unwrap().priority_team(),
            Some(TeamId(1)),
            "GameState::shared_team_turn() must reflect live priority team after Team 0 passes"
        );

        // Advance to Turn 1 PrecombatMain (resolving all upkeep triggers and skipping Turn 1 draw!).
        game = pass_to_step(game, 1, Step::PrecombatMain);
        // #15: CR 103.8b — Turn 1 draw step was skipped even on scheduled initialization!
        assert_eq!(
            hand_count(&game, P0),
            0,
            "CR 103.8b: scheduled 2HG must skip Turn 1 draw for P0"
        );
        assert_eq!(
            hand_count(&game, P1),
            0,
            "CR 103.8b: scheduled 2HG must skip Turn 1 draw for P1"
        );
        // Verify life totals from upkeep triggers:
        // Team 0: 30 + 1 (P0) + 2 (P1) - 1 (Painful on P0) - 1 (Painful on P1) = 31.
        // Team 1: 30 + 1 (Watchful Relic fired ONCE, not twice!) = 31.
        assert_eq!(game.execution().life_total(P0).cloned(), Some(31.into()));
        assert_eq!(game.execution().life_total(P2).cloned(), Some(31.into()));

        // 3. #11: Non-lead teammate P1 attacks with Squad Captain -> created Soldier token enters
        //    tapped and attacking inside `CombatState`!
        game = advance_to_combat_decision(game);
        let cap_id = find_card(&game, captain_c);
        let dec_att = game.pending_decision().expect("P1 declare attackers");
        assert_eq!(dec_att.chooser(), P1);
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: P1,
                command: GameCommand::Reply {
                    decision: dec_att.id(),
                    choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                        attacker: cap_id,
                        defender: P2,
                        defending_planeswalker: None,
                    }]),
                },
            })
            .expect("P1 attacks with Squad Captain")
            .into_state();
        // Resolve the attack trigger (including P1's TokenDefender choice between P2 and P3)!
        for _ in 0..16 {
            if let Some(dec) = game.pending_decision() {
                let actor = dec.chooser();
                let id = dec.id();
                match dec.frame() {
                    RuleFrame::TokenDefender(_) => {
                        assert_eq!(actor, P1);
                        game = game
                            .advance(GameInput {
                                basis: game.basis().clone(),
                                actor,
                                command: GameCommand::Reply {
                                    decision: id,
                                    choice: DecisionReply::TokenDefender(
                                        spellwake_engine::targets::TargetRef::Player(P2),
                                    ),
                                },
                            })
                            .expect("P1 chooses defender for attacking Soldier token")
                            .into_state();
                        continue;
                    }
                    other => panic!(
                        "unexpected pending decision during Squad Captain trigger: {other:?}"
                    ),
                }
            }
            if game.execution().window().entries().is_empty() {
                break;
            }
            game = pass_one(&game);
        }
        assert_eq!(
            game.execution().combat().unwrap().attackers().count(),
            2,
            "CR 805.10: Non-lead teammate P1's tapped-and-attacking token must join CombatState"
        );
    });
}

#[test]
fn review_v1_nonlead_teammate_through_next_turn_expires_at_team_cleanup() {
    with_large_stack(|| {
        let v = vocab();
        let plains = plain_land(&v);
        let bear_p = bear(&v);
        // Non-lead teammate P1 casts a `ThroughControllerNextTurn` buff on Turn 1.
        // Under CR 805.4, it must stay active through Turn 2 (Team 1) and Turn 3 (Team 0),
        // then expire at Turn 3's Cleanup (Team 0's next turn) — NOT persist indefinitely!
        let through_next = compile_spec(
            &v,
            &CardSpec {
                name: "Team Boon",
                type_line: "Sorcery",
                mana_cost: Some("{G}"),
                pt: None,
                oracle_text: "Target creature gets +2/+2 until the end of your next turn.",
            },
        );
        let mut cards = Vec::new();
        let mut cid = 1u64;
        for seat in [P0, P1, P2, P3] {
            for _ in 0..6 {
                cards.push(SeedCard {
                    card: CardId(cid),
                    owner: seat,
                    destination: ObjectDestination::LibraryTop,
                    program: plains.clone(),
                });
                cid += 1;
            }
        }
        let bear_cid = CardId(cid);
        cid += 1;
        let boon_cid = CardId(cid);
        cards.extend([
            SeedCard {
                card: bear_cid,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: bear_p,
            },
            SeedCard {
                card: boon_cid,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: through_next,
            },
        ]);
        let mut game = build_2hg_game(
            &v,
            cards,
            vec![bear_cid],
            vec![FloatingMana {
                player: P1,
                mana_type: ManaType::Green,
                amount: 1.into(),
            }],
            TurnStart {
                number: 1,
                step: Step::PrecombatMain,
            },
        );
        let bear_id = find_card(&game, bear_cid);
        let boon_id = find_card(&game, boon_cid);
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: P1,
                command: GameCommand::CastPaid {
                    spell: boon_id,
                    target: spellwake_engine::targets::TargetRef::Object(bear_id),
                    payment: spend(&[(ManaType::Green, 1)]),
                },
            })
            .expect("P1 casts Team Boon")
            .into_state();
        for _ in 0..8 {
            if game.execution().window().entries().is_empty() {
                break;
            }
            game = pass_one(&game);
        }
        // Turn 1: buffed to 4/4.
        let pt1 = game
            .execution()
            .evaluated_characteristics()
            .unwrap()
            .get(bear_id)
            .unwrap()
            .power_toughness
            .clone()
            .unwrap();
        assert_eq!(pt1.derived.power, 4.into());
        // Turn 2 (Team 1): still buffed to 4/4.
        game = pass_to_step(game, 2, Step::PrecombatMain);
        let pt2 = game
            .execution()
            .evaluated_characteristics()
            .unwrap()
            .get(bear_id)
            .unwrap()
            .power_toughness
            .clone()
            .unwrap();
        assert_eq!(pt2.derived.power, 4.into());
        // Turn 3 (Team 0's next turn): still buffed during PrecombatMain!
        game = pass_to_step(game, 3, Step::PrecombatMain);
        let pt3 = game
            .execution()
            .evaluated_characteristics()
            .unwrap()
            .get(bear_id)
            .unwrap()
            .power_toughness
            .clone()
            .unwrap();
        assert_eq!(pt3.derived.power, 4.into());
        // Turn 4 (after Turn 3 Cleanup): MUST have expired back to 2/2 even though P0 is lead seat!
        game = pass_to_step(game, 4, Step::PrecombatMain);
        let pt4 = game
            .execution()
            .evaluated_characteristics()
            .unwrap()
            .get(bear_id)
            .unwrap()
            .power_toughness
            .clone()
            .unwrap();
        assert_eq!(
            pt4.derived.power,
            2.into(),
            "CR 805.4: ThroughNextTurn for non-lead teammate P1 must expire at Team 0's next cleanup"
        );
    });
}

#[test]
fn review_v2_deadlock_prevention_tax_rollback_and_silent_arbiter_team_maximization() {
    with_large_stack(|| {
        let v = vocab();
        let plains = plain_land(&v);
        let bear_p = bear(&v);
        let menace = compile_spec(
            &v,
            &CardSpec {
                name: "Menace Raider",
                type_line: "Creature \u{2014} Goblin",
                mana_cost: Some("{2}{R}"),
                pt: Some(("3", "2")),
                oracle_text: "Menace",
            },
        );
        let cant_attack_alone = compile_spec(
            &v,
            &CardSpec {
                name: "Team Charger",
                type_line: "Creature \u{2014} Human Soldier",
                mana_cost: Some("{1}{W}"),
                pt: Some(("3", "2")),
                oracle_text: "Team Charger can't attack alone.",
            },
        );
        let must_attack_alone = compile_spec(
            &v,
            &CardSpec {
                name: "Lone Wolf",
                type_line: "Creature \u{2014} Giant",
                mana_cost: Some("{3}{G}"),
                pt: Some(("4", "4")),
                oracle_text: "Lone Wolf can only attack or block alone.",
            },
        );
        let propaganda = compile_spec(
            &v,
            &CardSpec {
                name: "Propaganda",
                type_line: "Enchantment",
                mana_cost: Some("{2}{U}"),
                pt: None,
                oracle_text: "Creatures can't attack you unless their controller pays {2} for each creature they control that's attacking you.",
            },
        );
        let silent_arbiter = compile_spec(
            &v,
            &CardSpec {
                name: "Silent Arbiter",
                type_line: "Artifact Creature \u{2014} Giant",
                mana_cost: Some("{4}"),
                pt: Some(("1", "5")),
                oracle_text: "No more than one creature can attack each combat.\nNo more than one creature can block each combat.",
            },
        );
        let must_attack = compile_spec(
            &v,
            &CardSpec {
                name: "Frenzied Goblin",
                type_line: "Creature \u{2014} Goblin",
                mana_cost: Some("{R}"),
                pt: Some(("2", "1")),
                oracle_text: "Frenzied Goblin attacks each combat if able.",
            },
        );

        // --- Subtest A (Review v2 #1): Split-Menace impossible staging rejected immediately (no deadlock) ---
        {
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1, P2, P3] {
                for _ in 0..3 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            let m1 = CardId(cid);
            cid += 1;
            let m2 = CardId(cid);
            cid += 1;
            let p2_b1 = CardId(cid);
            cid += 1;
            let p2_b2 = CardId(cid);
            cid += 1;
            let p3_b1 = CardId(cid);
            cards.extend([
                SeedCard {
                    card: m1,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: menace.clone(),
                },
                SeedCard {
                    card: m2,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: menace,
                },
                SeedCard {
                    card: p2_b1,
                    owner: P2,
                    destination: ObjectDestination::Battlefield { controller: P2 },
                    program: bear_p.clone(),
                },
                SeedCard {
                    card: p2_b2,
                    owner: P2,
                    destination: ObjectDestination::Battlefield { controller: P2 },
                    program: bear_p.clone(),
                },
                SeedCard {
                    card: p3_b1,
                    owner: P3,
                    destination: ObjectDestination::Battlefield { controller: P3 },
                    program: bear_p.clone(),
                },
            ]);
            let game = build_2hg_game(
                &v,
                cards,
                vec![m1, m2, p2_b1, p2_b2, p3_b1],
                vec![],
                TurnStart {
                    number: 1,
                    step: Step::Untap,
                },
            );
            let game = advance_to_combat_decision(game);
            let m1_id = find_card(&game, m1);
            let m2_id = find_card(&game, m2);
            let dec_att = game.pending_decision().expect("P0 attackers");
            let game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P0,
                    command: GameCommand::Reply {
                        decision: dec_att.id(),
                        choice: DecisionReply::DeclareAttackers(vec![
                            AttackDeclaration {
                                attacker: m1_id,
                                defender: P2,
                                defending_planeswalker: None,
                            },
                            AttackDeclaration {
                                attacker: m2_id,
                                defender: P2,
                                defending_planeswalker: None,
                            },
                        ]),
                    },
                })
                .expect("P0 attacks with 2 Menace creatures")
                .into_state();
            let blk = advance_to_combat_decision(game);
            let p2_b1_id = find_card(&blk, p2_b1);
            let p2_b2_id = find_card(&blk, p2_b2);
            let p3_b1_id = find_card(&blk, p3_b1);
            let dec_p2 = blk.pending_decision().expect("P2 blockers");
            assert_eq!(dec_p2.chooser(), P2);
            // P2 tries to split 1 blocker onto each of the 2 Menace attackers while P3 has only 1 Bear:
            // remaining deficit = 2 > P3 capacity = 1 -> MUST be rejected immediately to prevent deadlock!
            assert!(
                blk.advance(GameInput {
                    basis: blk.basis().clone(),
                    actor: P2,
                    command: GameCommand::Reply {
                        decision: dec_p2.id(),
                        choice: DecisionReply::DeclareBlockers(vec![
                            BlockDeclaration {
                                blocker: p2_b1_id,
                                attacker: m1_id,
                            },
                            BlockDeclaration {
                                blocker: p2_b2_id,
                                attacker: m2_id,
                            },
                        ]),
                    },
                })
                .is_err(),
                "CR 805.10d: impossible split-Menace staging (deficit 2 > P3 capacity 1) must be rejected immediately"
            );
            // P2 staging 1 blocker onto m1 leaves deficit 1 <= P3 capacity 1 -> succeeds, AND P3 can
            // either restart via RedeclareAttackers or complete the Menace block!
            let after_p2 = blk
                .advance(GameInput {
                    basis: blk.basis().clone(),
                    actor: P2,
                    command: GameCommand::Reply {
                        decision: dec_p2.id(),
                        choice: DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                            blocker: p2_b1_id,
                            attacker: m1_id,
                        }]),
                    },
                })
                .expect("P2 stages 1 blocker on m1")
                .into_state();
            let dec_p3 = after_p2.pending_decision().expect("P3 blockers");
            assert_eq!(dec_p3.chooser(), P3);
            // P3 triggers whole-team restart via RedeclareAttackers -> returns cleanly to P2!
            let restarted = after_p2
                .advance(GameInput {
                    basis: after_p2.basis().clone(),
                    actor: P3,
                    command: GameCommand::Reply {
                        decision: dec_p3.id(),
                        choice: DecisionReply::RedeclareAttackers,
                    },
                })
                .expect("CR 805.10d: P3 can restart defending team's block declaration")
                .into_state();
            assert_eq!(restarted.pending_decision().unwrap().chooser(), P2);
            // Also verify completing the split-Menace block succeeds from after_p2:
            let completed = after_p2
                .advance(GameInput {
                    basis: after_p2.basis().clone(),
                    actor: P3,
                    command: GameCommand::Reply {
                        decision: dec_p3.id(),
                        choice: DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                            blocker: p3_b1_id,
                            attacker: m1_id,
                        }]),
                    },
                })
                .expect("P3 completes split-Menace block")
                .into_state();
            assert_eq!(
                completed.execution().combat().unwrap().blockers().count(),
                2
            );
        }

        // --- Subtest B (Review v2 #1): CannotAttackAlone + CanOnlyAttackAlone rejected immediately ---
        {
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1, P2, P3] {
                for _ in 0..3 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            let c1 = CardId(cid);
            cid += 1;
            let c2 = CardId(cid);
            cards.extend([
                SeedCard {
                    card: c1,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: cant_attack_alone,
                },
                SeedCard {
                    card: c2,
                    owner: P1,
                    destination: ObjectDestination::Battlefield { controller: P1 },
                    program: must_attack_alone,
                },
            ]);
            let game = build_2hg_game(
                &v,
                cards,
                vec![c1, c2],
                vec![],
                TurnStart {
                    number: 1,
                    step: Step::Untap,
                },
            );
            let game = advance_to_combat_decision(game);
            let c1_id = find_card(&game, c1);
            let dec_p0 = game.pending_decision().expect("P0 attackers");
            assert!(
                game.advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P0,
                    command: GameCommand::Reply {
                        decision: dec_p0.id(),
                        choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                            attacker: c1_id,
                            defender: P2,
                            defending_planeswalker: None,
                        }]),
                    },
                })
                .is_err(),
                "CR 805.10b: CannotAttackAlone cannot stage when teammate only has CanOnlyAttackAlone"
            );
        }

        // --- Subtest C (Review v2 #2): Redeclaration does NOT leak earlier teammate's paid tax (CR 734.1) ---
        {
            let haste_bear = compile_spec(
                &v,
                &CardSpec {
                    name: "Haste Bear",
                    type_line: "Creature \u{2014} Bear",
                    mana_cost: Some("{1}{R}"),
                    pt: Some(("2", "2")),
                    oracle_text: "Haste",
                },
            );
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1, P2, P3] {
                for _ in 0..3 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            let p0_bear = CardId(cid);
            cid += 1;
            let p1_bear = CardId(cid);
            cid += 1;
            let prop_c = CardId(cid);
            cid += 1;
            let p1_plains = CardId(cid);
            cards.extend([
                SeedCard {
                    card: p0_bear,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: haste_bear.clone(),
                },
                SeedCard {
                    card: p1_bear,
                    owner: P1,
                    destination: ObjectDestination::Battlefield { controller: P1 },
                    program: haste_bear,
                },
                SeedCard {
                    card: prop_c,
                    owner: P2,
                    destination: ObjectDestination::Battlefield { controller: P2 },
                    program: propaganda,
                },
                SeedCard {
                    card: p1_plains,
                    owner: P1,
                    destination: ObjectDestination::Battlefield { controller: P1 },
                    program: plains.clone(),
                },
            ]);
            // Start directly in DeclareAttackers with existing floating {W}{W} for P0 (so
            // `attack_mana` history is None when P0 pays from existing mana, matching Review v2 #2).
            let game = build_2hg_game(
                &v,
                cards,
                vec![p0_bear, p1_bear, prop_c, p1_plains],
                vec![FloatingMana {
                    player: P0,
                    mana_type: ManaType::White,
                    amount: 2.into(),
                }],
                TurnStart {
                    number: 1,
                    step: Step::DeclareAttackers,
                },
            );
            assert_eq!(game.execution().mana(P0, ManaType::White), 2.into());
            let game = advance_to_combat_decision(game);
            let p0_b = find_card(&game, p0_bear);
            let p1_b = find_card(&game, p1_bear);
            let dec_p0 = game.pending_decision().expect("P0 attackers");
            let after_p0 = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P0,
                    command: GameCommand::Reply {
                        decision: dec_p0.id(),
                        choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                            attacker: p0_b,
                            defender: P2,
                            defending_planeswalker: None,
                        }]),
                    },
                })
                .unwrap()
                .into_state();
            let dec_p1 = after_p0.pending_decision().expect("P1 attackers");
            let pay_p0 = after_p0
                .advance(GameInput {
                    basis: after_p0.basis().clone(),
                    actor: P1,
                    command: GameCommand::Reply {
                        decision: dec_p1.id(),
                        choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                            attacker: p1_b,
                            defender: P2,
                            defending_planeswalker: None,
                        }]),
                    },
                })
                .unwrap()
                .into_state();
            // P0 pays {2} using their {W}{W}!
            let p0_pay_dec = pay_p0.pending_decision().expect("P0 pay Propaganda tax");
            assert_eq!(p0_pay_dec.chooser(), P0);
            let pay_p1 = pay_p0
                .advance(GameInput {
                    basis: pay_p0.basis().clone(),
                    actor: P0,
                    command: GameCommand::Reply {
                        decision: p0_pay_dec.id(),
                        choice: DecisionReply::PayAttackCost {
                            selected_objects: vec![],
                            life_symbols: 0.into(),
                            mana: spend(&[(ManaType::White, 2)]),
                        },
                    },
                })
                .expect("P0 submits Propaganda payment")
                .into_state();
            // Now P1 is prompted for P1's Propaganda tax, and P1 chooses RedeclareAttackers!
            let p1_pay_dec = pay_p1.pending_decision().expect("P1 pay Propaganda tax");
            assert_eq!(p1_pay_dec.chooser(), P1);
            let undone = pay_p1
                .advance(GameInput {
                    basis: pay_p1.basis().clone(),
                    actor: P1,
                    command: GameCommand::Reply {
                        decision: p1_pay_dec.id(),
                        choice: DecisionReply::RedeclareAttackers,
                    },
                })
                .expect("P1 redeclares attackers")
                .into_state();
            assert_eq!(
                undone.execution().mana(P0, ManaType::White),
                2.into(),
                "CR 734.1: P0's already-submitted Propaganda payment MUST be refunded on P1's RedeclareAttackers!"
            );
            assert_eq!(
                undone
                    .execution()
                    .window()
                    .cards()
                    .get(p0_b)
                    .unwrap()
                    .tapped(),
                Some(false)
            );
            assert_eq!(
                undone
                    .execution()
                    .window()
                    .cards()
                    .get(p1_b)
                    .unwrap()
                    .tapped(),
                Some(false)
            );
            // Also verify RedeclareKeepingMana after P1 taps a Plains during payment STILL refunds P0's {W}{W}!
            let p1_pl_obj = find_card(&pay_p1, p1_plains);
            let pay_p1_tapped = pay_p1
                .advance(GameInput {
                    basis: pay_p1.basis().clone(),
                    actor: P1,
                    command: GameCommand::ActivateMana {
                        source: p1_pl_obj,
                        ability: spellwake_engine::mana::ManaAbilityRef::BasicLand(
                            spellwake_engine::land::BasicLandType::Plains,
                        ),
                    },
                })
                .expect("P1 taps Plains during payment")
                .into_state();
            let p1_pay_dec2 = pay_p1_tapped.pending_decision().expect("P1 payment");
            let undone_keep = pay_p1_tapped
                .advance(GameInput {
                    basis: pay_p1_tapped.basis().clone(),
                    actor: P1,
                    command: GameCommand::Reply {
                        decision: p1_pay_dec2.id(),
                        choice: DecisionReply::RedeclareKeepingMana,
                    },
                })
                .expect("P1 redeclares keeping mana")
                .into_state();
            assert_eq!(
                undone_keep.execution().mana(P0, ManaType::White),
                2.into(),
                "CR 734.1: P0's payment MUST remain unspent even on RedeclareKeepingMana!"
            );
            assert_eq!(
                undone_keep.execution().mana(P1, ManaType::White),
                1.into(),
                "P1's kept mana ability remains in P1's pool"
            );
        }

        // --- Subtest D (Review v2 #3): Silent Arbiter maximizes attack requirements across whole team ---
        {
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1, P2, P3] {
                for _ in 0..3 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            let p0_bear = CardId(cid);
            cid += 1;
            let p1_must = CardId(cid);
            cid += 1;
            let arbiter_c = CardId(cid);
            cards.extend([
                SeedCard {
                    card: p0_bear,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: bear_p,
                },
                SeedCard {
                    card: p1_must,
                    owner: P1,
                    destination: ObjectDestination::Battlefield { controller: P1 },
                    program: must_attack,
                },
                SeedCard {
                    card: arbiter_c,
                    owner: P2,
                    destination: ObjectDestination::Battlefield { controller: P2 },
                    program: silent_arbiter,
                },
            ]);
            let game = build_2hg_game(
                &v,
                cards,
                vec![p0_bear, p1_must, arbiter_c],
                vec![],
                TurnStart {
                    number: 1,
                    step: Step::Untap,
                },
            );
            let game = advance_to_combat_decision(game);
            let p1_must_id = find_card(&game, p1_must);
            let dec = game.pending_decision().expect("declare attackers");
            // Because P1 has a mandatory attacker (`score = 1`) and P0 only has an unrestricted Bear
            // (`score = 0`), Silent Arbiter + CR 508.1d/805.10b excludes P0's Bear and requires P1!
            assert_eq!(
                dec.chooser(),
                P1,
                "CR 508.1d + CR 805.10b: P0's unrestricted Bear must not preempt P1's mandatory attacker under Silent Arbiter"
            );
            // P1 declaring empty must be rejected!
            assert!(
                game.advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P1,
                    command: GameCommand::Reply {
                        decision: dec.id(),
                        choice: DecisionReply::DeclareAttackers(vec![]),
                    },
                })
                .is_err(),
                "CR 508.1d: P1 must attack with the mandatory attacker"
            );
            // P1 attacking with the mandatory attacker succeeds!
            let ok = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P1,
                    command: GameCommand::Reply {
                        decision: dec.id(),
                        choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                            attacker: p1_must_id,
                            defender: P2,
                            defending_planeswalker: None,
                        }]),
                    },
                })
                .expect("P1 attacking with mandatory attacker succeeds")
                .into_state();
            assert_eq!(ok.execution().combat().unwrap().attackers().count(), 1);
        }
    });
}

#[test]
fn review_v2_cr805_9_active_choice_step_skip_trigger_shared_life_restrictions_and_live_passes() {
    with_large_stack(|| {
        let v = vocab();
        let plains = plain_land(&v);
        let emperion = compile_spec(
            &v,
            &CardSpec {
                name: "Platinum Emperion",
                type_line: "Artifact Creature \u{2014} Giant",
                mana_cost: Some("{8}"),
                pt: Some(("8", "8")),
                oracle_text: "Your life total can't change.",
            },
        );
        let gain_life_spell = compile_spec(
            &v,
            &CardSpec {
                name: "Team Salve",
                type_line: "Instant",
                mana_cost: Some("{W}"),
                pt: None,
                oracle_text: "You gain 5 life.",
            },
        );
        let lose_life_spell = compile_spec(
            &v,
            &CardSpec {
                name: "Team Shock",
                type_line: "Instant",
                mana_cost: Some("{B}"),
                pt: None,
                oracle_text: "Target player loses 5 life.",
            },
        );
        let pay_life_spell = compile_spec(
            &v,
            &CardSpec {
                name: "Life Tax",
                type_line: "Instant",
                mana_cost: Some("{B}"),
                pt: None,
                oracle_text: "As an additional cost to cast this spell, pay 2 life.\nDraw a card.",
            },
        );
        let opp_upkeep_skip_draw = compile_spec(
            &v,
            &CardSpec {
                name: "Stasis Field",
                type_line: "Enchantment",
                mana_cost: Some("{2}{U}"),
                pt: None,
                oracle_text: "At the beginning of each opponent's upkeep, that player skips their next draw step.",
            },
        );

        // --- Subtest A (Review v2 #4 + #8): CR 805.9 active-player controller choice & live consecutive_passes ---
        {
            let active_draws = Program::instant(
                spellwake_engine::mana::ManaCost::free(),
                spellwake_engine::program::ExecutableBody::new(
                    spellwake_engine::program::BodyTarget::None,
                    vec![spellwake_engine::program::Instruction::DrawCards(Box::new(
                        spellwake_engine::toolbox::DrawCardsSpec::simple(
                            spellwake_engine::toolbox::PlayerSelector::Resolving(
                                spellwake_engine::program::ResolvingPlayer::ActivePlayer,
                            ),
                            spellwake_engine::program::ValueExpr::literal(1),
                        ),
                    ))],
                ),
            );
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1, P2, P3] {
                for _ in 0..4 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            let spell_cid = CardId(cid);
            cards.push(SeedCard {
                card: spell_cid,
                owner: P2,
                destination: ObjectDestination::Hand,
                program: active_draws,
            });
            let mut game = build_2hg_game(
                &v,
                cards,
                vec![],
                vec![],
                TurnStart {
                    number: 1,
                    step: Step::PrecombatMain,
                },
            );
            // Team 0 passes to Team 1 (P2, P3).
            game = pass_one(&game); // P0
            game = pass_one(&game); // P1 -> priority now Team 1 with consecutive_passes == 1
            // P2 (nonactive team) casts the spell referring to "the active player" -> resets consecutive_passes to 0!
            let spell_id = find_card(&game, spell_cid);
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P2,
                    command: GameCommand::CastUntargeted {
                        spell: spell_id,
                        payment: None,
                    },
                })
                .expect("P2 casts ActivePlayer spell")
                .into_state();
            // Review v2 #8: live `shared_team_turn()` must reflect consecutive_passes == 0, NOT 1!
            let mut live_stt = game.shared_team_turn().expect("live shared_team_turn");
            assert_eq!(live_stt.priority_team(), Some(TeamId(1)));
            assert_eq!(
                live_stt.record_member_pass(P2).unwrap(),
                spellwake_engine::variants::TeamPriorityStatus::WaitingForTeammate
            );
            assert_eq!(
                live_stt.record_member_pass(P3).unwrap(),
                spellwake_engine::variants::TeamPriorityStatus::TeamPassed {
                    next_team: TeamId(0)
                },
                "Review v2 #8: after nonactive team action, live shared_team_turn must NOT falsely report AllTeamsPassed on Team 1's pass!"
            );
            // Pass priority around so P2's spell resolves:
            for _ in 0..8 {
                if game.pending_decision().is_some() {
                    break;
                }
                game = pass_one(&game);
            }
            // Review v2 #4 (CR 805.9): Engine MUST prompt P2 (controller) to choose between P0 and P1!
            let dec = game.pending_decision().expect(
                "CR 805.9: controller P2 must choose which active teammate is the active player",
            );
            assert_eq!(dec.chooser(), P2);
            let RuleFrame::PromptChoice(frame) = dec.frame() else {
                panic!("expected PromptChoice for CR 805.9, got {:?}", dec.frame());
            };
            let spellwake_engine::toolbox::ResolvedPromptDomain::Players { candidates, .. } =
                &frame.domain
            else {
                panic!("expected Players domain for CR 805.9");
            };
            assert_eq!(candidates, &vec![P0, P1]);
            // P2 chooses non-lead active teammate P1!
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P2,
                    command: GameCommand::Reply {
                        decision: dec.id(),
                        choice: DecisionReply::PromptChoice(
                            spellwake_engine::toolbox::PromptChoiceReply::Players(vec![P1]),
                        ),
                    },
                })
                .expect("P2 chooses P1 as the active player")
                .into_state();
            assert_eq!(
                hand_count(&game, P0),
                0,
                "P0 was NOT chosen as active player"
            );
            assert_eq!(
                hand_count(&game, P1),
                1,
                "CR 805.9: chosen active teammate P1 drew 1 card"
            );
        }

        // --- Subtest B (Review v2 #5): `ApplyContinuous::SkipStep` step-trigger fires ONCE PER OPPONENT ---
        {
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1, P2, P3] {
                for _ in 0..4 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            let stasis_c = CardId(cid);
            cards.push(SeedCard {
                card: stasis_c,
                owner: P2,
                destination: ObjectDestination::Battlefield { controller: P2 },
                program: opp_upkeep_skip_draw,
            });
            let game = build_2hg_game(
                &v,
                cards,
                vec![stasis_c],
                vec![],
                TurnStart {
                    number: 1,
                    step: Step::Untap,
                },
            );
            // At Turn 1 Upkeep (Team 0 = P0 & P1), Stasis Field ("At the beginning of each
            // opponent's upkeep, that player skips their next draw step") MUST trigger TWICE!
            let dec = game
                .pending_decision()
                .expect("CR 805.4d: Stasis Field triggers twice on Team 0 upkeep (P0 and P1)");
            let RuleFrame::Triggers(order) = dec.frame() else {
                panic!("expected TriggerOrder for 2 Stasis Field triggers");
            };
            assert_eq!(
                order.instances().len(),
                2,
                "Review v2 #5: ApplyContinuous(SkipStep) referencing 'that player' must fire twice on opponent team's upkeep"
            );
        }

        // --- Subtest C (Review v2 #6): CR 810.9g-h Platinum Emperion on P0 blocks P1's life gain, loss, AND life payment! ---
        {
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1, P2, P3] {
                for _ in 0..4 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            let emp_c = CardId(cid);
            cid += 1;
            let gain_c = CardId(cid);
            cid += 1;
            let lose_c = CardId(cid);
            cid += 1;
            let pay_c = CardId(cid);
            cards.extend([
                SeedCard {
                    card: emp_c,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: emperion,
                },
                SeedCard {
                    card: gain_c,
                    owner: P1,
                    destination: ObjectDestination::Hand,
                    program: gain_life_spell,
                },
                SeedCard {
                    card: lose_c,
                    owner: P1,
                    destination: ObjectDestination::Hand,
                    program: lose_life_spell,
                },
                SeedCard {
                    card: pay_c,
                    owner: P1,
                    destination: ObjectDestination::Hand,
                    program: pay_life_spell,
                },
            ]);
            let mut game = build_2hg_game(
                &v,
                cards,
                vec![emp_c],
                vec![
                    FloatingMana {
                        player: P1,
                        mana_type: ManaType::White,
                        amount: 1.into(),
                    },
                    FloatingMana {
                        player: P1,
                        mana_type: ManaType::Black,
                        amount: 2.into(),
                    },
                ],
                TurnStart {
                    number: 1,
                    step: Step::PrecombatMain,
                },
            );
            // 1. P1 casts "You gain 5 life" -> Team 0 stays at 30!
            let g_obj = find_card(&game, gain_c);
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P1,
                    command: GameCommand::CastUntargeted {
                        spell: g_obj,
                        payment: Some(spend(&[(ManaType::White, 1)])),
                    },
                })
                .expect("P1 casts gain life")
                .into_state();
            for _ in 0..8 {
                if game.execution().window().entries().is_empty() {
                    break;
                }
                game = pass_one(&game);
            }
            assert_eq!(
                game.execution().life_total(P0).cloned(),
                Some(30.into()),
                "CR 810.9h: P0's Platinum Emperion must prevent P1 from gaining life"
            );
            // 2. P1 casts "Target player loses 5 life" targeting P1 -> Team 0 stays at 30!
            let l_obj = find_card(&game, lose_c);
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P1,
                    command: GameCommand::CastPaid {
                        spell: l_obj,
                        target: spellwake_engine::targets::TargetRef::Player(P1),
                        payment: spend(&[(ManaType::Black, 1)]),
                    },
                })
                .expect("P1 casts lose life")
                .into_state();
            for _ in 0..8 {
                if game.execution().window().entries().is_empty() {
                    break;
                }
                game = pass_one(&game);
            }
            assert_eq!(
                game.execution().life_total(P0).cloned(),
                Some(30.into()),
                "CR 810.9h: P0's Platinum Emperion must prevent P1 from losing life"
            );
            // 3. P1 attempts to cast "As an additional cost, pay 2 life" -> REJECTED!
            let p_obj = find_card(&game, pay_c);
            assert!(
                game.advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P1,
                    command: GameCommand::CastUntargeted {
                        spell: p_obj,
                        payment: Some(spend(&[(ManaType::Black, 1)])),
                    },
                })
                .is_err(),
                "CR 810.9h + CR 119.4: P0's Platinum Emperion must prevent teammate P1 from paying life!"
            );
        }

        // --- Subtest D (Review v2 #7): Timed one-shot `SkipStep` deduplicates per team ---
        {
            let mut timed_skip_spec = spellwake_engine::toolbox::ApplyContinuousSpec::skip_step(
                spellwake_engine::toolbox::PlayerSelector::Group(
                    spellwake_engine::program::AffectedPlayers::EachOpponent,
                ),
                Step::Draw,
            );
            timed_skip_spec.duration =
                spellwake_engine::characteristics::ResolvedDuration::RestOfGame;
            timed_skip_spec.one_shot = true;
            let timed_skip_spell = Program::sorcery(
                spellwake_engine::mana::ManaCost::free(),
                spellwake_engine::program::ExecutableBody::new(
                    spellwake_engine::program::BodyTarget::None,
                    vec![spellwake_engine::program::Instruction::ApplyContinuous(
                        Box::new(timed_skip_spec),
                    )],
                ),
            );
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1, P2, P3] {
                for _ in 0..8 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            let skip_cid = CardId(cid);
            cards.push(SeedCard {
                card: skip_cid,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: timed_skip_spell,
            });
            let mut game = build_2hg_game(
                &v,
                cards,
                vec![],
                vec![],
                TurnStart {
                    number: 1,
                    step: Step::PrecombatMain,
                },
            );
            let skip_id = find_card(&game, skip_cid);
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P0,
                    command: GameCommand::CastUntargeted {
                        spell: skip_id,
                        payment: None,
                    },
                })
                .expect("P0 casts timed one-shot SkipStep")
                .into_state();
            for _ in 0..8 {
                if game.execution().window().entries().is_empty() {
                    break;
                }
                game = pass_one(&game);
            }
            // Turn 2 (Team 1's 1st turn): draw step skipped (0 cards drawn).
            game = pass_to_step(game, 2, Step::PrecombatMain);
            assert_eq!(hand_count(&game, P2), 0);
            assert_eq!(hand_count(&game, P3), 0);
            // Turn 4 (Team 1's 2nd turn): single timed one-shot effect MUST NOT skip a 2nd draw step!
            game = pass_to_step(game, 4, Step::PrecombatMain);
            assert_eq!(
                hand_count(&game, P2),
                1,
                "Review v2 #7: single timed one-shot SkipStep must skip only ONE draw step for Team 1"
            );
            assert_eq!(hand_count(&game, P3), 1);
        }
    });
}

#[test]
fn review_v3_all_seven_edge_cases() {
    with_large_stack(|| {
        let v = vocab();
        let plains = plain_land(&v);
        let bear_p = bear(&v);
        let silent_arbiter = compile_spec(
            &v,
            &CardSpec {
                name: "Silent Arbiter",
                type_line: "Artifact Creature \u{2014} Giant",
                mana_cost: Some("{4}"),
                pt: Some(("1", "5")),
                oracle_text: "No more than one creature can attack each combat.\nNo more than one creature can block each combat.",
            },
        );
        let must_and_cant_alone = compile_spec(
            &v,
            &CardSpec {
                name: "Conflicted Charger",
                type_line: "Creature \u{2014} Goblin",
                mana_cost: Some("{2}{R}"),
                pt: Some(("3", "2")),
                oracle_text: "Conflicted Charger attacks each combat if able.\nConflicted Charger can't attack alone.",
            },
        );
        let need_three_blockers = compile_spec(
            &v,
            &CardSpec {
                name: "Colossus",
                type_line: "Creature \u{2014} Giant",
                mana_cost: Some("{6}{G}"),
                pt: Some(("7", "7")),
                oracle_text: "Colossus can't be blocked except by three or more creatures.",
            },
        );
        let menace = compile_spec(
            &v,
            &CardSpec {
                name: "Menace Raider",
                type_line: "Creature \u{2014} Goblin",
                mana_cost: Some("{2}{R}"),
                pt: Some(("3", "2")),
                oracle_text: "Menace",
            },
        );
        let extra_blocker = compile_spec(
            &v,
            &CardSpec {
                name: "Twin Guard",
                type_line: "Creature \u{2014} Human Soldier",
                mana_cost: Some("{2}{W}"),
                pt: Some(("2", "4")),
                oracle_text: "Twin Guard can block an additional creature each combat.",
            },
        );
        let propaganda = compile_spec(
            &v,
            &CardSpec {
                name: "Propaganda",
                type_line: "Enchantment",
                mana_cost: Some("{2}{U}"),
                pt: None,
                oracle_text: "Creatures can't attack you unless their controller pays {2} for each creature they control that's attacking you.",
            },
        );
        let archon = compile_spec(
            &v,
            &CardSpec {
                name: "Archon of Coronation",
                type_line: "Creature \u{2014} Giant",
                mana_cost: Some("{4}{W}{W}"),
                pt: Some(("5", "5")),
                oracle_text: "Flying\nWhen Archon of Coronation enters, you become the monarch.\nAs long as you're the monarch, damage doesn't cause you to lose life.",
            },
        );
        let bolt = compile_spec(
            &v,
            &CardSpec {
                name: "Lightning Bolt",
                type_line: "Instant",
                mana_cost: Some("{R}"),
                pt: None,
                oracle_text: "Lightning Bolt deals 3 damage to any target.",
            },
        );

        // --- Subtest 1 (Review v3 #1): Silent Arbiter + must-attack & can't-attack-alone does NOT deadlock ---
        {
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1, P2, P3] {
                for _ in 0..3 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            let p0_bear = CardId(cid);
            cid += 1;
            let p1_conflicted = CardId(cid);
            cid += 1;
            let arbiter_c = CardId(cid);
            cards.extend([
                SeedCard {
                    card: p0_bear,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: bear_p.clone(),
                },
                SeedCard {
                    card: p1_conflicted,
                    owner: P1,
                    destination: ObjectDestination::Battlefield { controller: P1 },
                    program: must_and_cant_alone,
                },
                SeedCard {
                    card: arbiter_c,
                    owner: P2,
                    destination: ObjectDestination::Battlefield { controller: P2 },
                    program: silent_arbiter,
                },
            ]);
            let game = build_2hg_game(
                &v,
                cards,
                vec![p0_bear, p1_conflicted, arbiter_c],
                vec![],
                TurnStart {
                    number: 1,
                    step: Step::Untap,
                },
            );
            let game = advance_to_combat_decision(game);
            let p0_b = find_card(&game, p0_bear);
            let dec = game.pending_decision().expect("P0 declare attackers");
            assert_eq!(
                dec.chooser(),
                P0,
                "Review v3 #1: P1's infeasible CannotAttackAlone creature must not exclude P0's Bear"
            );
            // Both attacking with P0's Bear and declaring empty must succeed with zero deadlock!
            let attacked = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P0,
                    command: GameCommand::Reply {
                        decision: dec.id(),
                        choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                            attacker: p0_b,
                            defender: P2,
                            defending_planeswalker: None,
                        }]),
                    },
                })
                .expect("P0 legally attacks with Bear under Silent Arbiter")
                .into_state();
            assert_eq!(
                attacked.execution().combat().unwrap().attackers().count(),
                1
            );
            let empty_ok = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P0,
                    command: GameCommand::Reply {
                        decision: dec.id(),
                        choice: DecisionReply::DeclareAttackers(vec![]),
                    },
                })
                .expect("Empty declaration also legal when mandatory creature cannot attack alone")
                .into_state();
            assert_eq!(
                empty_ok.execution().combat().unwrap().attackers().count(),
                0
            );
        }

        // --- Subtest 2 (Review v3 #3): 3HG 3-blocker minimum satisfied across P3 + P4 + P5 ---
        {
            let names = Arc::new(NameRules::literal_names());
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1, P2, P3, P4, P5] {
                for _ in 0..3 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            let col_c = CardId(cid);
            cid += 1;
            let b3 = CardId(cid);
            cid += 1;
            let b4 = CardId(cid);
            cid += 1;
            let b5 = CardId(cid);
            cards.extend([
                SeedCard {
                    card: col_c,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: need_three_blockers,
                },
                SeedCard {
                    card: b3,
                    owner: P3,
                    destination: ObjectDestination::Battlefield { controller: P3 },
                    program: bear_p.clone(),
                },
                SeedCard {
                    card: b4,
                    owner: P4,
                    destination: ObjectDestination::Battlefield { controller: P4 },
                    program: bear_p.clone(),
                },
                SeedCard {
                    card: b5,
                    owner: P5,
                    destination: ObjectDestination::Battlefield { controller: P5 },
                    program: bear_p.clone(),
                },
            ]);
            let mut seed = GameSeed::with_uniform_life(
                vec![P0, P1, P2, P3, P4, P5],
                P0,
                cards,
                vec![col_c, b3, b4, b5],
                vec![],
                45.into(),
                CombatRules::UnrestrictedFreeForAll,
                Arc::clone(&v),
                Arc::clone(&names),
            );
            seed.table_variant = TableVariant::ThreeHeadedGiant;
            seed.seat_teams = BTreeMap::from([
                (P0, TeamId(0)),
                (P1, TeamId(0)),
                (P2, TeamId(0)),
                (P3, TeamId(1)),
                (P4, TeamId(1)),
                (P5, TeamId(1)),
            ]);
            let context = GameContext::new(
                "shared-team-3hg-block".into(),
                v.rules_revision().into(),
                "0000000000000000000000000000000000000000000000000000000000000000".into(),
                "shared-team-3hg-block".into(),
                "three_headed_giant".into(),
                v.id(),
                names.id(),
            )
            .expect("context");
            let game = GameState::initialize_scheduled(
                GameId(80590u64.into()),
                context,
                seed,
                TurnStart {
                    number: 1,
                    step: Step::Untap,
                },
            )
            .expect("init 3hg")
            .into_state();
            let game = advance_to_combat_decision(game);
            let col_id = find_card(&game, col_c);
            let dec_att = game.pending_decision().expect("P0 attacks");
            let game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P0,
                    command: GameCommand::Reply {
                        decision: dec_att.id(),
                        choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                            attacker: col_id,
                            defender: P3,
                            defending_planeswalker: None,
                        }]),
                    },
                })
                .expect("P0 attacks with Colossus")
                .into_state();
            let mut blk = advance_to_combat_decision(game);
            for (seat, b_cid) in [(P3, b3), (P4, b4), (P5, b5)] {
                let dec = blk.pending_decision().expect("3HG blocker decision");
                assert_eq!(dec.chooser(), seat);
                let b_id = find_card(&blk, b_cid);
                blk = blk
                    .advance(GameInput {
                        basis: blk.basis().clone(),
                        actor: seat,
                        command: GameCommand::Reply {
                            decision: dec.id(),
                            choice: DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                                blocker: b_id,
                                attacker: col_id,
                            }]),
                        },
                    })
                    .expect("Review v3 #3: 3HG 3-way split block must succeed")
                    .into_state();
            }
            assert_eq!(blk.execution().combat().unwrap().blockers().count(), 3);
        }

        // --- Subtest 3 (Review v3 #4): Multi-blocker capacity under max-3-blockers limit ---
        {
            let cap3_enchant = compile_spec(
                &v,
                &CardSpec {
                    name: "Three Guard Decree",
                    type_line: "Enchantment",
                    mana_cost: Some("{2}{W}"),
                    pt: None,
                    oracle_text: "No more than three creatures can block each combat.",
                },
            );
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1, P2, P3] {
                for _ in 0..3 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            let m1 = CardId(cid);
            cid += 1;
            let m2 = CardId(cid);
            cid += 1;
            let p2_b1 = CardId(cid);
            cid += 1;
            let p2_b2 = CardId(cid);
            cid += 1;
            let p3_twin = CardId(cid);
            cid += 1;
            let cap3 = CardId(cid);
            cards.extend([
                SeedCard {
                    card: m1,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: menace.clone(),
                },
                SeedCard {
                    card: m2,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: menace,
                },
                SeedCard {
                    card: p2_b1,
                    owner: P2,
                    destination: ObjectDestination::Battlefield { controller: P2 },
                    program: bear_p.clone(),
                },
                SeedCard {
                    card: p2_b2,
                    owner: P2,
                    destination: ObjectDestination::Battlefield { controller: P2 },
                    program: bear_p.clone(),
                },
                SeedCard {
                    card: p3_twin,
                    owner: P3,
                    destination: ObjectDestination::Battlefield { controller: P3 },
                    program: extra_blocker,
                },
                SeedCard {
                    card: cap3,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: cap3_enchant,
                },
            ]);
            let game = build_2hg_game(
                &v,
                cards,
                vec![m1, m2, p2_b1, p2_b2, p3_twin, cap3],
                vec![],
                TurnStart {
                    number: 1,
                    step: Step::Untap,
                },
            );
            let game = advance_to_combat_decision(game);
            let m1_id = find_card(&game, m1);
            let m2_id = find_card(&game, m2);
            let dec_att = game.pending_decision().expect("P0 attacks");
            let game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P0,
                    command: GameCommand::Reply {
                        decision: dec_att.id(),
                        choice: DecisionReply::DeclareAttackers(vec![
                            AttackDeclaration {
                                attacker: m1_id,
                                defender: P2,
                                defending_planeswalker: None,
                            },
                            AttackDeclaration {
                                attacker: m2_id,
                                defender: P2,
                                defending_planeswalker: None,
                            },
                        ]),
                    },
                })
                .unwrap()
                .into_state();
            let blk = advance_to_combat_decision(game);
            let p2_b1_id = find_card(&blk, p2_b1);
            let p2_b2_id = find_card(&blk, p2_b2);
            let p3_twin_id = find_card(&blk, p3_twin);
            let dec_p2 = blk.pending_decision().expect("P2 blockers");
            let after_p2 = blk
                .advance(GameInput {
                    basis: blk.basis().clone(),
                    actor: P2,
                    command: GameCommand::Reply {
                        decision: dec_p2.id(),
                        choice: DecisionReply::DeclareBlockers(vec![
                            BlockDeclaration {
                                blocker: p2_b1_id,
                                attacker: m1_id,
                            },
                            BlockDeclaration {
                                blocker: p2_b2_id,
                                attacker: m2_id,
                            },
                        ]),
                    },
                })
                .expect("Review v3 #4: P2's 2 blockers + P3's 1 double-blocker fits within max-3-blockers")
                .into_state();
            let dec_p3 = after_p2.pending_decision().expect("P3 blockers");
            let done = after_p2
                .advance(GameInput {
                    basis: after_p2.basis().clone(),
                    actor: P3,
                    command: GameCommand::Reply {
                        decision: dec_p3.id(),
                        choice: DecisionReply::DeclareBlockers(vec![
                            BlockDeclaration {
                                blocker: p3_twin_id,
                                attacker: m1_id,
                            },
                            BlockDeclaration {
                                blocker: p3_twin_id,
                                attacker: m2_id,
                            },
                        ]),
                    },
                })
                .expect("P3 completes dual-Menace block with 1 multi-blocker")
                .into_state();
            assert_eq!(done.execution().combat().unwrap().blockers().count(), 3);
        }

        // --- Subtest 4 (Review v3 #5): Selective mana reversal across teammates (P0 reversed, P1 kept) ---
        {
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1, P2, P3] {
                for _ in 0..3 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            let p0_bear = CardId(cid);
            cid += 1;
            let p1_bear = CardId(cid);
            cid += 1;
            let prop_c = CardId(cid);
            cid += 1;
            let p0_pl1 = CardId(cid);
            cid += 1;
            let p0_pl2 = CardId(cid);
            cid += 1;
            let p1_pl1 = CardId(cid);
            cards.extend([
                SeedCard {
                    card: p0_bear,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: bear_p.clone(),
                },
                SeedCard {
                    card: p1_bear,
                    owner: P1,
                    destination: ObjectDestination::Battlefield { controller: P1 },
                    program: bear_p,
                },
                SeedCard {
                    card: prop_c,
                    owner: P2,
                    destination: ObjectDestination::Battlefield { controller: P2 },
                    program: propaganda,
                },
                SeedCard {
                    card: p0_pl1,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: plains.clone(),
                },
                SeedCard {
                    card: p0_pl2,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: plains.clone(),
                },
                SeedCard {
                    card: p1_pl1,
                    owner: P1,
                    destination: ObjectDestination::Battlefield { controller: P1 },
                    program: plains.clone(),
                },
            ]);
            let game = build_2hg_game(
                &v,
                cards,
                vec![p0_bear, p1_bear, prop_c, p0_pl1, p0_pl2, p1_pl1],
                vec![],
                TurnStart {
                    number: 1,
                    step: Step::Untap,
                },
            );
            let game = advance_to_combat_decision(game);
            let p0_b = find_card(&game, p0_bear);
            let p1_b = find_card(&game, p1_bear);
            let dec_p0 = game.pending_decision().expect("P0 attackers");
            let after_p0 = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P0,
                    command: GameCommand::Reply {
                        decision: dec_p0.id(),
                        choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                            attacker: p0_b,
                            defender: P2,
                            defending_planeswalker: None,
                        }]),
                    },
                })
                .unwrap()
                .into_state();
            let dec_p1 = after_p0.pending_decision().expect("P1 attackers");
            let mut pay = after_p0
                .advance(GameInput {
                    basis: after_p0.basis().clone(),
                    actor: P1,
                    command: GameCommand::Reply {
                        decision: dec_p1.id(),
                        choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                            attacker: p1_b,
                            defender: P2,
                            defending_planeswalker: None,
                        }]),
                    },
                })
                .unwrap()
                .into_state();
            // P0 activates two Plains during P0's payment window, then submits PayAttackCost.
            for pl in [p0_pl1, p0_pl2] {
                let obj = find_card(&pay, pl);
                pay = pay
                    .advance(GameInput {
                        basis: pay.basis().clone(),
                        actor: P0,
                        command: GameCommand::ActivateMana {
                            source: obj,
                            ability: spellwake_engine::mana::ManaAbilityRef::BasicLand(
                                spellwake_engine::land::BasicLandType::Plains,
                            ),
                        },
                    })
                    .expect("P0 taps Plains")
                    .into_state();
            }
            let p0_mana_ids: Vec<_> = pay.attack_mana_choices().map(|c| c.id).collect();
            assert_eq!(p0_mana_ids.len(), 2);
            let p0_dec = pay.pending_decision().expect("P0 payment");
            pay = pay
                .advance(GameInput {
                    basis: pay.basis().clone(),
                    actor: P0,
                    command: GameCommand::Reply {
                        decision: p0_dec.id(),
                        choice: DecisionReply::PayAttackCost {
                            selected_objects: vec![],
                            life_symbols: 0.into(),
                            mana: spend(&[(ManaType::White, 2)]),
                        },
                    },
                })
                .expect("P0 pays Propaganda")
                .into_state();
            // P1 activates P1's Plains during P1's payment window, then reverses ONLY P0's 2 Plains!
            let p1_pl_obj = find_card(&pay, p1_pl1);
            pay = pay
                .advance(GameInput {
                    basis: pay.basis().clone(),
                    actor: P1,
                    command: GameCommand::ActivateMana {
                        source: p1_pl_obj,
                        ability: spellwake_engine::mana::ManaAbilityRef::BasicLand(
                            spellwake_engine::land::BasicLandType::Plains,
                        ),
                    },
                })
                .expect("P1 taps Plains")
                .into_state();
            let p1_dec = pay.pending_decision().expect("P1 payment");
            let reversed_cand = pay
                .advance(GameInput {
                    basis: pay.basis().clone(),
                    actor: P1,
                    command: GameCommand::Reply {
                        decision: p1_dec.id(),
                        choice: DecisionReply::RedeclareReversingMana(p0_mana_ids),
                    },
                })
                .expect(
                    "Review v3 #5: selective reversal of P0's mana while keeping P1's must succeed",
                );
            assert!(
                reversed_cand
                    .rules_journal()
                    .records
                    .iter()
                    .any(|r| matches!(
                        r,
                        spellwake_engine::occurrence::RulesRecord::AttackDeclarationReversed {
                            player,
                            ..
                        } if *player == P1
                    )),
                "Review v4 #5: AttackDeclarationReversed.player must preserve requesting teammate P1"
            );
            let reversed = reversed_cand.into_state();
            assert_eq!(reversed.execution().mana(P0, ManaType::White), 0.into());
            assert_eq!(reversed.execution().mana(P1, ManaType::White), 1.into());
            assert_eq!(
                reversed
                    .execution()
                    .window()
                    .cards()
                    .get(find_card(&reversed, p0_pl1))
                    .unwrap()
                    .tapped(),
                Some(false)
            );
            assert_eq!(
                reversed
                    .execution()
                    .window()
                    .cards()
                    .get(find_card(&reversed, p1_pl1))
                    .unwrap()
                    .tapped(),
                Some(true)
            );
        }

        // --- Subtest 5 (Review v3 #6): `ContinuousPayload::TemporaryRule` traversal for CR 805.9 ---
        {
            let silence_active =
                Program::instant(
                    spellwake_engine::mana::ManaCost::free(),
                    spellwake_engine::program::ExecutableBody::new(
                        spellwake_engine::program::BodyTarget::None,
                        vec![spellwake_engine::program::Instruction::ApplyContinuous(
                        Box::new(spellwake_engine::toolbox::ApplyContinuousSpec::temporary_rule(
                            spellwake_engine::program::TemporaryRuleKind::CantCastSpells {
                                players: spellwake_engine::program::AffectedPlayers::One(
                                    spellwake_engine::program::ResolvingPlayer::ActivePlayer,
                                ),
                                filter: None,
                                zone: None,
                            },
                            spellwake_engine::characteristics::ResolvedDuration::UntilEndOfTurn,
                        )),
                    )],
                    ),
                );
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1, P2, P3] {
                for _ in 0..3 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            let sp = CardId(cid);
            cards.push(SeedCard {
                card: sp,
                owner: P2,
                destination: ObjectDestination::Hand,
                program: silence_active,
            });
            let mut game = build_2hg_game(
                &v,
                cards,
                vec![],
                vec![],
                TurnStart {
                    number: 1,
                    step: Step::PrecombatMain,
                },
            );
            game = pass_one(&game);
            game = pass_one(&game);
            let sp_id = find_card(&game, sp);
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P2,
                    command: GameCommand::CastUntargeted {
                        spell: sp_id,
                        payment: None,
                    },
                })
                .unwrap()
                .into_state();
            for _ in 0..8 {
                if game.pending_decision().is_some() {
                    break;
                }
                game = pass_one(&game);
            }
            let dec = game
                .pending_decision()
                .expect("Review v3 #6: TemporaryRule(CantCastSpells) with ActivePlayer must prompt CR 805.9 choice");
            assert_eq!(dec.chooser(), P2);
            assert!(matches!(dec.frame(), RuleFrame::PromptChoice(_)));
        }

        // --- Subtest 6 (Review v3 #7): Archon of Coronation (`damage_only`) protects P0 ONLY, not P1! ---
        {
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1, P2, P3] {
                for _ in 0..3 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            let archon_c = CardId(cid);
            cid += 1;
            let bolt1 = CardId(cid);
            cid += 1;
            let bolt2 = CardId(cid);
            cards.extend([
                SeedCard {
                    card: archon_c,
                    owner: P0,
                    destination: ObjectDestination::Hand,
                    program: archon,
                },
                SeedCard {
                    card: bolt1,
                    owner: P2,
                    destination: ObjectDestination::Hand,
                    program: bolt.clone(),
                },
                SeedCard {
                    card: bolt2,
                    owner: P2,
                    destination: ObjectDestination::Hand,
                    program: bolt,
                },
            ]);
            let mut game = build_2hg_game(
                &v,
                cards,
                vec![],
                vec![
                    FloatingMana {
                        player: P0,
                        mana_type: ManaType::White,
                        amount: 6.into(),
                    },
                    FloatingMana {
                        player: P2,
                        mana_type: ManaType::Red,
                        amount: 2.into(),
                    },
                ],
                TurnStart {
                    number: 1,
                    step: Step::PrecombatMain,
                },
            );
            // P0 casts Archon of Coronation -> P0 becomes the monarch!
            let arch_id = find_card(&game, archon_c);
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P0,
                    command: GameCommand::CastUntargeted {
                        spell: arch_id,
                        payment: Some(spend(&[(ManaType::White, 6)])),
                    },
                })
                .expect("P0 casts Archon of Coronation")
                .into_state();
            for _ in 0..12 {
                if game.execution().window().entries().is_empty() {
                    break;
                }
                game = pass_one(&game);
            }
            // Team 0 passes to Team 1 so P2 can bolt P0 and then P1.
            game = pass_one(&game);
            game = pass_one(&game);
            // 1. P2 bolts P0 (the monarch with Archon) -> 0 life lost (stays 30)!
            let b1_id = find_card(&game, bolt1);
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P2,
                    command: GameCommand::CastPaid {
                        spell: b1_id,
                        target: spellwake_engine::targets::TargetRef::Player(P0),
                        payment: spend(&[(ManaType::Red, 1)]),
                    },
                })
                .expect("P2 bolts P0")
                .into_state();
            for _ in 0..8 {
                if game.execution().window().entries().is_empty() {
                    break;
                }
                game = pass_one(&game);
            }
            assert_eq!(
                game.execution().life_total(P0).cloned(),
                Some(30.into()),
                "Archon of Coronation must prevent damage dealt to monarch P0 from reducing life"
            );
            // Active team (Team 0) gets priority after Bolt #1 resolves; pass to Team 1!
            game = pass_one(&game);
            game = pass_one(&game);
            // 2. P2 bolts P1 (teammate of monarch P0) -> Team 0 MUST lose 3 life (30 -> 27) per CR 810.9!
            let b2_id = find_card(&game, bolt2);
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P2,
                    command: GameCommand::CastPaid {
                        spell: b2_id,
                        target: spellwake_engine::targets::TargetRef::Player(P1),
                        payment: spend(&[(ManaType::Red, 1)]),
                    },
                })
                .expect("P2 bolts teammate P1")
                .into_state();
            for _ in 0..8 {
                if game.execution().window().entries().is_empty() {
                    break;
                }
                game = pass_one(&game);
            }
            assert_eq!(
                game.execution().life_total(P0).cloned(),
                Some(27.into()),
                "Review v3 #7 (CR 810.9): Archon of Coronation on P0 must NOT protect damage dealt to teammate P1"
            );
            assert_eq!(game.execution().life_total(P1).cloned(), Some(27.into()));
        }
    });
}

#[test]
fn review_v4_edge_cases_mirri_capped_bipartite_and_nested_temp_rule_expr() {
    with_large_stack(|| {
        let v = vocab();
        let plains = plain_land(&v);
        let bear_p = bear(&v);
        let silent_arbiter = compile_spec(
            &v,
            &CardSpec {
                name: "Silent Arbiter",
                type_line: "Artifact Creature \u{2014} Giant",
                mana_cost: Some("{4}"),
                pt: Some(("1", "5")),
                oracle_text: "No more than one creature can attack each combat.\nNo more than one creature can block each combat.",
            },
        );
        let mirri_cap = compile_spec(
            &v,
            &CardSpec {
                name: "Mirri, Weatherlight Duelist",
                type_line: "Legendary Creature \u{2014} Human Soldier",
                mana_cost: Some("{1}{G}{W}"),
                pt: Some(("3", "2")),
                oracle_text: "Haste\nAs long as Mirri is tapped, no more than one creature can attack you each combat.\n{T}: Add {W}.",
            },
        );
        let cannot_attack_alone_must_attack = compile_spec(
            &v,
            &CardSpec {
                name: "Reluctant Vanguard",
                type_line: "Creature \u{2014} Human Soldier",
                mana_cost: Some("{2}{R}"),
                pt: Some(("3", "3")),
                oracle_text: "Reluctant Vanguard can't attack alone.\nReluctant Vanguard attacks each combat if able.",
            },
        );
        let ground_menace = compile_spec(
            &v,
            &CardSpec {
                name: "Ground Menace",
                type_line: "Creature \u{2014} Goblin",
                mana_cost: Some("{2}{R}"),
                pt: Some(("3", "2")),
                oracle_text: "Menace",
            },
        );
        let flying_menace = compile_spec(
            &v,
            &CardSpec {
                name: "Flying Menace",
                type_line: "Creature \u{2014} Goblin",
                mana_cost: Some("{3}{R}"),
                pt: Some(("3", "2")),
                oracle_text: "Flying, menace",
            },
        );
        let flyer = compile_spec(
            &v,
            &CardSpec {
                name: "Sky Scout",
                type_line: "Creature \u{2014} Human Soldier",
                mana_cost: Some("{1}{W}"),
                pt: Some(("2", "2")),
                oracle_text: "Flying",
            },
        );
        let ground_double_blocker = compile_spec(
            &v,
            &CardSpec {
                name: "Twin Guard",
                type_line: "Creature \u{2014} Human Knight",
                mana_cost: Some("{2}{W}"),
                pt: Some(("2", "4")),
                oracle_text: "Twin Guard can block an additional creature each combat.",
            },
        );
        let flying_double_blocker = compile_spec(
            &v,
            &CardSpec {
                name: "Sky Twin Guard",
                type_line: "Creature \u{2014} Human Knight",
                mana_cost: Some("{3}{W}"),
                pt: Some(("2", "4")),
                oracle_text: "Flying\nSky Twin Guard can block an additional creature each combat.",
            },
        );
        let cap3_enchant = compile_spec(
            &v,
            &CardSpec {
                name: "Three Blockers Cap",
                type_line: "Enchantment",
                mana_cost: Some("{2}{W}"),
                pt: None,
                oracle_text: "No more than three creatures can block each combat.",
            },
        );

        // --- Subtest 1 (Review v4 #1): Tapped Mirri (defender cap) + Silent Arbiter + CannotAttackAlone ---
        {
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1, P2, P3] {
                for _ in 0..3 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            let p0_reluctant = CardId(cid);
            cid += 1;
            let p1_bear = CardId(cid);
            cid += 1;
            let arbiter = CardId(cid);
            cid += 1;
            let mirri_c = CardId(cid);
            let mirri_mana_id = mirri_cap.mana.first().expect("Mirri mana ability").id;
            cards.extend([
                SeedCard {
                    card: p0_reluctant,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: cannot_attack_alone_must_attack,
                },
                SeedCard {
                    card: p1_bear,
                    owner: P1,
                    destination: ObjectDestination::Battlefield { controller: P1 },
                    program: bear_p.clone(),
                },
                SeedCard {
                    card: arbiter,
                    owner: P2,
                    destination: ObjectDestination::Battlefield { controller: P2 },
                    program: silent_arbiter,
                },
                SeedCard {
                    card: mirri_c,
                    owner: P2,
                    destination: ObjectDestination::Battlefield { controller: P2 },
                    program: mirri_cap,
                },
            ]);
            let game = build_2hg_game(
                &v,
                cards,
                vec![p0_reluctant, p1_bear, arbiter, mirri_c],
                vec![],
                TurnStart {
                    number: 1,
                    step: Step::Untap,
                },
            );
            let mut game = pass_to_step(game, 1, Step::BeginningCombat);
            // Pass Team 0 priority to P2, who taps Mirri (activating her defender cap), then enter DeclareAttackers!
            game = pass_one(&game);
            game = pass_one(&game);
            let mirri_id = find_card(&game, mirri_c);
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P2,
                    command: GameCommand::ActivateMana {
                        source: mirri_id,
                        ability: spellwake_engine::mana::ManaAbilityRef::Printed(mirri_mana_id),
                    },
                })
                .expect("P2 taps Mirri for mana")
                .into_state();
            let game = advance_to_combat_decision(game);
            let dec = game
                .pending_decision()
                .expect("P1 attacks without deadlock");
            // P0's CannotAttackAlone creature must be excluded even with Mirri's defender cap present,
            // so P1 gets to attack freely (or pass) without deadlocking!
            let p1_b = find_card(&game, p1_bear);
            let after_attack = if dec.chooser() == P0 {
                let g1 = game
                    .advance(GameInput {
                        basis: game.basis().clone(),
                        actor: P0,
                        command: GameCommand::Reply {
                            decision: dec.id(),
                            choice: DecisionReply::DeclareAttackers(vec![]),
                        },
                    })
                    .expect("P0 passes with CannotAttackAlone excluded")
                    .into_state();
                let d1 = g1.pending_decision().expect("P1 decision");
                g1.advance(GameInput {
                    basis: g1.basis().clone(),
                    actor: P1,
                    command: GameCommand::Reply {
                        decision: d1.id(),
                        choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                            attacker: p1_b,
                            defender: P2,
                            defending_planeswalker: None,
                        }]),
                    },
                })
                .expect("Review v4 #1: P1 legally attacks under Silent Arbiter + tapped Mirri")
                .into_state()
            } else {
                assert_eq!(dec.chooser(), P1);
                game.advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P1,
                    command: GameCommand::Reply {
                        decision: dec.id(),
                        choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                            attacker: p1_b,
                            defender: P2,
                            defending_planeswalker: None,
                        }]),
                    },
                })
                .expect("Review v4 #1: P1 legally attacks under Silent Arbiter + tapped Mirri")
                .into_state()
            };
            assert_eq!(
                after_attack
                    .execution()
                    .combat()
                    .unwrap()
                    .attackers()
                    .count(),
                1
            );
        }

        // --- Subtest 2 (Review v4 #3): Exact legal assignment under 3-blocker cap with flying + ground Menace ---
        for p3_has_flying_double in [false, true] {
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1, P2, P3] {
                for _ in 0..3 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            let gm = CardId(cid);
            cid += 1;
            let fm = CardId(cid);
            cid += 1;
            let p2_b1 = CardId(cid);
            cid += 1;
            let p2_fly = CardId(cid);
            cid += 1;
            let p3_dbl = CardId(cid);
            cid += 1;
            let p3_fly = CardId(cid);
            cid += 1;
            let cap3 = CardId(cid);
            cards.extend([
                SeedCard {
                    card: gm,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: ground_menace.clone(),
                },
                SeedCard {
                    card: fm,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: flying_menace.clone(),
                },
                SeedCard {
                    card: p2_b1,
                    owner: P2,
                    destination: ObjectDestination::Battlefield { controller: P2 },
                    program: bear_p.clone(),
                },
                SeedCard {
                    card: p2_fly,
                    owner: P2,
                    destination: ObjectDestination::Battlefield { controller: P2 },
                    program: flyer.clone(),
                },
                SeedCard {
                    card: p3_dbl,
                    owner: P3,
                    destination: ObjectDestination::Battlefield { controller: P3 },
                    program: if p3_has_flying_double {
                        flying_double_blocker.clone()
                    } else {
                        ground_double_blocker.clone()
                    },
                },
                SeedCard {
                    card: p3_fly,
                    owner: P3,
                    destination: ObjectDestination::Battlefield { controller: P3 },
                    program: flyer.clone(),
                },
                SeedCard {
                    card: cap3,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: cap3_enchant.clone(),
                },
            ]);
            let game = build_2hg_game(
                &v,
                cards,
                vec![gm, fm, p2_b1, p2_fly, p3_dbl, p3_fly, cap3],
                vec![],
                TurnStart {
                    number: 1,
                    step: Step::Untap,
                },
            );
            let game = advance_to_combat_decision(game);
            let gm_id = find_card(&game, gm);
            let fm_id = find_card(&game, fm);
            let dec_att = game.pending_decision().expect("P0 attacks");
            let game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P0,
                    command: GameCommand::Reply {
                        decision: dec_att.id(),
                        choice: DecisionReply::DeclareAttackers(vec![
                            AttackDeclaration {
                                attacker: gm_id,
                                defender: P2,
                                defending_planeswalker: None,
                            },
                            AttackDeclaration {
                                attacker: fm_id,
                                defender: P2,
                                defending_planeswalker: None,
                            },
                        ]),
                    },
                })
                .unwrap()
                .into_state();
            let blk = advance_to_combat_decision(game);
            let p2_b1_id = find_card(&blk, p2_b1);
            let p2_fly_id = find_card(&blk, p2_fly);
            let dec_p2 = blk.pending_decision().expect("P2 blockers");
            let res = blk.advance(GameInput {
                basis: blk.basis().clone(),
                actor: P2,
                command: GameCommand::Reply {
                    decision: dec_p2.id(),
                    choice: DecisionReply::DeclareBlockers(vec![
                        BlockDeclaration {
                            blocker: p2_b1_id,
                            attacker: gm_id,
                        },
                        BlockDeclaration {
                            blocker: p2_fly_id,
                            attacker: fm_id,
                        },
                    ]),
                },
            });
            if p3_has_flying_double {
                assert!(
                    res.is_ok(),
                    "Review v4 #3: single flying double-blocker on P3 CAN cover both deficits within cap=3"
                );
            } else {
                assert!(
                    res.is_err(),
                    "Review v4 #3: ground double-blocker + ordinary flyer CANNOT cover both deficits with only 1 blocker slot left under cap=3"
                );
            }
        }

        // --- Subtest 3 (Review v4 #4): `SpellCostModifier.amount` referencing `PlayerHandSize(ActivePlayer)` ---
        {
            let dynamic_tax = Program::instant(
                spellwake_engine::mana::ManaCost::free(),
                spellwake_engine::program::ExecutableBody::new(
                    spellwake_engine::program::BodyTarget::None,
                    vec![spellwake_engine::program::Instruction::ApplyContinuous(
                        Box::new(spellwake_engine::toolbox::ApplyContinuousSpec::temporary_rule(
                            spellwake_engine::program::TemporaryRuleKind::SpellCostModifier {
                                players: spellwake_engine::program::AffectedPlayers::EachPlayer,
                                filter: spellwake_engine::program::ObjectFilter::any(),
                                amount: Box::new(spellwake_engine::program::ValueExpr::PlayerStat(
                                    spellwake_engine::program::PlayerStatExpr::PlayerHandSize(
                                        spellwake_engine::program::ResolvingPlayer::ActivePlayer,
                                    ),
                                )),
                                increase: true,
                                next_only: false,
                            },
                            spellwake_engine::characteristics::ResolvedDuration::UntilEndOfTurn,
                        )),
                    )],
                ),
            );
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1, P2, P3] {
                for _ in 0..3 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            // Give P0 1 card in hand and P1 4 cards in hand so choosing P1 vs P0 yields distinct tax amounts.
            cards.push(SeedCard {
                card: CardId(cid),
                owner: P0,
                destination: ObjectDestination::Hand,
                program: plains.clone(),
            });
            cid += 1;
            for _ in 0..4 {
                cards.push(SeedCard {
                    card: CardId(cid),
                    owner: P1,
                    destination: ObjectDestination::Hand,
                    program: plains.clone(),
                });
                cid += 1;
            }
            let sp = CardId(cid);
            cid += 1;
            let probe = CardId(cid);
            let probe_spell = compile_spec(
                &v,
                &CardSpec {
                    name: "Zero Cost Probe",
                    type_line: "Instant",
                    mana_cost: Some("{0}"),
                    pt: None,
                    oracle_text: "You gain 1 life.",
                },
            );
            cards.push(SeedCard {
                card: sp,
                owner: P2,
                destination: ObjectDestination::Hand,
                program: dynamic_tax,
            });
            cards.push(SeedCard {
                card: probe,
                owner: P2,
                destination: ObjectDestination::Hand,
                program: probe_spell,
            });
            let mut game = build_2hg_game(
                &v,
                cards,
                vec![],
                vec![FloatingMana {
                    player: P2,
                    mana_type: ManaType::White,
                    amount: 4.into(),
                }],
                TurnStart {
                    number: 1,
                    step: Step::PrecombatMain,
                },
            );
            game = pass_one(&game);
            game = pass_one(&game);
            let sp_id = find_card(&game, sp);
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P2,
                    command: GameCommand::CastUntargeted {
                        spell: sp_id,
                        payment: None,
                    },
                })
                .unwrap()
                .into_state();
            for _ in 0..8 {
                if game.pending_decision().is_some() {
                    break;
                }
                game = pass_one(&game);
            }
            let dec = game.pending_decision().expect(
                "Review v4 #4: SpellCostModifier.amount referencing ActivePlayer must prompt CR 805.9 choice",
            );
            assert_eq!(dec.chooser(), P2);
            assert!(matches!(dec.frame(), RuleFrame::PromptChoice(_)));
            // Choose P1 (4 cards in hand) -> frozen tax must be {4}, NOT {1} (P0's hand size)!
            let mut after = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P2,
                    command: GameCommand::Reply {
                        decision: dec.id(),
                        choice: DecisionReply::PromptChoice(
                            spellwake_engine::toolbox::PromptChoiceReply::Players(vec![P1]),
                        ),
                    },
                })
                .expect("P2 chooses active player P1")
                .into_state();
            // Active team gets priority after spell resolves; pass to Team 1 so P2 tries to cast probe.
            after = pass_one(&after);
            after = pass_one(&after);
            let probe_id = find_card(&after, probe);
            // Paying {1} (P0's hand size) or {3} must FAIL because tax is {4} (P1's hand size)!
            assert!(
                after
                    .advance(GameInput {
                        basis: after.basis().clone(),
                        actor: P2,
                        command: GameCommand::CastUntargeted {
                            spell: probe_id,
                            payment: Some(spend(&[(ManaType::White, 1)])),
                        },
                    })
                    .is_err(),
                "Review v4 #4: tax must be 4 (chosen P1's hand size), not 1 (lead P0's hand size)"
            );
            after
                .advance(GameInput {
                    basis: after.basis().clone(),
                    actor: P2,
                    command: GameCommand::CastUntargeted {
                        spell: probe_id,
                        payment: Some(spend(&[(ManaType::White, 4)])),
                    },
                })
                .expect("Review v4 #4: paying 4 mana (P1's hand size) satisfies SpellCostModifier");
        }
    });
}

#[test]
fn review_v5_solo_blocker_deficit_and_nested_entry_counter_exprs() {
    with_large_stack(|| {
        let v = vocab();
        let plains = plain_land(&v);
        let bear_p = bear(&v);
        let menace = compile_spec(
            &v,
            &CardSpec {
                name: "Menace Raider",
                type_line: "Creature \u{2014} Goblin",
                mana_cost: Some("{2}{R}"),
                pt: Some(("3", "2")),
                oracle_text: "Menace",
            },
        );
        let solo_blocker = compile_spec(
            &v,
            &CardSpec {
                name: "Lone Sentinel",
                type_line: "Creature \u{2014} Human Soldier",
                mana_cost: Some("{1}{W}"),
                pt: Some(("2", "3")),
                oracle_text: "Lone Sentinel can only attack or block alone.",
            },
        );

        // --- Subtest 1 (Review v5 #1): Staged `CanOnlyBlockAlone` creature blocking Menace must be REJECTED ---
        {
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1, P2, P3] {
                for _ in 0..3 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            let att = CardId(cid);
            cid += 1;
            let p2_solo = CardId(cid);
            cid += 1;
            let p3_bear = CardId(cid);
            cards.extend([
                SeedCard {
                    card: att,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: menace,
                },
                SeedCard {
                    card: p2_solo,
                    owner: P2,
                    destination: ObjectDestination::Battlefield { controller: P2 },
                    program: solo_blocker,
                },
                SeedCard {
                    card: p3_bear,
                    owner: P3,
                    destination: ObjectDestination::Battlefield { controller: P3 },
                    program: bear_p.clone(),
                },
            ]);
            let game = build_2hg_game(
                &v,
                cards,
                vec![att, p2_solo, p3_bear],
                vec![],
                TurnStart {
                    number: 1,
                    step: Step::Untap,
                },
            );
            let game = advance_to_combat_decision(game);
            let att_id = find_card(&game, att);
            let dec_att = game.pending_decision().expect("P0 attacks");
            let game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P0,
                    command: GameCommand::Reply {
                        decision: dec_att.id(),
                        choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                            attacker: att_id,
                            defender: P2,
                            defending_planeswalker: None,
                        }]),
                    },
                })
                .unwrap()
                .into_state();
            let blk = advance_to_combat_decision(game);
            let p2_solo_id = find_card(&blk, p2_solo);
            let dec_p2 = blk.pending_decision().expect("P2 blockers");
            let res = blk.advance(GameInput {
                basis: blk.basis().clone(),
                actor: P2,
                command: GameCommand::Reply {
                    decision: dec_p2.id(),
                    choice: DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                        blocker: p2_solo_id,
                        attacker: att_id,
                    }]),
                },
            });
            assert!(
                res.is_err(),
                "Review v5 #1: staged CanOnlyBlockAlone blocking Menace must be rejected even when P3 has a bear"
            );
        }

        // --- Subtest 2 (Review v5 #2a): `TemporaryStatic(OthersEnterWithCountersExpr)` + `PlayerHandSize(ActivePlayer)` ---
        {
            let temp_entry_counters = Program::instant(
                spellwake_engine::mana::ManaCost::free(),
                spellwake_engine::program::ExecutableBody::new(
                    spellwake_engine::program::BodyTarget::None,
                    vec![spellwake_engine::program::Instruction::ApplyContinuous(
                        Box::new(spellwake_engine::toolbox::ApplyContinuousSpec::temporary_rule(
                            spellwake_engine::program::TemporaryRuleKind::temporary_static(
                                spellwake_engine::characteristics::StaticContinuousAbility::Modifier {
                                    id: spellwake_engine::characteristics::StaticAbilityId(1),
                                    rule: spellwake_engine::characteristics::StaticModifierRule::OthersEnterWithCountersExpr {
                                        selector: Box::new(
                                            spellwake_engine::characteristics::PermanentSelector::default(),
                                        ),
                                        kind: spellwake_engine::effects::CounterKind::PlusOne,
                                        amount: Box::new(
                                            spellwake_engine::program::ValueExpr::PlayerStat(
                                                spellwake_engine::program::PlayerStatExpr::PlayerHandSize(
                                                    spellwake_engine::program::ResolvingPlayer::ActivePlayer,
                                                ),
                                            ),
                                        ),
                                    },
                                },
                            ),
                            spellwake_engine::characteristics::ResolvedDuration::UntilEndOfTurn,
                        )),
                    )],
                ),
            );
            let flash_bear = compile_spec(
                &v,
                &CardSpec {
                    name: "Flash Bear",
                    type_line: "Creature \u{2014} Bear",
                    mana_cost: Some("{0}"),
                    pt: Some(("2", "2")),
                    oracle_text: "Flash",
                },
            );
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1, P2, P3] {
                for _ in 0..3 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            // P0 has 1 card in hand; P1 has 4 cards in hand.
            cards.push(SeedCard {
                card: CardId(cid),
                owner: P0,
                destination: ObjectDestination::Hand,
                program: plains.clone(),
            });
            cid += 1;
            for _ in 0..4 {
                cards.push(SeedCard {
                    card: CardId(cid),
                    owner: P1,
                    destination: ObjectDestination::Hand,
                    program: plains.clone(),
                });
                cid += 1;
            }
            let sp = CardId(cid);
            cid += 1;
            let fbear = CardId(cid);
            cards.push(SeedCard {
                card: sp,
                owner: P2,
                destination: ObjectDestination::Hand,
                program: temp_entry_counters,
            });
            cards.push(SeedCard {
                card: fbear,
                owner: P2,
                destination: ObjectDestination::Hand,
                program: flash_bear.clone(),
            });
            let mut game = build_2hg_game(
                &v,
                cards,
                vec![],
                vec![],
                TurnStart {
                    number: 1,
                    step: Step::PrecombatMain,
                },
            );
            game = pass_one(&game);
            game = pass_one(&game);
            let sp_id = find_card(&game, sp);
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P2,
                    command: GameCommand::CastUntargeted {
                        spell: sp_id,
                        payment: None,
                    },
                })
                .unwrap()
                .into_state();
            for _ in 0..8 {
                if game.pending_decision().is_some() {
                    break;
                }
                game = pass_one(&game);
            }
            let dec = game.pending_decision().expect(
                "Review v5 #2a: TemporaryStatic(OthersEnterWithCountersExpr) must prompt CR 805.9 choice",
            );
            assert_eq!(dec.chooser(), P2);
            let mut after = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P2,
                    command: GameCommand::Reply {
                        decision: dec.id(),
                        choice: DecisionReply::PromptChoice(
                            spellwake_engine::toolbox::PromptChoiceReply::Players(vec![P1]),
                        ),
                    },
                })
                .expect("P2 chooses P1")
                .into_state();
            // Cast Flash Bear -> enters with 4 +1/+1 counters (P1's hand size), NOT 1 (P0's)!
            after = pass_one(&after);
            after = pass_one(&after);
            let fb_id = find_card(&after, fbear);
            after = after
                .advance(GameInput {
                    basis: after.basis().clone(),
                    actor: P2,
                    command: GameCommand::CastUntargeted {
                        spell: fb_id,
                        payment: None,
                    },
                })
                .unwrap()
                .into_state();
            for _ in 0..8 {
                if after.execution().window().entries().is_empty() {
                    break;
                }
                after = pass_one(&after);
            }
            let fb_bf = find_card(&after, fbear);
            let counters = after
                .execution()
                .counters_of_kind(fb_bf, spellwake_engine::effects::CounterKind::PlusOne);
            assert_eq!(
                counters,
                4.into(),
                "Review v5 #2a: Flash Bear must enter with 4 +1/+1 counters from chosen P1's hand"
            );
        }

        // --- Subtest 3 (Review v5 #2b): `NextSpellModifier.entry_counters` with `PlayerHandSize(ActivePlayer)` ---
        {
            let next_spell_counters = Program::instant(
                spellwake_engine::mana::ManaCost::free(),
                spellwake_engine::program::ExecutableBody::new(
                    spellwake_engine::program::BodyTarget::None,
                    vec![spellwake_engine::program::Instruction::ApplyContinuous(
                        Box::new(spellwake_engine::toolbox::ApplyContinuousSpec::temporary_rule(
                            spellwake_engine::program::TemporaryRuleKind::NextSpellModifier {
                                player: spellwake_engine::program::ResolvingPlayer::Controller,
                                filter: None,
                                cost_override: None,
                                keyword: None,
                                cast_keyword: None,
                                affinity_filter: None,
                                grant_ability: None,
                                entry_counters: vec![(
                                    spellwake_engine::effects::CounterKind::PlusOne,
                                    spellwake_engine::program::ValueExpr::PlayerStat(
                                        spellwake_engine::program::PlayerStatExpr::PlayerHandSize(
                                            spellwake_engine::program::ResolvingPlayer::ActivePlayer,
                                        ),
                                    ),
                                )],
                                entry_tapped: false,
                            },
                            spellwake_engine::characteristics::ResolvedDuration::UntilEndOfTurn,
                        )),
                    )],
                ),
            );
            let flash_bear = compile_spec(
                &v,
                &CardSpec {
                    name: "Flash Bear",
                    type_line: "Creature \u{2014} Bear",
                    mana_cost: Some("{0}"),
                    pt: Some(("2", "2")),
                    oracle_text: "Flash",
                },
            );
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1, P2, P3] {
                for _ in 0..3 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            cards.push(SeedCard {
                card: CardId(cid),
                owner: P0,
                destination: ObjectDestination::Hand,
                program: plains.clone(),
            });
            cid += 1;
            for _ in 0..4 {
                cards.push(SeedCard {
                    card: CardId(cid),
                    owner: P1,
                    destination: ObjectDestination::Hand,
                    program: plains.clone(),
                });
                cid += 1;
            }
            let sp = CardId(cid);
            cid += 1;
            let fbear = CardId(cid);
            cards.push(SeedCard {
                card: sp,
                owner: P2,
                destination: ObjectDestination::Hand,
                program: next_spell_counters,
            });
            cards.push(SeedCard {
                card: fbear,
                owner: P2,
                destination: ObjectDestination::Hand,
                program: flash_bear,
            });
            let mut game = build_2hg_game(
                &v,
                cards,
                vec![],
                vec![],
                TurnStart {
                    number: 1,
                    step: Step::PrecombatMain,
                },
            );
            game = pass_one(&game);
            game = pass_one(&game);
            let sp_id = find_card(&game, sp);
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P2,
                    command: GameCommand::CastUntargeted {
                        spell: sp_id,
                        payment: None,
                    },
                })
                .unwrap()
                .into_state();
            for _ in 0..8 {
                if game.pending_decision().is_some() {
                    break;
                }
                game = pass_one(&game);
            }
            let dec = game.pending_decision().expect(
                "Review v5 #2b: NextSpellModifier.entry_counters must prompt CR 805.9 choice",
            );
            assert_eq!(dec.chooser(), P2);
            let mut after = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P2,
                    command: GameCommand::Reply {
                        decision: dec.id(),
                        choice: DecisionReply::PromptChoice(
                            spellwake_engine::toolbox::PromptChoiceReply::Players(vec![P1]),
                        ),
                    },
                })
                .expect("P2 chooses P1")
                .into_state();
            after = pass_one(&after);
            after = pass_one(&after);
            let fb_id = find_card(&after, fbear);
            after = after
                .advance(GameInput {
                    basis: after.basis().clone(),
                    actor: P2,
                    command: GameCommand::CastUntargeted {
                        spell: fb_id,
                        payment: None,
                    },
                })
                .unwrap()
                .into_state();
            for _ in 0..8 {
                if after.execution().window().entries().is_empty() {
                    break;
                }
                after = pass_one(&after);
            }
            let fb_bf = find_card(&after, fbear);
            let counters = after
                .execution()
                .counters_of_kind(fb_bf, spellwake_engine::effects::CounterKind::PlusOne);
            assert_eq!(
                counters,
                4.into(),
                "Review v5 #2b: NextSpellModifier.entry_counters must freeze chosen P1's 4-card hand"
            );
        }
    });
}

#[test]
fn review_v6_prevent_up_to_and_combat_target_expr() {
    with_large_stack(|| {
        let v = vocab();
        let plains = plain_land(&v);
        let five_burn = compile_spec(
            &v,
            &CardSpec {
                name: "Five Burn",
                type_line: "Instant",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Five Burn deals 5 damage to any target.",
            },
        );

        // --- Subtest 1 (Review v6 #2): `TemporaryStatic(DamageRule { PreventUpToExpr(PlayerHandSize(ActivePlayer)) })` ---
        {
            let shield_spell = Program::instant(
                spellwake_engine::mana::ManaCost::free(),
                spellwake_engine::program::ExecutableBody::new(
                    spellwake_engine::program::BodyTarget::None,
                    vec![spellwake_engine::program::Instruction::ApplyContinuous(
                        Box::new(spellwake_engine::toolbox::ApplyContinuousSpec::temporary_rule(
                            spellwake_engine::program::TemporaryRuleKind::temporary_static(
                                spellwake_engine::characteristics::StaticContinuousAbility::DamageRule {
                                    id: spellwake_engine::characteristics::StaticAbilityId(1),
                                    rule: spellwake_engine::characteristics::StaticDamageRule::ModifyDamage {
                                        source: None,
                                        source_controller: spellwake_engine::program::PlayerRelation::AnyParticipant,
                                        recipient: spellwake_engine::characteristics::StaticDamageRecipient::Controller,
                                        kind: spellwake_engine::characteristics::StaticDamageKind::Any,
                                        op: spellwake_engine::characteristics::StaticDamageOp::PreventUpToExpr(
                                            Box::new(spellwake_engine::program::ValueExpr::PlayerStat(
                                                spellwake_engine::program::PlayerStatExpr::PlayerHandSize(
                                                    spellwake_engine::program::ResolvingPlayer::ActivePlayer,
                                                ),
                                            )),
                                        ),
                                    },
                                },
                            ),
                            spellwake_engine::characteristics::ResolvedDuration::UntilEndOfTurn,
                        )),
                    )],
                ),
            );
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1, P2, P3] {
                for _ in 0..3 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            cards.push(SeedCard {
                card: CardId(cid),
                owner: P0,
                destination: ObjectDestination::Hand,
                program: plains.clone(),
            });
            cid += 1;
            for _ in 0..4 {
                cards.push(SeedCard {
                    card: CardId(cid),
                    owner: P1,
                    destination: ObjectDestination::Hand,
                    program: plains.clone(),
                });
                cid += 1;
            }
            let shield_c = CardId(cid);
            cid += 1;
            let burn_c = CardId(cid);
            cards.push(SeedCard {
                card: shield_c,
                owner: P2,
                destination: ObjectDestination::Hand,
                program: shield_spell,
            });
            cards.push(SeedCard {
                card: burn_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: five_burn,
            });
            let mut game = build_2hg_game(
                &v,
                cards,
                vec![],
                vec![],
                TurnStart {
                    number: 1,
                    step: Step::PrecombatMain,
                },
            );
            game = pass_one(&game);
            game = pass_one(&game);
            let sh_id = find_card(&game, shield_c);
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P2,
                    command: GameCommand::CastUntargeted {
                        spell: sh_id,
                        payment: None,
                    },
                })
                .unwrap()
                .into_state();
            for _ in 0..8 {
                if game.pending_decision().is_some() {
                    break;
                }
                game = pass_one(&game);
            }
            let dec = game.pending_decision().expect(
                "Review v6 #2: TemporaryStatic(PreventUpToExpr(ActivePlayer)) must prompt CR 805.9",
            );
            assert_eq!(dec.chooser(), P2);
            let mut after = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P2,
                    command: GameCommand::Reply {
                        decision: dec.id(),
                        choice: DecisionReply::PromptChoice(
                            spellwake_engine::toolbox::PromptChoiceReply::Players(vec![P1]),
                        ),
                    },
                })
                .expect("P2 chooses P1 (4 cards)")
                .into_state();
            let burn_id = find_card(&after, burn_c);
            after = after
                .advance(GameInput {
                    basis: after.basis().clone(),
                    actor: P0,
                    command: GameCommand::CastPaid {
                        spell: burn_id,
                        target: spellwake_engine::targets::TargetRef::Player(P2),
                        payment: spend(&[]),
                    },
                })
                .expect("P0 casts Five Burn at P2")
                .into_state();
            for _ in 0..8 {
                if after.execution().window().entries().is_empty() {
                    break;
                }
                after = pass_one(&after);
            }
            assert_eq!(
                after.execution().life_total(P2).cloned(),
                Some(29.into()),
                "Review v6 #2: PreventUpToExpr must preserve chosen P1's 4-card hand (5 - 4 = 1 dmg, 30 -> 29)"
            );
        }

        // --- Subtest 2 (Review v6 #1): `TemporaryStatic(CombatTargetRule { CanBlockAdditionalExpr(PlayerHandSize(ActivePlayer)) })` ---
        {
            let block_boost = Program::instant(
                spellwake_engine::mana::ManaCost::free(),
                spellwake_engine::program::ExecutableBody::new(
                    spellwake_engine::program::BodyTarget::None,
                    vec![spellwake_engine::program::Instruction::ApplyContinuous(
                        Box::new(spellwake_engine::toolbox::ApplyContinuousSpec::temporary_rule(
                            spellwake_engine::program::TemporaryRuleKind::temporary_static(
                                spellwake_engine::characteristics::StaticContinuousAbility::CombatTargetRule {
                                    id: spellwake_engine::characteristics::StaticAbilityId(1),
                                    selector: spellwake_engine::characteristics::PermanentSelector::default(),
                                    rule: spellwake_engine::characteristics::CombatTargetRule::CanBlockAdditionalExpr(
                                        Box::new(spellwake_engine::program::ValueExpr::PlayerStat(
                                            spellwake_engine::program::PlayerStatExpr::PlayerHandSize(
                                                spellwake_engine::program::ResolvingPlayer::ActivePlayer,
                                            ),
                                        )),
                                    ),
                                },
                            ),
                            spellwake_engine::characteristics::ResolvedDuration::UntilEndOfTurn,
                        )),
                    )],
                ),
            );
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1, P2, P3] {
                for _ in 0..3 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            let sp = CardId(cid);
            cards.push(SeedCard {
                card: sp,
                owner: P2,
                destination: ObjectDestination::Hand,
                program: block_boost,
            });
            let mut game = build_2hg_game(
                &v,
                cards,
                vec![],
                vec![],
                TurnStart {
                    number: 1,
                    step: Step::PrecombatMain,
                },
            );
            game = pass_one(&game);
            game = pass_one(&game);
            let sp_id = find_card(&game, sp);
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P2,
                    command: GameCommand::CastUntargeted {
                        spell: sp_id,
                        payment: None,
                    },
                })
                .unwrap()
                .into_state();
            for _ in 0..8 {
                if game.pending_decision().is_some() {
                    break;
                }
                game = pass_one(&game);
            }
            let dec = game.pending_decision().expect(
                "Review v6 #1: CombatTargetRule::CanBlockAdditionalExpr(ActivePlayer) must prompt CR 805.9",
            );
            assert_eq!(dec.chooser(), P2);
            assert!(matches!(dec.frame(), RuleFrame::PromptChoice(_)));
        }
    });
}

#[test]
fn review_v7_additional_trigger_and_nested_conditions() {
    with_large_stack(|| {
        let v = vocab();
        let plains = plain_land(&v);
        let five_burn = compile_spec(
            &v,
            &CardSpec {
                name: "Five Burn",
                type_line: "Instant",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Five Burn deals 5 damage to any target.",
            },
        );

        // --- Subtest 1 (Review v7 #1): `AdditionalTrigger` with `SpellCastOrCopy` and `DealsDamage` ---
        for event in [
            spellwake_engine::characteristics::TriggerMultiplierEvent::SpellCastOrCopy(
                spellwake_engine::program::SpellFilter {
                    object: spellwake_engine::program::ObjectFilter::from_clause(
                        spellwake_engine::program::ObjectClause {
                            controller: spellwake_engine::program::ControllerFilter::ActivePlayer,
                            ..spellwake_engine::program::ObjectClause::default()
                        },
                    ),
                    ..spellwake_engine::program::SpellFilter::any()
                },
            ),
            spellwake_engine::characteristics::TriggerMultiplierEvent::DealsDamage {
                combat_only: false,
                to_player_only: false,
                source_controller: spellwake_engine::program::ControllerFilter::ActivePlayer,
            },
        ] {
            let mult_spell = Program::instant(
                spellwake_engine::mana::ManaCost::free(),
                spellwake_engine::program::ExecutableBody::new(
                    spellwake_engine::program::BodyTarget::None,
                    vec![spellwake_engine::program::Instruction::ApplyContinuous(
                        Box::new(spellwake_engine::toolbox::ApplyContinuousSpec::temporary_rule(
                            spellwake_engine::program::TemporaryRuleKind::temporary_static(
                                spellwake_engine::characteristics::StaticContinuousAbility::Modifier {
                                    id: spellwake_engine::characteristics::StaticAbilityId(1),
                                    rule: spellwake_engine::characteristics::StaticModifierRule::AdditionalTrigger(
                                        Box::new(spellwake_engine::characteristics::TriggerMultiplierRule {
                                            additional: 1,
                                            event,
                                            triggering_source: None,
                                            exclude_self: false,
                                            exclude_sacrifice_triggers: false,
                                            target_owned_emblems: false,
                                        }),
                                    ),
                                },
                            ),
                            spellwake_engine::characteristics::ResolvedDuration::UntilEndOfTurn,
                        )),
                    )],
                ),
            );
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1, P2, P3] {
                for _ in 0..3 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            let sp = CardId(cid);
            cards.push(SeedCard {
                card: sp,
                owner: P2,
                destination: ObjectDestination::Hand,
                program: mult_spell,
            });
            let mut game = build_2hg_game(
                &v,
                cards,
                vec![],
                vec![],
                TurnStart {
                    number: 1,
                    step: Step::PrecombatMain,
                },
            );
            game = pass_one(&game);
            game = pass_one(&game);
            let sp_id = find_card(&game, sp);
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P2,
                    command: GameCommand::CastUntargeted {
                        spell: sp_id,
                        payment: None,
                    },
                })
                .unwrap()
                .into_state();
            for _ in 0..8 {
                if game.pending_decision().is_some() {
                    break;
                }
                game = pass_one(&game);
            }
            let dec = game.pending_decision().expect(
                "Review v7 #1: AdditionalTrigger(SpellCastOrCopy/DealsDamage) with ActivePlayer must prompt CR 805.9",
            );
            assert_eq!(dec.chooser(), P2);
            assert!(matches!(dec.frame(), RuleFrame::PromptChoice(_)));
        }

        // --- Subtest 2 (Review v7 #2): Outer `TemporaryStatic.condition` AND inner `ConditionalModifyDamage.condition` ---
        for outer_condition in [false, true] {
            let cond = spellwake_engine::toolbox::ConditionExpr::Compare {
                left: Box::new(spellwake_engine::program::ValueExpr::PlayerStat(
                    spellwake_engine::program::PlayerStatExpr::PlayerHandSize(
                        spellwake_engine::program::ResolvingPlayer::ActivePlayer,
                    ),
                )),
                op: spellwake_engine::program::Comparison::GreaterOrEqual,
                right: Box::new(spellwake_engine::program::ValueExpr::Literal(4.into())),
            };
            let temp_rule = if outer_condition {
                spellwake_engine::program::TemporaryRuleKind::TemporaryStatic {
                    ability: Box::new(
                        spellwake_engine::characteristics::StaticContinuousAbility::DamageRule {
                            id: spellwake_engine::characteristics::StaticAbilityId(1),
                            rule: spellwake_engine::characteristics::StaticDamageRule::ModifyDamage {
                                source: None,
                                source_controller:
                                    spellwake_engine::program::PlayerRelation::AnyParticipant,
                                recipient:
                                    spellwake_engine::characteristics::StaticDamageRecipient::Controller,
                                kind: spellwake_engine::characteristics::StaticDamageKind::Any,
                                op: spellwake_engine::characteristics::StaticDamageOp::PreventAll,
                            },
                        },
                    ),
                    condition: Some(Box::new(cond)),
                    one_shot: false,
                    players: None,
                    choose_damage_source: false,
                }
            } else {
                spellwake_engine::program::TemporaryRuleKind::temporary_static(
                    spellwake_engine::characteristics::StaticContinuousAbility::DamageRule {
                        id: spellwake_engine::characteristics::StaticAbilityId(1),
                        rule:
                            spellwake_engine::characteristics::StaticDamageRule::ConditionalModifyDamage {
                                condition: Box::new(cond),
                                source: None,
                                source_controller:
                                    spellwake_engine::program::PlayerRelation::AnyParticipant,
                                recipient:
                                    spellwake_engine::characteristics::StaticDamageRecipient::Controller,
                                kind: spellwake_engine::characteristics::StaticDamageKind::Any,
                                op: spellwake_engine::characteristics::StaticDamageOp::PreventAll,
                            },
                    },
                )
            };
            let shield_spell = Program::instant(
                spellwake_engine::mana::ManaCost::free(),
                spellwake_engine::program::ExecutableBody::new(
                    spellwake_engine::program::BodyTarget::None,
                    vec![spellwake_engine::program::Instruction::ApplyContinuous(
                        Box::new(
                            spellwake_engine::toolbox::ApplyContinuousSpec::temporary_rule(
                                temp_rule,
                                spellwake_engine::characteristics::ResolvedDuration::UntilEndOfTurn,
                            ),
                        ),
                    )],
                ),
            );
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1, P2, P3] {
                for _ in 0..3 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            // P0 has 1 card (< 4); P1 has 4 cards (>= 4).
            cards.push(SeedCard {
                card: CardId(cid),
                owner: P0,
                destination: ObjectDestination::Hand,
                program: plains.clone(),
            });
            cid += 1;
            for _ in 0..4 {
                cards.push(SeedCard {
                    card: CardId(cid),
                    owner: P1,
                    destination: ObjectDestination::Hand,
                    program: plains.clone(),
                });
                cid += 1;
            }
            let sh_c = CardId(cid);
            cid += 1;
            let burn_c = CardId(cid);
            cards.push(SeedCard {
                card: sh_c,
                owner: P2,
                destination: ObjectDestination::Hand,
                program: shield_spell,
            });
            cards.push(SeedCard {
                card: burn_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: five_burn.clone(),
            });
            let mut game = build_2hg_game(
                &v,
                cards,
                vec![],
                vec![],
                TurnStart {
                    number: 1,
                    step: Step::PrecombatMain,
                },
            );
            game = pass_one(&game);
            game = pass_one(&game);
            let sh_id = find_card(&game, sh_c);
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P2,
                    command: GameCommand::CastUntargeted {
                        spell: sh_id,
                        payment: None,
                    },
                })
                .unwrap()
                .into_state();
            for _ in 0..8 {
                if game.pending_decision().is_some() {
                    break;
                }
                game = pass_one(&game);
            }
            let dec = game.pending_decision().expect(
                "Review v7 #2: TemporaryStatic/ConditionalModifyDamage condition must prompt CR 805.9",
            );
            assert_eq!(dec.chooser(), P2);
            let mut after = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P2,
                    command: GameCommand::Reply {
                        decision: dec.id(),
                        choice: DecisionReply::PromptChoice(
                            spellwake_engine::toolbox::PromptChoiceReply::Players(vec![P1]),
                        ),
                    },
                })
                .expect("P2 chooses P1 (4 cards -> condition true)")
                .into_state();
            let burn_id = find_card(&after, burn_c);
            after = after
                .advance(GameInput {
                    basis: after.basis().clone(),
                    actor: P0,
                    command: GameCommand::CastPaid {
                        spell: burn_id,
                        target: spellwake_engine::targets::TargetRef::Player(P2),
                        payment: spend(&[]),
                    },
                })
                .expect("P0 casts Five Burn at P2")
                .into_state();
            for _ in 0..8 {
                if after.execution().window().entries().is_empty() {
                    break;
                }
                after = pass_one(&after);
            }
            assert_eq!(
                after.execution().life_total(P2).cloned(),
                Some(30.into()),
                "Review v7 #2 (outer_condition={outer_condition}): choosing P1 (4 cards >= 4) must keep condition true and prevent all 5 damage"
            );
        }

        // --- Subtest 3 (Review v8 #1): `AdditionalTrigger(SpellCastOrCopy)` actually doubles triggers ONLY for chosen P1 ---
        {
            let watcher = compile_spec(
                &v,
                &CardSpec {
                    name: "Spell Watcher",
                    type_line: "Enchantment",
                    mana_cost: Some("{1}{W}"),
                    pt: None,
                    oracle_text: "Whenever an opponent casts a spell, you gain 1 life.",
                },
            );
            let zero_instant = compile_spec(
                &v,
                &CardSpec {
                    name: "Zero Cantrip",
                    type_line: "Instant",
                    mana_cost: Some("{0}"),
                    pt: None,
                    oracle_text: "You gain 0 life.",
                },
            );
            let mult_spell = Program::instant(
                spellwake_engine::mana::ManaCost::free(),
                spellwake_engine::program::ExecutableBody::new(
                    spellwake_engine::program::BodyTarget::None,
                    vec![spellwake_engine::program::Instruction::ApplyContinuous(
                        Box::new(spellwake_engine::toolbox::ApplyContinuousSpec::temporary_rule(
                            spellwake_engine::program::TemporaryRuleKind::temporary_static(
                                spellwake_engine::characteristics::StaticContinuousAbility::Modifier {
                                    id: spellwake_engine::characteristics::StaticAbilityId(1),
                                    rule: spellwake_engine::characteristics::StaticModifierRule::AdditionalTrigger(
                                        Box::new(spellwake_engine::characteristics::TriggerMultiplierRule {
                                            additional: 1,
                                            event: spellwake_engine::characteristics::TriggerMultiplierEvent::SpellCastOrCopy(
                                                spellwake_engine::program::SpellFilter {
                                                    object: spellwake_engine::program::ObjectFilter::from_clause(
                                                        spellwake_engine::program::ObjectClause {
                                                            controller: spellwake_engine::program::ControllerFilter::ActivePlayer,
                                                            ..spellwake_engine::program::ObjectClause::default()
                                                        },
                                                    ),
                                                    ..spellwake_engine::program::SpellFilter::any()
                                                },
                                            ),
                                            triggering_source: None,
                                            exclude_self: false,
                                            exclude_sacrifice_triggers: false,
                                            target_owned_emblems: false,
                                        }),
                                    ),
                                },
                            ),
                            spellwake_engine::characteristics::ResolvedDuration::UntilEndOfTurn,
                        )),
                    )],
                ),
            );
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1, P2, P3] {
                for _ in 0..3 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            let watch_c = CardId(cid);
            cid += 1;
            let mult_c = CardId(cid);
            cid += 1;
            let p0_sp = CardId(cid);
            cid += 1;
            let p1_sp = CardId(cid);
            cards.extend([
                SeedCard {
                    card: watch_c,
                    owner: P2,
                    destination: ObjectDestination::Battlefield { controller: P2 },
                    program: watcher,
                },
                SeedCard {
                    card: mult_c,
                    owner: P2,
                    destination: ObjectDestination::Hand,
                    program: mult_spell,
                },
                SeedCard {
                    card: p0_sp,
                    owner: P0,
                    destination: ObjectDestination::Hand,
                    program: zero_instant.clone(),
                },
                SeedCard {
                    card: p1_sp,
                    owner: P1,
                    destination: ObjectDestination::Hand,
                    program: zero_instant,
                },
            ]);
            let mut game = build_2hg_game(
                &v,
                cards,
                vec![watch_c],
                vec![],
                TurnStart {
                    number: 1,
                    step: Step::PrecombatMain,
                },
            );
            game = pass_one(&game);
            game = pass_one(&game);
            let m_id = find_card(&game, mult_c);
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P2,
                    command: GameCommand::CastUntargeted {
                        spell: m_id,
                        payment: None,
                    },
                })
                .unwrap()
                .into_state();
            for _ in 0..8 {
                if game.pending_decision().is_some() {
                    break;
                }
                game = pass_one(&game);
            }
            let dec = game
                .pending_decision()
                .expect("CR 805.9 prompt for AdditionalTrigger");
            // Choose P1 (NOT lead P0)!
            let mut after = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P2,
                    command: GameCommand::Reply {
                        decision: dec.id(),
                        choice: DecisionReply::PromptChoice(
                            spellwake_engine::toolbox::PromptChoiceReply::Players(vec![P1]),
                        ),
                    },
                })
                .expect("P2 chooses P1 for AdditionalTrigger")
                .into_state();
            // P0 casts a spell -> NOT doubled -> P2 gains 1 life (30 -> 31).
            let p0_id = find_card(&after, p0_sp);
            after = after
                .advance(GameInput {
                    basis: after.basis().clone(),
                    actor: P0,
                    command: GameCommand::CastUntargeted {
                        spell: p0_id,
                        payment: None,
                    },
                })
                .unwrap()
                .into_state();
            for _ in 0..16 {
                if after.execution().window().entries().is_empty() {
                    break;
                }
                after = pass_one(&after);
            }
            assert_eq!(
                after.execution().life_total(P2).cloned(),
                Some(31.into()),
                "Review v8 #1: P0 cast must NOT double since P1 was selected"
            );
            // P1 casts a spell -> DOUBLED -> P2 gains 2 life (31 -> 33)!
            let p1_id = find_card(&after, p1_sp);
            after = after
                .advance(GameInput {
                    basis: after.basis().clone(),
                    actor: P1,
                    command: GameCommand::CastUntargeted {
                        spell: p1_id,
                        payment: None,
                    },
                })
                .unwrap()
                .into_state();
            for _ in 0..16 {
                if let Some(d) = after.pending_decision()
                    && let RuleFrame::Triggers(order) = d.frame()
                {
                    after = after
                        .advance(GameInput {
                            basis: after.basis().clone(),
                            actor: d.chooser(),
                            command: GameCommand::Reply {
                                decision: d.id(),
                                choice: DecisionReply::OrderTriggers(order.instances().to_vec()),
                            },
                        })
                        .unwrap()
                        .into_state();
                    continue;
                }
                if after.execution().window().entries().is_empty() {
                    break;
                }
                after = pass_one(&after);
            }
            assert_eq!(
                after.execution().life_total(P2).cloned(),
                Some(33.into()),
                "Review v8 #1: P1 cast MUST double Spell Watcher trigger (+2 life: 31 -> 33)"
            );
        }

        // --- Subtest 4 (Review v8 #2 & #3): `CastPermissionRule::Flash` + `TurnDamageSources.source_filter` ---
        {
            let flash_spell = Program::instant(
                spellwake_engine::mana::ManaCost::free(),
                spellwake_engine::program::ExecutableBody::new(
                    spellwake_engine::program::BodyTarget::None,
                    vec![spellwake_engine::program::Instruction::ApplyContinuous(
                        Box::new(spellwake_engine::toolbox::ApplyContinuousSpec::temporary_rule(
                            spellwake_engine::program::TemporaryRuleKind::temporary_static(
                                spellwake_engine::characteristics::StaticContinuousAbility::CastPermission {
                                    id: spellwake_engine::characteristics::StaticAbilityId(1),
                                    permission: spellwake_engine::characteristics::CastPermissionRule::Flash {
                                        any_player: true,
                                        matching: spellwake_engine::program::SpellFilter {
                                            object: spellwake_engine::program::ObjectFilter::from_clause(
                                                spellwake_engine::program::ObjectClause {
                                                    controller: spellwake_engine::program::ControllerFilter::ActivePlayer,
                                                    ..spellwake_engine::program::ObjectClause::default()
                                                },
                                            ),
                                            ..spellwake_engine::program::SpellFilter::any()
                                        },
                                    },
                                },
                            ),
                            spellwake_engine::characteristics::ResolvedDuration::UntilEndOfTurn,
                        )),
                    )],
                ),
            );
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1, P2, P3] {
                for _ in 0..3 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            let zero_sorcery = compile_spec(
                &v,
                &CardSpec {
                    name: "Zero Sorcery",
                    type_line: "Sorcery",
                    mana_cost: Some("{0}"),
                    pt: None,
                    oracle_text: "You gain 1 life.",
                },
            );
            let fl_c = CardId(cid);
            cid += 1;
            let p0_sorc = CardId(cid);
            cid += 1;
            let p1_sorc = CardId(cid);
            cards.push(SeedCard {
                card: fl_c,
                owner: P2,
                destination: ObjectDestination::Hand,
                program: flash_spell,
            });
            cards.push(SeedCard {
                card: p0_sorc,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: zero_sorcery.clone(),
            });
            cards.push(SeedCard {
                card: p1_sorc,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: zero_sorcery,
            });
            let mut game = build_2hg_game(
                &v,
                cards,
                vec![],
                vec![],
                TurnStart {
                    number: 1,
                    step: Step::BeginningCombat,
                },
            );
            game = pass_one(&game);
            game = pass_one(&game);
            let fl_id = find_card(&game, fl_c);
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P2,
                    command: GameCommand::CastUntargeted {
                        spell: fl_id,
                        payment: None,
                    },
                })
                .unwrap()
                .into_state();
            for _ in 0..8 {
                if game.pending_decision().is_some() {
                    break;
                }
                game = pass_one(&game);
            }
            let dec = game.pending_decision().expect(
                "Review v8 #2: CastPermissionRule::Flash with ActivePlayer SpellFilter must prompt CR 805.9",
            );
            assert_eq!(dec.chooser(), P2);
            // Review v9 #1: P2 chooses P1 -> in BeginningCombat (non-main), P0 must NOT get Flash, P1 MUST get Flash!
            let after_fl = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P2,
                    command: GameCommand::Reply {
                        decision: dec.id(),
                        choice: DecisionReply::PromptChoice(
                            spellwake_engine::toolbox::PromptChoiceReply::Players(vec![P1]),
                        ),
                    },
                })
                .expect("P2 chooses P1 for Flash")
                .into_state();
            let p0_sorc_id = find_card(&after_fl, p0_sorc);
            let p1_sorc_id = find_card(&after_fl, p1_sorc);
            assert!(
                after_fl
                    .advance(GameInput {
                        basis: after_fl.basis().clone(),
                        actor: P0,
                        command: GameCommand::CastUntargeted {
                            spell: p0_sorc_id,
                            payment: None,
                        },
                    })
                    .is_err(),
                "Review v9 #1: P0 must NOT get Flash during BeginningCombat when P1 was selected"
            );
            after_fl
                .advance(GameInput {
                    basis: after_fl.basis().clone(),
                    actor: P1,
                    command: GameCommand::CastUntargeted {
                        spell: p1_sorc_id,
                        payment: None,
                    },
                })
                .expect("Review v9 #1: chosen teammate P1 MUST get Flash during BeginningCombat");

            // Review v8 #3 & v9 #3: `ConditionExpr::TurnDamageSources` with `source_filter` (both `controller` and `owner` = ActivePlayer)
            let ping_burn = compile_spec(
                &v,
                &CardSpec {
                    name: "One Ping",
                    type_line: "Instant",
                    mana_cost: Some("{0}"),
                    pt: None,
                    oracle_text: "One Ping deals 1 damage to any target.",
                },
            );
            for (use_owner, choose_seat, expected_life) in
                [(false, P1, 34), (true, P0, 29), (true, P1, 34)]
            {
                let clause = if use_owner {
                    spellwake_engine::program::ObjectClause {
                        owner: spellwake_engine::program::ControllerFilter::ActivePlayer,
                        ..spellwake_engine::program::ObjectClause::default()
                    }
                } else {
                    spellwake_engine::program::ObjectClause {
                        controller: spellwake_engine::program::ControllerFilter::ActivePlayer,
                        ..spellwake_engine::program::ObjectClause::default()
                    }
                };
                let check_damage_spell = Program::instant(
                    spellwake_engine::mana::ManaCost::free(),
                    spellwake_engine::program::ExecutableBody::new(
                        spellwake_engine::program::BodyTarget::None,
                        vec![
                            spellwake_engine::program::Instruction::BranchCondition {
                                condition: Box::new(
                                    spellwake_engine::toolbox::ConditionExpr::TurnDamageSources {
                                        source_filter: Box::new(
                                            spellwake_engine::program::ObjectFilter::from_clause(
                                                clause,
                                            ),
                                        ),
                                        recipient_player: None,
                                        recipient_object: None,
                                        combat_only: false,
                                        min_count: 1,
                                        min_damage: 1,
                                    },
                                ),
                                destination: 2,
                            },
                            spellwake_engine::program::Instruction::AdjustLife(Box::new(
                                spellwake_engine::toolbox::AdjustLifeSpec::gain(
                                    spellwake_engine::toolbox::PlayerSelector::Resolving(
                                        spellwake_engine::program::ResolvingPlayer::Controller,
                                    ),
                                    spellwake_engine::program::ValueExpr::Literal(5.into()),
                                ),
                            )),
                        ],
                    ),
                );
                let mut cards2 = Vec::new();
                let mut cid2 = 1u64;
                for seat in [P0, P1, P2, P3] {
                    for _ in 0..3 {
                        cards2.push(SeedCard {
                            card: CardId(cid2),
                            owner: seat,
                            destination: ObjectDestination::LibraryTop,
                            program: plains.clone(),
                        });
                        cid2 += 1;
                    }
                }
                let p1_ping = CardId(cid2);
                cid2 += 1;
                let chk_c = CardId(cid2);
                cards2.push(SeedCard {
                    card: p1_ping,
                    owner: P1,
                    destination: ObjectDestination::Hand,
                    program: ping_burn.clone(),
                });
                cards2.push(SeedCard {
                    card: chk_c,
                    owner: P2,
                    destination: ObjectDestination::Hand,
                    program: check_damage_spell,
                });
                let mut g2 = build_2hg_game(
                    &v,
                    cards2,
                    vec![],
                    vec![],
                    TurnStart {
                        number: 1,
                        step: Step::PrecombatMain,
                    },
                );
                let ping_id = find_card(&g2, p1_ping);
                g2 = g2
                    .advance(GameInput {
                        basis: g2.basis().clone(),
                        actor: P1,
                        command: GameCommand::CastPaid {
                            spell: ping_id,
                            target: spellwake_engine::targets::TargetRef::Player(P2),
                            payment: spend(&[]),
                        },
                    })
                    .unwrap()
                    .into_state();
                for _ in 0..8 {
                    if g2.execution().window().entries().is_empty() {
                        break;
                    }
                    g2 = pass_one(&g2);
                }
                assert_eq!(g2.execution().life_total(P2).cloned(), Some(29.into()));
                g2 = pass_one(&g2);
                g2 = pass_one(&g2);
                let chk_id = find_card(&g2, chk_c);
                g2 = g2
                    .advance(GameInput {
                        basis: g2.basis().clone(),
                        actor: P2,
                        command: GameCommand::CastUntargeted {
                            spell: chk_id,
                            payment: None,
                        },
                    })
                    .unwrap()
                    .into_state();
                for _ in 0..8 {
                    if g2.pending_decision().is_some() {
                        break;
                    }
                    g2 = pass_one(&g2);
                }
                let dec2 = g2.pending_decision().expect(
                    "Review v8/v9 #3: TurnDamageSources.source_filter(ActivePlayer) must prompt CR 805.9",
                );
                assert_eq!(dec2.chooser(), P2);
                let g2_done = g2
                    .advance(GameInput {
                        basis: g2.basis().clone(),
                        actor: P2,
                        command: GameCommand::Reply {
                            decision: dec2.id(),
                            choice: DecisionReply::PromptChoice(
                                spellwake_engine::toolbox::PromptChoiceReply::Players(vec![
                                    choose_seat,
                                ]),
                            ),
                        },
                    })
                    .expect("P2 chooses active teammate")
                    .into_state();
                assert_eq!(
                    g2_done.execution().life_total(P2).cloned(),
                    Some(expected_life.into()),
                    "Review v9 #3 (use_owner={use_owner}, chosen={choose_seat:?}): TurnDamageSources must respect controller AND owner filter"
                );
            }
        }
    });
}

#[test]
fn review_v10_departed_damage_source_owner_and_team_aware_opponent_filters() {
    with_large_stack(|| {
        let v = vocab();
        let plains = plain_land(&v);

        // Part 1: Departed damage source with distinct owner (P0) vs controller (P1).
        // P1 controls a creature owned by P0 and sacrifices it to deal 1 damage to P2.
        // Because the permanent changed zones on sacrifice, its battlefield ObjectId is gone
        // from `window.cards()`, so `TurnDamageRecord.source_owner` must come from the captured
        // `DamageSource::Object` owner (P0), NOT fall back to `source_controller` (P1).
        let sac_pinger = compile_spec(
            &v,
            &CardSpec {
                name: "Borrowed Fanatic",
                type_line: "Creature — Goblin",
                mana_cost: Some("{R}"),
                pt: Some(("1", "1")),
                oracle_text: "Sacrifice Borrowed Fanatic: Borrowed Fanatic deals 1 damage to any target.",
            },
        );
        for (choose_seat, expected_life) in [(P0, 34), (P1, 29)] {
            let check_owner_spell = Program::instant(
                spellwake_engine::mana::ManaCost::free(),
                spellwake_engine::program::ExecutableBody::new(
                    spellwake_engine::program::BodyTarget::None,
                    vec![
                        spellwake_engine::program::Instruction::BranchCondition {
                            condition: Box::new(
                                spellwake_engine::toolbox::ConditionExpr::TurnDamageSources {
                                    source_filter: Box::new(
                                        spellwake_engine::program::ObjectFilter::from_clause(
                                            spellwake_engine::program::ObjectClause {
                                                owner: spellwake_engine::program::ControllerFilter::ActivePlayer,
                                                ..spellwake_engine::program::ObjectClause::default()
                                            },
                                        ),
                                    ),
                                    recipient_player: None,
                                    recipient_object: None,
                                    combat_only: false,
                                    min_count: 1,
                                    min_damage: 1,
                                },
                            ),
                            destination: 2,
                        },
                        spellwake_engine::program::Instruction::AdjustLife(Box::new(
                            spellwake_engine::toolbox::AdjustLifeSpec::gain(
                                spellwake_engine::toolbox::PlayerSelector::Resolving(
                                    spellwake_engine::program::ResolvingPlayer::Controller,
                                ),
                                spellwake_engine::program::ValueExpr::Literal(5.into()),
                            ),
                        )),
                    ],
                ),
            );
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1, P2, P3] {
                for _ in 0..3 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            let pinger_c = CardId(cid);
            cid += 1;
            let chk_c = CardId(cid);
            cards.push(SeedCard {
                card: pinger_c,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: sac_pinger.clone(),
            });
            cards.push(SeedCard {
                card: chk_c,
                owner: P2,
                destination: ObjectDestination::Hand,
                program: check_owner_spell,
            });
            let mut g = build_2hg_game(
                &v,
                cards,
                vec![pinger_c],
                vec![],
                TurnStart {
                    number: 1,
                    step: Step::PrecombatMain,
                },
            );
            let pinger_id = find_card(&g, pinger_c);
            g = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor: P1,
                    command: GameCommand::ActivateAbility {
                        source: pinger_id,
                        ability: sac_pinger.activated[0].id,
                        target: spellwake_engine::targets::TargetRef::Player(P2),
                        payment: None,
                    },
                })
                .expect("P1 activates Borrowed Fanatic sacrifice-ping")
                .into_state();
            // Confirm the battlefield ObjectId has genuinely departed before damage resolves.
            assert!(
                g.execution().window().cards().get(pinger_id).is_none(),
                "sacrificed battlefield ObjectId must be departed from window.cards()"
            );
            for _ in 0..8 {
                if g.execution().window().entries().is_empty() {
                    break;
                }
                g = pass_one(&g);
            }
            assert_eq!(g.execution().life_total(P2).cloned(), Some(29.into()));
            // Pass Team 0 priority to Team 1 (P2).
            g = pass_one(&g);
            g = pass_one(&g);
            let chk_id = find_card(&g, chk_c);
            g = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor: P2,
                    command: GameCommand::CastUntargeted {
                        spell: chk_id,
                        payment: None,
                    },
                })
                .expect("P2 casts owner check")
                .into_state();
            for _ in 0..8 {
                if g.pending_decision().is_some() {
                    break;
                }
                g = pass_one(&g);
            }
            let dec = g
                .pending_decision()
                .expect("CR 805.9 prompt for ActivePlayer owner filter");
            let g_done = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor: P2,
                    command: GameCommand::Reply {
                        decision: dec.id(),
                        choice: DecisionReply::PromptChoice(
                            spellwake_engine::toolbox::PromptChoiceReply::Players(vec![
                                choose_seat,
                            ]),
                        ),
                    },
                })
                .expect("P2 chooses active teammate")
                .into_state();
            assert_eq!(
                g_done.execution().life_total(P2).cloned(),
                Some(expected_life.into()),
                "Review v10 #1 (chosen={choose_seat:?}): departed P0-owned/P1-controlled source must preserve owner P0"
            );
        }

        // Part 2a: Team-aware opponent checks in `world_eval.rs` (`TurnDamageSources`).
        // P1 (P0's teammate) deals 1 damage to P2. For P0:
        // - `controller: Opponent` => false (P1 is teammate, not opponent)
        // - `owner: Opponent` => false (P1 is teammate, not opponent)
        // - `owner: NotYou` => true (P1 != P0)
        let ping_burn = compile_spec(
            &v,
            &CardSpec {
                name: "Teammate Ping",
                type_line: "Instant",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Teammate Ping deals 1 damage to any target.",
            },
        );
        let cases = [
            (
                "controller_opponent",
                spellwake_engine::program::ObjectClause {
                    controller: spellwake_engine::program::ControllerFilter::Opponent,
                    ..spellwake_engine::program::ObjectClause::default()
                },
                30,
            ),
            (
                "owner_opponent",
                spellwake_engine::program::ObjectClause {
                    owner: spellwake_engine::program::ControllerFilter::Opponent,
                    ..spellwake_engine::program::ObjectClause::default()
                },
                30,
            ),
            (
                "owner_not_you",
                spellwake_engine::program::ObjectClause {
                    owner: spellwake_engine::program::ControllerFilter::NotYou,
                    ..spellwake_engine::program::ObjectClause::default()
                },
                35,
            ),
            (
                "controller_owner_opponent_excludes_teammate",
                spellwake_engine::program::ObjectClause {
                    controller: spellwake_engine::program::ControllerFilter::OwnerOpponent,
                    ..spellwake_engine::program::ObjectClause::default()
                },
                30,
            ),
        ];
        for (label, clause, expected_p0_life) in cases {
            let check_spell = Program::instant(
                spellwake_engine::mana::ManaCost::free(),
                spellwake_engine::program::ExecutableBody::new(
                    spellwake_engine::program::BodyTarget::None,
                    vec![
                        spellwake_engine::program::Instruction::BranchCondition {
                            condition: Box::new(
                                spellwake_engine::toolbox::ConditionExpr::TurnDamageSources {
                                    source_filter: Box::new(
                                        spellwake_engine::program::ObjectFilter::from_clause(
                                            clause,
                                        ),
                                    ),
                                    recipient_player: None,
                                    recipient_object: None,
                                    combat_only: false,
                                    min_count: 1,
                                    min_damage: 1,
                                },
                            ),
                            destination: 2,
                        },
                        spellwake_engine::program::Instruction::AdjustLife(Box::new(
                            spellwake_engine::toolbox::AdjustLifeSpec::gain(
                                spellwake_engine::toolbox::PlayerSelector::Resolving(
                                    spellwake_engine::program::ResolvingPlayer::Controller,
                                ),
                                spellwake_engine::program::ValueExpr::Literal(5.into()),
                            ),
                        )),
                    ],
                ),
            );
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1, P2, P3] {
                for _ in 0..3 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            let ping_c = CardId(cid);
            cid += 1;
            let chk_c = CardId(cid);
            cards.push(SeedCard {
                card: ping_c,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: ping_burn.clone(),
            });
            cards.push(SeedCard {
                card: chk_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: check_spell,
            });
            let mut g = build_2hg_game(
                &v,
                cards,
                vec![],
                vec![],
                TurnStart {
                    number: 1,
                    step: Step::PrecombatMain,
                },
            );
            let ping_id = find_card(&g, ping_c);
            g = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor: P1,
                    command: GameCommand::CastPaid {
                        spell: ping_id,
                        target: spellwake_engine::targets::TargetRef::Player(P2),
                        payment: spend(&[]),
                    },
                })
                .expect("P1 casts Teammate Ping")
                .into_state();
            for _ in 0..8 {
                if g.execution().window().entries().is_empty() {
                    break;
                }
                g = pass_one(&g);
            }
            let chk_id = find_card(&g, chk_c);
            g = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor: P0,
                    command: GameCommand::CastUntargeted {
                        spell: chk_id,
                        payment: None,
                    },
                })
                .expect("P0 casts TurnDamageSources check")
                .into_state();
            for _ in 0..8 {
                if g.execution().window().entries().is_empty() {
                    break;
                }
                g = pass_one(&g);
            }
            assert_eq!(
                g.execution().life_total(P0).cloned(),
                Some(expected_p0_life.into()),
                "Review v10 #2 ({label}): Opponent filter must exclude teammate P1 while NotYou includes P1"
            );
        }

        // Verify `clause.controller: OwnerOpponent` matches an actual opponent-owned damage source
        // (P2 deals 1 damage to P0 -> P0 checks `controller: OwnerOpponent` -> true, P0 goes 29 -> 34).
        {
            let check_opp_owned = Program::instant(
                spellwake_engine::mana::ManaCost::free(),
                spellwake_engine::program::ExecutableBody::new(
                    spellwake_engine::program::BodyTarget::None,
                    vec![
                        spellwake_engine::program::Instruction::BranchCondition {
                            condition: Box::new(
                                spellwake_engine::toolbox::ConditionExpr::TurnDamageSources {
                                    source_filter: Box::new(
                                        spellwake_engine::program::ObjectFilter::from_clause(
                                            spellwake_engine::program::ObjectClause {
                                                controller: spellwake_engine::program::ControllerFilter::OwnerOpponent,
                                                ..spellwake_engine::program::ObjectClause::default()
                                            },
                                        ),
                                    ),
                                    recipient_player: None,
                                    recipient_object: None,
                                    combat_only: false,
                                    min_count: 1,
                                    min_damage: 1,
                                },
                            ),
                            destination: 2,
                        },
                        spellwake_engine::program::Instruction::AdjustLife(Box::new(
                            spellwake_engine::toolbox::AdjustLifeSpec::gain(
                                spellwake_engine::toolbox::PlayerSelector::Resolving(
                                    spellwake_engine::program::ResolvingPlayer::Controller,
                                ),
                                spellwake_engine::program::ValueExpr::Literal(5.into()),
                            ),
                        )),
                    ],
                ),
            );
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1, P2, P3] {
                for _ in 0..3 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            let p2_ping_c = CardId(cid);
            cid += 1;
            let p0_chk_c = CardId(cid);
            cards.push(SeedCard {
                card: p2_ping_c,
                owner: P2,
                destination: ObjectDestination::Hand,
                program: ping_burn.clone(),
            });
            cards.push(SeedCard {
                card: p0_chk_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: check_opp_owned,
            });
            let mut g = build_2hg_game(
                &v,
                cards,
                vec![],
                vec![],
                TurnStart {
                    number: 1,
                    step: Step::PrecombatMain,
                },
            );
            // Pass Team 0 priority to Team 1 (P2) so P2 casts ping at P0.
            g = pass_one(&g);
            g = pass_one(&g);
            let p2_ping_id = find_card(&g, p2_ping_c);
            g = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor: P2,
                    command: GameCommand::CastPaid {
                        spell: p2_ping_id,
                        target: spellwake_engine::targets::TargetRef::Player(P0),
                        payment: spend(&[]),
                    },
                })
                .expect("P2 casts ping at P0")
                .into_state();
            for _ in 0..8 {
                if g.execution().window().entries().is_empty() {
                    break;
                }
                g = pass_one(&g);
            }
            assert_eq!(g.execution().life_total(P0).cloned(), Some(29.into()));
            let p0_chk_id = find_card(&g, p0_chk_c);
            g = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor: P0,
                    command: GameCommand::CastUntargeted {
                        spell: p0_chk_id,
                        payment: None,
                    },
                })
                .expect("P0 casts OwnerOpponent check")
                .into_state();
            for _ in 0..8 {
                if g.execution().window().entries().is_empty() {
                    break;
                }
                g = pass_one(&g);
            }
            assert_eq!(
                g.execution().life_total(P0).cloned(),
                Some(34.into()),
                "Review v11 #2: clause.controller == OwnerOpponent must match opponent-owned damage source"
            );
        }

        // Part 2b: Team-aware opponent checks in `casting.rs` (`SpellFilter` `OpponentOf` and `Opponent`).
        // A static Flash permission controlled by P0 matching `OpponentOf(Some(P0))` OR `Opponent`
        // must NOT grant Flash to P0's teammate P1, and MUST grant Flash to opponent P2.
        let free_sorcery = compile_spec(
            &v,
            &CardSpec {
                name: "Zero Sorcery",
                type_line: "Sorcery",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "You gain 1 life.",
            },
        );
        for (label, ctrl_filter) in [
            (
                "OpponentOf(P0)",
                spellwake_engine::program::ControllerFilter::OpponentOf(Some(P0)),
            ),
            (
                "Opponent",
                spellwake_engine::program::ControllerFilter::Opponent,
            ),
        ] {
            let opp_flash_filter = spellwake_engine::program::SpellFilter {
                object: spellwake_engine::program::ObjectFilter::from_clause(
                    spellwake_engine::program::ObjectClause {
                        controller: ctrl_filter,
                        ..spellwake_engine::program::ObjectClause::default()
                    },
                ),
                ..spellwake_engine::program::SpellFilter::any()
            };
            let mut opp_flash_artifact =
                Program::artifact(Some(spellwake_engine::mana::ManaCost::free()), vec![]);
            opp_flash_artifact.continuous = Some(Box::new(
                spellwake_engine::characteristics::StaticContinuousAbility::CastPermission {
                    id: spellwake_engine::characteristics::StaticAbilityId(1),
                    permission: spellwake_engine::characteristics::CastPermissionRule::Flash {
                        matching: opp_flash_filter,
                        any_player: true,
                    },
                },
            ));
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1, P2, P3] {
                for _ in 0..3 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            let art_c = CardId(cid);
            cid += 1;
            let p1_sorc_c = CardId(cid);
            cid += 1;
            let p2_sorc_c = CardId(cid);
            cards.push(SeedCard {
                card: art_c,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: opp_flash_artifact,
            });
            cards.push(SeedCard {
                card: p1_sorc_c,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: free_sorcery.clone(),
            });
            cards.push(SeedCard {
                card: p2_sorc_c,
                owner: P2,
                destination: ObjectDestination::Hand,
                program: free_sorcery.clone(),
            });
            let mut g = build_2hg_game(
                &v,
                cards,
                vec![art_c],
                vec![],
                TurnStart {
                    number: 1,
                    step: Step::BeginningCombat,
                },
            );
            let p1_sorc_id = find_card(&g, p1_sorc_c);
            assert!(
                g.advance(GameInput {
                    basis: g.basis().clone(),
                    actor: P1,
                    command: GameCommand::CastUntargeted {
                        spell: p1_sorc_id,
                        payment: None,
                    },
                })
                .is_err(),
                "Review v11 #1 ({label}): teammate P1 must NOT match opponent-only Flash permission"
            );
            // Pass Team 0 priority to Team 1 (P2).
            g = pass_one(&g);
            g = pass_one(&g);
            let p2_sorc_id = find_card(&g, p2_sorc_c);
            g.advance(GameInput {
                basis: g.basis().clone(),
                actor: P2,
                command: GameCommand::CastUntargeted {
                    spell: p2_sorc_id,
                    payment: None,
                },
            })
            .expect("Review v11 #1: opponent P2 MUST match opponent-only Flash permission");
        }

        // Review v12: `Flash { any_player: true }` controlled by P0 with `controller: You` must
        // grant Flash ONLY to P0, rejecting both teammate P1 and opponent P2.
        {
            let you_flash_filter = spellwake_engine::program::SpellFilter {
                object: spellwake_engine::program::ObjectFilter::from_clause(
                    spellwake_engine::program::ObjectClause {
                        controller: spellwake_engine::program::ControllerFilter::You,
                        ..spellwake_engine::program::ObjectClause::default()
                    },
                ),
                ..spellwake_engine::program::SpellFilter::any()
            };
            let mut you_flash_artifact =
                Program::artifact(Some(spellwake_engine::mana::ManaCost::free()), vec![]);
            you_flash_artifact.continuous = Some(Box::new(
                spellwake_engine::characteristics::StaticContinuousAbility::CastPermission {
                    id: spellwake_engine::characteristics::StaticAbilityId(1),
                    permission: spellwake_engine::characteristics::CastPermissionRule::Flash {
                        matching: you_flash_filter,
                        any_player: true,
                    },
                },
            ));
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1, P2, P3] {
                for _ in 0..3 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            let art_c = CardId(cid);
            cid += 1;
            let p0_sorc_c = CardId(cid);
            cid += 1;
            let p1_sorc_c = CardId(cid);
            cid += 1;
            let p2_sorc_c = CardId(cid);
            cards.push(SeedCard {
                card: art_c,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: you_flash_artifact,
            });
            cards.push(SeedCard {
                card: p0_sorc_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: free_sorcery.clone(),
            });
            cards.push(SeedCard {
                card: p1_sorc_c,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: free_sorcery.clone(),
            });
            cards.push(SeedCard {
                card: p2_sorc_c,
                owner: P2,
                destination: ObjectDestination::Hand,
                program: free_sorcery,
            });
            let mut g = build_2hg_game(
                &v,
                cards,
                vec![art_c],
                vec![],
                TurnStart {
                    number: 1,
                    step: Step::BeginningCombat,
                },
            );
            let p0_sorc_id = find_card(&g, p0_sorc_c);
            let p1_sorc_id = find_card(&g, p1_sorc_c);
            // P0 (rule controller) MUST get Flash.
            g.advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: p0_sorc_id,
                    payment: None,
                },
            })
            .expect("Review v12: P0 must match ControllerFilter::You Flash permission");
            // Teammate P1 must NOT get Flash.
            assert!(
                g.advance(GameInput {
                    basis: g.basis().clone(),
                    actor: P1,
                    command: GameCommand::CastUntargeted {
                        spell: p1_sorc_id,
                        payment: None,
                    },
                })
                .is_err(),
                "Review v12: teammate P1 must NOT match P0's ControllerFilter::You Flash permission"
            );
            // Pass Team 0 priority to Team 1 (P2); opponent P2 must NOT get Flash.
            g = pass_one(&g);
            g = pass_one(&g);
            let p2_sorc_id = find_card(&g, p2_sorc_c);
            assert!(
                g.advance(GameInput {
                    basis: g.basis().clone(),
                    actor: P2,
                    command: GameCommand::CastUntargeted {
                        spell: p2_sorc_id,
                        payment: None,
                    },
                })
                .is_err(),
                "Review v12: opponent P2 must NOT match P0's ControllerFilter::You Flash permission"
            );
        }
    });
}
