//! Step 2 — Engine-Side Static "Broken Wiring" & `_ =>` Exhaustiveness Regression Suite.
//!
//! Each test exercises a genuine broken-wiring or silent-drop wildcard bug uncovered during the
//! Step 2 read/write cross-reference and exhaustiveness sweep against a live `GameState`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::compile_v2_with_reason;
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    characteristics::{
        NumericExpression, NumericPair, PermanentSelector, SpellCostModifier, StaticAbilityId,
        StaticContinuousAbility, StaticDrawRule, StaticModifierRule, StaticPart, StaticParts,
    },
    checks::CheckDecision,
    combat::{AttackDeclaration, BlockDeclaration, CombatDecision, CombatRules},
    effects::{CounterKind, DecisionReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    mana::{FloatingMana, ManaCost, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{
        AffectedPlayers, BodyTarget, CardTypeMask, ColorMask, ControllerFilter, ExecutableBody,
        ExtraObjectFlags, Instruction, ObjectClause, ObjectColorFilter, ObjectFilter,
        ObjectFilterFlags, PlayerStatExpr, Program, ResolvingPlayer, SourceRelation, SpellFilter,
        StackTargetedByFilter, TargetZone, TemporaryRuleKind, TrackedPlayerStat,
        TurnEventAggregate, TurnEventMetric, TurnEventQuery, ValueExpr,
    },
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    toolbox::{
        AdjustLifeSpec, ApplyContinuousSpec, GraveyardSemantics, MutatePlayerSpec, ObjectQuery,
        PlayerMutation, PlayerSelector, PromptChoiceReply, ZoneDest, ZoneOpSpec,
    },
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
        "Bear", "Elf", "Giant", "Goblin", "Human", "Knight", "Soldier", "Wizard",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    members.sort();
    Arc::new(
        CreatureTypeVocabulary::new("static-wiring-regressions".into(), [91u8; 32], members)
            .unwrap(),
    )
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
        oracle_id: Some("00000000-0000-0000-0000-000000000091".to_string()),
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
        program_evidence: "static-wiring-regressions",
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

fn haste_bear(v: &CreatureTypeVocabulary, name: &'static str) -> Program {
    compile_spec(
        v,
        &CardSpec {
            name,
            type_line: "Creature \u{2014} Bear",
            mana_cost: Some("{1}{G}"),
            pt: Some(("2", "2")),
            oracle_text: "Haste",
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

fn wall(v: &CreatureTypeVocabulary, name: &'static str) -> Program {
    compile_spec(
        v,
        &CardSpec {
            name,
            type_line: "Creature \u{2014} Giant",
            mana_cost: Some("{2}{W}"),
            pt: Some(("1", "4")),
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

fn resolve_stack(mut game: GameState) -> GameState {
    for _ in 0..32 {
        if game.execution().window().entries().is_empty() {
            return game;
        }
        game = pass_one(&game);
    }
    panic!("stack did not empty");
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

fn destroy_target_spell(is_instant: bool, filter: ObjectFilter) -> Program {
    let body = ExecutableBody::new(
        BodyTarget::Object {
            zone: TargetZone::Battlefield,
            filter,
        },
        vec![Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
            ObjectQuery::Targets,
            ZoneDest::Graveyard {
                semantics: GraveyardSemantics::Destroy {
                    allow_regenerate: true,
                },
            },
        )))],
    );
    if is_instant {
        Program::instant(ManaCost::free(), body)
    } else {
        Program::sorcery(ManaCost::free(), body)
    }
}

fn counter_spell_with_filter(v: &CreatureTypeVocabulary, clause: ObjectClause) -> Program {
    let mut prog = compile_spec(
        v,
        &CardSpec {
            name: "Conditional Counter",
            type_line: "Instant",
            mana_cost: Some("{0}"),
            pt: None,
            oracle_text: "Counter target spell.",
        },
    );
    if let spellwake_engine::program::ProgramKind::Spell(def) = &mut prog.kind {
        *def.body.target = BodyTarget::Spell {
            filter: SpellFilter {
                object: ObjectFilter::from_clause(clause),
                ..SpellFilter::any()
            },
            include_abilities: false,
        };
    }
    prog
}

fn build_ffa_game(
    v: &Arc<CreatureTypeVocabulary>,
    seats: Vec<SeatId>,
    cards: Vec<SeedCard>,
    initial_battlefield: Vec<CardId>,
    mana: Vec<FloatingMana>,
    start: TurnStart,
    commanders: BTreeSet<CardId>,
) -> GameState {
    let names = Arc::new(NameRules::literal_names());
    let seed = GameSeed::with_uniform_life(
        seats,
        P0,
        cards,
        initial_battlefield,
        mana,
        40.into(),
        CombatRules::UnrestrictedFreeForAll,
        Arc::clone(v),
        Arc::clone(&names),
    );
    let context = GameContext::new(
        "static-wiring".into(),
        v.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "static-wiring".into(),
        "commander".into(),
        v.id(),
        names.id(),
    )
    .expect("context");
    GameState::initialize_scheduled_with_setup(
        GameId(91001u64.into()),
        context,
        seed,
        start,
        |state| {
            if !commanders.is_empty() {
                state.set_commander_format(true);
                state.designate_commanders(commanders);
            }
            Ok(())
        },
    )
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
        "static-wiring-2hg".into(),
        v.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "static-wiring-2hg".into(),
        "two_headed_giant".into(),
        v.id(),
        names.id(),
    )
    .expect("context");
    GameState::initialize_scheduled(GameId(91002u64.into()), context, seed, start)
        .expect("init 2hg")
        .into_state()
}

/// W1: `CharacteristicState.was_blocked_this_turn` was read in 3 places and cleared on cleanup,
/// but NEVER written anywhere. Verify both normal blocking AND blocker-less `BecomeBlocked`
/// record `was_blocked_this_turn` and match `ObjectFilterFlags::WAS_BLOCKED_THIS_TURN` after combat.
#[test]
fn w1_was_blocked_this_turn_recorded_on_block_and_become_blocked() {
    with_large_stack(|| {
        let v = vocab();
        let pl = plains(&v);
        let att_a_prog = haste_bear(&v, "Blocked Bear");
        let att_b_prog = haste_bear(&v, "Unblocked Bear");
        let att_c_prog = haste_bear(&v, "Curtained Bear");
        let blk_prog = wall(&v, "Blocker Wall");
        let curtain_prog = compile_spec(
            &v,
            &CardSpec {
                name: "Curtain of Light",
                type_line: "Instant",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Target unblocked attacking creature becomes blocked.",
            },
        );
        let kill_blocked_prog = destroy_target_spell(
            false,
            ObjectFilter::from_clause(ObjectClause {
                required_types: CardTypeMask::CREATURE,
                flags: ObjectFilterFlags::WAS_BLOCKED_THIS_TURN,
                ..ObjectClause::default()
            }),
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
        let att_a = CardId(cid);
        cid += 1;
        let att_b = CardId(cid);
        cid += 1;
        let att_c = CardId(cid);
        cid += 1;
        let blk = CardId(cid);
        cid += 1;
        let curtain = CardId(cid);
        cid += 1;
        let kill1 = CardId(cid);
        cid += 1;
        let kill2 = CardId(cid);

        cards.extend([
            SeedCard {
                card: att_a,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: att_a_prog,
            },
            SeedCard {
                card: att_b,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: att_b_prog,
            },
            SeedCard {
                card: att_c,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: att_c_prog,
            },
            SeedCard {
                card: blk,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: blk_prog,
            },
            SeedCard {
                card: curtain,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: curtain_prog,
            },
            SeedCard {
                card: kill1,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: kill_blocked_prog.clone(),
            },
            SeedCard {
                card: kill2,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: kill_blocked_prog,
            },
        ]);

        let mut g = build_ffa_game(
            &v,
            vec![P0, P1],
            cards,
            vec![att_a, att_b, att_c, blk],
            vec![],
            TurnStart {
                number: 1,
                step: Step::BeginningCombat,
            },
            BTreeSet::new(),
        );
        while g.pending_decision().is_none() {
            g = pass_one(&g);
        }
        let a_id = find_card(&g, att_a);
        let b_id = find_card(&g, att_b);
        let c_id = find_card(&g, att_c);
        let blk_id = find_card(&g, blk);
        let dec = g.pending_decision().expect("declare attackers");
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::Reply {
                    decision: dec.id(),
                    choice: DecisionReply::DeclareAttackers(vec![
                        AttackDeclaration {
                            attacker: a_id,
                            defender: P1,
                            defending_planeswalker: None,
                        },
                        AttackDeclaration {
                            attacker: b_id,
                            defender: P1,
                            defending_planeswalker: None,
                        },
                        AttackDeclaration {
                            attacker: c_id,
                            defender: P1,
                            defending_planeswalker: None,
                        },
                    ]),
                },
            })
            .expect("declare attackers")
            .into_state();
        while g.pending_decision().is_none() {
            g = pass_one(&g);
        }
        let dec_b = g.pending_decision().expect("declare blockers");
        // Block ONLY Creature A with 1/4 wall (so A survives combat!).
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P1,
                command: GameCommand::Reply {
                    decision: dec_b.id(),
                    choice: DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                        blocker: blk_id,
                        attacker: a_id,
                    }]),
                },
            })
            .expect("declare blocker on A")
            .into_state();
        // P0 passes priority in DeclareBlockers -> P1 casts Curtain of Light on unblocked C!
        g = pass_one(&g);
        let curtain_id = find_card(&g, curtain);
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P1,
                command: GameCommand::CastPaid {
                    spell: curtain_id,
                    target: TargetRef::Object(c_id),
                    payment: spend(&[]),
                },
            })
            .expect("P1 casts Curtain of Light on C")
            .into_state();
        g = resolve_stack(g);
        // Advance to PostcombatMain (combat is now None; only `was_blocked_this_turn` remains!).
        g = pass_to_step(g, 1, Step::PostcombatMain);
        assert!(g.execution().combat().is_none(), "must be out of combat");

        let kill1_id = find_card(&g, kill1);
        let kill2_id = find_card(&g, kill2);
        // Unblocked B must be REJECTED.
        assert!(
            g.advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: kill1_id,
                    target: TargetRef::Object(b_id),
                    payment: spend(&[]),
                },
            })
            .is_err(),
            "W1: unblocked creature B must NOT match WAS_BLOCKED_THIS_TURN"
        );
        // Blocked A must be LEGAL.
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: kill1_id,
                    target: TargetRef::Object(a_id),
                    payment: spend(&[]),
                },
            })
            .expect("W1: blocked creature A must match WAS_BLOCKED_THIS_TURN after combat")
            .into_state();
        g = resolve_stack(g);
        // Blocker-less `BecomeBlocked` C must ALSO be LEGAL!
        g.advance(GameInput {
            basis: g.basis().clone(),
            actor: P0,
            command: GameCommand::CastPaid {
                spell: kill2_id,
                target: TargetRef::Object(c_id),
                payment: spend(&[]),
            },
        })
        .expect("W1: BecomeBlocked creature C must match WAS_BLOCKED_THIS_TURN after combat");
    });
}

