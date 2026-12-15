//! Regression tests for Stage 3 cluster `02_impulse_next_turn_expiry`:
//! - Impulse-exile play permissions with "until the end of your next turn"
//!   (`ImpulsePlayDuration::UntilEndOfNextTurn` / `ResolvedDuration::ThroughControllerNextTurn`)
//!   must remain active through the controller's next turn and expire at the end of that turn
//!   (CR 514.2), rather than expiring at the start of the controller's next turn.
//! - Covers spell-body impulse draw (Escape to the Wilds, Crossover Collaboration, Lidless Gaze),
//!   triggered impulse draw (Thor, Hugs, Clockwork Percussionist, Showdown of the Skalds),
//!   opponent-turn grants (Hurl Through Hell, You Find Some Prisoners), multiplayer turn cycles,
//!   `DuringNextTurn`, and `UntilControllerNextTurn`.

use std::collections::BTreeSet;

use spellwake_engine::{
    combat::{CombatDecision, CombatRules},
    effects::{DecisionReply, Program, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    mana::{FloatingMana, ManaCost, ManaPayment, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{
        BodyTarget, ExecutableBody, ImpulsePlayDuration, Instruction, ObjectFilter,
        ResolvingPlayer, TriggerGrouping, TriggerSpec, TriggeredAbility, TriggeredAbilityId,
        ValueExpr,
    },
    setup::GameSeed,
    stack_window::WindowPhase,
    toolbox::{
        ApplyContinuousSpec, BindingId, ObjectQuery, PlayerSelector, QuerySlice, QueryZone,
        ZoneDest, ZoneOpSpec,
    },
    turn::{Step, TurnStart},
};

#[path = "support/vocabulary.rs"]
mod synthetic_vocabulary;

const A: SeatId = SeatId(0);
const B: SeatId = SeatId(1);
const C: SeatId = SeatId(2);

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
        "impulse-next-turn-expiry".into(),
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

fn plain_land() -> Program {
    Program::land(BTreeSet::new(), Vec::new())
}

fn setup_players(players: Vec<SeatId>, cards: Vec<SeedCard>, mana: Vec<FloatingMana>) -> GameState {
    let initial_battlefield_order = cards
        .iter()
        .filter(|card| matches!(card.destination, ObjectDestination::Battlefield { .. }))
        .map(|card| card.card)
        .collect();
    let seed = GameSeed::with_uniform_life(
        players,
        A,
        cards,
        initial_battlefield_order,
        mana,
        20.into(),
        CombatRules::UnrestrictedFreeForAll,
        test_vocabulary(),
        std::sync::Arc::new(spellwake_contracts::names::NameRules::literal_names()),
    );
    GameState::initialize_scheduled(GameId(902), context(), seed, TurnStart::default())
        .unwrap()
        .into_state()
}

fn setup(cards: Vec<SeedCard>, mana: Vec<FloatingMana>) -> GameState {
    setup_players(vec![A, B], cards, mana)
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
        command: command.clone(),
    })
    .unwrap_or_else(|err| panic!("command {command:?} by {actor:?} failed: {err:?}"))
    .into_state()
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
            other => panic!("unexpected decision while advancing turns: {other:?}"),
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

fn advance_until(mut game: GameState, target_turn: u64, target_step: Step) -> GameState {
    for _ in 0..400 {
        let pos = game.turn().expect("turn active").position();
        if pos.number == target_turn && pos.step == target_step && game.pending_decision().is_none()
        {
            return game;
        }
        game = step_forward(&game);
    }
    panic!(
        "did not reach turn {target_turn} step {target_step:?}; stuck at {:?}",
        game.turn().map(|turn| turn.position())
    );
}

fn impulse_exile_instructions(
    count: i64,
    impulse_duration: ImpulsePlayDuration,
    any_color: bool,
) -> Vec<Instruction> {
    let mut exile_spec = ZoneOpSpec::move_all(
        ObjectQuery::ZoneScan {
            zone: QueryZone::Library(Box::new(PlayerSelector::Resolving(
                ResolvingPlayer::Controller,
            ))),
            filter: Box::new(ObjectFilter::any()),
            slice: QuerySlice::Top(Box::new(ValueExpr::literal(count))),
        },
        ZoneDest::exile(),
    );
    exile_spec.bind_moved = Some(BindingId(0));
    vec![
        Instruction::ZoneOp(Box::new(exile_spec)),
        Instruction::ApplyContinuous(Box::new(ApplyContinuousSpec::impulse_play_permission(
            ObjectQuery::Bound(BindingId(0)),
            PlayerSelector::Resolving(ResolvingPlayer::Controller),
            impulse_duration,
            false,
            false,
            any_color,
        ))),
    ]
}

fn filler_libraries(players: &[SeatId], start_card_id: u64) -> Vec<SeedCard> {
    let mut cards = Vec::new();
    let mut next_id = start_card_id;
    for &player in players {
        for _ in 0..10 {
            cards.push(seed(
                next_id,
                player,
                ObjectDestination::LibraryBottom,
                plain_land(),
            ));
            next_id += 1;
        }
    }
    cards
}

#[test]
fn spell_body_until_end_of_next_turn_lasts_through_turn_3_and_expires_after() {
    let spell = Program::sorcery(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::None,
            impulse_exile_instructions(3, ImpulsePlayDuration::UntilEndOfNextTurn, true),
        ),
    );
    let exiled_spell = Program::creature(
        Some(ManaCost::one(ManaType::Blue)),
        1.into(),
        1.into(),
        BTreeSet::new(),
    );
    let mut cards = vec![
        seed(1, A, ObjectDestination::Hand, spell),
        // Seeded first -> on top of library (LibraryBottom appends to bottom).
        seed(4, A, ObjectDestination::LibraryBottom, plain_land()),
        seed(3, A, ObjectDestination::LibraryBottom, exiled_spell),
        seed(2, A, ObjectDestination::LibraryBottom, plain_land()),
    ];
    cards.extend(filler_libraries(&[A, B], 100));

    let mut game = setup(cards, Vec::new());
    game = advance_until(game, 1, Step::PrecombatMain);

    let spell_obj = object_of(&game, 1);
    game = submit(
        &game,
        A,
        GameCommand::CastUntargeted {
            spell: spell_obj,
            payment: Some(ManaPayment::default()),
        },
    );
    // Both players pass to resolve the sorcery.
    game = step_forward(&game);
    game = step_forward(&game);

    let land_a = object_of(&game, 4);
    let spell_b = object_of(&game, 3);
    let unplayed_land = object_of(&game, 2);
    assert_eq!(
        game.execution()
            .window()
            .cards()
            .get(land_a)
            .unwrap()
            .zone(),
        ObjectZone::Exile
    );
    assert_eq!(
        game.execution()
            .window()
            .cards()
            .get(spell_b)
            .unwrap()
            .zone(),
        ObjectZone::Exile
    );
    assert_eq!(
        game.execution()
            .window()
            .cards()
            .get(unplayed_land)
            .unwrap()
            .zone(),
        ObjectZone::Exile
    );

    // Turn 1 (Alice): playable with flexible mana.
    assert!(game.execution().may_play_from_exile(land_a, A));
    assert!(game.execution().may_play_from_exile(spell_b, A));
    assert!(game.execution().may_play_from_exile(unplayed_land, A));
    assert_eq!(
        game.execution().flexible_exile_mana(spell_b, A),
        Some(false)
    );

    // Turn 2 (Bob): still playable by Alice.
    game = advance_until(game, 2, Step::PrecombatMain);
    assert!(game.execution().may_play_from_exile(land_a, A));
    assert!(game.execution().may_play_from_exile(spell_b, A));
    assert!(game.execution().may_play_from_exile(unplayed_land, A));
    assert_eq!(
        game.execution().flexible_exile_mana(spell_b, A),
        Some(false)
    );

    // Turn 3 (Alice's next turn): MUST still be playable!
    game = advance_until(game, 3, Step::PrecombatMain);
    assert!(
        game.execution().may_play_from_exile(land_a, A),
        "exiled land must remain playable on controller's next turn (Turn 3)"
    );
    assert!(
        game.execution().may_play_from_exile(spell_b, A),
        "exiled spell must remain playable on controller's next turn (Turn 3)"
    );
    assert_eq!(
        game.execution().flexible_exile_mana(spell_b, A),
        Some(false),
        "any-color mana permission must persist through Turn 3"
    );

    // Actually play the exiled land on Turn 3.
    game = submit(&game, A, GameCommand::PlayLand { land: land_a });
    assert_eq!(
        game.execution()
            .window()
            .cards()
            .get(object_of(&game, 4))
            .unwrap()
            .zone(),
        ObjectZone::Battlefield
    );

    // Still playable during Turn 3's End Step.
    game = advance_until(game, 3, Step::End);
    assert!(
        game.execution().may_play_from_exile(unplayed_land, A),
        "exiled card must remain playable during Turn 3 End Step"
    );

    // Turn 4 (Bob's turn): permission MUST have expired at the end of Turn 3.
    game = advance_until(game, 4, Step::PrecombatMain);
    assert!(
        !game.execution().may_play_from_exile(unplayed_land, A),
        "exiled card permission must expire after Turn 3 ends"
    );
    assert!(
        !game.execution().may_play_from_exile(spell_b, A),
        "unplayed exiled spell permission must expire after Turn 3 ends"
    );
}

