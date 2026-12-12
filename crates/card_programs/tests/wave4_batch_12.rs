//! End-to-end regression tests for Wave 4 batch `46_wave4_batch_12`:
//! 1. `sacrificed_source_counter_count_missing_lki` (CR 608.2h):
//!    - War Dance: `"At the beginning of your upkeep, you may put a verse counter on this
//!      enchantment. Sacrifice this enchantment: Target creature gets +X/+X until end of turn,
//!      where X is the number of verse counters on this enchantment."`
//!      Sacrificing War Dance with 2 verse counters must give target creature +2/+2 via LKI.
//!    - Barrin's Codex: `"At the beginning of your upkeep, you may put a page counter on this
//!      artifact. {4}, {T}, Sacrifice this artifact: Draw X cards, where X is the number of page
//!      counters on this artifact."`
//!      Sacrificing Barrin's Codex with 2 page counters must draw 2 cards via LKI.
//! 2. `spell_cast_filter_ignores_clause_mana_value`:
//!    - Angry Rabble: `"Whenever you cast a spell with mana value 4 or greater, this creature
//!      deals 1 damage to each opponent."`
//!      Casting MV 3 Centaur Courser must not trigger; casting MV 4 Hill Giant must trigger.
//!    - Ugin's Binding: `"Devoid (This card has no color.) Return target nonland permanent you
//!      don't control to its owner's hand. Whenever you cast a colorless spell with mana value 7
//!      or greater, you may exile this card from your graveyard. When you do, return each nonland
//!      permanent you don't control to its owner's hand."`
//!      Casting MV 4 colorless Juggernaut or MV 8 colored Scaled Wurm must not trigger from the
//!      graveyard; casting MV 8 colorless Breaker of Armies must trigger, exile Ugin's Binding on
//!      Take, and bounce Bob's nonland permanent via the reflexive trigger.
//! 3. `spell_cast_trigger_ignores_clause_mana_value`:
//!    - Kozilek's Unsealing: `"Devoid (This card has no color.) Whenever you cast a creature spell
//!      with mana value 4, 5, or 6, create two 0/1 colorless Eldrazi Spawn creature tokens with
//!      \"Sacrifice this token: Add {C}.\" Whenever you cast a creature spell with mana value 7 or
//!      greater, draw three cards."`
//!      MV 3 creature triggers neither; MV 4 creature triggers only the two-Spawn trigger; MV 7
//!      creature triggers only the draw-three trigger.
//!    - Kalemne, Disciple of Iroas: `"Double strike, vigilance. Whenever you cast a creature spell
//!      with mana value 5 or greater, you get an experience counter. Kalemne gets +1/+1 for each
//!      experience counter you have."`
//!      MV 4 creature and MV 5 noncreature do not trigger; MV 5 creature triggers, grants 1
//!      experience counter, and buffs Kalemne from 3/3 to 4/4.

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    combat::{CombatDecision, CombatRules},
    effects::{DecisionReply, OptionalEffectChoice, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    land::BasicLandType,
    mana::{FloatingMana, ManaAbilityRef, ManaPayment, ManaSpend, ManaType},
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

fn pay_mana(spends: &[(ManaType, i64)]) -> Option<ManaPayment> {
    Some(ManaPayment {
        spend: spends
            .iter()
            .map(|&(mana_type, amount)| ManaSpend {
                mana_type,
                amount: amount.into(),
            })
            .collect(),
        from_lots: std::collections::BTreeMap::new(),
    })
}

fn start_game(
    active: SeatId,
    step: Step,
    mut cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
) -> GameState {
    let basic = compile_single("Forest", None, "Basic Land \u{2014} Forest", "", None);
    for i in 0..10u64 {
        cards.push(SeedCard {
            card: CardId(10_000 + i),
            owner: ALICE,
            destination: ObjectDestination::LibraryBottom,
            program: basic.clone(),
        });
        cards.push(SeedCard {
            card: CardId(20_000 + i),
            owner: BOB,
            destination: ObjectDestination::LibraryBottom,
            program: basic.clone(),
        });
    }
    let vocab = load_vocab();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "release".into(),
        vocab.rules_revision().into(),
        "catalogue".into(),
        "programs".into(),
        "wave4-batch-12-e2e".into(),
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
        active,
        cards,
        battlefield_order,
        floating,
        20.into(),
        CombatRules::UnrestrictedFreeForAll,
        vocab,
        names,
    );
    GameState::initialize_scheduled(GameId(4612), context, seed, TurnStart { number: 1, step })
        .expect("init game")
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
        .unwrap_or_else(|e| panic!("command {command:?} failed for {actor:?}: {e:?}"))
        .into_state()
}

