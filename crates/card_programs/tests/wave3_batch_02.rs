//! End-to-end regression tests for Wave 3 Stage 3 CR bug batch `21_wave3_batch_02`.
//!
//! Compiles real Scryfall Oracle texts through `spellwake-oracle-compiler` ->
//! `spellwake-card-programs` (`compile_custom_card`) -> live `GameState` execution,
//! verifying all 3 bug tags:
//! 1. `modal_multitarget_mode_uncastable` (Brokers Charm, Make It So, Prismari Charm)
//! 2. `one_or_more_combat_damage_trigger_not_grouped` (Pia Nalaar, Chief Mechanic;
//!    Ramirez DePietro, Pillager; Killian's Confidence; plus passive-voice
//!    "is dealt combat damage by one or more ..." grouping)
//! 3. `role_token_missing_aura_subtype` (Gadwick's First Duel, Charming Scoundrel,
//!    Besotted Knight // Betroth the Beast)

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardCompiled, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    combat::{AttackDeclaration, CombatRules},
    effects::{CounterKind, DecisionReply, Program, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState},
    mana::{CastMode, CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{EnchantmentSubtype, TriggerGrouping},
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

fn start_game(
    seats: Vec<SeatId>,
    cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
) -> GameState {
    let vocab = load_vocab();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "release".into(),
        vocab.rules_revision().into(),
        "catalogue".into(),
        "programs".into(),
        "wave3-batch-02-e2e".into(),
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
    GameState::initialize_scheduled(
        GameId(9202),
        context,
        seed,
        TurnStart {
            number: 2,
            step: Step::PrecombatMain,
        },
    )
    .expect("init")
    .into_state()
    .with_entropy(spellwake_engine::shuffle::EntropyTape::new(vec![1; 64]))
}

fn submit(state: &GameState, actor: SeatId, command: GameCommand) -> GameState {
    state
        .advance(GameInput {
            basis: state.basis().clone(),
            actor,
            command: command.clone(),
        })
        .unwrap_or_else(|err| panic!("command {command:?} by {actor:?} failed: {err:?}"))
        .into_state()
}

fn pass(state: &GameState) -> GameState {
    let actor = match state.execution().window().phase() {
        WindowPhase::Priority(PriorityPhase::Ready { holder })
        | WindowPhase::Priority(PriorityPhase::RequiresChecks { candidate: holder }) => holder,
        other => panic!(
            "expected priority window, got {other:?}, pending={:?}",
            state.pending_decision()
        ),
    };
    submit(state, actor, GameCommand::Pass)
}

fn resolve_stack(mut state: GameState) -> GameState {
    for _ in 0..32 {
        if state.execution().window().entries().is_empty() && state.pending_decision().is_none() {
            return state;
        }
        if let Some(dec) = state.pending_decision() {
            let id = dec.id();
            let chooser = dec.chooser();
            if let spellwake_engine::game::RuleFrame::TokenAuraChoice(ref frame) = *dec.frame() {
                let host = frame.domain()[0];
                state = submit(
                    &state,
                    chooser,
                    GameCommand::Reply {
                        decision: id,
                        choice: DecisionReply::TokenAuraChoice(host),
                    },
                );
                continue;
            }
        }
        state = pass(&state);
    }
    panic!("stack did not empty");
}

fn object_of(state: &GameState, card: u64) -> ObjectId {
    state
        .execution()
        .window()
        .cards()
        .current_identity(CardId(card))
        .unwrap_or_else(|| panic!("missing card {card}"))
}

fn pay(spends: &[(ManaType, i64)]) -> Option<ManaPayment> {
    Some(ManaPayment {
        spend: spends
            .iter()
            .map(|&(mana_type, amount)| ManaSpend {
                mana_type,
                amount: amount.into(),
            })
            .collect(),
        ..ManaPayment::default()
    })
}

fn vanilla_creature(
    name: &str,
    type_line: &str,
    oracle: &str,
    power: &str,
    toughness: &str,
) -> Program {
    compile_program(
        name,
        Some("{1}"),
        type_line,
        oracle,
        Some((power, toughness)),
    )
}

// =============================================================================
// Tag 1: modal_multitarget_mode_uncastable
// =============================================================================

#[test]
fn brokers_charm_make_it_so_and_prismari_charm_multitarget_modes() {
    // 1. Brokers Charm mode 0: 2-slot MultiTarget (creature you control + creature/PW opponent controls).
    let brokers_charm = compile_program(
        "Brokers Charm",
        Some("{G}{W}{U}"),
        "Instant",
        "Choose one —\n• Target creature you control gets +1/+0 until end of turn. It deals damage equal to its power to target creature or planeswalker an opponent controls.\n• Destroy target enchantment.\n• Draw two cards.",
        None,
    );

    // 2. Make It So mode 0: 2-slot MultiTarget (permanent you control + target player).
    let make_it_so = compile_program(
        "Make It So",
        Some("{2}{W}{U}"),
        "Instant",
        "Choose one —\n• Untap target permanent you control. Target player draws two cards.\n• Create a 1/1 red Soldier creature token. Draw two cards.",
        None,
    );

    // 3. Prismari Charm mode 1: variable-count 1..=2 AnyTarget MultiTarget.
    let prismari_charm = compile_program(
        "Prismari Charm",
        Some("{U}{R}"),
        "Instant",
        "Choose one —\n• Target creature gets +2/+0 until end of turn.\n• Prismari Charm deals 1 damage to each of one or two targets.\n• Draw a card, then discard a card.",
        None,
    );

    let bear = vanilla_creature("Grizzly Bears", "Creature — Bear", "", "2", "2");
    let blocker = vanilla_creature("Hill Giant", "Creature — Giant", "", "3", "3");

    let state = start_game(
        vec![ALICE, BOB],
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: brokers_charm,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: make_it_so,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: prismari_charm,
            },
            SeedCard {
                card: CardId(10),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(11),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: blocker,
            },
            SeedCard {
                card: CardId(20),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(21),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(22),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: bear,
            },
        ],
        &[
            (ALICE, ManaType::Green, 2),
            (ALICE, ManaType::White, 3),
            (ALICE, ManaType::Blue, 4),
            (ALICE, ManaType::Red, 2),
            (ALICE, ManaType::Colourless, 4),
        ],
    );

    let alice_bear = object_of(&state, 10);
    let bob_giant = object_of(&state, 11);

    // Cast Brokers Charm mode 0 targeting alice_bear (2/2 -> 3/2) and bob_giant (3/3 -> dies to 3 damage).
    let state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: object_of(&state, 1),
            target: None,
            payment: CastingPayment {
                mana: pay(&[
                    (ManaType::Green, 1),
                    (ManaType::White, 1),
                    (ManaType::Blue, 1),
                ]),
                modes: vec![CastMode {
                    mode: 0,
                    target: None,
                    targets: vec![TargetRef::Object(alice_bear), TargetRef::Object(bob_giant)],
                }],
                ..CastingPayment::default()
            },
        },
    );
    let state = resolve_stack(state);
    assert_eq!(
        state
            .execution()
            .window()
            .cards()
            .get(object_of(&state, 11))
            .unwrap()
            .zone(),
        ObjectZone::Graveyard(BOB),
        "Brokers Charm mode 0 should pump alice_bear to 3/2 and kill bob_giant (3/3)"
    );

    // Cast Make It So mode 0 targeting alice_bear and ALICE (draws 2 cards).
    let hand_before = state
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Hand(ALICE))
        .count();
    let state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: object_of(&state, 2),
            target: None,
            payment: CastingPayment {
                mana: pay(&[
                    (ManaType::Colourless, 2),
                    (ManaType::White, 1),
                    (ManaType::Blue, 1),
                ]),
                modes: vec![CastMode {
                    mode: 0,
                    target: None,
                    targets: vec![TargetRef::Object(alice_bear), TargetRef::Player(ALICE)],
                }],
                ..CastingPayment::default()
            },
        },
    );
    let state = resolve_stack(state);
    let hand_after = state
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Hand(ALICE))
        .count();
    assert_eq!(
        hand_after,
        hand_before - 1 + 2,
        "Make It So mode 0 should untap permanent and draw 2 cards for target player"
    );

    // Cast Prismari Charm mode 1 with 2 targets (ALICE and BOB, 1 damage each).
    let state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: object_of(&state, 3),
            target: None,
            payment: CastingPayment {
                mana: pay(&[(ManaType::Blue, 1), (ManaType::Red, 1)]),
                modes: vec![CastMode {
                    mode: 1,
                    target: None,
                    targets: vec![TargetRef::Player(ALICE), TargetRef::Player(BOB)],
                }],
                ..CastingPayment::default()
            },
        },
    );
    let state = resolve_stack(state);
    assert_eq!(state.execution().life_total(ALICE), Some(&19.into()));
    assert_eq!(state.execution().life_total(BOB), Some(&19.into()));
}

