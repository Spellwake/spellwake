//! Regression tests for Stage 3 cluster `07_forecast_and_defiler_discounts`:
//! - `SpellCostModifier::OptionalPayLifeColorDiscount` (Defiler cycle): optional 2-life
//!   payment reduces at most one colored mana pip per matching battlefield source, respects
//!   the spell filter (color, permanent type, controller), enforces life payment legality,
//!   and supports both auto-pay and explicit `ManaPayment`.
//! - Forecast activation restrictions (CR 702.57a-b): `DuringYourUpkeep` + `MaxPerTurn(1)`
//!   on hand-revealed activated abilities.

use std::collections::{BTreeMap, BTreeSet};

use spellwake_engine::{
    activated::{
        ActivatedAbility, ActivatedAbilityId, ActivationRestriction, ExtraActivationCost,
        RevealCostTarget, SourceCost,
    },
    characteristics::{Color, SpellCostModifier, StaticAbilityId, StaticContinuousAbility},
    combat::CombatRules,
    effects::{EffectError, Program, SeedCard},
    game::{GameCommand, GameContext, GameError, GameId, GameInput, GameState},
    mana::{FloatingMana, ManaCost, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId},
    priority::{PriorityPhase, SeatId},
    program::{
        BodyTarget, CardTypeMask, ExecutableBody, Instruction, ObjectClause, ObjectColorFilter,
        ObjectFilter, ResolvingPlayer, ValueExpr,
    },
    setup::GameSeed,
    stack_window::WindowPhase,
    toolbox::{AdjustLifeSpec, ConditionExpr, PlayerSelector},
    turn::{Step, TurnStart},
};

#[path = "support/vocabulary.rs"]
mod synthetic_vocabulary;

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);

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
        "forecast-and-defiler-discounts".into(),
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

fn mana_cost(generic: i64, required: impl IntoIterator<Item = (ManaType, i64)>) -> ManaCost {
    ManaCost {
        generic: generic.into(),
        required: required
            .into_iter()
            .map(|(m, n)| (m, n.into()))
            .collect::<BTreeMap<_, _>>(),
    }
}

fn defiler_program(color: Color, mana_type: ManaType, life: u8) -> Program {
    let clause = ObjectClause {
        any_types: CardTypeMask::PERMANENT,
        color: ObjectColorFilter::has(color),
        ..ObjectClause::default()
    };
    let mut prog = Program::creature(
        Some(mana_cost(3, [(mana_type, 2)])),
        6.into(),
        6.into(),
        BTreeSet::new(),
    );
    prog.continuous = Some(Box::new(StaticContinuousAbility::CostModifier {
        id: StaticAbilityId(1),
        modifier: SpellCostModifier::OptionalPayLifeColorDiscount {
            filter: Box::new(ObjectFilter::from_clause(clause)),
            life,
            color: mana_type,
            only_reduce_color: None,
        },
    }));
    prog
}

fn colored_creature(cost: ManaCost) -> Program {
    Program::creature(Some(cost), 2.into(), 2.into(), BTreeSet::new())
}

fn gain_life_body(amount: i64) -> ExecutableBody {
    ExecutableBody::new(
        BodyTarget::None,
        vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
            PlayerSelector::Resolving(ResolvingPlayer::Controller),
            ValueExpr::literal(amount),
        )))],
    )
}

fn colored_instant(cost: ManaCost) -> Program {
    Program::instant(cost, gain_life_body(1))
}

fn start_at_step(
    seeds: Vec<SeedCard>,
    mana: Vec<FloatingMana>,
    life: i64,
    active: SeatId,
    step: Step,
) -> GameState {
    let battlefield_order: Vec<CardId> = seeds
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let mut game = GameState::initialize_scheduled(
        GameId(1),
        context(),
        GameSeed::with_uniform_life(
            vec![ALICE, BOB],
            active,
            seeds,
            battlefield_order,
            mana,
            life.into(),
            CombatRules::UnrestrictedFreeForAll,
            test_vocabulary(),
            std::sync::Arc::new(spellwake_contracts::names::NameRules::literal_names()),
        ),
        TurnStart { number: 2, step },
    )
    .expect("seed game")
    .into_state();
    for _ in 0..8 {
        match game.execution().window().phase() {
            WindowPhase::Priority(PriorityPhase::Ready { holder }) if holder == active => break,
            WindowPhase::Priority(PriorityPhase::RequiresChecks { candidate }) => {
                game = game
                    .advance(GameInput {
                        basis: game.basis().clone(),
                        actor: candidate,
                        command: GameCommand::Pass,
                    })
                    .expect("pass checks")
                    .into_state();
            }
            _ => break,
        }
    }
    game
}

fn obj(game: &GameState, card: u64) -> ObjectId {
    game.execution()
        .window()
        .cards()
        .current_identity(CardId(card))
        .expect("card identity")
}

fn life_of(game: &GameState, seat: SeatId) -> spellwake_contracts::RulesInteger {
    game.execution()
        .life_total(seat)
        .expect("seat life total")
        .clone()
}

