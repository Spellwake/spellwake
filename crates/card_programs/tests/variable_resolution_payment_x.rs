//! End-to-end regression tests for Stage 3 bug cluster `14_variable_resolution_payment_x`.
//!
//! Compiles real Scryfall Oracle texts through `spellwake-oracle-compiler` ->
//! `spellwake-card-programs` (`compile_custom_card`) -> live `GameState` execution,
//! verifying:
//! 1. `variable_resolution_payment_does_not_bind_chosen_x` / `variable_resolution_payment_x_not_bound`
//!    (Elenda and Azor, Hero of Leina Tower, Stark's Ingenuity, Hollow Specter, Tilonalli's Summoner)
//! 2. `etb_chosen_x_evaluates_zero`
//!    (Kangee, Aerie Keeper; Knickknack Ouphe including `BoundFiltered` with `mana_value: AtMostX`)
//! 3. `unbound_chosen_x_counter_move`
//!    (Tester of the Tangential: variable `{X}` payment -> reflexive trigger moving X +1/+1 counters)

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardCompiled, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{RulesInteger, creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    combat::{AttackDeclaration, CombatDecision, CombatRules},
    effects::{
        CounterKind, DecisionReply, OptionalEffectChoice, Program, ResolutionPaymentReply, SeedCard,
    },
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    land::BasicLandType,
    mana::{CastingPayment, FloatingMana, ManaAbilityRef, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    toolbox::{PromptChoiceReply, ResolvedPromptDomain},
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);

#[derive(Deserialize)]
struct FixtureVocabularySource {
    sha256: String,
    rules_revision: String,
}

#[derive(Deserialize)]
struct FixtureVocabularyEntry {
    canonical_label: String,
}

#[derive(Deserialize)]
struct FixtureVocabularyInput {
    source: FixtureVocabularySource,
    entries: Vec<FixtureVocabularyEntry>,
}

fn load_vocab() -> Arc<CreatureTypeVocabulary> {
    let bytes = include_bytes!("../../content/tests/fixtures/creature-vocabulary.input.json");
    let fixture: FixtureVocabularyInput =
        serde_json::from_slice(bytes).expect("parse creature vocabulary fixture");
    let members: Vec<String> = fixture
        .entries
        .into_iter()
        .map(|e| e.canonical_label)
        .collect();
    let mut sha = [0u8; 32];
    for (i, slot) in sha.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&fixture.source.sha256[i * 2..i * 2 + 2], 16).expect("hex byte");
    }
    Arc::new(
        CreatureTypeVocabulary::new(fixture.source.rules_revision, sha, members)
            .expect("construct CreatureTypeVocabulary"),
    )
}

fn compile_single(
    name: &str,
    mana_cost: Option<&str>,
    type_line: &str,
    oracle_text: &str,
    pt: Option<(&str, &str)>,
) -> CustomCardCompiled {
    let input = CustomCardCompileInput {
        layout: "normal".to_owned(),
        rarity: "rare".to_owned(),
        faces: vec![CustomCardFaceRules {
            name: name.to_owned(),
            mana_cost: mana_cost.map(str::to_owned),
            type_line: type_line.to_owned(),
            oracle_text: oracle_text.to_owned(),
            power: pt.map(|(p, _)| p.to_owned()),
            toughness: pt.map(|(_, t)| t.to_owned()),
            loyalty: None,
            defense: None,
            color_indicator: None,
        }],
        set_plugin: None,
    };
    let vocab = load_vocab();
    std::thread::Builder::new()
        .stack_size(32 * 1024 * 1024)
        .spawn(move || compile_custom_card(&input, &vocab))
        .expect("spawn compiler thread")
        .join()
        .expect("join compiler thread")
}

fn compile_program(
    name: &str,
    mana_cost: Option<&str>,
    type_line: &str,
    oracle_text: &str,
    pt: Option<(&str, &str)>,
) -> Program {
    let compiled = compile_single(name, mana_cost, type_line, oracle_text, pt);
    *compiled.program.unwrap_or_else(|| {
        panic!(
            "{name} must compile and lower cleanly; report={:?}",
            compiled.report
        )
    })
}

fn setup_game_at(
    cards: Vec<SeedCard>,
    mana: Vec<FloatingMana>,
    turn_start: TurnStart,
) -> GameState {
    let vocab = load_vocab();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "release".into(),
        vocab.rules_revision().into(),
        "catalogue".into(),
        "programs".into(),
        "variable-resolution-payment-x-e2e".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let battlefield_order = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let seed = GameSeed::with_uniform_life(
        vec![ALICE, BOB],
        ALICE,
        cards,
        battlefield_order,
        mana,
        20.into(),
        CombatRules::UnrestrictedFreeForAll,
        vocab,
        names,
    );
    GameState::initialize_scheduled(GameId(2014), context, seed, turn_start)
        .expect("init")
        .into_state()
        .with_entropy(spellwake_engine::shuffle::EntropyTape::new(vec![1; 64]))
}

