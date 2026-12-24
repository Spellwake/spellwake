//! Regression tests for Stage 3 cluster `06_one_or_more_grouping` (CR 603.2c):
//! - "Whenever one or more <objects> deal combat damage to a player / you" batches per damaged player (`OneOrMoreByPlayer`).
//! - "Whenever one or more <cards> leave your graveyard" preserves graveyard owner (`Controller`) and batches simultaneous departures (`OneOrMoreByPlayer`).
//! - Singular indefinite triggers ("Whenever a/an/another <object> ...") retain `EachOccurrence` rather than collapsing into batched grouping.

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    combat::{AttackDeclaration, CombatRules},
    effects::{DecisionReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, NativeCandidate, RuleFrame},
    object_identity::{CardId, GameObject, ObjectDestination, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{PlayerRelation, TriggerEvent, TriggerGrouping, TriggerZone},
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
) -> spellwake_card_programs::custom_card::CustomCardCompiled {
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

fn object(game: &GameState, card: u64) -> &GameObject {
    let cards = game.execution().window().cards();
    cards
        .get(cards.current_identity(CardId(card)).expect("card id"))
        .expect("object")
}

fn start_game(seats: Vec<SeatId>, cards: Vec<SeedCard>) -> GameState {
    let vocab = load_vocab();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "one-or-more-grouping-test".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "one-or-more-grouping-v1".into(),
        "one-or-more-grouping-test".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let battlefield_order: Vec<CardId> = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let first = seats[0];
    GameState::initialize_scheduled(
        GameId(1),
        context,
        GameSeed::with_uniform_life(
            seats,
            first,
            cards,
            battlefield_order,
            vec![],
            20.into(),
            CombatRules::UnrestrictedFreeForAll,
            vocab,
            names,
        ),
        TurnStart {
            number: 2,
            step: Step::PrecombatMain,
        },
    )
    .expect("init game")
    .into_state()
}

#[test]
fn one_or_more_combat_damage_cluster_cards_lower_with_one_or_more_by_player() {
    let cards = [
        (
            "Professional Face-Breaker",
            Some("{2}{R}"),
            "Creature — Human Warrior",
            "Menace\nWhenever one or more creatures you control deal combat damage to a player, create a Treasure token.\nSacrifice a Treasure: Exile the top card of your library. You may play that card this turn.",
            Some(("2", "3")),
        ),
        (
            "The Odd Acorn Gang",
            Some("{2}{B}{G}"),
            "Legendary Creature — Squirrel Warrior",
            "Menace, trample\nTap two untapped Squirrels you control: Target Squirrel gets +2/+2 and gains trample until end of turn.\nWhenever one or more Squirrels you control deal combat damage to a player, draw a card.",
            Some(("5", "5")),
        ),
        (
            "Witch-king of Angmar",
            Some("{3}{B}{B}"),
            "Legendary Creature — Wraith Noble",
            "Flying\nWhenever one or more creatures deal combat damage to you, each opponent sacrifices a creature that dealt combat damage to you this turn. The Ring tempts you.\nDiscard a card: Witch-king of Angmar gains indestructible until end of turn. Tap it.",
            Some(("5", "3")),
        ),
        (
            "Olivia, Opulent Outlaw",
            Some("{1}{R}{W}{B}"),
            "Legendary Creature — Vampire Assassin",
            "Flying, lifelink\nWhenever one or more outlaws you control deal combat damage to a player, create a Treasure token.\n{3}, Sacrifice two Treasures: Put two +1/+1 counters on each creature you control. Activate only as a sorcery.",
            Some(("3", "3")),
        ),
        (
            "Pyrewild Shaman",
            Some("{2}{R}"),
            "Creature — Goblin Shaman",
            "Bloodrush — {1}{R}, Discard Pyrewild Shaman: Target attacking creature gets +3/+1 until end of turn.\nWhenever one or more creatures you control deal combat damage to a player, if Pyrewild Shaman is in your graveyard, you may pay {3}. If you do, return Pyrewild Shaman to your hand.",
            Some(("3", "1")),
        ),
        (
            "Starscream, Power Hungry",
            Some("{3}{B}"),
            "Legendary Artifact Creature — Robot",
            "Flying\nWhenever one or more creatures deal combat damage to you, convert Starscream.\nWhenever you draw a card, if you're the monarch, target opponent loses 2 life.",
            Some(("2", "3")),
        ),
    ];

    for (name, mana, ty, text, pt) in cards {
        let compiled = compile_single(name, mana, ty, text, pt);
        assert!(
            compiled.report.stage2_playable,
            "{name} diagnostics: {:?}",
            compiled.report.diagnostics
        );
        let prog = compiled.program.expect(name);
        let dmg_trig = prog
            .triggered
            .iter()
            .find(|t| {
                matches!(
                    *t.condition.event,
                    TriggerEvent::DealsDamage {
                        combat_only: true,
                        ..
                    }
                )
            })
            .unwrap_or_else(|| panic!("{name} must have a combat DealsDamage trigger"));
        assert_eq!(
            dmg_trig.grouping,
            TriggerGrouping::OneOrMoreByPlayer,
            "{name} combat damage trigger must use OneOrMoreByPlayer"
        );
        if name == "Pyrewild Shaman" {
            assert_eq!(dmg_trig.condition.zone, TriggerZone::Graveyard);
        }
    }
}

#[test]
fn one_or_more_leaves_graveyard_cluster_cards_preserve_owner_and_batch_grouping() {
    let cards = [
        (
            "Willow Geist",
            Some("{G}"),
            "Creature — Treefolk Spirit",
            "Trample\nWhenever one or more cards leave your graveyard, put a +1/+1 counter on Willow Geist.\nWhen Willow Geist dies, you gain life equal to its power.",
            Some(("1", "1")),
            PlayerRelation::Controller,
        ),
        (
            "Imotekh the Stormlord",
            Some("{2}{B}{B}"),
            "Legendary Artifact Creature — Necron",
            "Phaeron — Whenever one or more artifact cards leave your graveyard, create two 2/2 black Necron Warrior artifact creature tokens.\nGrand Strategist — At the beginning of combat on your turn, another target artifact creature you control gets +2/+2 and gains menace until end of turn.",
            Some(("3", "3")),
            PlayerRelation::Controller,
        ),
        (
            "Soul Enervation",
            Some("{3}{B}"),
            "Enchantment",
            "When Soul Enervation enters, target creature gets -4/-4 until end of turn.\nWhenever one or more creature cards leave your graveyard, each opponent loses 1 life and you gain 1 life.",
            None,
            PlayerRelation::Controller,
        ),
        (
            "Teval's Judgment",
            Some("{4}{B}"),
            "Enchantment",
            "Whenever one or more cards leave your graveyard, choose one —\n• Create a 2/2 black Zombie Druid creature token.\n• Create a Treasure token.\n• Surveil 2.",
            None,
            PlayerRelation::Controller,
        ),
        (
            "Opponent Graveyard Watcher",
            Some("{2}{B}"),
            "Enchantment",
            "Whenever one or more cards leave an opponent's graveyard, draw a card.",
            None,
            PlayerRelation::Opponent,
        ),
    ];

    for (name, mana, ty, text, pt, expected_player) in cards {
        let compiled = compile_single(name, mana, ty, text, pt);
        assert!(
            compiled.report.stage2_playable,
            "{name} diagnostics: {:?}",
            compiled.report.diagnostics
        );
        let prog = compiled.program.expect(name);
        let lg_trig = prog
            .triggered
            .iter()
            .find(|t| matches!(&*t.condition.event, TriggerEvent::LeavesGraveyard { .. }))
            .unwrap_or_else(|| panic!("{name} must have a LeavesGraveyard trigger"));
        assert_eq!(
            lg_trig.grouping,
            TriggerGrouping::OneOrMoreByPlayer,
            "{name} LeavesGraveyard trigger must use OneOrMoreByPlayer"
        );
        let TriggerEvent::LeavesGraveyard { player, .. } = *lg_trig.condition.event else {
            unreachable!();
        };
        assert_eq!(
            player, expected_player,
            "{name} LeavesGraveyard must scope to {expected_player:?}, got {player:?}"
        );
    }
}

#[test]
fn singular_indefinite_triggers_keep_each_occurrence_grouping() {
    let cards = [
        (
            "Blood Artist",
            Some("{1}{B}"),
            "Creature — Vampire",
            "Whenever Blood Artist or another creature dies, target player loses 1 life and you gain 1 life.",
            Some(("0", "1")),
        ),
        (
            "Midnight Reaper",
            Some("{2}{B}"),
            "Creature — Zombie Knight",
            "Whenever a nontoken creature you control dies, Midnight Reaper deals 1 damage to you and you draw a card.",
            Some(("3", "2")),
        ),
        (
            "Singular Squirrel Combat Damage",
            Some("{2}{G}"),
            "Enchantment",
            "Whenever a Squirrel you control deals combat damage to a player, draw a card.",
            None,
        ),
        (
            "Singular Card Leaves Graveyard",
            Some("{1}{G}"),
            "Enchantment",
            "Whenever a card leaves your graveyard, draw a card.",
            None,
        ),
    ];

    for (name, mana, ty, text, pt) in cards {
        let compiled = compile_single(name, mana, ty, text, pt);
        assert!(
            compiled.report.stage2_playable,
            "{name} diagnostics: {:?}",
            compiled.report.diagnostics
        );
        let prog = compiled.program.expect(name);
        assert_eq!(
            prog.triggered[0].grouping,
            TriggerGrouping::EachOccurrence,
            "{name} singular trigger must use EachOccurrence, not batched grouping"
        );
        if name == "Singular Card Leaves Graveyard" {
            let TriggerEvent::LeavesGraveyard { player, .. } = *prog.triggered[0].condition.event
            else {
                panic!("expected LeavesGraveyard");
            };
            assert_eq!(player, PlayerRelation::Controller);
        }
    }
}

#[test]
fn live_professional_face_breaker_batches_per_damaged_player() {
    let pfb = *compile_single(
        "Professional Face-Breaker",
        Some("{2}{R}"),
        "Creature — Human Warrior",
        "Menace\nWhenever one or more creatures you control deal combat damage to a player, create a Treasure token.\nSacrifice a Treasure: Exile the top card of your library. You may play that card this turn.",
        Some(("2", "3")),
    )
    .program
    .expect("Professional Face-Breaker");
    let bear = *compile_single(
        "Haste Bear",
        Some("{1}{R}"),
        "Creature — Bear",
        "Haste",
        Some(("2", "2")),
    )
    .program
    .expect("Haste Bear");

    let mut gm = start_game(
        vec![ALICE, BOB, CHARLIE],
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: pfb,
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
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear,
            },
        ],
    );

    let bear1 = object(&gm, 2).id();
    let bear2 = object(&gm, 3).id();
    let bear3 = object(&gm, 4).id();

    while gm.pending_decision().is_none() {
        gm = pass(&gm);
    }
    let att_dec = gm.pending_decision().expect("declare attackers").id();
    gm = advance(
        &gm,
        ALICE,
        GameCommand::Reply {
            decision: att_dec,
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
                AttackDeclaration {
                    attacker: bear3,
                    defender: CHARLIE,
                    defending_planeswalker: None,
                },
            ]),
        },
    )
    .into_state();

    while gm.turn().unwrap().position().step != Step::CombatDamage {
        if let Some(dec) = gm.pending_decision() {
            let id = dec.id();
            let chooser = dec.chooser();
            gm = advance(
                &gm,
                chooser,
                GameCommand::Reply {
                    decision: id,
                    choice: DecisionReply::DeclareBlockers(vec![]),
                },
            )
            .into_state();
        } else {
            gm = pass(&gm);
        }
    }

    while gm.pending_decision().is_none() && gm.execution().window().entries().is_empty() {
        gm = pass(&gm);
    }
    let dec = gm
        .pending_decision()
        .expect("2 damaged players must produce TriggerOrder");
    let RuleFrame::Triggers(ref order) = *dec.frame() else {
        panic!("expected RuleFrame::Triggers, got {:?}", dec.frame());
    };
    assert_eq!(
        order.instances().len(),
        2,
        "2 creatures hitting BOB + 1 hitting CHARLIE must queue 2 triggers, not 3"
    );
}

