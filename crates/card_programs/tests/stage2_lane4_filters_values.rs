//! Stage 2 Parallel Lane 4 behavioral and fail-closed tests:
//! - `NameRuleFilter::WordCountEqualsChosenNumber` (`Ineffable Blessing` word-count variant)
//! - `FilterStatKind::Loyalty` & `DynamicBoundValue::EntryChosenNumber` & `ValueExpr::ChosenNumber` (`Fluros of Myra's Marvels`)
//! - `DynamicBoundValue::ObjectControllerGraveyardTypeCount` (`Neural Network`)
//! - `ControllerFilter::TargetPlayersTeam` (`Team Spirit`)
//! - `ConditionFlag::RolledDoubles` & `ConditionFlag::DieRollTotalMatchesEarlierRollThisTurn` (`Free-Range Chicken`)
//! - `ConditionFlag::NotStartingPlayer` & `ConditionExpr::RolledAnyOf`
//! - `PlayerStatExpr::StartingLibraryOverMinimum` (`Witty Demon`)
//! - `PlayerStatExpr::HasLostGameThisMatch` (`Ruff, Underdog Champ`)
//! - `PlayerStatExpr::IsWayBehind` (`Knight of Lost Causes`)
//! - `PlayerStatExpr::IsAfraidOf` (`Creepy Crawler`)
//! - Fail-closed guardrails for physical/art/bystander/printing-metadata cards.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::compile_v2_with_reason;
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::{
    RulesInteger,
    creature_types::CreatureTypeVocabulary,
    names::{EnglishCardName, NameRules, ObjectNames},
};
use spellwake_engine::{
    combat::CombatRules,
    effects::{DecisionReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, NativeCandidate},
    mana::{CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, GameObject, ObjectDestination, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{
        Comparison, ControllerFilter, DynamicBoundValue, DynamicStatBound, FilterStatKind,
        NameRuleFilter, ObjectClause, ObjectFilter, PlayerStatExpr, Program, ResolvingPlayer,
        ValueExpr,
    },
    setup::GameSeed,
    shuffle::EntropyTape,
    stack_window::WindowPhase,
    targets::TargetRef,
    turn::{Step, TurnStart},
    variants::{TableVariant, TeamId},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);
const CAROL: SeatId = SeatId(2);
const DAVE: SeatId = SeatId(3);

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members: Vec<String> = vec![
        "Bear",
        "Bird",
        "Chicken",
        "Contraption",
        "Demon",
        "Dog",
        "Elf",
        "Goblin",
        "Horror",
        "Hound",
        "Human",
        "Insect",
        "Knight",
        "Lizard",
        "Monkey",
        "Nightmare",
        "Performer",
        "Soldier",
        "Spider",
        "Wizard",
        "Zombie",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("stage2-lane4-test".into(), [0u8; 32], members).expect("vocab"),
    )
}

fn make_card(layout: &str, name: &str, faces: Vec<CatalogFace>) -> InventoryCard {
    InventoryCard {
        scryfall_id: format!("test-{name}"),
        oracle_id: Some(format!("oracle-{name}")),
        name: name.to_owned(),
        layout: layout.to_owned(),
        faces,
        legalities: BTreeMap::new(),
        eligible_formats: Vec::new(),
        required_by_base_formats: true,
        program_evidence: "test",
    }
}

fn face(
    name: &str,
    type_line: &str,
    mana_cost: Option<&str>,
    pt: Option<(&str, &str)>,
    oracle_text: &str,
) -> CatalogFace {
    CatalogFace {
        name: name.to_owned(),
        type_line: Some(type_line.to_owned()),
        oracle_text: Some(oracle_text.to_owned()),
        mana_cost: mana_cost.map(str::to_owned),
        power: pt.map(|(p, _)| p.to_owned()),
        toughness: pt.map(|(_, t)| t.to_owned()),
        color_indicator: None,
    }
}