// =============================================================================
// Tag 2: one_or_more_combat_damage_trigger_not_grouped
// =============================================================================

#[test]
fn one_or_more_combat_damage_triggers_batch_per_damaged_player() {
    // Pia Nalaar, Chief Mechanic
    let pia = compile_program(
        "Pia Nalaar, Chief Mechanic",
        Some("{G}{U}{R}"),
        "Legendary Creature — Human Artificer",
        "Whenever one or more artifact creatures you control deal combat damage to a player, you get {E}{E}.\nAt the beginning of your end step, you may pay one or more {E}. If you do, create an X/X colorless Vehicle artifact token named Nalaar Aetherjet with flying and crew 2, where X is the amount of {E} paid this way.",
        Some(("2", "4")),
    );
    assert_eq!(
        pia.triggered[0].grouping,
        TriggerGrouping::OneOrMoreByPlayer,
        "Pia Nalaar combat damage trigger must batch per damaged player"
    );

    // Ramirez DePietro, Pillager
    let ramirez = compile_program(
        "Ramirez DePietro, Pillager",
        Some("{2}{U}{B}"),
        "Legendary Creature — Human Pirate",
        "When Ramirez DePietro, Pillager enters, you lose 2 life and create two Treasure tokens.\nWhenever one or more Pirates you control deal combat damage to a player, exile the top card of that player's library. You may cast that card for as long as it remains exiled, and mana of any type can be spent to cast that spell.",
        Some(("4", "3")),
    );
    assert_eq!(
        ramirez.triggered[1].grouping,
        TriggerGrouping::OneOrMoreByPlayer,
        "Ramirez DePietro combat damage trigger must batch per damaged player"
    );

    // Killian's Confidence (graveyard combat damage trigger)
    let killians_confidence = compile_program(
        "Killian's Confidence",
        Some("{1}{W}{B}"),
        "Enchantment",
        "Whenever one or more creatures you control deal combat damage to a player, if Killian's Confidence is in your graveyard, return it to your hand.",
        None,
    );
    assert_eq!(
        killians_confidence.triggered[0].grouping,
        TriggerGrouping::OneOrMoreByPlayer,
        "Killian's Confidence graveyard trigger must batch per damaged player"
    );

    // Passive-voice: "Whenever a player is dealt combat damage by one or more ..."
    let passive_one_or_more = compile_program(
        "Passive Batch Watcher",
        Some("{2}{U}"),
        "Enchantment",
        "Whenever a player is dealt combat damage by one or more creatures you control, draw a card.",
        None,
    );
    assert_eq!(
        passive_one_or_more.triggered[0].grouping,
        TriggerGrouping::OneOrMoreByPlayer,
        "Passive 'is dealt combat damage by one or more' must batch per damaged player"
    );

    // Passive-voice singular: "Whenever a player is dealt combat damage by a creature ..."
    let passive_singular = compile_program(
        "Passive Singular Watcher",
        Some("{2}{U}"),
        "Enchantment",
        "Whenever a player is dealt combat damage by a creature you control, draw a card.",
        None,
    );
    assert_eq!(
        passive_singular.triggered[0].grouping,
        TriggerGrouping::EachOccurrence,
        "Passive 'is dealt combat damage by a creature' must remain EachOccurrence"
    );

    // Live GameState check with Pia Nalaar: 2 artifact creatures hit Bob simultaneously -> 1 trigger -> 2 energy (not 4).
    let thopter = vanilla_creature(
        "Haste Thopter",
        "Artifact Creature — Thopter",
        "Haste",
        "1",
        "1",
    );
    let mut gm = start_game(
        vec![ALICE, BOB, CHARLIE],
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: pia,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: thopter.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: thopter,
            },
        ],
        &[],
    );

    let t1 = object_of(&gm, 2);
    let t2 = object_of(&gm, 3);
    while gm.pending_decision().is_none() {
        gm = pass(&gm);
    }
    let att_dec = gm.pending_decision().expect("declare attackers").id();
    gm = submit(
        &gm,
        ALICE,
        GameCommand::Reply {
            decision: att_dec,
            choice: DecisionReply::DeclareAttackers(vec![
                AttackDeclaration {
                    attacker: t1,
                    defender: BOB,
                    defending_planeswalker: None,
                },
                AttackDeclaration {
                    attacker: t2,
                    defender: BOB,
                    defending_planeswalker: None,
                },
            ]),
        },
    );

    while gm.turn().unwrap().position().step != Step::CombatDamage {
        if let Some(dec) = gm.pending_decision() {
            let id = dec.id();
            let chooser = dec.chooser();
            gm = submit(
                &gm,
                chooser,
                GameCommand::Reply {
                    decision: id,
                    choice: DecisionReply::DeclareBlockers(vec![]),
                },
            );
        } else {
            gm = pass(&gm);
        }
    }

    // Advance until trigger goes on stack (should be exactly 1 trigger, so no TriggerOrder decision).
    while gm.execution().window().entries().is_empty() && gm.pending_decision().is_none() {
        gm = pass(&gm);
    }
    assert!(
        gm.pending_decision().is_none(),
        "two artifact creatures hitting the same player should produce only 1 trigger, not TriggerOrder"
    );
    assert_eq!(gm.execution().window().entries().len(), 1);
    gm = resolve_stack(gm);
    assert_eq!(
        gm.execution()
            .player_counters_of_kind(ALICE, CounterKind::Energy),
        2.into(),
        "Pia Nalaar should grant 2 energy (one trigger), not 4"
    );
}