fn reply(state: &GameState, choice: DecisionReply) -> GameState {
    let decision = state.pending_decision().expect("pending decision");
    submit(
        state,
        decision.chooser(),
        GameCommand::Reply {
            decision: decision.id(),
            choice,
        },
    )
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

fn obj_by_card(state: &GameState, card: u64) -> &GameObject {
    state
        .execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.card_id() == Some(CardId(card)))
        .unwrap_or_else(|| panic!("card {card} not found"))
}

fn obj_id(state: &GameState, card: u64) -> ObjectId {
    obj_by_card(state, card).id()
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

fn drain_stack(mut s: GameState) -> GameState {
    for _ in 0..80 {
        if s.execution().window().entries().is_empty() && s.pending_decision().is_none() {
            break;
        }
        if let Some(d) = s.pending_decision() {
            match d.frame() {
                RuleFrame::TimestampOrder(order) => {
                    let ids = order.members().iter().map(|m| m.member).collect();
                    s = reply(&s, DecisionReply::TimestampOrder(ids));
                    continue;
                }
                other => panic!("unexpected pending decision while draining stack: {other:?}"),
            }
        }
        s = pass(&s);
    }
    assert!(
        s.execution().window().entries().is_empty() && s.pending_decision().is_none(),
        "stack should be completely drained"
    );
    s
}

// ============================================================================
// 1. sacrificed_source_counter_count_missing_lki (CR 608.2h)
// ============================================================================

#[test]
fn war_dance_sacrifice_cost_uses_lki_verse_counters() {
    let war_dance = compile_single(
        "War Dance",
        Some("{G}"),
        "Enchantment",
        "At the beginning of your upkeep, you may put a verse counter on this enchantment.\nSacrifice this enchantment: Target creature gets +X/+X until end of turn, where X is the number of verse counters on this enchantment.",
        None,
    );
    let sac_ability_id = war_dance.activated[0].id;
    let bear = compile_single(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature \u{2014} Bear",
        "",
        Some(("2", "2")),
    );

    let mut s = start_game(
        BOB,
        Step::End,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: war_dance,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear,
            },
        ],
        &[],
    );

    // Accumulate 2 verse counters across two of Alice's upkeeps.
    let mut verse_takes = 0usize;
    for _ in 0..160 {
        if let Some(d) = s.pending_decision() {
            match d.frame() {
                RuleFrame::OptionalEffect(_) => {
                    verse_takes += 1;
                    s = reply(
                        &s,
                        DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
                    );
                    continue;
                }
                RuleFrame::Combat(CombatDecision::Attackers(_)) => {
                    s = reply(&s, DecisionReply::DeclareAttackers(Vec::new()));
                    continue;
                }
                other => panic!("unexpected decision: {other:?}"),
            }
        }
        let turn = s.turn().expect("turn");
        if verse_takes == 2
            && priority_holder(&s) == ALICE
            && turn.position().step == Step::PrecombatMain
            && s.execution().window().entries().is_empty()
        {
            break;
        }
        s = pass(&s);
    }
    assert_eq!(verse_takes, 2, "must have added 2 verse counters");

    let war_dance_id = obj_id(&s, 1);
    let bear_id = obj_id(&s, 2);

    s = submit(
        &s,
        ALICE,
        GameCommand::ActivateAbility {
            source: war_dance_id,
            ability: sac_ability_id,
            target: TargetRef::Object(bear_id),
            payment: None,
        },
    );
    assert_eq!(
        obj_by_card(&s, 1).zone(),
        ObjectZone::Graveyard(ALICE),
        "War Dance must be sacrificed as a cost before resolution"
    );

    s = drain_stack(s);

    let evaluated = s
        .execution()
        .evaluated_characteristics()
        .expect("evaluated characteristics");
    let bear_pt = evaluated
        .get(bear_id)
        .and_then(|c| c.power_toughness.as_ref())
        .expect("Grizzly Bears P/T");
    assert_eq!(
        (
            bear_pt.derived.power.clone(),
            bear_pt.derived.toughness.clone()
        ),
        (4.into(), 4.into()),
        "CR 608.2h: sacrificing War Dance with 2 verse counters must give Grizzly Bears +2/+2 (4/4) via LKI"
    );
}