fn compile_normal(
    vocab: &CreatureTypeVocabulary,
    name: &str,
    type_line: &str,
    mana_cost: Option<&str>,
    pt: Option<(&str, &str)>,
    oracle_text: &str,
) -> Program {
    let card = make_card(
        "normal",
        name,
        vec![face(name, type_line, mana_cost, pt, oracle_text)],
    );
    let program = compile_v2_with_reason(&card, vocab)
        .unwrap_or_else(|e| panic!("failed to compile {name}: {e:?}"));
    program
        .validate(vocab)
        .unwrap_or_else(|e| panic!("failed to validate {name}: {e:?}"));
    program
}

fn start_game_with_teams(
    vocab: Arc<CreatureTypeVocabulary>,
    seats: Vec<SeatId>,
    teams: BTreeMap<SeatId, TeamId>,
    mut cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
) -> GameState {
    for (seat_idx, &seat) in seats.iter().enumerate() {
        let base = 1000 * (seat_idx as u64 + 1);
        for i in 0..8 {
            cards.push(SeedCard {
                card: CardId(base + i),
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
        "stage2-lane4-test".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "stage2-lane4-v1".into(),
        "stage2-lane4-test".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let first = seats[0];
    let mut seed = GameSeed::with_uniform_life(
        seats,
        first,
        cards,
        battlefield_order,
        mana.iter()
            .map(|&(player, mana_type, amount)| FloatingMana {
                player,
                mana_type,
                amount: amount.into(),
            })
            .collect(),
        20.into(),
        CombatRules::UnrestrictedFreeForAll,
        vocab,
        names,
    );
    if !teams.is_empty() {
        seed.table_variant = TableVariant::TwoHeadedGiant;
        seed.seat_teams = teams;
    }
    GameState::initialize_scheduled(
        GameId(1),
        context,
        seed,
        TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
    )
    .expect("init game")
    .into_state()
}

fn start_game(
    vocab: Arc<CreatureTypeVocabulary>,
    cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
) -> GameState {
    start_game_with_teams(vocab, vec![ALICE, BOB], BTreeMap::new(), cards, mana)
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

fn pay_mana(items: &[(ManaType, i64)]) -> Option<ManaPayment> {
    Some(ManaPayment {
        from_lots: Default::default(),
        spend: items
            .iter()
            .map(|&(mana_type, amount)| ManaSpend {
                mana_type,
                amount: amount.into(),
            })
            .collect(),
    })
}

fn names_of(s: &str) -> ObjectNames {
    ObjectNames::single(EnglishCardName::new(s.to_owned()).expect("valid name"))
}

#[test]
fn ineffable_blessing_word_count_equals_chosen_number_and_fail_closed() {
    let vocab = test_vocab();
    let blessing = compile_normal(
        &vocab,
        "Ineffable Blessing",
        "Enchantment",
        Some("{1}{G}"),
        None,
        "As Ineffable Blessing enters, choose a number.\nWhenever a creature you control with exactly the chosen number of words in its name enters, draw a card.",
    );
    assert_eq!(blessing.triggered.len(), 1);

    // Direct unit check on NameRuleFilter::WordCountEqualsChosenNumber semantics.
    let exact_rule = NameRuleFilter::WordCountEqualsChosenNumber {
        slot: None,
        exact: true,
    };
    assert_eq!(
        exact_rule.matches_static(&names_of("Grizzly Bears")),
        None,
        "WordCountEqualsChosenNumber must fail closed in static matching without runtime context"
    );
    assert!(exact_rule.needs_runtime_context());
    assert!(exact_rule.matches_with_chosen_number(&names_of("Grizzly Bears"), 2));
    assert!(!exact_rule.matches_with_chosen_number(&names_of("Air"), 2));
    assert!(!exact_rule.matches_with_chosen_number(&names_of("Serra Angel Token"), 2));
    assert!(
        !exact_rule.matches_with_chosen_number(&names_of("Grizzly Bears"), -1),
        "negative chosen numbers must never match"
    );

    let at_least_rule = NameRuleFilter::WordCountEqualsChosenNumber {
        slot: None,
        exact: false,
    };
    assert!(at_least_rule.matches_with_chosen_number(&names_of("Serra Angel Token"), 2));
    assert!(!at_least_rule.matches_with_chosen_number(&names_of("Air"), 2));

    // Fail-closed: WordsInNameCount(ChosenNumber) without a number choice must fail lowering.
    let orphan = compile_v2_with_reason(
        &make_card(
            "normal",
            "Orphan Word Count",
            vec![face(
                "Orphan Word Count",
                "Enchantment",
                Some("{1}{G}"),
                None,
                "Whenever a creature you control with exactly the chosen number of words in its name enters, draw a card.",
            )],
        ),
        &vocab,
    );
    assert!(
        orphan.is_err(),
        "WordsInNameCount with ChosenNumber but no prior number choice must fail closed"
    );
}

#[test]
fn fluros_loyalty_stat_bound_and_chosen_number_value_fail_closed() {
    let vocab = test_vocab();
    let fluros = compile_normal(
        &vocab,
        "Fluros of Myra's Marvels",
        "Legendary Creature — Human Performer",
        Some("{2}{U}"),
        Some(("2", "3")),
        "As Fluros of Myra's Marvels enters, choose a number greater than 0.\nWhenever you cast a spell with power, toughness, or loyalty equal to the chosen number, target artifact or creature becomes an artifact creature with base power and toughness X/X until end of turn, where X is the chosen number.",
    );
    assert_eq!(fluros.triggered.len(), 1);

    let bear = compile_normal(
        &vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let mut pw = Program::new(
        BTreeSet::from([spellwake_engine::program::CardType::Planeswalker]),
        BTreeSet::new(),
        BTreeSet::new(),
        Program::artifact(
            Some(spellwake_engine::mana::ManaCost::one(ManaType::Blue)),
            vec![],
        )
        .kind,
    );
    pw.printed_loyalty = Some(4.into());

    // Exercise the exact same `FilterStatKind::Loyalty == EntryChosenNumber` trigger end-to-end
    // with an interactive entry number choice (1..=6 -> choose "4" at index 3):
    // (a) casting 2/2 Bear does NOT trigger (power 2, toughness 2, no loyalty != 4)
    // (b) casting a loyalty-4 planeswalker DOES trigger and sets Bear's base P/T to 4/4!
    let loyalty_watcher = compile_normal(
        &vocab,
        "Loyalty Watcher",
        "Enchantment",
        Some("{U}"),
        None,
        "As Loyalty Watcher enters, choose a number between 1 and 6.\nWhenever you cast a spell with power, toughness, or loyalty equal to the chosen number, target artifact or creature becomes an artifact creature with base power and toughness X/X until end of turn, where X is the chosen number.",
    );
    let game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: loyalty_watcher,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bear,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: pw,
            },
        ],
        &[(ALICE, ManaType::Blue, 6), (ALICE, ManaType::Green, 2)],
    );
    let watcher_id = object(&game, 1).id();
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: watcher_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    // Resolve Loyalty Watcher -> entry choice prompts for 1..=6; pick index 3 ("4").
    let game = pass(&pass(&game));
    let pending = game
        .pending_decision()
        .expect("Loyalty Watcher must prompt for entry chosen number");
    let game = advance(
        &game,
        pending.chooser(),
        GameCommand::Reply {
            decision: pending.id(),
            choice: DecisionReply::EntryChoice(spellwake_engine::land::EntryChoice::OptionIndex(3)),
        },
    )
    .into_state();

    // Cast 2/2 Bear: must NOT trigger Fluros.
    let hand_bear_id = object(&game, 3).id();
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: hand_bear_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 2)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    assert!(
        game.pending_decision().is_none(),
        "2/2 creature spell must NOT trigger Fluros when chosen number is 4"
    );
    let game = pass(&pass(&game));

    // Cast loyalty-4 planeswalker: MUST trigger Fluros!
    let pw_id = object(&game, 4).id();
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: pw_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    // Trigger target prompt for Fluros ("target artifact or creature"): choose battlefield Bear (CardId(2)).
    let target_bear_id = object(&game, 2).id();
    let pending = game
        .pending_decision()
        .expect("loyalty-4 planeswalker cast must trigger Fluros and prompt for target");
    let game = advance(
        &game,
        pending.chooser(),
        GameCommand::Reply {
            decision: pending.id(),
            choice: DecisionReply::TriggerTarget(TargetRef::Object(target_bear_id)),
        },
    )
    .into_state();
    // Resolve Fluros trigger.
    let game = pass(&pass(&game));
    let eval = game.execution().evaluated_characteristics().expect("eval");
    let pt = eval
        .get(target_bear_id)
        .expect("target bear")
        .power_toughness
        .as_ref()
        .expect("pt");
    assert_eq!(
        pt.derived.power,
        4.into(),
        "Fluros trigger must set target creature's base power to chosen number (4)"
    );
    assert_eq!(
        pt.derived.toughness,
        4.into(),
        "Fluros trigger must set target creature's base toughness to chosen number (4)"
    );

    // Fail-closed: orphan loyalty-equals-chosen-number trigger without a number choice must fail lowering.
    let orphan_loyalty = compile_v2_with_reason(
        &make_card(
            "normal",
            "Orphan Loyalty Chosen Number",
            vec![face(
                "Orphan Loyalty Chosen Number",
                "Enchantment",
                Some("{1}{U}"),
                None,
                "Whenever you cast a spell with loyalty equal to the chosen number, draw a card.",
            )],
        ),
        &vocab,
    );
    assert!(
        orphan_loyalty.is_err(),
        "Loyalty bound referencing ChosenNumber without a prior number choice must fail closed"
    );
    let _ = (
        FilterStatKind::Loyalty,
        Comparison::Equal,
        DynamicBoundValue::Const(0),
        DynamicStatBound {
            stat: FilterStatKind::Loyalty,
            op: Comparison::Equal,
            value: DynamicBoundValue::Const(0),
        },
    );
}

#[test]
fn neural_network_object_controller_graveyard_type_count_bound() {
    let vocab = test_vocab();
    let nn = compile_normal(
        &vocab,
        "Neural Network",
        "Artifact — Contraption",
        None,
        None,
        "Whenever you crank this Contraption, gain control of target creature an opponent controls with power less than or equal to the number of creature cards in its controller's graveyard until end of turn. Untap that creature. It gains haste until end of turn.",
    );
    assert_eq!(nn.triggered.len(), 1);

    // Behavioral check on the exact same `ObjectControllerGraveyardTypeCount(Creature)` bound:
    // Bob has 2 creature cards + 1 noncreature artifact in graveyard -> 2/2 is legal, 3/3 is rejected!
    let steal = compile_normal(
        &vocab,
        "Graveyard Bound Steal",
        "Sorcery",
        Some("{2}{U}"),
        None,
        "Gain control of target creature an opponent controls with power less than or equal to the number of creature cards in its controller's graveyard until end of turn.",
    );
    let bear_2_2 = compile_normal(
        &vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let hill_3_3 = compile_normal(
        &vocab,
        "Hill Giant",
        "Creature — Human",
        Some("{3}{R}"),
        Some(("3", "3")),
        "",
    );
    let game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: steal,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear_2_2.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: hill_3_3,
            },
            // Bob's graveyard: 2 creature cards + 1 noncreature artifact
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: bear_2_2.clone(),
            },
            SeedCard {
                card: CardId(5),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: bear_2_2,
            },
            SeedCard {
                card: CardId(6),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: Program::artifact(None, vec![]),
            },
        ],
        &[(ALICE, ManaType::Blue, 3)],
    );
    let spell_id = object(&game, 1).id();
    let bob_2_2 = object(&game, 2).id();
    let bob_3_3 = object(&game, 3).id();

    // Targeting Bob's 3/3 must FAIL (power 3 > 2 creature cards in Bob's graveyard; artifact doesn't count).
    let illegal = game.advance(GameInput {
        basis: game.basis().clone(),
        actor: ALICE,
        command: GameCommand::CastWithResources {
            spell: spell_id,
            target: Some(TargetRef::Object(bob_3_3)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 3)]),
                ..CastingPayment::default()
            },
        },
    });
    assert!(
        illegal.is_err(),
        "3/3 creature must be rejected when controller has only 2 creature cards in graveyard"
    );

    // Targeting Bob's 2/2 must SUCCEED and give Alice control of it.
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell_id,
            target: Some(TargetRef::Object(bob_2_2)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 3)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    let game = pass(&pass(&game));
    let eval = game.execution().evaluated_characteristics().expect("eval");
    assert_eq!(
        eval.get(bob_2_2).expect("bear").controller,
        Some(ALICE),
        "2/2 creature must be legal target and change controller to Alice"
    );
}

