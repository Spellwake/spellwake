//! End-to-end regression tests for Wave 4 batch `47_wave4_batch_13`:
//! 1. `sticker_sheet_no_row_choice_or_used_tracking`
//!    - Geek Lotus Warrior (both P/T rows 4/1 & 3/6 and both ability rows 2-TK activated & 4-TK ETB trigger: prompt for row choice, track used rows, reject third placement)
//!    - Phyrexian Midway Bamboozle (both ability rows 2-TK attack trigger & 3-TK Undying and both P/T rows 4/2 & 6/9: prompt for row choice, grant Undying and 6/9, track used rows)
//! 2. `zone_op_destroy_ignores_allow_regenerate_false`
//!    - Tsabo's Decree (destroys chosen creature type despite active regeneration shield)
//!    - Catastrophe (choosing all creatures destroys creatures despite active regeneration shield; control test verifies normal `Destroy target creature.` still allows regeneration)

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::{
    custom_card::{CustomCardCompileInput, CustomCardFaceRules, compile_custom_card},
    v2_lowering::compile_v2_with_reason,
};
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    combat::CombatRules,
    effects::{CounterKind, DecisionReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    mana::{CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, GameObject, ObjectDestination, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::Program,
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    toolbox::{PromptChoiceReply, SideDeckKind},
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

fn compile_sticker_sheet(name: &str, oracle_text: &str) -> Program {
    let card = InventoryCard {
        scryfall_id: format!("test-{name}"),
        oracle_id: Some(format!("oracle-{name}")),
        name: name.to_owned(),
        layout: "normal".to_owned(),
        faces: vec![CatalogFace {
            name: name.to_owned(),
            type_line: Some("Stickers".to_owned()),
            oracle_text: Some(oracle_text.to_owned()),
            mana_cost: None,
            power: None,
            toughness: None,
            color_indicator: None,
        }],
        legalities: Default::default(),
        eligible_formats: Vec::new(),
        required_by_base_formats: false,
        program_evidence: "test",
    };
    let vocab = load_vocab();
    std::thread::Builder::new()
        .stack_size(32 * 1024 * 1024)
        .spawn(move || compile_v2_with_reason(&card, &vocab))
        .expect("spawn compile thread")
        .join()
        .expect("join compile thread")
        .unwrap_or_else(|e| panic!("sticker sheet {name} must compile: {e:?}"))
}

fn forest_program() -> Program {
    compile_single("Forest", None, "Basic Land — Forest", "{T}: Add {G}.", None)
}

fn start_game(mut cards: Vec<SeedCard>, mana: &[(SeatId, ManaType, i64)]) -> GameState {
    let filler = forest_program();
    let mut next_id = 1000u64;
    for owner in [ALICE, BOB] {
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
        "wave4-batch-13-e2e".into(),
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
        GameId(4713),
        context,
        seed,
        TurnStart {
            number: 1,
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

fn object_of_card(state: &GameState, card: u64) -> GameObject {
    state
        .execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.card_id() == Some(CardId(card)))
        .unwrap_or_else(|| panic!("missing CardId({card})"))
        .clone()
}

fn resolve_stack(mut state: GameState) -> GameState {
    for _ in 0..80 {
        if let Some(decision) = state.pending_decision() {
            let choice = match decision.frame() {
                RuleFrame::TimestampOrder(order) => DecisionReply::TimestampOrder(
                    order.members().iter().map(|m| m.member).collect(),
                ),
                other => panic!("unexpected pending decision while resolving stack: {other:?}"),
            };
            state = reply(&state, choice);
            continue;
        }
        if state.execution().window().entries().is_empty() {
            break;
        }
        state = pass(&state);
    }
    assert!(
        state.execution().window().entries().is_empty(),
        "stack did not empty during resolve_stack"
    );
    state
}

// =========================================================================
// 1. sticker_sheet_no_row_choice_or_used_tracking
// =========================================================================

#[test]
fn geek_lotus_warrior_prompts_row_choice_and_marks_ability_and_pt_stickers_used() {
    let sheet = compile_sticker_sheet(
        "Geek Lotus Warrior",
        "{TK}{TK} — {2}: This creature gets +2/+0 until end of turn.\n{TK}{TK}{TK}{TK} — Whenever a creature enters under your control, this permanent deals 2 damage to target player.\n{TK}{TK} — 4/1\n{TK}{TK}{TK} — 3/6",
    );
    let sheet_def = sheet
        .sticker_sheet
        .as_deref()
        .expect("Geek Lotus Warrior must compile sticker_sheet");
    assert_eq!(sheet_def.ability_rows.len(), 2);
    assert_eq!(sheet_def.pt_rows.len(), 2);

    let bears = compile_single(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );
    let pt_spell = compile_single(
        "Put PT Sticker",
        Some("{W}"),
        "Sorcery",
        "You get {TK}{TK}{TK}{TK}{TK}, then put a power and toughness sticker on target creature you control.",
        None,
    );
    let ability_spell = compile_single(
        "Put Ability Sticker",
        Some("{W}"),
        "Sorcery",
        "You get {TK}{TK}{TK}{TK}, then put an ability sticker on target creature you control.",
        None,
    );

    let mut state = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bears,
            },
            SeedCard {
                card: CardId(10),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: pt_spell.clone(),
            },
            SeedCard {
                card: CardId(11),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: pt_spell.clone(),
            },
            SeedCard {
                card: CardId(12),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: pt_spell,
            },
            SeedCard {
                card: CardId(20),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: ability_spell.clone(),
            },
            SeedCard {
                card: CardId(21),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: ability_spell,
            },
            SeedCard {
                card: CardId(99),
                owner: ALICE,
                destination: ObjectDestination::OutsideTheGame,
                program: sheet,
            },
        ],
        &[(ALICE, ManaType::White, 5)],
    )
    .with_side_deck(Some(ALICE), SideDeckKind::Sticker, vec![CardId(99)]);

    let bears_id = object_of_card(&state, 1).id();
    let ticket_kind = CounterKind::from_oracle_label("ticket").expect("ticket counter");

    // 1. Place first P/T sticker with 5 TK: MUST prompt for both 4/1 (2 TK) and 3/6 (3 TK).
    // Choose option 1 (3/6 for 3 TK) — previously unreachable.
    let spell10 = object_of_card(&state, 10).id();
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell10,
            target: Some(TargetRef::Object(bears_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..CastingPayment::default()
            },
        },
    );
    let mut pt_prompt_labels = Vec::new();
    for _ in 0..16 {
        if let Some(decision) = state.pending_decision() {
            match decision.frame() {
                RuleFrame::OptionIndex(frame) => {
                    pt_prompt_labels = frame.labels().to_vec();
                    state = reply(&state, DecisionReply::OptionIndex(1));
                }
                other => panic!("unexpected decision: {other:?}"),
            }
        } else if !state.execution().window().entries().is_empty() {
            state = pass(&state);
        } else {
            break;
        }
    }
    assert_eq!(
        pt_prompt_labels.len(),
        2,
        "must prompt between both P/T rows (4/1 and 3/6); got {pt_prompt_labels:?}"
    );
    let eval1 = state.execution().evaluated_characteristics().expect("eval");
    let pt1 = eval1
        .get(bears_id)
        .expect("bears")
        .power_toughness
        .as_ref()
        .expect("pt");
    assert_eq!(
        (pt1.derived.power.clone(), pt1.derived.toughness.clone()),
        (3.into(), 6.into()),
        "choosing row 1 must apply 3/6 P/T sticker"
    );
    assert_eq!(
        state
            .execution()
            .player_counters_of_kind(ALICE, ticket_kind),
        2.into(),
        "5 TK gained minus 3 TK paid = 2 TK remaining"
    );

    // 2. Place second P/T sticker: 3/6 is already used, so only 4/1 (2 TK) remains (no prompt).
    let spell11 = object_of_card(&state, 11).id();
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell11,
            target: Some(TargetRef::Object(bears_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..CastingPayment::default()
            },
        },
    );
    state = resolve_stack(state);
    let eval2 = state.execution().evaluated_characteristics().expect("eval");
    let pt2 = eval2
        .get(bears_id)
        .expect("bears")
        .power_toughness
        .as_ref()
        .expect("pt");
    assert_eq!(
        (pt2.derived.power.clone(), pt2.derived.toughness.clone()),
        (4.into(), 1.into()),
        "second P/T sticker must apply remaining unused 4/1 row"
    );
    // 2 + 5 - 2 = 5 TK remaining.
    assert_eq!(
        state
            .execution()
            .player_counters_of_kind(ALICE, ticket_kind),
        5.into()
    );

    // 3. Place third P/T sticker: no unused P/T stickers left on sheet -> no tickets spent.
    let spell12 = object_of_card(&state, 12).id();
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell12,
            target: Some(TargetRef::Object(bears_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..CastingPayment::default()
            },
        },
    );
    state = resolve_stack(state);
    assert_eq!(
        state
            .execution()
            .player_counters_of_kind(ALICE, ticket_kind),
        10.into(),
        "third P/T sticker must not spend tickets when all P/T rows are used"
    );

    // 4. Place first ability sticker: MUST prompt between 2-TK activated and 4-TK ETB trigger.
    // Choose option 1 (4-TK ETB damage trigger) — previously unreachable.
    let spell20 = object_of_card(&state, 20).id();
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell20,
            target: Some(TargetRef::Object(bears_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..CastingPayment::default()
            },
        },
    );
    let mut ability_prompt_labels = Vec::new();
    for _ in 0..16 {
        if let Some(decision) = state.pending_decision() {
            match decision.frame() {
                RuleFrame::OptionIndex(frame) => {
                    ability_prompt_labels = frame.labels().to_vec();
                    state = reply(&state, DecisionReply::OptionIndex(1));
                }
                other => panic!("unexpected decision: {other:?}"),
            }
        } else if !state.execution().window().entries().is_empty() {
            state = pass(&state);
        } else {
            break;
        }
    }
    assert_eq!(
        ability_prompt_labels.len(),
        2,
        "must prompt between both ability rows; got {ability_prompt_labels:?}"
    );
    let eval3 = state.execution().evaluated_characteristics().expect("eval");
    let bears_c3 = eval3.get(bears_id).expect("bears");
    assert_eq!(
        bears_c3.granted_triggers.len(),
        1,
        "choosing row 1 must grant the 4-TK ETB damage triggered ability"
    );
    assert_eq!(
        bears_c3.granted_activated.len(),
        0,
        "row 0 activated ability must not have been granted yet"
    );

    // 5. Place second ability sticker: row 1 is used, so row 0 ({2}: +2/+0) is auto-selected.
    let spell21 = object_of_card(&state, 21).id();
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell21,
            target: Some(TargetRef::Object(bears_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..CastingPayment::default()
            },
        },
    );
    state = resolve_stack(state);
    let eval4 = state.execution().evaluated_characteristics().expect("eval");
    let bears_c4 = eval4.get(bears_id).expect("bears");
    assert_eq!(
        bears_c4.granted_triggers.len(),
        1,
        "ETB damage trigger must remain granted"
    );
    assert_eq!(
        bears_c4.granted_activated.len(),
        1,
        "second ability sticker must grant the remaining 2-TK activated ability"
    );
}

