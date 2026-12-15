//! Regression tests for Stage 3 cluster `01_mana_ability_uses_stack`:
//! - CR 605.1a / 605.3b: Activated mana abilities compiled into `Program.activated`
//!   (storage lands, charge-counter lands, tap-artifact costs, repeat-loop X mana,
//!   conditional mana) resolve immediately without using the stack.
//! - CR 605.1b / 605.4a: Triggered mana abilities (`PermanentTappedForMana`,
//!   `ArtifactTappedForMana`, `AbilityActivated { ManaAbility }`) resolve immediately
//!   without using the stack, and single-color `TriggerProducedMana` auto-resolves
//!   without pausing for a color choice.
//! - CR 702.61a: Activated mana abilities in `Program.activated` may still be activated
//!   while a spell with split second is on the stack.

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU8;

use spellwake_contracts::RulesInteger;
use spellwake_engine::{
    activated::{
        ActivatedAbility, ActivatedAbilityId, ActivationOrigin, CounterCostDelta, SourceCost,
        TapCostCount, TapCostFilter,
    },
    characteristics::KeywordAbility,
    combat::CombatRules,
    effects::{CounterKind, DecisionReply, Program, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    mana::{
        FloatingMana, ManaAbility, ManaAbilityId, ManaAbilityRef, ManaCost, ManaOutput,
        ManaPayment, ManaSpend, ManaType,
    },
    object_identity::{CardId, ObjectDestination, ObjectId},
    priority::{PriorityPhase, SeatId},
    program::{
        BodyTarget, EffectManaYield, EventValueKind, ExecutableBody, Instruction, ObjectFilter,
        PlayerRelation, PlayerTriggerAction, RepeatLoopSpec, ResolvingPlayer, TriggerEvent,
        TriggerGrouping, TriggerSpec, TriggeredAbility, TriggeredAbilityId, ValueExpr,
    },
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    toolbox::{
        CounterOp, MutateObjectSpec, MutatePlayerSpec, ObjectMutation, ObjectQuery, PlayerMutation,
        PlayerSelector,
    },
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
        "mana-stack-bypass".into(),
        test_vocabulary().id(),
        spellwake_contracts::names::NameRules::literal_names().id(),
    )
    .unwrap()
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
    GameState::initialize(GameId(901), context(), seed)
        .unwrap()
        .into_state()
}

fn object_of(game: &GameState, card: u64) -> ObjectId {
    game.execution()
        .window()
        .cards()
        .current_identity(CardId(card))
        .expect("card object present")
}

fn submit(game: &GameState, actor: SeatId, command: GameCommand) -> GameState {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command,
    })
    .expect("command accepted")
    .into_state()
}

fn reply(game: &GameState, actor: SeatId, choice: DecisionReply) -> GameState {
    let decision = game.pending_decision().expect("pending decision").id();
    submit(game, actor, GameCommand::Reply { decision, choice })
}

fn pool_amount(game: &GameState, seat: SeatId, kind: ManaType) -> RulesInteger {
    game.execution().mana(seat, kind)
}

fn priority_holder(game: &GameState) -> SeatId {
    let WindowPhase::Priority(PriorityPhase::Ready { holder }) = game.execution().window().phase()
    else {
        panic!("expected ready priority");
    };
    holder
}

fn add_mana_instruction(yield_kind: EffectManaYield) -> Instruction {
    Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
        PlayerSelector::Resolving(ResolvingPlayer::Controller),
        PlayerMutation::AddMana(yield_kind),
    )))
}

fn fixed_mana(kind: ManaType, amount: i64) -> EffectManaYield {
    EffectManaYield::Fixed(BTreeMap::from([(kind, amount.into())]))
}

fn wubrg_set() -> BTreeSet<ManaType> {
    BTreeSet::from([
        ManaType::White,
        ManaType::Blue,
        ManaType::Black,
        ManaType::Red,
        ManaType::Green,
    ])
}

