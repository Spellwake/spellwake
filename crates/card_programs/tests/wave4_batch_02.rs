//! End-to-end regression tests for Wave 4 batch `36_wave4_batch_02`:
//! 1. `silent_drop_graveyard_self_cast`
//!    - Their Number Is Legion (sorcery with trailing "You may cast this card from your graveyard.")
//!    - Syrix, Carrier of the Flame (graveyard trigger "Whenever another Phoenix you control dies, you may cast Syrix, Carrier of the Flame from your graveyard.")
//!    - Eldrazi Guacamole Tightrope (ability sticker granting "You may cast this card from your graveyard by paying 2 life in addition to paying its other costs." + CR 123.3d persistence across public zones)
//! 2. `spell_cast_filter_ignores_mana_value`
//!    - Stormkeld Prowler (SpellCast trigger with MV >= 5)
//!    - Imoti, Celebrant of Bounty (GrantSpellCascade with MV >= 6)
//!    - Path of Annihilation (SpellCast creature trigger with MV >= 7)
//! 3. `sticker_sheet_no_row_choice_or_removal`
//!    - Unhinged Beast Hunt (ability row choice & P/T row choice + removal from sheet)
//!    - Trendy Circus Pirate (generic StickerKind::Any -> kind choice -> row choice + removal from sheet)

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::{
    custom_card::{CustomCardCompileInput, CustomCardFaceRules, compile_custom_card},
    v2_lowering::compile_v2_with_reason,
};
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    characteristics::KeywordAbility,
    combat::CombatRules,
    effects::{CounterKind, DecisionReply, OptionalEffectChoice, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    mana::{CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, GameObject, ObjectDestination, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{GraveyardSelfCast, Program, TriggerZone},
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
        "wave4-batch-02-e2e".into(),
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
        GameId(4002),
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
    state
}

// ============================================================================
// Tag 1: silent_drop_graveyard_self_cast
// ============================================================================

#[test]
fn their_number_is_legion_casts_from_graveyard_and_exiles() {
    let legion = compile_single(
        "Their Number Is Legion",
        Some("{X}{B}{B}{B}{B}"),
        "Sorcery",
        "Create X tapped 2/2 black Necron Warrior artifact creature tokens, then you gain life equal to the number of artifacts you control. Exile Their Number Is Legion. You may cast this card from your graveyard.",
        None,
    );
    assert_eq!(
        legion.graveyard_self_cast,
        Some(GraveyardSelfCast::Unconditional),
        "Their Number Is Legion must hoist trailing 'You may cast this card from your graveyard.' into graveyard_self_cast"
    );

    let mut state = start_game(
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Graveyard,
            program: legion,
        }],
        &[(ALICE, ManaType::Black, 6)],
    );
    let legion_id = object_of_card(&state, 1).id();
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: legion_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 6)]),
                chosen_x: Some(2.into()),
                ..CastingPayment::default()
            },
        },
    );
    state = resolve_stack(state);

    let eval = state.execution().evaluated_characteristics().expect("eval");
    let necron_tokens: Vec<_> = eval
        .objects
        .values()
        .filter(|o| {
            o.zone == ObjectZone::Battlefield
                && o.controller == Some(ALICE)
                && state
                    .execution()
                    .window()
                    .cards()
                    .get(o.object)
                    .is_some_and(|c| c.is_token())
        })
        .collect();
    assert_eq!(
        necron_tokens.len(),
        2,
        "Casting Their Number Is Legion from graveyard with X=2 must create 2 Necron Warrior tokens"
    );
    assert_eq!(
        state.execution().life_total(ALICE).cloned(),
        Some(22.into()),
        "Alice must gain 2 life for the 2 artifact tokens created"
    );
    assert_eq!(
        object_of_card(&state, 1).zone(),
        ObjectZone::Exile,
        "Their Number Is Legion must exile itself on resolution"
    );
}

