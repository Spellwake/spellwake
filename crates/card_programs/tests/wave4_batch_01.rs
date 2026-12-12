//! End-to-end regression tests for Wave 4 batch `35_wave4_batch_01`:
//! 1. `silent_drop_cannot_be_countered`
//! 2. `counter_count_ability_source_missing_lki`
//! 3. `kicker_etb_branch_reads_empty_trigger_kicker_choices`

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    combat::{AttackDeclaration, CombatDecision, CombatRules},
    effects::{CounterKind, DecisionReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    land::LandType,
    mana::{
        CastResource, CastingPayment, FloatingMana, ManaAbilityRef, ManaPayment, ManaSpend,
        ManaType,
    },
    object_identity::{CardId, GameObject, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::Program,
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);
const CHARLIE: SeatId = SeatId(2);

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
        .expect("spawn compile thread")
        .join()
        .expect("join compile thread");
    *compiled.program.unwrap_or_else(|| {
        panic!(
            "{name} must compile and lower cleanly; report={:?}",
            compiled.report
        )
    })
}

fn forest_program() -> Program {
    compile_single("Forest", None, "Basic Land — Forest", "{T}: Add {G}.", None)
}

fn plains_program() -> Program {
    compile_single("Plains", None, "Basic Land — Plains", "{T}: Add {W}.", None)
}

fn mountain_program() -> Program {
    compile_single(
        "Mountain",
        None,
        "Basic Land — Mountain",
        "{T}: Add {R}.",
        None,
    )
}

fn start_game_with_seats(
    seats: Vec<SeatId>,
    mut cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
    advance_to_turn_3: bool,
) -> GameState {
    let filler = forest_program();
    let mut next_id = 1000u64;
    for &owner in &seats {
        for _ in 0..10 {
            cards.push(SeedCard {
                card: CardId(next_id),
                owner,
                destination: ObjectDestination::LibraryBottom,
                program: filler.clone(),
            });
            next_id += 1;
        }
    }
    let vocab = load_vocab();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "release".into(),
        vocab.rules_revision().into(),
        "catalogue".into(),
        "programs".into(),
        "wave4-batch-01-e2e".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let battlefield_order = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let floating: Vec<FloatingMana> = mana
        .iter()
        .map(|&(player, mana_type, amount)| FloatingMana {
            player,
            mana_type,
            amount: amount.into(),
        })
        .collect();
    let seed = GameSeed::with_uniform_life(
        seats,
        ALICE,
        cards,
        battlefield_order,
        floating,
        20.into(),
        CombatRules::UnrestrictedFreeForAll,
        vocab,
        names,
    );
    let state = GameState::initialize_scheduled(
        GameId(4001),
        context,
        seed,
        TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
    )
    .expect("init")
    .into_state()
    .with_entropy(spellwake_engine::shuffle::EntropyTape::new(vec![1; 64]));
    if advance_to_turn_3 {
        advance_until(state, 3, Step::PrecombatMain)
    } else {
        state
    }
}

fn start_game(cards: Vec<SeedCard>, mana: &[(SeatId, ManaType, i64)]) -> GameState {
    start_game_with_seats(vec![ALICE, BOB], cards, mana, false)
}

fn submit(state: &GameState, actor: SeatId, command: GameCommand) -> GameState {
    state
        .advance(GameInput {
            basis: state.basis().clone(),
            actor,
            command: command.clone(),
        })
        .unwrap_or_else(|e| panic!("command {command:?} failed for {actor:?}: {e:?}"))
        .into_state()
}

fn priority_holder(state: &GameState) -> SeatId {
    match state.execution().window().phase() {
        WindowPhase::Priority(PriorityPhase::Ready { holder })
        | WindowPhase::Priority(PriorityPhase::RequiresChecks { candidate: holder }) => holder,
        other => panic!(
            "expected priority ready, got {other:?}, pending={:?}",
            state.pending_decision()
        ),
    }
}

fn pass(state: &GameState) -> GameState {
    let holder = priority_holder(state);
    submit(state, holder, GameCommand::Pass)
}

fn resolve_stack(mut state: GameState) -> GameState {
    for _ in 0..80 {
        if let Some(decision) = state.pending_decision() {
            let reply = match decision.frame() {
                RuleFrame::TimestampOrder(order) => DecisionReply::TimestampOrder(
                    order.members().iter().map(|m| m.member).collect(),
                ),
                other => panic!("unexpected pending decision while resolving stack: {other:?}"),
            };
            state = submit(
                &state,
                decision.chooser(),
                GameCommand::Reply {
                    decision: decision.id(),
                    choice: reply,
                },
            );
            continue;
        }
        if state.execution().window().entries().is_empty()
            && matches!(
                state.execution().window().phase(),
                WindowPhase::Priority(PriorityPhase::Ready { .. })
            )
        {
            return state;
        }
        state = pass(&state);
    }
    panic!("stack did not resolve");
}