fn setup_game(cards: Vec<SeedCard>, mana: Vec<FloatingMana>) -> GameState {
    setup_game_at(
        cards,
        mana,
        TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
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

fn obj(game: &GameState, card: u64) -> ObjectId {
    game.execution()
        .window()
        .cards()
        .current_identity(CardId(card))
        .unwrap_or_else(|| panic!("CardId({card}) not found"))
}

fn submit(game: &GameState, actor: SeatId, command: GameCommand) -> GameState {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command: command.clone(),
    })
    .unwrap_or_else(|e| panic!("command {command:?} by {actor:?} failed: {e:?}"))
    .into_state()
}

fn reply(game: &GameState, actor: SeatId, choice: DecisionReply) -> GameState {
    let decision = game
        .pending_decision()
        .expect("expected pending decision")
        .id();
    submit(game, actor, GameCommand::Reply { decision, choice })
}

fn mana_payment(entries: &[(ManaType, i64)]) -> ManaPayment {
    let spend = entries
        .iter()
        .map(|&(mana_type, amount)| ManaSpend {
            mana_type,
            amount: RulesInteger::from(amount),
        })
        .collect();
    ManaPayment {
        spend,
        from_lots: Default::default(),
    }
}

fn pay(entries: &[(ManaType, i64)]) -> Option<ManaPayment> {
    Some(mana_payment(entries))
}

fn floating(player: SeatId, mana_type: ManaType, amount: i64) -> FloatingMana {
    FloatingMana {
        player,
        mana_type,
        amount: RulesInteger::from(amount),
    }
}

fn priority_holder(game: &GameState) -> SeatId {
    match game.execution().window().phase() {
        WindowPhase::Priority(PriorityPhase::Ready { holder })
        | WindowPhase::Priority(PriorityPhase::RequiresChecks { candidate: holder }) => holder,
        other => panic!(
            "expected priority, got {other:?}, pending={:?}",
            game.pending_decision()
        ),
    }
}

fn resolve_stack(mut game: GameState) -> GameState {
    for _ in 0..40 {
        if game.pending_decision().is_some() {
            return game;
        }
        if game.execution().window().entries().is_empty()
            && matches!(
                game.execution().window().phase(),
                WindowPhase::Priority(PriorityPhase::Ready { .. })
            )
        {
            return game;
        }
        let holder = priority_holder(&game);
        game = submit(&game, holder, GameCommand::Pass);
    }
    panic!("stack did not drain within 40 passes");
}

fn resolve_stack_ordering_triggers(mut game: GameState) -> GameState {
    for _ in 0..60 {
        if let Some(dec) = game.pending_decision() {
            match dec.frame() {
                RuleFrame::Triggers(order) => {
                    let ids = order.instances().to_vec();
                    let chooser = dec.chooser();
                    game = reply(&game, chooser, DecisionReply::OrderTriggers(ids));
                    continue;
                }
                _ => return game,
            }
        }
        if game.execution().window().entries().is_empty()
            && matches!(
                game.execution().window().phase(),
                WindowPhase::Priority(PriorityPhase::Ready { .. })
            )
        {
            return game;
        }
        let holder = priority_holder(&game);
        game = submit(&game, holder, GameCommand::Pass);
    }
    panic!("stack did not drain within 60 passes");
}

fn advance_to_attackers_decision(mut game: GameState) -> GameState {
    for _ in 0..80 {
        if let Some(dec) = game.pending_decision() {
            match dec.frame() {
                RuleFrame::Combat(CombatDecision::Attackers(_)) if dec.chooser() == ALICE => {
                    return game;
                }
                RuleFrame::Combat(CombatDecision::Attackers(_)) => {
                    let chooser = dec.chooser();
                    game = reply(&game, chooser, DecisionReply::DeclareAttackers(Vec::new()));
                    continue;
                }
                RuleFrame::Combat(CombatDecision::Blockers(_)) => {
                    let chooser = dec.chooser();
                    game = reply(&game, chooser, DecisionReply::DeclareBlockers(Vec::new()));
                    continue;
                }
                RuleFrame::OptionalEffect(_) => {
                    let chooser = dec.chooser();
                    game = reply(
                        &game,
                        chooser,
                        DecisionReply::OptionalEffect(OptionalEffectChoice::Decline),
                    );
                    continue;
                }
                other => {
                    panic!("unexpected pending decision while advancing to attackers: {other:?}")
                }
            }
        }
        let holder = priority_holder(&game);
        game = submit(&game, holder, GameCommand::Pass);
    }
    panic!("did not reach Alice's DeclareAttackers decision");
}