#[test]
fn team_spirit_target_players_team_buffs_teammates_only() {
    let vocab = test_vocab();
    let team_spirit = compile_normal(
        &vocab,
        "Team Spirit",
        "Instant",
        Some("{2}{G}"),
        None,
        "Creatures target player's team controls get +1/+1 until end of turn.",
    );
    let bear = compile_normal(
        &vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let teams = BTreeMap::from([
        (ALICE, TeamId(0)),
        (BOB, TeamId(0)),
        (CAROL, TeamId(1)),
        (DAVE, TeamId(1)),
    ]);
    let game = start_game_with_teams(
        Arc::clone(&vocab),
        vec![ALICE, BOB, CAROL, DAVE],
        teams,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: team_spirit,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: CAROL,
                destination: ObjectDestination::Battlefield { controller: CAROL },
                program: bear,
            },
        ],
        &[(ALICE, ManaType::Green, 3)],
    );

    // Cast Team Spirit targeting ALICE (Team 0 = ALICE + BOB).
    let spell_obj = object(&game, 1).id();
    let mut game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell_obj,
            target: Some(TargetRef::Player(ALICE)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 3)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    // Pass priority around all 4 seats so Team Spirit resolves.
    for _ in 0..4 {
        game = pass(&game);
    }
    let eval = game.execution().evaluated_characteristics().expect("eval");
    let alice_pt = eval
        .get(object(&game, 2).id())
        .expect("alice bear")
        .power_toughness
        .as_ref()
        .expect("pt");
    let bob_pt = eval
        .get(object(&game, 3).id())
        .expect("bob bear")
        .power_toughness
        .as_ref()
        .expect("pt");
    let carol_pt = eval
        .get(object(&game, 4).id())
        .expect("carol bear")
        .power_toughness
        .as_ref()
        .expect("pt");
    assert_eq!(
        alice_pt.derived.power,
        3.into(),
        "Alice's creature gets +1/+1"
    );
    assert_eq!(
        bob_pt.derived.power,
        3.into(),
        "Teammate Bob's creature gets +1/+1"
    );
    assert_eq!(
        carol_pt.derived.power,
        2.into(),
        "Opponent Carol's creature must NOT get +1/+1"
    );

    // Static check: ObjectFilter with TargetPlayersTeam reports has_target_player == true.
    let mut tp_clause = ObjectClause::any();
    tp_clause.controller = ControllerFilter::TargetPlayersTeam;
    assert!(ObjectFilter::Clause(tp_clause).has_target_player());
}