fn advance_until(mut state: GameState, target_turn: u64, target_step: Step) -> GameState {
    for _ in 0..500 {
        let pos = state.turn().expect("turn active").position();
        if pos.number == target_turn
            && pos.step == target_step
            && state.pending_decision().is_none()
            && matches!(
                state.execution().window().phase(),
                WindowPhase::Priority(PriorityPhase::Ready { .. })
            )
        {
            return state;
        }
        if let Some(decision) = state.pending_decision() {
            let reply = match decision.frame() {
                RuleFrame::Combat(CombatDecision::Attackers(_)) => {
                    DecisionReply::DeclareAttackers(Vec::new())
                }
                RuleFrame::Combat(CombatDecision::Blockers(_)) => {
                    DecisionReply::DeclareBlockers(Vec::new())
                }
                other => panic!("unexpected decision while advancing turns: {other:?}"),
            };
            state = submit(
                &state,
                decision.chooser(),
                GameCommand::Reply {
                    decision: decision.id(),
                    choice: reply,
                },
            );
        } else {
            state = pass(&state);
        }
    }
    panic!("did not reach turn {target_turn} step {target_step:?}");
}

fn seed(id: u64, owner: SeatId, dest: ObjectDestination, program: Program) -> SeedCard {
    SeedCard {
        card: CardId(id),
        owner,
        destination: dest,
        program,
    }
}

fn object_by_card(state: &GameState, card: CardId) -> ObjectId {
    state
        .execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.card_id() == Some(card))
        .map(GameObject::id)
        .unwrap_or_else(|| panic!("missing object for {card:?}"))
}

fn hand_count(state: &GameState, seat: SeatId) -> usize {
    state
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Hand(seat))
        .count()
}

fn bf_token_count(state: &GameState, controller: SeatId) -> usize {
    state
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| {
            o.zone() == ObjectZone::Battlefield
                && o.controller() == Some(controller)
                && o.is_token()
        })
        .count()
}

fn pay(spends: &[(ManaType, i64)]) -> ManaPayment {
    ManaPayment {
        spend: spends
            .iter()
            .map(|&(mana_type, amount)| ManaSpend {
                mana_type,
                amount: amount.into(),
            })
            .collect(),
        ..ManaPayment::default()
    }
}

fn tap_land(state: &GameState, actor: SeatId, card_id: u64) -> GameState {
    let source = object_by_card(state, CardId(card_id));
    let mana_ab = state
        .execution()
        .evaluated_characteristics()
        .expect("eval")
        .get(source)
        .expect("land")
        .printed_text
        .mana[0]
        .id;
    submit(
        state,
        actor,
        GameCommand::ActivateMana {
            source,
            ability: ManaAbilityRef::Printed(mana_ab),
        },
    )
}

fn reply_decision(state: &GameState, choice: DecisionReply) -> GameState {
    let decision = state.pending_decision().expect("expected pending decision");
    submit(
        state,
        decision.chooser(),
        GameCommand::Reply {
            decision: decision.id(),
            choice,
        },
    )
}

fn cast(
    state: &GameState,
    actor: SeatId,
    card: CardId,
    target: Option<TargetRef>,
    payment: CastingPayment,
) -> GameState {
    let spell = object_by_card(state, card);
    submit(
        state,
        actor,
        GameCommand::CastWithResources {
            spell,
            target,
            payment,
        },
    )
}