fn hand_count(game: &GameState, seat: SeatId) -> usize {
    game.execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Hand(seat))
        .count()
}

fn forest_program() -> Program {
    compile_program("Forest", None, "Basic Land — Forest", "", None)
}

#[test]
fn elenda_and_azor_variable_attack_payment_draws_x_cards() {
    let elenda = compile_program(
        "Elenda and Azor",
        Some("{3}{W}{U}{B}"),
        "Legendary Creature — Vampire Knight Sphinx",
        "Flying, ward {2}\nWhenever Elenda and Azor attacks, you may pay {X}{W}{U}{B}. If you do, draw X cards.\nAt the beginning of each end step, you may pay 4 life. If you do, create a number of 1/1 black Vampire Knight creature tokens with lifelink equal to the number of cards you've drawn this turn.",
        Some(("6", "6")),
    );
    let plains = compile_program("Plains", None, "Basic Land — Plains", "", None);
    let island = compile_program("Island", None, "Basic Land — Island", "", None);
    let swamp = compile_program("Swamp", None, "Basic Land — Swamp", "", None);
    let mut cards = vec![
        seed(
            1,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            elenda,
        ),
        seed(
            10,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            plains,
        ),
        seed(
            11,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            island.clone(),
        ),
        seed(
            12,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            swamp,
        ),
        seed(
            13,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            island.clone(),
        ),
        seed(
            14,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            island,
        ),
    ];
    for i in 2..=6 {
        cards.push(seed(
            i,
            ALICE,
            ObjectDestination::LibraryTop,
            forest_program(),
        ));
    }
    for i in 20..=23 {
        cards.push(seed(
            i,
            BOB,
            ObjectDestination::LibraryTop,
            forest_program(),
        ));
    }
    let game = setup_game_at(
        cards,
        vec![],
        TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
    );
    let elenda_id = obj(&game, 1);
    let game = advance_to_attackers_decision(game);
    let initial_hand = hand_count(&game, ALICE);
    let game = reply(
        &game,
        ALICE,
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker: elenda_id,
            defender: BOB,
            defending_planeswalker: None,
        }]),
    );
    // Tap lands for {2}{W}{U}{B} (W + 3U + B) while attack trigger is on the stack.
    let game = submit(
        &game,
        ALICE,
        GameCommand::ActivateMana {
            source: obj(&game, 10),
            ability: ManaAbilityRef::BasicLand(BasicLandType::Plains),
        },
    );
    let game = submit(
        &game,
        ALICE,
        GameCommand::ActivateMana {
            source: obj(&game, 11),
            ability: ManaAbilityRef::BasicLand(BasicLandType::Island),
        },
    );
    let game = submit(
        &game,
        ALICE,
        GameCommand::ActivateMana {
            source: obj(&game, 12),
            ability: ManaAbilityRef::BasicLand(BasicLandType::Swamp),
        },
    );
    let game = submit(
        &game,
        ALICE,
        GameCommand::ActivateMana {
            source: obj(&game, 13),
            ability: ManaAbilityRef::BasicLand(BasicLandType::Island),
        },
    );
    let game = submit(
        &game,
        ALICE,
        GameCommand::ActivateMana {
            source: obj(&game, 14),
            ability: ManaAbilityRef::BasicLand(BasicLandType::Island),
        },
    );
    let game = resolve_stack(game);
    match game.pending_decision().expect("payment prompt").frame() {
        RuleFrame::ResolutionPayment(frame) => {
            assert!(frame.variable(), "Elenda and Azor payment must be variable");
        }
        other => panic!("expected ResolutionPayment, got {other:?}"),
    }
    let game = reply(
        &game,
        ALICE,
        DecisionReply::ResolutionPayment(ResolutionPaymentReply::Pay(mana_payment(&[
            (ManaType::White, 1),
            (ManaType::Blue, 3),
            (ManaType::Black, 1),
        ]))),
    );
    let game = resolve_stack(game);
    assert_eq!(
        hand_count(&game, ALICE),
        initial_hand + 2,
        "paying {{2}}{{W}}{{U}}{{B}} (X=2) must draw 2 cards"
    );
}