#[test]
fn etb_triggered_until_end_of_next_turn_lasts_through_turn_3() {
    let mut creature =
        Program::creature(Some(ManaCost::free()), 2.into(), 2.into(), BTreeSet::new());
    creature.triggered.push(TriggeredAbility {
        id: TriggeredAbilityId(1000),
        condition: TriggerSpec::self_enters(),
        grouping: TriggerGrouping::EachOccurrence,
        body: ExecutableBody::new(
            BodyTarget::None,
            impulse_exile_instructions(2, ImpulsePlayDuration::UntilEndOfNextTurn, false),
        ),
    });

    let mut cards = vec![
        seed(1, A, ObjectDestination::Hand, creature),
        seed(3, A, ObjectDestination::LibraryBottom, plain_land()),
        seed(2, A, ObjectDestination::LibraryBottom, plain_land()),
    ];
    cards.extend(filler_libraries(&[A, B], 100));

    let mut game = setup(cards, Vec::new());
    game = advance_until(game, 1, Step::PrecombatMain);

    let creature_obj = object_of(&game, 1);
    game = submit(
        &game,
        A,
        GameCommand::CastUntargeted {
            spell: creature_obj,
            payment: Some(ManaPayment::default()),
        },
    );
    // Resolve creature spell and then its ETB trigger.
    for _ in 0..4 {
        game = step_forward(&game);
    }

    let exiled_1 = object_of(&game, 3);
    let exiled_2 = object_of(&game, 2);
    assert!(game.execution().may_play_from_exile(exiled_1, A));
    assert!(game.execution().may_play_from_exile(exiled_2, A));

    game = advance_until(game, 2, Step::PrecombatMain);
    assert!(game.execution().may_play_from_exile(exiled_1, A));

    game = advance_until(game, 3, Step::PrecombatMain);
    assert!(
        game.execution().may_play_from_exile(exiled_1, A),
        "ETB impulse-exiled card must remain playable on Turn 3"
    );
    game = submit(&game, A, GameCommand::PlayLand { land: exiled_1 });
    assert_eq!(
        game.execution()
            .window()
            .cards()
            .get(object_of(&game, 3))
            .unwrap()
            .zone(),
        ObjectZone::Battlefield
    );

    game = advance_until(game, 4, Step::PrecombatMain);
    assert!(
        !game.execution().may_play_from_exile(exiled_2, A),
        "ETB impulse-exiled card must expire after Turn 3"
    );
}