#[test]
fn curse_of_vengeance_uses_lki_spite_counters_when_enchanted_player_loses() {
    let curse = compile_single(
        "Curse of Vengeance",
        Some("{B}"),
        "Enchantment — Aura Curse",
        "Enchant player\nWhenever enchanted player casts a spell, put a spite counter on Curse of Vengeance.\nWhen enchanted player loses the game, you gain X life and draw X cards, where X is the number of spite counters on Curse of Vengeance.",
        None,
    );
    let divination = compile_single("Peek Lite", Some("{U}"), "Instant", "Draw a card.", None);
    let bolt_20 = compile_single(
        "Mega Bolt",
        Some("{R}"),
        "Instant",
        "Mega Bolt deals 20 damage to target player.",
        None,
    );

    let mut state = start_game_with_seats(
        vec![ALICE, BOB, CHARLIE],
        vec![
            seed(1, ALICE, ObjectDestination::Hand, curse),
            seed(2, BOB, ObjectDestination::Hand, divination.clone()),
            seed(3, BOB, ObjectDestination::Hand, divination),
            seed(4, ALICE, ObjectDestination::Hand, bolt_20),
        ],
        &[
            (ALICE, ManaType::Black, 1),
            (ALICE, ManaType::Red, 1),
            (BOB, ManaType::Blue, 2),
        ],
        false,
    );

    // Alice casts Curse of Vengeance enchanting Bob.
    state = cast(
        &state,
        ALICE,
        CardId(1),
        Some(TargetRef::Player(BOB)),
        CastingPayment {
            mana: Some(pay(&[(ManaType::Black, 1)])),
            ..Default::default()
        },
    );
    state = resolve_stack(state);

    // Alice passes priority to Bob; Bob casts 2 instants so Curse gets 2 spite counters.
    for cid in [CardId(2), CardId(3)] {
        assert_eq!(priority_holder(&state), ALICE);
        state = pass(&state); // Alice passes -> Bob gets priority
        assert_eq!(priority_holder(&state), BOB);
        state = cast(
            &state,
            BOB,
            cid,
            None,
            CastingPayment {
                mana: Some(pay(&[(ManaType::Blue, 1)])),
                ..Default::default()
            },
        );
        state = resolve_stack(state);
    }
    assert_eq!(priority_holder(&state), ALICE);

    let alice_hand_before = hand_count(&state, ALICE);
    let alice_life_before = state
        .execution()
        .life_total(ALICE)
        .expect("alice life")
        .clone();

    // Alice casts Mega Bolt targeting Bob (20 damage -> Bob loses the game, Curse goes to Alice's graveyard as SBA).
    state = cast(
        &state,
        ALICE,
        CardId(4),
        Some(TargetRef::Player(BOB)),
        CastingPayment {
            mana: Some(pay(&[(ManaType::Red, 1)])),
            ..Default::default()
        },
    );
    state = resolve_stack(state);

    let alice_life_after = state
        .execution()
        .life_total(ALICE)
        .expect("alice life")
        .clone();
    let alice_hand_after = hand_count(&state, ALICE);
    assert_eq!(
        alice_life_after,
        alice_life_before.plus(&2.into()),
        "Curse of Vengeance must gain 2 life via LKI spite counters"
    );
    assert_eq!(
        alice_hand_after,
        alice_hand_before - 1 + 2,
        "Curse of Vengeance must draw 2 cards via LKI spite counters"
    );
}

#[test]
fn aerith_gainsborough_dies_trigger_uses_lki_counters() {
    let aerith = compile_single(
        "Aerith Gainsborough",
        Some("{2}{W}"),
        "Legendary Creature — Human Cleric",
        "Lifelink\nWhenever you gain life, put a +1/+1 counter on Aerith Gainsborough.\nWhen Aerith Gainsborough dies, put X +1/+1 counters on each legendary creature you control, where X is the number of +1/+1 counters on Aerith Gainsborough.",
        Some(("2", "2")),
    );
    let legend = compile_single(
        "Isamaru, Hound of Konda",
        Some("{W}"),
        "Legendary Creature — Dog",
        "",
        Some(("2", "2")),
    );
    let gain_life = compile_single(
        "Healing Salve Lite",
        Some("{W}"),
        "Instant",
        "You gain 1 life.",
        None,
    );
    let destroy = compile_single(
        "Murder",
        Some("{1}{B}{B}"),
        "Instant",
        "Destroy target creature.",
        None,
    );

    let mut state = start_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                aerith,
            ),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                legend,
            ),
            seed(3, ALICE, ObjectDestination::Hand, gain_life.clone()),
            seed(4, ALICE, ObjectDestination::Hand, gain_life),
            seed(5, ALICE, ObjectDestination::Hand, destroy),
        ],
        &[(ALICE, ManaType::White, 2), (ALICE, ManaType::Black, 3)],
    );

    // Gain life twice -> 2 +1/+1 counters on Aerith.
    for cid in [CardId(3), CardId(4)] {
        state = cast(
            &state,
            ALICE,
            cid,
            None,
            CastingPayment {
                mana: Some(pay(&[(ManaType::White, 1)])),
                ..Default::default()
            },
        );
        state = resolve_stack(state);
    }

    let aerith_id = object_by_card(&state, CardId(1));
    assert_eq!(
        state
            .execution()
            .counters_of_kind(aerith_id, CounterKind::PlusOne),
        2.into()
    );

    // Destroy Aerith -> dies trigger puts 2 +1/+1 counters on Isamaru.
    state = cast(
        &state,
        ALICE,
        CardId(5),
        Some(TargetRef::Object(aerith_id)),
        CastingPayment {
            mana: Some(pay(&[(ManaType::Black, 3)])),
            ..Default::default()
        },
    );
    state = resolve_stack(state);

    let legend_id = object_by_card(&state, CardId(2));
    assert_eq!(
        state
            .execution()
            .counters_of_kind(legend_id, CounterKind::PlusOne),
        2.into(),
        "Aerith dies trigger must put 2 +1/+1 counters on controlled legendary creature via LKI"
    );
}