#[test]
fn syrix_carrier_of_the_flame_triggers_from_graveyard_and_casts_self() {
    let syrix = compile_single(
        "Syrix, Carrier of the Flame",
        Some("{2}{B}{R}"),
        "Legendary Creature — Phoenix",
        "Flying, haste\nAt the beginning of each end step, if a creature card left your graveyard this turn, target Phoenix you control deals damage equal to its power to any target.\nWhenever another Phoenix you control dies, you may cast Syrix, Carrier of the Flame from your graveyard.",
        Some(("3", "3")),
    );
    assert!(
        syrix
            .triggered
            .iter()
            .any(|t| t.condition.zone == TriggerZone::Graveyard),
        "Syrix's third ability must have TriggerZone::Graveyard; triggers={:#?}",
        syrix.triggered
    );

    let other_phoenix = compile_single(
        "Firewing Phoenix",
        Some("{3}{R}"),
        "Creature — Phoenix",
        "Flying",
        Some(("4", "2")),
    );
    let murder = compile_single(
        "Murder",
        Some("{1}{B}{B}"),
        "Instant",
        "Destroy target creature.",
        None,
    );

    let mut state = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: syrix,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: other_phoenix,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: murder,
            },
        ],
        &[(ALICE, ManaType::Black, 4), (ALICE, ManaType::Red, 3)],
    );
    let phoenix_id = object_of_card(&state, 2).id();
    let murder_id = object_of_card(&state, 3).id();

    // Cast Murder targeting our other Phoenix so it dies and triggers Syrix in our graveyard.
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: murder_id,
            target: Some(TargetRef::Object(phoenix_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 3)]),
                ..CastingPayment::default()
            },
        },
    );

    let mut saw_cast_prompt = false;
    let syrix_gy_id = object_of_card(&state, 1).id();
    for _ in 0..40 {
        if let Some(decision) = state.pending_decision() {
            match decision.frame() {
                RuleFrame::OptionalEffect(_) => {
                    saw_cast_prompt = true;
                    state = reply(
                        &state,
                        DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
                    );
                }
                RuleFrame::PromptChoice(_) => {
                    saw_cast_prompt = true;
                    state = reply(
                        &state,
                        DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![syrix_gy_id])),
                    );
                }
                RuleFrame::TimestampOrder(order) => {
                    state = reply(
                        &state,
                        DecisionReply::TimestampOrder(
                            order.members().iter().map(|m| m.member).collect(),
                        ),
                    );
                }
                other => panic!("unexpected decision during Syrix graveyard cast: {other:?}"),
            }
            continue;
        }
        if state.execution().window().entries().is_empty() {
            break;
        }
        state = pass(&state);
    }

    assert!(
        saw_cast_prompt,
        "Syrix in graveyard must trigger when another Phoenix dies and offer to cast itself"
    );
    assert_eq!(
        object_of_card(&state, 1).zone(),
        ObjectZone::Battlefield,
        "Syrix must be cast from graveyard and resolve onto the battlefield"
    );
}