/// W2: `CharacteristicState.energy_paid_or_lost_this_turn` was read by
/// `TrackedPlayerStat::EnergyPaidOrLostThisTurn` and cleared on cleanup, but NEVER incremented
/// when `RulesOccurrence::PlayerCounterChanged` decreased energy.
#[test]
fn w2_energy_paid_or_lost_this_turn_tracks_energy_payments() {
    with_large_stack(|| {
        let v = vocab();
        let pl = plains(&v);
        let gain_energy = compile_spec(
            &v,
            &CardSpec {
                name: "Energy Surge",
                type_line: "Sorcery",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "You get {E}{E}{E}.",
            },
        );
        let pay_energy_artifact = compile_spec(
            &v,
            &CardSpec {
                name: "Energy Conduit",
                type_line: "Artifact",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Pay {E}{E}: You gain 1 life.",
            },
        );
        let energy_check_spell = Program::sorcery(
            ManaCost::free(),
            ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                    PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    ValueExpr::PlayerStat(PlayerStatExpr::TrackedStat(
                        ResolvingPlayer::Controller,
                        TrackedPlayerStat::EnergyPaidOrLostThisTurn,
                    )),
                )))],
            ),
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
        let surge_c = CardId(cid);
        cid += 1;
        let conduit_c = CardId(cid);
        cid += 1;
        let check1_c = CardId(cid);
        cid += 1;
        let check2_c = CardId(cid);

        cards.extend([
            SeedCard {
                card: surge_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: gain_energy,
            },
            SeedCard {
                card: conduit_c,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: pay_energy_artifact.clone(),
            },
            SeedCard {
                card: check1_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: energy_check_spell.clone(),
            },
            SeedCard {
                card: check2_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: energy_check_spell,
            },
        ]);

        let mut g = build_ffa_game(
            &v,
            vec![P0, P1],
            cards,
            vec![conduit_c],
            vec![],
            TurnStart {
                number: 1,
                step: Step::PrecombatMain,
            },
            BTreeSet::new(),
        );
        let surge_id = find_card(&g, surge_c);
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: surge_id,
                    payment: None,
                },
            })
            .expect("cast Energy Surge")
            .into_state();
        g = resolve_stack(g);

        let conduit_id = find_card(&g, conduit_c);
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::ActivateUntargetedAbility {
                    source: conduit_id,
                    ability: pay_energy_artifact.activated[0].id,
                    payment: None,
                },
            })
            .expect("activate Energy Conduit paying 2 energy")
            .into_state();
        g = resolve_stack(g);
        assert_eq!(g.execution().life_total(P0).cloned(), Some(41.into()));

        let check1_id = find_card(&g, check1_c);
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: check1_id,
                    payment: None,
                },
            })
            .expect("cast EnergyPaidOrLostThisTurn check")
            .into_state();
        g = resolve_stack(g);
        assert_eq!(
            g.execution().life_total(P0).cloned(),
            Some(43.into()),
            "W2: EnergyPaidOrLostThisTurn must equal 2 after paying 2 energy"
        );

        g = pass_to_step(g, 3, Step::PrecombatMain);
        let check2_id = find_card(&g, check2_c);
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: check2_id,
                    payment: None,
                },
            })
            .expect("cast Turn 3 EnergyPaidOrLostThisTurn check")
            .into_state();
        g = resolve_stack(g);
        assert_eq!(
            g.execution().life_total(P0).cloned(),
            Some(43.into()),
            "W2: EnergyPaidOrLostThisTurn must reset to 0 on the next turn"
        );
    });
}

/// W3 & W4: `ObjectFilterFlags::TARGETS_COMMANDER`, `ExtraObjectFlags::TARGETS_SINGLE_PLAYER`,
/// and `ObjectFilterFlags::HAS_AT_LEAST_ONE_TARGET` must be enforced on spells and stack entries.
#[test]
fn w3_w4_targets_commander_single_player_and_targeted_flags_enforced() {
    with_large_stack(|| {
        let v = vocab();
        let pl = plains(&v);
        let cmdr_prog = compile_spec(
            &v,
            &CardSpec {
                name: "Heroic Bear",
                type_line: "Legendary Creature \u{2014} Bear",
                mana_cost: Some("{1}{G}"),
                pt: Some(("3", "3")),
                oracle_text: "",
            },
        );
        let bear_prog = bear(&v, "Ordinary Bear");
        let bolt_prog = compile_spec(
            &v,
            &CardSpec {
                name: "Free Bolt",
                type_line: "Instant",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Free Bolt deals 1 damage to any target.",
            },
        );
        let untargeted_prog = compile_spec(
            &v,
            &CardSpec {
                name: "Free Gain",
                type_line: "Instant",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "You gain 1 life.",
            },
        );
        let counter_cmdr = counter_spell_with_filter(
            &v,
            ObjectClause {
                flags: ObjectFilterFlags::TARGETS_COMMANDER,
                ..ObjectClause::default()
            },
        );
        let counter_single_player = counter_spell_with_filter(
            &v,
            ObjectClause {
                extra_flags: ExtraObjectFlags::TARGETS_SINGLE_PLAYER,
                ..ObjectClause::default()
            },
        );
        let counter_targeted = counter_spell_with_filter(
            &v,
            ObjectClause {
                flags: ObjectFilterFlags::HAS_AT_LEAST_ONE_TARGET,
                ..ObjectClause::default()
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
        let cmdr_c = CardId(cid);
        cid += 1;
        let bear_c = CardId(cid);
        cid += 1;
        let bolt1_c = CardId(cid);
        cid += 1;
        let bolt2_c = CardId(cid);
        cid += 1;
        let bolt3_c = CardId(cid);
        cid += 1;
        let untarg_c = CardId(cid);
        cid += 1;
        let ctr_cmdr_c = CardId(cid);
        cid += 1;
        let ctr_sp_c = CardId(cid);
        cid += 1;
        let ctr_targ_c = CardId(cid);

        cards.extend([
            SeedCard {
                card: cmdr_c,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: cmdr_prog,
            },
            SeedCard {
                card: bear_c,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: bear_prog,
            },
            SeedCard {
                card: bolt1_c,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: bolt_prog.clone(),
            },
            SeedCard {
                card: bolt2_c,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: bolt_prog.clone(),
            },
            SeedCard {
                card: bolt3_c,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: bolt_prog,
            },
            SeedCard {
                card: untarg_c,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: untargeted_prog,
            },
            SeedCard {
                card: ctr_cmdr_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: counter_cmdr,
            },
            SeedCard {
                card: ctr_sp_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: counter_single_player,
            },
            SeedCard {
                card: ctr_targ_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: counter_targeted,
            },
        ]);

        let mut g = build_ffa_game(
            &v,
            vec![P0, P1],
            cards,
            vec![cmdr_c, bear_c],
            vec![],
            TurnStart {
                number: 1,
                step: Step::PrecombatMain,
            },
            BTreeSet::from([cmdr_c]),
        );
        let cmdr_id = find_card(&g, cmdr_c);
        let bear_id = find_card(&g, bear_c);
        let bolt1_id = find_card(&g, bolt1_c);
        let bolt2_id = find_card(&g, bolt2_c);
        let bolt3_id = find_card(&g, bolt3_c);
        let untarg_id = find_card(&g, untarg_c);
        let ctr_cmdr_id = find_card(&g, ctr_cmdr_c);
        let ctr_sp_id = find_card(&g, ctr_sp_c);
        let ctr_targ_id = find_card(&g, ctr_targ_c);

        g = pass_one(&g);
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P1,
                command: GameCommand::CastPaid {
                    spell: bolt1_id,
                    target: TargetRef::Object(cmdr_id),
                    payment: spend(&[]),
                },
            })
            .expect("bolt1 targets commander")
            .into_state();
        let entry_cmdr = g.execution().window().entries().last().unwrap().id();
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P1,
                command: GameCommand::CastPaid {
                    spell: bolt2_id,
                    target: TargetRef::Object(bear_id),
                    payment: spend(&[]),
                },
            })
            .expect("bolt2 targets ordinary bear")
            .into_state();
        let entry_bear = g.execution().window().entries().last().unwrap().id();
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P1,
                command: GameCommand::CastPaid {
                    spell: bolt3_id,
                    target: TargetRef::Player(P0),
                    payment: spend(&[]),
                },
            })
            .expect("bolt3 targets player P0")
            .into_state();
        let entry_player = g.execution().window().entries().last().unwrap().id();
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P1,
                command: GameCommand::CastUntargeted {
                    spell: untarg_id,
                    payment: None,
                },
            })
            .expect("untarg has no target")
            .into_state();
        let entry_untarg = g.execution().window().entries().last().unwrap().id();
        g = pass_one(&g);

        assert!(
            g.advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: ctr_cmdr_id,
                    target: TargetRef::Stack(entry_bear),
                    payment: spend(&[]),
                },
            })
            .is_err(),
            "W3: TARGETS_COMMANDER must reject spell targeting non-commander"
        );
        assert!(
            g.advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: ctr_cmdr_id,
                    target: TargetRef::Stack(entry_player),
                    payment: spend(&[]),
                },
            })
            .is_err(),
            "W3: TARGETS_COMMANDER must reject spell targeting player"
        );
        g.advance(GameInput {
            basis: g.basis().clone(),
            actor: P0,
            command: GameCommand::CastPaid {
                spell: ctr_cmdr_id,
                target: TargetRef::Stack(entry_cmdr),
                payment: spend(&[]),
            },
        })
        .expect("W3: TARGETS_COMMANDER must accept spell targeting commander");

        assert!(
            g.advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: ctr_sp_id,
                    target: TargetRef::Stack(entry_bear),
                    payment: spend(&[]),
                },
            })
            .is_err(),
            "W4: TARGETS_SINGLE_PLAYER must reject spell targeting creature"
        );
        assert!(
            g.advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: ctr_sp_id,
                    target: TargetRef::Stack(entry_untarg),
                    payment: spend(&[]),
                },
            })
            .is_err(),
            "W4: TARGETS_SINGLE_PLAYER must reject untargeted spell"
        );
        g.advance(GameInput {
            basis: g.basis().clone(),
            actor: P0,
            command: GameCommand::CastPaid {
                spell: ctr_sp_id,
                target: TargetRef::Stack(entry_player),
                payment: spend(&[]),
            },
        })
        .expect("W4: TARGETS_SINGLE_PLAYER must accept spell targeting single player");

        assert!(
            g.advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: ctr_targ_id,
                    target: TargetRef::Stack(entry_untarg),
                    payment: spend(&[]),
                },
            })
            .is_err(),
            "W4: HAS_AT_LEAST_ONE_TARGET must reject untargeted spell"
        );
        g.advance(GameInput {
            basis: g.basis().clone(),
            actor: P0,
            command: GameCommand::CastPaid {
                spell: ctr_targ_id,
                target: TargetRef::Stack(entry_bear),
                payment: spend(&[]),
            },
        })
        .expect("W4: HAS_AT_LEAST_ONE_TARGET must accept targeted spell");
    });
}

