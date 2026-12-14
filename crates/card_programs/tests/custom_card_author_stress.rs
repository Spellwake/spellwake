//! End-to-end Custom Card Author Stress-Testing Suite:
//! Raw player-authored phrasing -> `standardize_faces` -> `compile_custom_card` (including
//! 3-layer `SetRulesPlugin` extensions) -> `Program::validate` -> live `GameState` execution.
//!
//! Verifies:
//! 1. Messy/legacy/informal author phrasing standardizes cleanly and compiles + executes accurately.
//! 2. Novel multi-mechanic combinations (never printed on a real WotC card) execute with exact CR
//!    semantics in live `GameState`.
//! 3. `SetRulesPlugin` Layer 1 (custom creature types, predefined custom tokens), Layer 2
//!    (standalone & inline keyword macros), and Layer 3 (engine hooks) compile and execute live.
//! 4. Unparseable prose, partial-valid + gibberish lines, trailing junk, and invalid metadata
//!    strictly fail closed (never silently dropping clauses to claim `stage2_playable = true`).

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardCompiled, CustomCardFaceRules, CustomTokenRule,
    EngineHookRule, KeywordMacroRule, SetRulesPlugin, compile_custom_card, compute_rules_sha256,
};
use spellwake_contracts::{RulesInteger, creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    combat::{AttackDeclaration, CombatDecision, CombatRules},
    effects::{DecisionReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    mana::{CastMode, CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{CardType, Program},
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    turn::{Step, TurnStart},
};
use spellwake_oracle_compiler::standardize::{StandardizeFaceInput, standardize_faces};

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

fn load_vocab() -> CreatureTypeVocabulary {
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
    CreatureTypeVocabulary::new(fixture.source.rules_revision, sha, members)
        .expect("construct CreatureTypeVocabulary")
}

fn with_large_stack<F: FnOnce() + Send + 'static>(f: F) {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(f)
        .expect("spawn 64 MiB stack thread")
        .join()
        .expect("join thread");
}

fn standardize_and_compile(
    layout: &str,
    faces: Vec<CustomCardFaceRules>,
    set_plugin: Option<SetRulesPlugin>,
    vocab: &CreatureTypeVocabulary,
) -> (CustomCardCompiled, Vec<CustomCardFaceRules>) {
    let std_in: Vec<StandardizeFaceInput> = faces
        .iter()
        .map(|f| StandardizeFaceInput {
            name: f.name.clone(),
            mana_cost: f.mana_cost.clone(),
            type_line: f.type_line.clone(),
            oracle_text: f.oracle_text.clone(),
            power: f.power.clone(),
            toughness: f.toughness.clone(),
            loyalty: f.loyalty.clone(),
            defense: f.defense.clone(),
            color_indicator: f.color_indicator.clone(),
        })
        .collect();
    let std_out = standardize_faces(&std_in);
    let cleaned_faces: Vec<CustomCardFaceRules> = std_out
        .faces
        .into_iter()
        .map(|f| CustomCardFaceRules {
            name: f.name,
            mana_cost: f.mana_cost,
            type_line: f.type_line,
            oracle_text: f.oracle_text,
            power: f.power,
            toughness: f.toughness,
            loyalty: f.loyalty,
            defense: f.defense,
            color_indicator: f.color_indicator,
        })
        .collect();
    let input = CustomCardCompileInput {
        layout: layout.to_owned(),
        rarity: "rare".to_owned(),
        faces: cleaned_faces.clone(),
        set_plugin,
    };
    let compiled = compile_custom_card(&input, vocab);
    (compiled, cleaned_faces)
}

fn face(
    name: &str,
    mana_cost: Option<&str>,
    type_line: &str,
    oracle_text: &str,
    pt: Option<(&str, &str)>,
    loyalty: Option<&str>,
) -> CustomCardFaceRules {
    CustomCardFaceRules {
        name: name.to_owned(),
        mana_cost: mana_cost.map(str::to_owned),
        type_line: type_line.to_owned(),
        oracle_text: oracle_text.to_owned(),
        power: pt.map(|(p, _)| p.to_owned()),
        toughness: pt.map(|(_, t)| t.to_owned()),
        loyalty: loyalty.map(str::to_owned),
        defense: None,
        color_indicator: None,
    }
}

fn init_duel(
    vocab: Arc<CreatureTypeVocabulary>,
    cards: Vec<SeedCard>,
    mana: Vec<FloatingMana>,
    step: Step,
) -> GameState {
    let initial_bf: Vec<CardId> = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "custom-card-stress".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "custom-card-stress".into(),
        "duel".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let seed = GameSeed::with_uniform_life(
        vec![ALICE, BOB],
        ALICE,
        cards,
        initial_bf,
        mana,
        20.into(),
        CombatRules::UnrestrictedFreeForAll,
        vocab,
        names,
    );
    GameState::initialize_scheduled(
        GameId(7701u64.into()),
        context,
        seed,
        TurnStart { number: 1, step },
    )
    .expect("init duel")
    .into_state()
}

fn pass_priority(game: &GameState) -> GameState {
    let WindowPhase::Priority(PriorityPhase::Ready { holder }) = game.execution().window().phase()
    else {
        panic!("expected PriorityPhase::Ready");
    };
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor: holder,
        command: GameCommand::Pass,
    })
    .expect("pass")
    .into_state()
}