#[test]
fn hangarback_walker_dies_trigger_uses_lki_counters() {
    let hangarback = compile_single(
        "Hangarback Walker",
        Some("{X}{X}"),
        "Artifact Creature — Construct",
        "Hangarback Walker enters with X +1/+1 counters on it.\nWhen Hangarback Walker dies, create a 1/1 colorless Thopter artifact creature token with flying for each +1/+1 counter on Hangarback Walker.\n{1}, {T}: Put a +1/+1 counter on Hangarback Walker.",
        Some(("0", "0")),
    );
    let destroy = compile_single(
        "Murder",
        Some("{1}{B}{B}"),
        "Instant",
        "Destroy target creature.",
        None,
    );

    let mut state = start_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, hangarback),
            seed(2, ALICE, ObjectDestination::Hand, destroy),
        ],
        &[
            (ALICE, ManaType::Colourless, 4),
            (ALICE, ManaType::Black, 3),
        ],
    );

    // Cast Hangarback Walker for X=2 (total mana 4).
    state = cast(
        &state,
        ALICE,
        CardId(1),
        None,
        CastingPayment {
            chosen_x: Some(2.into()),
            mana: Some(pay(&[(ManaType::Colourless, 4)])),
            ..Default::default()
        },
    );
    state = resolve_stack(state);

    let walker_id = object_by_card(&state, CardId(1));
    assert_eq!(
        state
            .execution()
            .counters_of_kind(walker_id, CounterKind::PlusOne),
        2.into()
    );

    // Destroy Hangarback Walker -> creates 2 Thopter tokens.
    state = cast(
        &state,
        ALICE,
        CardId(2),
        Some(TargetRef::Object(walker_id)),
        CastingPayment {
            mana: Some(pay(&[(ManaType::Black, 3)])),
            ..Default::default()
        },
    );
    state = resolve_stack(state);

    assert_eq!(
        bf_token_count(&state, ALICE),
        2,
        "Hangarback Walker dies trigger must create 2 Thopter tokens via LKI"
    );
}

#[test]
fn tide_shaper_kicked_etb_turns_target_land_into_island() {
    let tide_shaper = compile_single(
        "Tide Shaper",
        Some("{U}"),
        "Creature — Merfolk Wizard",
        "Kicker {1}\nWhen Tide Shaper enters, if it was kicked, target land becomes an Island for as long as Tide Shaper remains on the battlefield.\nTide Shaper gets +1/+1 as long as an opponent controls an Island.",
        Some(("1", "1")),
    );

    let mut state = start_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, tide_shaper),
            seed(
                2,
                BOB,
                ObjectDestination::Battlefield { controller: BOB },
                forest_program(),
            ),
        ],
        &[(ALICE, ManaType::Blue, 1), (ALICE, ManaType::Colourless, 1)],
    );

    let forest_id = object_by_card(&state, CardId(2));
    state = cast(
        &state,
        ALICE,
        CardId(1),
        None,
        CastingPayment {
            additional: BTreeMap::from([(0, 1.into())]),
            mana: Some(pay(&[(ManaType::Blue, 1), (ManaType::Colourless, 1)])),
            ..Default::default()
        },
    );
    // Resolve Tide Shaper onto battlefield -> ETB trigger prompts for target land
    while state.pending_decision().is_none() {
        state = pass(&state);
    }
    state = reply_decision(
        &state,
        DecisionReply::TriggerTarget(TargetRef::Object(forest_id)),
    );
    state = resolve_stack(state);

    let evaluated = state
        .execution()
        .evaluated_characteristics()
        .expect("evaluated");
    let forest_view = evaluated.get(forest_id).expect("forest view");
    assert!(
        forest_view
            .current_land_subtypes
            .contains(&LandType::Island),
        "Kicked Tide Shaper ETB must turn target Forest into an Island; got {:?}",
        forest_view.current_land_subtypes
    );
}