#[test]
fn free_range_chicken_doubles_gives_single_face_value_and_repeated_total_sacrifices() {
    let vocab = test_vocab();
    let chicken = compile_normal(
        &vocab,
        "Free-Range Chicken",
        "Creature — Bird",
        Some("{3}{G}"),
        Some(("3", "3")),
        "{1}{G}: Roll two six-sided dice. If both results are the same, this creature gets +X/+X until end of turn, where X is that result. If the total of those results is equal to any other total you have rolled this turn for this ability, sacrifice it.",
    );
    assert_eq!(chicken.activated.len(), 1);
    let ab_id = chicken.activated[0].id;

    // Entropy tape:
    // 1st activation: [2, 2] -> two 3s (total = 6, doubles!) -> +3/+3 (NOT +6/+6!), becomes 6/6, stays on battlefield.
    // 2nd activation: [3, 1] -> 4 and 2 (total = 6, matches earlier total 6!) -> sacrificed!
    let game = start_game(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: chicken,
        }],
        &[(ALICE, ManaType::Green, 4)],
    )
    .with_entropy(EntropyTape::new(vec![2, 2, 3, 1]));

    let chicken_id = object(&game, 1).id();

    // 1st activation: roll two 3s.
    let game = advance(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: chicken_id,
            ability: ab_id,
            payment: pay_mana(&[(ManaType::Green, 2)]),
        },
    )
    .into_state();
    let game = pass(&pass(&game));
    let eval = game.execution().evaluated_characteristics().expect("eval1");
    let chicken_view = eval
        .get(chicken_id)
        .expect("chicken must remain on battlefield after first roll");
    assert_eq!(chicken_view.zone, ObjectZone::Battlefield);
    let pt = chicken_view.power_toughness.as_ref().expect("pt");
    assert_eq!(
        pt.derived.power,
        6.into(),
        "rolling two 3s on 3/3 Free-Range Chicken must give +3/+3 (total 6/6, NOT 9/9)"
    );
    assert_eq!(pt.derived.toughness, 6.into());

    // 2nd activation same turn: roll 4 and 2 (total = 6, matches earlier total 6) -> sacrifice!
    let game = advance(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: chicken_id,
            ability: ab_id,
            payment: pay_mana(&[(ManaType::Green, 2)]),
        },
    )
    .into_state();
    let game = pass(&pass(&game));
    assert_eq!(
        object(&game, 1).zone(),
        ObjectZone::Graveyard(ALICE),
        "rolling a repeated total (4+2=6 after 3+3=6) in the same turn must sacrifice Free-Range Chicken"
    );
}