#[test]
fn eldrazi_guacamole_tightrope_sticker_grants_graveyard_self_cast_across_death() {
    let sheet = compile_sticker_sheet(
        "Eldrazi Guacamole Tightrope",
        "{TK}{TK} — Haste\n{TK}{TK}{TK}{TK}{TK} — You may cast this card from your graveyard by paying 2 life in addition to paying its other costs.\n{TK}{TK} — 1/4\n{TK}{TK}{TK} — 5/3",
    );
    let sheet_def = sheet
        .sticker_sheet
        .as_deref()
        .expect("Eldrazi Guacamole Tightrope must compile a StickerSheetDef");
    assert_eq!(sheet_def.ability_rows.len(), 2);
    assert!(
        sheet_def.ability_rows[1].graveyard_self_cast.is_some(),
        "Second ability row (5 TK) must carry graveyard_self_cast"
    );

    let bears = compile_single(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );
    let sticker_spell = compile_single(
        "Ability Sticker Test",
        Some("{W}"),
        "Sorcery",
        "You get {TK}{TK}{TK}{TK}{TK}, then put an ability sticker on target creature you control.",
        None,
    );
    let murder = compile_single(
        "Murder",
        Some("{1}{B}{B}"),
        "Instant",
        "Destroy target creature.",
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
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: sticker_spell,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: murder,
            },
            SeedCard {
                card: CardId(99),
                owner: ALICE,
                destination: ObjectDestination::OutsideTheGame,
                program: sheet,
            },
        ],
        &[
            (ALICE, ManaType::White, 1),
            (ALICE, ManaType::Black, 3),
            (ALICE, ManaType::Green, 2),
        ],
    )
    .with_side_deck(Some(ALICE), SideDeckKind::Sticker, vec![CardId(99)]);

    let bears_id = object_of_card(&state, 1).id();
    let sticker_spell_id = object_of_card(&state, 2).id();
    let murder_id = object_of_card(&state, 3).id();

    // 1. Cast sticker_spell targeting Grizzly Bears and choose row #2 (5 TK graveyard-self-cast).
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: sticker_spell_id,
            target: Some(TargetRef::Object(bears_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..CastingPayment::default()
            },
        },
    );
    let mut saw_row_prompt = false;
    for _ in 0..24 {
        if let Some(decision) = state.pending_decision() {
            match decision.frame() {
                RuleFrame::OptionIndex(frame) => {
                    assert_eq!(
                        frame.labels().len(),
                        2,
                        "With 5 TK, both ability sticker rows (2 TK and 5 TK) must be offered"
                    );
                    saw_row_prompt = true;
                    // Option 1 = second row (5 TK graveyard self-cast)
                    state = reply(&state, DecisionReply::OptionIndex(1));
                }
                other => panic!("unexpected decision: {other:?}"),
            }
            continue;
        }
        if state.execution().window().entries().is_empty() {
            break;
        }
        state = pass(&state);
    }
    assert!(
        saw_row_prompt,
        "PutSticker must prompt to choose between affordable ability rows"
    );

    // 2. Destroy Grizzly Bears; CR 123.3d keeps stickers on objects moving battlefield -> graveyard.
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: murder_id,
            target: Some(TargetRef::Object(bears_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 3)]),
                ..CastingPayment::default()
            },
        },
    );
    state = resolve_stack(state);
    let bears_gy = object_of_card(&state, 1);
    assert_eq!(bears_gy.zone(), ObjectZone::Graveyard(ALICE));

    // 3. Cast Grizzly Bears FROM Alice's graveyard by paying {1}{G} + 2 life!
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: bears_gy.id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 2)]),
                ..CastingPayment::default()
            },
        },
    );
    state = resolve_stack(state);

    assert_eq!(
        object_of_card(&state, 1).zone(),
        ObjectZone::Battlefield,
        "Stickered Grizzly Bears must be castable from graveyard via Eldrazi Guacamole Tightrope's 5-TK sticker"
    );
    assert_eq!(
        state.execution().life_total(ALICE).cloned(),
        Some(18.into()),
        "Casting with the 5-TK sticker must pay 2 life in addition to mana cost (20 -> 18)"
    );
}

// ============================================================================
// Tag 2: spell_cast_filter_ignores_mana_value
// ============================================================================