#[test]
fn hero_of_leina_tower_variable_heroic_payment_adds_x_counters() {
    let hero = compile_program(
        "Hero of Leina Tower",
        Some("{G}"),
        "Creature — Human Warrior",
        "Heroic — Whenever you cast a spell that targets Hero of Leina Tower, you may pay {X}. If you do, put X +1/+1 counters on Hero of Leina Tower.",
        Some(("1", "1")),
    );
    let giant_growth = compile_program(
        "Giant Growth",
        Some("{G}"),
        "Instant",
        "Target creature gets +3/+3 until end of turn.",
        None,
    );
    let game = setup_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                hero,
            ),
            seed(2, ALICE, ObjectDestination::Hand, giant_growth),
        ],
        vec![floating(ALICE, ManaType::Green, 5)],
    );
    let hero_id = obj(&game, 1);
    let growth_id = obj(&game, 2);
    let payment = CastingPayment {
        mana: pay(&[(ManaType::Green, 1)]),
        ..Default::default()
    };
    let game = submit(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: growth_id,
            target: Some(TargetRef::Object(hero_id)),
            payment,
        },
    );
    let game = resolve_stack(game);
    match game
        .pending_decision()
        .expect("heroic payment prompt")
        .frame()
    {
        RuleFrame::ResolutionPayment(frame) => {
            assert!(frame.variable(), "Heroic payment must be variable");
        }
        other => panic!("expected ResolutionPayment, got {other:?}"),
    }
    let game = reply(
        &game,
        ALICE,
        DecisionReply::ResolutionPayment(ResolutionPaymentReply::Pay(mana_payment(&[(
            ManaType::Green,
            3,
        )]))),
    );
    let game = resolve_stack(game);
    let counters = game
        .execution()
        .power_toughness_counters(hero_id)
        .expect("hero on battlefield");
    assert_eq!(
        counters.plus_one,
        RulesInteger::from(3),
        "paying {{G}}{{G}}{{G}} (X=3) must put 3 +1/+1 counters on Hero of Leina Tower"
    );
}

#[test]
fn starks_ingenuity_variable_etb_payment_draws_x_and_triggers_counters() {
    let ingenuity = compile_program(
        "Stark's Ingenuity",
        Some("{1}{U}"),
        "Enchantment — Aura",
        "Enchant creature you control\nWhen this Aura enters, you may pay {X}. If you do, draw X cards.\nWhenever you draw a card, put a +1/+1 counter on enchanted creature.",
        None,
    );
    let bear = compile_program(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );
    let mut cards = vec![
        seed(
            1,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            bear,
        ),
        seed(2, ALICE, ObjectDestination::Hand, ingenuity),
    ];
    for i in 3..=7 {
        cards.push(seed(
            i,
            ALICE,
            ObjectDestination::LibraryTop,
            forest_program(),
        ));
    }
    let game = setup_game(
        cards,
        vec![
            floating(ALICE, ManaType::Blue, 4),
            floating(ALICE, ManaType::Colourless, 1),
        ],
    );
    let bear_id = obj(&game, 1);
    let aura_id = obj(&game, 2);
    let payment = CastingPayment {
        mana: pay(&[(ManaType::Blue, 1), (ManaType::Colourless, 1)]),
        ..Default::default()
    };
    let game = submit(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: aura_id,
            target: Some(TargetRef::Object(bear_id)),
            payment,
        },
    );
    let game = resolve_stack(game);
    match game.pending_decision().expect("ETB payment prompt").frame() {
        RuleFrame::ResolutionPayment(frame) => {
            assert!(
                frame.variable(),
                "Stark's Ingenuity payment must be variable"
            );
        }
        other => panic!("expected ResolutionPayment, got {other:?}"),
    }
    let game = reply(
        &game,
        ALICE,
        DecisionReply::ResolutionPayment(ResolutionPaymentReply::Pay(mana_payment(&[(
            ManaType::Blue,
            3,
        )]))),
    );
    let game = resolve_stack_ordering_triggers(game);
    assert_eq!(
        hand_count(&game, ALICE),
        3,
        "paying {{U}}{{U}}{{U}} (X=3) must draw 3 cards"
    );
    let counters = game
        .execution()
        .power_toughness_counters(bear_id)
        .expect("bear on battlefield");
    assert_eq!(
        counters.plus_one,
        RulesInteger::from(3),
        "drawing 3 cards must put 3 +1/+1 counters on enchanted creature"
    );
}

