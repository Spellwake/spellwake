//! Regression tests for Stage 3 cluster `09_lki_dies_kicker_case_solve`:
//! 1. `dies_trigger_counter_count_missing_lki`:
//!    Dies triggers reading `CounterCount` on `AbilitySource` / `TriggerSubject` use pre-death LKI
//!    (CR 608.2h): Chasm Skulker, Boss's Chauffeur, Big Mother Mouser.
//! 2. `kicked_etb_reads_kicker_count_not_entered_kicker_count`:
//!    Kicked permanent ETB triggers evaluate `EventValueKind::KickerCount` against the permanent's
//!    entered kicker state instead of the triggered ability's empty `kicker_choices` (CR 702.33d):
//!    Kor Aeronaut, Battlewing Mystic, Keldon Strike Team.
//! 3. `case_solve_trigger_missing_intervening_if_recheck`:
//!    Case end-step "To solve" triggers set `recheck_on_resolution: true` and do not solve if the
//!    condition becomes false before resolution (CR 719.3a / CR 603.4):
//!    Case of the Locked Hothouse, Case of the Trampled Garden.
//! 4. `died_this_turn_count_scans_battlefield`:
//!    Counts of permanents that died this turn query turn graveyard-arrival history with
//!    `from_battlefield_only: true` and respect `is_token` and previous controller (CR 608.2h):
//!    Rise of the Dread Marn, Gadrak the Crown-Scourge, Liliana's Standard Bearer.

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    characteristics::KeywordAbility,
    combat::CombatRules,
    effects::{DecisionReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, NativeCandidate, RuleFrame},
    mana::{CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, GameObject, ObjectDestination, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::Program,
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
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
) -> Program {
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
    let compiled = std::thread::Builder::new()
        .stack_size(32 * 1024 * 1024)
        .spawn(move || compile_custom_card(&input, &vocab))
        .expect("spawn compiler thread")
        .join()
        .expect("join compiler thread");
    assert!(
        compiled.program.is_some(),
        "expected {name} to compile cleanly, got report={:?}",
        compiled.report
    );
    *compiled.program.expect("compiled program")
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
    match game.execution().window().phase() {
        WindowPhase::Priority(PriorityPhase::Ready { holder }) => {
            advance(game, holder, GameCommand::Pass).into_state()
        }
        WindowPhase::Priority(PriorityPhase::RequiresChecks { candidate }) => {
            advance(game, candidate, GameCommand::Pass).into_state()
        }
        other => panic!(
            "expected priority, got {other:?}, pending={:?}",
            game.pending_decision()
        ),
    }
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

fn object(game: &GameState, card: u64) -> &GameObject {
    let cards = game.execution().window().cards();
    cards
        .get(cards.current_identity(CardId(card)).expect("card id"))
        .expect("object")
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

fn resolve_all(mut game: GameState) -> GameState {
    for _ in 0..40 {
        if let Some(pending) = game.pending_decision() {
            match pending.frame() {
                RuleFrame::TimestampOrder(order) => {
                    let members = order.members().iter().map(|m| m.member).collect();
                    game = reply(&game, DecisionReply::TimestampOrder(members));
                    continue;
                }
                RuleFrame::Triggers(order) => {
                    let ids = order.instances().to_vec();
                    game = reply(&game, DecisionReply::OrderTriggers(ids));
                    continue;
                }
                _ => break,
            }
        }
        if game.execution().window().entries().is_empty() {
            break;
        }
        game = pass(&game);
    }
    game
}

fn start_game(cards: Vec<SeedCard>, mana: &[(SeatId, ManaType, i64)], step: Step) -> GameState {
    let vocab = load_vocab();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "lki-dies-kicker-case-solve-test".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "lki-dies-kicker-case-solve-v1".into(),
        "lki-dies-kicker-case-solve-test".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let battlefield_order: Vec<CardId> = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    GameState::initialize_scheduled(
        GameId(1),
        context,
        GameSeed::with_uniform_life(
            vec![ALICE, BOB],
            ALICE,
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
        ),
        TurnStart { number: 2, step },
    )
    .expect("init game")
    .into_state()
}

fn seed(card: u64, owner: SeatId, destination: ObjectDestination, program: Program) -> SeedCard {
    SeedCard {
        card: CardId(card),
        owner,
        destination,
        program,
    }
}

fn plain_creature(name: &str, pt: (&str, &str)) -> Program {
    compile_single(name, Some("{1}"), "Creature — Human", "", Some(pt))
}

fn plain_land(name: &str) -> Program {
    compile_single(name, None, "Basic Land — Forest", "{T}: Add {G}.", None)
}

fn free_murder_spell() -> Program {
    compile_single(
        "Free Murder",
        Some("{0}"),
        "Instant",
        "Destroy target creature.",
        None,
    )
}

fn token_count_for(game: &GameState, controller: SeatId) -> usize {
    game.execution()
        .window()
        .cards()
        .iter()
        .filter(|o| {
            o.zone() == ObjectZone::Battlefield
                && o.is_token()
                && o.controller() == Some(controller)
        })
        .count()
}

fn hand_count(game: &GameState, seat: SeatId) -> usize {
    game.execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Hand(seat))
        .count()
}

fn advance_to_end_step_with_stack(mut game: GameState) -> GameState {
    for _ in 0..60 {
        if game.turn().is_some_and(|t| t.position().step == Step::End)
            && (!game.execution().window().entries().is_empty()
                || game.pending_decision().is_some())
        {
            break;
        }
        if matches!(
            game.pending_decision().map(|p| p.frame()),
            Some(RuleFrame::Combat(
                spellwake_engine::combat::CombatDecision::Attackers(_)
            ))
        ) {
            game = reply(&game, DecisionReply::DeclareAttackers(vec![]));
        } else {
            game = pass(&game);
        }
    }
    game
}

// ============================================================================
// 1. dies_trigger_counter_count_missing_lki
// ============================================================================

#[test]
fn chasm_skulker_dies_trigger_uses_lki_plus_one_counters() {
    let chasm_skulker = compile_single(
        "Chasm Skulker",
        Some("{2}{U}"),
        "Creature — Squid Horror",
        "Whenever you draw a card, put a +1/+1 counter on Chasm Skulker.\nWhen Chasm Skulker dies, create X 1/1 blue Squid creature tokens with islandwalk, where X is the number of +1/+1 counters on Chasm Skulker.",
        Some(("1", "1")),
    );
    let draw_two = compile_single(
        "Divination",
        Some("{1}{U}"),
        "Sorcery",
        "Draw two cards.",
        None,
    );
    let mut game = start_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                chasm_skulker,
            ),
            seed(2, ALICE, ObjectDestination::Hand, draw_two),
            seed(3, ALICE, ObjectDestination::Hand, free_murder_spell()),
            seed(
                4,
                ALICE,
                ObjectDestination::LibraryTop,
                plain_land("Island A"),
            ),
            seed(
                5,
                ALICE,
                ObjectDestination::LibraryTop,
                plain_land("Island B"),
            ),
        ],
        &[(ALICE, ManaType::Blue, 1), (ALICE, ManaType::Colourless, 1)],
        Step::PrecombatMain,
    );

    // Cast Divination to draw 2 cards -> puts 2 +1/+1 counters on Chasm Skulker.
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 2).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_all(game);

    // Destroy Chasm Skulker -> dies trigger must create 2 Squid tokens via LKI.
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 3).id(),
            target: Some(TargetRef::Object(object(&game, 1).id())),
            payment: CastingPayment::default(),
        },
    )
    .into_state();
    game = resolve_all(game);

    assert_eq!(object(&game, 1).zone(), ObjectZone::Graveyard(ALICE));
    assert_eq!(
        token_count_for(&game, ALICE),
        2,
        "Chasm Skulker dying with 2 +1/+1 counters must create 2 Squid tokens via CR 608.2h LKI"
    );
}