fn try_advance(
    game: &GameState,
    actor: SeatId,
    command: GameCommand,
) -> Result<GameState, GameError> {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command,
    })
    .map(|c| c.into_state())
}

#[test]
fn optional_pay_life_color_discount_single_and_double_defiler_and_caps() {
    // 1. Single Defiler of Vigor: {G} creature with 0 mana succeeds, paying 2 life (20 -> 18).
    let seeds = vec![
        seed(
            1,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            defiler_program(Color::Green, ManaType::Green, 2),
        ),
        seed(
            2,
            ALICE,
            ObjectDestination::Hand,
            colored_creature(mana_cost(0, [(ManaType::Green, 1)])),
        ),
        seed(
            3,
            ALICE,
            ObjectDestination::Hand,
            colored_creature(mana_cost(0, [(ManaType::Green, 2)])),
        ),
    ];
    let game = start_at_step(seeds, vec![], 20, ALICE, Step::PrecombatMain);
    let spell_g = obj(&game, 2);
    let spell_gg = obj(&game, 3);

    // Casting {G}{G} with 0 mana and only 1 Defiler must fail (can only discount one {G}).
    let err = try_advance(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: spell_gg,
            payment: None,
        },
    )
    .expect_err("single Defiler cannot pay for two {G} pips");
    assert!(
        matches!(err, GameError::Effect(EffectError::InsufficientMana)),
        "expected InsufficientMana, got {err:?}"
    );

    // Casting {G} with 0 mana succeeds and deducts 2 life.
    let game = try_advance(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: spell_g,
            payment: None,
        },
    )
    .expect("cast {G} creature via Defiler 2-life discount");
    assert_eq!(life_of(&game, ALICE), 18.into());

    // 2. Two Defiler of Vigors: {G}{G} creature with 0 mana succeeds, paying 4 life (20 -> 16).
    let two_defiler_seeds = vec![
        seed(
            10,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            defiler_program(Color::Green, ManaType::Green, 2),
        ),
        seed(
            11,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            defiler_program(Color::Green, ManaType::Green, 2),
        ),
        seed(
            12,
            ALICE,
            ObjectDestination::Hand,
            colored_creature(mana_cost(0, [(ManaType::Green, 2)])),
        ),
    ];
    let game2 = start_at_step(two_defiler_seeds, vec![], 20, ALICE, Step::PrecombatMain);
    let spell_gg2 = obj(&game2, 12);
    let game2 = try_advance(
        &game2,
        ALICE,
        GameCommand::CastUntargeted {
            spell: spell_gg2,
            payment: None,
        },
    )
    .expect("cast {G}{G} creature with two Defilers");
    assert_eq!(life_of(&game2, ALICE), 16.into());

    // 3. Insufficient life (1 life < 2 life): cannot pay 2 life for {G}.
    let low_life_seeds = vec![
        seed(
            20,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            defiler_program(Color::Green, ManaType::Green, 2),
        ),
        seed(
            21,
            ALICE,
            ObjectDestination::Hand,
            colored_creature(mana_cost(0, [(ManaType::Green, 1)])),
        ),
    ];
    let low_life = start_at_step(low_life_seeds, vec![], 1, ALICE, Step::PrecombatMain);
    let spell_low = obj(&low_life, 21);
    let err = try_advance(
        &low_life,
        ALICE,
        GameCommand::CastUntargeted {
            spell: spell_low,
            payment: None,
        },
    )
    .expect_err("cannot pay 2 life at 1 life");
    assert!(
        matches!(err, GameError::Effect(EffectError::InvalidCastResource)),
        "expected InvalidCastResource, got {err:?}"
    );
}