#[test]
fn cleaving_skyrider_kicked_etb_deals_damage_equal_to_attacking_creatures() {
    let skyrider = compile_single(
        "Cleaving Skyrider",
        Some("{2}{W}"),
        "Creature — Human Warrior",
        "Flash\nKicker {2}{R}\nFlying\nWhen Cleaving Skyrider enters, if it was kicked, it deals X damage to any target, where X is the number of attacking creatures.",
        Some(("2", "2")),
    );
    let bear = compile_single(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );

    let mut state = start_game_with_seats(
        vec![ALICE, BOB],
        vec![
            seed(1, ALICE, ObjectDestination::Hand, skyrider),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                bear.clone(),
            ),
            seed(
                3,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                bear,
            ),
            seed(
                10,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                plains_program(),
            ),
            seed(
                11,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                plains_program(),
            ),
            seed(
                12,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                plains_program(),
            ),
            seed(
                13,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                mountain_program(),
            ),
            seed(
                14,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                mountain_program(),
            ),
            seed(
                15,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                mountain_program(),
            ),
        ],
        &[],
        true,
    );

    // Advance to Declare Attackers on Turn 3
    let bear1 = object_by_card(&state, CardId(2));
    let bear2 = object_by_card(&state, CardId(3));
    loop {
        if let Some(dec) = state.pending_decision() {
            if matches!(dec.frame(), RuleFrame::Combat(CombatDecision::Attackers(_))) {
                state = submit(
                    &state,
                    dec.chooser(),
                    GameCommand::Reply {
                        decision: dec.id(),
                        choice: DecisionReply::DeclareAttackers(vec![
                            AttackDeclaration {
                                attacker: bear1,
                                defender: BOB,
                                defending_planeswalker: None,
                            },
                            AttackDeclaration {
                                attacker: bear2,
                                defender: BOB,
                                defending_planeswalker: None,
                            },
                        ]),
                    },
                );
                break;
            }
            panic!("unexpected decision: {dec:?}");
        }
        state = pass(&state);
    }

    // Tap 3 Plains + 3 Mountains for {2}{W} + {2}{R}
    for land_id in 10..=15 {
        state = tap_land(&state, ALICE, land_id);
    }

    state = cast(
        &state,
        ALICE,
        CardId(1),
        None,
        CastingPayment {
            additional: BTreeMap::from([(0, 1.into())]),
            mana: Some(pay(&[(ManaType::White, 3), (ManaType::Red, 3)])),
            ..Default::default()
        },
    );
    // Resolve Skyrider onto battlefield -> ETB trigger prompts for AnyTarget
    while state.pending_decision().is_none() {
        state = pass(&state);
    }
    state = reply_decision(&state, DecisionReply::TriggerTarget(TargetRef::Player(BOB)));
    state = resolve_stack(state);

    assert_eq!(
        state.execution().life_total(BOB).cloned(),
        Some(18.into()),
        "Kicked Cleaving Skyrider ETB must deal 2 damage to Bob (2 attacking creatures)"
    );
}

#[test]
fn skyclave_relic_kicked_etb_creates_two_tapped_copies() {
    let relic = compile_single(
        "Skyclave Relic",
        Some("{3}"),
        "Artifact",
        "Kicker {3}\nIndestructible\nWhen Skyclave Relic enters, if it was kicked, create two tapped tokens that are copies of Skyclave Relic.\n{T}: Add one mana of any color.",
        None,
    );

    let mut state = start_game(
        vec![seed(1, ALICE, ObjectDestination::Hand, relic)],
        &[(ALICE, ManaType::Colourless, 6)],
    );

    state = cast(
        &state,
        ALICE,
        CardId(1),
        None,
        CastingPayment {
            additional: BTreeMap::from([(0, 1.into())]),
            mana: Some(pay(&[(ManaType::Colourless, 6)])),
            ..Default::default()
        },
    );
    state = resolve_stack(state);

    assert_eq!(
        bf_token_count(&state, ALICE),
        2,
        "Kicked Skyclave Relic ETB must create 2 tapped token copies"
    );
}

fn counterspell_program() -> Program {
    compile_single(
        "Counterspell",
        Some("{U}{U}"),
        "Instant",
        "Counter target spell.",
        None,
    )
}

