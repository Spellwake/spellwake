//! End-to-end regression tests for Wave 3 Stage 3 CR bug batch `23_wave3_batch_04`.
//!
//! Compiles real Oracle texts through `spellwake-oracle-compiler` ->
//! `spellwake-card-programs` (`compile_custom_card`) -> live `GameState` execution,
//! verifying all 3 bug tags:
//! 1. `attacked_this_turn_lowered_as_currently_attacking` (Hexhaven Dueling Arena,
//!    Agent Frank Horrigan)
//! 2. `attraction_lights_zero_never_visited` (Balloon Stand, Gift Shop)
//! 3. `aura_sacrifice_attached_host_lki_lost` (Crown of Fury, Carapace)

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardCompiled, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    characteristics::KeywordAbility,
    combat::{AttackDeclaration, CombatDecision, CombatRules},
    effects::{DecisionReply, Program, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    mana::{CastingPayment, FloatingMana, ManaAbilityRef, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    setup::GameSeed,
    shuffle::EntropyTape,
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
        .expect("spawn compile thread")
        .join()
        .expect("join compile thread")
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

fn start_game(cards: Vec<SeedCard>, mana: &[(SeatId, ManaType, i64)]) -> GameState {
    let vocab = load_vocab();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "release".into(),
        vocab.rules_revision().into(),
        "catalogue".into(),
        "programs".into(),
        "wave3-batch-04-e2e".into(),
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
        vec![ALICE, BOB],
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
        GameId(9304),
        context,
        seed,
        TurnStart {
            number: 2,
            step: Step::PrecombatMain,
        },
    )
    .expect("initialize game")
    .into_state()
    .with_entropy(EntropyTape::new(vec![1; 64]))
}

fn pay_mana_payment(spends: &[(ManaType, i64)]) -> ManaPayment {
    let items: Vec<ManaSpend> = spends
        .iter()
        .map(|&(mana_type, amount)| ManaSpend {
            mana_type,
            amount: amount.into(),
        })
        .collect();
    ManaPayment {
        spend: items,
        from_lots: std::collections::BTreeMap::new(),
    }
}

fn pay_casting(spends: &[(ManaType, i64)]) -> CastingPayment {
    CastingPayment {
        mana: Some(pay_mana_payment(spends)),
        ..CastingPayment::default()
    }
}

fn object_id(g: &GameState, card: u64) -> ObjectId {
    g.execution()
        .window()
        .cards()
        .iter()
        .find(|c| c.card_id() == Some(CardId(card)))
        .map(|c| c.id())
        .unwrap_or_else(|| panic!("CardId({card}) not found in game"))
}

fn card_zone(g: &GameState, card: u64) -> ObjectZone {
    g.execution()
        .window()
        .cards()
        .iter()
        .find(|c| c.card_id() == Some(CardId(card)))
        .map(|c| c.zone())
        .unwrap_or_else(|| panic!("CardId({card}) not found in game"))
}

fn pt_of(
    g: &GameState,
    id: ObjectId,
) -> (
    spellwake_contracts::RulesInteger,
    spellwake_contracts::RulesInteger,
) {
    let ev = g.execution().evaluated_characteristics().expect("eval");
    let ch = ev.get(id).expect("object characteristics");
    let pt = ch.power_toughness.as_ref().expect("creature P/T");
    (pt.derived.power.clone(), pt.derived.toughness.clone())
}

fn submit(state: &GameState, actor: SeatId, command: GameCommand) -> GameState {
    state
        .advance(GameInput {
            basis: state.basis().clone(),
            actor,
            command: command.clone(),
        })
        .unwrap_or_else(|err| {
            panic!(
                "command {command:?} by {actor:?} failed: {err:?} (turn={:?}, phase={:?})",
                state.turn().map(|t| t.position()),
                state.execution().window().phase()
            )
        })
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

fn resolve_all(mut g: GameState) -> GameState {
    for _ in 0..40 {
        if g.execution().window().entries().is_empty() && g.pending_decision().is_none() {
            break;
        }
        g = pass(&g);
    }
    assert!(
        g.execution().window().entries().is_empty(),
        "stack failed to empty"
    );
    g
}

fn advance_to_attackers_decision(mut g: GameState) -> GameState {
    for _ in 0..40 {
        if let Some(decision) = g.pending_decision()
            && matches!(
                decision.frame(),
                RuleFrame::Combat(CombatDecision::Attackers(_))
            )
        {
            return g;
        }
        g = pass(&g);
    }
    panic!(
        "did not reach DeclareAttackers decision; at {:?}",
        g.turn().map(|t| t.position())
    );
}

fn advance_to_step(mut g: GameState, target_turn: u64, target_step: Step) -> GameState {
    for _ in 0..200 {
        let pos = g.turn().expect("turn active").position();
        if pos.number == target_turn
            && pos.step == target_step
            && g.pending_decision().is_none()
            && matches!(g.execution().window().phase(), WindowPhase::Priority(_))
        {
            return g;
        }
        if let Some(decision) = g.pending_decision() {
            let reply = match decision.frame() {
                RuleFrame::Combat(CombatDecision::Attackers(_)) => {
                    DecisionReply::DeclareAttackers(Vec::new())
                }
                RuleFrame::Combat(CombatDecision::Blockers(_)) => {
                    DecisionReply::DeclareBlockers(Vec::new())
                }
                other => panic!("unexpected decision while advancing turns: {other:?}"),
            };
            g = submit(
                &g,
                decision.chooser(),
                GameCommand::Reply {
                    decision: decision.id(),
                    choice: reply,
                },
            );
        } else {
            g = pass(&g);
        }
    }
    panic!(
        "failed to reach turn {target_turn} step {target_step:?}; at {:?}",
        g.turn().map(|t| t.position())
    );
}

// ---------------------------------------------------------------------------
// Tag 1: `attacked_this_turn_lowered_as_currently_attacking`
// ---------------------------------------------------------------------------

#[test]
fn hexhaven_dueling_arena_targets_creature_that_attacked_this_turn_in_postcombat_main() {
    let arena_prog = compile_program(
        "Hexhaven Dueling Arena",
        None,
        "Land",
        "{T}: Add {C}.\n{2}, {T}: Target creature that attacked this turn becomes prepared. Activate only as a sorcery.",
        None,
    );
    let duelist_prog = compile_program(
        "Eager Duelist",
        Some("{1}{R}"),
        "Creature — Human Warrior",
        "Haste",
        Some(("2", "2")),
    );
    let wastes_prog = compile_program("Wastes", None, "Basic Land", "{T}: Add {C}.", None);

    let prepare_ability_id = arena_prog
        .activated
        .iter()
        .find(|ab| ab.body.requires_target())
        .expect("Hexhaven Dueling Arena must have targeted activated ability")
        .id;
    let wastes_mana_id = wastes_prog.mana.first().expect("Wastes mana ability").id;

    let mut g = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: arena_prog,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: duelist_prog,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: wastes_prog.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: wastes_prog.clone(),
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: wastes_prog.clone(),
            },
            SeedCard {
                card: CardId(6),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: wastes_prog,
            },
        ],
        &[(ALICE, ManaType::Colourless, 2)],
    );

    let arena_id = object_id(&g, 1);
    let duelist_id = object_id(&g, 2);
    let wastes_a = object_id(&g, 3);
    let wastes_b = object_id(&g, 4);

    // Negative check: before attacking, targeting Eager Duelist must be rejected.
    let pre_combat_attempt = g.advance(GameInput {
        basis: g.basis().clone(),
        actor: ALICE,
        command: GameCommand::ActivateAbility {
            source: arena_id,
            ability: prepare_ability_id,
            target: TargetRef::Object(duelist_id),
            payment: Some(pay_mana_payment(&[(ManaType::Colourless, 2)])),
        },
    });
    assert!(
        pre_combat_attempt.is_err(),
        "Hexhaven Dueling Arena must reject a creature that has not attacked this turn"
    );

    // Move to DeclareAttackers and attack with Eager Duelist.
    g = advance_to_attackers_decision(g);
    let dec_id = g.pending_decision().expect("attackers decision").id();
    g = submit(
        &g,
        ALICE,
        GameCommand::Reply {
            decision: dec_id,
            choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                attacker: duelist_id,
                defender: BOB,
                defending_planeswalker: None,
            }]),
        },
    );

    // Advance to PostcombatMain: Eager Duelist is no longer currently attacking,
    // but DID attack earlier this turn.
    g = advance_to_step(g, 2, Step::PostcombatMain);

    // Tap both Wastes for {C}{C}.
    g = submit(
        &g,
        ALICE,
        GameCommand::ActivateMana {
            source: wastes_a,
            ability: ManaAbilityRef::Printed(wastes_mana_id),
        },
    );
    g = submit(
        &g,
        ALICE,
        GameCommand::ActivateMana {
            source: wastes_b,
            ability: ManaAbilityRef::Printed(wastes_mana_id),
        },
    );

    // Activate Hexhaven Dueling Arena's sorcery-speed ability targeting Eager Duelist.
    g = submit(
        &g,
        ALICE,
        GameCommand::ActivateAbility {
            source: arena_id,
            ability: prepare_ability_id,
            target: TargetRef::Object(duelist_id),
            payment: Some(pay_mana_payment(&[(ManaType::Colourless, 2)])),
        },
    );
    assert_eq!(
        g.execution().window().entries().len(),
        1,
        "Hexhaven Dueling Arena's sorcery-speed ability must be legal in PostcombatMain for a creature that attacked this turn"
    );
    g = resolve_all(g);
    assert!(
        g.execution().window().entries().is_empty(),
        "Hexhaven Dueling Arena ability must resolve cleanly"
    );
}