#[test]
fn big_mother_mouser_dies_trigger_uses_lki_plus_one_counters() {
    let mouser = compile_single(
        "Big Mother Mouser",
        Some("{3}{U}"),
        "Artifact Creature — Robot",
        "Big Mother Mouser enters with two +1/+1 counters on it.\nWhenever Big Mother Mouser attacks, double the number of +1/+1 counters on it.\nWhen Big Mother Mouser dies, create a 1/1 colorless Robot artifact creature token for each +1/+1 counter on it.",
        Some(("0", "0")),
    );
    let mut game = start_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, mouser),
            seed(2, ALICE, ObjectDestination::Hand, free_murder_spell()),
        ],
        &[(ALICE, ManaType::Blue, 1), (ALICE, ManaType::Colourless, 3)],
        Step::PrecombatMain,
    );

    // Cast Big Mother Mouser -> enters with 2 +1/+1 counters.
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1), (ManaType::Colourless, 3)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_all(game);
    assert_eq!(object(&game, 1).zone(), ObjectZone::Battlefield);

    // Destroy Big Mother Mouser -> dies trigger must create 2 Robot tokens via LKI.
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 2).id(),
            target: Some(TargetRef::Object(object(&game, 1).id())),
            payment: CastingPayment::default(),
        },
    )
    .into_state();
    game = resolve_all(game);

    assert_eq!(object(&game, 1).zone(), ObjectZone::Graveyard(ALICE));
    assert_eq!(
        token_count_for(&game, ALICE),
        2,
        "Big Mother Mouser dying with 2 +1/+1 counters must create 2 Robot tokens via CR 608.2h LKI"
    );
}

