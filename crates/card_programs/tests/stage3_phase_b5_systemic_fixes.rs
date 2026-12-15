//! Live `GameState` regression tests for Phase B5 systemic CR fixes:
//! 1. Bare plural `"from graveyards"` parses with `ZoneOwner::Any` instead of `ZoneOwner::Default`
//!    (`TargetZone::OwnGraveyard`): *Pit of Offerings* and *Faerie Macabre* can target cards in
//!    opponents' graveyards (CR 404.1).
//! 2. `ObjectMutation::MoveCounters { count: Option<ValueExpr> }` distinguishes "all counters"
//!    (`None`) from explicit counts (`Some(expr)`), eliminating the bogus `Var(X)` / `Const(0)`
//!    placeholder, and `CounterOp::Move` honors CR 122.8 last-known information counters when the
//!    source object already left the battlefield (*Star Pupil*, *Ambitious Augmenter*,
//!    *Fate Transfer*).
//! 3. CR 603.2c batching (`TriggerGrouping::OneOrMoreTogether`) on `"Whenever one or more
//!    creatures ... are dealt excess noncombat damage"` (*Magmatic Galleon*) and `"Whenever one or
//!    more opponents are dealt noncombat damage"` (*Master of Barbs*).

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
    game::{GameCommand, GameContext, GameId, GameInput, GameState, NativeCandidate, RuleFrame},
    mana::{CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, GameObject, ObjectDestination, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{Program, TriggerGrouping},
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);
const CAROL: SeatId = SeatId(2);

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members = vec![
        "Bear", "Cave", "Elf", "Faerie", "Fractal", "Goblin", "Human", "Rogue", "Soldier",
        "Warlock", "Wizard",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect::<Vec<_>>();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("stage3-phase-b5-fixes".into(), [15u8; 32], members)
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
        oracle_id: Some("00000000-0000-0000-0000-000000000006".to_string()),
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
        program_evidence: "stage3-phase-b5-fixes",
    };
    let program = compile_v2_with_reason(&card, vocab)
        .unwrap_or_else(|e| panic!("failed to compile {name}: {e:?}"));
    program
        .validate(vocab)
        .unwrap_or_else(|e| panic!("failed to validate {name}: {e:?}"));
    program
}

