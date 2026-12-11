//! Regression tests for Stage 3 cluster `05_modal_multitarget_uncastable`:
//! Modal spells whose chosen mode(s) use `BodyTarget::MultiTarget` must validate
//! targets at announcement (via `CastMode.target` or `CastMode.targets`), re-check
//! legality at resolution (CR 608.2b, including partial illegality and slot relations),
//! and populate `ExecEnv` bindings for every slot (including when multiple chosen modes
//! share the same `BindingId`).

use std::collections::BTreeSet;

use spellwake_engine::{
    combat::{CombatDecision, CombatRules},
    effects::{DecisionReply, EffectError, Program, SeedCard},
    game::{GameCommand, GameContext, GameError, GameId, GameInput, GameState, RuleFrame},
    mana::{CastMode, CastingPayment, FloatingMana, ManaCost, ManaPayment, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId},
    priority::{PriorityPhase, SeatId},
    program::{
        AnyTargetKind, BodyTarget, CardType, DamageAmountSpec, ExecutableBody, Instruction,
        ModalUniqueness, MultiTargetSpec, ObjectFilter, PermanentDefinition, ProgramKind,
        ResolvingPlayer, SingleTargetKind, SpellModes, TargetSlotRelation, TargetSlotSpec,
        TargetZone, ValueExpr,
    },
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    toolbox::{
        AdjustLifeSpec, BindingId, DamageSourceQuery, DamageTargetQuery, DealDamageSpec,
        ObjectQuery, PlayerSelector, ZoneDest, ZoneOpSpec,
    },
    turn::{Step, TurnStart},
};

#[path = "support/vocabulary.rs"]
mod synthetic_vocabulary;

const A: SeatId = SeatId(0);
const B: SeatId = SeatId(1);

fn test_vocabulary() -> std::sync::Arc<spellwake_contracts::creature_types::CreatureTypeVocabulary>
{
    synthetic_vocabulary::for_rules("rules")
}

fn context() -> GameContext {
    GameContext::new(
        "release".into(),
        "rules".into(),
        "catalogue".into(),
        "programs".into(),
        "modal-multitarget".into(),
        test_vocabulary().id(),
        spellwake_contracts::names::NameRules::literal_names().id(),
    )
    .unwrap()
}

fn seed(card: u64, owner: SeatId, destination: ObjectDestination, program: Program) -> SeedCard {
    SeedCard {
        card: CardId(card),
        owner,
        destination,
        program,
    }
}

fn creature(power: i64, toughness: i64) -> Program {
    Program::creature(
        Some(ManaCost::free()),
        power.into(),
        toughness.into(),
        BTreeSet::new(),
    )
}

fn planeswalker(loyalty: i64) -> Program {
    let mut program = Program::new(
        BTreeSet::from([CardType::Planeswalker]),
        BTreeSet::new(),
        BTreeSet::new(),
        ProgramKind::Permanent(PermanentDefinition {
            entry_tap: None,
            attachment: None,
            printed_pt: None,
            casting_cost: Some(ManaCost::free()),
            as_enters_body: None,
            entry_tap_unless_pay_life: None,
            x_mana_allowed_types: BTreeSet::new(),
            x_mana_max_one_per_color: false,
        }),
    );
    program.printed_loyalty = Some(loyalty.into());
    program
}

fn object_of(game: &GameState, card: u64) -> ObjectId {
    game.execution()
        .window()
        .cards()
        .current_identity(CardId(card))
        .expect("card object present")
}

fn try_submit(
    game: &GameState,
    actor: SeatId,
    command: GameCommand,
) -> Result<GameState, GameError> {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command,
    })
    .map(spellwake_engine::game::NativeCandidate::into_state)
}

fn submit(game: &GameState, actor: SeatId, command: GameCommand) -> GameState {
    try_submit(game, actor, command.clone())
        .unwrap_or_else(|err| panic!("command {command:?} by {actor:?} failed: {err:?}"))
}

fn priority_holder(game: &GameState) -> SeatId {
    let WindowPhase::Priority(PriorityPhase::Ready { holder }) = game.execution().window().phase()
    else {
        panic!(
            "expected ready priority, got {:?}",
            game.execution().window().phase()
        );
    };
    holder
}