#[test]
fn banefire_uncounterable_when_x_at_least_5_and_counterable_when_x_is_4() {
    let banefire = compile_single(
        "Banefire",
        Some("{X}{R}"),
        "Sorcery",
        "Banefire deals X damage to any target.\nIf X is 5 or more, this spell can't be countered and the damage can't be prevented.",
        None,
    );
    assert!(
        banefire.cannot_be_countered_if.is_some(),
        "Banefire must hoist conditional uncounterability to cannot_be_countered_if"
    );
    let counterspell = counterspell_program();

    // Case 1: X = 5 -> cannot be countered by Counterspell.
    let mut state = start_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, banefire.clone()),
            seed(2, BOB, ObjectDestination::Hand, counterspell.clone()),
        ],
        &[(ALICE, ManaType::Red, 6), (BOB, ManaType::Blue, 2)],
    );
    state = cast(
        &state,
        ALICE,
        CardId(1),
        Some(TargetRef::Player(BOB)),
        CastingPayment {
            chosen_x: Some(5.into()),
            mana: Some(pay(&[(ManaType::Red, 6)])),
            ..Default::default()
        },
    );
    let banefire_entry = state.execution().window().entries()[0].id();
    state = pass(&state); // Alice passes -> Bob casts Counterspell
    state = cast(
        &state,
        BOB,
        CardId(2),
        Some(TargetRef::Stack(banefire_entry)),
        CastingPayment {
            mana: Some(pay(&[(ManaType::Blue, 2)])),
            ..Default::default()
        },
    );
    state = resolve_stack(state);
    assert_eq!(
        state.execution().life_total(BOB).cloned(),
        Some(15.into()),
        "Banefire with X=5 must NOT be countered and must deal 5 damage"
    );

    // Case 2: X = 4 -> CAN be countered by Counterspell.
    let mut state = start_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, banefire),
            seed(2, BOB, ObjectDestination::Hand, counterspell),
        ],
        &[(ALICE, ManaType::Red, 5), (BOB, ManaType::Blue, 2)],
    );
    state = cast(
        &state,
        ALICE,
        CardId(1),
        Some(TargetRef::Player(BOB)),
        CastingPayment {
            chosen_x: Some(4.into()),
            mana: Some(pay(&[(ManaType::Red, 5)])),
            ..Default::default()
        },
    );
    let banefire_entry = state.execution().window().entries()[0].id();
    state = pass(&state);
    state = cast(
        &state,
        BOB,
        CardId(2),
        Some(TargetRef::Stack(banefire_entry)),
        CastingPayment {
            mana: Some(pay(&[(ManaType::Blue, 2)])),
            ..Default::default()
        },
    );
    state = resolve_stack(state);
    assert_eq!(
        state.execution().life_total(BOB).cloned(),
        Some(20.into()),
        "Banefire with X=4 must be countered by Counterspell"
    );
}

#[test]
fn demonfire_hellbent_uncounterable_with_empty_hand_and_counterable_otherwise() {
    let demonfire = compile_single(
        "Demonfire",
        Some("{X}{R}"),
        "Sorcery",
        "Demonfire deals X damage to any target. If a creature dealt damage this way would die this turn, exile it instead.\nHellbent — If you have no cards in hand, this spell can't be countered and the damage can't be prevented.",
        None,
    );
    assert!(
        demonfire.cannot_be_countered_if.is_some(),
        "Demonfire must hoist Hellbent uncounterability to cannot_be_countered_if"
    );
    let counterspell = counterspell_program();

    // Case 1: Hellbent (Demonfire is the only card in hand -> 0 cards in hand on stack) -> uncounterable.
    let mut state = start_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, demonfire.clone()),
            seed(2, BOB, ObjectDestination::Hand, counterspell.clone()),
        ],
        &[(ALICE, ManaType::Red, 4), (BOB, ManaType::Blue, 2)],
    );
    state = cast(
        &state,
        ALICE,
        CardId(1),
        Some(TargetRef::Player(BOB)),
        CastingPayment {
            chosen_x: Some(3.into()),
            mana: Some(pay(&[(ManaType::Red, 4)])),
            ..Default::default()
        },
    );
    let demonfire_entry = state.execution().window().entries()[0].id();
    state = pass(&state);
    state = cast(
        &state,
        BOB,
        CardId(2),
        Some(TargetRef::Stack(demonfire_entry)),
        CastingPayment {
            mana: Some(pay(&[(ManaType::Blue, 2)])),
            ..Default::default()
        },
    );
    state = resolve_stack(state);
    assert_eq!(
        state.execution().life_total(BOB).cloned(),
        Some(17.into()),
        "Hellbent Demonfire must NOT be countered and must deal 3 damage"
    );

    // Case 2: Not Hellbent (1 extra card in Alice's hand) -> counterable.
    let mut state = start_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, demonfire),
            seed(3, ALICE, ObjectDestination::Hand, forest_program()),
            seed(2, BOB, ObjectDestination::Hand, counterspell),
        ],
        &[(ALICE, ManaType::Red, 4), (BOB, ManaType::Blue, 2)],
    );
    state = cast(
        &state,
        ALICE,
        CardId(1),
        Some(TargetRef::Player(BOB)),
        CastingPayment {
            chosen_x: Some(3.into()),
            mana: Some(pay(&[(ManaType::Red, 4)])),
            ..Default::default()
        },
    );
    let demonfire_entry = state.execution().window().entries()[0].id();
    state = pass(&state);
    state = cast(
        &state,
        BOB,
        CardId(2),
        Some(TargetRef::Stack(demonfire_entry)),
        CastingPayment {
            mana: Some(pay(&[(ManaType::Blue, 2)])),
            ..Default::default()
        },
    );
    state = resolve_stack(state);
    assert_eq!(
        state.execution().life_total(BOB).cloned(),
        Some(20.into()),
        "Non-Hellbent Demonfire must be countered by Counterspell"
    );
}