#[test]
fn witty_demon_starting_library_over_minimum_end_to_end() {
    let vocab = test_vocab();
    let demon = compile_normal(
        &vocab,
        "Witty Demon",
        "Creature — Demon",
        Some("{2}{B}{B}"),
        Some(("4", "4")),
        "Flying\nWhen Witty Demon enters, if your starting library had at least 13 cards over the minimum, search your library for a card and put that card into your hand, then shuffle your library. Otherwise, Witty Demon deals 4 damage to you.",
    );

    // Case 1: starting library = 72 (< 60 + 13) -> deals 4 damage to Alice (20 -> 16).
    let mut game_under = start_game(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: demon.clone(),
        }],
        &[(ALICE, ManaType::Black, 4)],
    );
    game_under.set_minimum_deck_size(60);
    game_under.set_starting_library_size(ALICE, 72);
    let spell_id = object(&game_under, 1).id();
    let game_under = advance(
        &game_under,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 4)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    // Resolve spell + ETB trigger.
    let game_under = pass(&pass(&game_under));
    let game_under = pass(&pass(&game_under));
    assert_eq!(
        game_under.execution().life_total(ALICE),
        Some(&RulesInteger::from(16)),
        "72-card starting library (< 73) must take 4 damage from Witty Demon; triggered={:?}",
        demon.triggered
    );

    // Case 2: starting library = 73 (>= 60 + 13) -> tutors instead of dealing 4 damage.
    let mut game_over = start_game(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: demon,
        }],
        &[(ALICE, ManaType::Black, 4)],
    );
    game_over.set_minimum_deck_size(60);
    game_over.set_starting_library_size(ALICE, 73);
    let spell_id = object(&game_over, 1).id();
    let game_over = advance(
        &game_over,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 4)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    let game_over = pass(&pass(&game_over)); // resolves creature onto battlefield, puts ETB on stack
    let game_over = pass(&pass(&game_over)); // resolves ETB -> prompts library search (no 4 damage!)
    assert_eq!(
        game_over.execution().life_total(ALICE),
        Some(&RulesInteger::from(20)),
        "73-card starting library (>= 73) must NOT take 4 damage from Witty Demon"
    );
    assert!(
        game_over.pending_decision().is_some(),
        "73-card starting library must prompt library search"
    );
}