fn start_game_with_seats(
    vocab: Arc<CreatureTypeVocabulary>,
    seats: Vec<SeatId>,
    active: SeatId,
    step: Step,
    life: i64,
    mut cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
) -> GameState {
    for (idx, &seat) in seats.iter().enumerate() {
        for i in 0..8 {
            cards.push(SeedCard {
                card: CardId(1000 * (idx as u64 + 1) + i as u64),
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
        "stage3-phase-b5-fixes".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "stage3-phase-b5-fixes-v1".into(),
        "stage3-phase-b5-fixes".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let seed = GameSeed::with_uniform_life(
        seats,
        active,
        cards,
        battlefield_order,
        mana.iter()
            .map(|&(player, mana_type, amount)| FloatingMana {
                player,
                mana_type,
                amount: amount.into(),
            })
            .collect(),
        life.into(),
        CombatRules::UnrestrictedFreeForAll,
        vocab,
        names,
    );
    GameState::initialize_scheduled(GameId(1), context, seed, TurnStart { number: 1, step })
        .expect("init game")
        .into_state()
}

fn start_game(
    vocab: Arc<CreatureTypeVocabulary>,
    cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
) -> GameState {
    start_game_with_seats(
        vocab,
        vec![ALICE, BOB],
        ALICE,
        Step::PrecombatMain,
        20,
        cards,
        mana,
    )
}

fn object(game: &GameState, card: u64) -> &GameObject {
    let cards = game.execution().window().cards();
    cards
        .get(cards.current_identity(CardId(card)).expect("card id"))
        .expect("object")
}

fn advance(game: &GameState, actor: SeatId, command: GameCommand) -> NativeCandidate {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command: command.clone(),
    })
    .unwrap_or_else(|e| panic!("command {command:?} failed: {e:?}"))
}

fn pass(game: &GameState) -> GameState {
    let WindowPhase::Priority(PriorityPhase::Ready { holder }) = game.execution().window().phase()
    else {
        panic!(
            "expected priority, got {:?}, pending={:?}",
            game.execution().window().phase(),
            game.pending_decision()
        );
    };
    advance(game, holder, GameCommand::Pass).into_state()
}

fn reply(game: &GameState, choice: DecisionReply) -> GameState {
    let pending = game.pending_decision().expect("expected pending decision");
    advance(
        game,
        pending.chooser(),
        GameCommand::Reply {
            decision: pending.id(),
            choice,
        },
    )
    .into_state()
}

fn resolve_top(game: &GameState) -> GameState {
    let top_id = game
        .execution()
        .window()
        .entries()
        .last()
        .expect("expected non-empty stack")
        .id();
    let mut g = game.clone();
    for _ in 0..8 {
        if g.pending_decision().is_some()
            || g.execution().window().entries().last().map(|e| e.id()) != Some(top_id)
        {
            break;
        }
        g = pass(&g);
    }
    g
}

fn pay_mana(spec: &[(ManaType, i64)]) -> Option<ManaPayment> {
    Some(ManaPayment {
        spend: spec
            .iter()
            .map(|&(mana_type, amount)| ManaSpend {
                mana_type,
                amount: amount.into(),
            })
            .collect(),
        from_lots: BTreeMap::new(),
    })
}

#[test]
fn pit_of_offerings_exiles_cards_from_opponent_graveyard() {
    let vocab = test_vocab();
    let pit = compile_card(
        &vocab,
        "Pit of Offerings",
        "Land \u{2014} Cave",
        None,
        None,
        "This land enters tapped.\nWhen this land enters, exile up to three target cards from graveyards.\n{T}: Add {C}.\n{T}: Add one mana of any of the exiled cards' colors.",
    );
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: pit,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: bear,
            },
        ],
        &[],
    );

    let pit_id = object(&game, 1).id();
    let bob_gy_id = object(&game, 2).id();
    let alice_gy_id = object(&game, 3).id();

    game = advance(&game, ALICE, GameCommand::PlayLand { land: pit_id }).into_state();

    let pending = game
        .pending_decision()
        .expect("Pit of Offerings ETB trigger must prompt for graveyard targets");
    assert!(
        matches!(pending.frame(), RuleFrame::TriggerTarget(_)),
        "expected TriggerTarget prompt, got {:?}",
        pending.frame()
    );
    game = reply(
        &game,
        DecisionReply::TriggerPermanentTargets(vec![
            TargetRef::Object(bob_gy_id),
            TargetRef::Object(alice_gy_id),
        ]),
    );
    game = resolve_top(&game);

    assert_eq!(
        object(&game, 2).zone(),
        ObjectZone::Exile,
        "Pit of Offerings must exile the targeted card from Bob's graveyard"
    );
    assert_eq!(
        object(&game, 3).zone(),
        ObjectZone::Exile,
        "Pit of Offerings must also exile the targeted card from Alice's graveyard"
    );
}

#[test]
fn faerie_macabre_exiles_cards_from_opponent_graveyard() {
    let vocab = test_vocab();
    let macabre = compile_card(
        &vocab,
        "Faerie Macabre",
        "Creature \u{2014} Faerie Rogue",
        Some("{1}{B}{B}"),
        Some(("2", "2")),
        "Flying\nDiscard this card: Exile up to two target cards from graveyards.",
    );
    let macabre_ab = macabre
        .activated
        .first()
        .expect("Faerie Macabre activated ability")
        .id;
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: macabre,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: bear,
            },
        ],
        &[],
    );

    let macabre_id = object(&game, 1).id();
    let bob_gy_1 = object(&game, 2).id();
    let bob_gy_2 = object(&game, 3).id();

    game = advance(
        &game,
        ALICE,
        GameCommand::ActivatePermanentTargets {
            source: macabre_id,
            ability: macabre_ab,
            targets: vec![TargetRef::Object(bob_gy_1), TargetRef::Object(bob_gy_2)],
            payment: None,
        },
    )
    .into_state();
    game = resolve_top(&game);

    assert_eq!(
        object(&game, 2).zone(),
        ObjectZone::Exile,
        "Faerie Macabre must exile first card from Bob's graveyard"
    );
    assert_eq!(
        object(&game, 3).zone(),
        ObjectZone::Exile,
        "Faerie Macabre must exile second card from Bob's graveyard"
    );
}