#[test]
fn barrins_codex_sacrifice_cost_uses_lki_page_counters() {
    let codex = compile_single(
        "Barrin's Codex",
        Some("{4}"),
        "Artifact",
        "At the beginning of your upkeep, you may put a page counter on this artifact.\n{4}, {T}, Sacrifice this artifact: Draw X cards, where X is the number of page counters on this artifact.",
        None,
    );
    let sac_ability_id = codex.activated[0].id;
    let forest = compile_single("Forest", None, "Basic Land \u{2014} Forest", "", None);

    let mut s = start_game(
        BOB,
        Step::End,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: codex,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: forest.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: forest.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: forest.clone(),
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: forest,
            },
        ],
        &[],
    );

    // Accumulate 2 page counters across two of Alice's upkeeps.
    let mut page_takes = 0usize;
    for _ in 0..160 {
        if let Some(d) = s.pending_decision() {
            if matches!(d.frame(), RuleFrame::OptionalEffect(_)) {
                page_takes += 1;
                s = reply(
                    &s,
                    DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
                );
                continue;
            }
            panic!("unexpected decision: {:?}", d.frame());
        }
        let turn = s.turn().expect("turn");
        if page_takes == 2
            && priority_holder(&s) == ALICE
            && turn.position().step == Step::PrecombatMain
            && s.execution().window().entries().is_empty()
        {
            break;
        }
        s = pass(&s);
    }
    assert_eq!(page_takes, 2, "must have added 2 page counters");

    // Tap 4 Forests for {G}{G}{G}{G}.
    for card in 2..=5 {
        let land_id = obj_id(&s, card);
        s = submit(
            &s,
            ALICE,
            GameCommand::ActivateMana {
                source: land_id,
                ability: ManaAbilityRef::BasicLand(BasicLandType::Forest),
            },
        );
    }

    let hand_before = hand_count(&s, ALICE);
    let codex_id = obj_id(&s, 1);
    s = submit(
        &s,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: codex_id,
            ability: sac_ability_id,
            payment: pay_mana(&[(ManaType::Green, 4)]),
        },
    );
    assert_eq!(
        obj_by_card(&s, 1).zone(),
        ObjectZone::Graveyard(ALICE),
        "Barrin's Codex must be sacrificed as a cost before resolution"
    );

    s = drain_stack(s);

    assert_eq!(
        hand_count(&s, ALICE),
        hand_before + 2,
        "CR 608.2h: sacrificing Barrin's Codex with 2 page counters must draw 2 cards via LKI"
    );
}

// ============================================================================
// 2. spell_cast_filter_ignores_clause_mana_value
// ============================================================================