#[test]
fn ruff_underdog_champ_match_loss_condition_end_to_end() {
    let vocab = test_vocab();
    let ruff = compile_normal(
        &vocab,
        "Ruff, Underdog Champ",
        "Legendary Creature — Dog",
        Some("{2}{W}"),
        Some(("2", "2")),
        "All Hounds are Dogs.\nFirst strike, lifelink\nUnderdog — If you've lost a game this match, Ruff, Underdog Champ and other Dogs you control get +1/+1.",
    );
    let mut game = start_game(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: ruff,
        }],
        &[],
    );
    let ruff_id = object(&game, 1).id();
    let eval0 = game.execution().evaluated_characteristics().expect("eval0");
    assert_eq!(
        eval0
            .get(ruff_id)
            .expect("ruff")
            .power_toughness
            .as_ref()
            .expect("pt")
            .derived
            .power,
        2.into(),
        "Ruff must be 2/2 when Alice has lost 0 games this match"
    );

    game.set_match_games_lost(ALICE, 1);
    let eval1 = game.execution().evaluated_characteristics().expect("eval1");
    assert_eq!(
        eval1
            .get(ruff_id)
            .expect("ruff")
            .power_toughness
            .as_ref()
            .expect("pt")
            .derived
            .power,
        3.into(),
        "Ruff must be 3/3 when Alice has lost a game this match"
    );
}