#[test]
fn stormkeld_prowler_only_triggers_on_mana_value_5_or_greater() {
    let prowler = compile_single(
        "Stormkeld Prowler",
        Some("{2}{U}"),
        "Creature — Human Rogue",
        "Whenever you cast a spell with mana value 5 or greater, put two +1/+1 counters on Stormkeld Prowler.",
        Some(("2", "1")),
    );
    let mv4_creature = compile_single(
        "Hill Giant",
        Some("{3}{G}"),
        "Creature — Giant",
        "",
        Some(("3", "3")),
    );
    let mv5_creature = compile_single(
        "Craw Wurm",
        Some("{4}{G}"),
        "Creature — Wurm",
        "",
        Some(("6", "4")),
    );

    let mut state = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: prowler,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: mv4_creature,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: mv5_creature,
            },
        ],
        &[(ALICE, ManaType::Green, 9)],
    );
    let prowler_id = object_of_card(&state, 1).id();
    let mv4_id = object_of_card(&state, 2).id();
    let mv5_id = object_of_card(&state, 3).id();

    // Cast MV 4 creature: must NOT trigger Stormkeld Prowler.
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: mv4_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 4)]),
                ..CastingPayment::default()
            },
        },
    );
    assert_eq!(
        state.execution().window().entries().len(),
        1,
        "MV 4 spell must NOT trigger Stormkeld Prowler"
    );
    state = resolve_stack(state);
    assert_eq!(
        state
            .execution()
            .power_toughness_counters(prowler_id)
            .map_or_else(|| 0.into(), |c| c.plus_one),
        0.into(),
        "Stormkeld Prowler must have 0 +1/+1 counters after MV 4 spell"
    );

    // Cast MV 5 creature: MUST trigger Stormkeld Prowler.
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: mv5_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 5)]),
                ..CastingPayment::default()
            },
        },
    );
    assert_eq!(
        state.execution().window().entries().len(),
        2,
        "MV 5 spell must stack Stormkeld Prowler's trigger"
    );
    state = resolve_stack(state);
    assert_eq!(
        state
            .execution()
            .power_toughness_counters(prowler_id)
            .map_or_else(|| 0.into(), |c| c.plus_one),
        2.into(),
        "Stormkeld Prowler must get two +1/+1 counters after MV 5 spell"
    );
}

#[test]
fn imoti_celebrant_of_bounty_only_grants_cascade_to_mv_6_or_greater() {
    let imoti = compile_single(
        "Imoti, Celebrant of Bounty",
        Some("{3}{G}{U}"),
        "Legendary Creature — Snake Druid",
        "Cascade\nSpells you cast with mana value 6 or greater have cascade.",
        Some(("3", "1")),
    );
    let mv5_spell = compile_single(
        "MV5 Beast",
        Some("{3}{G}{G}"),
        "Creature — Beast",
        "",
        Some(("5", "5")),
    );
    let mv6_spell = compile_single(
        "MV6 Wurm",
        Some("{4}{G}{G}"),
        "Creature — Wurm",
        "",
        Some(("6", "6")),
    );

    let mut state = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: imoti,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: mv5_spell,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: mv6_spell,
            },
        ],
        &[(ALICE, ManaType::Green, 11)],
    );
    let mv5_id = object_of_card(&state, 2).id();
    let mv6_id = object_of_card(&state, 3).id();

    // Cast MV 5 spell: must NOT get Cascade from Imoti.
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: mv5_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 5)]),
                ..CastingPayment::default()
            },
        },
    );
    assert_eq!(
        state.execution().window().entries().len(),
        1,
        "MV 5 spell must NOT receive Cascade from Imoti (requires MV 6+)"
    );
    state = resolve_stack(state);

    // Cast MV 6 spell: MUST get Cascade from Imoti.
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: mv6_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 6)]),
                ..CastingPayment::default()
            },
        },
    );
    assert_eq!(
        state.execution().window().entries().len(),
        2,
        "MV 6 spell must receive Cascade trigger from Imoti"
    );
}