#[test]
fn agent_frank_horrigan_keeps_indestructible_in_postcombat_main() {
    let frank_prog = compile_program(
        "Agent Frank Horrigan",
        Some("{4}{B}{G}"),
        "Legendary Creature — Human Mutant",
        "Agent Frank Horrigan has indestructible as long as it attacked this turn.\nWhenever Agent Frank Horrigan enters or attacks, proliferate twice.",
        Some(("7", "6")),
    );
    let filler_prog = compile_program("Forest", None, "Basic Land — Forest", "", None);

    let mut g = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: frank_prog,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: filler_prog.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: filler_prog.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: filler_prog.clone(),
            },
            SeedCard {
                card: CardId(5),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: filler_prog,
            },
        ],
        &[],
    );

    let frank_id = object_id(&g, 1);

    // Before attacking: must NOT have indestructible.
    assert!(
        !g.execution()
            .evaluated_characteristics()
            .unwrap()
            .get(frank_id)
            .unwrap()
            .has_keyword(KeywordAbility::Indestructible),
        "Agent Frank Horrigan must not have indestructible before attacking"
    );

    // Declare Agent Frank Horrigan as an attacker (on Alice's first non-summoning-sick combat).
    g = advance_to_attackers_decision(g);
    let attack_turn = g.turn().expect("turn active").position().number;
    let dec_id = g.pending_decision().expect("attackers decision").id();
    g = submit(
        &g,
        ALICE,
        GameCommand::Reply {
            decision: dec_id,
            choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                attacker: frank_id,
                defender: BOB,
                defending_planeswalker: None,
            }]),
        },
    );

    // During combat: must have indestructible.
    assert!(
        g.execution()
            .evaluated_characteristics()
            .unwrap()
            .get(frank_id)
            .unwrap()
            .has_keyword(KeywordAbility::Indestructible),
        "Agent Frank Horrigan must have indestructible during combat after attacking"
    );

    // Advance to PostcombatMain (combat has ended, still the same turn).
    g = advance_to_step(g, attack_turn, Step::PostcombatMain);
    assert!(
        g.execution()
            .evaluated_characteristics()
            .unwrap()
            .get(frank_id)
            .unwrap()
            .has_keyword(KeywordAbility::Indestructible),
        "Agent Frank Horrigan must KEEP indestructible in PostcombatMain because it attacked this turn"
    );

    // Advance to the next turn's PrecombatMain: must lose indestructible on the next turn.
    g = advance_to_step(g, attack_turn + 1, Step::PrecombatMain);
    assert!(
        !g.execution()
            .evaluated_characteristics()
            .unwrap()
            .get(frank_id)
            .unwrap()
            .has_keyword(KeywordAbility::Indestructible),
        "Agent Frank Horrigan must lose indestructible on the next turn"
    );
}