#[test]
fn angry_rabble_triggers_only_on_mv_4_or_greater() {
    let rabble = compile_single(
        "Angry Rabble",
        Some("{1}{R}"),
        "Creature \u{2014} Human Citizen",
        "Whenever you cast a spell with mana value 4 or greater, this creature deals 1 damage to each opponent.",
        Some(("2", "2")),
    );
    let courser = compile_single(
        "Centaur Courser",
        Some("{2}{G}"),
        "Creature \u{2014} Centaur Warrior",
        "",
        Some(("3", "3")),
    );
    let hill_giant = compile_single(
        "Hill Giant",
        Some("{3}{R}"),
        "Creature \u{2014} Giant",
        "",
        Some(("3", "3")),
    );

    let mut s = start_game(
        ALICE,
        Step::PrecombatMain,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: rabble,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: courser,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: hill_giant,
            },
        ],
        &[(ALICE, ManaType::Green, 3), (ALICE, ManaType::Red, 4)],
    );

    // Cast MV 3 Centaur Courser: Angry Rabble must NOT trigger.
    let courser_id = obj_id(&s, 2);
    s = submit(
        &s,
        ALICE,
        GameCommand::CastUntargeted {
            spell: courser_id,
            payment: pay_mana(&[(ManaType::Green, 3)]),
        },
    );
    assert_eq!(
        s.execution().window().entries().len(),
        1,
        "MV 3 Centaur Courser must not trigger Angry Rabble"
    );
    s = drain_stack(s);
    assert_eq!(
        s.execution().life_total(BOB),
        Some(&20.into()),
        "Bob must take no damage from MV 3 cast"
    );

    // Cast MV 4 Hill Giant: Angry Rabble MUST trigger and deal 1 damage to Bob.
    let giant_id = obj_id(&s, 3);
    s = submit(
        &s,
        ALICE,
        GameCommand::CastUntargeted {
            spell: giant_id,
            payment: pay_mana(&[(ManaType::Red, 4)]),
        },
    );
    assert_eq!(
        s.execution().window().entries().len(),
        2,
        "MV 4 Hill Giant must trigger Angry Rabble"
    );
    s = drain_stack(s);
    assert_eq!(
        s.execution().life_total(BOB),
        Some(&19.into()),
        "Angry Rabble must deal 1 damage to Bob on MV 4 spell cast"
    );
}