#[test]
fn path_of_annihilation_only_triggers_on_creature_mv_7_or_greater() {
    let path = compile_single(
        "Path of Annihilation",
        Some("{3}{G}"),
        "Enchantment",
        "Devoid\nWhen Path of Annihilation enters, create two 0/1 colorless Eldrazi Spawn creature tokens with \"Sacrifice this creature: Add {C}.\"\nEldrazi you control have \"{T}: Add one mana of any color.\"\nWhenever you cast a creature spell with mana value 7 or greater, you gain 4 life.",
        None,
    );
    let mv6_creature = compile_single(
        "MV6 Creature",
        Some("{4}{G}{G}"),
        "Creature — Wurm",
        "",
        Some(("6", "6")),
    );
    let mv7_creature = compile_single(
        "MV7 Creature",
        Some("{5}{G}{G}"),
        "Creature — Wurm",
        "",
        Some(("7", "7")),
    );

    let mut state = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: path,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: mv6_creature,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: mv7_creature,
            },
        ],
        &[(ALICE, ManaType::Green, 13)],
    );
    let mv6_id = object_of_card(&state, 2).id();
    let mv7_id = object_of_card(&state, 3).id();

    // Cast MV 6 creature: must NOT trigger Path of Annihilation.
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: mv6_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 6)]),
                ..CastingPayment::default()
            },
        },
    );
    assert_eq!(state.execution().window().entries().len(), 1);
    state = resolve_stack(state);
    assert_eq!(
        state.execution().life_total(ALICE).cloned(),
        Some(20.into()),
        "MV 6 creature must NOT trigger Path of Annihilation's +4 life"
    );

    // Cast MV 7 creature: MUST trigger +4 life (20 -> 24).
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: mv7_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 7)]),
                ..CastingPayment::default()
            },
        },
    );
    assert_eq!(state.execution().window().entries().len(), 2);
    state = resolve_stack(state);
    assert_eq!(
        state.execution().life_total(ALICE).cloned(),
        Some(24.into()),
        "MV 7 creature must trigger Path of Annihilation's +4 life (20 -> 24)"
    );
}

// ============================================================================
// Tag 3: sticker_sheet_no_row_choice_or_removal
// ============================================================================