#[test]
fn phyrexian_midway_bamboozle_prompts_row_choice_and_grants_undying_and_6_9() {
    let sheet = compile_sticker_sheet(
        "Phyrexian Midway Bamboozle",
        "{TK}{TK} — Whenever this creature attacks, you get {TK}.\n{TK}{TK}{TK} — Undying\n{TK}{TK} — 4/2\n{TK}{TK}{TK}{TK}{TK} — 6/9",
    );
    let sheet_def = sheet
        .sticker_sheet
        .as_deref()
        .expect("Phyrexian Midway Bamboozle must compile sticker_sheet");
    assert_eq!(sheet_def.ability_rows.len(), 2);
    assert_eq!(sheet_def.pt_rows.len(), 2);

    let bears = compile_single(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );
    let ability_spell = compile_single(
        "Put Ability Sticker",
        Some("{W}"),
        "Sorcery",
        "You get {TK}{TK}{TK}{TK}{TK}, then put an ability sticker on target creature you control.",
        None,
    );
    let pt_spell = compile_single(
        "Put PT Sticker",
        Some("{W}"),
        "Sorcery",
        "You get {TK}{TK}{TK}, then put a power and toughness sticker on target creature you control.",
        None,
    );

    let mut state = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bears,
            },
            SeedCard {
                card: CardId(10),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: ability_spell,
            },
            SeedCard {
                card: CardId(11),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: pt_spell,
            },
            SeedCard {
                card: CardId(99),
                owner: ALICE,
                destination: ObjectDestination::OutsideTheGame,
                program: sheet,
            },
        ],
        &[(ALICE, ManaType::White, 2)],
    )
    .with_side_deck(Some(ALICE), SideDeckKind::Sticker, vec![CardId(99)]);

    let bears_id = object_of_card(&state, 1).id();
    let ticket_kind = CounterKind::from_oracle_label("ticket").expect("ticket counter");

    // 1. Place Ability sticker with 5 TK -> MUST prompt for row choice; pick option 1 (3 TK Undying).
    let spell10 = object_of_card(&state, 10).id();
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell10,
            target: Some(TargetRef::Object(bears_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..CastingPayment::default()
            },
        },
    );
    let mut ability_labels = Vec::new();
    for _ in 0..16 {
        if let Some(decision) = state.pending_decision() {
            match decision.frame() {
                RuleFrame::OptionIndex(frame) => {
                    ability_labels = frame.labels().to_vec();
                    state = reply(&state, DecisionReply::OptionIndex(1));
                }
                other => panic!("unexpected decision: {other:?}"),
            }
        } else if !state.execution().window().entries().is_empty() {
            state = pass(&state);
        } else {
            break;
        }
    }
    assert_eq!(
        ability_labels.len(),
        2,
        "must prompt between both ability rows"
    );
    let eval1 = state.execution().evaluated_characteristics().expect("eval");
    assert_eq!(
        eval1.get(bears_id).expect("bears").granted_triggers.len(),
        1,
        "choosing row 1 must grant Undying trigger"
    );
    assert_eq!(
        state
            .execution()
            .player_counters_of_kind(ALICE, ticket_kind),
        2.into(),
        "5 TK gained minus 3 TK paid = 2 TK remaining"
    );

    // 2. Place P/T sticker (gains 3 TK -> 5 TK total) -> MUST prompt between 4/2 (2 TK) and 6/9 (5 TK).
    // Pick option 1 (6/9 for 5 TK).
    let spell11 = object_of_card(&state, 11).id();
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell11,
            target: Some(TargetRef::Object(bears_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..CastingPayment::default()
            },
        },
    );
    let mut pt_labels = Vec::new();
    for _ in 0..16 {
        if let Some(decision) = state.pending_decision() {
            match decision.frame() {
                RuleFrame::OptionIndex(frame) => {
                    pt_labels = frame.labels().to_vec();
                    state = reply(&state, DecisionReply::OptionIndex(1));
                }
                other => panic!("unexpected decision: {other:?}"),
            }
        } else if !state.execution().window().entries().is_empty() {
            state = pass(&state);
        } else {
            break;
        }
    }
    assert_eq!(pt_labels.len(), 2, "must prompt between 4/2 and 6/9");
    let eval2 = state.execution().evaluated_characteristics().expect("eval");
    let pt2 = eval2
        .get(bears_id)
        .expect("bears")
        .power_toughness
        .as_ref()
        .expect("pt");
    assert_eq!(
        (pt2.derived.power.clone(), pt2.derived.toughness.clone()),
        (6.into(), 9.into()),
        "choosing row 1 must set P/T to 6/9"
    );
    assert_eq!(
        state
            .execution()
            .player_counters_of_kind(ALICE, ticket_kind),
        0.into(),
        "5 TK minus 5 TK paid = 0 TK remaining"
    );
}