/// W5: `DEALT_COMBAT_DAMAGE_TO_CONTROLLER_THIS_TURN` must check exact per-(creature, player)
/// combat damage rather than intersecting two global sets.
#[test]
fn w5_dealt_combat_damage_to_controller_is_exact_per_player() {
    with_large_stack(|| {
        let v = vocab();
        let pl = plains(&v);
        let bear_a = haste_bear(&v, "P1 Hitter");
        let bear_b = haste_bear(&v, "P2 Hitter");
        let avenge_prog = destroy_target_spell(
            true,
            ObjectFilter::from_clause(ObjectClause {
                required_types: CardTypeMask::CREATURE,
                flags: ObjectFilterFlags::DEALT_COMBAT_DAMAGE_TO_CONTROLLER_THIS_TURN,
                ..ObjectClause::default()
            }),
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
        let a_c = CardId(cid);
        cid += 1;
        let b_c = CardId(cid);
        cid += 1;
        let av_c = CardId(cid);
        cards.extend([
            SeedCard {
                card: a_c,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: bear_a,
            },
            SeedCard {
                card: b_c,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: bear_b,
            },
            SeedCard {
                card: av_c,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: avenge_prog,
            },
        ]);

        let mut g = build_ffa_game(
            &v,
            vec![P0, P1, P2],
            cards,
            vec![a_c, b_c],
            vec![],
            TurnStart {
                number: 1,
                step: Step::BeginningCombat,
            },
            BTreeSet::new(),
        );
        while g.pending_decision().is_none() {
            g = pass_one(&g);
        }
        let a_id = find_card(&g, a_c);
        let b_id = find_card(&g, b_c);
        let dec = g.pending_decision().expect("declare attackers");
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::Reply {
                    decision: dec.id(),
                    choice: DecisionReply::DeclareAttackers(vec![
                        AttackDeclaration {
                            attacker: a_id,
                            defender: P1,
                            defending_planeswalker: None,
                        },
                        AttackDeclaration {
                            attacker: b_id,
                            defender: P2,
                            defending_planeswalker: None,
                        },
                    ]),
                },
            })
            .expect("P0 attacks P1 with A and P2 with B")
            .into_state();
        g = pass_to_step(g, 1, Step::PostcombatMain);
        assert_eq!(g.execution().life_total(P1).cloned(), Some(38.into()));
        assert_eq!(g.execution().life_total(P2).cloned(), Some(38.into()));
        g = pass_one(&g);
        let av_id = find_card(&g, av_c);
        assert!(
            g.advance(GameInput {
                basis: g.basis().clone(),
                actor: P1,
                command: GameCommand::CastPaid {
                    spell: av_id,
                    target: TargetRef::Object(b_id),
                    payment: spend(&[]),
                },
            })
            .is_err(),
            "W5: creature B dealt combat damage to P2, NOT P1 — must not match DEALT_COMBAT_DAMAGE_TO_CONTROLLER_THIS_TURN"
        );
        g.advance(GameInput {
            basis: g.basis().clone(),
            actor: P1,
            command: GameCommand::CastPaid {
                spell: av_id,
                target: TargetRef::Object(a_id),
                payment: spend(&[]),
            },
        })
        .expect("W5: creature A dealt combat damage to P1 — must match");
    });
}

/// W6: *Promise of Loyalty* (`try_fuse_choose_counter_and_sacrifice_rest`) previously overwrote
/// `keep_slot` inside `ForEachPlayerQuery`, so only the LAST player's kept creature received the
/// `CannotAttackPlayer` restriction. Verify ALL opponents' kept creatures cannot attack the caster.
#[test]
fn w6_promise_of_loyalty_protects_caster_from_all_opponents_kept_creatures() {
    with_large_stack(|| {
        let v = vocab();
        let pl = plains(&v);
        let promise = compile_spec(
            &v,
            &CardSpec {
                name: "Promise of Loyalty",
                type_line: "Sorcery",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Each player puts a vow counter on a creature they control and sacrifices the rest. Each of those creatures can't attack you or planeswalkers you control for as long as it has a vow counter on it.",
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
        let p0_bear = CardId(cid);
        cid += 1;
        let p1_bear_a = CardId(cid);
        cid += 1;
        let p1_bear_b = CardId(cid);
        cid += 1;
        let p2_bear_a = CardId(cid);
        cid += 1;
        let p2_bear_b = CardId(cid);
        cid += 1;
        let promise_c = CardId(cid);

        cards.extend([
            SeedCard {
                card: p0_bear,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: bear(&v, "P0 Bear"),
            },
            SeedCard {
                card: p1_bear_a,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: bear(&v, "P1 Bear A"),
            },
            SeedCard {
                card: p1_bear_b,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: bear(&v, "P1 Bear B"),
            },
            SeedCard {
                card: p2_bear_a,
                owner: P2,
                destination: ObjectDestination::Battlefield { controller: P2 },
                program: bear(&v, "P2 Bear A"),
            },
            SeedCard {
                card: p2_bear_b,
                owner: P2,
                destination: ObjectDestination::Battlefield { controller: P2 },
                program: bear(&v, "P2 Bear B"),
            },
            SeedCard {
                card: promise_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: promise,
            },
        ]);

        let mut g = build_ffa_game(
            &v,
            vec![P0, P1, P2],
            cards,
            vec![p0_bear, p1_bear_a, p1_bear_b, p2_bear_a, p2_bear_b],
            vec![],
            TurnStart {
                number: 1,
                step: Step::PrecombatMain,
            },
            BTreeSet::new(),
        );
        let p1_keep_id = find_card(&g, p1_bear_a);
        let p2_keep_id = find_card(&g, p2_bear_a);
        let promise_id = find_card(&g, promise_c);

        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: promise_id,
                    payment: None,
                },
            })
            .expect("P0 casts Promise of Loyalty")
            .into_state();

        for _ in 0..24 {
            if let Some(dec) = g.pending_decision() {
                let actor = dec.chooser();
                let id = dec.id();
                let keep = if actor == P1 {
                    p1_keep_id
                } else if actor == P2 {
                    p2_keep_id
                } else {
                    find_card(&g, p0_bear)
                };
                g = g
                    .advance(GameInput {
                        basis: g.basis().clone(),
                        actor,
                        command: GameCommand::Reply {
                            decision: id,
                            choice: DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![
                                keep,
                            ])),
                        },
                    })
                    .expect("choose creature for vow counter")
                    .into_state();
                continue;
            }
            if g.execution().window().entries().is_empty() {
                break;
            }
            g = pass_one(&g);
        }

        // Turn 2 (P1's turn): P1 was NOT the last player in the loop (P2 was).
        // P1's kept bear MUST still be prevented from attacking P0!
        g = pass_to_step(g, 2, Step::BeginningCombat);
        while g.pending_decision().is_none() {
            g = pass_one(&g);
        }
        let dec_p1 = g.pending_decision().expect("P1 declare attackers");
        assert_eq!(dec_p1.chooser(), P1);
        assert!(
            g.advance(GameInput {
                basis: g.basis().clone(),
                actor: P1,
                command: GameCommand::Reply {
                    decision: dec_p1.id(),
                    choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                        attacker: p1_keep_id,
                        defender: P0,
                        defending_planeswalker: None,
                    }]),
                },
            })
            .is_err(),
            "W6: P1's kept creature with a vow counter from P0's Promise of Loyalty MUST NOT attack P0"
        );
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P1,
                command: GameCommand::Reply {
                    decision: dec_p1.id(),
                    choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                        attacker: p1_keep_id,
                        defender: P2,
                        defending_planeswalker: None,
                    }]),
                },
            })
            .expect("W6: P1's kept creature CAN attack P2")
            .into_state();

        // Turn 3 (P2's turn): P2's kept bear also cannot attack P0.
        g = pass_to_step(g, 3, Step::BeginningCombat);
        while g.pending_decision().is_none() {
            g = pass_one(&g);
        }
        let dec_p2 = g.pending_decision().expect("P2 declare attackers");
        assert_eq!(dec_p2.chooser(), P2);
        assert!(
            g.advance(GameInput {
                basis: g.basis().clone(),
                actor: P2,
                command: GameCommand::Reply {
                    decision: dec_p2.id(),
                    choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                        attacker: p2_keep_id,
                        defender: P0,
                        defending_planeswalker: None,
                    }]),
                },
            })
            .is_err(),
            "W6: P2's kept creature with a vow counter from P0's Promise of Loyalty MUST NOT attack P0"
        );
    });
}