fn add_self_counters_ability(id: u64, kind: CounterKind, amount: i64) -> ActivatedAbility {
    ActivatedAbility {
        id: ActivatedAbilityId(id),
        mana_cost: ManaCost::free(),
        source_cost: SourceCost::None,
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::Source,
                ObjectMutation::Counters(CounterOp::Add {
                    kind,
                    amount: ValueExpr::literal(amount),
                }),
            )))],
        ),
    }
}

fn resolve_top_stack(game: GameState) -> GameState {
    let game = submit(&game, A, GameCommand::Pass);
    submit(&game, B, GameCommand::Pass)
}

#[test]
fn activated_mana_ability_repeat_loop_and_triggered_mana_ability_bypass_stack() {
    // Axebane Guardian pattern: Creature with `{T}: RepeatLoop(2, AddMana(Choice WUBRG, 1))`
    // compiled into `Program.activated`, alongside Leyline of Abundance pattern:
    // `Whenever you tap a creature for mana, add an additional {G}`.
    let mut creature_prog = Program::creature(None, 0.into(), 3.into(), BTreeSet::new())
        .with_printed_keywords([KeywordAbility::Haste]);
    creature_prog.activated.push(ActivatedAbility {
        id: ActivatedAbilityId(1000),
        mana_cost: ManaCost::free(),
        source_cost: SourceCost::Tap,
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::RepeatLoop(Box::new(RepeatLoopSpec::counted(
                ValueExpr::literal(2),
                ExecutableBody::new(
                    BodyTarget::None,
                    vec![add_mana_instruction(EffectManaYield::Choice {
                        colors: wubrg_set(),
                        amount: ValueExpr::literal(1),
                    })],
                ),
            )))],
        ),
    });

    let mut leyline_prog = Program::enchantment(None);
    leyline_prog.triggered.push(TriggeredAbility {
        id: TriggeredAbilityId(1000),
        condition: TriggerSpec::new(TriggerEvent::PlayerAction {
            player: PlayerRelation::Controller,
            action: PlayerTriggerAction::PermanentTappedForMana(ObjectFilter::creature()),
        }),
        grouping: TriggerGrouping::EachOccurrence,
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![add_mana_instruction(fixed_mana(ManaType::Green, 1))],
        ),
    });

    let game = setup(
        vec![
            SeedCard {
                card: CardId(1),
                owner: A,
                destination: ObjectDestination::Battlefield { controller: A },
                program: creature_prog,
            },
            SeedCard {
                card: CardId(2),
                owner: A,
                destination: ObjectDestination::Battlefield { controller: A },
                program: leyline_prog,
            },
        ],
        vec![],
    );

    let guardian = object_of(&game, 1);

    // Activate `{T}` mana ability: must NOT put anything on the stack, and pauses for first color.
    let game = submit(
        &game,
        A,
        GameCommand::ActivateUntargetedAbility {
            source: guardian,
            ability: ActivatedAbilityId(1000),
            payment: None,
        },
    );
    assert!(
        game.execution().window().entries().is_empty(),
        "CR 605.1a: activated mana ability must not use the stack"
    );
    assert!(matches!(
        game.pending_decision().map(|p| p.frame()),
        Some(RuleFrame::ResolutionManaColor(_))
    ));

    // Choose Blue for first mana; still no stack entries, pauses for second color.
    let game = reply(&game, A, DecisionReply::ManaColor(ManaType::Blue));
    assert!(game.execution().window().entries().is_empty());
    assert!(matches!(
        game.pending_decision().map(|p| p.frame()),
        Some(RuleFrame::ResolutionManaColor(_))
    ));

    // Choose Red for second mana; activated mana ability finishes, emits PermanentTappedForMana,
    // and Leyline's CR 605.1b triggered mana ability resolves IMMEDIATELY without using the stack!
    let game = reply(&game, A, DecisionReply::ManaColor(ManaType::Red));
    assert!(
        game.execution().window().entries().is_empty(),
        "CR 605.1b / 605.4a: triggered mana ability must not use the stack"
    );
    assert!(game.pending_decision().is_none());
    assert_eq!(pool_amount(&game, A, ManaType::Blue), 1.into());
    assert_eq!(pool_amount(&game, A, ManaType::Red), 1.into());
    assert_eq!(pool_amount(&game, A, ManaType::Green), 1.into());
    assert_eq!(priority_holder(&game), A);
}