#[test]
fn unhinged_beast_hunt_prompts_for_row_choice_and_removes_placed_stickers() {
    let sheet = compile_sticker_sheet(
        "Unhinged Beast Hunt",
        "{TK}{TK} — {T}: You gain 1 life.\n{TK}{TK}{TK}{TK} — Whenever this creature attacks, tap up to one target creature defending player controls with the same power or toughness as this creature.\n{TK}{TK} — 4/1\n{TK}{TK}{TK} — 2/6",
    );
    let bears_a = compile_single(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );
    let bears_b = compile_single(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );
    let bears_c = compile_single(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );
    let ability_sticker_spell = compile_single(
        "Put Ability Sticker",
        Some("{W}"),
        "Sorcery",
        "You get {TK}{TK}{TK}{TK}, then put an ability sticker on target creature you control.",
        None,
    );
    let pt_sticker_spell = compile_single(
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
                program: bears_a,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bears_b,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bears_c,
            },
            SeedCard {
                card: CardId(10),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: ability_sticker_spell,
            },
            SeedCard {
                card: CardId(11),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: pt_sticker_spell.clone(),
            },
            SeedCard {
                card: CardId(12),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: pt_sticker_spell.clone(),
            },
            SeedCard {
                card: CardId(13),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: pt_sticker_spell,
            },
            SeedCard {
                card: CardId(99),
                owner: ALICE,
                destination: ObjectDestination::OutsideTheGame,
                program: sheet,
            },
        ],
        &[(ALICE, ManaType::White, 4)],
    )
    .with_side_deck(Some(ALICE), SideDeckKind::Sticker, vec![CardId(99)]);

    let bears_a_id = object_of_card(&state, 1).id();
    let bears_b_id = object_of_card(&state, 2).id();
    let bears_c_id = object_of_card(&state, 3).id();
    let ticket_kind = CounterKind::from_oracle_label("ticket").expect("ticket counter");

    // 1. Put an ability sticker with 4 TK -> MUST prompt for row choice; choose option 1 (4 TK attack trigger).
    let spell10 = object_of_card(&state, 10).id();
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell10,
            target: Some(TargetRef::Object(bears_a_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..CastingPayment::default()
            },
        },
    );
    let mut ability_options_len = 0usize;
    for _ in 0..24 {
        if let Some(decision) = state.pending_decision() {
            match decision.frame() {
                RuleFrame::OptionIndex(frame) => {
                    ability_options_len = frame.labels().len();
                    state = reply(&state, DecisionReply::OptionIndex(1));
                }
                other => panic!("unexpected decision: {other:?}"),
            }
            continue;
        }
        if state.execution().window().entries().is_empty() {
            break;
        }
        state = pass(&state);
    }
    assert_eq!(
        ability_options_len, 2,
        "With 4 TK on Unhinged Beast Hunt, both ability rows (2 TK and 4 TK) must be offered"
    );
    assert_eq!(
        state
            .execution()
            .player_counters_of_kind(ALICE, ticket_kind),
        0.into(),
        "Choosing the 4-TK ability row must spend all 4 tickets"
    );
    let eval = state.execution().evaluated_characteristics().expect("eval");
    assert!(
        !eval
            .get(bears_a_id)
            .expect("bears_a")
            .granted_triggers
            .is_empty(),
        "Choosing the 4-TK attack-trigger row must grant the triggered ability to Grizzly Bears"
    );

    // 2. Put a P/T sticker with 3 TK -> MUST prompt between 4/1 (2 TK) and 2/6 (3 TK); choose 2/6!
    let spell11 = object_of_card(&state, 11).id();
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell11,
            target: Some(TargetRef::Object(bears_a_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..CastingPayment::default()
            },
        },
    );
    let mut pt_options: Vec<String> = Vec::new();
    for _ in 0..24 {
        if let Some(decision) = state.pending_decision() {
            match decision.frame() {
                RuleFrame::OptionIndex(frame) => {
                    pt_options = frame.labels().to_vec();
                    state = reply(&state, DecisionReply::OptionIndex(1));
                }
                other => panic!("unexpected decision: {other:?}"),
            }
            continue;
        }
        if state.execution().window().entries().is_empty() {
            break;
        }
        state = pass(&state);
    }
    assert_eq!(
        pt_options,
        vec!["4/1 (2 TK)".to_owned(), "2/6 (3 TK)".to_owned()],
        "With 3 TK, both P/T rows (4/1 and 2/6) must be offered"
    );
    let eval = state.execution().evaluated_characteristics().expect("eval");
    let pt_a = eval
        .get(bears_a_id)
        .expect("bears_a")
        .power_toughness
        .as_ref()
        .expect("pt");
    assert_eq!(pt_a.derived.power, 2.into());
    assert_eq!(pt_a.derived.toughness, 6.into());

    // 3. Put a SECOND P/T sticker on bears_b -> 2/6 was REMOVED from the sheet, so only 4/1 (2 TK) remains!
    let spell12 = object_of_card(&state, 12).id();
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell12,
            target: Some(TargetRef::Object(bears_b_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..CastingPayment::default()
            },
        },
    );
    state = resolve_stack(state);
    let eval = state.execution().evaluated_characteristics().expect("eval");
    let pt_b = eval
        .get(bears_b_id)
        .expect("bears_b")
        .power_toughness
        .as_ref()
        .expect("pt");
    assert_eq!(
        (pt_b.derived.power.clone(), pt_b.derived.toughness.clone()),
        (4.into(), 1.into()),
        "After 2/6 is removed from the sheet, only 4/1 remains and must be placed on bears_b"
    );

    // 4. Put a THIRD P/T sticker on bears_c -> BOTH P/T rows have been removed from the sheet, so bears_c stays 2/2!
    let spell13 = object_of_card(&state, 13).id();
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell13,
            target: Some(TargetRef::Object(bears_c_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..CastingPayment::default()
            },
        },
    );
    state = resolve_stack(state);
    let eval = state.execution().evaluated_characteristics().expect("eval");
    let pt_c = eval
        .get(bears_c_id)
        .expect("bears_c")
        .power_toughness
        .as_ref()
        .expect("pt");
    assert_eq!(
        (pt_c.derived.power.clone(), pt_c.derived.toughness.clone()),
        (2.into(), 2.into()),
        "Once both P/T rows are removed from the sheet, a third P/T sticker attempt must leave bears_c at 2/2"
    );
}