fn resolve_stack(mut game: GameState) -> GameState {
    for _ in 0..32 {
        if game.execution().window().entries().is_empty() && game.pending_decision().is_none() {
            break;
        }
        if let Some(dec) = game.pending_decision() {
            if let RuleFrame::TimestampOrder(ts) = dec.frame() {
                let did = dec.id();
                let chooser = dec.chooser();
                let order = ts.members().iter().map(|m| m.member).collect();
                game = game
                    .advance(GameInput {
                        basis: game.basis().clone(),
                        actor: chooser,
                        command: GameCommand::Reply {
                            decision: did,
                            choice: DecisionReply::TimestampOrder(order),
                        },
                    })
                    .expect("reply timestamp order")
                    .into_state();
                continue;
            }
            panic!("unexpected pending decision during resolve_stack: {dec:?}");
        }
        game = pass_priority(&game);
    }
    game
}

fn spend(mana: &[(ManaType, i64)]) -> ManaPayment {
    ManaPayment {
        spend: mana
            .iter()
            .map(|&(mana_type, amount)| ManaSpend {
                mana_type,
                amount: RulesInteger::from(amount),
            })
            .collect(),
        from_lots: BTreeMap::new(),
    }
}

fn find_card(game: &GameState, cid: CardId) -> ObjectId {
    game.execution()
        .window()
        .cards()
        .current_identity(cid)
        .unwrap_or_else(|| panic!("missing card {cid:?}"))
}

fn filler_card(vocab: &CreatureTypeVocabulary, name: &str) -> Program {
    let (res, _) = standardize_and_compile(
        "normal",
        vec![face(
            name,
            Some("{G}"),
            "Creature — Bear",
            "",
            Some(("2", "2")),
            None,
        )],
        None,
        vocab,
    );
    *res.program.expect("filler")
}

// ===========================================================================
// Category 1: Messy / Legacy / Informal Player-Authored Phrasing
// ===========================================================================

#[test]
fn custom_author_messy_legacy_phrases_standardize_compile_and_execute() {
    with_large_stack(|| {
        let vocab = load_vocab();

        // 1A. Messy Planeswalker with ASCII hyphens, lowercase mana, legacy "to your mana pool",
        //     legacy "target creature or player", legacy "Put a ... token onto the battlefield".
        let (pw_res, pw_clean) = standardize_and_compile(
            "planeswalker",
            vec![face(
                "  Lyra, Ember Scholar  ",
                Some("{2}{u}{r}"),
                "Legendary Planeswalker - Lyra",
                "+1: Draw a card, then add {r} to your mana pool.\n-2: Choose one -\n- ~ deals 2 damage to target creature or player.\n- Put a 1/1 red Goblin creature token onto the battlefield.",
                None,
                Some("4"),
            )],
            None,
            &vocab,
        );
        assert!(
            pw_res.report.stage1_parsed && pw_res.report.stage2_playable,
            "Messy Planeswalker failed: cleaned={:?}\ndiagnostics={:?}",
            pw_clean[0].oracle_text,
            pw_res.report.diagnostics
        );
        assert!(pw_res.program.is_some());

        // 1B. Messy Saga with ASCII hyphens ("I -", "II -", "III -") & legacy "shuffle your library" / "Put ... token onto the battlefield"
        let (saga_res, saga_clean) = standardize_and_compile(
            "saga",
            vec![face(
                "Chronicle of the Forge",
                Some("{2}{w}"),
                "Enchantment - Saga",
                "I - Put a 1/1 white Soldier creature token onto the battlefield.\nII - Draw a card.\nIII - Creatures you control get +2/+2 until end of turn.",
                None,
                None,
            )],
            None,
            &vocab,
        );
        assert!(
            saga_res.report.stage1_parsed && saga_res.report.stage2_playable,
            "Messy Saga failed: cleaned={:?}\ndiagnostics={:?}",
            saga_clean[0].oracle_text,
            saga_res.report.diagnostics
        );

        // 1C. Messy Legacy Creature: "comes into play", "is put into a graveyard from the battlefield",
        //     "cannot be blocked", "at the end of your turn", lowercase "{t}", "converted mana cost"
        let (leg_res, leg_clean) = standardize_and_compile(
            "normal",
            vec![face(
                "Relic Sentinel",
                Some("{2}{g}"),
                "Creature - Elf Scout",
                "When ~ comes into play, draw a card.\n{t}: Add {g} to your mana pool.\nWhen ~ is put into a graveyard from the battlefield, you gain 3 life.\n~ cannot be blocked.",
                Some(("2", "2")),
                None,
            )],
            None,
            &vocab,
        );
        assert!(
            leg_res.report.stage1_parsed && leg_res.report.stage2_playable,
            "Messy Legacy Creature failed: cleaned={:?}\ndiagnostics={:?}",
            leg_clean[0].oracle_text,
            leg_res.report.diagnostics
        );

        // 1D. Legacy end-of-turn + converted mana cost + missing space after colon
        let (eot_res, eot_clean) = standardize_and_compile(
            "normal",
            vec![face(
                "Clockwork Bell",
                Some("{3}"),
                "Artifact",
                "At the end of your turn, you gain 1 life.\nWhenever you cast a spell with converted mana cost 4 or greater, draw a card.\n{1},{t}:Target opponent loses 1 life.",
                None,
                None,
            )],
            None,
            &vocab,
        );
        assert!(
            eot_res.report.stage1_parsed && eot_res.report.stage2_playable,
            "Messy Artifact failed: cleaned={:?}\ndiagnostics={:?}",
            eot_clean[0].oracle_text,
            eot_res.report.diagnostics
        );

        // Execute 1C live in GameState: cast Relic Sentinel -> enters -> draws 1 card!
        let vocab_arc = Arc::new(vocab);
        let filler = filler_card(&vocab_arc, "Library Filler");
        let mut game = init_duel(
            Arc::clone(&vocab_arc),
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: *leg_res.program.expect("relic sentinel prog"),
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::LibraryTop,
                    program: filler,
                },
            ],
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::Green,
                amount: 3.into(),
            }],
            Step::PrecombatMain,
        );
        let obj = find_card(&game, CardId(1));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastUntargeted {
                    spell: obj,
                    payment: Some(spend(&[(ManaType::Green, 3)])),
                },
            })
            .expect("cast relic sentinel")
            .into_state();
        game = resolve_stack(game);
        let hand_count = game
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|c| c.zone() == ObjectZone::Hand(ALICE))
            .count();
        assert_eq!(
            hand_count, 1,
            "Relic Sentinel ETB draw trigger must draw 1 card"
        );
    });
}