#[test]
fn storage_land_split_mana_ability_resolves_without_stack() {
    // Saltcrusted Steppe / Dreadship Reef / Calciform Pools pattern:
    // `{1}, Remove X storage counters from this land: Add X mana in any combination of {G} and/or {W}.`
    let mut steppe_prog = Program::land(BTreeSet::new(), vec![]);
    steppe_prog
        .activated
        .push(add_self_counters_ability(1000, CounterKind::Storage, 3));
    steppe_prog.activated.push(ActivatedAbility {
        id: ActivatedAbilityId(1001),
        mana_cost: ManaCost::generic(1.into()),
        source_cost: SourceCost::Counter {
            kind: CounterKind::Storage,
            delta: CounterCostDelta::RemoveX,
            tap_source: false,
            sacrifice_source: false,
        },
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![add_mana_instruction(EffectManaYield::Split {
                first: ManaType::Green,
                second: ManaType::White,
                amount: ValueExpr::chosen_x(),
            })],
        ),
    });

    let game = setup(
        vec![SeedCard {
            card: CardId(1),
            owner: A,
            destination: ObjectDestination::Battlefield { controller: A },
            program: steppe_prog,
        }],
        vec![FloatingMana {
            player: A,
            mana_type: ManaType::Colourless,
            amount: 1.into(),
        }],
    );

    let steppe = object_of(&game, 1);
    // Seed 3 storage counters onto the land.
    let game = submit(
        &game,
        A,
        GameCommand::ActivateUntargetedAbility {
            source: steppe,
            ability: ActivatedAbilityId(1000),
            payment: None,
        },
    );
    let game = resolve_top_stack(game);
    assert_eq!(
        game.execution()
            .counters_of_kind(steppe, CounterKind::Storage),
        3.into()
    );

    // Now activate the storage-counter mana ability with X = 3.
    let payment = ManaPayment {
        from_lots: BTreeMap::new(),
        spend: vec![ManaSpend {
            mana_type: ManaType::Colourless,
            amount: 1.into(),
        }],
    };
    let game = submit(
        &game,
        A,
        GameCommand::ActivateWithRestrictedMana {
            source: steppe,
            ability: ActivatedAbilityId(1001),
            granting_effect: None,
            origin: ActivationOrigin::Untargeted,
            chosen_x: Some(3.into()),
            payment: Some(payment),
            restricted_mana: vec![],
        },
    );

    assert!(
        game.execution().window().entries().is_empty(),
        "CR 605.1a: storage land split mana ability must not use the stack"
    );
    assert!(matches!(
        game.pending_decision().map(|p| p.frame()),
        Some(RuleFrame::ResolutionManaColor(_))
    ));

    // Split 3 mana as 2 Green and 1 White.
    let game = reply(&game, A, DecisionReply::SplitMana(2.into()));
    assert!(game.execution().window().entries().is_empty());
    assert!(game.pending_decision().is_none());
    assert_eq!(pool_amount(&game, A, ManaType::Green), 2.into());
    assert_eq!(pool_amount(&game, A, ManaType::White), 1.into());
    assert_eq!(pool_amount(&game, A, ManaType::Colourless), 0.into());
}