#[test]
fn bosss_chauffeur_dies_trigger_uses_lki_plus_one_counters() {
    let chauffeur = compile_single(
        "Boss's Chauffeur",
        Some("{4}{W}"),
        "Creature — Elf Citizen",
        "Alliance — Whenever another creature you control enters, put a +1/+1 counter on Boss's Chauffeur.\nWhen Boss's Chauffeur dies, create a 1/1 green and white Citizen creature token for each +1/+1 counter on it.",
        Some(("1", "1")),
    );
    let mut game = start_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                chauffeur,
            ),
            seed(
                2,
                ALICE,
                ObjectDestination::Hand,
                plain_creature("Ally A", ("1", "1")),
            ),
            seed(
                3,
                ALICE,
                ObjectDestination::Hand,
                plain_creature("Ally B", ("1", "1")),
            ),
            seed(4, ALICE, ObjectDestination::Hand, free_murder_spell()),
        ],
        &[(ALICE, ManaType::Colourless, 2)],
        Step::PrecombatMain,
    );

    // Cast two creatures so Alliance puts 2 +1/+1 counters on Boss's Chauffeur.
    for card_id in [2u64, 3u64] {
        game = advance(
            &game,
            ALICE,
            GameCommand::CastWithResources {
                spell: object(&game, card_id).id(),
                target: None,
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::Colourless, 1)]),
                    ..Default::default()
                },
            },
        )
        .into_state();
        game = resolve_all(game);
    }

    // Destroy Boss's Chauffeur -> dies trigger must create 2 Citizen tokens via LKI.
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 4).id(),
            target: Some(TargetRef::Object(object(&game, 1).id())),
            payment: CastingPayment::default(),
        },
    )
    .into_state();
    game = resolve_all(game);

    assert_eq!(object(&game, 1).zone(), ObjectZone::Graveyard(ALICE));
    assert_eq!(
        token_count_for(&game, ALICE),
        2,
        "Boss's Chauffeur dying with 2 +1/+1 counters must create 2 Citizen tokens via CR 608.2h LKI"
    );
}