fn step_forward(game: &GameState) -> GameState {
    if let Some(decision) = game.pending_decision() {
        let reply = match decision.frame() {
            RuleFrame::Combat(CombatDecision::Attackers(_)) => {
                DecisionReply::DeclareAttackers(Vec::new())
            }
            RuleFrame::Combat(CombatDecision::Blockers(_)) => {
                DecisionReply::DeclareBlockers(Vec::new())
            }
            other => panic!("unexpected decision while advancing: {other:?}"),
        };
        submit(
            game,
            decision.chooser(),
            GameCommand::Reply {
                decision: decision.id(),
                choice: reply,
            },
        )
    } else {
        let holder = priority_holder(game);
        submit(game, holder, GameCommand::Pass)
    }
}

fn setup(cards: Vec<SeedCard>, mana: Vec<FloatingMana>) -> GameState {
    let initial_battlefield_order = cards
        .iter()
        .filter(|card| matches!(card.destination, ObjectDestination::Battlefield { .. }))
        .map(|card| card.card)
        .collect();
    let seed = GameSeed::with_uniform_life(
        vec![A, B],
        A,
        cards,
        initial_battlefield_order,
        mana,
        20.into(),
        CombatRules::UnrestrictedFreeForAll,
        test_vocabulary(),
        std::sync::Arc::new(spellwake_contracts::names::NameRules::literal_names()),
    );
    let mut game =
        GameState::initialize_scheduled(GameId(905), context(), seed, TurnStart::default())
            .unwrap()
            .into_state();
    for _ in 0..64 {
        let pos = game.turn().expect("turn active").position();
        if pos.step == Step::PrecombatMain && game.pending_decision().is_none() {
            return game;
        }
        game = step_forward(&game);
    }
    panic!("did not reach PrecombatMain");
}

fn resolve_stack(mut game: GameState) -> GameState {
    for _ in 0..64 {
        if game.execution().window().entries().is_empty() && game.pending_decision().is_none() {
            return game;
        }
        game = step_forward(&game);
    }
    panic!("stack did not drain");
}

fn life_of(game: &GameState, seat: SeatId) -> spellwake_contracts::RulesInteger {
    game.execution()
        .life_total(seat)
        .expect("seat life total")
        .clone()
}

fn modal_instant(cost: ManaCost, mode0: ExecutableBody, modes: SpellModes) -> Program {
    let mut prog = Program::instant(cost, mode0);
    let ProgramKind::Spell(spell) = &mut prog.kind else {
        unreachable!()
    };
    spell.modes = Some(modes);
    prog
}

fn spell_modes(minimum: u8, maximum: u8, additional: Vec<ExecutableBody>) -> SpellModes {
    SpellModes {
        minimum,
        maximum,
        additional,
        allow_repeat: false,
        distinct_targets: false,
        uniqueness: ModalUniqueness::None,
        mode_costs: Vec::new(),
        escalate_mana: None,
        up_to_x: false,
        random: false,
        kicked_count: None,
        dynamic_count: None,
        prefix: None,
        suffix: None,
        conditional_maximum: None,
        escalate_extra_costs: Vec::new(),
        pawprint_budget: None,
        mode_pawprint_costs: Vec::new(),
    }
}

fn single_slot_player_or_pw_damage_modal_spell(damage: DamageAmountSpec) -> Program {
    let slot = TargetSlotSpec::single(
        SingleTargetKind::PermanentOrPlayer {
            permanent: ObjectFilter::planeswalker(),
            opponents_only: false,
        },
        BindingId(1),
    );
    let mode0 = ExecutableBody::new(
        BodyTarget::MultiTarget(Box::new(MultiTargetSpec::new(vec![slot]))),
        vec![Instruction::DealDamage(Box::new(DealDamageSpec::new(
            DamageSourceQuery::EntrySource,
            DamageTargetQuery::BoundTargets(BindingId(1)),
            damage,
        )))],
    );
    let mode1 = ExecutableBody::new(
        BodyTarget::None,
        vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
            PlayerSelector::Resolving(ResolvingPlayer::Controller),
            ValueExpr::literal(4),
        )))],
    );
    modal_instant(ManaCost::free(), mode0, spell_modes(1, 1, vec![mode1]))
}