#[test]
fn opponent_turn_grant_until_end_of_next_turn_lasts_through_owners_next_turn() {
    let instant = Program::instant(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::None,
            impulse_exile_instructions(2, ImpulsePlayDuration::UntilEndOfNextTurn, false),
        ),
    );
    let mut cards = vec![
        seed(1, A, ObjectDestination::Hand, instant),
        seed(3, A, ObjectDestination::LibraryBottom, plain_land()),
        seed(2, A, ObjectDestination::LibraryBottom, plain_land()),
    ];
    cards.extend(filler_libraries(&[A, B], 100));

    let mut game = setup(cards, Vec::new());
    // Advance to Turn 2 (Bob's turn), pass Bob's priority so Alice gets priority on Bob's turn.
    game = advance_until(game, 2, Step::PrecombatMain);
    game = step_forward(&game); // Bob passes -> Alice has priority on Turn 2.

    let instant_obj = object_of(&game, 1);
    game = submit(
        &game,
        A,
        GameCommand::CastUntargeted {
            spell: instant_obj,
            payment: Some(ManaPayment::default()),
        },
    );
    // Resolve instant on Bob's turn (Turn 2).
    game = step_forward(&game);
    game = step_forward(&game);

    let exiled_1 = object_of(&game, 3);
    let exiled_2 = object_of(&game, 2);
    assert!(game.execution().may_play_from_exile(exiled_1, A));

    // Turn 3 (Alice's next turn): MUST still be playable!
    game = advance_until(game, 3, Step::PrecombatMain);
    assert!(
        game.execution().may_play_from_exile(exiled_1, A),
        "opponent-turn impulse grant must remain playable on Alice's next turn (Turn 3)"
    );
    game = submit(&game, A, GameCommand::PlayLand { land: exiled_1 });
    assert_eq!(
        game.execution()
            .window()
            .cards()
            .get(object_of(&game, 3))
            .unwrap()
            .zone(),
        ObjectZone::Battlefield
    );

    // Turn 4 (Bob's turn): expired after Turn 3.
    game = advance_until(game, 4, Step::PrecombatMain);
    assert!(!game.execution().may_play_from_exile(exiled_2, A));
}