#[test]
fn ugins_binding_graveyard_trigger_checks_colorless_and_mv_7_or_greater() {
    let binding = compile_single(
        "Ugin's Binding",
        Some("{2}{U}"),
        "Instant",
        "Devoid (This card has no color.)\nReturn target nonland permanent you don't control to its owner's hand.\nWhenever you cast a colorless spell with mana value 7 or greater, you may exile this card from your graveyard. When you do, return each nonland permanent you don't control to its owner's hand.",
        None,
    );
    let juggernaut = compile_single(
        "Juggernaut",
        Some("{4}"),
        "Artifact Creature \u{2014} Juggernaut",
        "",
        Some(("5", "3")),
    );
    let scaled_wurm = compile_single(
        "Scaled Wurm",
        Some("{7}{G}"),
        "Creature \u{2014} Wurm",
        "",
        Some(("7", "6")),
    );
    let breaker = compile_single(
        "Breaker of Armies",
        Some("{8}"),
        "Creature \u{2014} Eldrazi",
        "",
        Some(("10", "8")),
    );
    let bear = compile_single(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature \u{2014} Bear",
        "",
        Some(("2", "2")),
    );

    let mut s = start_game(
        ALICE,
        Step::PrecombatMain,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: binding,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: juggernaut,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: scaled_wurm,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: breaker,
            },
            SeedCard {
                card: CardId(5),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear,
            },
        ],
        &[(ALICE, ManaType::Green, 20)],
    );

    // 1. Cast colorless MV 4 Juggernaut: Ugin's Binding must NOT trigger.
    let jugg_id = obj_id(&s, 2);
    s = submit(
        &s,
        ALICE,
        GameCommand::CastUntargeted {
            spell: jugg_id,
            payment: pay_mana(&[(ManaType::Green, 4)]),
        },
    );
    assert_eq!(
        s.execution().window().entries().len(),
        1,
        "MV 4 colorless Juggernaut must not trigger Ugin's Binding from graveyard"
    );
    s = drain_stack(s);
    assert_eq!(obj_by_card(&s, 1).zone(), ObjectZone::Graveyard(ALICE));
    assert_eq!(obj_by_card(&s, 5).zone(), ObjectZone::Battlefield);

    // 2. Cast colored MV 8 Scaled Wurm: Ugin's Binding must NOT trigger.
    let wurm_id = obj_id(&s, 3);
    s = submit(
        &s,
        ALICE,
        GameCommand::CastUntargeted {
            spell: wurm_id,
            payment: pay_mana(&[(ManaType::Green, 8)]),
        },
    );
    assert_eq!(
        s.execution().window().entries().len(),
        1,
        "MV 8 green Scaled Wurm must not trigger Ugin's Binding"
    );
    s = drain_stack(s);
    assert_eq!(obj_by_card(&s, 1).zone(), ObjectZone::Graveyard(ALICE));
    assert_eq!(obj_by_card(&s, 5).zone(), ObjectZone::Battlefield);

    // 3. Cast colorless MV 8 Breaker of Armies: Ugin's Binding MUST trigger from graveyard.
    let breaker_id = obj_id(&s, 4);
    s = submit(
        &s,
        ALICE,
        GameCommand::CastUntargeted {
            spell: breaker_id,
            payment: pay_mana(&[(ManaType::Green, 8)]),
        },
    );
    assert_eq!(
        s.execution().window().entries().len(),
        2,
        "MV 8 colorless Breaker of Armies must trigger Ugin's Binding from graveyard"
    );

    // Resolve trigger -> Take optional exile -> reflexive trigger bounces Bob's Bear.
    let mut took_optional = false;
    for _ in 0..80 {
        if s.execution().window().entries().is_empty() && s.pending_decision().is_none() {
            break;
        }
        if let Some(d) = s.pending_decision() {
            match d.frame() {
                RuleFrame::OptionalEffect(_) => {
                    took_optional = true;
                    s = reply(
                        &s,
                        DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
                    );
                    continue;
                }
                RuleFrame::TimestampOrder(order) => {
                    let ids = order.members().iter().map(|m| m.member).collect();
                    s = reply(&s, DecisionReply::TimestampOrder(ids));
                    continue;
                }
                other => panic!("unexpected decision during Ugin's Binding resolution: {other:?}"),
            }
        }
        s = pass(&s);
    }
    assert!(took_optional, "must prompt to exile Ugin's Binding");
    assert_eq!(
        obj_by_card(&s, 1).zone(),
        ObjectZone::Exile,
        "Ugin's Binding must be exiled"
    );
    assert_eq!(
        obj_by_card(&s, 5).zone(),
        ObjectZone::Hand(BOB),
        "reflexive trigger must bounce Bob's Grizzly Bears to Bob's hand"
    );
}

// ============================================================================
// 3. spell_cast_trigger_ignores_clause_mana_value
// ============================================================================