#[test]
fn storage_land_counted_mana_ability_resolves_without_stack() {
    // Subterranean Hangar / Fountain of Cho / Mage-Ring Network pattern:
    // `{T}, Remove any number of storage counters from this land: Add {B} for each storage counter removed this way.`
    let mut hangar_prog = Program::land(BTreeSet::new(), vec![]);
    hangar_prog
        .activated
        .push(add_self_counters_ability(1000, CounterKind::Storage, 4));
    hangar_prog.activated.push(ActivatedAbility {
        id: ActivatedAbilityId(1001),
        mana_cost: ManaCost::free(),
        source_cost: SourceCost::Counter {
            kind: CounterKind::Storage,
            delta: CounterCostDelta::RemoveX,
            tap_source: true,
            sacrifice_source: false,
        },
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![add_mana_instruction(EffectManaYield::Counted {
                kind: ManaType::Black,
                amount: ValueExpr::EventValue(EventValueKind::PaidNamedCounters),
            })],
        ),
    });

    let game = setup(
        vec![SeedCard {
            card: CardId(1),
            owner: A,
            destination: ObjectDestination::Battlefield { controller: A },
            program: hangar_prog,
        }],
        vec![],
    );

    let hangar = object_of(&game, 1);
    let game = submit(
        &game,
        A,
        GameCommand::ActivateUntargetedAbility {
            source: hangar,
            ability: ActivatedAbilityId(1000),
            payment: None,
        },
    );
    let game = resolve_top_stack(game);

    let game = submit(
        &game,
        A,
        GameCommand::ActivateWithRestrictedMana {
            source: hangar,
            ability: ActivatedAbilityId(1001),
            granting_effect: None,
            origin: ActivationOrigin::Untargeted,
            chosen_x: Some(3.into()),
            payment: None,
            restricted_mana: vec![],
        },
    );

    assert!(
        game.execution().window().entries().is_empty(),
        "CR 605.1a: storage land counted mana ability must not use the stack"
    );
    assert!(game.pending_decision().is_none());
    assert_eq!(pool_amount(&game, A, ManaType::Black), 3.into());
    assert_eq!(
        game.execution()
            .counters_of_kind(hangar, CounterKind::Storage),
        1.into()
    );
}

#[test]
fn vivid_land_charge_counter_mana_ability_resolves_without_stack() {
    // Vivid Marsh / Vivid Creek pattern:
    // `{T}, Remove a charge counter from this land: Add one mana of any color.`
    let mut vivid_prog = Program::land(BTreeSet::new(), vec![]);
    vivid_prog
        .activated
        .push(add_self_counters_ability(999, CounterKind::Charge, 2));
    vivid_prog.activated.push(ActivatedAbility {
        id: ActivatedAbilityId(1000),
        mana_cost: ManaCost::free(),
        source_cost: SourceCost::Counter {
            kind: CounterKind::Charge,
            delta: CounterCostDelta::Remove(NonZeroU8::new(1).unwrap()),
            tap_source: true,
            sacrifice_source: false,
        },
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![add_mana_instruction(EffectManaYield::Choice {
                colors: wubrg_set(),
                amount: ValueExpr::literal(1),
            })],
        ),
    });

    let game = setup(
        vec![SeedCard {
            card: CardId(1),
            owner: A,
            destination: ObjectDestination::Battlefield { controller: A },
            program: vivid_prog,
        }],
        vec![],
    );

    let vivid = object_of(&game, 1);
    let game = submit(
        &game,
        A,
        GameCommand::ActivateUntargetedAbility {
            source: vivid,
            ability: ActivatedAbilityId(999),
            payment: None,
        },
    );
    let game = resolve_top_stack(game);

    let game = submit(
        &game,
        A,
        GameCommand::ActivateUntargetedAbility {
            source: vivid,
            ability: ActivatedAbilityId(1000),
            payment: None,
        },
    );
    assert!(game.execution().window().entries().is_empty());
    assert!(matches!(
        game.pending_decision().map(|p| p.frame()),
        Some(RuleFrame::ResolutionManaColor(_))
    ));

    let game = reply(&game, A, DecisionReply::ManaColor(ManaType::White));
    assert!(game.execution().window().entries().is_empty());
    assert!(game.pending_decision().is_none());
    assert_eq!(pool_amount(&game, A, ManaType::White), 1.into());
    assert_eq!(
        game.execution()
            .counters_of_kind(vivid, CounterKind::Charge),
        1.into()
    );
}