#[test]
fn star_pupil_death_trigger_transfers_lki_counters_to_target_creature() {
    let vocab = test_vocab();
    let star_pupil = compile_card(
        &vocab,
        "Star Pupil",
        "Creature \u{2014} Human Wizard",
        Some("{W}"),
        Some(("0", "0")),
        "This creature enters with a +1/+1 counter on it.\nWhen this creature dies, put its counters on target creature you control.",
    );
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let pump = compile_card(
        &vocab,
        "Counter Adder",
        "Sorcery",
        Some("{G}"),
        None,
        "Put a +1/+1 counter on target creature.",
    );
    let murder = compile_card(
        &vocab,
        "Murder",
        "Instant",
        Some("{1}{B}{B}"),
        None,
        "Destroy target creature.",
    );

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: star_pupil,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: pump,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: murder,
            },
        ],
        &[
            (ALICE, ManaType::White, 1),
            (ALICE, ManaType::Green, 1),
            (ALICE, ManaType::Black, 3),
        ],
    );

    // Cast Star Pupil -> enters with 1 +1/+1 counter.
    let pupil_hand = object(&game, 1).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: pupil_hand,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    let pupil_bf = object(&game, 1).id();
    assert_eq!(
        game.execution()
            .counters_of_kind(pupil_bf, CounterKind::PlusOne),
        RulesInteger::from(1),
        "Star Pupil enters with one +1/+1 counter"
    );

    // Put a second +1/+1 counter on Star Pupil (total 2).
    let pump_hand = object(&game, 3).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: pump_hand,
            target: Some(TargetRef::Object(pupil_bf)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        game.execution()
            .counters_of_kind(pupil_bf, CounterKind::PlusOne),
        RulesInteger::from(2),
        "Star Pupil should have two +1/+1 counters before dying"
    );

    // Murder Star Pupil -> death trigger targets Grizzly Bears and places both counters (CR 122.8).
    let murder_hand = object(&game, 4).id();
    let bear_bf = object(&game, 2).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: murder_hand,
            target: Some(TargetRef::Object(pupil_bf)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 3)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);

    let pending = game
        .pending_decision()
        .expect("Star Pupil death trigger must prompt for target creature");
    assert!(
        matches!(pending.frame(), RuleFrame::TriggerTarget(_)),
        "expected TriggerTarget prompt, got {:?}",
        pending.frame()
    );
    game = reply(
        &game,
        DecisionReply::TriggerTarget(TargetRef::Object(bear_bf)),
    );
    game = resolve_top(&game);

    assert_eq!(
        object(&game, 1).zone(),
        ObjectZone::Graveyard(ALICE),
        "Star Pupil must be in graveyard"
    );
    assert_eq!(
        game.execution()
            .counters_of_kind(bear_bf, CounterKind::PlusOne),
        RulesInteger::from(2),
        "CR 122.8: Star Pupil death trigger must place all 2 of its LKI +1/+1 counters on Grizzly Bears"
    );
}

#[test]
fn ambitious_augmenter_death_trigger_saves_fractal_token_with_lki_counters() {
    let vocab = test_vocab();
    let augmenter = compile_card(
        &vocab,
        "Ambitious Augmenter",
        "Creature \u{2014} Elf Wizard",
        Some("{1}{G}"),
        Some(("2", "2")),
        "When this creature dies, if it had one or more counters on it, create a 0/0 green and blue Fractal creature token, then put this creature's counters on that token.",
    );
    let pump = compile_card(
        &vocab,
        "Counter Adder",
        "Sorcery",
        Some("{G}"),
        None,
        "Put two +1/+1 counters on target creature.",
    );
    let murder = compile_card(
        &vocab,
        "Murder",
        "Instant",
        Some("{1}{B}{B}"),
        None,
        "Destroy target creature.",
    );

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: augmenter,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: pump,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: murder,
            },
        ],
        &[(ALICE, ManaType::Green, 1), (ALICE, ManaType::Black, 3)],
    );

    let aug_bf = object(&game, 1).id();
    let pump_hand = object(&game, 2).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: pump_hand,
            target: Some(TargetRef::Object(aug_bf)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        game.execution()
            .counters_of_kind(aug_bf, CounterKind::PlusOne),
        RulesInteger::from(2)
    );

    let murder_hand = object(&game, 3).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: murder_hand,
            target: Some(TargetRef::Object(aug_bf)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 3)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    // Death trigger is untargeted and now on the stack -> resolve it!
    game = resolve_top(&game);

    let bf_tokens: Vec<_> = game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|obj| obj.zone() == ObjectZone::Battlefield && obj.is_token())
        .collect();
    assert_eq!(
        bf_tokens.len(),
        1,
        "Fractal token must survive SBA on the battlefield after receiving Ambitious Augmenter's LKI counters"
    );
    assert_eq!(
        game.execution()
            .counters_of_kind(bf_tokens[0].id(), CounterKind::PlusOne),
        RulesInteger::from(2),
        "Fractal token must have 2 +1/+1 counters from Ambitious Augmenter's LKI"
    );
}