// ---------------------------------------------------------------------------
// Tag 2: `attraction_lights_zero_never_visited`
// ---------------------------------------------------------------------------

#[test]
fn balloon_stand_compiled_attraction_lights_trigger_visit_on_roll() {
    let balloon_stand = compile_program(
        "Balloon Stand",
        None,
        "Artifact — Attraction",
        "Visit — Create a 1/1 red Balloon creature token with flying.",
        None,
    );
    assert_ne!(
        balloon_stand.attraction_lights, 0,
        "Compiled Attraction must have non-zero attraction_lights"
    );
    assert_eq!(
        balloon_stand.attraction_lights & (1u8 << 1),
        0,
        "CR 717.2: light 1 is never lit on an Attraction"
    );
    assert_eq!(
        balloon_stand.attraction_lights, 0b0111_1100,
        "Compiled Attraction must have lights 2..=6 lit"
    );

    let roll_visit = compile_program(
        "Roll Visit",
        Some("{R}"),
        "Sorcery",
        "Roll to visit your Attractions.",
        None,
    );

    // Entropy 2 -> die roll 3 (lit), then entropy 0 -> die roll 1 (unlit).
    let mut g = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: balloon_stand,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: roll_visit.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: roll_visit,
            },
        ],
        &[(ALICE, ManaType::Red, 2)],
    )
    .with_entropy(EntropyTape::new(vec![2, 0]));

    // Roll 3 -> must visit Balloon Stand and create a 1/1 Balloon token with flying.
    let spell1 = object_id(&g, 2);
    g = submit(
        &g,
        ALICE,
        GameCommand::CastUntargeted {
            spell: spell1,
            payment: Some(pay_mana_payment(&[(ManaType::Red, 1)])),
        },
    );
    g = resolve_all(g);

    let tokens_after_roll_3 = g
        .execution()
        .evaluated_characteristics()
        .unwrap()
        .objects
        .values()
        .filter(|o| o.zone == ObjectZone::Battlefield && o.is_creature())
        .count();
    assert_eq!(
        tokens_after_roll_3, 1,
        "Rolling 3 must trigger Balloon Stand's Visit ability and create a Balloon token"
    );

    // Roll 1 -> unlit per CR 717.2, must NOT visit Balloon Stand.
    let spell2 = object_id(&g, 3);
    g = submit(
        &g,
        ALICE,
        GameCommand::CastUntargeted {
            spell: spell2,
            payment: Some(pay_mana_payment(&[(ManaType::Red, 1)])),
        },
    );
    g = resolve_all(g);

    let tokens_after_roll_1 = g
        .execution()
        .evaluated_characteristics()
        .unwrap()
        .objects
        .values()
        .filter(|o| o.zone == ObjectZone::Battlefield && o.is_creature())
        .count();
    assert_eq!(
        tokens_after_roll_1, 1,
        "Rolling 1 must NOT visit Balloon Stand (light 1 is never lit)"
    );
}