#[test]
fn kozileks_unsealing_triggers_respect_mv_4_5_6_and_7_plus() {
    let unsealing = compile_single(
        "Kozilek's Unsealing",
        Some("{2}{U}"),
        "Enchantment",
        "Devoid (This card has no color.)\nWhenever you cast a creature spell with mana value 4, 5, or 6, create two 0/1 colorless Eldrazi Spawn creature tokens with \"Sacrifice this token: Add {C}.\"\nWhenever you cast a creature spell with mana value 7 or greater, draw three cards.",
        None,
    );
    let courser = compile_single(
        "Centaur Courser",
        Some("{2}{G}"),
        "Creature \u{2014} Centaur Warrior",
        "",
        Some(("3", "3")),
    );
    let hill_giant = compile_single(
        "Hill Giant",
        Some("{3}{R}"),
        "Creature \u{2014} Giant",
        "",
        Some(("3", "3")),
    );
    let vizzerdrix = compile_single(
        "Vizzerdrix",
        Some("{6}{U}"),
        "Creature \u{2014} Rabbit Beast",
        "",
        Some(("6", "6")),
    );

    let mut s = start_game(
        ALICE,
        Step::PrecombatMain,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: unsealing,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: courser,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: hill_giant,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: vizzerdrix,
            },
        ],
        &[
            (ALICE, ManaType::Green, 3),
            (ALICE, ManaType::Red, 4),
            (ALICE, ManaType::Blue, 7),
        ],
    );

    let count_tokens = |st: &GameState| {
        st.execution()
            .window()
            .cards()
            .iter()
            .filter(|o| {
                o.zone() == ObjectZone::Battlefield && o.is_token() && o.controller() == Some(ALICE)
            })
            .count()
    };

    // 1. Cast MV 3 Centaur Courser: neither trigger should fire.
    let hand_before_mv3 = hand_count(&s, ALICE);
    let courser_id = obj_id(&s, 2);
    s = submit(
        &s,
        ALICE,
        GameCommand::CastUntargeted {
            spell: courser_id,
            payment: pay_mana(&[(ManaType::Green, 3)]),
        },
    );
    assert_eq!(
        s.execution().window().entries().len(),
        1,
        "MV 3 creature must not trigger either Kozilek's Unsealing ability"
    );
    s = drain_stack(s);
    assert_eq!(count_tokens(&s), 0, "no Spawn tokens on MV 3 cast");
    assert_eq!(
        hand_count(&s, ALICE),
        hand_before_mv3 - 1,
        "no cards drawn on MV 3 cast"
    );

    // 2. Cast MV 4 Hill Giant: only the 4/5/6 trigger should fire (2 tokens, 0 cards).
    let hand_before_mv4 = hand_count(&s, ALICE);
    let giant_id = obj_id(&s, 3);
    s = submit(
        &s,
        ALICE,
        GameCommand::CastUntargeted {
            spell: giant_id,
            payment: pay_mana(&[(ManaType::Red, 4)]),
        },
    );
    assert_eq!(
        s.execution().window().entries().len(),
        2,
        "MV 4 creature must trigger exactly one Kozilek's Unsealing ability"
    );
    s = drain_stack(s);
    assert_eq!(
        count_tokens(&s),
        2,
        "MV 4 creature must create 2 Eldrazi Spawn tokens"
    );
    assert_eq!(
        hand_count(&s, ALICE),
        hand_before_mv4 - 1,
        "MV 4 creature must not draw cards"
    );

    // 3. Cast MV 7 Vizzerdrix: only the 7+ trigger should fire (draw 3, still 2 tokens).
    let hand_before_mv7 = hand_count(&s, ALICE);
    let vizz_id = obj_id(&s, 4);
    s = submit(
        &s,
        ALICE,
        GameCommand::CastUntargeted {
            spell: vizz_id,
            payment: pay_mana(&[(ManaType::Blue, 7)]),
        },
    );
    assert_eq!(
        s.execution().window().entries().len(),
        2,
        "MV 7 creature must trigger exactly one Kozilek's Unsealing ability"
    );
    s = drain_stack(s);
    assert_eq!(
        count_tokens(&s),
        2,
        "MV 7 creature must not create additional Spawn tokens"
    );
    assert_eq!(
        hand_count(&s, ALICE),
        hand_before_mv7 - 1 + 3,
        "MV 7 creature must draw 3 cards"
    );
}