/// E1 & E2: Exhaustive team-aware `affected_players_matches` (`MaxHandSizeExpr { EachOpponent }`)
/// and `matches_zone_move_record` (`owner: Opponent` vs `owner: NotYou`) in 2HG.
#[test]
fn e1_e2_affected_players_and_zone_move_record_team_aware_and_exhaustive() {
    with_large_stack(|| {
        let v = vocab();
        let pl = plains(&v);

        let mut hand_cap_artifact = Program::artifact(Some(ManaCost::free()), vec![]);
        hand_cap_artifact.continuous = Some(Box::new(StaticContinuousAbility::DrawRule {
            id: StaticAbilityId(1),
            rule: StaticDrawRule::MaxHandSizeExpr {
                player: AffectedPlayers::EachOpponent,
                value: Box::new(ValueExpr::Literal(2.into())),
            },
        }));

        let die_count_spell = |owner_filter: ControllerFilter| {
            Program::sorcery(
                ManaCost::free(),
                ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                        PlayerSelector::Resolving(ResolvingPlayer::Controller),
                        ValueExpr::PlayerStat(PlayerStatExpr::GraveyardArrivalsMatchingThisTurn {
                            filter: Box::new(ObjectFilter::from_clause(ObjectClause {
                                required_types: CardTypeMask::CREATURE,
                                owner: owner_filter,
                                ..ObjectClause::default()
                            })),
                            from_battlefield_only: true,
                            controller: None,
                        }),
                    )))],
                ),
            )
        };
        let kill_spell = compile_spec(
            &v,
            &CardSpec {
                name: "Free Murder",
                type_line: "Instant",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Destroy target creature.",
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
                    program: pl.clone(),
                });
                cid += 1;
            }
        }
        for seat in [P1, P2] {
            for _ in 0..4 {
                cards.push(SeedCard {
                    card: CardId(cid),
                    owner: seat,
                    destination: ObjectDestination::Hand,
                    program: pl.clone(),
                });
                cid += 1;
            }
        }
        let art_c = CardId(cid);
        cid += 1;
        let p1_bear_c = CardId(cid);
        cid += 1;
        let murder_c = CardId(cid);
        cid += 1;
        let opp_chk_c = CardId(cid);
        cid += 1;
        let notyou_chk_c = CardId(cid);
        cards.extend([
            SeedCard {
                card: art_c,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: hand_cap_artifact,
            },
            SeedCard {
                card: p1_bear_c,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: bear(&v, "Teammate Bear"),
            },
            SeedCard {
                card: murder_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: kill_spell,
            },
            SeedCard {
                card: opp_chk_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: die_count_spell(ControllerFilter::Opponent),
            },
            SeedCard {
                card: notyou_chk_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: die_count_spell(ControllerFilter::NotYou),
            },
        ]);

        let mut g = build_2hg_game(
            &v,
            cards,
            vec![art_c, p1_bear_c],
            vec![],
            TurnStart {
                number: 1,
                step: Step::PrecombatMain,
            },
        );
        let murder_id = find_card(&g, murder_c);
        let p1_bear_id = find_card(&g, p1_bear_c);
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: murder_id,
                    target: TargetRef::Object(p1_bear_id),
                    payment: spend(&[]),
                },
            })
            .expect("P0 destroys P1's bear")
            .into_state();
        g = resolve_stack(g);

        let opp_chk_id = find_card(&g, opp_chk_c);
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: opp_chk_id,
                    payment: None,
                },
            })
            .expect("cast Opponent death check")
            .into_state();
        g = resolve_stack(g);
        assert_eq!(
            g.execution().life_total(P0).cloned(),
            Some(30.into()),
            "E2: GraveyardArrivalsMatchingThisTurn owner:Opponent must exclude teammate P1's creature"
        );

        let notyou_chk_id = find_card(&g, notyou_chk_c);
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: notyou_chk_id,
                    payment: None,
                },
            })
            .expect("cast NotYou death check")
            .into_state();
        g = resolve_stack(g);
        assert_eq!(
            g.execution().life_total(P0).cloned(),
            Some(31.into()),
            "E2: GraveyardArrivalsMatchingThisTurn owner:NotYou must include teammate P1's creature"
        );

        g = pass_to_step(g, 2, Step::PrecombatMain);
        assert_eq!(
            hand_count(&g, P1),
            4,
            "E1: MaxHandSizeExpr(EachOpponent = 2) must NOT apply to teammate P1"
        );

        let mut p2_discard_prompted = false;
        for _ in 0..120 {
            if let Some(dec) = g.pending_decision() {
                if dec.chooser() == P2
                    && matches!(
                        dec.frame(),
                        RuleFrame::Checks(
                            CheckDecision::CleanupDiscard(_) | CheckDecision::CleanupSelect(_)
                        )
                    )
                {
                    p2_discard_prompted = true;
                    break;
                }
                let actor = dec.chooser();
                let id = dec.id();
                if matches!(dec.frame(), RuleFrame::Combat(CombatDecision::Attackers(_))) {
                    g = g
                        .advance(GameInput {
                            basis: g.basis().clone(),
                            actor,
                            command: GameCommand::Reply {
                                decision: id,
                                choice: DecisionReply::DeclareAttackers(vec![]),
                            },
                        })
                        .unwrap()
                        .into_state();
                    continue;
                }
                panic!("unexpected decision: {:?}", dec.frame());
            }
            if g.turn().is_some_and(|t| t.position().number >= 3) {
                break;
            }
            g = pass_one(&g);
        }
        assert!(
            p2_discard_prompted,
            "E1: MaxHandSizeExpr(EachOpponent = 2) MUST prompt opponent P2 to discard at Turn 2 Cleanup"
        );
    });
}

/// Review v1 #1 (W3/W4/E2): Multi-clause `ObjectFilter::Either(A, B)` on `BodyTarget::Spell`
/// must evaluate controller, flags, and static characteristics against the SAME clause — never
/// mixing clause A's controller with clause B's type or targeting flags.
#[test]
fn review_v1_finding1_spell_target_either_disjunction_no_cross_clause_mixing() {
    with_large_stack(|| {
        let v = vocab();
        let pl = plains(&v);

        let clause_opp_sorcery = ObjectClause {
            controller: ControllerFilter::Opponent,
            required_types: CardTypeMask::SORCERY,
            ..ObjectClause::default()
        };
        let clause_own_instant = ObjectClause {
            controller: ControllerFilter::You,
            required_types: CardTypeMask::INSTANT,
            ..ObjectClause::default()
        };
        let mut mixed_counter = compile_spec(
            &v,
            &CardSpec {
                name: "Either Counter",
                type_line: "Instant",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Counter target spell.",
            },
        );
        if let spellwake_engine::program::ProgramKind::Spell(def) = &mut mixed_counter.kind {
            *def.body.target = BodyTarget::Spell {
                filter: SpellFilter {
                    object: ObjectFilter::Either(clause_opp_sorcery, clause_own_instant),
                    ..SpellFilter::any()
                },
                include_abilities: false,
            };
        }

        let p1_instant = compile_spec(
            &v,
            &CardSpec {
                name: "Opponent Instant",
                type_line: "Instant",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "You gain 1 life.",
            },
        );
        let p1_sorcery = compile_spec(
            &v,
            &CardSpec {
                name: "Opponent Sorcery",
                type_line: "Sorcery",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "You gain 1 life.",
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
        let counter_c = CardId(cid);
        cid += 1;
        let opp_inst_c = CardId(cid);
        cid += 1;
        let opp_sorc_c = CardId(cid);
        cards.extend([
            SeedCard {
                card: counter_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: mixed_counter,
            },
            SeedCard {
                card: opp_inst_c,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: p1_instant,
            },
            SeedCard {
                card: opp_sorc_c,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: p1_sorcery,
            },
        ]);

        // Start on Turn 2 (P1's PrecombatMain) so P1 can cast both an instant and a sorcery.
        let mut g = build_ffa_game(
            &v,
            vec![P0, P1],
            cards,
            vec![],
            vec![],
            TurnStart {
                number: 1,
                step: Step::PrecombatMain,
            },
            BTreeSet::new(),
        );
        g = pass_to_step(g, 2, Step::PrecombatMain);

        // 1) P1 casts an Instant: matches clause A's controller (Opponent) AND clause B's type
        // (Instant), but satisfies NEITHER complete clause -> MUST be rejected!
        let opp_inst_id = find_card(&g, opp_inst_c);
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P1,
                command: GameCommand::CastUntargeted {
                    spell: opp_inst_id,
                    payment: None,
                },
            })
            .expect("P1 casts instant")
            .into_state();
        g = pass_one(&g); // P1 passes priority to P0
        let inst_entry = g.execution().window().entries().last().unwrap().id();
        let counter_id = find_card(&g, counter_c);
        assert!(
            g.advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: counter_id,
                    target: TargetRef::Stack(inst_entry),
                    payment: spend(&[]),
                },
            })
            .is_err(),
            "Review v1 #1: Either(Opponent+Sorcery, You+Instant) MUST reject Opponent+Instant"
        );
        g = resolve_stack(g);

        // 2) P1 casts a Sorcery: satisfies full clause A (Opponent + Sorcery) -> MUST be accepted!
        let opp_sorc_id = find_card(&g, opp_sorc_c);
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P1,
                command: GameCommand::CastUntargeted {
                    spell: opp_sorc_id,
                    payment: None,
                },
            })
            .expect("P1 casts sorcery")
            .into_state();
        g = pass_one(&g); // P1 passes priority to P0
        let sorc_entry = g.execution().window().entries().last().unwrap().id();
        let counter_id = find_card(&g, counter_c);
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: counter_id,
                    target: TargetRef::Stack(sorc_entry),
                    payment: spend(&[]),
                },
            })
            .expect(
                "Review v1 #1: Either(Opponent+Sorcery, You+Instant) MUST accept Opponent+Sorcery",
            )
            .into_state();
        g = resolve_stack(g);
        assert_eq!(
            g.execution().life_total(P1).cloned(),
            Some(41.into()),
            "P1's instant resolved (+1), sorcery was countered (+0)"
        );
    });
}

/// Review v1 #2 (E1): `affected_players_matches` must enforce CR 801.10-801.11 source-controller
/// range of influence across all `AffectedPlayers` variants (including `EachPlayer`).
#[test]
fn review_v1_finding2_affected_players_respects_range_of_influence() {
    with_large_stack(|| {
        let v = vocab();
        let pl = plains(&v);

        let mut hand_cap = Program::artifact(Some(ManaCost::free()), vec![]);
        hand_cap.continuous = Some(Box::new(StaticContinuousAbility::DrawRule {
            id: StaticAbilityId(1),
            rule: StaticDrawRule::MaxHandSizeExpr {
                player: AffectedPlayers::EachPlayer,
                value: Box::new(ValueExpr::Literal(2.into())),
            },
        }));

        let mut cards = Vec::new();
        let mut cid = 1u64;
        for seat in [P0, P1, P2, P3] {
            for _ in 0..6 {
                cards.push(SeedCard {
                    card: CardId(cid),
                    owner: seat,
                    destination: ObjectDestination::LibraryTop,
                    program: pl.clone(),
                });
                cid += 1;
            }
        }
        for seat in [P1, P2, P3] {
            for _ in 0..4 {
                cards.push(SeedCard {
                    card: CardId(cid),
                    owner: seat,
                    destination: ObjectDestination::Hand,
                    program: pl.clone(),
                });
                cid += 1;
            }
        }
        let cap_c = CardId(cid);
        cards.push(SeedCard {
            card: cap_c,
            owner: P0,
            destination: ObjectDestination::Battlefield { controller: P0 },
            program: hand_cap,
        });

        let names = Arc::new(NameRules::literal_names());
        let mut seed = GameSeed::with_uniform_life(
            vec![P0, P1, P2, P3],
            P0,
            cards,
            vec![cap_c],
            vec![],
            40.into(),
            CombatRules::UnrestrictedFreeForAll,
            Arc::clone(&v),
            Arc::clone(&names),
        );
        seed.range_of_influence = Some(1);
        let context = GameContext::new(
            "static-wiring-roi".into(),
            v.rules_revision().into(),
            "0000000000000000000000000000000000000000000000000000000000000000".into(),
            "static-wiring".into(),
            "commander".into(),
            v.id(),
            names.id(),
        )
        .expect("context");
        let mut g = GameState::initialize_scheduled(
            GameId(91009u64.into()),
            context,
            seed,
            TurnStart {
                number: 1,
                step: Step::PrecombatMain,
            },
        )
        .expect("init roi game")
        .into_state();

        // Turn 2 is P1 (distance 1 from P0 -> IN RoI): after Turn 2 cleanup, P1 discards to 2.
        g = pass_to_step(g, 3, Step::PrecombatMain);
        assert_eq!(
            hand_count(&g, P1),
            2,
            "Review v1 #2: P1 (distance 1) is within P0's RoI=1 and must discard down to 2"
        );
        // Turn 3 is P2 (distance 2 from P0 -> OUT of P0's RoI=1!): P2 drew 1 (5 cards in hand)
        // and must NOT be capped to 2 at Turn 3 Cleanup!
        g = pass_to_step(g, 4, Step::PrecombatMain);
        assert_eq!(
            hand_count(&g, P2),
            5,
            "Review v1 #2: P2 (distance 2) is OUTSIDE P0's RoI=1 and must NOT be capped by P0's MaxHandSizeExpr(EachPlayer=2)"
        );
        // Turn 4 is P3 (distance 1 from P0 -> IN RoI): after Turn 4 cleanup, P3 discards to 2.
        g = pass_to_step(g, 5, Step::PrecombatMain);
        assert_eq!(
            hand_count(&g, P3),
            2,
            "Review v1 #2: P3 (distance 1) is within P0's RoI=1 and must discard down to 2"
        );
    });
}