#[test]
fn exquisite_firecraft_spell_mastery_uncounterable_and_counterable_otherwise() {
    let firecraft = compile_single(
        "Exquisite Firecraft",
        Some("{1}{R}{R}"),
        "Sorcery",
        "Exquisite Firecraft deals 4 damage to any target.\nSpell mastery — If there are two or more instant and/or sorcery cards in your graveyard, this spell can't be countered.",
        None,
    );
    assert!(
        firecraft.cannot_be_countered_if.is_some(),
        "Exquisite Firecraft must hoist Spell mastery uncounterability to cannot_be_countered_if"
    );
    let counterspell = counterspell_program();
    let shock = compile_single(
        "Shock",
        Some("{R}"),
        "Instant",
        "Shock deals 2 damage to any target.",
        None,
    );

    // Case 1: 2 instants in Alice's graveyard (Spell mastery) -> uncounterable.
    let mut state = start_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, firecraft.clone()),
            seed(2, BOB, ObjectDestination::Hand, counterspell.clone()),
            seed(3, ALICE, ObjectDestination::Graveyard, shock.clone()),
            seed(4, ALICE, ObjectDestination::Graveyard, shock.clone()),
        ],
        &[(ALICE, ManaType::Red, 3), (BOB, ManaType::Blue, 2)],
    );
    state = cast(
        &state,
        ALICE,
        CardId(1),
        Some(TargetRef::Player(BOB)),
        CastingPayment {
            mana: Some(pay(&[(ManaType::Red, 3)])),
            ..Default::default()
        },
    );
    let firecraft_entry = state.execution().window().entries()[0].id();
    state = pass(&state);
    state = cast(
        &state,
        BOB,
        CardId(2),
        Some(TargetRef::Stack(firecraft_entry)),
        CastingPayment {
            mana: Some(pay(&[(ManaType::Blue, 2)])),
            ..Default::default()
        },
    );
    state = resolve_stack(state);
    assert_eq!(
        state.execution().life_total(BOB).cloned(),
        Some(16.into()),
        "Exquisite Firecraft with Spell mastery must NOT be countered and must deal 4 damage"
    );

    // Case 2: Only 1 instant in Alice's graveyard -> counterable.
    let mut state = start_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, firecraft),
            seed(2, BOB, ObjectDestination::Hand, counterspell),
            seed(3, ALICE, ObjectDestination::Graveyard, shock),
        ],
        &[(ALICE, ManaType::Red, 3), (BOB, ManaType::Blue, 2)],
    );
    state = cast(
        &state,
        ALICE,
        CardId(1),
        Some(TargetRef::Player(BOB)),
        CastingPayment {
            mana: Some(pay(&[(ManaType::Red, 3)])),
            ..Default::default()
        },
    );
    let firecraft_entry = state.execution().window().entries()[0].id();
    state = pass(&state);
    state = cast(
        &state,
        BOB,
        CardId(2),
        Some(TargetRef::Stack(firecraft_entry)),
        CastingPayment {
            mana: Some(pay(&[(ManaType::Blue, 2)])),
            ..Default::default()
        },
    );
    state = resolve_stack(state);
    assert_eq!(
        state.execution().life_total(BOB).cloned(),
        Some(20.into()),
        "Exquisite Firecraft without Spell mastery must be countered by Counterspell"
    );
}