#[test]
fn hollow_specter_variable_combat_damage_payment_reveals_x_and_discards_one() {
    let specter = compile_program(
        "Hollow Specter",
        Some("{1}{B}{B}"),
        "Creature — Specter",
        "Flying\nWhenever Hollow Specter deals combat damage to a player, you may pay {X}. If you do, that player reveals X cards from their hand and you choose one of them. That player discards that card.",
        Some(("2", "2")),
    );
    let swamp = compile_program("Swamp", None, "Basic Land — Swamp", "", None);
    let game = setup_game_at(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                specter,
            ),
            seed(2, BOB, ObjectDestination::Hand, forest_program()),
            seed(3, BOB, ObjectDestination::Hand, forest_program()),
            seed(4, BOB, ObjectDestination::Hand, forest_program()),
            seed(
                5,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                swamp.clone(),
            ),
            seed(
                6,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                swamp,
            ),
            seed(10, ALICE, ObjectDestination::LibraryTop, forest_program()),
            seed(11, ALICE, ObjectDestination::LibraryTop, forest_program()),
            seed(12, BOB, ObjectDestination::LibraryTop, forest_program()),
            seed(13, BOB, ObjectDestination::LibraryTop, forest_program()),
        ],
        vec![],
        TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
    );
    let specter_id = obj(&game, 1);
    let swamp1 = obj(&game, 5);
    let swamp2 = obj(&game, 6);
    let game = advance_to_attackers_decision(game);
    let bob_hand_before = hand_count(&game, BOB);
    let mut game = reply(
        &game,
        ALICE,
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker: specter_id,
            defender: BOB,
            defending_planeswalker: None,
        }]),
    );
    // Pass through DeclareAttackers -> DeclareBlockers -> CombatDamage.
    for _ in 0..20 {
        if let Some(dec) = game.pending_decision() {
            match dec.frame() {
                RuleFrame::Combat(CombatDecision::Blockers(_)) => {
                    game = reply(&game, BOB, DecisionReply::DeclareBlockers(Vec::new()));
                    continue;
                }
                RuleFrame::ResolutionPayment(_) => break,
                other => panic!("unexpected pending decision during combat: {other:?}"),
            }
        }
        if game.turn().expect("turn").position().step == Step::CombatDamage
            && !game.execution().window().entries().is_empty()
        {
            // Tap two Swamps for {B}{B} before trigger resolves.
            game = submit(
                &game,
                ALICE,
                GameCommand::ActivateMana {
                    source: swamp1,
                    ability: ManaAbilityRef::BasicLand(BasicLandType::Swamp),
                },
            );
            game = submit(
                &game,
                ALICE,
                GameCommand::ActivateMana {
                    source: swamp2,
                    ability: ManaAbilityRef::BasicLand(BasicLandType::Swamp),
                },
            );
            game = resolve_stack(game);
            break;
        }
        let holder = priority_holder(&game);
        game = submit(&game, holder, GameCommand::Pass);
    }
    match game.pending_decision().expect("payment prompt").frame() {
        RuleFrame::ResolutionPayment(frame) => {
            assert!(frame.variable(), "Hollow Specter payment must be variable");
        }
        other => panic!("expected ResolutionPayment, got {other:?}"),
    }
    let game = reply(
        &game,
        ALICE,
        DecisionReply::ResolutionPayment(ResolutionPaymentReply::Pay(mana_payment(&[(
            ManaType::Black,
            2,
        )]))),
    );
    let bob_card_2 = obj(&game, 2);
    let bob_card_3 = obj(&game, 3);
    match game.pending_decision().expect("reveal prompt").frame() {
        RuleFrame::PromptChoice(frame) => {
            assert_eq!(frame.chooser, BOB);
            match &frame.domain {
                ResolvedPromptDomain::Objects { min, max, .. } => {
                    assert_eq!(
                        *min, 2,
                        "opponent must be prompted to reveal X=2 cards, not 0"
                    );
                    assert_eq!(*max, 2);
                }
                other => panic!("expected Objects domain for Bob's reveal, got {other:?}"),
            }
        }
        other => panic!("expected PromptChoice for Bob's reveal, got {other:?}"),
    }
    let game = reply(
        &game,
        BOB,
        DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![bob_card_2, bob_card_3])),
    );
    match game
        .pending_decision()
        .expect("discard choice prompt")
        .frame()
    {
        RuleFrame::PromptChoice(frame) => {
            assert_eq!(frame.chooser, ALICE);
            match &frame.domain {
                ResolvedPromptDomain::Objects { min, max, .. } => {
                    assert_eq!(*min, 1);
                    assert_eq!(*max, 1);
                }
                other => {
                    panic!("expected Objects domain for Alice's discard choice, got {other:?}")
                }
            }
        }
        other => panic!("expected PromptChoice for Alice's discard choice, got {other:?}"),
    }
    let game = reply(
        &game,
        ALICE,
        DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![bob_card_2])),
    );
    let game = resolve_stack(game);
    assert_eq!(
        hand_count(&game, BOB),
        bob_hand_before - 1,
        "Bob must have discarded 1 of the 2 revealed cards"
    );
}