// ============================================================================
// 2. kicked_etb_reads_kicker_count_not_entered_kicker_count
// ============================================================================

#[test]
fn kor_aeronaut_kicked_etb_grants_flying_on_resolution() {
    let kor = compile_single(
        "Kor Aeronaut",
        Some("{W}{W}"),
        "Creature — Kor Soldier",
        "Kicker {1}{W} (You may pay an additional {1}{W} as you cast this spell.)\nFlying\nWhen Kor Aeronaut enters, if it was kicked, target creature gains flying until end of turn.",
        Some(("2", "2")),
    );
    let mut game = start_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, kor),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                plain_creature("Ground Bear", ("2", "2")),
            ),
        ],
        &[
            (ALICE, ManaType::White, 3),
            (ALICE, ManaType::Colourless, 1),
        ],
        Step::PrecombatMain,
    );

    // Cast Kor Aeronaut kicked ({W}{W} + {1}{W} = {1}{W}{W}{W}).
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 3), (ManaType::Colourless, 1)]),
                additional: [(0, 1.into())].into_iter().collect(),
                ..Default::default()
            },
        },
    )
    .into_state();

    // Resolve Kor Aeronaut -> ETB trigger asks for target creature.
    for _ in 0..10 {
        if game.pending_decision().is_some() {
            break;
        }
        game = pass(&game);
    }
    let bear_id = object(&game, 2).id();
    game = reply(
        &game,
        DecisionReply::TriggerTarget(TargetRef::Object(bear_id)),
    );
    game = resolve_all(game);

    let evaluated = game
        .execution()
        .evaluated_characteristics()
        .expect("evaluated");
    let bear_chars = evaluated.get(bear_id).expect("bear chars");
    assert!(
        bear_chars.keywords.contains(&KeywordAbility::Flying),
        "Kicked Kor Aeronaut's ETB trigger must grant Flying to target creature on resolution"
    );
}

#[test]
fn battlewing_mystic_kicked_etb_discards_hand_and_draws_two() {
    let mystic = compile_single(
        "Battlewing Mystic",
        Some("{1}{U}"),
        "Creature — Bird Wizard",
        "Kicker {R} (You may pay an additional {R} as you cast this spell.)\nFlying\nWhen Battlewing Mystic enters, if it was kicked, discard your hand, then draw two cards.",
        Some(("2", "1")),
    );
    let mut game = start_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, mystic),
            seed(2, ALICE, ObjectDestination::Hand, plain_land("Forest A")),
            seed(
                3,
                ALICE,
                ObjectDestination::LibraryTop,
                plain_land("Forest B"),
            ),
            seed(
                4,
                ALICE,
                ObjectDestination::LibraryTop,
                plain_land("Forest C"),
            ),
        ],
        &[
            (ALICE, ManaType::Blue, 1),
            (ALICE, ManaType::Red, 1),
            (ALICE, ManaType::Colourless, 1),
        ],
        Step::PrecombatMain,
    );

    // Cast Battlewing Mystic kicked ({1}{U} + {R}).
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[
                    (ManaType::Blue, 1),
                    (ManaType::Red, 1),
                    (ManaType::Colourless, 1),
                ]),
                additional: [(0, 1.into())].into_iter().collect(),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_all(game);

    assert_eq!(
        object(&game, 2).zone(),
        ObjectZone::Graveyard(ALICE),
        "Kicked Battlewing Mystic must discard the rest of Alice's hand"
    );
    assert_eq!(
        hand_count(&game, ALICE),
        2,
        "Kicked Battlewing Mystic must draw 2 cards after discarding"
    );
}