#[test]
fn live_willow_geist_batches_graveyard_exile_and_ignores_opponent_graveyard() {
    let wg = *compile_single(
        "Willow Geist",
        Some("{G}"),
        "Creature — Treefolk Spirit",
        "Trample\nWhenever one or more cards leave your graveyard, put a +1/+1 counter on Willow Geist.\nWhen Willow Geist dies, you gain life equal to its power.",
        Some(("1", "1")),
    )
    .program
    .expect("Willow Geist");

    let exile_gy = *compile_single(
        "Free Graveyard Exile",
        Some("{0}"),
        "Sorcery",
        "Exile target player's graveyard.",
        None,
    )
    .program
    .expect("Free Graveyard Exile");

    let bear = *compile_single(
        "Haste Bear",
        Some("{1}{R}"),
        "Creature — Bear",
        "Haste",
        Some(("2", "2")),
    )
    .program
    .expect("Haste Bear");

    let mut gm = start_game(
        vec![ALICE, BOB],
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: wg,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: exile_gy.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: exile_gy,
            },
            SeedCard {
                card: CardId(10),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(11),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(12),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(20),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(21),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: bear,
            },
        ],
    );

    // 1. Exile all 3 cards from ALICE's graveyard simultaneously -> triggers ONCE.
    let spell1 = object(&gm, 2).id();
    gm = advance(
        &gm,
        ALICE,
        GameCommand::Cast {
            spell: spell1,
            target: TargetRef::Player(ALICE),
        },
    )
    .into_state();
    gm = pass(&gm);
    gm = pass(&gm);
    assert_eq!(object(&gm, 10).zone(), ObjectZone::Exile);
    assert_eq!(object(&gm, 11).zone(), ObjectZone::Exile);
    assert_eq!(object(&gm, 12).zone(), ObjectZone::Exile);
    assert!(gm.pending_decision().is_none());
    assert_eq!(
        gm.execution().window().entries().len(),
        1,
        "exiling 3 cards simultaneously from ALICE's graveyard must queue exactly 1 Willow Geist trigger"
    );
    gm = pass(&gm);
    gm = pass(&gm);
    assert!(gm.execution().window().entries().is_empty());

    // 2. Exile all 2 cards from BOB's graveyard -> MUST NOT trigger ALICE's Willow Geist.
    let spell2 = object(&gm, 3).id();
    gm = advance(
        &gm,
        ALICE,
        GameCommand::Cast {
            spell: spell2,
            target: TargetRef::Player(BOB),
        },
    )
    .into_state();
    gm = pass(&gm);
    gm = pass(&gm);
    assert_eq!(object(&gm, 20).zone(), ObjectZone::Exile);
    assert_eq!(object(&gm, 21).zone(), ObjectZone::Exile);
    assert_eq!(
        gm.execution().window().entries().len(),
        0,
        "cards leaving BOB's graveyard must NOT trigger ALICE's Willow Geist ('leave your graveyard')"
    );
}