// =============================================================================
// Tag 3: role_token_missing_aura_subtype
// =============================================================================

#[test]
fn role_tokens_have_both_aura_and_role_enchantment_subtypes() {
    // 1. Gadwick's First Duel (Cursed Role token)
    let gadwick = compile_program(
        "Gadwick's First Duel",
        Some("{1}{U}"),
        "Enchantment — Saga",
        "(As this Saga enters and after your draw step, add a lore counter. Sacrifice after III.)\nI — Create a Cursed Role token attached to up to one target creature.\nII — Scry 2.\nIII — When you cast your next instant or sorcery spell with mana value 3 or less this turn, copy it. You may choose new targets for the copy.",
        None,
    );

    // 2. Charming Scoundrel (Wicked Role token via modal ETB mode 2)
    let scoundrel = compile_program(
        "Charming Scoundrel",
        Some("{1}{R}"),
        "Creature — Human Rogue",
        "Haste\nWhen Charming Scoundrel enters, choose one —\n• Discard a card, then draw a card.\n• Create a Treasure token.\n• Create a Wicked Role token attached to target creature you control.",
        Some(("1", "1")),
    );

    // 3. Besotted Knight // Betroth the Beast (Royal Role token via Adventure)
    let vocab = load_vocab();
    let besotted_input = CustomCardCompileInput {
        layout: "adventure".to_owned(),
        rarity: "common".to_owned(),
        faces: vec![
            CustomCardFaceRules {
                name: "Besotted Knight".to_owned(),
                mana_cost: Some("{3}{W}".to_owned()),
                type_line: "Creature — Human Knight".to_owned(),
                oracle_text: String::new(),
                power: Some("3".to_owned()),
                toughness: Some("3".to_owned()),
                loyalty: None,
                defense: None,
                color_indicator: None,
            },
            CustomCardFaceRules {
                name: "Betroth the Beast".to_owned(),
                mana_cost: Some("{W}".to_owned()),
                type_line: "Sorcery — Adventure".to_owned(),
                oracle_text: "Create a Royal Role token attached to target creature you control."
                    .to_owned(),
                power: None,
                toughness: None,
                loyalty: None,
                defense: None,
                color_indicator: None,
            },
        ],
        set_plugin: None,
    };
    let besotted = *std::thread::Builder::new()
        .stack_size(32 * 1024 * 1024)
        .spawn(move || compile_custom_card(&besotted_input, &vocab))
        .expect("spawn compiler thread")
        .join()
        .expect("join compiler thread")
        .program
        .expect("Besotted Knight // Betroth the Beast");

    let bear = vanilla_creature("Grizzly Bears", "Creature — Bear", "", "2", "2");

    let state = start_game(
        vec![ALICE, BOB],
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: scoundrel,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: gadwick,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: besotted,
            },
            SeedCard {
                card: CardId(10),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear,
            },
        ],
        &[
            (ALICE, ManaType::Red, 2),
            (ALICE, ManaType::Blue, 2),
            (ALICE, ManaType::White, 2),
            (ALICE, ManaType::Colourless, 4),
        ],
    );

    let alice_bear = object_of(&state, 10);

    // Cast Charming Scoundrel -> ETB mode 2 creates Wicked Role token attached to alice_bear.
    let state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: object_of(&state, 1),
            target: None,
            payment: CastingPayment {
                mana: pay(&[(ManaType::Colourless, 1), (ManaType::Red, 1)]),
                ..CastingPayment::default()
            },
        },
    );
    let mut state = pass(&state);
    state = pass(&state);
    // Choose mode 2 (Wicked Role) targeting alice_bear.
    let mode_dec = state.pending_decision().expect("ETB modal choice").id();
    state = submit(
        &state,
        ALICE,
        GameCommand::Reply {
            decision: mode_dec,
            choice: DecisionReply::TriggerModes(vec![CastMode {
                mode: 2,
                target: Some(TargetRef::Object(alice_bear)),
                targets: Vec::new(),
            }]),
        },
    );
    let state = resolve_stack(state);

    let evaluated = state
        .execution()
        .evaluated_characteristics()
        .expect("evaluated characteristics");
    let wicked_role = state
        .execution()
        .window()
        .cards()
        .iter()
        .find(|c| c.zone() == ObjectZone::Battlefield && c.is_token())
        .expect("Wicked Role token on battlefield");
    let wicked_chars = evaluated
        .get(wicked_role.id())
        .expect("Wicked Role evaluated characteristics");
    assert!(
        wicked_chars
            .current_enchantment_subtypes
            .contains(&EnchantmentSubtype::Aura),
        "Wicked Role token must have EnchantmentSubtype::Aura, got {:?}",
        wicked_chars.current_enchantment_subtypes
    );
    assert!(
        wicked_chars
            .current_enchantment_subtypes
            .contains(&EnchantmentSubtype::Role),
        "Wicked Role token must have EnchantmentSubtype::Role, got {:?}",
        wicked_chars.current_enchantment_subtypes
    );

    // Cast Gadwick's First Duel -> Chapter I creates Cursed Role token attached to alice_bear.
    let state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: object_of(&state, 2),
            target: None,
            payment: CastingPayment {
                mana: pay(&[(ManaType::Colourless, 1), (ManaType::Blue, 1)]),
                ..CastingPayment::default()
            },
        },
    );
    let mut state = state;
    while state.pending_decision().is_none() {
        state = pass(&state);
    }
    let target_dec = state.pending_decision().expect("Chapter I target").id();
    state = submit(
        &state,
        ALICE,
        GameCommand::Reply {
            decision: target_dec,
            choice: DecisionReply::TriggerPermanentTargets(vec![TargetRef::Object(alice_bear)]),
        },
    );
    // Note: CR 303.7a: when ALICE creates a second Role attached to the same creature,
    // the older Role (Wicked) is put into the graveyard as a state-based action!
    // Let's resolve Chapter I and verify the Cursed Role token has Aura + Role subtypes.
    let state = resolve_stack(state);

    let evaluated = state
        .execution()
        .evaluated_characteristics()
        .expect("evaluated characteristics");
    let cursed_role = state
        .execution()
        .window()
        .cards()
        .iter()
        .find(|c| c.zone() == ObjectZone::Battlefield && c.is_token() && c.id() != wicked_role.id())
        .expect("Cursed Role token on battlefield");
    let cursed_chars = evaluated
        .get(cursed_role.id())
        .expect("Cursed Role evaluated characteristics");
    assert!(
        cursed_chars
            .current_enchantment_subtypes
            .contains(&EnchantmentSubtype::Aura),
        "Cursed Role token must have EnchantmentSubtype::Aura, got {:?}",
        cursed_chars.current_enchantment_subtypes
    );
    assert!(
        cursed_chars
            .current_enchantment_subtypes
            .contains(&EnchantmentSubtype::Role),
        "Cursed Role token must have EnchantmentSubtype::Role, got {:?}",
        cursed_chars.current_enchantment_subtypes
    );

    // Cast Betroth the Beast (Adventure of Besotted Knight) -> creates Royal Role token attached to alice_bear.
    let state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: object_of(&state, 3),
            target: Some(TargetRef::Object(alice_bear)),
            payment: CastingPayment {
                mana: pay(&[(ManaType::White, 1)]),
                adventure: true,
                ..CastingPayment::default()
            },
        },
    );
    let state = resolve_stack(state);

    let evaluated = state
        .execution()
        .evaluated_characteristics()
        .expect("evaluated characteristics");
    let royal_role = state
        .execution()
        .window()
        .cards()
        .iter()
        .find(|c| {
            c.zone() == ObjectZone::Battlefield
                && c.is_token()
                && c.id() != wicked_role.id()
                && c.id() != cursed_role.id()
        })
        .expect("Royal Role token on battlefield");
    let royal_chars = evaluated
        .get(royal_role.id())
        .expect("Royal Role evaluated characteristics");
    assert!(
        royal_chars
            .current_enchantment_subtypes
            .contains(&EnchantmentSubtype::Aura),
        "Royal Role token must have EnchantmentSubtype::Aura, got {:?}",
        royal_chars.current_enchantment_subtypes
    );
    assert!(
        royal_chars
            .current_enchantment_subtypes
            .contains(&EnchantmentSubtype::Role),
        "Royal Role token must have EnchantmentSubtype::Role, got {:?}",
        royal_chars.current_enchantment_subtypes
    );
}