#[test]
fn single_slot_multitarget_mode_castable_via_target_or_targets_and_checks_legality() {
    let state = setup(
        vec![
            seed(
                1,
                A,
                ObjectDestination::Hand,
                single_slot_player_or_pw_damage_modal_spell(DamageAmountSpec::Expr(
                    ValueExpr::literal(4),
                )),
            ),
            seed(2, A, ObjectDestination::Hand, planeswalker(5)),
            seed(
                3,
                B,
                ObjectDestination::Battlefield { controller: B },
                creature(2, 2),
            ),
        ],
        vec![],
    );
    let spell_obj = object_of(&state, 1);
    let pw_hand_obj = object_of(&state, 2);
    let bear_obj = object_of(&state, 3);

    // Cast the planeswalker so it enters the battlefield with 5 loyalty counters.
    let state = submit(
        &state,
        A,
        GameCommand::CastUntargeted {
            spell: pw_hand_obj,
            payment: None,
        },
    );
    let state = resolve_stack(state);
    let pw_obj = object_of(&state, 2);

    // Illegal target (a creature, not player or planeswalker) is rejected with IllegalTarget.
    let err = try_submit(
        &state,
        A,
        GameCommand::CastWithResources {
            spell: spell_obj,
            target: None,
            payment: CastingPayment {
                modes: vec![CastMode {
                    mode: 0,
                    target: Some(TargetRef::Object(bear_obj)),
                    targets: Vec::new(),
                }],
                ..CastingPayment::default()
            },
        },
    )
    .unwrap_err();
    assert!(
        matches!(err, GameError::Effect(EffectError::IllegalTarget)),
        "expected IllegalTarget for creature on player-or-planeswalker slot, got {err:?}"
    );

    // Cast via CastMode.target targeting opponent player -> deals 4 damage.
    let cast_player = submit(
        &state,
        A,
        GameCommand::CastWithResources {
            spell: spell_obj,
            target: None,
            payment: CastingPayment {
                modes: vec![CastMode {
                    mode: 0,
                    target: Some(TargetRef::Player(B)),
                    targets: Vec::new(),
                }],
                ..CastingPayment::default()
            },
        },
    );
    let after_player = resolve_stack(cast_player);
    assert_eq!(life_of(&after_player, B), 16.into());

    // Cast via CastMode.targets targeting opponent planeswalker -> removes 4 loyalty.
    let cast_pw = submit(
        &state,
        A,
        GameCommand::CastWithResources {
            spell: spell_obj,
            target: None,
            payment: CastingPayment {
                modes: vec![CastMode {
                    mode: 0,
                    target: None,
                    targets: vec![TargetRef::Object(pw_obj)],
                }],
                ..CastingPayment::default()
            },
        },
    );
    let after_pw = resolve_stack(cast_pw);
    let loyalty = after_pw
        .execution()
        .counters_of_kind(pw_obj, spellwake_engine::effects::CounterKind::Loyalty);
    assert_eq!(loyalty, 1.into());
}