// ===========================================================================
// Category 2: Novel Mechanical Combinations Executed Live in GameState
// ===========================================================================

#[test]
fn custom_author_novel_aura_trigger_and_cost_reducer_execute_live() {
    with_large_stack(|| {
        let vocab = Arc::new(load_vocab());

        // 2A. Novel Aura: +2/+2, trample, combat damage trigger puts 2 +1/+1 counters on enchanted creature & draws
        let (aura_res, _) = standardize_and_compile(
            "normal",
            vec![face(
                "Mantle of Endless Growth",
                Some("{1}{G}"),
                "Enchantment — Aura",
                "Enchant creature\nEnchanted creature gets +2/+2 and has trample.\nWhenever enchanted creature deals combat damage to a player, put two +1/+1 counters on enchanted creature and draw a card.",
                None,
                None,
            )],
            None,
            &vocab,
        );
        assert!(
            aura_res.report.stage1_parsed && aura_res.report.stage2_playable,
            "Novel Aura failed: {:?}",
            aura_res.report.diagnostics
        );

        let (bear_res, _) = standardize_and_compile(
            "normal",
            vec![face(
                "Hasty Bear",
                Some("{1}{G}"),
                "Creature — Bear",
                "Haste",
                Some(("2", "2")),
                None,
            )],
            None,
            &vocab,
        );
        let filler = filler_card(&vocab, "Deck Card");
        let mut game = init_duel(
            Arc::clone(&vocab),
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: *bear_res.program.unwrap(),
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: *aura_res.program.unwrap(),
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::LibraryTop,
                    program: filler,
                },
            ],
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::Green,
                amount: 3.into(),
            }],
            Step::PrecombatMain,
        );

        // Cast Aura enchanting Bear
        let bear_id = find_card(&game, CardId(1));
        let aura_id = find_card(&game, CardId(2));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastPaid {
                    spell: aura_id,
                    target: TargetRef::Object(bear_id),
                    payment: spend(&[(ManaType::Green, 2)]),
                },
            })
            .expect("cast aura")
            .into_state();
        game = resolve_stack(game);

        // Advance to Declare Attackers and swing unblocked at Bob
        for _ in 0..10 {
            if let Some(dec) = game.pending_decision()
                && matches!(dec.frame(), RuleFrame::Combat(CombatDecision::Attackers(_)))
            {
                break;
            }
            game = pass_priority(&game);
        }
        let atk_did = game.pending_decision().expect("attackers").id();
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::Reply {
                    decision: atk_did,
                    choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                        attacker: bear_id,
                        defender: BOB,
                        defending_planeswalker: None,
                    }]),
                },
            })
            .expect("declare attacker")
            .into_state();

        // Pass through combat damage + resolve Aura's combat damage trigger
        for _ in 0..20 {
            if game
                .turn()
                .is_some_and(|t| t.position().step == Step::PostcombatMain)
            {
                break;
            }
            game = pass_priority(&game);
        }

        // Bob took 4 combat damage (20 -> 16), Bear got two +1/+1 counters (now 6/6!), Alice drew 1 card!
        assert_eq!(game.execution().life_total(BOB).cloned(), Some(16.into()));
        let eval = game.execution().evaluated_characteristics().expect("eval");
        let bear_eval = eval.get(bear_id).expect("bear eval");
        assert_eq!(
            bear_eval
                .power_toughness
                .as_ref()
                .map(|pt| (&pt.derived.power, &pt.derived.toughness)),
            Some((&RulesInteger::from(6), &RulesInteger::from(6))),
            "Bear should be 2/2 base + 2/2 Aura + two +1/+1 counters = 6/6"
        );
        let alice_hand = game
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|c| c.zone() == ObjectZone::Hand(ALICE))
            .count();
        assert_eq!(alice_hand, 1, "Aura trigger must draw 1 card");
    });
}