#[test]
fn keldon_strike_team_kicked_etb_creates_two_soldier_tokens() {
    let strike_team = compile_single(
        "Keldon Strike Team",
        Some("{2}{R}"),
        "Creature — Human Warrior",
        "Kicker {1}{W} (You may pay an additional {1}{W} as you cast this spell.)\nWhen Keldon Strike Team enters, if it was kicked, create two 1/1 white Soldier creature tokens.\nAs long as Keldon Strike Team entered the battlefield this turn, creatures you control have haste.",
        Some(("3", "1")),
    );
    let mut game = start_game(
        vec![seed(1, ALICE, ObjectDestination::Hand, strike_team)],
        &[
            (ALICE, ManaType::Red, 1),
            (ALICE, ManaType::White, 1),
            (ALICE, ManaType::Colourless, 3),
        ],
        Step::PrecombatMain,
    );

    // Cast Keldon Strike Team kicked ({2}{R} + {1}{W} = {3}{R}{W}).
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[
                    (ManaType::Red, 1),
                    (ManaType::White, 1),
                    (ManaType::Colourless, 3),
                ]),
                additional: [(0, 1.into())].into_iter().collect(),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_all(game);

    assert_eq!(
        token_count_for(&game, ALICE),
        2,
        "Kicked Keldon Strike Team must create two 1/1 white Soldier tokens on ETB resolution"
    );
}

// ============================================================================
// 3. case_solve_trigger_missing_intervening_if_recheck
// ============================================================================

#[test]
fn case_of_the_locked_hothouse_rechecks_intervening_if_on_resolution() {
    let hothouse = compile_single(
        "Case of the Locked Hothouse",
        Some("{3}{G}"),
        "Enchantment — Case",
        "You may play an additional land on each of your turns.\nTo solve — You control seven or more lands.\nSolved — You may look at the top card of your library any time, and you may play lands and cast creature and enchantment spells from the top of your library.",
        None,
    );
    let destroy_land = compile_single(
        "Free Instant Stone Rain",
        Some("{0}"),
        "Instant",
        "Destroy target land.",
        None,
    );

    let mut cards = vec![
        seed(
            1,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            hothouse,
        ),
        seed(2, BOB, ObjectDestination::Hand, destroy_land),
    ];
    for id in 3..=9 {
        cards.push(seed(
            id,
            ALICE,
            ObjectDestination::Battlefield { controller: ALICE },
            plain_land(&format!("Forest {id}")),
        ));
    }
    let mut game = start_game(cards, &[], Step::PostcombatMain);

    // Advance to Alice's End step -> "To solve" trigger stacks because Alice controls 7 lands.
    game = advance_to_end_step_with_stack(game);
    assert_eq!(
        game.execution().window().entries().len(),
        1,
        "Case of the Locked Hothouse should stack its 'To solve' trigger with 7 lands"
    );

    // Alice passes priority; Bob destroys one of Alice's lands in response so Alice drops to 6 lands.
    game = pass(&game);
    game = advance(
        &game,
        BOB,
        GameCommand::CastWithResources {
            spell: object(&game, 2).id(),
            target: Some(TargetRef::Object(object(&game, 3).id())),
            payment: CastingPayment::default(),
        },
    )
    .into_state();
    game = resolve_all(game);

    assert_eq!(object(&game, 3).zone(), ObjectZone::Graveyard(ALICE));
    let evaluated = game
        .execution()
        .evaluated_characteristics()
        .expect("evaluated");
    let case_chars = evaluated.get(object(&game, 1).id()).expect("case chars");
    assert!(
        !case_chars.solved,
        "CR 719.3a / CR 603.4: Case of the Locked Hothouse must NOT become solved when land count drops to 6 before resolution"
    );
}