/// Review v1 #3 (W6): *Promise of Loyalty* must collect every player's choice in APNAP order
/// before placing counters and sacrificing all unchosen creatures simultaneously (CR 101.4 +
/// CR 603.10a), so a death-trigger creature sacrificed by P0 observes P1's and P2's simultaneous
/// sacrifices too.
#[test]
fn review_v1_finding3_promise_of_loyalty_simultaneous_sacrifice_triggers() {
    with_large_stack(|| {
        let v = vocab();
        let pl = plains(&v);
        let promise = compile_spec(
            &v,
            &CardSpec {
                name: "Promise of Loyalty",
                type_line: "Sorcery",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Each player puts a vow counter on a creature they control and sacrifices the rest. Each of those creatures can't attack you or planeswalkers you control for as long as it has a vow counter on it.",
            },
        );
        let death_watcher = compile_spec(
            &v,
            &CardSpec {
                name: "Death Watcher",
                type_line: "Creature \u{2014} Human",
                mana_cost: Some("{1}{B}"),
                pt: Some(("1", "1")),
                oracle_text: "Whenever a creature dies, you gain 1 life.",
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
        let promise_c = CardId(cid);
        cid += 1;
        let p0_keep_c = CardId(cid);
        cid += 1;
        let p0_watcher_c = CardId(cid);
        cid += 1;
        let p1_keep_c = CardId(cid);
        cid += 1;
        let p1_sac_c = CardId(cid);
        cid += 1;
        let p2_keep_c = CardId(cid);
        cid += 1;
        let p2_sac_c = CardId(cid);

        cards.extend([
            SeedCard {
                card: promise_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: promise,
            },
            SeedCard {
                card: p0_keep_c,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: bear(&v, "P0 Keep"),
            },
            SeedCard {
                card: p0_watcher_c,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: death_watcher,
            },
            SeedCard {
                card: p1_keep_c,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: bear(&v, "P1 Keep"),
            },
            SeedCard {
                card: p1_sac_c,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: bear(&v, "P1 Sac"),
            },
            SeedCard {
                card: p2_keep_c,
                owner: P2,
                destination: ObjectDestination::Battlefield { controller: P2 },
                program: bear(&v, "P2 Keep"),
            },
            SeedCard {
                card: p2_sac_c,
                owner: P2,
                destination: ObjectDestination::Battlefield { controller: P2 },
                program: bear(&v, "P2 Sac"),
            },
        ]);

        let mut g = build_ffa_game(
            &v,
            vec![P0, P1, P2],
            cards,
            vec![
                p0_keep_c,
                p0_watcher_c,
                p1_keep_c,
                p1_sac_c,
                p2_keep_c,
                p2_sac_c,
            ],
            vec![],
            TurnStart {
                number: 1,
                step: Step::PrecombatMain,
            },
            BTreeSet::new(),
        );

        let promise_id = find_card(&g, promise_c);
        let p0_keep_id = find_card(&g, p0_keep_c);
        let p1_keep_id = find_card(&g, p1_keep_c);
        let p2_keep_id = find_card(&g, p2_keep_c);
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: promise_id,
                    payment: None,
                },
            })
            .expect("cast Promise of Loyalty")
            .into_state();

        // Advance until P0's choice prompt.
        while g.pending_decision().is_none() {
            g = pass_one(&g);
        }
        // P0 chooses P0 Keep (leaving Death Watcher unchosen).
        let dec0 = g.pending_decision().expect("P0 prompt");
        assert_eq!(dec0.chooser(), P0);
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::Reply {
                    decision: dec0.id(),
                    choice: DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![
                        p0_keep_id,
                    ])),
                },
            })
            .expect("P0 replies")
            .into_state();
        // While P1 is choosing, P0's Death Watcher MUST still be on the battlefield (CR 101.4)!
        assert_eq!(
            g.execution()
                .window()
                .cards()
                .get(find_card(&g, p0_watcher_c))
                .map(|o| o.zone()),
            Some(ObjectZone::Battlefield),
            "Review v1 #3: P0's unchosen Death Watcher must NOT be sacrificed before P1 and P2 choose"
        );
        let dec1 = g.pending_decision().expect("P1 prompt");
        assert_eq!(dec1.chooser(), P1);
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P1,
                command: GameCommand::Reply {
                    decision: dec1.id(),
                    choice: DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![
                        p1_keep_id,
                    ])),
                },
            })
            .expect("P1 replies")
            .into_state();
        let dec2 = g.pending_decision().expect("P2 prompt");
        assert_eq!(dec2.chooser(), P2);
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P2,
                command: GameCommand::Reply {
                    decision: dec2.id(),
                    choice: DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![
                        p2_keep_id,
                    ])),
                },
            })
            .expect("P2 replies")
            .into_state();

        // Resolve the 3 simultaneous Death Watcher triggers (order triggers if prompted).
        for _ in 0..32 {
            if let Some(dec) = g.pending_decision() {
                let actor = dec.chooser();
                let id = dec.id();
                if let RuleFrame::Triggers(order) = dec.frame() {
                    let instances = order.instances().to_vec();
                    g = g
                        .advance(GameInput {
                            basis: g.basis().clone(),
                            actor,
                            command: GameCommand::Reply {
                                decision: id,
                                choice: DecisionReply::OrderTriggers(instances),
                            },
                        })
                        .expect("order death triggers")
                        .into_state();
                    continue;
                }
            }
            if g.execution().window().entries().is_empty() {
                break;
            }
            g = pass_one(&g);
        }
        assert_eq!(
            g.execution().life_total(P0).cloned(),
            Some(43.into()),
            "Review v1 #3: Death Watcher sacrificed simultaneously with P1's and P2's creatures must trigger 3 times (40 -> 43)"
        );
    });
}

/// Review v1 #4 (E2): `matches_zone_move_record` supports `ControllerFilter::YourTeam`, and
/// `matches_turn_damage_record` supports `YourTeam`, `OwnerYou`, `OwnerOpponent`, and `clause.owner`.
#[test]
fn review_v1_finding4_your_team_and_turn_damage_owner_filters() {
    with_large_stack(|| {
        let v = vocab();
        let pl = plains(&v);

        let kill_spell = compile_spec(
            &v,
            &CardSpec {
                name: "Free Kill",
                type_line: "Instant",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Destroy target creature.",
            },
        );
        let pinger = compile_spec(
            &v,
            &CardSpec {
                name: "Free Pinger",
                type_line: "Creature \u{2014} Goblin",
                mana_cost: Some("{0}"),
                pt: Some(("1", "1")),
                oracle_text: "Haste\n{T}: This creature deals 3 damage to target player.",
            },
        );
        let ally_pinger = compile_spec(
            &v,
            &CardSpec {
                name: "Ally Pinger",
                type_line: "Creature \u{2014} Goblin",
                mana_cost: Some("{0}"),
                pt: Some(("1", "1")),
                oracle_text: "Haste\n{T}: This creature deals 2 damage to target player.",
            },
        );

        let team_die_check = Program::sorcery(
            ManaCost::free(),
            ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                    PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    ValueExpr::PlayerStat(PlayerStatExpr::GraveyardArrivalsMatchingThisTurn {
                        filter: Box::new(ObjectFilter::from_clause(ObjectClause {
                            required_types: CardTypeMask::CREATURE,
                            controller: ControllerFilter::YourTeam,
                            ..ObjectClause::default()
                        })),
                        from_battlefield_only: true,
                        controller: None,
                    }),
                )))],
            ),
        );
        let dmg_query_spell = |clause: ObjectClause| {
            Program::sorcery(
                ManaCost::free(),
                ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                        PlayerSelector::Resolving(ResolvingPlayer::Controller),
                        ValueExpr::TurnEvent(Box::new(TurnEventQuery {
                            players: AffectedPlayers::One(ResolvingPlayer::Controller),
                            metric: TurnEventMetric::DamageDealtToPlayer {
                                combat_only: false,
                                noncombat_only: false,
                                source_filter: Some(Box::new(ObjectFilter::from_clause(clause))),
                                any_recipient: true,
                            },
                            aggregate: TurnEventAggregate::Sum,
                        })),
                    )))],
                ),
            )
        };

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
        let p0_bear_c = CardId(cid);
        cid += 1;
        let p1_bear_c = CardId(cid);
        cid += 1;
        let p2_bear_c = CardId(cid);
        cid += 1;
        let kill1_c = CardId(cid);
        cid += 1;
        let kill2_c = CardId(cid);
        cid += 1;
        let kill3_c = CardId(cid);
        cid += 1;
        let team_die_c = CardId(cid);
        cid += 1;
        // Stolen pinger: owned by opponent P2, controlled by P0 -> deals 3 damage to P3.
        let stolen_pinger_c = CardId(cid);
        cid += 1;
        // Teammate P1's pinger: owned & controlled by P1 -> deals 2 damage to P3.
        let ally_pinger_c = CardId(cid);
        cid += 1;
        let chk_owner_opp_ctrl_c = CardId(cid);
        cid += 1;
        let chk_owner_opp_field_c = CardId(cid);
        cid += 1;
        let chk_your_team_dmg_c = CardId(cid);

        let pinger_ab = pinger.activated[0].id;
        let ally_pinger_ab = ally_pinger.activated[0].id;

        cards.extend([
            SeedCard {
                card: p0_bear_c,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: bear(&v, "P0 Bear"),
            },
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
                card: kill1_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: kill_spell.clone(),
            },
            SeedCard {
                card: kill2_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: kill_spell.clone(),
            },
            SeedCard {
                card: kill3_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: kill_spell,
            },
            SeedCard {
                card: team_die_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: team_die_check,
            },
            SeedCard {
                card: stolen_pinger_c,
                owner: P2,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: pinger,
            },
            SeedCard {
                card: ally_pinger_c,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: ally_pinger,
            },
            SeedCard {
                card: chk_owner_opp_ctrl_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: dmg_query_spell(ObjectClause {
                    controller: ControllerFilter::OwnerOpponent,
                    ..ObjectClause::default()
                }),
            },
            SeedCard {
                card: chk_owner_opp_field_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: dmg_query_spell(ObjectClause {
                    owner: ControllerFilter::Opponent,
                    ..ObjectClause::default()
                }),
            },
            SeedCard {
                card: chk_your_team_dmg_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: dmg_query_spell(ObjectClause {
                    controller: ControllerFilter::YourTeam,
                    ..ObjectClause::default()
                }),
            },
        ]);

        let mut g = build_2hg_game(
            &v,
            cards,
            vec![
                p0_bear_c,
                p1_bear_c,
                p2_bear_c,
                stolen_pinger_c,
                ally_pinger_c,
            ],
            vec![],
            TurnStart {
                number: 1,
                step: Step::PrecombatMain,
            },
        );

        // Part A: Kill P0's bear, P1's bear, and P2's bear; check YourTeam death count == 2.
        for (kill_c, victim_c) in [
            (kill1_c, p0_bear_c),
            (kill2_c, p1_bear_c),
            (kill3_c, p2_bear_c),
        ] {
            let kid = find_card(&g, kill_c);
            let vid = find_card(&g, victim_c);
            g = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor: P0,
                    command: GameCommand::CastPaid {
                        spell: kid,
                        target: TargetRef::Object(vid),
                        payment: spend(&[]),
                    },
                })
                .expect("cast kill")
                .into_state();
            g = resolve_stack(g);
        }
        let team_die_id = find_card(&g, team_die_c);
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: team_die_id,
                    payment: None,
                },
            })
            .expect("cast YourTeam death check")
            .into_state();
        g = resolve_stack(g);
        assert_eq!(
            g.execution().life_total(P0).cloned(),
            Some(32.into()),
            "Review v1 #4: matches_zone_move_record(YourTeam) must count P0 + P1 (2), excluding opponent P2"
        );

        // Part B: Activate stolen pinger (P0 controls, P2 owns -> 3 dmg to P3) and ally pinger (P1 -> 2 dmg to P3).
        let stolen_id = find_card(&g, stolen_pinger_c);
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::ActivateAbility {
                    source: stolen_id,
                    ability: pinger_ab,
                    target: TargetRef::Player(P3),
                    payment: None,
                },
            })
            .expect("P0 activates stolen pinger")
            .into_state();
        g = resolve_stack(g);

        let ally_id = find_card(&g, ally_pinger_c);
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P1,
                command: GameCommand::ActivateAbility {
                    source: ally_id,
                    ability: ally_pinger_ab,
                    target: TargetRef::Player(P3),
                    payment: None,
                },
            })
            .expect("P1 activates ally pinger")
            .into_state();
        g = resolve_stack(g);

        // 1) controller: OwnerOpponent -> 3 (from P2-owned stolen pinger; 32 -> 35).
        let c1 = find_card(&g, chk_owner_opp_ctrl_c);
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: c1,
                    payment: None,
                },
            })
            .expect("cast OwnerOpponent damage check")
            .into_state();
        g = resolve_stack(g);
        assert_eq!(
            g.execution().life_total(P0).cloned(),
            Some(35.into()),
            "Review v1 #4: matches_turn_damage_record(controller: OwnerOpponent) must match P2-owned source (3)"
        );

        // 2) owner: Opponent -> 3 (35 -> 38).
        let c2 = find_card(&g, chk_owner_opp_field_c);
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: c2,
                    payment: None,
                },
            })
            .expect("cast clause.owner=Opponent damage check")
            .into_state();
        g = resolve_stack(g);
        assert_eq!(
            g.execution().life_total(P0).cloned(),
            Some(38.into()),
            "Review v1 #4: matches_turn_damage_record(owner: Opponent) must match P2-owned source (3)"
        );

        // 3) controller: YourTeam -> 5 (3 from P0 + 2 from teammate P1; 38 -> 43).
        let c3 = find_card(&g, chk_your_team_dmg_c);
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: c3,
                    payment: None,
                },
            })
            .expect("cast YourTeam damage check")
            .into_state();
        g = resolve_stack(g);
        assert_eq!(
            g.execution().life_total(P0).cloned(),
            Some(43.into()),
            "Review v1 #4: matches_turn_damage_record(controller: YourTeam) must sum P0 (3) + P1 (2) = 5"
        );
    });
}