#[test]
fn custom_author_novel_modal_lifedoubler_intervening_if_and_lki_sac_execute_live() {
    with_large_stack(|| {
        let vocab = Arc::new(load_vocab());

        // 2B. Novel Life-Doubler + Intervening-If End Step Trigger
        let (beacon_res, _) = standardize_and_compile(
            "normal",
            vec![face(
                "Aether Sunbeacon",
                Some("{3}{W}"),
                "Enchantment",
                "If you would gain life, you gain twice that much life instead.\nAt the beginning of your end step, if you gained 4 or more life this turn, draw two cards.",
                None,
                None,
            )],
            None,
            &vocab,
        );
        assert!(
            beacon_res.report.stage1_parsed && beacon_res.report.stage2_playable,
            "Novel Life-Doubler failed: {:?}",
            beacon_res.report.diagnostics
        );

        let (salve_res, _) = standardize_and_compile(
            "normal",
            vec![face(
                "Minor Tonic",
                Some("{W}"),
                "Instant",
                "You gain 2 life.",
                None,
                None,
            )],
            None,
            &vocab,
        );
        let filler = filler_card(&vocab, "Deck Filler");
        let mut game = init_duel(
            Arc::clone(&vocab),
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: *beacon_res.program.unwrap(),
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: *salve_res.program.unwrap(),
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::LibraryTop,
                    program: filler.clone(),
                },
                SeedCard {
                    card: CardId(4),
                    owner: ALICE,
                    destination: ObjectDestination::LibraryTop,
                    program: filler,
                },
            ],
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::White,
                amount: 2.into(),
            }],
            Step::PostcombatMain,
        );

        let tonic = find_card(&game, CardId(2));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastUntargeted {
                    spell: tonic,
                    payment: Some(spend(&[(ManaType::White, 1)])),
                },
            })
            .expect("cast tonic")
            .into_state();
        game = resolve_stack(game);
        assert_eq!(
            game.execution().life_total(ALICE).cloned(),
            Some(24.into()),
            "2 life gained must double to 4 life (20 -> 24)"
        );

        // Advance into End Step -> intervening-if (gained >= 4 life) is true -> draw 2 cards!
        for _ in 0..10 {
            if game.turn().is_some_and(|t| t.position().step == Step::End)
                && game.execution().window().entries().is_empty()
            {
                // Make sure trigger fired and resolved
                let hand = game
                    .execution()
                    .window()
                    .cards()
                    .iter()
                    .filter(|c| c.zone() == ObjectZone::Hand(ALICE))
                    .count();
                if hand == 2 {
                    break;
                }
            }
            game = pass_priority(&game);
        }
        let hand_after = game
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|c| c.zone() == ObjectZone::Hand(ALICE))
            .count();
        assert_eq!(
            hand_after, 2,
            "Doubled 4 life gain must satisfy end-step intervening-if and draw 2 cards"
        );

        // 2C. Novel Choose-Two Modal Instant
        let (modal_res, _) = standardize_and_compile(
            "normal",
            vec![face(
                "Tactician's Decree",
                Some("{2}{U}{B}"),
                "Instant",
                "Choose two —\n• Target player loses 3 life.\n• Draw two cards.\n• Create two 1/1 white Soldier creature tokens.\n• Destroy target artifact.",
                None,
                None,
            )],
            None,
            &vocab,
        );
        assert!(
            modal_res.report.stage1_parsed && modal_res.report.stage2_playable,
            "Novel Modal Instant failed: {:?}",
            modal_res.report.diagnostics
        );
        let modal_prog = *modal_res.program.unwrap();
        let filler2 = filler_card(&vocab, "Modal Filler");
        let mut mgame = init_duel(
            Arc::clone(&vocab),
            vec![
                SeedCard {
                    card: CardId(10),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: modal_prog,
                },
                SeedCard {
                    card: CardId(11),
                    owner: ALICE,
                    destination: ObjectDestination::LibraryTop,
                    program: filler2.clone(),
                },
                SeedCard {
                    card: CardId(12),
                    owner: ALICE,
                    destination: ObjectDestination::LibraryTop,
                    program: filler2,
                },
            ],
            vec![
                FloatingMana {
                    player: ALICE,
                    mana_type: ManaType::Blue,
                    amount: 2.into(),
                },
                FloatingMana {
                    player: ALICE,
                    mana_type: ManaType::Black,
                    amount: 2.into(),
                },
            ],
            Step::PrecombatMain,
        );
        let modal_id = find_card(&mgame, CardId(10));
        mgame = mgame
            .advance(GameInput {
                basis: mgame.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: modal_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(spend(&[(ManaType::Blue, 2), (ManaType::Black, 2)])),
                        modes: vec![
                            CastMode {
                                mode: 0,
                                target: Some(TargetRef::Player(BOB)),
                                targets: vec![],
                            },
                            CastMode {
                                mode: 1,
                                target: None,
                                targets: vec![],
                            },
                        ],
                        ..Default::default()
                    },
                },
            })
            .expect("cast choose-two modal")
            .into_state();
        mgame = resolve_stack(mgame);
        assert_eq!(mgame.execution().life_total(BOB).cloned(), Some(17.into()));
        let drawn = mgame
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|c| c.zone() == ObjectZone::Hand(ALICE))
            .count();
        assert_eq!(drawn, 2);

        // 2D. Novel Artifact Cost Reducer + Cast Trigger
        let (foundry_res, _) = standardize_and_compile(
            "normal",
            vec![face(
                "Aether Foundry",
                Some("{2}{U}"),
                "Artifact",
                "Artifact spells you cast cost {1} less to cast.\nWhenever you cast an artifact spell, create a 1/1 colorless Construct artifact creature token and you gain 1 life.",
                None,
                None,
            )],
            None,
            &vocab,
        );
        assert!(
            foundry_res.report.stage1_parsed && foundry_res.report.stage2_playable,
            "Novel Artifact Foundry failed: {:?}",
            foundry_res.report.diagnostics
        );
        let (bauble_res, _) = standardize_and_compile(
            "normal",
            vec![face("Brass Orb", Some("{2}"), "Artifact", "", None, None)],
            None,
            &vocab,
        );
        let mut fgame = init_duel(
            Arc::clone(&vocab),
            vec![
                SeedCard {
                    card: CardId(20),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: *foundry_res.program.unwrap(),
                },
                SeedCard {
                    card: CardId(21),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: *bauble_res.program.unwrap(),
                },
            ],
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::Colourless,
                amount: 1.into(),
            }],
            Step::PrecombatMain,
        );
        let orb_id = find_card(&fgame, CardId(21));
        // Cast {2} artifact for only {1} thanks to cost reduction!
        fgame = fgame
            .advance(GameInput {
                basis: fgame.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastUntargeted {
                    spell: orb_id,
                    payment: Some(spend(&[(ManaType::Colourless, 1)])),
                },
            })
            .expect("cast discounted artifact for {1}")
            .into_state();
        fgame = resolve_stack(fgame);
        assert_eq!(
            fgame.execution().life_total(ALICE).cloned(),
            Some(21.into())
        );
        let tokens_on_bf = fgame
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|c| c.zone() == ObjectZone::Battlefield && c.card_id().is_none())
            .count();
        assert_eq!(
            tokens_on_bf, 1,
            "Cast trigger must create 1 Construct token"
        );

        // 2E. Novel Sacrifice-Cost Activated Ability + LKI Power Drain
        let (altar_res, _) = standardize_and_compile(
            "normal",
            vec![face(
                "Sanguine Brazier",
                Some("{2}{B}"),
                "Artifact",
                "{1}{B}, Sacrifice a creature: Each opponent loses life equal to the sacrificed creature's power and you gain that much life.",
                None,
                None,
            )],
            None,
            &vocab,
        );
        assert!(
            altar_res.report.stage1_parsed && altar_res.report.stage2_playable,
            "Novel LKI Sac Brazier failed: {:?}",
            altar_res.report.diagnostics
        );
        let (brute_res, _) = standardize_and_compile(
            "normal",
            vec![face(
                "Iron Brute",
                Some("{3}{B}"),
                "Creature — Ogre",
                "",
                Some(("5", "3")),
                None,
            )],
            None,
            &vocab,
        );
        let mut sgame = init_duel(
            Arc::clone(&vocab),
            vec![
                SeedCard {
                    card: CardId(30),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: *altar_res.program.unwrap(),
                },
                SeedCard {
                    card: CardId(31),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: *brute_res.program.unwrap(),
                },
            ],
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::Black,
                amount: 2.into(),
            }],
            Step::PrecombatMain,
        );
        let altar_id = find_card(&sgame, CardId(30));
        let brute_id = find_card(&sgame, CardId(31));
        let ab_id = sgame
            .execution()
            .evaluated_characteristics()
            .unwrap()
            .get(altar_id)
            .unwrap()
            .printed_text
            .activated[0]
            .id;
        sgame = sgame
            .advance(GameInput {
                basis: sgame.basis().clone(),
                actor: ALICE,
                command: GameCommand::ActivateWithCostObjects {
                    source: altar_id,
                    ability: ab_id,
                    granting_effect: None,
                    target: None,
                    objects: vec![brute_id],
                    payment: Some(spend(&[(ManaType::Black, 2)])),
                },
            })
            .expect("activate LKI sacrifice drain")
            .into_state();
        sgame = resolve_stack(sgame);
        assert_eq!(sgame.execution().life_total(BOB).cloned(), Some(15.into()));
        assert_eq!(
            sgame.execution().life_total(ALICE).cloned(),
            Some(25.into())
        );

        // 2F. Novel Double-Faced Transform Custom Card
        let (dfc_res, _) = standardize_and_compile(
            "transform",
            vec![
                face(
                    "Clockwork Apprentice",
                    Some("{1}{U}"),
                    "Creature — Human Artificer",
                    "At the beginning of your upkeep, if you control two or more artifacts, transform Clockwork Apprentice.",
                    Some(("1", "2")),
                    None,
                ),
                face(
                    "Clockwork Archmage",
                    None,
                    "Creature — Human Wizard",
                    "Flying\nWhenever Clockwork Archmage attacks, draw a card.",
                    Some(("3", "4")),
                    None,
                ),
            ],
            None,
            &vocab,
        );
        assert!(
            dfc_res.report.stage1_parsed && dfc_res.report.stage2_playable,
            "Novel DFC failed: {:?}",
            dfc_res.report.diagnostics
        );

        // 2G. Novel X-Spell with conditional bonus
        let (xspell_res, _) = standardize_and_compile(
            "normal",
            vec![face(
                "Tide of Insight",
                Some("{X}{U}{U}"),
                "Sorcery",
                "Draw X cards. If X is 3 or greater, you gain 4 life.",
                None,
                None,
            )],
            None,
            &vocab,
        );
        assert!(
            xspell_res.report.stage1_parsed && xspell_res.report.stage2_playable,
            "Novel X-spell failed: {:?}",
            xspell_res.report.diagnostics
        );
    });
}