#[test]
fn tap_permanent_cost_mana_ability_resolves_without_stack() {
    // Meria, Scholar of Antiquity pattern:
    // `Tap an untapped artifact you control: Add {G}.`
    let mut meria_prog = Program::creature(None, 3.into(), 3.into(), BTreeSet::new());
    meria_prog.activated.push(ActivatedAbility {
        id: ActivatedAbilityId(1000),
        mana_cost: ManaCost::free(),
        source_cost: SourceCost::TapPermanents {
            filter: TapCostFilter::Artifact,
            count: TapCostCount::Fixed(NonZeroU8::new(1).unwrap()),
            tap_source: false,
            exclude_source: false,
        },
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![add_mana_instruction(fixed_mana(ManaType::Green, 1))],
        ),
    });

    let artifact_prog = Program::artifact(None, vec![]);

    let game = setup(
        vec![
            SeedCard {
                card: CardId(1),
                owner: A,
                destination: ObjectDestination::Battlefield { controller: A },
                program: meria_prog,
            },
            SeedCard {
                card: CardId(2),
                owner: A,
                destination: ObjectDestination::Battlefield { controller: A },
                program: artifact_prog,
            },
        ],
        vec![],
    );

    let meria = object_of(&game, 1);
    let artifact = object_of(&game, 2);

    let game = submit(
        &game,
        A,
        GameCommand::ActivateWithCostObjects {
            source: meria,
            ability: ActivatedAbilityId(1000),
            granting_effect: None,
            target: None,
            objects: vec![artifact],
            payment: None,
        },
    );
    assert!(
        game.execution().window().entries().is_empty(),
        "CR 605.1a: tap-artifact mana ability must not use the stack"
    );
    assert!(game.pending_decision().is_none());
    assert_eq!(pool_amount(&game, A, ManaType::Green), 1.into());
    assert_eq!(
        game.execution()
            .window()
            .cards()
            .get(artifact)
            .unwrap()
            .tapped(),
        Some(true)
    );
}

#[test]
fn triggered_mana_ability_single_color_auto_resolves_without_stack() {
    // Gauntlet of Power pattern:
    // `Whenever a land is tapped for mana, add an additional one mana of that type.`
    let forest_prog = Program::land(
        BTreeSet::new(),
        vec![ManaAbility {
            id: ManaAbilityId(1),
            output: ManaOutput::Fixed(BTreeMap::from([(ManaType::Green, 1.into())])),
        }],
    );

    let mut gauntlet_prog = Program::artifact(None, vec![]);
    gauntlet_prog.triggered.push(TriggeredAbility {
        id: TriggeredAbilityId(1000),
        condition: TriggerSpec::new(TriggerEvent::PlayerAction {
            player: PlayerRelation::Controller,
            action: PlayerTriggerAction::PermanentTappedForMana(ObjectFilter::land()),
        }),
        grouping: TriggerGrouping::EachOccurrence,
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![add_mana_instruction(EffectManaYield::TriggerProducedMana {
                amount: ValueExpr::literal(1),
            })],
        ),
    });

    let game = setup(
        vec![
            SeedCard {
                card: CardId(1),
                owner: A,
                destination: ObjectDestination::Battlefield { controller: A },
                program: forest_prog,
            },
            SeedCard {
                card: CardId(2),
                owner: A,
                destination: ObjectDestination::Battlefield { controller: A },
                program: gauntlet_prog,
            },
        ],
        vec![],
    );

    let forest = object_of(&game, 1);
    let game = submit(
        &game,
        A,
        GameCommand::ActivateMana {
            source: forest,
            ability: ManaAbilityRef::Printed(ManaAbilityId(1)),
        },
    );

    // Must resolve immediately without using the stack AND without pausing for a color choice!
    assert!(
        game.execution().window().entries().is_empty(),
        "CR 605.1b / 605.4a: triggered mana ability must not use the stack"
    );
    assert!(
        game.pending_decision().is_none(),
        "single-color TriggerProducedMana must not pause for a color choice"
    );
    assert_eq!(pool_amount(&game, A, ManaType::Green), 2.into());
}