#[test]
fn tilonallis_summoner_variable_attack_payment_creates_x_tokens() {
    let summoner = compile_program(
        "Tilonalli's Summoner",
        Some("{1}{R}"),
        "Creature — Human Shaman",
        "Ascend\nWhenever Tilonalli's Summoner attacks, you may pay {X}{R}. If you do, create X 1/1 red Elemental creature tokens that are tapped and attacking. At the beginning of the next end step, exile those tokens unless you have the city's blessing.",
        Some(("1", "1")),
    );
    let mountain = compile_program("Mountain", None, "Basic Land — Mountain", "", None);
    let game = setup_game_at(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                summoner,
            ),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                mountain.clone(),
            ),
            seed(
                3,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                mountain.clone(),
            ),
            seed(
                4,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                mountain,
            ),
            seed(10, ALICE, ObjectDestination::LibraryTop, forest_program()),
            seed(11, ALICE, ObjectDestination::LibraryTop, forest_program()),
            seed(12, BOB, ObjectDestination::LibraryTop, forest_program()),
            seed(13, BOB, ObjectDestination::LibraryTop, forest_program()),
        ],
        vec![],
        TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
    );
    let summoner_id = obj(&game, 1);
    let game = advance_to_attackers_decision(game);
    let game = reply(
        &game,
        ALICE,
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker: summoner_id,
            defender: BOB,
            defending_planeswalker: None,
        }]),
    );
    let game = submit(
        &game,
        ALICE,
        GameCommand::ActivateMana {
            source: obj(&game, 2),
            ability: ManaAbilityRef::BasicLand(BasicLandType::Mountain),
        },
    );
    let game = submit(
        &game,
        ALICE,
        GameCommand::ActivateMana {
            source: obj(&game, 3),
            ability: ManaAbilityRef::BasicLand(BasicLandType::Mountain),
        },
    );
    let game = submit(
        &game,
        ALICE,
        GameCommand::ActivateMana {
            source: obj(&game, 4),
            ability: ManaAbilityRef::BasicLand(BasicLandType::Mountain),
        },
    );
    let game = resolve_stack(game);
    match game.pending_decision().expect("payment prompt").frame() {
        RuleFrame::ResolutionPayment(frame) => {
            assert!(
                frame.variable(),
                "Tilonalli's Summoner payment must be variable"
            );
        }
        other => panic!("expected ResolutionPayment, got {other:?}"),
    }
    let mut game = reply(
        &game,
        ALICE,
        DecisionReply::ResolutionPayment(ResolutionPaymentReply::Pay(mana_payment(&[(
            ManaType::Red,
            3,
        )]))),
    );
    // Answer simultaneous token timestamp ordering (and defender if prompted).
    for _ in 0..8 {
        let Some(dec) = game.pending_decision() else {
            break;
        };
        match dec.frame() {
            RuleFrame::TimestampOrder(order) => {
                let members: Vec<_> = order.members().iter().map(|m| m.member).collect();
                assert_eq!(
                    members.len(),
                    2,
                    "paying {{R}}{{R}}{{R}} (X=2 + {{R}}) must create 2 Elemental tokens"
                );
                game = reply(&game, ALICE, DecisionReply::TimestampOrder(members));
            }
            RuleFrame::TokenDefender(_) => {
                game = reply(
                    &game,
                    ALICE,
                    DecisionReply::TokenDefender(TargetRef::Player(BOB)),
                );
            }
            other => panic!("unexpected decision after Tilonalli payment: {other:?}"),
        }
    }
    let game = resolve_stack(game);
    let bf_count = game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Battlefield)
        .count();
    assert_eq!(
        bf_count, 6,
        "paying {{R}}{{R}}{{R}} (X=2 + {{R}}) must create 2 Elemental tokens alongside Tilonalli's Summoner and 3 Mountains"
    );
}

#[test]
fn kangee_aerie_keeper_kicked_etb_adds_x_feather_counters_and_buffs_birds() {
    let kangee = compile_program(
        "Kangee, Aerie Keeper",
        Some("{2}{W}{U}"),
        "Legendary Creature — Bird Wizard",
        "Kicker {X}{2}\nFlying\nWhen Kangee, Aerie Keeper enters, if it was kicked, put X feather counters on it.\nOther Bird creatures get +1/+1 for each feather counter on Kangee, Aerie Keeper.",
        Some(("2", "2")),
    );
    let storm_crow = compile_program(
        "Storm Crow",
        Some("{1}{U}"),
        "Creature — Bird",
        "Flying",
        Some(("1", "2")),
    );
    let game = setup_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, kangee),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                storm_crow,
            ),
        ],
        vec![
            floating(ALICE, ManaType::White, 1),
            floating(ALICE, ManaType::Blue, 1),
            floating(ALICE, ManaType::Colourless, 7), // {2}{W}{U} + Kicker {X=3}{2}
        ],
    );
    let spell_id = obj(&game, 1);
    let mut payment = CastingPayment {
        mana: pay(&[
            (ManaType::White, 1),
            (ManaType::Blue, 1),
            (ManaType::Colourless, 7),
        ]),
        chosen_x: Some(RulesInteger::from(3)),
        ..Default::default()
    };
    payment.additional.insert(0, RulesInteger::from(1));
    let game = submit(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell_id,
            target: None,
            payment,
        },
    );
    let game = resolve_stack(game);
    let kangee_id = obj(&game, 1);
    let crow_id = obj(&game, 2);
    let feather = game
        .execution()
        .counters_of_kind(kangee_id, CounterKind::Feather);
    assert_eq!(
        feather,
        RulesInteger::from(3),
        "Kangee kicked with X=3 must get 3 feather counters"
    );
    let crow_chars = game
        .execution()
        .current_characteristics(crow_id)
        .expect("chars")
        .expect("crow on battlefield");
    let crow_pt = crow_chars.power_toughness.expect("crow has P/T");
    assert_eq!(
        (crow_pt.derived.power, crow_pt.derived.toughness),
        (RulesInteger::from(4), RulesInteger::from(5)),
        "Storm Crow (1/2) must get +3/+3 from Kangee's 3 feather counters"
    );
}