#[test]
fn optional_pay_life_color_discount_explicit_payment_and_auto_generic_and_filters() {
    let base_seeds = || {
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                defiler_program(Color::Blue, ManaType::Blue, 2),
            ),
            seed(
                4,
                ALICE,
                ObjectDestination::Hand,
                colored_creature(mana_cost(1, [(ManaType::Blue, 1)])),
            ),
            seed(
                5,
                ALICE,
                ObjectDestination::Hand,
                colored_instant(mana_cost(0, [(ManaType::Blue, 1)])),
            ),
            seed(
                6,
                ALICE,
                ObjectDestination::Hand,
                colored_creature(mana_cost(0, [(ManaType::Red, 1)])),
            ),
            seed(
                7,
                ALICE,
                ObjectDestination::Hand,
                colored_creature(mana_cost(0, [(ManaType::Blue, 1)])),
            ),
        ]
    };

    // Non-permanent instant rejected
    let base = start_at_step(base_seeds(), vec![], 20, ALICE, Step::PrecombatMain);
    assert!(matches!(
        try_advance(
            &base,
            ALICE,
            GameCommand::CastUntargeted {
                spell: obj(&base, 5),
                payment: None,
            },
        ),
        Err(GameError::Effect(EffectError::InsufficientMana))
    ));

    // Wrong color creature rejected
    assert!(matches!(
        try_advance(
            &base,
            ALICE,
            GameCommand::CastUntargeted {
                spell: obj(&base, 6),
                payment: None,
            },
        ),
        Err(GameError::Effect(EffectError::InsufficientMana))
    ));

    // Explicit ManaPayment({C: 1}) for {1}{U} creature succeeds with 2 life paid
    let with_c = start_at_step(
        base_seeds(),
        vec![FloatingMana {
            player: ALICE,
            mana_type: ManaType::Colourless,
            amount: 1.into(),
        }],
        20,
        ALICE,
        Step::PrecombatMain,
    );
    let after_explicit = try_advance(
        &with_c,
        ALICE,
        GameCommand::CastUntargeted {
            spell: obj(&with_c, 4),
            payment: Some(ManaPayment {
                spend: vec![ManaSpend {
                    mana_type: ManaType::Colourless,
                    amount: 1.into(),
                }],
                from_lots: BTreeMap::new(),
            }),
        },
    )
    .expect("cast {1}{U} with explicit {C} + 2 life");
    assert_eq!(life_of(&after_explicit, ALICE), 18.into());

    // Explicit ManaPayment({U: 1}) for {1}{U} creature spends {U} on {1} and pays 2 life for {U}
    let with_u = start_at_step(
        base_seeds(),
        vec![FloatingMana {
            player: ALICE,
            mana_type: ManaType::Blue,
            amount: 1.into(),
        }],
        20,
        ALICE,
        Step::PrecombatMain,
    );
    let after_u_for_generic = try_advance(
        &with_u,
        ALICE,
        GameCommand::CastUntargeted {
            spell: obj(&with_u, 4),
            payment: Some(ManaPayment {
                spend: vec![ManaSpend {
                    mana_type: ManaType::Blue,
                    amount: 1.into(),
                }],
                from_lots: BTreeMap::new(),
            }),
        },
    )
    .expect("cast {1}{U} with {U} in pool + 2 life");
    assert_eq!(life_of(&after_u_for_generic, ALICE), 18.into());

    // Auto-pay with {U} in pool for {U} creature spends {U} and does NOT pay life
    let after_full_mana = try_advance(
        &with_u,
        ALICE,
        GameCommand::CastUntargeted {
            spell: obj(&with_u, 7),
            payment: None,
        },
    )
    .expect("cast {U} with {U} in pool without paying life");
    assert_eq!(life_of(&after_full_mana, ALICE), 20.into());
}

#[test]
fn forecast_restrictions_enforce_controller_upkeep_and_once_each_turn() {
    let mut forecast_card = Program::creature(
        Some(mana_cost(1, [(ManaType::White, 1)])),
        1.into(),
        1.into(),
        BTreeSet::new(),
    );
    let ability_id = ActivatedAbilityId(1000);
    forecast_card.activated.push(ActivatedAbility {
        id: ability_id,
        source_cost: SourceCost::None,
        mana_cost: ManaCost::free(),
        body: gain_life_body(1),
    });
    forecast_card.activation_tables.extra_costs.insert(
        ability_id,
        vec![ExtraActivationCost::RevealSource(
            RevealCostTarget::SourceFromHand,
        )],
    );
    forecast_card.activation_tables.restrictions.insert(
        ability_id,
        ActivationRestriction::All(vec![
            ActivationRestriction::condition(ConditionExpr::during_own_step(Step::Upkeep)),
            ActivationRestriction::once_each_turn(),
        ]),
    );

    // 1. PrecombatMain: cannot activate Forecast.
    let main_game = start_at_step(
        vec![seed(
            1,
            ALICE,
            ObjectDestination::Hand,
            forecast_card.clone(),
        )],
        vec![],
        20,
        ALICE,
        Step::PrecombatMain,
    );
    assert!(matches!(
        try_advance(
            &main_game,
            ALICE,
            GameCommand::ActivateUntargetedAbility {
                source: obj(&main_game, 1),
                ability: ability_id,
                payment: None,
            },
        ),
        Err(GameError::Effect(EffectError::ActivationConditionNotMet))
    ));

    // 2. Controller's Upkeep: first activation succeeds, second activation in same turn fails.
    let upkeep_game = start_at_step(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, forecast_card),
            seed(
                2,
                ALICE,
                ObjectDestination::LibraryTop,
                colored_creature(ManaCost::free()),
            ),
            seed(
                3,
                ALICE,
                ObjectDestination::LibraryTop,
                colored_creature(ManaCost::free()),
            ),
        ],
        vec![],
        20,
        ALICE,
        Step::Upkeep,
    );
    let source = obj(&upkeep_game, 1);
    let after_first = try_advance(
        &upkeep_game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source,
            ability: ability_id,
            payment: None,
        },
    )
    .expect("first Forecast activation during own upkeep succeeds");

    assert!(matches!(
        try_advance(
            &after_first,
            ALICE,
            GameCommand::ActivateUntargetedAbility {
                source: obj(&after_first, 1),
                ability: ability_id,
                payment: None,
            },
        ),
        Err(GameError::Effect(EffectError::ActivationConditionNotMet))
    ));
}