#[test]
fn fate_transfer_moves_all_counters_between_live_creatures() {
    let vocab = test_vocab();
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let pump = compile_card(
        &vocab,
        "Triple Counter",
        "Sorcery",
        Some("{G}"),
        None,
        "Put three +1/+1 counters on target creature.",
    );
    let fate_transfer = compile_card(
        &vocab,
        "Fate Transfer",
        "Instant",
        Some("{1}{B}"),
        None,
        "Move all counters from target creature onto another target creature.",
    );

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: pump,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: fate_transfer,
            },
        ],
        &[(ALICE, ManaType::Green, 1), (ALICE, ManaType::Black, 2)],
    );

    let bear_a = object(&game, 1).id();
    let bear_b = object(&game, 2).id();
    let pump_hand = object(&game, 3).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: pump_hand,
            target: Some(TargetRef::Object(bear_a)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        game.execution()
            .counters_of_kind(bear_a, CounterKind::PlusOne),
        RulesInteger::from(3)
    );

    let ft_hand = object(&game, 4).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: ft_hand,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 2)]),
                slot_targets: vec![
                    vec![TargetRef::Object(bear_a)],
                    vec![TargetRef::Object(bear_b)],
                ],
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);

    assert_eq!(
        game.execution()
            .counters_of_kind(bear_a, CounterKind::PlusOne),
        RulesInteger::from(0),
        "Fate Transfer must remove all 3 counters from Bear A"
    );
    assert_eq!(
        game.execution()
            .counters_of_kind(bear_b, CounterKind::PlusOne),
        RulesInteger::from(3),
        "Fate Transfer must move all 3 counters onto Bear B"
    );
}