#[test]
fn kalemne_triggers_only_on_creature_spell_mv_5_or_greater() {
    let kalemne = compile_single(
        "Kalemne, Disciple of Iroas",
        Some("{2}{R}{W}"),
        "Legendary Creature \u{2014} Giant Soldier",
        "Double strike, vigilance\nWhenever you cast a creature spell with mana value 5 or greater, you get an experience counter.\nKalemne gets +1/+1 for each experience counter you have.",
        Some(("3", "3")),
    );
    let hill_giant = compile_single(
        "Hill Giant",
        Some("{3}{R}"),
        "Creature \u{2014} Giant",
        "",
        Some(("3", "3")),
    );
    let lava_axe = compile_single(
        "Lava Axe",
        Some("{4}{R}"),
        "Sorcery",
        "Lava Axe deals 5 damage to target player or planeswalker.",
        None,
    );
    let air_elemental = compile_single(
        "Air Elemental",
        Some("{3}{U}{U}"),
        "Creature \u{2014} Elemental",
        "Flying",
        Some(("4", "4")),
    );

    let mut s = start_game(
        ALICE,
        Step::PrecombatMain,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: kalemne,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: hill_giant,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: lava_axe,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: air_elemental,
            },
        ],
        &[(ALICE, ManaType::Red, 9), (ALICE, ManaType::Blue, 5)],
    );

    let kalemne_id = obj_id(&s, 1);

    // 1. Cast MV 4 creature Hill Giant: Kalemne must NOT trigger.
    let giant_id = obj_id(&s, 2);
    s = submit(
        &s,
        ALICE,
        GameCommand::CastUntargeted {
            spell: giant_id,
            payment: pay_mana(&[(ManaType::Red, 4)]),
        },
    );
    assert_eq!(
        s.execution().window().entries().len(),
        1,
        "MV 4 Hill Giant must not trigger Kalemne"
    );
    s = drain_stack(s);
    assert_eq!(
        s.execution().experience_counters(ALICE),
        0.into(),
        "Alice must have 0 experience counters after MV 4 creature"
    );

    // 2. Cast MV 5 noncreature Lava Axe: Kalemne must NOT trigger.
    let axe_id = obj_id(&s, 3);
    s = submit(
        &s,
        ALICE,
        GameCommand::CastPaid {
            spell: axe_id,
            target: TargetRef::Player(BOB),
            payment: pay_mana(&[(ManaType::Red, 5)]).expect("payment"),
        },
    );
    assert_eq!(
        s.execution().window().entries().len(),
        1,
        "MV 5 noncreature Lava Axe must not trigger Kalemne"
    );
    s = drain_stack(s);
    assert_eq!(
        s.execution().experience_counters(ALICE),
        0.into(),
        "Alice must still have 0 experience counters after MV 5 sorcery"
    );

    // 3. Cast MV 5 creature Air Elemental: Kalemne MUST trigger and become 4/4.
    let elem_id = obj_id(&s, 4);
    s = submit(
        &s,
        ALICE,
        GameCommand::CastUntargeted {
            spell: elem_id,
            payment: pay_mana(&[(ManaType::Blue, 5)]),
        },
    );
    assert_eq!(
        s.execution().window().entries().len(),
        2,
        "MV 5 creature Air Elemental must trigger Kalemne"
    );
    s = drain_stack(s);
    assert_eq!(
        s.execution().experience_counters(ALICE),
        1.into(),
        "Alice must gain 1 experience counter from MV 5 creature"
    );
    let evaluated = s
        .execution()
        .evaluated_characteristics()
        .expect("evaluated characteristics");
    let kalemne_pt = evaluated
        .get(kalemne_id)
        .and_then(|c| c.power_toughness.as_ref())
        .expect("Kalemne P/T");
    assert_eq!(
        (
            kalemne_pt.derived.power.clone(),
            kalemne_pt.derived.toughness.clone()
        ),
        (4.into(), 4.into()),
        "Kalemne must be 4/4 with 1 experience counter"
    );
}