/// Review v1 #5 (W2): `energy_paid_or_lost_this_turn` uses exact `RulesInteger` (not `u16`), so
/// paying more than 65,535 energy in a turn does not saturate at 65,535.
#[test]
fn review_v1_finding5_large_energy_payment_exact_rules_integer() {
    with_large_stack(|| {
        let v = vocab();
        let pl = plains(&v);

        let big_energy_spell = Program::sorcery(
            ManaCost::free(),
            ExecutableBody::new(
                BodyTarget::None,
                vec![
                    Instruction::MutatePlayer(Box::new(MutatePlayerSpec {
                        players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                        op: PlayerMutation::Counter {
                            kind: CounterKind::Energy,
                            amount: ValueExpr::Literal(100_000.into()),
                            pay: false,
                        },
                    })),
                    Instruction::MutatePlayer(Box::new(MutatePlayerSpec {
                        players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                        op: PlayerMutation::Counter {
                            kind: CounterKind::Energy,
                            amount: ValueExpr::Literal(70_000.into()),
                            pay: true,
                        },
                    })),
                    Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                        PlayerSelector::Resolving(ResolvingPlayer::Controller),
                        ValueExpr::PlayerStat(PlayerStatExpr::TrackedStat(
                            ResolvingPlayer::Controller,
                            TrackedPlayerStat::EnergyPaidOrLostThisTurn,
                        )),
                    ))),
                ],
            ),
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
        let spell_c = CardId(cid);
        cards.push(SeedCard {
            card: spell_c,
            owner: P0,
            destination: ObjectDestination::Hand,
            program: big_energy_spell,
        });

        let mut g = build_ffa_game(
            &v,
            vec![P0, P1],
            cards,
            vec![],
            vec![],
            TurnStart {
                number: 1,
                step: Step::PrecombatMain,
            },
            BTreeSet::new(),
        );
        let spell_id = find_card(&g, spell_c);
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: spell_id,
                    payment: None,
                },
            })
            .expect("cast large energy payment spell")
            .into_state();
        g = resolve_stack(g);
        assert_eq!(
            g.execution().life_total(P0).cloned(),
            Some(70_040.into()),
            "Review v1 #5: paying 70,000 energy must record exact 70,000 (not saturate at u16::MAX)"
        );
    });
}

/// Direct E3 & E4 regression:
/// - E3: `StaticContinuousAbility::CostModifier(OptionalVariableManaForCounters)` and
///   `StaticContinuousAbility::Modifier(AssignAttackerCombatDamage)` referencing `ActivePlayer`
///   both trigger the CR 805.9 teammate-selection prompt in 2HG when installed via `TemporaryStatic`.
/// - E4: `resolve_world_player(ResolvingPlayer::SourceOwner)` evaluates against the source
///   permanent's owner (not controller) in static continuous P/T evaluation.
#[test]
fn review_v1_e3_e4_direct_static_cost_and_world_player_coverage() {
    with_large_stack(|| {
        let v = vocab();
        let pl = plains(&v);

        // --- Part A (E3): Both newly-wired exhaustive variants prompt CR 805.9 in 2HG ---
        let active_creature_filter = ObjectFilter::from_clause(ObjectClause {
            required_types: CardTypeMask::CREATURE,
            controller: ControllerFilter::ActivePlayer,
            ..ObjectClause::default()
        });
        let abilities = [
            StaticContinuousAbility::CostModifier {
                id: StaticAbilityId(1),
                modifier: SpellCostModifier::AlternativeForMatching {
                    filter: SpellFilter {
                        object: active_creature_filter,
                        ..SpellFilter::any()
                    },
                    mana: ManaCost::free(),
                    once_each_turn: false,
                    own_turn_only: false,
                    pay_life_mv: false,
                    pay_generic_mv: false,
                    each_player: true,
                    extra_cost: None,
                    grant_flash: false,
                },
            },
            StaticContinuousAbility::Modifier {
                id: StaticAbilityId(2),
                rule: StaticModifierRule::AttachmentRestriction(Box::new(active_creature_filter)),
            },
        ];
        for (idx, ability) in abilities.into_iter().enumerate() {
            let install_spell = Program::instant(
                ManaCost::free(),
                ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::ApplyContinuous(Box::new(
                        ApplyContinuousSpec::temporary_rule(
                            TemporaryRuleKind::temporary_static(ability),
                            spellwake_engine::characteristics::ResolvedDuration::UntilEndOfTurn,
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
                        program: pl.clone(),
                    });
                    cid += 1;
                }
            }
            let spell_c = CardId(cid);
            cards.push(SeedCard {
                card: spell_c,
                owner: P2,
                destination: ObjectDestination::Hand,
                program: install_spell,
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
            // Team 0 (P0 and P1) passes priority so Team 1 (P2) can cast on Team 0's shared turn.
            while !g
                .execution()
                .window()
                .unpassed_priority_holders()
                .contains(&P2)
            {
                g = pass_one(&g);
            }
            let spell_id = find_card(&g, spell_c);
            g = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor: P2,
                    command: GameCommand::CastUntargeted {
                        spell: spell_id,
                        payment: None,
                    },
                })
                .expect("P2 casts TemporaryStatic spell")
                .into_state();
            while g.pending_decision().is_none() && !g.execution().window().entries().is_empty() {
                g = pass_one(&g);
            }
            let dec = g.pending_decision().unwrap_or_else(|| {
                panic!(
                    "E3 case {idx}: TemporaryStatic referencing ActivePlayer MUST prompt CR 805.9"
                )
            });
            assert_eq!(
                dec.chooser(),
                P2,
                "E3 case {idx}: P2 (controller of resolving spell) chooses which active teammate"
            );
            g = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor: P2,
                    command: GameCommand::Reply {
                        decision: dec.id(),
                        choice: DecisionReply::PromptChoice(PromptChoiceReply::Players(vec![P1])),
                    },
                })
                .expect("P2 chooses teammate P1")
                .into_state();
            assert!(
                g.execution().window().entries().is_empty(),
                "E3 case {idx}: spell finishes resolving after CR 805.9 choice"
            );
        }

        // --- Part B (E4): `resolve_world_player(SourceOwner)` uses owner's hand, not controller's ---
        let mut owned_bear = bear(&v, "Owner-Bound Bear");
        owned_bear.continuous = Some(Box::new(StaticContinuousAbility::Battlefield {
            id: StaticAbilityId(1),
            selector: PermanentSelector::default(),
            parts: StaticParts(vec![StaticPart::ModifyPT(NumericPair {
                power: NumericExpression::Eval(Box::new(ValueExpr::PlayerStat(
                    PlayerStatExpr::PlayerHandSize(ResolvingPlayer::SourceOwner),
                ))),
                toughness: NumericExpression::Literal(0.into()),
            })]),
        }));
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
        // P1 (the owner) holds 4 cards in hand; P0 (the controller) holds 0 cards in hand.
        for _ in 0..4 {
            cards.push(SeedCard {
                card: CardId(cid),
                owner: P1,
                destination: ObjectDestination::Hand,
                program: pl.clone(),
            });
            cid += 1;
        }
        let bear_c = CardId(cid);
        cards.push(SeedCard {
            card: bear_c,
            owner: P1,
            destination: ObjectDestination::Battlefield { controller: P0 },
            program: owned_bear,
        });
        let g = build_ffa_game(
            &v,
            vec![P0, P1],
            cards,
            vec![bear_c],
            vec![],
            TurnStart {
                number: 1,
                step: Step::PrecombatMain,
            },
            BTreeSet::new(),
        );
        let bear_id = find_card(&g, bear_c);
        let evaluated = g
            .execution()
            .evaluated_characteristics()
            .expect("eval characteristics");
        let pt = evaluated
            .get(bear_id)
            .and_then(|o| o.power_toughness.as_ref())
            .expect("bear P/T");
        assert_eq!(
            pt.derived.power,
            6.into(),
            "E4: SourceOwner hand size (P1 = 4) must give 2 + 4 = 6 power (not P0's 0)"
        );
        assert_eq!(pt.derived.toughness, 2.into());
    });
}