#[test]
fn multiplayer_until_end_of_next_turn_waits_for_controllers_next_turn() {
    let spell = Program::sorcery(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::None,
            impulse_exile_instructions(1, ImpulsePlayDuration::UntilEndOfNextTurn, false),
        ),
    );
    let mut cards = vec![
        seed(1, A, ObjectDestination::Hand, spell),
        // In multiplayer (CR 103.8a), the starting player draws on Turn 1; CardId(99) is drawn
        // in Turn 1 Draw step, leaving CardId(2) on top of Alice's library for the spell to exile.
        seed(99, A, ObjectDestination::LibraryBottom, plain_land()),
        seed(2, A, ObjectDestination::LibraryBottom, plain_land()),
    ];
    cards.extend(filler_libraries(&[A, B, C], 100));

    let mut game = setup_players(vec![A, B, C], cards, Vec::new());
    game = advance_until(game, 1, Step::PrecombatMain);

    let spell_obj = object_of(&game, 1);
    game = submit(
        &game,
        A,
        GameCommand::CastUntargeted {
            spell: spell_obj,
            payment: Some(ManaPayment::default()),
        },
    );
    // 3 players pass priority to resolve.
    for _ in 0..3 {
        game = step_forward(&game);
    }

    let exiled = object_of(&game, 2);
    assert!(game.execution().may_play_from_exile(exiled, A));

    // Turn 2 (Bob): active.
    game = advance_until(game, 2, Step::PrecombatMain);
    assert!(game.execution().may_play_from_exile(exiled, A));

    // Turn 3 (Carol): still active.
    game = advance_until(game, 3, Step::PrecombatMain);
    assert!(game.execution().may_play_from_exile(exiled, A));

    // Turn 4 (Alice's next turn): STILL active!
    game = advance_until(game, 4, Step::PrecombatMain);
    assert!(
        game.execution().may_play_from_exile(exiled, A),
        "in 3-player game, Turn 1 grant must last through Alice's Turn 4"
    );

    // Turn 5 (Bob): expired!
    game = advance_until(game, 5, Step::PrecombatMain);
    assert!(!game.execution().may_play_from_exile(exiled, A));
}