// =========================================================================
// 2. zone_op_destroy_ignores_allow_regenerate_false
// =========================================================================

#[test]
fn tsabos_decree_destroys_creatures_despite_regeneration_shield() {
    let vocab = load_vocab();
    let troll_type = vocab
        .resolve_label("Troll")
        .expect("Troll in creature vocabulary");
    let tsabos_decree = compile_single(
        "Tsabo's Decree",
        Some("{5}{B}"),
        "Instant",
        "Choose a creature type. Target player reveals their hand and discards all creature cards of that type. Then destroy all creatures of that type that player controls. They can't be regenerated.",
        None,
    );
    let cudgel_troll = compile_single(
        "Cudgel Troll",
        Some("{2}{G}{G}"),
        "Creature — Troll",
        "{G}: Regenerate Cudgel Troll.",
        Some(("4", "3")),
    );
    let hand_troll = compile_single(
        "Hill Troll",
        Some("{2}{G}"),
        "Creature — Troll",
        "",
        Some(("3", "3")),
    );
    let bears = compile_single(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );
    let regen_ability = cudgel_troll
        .activated
        .first()
        .expect("Cudgel Troll must compile regenerate activated ability")
        .id;

    let mut state = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: tsabos_decree,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: cudgel_troll,
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: hand_troll,
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bears,
            },
        ],
        &[(ALICE, ManaType::Black, 6), (BOB, ManaType::Green, 1)],
    );

    let decree_id = object_of_card(&state, 1).id();
    let troll_id = object_of_card(&state, 2).id();

    // Pass priority to Bob so Bob can activate Cudgel Troll's regeneration shield first.
    state = pass(&state);
    assert_eq!(priority_holder(&state), BOB);
    state = submit(
        &state,
        BOB,
        GameCommand::ActivateUntargetedAbility {
            source: troll_id,
            ability: regen_ability,
            payment: pay_mana(&[(ManaType::Green, 1)]),
        },
    );
    state = resolve_stack(state);
    assert!(
        state
            .execution()
            .regeneration_shields()
            .get(&troll_id)
            .is_some_and(|s| !s.is_empty()),
        "Cudgel Troll must have an active regeneration shield"
    );

    // Alice casts Tsabo's Decree targeting Bob.
    assert_eq!(priority_holder(&state), ALICE);
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: decree_id,
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 6)]),
                ..CastingPayment::default()
            },
        },
    );
    for _ in 0..24 {
        if let Some(decision) = state.pending_decision() {
            match decision.frame() {
                RuleFrame::CreatureType(_) => {
                    state = reply(&state, DecisionReply::CreatureType(troll_type));
                }
                RuleFrame::PromptChoice(_) => {
                    state = reply(
                        &state,
                        DecisionReply::PromptChoice(PromptChoiceReply::CreatureType(troll_type)),
                    );
                }
                other => panic!("unexpected decision: {other:?}"),
            }
        } else if !state.execution().window().entries().is_empty() {
            state = pass(&state);
        } else {
            break;
        }
    }

    assert_eq!(
        object_of_card(&state, 2).zone(),
        ObjectZone::Graveyard(BOB),
        "Cudgel Troll must be destroyed (in Bob's graveyard) despite its regeneration shield"
    );
    assert_eq!(
        object_of_card(&state, 3).zone(),
        ObjectZone::Graveyard(BOB),
        "Hill Troll in Bob's hand must be discarded"
    );
    assert_eq!(
        object_of_card(&state, 4).zone(),
        ObjectZone::Battlefield,
        "Grizzly Bears (not a Troll) must remain on the battlefield"
    );
}