#[test]
fn case_of_the_trampled_garden_rechecks_intervening_if_on_resolution() {
    let garden = compile_single(
        "Case of the Trampled Garden",
        Some("{2}{G}"),
        "Enchantment — Case",
        "When this Case enters, distribute two +1/+1 counters among one or two target creatures you control.\nTo solve — Creatures you control have total power 8 or greater.\nSolved — Whenever you attack, target attacking creature gets +2/+2 and gains trample until end of turn.",
        None,
    );
    let mut game = start_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                garden,
            ),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                plain_creature("Big Beast", ("5", "5")),
            ),
            seed(
                3,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                plain_creature("Medium Beast", ("4", "4")),
            ),
            seed(4, BOB, ObjectDestination::Hand, free_murder_spell()),
        ],
        &[],
        Step::PostcombatMain,
    );

    // Advance to Alice's End step -> "To solve" trigger stacks (total power 9 >= 8).
    game = advance_to_end_step_with_stack(game);
    assert_eq!(game.execution().window().entries().len(), 1);

    // Alice passes; Bob destroys Big Beast in response (total power drops to 4 < 8).
    game = pass(&game);
    game = advance(
        &game,
        BOB,
        GameCommand::CastWithResources {
            spell: object(&game, 4).id(),
            target: Some(TargetRef::Object(object(&game, 2).id())),
            payment: CastingPayment::default(),
        },
    )
    .into_state();
    game = resolve_all(game);

    let evaluated = game
        .execution()
        .evaluated_characteristics()
        .expect("evaluated");
    let case_chars = evaluated.get(object(&game, 1).id()).expect("case chars");
    assert!(
        !case_chars.solved,
        "CR 719.3a / CR 603.4: Case of the Trampled Garden must NOT become solved when total power drops below 8 before resolution"
    );
}

// ============================================================================
// 4. died_this_turn_count_scans_battlefield
// ============================================================================

#[test]
fn rise_of_the_dread_marn_counts_nontoken_creatures_that_died_this_turn() {
    let rise = compile_single(
        "Rise of the Dread Marn",
        Some("{2}{B}"),
        "Instant",
        "Create X 2/2 black Zombie Berserker creature tokens, where X is the number of nontoken creatures that died this turn.",
        None,
    );
    let make_token = compile_single(
        "Raise One",
        Some("{W}"),
        "Sorcery",
        "Create a 1/1 white Soldier creature token.",
        None,
    );
    let wrath = compile_single(
        "Day of Judgment",
        Some("{W}"),
        "Sorcery",
        "Destroy all creatures.",
        None,
    );
    let mut game = start_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                plain_creature("Nontoken A", ("2", "2")),
            ),
            seed(
                2,
                BOB,
                ObjectDestination::Battlefield { controller: BOB },
                plain_creature("Nontoken B", ("2", "2")),
            ),
            seed(3, ALICE, ObjectDestination::Hand, make_token),
            seed(4, ALICE, ObjectDestination::Hand, wrath),
            seed(5, ALICE, ObjectDestination::Hand, rise),
        ],
        &[
            (ALICE, ManaType::White, 2),
            (ALICE, ManaType::Black, 1),
            (ALICE, ManaType::Colourless, 2),
        ],
        Step::PrecombatMain,
    );

    // Create 1 creature token, then destroy all creatures (2 nontoken + 1 token die this turn).
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 3).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_all(game);
    assert_eq!(token_count_for(&game, ALICE), 1);

    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 4).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_all(game);
    assert_eq!(token_count_for(&game, ALICE), 0);

    // Cast Rise of the Dread Marn -> must create exactly 2 Zombie Berserker tokens (ignoring the token).
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 5).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1), (ManaType::Colourless, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_all(game);

    assert_eq!(
        token_count_for(&game, ALICE),
        2,
        "Rise of the Dread Marn must count the 2 nontoken creatures that died this turn (and exclude the 1 token)"
    );
}