// ===========================================================================
// Category 3: Full 3-Layer SetRulesPlugin (Custom Types, Custom Tokens,
//             Standalone & Inline Keyword Macros, Engine Hooks) Live Execution
// ===========================================================================

#[test]
fn custom_author_set_rules_plugin_layers_1_2_3_compile_and_execute_live() {
    with_large_stack(|| {
        let base_vocab = load_vocab();
        let plugin = SetRulesPlugin {
            creature_types: vec!["Gearborn".to_owned()],
            custom_subtypes: vec!["Relic".to_owned()],
            custom_tokens: vec![CustomTokenRule {
                name: "Scrap".to_owned(),
                definition: "colorless Scrap artifact token with \"{1}, {T}, Sacrifice this artifact: Draw a card.\"".to_owned(),
                description: Some("Set scrap token".to_owned()),
            }],
            keyword_macros: vec![
                KeywordMacroRule {
                    keyword: "Salvage".to_owned(),
                    parameter: Some("count".to_owned()),
                    expansion: "When this creature enters, create {param} Scrap tokens.".to_owned(),
                    inline: false,
                    description: Some("ETB create Scrap tokens".to_owned()),
                },
                KeywordMacroRule {
                    keyword: "bolster self".to_owned(),
                    parameter: None,
                    expansion: "put a +1/+1 counter on this creature".to_owned(),
                    inline: true,
                    description: Some("Inline self counter action".to_owned()),
                },
            ],
            engine_hooks: vec![EngineHookRule::TableActionTrigger {
                clause_prefix: "When another player compliments your hat".to_owned(),
                effect_oracle: "You gain 2 life.".to_owned(),
                description: Some("Silver-border table action".to_owned()),
            }],
        };

        // 3A. Layer 1 custom creature type + Layer 2 standalone keyword macro -> expands to Layer 1 custom token!
        let card_3a_input = CustomCardCompileInput {
            layout: "normal".to_owned(),
            rarity: "uncommon".to_owned(),
            faces: vec![face(
                "Rustyard Scavenger",
                Some("{2}{R}"),
                "Creature — Gearborn Artificer",
                "Salvage two",
                Some(("2", "2")),
                None,
            )],
            set_plugin: Some(plugin.clone()),
        };
        let res_3a = compile_custom_card(&card_3a_input, &base_vocab);
        assert!(
            res_3a.report.stage1_parsed && res_3a.report.stage2_playable,
            "Layer 1+2 SetRulesPlugin card failed: {:?}",
            res_3a.report.diagnostics
        );

        // Verify SHA-256 fingerprint changes when plugin changes
        let sha_with_plugin = compute_rules_sha256(&card_3a_input);
        let mut without_plugin = card_3a_input.clone();
        without_plugin.set_plugin = None;
        let sha_without_plugin = compute_rules_sha256(&without_plugin);
        assert_ne!(sha_with_plugin, sha_without_plugin);

        // Execute Rustyard Scavenger LIVE in GameState using the exact same extended vocabulary
        // (matching `extend_vocabulary_with_plugin`: `"{rev}+set-plugin"`, same rules_sha256).
        let mut members: Vec<String> = base_vocab.members().to_vec();
        members.push("Gearborn".to_owned());
        members.sort();
        members.dedup();
        let ext_vocab = Arc::new(
            CreatureTypeVocabulary::new(
                format!("{}+set-plugin", base_vocab.rules_revision()),
                *base_vocab.rules_sha256(),
                members,
            )
            .expect("ext vocab"),
        );
        let filler = filler_card(&ext_vocab, "Draw Filler");
        let mut game = init_duel(
            Arc::clone(&ext_vocab),
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: *res_3a.program.unwrap(),
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::LibraryTop,
                    program: filler,
                },
            ],
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::Red,
                amount: 5.into(),
            }],
            Step::PrecombatMain,
        );

        let scav_id = find_card(&game, CardId(1));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastUntargeted {
                    spell: scav_id,
                    payment: Some(spend(&[(ManaType::Red, 3)])),
                },
            })
            .expect("cast Gearborn with Salvage")
            .into_state();
        game = resolve_stack(game);

        // Salvage two -> must have created TWO Scrap artifact tokens on the battlefield!
        let scrap_tokens: Vec<ObjectId> = game
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|c| c.zone() == ObjectZone::Battlefield && c.card_id().is_none())
            .map(|c| c.id())
            .collect();
        assert_eq!(
            scrap_tokens.len(),
            2,
            "Salvage two must create 2 Scrap artifact tokens live on the battlefield!"
        );

        // Activate one Scrap token ({1}, {T}, Sacrifice: Draw a card) and verify Alice draws 1 card!
        let scrap0 = scrap_tokens[0];
        let scrap_eval = game
            .execution()
            .evaluated_characteristics()
            .unwrap()
            .get(scrap0)
            .cloned()
            .expect("scrap eval");
        assert!(scrap_eval.has_type(CardType::Artifact));
        assert!(
            !scrap_eval.printed_text.activated.is_empty(),
            "Scrap token must have its custom activated draw ability"
        );
        let scrap_ab = scrap_eval.printed_text.activated[0].id;
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::ActivateUntargetedAbility {
                    source: scrap0,
                    ability: scrap_ab,
                    payment: Some(spend(&[(ManaType::Red, 1)])),
                },
            })
            .expect("activate custom Scrap token")
            .into_state();
        game = resolve_stack(game);
        let alice_hand = game
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|c| c.zone() == ObjectZone::Hand(ALICE))
            .count();
        assert_eq!(
            alice_hand, 1,
            "Activating custom Scrap token must draw 1 card"
        );

        // 3B. Layer 2 Inline Keyword Macro ("Whenever you cast a spell, bolster self.")
        let res_3b = compile_custom_card(
            &CustomCardCompileInput {
                layout: "normal".to_owned(),
                rarity: "rare".to_owned(),
                faces: vec![face(
                    "Gearborn Prowler",
                    Some("{1}{G}"),
                    "Creature — Gearborn",
                    "Whenever you cast a spell, bolster self.",
                    Some(("2", "2")),
                    None,
                )],
                set_plugin: Some(plugin.clone()),
            },
            &base_vocab,
        );
        assert!(
            res_3b.report.stage1_parsed && res_3b.report.stage2_playable,
            "Layer 2 inline macro failed: {:?}",
            res_3b.report.diagnostics
        );

        // 3C. Layer 3 TableActionTrigger hook
        let res_3c = compile_custom_card(
            &CustomCardCompileInput {
                layout: "normal".to_owned(),
                rarity: "common".to_owned(),
                faces: vec![face(
                    "Dapper Automaton",
                    Some("{2}"),
                    "Artifact Creature — Construct",
                    "When another player compliments your hat, you gain 2 life.",
                    Some(("2", "2")),
                    None,
                )],
                set_plugin: Some(plugin),
            },
            &base_vocab,
        );
        assert!(
            res_3c.report.stage1_parsed && res_3c.report.stage2_playable,
            "Layer 3 TableActionTrigger failed: {:?}",
            res_3c.report.diagnostics
        );
    });
}