#[test]
fn catastrophe_all_creatures_destroys_despite_regeneration_shield_while_normal_destroy_regenerates()
{
    let catastrophe = compile_single(
        "Catastrophe",
        Some("{4}{W}{W}"),
        "Sorcery",
        "Destroy all lands or all creatures. Creatures destroyed this way can't be regenerated.",
        None,
    );
    let murder = compile_single(
        "Murder",
        Some("{1}{B}{B}"),
        "Instant",
        "Destroy target creature.",
        None,
    );
    let cudgel_troll = compile_single(
        "Cudgel Troll",
        Some("{2}{G}{G}"),
        "Creature — Troll",
        "{G}: Regenerate Cudgel Troll.",
        Some(("4", "3")),
    );
    let regen_ability = cudgel_troll
        .activated
        .first()
        .expect("Cudgel Troll must compile regenerate activated ability")
        .id;

    // Part A: Catastrophe choosing "all creatures" destroys Cudgel Troll despite regeneration shield.
    let mut state = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: catastrophe,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: cudgel_troll.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: forest_program(),
            },
        ],
        &[(ALICE, ManaType::White, 6), (BOB, ManaType::Green, 1)],
    );

    let catastrophe_id = object_of_card(&state, 1).id();
    let troll_id = object_of_card(&state, 2).id();

    // Activate Cudgel Troll's regeneration shield.
    state = pass(&state);
    state = submit(
        &state,
        BOB,
        GameCommand::ActivateUntargetedAbility {
            source: troll_id,
            ability: regen_ability,
            payment: pay_mana(&[(ManaType::Green, 1)]),
        },
    );
    state = resolve_stack(state);
    assert!(
        state
            .execution()
            .regeneration_shields()
            .get(&troll_id)
            .is_some_and(|s| !s.is_empty()),
        "Cudgel Troll must have an active regeneration shield"
    );

    // Alice casts Catastrophe and chooses option 1 (all creatures).
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: catastrophe_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 6)]),
                ..CastingPayment::default()
            },
        },
    );
    let mut saw_option_prompt = false;
    for _ in 0..24 {
        if let Some(decision) = state.pending_decision() {
            match decision.frame() {
                RuleFrame::OptionIndex(_) => {
                    saw_option_prompt = true;
                    state = reply(&state, DecisionReply::OptionIndex(1));
                }
                RuleFrame::PromptChoice(_) => {
                    saw_option_prompt = true;
                    state = reply(
                        &state,
                        DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![1])),
                    );
                }
                other => panic!("unexpected decision: {other:?}"),
            }
        } else if !state.execution().window().entries().is_empty() {
            state = pass(&state);
        } else {
            break;
        }
    }
    assert!(
        saw_option_prompt,
        "Catastrophe must prompt between all lands and all creatures"
    );
    assert_eq!(
        object_of_card(&state, 2).zone(),
        ObjectZone::Graveyard(BOB),
        "Cudgel Troll must be destroyed by Catastrophe despite its regeneration shield"
    );
    assert_eq!(
        object_of_card(&state, 3).zone(),
        ObjectZone::Battlefield,
        "Forest must survive when 'all creatures' is chosen"
    );

    // Part B (control): Murder (allow_regenerate: true) DOES allow Cudgel Troll to regenerate.
    let mut ctrl = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: murder,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: cudgel_troll,
            },
        ],
        &[(ALICE, ManaType::Black, 3), (BOB, ManaType::Green, 1)],
    );
    let murder_id = object_of_card(&ctrl, 1).id();
    let ctrl_troll_id = object_of_card(&ctrl, 2).id();
    ctrl = pass(&ctrl);
    ctrl = submit(
        &ctrl,
        BOB,
        GameCommand::ActivateUntargetedAbility {
            source: ctrl_troll_id,
            ability: regen_ability,
            payment: pay_mana(&[(ManaType::Green, 1)]),
        },
    );
    ctrl = resolve_stack(ctrl);
    ctrl = submit(
        &ctrl,
        ALICE,
        GameCommand::CastWithResources {
            spell: murder_id,
            target: Some(TargetRef::Object(ctrl_troll_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 3)]),
                ..CastingPayment::default()
            },
        },
    );
    ctrl = resolve_stack(ctrl);
    let surviving_troll = object_of_card(&ctrl, 2);
    assert_eq!(
        surviving_troll.zone(),
        ObjectZone::Battlefield,
        "Cudgel Troll must regenerate and stay on battlefield against Murder"
    );
    assert_eq!(
        surviving_troll.tapped(),
        Some(true),
        "Regenerated Cudgel Troll must be tapped"
    );
}