#[test]
fn gadrak_end_step_creates_treasures_for_nontoken_creatures_that_died_this_turn() {
    let gadrak = compile_single(
        "Gadrak, the Crown-Scourge",
        Some("{2}{R}"),
        "Legendary Creature — Dragon",
        "Flying\nGadrak, the Crown-Scourge can't attack unless you control four or more artifacts.\nAt the beginning of your end step, create a Treasure token for each nontoken creature that died this turn.",
        Some(("5", "4")),
    );
    let mut game = start_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                gadrak,
            ),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                plain_creature("Victim A", ("1", "1")),
            ),
            seed(
                3,
                BOB,
                ObjectDestination::Battlefield { controller: BOB },
                plain_creature("Victim B", ("1", "1")),
            ),
            seed(4, ALICE, ObjectDestination::Hand, free_murder_spell()),
            seed(5, ALICE, ObjectDestination::Hand, free_murder_spell()),
        ],
        &[],
        Step::PostcombatMain,
    );

    // Kill 2 nontoken creatures.
    for (spell_id, victim_id) in [(4u64, 2u64), (5u64, 3u64)] {
        game = advance(
            &game,
            ALICE,
            GameCommand::CastWithResources {
                spell: object(&game, spell_id).id(),
                target: Some(TargetRef::Object(object(&game, victim_id).id())),
                payment: CastingPayment::default(),
            },
        )
        .into_state();
        game = resolve_all(game);
    }

    // Advance to Alice's End step and resolve Gadrak's trigger.
    game = advance_to_end_step_with_stack(game);
    game = resolve_all(game);

    assert_eq!(
        token_count_for(&game, ALICE),
        2,
        "Gadrak must create 2 Treasure tokens for the 2 nontoken creatures that died this turn"
    );
}

#[test]
fn lilianas_standard_bearer_draws_for_creatures_that_died_under_your_control_this_turn() {
    let bearer = compile_single(
        "Liliana's Standard Bearer",
        Some("{2}{B}"),
        "Creature — Zombie Knight",
        "Flash\nWhen Liliana's Standard Bearer enters, draw X cards, where X is the number of creatures that died under your control this turn.",
        Some(("3", "1")),
    );
    let mut game = start_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                plain_creature("Alice Victim 1", ("1", "1")),
            ),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                plain_creature("Alice Victim 2", ("1", "1")),
            ),
            seed(
                3,
                BOB,
                ObjectDestination::Battlefield { controller: BOB },
                plain_creature("Bob Victim", ("1", "1")),
            ),
            seed(4, ALICE, ObjectDestination::Hand, free_murder_spell()),
            seed(5, ALICE, ObjectDestination::Hand, free_murder_spell()),
            seed(6, ALICE, ObjectDestination::Hand, free_murder_spell()),
            seed(7, ALICE, ObjectDestination::Hand, bearer),
            seed(
                8,
                ALICE,
                ObjectDestination::LibraryTop,
                plain_land("Swamp 1"),
            ),
            seed(
                9,
                ALICE,
                ObjectDestination::LibraryTop,
                plain_land("Swamp 2"),
            ),
            seed(
                10,
                ALICE,
                ObjectDestination::LibraryTop,
                plain_land("Swamp 3"),
            ),
        ],
        &[
            (ALICE, ManaType::Black, 1),
            (ALICE, ManaType::Colourless, 2),
        ],
        Step::PrecombatMain,
    );

    // Kill 2 of Alice's creatures and 1 of Bob's creatures.
    for (spell_id, victim_id) in [(4u64, 1u64), (5u64, 2u64), (6u64, 3u64)] {
        game = advance(
            &game,
            ALICE,
            GameCommand::CastWithResources {
                spell: object(&game, spell_id).id(),
                target: Some(TargetRef::Object(object(&game, victim_id).id())),
                payment: CastingPayment::default(),
            },
        )
        .into_state();
        game = resolve_all(game);
    }

    // Cast Liliana's Standard Bearer -> must draw exactly 2 cards (only Alice's creatures).
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 7).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1), (ManaType::Colourless, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_all(game);

    assert_eq!(
        hand_count(&game, ALICE),
        2,
        "Liliana's Standard Bearer must draw 2 cards for the 2 creatures that died under Alice's control this turn (not Bob's)"
    );
}