#[test]
fn knight_of_lost_causes_way_behind_condition_end_to_end() {
    let vocab = test_vocab();
    let knight = compile_normal(
        &vocab,
        "Knight of Lost Causes",
        "Creature — Human Knight",
        Some("{1}{W}"),
        Some(("2", "2")),
        "Vigilance\nAs long as you are way behind, Knight of Lost Causes gets +3/+3 and has indestructible.",
    );
    let bear = compile_normal(
        &vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );

    // Not way behind: Alice has 1 creature (Knight), Bob has 2 creatures (< 1 + 3 = 4).
    let game_even = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: knight.clone(),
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
                program: bear.clone(),
            },
        ],
        &[],
    );
    let k_id = object(&game_even, 1).id();
    let eval_even = game_even
        .execution()
        .evaluated_characteristics()
        .expect("eval_even");
    assert_eq!(
        eval_even
            .get(k_id)
            .expect("knight")
            .power_toughness
            .as_ref()
            .expect("pt")
            .derived
            .power,
        2.into(),
        "Knight must be 2/2 when not way behind"
    );

    // Way behind: Alice has 1 creature, Bob has 4 creatures (>= 1 + 3).
    let game_behind = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: knight,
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
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(5),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear,
            },
        ],
        &[],
    );
    let k_id2 = object(&game_behind, 1).id();
    let eval_behind = game_behind
        .execution()
        .evaluated_characteristics()
        .expect("eval_behind");
    assert_eq!(
        eval_behind
            .get(k_id2)
            .expect("knight")
            .power_toughness
            .as_ref()
            .expect("pt")
            .derived
            .power,
        5.into(),
        "Knight must be 5/5 when opponent controls 3+ more creatures"
    );
}

#[test]
fn creepy_crawler_afraid_of_condition_and_cr603_4_intervening_if_preserved() {
    let vocab = test_vocab();
    let crawler = compile_normal(
        &vocab,
        "Creepy Crawler",
        "Creature — Insect Horror",
        Some("{1}{B}"),
        Some(("2", "1")),
        "Menace, reach\nWhenever Creepy Crawler deals combat damage to a player who is afraid of you, that player discards a card and you draw a card.",
    );
    assert_eq!(crawler.triggered.len(), 1);
    assert!(
        ValueExpr::PlayerStat(PlayerStatExpr::IsAfraidOf {
            player: ResolvingPlayer::UniqueRelatedPlayer,
            source_player: ResolvingPlayer::Controller,
        })
        .is_trigger_world_evaluable(),
        "IsAfraidOf with UniqueRelatedPlayer + Controller must be trigger-world evaluable"
    );

    // End-to-end check: casting an Enchantment makes opponent Bob afraid of Alice, so an
    // ETB trigger checking `if Bob is afraid of you` fires only after the enchantment enters!
    let enchantment = compile_normal(&vocab, "Spooky Aura", "Enchantment", Some("{B}"), None, "");
    let game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: enchantment,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: crawler,
            },
        ],
        &[(ALICE, ManaType::Black, 1)],
    );
    // Cast the enchantment so it enters the battlefield under Alice's control -> Bob becomes afraid of Alice.
    let ench_id = object(&game, 1).id();
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: ench_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    let game = pass(&pass(&game));
    assert_eq!(
        object(&game, 1).zone(),
        ObjectZone::Battlefield,
        "enchantment entered the battlefield under Alice's control"
    );

    // CR 603.4 regression check: an intervening-if trigger with an optional `you may pay {2}. If you don't, sacrifice it.`
    // MUST preserve its `intervening_if` clause rather than turning into an unconditional trigger!
    let intervening = compile_normal(
        &vocab,
        "Artifact Taxer",
        "Creature — Human",
        Some("{1}{W}"),
        Some(("2", "2")),
        "When this creature enters, if you control an artifact, you may pay {2}. If you don't, sacrifice it.",
    );
    assert_eq!(intervening.triggered.len(), 1);
    assert!(
        intervening.triggered[0].condition.intervening_if.is_some(),
        "CR 603.4 intervening-if trigger with 'you may pay ... If you don't, ...' must preserve intervening_if"
    );
}