#[test]
fn two_slot_multitarget_mode_with_partial_illegality_cr_608_2b() {
    // Mode 0: Gain 2 life (untargeted).
    // Mode 1: Deal 3 damage to any target (slot 0 -> BindingId(10)).
    //         Target player gains 3 life (slot 1 -> BindingId(11)).
    let mode0 = ExecutableBody::new(
        BodyTarget::None,
        vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
            PlayerSelector::Resolving(ResolvingPlayer::Controller),
            ValueExpr::literal(2),
        )))],
    );
    let slot0 = TargetSlotSpec::single(
        SingleTargetKind::AnyTarget(AnyTargetKind::Any),
        BindingId(10),
    );
    let slot1 = TargetSlotSpec::single(
        SingleTargetKind::Player {
            opponents_only: false,
        },
        BindingId(11),
    );
    let mode1 = ExecutableBody::new(
        BodyTarget::MultiTarget(Box::new(MultiTargetSpec::new(vec![slot0, slot1]))),
        vec![
            Instruction::DealDamage(Box::new(DealDamageSpec::new(
                DamageSourceQuery::EntrySource,
                DamageTargetQuery::BoundTargets(BindingId(10)),
                DamageAmountSpec::Expr(ValueExpr::literal(3)),
            ))),
            Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                PlayerSelector::Bound(BindingId(11)),
                ValueExpr::literal(3),
            ))),
        ],
    );
    let modal_spell = modal_instant(ManaCost::free(), mode0, spell_modes(1, 2, vec![mode1]));

    // Instant removal spell to destroy the creature in response (CR 608.2b partial illegality).
    let destroy_spell = Program::instant(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::Object {
                zone: TargetZone::Battlefield,
                filter: ObjectFilter::creature(),
            },
            vec![Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
                ObjectQuery::Targets,
                ZoneDest::exile(),
            )))],
        ),
    );

    let state = setup(
        vec![
            seed(10, A, ObjectDestination::Hand, modal_spell),
            seed(11, B, ObjectDestination::Hand, destroy_spell),
            seed(
                12,
                B,
                ObjectDestination::Battlefield { controller: B },
                creature(2, 2),
            ),
        ],
        vec![],
    );
    let modal_obj = object_of(&state, 10);
    let destroy_obj = object_of(&state, 11);
    let bear_obj = object_of(&state, 12);

    // Missing second slot target -> TargetRequired.
    let err = try_submit(
        &state,
        A,
        GameCommand::CastWithResources {
            spell: modal_obj,
            target: None,
            payment: CastingPayment {
                modes: vec![CastMode {
                    mode: 1,
                    target: None,
                    targets: vec![TargetRef::Object(bear_obj)],
                }],
                ..CastingPayment::default()
            },
        },
    )
    .unwrap_err();
    assert!(matches!(
        err,
        GameError::Effect(EffectError::TargetRequired)
    ));

    // Extra third target -> UnexpectedTarget.
    let err = try_submit(
        &state,
        A,
        GameCommand::CastWithResources {
            spell: modal_obj,
            target: None,
            payment: CastingPayment {
                modes: vec![CastMode {
                    mode: 1,
                    target: None,
                    targets: vec![
                        TargetRef::Object(bear_obj),
                        TargetRef::Player(A),
                        TargetRef::Player(B),
                    ],
                }],
                ..CastingPayment::default()
            },
        },
    )
    .unwrap_err();
    assert!(matches!(
        err,
        GameError::Effect(EffectError::UnexpectedTarget)
    ));

    // Cast choosing BOTH mode 0 (gain 2 life) and mode 1 (3 dmg to bear, A gains 3 life).
    let after_cast = submit(
        &state,
        A,
        GameCommand::CastWithResources {
            spell: modal_obj,
            target: None,
            payment: CastingPayment {
                modes: vec![
                    CastMode {
                        mode: 0,
                        target: None,
                        targets: Vec::new(),
                    },
                    CastMode {
                        mode: 1,
                        target: None,
                        targets: vec![TargetRef::Object(bear_obj), TargetRef::Player(A)],
                    },
                ],
                ..CastingPayment::default()
            },
        },
    );

    // A passes priority; B destroys the bear in response so slot 0 becomes illegal while slot 1 stays legal.
    let after_a_pass = submit(&after_cast, A, GameCommand::Pass);
    assert_eq!(priority_holder(&after_a_pass), B);
    let after_destroy = submit(
        &after_a_pass,
        B,
        GameCommand::CastWithResources {
            spell: destroy_obj,
            target: Some(TargetRef::Object(bear_obj)),
            payment: CastingPayment::default(),
        },
    );

    // Resolve both spells: bear dies, modal spell still resolves (slot 1 legal) -> A gains 2 + 3 = 5 life.
    let final_state = resolve_stack(after_destroy);
    assert_eq!(life_of(&final_state, A), 25.into());
}