#[test]
fn gift_shop_compiled_attraction_lights_trigger_visit_on_roll() {
    let gift_shop = compile_program(
        "Gift Shop",
        None,
        "Artifact — Attraction",
        "Visit — You gain 2 life.",
        None,
    );
    assert_eq!(
        gift_shop.attraction_lights, 0b0111_1100,
        "Gift Shop must compile with lights 2..=6 lit"
    );

    let roll_visit = compile_program(
        "Roll Visit",
        Some("{U}"),
        "Sorcery",
        "Roll to visit your Attractions.",
        None,
    );

    // Entropy 5 -> die roll 6 (always lit on every Attraction per CR 717.2).
    let mut g = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: gift_shop,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: roll_visit,
            },
        ],
        &[(ALICE, ManaType::Blue, 1)],
    )
    .with_entropy(EntropyTape::new(vec![5]));

    let spell = object_id(&g, 2);
    g = submit(
        &g,
        ALICE,
        GameCommand::CastUntargeted {
            spell,
            payment: Some(pay_mana_payment(&[(ManaType::Blue, 1)])),
        },
    );
    g = resolve_all(g);

    assert_eq!(
        g.execution().life_total(ALICE),
        Some(&22.into()),
        "Rolling 6 must trigger Gift Shop's Visit ability and gain 2 life"
    );
}