// ===========================================================================
// Category 4: Strict Fail-Closed Honesty & No Silent Clause Drops
// ===========================================================================

#[test]
fn custom_author_gibberish_and_partial_invalid_clauses_fail_closed() {
    with_large_stack(|| {
        let vocab = load_vocab();

        // 4A. Pure unparseable prose MUST fail closed
        let (pure_gib, _) = standardize_and_compile(
            "normal",
            vec![face(
                "Nonsense Spell",
                Some("{U}"),
                "Instant",
                "Whenever a player sneezes twice on a Tuesday, invent a brand new color.",
                None,
                None,
            )],
            None,
            &vocab,
        );
        assert!(
            !pure_gib.report.stage1_parsed,
            "pure gibberish must fail Stage 1"
        );
        assert!(
            !pure_gib.report.stage2_playable && pure_gib.program.is_none(),
            "pure gibberish must NOT be stage2_playable! diagnostics={:?}",
            pure_gib.report.diagnostics
        );
        assert!(!pure_gib.report.diagnostics.is_empty());

        // 4B. Valid keyword on line 1 + unparseable prose on line 2 MUST NOT silently drop line 2!
        let (partial_line, _) = standardize_and_compile(
            "normal",
            vec![face(
                "Half Broken Angel",
                Some("{3}{W}"),
                "Creature — Angel",
                "Flying\nTarget creature becomes your best friend forever.",
                Some(("3", "3")),
                None,
            )],
            None,
            &vocab,
        );
        assert!(
            !partial_line.report.stage1_parsed,
            "partially unparseable card must fail Stage 1"
        );
        assert!(
            !partial_line.report.stage2_playable && partial_line.program.is_none(),
            "CRITICAL: card with valid line 1 + invalid line 2 must NOT silently drop line 2 and claim stage2_playable! diagnostics={:?}",
            partial_line.report.diagnostics
        );

        // 4C. Valid clause + trailing unparseable clause on the SAME line MUST fail closed!
        let (trailing_junk, _) = standardize_and_compile(
            "normal",
            vec![face(
                "Sneaky Trailing Spell",
                Some("{1}{U}"),
                "Sorcery",
                "Draw a card, then juggle three pineapples with your opponent's shoes.",
                None,
                None,
            )],
            None,
            &vocab,
        );
        assert!(
            !trailing_junk.report.stage1_parsed
                && !trailing_junk.report.stage2_playable
                && trailing_junk.program.is_none(),
            "trailing unparseable clause must fail closed! diagnostics={:?}",
            trailing_junk.report.diagnostics
        );

        // 4D. Undeclared custom creature type WITHOUT SetRulesPlugin MUST emit unsupported-subtype warning;
        //     WITH SetRulesPlugin declaring it, zero unsupported-subtype warnings are emitted.
        let no_plugin = compile_custom_card(
            &CustomCardCompileInput {
                layout: "normal".to_owned(),
                rarity: "common".to_owned(),
                faces: vec![face(
                    "Unknown Kin",
                    Some("{1}{G}"),
                    "Creature — Quzzaroid",
                    "Vigilance",
                    Some(("2", "2")),
                    None,
                )],
                set_plugin: None,
            },
            &vocab,
        );
        assert!(
            no_plugin
                .report
                .diagnostics
                .iter()
                .any(|d| d.code == "unsupported-subtype"),
            "undeclared custom creature type without plugin must emit unsupported-subtype warning: {:?}",
            no_plugin.report.diagnostics
        );
        let with_plugin = compile_custom_card(
            &CustomCardCompileInput {
                layout: "normal".to_owned(),
                rarity: "common".to_owned(),
                faces: vec![face(
                    "Unknown Kin",
                    Some("{1}{G}"),
                    "Creature — Quzzaroid",
                    "Vigilance",
                    Some(("2", "2")),
                    None,
                )],
                set_plugin: Some(SetRulesPlugin {
                    creature_types: vec!["Quzzaroid".to_owned()],
                    ..Default::default()
                }),
            },
            &vocab,
        );
        assert!(
            with_plugin.report.stage1_parsed
                && with_plugin.report.stage2_playable
                && with_plugin
                    .report
                    .diagnostics
                    .iter()
                    .all(|d| d.code != "unsupported-subtype"),
            "declared custom creature type with plugin must compile cleanly without unsupported-subtype warning: {:?}",
            with_plugin.report.diagnostics
        );

        // 4E. Unsupported layout & face count mismatch MUST fail closed
        let bad_layout = compile_custom_card(
            &CustomCardCompileInput {
                layout: "hypercube".to_owned(),
                rarity: "mythic".to_owned(),
                faces: vec![face("Cube", Some("{1}"), "Artifact", "", None, None)],
                set_plugin: None,
            },
            &vocab,
        );
        assert!(!bad_layout.report.stage1_parsed && !bad_layout.report.stage2_playable);

        let bad_faces = compile_custom_card(
            &CustomCardCompileInput {
                layout: "transform".to_owned(),
                rarity: "rare".to_owned(),
                faces: vec![face("One Face", Some("{1}"), "Artifact", "", None, None)],
                set_plugin: None,
            },
            &vocab,
        );
        assert!(!bad_faces.report.stage1_parsed && !bad_faces.report.stage2_playable);

        // 4F. Custom token canonicalization must ONLY affect verified creation sites (fixing article
        //     when rewritten to "artifact token named ..."), never corrupting non-creation clauses!
        let plugin = SetRulesPlugin {
            custom_tokens: vec![CustomTokenRule {
                name: "Scrap".to_owned(),
                definition: "Scrap artifact token with \"{T}, Sacrifice this artifact: Add {C}.\""
                    .to_owned(),
                description: None,
            }],
            ..Default::default()
        };
        let creation_only = compile_custom_card(
            &CustomCardCompileInput {
                layout: "normal".to_owned(),
                rarity: "common".to_owned(),
                faces: vec![face(
                    "Scrap Scavenger",
                    Some("{1}{R}"),
                    "Creature — Goblin",
                    "When Scrap Scavenger enters, create a Scrap token.\nSacrifice an artifact: Draw a card.",
                    Some(("2", "1")),
                    None,
                )],
                set_plugin: Some(plugin.clone()),
            },
            &vocab,
        );
        assert!(
            creation_only.report.stage1_parsed && creation_only.report.stage2_playable,
            "Custom token def starting with custom name must canonicalize + fix article ('a' -> 'an'): {:?}",
            creation_only.report.diagnostics
        );
        // Non-creation line referencing "Scrap artifact token" must NOT be globally rewritten
        // into "artifact token named Scrap" (should stay untouched / fail closed if unsupported).
        let non_creation = compile_custom_card(
            &CustomCardCompileInput {
                layout: "normal".to_owned(),
                rarity: "common".to_owned(),
                faces: vec![face(
                    "Scrap Recycler",
                    Some("{1}{R}"),
                    "Artifact",
                    "Sacrifice a Scrap artifact token: Draw a card.",
                    None,
                    None,
                )],
                set_plugin: Some(plugin),
            },
            &vocab,
        );
        assert!(
            !non_creation
                .report
                .diagnostics
                .iter()
                .any(|d| d.code == "set-plugin-custom-token"),
            "Non-creation clause must NOT trigger custom-token expansion: {:?}",
            non_creation.report.diagnostics
        );
    });
}