#[test]
fn during_next_turn_is_inactive_until_turn_3_active_on_turn_3_and_expires_after() {
    let spell = Program::sorcery(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::None,
            impulse_exile_instructions(1, ImpulsePlayDuration::DuringNextTurn, false),
        ),
    );
    let mut cards = vec![
        seed(1, A, ObjectDestination::Hand, spell),
        seed(2, A, ObjectDestination::LibraryBottom, plain_land()),
    ];
    cards.extend(filler_libraries(&[A, B], 100));

    let mut game = setup(cards, Vec::new());
    game = advance_until(game, 1, Step::PrecombatMain);

    let spell_obj = object_of(&game, 1);
    game = submit(
        &game,
        A,
        GameCommand::CastUntargeted {
            spell: spell_obj,
            payment: Some(ManaPayment::default()),
        },
    );
    game = step_forward(&game);
    game = step_forward(&game);

    let exiled = object_of(&game, 2);
    // Turn 1 (Alice): not yet playable.
    assert!(!game.execution().may_play_from_exile(exiled, A));

    // Turn 2 (Bob): not yet playable.
    game = advance_until(game, 2, Step::PrecombatMain);
    assert!(!game.execution().may_play_from_exile(exiled, A));

    // Turn 3 (Alice's next turn): NOW playable!
    game = advance_until(game, 3, Step::PrecombatMain);
    assert!(
        game.execution().may_play_from_exile(exiled, A),
        "DuringNextTurn grant must be playable during controller's next turn (Turn 3)"
    );

    // Turn 4 (Bob): expired!
    game = advance_until(game, 4, Step::PrecombatMain);
    assert!(!game.execution().may_play_from_exile(exiled, A));
}

#[test]
fn until_controller_next_turn_expires_at_start_of_turn_3() {
    let spell = Program::sorcery(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::None,
            impulse_exile_instructions(1, ImpulsePlayDuration::UntilControllerNextTurn, false),
        ),
    );
    let mut cards = vec![
        seed(1, A, ObjectDestination::Hand, spell),
        seed(2, A, ObjectDestination::LibraryBottom, plain_land()),
    ];
    cards.extend(filler_libraries(&[A, B], 100));

    let mut game = setup(cards, Vec::new());
    game = advance_until(game, 1, Step::PrecombatMain);

    let spell_obj = object_of(&game, 1);
    game = submit(
        &game,
        A,
        GameCommand::CastUntargeted {
            spell: spell_obj,
            payment: Some(ManaPayment::default()),
        },
    );
    game = step_forward(&game);
    game = step_forward(&game);

    let exiled = object_of(&game, 2);
    assert!(game.execution().may_play_from_exile(exiled, A));

    // Turn 2 (Bob): still active.
    game = advance_until(game, 2, Step::PrecombatMain);
    assert!(game.execution().may_play_from_exile(exiled, A));

    // Turn 3 (Alice's next turn): expired at start of Alice's next turn!
    game = advance_until(game, 3, Step::PrecombatMain);
    assert!(!game.execution().may_play_from_exile(exiled, A));
}