#[test]
fn targeted_mana_producing_ability_still_uses_stack() {
    // CR 605.1a negative test: an activated ability that requires a target is NOT a mana ability
    // even if it adds mana (e.g., Deathrite Shaman).
    let mut shaman_prog = Program::creature(None, 1.into(), 2.into(), BTreeSet::new())
        .with_printed_keywords([KeywordAbility::Haste]);
    shaman_prog.activated.push(ActivatedAbility {
        id: ActivatedAbilityId(1000),
        mana_cost: ManaCost::free(),
        source_cost: SourceCost::Tap,
        body: ExecutableBody::new(
            BodyTarget::Player {
                opponents_only: false,
            },
            vec![Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                PlayerSelector::Resolving(ResolvingPlayer::TargetPlayer),
                PlayerMutation::AddMana(fixed_mana(ManaType::Green, 1)),
            )))],
        ),
    });

    let game = setup(
        vec![SeedCard {
            card: CardId(1),
            owner: A,
            destination: ObjectDestination::Battlefield { controller: A },
            program: shaman_prog,
        }],
        vec![],
    );

    let shaman = object_of(&game, 1);
    let game = submit(
        &game,
        A,
        GameCommand::ActivateAbility {
            source: shaman,
            ability: ActivatedAbilityId(1000),
            target: TargetRef::Player(A),
            payment: None,
        },
    );

    assert_eq!(
        game.execution().window().entries().len(),
        1,
        "CR 605.1a: targeted ability that adds mana MUST use the stack"
    );
    assert_eq!(pool_amount(&game, A, ManaType::Green), 0.into());
}

#[test]
fn activated_mana_ability_bypasses_split_second() {
    // CR 702.61a: Players CAN still activate mana abilities while a spell with split second
    // is on the stack, including activated mana abilities in `Program.activated`.
    let split_second_spell = Program::instant(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::None,
            vec![add_mana_instruction(fixed_mana(ManaType::Colourless, 1))],
        ),
    )
    .with_printed_keywords([KeywordAbility::SplitSecond]);

    let mana_source_prog = Program::artifact(
        None,
        vec![ActivatedAbility {
            id: ActivatedAbilityId(1000),
            mana_cost: ManaCost::free(),
            source_cost: SourceCost::Tap,
            body: ExecutableBody::new(
                BodyTarget::None,
                vec![add_mana_instruction(fixed_mana(ManaType::Blue, 2))],
            ),
        }],
    );

    let game = setup(
        vec![
            SeedCard {
                card: CardId(1),
                owner: A,
                destination: ObjectDestination::Hand,
                program: split_second_spell,
            },
            SeedCard {
                card: CardId(2),
                owner: A,
                destination: ObjectDestination::Battlefield { controller: A },
                program: mana_source_prog,
            },
        ],
        vec![],
    );

    let spell = object_of(&game, 1);
    let source = object_of(&game, 2);

    // Cast the split-second spell onto the stack.
    let game = submit(
        &game,
        A,
        GameCommand::CastUntargeted {
            spell,
            payment: None,
        },
    );
    assert_eq!(game.execution().window().entries().len(), 1);

    // Activate the artifact's mana ability while the split-second spell is on the stack!
    let game = submit(
        &game,
        A,
        GameCommand::ActivateUntargetedAbility {
            source,
            ability: ActivatedAbilityId(1000),
            payment: None,
        },
    );
    assert_eq!(
        game.execution().window().entries().len(),
        1,
        "mana ability resolves immediately leaving only the split-second spell on the stack"
    );
    assert_eq!(pool_amount(&game, A, ManaType::Blue), 2.into());
}