#[test]
fn magmatic_galleon_and_master_of_barbs_batch_one_or_more_triggers() {
    let vocab = test_vocab();
    let galleon = compile_card(
        &vocab,
        "Magmatic Galleon",
        "Artifact \u{2014} Vehicle",
        Some("{3}{R}{R}"),
        Some(("5", "5")),
        "When this Vehicle enters, it deals 5 damage to target creature an opponent controls.\nWhenever one or more creatures your opponents control are dealt excess noncombat damage, create a Treasure token.\nCrew 2",
    );
    assert!(
        galleon
            .triggered
            .iter()
            .any(|t| t.grouping == TriggerGrouping::OneOrMoreTogether),
        "Magmatic Galleon excess-damage trigger must batch with OneOrMoreTogether"
    );

    let master_of_barbs = compile_card(
        &vocab,
        "Master of Barbs",
        "Creature \u{2014} Goblin Warlock",
        Some("{2}{R}"),
        Some(("2", "3")),
        "Menace\nWhenever one or more opponents are dealt noncombat damage, creatures you control get +1/+0 until end of turn.",
    );
    assert!(
        master_of_barbs
            .triggered
            .iter()
            .any(|t| t.grouping == TriggerGrouping::OneOrMoreTogether),
        "Master of Barbs noncombat-damage trigger must batch with OneOrMoreTogether"
    );

    // Live 2-player check for Magmatic Galleon: dealing 5 noncombat damage simultaneously to
    // two opponent 2/2 creatures deals excess damage to both, creating ONLY 1 Treasure (CR 603.2c).
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let wipe = compile_card(
        &vocab,
        "Flame Wave Test",
        "Sorcery",
        Some("{R}"),
        None,
        "Flame Wave Test deals 5 damage to each creature your opponents control.",
    );
    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: galleon,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: wipe,
            },
        ],
        &[(ALICE, ManaType::Red, 1)],
    );
    let wipe_id = object(&game, 4).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: wipe_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    // Both of Bob's Bears die simultaneously to SBA; resolve Bob's graveyard-order check first.
    if let Some(pending) = game.pending_decision()
        && let RuleFrame::Checks(spellwake_engine::checks::CheckDecision::GraveyardOrder(domain)) =
            pending.frame()
    {
        let order = domain.domain().to_vec();
        game = reply(&game, DecisionReply::OrderGraveyard(order));
    }
    assert_eq!(
        game.execution().window().entries().len(),
        1,
        "CR 603.2c: Magmatic Galleon must trigger ONCE (not twice) when 2 opponent creatures take simultaneous excess noncombat damage"
    );
    game = resolve_top(&game);
    let treasures = game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|obj| obj.zone() == ObjectZone::Battlefield && obj.is_token())
        .count();
    assert_eq!(
        treasures, 1,
        "Magmatic Galleon must create exactly 1 Treasure token"
    );

    // Live 3-player check for Master of Barbs: dealing 1 noncombat damage simultaneously to
    // BOTH opponents Bob and Carol triggers Master of Barbs ONCE (+1/+0, so 3/3 not 4/3).
    let ping_each_opp = compile_card(
        &vocab,
        "Ping Opponents Test",
        "Sorcery",
        Some("{R}"),
        None,
        "Ping Opponents Test deals 1 damage to each opponent.",
    );
    let mut g3 = start_game_with_seats(
        Arc::clone(&vocab),
        vec![ALICE, BOB, CAROL],
        ALICE,
        Step::PrecombatMain,
        20,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: master_of_barbs,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: ping_each_opp,
            },
        ],
        &[(ALICE, ManaType::Red, 1)],
    );
    let ping_id = object(&g3, 2).id();
    g3 = advance(
        &g3,
        ALICE,
        GameCommand::CastWithResources {
            spell: ping_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    g3 = resolve_top(&g3);
    assert_eq!(
        g3.execution().window().entries().len(),
        1,
        "CR 603.2c: Master of Barbs must trigger ONCE (not twice) when 2 opponents take simultaneous noncombat damage"
    );
    g3 = resolve_top(&g3);
    let mob_id = object(&g3, 1).id();
    let eval = g3
        .execution()
        .evaluated_characteristics()
        .expect("evaluated characteristics");
    let mob_char = eval.get(mob_id).expect("Master of Barbs characteristics");
    let pt = mob_char
        .power_toughness
        .as_ref()
        .expect("Master of Barbs PT");
    assert_eq!(
        pt.derived.power,
        RulesInteger::from(3),
        "Master of Barbs should get +1/+0 once (2+1=3 power, not 4)"
    );
}

#[test]
fn non_ltb_move_counters_trigger_does_not_move_from_dead_source_cr_122_5() {
    // CR 122.5 vs CR 122.8 negative test: when a non-LTB trigger instructs moving counters from
    // `self` onto another creature, and `self` is destroyed in response before the trigger
    // resolves, NO counters may be placed from trigger-time LKI.
    let vocab = test_vocab();
    let etb_mover = compile_card(
        &vocab,
        "ETB Counter Mover",
        "Creature \u{2014} Human Wizard",
        Some("{1}{G}"),
        Some(("1", "1")),
        "This creature enters with two +1/+1 counters on it.\nWhen this creature enters, move all +1/+1 counters from this creature onto target creature you control.",
    );
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let murder = compile_card(
        &vocab,
        "Murder",
        "Instant",
        Some("{1}{B}{B}"),
        None,
        "Destroy target creature.",
    );

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: etb_mover,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: murder,
            },
        ],
        &[(ALICE, ManaType::Green, 2), (ALICE, ManaType::Black, 3)],
    );

    let mover_hand = object(&game, 1).id();
    let bear_bf = object(&game, 2).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: mover_hand,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);

    // Choose Grizzly Bears for the ETB trigger, leaving the ETB trigger on the stack.
    let pending = game
        .pending_decision()
        .expect("ETB Counter Mover must prompt for target creature");
    assert!(matches!(pending.frame(), RuleFrame::TriggerTarget(_)));
    game = reply(
        &game,
        DecisionReply::TriggerTarget(TargetRef::Object(bear_bf)),
    );
    assert_eq!(game.execution().window().entries().len(), 1);

    let mover_bf = object(&game, 1).id();
    assert_eq!(
        game.execution()
            .counters_of_kind(mover_bf, CounterKind::PlusOne),
        RulesInteger::from(2),
        "ETB Counter Mover must have 2 +1/+1 counters on the battlefield before Murder"
    );

    // Destroy ETB Counter Mover in response to its own ETB trigger!
    let murder_hand = object(&game, 3).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: murder_hand,
            target: Some(TargetRef::Object(mover_bf)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 3)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 1).zone(),
        ObjectZone::Graveyard(ALICE),
        "ETB Counter Mover must die in response to its ETB trigger"
    );

    // Now resolve the ETB trigger -> CR 122.5 forbids placing counters from the dead source!
    game = resolve_top(&game);
    assert_eq!(
        game.execution()
            .counters_of_kind(bear_bf, CounterKind::PlusOne),
        RulesInteger::from(0),
        "CR 122.5: non-LTB move-counters trigger must place 0 counters when source already left the battlefield"
    );
}