#[test]
fn trendy_circus_pirate_generic_sticker_prompts_kind_then_row_and_removes_used_row() {
    let sheet = compile_sticker_sheet(
        "Trendy Circus Pirate",
        "{TK}{TK} — Deathtouch\n{TK}{TK}{TK}{TK}{TK} — Whenever this creature deals combat damage to a player, create that many 1/1 green Squirrel creature tokens.\n{TK}{TK} — 5/1\n{TK}{TK}{TK} — 3/6",
    );
    let bears_a = compile_single(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );
    let bears_b = compile_single(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );
    let generic_sticker_spell = compile_single(
        "Put Any Sticker",
        Some("{W}"),
        "Sorcery",
        "You get {TK}{TK}{TK}{TK}{TK}{TK}{TK}, then put a sticker on target creature you control.",
        None,
    );
    let ability_only_spell = compile_single(
        "Put Ability Sticker",
        Some("{W}"),
        "Sorcery",
        "Put an ability sticker on target creature you control.",
        None,
    );

    let mut state = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bears_a,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bears_b,
            },
            SeedCard {
                card: CardId(10),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: generic_sticker_spell,
            },
            SeedCard {
                card: CardId(11),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: ability_only_spell,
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

    let bears_a_id = object_of_card(&state, 1).id();
    let bears_b_id = object_of_card(&state, 2).id();
    let spell10 = object_of_card(&state, 10).id();

    // Cast generic sticker spell (7 TK):
    // First OptionIndex = choose Ability sticker (option 2).
    // Second OptionIndex = choose 5-TK Squirrel trigger (option 1).
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell10,
            target: Some(TargetRef::Object(bears_a_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..CastingPayment::default()
            },
        },
    );
    let mut prompt_count = 0usize;
    for _ in 0..24 {
        if let Some(decision) = state.pending_decision() {
            match decision.frame() {
                RuleFrame::OptionIndex(frame) => {
                    prompt_count += 1;
                    if prompt_count == 1 {
                        assert_eq!(
                            frame.labels().len(),
                            4,
                            "First prompt must choose sticker kind"
                        );
                        state = reply(&state, DecisionReply::OptionIndex(2)); // Ability sticker
                    } else {
                        assert_eq!(
                            frame.labels().len(),
                            2,
                            "Second prompt must offer both ability rows (2 TK and 5 TK)"
                        );
                        state = reply(&state, DecisionReply::OptionIndex(1)); // 5-TK Squirrel trigger
                    }
                }
                other => panic!("unexpected decision: {other:?}"),
            }
            continue;
        }
        if state.execution().window().entries().is_empty() {
            break;
        }
        state = pass(&state);
    }
    assert_eq!(
        prompt_count, 2,
        "Generic PutSticker with 2 eligible rows must prompt for kind then row"
    );

    let eval = state.execution().evaluated_characteristics().expect("eval");
    let view_a = eval.get(bears_a_id).expect("bears_a");
    assert!(
        !view_a.has_keyword(KeywordAbility::Deathtouch),
        "bears_a chose the 5-TK Squirrel trigger, NOT Deathtouch"
    );
    assert!(
        !view_a.granted_triggers.is_empty(),
        "bears_a must have the 5-TK combat-damage Squirrel trigger"
    );

    // Remaining 2 TK: placing another ability sticker on bears_b auto-picks Deathtouch (only unused row left).
    let spell11 = object_of_card(&state, 11).id();
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell11,
            target: Some(TargetRef::Object(bears_b_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..CastingPayment::default()
            },
        },
    );
    state = resolve_stack(state);
    let eval = state.execution().evaluated_characteristics().expect("eval");
    assert!(
        eval.get(bears_b_id)
            .expect("bears_b")
            .has_keyword(KeywordAbility::Deathtouch),
        "Second ability sticker must place the remaining 2-TK Deathtouch row on bears_b"
    );
}