#[test]
fn dragonlords_prerogative_uncounterable_when_dragon_revealed_or_controlled() {
    let prerogative = compile_single(
        "Dragonlord's Prerogative",
        Some("{4}{U}{U}"),
        "Instant",
        "As an additional cost to cast this spell, you may reveal a Dragon card from your hand.\nIf you revealed a Dragon card or controlled a Dragon as you cast this spell, this spell can't be countered.\nDraw four cards.",
        None,
    );
    assert!(
        prerogative.cannot_be_countered_if.is_some(),
        "Dragonlord's Prerogative must hoist Dragon uncounterability to cannot_be_countered_if"
    );
    let counterspell = counterspell_program();
    let dragon = compile_single(
        "Shivan Dragon",
        Some("{4}{R}{R}"),
        "Creature — Dragon",
        "Flying",
        Some(("5", "5")),
    );

    // Case 1: Revealed a Dragon from hand as additional cost -> uncounterable, draws 4.
    let mut state = start_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, prerogative.clone()),
            seed(2, ALICE, ObjectDestination::Hand, dragon.clone()),
            seed(3, BOB, ObjectDestination::Hand, counterspell.clone()),
        ],
        &[(ALICE, ManaType::Blue, 6), (BOB, ManaType::Blue, 2)],
    );
    let dragon_id = object_by_card(&state, CardId(2));
    state = cast(
        &state,
        ALICE,
        CardId(1),
        None,
        CastingPayment {
            additional: BTreeMap::from([(0, 1.into())]),
            objects: vec![CastResource::ExtraCost(dragon_id)],
            mana: Some(pay(&[(ManaType::Blue, 6)])),
            ..Default::default()
        },
    );
    let entry_id = state.execution().window().entries()[0].id();
    state = pass(&state);
    state = cast(
        &state,
        BOB,
        CardId(3),
        Some(TargetRef::Stack(entry_id)),
        CastingPayment {
            mana: Some(pay(&[(ManaType::Blue, 2)])),
            ..Default::default()
        },
    );
    state = resolve_stack(state);
    // Started with 2 cards in hand, cast 1, drew 4 -> 5 cards in hand.
    assert_eq!(
        hand_count(&state, ALICE),
        5,
        "Dragonlord's Prerogative with revealed Dragon must NOT be countered and must draw 4"
    );

    // Case 2: Controlled a Dragon on battlefield (no reveal) -> uncounterable, draws 4.
    let mut state = start_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, prerogative.clone()),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                dragon,
            ),
            seed(3, BOB, ObjectDestination::Hand, counterspell.clone()),
        ],
        &[(ALICE, ManaType::Blue, 6), (BOB, ManaType::Blue, 2)],
    );
    state = cast(
        &state,
        ALICE,
        CardId(1),
        None,
        CastingPayment {
            mana: Some(pay(&[(ManaType::Blue, 6)])),
            ..Default::default()
        },
    );
    let entry_id = state.execution().window().entries()[0].id();
    state = pass(&state);
    state = cast(
        &state,
        BOB,
        CardId(3),
        Some(TargetRef::Stack(entry_id)),
        CastingPayment {
            mana: Some(pay(&[(ManaType::Blue, 2)])),
            ..Default::default()
        },
    );
    state = resolve_stack(state);
    assert_eq!(
        hand_count(&state, ALICE),
        4,
        "Dragonlord's Prerogative while controlling a Dragon must NOT be countered and must draw 4"
    );

    // Case 3: Neither revealed nor controlled a Dragon -> counterable, draws 0.
    let mut state = start_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, prerogative),
            seed(3, BOB, ObjectDestination::Hand, counterspell),
        ],
        &[(ALICE, ManaType::Blue, 6), (BOB, ManaType::Blue, 2)],
    );
    state = cast(
        &state,
        ALICE,
        CardId(1),
        None,
        CastingPayment {
            mana: Some(pay(&[(ManaType::Blue, 6)])),
            ..Default::default()
        },
    );
    let entry_id = state.execution().window().entries()[0].id();
    state = pass(&state);
    state = cast(
        &state,
        BOB,
        CardId(3),
        Some(TargetRef::Stack(entry_id)),
        CastingPayment {
            mana: Some(pay(&[(ManaType::Blue, 2)])),
            ..Default::default()
        },
    );
    state = resolve_stack(state);
    assert_eq!(
        hand_count(&state, ALICE),
        0,
        "Dragonlord's Prerogative without a Dragon must be countered by Counterspell"
    );
}