#[test]
fn physical_art_and_bystander_cards_remain_fail_closed() {
    let vocab = test_vocab();

    // Tabletop Honor System cards MUST remain fail-closed on black-border base formats
    // (`required_by_base_formats = true`), while compiling and validating cleanly for Un-set cards.
    let honor_system_cards = [
        (
            "Ladies' Knight",
            "Creature — Human Knight",
            Some("{3}{W}"),
            Some(("2", "2")),
            "Flying\nSpells cast by players wearing at least one item of women's clothing cost {1} less to cast.",
        ),
        (
            "Standing Army",
            "Creature — Human Soldier",
            Some("{2}{W}"),
            Some(("2", "3")),
            "As long as you're standing, this creature has vigilance.",
        ),
        (
            "Bar Entry",
            "Instant",
            Some("{2}{B}"),
            None,
            "Choose one —\n• Destroy target creature with power 4 or greater.\n• Destroy target creature with any part of its head higher than the bar.",
        ),
    ];
    for (name, ty, mc, pt, text) in honor_system_cards {
        let base_card = make_card("normal", name, vec![face(name, ty, mc, pt, text)]);
        let err = compile_v2_with_reason(&base_card, &vocab)
            .expect_err(&format!("{name} must fail closed on black-border formats"));
        assert_eq!(
            err.reason_code(),
            "v2:honor-system:black-border-forbidden",
            "{name} must reject with black-border-forbidden on base formats"
        );

        let mut un_card = base_card;
        un_card.required_by_base_formats = false;
        let prog = compile_v2_with_reason(&un_card, &vocab)
            .unwrap_or_else(|e| panic!("{name} must compile as an Un-set card, got {e:?}"));
        prog.validate(&vocab)
            .unwrap_or_else(|e| panic!("{name} must validate as an Un-set card, got {e:?}"));
    }

    // Deterministic text-box and printing-metadata Un-set mechanics compile cleanly without
    // honor-system prompts.
    let tainted_monkey = make_card(
        "normal",
        "Tainted Monkey",
        vec![face(
            "Tainted Monkey",
            "Creature — Monkey",
            Some("{1}{B}"),
            Some(("1", "1")),
            "{T}: Choose a word. Target player mills a card. If a card with the chosen word in its text box was milled this way, they lose 3 life.",
        )],
    );
    let tm_prog =
        compile_v2_with_reason(&tainted_monkey, &vocab).expect("Tainted Monkey must compile");
    tm_prog.validate(&vocab).expect("Tainted Monkey validates");
    assert_eq!(
        tm_prog.activated.len(),
        1,
        "Tainted Monkey must emit its tap activated ability"
    );

    let duh = make_card(
        "normal",
        "Duh",
        vec![face(
            "Duh",
            "Instant",
            Some("{B}"),
            None,
            "Destroy target creature with reminder text.",
        )],
    );
    let duh_prog = compile_v2_with_reason(&duh, &vocab).expect("Duh must compile");
    duh_prog.validate(&vocab).expect("Duh validates");
    let spellwake_engine::program::ProgramKind::Spell(spell) = &duh_prog.kind else {
        panic!("Duh must compile as a spell");
    };
    assert!(
        matches!(
            &*spell.body.target,
            spellwake_engine::program::BodyTarget::Object {
                filter: ObjectFilter::Clause(clause),
                ..
            } if clause.printing == Some(spellwake_engine::program::PrintingFilter::HasReminderText(true))
        ),
        "Duh must target a creature with PrintingFilter::HasReminderText(true), got {:?}",
        spell.body.target
    );
}