// ---------------------------------------------------------------------------
// Tag 3: `aura_sacrifice_attached_host_lki_lost`
// ---------------------------------------------------------------------------

#[test]
fn crown_of_fury_sacrifice_lki_buffs_enchanted_creature_and_shared_type_creatures() {
    let crown_prog = compile_program(
        "Crown of Fury",
        Some("{1}{R}"),
        "Enchantment — Aura",
        "Enchant creature\nEnchanted creature gets +1/+0 and has first strike.\nSacrifice Crown of Fury: Enchanted creature and other creatures that share a creature type with it get +1/+0 and gain first strike until end of turn.",
        None,
    );
    let goblin_prog = compile_program(
        "Raging Goblin",
        Some("{R}"),
        "Creature — Goblin Berserker",
        "",
        Some(("1", "1")),
    );
    let bear_prog = compile_program(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );

    let sac_ability_id = crown_prog
        .activated
        .first()
        .expect("Crown of Fury sacrifice ability")
        .id;

    let mut g = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: crown_prog,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: goblin_prog.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: goblin_prog,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear_prog,
            },
        ],
        &[(ALICE, ManaType::Red, 2)],
    );

    let crown_id = object_id(&g, 1);
    let host_goblin = object_id(&g, 2);
    let other_goblin = object_id(&g, 3);
    let bear_id = object_id(&g, 4);

    // Cast Crown of Fury enchanting host_goblin.
    g = submit(
        &g,
        ALICE,
        GameCommand::CastWithResources {
            spell: crown_id,
            target: Some(TargetRef::Object(host_goblin)),
            payment: pay_casting(&[(ManaType::Red, 2)]),
        },
    );
    g = resolve_all(g);

    // Verify static buff while attached.
    let crown_on_bf = object_id(&g, 1);
    assert_eq!(pt_of(&g, host_goblin), (2.into(), 1.into()));
    assert_eq!(pt_of(&g, other_goblin), (1.into(), 1.into()));
    {
        let eval = g.execution().evaluated_characteristics().unwrap();
        assert!(
            eval.get(host_goblin)
                .unwrap()
                .has_keyword(KeywordAbility::FirstStrike)
        );
        assert!(
            !eval
                .get(other_goblin)
                .unwrap()
                .has_keyword(KeywordAbility::FirstStrike)
        );
    }

    // Activate Crown of Fury's sacrifice ability.
    g = submit(
        &g,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: crown_on_bf,
            ability: sac_ability_id,
            payment: None,
        },
    );
    assert_eq!(
        card_zone(&g, 1),
        ObjectZone::Graveyard(ALICE),
        "Crown of Fury must be in graveyard after paying sacrifice cost"
    );

    // Resolve the ability: CR 608.2h LKI must remember host_goblin so BOTH Goblins get +1/+0 and first strike.
    g = resolve_all(g);

    assert_eq!(
        pt_of(&g, host_goblin),
        (2.into(), 1.into()),
        "Previously enchanted Goblin must get +1/+0 via CR 608.2h LKI"
    );
    assert_eq!(
        pt_of(&g, other_goblin),
        (2.into(), 1.into()),
        "Other Goblin sharing a creature type with previously enchanted Goblin must get +1/+0"
    );
    assert_eq!(
        pt_of(&g, bear_id),
        (2.into(), 2.into()),
        "Non-Goblin Bear must NOT get +1/+0"
    );

    let eval = g.execution().evaluated_characteristics().unwrap();
    assert!(
        eval.get(host_goblin)
            .unwrap()
            .has_keyword(KeywordAbility::FirstStrike),
        "Previously enchanted Goblin must gain first strike via CR 608.2h LKI"
    );
    assert!(
        eval.get(other_goblin)
            .unwrap()
            .has_keyword(KeywordAbility::FirstStrike),
        "Other Goblin sharing a creature type with previously enchanted Goblin must gain first strike"
    );
    assert!(
        !eval
            .get(bear_id)
            .unwrap()
            .has_keyword(KeywordAbility::FirstStrike),
        "Non-Goblin Bear must NOT gain first strike"
    );
}