/// Review v2 (Finding #1 follow-ups):
/// 1) Ability targets honor `clause.targeted_by` (`TargetRef::Stack(entry.id())`).
/// 2) Spell copies use `StackKind::SpellCopy { owner, .. }` (not current controller) after control change.
/// 3) Departed ability sources retain `source.owner()` (not controller) when sacrificed as a cost.
/// 4) Permanent spell copies (`StackPayload::Permanent`) evaluate color filters accurately.
#[test]
fn review_v2_stack_ability_targeted_by_copy_ownership_and_permanent_copy_colors() {
    with_large_stack(|| {
        let v = vocab();
        let pl = plains(&v);

        let make_counter = |clause: ObjectClause, include_abilities: bool| {
            let mut prog = compile_spec(
                &v,
                &CardSpec {
                    name: "Custom Counter",
                    type_line: "Instant",
                    mana_cost: Some("{0}"),
                    pt: None,
                    oracle_text: "Counter target spell.",
                },
            );
            if let spellwake_engine::program::ProgramKind::Spell(def) = &mut prog.kind {
                *def.body.target = BodyTarget::Spell {
                    filter: SpellFilter {
                        object: ObjectFilter::from_clause(clause),
                        ..SpellFilter::any()
                    },
                    include_abilities,
                };
            }
            prog
        };

        let p1_tap_artifact = compile_spec(
            &v,
            &CardSpec {
                name: "Tap Life Artifact",
                type_line: "Artifact",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "{T}: You gain 1 life.",
            },
        );
        let tap_ab = p1_tap_artifact.activated[0].id;

        let p1_sac_artifact = compile_spec(
            &v,
            &CardSpec {
                name: "Sac Life Artifact",
                type_line: "Artifact",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Sacrifice this artifact: You gain 1 life.",
            },
        );
        let sac_ab = p1_sac_artifact.activated[0].id;

        let p1_instant = compile_spec(
            &v,
            &CardSpec {
                name: "Gain One",
                type_line: "Instant",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "You gain 1 life.",
            },
        );
        let copy_inst_sorc = compile_spec(
            &v,
            &CardSpec {
                name: "Free Fork",
                type_line: "Instant",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Copy target instant or sorcery spell.",
            },
        );
        let gain_ctrl_spell = compile_spec(
            &v,
            &CardSpec {
                name: "Steal Spell",
                type_line: "Instant",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Gain control of target spell.",
            },
        );
        let stifle_any = make_counter(ObjectClause::default(), true);
        let stifle_targeted_by = make_counter(
            ObjectClause {
                targeted_by: Some(StackTargetedByFilter {
                    negated: false,
                    ability_only: false,
                    source_any_types: CardTypeMask::EMPTY,
                    source_relation: SourceRelation::Any,
                    source_exact_name: None,
                }),
                ..ObjectClause::default()
            },
            true,
        );
        let counter_owner_you = make_counter(
            ObjectClause {
                controller: ControllerFilter::OwnerYou,
                ..ObjectClause::default()
            },
            false,
        );
        let counter_owner_opp = make_counter(
            ObjectClause {
                controller: ControllerFilter::OwnerOpponent,
                ..ObjectClause::default()
            },
            false,
        );
        let stifle_owner_you = make_counter(
            ObjectClause {
                owner: ControllerFilter::You,
                ..ObjectClause::default()
            },
            true,
        );
        let stifle_owner_opp = make_counter(
            ObjectClause {
                owner: ControllerFilter::Opponent,
                ..ObjectClause::default()
            },
            true,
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
        let tap_art_c = CardId(cid);
        cid += 1;
        let sac_art_c = CardId(cid);
        cid += 1;
        let stifle_any_c = CardId(cid);
        cid += 1;
        let stifle_tb_c = CardId(cid);
        cid += 1;
        let p1_inst_c = CardId(cid);
        cid += 1;
        let fork_c = CardId(cid);
        cid += 1;
        let steal_c = CardId(cid);
        cid += 1;
        let cnt_own_you_c = CardId(cid);
        cid += 1;
        let cnt_own_opp_c = CardId(cid);
        cid += 1;
        let stf_own_you_c = CardId(cid);
        cid += 1;
        let stf_own_opp_c = CardId(cid);

        cards.extend([
            SeedCard {
                card: tap_art_c,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: p1_tap_artifact,
            },
            // Owned by opponent P1, controlled by P0 -> sacrificed as activation cost!
            SeedCard {
                card: sac_art_c,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: p1_sac_artifact,
            },
            SeedCard {
                card: stifle_any_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: stifle_any,
            },
            SeedCard {
                card: stifle_tb_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: stifle_targeted_by,
            },
            SeedCard {
                card: p1_inst_c,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: p1_instant,
            },
            SeedCard {
                card: fork_c,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: copy_inst_sorc,
            },
            SeedCard {
                card: steal_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: gain_ctrl_spell,
            },
            SeedCard {
                card: cnt_own_you_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: counter_owner_you,
            },
            SeedCard {
                card: cnt_own_opp_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: counter_owner_opp,
            },
            SeedCard {
                card: stf_own_you_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: stifle_owner_you,
            },
            SeedCard {
                card: stf_own_opp_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: stifle_owner_opp,
            },
        ]);

        let mut g = build_ffa_game(
            &v,
            vec![P0, P1],
            cards,
            vec![tap_art_c, sac_art_c],
            vec![],
            TurnStart {
                number: 1,
                step: Step::PrecombatMain,
            },
            BTreeSet::new(),
        );

        // --- Case 3: Departed ability source retains `source.owner()` (P1, not controller P0) ---
        let sac_art_id = find_card(&g, sac_art_c);
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::ActivateUntargetedAbility {
                    source: sac_art_id,
                    ability: sac_ab,
                    payment: None,
                },
            })
            .expect("P0 sacrifices P1-owned artifact as activation cost")
            .into_state();
        let sac_entry = g.execution().window().entries().last().unwrap().id();
        // Verify source artifact has already departed the battlefield!
        assert_eq!(
            g.execution()
                .window()
                .cards()
                .get(find_card(&g, sac_art_c))
                .map(|o| o.zone()),
            Some(ObjectZone::Graveyard(P1)),
            "Sacrificed source artifact must be in P1's graveyard"
        );
        assert!(
            g.advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&g, stf_own_you_c),
                    target: TargetRef::Stack(sac_entry),
                    payment: spend(&[]),
                },
            })
            .is_err(),
            "Review v2 #3: departed ability source owned by P1 MUST NOT match owner:You"
        );
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&g, stf_own_opp_c),
                    target: TargetRef::Stack(sac_entry),
                    payment: spend(&[]),
                },
            })
            .expect("Review v2 #3: departed ability source owned by P1 MUST match owner:Opponent")
            .into_state();
        g = resolve_stack(g);

        // --- Case 1: Ability target honors `clause.targeted_by` ---
        g = pass_one(&g); // P0 passes to P1
        let tap_art_id = find_card(&g, tap_art_c);
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P1,
                command: GameCommand::ActivateUntargetedAbility {
                    source: tap_art_id,
                    ability: tap_ab,
                    payment: None,
                },
            })
            .expect("P1 activates tap artifact")
            .into_state();
        g = pass_one(&g); // P1 passes to P0
        let tap_entry = g.execution().window().entries().last().unwrap().id();
        assert!(
            g.advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&g, stifle_tb_c),
                    target: TargetRef::Stack(tap_entry),
                    payment: spend(&[]),
                },
            })
            .is_err(),
            "Review v2 #1: untargeted ability MUST NOT satisfy targeted_by filter"
        );
        // Put a stack spell targeting `tap_entry` on the stack, then re-test `stifle_tb_c`!
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&g, stifle_any_c),
                    target: TargetRef::Stack(tap_entry),
                    payment: spend(&[]),
                },
            })
            .expect("P0 casts stifle_any targeting tap_entry")
            .into_state();
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&g, stifle_tb_c),
                    target: TargetRef::Stack(tap_entry),
                    payment: spend(&[]),
                },
            })
            .expect("Review v2 #1: ability targeted by stack spell MUST satisfy targeted_by filter")
            .into_state();
        g = resolve_stack(g);

        // --- Case 2: Stolen SpellCopy retains `StackKind::SpellCopy { owner: P1 }` ---
        g = pass_to_step(g, 2, Step::PrecombatMain);
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P1,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g, p1_inst_c),
                    payment: None,
                },
            })
            .expect("P1 casts Gain One")
            .into_state();
        let orig_inst_entry = g.execution().window().entries().last().unwrap().id();
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P1,
                command: GameCommand::CastPaid {
                    spell: find_card(&g, fork_c),
                    target: TargetRef::Stack(orig_inst_entry),
                    payment: spend(&[]),
                },
            })
            .expect("P1 casts Free Fork targeting Gain One")
            .into_state();
        // Resolve ONLY Free Fork (passes P1 -> P0 -> Free Fork resolves, placing SpellCopy on top).
        g = pass_one(&g);
        g = pass_one(&g);
        let copy_entry = g.execution().window().entries().last().unwrap().id();
        assert_ne!(copy_entry, orig_inst_entry);
        // P1 passes priority to P0; P0 steals the SpellCopy!
        g = pass_one(&g);
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&g, steal_c),
                    target: TargetRef::Stack(copy_entry),
                    payment: spend(&[]),
                },
            })
            .expect("P0 casts Steal Spell targeting P1's SpellCopy")
            .into_state();
        // Resolve ONLY Steal Spell (P0 -> P1 -> Steal Spell resolves; P0 now controls `copy_entry`).
        g = pass_one(&g);
        g = pass_one(&g);
        // Active player P1 has priority; pass to P0 to test OwnerYou vs OwnerOpponent.
        g = pass_one(&g);
        assert!(
            g.advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&g, cnt_own_you_c),
                    target: TargetRef::Stack(copy_entry),
                    payment: spend(&[]),
                },
            })
            .is_err(),
            "Review v2 #2: P0-controlled SpellCopy owned by P1 MUST NOT match OwnerYou"
        );
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&g, cnt_own_opp_c),
                    target: TargetRef::Stack(copy_entry),
                    payment: spend(&[]),
                },
            })
            .expect("Review v2 #2: P0-controlled SpellCopy owned by P1 MUST match OwnerOpponent")
            .into_state();
        let _ = resolve_stack(g);

        // --- Case 4: Permanent SpellCopy (`StackPayload::Permanent`) evaluates color filters ---
        let mountain = compile_spec(
            &v,
            &CardSpec {
                name: "Mountain",
                type_line: "Basic Land \u{2014} Mountain",
                mana_cost: None,
                pt: None,
                oracle_text: "{T}: Add {R}.",
            },
        );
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
                    owner: P0,
                    destination: ObjectDestination::LibraryTop,
                    program: pl.clone(),
                },
                SeedCard {
                    card: CardId(3),
                    owner: P1,
                    destination: ObjectDestination::LibraryTop,
                    program: pl.clone(),
                },
                SeedCard {
                    card: CardId(4),
                    owner: P1,
                    destination: ObjectDestination::LibraryTop,
                    program: pl.clone(),
                },
                SeedCard {
                    card: CardId(5),
                    owner: P1,
                    destination: ObjectDestination::Battlefield { controller: P1 },
                    program: mountain,
                },
                SeedCard {
                    card: CardId(6),
                    owner: P1,
                    destination: ObjectDestination::Hand,
                    program: compile_spec(
                        &v,
                        &CardSpec {
                            name: "Red Goblin Copy Target",
                            type_line: "Creature \u{2014} Goblin",
                            mana_cost: Some("{R}"),
                            pt: Some(("1", "1")),
                            oracle_text: "",
                        },
                    ),
                },
                SeedCard {
                    card: CardId(7),
                    owner: P1,
                    destination: ObjectDestination::Hand,
                    program: compile_spec(
                        &v,
                        &CardSpec {
                            name: "Free Double Major 2",
                            type_line: "Instant",
                            mana_cost: Some("{0}"),
                            pt: None,
                            oracle_text: "Copy target creature spell.",
                        },
                    ),
                },
                SeedCard {
                    card: CardId(8),
                    owner: P0,
                    destination: ObjectDestination::Hand,
                    program: make_counter(
                        ObjectClause {
                            color: ObjectColorFilter::Mask {
                                any_of: ColorMask::BLUE,
                                none_of: ColorMask::EMPTY,
                            },
                            ..ObjectClause::default()
                        },
                        false,
                    ),
                },
                SeedCard {
                    card: CardId(9),
                    owner: P0,
                    destination: ObjectDestination::Hand,
                    program: make_counter(
                        ObjectClause {
                            required_types: CardTypeMask::CREATURE,
                            color: ObjectColorFilter::Mask {
                                any_of: ColorMask::RED,
                                none_of: ColorMask::EMPTY,
                            },
                            ..ObjectClause::default()
                        },
                        false,
                    ),
                },
            ],
            vec![CardId(5)],
            vec![],
            TurnStart {
                number: 1,
                step: Step::PrecombatMain,
            },
            BTreeSet::new(),
        );
        g2 = pass_to_step(g2, 2, Step::PrecombatMain);
        g2 = g2
            .advance(GameInput {
                basis: g2.basis().clone(),
                actor: P1,
                command: GameCommand::ActivateMana {
                    source: find_card(&g2, CardId(5)),
                    ability: spellwake_engine::mana::ManaAbilityRef::BasicLand(
                        spellwake_engine::land::BasicLandType::Mountain,
                    ),
                },
            })
            .expect("P1 taps Mountain for {R}")
            .into_state();
        g2 = g2
            .advance(GameInput {
                basis: g2.basis().clone(),
                actor: P1,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g2, CardId(6)),
                    payment: Some(spend(&[(ManaType::Red, 1)])),
                },
            })
            .expect("P1 casts Red Goblin")
            .into_state();
        let gob_entry = g2.execution().window().entries().last().unwrap().id();
        g2 = g2
            .advance(GameInput {
                basis: g2.basis().clone(),
                actor: P1,
                command: GameCommand::CastPaid {
                    spell: find_card(&g2, CardId(7)),
                    target: TargetRef::Stack(gob_entry),
                    payment: spend(&[]),
                },
            })
            .expect("P1 casts Free Double Major targeting Red Goblin")
            .into_state();
        // Resolve ONLY Free Double Major -> places permanent SpellCopy on top of stack.
        g2 = pass_one(&g2);
        g2 = pass_one(&g2);
        let perm_copy_entry = g2.execution().window().entries().last().unwrap().id();
        assert_ne!(perm_copy_entry, gob_entry);
        // P1 passes priority to P0.
        g2 = pass_one(&g2);
        assert!(
            g2.advance(GameInput {
                basis: g2.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&g2, CardId(8)),
                    target: TargetRef::Stack(perm_copy_entry),
                    payment: spend(&[]),
                },
            })
            .is_err(),
            "Review v2 #4: red permanent SpellCopy MUST NOT match blue color filter"
        );
        g2 = g2
            .advance(GameInput {
                basis: g2.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&g2, CardId(9)),
                    target: TargetRef::Stack(perm_copy_entry),
                    payment: spend(&[]),
                },
            })
            .expect("Review v2 #4: red permanent SpellCopy MUST match red creature filter")
            .into_state();
        g2 = resolve_stack(g2);
        // Only the original goblin should have entered the battlefield (copy was countered!).
        let p1_bf_creatures = g2
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|o| o.zone() == ObjectZone::Battlefield && o.controller() == Some(P1))
            .count();
        // 1 Mountain + 1 original Red Goblin = 2 permanents (copy was countered).
        assert_eq!(p1_bf_creatures, 2);

        // --- Case 5 (Review v3): Ability targeted SOLELY by a SpellCopy satisfies positive
        // `targeted_by` and fails negated `targeted_by` ---
        let tap_art_5 = compile_spec(
            &v,
            &CardSpec {
                name: "Tap Artifact 5",
                type_line: "Artifact",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "{T}: You gain 1 life.",
            },
        );
        let tap_ab_5 = tap_art_5.activated[0].id;
        let stifle_tb_pos = make_counter(
            ObjectClause {
                targeted_by: Some(StackTargetedByFilter {
                    negated: false,
                    ability_only: false,
                    source_any_types: CardTypeMask::INSTANT,
                    source_relation: SourceRelation::Any,
                    source_exact_name: None,
                }),
                ..ObjectClause::default()
            },
            true,
        );
        let stifle_tb_neg = make_counter(
            ObjectClause {
                targeted_by: Some(StackTargetedByFilter {
                    negated: true,
                    ability_only: false,
                    source_any_types: CardTypeMask::EMPTY,
                    source_relation: SourceRelation::Any,
                    source_exact_name: None,
                }),
                ..ObjectClause::default()
            },
            true,
        );
        let plain_counter_spell = make_counter(ObjectClause::default(), false);
        let mut g3 = build_ffa_game(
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
                    program: tap_art_5,
                },
                SeedCard {
                    card: CardId(4),
                    owner: P0,
                    destination: ObjectDestination::Hand,
                    program: make_counter(ObjectClause::default(), true),
                },
                SeedCard {
                    card: CardId(5),
                    owner: P0,
                    destination: ObjectDestination::Hand,
                    program: compile_spec(
                        &v,
                        &CardSpec {
                            name: "Free Fork 5",
                            type_line: "Instant",
                            mana_cost: Some("{0}"),
                            pt: None,
                            oracle_text: "Copy target instant or sorcery spell.",
                        },
                    ),
                },
                SeedCard {
                    card: CardId(6),
                    owner: P0,
                    destination: ObjectDestination::Hand,
                    program: plain_counter_spell,
                },
                SeedCard {
                    card: CardId(7),
                    owner: P0,
                    destination: ObjectDestination::Hand,
                    program: stifle_tb_neg,
                },
                SeedCard {
                    card: CardId(8),
                    owner: P0,
                    destination: ObjectDestination::Hand,
                    program: stifle_tb_pos,
                },
            ],
            vec![CardId(3)],
            vec![],
            TurnStart {
                number: 1,
                step: Step::PrecombatMain,
            },
            BTreeSet::new(),
        );
        // P0 passes to P1 -> P1 activates Tap Artifact 5 -> P1 passes to P0.
        g3 = pass_one(&g3);
        g3 = g3
            .advance(GameInput {
                basis: g3.basis().clone(),
                actor: P1,
                command: GameCommand::ActivateUntargetedAbility {
                    source: find_card(&g3, CardId(3)),
                    ability: tap_ab_5,
                    payment: None,
                },
            })
            .expect("P1 activates Tap Artifact 5")
            .into_state();
        g3 = pass_one(&g3);
        let ab5_entry = g3.execution().window().entries().last().unwrap().id();
        // P0 casts stifle targeting ab5_entry, copies it with Free Fork 5, then counters the
        // ORIGINAL stifle so ab5_entry is targeted SOLELY by the SpellCopy!
        g3 = g3
            .advance(GameInput {
                basis: g3.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&g3, CardId(4)),
                    target: TargetRef::Stack(ab5_entry),
                    payment: spend(&[]),
                },
            })
            .expect("P0 casts original stifle")
            .into_state();
        let orig_stifle_entry = g3.execution().window().entries().last().unwrap().id();
        g3 = g3
            .advance(GameInput {
                basis: g3.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&g3, CardId(5)),
                    target: TargetRef::Stack(orig_stifle_entry),
                    payment: spend(&[]),
                },
            })
            .expect("P0 casts Free Fork 5 targeting original stifle")
            .into_state();
        // Resolve ONLY Free Fork 5 -> puts SpellCopy of stifle (targeting ab5_entry) on top.
        g3 = pass_one(&g3);
        g3 = pass_one(&g3);
        if let Some(dec) = g3.pending_decision() {
            let actor = dec.chooser();
            let id = dec.id();
            g3 = g3
                .advance(GameInput {
                    basis: g3.basis().clone(),
                    actor,
                    command: GameCommand::Reply {
                        decision: id,
                        choice: DecisionReply::CopyTargets(
                            spellwake_engine::effects::CopyTargetChoice::Retain,
                        ),
                    },
                })
                .expect("retain copy target on ab5_entry")
                .into_state();
        }
        // Now P0 counters the original stifle (`orig_stifle_entry`) and lets ONLY that counter resolve!
        g3 = g3
            .advance(GameInput {
                basis: g3.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&g3, CardId(6)),
                    target: TargetRef::Stack(orig_stifle_entry),
                    payment: spend(&[]),
                },
            })
            .expect("P0 counters original stifle")
            .into_state();
        g3 = pass_one(&g3);
        g3 = pass_one(&g3);
        // Verify stack now has ONLY [ab5_entry, SpellCopy(stifle targeting ab5_entry)]!
        assert_eq!(g3.execution().window().entries().len(), 2);
        // Negated `targeted_by` MUST reject ab5_entry (it IS targeted by the SpellCopy!).
        assert!(
            g3.advance(GameInput {
                basis: g3.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&g3, CardId(7)),
                    target: TargetRef::Stack(ab5_entry),
                    payment: spend(&[]),
                },
            })
            .is_err(),
            "Review v3: ability targeted solely by SpellCopy MUST fail negated targeted_by"
        );
        // Positive `targeted_by` (even with source_any_types: INSTANT) MUST accept ab5_entry!
        g3 = g3
            .advance(GameInput {
                basis: g3.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&g3, CardId(8)),
                    target: TargetRef::Stack(ab5_entry),
                    payment: spend(&[]),
                },
            })
            .expect(
                "Review v3: ability targeted solely by SpellCopy MUST satisfy positive targeted_by",
            )
            .into_state();
        let _ = resolve_stack(g3);
    });
}