#[test]
fn knickknack_ouphe_etb_reveals_x_and_offers_mv_at_most_x_aura() {
    let ouphe = compile_program(
        "Knickknack Ouphe",
        Some("{X}{G}"),
        "Creature — Ouphe",
        "This creature enters with X +1/+1 counters on it.\nWhen this creature enters, reveal the top X cards of your library. You may put any number of Aura cards with mana value X or less from among them onto the battlefield. Then put all cards revealed this way that weren't put onto the battlefield on the bottom of your library in a random order.",
        Some(("0", "0")),
    );
    let eligible_aura = compile_program(
        "Eligible Aura",
        Some("{1}{G}"),
        "Enchantment — Aura",
        "Enchant creature\nEnchanted creature gets +1/+1.",
        None,
    );
    let expensive_aura = compile_program(
        "Expensive Aura",
        Some("{2}{G}"),
        "Enchantment — Aura",
        "Enchant creature\nEnchanted creature gets +2/+2.",
        None,
    );
    let game = setup_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, ouphe),
            seed(2, ALICE, ObjectDestination::LibraryTop, expensive_aura),
            seed(3, ALICE, ObjectDestination::LibraryTop, eligible_aura),
        ],
        vec![floating(ALICE, ManaType::Green, 3)], // X=2 + {G}
    );
    let spell_id = obj(&game, 1);
    let payment = CastingPayment {
        mana: pay(&[(ManaType::Green, 3)]),
        chosen_x: Some(RulesInteger::from(2)),
        ..Default::default()
    };
    let game = submit(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell_id,
            target: None,
            payment,
        },
    );
    let game = resolve_stack(game);
    let ouphe_id = obj(&game, 1);
    let counters = game
        .execution()
        .power_toughness_counters(ouphe_id)
        .expect("ouphe on battlefield");
    assert_eq!(
        counters.plus_one,
        RulesInteger::from(2),
        "Knickknack Ouphe must enter with 2 +1/+1 counters"
    );
    // OptionalSequence: take the optional "You may put any number of Aura cards..."
    let game = reply(
        &game,
        ALICE,
        DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
    );
    let eligible_id = obj(&game, 3);
    match game
        .pending_decision()
        .expect("aura selection prompt")
        .frame()
    {
        RuleFrame::PromptChoice(frame) => match &frame.domain {
            ResolvedPromptDomain::Objects { candidates, .. } => {
                assert_eq!(
                    candidates,
                    &vec![eligible_id],
                    "only the MV 2 Aura (not MV 3 Aura) must be offered for X=2"
                );
            }
            other => panic!("expected Objects prompt domain, got {other:?}"),
        },
        other => panic!("expected PromptChoice for eligible Auras, got {other:?}"),
    }
    let mut game = reply(
        &game,
        ALICE,
        DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![eligible_id])),
    );
    // CR 303.4f: An Aura put onto the battlefield without being cast prompts its controller
    // to choose a legal object to enchant (`Knickknack Ouphe`).
    if let Some(pending) = game.pending_decision() {
        match pending.frame() {
            RuleFrame::LinkedAuraChoice(frame) => {
                assert!(
                    frame.domain().contains(&TargetRef::Object(ouphe_id)),
                    "CR 303.4f Aura attachment prompt must offer Knickknack Ouphe"
                );
                game = reply(
                    &game,
                    ALICE,
                    DecisionReply::LinkedAuraChoice(TargetRef::Object(ouphe_id)),
                );
            }
            RuleFrame::PromptChoice(frame)
                if matches!(&frame.domain, ResolvedPromptDomain::Objects { .. }) =>
            {
                if let ResolvedPromptDomain::Objects { candidates, .. } = &frame.domain {
                    assert!(
                        candidates.contains(&ouphe_id),
                        "CR 303.4f Aura attachment prompt must offer Knickknack Ouphe"
                    );
                }
                game = reply(
                    &game,
                    ALICE,
                    DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![ouphe_id])),
                );
            }
            other => panic!("unexpected pending decision attaching Aura: {other:?}"),
        }
    }
    let game = resolve_stack(game);
    let expensive_now = obj(&game, 2);
    let eligible_now = obj(&game, 3);
    assert_eq!(
        game.execution()
            .window()
            .cards()
            .get(expensive_now)
            .expect("expensive aura exists")
            .zone(),
        ObjectZone::Library(ALICE),
        "MV 3 Aura (> X=2) must remain in Alice's library"
    );
    assert_ne!(
        game.execution()
            .window()
            .cards()
            .get(eligible_now)
            .expect("eligible aura exists")
            .zone(),
        ObjectZone::Library(ALICE),
        "MV 2 Aura (<= X=2) must have been moved out of Alice's library onto the battlefield"
    );
}