#[test]
fn carapace_sacrifice_lki_regenerates_enchanted_creature() {
    let carapace_prog = compile_program(
        "Carapace",
        Some("{G}"),
        "Enchantment — Aura",
        "Enchant creature\nEnchanted creature gets +0/+2.\nSacrifice Carapace: Regenerate enchanted creature.",
        None,
    );
    let bear_prog = compile_program(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );
    let bolt_prog = compile_program(
        "Lightning Bolt",
        Some("{R}"),
        "Instant",
        "Lightning Bolt deals 3 damage to any target.",
        None,
    );

    let sac_ability_id = carapace_prog
        .activated
        .first()
        .expect("Carapace sacrifice ability")
        .id;

    let mut g = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: carapace_prog,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear_prog,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bolt_prog,
            },
        ],
        &[(ALICE, ManaType::Green, 1), (ALICE, ManaType::Red, 1)],
    );

    let carapace_id = object_id(&g, 1);
    let bear_id = object_id(&g, 2);
    let bolt_id = object_id(&g, 3);

    // Cast Carapace enchanting Grizzly Bears.
    g = submit(
        &g,
        ALICE,
        GameCommand::CastWithResources {
            spell: carapace_id,
            target: Some(TargetRef::Object(bear_id)),
            payment: pay_casting(&[(ManaType::Green, 1)]),
        },
    );
    g = resolve_all(g);

    let carapace_on_bf = object_id(&g, 1);
    assert_eq!(
        pt_of(&g, bear_id),
        (2.into(), 4.into()),
        "Grizzly Bears should be 2/4 while enchanted by Carapace"
    );

    // Activate 'Sacrifice Carapace: Regenerate enchanted creature.'
    g = submit(
        &g,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: carapace_on_bf,
            ability: sac_ability_id,
            payment: None,
        },
    );
    assert_eq!(
        card_zone(&g, 1),
        ObjectZone::Graveyard(ALICE),
        "Carapace must be in graveyard after sacrifice"
    );
    g = resolve_all(g);

    // Now cast Lightning Bolt targeting Grizzly Bears (now 2/2 with regeneration shield).
    g = submit(
        &g,
        ALICE,
        GameCommand::CastWithResources {
            spell: bolt_id,
            target: Some(TargetRef::Object(bear_id)),
            payment: pay_casting(&[(ManaType::Red, 1)]),
        },
    );
    g = resolve_all(g);

    assert_eq!(
        card_zone(&g, 2),
        ObjectZone::Battlefield,
        "Grizzly Bears must survive Lightning Bolt via Carapace's regeneration shield (CR 608.2h LKI)"
    );
}