#[test]
fn two_multitarget_modes_with_colliding_binding_ids_and_distinct_slot_relation() {
    // Both mode 0 and mode 1 use the exact same BindingId(1) for their slots, and mode 0
    // requires slot 1 to be DistinctFromSlot(0).
    let m0_slot0 = TargetSlotSpec::single(
        SingleTargetKind::Object {
            zone: TargetZone::Battlefield,
            filter: ObjectFilter::creature(),
        },
        BindingId(1),
    );
    let mut m0_slot1 = TargetSlotSpec::single(
        SingleTargetKind::Object {
            zone: TargetZone::Battlefield,
            filter: ObjectFilter::creature(),
        },
        BindingId(2),
    );
    m0_slot1
        .relations
        .push(TargetSlotRelation::DistinctFromSlot(0));
    let mode0 = ExecutableBody::new(
        BodyTarget::MultiTarget(Box::new(MultiTargetSpec::new(vec![m0_slot0, m0_slot1]))),
        vec![
            Instruction::DealDamage(Box::new(DealDamageSpec::new(
                DamageSourceQuery::EntrySource,
                DamageTargetQuery::Objects(ObjectQuery::Bound(BindingId(1))),
                DamageAmountSpec::Expr(ValueExpr::literal(1)),
            ))),
            Instruction::DealDamage(Box::new(DealDamageSpec::new(
                DamageSourceQuery::EntrySource,
                DamageTargetQuery::Objects(ObjectQuery::Bound(BindingId(2))),
                DamageAmountSpec::Expr(ValueExpr::literal(2)),
            ))),
        ],
    );

    let m1_slot0 = TargetSlotSpec::single(
        SingleTargetKind::Player {
            opponents_only: false,
        },
        BindingId(1), // Intentionally collides with mode0's BindingId(1)!
    );
    let mode1 = ExecutableBody::new(
        BodyTarget::MultiTarget(Box::new(MultiTargetSpec::new(vec![m1_slot0]))),
        vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
            PlayerSelector::Bound(BindingId(1)),
            ValueExpr::literal(5),
        )))],
    );

    let spell = modal_instant(ManaCost::free(), mode0, spell_modes(2, 2, vec![mode1]));

    let state = setup(
        vec![
            seed(20, A, ObjectDestination::Hand, spell),
            seed(
                21,
                B,
                ObjectDestination::Battlefield { controller: B },
                creature(3, 3),
            ),
            seed(
                22,
                B,
                ObjectDestination::Battlefield { controller: B },
                creature(3, 3),
            ),
        ],
        vec![],
    );
    let spell_obj = object_of(&state, 20);
    let c1 = object_of(&state, 21);
    let c2 = object_of(&state, 22);

    // Targeting the same creature for both slots of mode 0 violates DistinctFromSlot(0).
    let err = try_submit(
        &state,
        A,
        GameCommand::CastWithResources {
            spell: spell_obj,
            target: None,
            payment: CastingPayment {
                modes: vec![
                    CastMode {
                        mode: 0,
                        target: None,
                        targets: vec![TargetRef::Object(c1), TargetRef::Object(c1)],
                    },
                    CastMode {
                        mode: 1,
                        target: Some(TargetRef::Player(A)),
                        targets: Vec::new(),
                    },
                ],
                ..CastingPayment::default()
            },
        },
    )
    .unwrap_err();
    assert!(matches!(err, GameError::Effect(EffectError::IllegalTarget)));

    // Valid cast: mode 0 deals 1 damage to c1, mode 1 gives A 5 life (re-binding BindingId(1)).
    let cast = submit(
        &state,
        A,
        GameCommand::CastWithResources {
            spell: spell_obj,
            target: None,
            payment: CastingPayment {
                modes: vec![
                    CastMode {
                        mode: 0,
                        target: None,
                        targets: vec![TargetRef::Object(c1), TargetRef::Object(c2)],
                    },
                    CastMode {
                        mode: 1,
                        target: Some(TargetRef::Player(A)),
                        targets: Vec::new(),
                    },
                ],
                ..CastingPayment::default()
            },
        },
    );
    let final_state = resolve_stack(cast);
    assert_eq!(
        final_state.execution().battlefield_marked_damage(c1),
        Some(1.into())
    );
    assert_eq!(
        final_state.execution().battlefield_marked_damage(c2),
        Some(2.into())
    );
    assert_eq!(life_of(&final_state, A), 25.into());
}

#[test]
fn single_slot_multitarget_mode_with_chosen_x() {
    let mut spell =
        single_slot_player_or_pw_damage_modal_spell(DamageAmountSpec::Expr(ValueExpr::chosen_x()));
    spell.x_mana_symbols = 1;
    let seed = GameSeed::with_uniform_life(
        vec![A, B],
        A,
        vec![seed(30, A, ObjectDestination::Hand, spell)],
        Vec::new(),
        vec![FloatingMana {
            player: A,
            mana_type: ManaType::Colourless,
            amount: 3.into(),
        }],
        20.into(),
        CombatRules::UnrestrictedFreeForAll,
        test_vocabulary(),
        std::sync::Arc::new(spellwake_contracts::names::NameRules::literal_names()),
    );
    let state = GameState::initialize_scheduled(
        GameId(906),
        context(),
        seed,
        TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
    )
    .unwrap()
    .into_state();
    let spell_obj = object_of(&state, 30);
    let cast = submit(
        &state,
        A,
        GameCommand::CastWithResources {
            spell: spell_obj,
            target: None,
            payment: CastingPayment {
                chosen_x: Some(3.into()),
                mana: Some(ManaPayment {
                    spend: vec![spellwake_engine::mana::ManaSpend {
                        mana_type: ManaType::Colourless,
                        amount: 3.into(),
                    }],
                    ..ManaPayment::default()
                }),
                modes: vec![CastMode {
                    mode: 0,
                    target: Some(TargetRef::Player(B)),
                    targets: Vec::new(),
                }],
                ..CastingPayment::default()
            },
        },
    );
    let final_state = resolve_stack(cast);
    assert_eq!(life_of(&final_state, B), 17.into());
}