#[test]
fn tester_of_the_tangential_variable_payment_reflexive_moves_x_counters() {
    let tester = compile_program(
        "Tester of the Tangential",
        Some("{1}{U}"),
        "Creature — Djinn Wizard",
        "Increment\nAt the beginning of combat on your turn, you may pay {X}. When you do, move X +1/+1 counters from this creature onto another target creature.",
        Some(("1", "1")),
    );
    let bear = compile_program(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );
    let bless = compile_program(
        "Put Counters",
        Some("{G}"),
        "Sorcery",
        "Put three +1/+1 counters on target creature.",
        None,
    );
    let island = compile_program("Island", None, "Basic Land — Island", "", None);
    let game = setup_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                tester,
            ),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                bear,
            ),
            seed(3, ALICE, ObjectDestination::Hand, bless),
            seed(
                4,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                island.clone(),
            ),
            seed(
                5,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                island,
            ),
        ],
        vec![floating(ALICE, ManaType::Green, 1)],
    );
    let tester_id = obj(&game, 1);
    let bear_id = obj(&game, 2);
    let bless_id = obj(&game, 3);
    let island1 = obj(&game, 4);
    let island2 = obj(&game, 5);
    let payment = CastingPayment {
        mana: pay(&[(ManaType::Green, 1)]),
        ..Default::default()
    };
    let game = submit(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: bless_id,
            target: Some(TargetRef::Object(tester_id)),
            payment,
        },
    );
    let game = resolve_stack(game);
    assert_eq!(
        game.execution()
            .power_toughness_counters(tester_id)
            .unwrap()
            .plus_one,
        RulesInteger::from(3),
        "setup: Tester should start with 3 +1/+1 counters"
    );
    // Advance from PrecombatMain into BeginningCombat so the trigger stacks.
    let mut game = game;
    for _ in 0..10 {
        if game.turn().expect("turn").position().step == Step::BeginningCombat {
            break;
        }
        let holder = priority_holder(&game);
        game = submit(&game, holder, GameCommand::Pass);
    }
    assert_eq!(
        game.turn().expect("turn").position().step,
        Step::BeginningCombat
    );
    // Tap both Islands for {U}{U} while the beginning-of-combat trigger is on the stack.
    let game = submit(
        &game,
        ALICE,
        GameCommand::ActivateMana {
            source: island1,
            ability: ManaAbilityRef::BasicLand(BasicLandType::Island),
        },
    );
    let game = submit(
        &game,
        ALICE,
        GameCommand::ActivateMana {
            source: island2,
            ability: ManaAbilityRef::BasicLand(BasicLandType::Island),
        },
    );
    let game = resolve_stack(game);
    match game.pending_decision().expect("payment prompt").frame() {
        RuleFrame::ResolutionPayment(frame) => {
            assert!(frame.variable(), "Tester payment must be variable");
        }
        other => panic!("expected ResolutionPayment, got {other:?}"),
    }
    let game = reply(
        &game,
        ALICE,
        DecisionReply::ResolutionPayment(ResolutionPaymentReply::Pay(mana_payment(&[(
            ManaType::Blue,
            2,
        )]))),
    );
    // Reflexive trigger ("When you do, move X +1/+1 counters from this creature onto another target creature.")
    // should prompt for its target.
    let game = match game
        .pending_decision()
        .expect("expected TriggerTarget prompt for reflexive trigger")
        .frame()
    {
        RuleFrame::TriggerTarget(_) => reply(
            &game,
            ALICE,
            DecisionReply::TriggerTarget(TargetRef::Object(bear_id)),
        ),
        other => panic!("expected TriggerTarget for reflexive trigger, got {other:?}"),
    };
    let game = resolve_stack(game);
    assert_eq!(
        game.execution()
            .power_toughness_counters(tester_id)
            .unwrap()
            .plus_one,
        RulesInteger::from(1),
        "Tester must have 3 - 2 = 1 +1/+1 counter remaining"
    );
    assert_eq!(
        game.execution()
            .power_toughness_counters(bear_id)
            .unwrap()
            .plus_one,
        RulesInteger::from(2),
        "target creature must have received X=2 +1/+1 counters"
    );
}
