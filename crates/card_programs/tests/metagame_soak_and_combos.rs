//! Step 4 Verification Suite:
//! 1. Top Commander Spellbook multi-card combos (with positive AND negative controls + CR 104.4b loop).
//! 2. Executable metamorphic invariants:
//!    - 4-player seat-rotation symmetry (full canonical state equality under seat permutation)
//!    - Illegal-command atomic rejection fuzzing (state unchanged on every `Err`)
//!    - CR 613 dependency & timestamp determinism (Blood Moon + Urborg, Humility + Opalescence)
//!    - Mid-resolution snapshot/clone & deterministic replay idempotence
//! 3. Real Crucible 18-deck metagame soak (1v1 covering all 18 decks + 4-player FFA), verifying
//!    card conservation, zero characteristic invariant faults, zero prompt stalls, and exact replay.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use flate2::read::GzDecoder;
use serde::Deserialize;
use spellwake_card_programs::catalog_support::vocabulary_with_extra_subtypes;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::RulesInteger;
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_contracts::names::NameRules;
use spellwake_engine::{
    characteristics::KeywordAbility,
    checks::CheckDecision,
    combat::{
        AttackDeclaration, BlockDeclaration, CombatDamageAssignment, CombatDecision, CombatRules,
    },
    draw::GameOutcome,
    effects::{
        CounterKind, DecisionReply, LibraryChoiceKind, LibraryTopReply, OptionalEffectChoice,
        ResolutionPaymentReply, SeedCard, ZoneReplacementReply,
    },
    game::{DecisionId, GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    land::{EntryChoice, EntryTap, LandType},
    mana::{CastingPayment, FloatingMana, ManaAbilityRef, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{BodyTarget, CardType, Program, ProgramKind, TargetZone},
    setup::GameSeed,
    shuffle::EntropyTape,
    stack_window::WindowPhase,
    targets::TargetRef,
    toolbox::{PromptChoiceReply, ResolvedPromptDomain},
    turn::{Step, TurnStart},
};

#[path = "../../../crates/engine/test_support/creature_vocabulary.rs"]
mod test_vocabulary;

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);
const CAROL: SeatId = SeatId(2);
const DAVE: SeatId = SeatId(3);

fn with_large_stack(f: impl FnOnce() + Send + 'static) {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(f)
        .expect("spawn thread");
    handle.join().expect("thread join");
}

fn full_vocab() -> Arc<CreatureTypeVocabulary> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/domains/rules-engine/benchmarks/reported-cards/creature-vocabulary-20261106.json");
    let base = test_vocabulary::load_vocabulary(&path).expect("pinned benchmark vocabulary");
    Arc::new(vocabulary_with_extra_subtypes(&base))
}

fn compile_card(
    vocab: &CreatureTypeVocabulary,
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
    let compiled = compile_custom_card(&input, vocab);
    let prog = compiled
        .program
        .unwrap_or_else(|| panic!("compile {name} failed: {:?}", compiled.report));
    prog.validate(vocab)
        .unwrap_or_else(|e| panic!("validate {name} failed: {e:?}"));
    *prog
}

fn init_game(
    vocab: Arc<CreatureTypeVocabulary>,
    seats: Vec<SeatId>,
    active: SeatId,
    cards: Vec<SeedCard>,
    floating: Vec<FloatingMana>,
    life: i64,
    step: Step,
) -> GameState {
    let battlefield_order = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let names = Arc::new(NameRules::literal_names());
    let ctx = GameContext::new(
        "step4-verify".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "step4-verify-v1".into(),
        "step4-verify".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let seed = GameSeed::with_uniform_life(
        seats,
        active,
        cards,
        battlefield_order,
        floating,
        RulesInteger::from(life),
        CombatRules::UnrestrictedFreeForAll,
        vocab,
        names,
    );
    let mut rng = XorShift64(0xDEAD_BEEF_CAFE_BABE);
    let words: Vec<u64> = (0..4096).map(|_| rng.next()).collect();
    GameState::initialize_scheduled(GameId(4001), ctx, seed, TurnStart { number: 3, step })
        .expect("initialize_scheduled")
        .into_state()
        .with_entropy(EntropyTape::new(words))
}

fn find_obj(game: &GameState, card: CardId) -> ObjectId {
    game.execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.card_id() == Some(card))
        .unwrap_or_else(|| panic!("missing {card:?}"))
        .id()
}

fn mana_pay(spend: Vec<(ManaType, i64)>) -> ManaPayment {
    ManaPayment {
        spend: spend
            .into_iter()
            .map(|(mana_type, amount)| ManaSpend {
                mana_type,
                amount: amount.into(),
            })
            .collect(),
        from_lots: BTreeMap::new(),
    }
}

fn resolve_all_simple(mut game: GameState, max_iters: usize) -> GameState {
    let mut done = false;
    for _ in 0..max_iters {
        if game.outcome().is_some() || game.pending_decision().is_some() {
            done = true;
            break;
        }
        let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
            game.execution().window().phase()
        else {
            panic!(
                "resolve_all_simple encountered unexpected non-priority phase: {:?}",
                game.execution().window().phase()
            );
        };
        if game.execution().window().entries().is_empty() {
            done = true;
            break;
        }
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: holder,
                command: GameCommand::Pass,
            })
            .expect("pass")
            .into_state();
    }
    assert!(
        done,
        "resolve_all_simple exhausted {max_iters} iterations with {} stack entries remaining",
        game.execution().window().entries().len()
    );
    game
}

// ============================================================================
// SECTION 1: COMMANDER SPELLBOOK TOP COMBOS (+ NEGATIVE CONTROLS & CR 104.4b)
// ============================================================================

#[test]
fn combo_1_devoted_druid_quillspike_positive_and_negative_control() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let druid = compile_card(
            &vocab,
            "Devoted Druid",
            Some("{1}{G}"),
            "Creature — Elf Druid",
            "{T}: Add {G}.\nPut a -1/-1 counter on this creature: Untap this creature.",
            Some(("0", "2")),
        );
        let quillspike = compile_card(
            &vocab,
            "Quillspike",
            Some("{2}{B/G}"),
            "Creature — Beast",
            "{B/G}, Remove a -1/-1 counter from a creature you control: This creature gets +3/+3 until end of turn.",
            Some(("1", "1")),
        );
        let druid_mana_ab = druid.mana[0].id;
        let druid_untap_ab = druid.activated[0].id;
        let qs_pump_ab = quillspike.activated[0].id;

        // Positive: seed on Bob's End step and advance to Alice's PrecombatMain so Devoted Druid
        // is no longer summoning sick, then run 5 loop iterations (Quillspike 1/1 -> 16/16).
        let mut game = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            BOB,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: druid.clone(),
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: quillspike,
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::LibraryTop,
                    program: compile_card(&vocab, "Forest", None, "Basic Land — Forest", "", None),
                },
            ],
            vec![],
            20,
            Step::End,
        );
        for _ in 0..16 {
            if game.execution().window().active_player() == ALICE
                && game.turn().map(|t| t.position().step) == Some(Step::PrecombatMain)
            {
                break;
            }
            let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
                game.execution().window().phase()
            else {
                break;
            };
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: holder,
                    command: GameCommand::Pass,
                })
                .expect("advance to Alice's PrecombatMain")
                .into_state();
        }
        assert_eq!(game.execution().window().active_player(), ALICE);
        assert_eq!(
            game.turn().map(|t| t.position().step),
            Some(Step::PrecombatMain)
        );
        let druid_id = find_obj(&game, CardId(1));
        let qs_id = find_obj(&game, CardId(2));

        for _ in 0..5 {
            // 1. Tap Druid for {G}.
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: ALICE,
                    command: GameCommand::ActivateMana {
                        source: druid_id,
                        ability: ManaAbilityRef::Printed(druid_mana_ab),
                    },
                })
                .expect("tap Devoted Druid for {G}")
                .into_state();
            // 2. Put a -1/-1 counter on Druid to untap it.
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: ALICE,
                    command: GameCommand::ActivateUntargetedAbility {
                        source: druid_id,
                        ability: druid_untap_ab,
                        payment: None,
                    },
                })
                .expect("activate Druid untap")
                .into_state();
            game = resolve_all_simple(game, 16);
            // 3. Activate Quillspike paying {G} and removing the -1/-1 counter from Druid.
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: ALICE,
                    command: GameCommand::ActivateWithCostObjects {
                        source: qs_id,
                        ability: qs_pump_ab,
                        granting_effect: None,
                        target: None,
                        objects: vec![druid_id],
                        payment: Some(mana_pay(vec![(ManaType::Green, 1)])),
                    },
                })
                .expect("activate Quillspike pump")
                .into_state();
            game = resolve_all_simple(game, 16);
        }

        let eval = game.execution().evaluated_characteristics().expect("eval");
        let qs_pt = eval
            .objects
            .get(&qs_id)
            .and_then(|o| o.power_toughness.as_ref())
            .expect("Quillspike P/T");
        assert_eq!(qs_pt.derived.power, 16.into());
        assert_eq!(qs_pt.derived.toughness, 16.into());
        assert_eq!(
            game.execution()
                .permanent_counter_count(druid_id, CounterKind::MinusOne),
            0.into(),
            "Devoted Druid must end clean with 0 -1/-1 counters"
        );
        assert_eq!(
            game.execution()
                .window()
                .cards()
                .get(druid_id)
                .unwrap()
                .tapped(),
            Some(false),
            "Devoted Druid must end untapped"
        );

        // Negative control: without Quillspike, putting two -1/-1 counters kills 0/2 Druid (CR 704.5f).
        let mut neg = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            vec![SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: druid,
            }],
            vec![],
            20,
            Step::PrecombatMain,
        );
        let neg_druid = find_obj(&neg, CardId(1));
        for _ in 0..2 {
            neg = neg
                .advance(GameInput {
                    basis: neg.basis().clone(),
                    actor: ALICE,
                    command: GameCommand::ActivateUntargetedAbility {
                        source: neg_druid,
                        ability: druid_untap_ab,
                        payment: None,
                    },
                })
                .expect("activate Druid untap")
                .into_state();
            neg = resolve_all_simple(neg, 16);
        }
        assert_eq!(
            neg.execution()
                .window()
                .cards()
                .get(find_obj(&neg, CardId(1)))
                .unwrap()
                .zone(),
            ObjectZone::Graveyard(ALICE),
            "Negative control: without Quillspike, second -1/-1 counter kills 0/2 Druid via SBA"
        );
    });
}

#[test]
fn combo_2_thassas_oracle_demonic_consultation_positive_and_negative_control() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let oracle = compile_card(
            &vocab,
            "Thassa's Oracle",
            Some("{U}{U}"),
            "Creature — Merfolk Wizard",
            "When this creature enters, look at the top X cards of your library, where X is your devotion to blue. Put up to one of them on top of your library and the rest on the bottom of your library in a random order. If X is greater than or equal to the number of cards in your library, you win the game. (Each {U} in the mana costs of permanents you control counts toward your devotion to blue.)",
            Some(("1", "3")),
        );
        let consult = compile_card(
            &vocab,
            "Demonic Consultation",
            Some("{B}"),
            "Instant",
            "Choose a card name. Exile the top six cards of your library, then reveal cards from the top of your library until you reveal a card with the chosen name. Put that card into your hand and exile all other cards revealed this way.",
            None,
        );
        let island = compile_card(&vocab, "Island", None, "Basic Land — Island", "", None);

        // Positive: Consultation empties library -> Thassa's Oracle ETB wins the game.
        let mut cards = vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: consult,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: oracle.clone(),
            },
        ];
        for i in 3..=10 {
            cards.push(SeedCard {
                card: CardId(i),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: island.clone(),
            });
        }
        let mut game = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            cards,
            vec![
                FloatingMana {
                    player: ALICE,
                    mana_type: ManaType::Black,
                    amount: 1.into(),
                },
                FloatingMana {
                    player: ALICE,
                    mana_type: ManaType::Blue,
                    amount: 2.into(),
                },
            ],
            20,
            Step::PrecombatMain,
        );

        let consult_id = find_obj(&game, CardId(1));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: consult_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(mana_pay(vec![(ManaType::Black, 1)])),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Demonic Consultation")
            .into_state();
        game = resolve_all_simple(game, 16);
        let dec = game
            .pending_decision()
            .expect("Demonic Consultation must prompt card name")
            .clone();
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::Reply {
                    decision: dec.id(),
                    choice: DecisionReply::PromptChoice(PromptChoiceReply::CardName(
                        "Black Lotus".to_owned(),
                    )),
                },
            })
            .expect("name Black Lotus")
            .into_state();
        game = resolve_all_simple(game, 16);
        assert!(
            game.execution().window().cards().library(ALICE).is_empty(),
            "Demonic Consultation naming an absent card must exile entire library"
        );

        let oracle_id = find_obj(&game, CardId(2));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: oracle_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(mana_pay(vec![(ManaType::Blue, 2)])),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Thassa's Oracle")
            .into_state();
        game = resolve_all_simple(game, 16);
        // Handle any trivial look-top prompt if emitted on empty library (strictly bounded).
        for _ in 0..16 {
            let Some(dec) = game.pending_decision().cloned() else {
                break;
            };
            game = answer_pending_decision(game, dec.id(), dec.chooser(), dec.frame(), &vocab)
                .expect("oracle reply");
            game = resolve_all_simple(game, 16);
        }
        assert!(
            game.pending_decision().is_none(),
            "Thassa's Oracle positive prompt loop did not terminate within 16 replies"
        );
        assert_eq!(
            game.outcome(),
            Some(GameOutcome::Winner(ALICE)),
            "Thassa's Oracle + Demonic Consultation must win the game for Alice"
        );

        // Negative control: without Consultation (library size 5 > devotion 2), Oracle does NOT win.
        let mut neg_cards = vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: oracle,
        }];
        for i in 2..=6 {
            neg_cards.push(SeedCard {
                card: CardId(i),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: island.clone(),
            });
        }
        let mut neg = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            neg_cards,
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::Blue,
                amount: 2.into(),
            }],
            20,
            Step::PrecombatMain,
        );
        let neg_oracle = find_obj(&neg, CardId(1));
        neg = neg
            .advance(GameInput {
                basis: neg.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: neg_oracle,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(mana_pay(vec![(ManaType::Blue, 2)])),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Thassa's Oracle alone")
            .into_state();
        neg = resolve_all_simple(neg, 16);
        for _ in 0..16 {
            let Some(dec) = neg.pending_decision().cloned() else {
                break;
            };
            neg = answer_pending_decision(neg, dec.id(), dec.chooser(), dec.frame(), &vocab)
                .expect("neg oracle reply");
            neg = resolve_all_simple(neg, 16);
        }
        assert!(
            neg.pending_decision().is_none(),
            "Thassa's Oracle negative prompt loop did not terminate within 16 replies"
        );
        assert_eq!(
            neg.outcome(),
            None,
            "Negative control: Thassa's Oracle with 5 cards in library and devotion 2 must NOT win"
        );
    });
}

#[test]
fn combo_3_exquisite_blood_sanguine_bond_positive_and_negative_control() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let exq = compile_card(
            &vocab,
            "Exquisite Blood",
            Some("{4}{B}"),
            "Enchantment",
            "Whenever an opponent loses life, you gain that much life.",
            None,
        );
        let bond = compile_card(
            &vocab,
            "Sanguine Bond",
            Some("{3}{B}{B}"),
            "Enchantment",
            "Whenever you gain life, target opponent loses that much life.",
            None,
        );
        let bolt = compile_card(
            &vocab,
            "Lightning Bolt",
            Some("{R}"),
            "Instant",
            "Lightning Bolt deals 3 damage to any target.",
            None,
        );

        // Positive: Bolt -> Exquisite Blood -> Sanguine Bond chains until Bob dies (Winner(ALICE)).
        let mut game = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: exq,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: bond.clone(),
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: bolt.clone(),
                },
            ],
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::Red,
                amount: 1.into(),
            }],
            20,
            Step::PrecombatMain,
        );
        let bolt_id = find_obj(&game, CardId(3));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: bolt_id,
                    target: Some(TargetRef::Player(BOB)),
                    payment: CastingPayment {
                        mana: Some(mana_pay(vec![(ManaType::Red, 1)])),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Bolt")
            .into_state();

        for _ in 0..80 {
            if game.outcome().is_some() {
                break;
            }
            if let Some(dec) = game.pending_decision().cloned() {
                game = answer_pending_decision(game, dec.id(), dec.chooser(), dec.frame(), &vocab)
                    .expect("bond reply");
            } else {
                game = resolve_all_simple(game, 8);
            }
        }
        assert_eq!(
            game.outcome(),
            Some(GameOutcome::Winner(ALICE)),
            "Exquisite Blood + Sanguine Bond + Lightning Bolt must kill Bob"
        );

        // Negative control: Sanguine Bond alone + Bolt deals 3 damage and stops cleanly.
        let mut neg = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: bond,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: bolt,
                },
            ],
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::Red,
                amount: 1.into(),
            }],
            20,
            Step::PrecombatMain,
        );
        let neg_bolt = find_obj(&neg, CardId(2));
        neg = neg
            .advance(GameInput {
                basis: neg.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: neg_bolt,
                    target: Some(TargetRef::Player(BOB)),
                    payment: CastingPayment {
                        mana: Some(mana_pay(vec![(ManaType::Red, 1)])),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Bolt without Exquisite Blood")
            .into_state();
        neg = resolve_all_simple(neg, 16);
        assert_eq!(neg.outcome(), None);
        assert_eq!(
            neg.execution().life_total(BOB),
            Some(&RulesInteger::from(17))
        );
        assert!(neg.execution().window().entries().is_empty());
    });
}

#[test]
fn combo_4_heliod_walking_ballista_positive_and_negative_control() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let heliod = compile_card(
            &vocab,
            "Heliod, Sun-Crowned",
            Some("{2}{W}"),
            "Legendary Enchantment Creature — God",
            "Indestructible\nAs long as your devotion to white is less than five, Heliod isn't a creature.\nWhenever you gain life, put a +1/+1 counter on target creature or enchantment you control.\n{1}{W}: Another target creature gains lifelink until end of turn.",
            Some(("5", "5")),
        );
        let ballista = compile_card(
            &vocab,
            "Walking Ballista",
            Some("{X}{X}"),
            "Artifact Creature — Construct",
            "This creature enters with X +1/+1 counters on it.\n{4}: Put a +1/+1 counter on this creature.\nRemove a +1/+1 counter from this creature: It deals 1 damage to any target.",
            Some(("0", "0")),
        );
        let heliod_lifelink_ab = heliod.activated[0].id;
        let ballista_ping_ab = ballista
            .activated
            .iter()
            .find(|a| !matches!(*a.body.target, BodyTarget::None))
            .expect("Ballista ping ability")
            .id;

        // Positive: Cast Ballista for X=2, grant lifelink with Heliod, ping Bob 5 times -> Bob loses 5 life & Ballista still has 2 counters!
        let mut game = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: heliod,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: ballista.clone(),
                },
            ],
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::White,
                amount: 6.into(),
            }],
            5,
            Step::PrecombatMain,
        );
        let bal_hand = find_obj(&game, CardId(2));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: bal_hand,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(mana_pay(vec![(ManaType::White, 4)])),
                        chosen_x: Some(2.into()),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Ballista for X=2")
            .into_state();
        game = resolve_all_simple(game, 16);

        let heliod_id = find_obj(&game, CardId(1));
        let bal_id = find_obj(&game, CardId(2));
        assert_eq!(
            game.execution()
                .permanent_counter_count(bal_id, CounterKind::PlusOne),
            2.into()
        );

        // Give Ballista lifelink via Heliod.
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::ActivateAbility {
                    source: heliod_id,
                    ability: heliod_lifelink_ab,
                    target: TargetRef::Object(bal_id),
                    payment: Some(mana_pay(vec![(ManaType::White, 2)])),
                },
            })
            .expect("activate Heliod lifelink")
            .into_state();
        game = resolve_all_simple(game, 16);

        // Loop pings until Bob drops from 5 to 0 -> Winner(ALICE).
        for _ in 0..5 {
            if game.outcome().is_some() {
                break;
            }
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: ALICE,
                    command: GameCommand::ActivateAbility {
                        source: bal_id,
                        ability: ballista_ping_ab,
                        target: TargetRef::Player(BOB),
                        payment: None,
                    },
                })
                .expect("ping Bob with lifelink Ballista")
                .into_state();
            game = resolve_all_simple(game, 16);
            if let Some(dec) = game.pending_decision().cloned() {
                game = game
                    .advance(GameInput {
                        basis: game.basis().clone(),
                        actor: ALICE,
                        command: GameCommand::Reply {
                            decision: dec.id(),
                            choice: DecisionReply::TriggerTarget(TargetRef::Object(bal_id)),
                        },
                    })
                    .expect("Heliod trigger targets Ballista")
                    .into_state();
                game = resolve_all_simple(game, 16);
            }
        }
        assert_eq!(
            game.outcome(),
            Some(GameOutcome::Winner(ALICE)),
            "Heliod + Walking Ballista must win the game via lifelink + counter loop"
        );

        // Negative control: without Heliod, Ballista(X=2) deals 2 damage and dies to 0 toughness SBA.
        let mut neg = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            vec![SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: ballista,
            }],
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::White,
                amount: 4.into(),
            }],
            5,
            Step::PrecombatMain,
        );
        let neg_bal_hand = find_obj(&neg, CardId(1));
        neg = neg
            .advance(GameInput {
                basis: neg.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: neg_bal_hand,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(mana_pay(vec![(ManaType::White, 4)])),
                        chosen_x: Some(2.into()),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Ballista alone")
            .into_state();
        neg = resolve_all_simple(neg, 16);
        let neg_bal = find_obj(&neg, CardId(1));
        for _ in 0..2 {
            neg = neg
                .advance(GameInput {
                    basis: neg.basis().clone(),
                    actor: ALICE,
                    command: GameCommand::ActivateAbility {
                        source: neg_bal,
                        ability: ballista_ping_ab,
                        target: TargetRef::Player(BOB),
                        payment: None,
                    },
                })
                .expect("ping Bob without Heliod")
                .into_state();
            neg = resolve_all_simple(neg, 16);
        }
        assert_eq!(neg.outcome(), None);
        assert_eq!(
            neg.execution().life_total(BOB),
            Some(&RulesInteger::from(3))
        );
        assert_eq!(
            neg.execution()
                .window()
                .cards()
                .get(find_obj(&neg, CardId(1)))
                .unwrap()
                .zone(),
            ObjectZone::Graveyard(ALICE),
            "Negative control: Ballista with 0 counters must die to SBA"
        );
    });
}

#[test]
fn combo_5_kiki_jiki_zealous_conscripts_positive_and_legendary_negative_control() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let kiki = compile_card(
            &vocab,
            "Kiki-Jiki, Mirror Breaker",
            Some("{2}{R}{R}{R}"),
            "Legendary Creature — Goblin Shaman",
            "Haste\n{T}: Create a token that's a copy of target nonlegendary creature you control, except it has haste. Sacrifice it at the beginning of the next end step.",
            Some(("2", "2")),
        );
        let conscripts = compile_card(
            &vocab,
            "Zealous Conscripts",
            Some("{4}{R}"),
            "Creature — Human Warrior",
            "Haste\nWhen this creature enters, gain control of target permanent until end of turn. Untap that permanent. It gains haste until end of turn.",
            Some(("3", "3")),
        );
        let isamaru = compile_card(
            &vocab,
            "Isamaru, Hound of Konda",
            Some("{W}"),
            "Legendary Creature — Dog",
            "",
            Some(("2", "2")),
        );
        let kiki_ab = kiki.activated[0].id;

        let mut game = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: kiki,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: conscripts,
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: isamaru,
                },
            ],
            vec![],
            20,
            Step::PrecombatMain,
        );
        let kiki_id = find_obj(&game, CardId(1));
        let conscripts_id = find_obj(&game, CardId(2));
        let isamaru_id = find_obj(&game, CardId(3));

        // Negative control: Kiki-Jiki MUST reject targeting legendary creature Isamaru.
        let bad = game.advance(GameInput {
            basis: game.basis().clone(),
            actor: ALICE,
            command: GameCommand::ActivateAbility {
                source: kiki_id,
                ability: kiki_ab,
                target: TargetRef::Object(isamaru_id),
                payment: None,
            },
        });
        assert!(
            bad.is_err(),
            "Negative control: Kiki-Jiki must reject targeting legendary creature Isamaru"
        );

        // Positive: 4 loop iterations create 4 hasty Zealous Conscripts tokens with Kiki-Jiki untapped.
        for _ in 0..4 {
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: ALICE,
                    command: GameCommand::ActivateAbility {
                        source: kiki_id,
                        ability: kiki_ab,
                        target: TargetRef::Object(conscripts_id),
                        payment: None,
                    },
                })
                .expect("tap Kiki-Jiki targeting Zealous Conscripts")
                .into_state();
            game = resolve_all_simple(game, 16);
            let dec = game
                .pending_decision()
                .expect("Conscripts token ETB must prompt target permanent")
                .clone();
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: ALICE,
                    command: GameCommand::Reply {
                        decision: dec.id(),
                        choice: DecisionReply::TriggerTarget(TargetRef::Object(kiki_id)),
                    },
                })
                .expect("Conscripts token untaps Kiki-Jiki")
                .into_state();
            game = resolve_all_simple(game, 16);
        }

        let eval = game.execution().evaluated_characteristics().expect("eval");
        let conscripts_objs: Vec<_> = eval
            .objects
            .values()
            .filter(|o| {
                o.zone == ObjectZone::Battlefield
                    && o.controller == Some(ALICE)
                    && o.current_names
                        .iter()
                        .any(|n| n.as_str() == "Zealous Conscripts")
            })
            .collect();
        assert_eq!(
            conscripts_objs.len(),
            5,
            "Alice must control 1 original + 4 token Zealous Conscripts"
        );
        let hasty_tokens = conscripts_objs
            .iter()
            .filter(|o| o.is_token && o.keywords.contains(&KeywordAbility::Haste))
            .count();
        assert_eq!(
            hasty_tokens, 4,
            "All 4 Kiki-Jiki token copies of Zealous Conscripts must have Haste"
        );
        assert_eq!(
            game.execution()
                .window()
                .cards()
                .get(kiki_id)
                .unwrap()
                .tapped(),
            Some(false),
            "Kiki-Jiki must end untapped ready for the next copy"
        );
    });
}

#[test]
fn combo_6_cr_104_4b_lichs_mirror_sulfuric_vortex_mandatory_draw_loop() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let mirror = compile_card(
            &vocab,
            "Lich's Mirror",
            Some("{5}"),
            "Artifact",
            "If you would lose the game, instead shuffle your hand, your graveyard, and all permanents you own into your library, then draw seven cards and your life total becomes 20.",
            None,
        );
        let vortex = compile_card(
            &vocab,
            "Sulfuric Vortex",
            Some("{1}{R}{R}"),
            "Enchantment",
            "At the beginning of each player's upkeep, this enchantment deals 2 damage to that player.\nIf a player would gain life, that player gains no life instead.",
            None,
        );
        let bolt = compile_card(
            &vocab,
            "Lightning Bolt",
            Some("{R}"),
            "Instant",
            "Lightning Bolt deals 3 damage to any target.",
            None,
        );
        let plains = compile_card(&vocab, "Plains", None, "Basic Land — Plains", "", None);

        // Alice owns Lich's Mirror, Bob controls it; seed 7 Plains in Bob's library so Bob draws
        // 7 cleanly and the mandatory CR 104.4b loop is isolated strictly to Sulfuric Vortex
        // blocking life total becoming 20!
        let mut mirror_cards = vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: mirror,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: vortex,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bolt,
            },
        ];
        for i in 4..=10 {
            mirror_cards.push(SeedCard {
                card: CardId(i),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: plains.clone(),
            });
        }
        let mut game = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            mirror_cards,
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::Red,
                amount: 1.into(),
            }],
            3,
            Step::PrecombatMain,
        );
        let bolt_id = find_obj(&game, CardId(3));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: bolt_id,
                    target: Some(TargetRef::Player(BOB)),
                    payment: CastingPayment {
                        mana: Some(mana_pay(vec![(ManaType::Red, 1)])),
                        ..Default::default()
                    },
                },
            })
            .expect("cast lethal Bolt")
            .into_state();
        game = resolve_all_simple(game, 32);
        assert_eq!(
            game.outcome(),
            Some(GameOutcome::Draw),
            "CR 104.4b: Donated Lich's Mirror + Sulfuric Vortex must terminate in a Draw"
        );
    });
}

/// Helper: advance a game by passing priority and answering only forced/trivial trigger choices
/// (single target, identical trigger order, identical legend rule) up to `max_steps`.
fn drive_mandatory_loop_until_settle(mut game: GameState, max_steps: usize) -> GameState {
    for _ in 0..max_steps {
        if game.outcome().is_some() {
            return game;
        }
        if let Some(dec) = game.pending_decision().cloned() {
            let reply = match dec.frame() {
                RuleFrame::TriggerTarget(f) if f.domain().len() == 1 => {
                    if f.permanent_target_bounds()
                        .or_else(|| f.ordered_any_target_bounds())
                        .is_some()
                    {
                        DecisionReply::TriggerPermanentTargets(vec![f.domain()[0]])
                    } else {
                        DecisionReply::TriggerTarget(f.domain()[0])
                    }
                }
                RuleFrame::Triggers(f) => DecisionReply::OrderTriggers(f.instances().to_vec()),
                RuleFrame::TimestampOrder(f) => {
                    DecisionReply::TimestampOrder(f.members().iter().map(|m| m.member).collect())
                }
                RuleFrame::Checks(spellwake_engine::checks::CheckDecision::Legend(f)) => {
                    let first = &f.conflicts()[0];
                    DecisionReply::KeepLegend {
                        conflict: first.id(),
                        keep: first.domain()[0],
                    }
                }
                other => panic!("Unexpected non-forced decision during mandatory loop: {other:?}"),
            };
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: dec.chooser(),
                    command: GameCommand::Reply {
                        decision: dec.id(),
                        choice: reply,
                    },
                })
                .expect("answer forced decision")
                .into_state();
            continue;
        }
        if game.execution().window().entries().is_empty() {
            return game;
        }
        let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
            game.execution().window().phase()
        else {
            panic!(
                "Unexpected non-priority phase while draining mandatory loop: {:?}",
                game.execution().window().phase()
            );
        };
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: holder,
                command: GameCommand::Pass,
            })
            .expect("pass priority in mandatory loop")
            .into_state();
    }
    panic!(
        "Mandatory loop did not settle or draw within {max_steps} steps (outcome={:?}, stack={})",
        game.outcome(),
        game.execution().window().entries().len()
    );
}

#[test]
fn cr_104_4b_polyraptor_marauding_raptor_growing_loop_draws() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let marauding = compile_card(
            &vocab,
            "Marauding Raptor",
            Some("{1}{R}"),
            "Creature — Dinosaur",
            "Creature spells you cast cost {1} less to cast.\nWhenever another creature you control enters, Marauding Raptor deals 2 damage to it. If a Dinosaur is dealt damage this way, Marauding Raptor gets +2/+0 until end of turn.",
            Some(("2", "3")),
        );
        let polyraptor = compile_card(
            &vocab,
            "Polyraptor",
            Some("{6}{G}{G}"),
            "Creature — Dinosaur",
            "Enrage — Whenever Polyraptor is dealt damage, create a token that's a copy of Polyraptor.",
            Some(("5", "5")),
        );
        let mut game = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: marauding,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: polyraptor,
                },
            ],
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::Green,
                amount: 8.into(),
            }],
            20,
            Step::PrecombatMain,
        );
        let poly_id = find_obj(&game, CardId(2));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: poly_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(mana_pay(vec![(ManaType::Green, 7)])),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Polyraptor (reduced by Marauding Raptor to 5GG)")
            .into_state();
        game = drive_mandatory_loop_until_settle(game, 128);
        assert_eq!(
            game.outcome(),
            Some(GameOutcome::Draw),
            "CR 104.4b: Polyraptor + Marauding Raptor mandatory growing loop must auto-draw"
        );
    });
}

#[test]
fn cr_104_4b_sporemound_life_and_limb_growing_loop_draws() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let sporemound = compile_card(
            &vocab,
            "Sporemound",
            Some("{3}{G}{G}"),
            "Creature — Fungus",
            "Landfall — Whenever a land you control enters, create a 1/1 green Saproling creature token.",
            Some(("3", "3")),
        );
        let life_and_limb = compile_card(
            &vocab,
            "Life and Limb",
            Some("{3}{G}"),
            "Enchantment",
            "All Forests and all Saprolings are 1/1 green Saproling creatures and Forest lands in addition to their other types.",
            None,
        );
        let forest = compile_card(&vocab, "Forest", None, "Basic Land — Forest", "", None);
        let mut game = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: sporemound,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: life_and_limb,
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: forest,
                },
            ],
            vec![],
            20,
            Step::PrecombatMain,
        );
        let forest_id = find_obj(&game, CardId(3));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::PlayLand { land: forest_id },
            })
            .expect("play Forest to trigger Sporemound + Life and Limb loop")
            .into_state();
        game = drive_mandatory_loop_until_settle(game, 96);
        assert_eq!(
            game.outcome(),
            Some(GameOutcome::Draw),
            "CR 104.4b: Sporemound + Life and Limb mandatory growing loop must auto-draw"
        );
    });
}

#[test]
fn cr_104_4b_triple_oblivion_ring_cycling_loop_draws_and_fourth_permanent_breaks_it() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let o_ring = compile_card(
            &vocab,
            "Oblivion Ring",
            Some("{2}{W}"),
            "Enchantment",
            "When Oblivion Ring enters, exile another target nonland permanent.\nWhen Oblivion Ring leaves the battlefield, return the exiled card to the battlefield under its owner's control.",
            None,
        );
        let bears = compile_card(
            &vocab,
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            Some(("2", "2")),
        );

        // Positive control: 3x Oblivion Ring with NO other nonland permanents -> forced cycling draw.
        let mut game = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: o_ring.clone(),
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: o_ring.clone(),
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: o_ring.clone(),
                },
            ],
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::White,
                amount: 6.into(),
            }],
            20,
            Step::PrecombatMain,
        );
        // Cast Ring 2 -> exiles Ring 1 (sole legal target).
        let r2 = find_obj(&game, CardId(2));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: r2,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(mana_pay(vec![(ManaType::White, 3)])),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Ring 2")
            .into_state();
        game = drive_mandatory_loop_until_settle(game, 32);
        assert_eq!(game.outcome(), None, "Ring 2 exiling Ring 1 is finite");

        // Cast Ring 3 -> exiles Ring 2 -> returns Ring 1 -> exiles Ring 3 -> returns Ring 2 -> ...
        let r3 = find_obj(&game, CardId(3));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: r3,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(mana_pay(vec![(ManaType::White, 3)])),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Ring 3 to start 3x Oblivion Ring mandatory cycle")
            .into_state();
        game = drive_mandatory_loop_until_settle(game, 96);
        assert_eq!(
            game.outcome(),
            Some(GameOutcome::Draw),
            "CR 104.4b: Forced 3x Oblivion Ring cycling loop must auto-draw"
        );

        // Negative control: Add Grizzly Bears so Ring 3 has 2 legal targets -> NOT forced -> NO draw!
        let mut neg = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: o_ring.clone(),
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: o_ring.clone(),
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: o_ring,
                },
                SeedCard {
                    card: CardId(4),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: bears,
                },
            ],
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::White,
                amount: 6.into(),
            }],
            20,
            Step::PrecombatMain,
        );
        let nr2 = find_obj(&neg, CardId(2));
        let nr1 = find_obj(&neg, CardId(1));
        let bear_id = find_obj(&neg, CardId(4));
        neg = neg
            .advance(GameInput {
                basis: neg.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: nr2,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(mana_pay(vec![(ManaType::White, 3)])),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Ring 2 (neg)")
            .into_state();
        // Resolve Ring 2 spell -> prompts between Ring 1 and Bears; choose Ring 1.
        neg = resolve_all_simple(neg, 16);
        let dec = neg
            .pending_decision()
            .expect("choose Ring 1 or Bears")
            .clone();
        neg = neg
            .advance(GameInput {
                basis: neg.basis().clone(),
                actor: dec.chooser(),
                command: GameCommand::Reply {
                    decision: dec.id(),
                    choice: DecisionReply::TriggerTarget(TargetRef::Object(nr1)),
                },
            })
            .expect("exile Ring 1")
            .into_state();
        neg = resolve_all_simple(neg, 16);
        // Cast Ring 3 -> prompts between Ring 2 and Bears -> choose Bears to break loop!
        let nr3 = find_obj(&neg, CardId(3));
        neg = neg
            .advance(GameInput {
                basis: neg.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: nr3,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(mana_pay(vec![(ManaType::White, 3)])),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Ring 3 (neg)")
            .into_state();
        neg = resolve_all_simple(neg, 16);
        let dec = neg
            .pending_decision()
            .expect("choose Ring 2 or Bears")
            .clone();
        neg = neg
            .advance(GameInput {
                basis: neg.basis().clone(),
                actor: dec.chooser(),
                command: GameCommand::Reply {
                    decision: dec.id(),
                    choice: DecisionReply::TriggerTarget(TargetRef::Object(bear_id)),
                },
            })
            .expect("choose Bears to terminate cleanly")
            .into_state();
        neg = resolve_all_simple(neg, 16);
        assert_eq!(
            neg.outcome(),
            None,
            "Negative control: With a 4th nonland permanent present, player chooses Bears and game does NOT draw"
        );
    });
}

#[test]
fn cr_104_4b_exquisite_blood_sanguine_bond_platinum_angel_draws_after_zero_life() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let exquisite = compile_card(
            &vocab,
            "Exquisite Blood",
            Some("{4}{B}"),
            "Enchantment",
            "Whenever an opponent loses life, you gain that much life.",
            None,
        );
        let sanguine = compile_card(
            &vocab,
            "Sanguine Bond",
            Some("{3}{B}{B}"),
            "Enchantment",
            "Whenever you gain life, target opponent loses that much life.",
            None,
        );
        let platinum_angel = compile_card(
            &vocab,
            "Platinum Angel",
            Some("{7}"),
            "Artifact Creature — Angel",
            "Flying\nYou can't lose the game and your opponents can't win the game.",
            Some(("4", "4")),
        );
        let bolt = compile_card(
            &vocab,
            "Lightning Bolt",
            Some("{R}"),
            "Instant",
            "Lightning Bolt deals 3 damage to any target.",
            None,
        );
        let mut game = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: exquisite,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: sanguine,
                },
                SeedCard {
                    card: CardId(3),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: platinum_angel,
                },
                SeedCard {
                    card: CardId(4),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: bolt,
                },
            ],
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::Red,
                amount: 1.into(),
            }],
            6,
            Step::PrecombatMain,
        );
        let bolt_id = find_obj(&game, CardId(4));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: bolt_id,
                    target: Some(TargetRef::Player(BOB)),
                    payment: CastingPayment {
                        mana: Some(mana_pay(vec![(ManaType::Red, 1)])),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Bolt to ignite Exquisite + Sanguine vs Platinum Angel")
            .into_state();
        game = drive_mandatory_loop_until_settle(game, 128);
        assert_eq!(
            game.outcome(),
            Some(GameOutcome::Draw),
            "CR 104.4b: Exquisite Blood + Sanguine Bond vs Platinum Angel must auto-draw once Bob is <= 0 life"
        );
        assert!(
            game.execution().life_total(BOB).unwrap() <= &RulesInteger::from(0),
            "Must not draw prematurely while Bob's life is still positive"
        );
    });
}

#[test]
fn cr_104_4b_negative_control_finite_cathars_crusade_trigger_chain_does_not_draw() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let crusade = compile_card(
            &vocab,
            "Cathars' Crusade",
            Some("{3}{W}{W}"),
            "Enchantment",
            "Whenever a creature you control enters, put a +1/+1 counter on each creature you control.",
            None,
        );
        let secure = compile_card(
            &vocab,
            "Secure the Wastes",
            Some("{X}{W}"),
            "Instant",
            "Create X 1/1 white Warrior creature tokens.",
            None,
        );
        let mut game = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: crusade,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: secure,
                },
            ],
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::White,
                amount: 11.into(),
            }],
            20,
            Step::PrecombatMain,
        );
        let secure_id = find_obj(&game, CardId(2));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: secure_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(mana_pay(vec![(ManaType::White, 11)])),
                        chosen_x: Some(10.into()),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Secure the Wastes for X=10")
            .into_state();
        game = drive_mandatory_loop_until_settle(game, 96);
        assert_eq!(
            game.outcome(),
            None,
            "Negative control: 10 finite Cathars' Crusade triggers must NOT false-draw"
        );
        let eval = game.execution().evaluated_characteristics().expect("eval");
        let warriors: Vec<_> = eval
            .objects
            .values()
            .filter(|o| o.zone == ObjectZone::Battlefield && o.is_token)
            .collect();
        assert_eq!(warriors.len(), 10, "All 10 Warrior tokens must exist");
        for w in warriors {
            let pt = w.power_toughness.as_ref().expect("warrior PT");
            assert_eq!(
                pt.derived.power,
                RulesInteger::from(11),
                "Each Warrior must receive all 10 +1/+1 counters (11/11)"
            );
        }
    });
}

#[test]
fn cr_104_4b_negative_control_bounded_life_gain_chain_settles_at_41() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let bounded_enchanter = compile_card(
            &vocab,
            "Bounded Life Chain Test",
            Some("{1}{W}"),
            "Enchantment",
            "Whenever you gain life, if you have 40 or less life, you gain 1 life.",
            None,
        );
        let spark = compile_card(
            &vocab,
            "Gain One Test",
            Some("{W}"),
            "Instant",
            "You gain 1 life.",
            None,
        );
        let mut game = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: bounded_enchanter,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: spark.clone(),
                },
            ],
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::White,
                amount: 1.into(),
            }],
            20,
            Step::PrecombatMain,
        );
        let spark_id = find_obj(&game, CardId(2));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: spark_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::White,
                                amount: 1.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Gain One Test")
            .into_state();
        game = drive_mandatory_loop_until_settle(game, 256);
        assert!(
            game.conclusion().is_none(),
            "Bounded life-gain chain ('if you have 40 or less life') must NOT falsely draw at 28!"
        );
        assert_eq!(
            game.execution().life_total(ALICE),
            Some(&RulesInteger::from(41)),
            "Bounded life-gain chain starting at 20 must settle cleanly at 41 life!"
        );
    });
}

#[test]
fn cr_104_4b_unbounded_lower_threshold_life_gain_loop_draws() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let unbounded_enchanter = compile_card(
            &vocab,
            "Unbounded Lower Threshold Life Loop",
            Some("{1}{W}"),
            "Enchantment",
            "Whenever you gain life, if you have 20 or more life, you gain 1 life.",
            None,
        );
        let spark = compile_card(
            &vocab,
            "Gain One Test",
            Some("{W}"),
            "Instant",
            "You gain 1 life.",
            None,
        );
        let mut game = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: unbounded_enchanter,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: spark.clone(),
                },
            ],
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::White,
                amount: 1.into(),
            }],
            20,
            Step::PrecombatMain,
        );
        let spark_id = find_obj(&game, CardId(2));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: spark_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::White,
                                amount: 1.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Gain One Test")
            .into_state();
        game = drive_mandatory_loop_until_settle(game, 64);
        assert_eq!(
            game.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Draw),
            "CR 104.4b / 733.4: 'if you have 20 or more life, gain 1 life' starting at 20 never terminates and MUST auto-draw!"
        );
    });
}

#[test]
fn cr_104_4b_negative_control_unary_math_floor_half_life_settles_at_42() {
    with_large_stack(|| {
        use spellwake_engine::program::{
            Comparison, Instruction, PlayerStatExpr, ResolutionCondition, UnaryMathOp, ValueExpr,
        };
        use spellwake_engine::toolbox::ConditionExpr;

        let vocab = full_vocab();
        let mut enchanter = compile_card(
            &vocab,
            "Floor Half Life Bounded Chain",
            Some("{1}{W}"),
            "Enchantment",
            "Whenever you gain life, if you have 40 or less life, you gain 1 life.",
            None,
        );
        // Replace the guard condition with `floor(life / 2) <= 20` (UnaryMath::DivConst(2)).
        let half_life_guard = ConditionExpr::Resolution(Box::new(ResolutionCondition {
            left: ValueExpr::UnaryMath {
                expr: Box::new(ValueExpr::PlayerStat(PlayerStatExpr::ControllerLife)),
                op: UnaryMathOp::DivConst {
                    divisor: std::num::NonZeroU16::new(2).unwrap(),
                    round_up: false,
                },
            },
            comparison: Comparison::LessOrEqual,
            right: ValueExpr::Literal(20.into()),
        }));
        let trig = &mut enchanter.triggered[0];
        if trig.condition.intervening_if.is_some() {
            trig.condition.intervening_if = Some(half_life_guard.clone());
        }
        for ins in &mut trig.body.instructions {
            if let Instruction::BranchCondition { condition, .. } = ins {
                **condition = half_life_guard.clone();
            }
        }
        let spark = compile_card(
            &vocab,
            "Gain One Test",
            Some("{W}"),
            "Instant",
            "You gain 1 life.",
            None,
        );
        let mut game = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: enchanter,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: spark.clone(),
                },
            ],
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::White,
                amount: 1.into(),
            }],
            20,
            Step::PrecombatMain,
        );
        let spark_id = find_obj(&game, CardId(2));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: spark_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::White,
                                amount: 1.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Gain One Test")
            .into_state();
        game = drive_mandatory_loop_until_settle(game, 256);
        assert!(
            game.conclusion().is_none(),
            "Bounded UnaryMath chain (`floor(life / 2) <= 20`) must NOT falsely draw at 28!"
        );
        assert_eq!(
            game.execution().life_total(ALICE),
            Some(&RulesInteger::from(42)),
            "Bounded UnaryMath chain (`floor(life / 2) <= 20`) starting at 20 must settle cleanly at 42!"
        );
    });
}

#[test]
fn cr_104_4b_unbounded_if_else_life_gain_loop_draws() {
    with_large_stack(|| {
        use spellwake_engine::program::{
            Comparison, Instruction, PlayerStatExpr, ResolutionCondition, ResolvingPlayer,
            ValueExpr,
        };
        use spellwake_engine::toolbox::{AdjustLifeSpec, ConditionExpr, LifeOp, PlayerSelector};

        let vocab = full_vocab();
        let mut enchanter = compile_card(
            &vocab,
            "Unbounded If Else Life Loop",
            Some("{1}{W}"),
            "Enchantment",
            "Whenever you gain life, you gain 1 life.",
            None,
        );
        // Explicitly construct `if life >= 20 { gain 1 life } else { lose 1 life }` with a Jump
        // separating the `then` and `else` blocks so the unreachable `else` cannot mask detection.
        enchanter.triggered[0].condition.intervening_if = None;
        enchanter.triggered[0].body.instructions = vec![
            Instruction::BranchCondition {
                condition: Box::new(ConditionExpr::Resolution(Box::new(ResolutionCondition {
                    left: ValueExpr::PlayerStat(PlayerStatExpr::ControllerLife),
                    comparison: Comparison::GreaterOrEqual,
                    right: ValueExpr::Literal(20.into()),
                }))),
                destination: 3,
            },
            Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                bind_amount: None,
            })),
            Instruction::Jump { destination: 4 },
            Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                op: LifeOp::Lose(ValueExpr::Literal(1.into())),
                bind_amount: None,
            })),
        ];
        let spark = compile_card(
            &vocab,
            "Gain One Test",
            Some("{W}"),
            "Instant",
            "You gain 1 life.",
            None,
        );
        let mut game = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: enchanter,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: spark.clone(),
                },
            ],
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::White,
                amount: 1.into(),
            }],
            20,
            Step::PrecombatMain,
        );
        let spark_id = find_obj(&game, CardId(2));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: spark_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::White,
                                amount: 1.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Gain One Test")
            .into_state();
        game = drive_mandatory_loop_until_settle(game, 64);
        assert_eq!(
            game.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Draw),
            "CR 104.4b / 733.4: if/else (`life >= 20` then gain 1, else lose 1) starting at 20 never takes the else branch and MUST auto-draw!"
        );
    });
}

#[test]
fn cr_104_4b_unbounded_nested_else_if_life_loop_draws() {
    with_large_stack(|| {
        use spellwake_engine::program::{
            Comparison, Instruction, PlayerStatExpr, ResolutionCondition, ResolvingPlayer,
            ValueExpr,
        };
        use spellwake_engine::toolbox::{AdjustLifeSpec, ConditionExpr, LifeOp, PlayerSelector};

        let vocab = full_vocab();
        let mut enchanter = compile_card(
            &vocab,
            "Unbounded Nested Else-If Life Loop",
            Some("{1}{W}"),
            "Enchantment",
            "Whenever you gain life, you gain 1 life.",
            None,
        );
        // `if life >= 20 { gain 1 } else if life == 10 { lose 1 }`
        // Starting at 20, the `else if life == 10` branch is unreachable and must NOT mask draw.
        enchanter.triggered[0].condition.intervening_if = None;
        enchanter.triggered[0].body.instructions = vec![
            Instruction::BranchCondition {
                condition: Box::new(ConditionExpr::Resolution(Box::new(ResolutionCondition {
                    left: ValueExpr::PlayerStat(PlayerStatExpr::ControllerLife),
                    comparison: Comparison::GreaterOrEqual,
                    right: ValueExpr::Literal(20.into()),
                }))),
                destination: 3,
            },
            Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                bind_amount: None,
            })),
            Instruction::Jump { destination: 5 },
            Instruction::BranchCondition {
                condition: Box::new(ConditionExpr::Resolution(Box::new(ResolutionCondition {
                    left: ValueExpr::PlayerStat(PlayerStatExpr::ControllerLife),
                    comparison: Comparison::Equal,
                    right: ValueExpr::Literal(10.into()),
                }))),
                destination: 5,
            },
            Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                op: LifeOp::Lose(ValueExpr::Literal(1.into())),
                bind_amount: None,
            })),
        ];
        let spark = compile_card(
            &vocab,
            "Gain One Test",
            Some("{W}"),
            "Instant",
            "You gain 1 life.",
            None,
        );
        let mut game = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: enchanter,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: spark.clone(),
                },
            ],
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::White,
                amount: 1.into(),
            }],
            20,
            Step::PrecombatMain,
        );
        let spark_id = find_obj(&game, CardId(2));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: spark_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::White,
                                amount: 1.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Gain One Test")
            .into_state();
        game = drive_mandatory_loop_until_settle(game, 64);
        assert_eq!(
            game.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Draw),
            "CR 104.4b / 733.4: unreachable nested `else if life == 10` must NOT mask unbounded `life >= 20` loop!"
        );
    });
}

#[test]
fn cr_104_4b_conditional_value_expr_unbounded_draws_and_bounded_settles() {
    with_large_stack(|| {
        use spellwake_engine::program::{
            Comparison, Instruction, PlayerStatExpr, ResolutionCondition, ResolvingPlayer,
            ValueExpr,
        };
        use spellwake_engine::toolbox::{AdjustLifeSpec, ConditionExpr, LifeOp, PlayerSelector};

        let vocab = full_vocab();
        let spark = compile_card(
            &vocab,
            "Gain One Test",
            Some("{W}"),
            "Instant",
            "You gain 1 life.",
            None,
        );

        // 1. Unbounded: `if (life >= 20 ? 1 : 0) >= 1 { gain 1 } else { lose 1 }` starting at 20 -> Draw.
        let mut unbounded = compile_card(
            &vocab,
            "Unbounded Conditional Value Loop",
            Some("{1}{W}"),
            "Enchantment",
            "Whenever you gain life, you gain 1 life.",
            None,
        );
        unbounded.triggered[0].condition.intervening_if = None;
        unbounded.triggered[0].body.instructions = vec![
            Instruction::BranchCondition {
                condition: Box::new(ConditionExpr::Resolution(Box::new(ResolutionCondition {
                    left: ValueExpr::Conditional {
                        left: Box::new(ValueExpr::PlayerStat(PlayerStatExpr::ControllerLife)),
                        comparison: Comparison::GreaterOrEqual,
                        right: Box::new(ValueExpr::Literal(20.into())),
                        then_value: Box::new(ValueExpr::Literal(1.into())),
                        else_value: Box::new(ValueExpr::Literal(0.into())),
                    },
                    comparison: Comparison::GreaterOrEqual,
                    right: ValueExpr::Literal(1.into()),
                }))),
                destination: 3,
            },
            Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                bind_amount: None,
            })),
            Instruction::Jump { destination: 4 },
            Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                op: LifeOp::Lose(ValueExpr::Literal(1.into())),
                bind_amount: None,
            })),
        ];
        let mut game = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: unbounded,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: spark.clone(),
                },
            ],
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::White,
                amount: 1.into(),
            }],
            20,
            Step::PrecombatMain,
        );
        let spark_id = find_obj(&game, CardId(2));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: spark_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::White,
                                amount: 1.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Gain One Test")
            .into_state();
        game = drive_mandatory_loop_until_settle(game, 64);
        assert_eq!(
            game.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Draw),
            "CR 104.4b / 733.4: `(life >= 20 ? 1 : 0) >= 1` starting at 20 never flips as life rises and MUST auto-draw!"
        );

        // 2. Bounded negative control: `if (life <= 40 ? 1 : 0) >= 1 { gain 1 }` starting at 20 -> settles at 41.
        let mut bounded = compile_card(
            &vocab,
            "Bounded Conditional Value Chain",
            Some("{1}{W}"),
            "Enchantment",
            "Whenever you gain life, you gain 1 life.",
            None,
        );
        bounded.triggered[0].condition.intervening_if = None;
        bounded.triggered[0].body.instructions = vec![
            Instruction::BranchCondition {
                condition: Box::new(ConditionExpr::Resolution(Box::new(ResolutionCondition {
                    left: ValueExpr::Conditional {
                        left: Box::new(ValueExpr::PlayerStat(PlayerStatExpr::ControllerLife)),
                        comparison: Comparison::LessOrEqual,
                        right: Box::new(ValueExpr::Literal(40.into())),
                        then_value: Box::new(ValueExpr::Literal(1.into())),
                        else_value: Box::new(ValueExpr::Literal(0.into())),
                    },
                    comparison: Comparison::GreaterOrEqual,
                    right: ValueExpr::Literal(1.into()),
                }))),
                destination: 2,
            },
            Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                bind_amount: None,
            })),
        ];
        let mut game2 = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: bounded,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: spark.clone(),
                },
            ],
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::White,
                amount: 1.into(),
            }],
            20,
            Step::PrecombatMain,
        );
        let spark2_id = find_obj(&game2, CardId(2));
        game2 = game2
            .advance(GameInput {
                basis: game2.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: spark2_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::White,
                                amount: 1.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Gain One Test")
            .into_state();
        game2 = drive_mandatory_loop_until_settle(game2, 256);
        assert!(
            game2.conclusion().is_none(),
            "Bounded Conditional ValueExpr (`(life <= 40 ? 1 : 0) >= 1`) must NOT falsely draw!"
        );
        assert_eq!(
            game2.execution().life_total(ALICE),
            Some(&RulesInteger::from(41)),
            "Bounded Conditional ValueExpr starting at 20 must settle cleanly at 41!"
        );
    });
}

#[test]
fn cr_104_4b_negative_control_cursor_bound_branch_and_conditional_settle_at_41() {
    with_large_stack(|| {
        use spellwake_engine::program::{
            Comparison, Instruction, PlayerStatExpr, ResolutionCondition, ResolvingPlayer,
            ValueExpr,
        };
        use spellwake_engine::toolbox::{
            AdjustLifeSpec, BindingId, ConditionExpr, ExecValue, LifeOp, PlayerSelector,
        };

        let vocab = full_vocab();
        let spark = compile_card(
            &vocab,
            "Gain One Test",
            Some("{W}"),
            "Instant",
            "You gain 1 life.",
            None,
        );

        // 1. BindEnv(0, Bool(true)); if BoundBool(0) { if life <= 40 { gain 1 } } -> settles at 41.
        let mut bound_bool_enchanter = compile_card(
            &vocab,
            "Bound Bool Guarded Chain",
            Some("{1}{W}"),
            "Enchantment",
            "Whenever you gain life, you gain 1 life.",
            None,
        );
        bound_bool_enchanter.triggered[0].condition.intervening_if = None;
        bound_bool_enchanter.triggered[0].body.instructions = vec![
            Instruction::BindEnv {
                binding: BindingId(0),
                value: Box::new(ExecValue::Bool(true)),
            },
            Instruction::BranchCondition {
                condition: Box::new(ConditionExpr::BoundBool(BindingId(0))),
                destination: 4,
            },
            Instruction::BranchCondition {
                condition: Box::new(ConditionExpr::Resolution(Box::new(ResolutionCondition {
                    left: ValueExpr::PlayerStat(PlayerStatExpr::ControllerLife),
                    comparison: Comparison::LessOrEqual,
                    right: ValueExpr::Literal(40.into()),
                }))),
                destination: 4,
            },
            Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                bind_amount: None,
            })),
        ];
        let mut game1 = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: bound_bool_enchanter,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: spark.clone(),
                },
            ],
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::White,
                amount: 1.into(),
            }],
            20,
            Step::PrecombatMain,
        );
        let spark1_id = find_obj(&game1, CardId(2));
        game1 = game1
            .advance(GameInput {
                basis: game1.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: spark1_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::White,
                                amount: 1.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Gain One Test")
            .into_state();
        game1 = drive_mandatory_loop_until_settle(game1, 256);
        assert!(
            game1.conclusion().is_none(),
            "Cursor-bound `BoundBool` branch must NOT be pruned as false before resolution!"
        );
        assert_eq!(
            game1.execution().life_total(ALICE),
            Some(&RulesInteger::from(41)),
            "BoundBool-guarded bounded chain starting at 20 must settle cleanly at 41!"
        );

        // 2. BindEnv(0, Int(1)); if (BoundInt(0) >= 1 ? life : 0) <= 40 { gain 1 } -> settles at 41.
        let mut bound_int_enchanter = compile_card(
            &vocab,
            "Bound Int Conditional Chain",
            Some("{1}{W}"),
            "Enchantment",
            "Whenever you gain life, you gain 1 life.",
            None,
        );
        bound_int_enchanter.triggered[0].condition.intervening_if = None;
        bound_int_enchanter.triggered[0].body.instructions = vec![
            Instruction::BindEnv {
                binding: BindingId(0),
                value: Box::new(ExecValue::Int(1.into())),
            },
            Instruction::BranchCondition {
                condition: Box::new(ConditionExpr::Resolution(Box::new(ResolutionCondition {
                    left: ValueExpr::Conditional {
                        left: Box::new(ValueExpr::BoundInt(BindingId(0))),
                        comparison: Comparison::GreaterOrEqual,
                        right: Box::new(ValueExpr::Literal(1.into())),
                        then_value: Box::new(ValueExpr::PlayerStat(PlayerStatExpr::ControllerLife)),
                        else_value: Box::new(ValueExpr::Literal(0.into())),
                    },
                    comparison: Comparison::LessOrEqual,
                    right: ValueExpr::Literal(40.into()),
                }))),
                destination: 3,
            },
            Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                bind_amount: None,
            })),
        ];
        let mut game2 = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: bound_int_enchanter,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: spark.clone(),
                },
            ],
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::White,
                amount: 1.into(),
            }],
            20,
            Step::PrecombatMain,
        );
        let spark2_id = find_obj(&game2, CardId(2));
        game2 = game2
            .advance(GameInput {
                basis: game2.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: spark2_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::White,
                                amount: 1.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Gain One Test")
            .into_state();
        game2 = drive_mandatory_loop_until_settle(game2, 256);
        assert!(
            game2.conclusion().is_none(),
            "Cursor-bound `BoundInt` Conditional must NOT default to 0 before resolution!"
        );
        assert_eq!(
            game2.execution().life_total(ALICE),
            Some(&RulesInteger::from(41)),
            "BoundInt Conditional bounded chain starting at 20 must settle cleanly at 41!"
        );

        // 3. Unbounded positive control: BindEnv(0, Int(1)); if (BoundInt(0) >= 1 ? life : 0) >= 20 { gain 1 } -> Draw.
        let mut bound_int_unbounded = compile_card(
            &vocab,
            "Bound Int Unbounded Loop",
            Some("{1}{W}"),
            "Enchantment",
            "Whenever you gain life, you gain 1 life.",
            None,
        );
        bound_int_unbounded.triggered[0].condition.intervening_if = None;
        bound_int_unbounded.triggered[0].body.instructions = vec![
            Instruction::BindEnv {
                binding: BindingId(0),
                value: Box::new(ExecValue::Int(1.into())),
            },
            Instruction::BranchCondition {
                condition: Box::new(ConditionExpr::Resolution(Box::new(ResolutionCondition {
                    left: ValueExpr::Conditional {
                        left: Box::new(ValueExpr::BoundInt(BindingId(0))),
                        comparison: Comparison::GreaterOrEqual,
                        right: Box::new(ValueExpr::Literal(1.into())),
                        then_value: Box::new(ValueExpr::PlayerStat(PlayerStatExpr::ControllerLife)),
                        else_value: Box::new(ValueExpr::Literal(0.into())),
                    },
                    comparison: Comparison::GreaterOrEqual,
                    right: ValueExpr::Literal(20.into()),
                }))),
                destination: 3,
            },
            Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                bind_amount: None,
            })),
        ];
        let mut game3 = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: bound_int_unbounded,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: spark,
                },
            ],
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::White,
                amount: 1.into(),
            }],
            20,
            Step::PrecombatMain,
        );
        let spark3_id = find_obj(&game3, CardId(2));
        game3 = game3
            .advance(GameInput {
                basis: game3.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: spark3_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::White,
                                amount: 1.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Gain One Test")
            .into_state();
        game3 = drive_mandatory_loop_until_settle(game3, 64);
        assert_eq!(
            game3
                .conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Draw),
            "CR 104.4b / 733.4: BindEnv(Int(1)) + (BoundInt >= 1 ? life : 0) >= 20 starting at 20 MUST auto-draw!"
        );
    });
}

#[test]
fn cr_104_4b_negative_control_post_life_gain_terminal_threshold_triggers_loss() {
    with_large_stack(|| {
        use spellwake_engine::program::{
            Comparison, Instruction, PlayerStatExpr, ResolutionCondition, ResolvingPlayer,
            ValueExpr,
        };
        use spellwake_engine::toolbox::{AdjustLifeSpec, ConditionExpr, LifeOp, PlayerSelector};

        let vocab = full_vocab();
        let mut enchanter = compile_card(
            &vocab,
            "Post-Gain Terminal Threshold Enchanter",
            Some("{1}{W}"),
            "Enchantment",
            "Whenever you gain life, you gain 1 life.",
            None,
        );
        // `gain 1 life; if life >= 40 { lose 100 life }` (terminal branch after AdjustLife).
        // Starting at 20, this MUST NOT falsely draw at 28; it must reach 40, lose 100 life to -60,
        // and conclude as a win for BOB.
        enchanter.triggered[0].condition.intervening_if = None;
        enchanter.triggered[0].body.instructions = vec![
            Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                bind_amount: None,
            })),
            Instruction::BranchCondition {
                condition: Box::new(ConditionExpr::Resolution(Box::new(ResolutionCondition {
                    left: ValueExpr::PlayerStat(PlayerStatExpr::ControllerLife),
                    comparison: Comparison::GreaterOrEqual,
                    right: ValueExpr::Literal(40.into()),
                }))),
                destination: 3,
            },
            Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                op: LifeOp::Lose(ValueExpr::Literal(100.into())),
                bind_amount: None,
            })),
        ];
        let spark = compile_card(
            &vocab,
            "Gain One Test",
            Some("{W}"),
            "Instant",
            "You gain 1 life.",
            None,
        );
        let mut game = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: enchanter,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: spark,
                },
            ],
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::White,
                amount: 1.into(),
            }],
            20,
            Step::PrecombatMain,
        );
        let spark_id = find_obj(&game, CardId(2));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: spark_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::White,
                                amount: 1.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Gain One Test")
            .into_state();
        game = drive_mandatory_loop_until_settle(game, 256);
        assert_eq!(
            game.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Winner(BOB)),
            "Post-AdjustLife terminal threshold (`gain 1; if life >= 40 then lose 100`) must NOT falsely draw at 28; BOB must win!"
        );
        assert_eq!(
            game.execution().life_total(ALICE),
            Some(&RulesInteger::from(-60)),
            "ALICE must reach 40 and lose 100 life to end at -60!"
        );
    });
}

#[test]
fn cr_104_4b_post_life_gain_lower_threshold_draws() {
    with_large_stack(|| {
        use spellwake_engine::program::{
            Comparison, Instruction, PlayerStatExpr, ResolutionCondition, ResolvingPlayer,
            ValueExpr,
        };
        use spellwake_engine::toolbox::{AdjustLifeSpec, ConditionExpr, LifeOp, PlayerSelector};

        let vocab = full_vocab();
        let mut enchanter = compile_card(
            &vocab,
            "Post-Gain Unbounded Lower Threshold",
            Some("{1}{W}"),
            "Enchantment",
            "Whenever you gain life, you gain 1 life.",
            None,
        );
        // `gain 2 life; if life >= 20 { lose 1 life }`: net +1 life per iteration forever,
        // and `life >= 20` remains true forever after the post-mutation check -> MUST auto-draw!
        enchanter.triggered[0].condition.intervening_if = None;
        enchanter.triggered[0].body.instructions = vec![
            Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                op: LifeOp::Gain(ValueExpr::Literal(2.into())),
                bind_amount: None,
            })),
            Instruction::BranchCondition {
                condition: Box::new(ConditionExpr::Resolution(Box::new(ResolutionCondition {
                    left: ValueExpr::PlayerStat(PlayerStatExpr::ControllerLife),
                    comparison: Comparison::GreaterOrEqual,
                    right: ValueExpr::Literal(20.into()),
                }))),
                destination: 3,
            },
            Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                op: LifeOp::Lose(ValueExpr::Literal(1.into())),
                bind_amount: None,
            })),
        ];
        let spark = compile_card(
            &vocab,
            "Gain One Test",
            Some("{W}"),
            "Instant",
            "You gain 1 life.",
            None,
        );
        let mut game = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: enchanter,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: spark,
                },
            ],
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::White,
                amount: 1.into(),
            }],
            20,
            Step::PrecombatMain,
        );
        let spark_id = find_obj(&game, CardId(2));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: spark_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(ManaPayment {
                            spend: vec![ManaSpend {
                                mana_type: ManaType::White,
                                amount: 1.into(),
                            }],
                            from_lots: BTreeMap::new(),
                        }),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Gain One Test")
            .into_state();
        game = drive_mandatory_loop_until_settle(game, 64);
        assert_eq!(
            game.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Draw),
            "CR 104.4b / 733.4: `gain 2; if life >= 20 then lose 1` starting at 20 grows net +1 life forever and MUST auto-draw!"
        );
    });
}

#[test]
fn cr_104_4b_cumulative_life_lost_this_turn_and_half_unit_life_ops() {
    with_large_stack(|| {
        use spellwake_engine::program::{
            Comparison, Instruction, PlayerStatExpr, ResolutionCondition, ResolvingPlayer,
            ValueExpr,
        };
        use spellwake_engine::toolbox::{AdjustLifeSpec, ConditionExpr, LifeOp, PlayerSelector};

        let vocab = full_vocab();
        let spark = compile_card(
            &vocab,
            "Gain One Test",
            Some("{W}"),
            "Instant",
            "You gain 1 life.",
            None,
        );
        let run_trigger = |name: &str, instructions: Vec<Instruction>| {
            let mut enchanter = compile_card(
                &vocab,
                name,
                Some("{1}{W}"),
                "Enchantment",
                "Whenever you gain life, you gain 1 life.",
                None,
            );
            enchanter.triggered[0].condition.intervening_if = None;
            enchanter.triggered[0].body.instructions = instructions;
            let mut game = init_game(
                Arc::clone(&vocab),
                vec![ALICE, BOB],
                ALICE,
                vec![
                    SeedCard {
                        card: CardId(1),
                        owner: ALICE,
                        destination: ObjectDestination::Battlefield { controller: ALICE },
                        program: enchanter,
                    },
                    SeedCard {
                        card: CardId(2),
                        owner: ALICE,
                        destination: ObjectDestination::Hand,
                        program: spark.clone(),
                    },
                ],
                vec![FloatingMana {
                    player: ALICE,
                    mana_type: ManaType::White,
                    amount: 1.into(),
                }],
                20,
                Step::PrecombatMain,
            );
            let spark_id = find_obj(&game, CardId(2));
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: ALICE,
                    command: GameCommand::CastWithResources {
                        spell: spark_id,
                        target: None,
                        payment: CastingPayment {
                            mana: Some(ManaPayment {
                                spend: vec![ManaSpend {
                                    mana_type: ManaType::White,
                                    amount: 1.into(),
                                }],
                                from_lots: BTreeMap::new(),
                            }),
                            ..Default::default()
                        },
                    },
                })
                .expect("cast Gain One Test")
                .into_state();
            drive_mandatory_loop_until_settle(game, 256)
        };

        // 1. Net +1 life (`Gain 2, Lose 1`) with cumulative `life_lost_this_turn >= 12` -> lose 100.
        let g1 = run_trigger(
            "Net Positive Cumulative Life Lost Threshold",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(2.into())),
                    bind_amount: None,
                })),
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Lose(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                Instruction::BranchCondition {
                    condition: Box::new(ConditionExpr::Resolution(Box::new(ResolutionCondition {
                        left: ValueExpr::PlayerStat(PlayerStatExpr::ControllerLifeLostThisTurn),
                        comparison: Comparison::GreaterOrEqual,
                        right: ValueExpr::Literal(12.into()),
                    }))),
                    destination: 4,
                },
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Lose(ValueExpr::Literal(100.into())),
                    bind_amount: None,
                })),
            ],
        );
        assert_eq!(
            g1.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Winner(BOB)),
            "Net +1 loop with `life_lost_this_turn >= 12` lethal threshold must NOT falsely draw!"
        );
        assert_eq!(
            g1.execution().life_total(ALICE),
            Some(&RulesInteger::from(-67)),
            "ALICE must reach 12 life lost this turn (+12 net from 21 = 33, then -100 = -67)!"
        );

        // 2. Zero-net (`Gain 1, Lose 1`) with cumulative `life_lost_this_turn >= 12` -> lose 100.
        let g2 = run_trigger(
            "Zero Net Cumulative Life Lost Threshold",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Lose(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                Instruction::BranchCondition {
                    condition: Box::new(ConditionExpr::Resolution(Box::new(ResolutionCondition {
                        left: ValueExpr::PlayerStat(PlayerStatExpr::ControllerLifeLostThisTurn),
                        comparison: Comparison::GreaterOrEqual,
                        right: ValueExpr::Literal(12.into()),
                    }))),
                    destination: 4,
                },
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Lose(ValueExpr::Literal(100.into())),
                    bind_amount: None,
                })),
            ],
        );
        assert_eq!(
            g2.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Winner(BOB)),
            "Zero-net loop with `life_lost_this_turn >= 12` lethal threshold must NOT falsely draw!"
        );
        assert_eq!(
            g2.execution().life_total(ALICE),
            Some(&RulesInteger::from(-79)),
            "ALICE must reach 12 life lost this turn (21 - 100 = -79)!"
        );

        // 3. Dynamic `LoseHalfUnits(life >= 33 ? 200 : 0)` after `Gain(1)`.
        let g3 = run_trigger(
            "Dynamic Half Unit Life Loss Threshold",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::LoseHalfUnits(ValueExpr::Conditional {
                        left: Box::new(ValueExpr::PlayerStat(PlayerStatExpr::ControllerLife)),
                        comparison: Comparison::GreaterOrEqual,
                        right: Box::new(ValueExpr::Literal(33.into())),
                        then_value: Box::new(ValueExpr::Literal(200.into())),
                        else_value: Box::new(ValueExpr::Literal(0.into())),
                    }),
                    bind_amount: None,
                })),
            ],
        );
        assert_eq!(
            g3.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Winner(BOB)),
            "Dynamic `LoseHalfUnits(life >= 33 ? 200 : 0)` must NOT falsely draw at 29!"
        );
        assert_eq!(
            g3.execution().life_total(ALICE),
            Some(&RulesInteger::from(-67)),
            "ALICE must reach 33 and lose 100 life (200 half-units) to end at -67!"
        );

        // 4. Positive control: unconditional zero-net `Gain 1, Lose 1` loop MUST auto-draw.
        let g4 = run_trigger(
            "Unbounded Zero Net Gain Lose Loop",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Lose(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
            ],
        );
        assert_eq!(
            g4.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Draw),
            "CR 104.4b / 733.4: unconditional zero-net `Gain 1, Lose 1` loop MUST auto-draw!"
        );

        // 5. Mixed-axis `And`: `Gain 1, Lose 1`, lose 100 if `gained >= 13 && lost >= 12` -> Bob wins at -79.
        let g5 = run_trigger(
            "Mixed Axis And Gain And Loss Threshold",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Lose(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                Instruction::BranchCondition {
                    condition: Box::new(ConditionExpr::And(vec![
                        ConditionExpr::Resolution(Box::new(ResolutionCondition {
                            left: ValueExpr::PlayerStat(
                                PlayerStatExpr::ControllerLifeGainedThisTurn,
                            ),
                            comparison: Comparison::GreaterOrEqual,
                            right: ValueExpr::Literal(13.into()),
                        })),
                        ConditionExpr::Resolution(Box::new(ResolutionCondition {
                            left: ValueExpr::PlayerStat(PlayerStatExpr::ControllerLifeLostThisTurn),
                            comparison: Comparison::GreaterOrEqual,
                            right: ValueExpr::Literal(12.into()),
                        })),
                    ])),
                    destination: 4,
                },
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Lose(ValueExpr::Literal(100.into())),
                    bind_amount: None,
                })),
            ],
        );
        assert_eq!(
            g5.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Winner(BOB)),
            "Mixed-axis `And(gained >= 13, lost >= 12)` must NOT falsely draw!"
        );
        assert_eq!(
            g5.execution().life_total(ALICE),
            Some(&RulesInteger::from(-79)),
            "ALICE must reach gained=13 & lost=12 and lose 100 life to -79!"
        );

        // 6. Equivalent negated `Or`: `Not(Or([gained < 13, lost < 12]))` -> Bob wins at -79.
        let g6 = run_trigger(
            "Mixed Axis Negated Or Gain And Loss Threshold",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Lose(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                Instruction::BranchCondition {
                    condition: Box::new(ConditionExpr::Not(Box::new(ConditionExpr::Or(vec![
                        ConditionExpr::Resolution(Box::new(ResolutionCondition {
                            left: ValueExpr::PlayerStat(
                                PlayerStatExpr::ControllerLifeGainedThisTurn,
                            ),
                            comparison: Comparison::Less,
                            right: ValueExpr::Literal(13.into()),
                        })),
                        ConditionExpr::Resolution(Box::new(ResolutionCondition {
                            left: ValueExpr::PlayerStat(PlayerStatExpr::ControllerLifeLostThisTurn),
                            comparison: Comparison::Less,
                            right: ValueExpr::Literal(12.into()),
                        })),
                    ])))),
                    destination: 4,
                },
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Lose(ValueExpr::Literal(100.into())),
                    bind_amount: None,
                })),
            ],
        );
        assert_eq!(
            g6.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Winner(BOB)),
            "Mixed-axis `Not(Or(gained < 13, lost < 12))` must NOT falsely draw!"
        );
        assert_eq!(
            g6.execution().life_total(ALICE),
            Some(&RulesInteger::from(-79)),
            "ALICE must reach gained=13 & lost=12 via negated Or and lose 100 life to -79!"
        );

        // 7. Per-seat positive control: Alice gains/loses 1 while guard watches `OpponentsLifeLostThisTurn >= 12`
        // (Bob never loses life -> guard can NEVER fire -> MUST auto-draw!).
        let g7 = run_trigger(
            "Unreachable Opponent Life Lost Threshold Loop",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Lose(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                Instruction::BranchCondition {
                    condition: Box::new(ConditionExpr::Resolution(Box::new(ResolutionCondition {
                        left: ValueExpr::PlayerStat(PlayerStatExpr::OpponentsLifeLostThisTurn),
                        comparison: Comparison::GreaterOrEqual,
                        right: ValueExpr::Literal(12.into()),
                    }))),
                    destination: 4,
                },
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Lose(ValueExpr::Literal(100.into())),
                    bind_amount: None,
                })),
            ],
        );
        assert_eq!(
            g7.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Draw),
            "CR 104.4b / 733.4: `OpponentsLifeLostThisTurn >= 12` while only controller loses life can NEVER fire and MUST auto-draw!"
        );

        // 8. Empty participant filter (`StonedPlayers` with no stoned players) -> constant 0 -> MUST auto-draw!
        let g8 = run_trigger(
            "Unreachable StonedPlayers Life Lost Threshold Loop",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Lose(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                Instruction::BranchCondition {
                    condition: Box::new(ConditionExpr::Resolution(Box::new(ResolutionCondition {
                        left: ValueExpr::TurnEvent(Box::new(
                            spellwake_engine::program::TurnEventQuery {
                                metric: spellwake_engine::program::TurnEventMetric::LifeLost,
                                players: spellwake_engine::program::AffectedPlayers::StonedPlayers,
                                aggregate: spellwake_engine::program::TurnEventAggregate::Sum,
                            },
                        )),
                        comparison: Comparison::GreaterOrEqual,
                        right: ValueExpr::Literal(12.into()),
                    }))),
                    destination: 4,
                },
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Lose(ValueExpr::Literal(100.into())),
                    bind_amount: None,
                })),
            ],
        );
        assert_eq!(
            g8.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Draw),
            "CR 104.4b / 733.4: `TurnEvent(LifeLost, StonedPlayers, Sum) >= 12` with no stoned players stays 0 and MUST auto-draw!"
        );

        // 9. `TurnEventAggregate::Min` across all players while Bob loses 0 -> min stays 0 -> MUST auto-draw!
        let g9 = run_trigger(
            "Unreachable Min Life Lost Across Players Threshold Loop",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Lose(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                Instruction::BranchCondition {
                    condition: Box::new(ConditionExpr::Resolution(Box::new(ResolutionCondition {
                        left: ValueExpr::TurnEvent(Box::new(
                            spellwake_engine::program::TurnEventQuery {
                                metric: spellwake_engine::program::TurnEventMetric::LifeLost,
                                players: spellwake_engine::program::AffectedPlayers::EachPlayer,
                                aggregate: spellwake_engine::program::TurnEventAggregate::Min,
                            },
                        )),
                        comparison: Comparison::GreaterOrEqual,
                        right: ValueExpr::Literal(12.into()),
                    }))),
                    destination: 4,
                },
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Lose(ValueExpr::Literal(100.into())),
                    bind_amount: None,
                })),
            ],
        );
        assert_eq!(
            g9.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Draw),
            "CR 104.4b / 733.4: `TurnEvent(LifeLost, EachPlayer, Min) >= 12` while Bob loses 0 stays 0 and MUST auto-draw!"
        );

        // 10. Arithmetic cancellation (`ControllerLifeGainedThisTurn - ControllerLifeLostThisTurn` stays 1) -> MUST auto-draw!
        let g10 = run_trigger(
            "Unreachable Cancelled Life Difference Threshold Loop",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Lose(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                Instruction::BranchCondition {
                    condition: Box::new(ConditionExpr::Resolution(Box::new(ResolutionCondition {
                        left: ValueExpr::Sub(
                            Box::new(ValueExpr::PlayerStat(
                                PlayerStatExpr::ControllerLifeGainedThisTurn,
                            )),
                            Box::new(ValueExpr::PlayerStat(
                                PlayerStatExpr::ControllerLifeLostThisTurn,
                            )),
                        ),
                        comparison: Comparison::GreaterOrEqual,
                        right: ValueExpr::Literal(12.into()),
                    }))),
                    destination: 4,
                },
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Lose(ValueExpr::Literal(100.into())),
                    bind_amount: None,
                })),
            ],
        );
        assert_eq!(
            g10.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Draw),
            "CR 104.4b / 733.4: `ControllerLifeGainedThisTurn - ControllerLifeLostThisTurn >= 12` cancels to constant 1 and MUST auto-draw!"
        );

        let n_lost = || ValueExpr::PlayerStat(PlayerStatExpr::ControllerLifeLostThisTurn);
        let div12 = |expr: ValueExpr| ValueExpr::UnaryMath {
            expr: Box::new(expr),
            op: spellwake_engine::program::UnaryMathOp::DivConst {
                divisor: std::num::NonZeroU16::new(12).unwrap(),
                round_up: false,
            },
        };
        let gain_lose_guard_lose100 = |cond: ConditionExpr| {
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Lose(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                Instruction::BranchCondition {
                    condition: Box::new(cond),
                    destination: 4,
                },
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Lose(ValueExpr::Literal(100.into())),
                    bind_amount: None,
                })),
            ]
        };

        // 11. Nonlinear rounding boundary: `floor(n/12) > floor((n-1)/12)` -> Bob wins at n=12!
        let g11 = run_trigger(
            "Nonlinear Floor Boundary Step Threshold",
            gain_lose_guard_lose100(ConditionExpr::Resolution(Box::new(ResolutionCondition {
                left: div12(n_lost()),
                comparison: Comparison::Greater,
                right: div12(ValueExpr::Sub(
                    Box::new(n_lost()),
                    Box::new(ValueExpr::Literal(1.into())),
                )),
            }))),
        );
        assert_eq!(
            g11.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Winner(BOB)),
            "`floor(n/12) > floor((n-1)/12)` must NOT falsely draw!"
        );

        // 12. Nonlinear nested division: `floor(n/12) + 1 >= 2` -> Bob wins at n=12!
        let g12 = run_trigger(
            "Nonlinear Floor Plus One Threshold",
            gain_lose_guard_lose100(ConditionExpr::Resolution(Box::new(ResolutionCondition {
                left: ValueExpr::Add(
                    Box::new(div12(n_lost())),
                    Box::new(ValueExpr::Literal(1.into())),
                ),
                comparison: Comparison::GreaterOrEqual,
                right: ValueExpr::Literal(2.into()),
            }))),
        );
        assert_eq!(
            g12.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Winner(BOB)),
            "`floor(n/12) + 1 >= 2` must NOT falsely draw!"
        );

        // 13. Nonlinear quadratic: `n^2 >= 12 * n` -> Bob wins at n=12!
        let g13 = run_trigger(
            "Nonlinear Quadratic Threshold",
            gain_lose_guard_lose100(ConditionExpr::Resolution(Box::new(ResolutionCondition {
                left: ValueExpr::Mul(Box::new(n_lost()), Box::new(n_lost())),
                comparison: Comparison::GreaterOrEqual,
                right: ValueExpr::Mul(Box::new(ValueExpr::Literal(12.into())), Box::new(n_lost())),
            }))),
        );
        assert_eq!(
            g13.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Winner(BOB)),
            "`n^2 >= 12 * n` must NOT falsely draw!"
        );

        // 14. Dynamic plateau life loss: `Gain(1), Lose(100 * floor(gained/12))` -> Bob wins!
        let g14 = run_trigger(
            "Nonlinear Plateau Life Loss Op",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Lose(ValueExpr::Mul(
                        Box::new(ValueExpr::Literal(100.into())),
                        Box::new(div12(ValueExpr::PlayerStat(
                            PlayerStatExpr::ControllerLifeGainedThisTurn,
                        ))),
                    )),
                    bind_amount: None,
                })),
            ],
        );
        assert_eq!(
            g14.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Winner(BOB)),
            "`Gain(1), Lose(100 * floor(gained/12))` must NOT falsely draw!"
        );

        // 15. `IsPrime(2, n - 12)` flips when `n - 12 == 0` -> Bob wins at n=12!
        let g15 = run_trigger(
            "IsPrime RHS Polarity Flip Threshold",
            gain_lose_guard_lose100(ConditionExpr::Resolution(Box::new(ResolutionCondition {
                left: ValueExpr::Literal(2.into()),
                comparison: Comparison::IsPrime,
                right: ValueExpr::Sub(Box::new(n_lost()), Box::new(ValueExpr::Literal(12.into()))),
            }))),
        );
        assert_eq!(
            g15.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Winner(BOB)),
            "`IsPrime(2, n - 12)` flips when `n == 12` and must NOT falsely draw!"
        );

        // 16. Perpetual growth via `Set(ControllerLife + 1)` -> MUST auto-draw!
        let g16 = run_trigger(
            "Unbounded Set Life Plus One Loop",
            vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                op: LifeOp::Set(ValueExpr::Add(
                    Box::new(ValueExpr::PlayerStat(PlayerStatExpr::ControllerLife)),
                    Box::new(ValueExpr::Literal(1.into())),
                )),
                bind_amount: None,
            }))],
        );
        assert_eq!(
            g16.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Draw),
            "CR 104.4b / 733.4: perpetual `Set(ControllerLife + 1)` MUST auto-draw!"
        );

        // 17. Composite progression `IsPrime(4 * n, 0)` is provably never prime -> MUST auto-draw!
        let g17 = run_trigger(
            "Unbounded Composite IsPrime 4n Loop",
            gain_lose_guard_lose100(ConditionExpr::Resolution(Box::new(ResolutionCondition {
                left: ValueExpr::Mul(Box::new(ValueExpr::Literal(4.into())), Box::new(n_lost())),
                comparison: Comparison::IsPrime,
                right: ValueExpr::Literal(0.into()),
            }))),
        );
        assert_eq!(
            g17.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Draw),
            "CR 104.4b / 733.4: `IsPrime(4 * n, 0)` is always composite and MUST auto-draw!"
        );

        // 18. Boolean guard identity: `And(n != 1, ..., n != 12)` changes WHICH conjunct is false
        // on every repetition (index 0, 1, ..., 11) -> Bob wins at n=13!
        let g18 = run_trigger(
            "Boolean Guard Identity Distinct False Conjuncts",
            gain_lose_guard_lose100(ConditionExpr::And(
                (1..=12)
                    .map(|k| {
                        ConditionExpr::Resolution(Box::new(ResolutionCondition {
                            left: n_lost(),
                            comparison: Comparison::NotEqual,
                            right: ValueExpr::Literal(k.into()),
                        }))
                    })
                    .collect(),
            )),
        );
        assert_eq!(
            g18.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Winner(BOB)),
            "`And(n != 1, ..., n != 12)` must preserve conjunct index identity and NOT falsely draw!"
        );

        // 19. Aggregate plateau: `TurnEvent(LifeLost, EachPlayer, CountAtLeast(12)) >= 1` stays 0
        // until n=12 -> Bob wins!
        let g19 = run_trigger(
            "Aggregate CountAtLeast Plateau Threshold",
            gain_lose_guard_lose100(ConditionExpr::Resolution(Box::new(ResolutionCondition {
                left: ValueExpr::TurnEvent(Box::new(spellwake_engine::program::TurnEventQuery {
                    metric: spellwake_engine::program::TurnEventMetric::LifeLost,
                    players: spellwake_engine::program::AffectedPlayers::EachPlayer,
                    aggregate: spellwake_engine::program::TurnEventAggregate::CountAtLeast(12),
                })),
                comparison: Comparison::GreaterOrEqual,
                right: ValueExpr::Literal(1.into()),
            }))),
        );
        assert_eq!(
            g19.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Winner(BOB)),
            "`TurnEvent(LifeLost, EachPlayer, CountAtLeast(12)) >= 1` must NOT falsely draw during plateau!"
        );

        // 20. Filtered AdjustLife recipient: `Gain 1`, then `Lose 100` for `Filtered(Controller, life >= 33)` -> Bob wins!
        let g20 = run_trigger(
            "Filtered AdjustLife Recipient Threshold",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Filtered {
                        base: Box::new(PlayerSelector::Resolving(ResolvingPlayer::Controller)),
                        condition: Box::new(ConditionExpr::Resolution(Box::new(
                            ResolutionCondition {
                                left: ValueExpr::PlayerStat(PlayerStatExpr::ControllerLife),
                                comparison: Comparison::GreaterOrEqual,
                                right: ValueExpr::Literal(33.into()),
                            },
                        ))),
                    },
                    op: LifeOp::Lose(ValueExpr::Literal(100.into())),
                    bind_amount: None,
                })),
            ],
        );
        assert_eq!(
            g20.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Winner(BOB)),
            "Filtered AdjustLife recipient (`life >= 33`) must NOT falsely draw at 29!"
        );

        // 21. Filtered PlayerCount threshold: `Gain 1`, lose 100 when `PlayerCount(Filtered(EachPlayer, life >= 33)) >= 1` -> Bob wins!
        let g21 = run_trigger(
            "Filtered PlayerCount Threshold",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                Instruction::BranchCondition {
                    condition: Box::new(ConditionExpr::PlayerCount {
                        selector: Box::new(PlayerSelector::Filtered {
                            base: Box::new(PlayerSelector::Group(
                                spellwake_engine::program::AffectedPlayers::EachPlayer,
                            )),
                            condition: Box::new(ConditionExpr::Resolution(Box::new(
                                ResolutionCondition {
                                    left: ValueExpr::PlayerStat(PlayerStatExpr::PlayerLife(
                                        ResolvingPlayer::LoopPlayer,
                                    )),
                                    comparison: Comparison::GreaterOrEqual,
                                    right: ValueExpr::Literal(33.into()),
                                },
                            ))),
                        }),
                        op: Comparison::GreaterOrEqual,
                        count: 1,
                    }),
                    destination: 3,
                },
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Lose(ValueExpr::Literal(100.into())),
                    bind_amount: None,
                })),
            ],
        );
        assert_eq!(
            g21.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Winner(BOB)),
            "Filtered `PlayerCount(life >= 33) >= 1` must NOT falsely draw!"
        );

        // 22. Crossing affine `Set` targets: `k = AliceLife - 21; Set Bob 20 + 12k; Set Bob 32 + 11k;
        // if OpponentsLifeLostThisTurn > 0 { Lose Alice 100 }` -> Bob wins at repetition 13!
        let k_expr = || {
            ValueExpr::Sub(
                Box::new(ValueExpr::PlayerStat(PlayerStatExpr::ControllerLife)),
                Box::new(ValueExpr::Literal(21.into())),
            )
        };
        let g22 = run_trigger(
            "Crossing Affine Set Targets Trigger Opponent Life Loss",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Group(
                        spellwake_engine::program::AffectedPlayers::EachOpponent,
                    ),
                    op: LifeOp::Set(ValueExpr::Add(
                        Box::new(ValueExpr::Literal(20.into())),
                        Box::new(ValueExpr::Mul(
                            Box::new(ValueExpr::Literal(12.into())),
                            Box::new(k_expr()),
                        )),
                    )),
                    bind_amount: None,
                })),
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Group(
                        spellwake_engine::program::AffectedPlayers::EachOpponent,
                    ),
                    op: LifeOp::Set(ValueExpr::Add(
                        Box::new(ValueExpr::Literal(32.into())),
                        Box::new(ValueExpr::Mul(
                            Box::new(ValueExpr::Literal(11.into())),
                            Box::new(k_expr()),
                        )),
                    )),
                    bind_amount: None,
                })),
                Instruction::BranchCondition {
                    condition: Box::new(ConditionExpr::Resolution(Box::new(ResolutionCondition {
                        left: ValueExpr::PlayerStat(PlayerStatExpr::OpponentsLifeLostThisTurn),
                        comparison: Comparison::Greater,
                        right: ValueExpr::Literal(0.into()),
                    }))),
                    destination: 5,
                },
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Lose(ValueExpr::Literal(100.into())),
                    bind_amount: None,
                })),
            ],
        );
        assert_eq!(
            g22.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Winner(BOB)),
            "Crossing affine `Set` targets (`20 + 12k` vs `32 + 11k`) must NOT falsely draw!"
        );

        // 23. Negative-`last` composite progression: `IsPrime(4 * (n - 1000), 0)` is provably always
        // composite -> MUST auto-draw!
        let g23 = run_trigger(
            "Unbounded Negative Last Composite IsPrime 4(n-1000) Loop",
            gain_lose_guard_lose100(ConditionExpr::Resolution(Box::new(ResolutionCondition {
                left: ValueExpr::Mul(
                    Box::new(ValueExpr::Literal(4.into())),
                    Box::new(ValueExpr::Sub(
                        Box::new(n_lost()),
                        Box::new(ValueExpr::Literal(1000.into())),
                    )),
                ),
                comparison: Comparison::IsPrime,
                right: ValueExpr::Literal(0.into()),
            }))),
        );
        assert_eq!(
            g23.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Draw),
            "CR 104.4b / 733.4: `IsPrime(4 * (n - 1000), 0)` is always nonprime and MUST auto-draw!"
        );

        let filtered_alice_33 = || PlayerSelector::Filtered {
            base: Box::new(PlayerSelector::Resolving(ResolvingPlayer::Controller)),
            condition: Box::new(ConditionExpr::Resolution(Box::new(ResolutionCondition {
                left: ValueExpr::PlayerStat(PlayerStatExpr::ControllerLife),
                comparison: Comparison::GreaterOrEqual,
                right: ValueExpr::Literal(33.into()),
            }))),
        };

        // 24. Wrapped selector traversal: `TeamMembersOf(Filtered(Controller, life >= 33))` -> Bob wins!
        let g24 = run_trigger(
            "TeamMembersOf Wrapped Filtered Selector Threshold",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::TeamMembersOf {
                        base: Box::new(filtered_alice_33()),
                        include_self: true,
                    },
                    op: LifeOp::Lose(ValueExpr::Literal(100.into())),
                    bind_amount: None,
                })),
            ],
        );
        assert_eq!(
            g24.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Winner(BOB)),
            "`TeamMembersOf(Filtered(Controller, life >= 33))` must NOT falsely draw!"
        );

        // 25. Wrapped selector traversal: `WithoutBound(Filtered(Controller, life >= 33))` -> Bob wins!
        let g25 = run_trigger(
            "WithoutBound Wrapped Filtered Selector Threshold",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::WithoutBound {
                        base: Box::new(filtered_alice_33()),
                        exclude: spellwake_engine::toolbox::BindingId(99),
                    },
                    op: LifeOp::Lose(ValueExpr::Literal(100.into())),
                    bind_amount: None,
                })),
            ],
        );
        assert_eq!(
            g25.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Winner(BOB)),
            "`WithoutBound(Filtered(Controller, life >= 33))` must NOT falsely draw!"
        );

        // 26. Secondary selector on `ExchangeTotals.other`: filtered on Alice reaching 33 -> Bob wins!
        let g26 = run_trigger(
            "Filtered ExchangeTotals Secondary Selector Threshold",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Group(
                        spellwake_engine::program::AffectedPlayers::EachOpponent,
                    ),
                    op: LifeOp::ExchangeTotals {
                        other: Box::new(filtered_alice_33()),
                    },
                    bind_amount: None,
                })),
                Instruction::BranchCondition {
                    condition: Box::new(ConditionExpr::Resolution(Box::new(ResolutionCondition {
                        left: ValueExpr::PlayerStat(PlayerStatExpr::OpponentStatThisTurn(
                            spellwake_engine::program::OpponentTurnStat::GainedLife,
                        )),
                        comparison: Comparison::Greater,
                        right: ValueExpr::Literal(0.into()),
                    }))),
                    destination: 4,
                },
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Lose(ValueExpr::Literal(100.into())),
                    bind_amount: None,
                })),
            ],
        );
        assert_eq!(
            g26.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Winner(BOB)),
            "Filtered `ExchangeTotals.other` (`life >= 33`) must NOT falsely draw!"
        );

        // 27. Secondary selector on `Drain.gain_to`: filtered on Alice reaching 33 -> Bob wins!
        let g27 = run_trigger(
            "Filtered Drain GainTo Secondary Selector Threshold",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(2.into())),
                    bind_amount: None,
                })),
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Drain {
                        amount: ValueExpr::Literal(1.into()),
                        gain_to: PlayerSelector::Filtered {
                            base: Box::new(PlayerSelector::Group(
                                spellwake_engine::program::AffectedPlayers::EachOpponent,
                            )),
                            condition: Box::new(ConditionExpr::Resolution(Box::new(
                                ResolutionCondition {
                                    left: ValueExpr::PlayerStat(PlayerStatExpr::ControllerLife),
                                    comparison: Comparison::GreaterOrEqual,
                                    right: ValueExpr::Literal(33.into()),
                                },
                            ))),
                        },
                        per_loss: false,
                    },
                    bind_amount: None,
                })),
                Instruction::BranchCondition {
                    condition: Box::new(ConditionExpr::Resolution(Box::new(ResolutionCondition {
                        left: ValueExpr::PlayerStat(PlayerStatExpr::OpponentStatThisTurn(
                            spellwake_engine::program::OpponentTurnStat::GainedLife,
                        )),
                        comparison: Comparison::Greater,
                        right: ValueExpr::Literal(0.into()),
                    }))),
                    destination: 4,
                },
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Lose(ValueExpr::Literal(100.into())),
                    bind_amount: None,
                })),
            ],
        );
        assert_eq!(
            g27.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Winner(BOB)),
            "Filtered `Drain.gain_to` (`life >= 33`) must NOT falsely draw!"
        );

        // 28. `Pay` life boundary: `Gain 1, Pay(33)` activates at 33 life -> Alice pays 33 to 0 -> Bob wins!
        let g28 = run_trigger(
            "Pay Life Activation Boundary At 33",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Pay(ValueExpr::Literal(33.into())),
                    bind_amount: None,
                })),
            ],
        );
        assert_eq!(
            g28.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Winner(BOB)),
            "`Gain 1, Pay(33)` must activate at 33 life and NOT falsely draw at 29!"
        );

        // 29. `Gain` non-positive boundary: `Gain 1`, then `Gain(AliceLife - 32)` for Bob + lethal check -> Bob wins!
        let g29 = run_trigger(
            "Gain NonPositive Zero Crossing Boundary",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Group(
                        spellwake_engine::program::AffectedPlayers::EachOpponent,
                    ),
                    op: LifeOp::Gain(ValueExpr::Sub(
                        Box::new(ValueExpr::PlayerStat(PlayerStatExpr::ControllerLife)),
                        Box::new(ValueExpr::Literal(32.into())),
                    )),
                    bind_amount: None,
                })),
                Instruction::BranchCondition {
                    condition: Box::new(ConditionExpr::Resolution(Box::new(ResolutionCondition {
                        left: ValueExpr::PlayerStat(PlayerStatExpr::OpponentStatThisTurn(
                            spellwake_engine::program::OpponentTurnStat::GainedLife,
                        )),
                        comparison: Comparison::Greater,
                        right: ValueExpr::Literal(0.into()),
                    }))),
                    destination: 4,
                },
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Lose(ValueExpr::Literal(100.into())),
                    bind_amount: None,
                })),
            ],
        );
        assert_eq!(
            g29.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Winner(BOB)),
            "`Gain(AliceLife - 32)` for Bob must activate at 33 life and NOT falsely draw at 29!"
        );

        let filtered_battlefield_query = || {
            spellwake_engine::toolbox::ObjectQuery::zone(
                spellwake_engine::toolbox::QueryZone::BattlefieldControlledBy(Box::new(
                    filtered_alice_33(),
                )),
                spellwake_engine::program::ObjectFilter::any(),
            )
        };

        // 30. Nested `ControllersOf(BattlefieldControlledBy(Filtered(Controller, life >= 33)))` -> Bob wins!
        let g30 = run_trigger(
            "ControllersOf Nested Filtered Battlefield Query Threshold",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::ControllersOf(Box::new(filtered_battlefield_query())),
                    op: LifeOp::Lose(ValueExpr::Literal(100.into())),
                    bind_amount: None,
                })),
            ],
        );
        assert_eq!(
            g30.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Winner(BOB)),
            "`ControllersOf(BattlefieldControlledBy(Filtered(Controller, life >= 33)))` must NOT falsely draw at 29!"
        );

        // 31. Nested `OwnersOf(BattlefieldControlledBy(Filtered(Controller, life >= 33)))` -> Bob wins!
        let g31 = run_trigger(
            "OwnersOf Nested Filtered Battlefield Query Threshold",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::OwnersOf(Box::new(filtered_battlefield_query())),
                    op: LifeOp::Lose(ValueExpr::Literal(100.into())),
                    bind_amount: None,
                })),
            ],
        );
        assert_eq!(
            g31.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Winner(BOB)),
            "`OwnersOf(BattlefieldControlledBy(Filtered(Controller, life >= 33)))` must NOT falsely draw at 29!"
        );

        // 32. Dynamic query-backed value expression: `Lose(100 * QueryCount(BattlefieldControlledBy(Filtered(life >= 33))))` -> Bob wins!
        let g32 = run_trigger(
            "QueryCount Backed Filtered Battlefield Lose Threshold",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Lose(ValueExpr::Mul(
                        Box::new(ValueExpr::Literal(100.into())),
                        Box::new(ValueExpr::QueryCount(
                            Box::new(filtered_battlefield_query()),
                        )),
                    )),
                    bind_amount: None,
                })),
            ],
        );
        assert_eq!(
            g32.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Winner(BOB)),
            "`Lose(100 * QueryCount(BattlefieldControlledBy(Filtered(life >= 33))))` must NOT falsely draw at 29!"
        );

        let make_deal_damage =
            |source: spellwake_engine::toolbox::DamageSourceQuery,
             recipients: spellwake_engine::toolbox::DamageTargetQuery,
             amount: spellwake_engine::program::DamageAmountSpec| {
                Instruction::DealDamage(Box::new(spellwake_engine::toolbox::DealDamageSpec {
                    source,
                    recipients,
                    amount,
                    exile_if_dies: Default::default(),
                }))
            };

        // 33. `ExcessToController` wrapping filtered player recipient -> Bob wins at 33!
        let g33 = run_trigger(
            "ExcessToController Wrapped Filtered Damage Recipient Threshold",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                make_deal_damage(
                    spellwake_engine::toolbox::DamageSourceQuery::EntrySource,
                    spellwake_engine::toolbox::DamageTargetQuery::ExcessToController {
                        inner: Box::new(spellwake_engine::toolbox::DamageTargetQuery::Players(
                            filtered_alice_33(),
                        )),
                        require_trample: false,
                        excess_rider: None,
                    },
                    spellwake_engine::program::DamageAmountSpec::Expr(ValueExpr::Literal(
                        100.into(),
                    )),
                ),
            ],
        );
        assert_eq!(
            g33.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Winner(BOB)),
            "`ExcessToController(Players(Filtered(life >= 33)))` must NOT falsely draw at 29!"
        );

        // 34. `DamageSourceQuery::Objects` with filtered battlefield source -> Bob wins at 33!
        let g34 = run_trigger(
            "DamageSourceQuery Objects Filtered Source Threshold",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                make_deal_damage(
                    spellwake_engine::toolbox::DamageSourceQuery::Objects(
                        filtered_battlefield_query(),
                    ),
                    spellwake_engine::toolbox::DamageTargetQuery::Players(
                        PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    ),
                    spellwake_engine::program::DamageAmountSpec::Expr(ValueExpr::Literal(
                        100.into(),
                    )),
                ),
            ],
        );
        assert_eq!(
            g34.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Winner(BOB)),
            "`DamageSourceQuery::Objects(BattlefieldControlledBy(Filtered(life >= 33)))` must NOT falsely draw at 29!"
        );

        let run_creature_trigger = |name: &str, instructions: Vec<Instruction>| {
            let mut creature = compile_card(
                &vocab,
                name,
                Some("{1}{W}"),
                "Creature — Human",
                "Whenever you gain life, you gain 1 life.",
                Some(("1", "1")),
            );
            creature.triggered[0].condition.intervening_if = None;
            creature.triggered[0].body.instructions = instructions;
            let mut game = init_game(
                Arc::clone(&vocab),
                vec![ALICE, BOB],
                ALICE,
                vec![
                    SeedCard {
                        card: CardId(1),
                        owner: ALICE,
                        destination: ObjectDestination::Battlefield { controller: ALICE },
                        program: creature,
                    },
                    SeedCard {
                        card: CardId(2),
                        owner: ALICE,
                        destination: ObjectDestination::Hand,
                        program: spark.clone(),
                    },
                ],
                vec![FloatingMana {
                    player: ALICE,
                    mana_type: ManaType::White,
                    amount: 1.into(),
                }],
                20,
                Step::PrecombatMain,
            );
            let spark_id = find_obj(&game, CardId(2));
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: ALICE,
                    command: GameCommand::CastWithResources {
                        spell: spark_id,
                        target: None,
                        payment: CastingPayment {
                            mana: Some(ManaPayment {
                                spend: vec![ManaSpend {
                                    mana_type: ManaType::White,
                                    amount: 1.into(),
                                }],
                                from_lots: BTreeMap::new(),
                            }),
                            ..Default::default()
                        },
                    },
                })
                .expect("cast Gain One Test")
                .into_state();
            drive_mandatory_loop_until_settle(game, 256)
        };

        // 35a. `DividedEvenly` with filtered `objects` (no extra BranchCondition) kills the 1/1
        // source creature at 33 life and settles cleanly (does NOT falsely draw at 29)!
        let g35a = run_creature_trigger(
            "DividedEvenly Filtered Objects Threshold",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                make_deal_damage(
                    spellwake_engine::toolbox::DamageSourceQuery::EntrySource,
                    spellwake_engine::toolbox::DamageTargetQuery::DividedEvenly {
                        objects: Box::new(filtered_battlefield_query()),
                        total: Box::new(ValueExpr::Literal(1.into())),
                    },
                    spellwake_engine::program::DamageAmountSpec::Expr(ValueExpr::Literal(0.into())),
                ),
            ],
        );
        assert_eq!(
            g35a.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            None,
            "`DividedEvenly` with filtered `objects` must settle normally and NOT falsely draw at 29!"
        );
        assert_eq!(
            g35a.execution().life_total(ALICE),
            Some(&RulesInteger::from(34)),
            "`DividedEvenly.objects` must kill the 1/1 at 33 and settle at 34 life!"
        );

        // 35b. `DividedEvenly` with rising `total = AliceLife - 32` (no extra BranchCondition)
        // kills the 1/1 source creature at 33 life and settles cleanly at 34 life!
        let g35b = run_creature_trigger(
            "DividedEvenly Rising Total Threshold",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                make_deal_damage(
                    spellwake_engine::toolbox::DamageSourceQuery::EntrySource,
                    spellwake_engine::toolbox::DamageTargetQuery::DividedEvenly {
                        objects: Box::new(spellwake_engine::toolbox::ObjectQuery::Source),
                        total: Box::new(ValueExpr::Sub(
                            Box::new(ValueExpr::PlayerStat(PlayerStatExpr::ControllerLife)),
                            Box::new(ValueExpr::Literal(32.into())),
                        )),
                    },
                    spellwake_engine::program::DamageAmountSpec::Expr(ValueExpr::Literal(0.into())),
                ),
            ],
        );
        assert_eq!(
            g35b.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            None,
            "`DividedEvenly` with rising `total` must settle normally and NOT falsely draw at 29!"
        );
        assert_eq!(
            g35b.execution().life_total(ALICE),
            Some(&RulesInteger::from(34)),
            "`DividedEvenly.total` must kill the 1/1 at 33 and settle at 34 life!"
        );

        // 36. Saturated dynamic `Take` count: `Take(Source, count = AliceLife)` saturates at 1
        // immediately (`21..28 >= 1`), so a mandatory gain loop MUST auto-draw!
        let g36 = run_trigger(
            "Saturated Dynamic Take Count Mandatory Gain Loop",
            vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                op: LifeOp::Gain(ValueExpr::QueryCount(Box::new(
                    spellwake_engine::toolbox::ObjectQuery::Take {
                        source: Box::new(spellwake_engine::toolbox::ObjectQuery::Source),
                        count: Box::new(ValueExpr::PlayerStat(PlayerStatExpr::ControllerLife)),
                    },
                ))),
                bind_amount: None,
            }))],
        );
        assert_eq!(
            g36.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Draw),
            "CR 104.4b / 733.4: saturated `Take(Source, count = AliceLife)` MUST auto-draw!"
        );

        // 37. `ConditionExpr::TurnDamageSources` cumulative `min_damage` threshold: Gain 2, deal 1
        // to Alice, then deal 100 once the source has dealt 12 damage -> Bob wins at -67 life!
        let g37 = run_trigger(
            "TurnDamageSources Cumulative MinDamage Threshold",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(2.into())),
                    bind_amount: None,
                })),
                make_deal_damage(
                    spellwake_engine::toolbox::DamageSourceQuery::EntrySource,
                    spellwake_engine::toolbox::DamageTargetQuery::Players(
                        PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    ),
                    spellwake_engine::program::DamageAmountSpec::Expr(ValueExpr::Literal(1.into())),
                ),
                Instruction::BranchCondition {
                    condition: Box::new(ConditionExpr::TurnDamageSources {
                        source_filter: Box::new(spellwake_engine::program::ObjectFilter::any()),
                        recipient_player: Some(Box::new(PlayerSelector::Resolving(
                            ResolvingPlayer::Controller,
                        ))),
                        recipient_object: None,
                        combat_only: false,
                        min_count: 1,
                        min_damage: 12,
                    }),
                    destination: 4,
                },
                make_deal_damage(
                    spellwake_engine::toolbox::DamageSourceQuery::EntrySource,
                    spellwake_engine::toolbox::DamageTargetQuery::Players(
                        PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    ),
                    spellwake_engine::program::DamageAmountSpec::Expr(ValueExpr::Literal(
                        100.into(),
                    )),
                ),
            ],
        );
        assert_eq!(
            g37.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Winner(BOB)),
            "`TurnDamageSources(min_damage: 12)` must NOT falsely draw at 30 life!"
        );
        assert_eq!(
            g37.execution().life_total(ALICE),
            Some(&RulesInteger::from(-67)),
            "ALICE must reach 12 cumulative damage and take 100 to end at -67 life!"
        );

        // 38. `DividedEvenly` with `total = ControllerLife` and zero damageable creatures MUST auto-draw!
        let g38 = run_trigger(
            "DividedEvenly Empty Recipients Growing Total Loop",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                make_deal_damage(
                    spellwake_engine::toolbox::DamageSourceQuery::EntrySource,
                    spellwake_engine::toolbox::DamageTargetQuery::DividedEvenly {
                        objects: Box::new(spellwake_engine::toolbox::ObjectQuery::zone(
                            spellwake_engine::toolbox::QueryZone::Battlefield,
                            spellwake_engine::program::ObjectFilter::creature(),
                        )),
                        total: Box::new(ValueExpr::PlayerStat(PlayerStatExpr::ControllerLife)),
                    },
                    spellwake_engine::program::DamageAmountSpec::Expr(ValueExpr::Literal(0.into())),
                ),
            ],
        );
        assert_eq!(
            g38.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Draw),
            "CR 104.4b / 733.4: `DividedEvenly` with growing total and no damageable creatures MUST auto-draw!"
        );

        // 39. `DividedAmong` with `total = ControllerLife` and zero damageable creatures MUST auto-draw!
        let g39 = run_trigger(
            "DividedAmong Empty Recipients Growing Total Loop",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                make_deal_damage(
                    spellwake_engine::toolbox::DamageSourceQuery::EntrySource,
                    spellwake_engine::toolbox::DamageTargetQuery::DividedAmong {
                        objects: Box::new(spellwake_engine::toolbox::ObjectQuery::zone(
                            spellwake_engine::toolbox::QueryZone::Battlefield,
                            spellwake_engine::program::ObjectFilter::creature(),
                        )),
                        chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                        total: Box::new(ValueExpr::PlayerStat(PlayerStatExpr::ControllerLife)),
                    },
                    spellwake_engine::program::DamageAmountSpec::Expr(ValueExpr::Literal(0.into())),
                ),
            ],
        );
        assert_eq!(
            g39.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Draw),
            "CR 104.4b / 733.4: `DividedAmong` with growing total and no damageable creatures MUST auto-draw!"
        );

        let empty_land_source = || {
            spellwake_engine::toolbox::DamageSourceQuery::Objects(
                spellwake_engine::toolbox::ObjectQuery::zone(
                    spellwake_engine::toolbox::QueryZone::Battlefield,
                    spellwake_engine::program::ObjectFilter::land(),
                ),
            )
        };

        // 40. `DividedEvenly` with a damageable 1/1 creature, growing `total = ControllerLife`,
        // and an EMPTY battlefield land source query MUST auto-draw!
        let g40 = run_creature_trigger(
            "DividedEvenly Empty Source Growing Total Loop",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                make_deal_damage(
                    empty_land_source(),
                    spellwake_engine::toolbox::DamageTargetQuery::DividedEvenly {
                        objects: Box::new(spellwake_engine::toolbox::ObjectQuery::Source),
                        total: Box::new(ValueExpr::PlayerStat(PlayerStatExpr::ControllerLife)),
                    },
                    spellwake_engine::program::DamageAmountSpec::Expr(ValueExpr::Literal(0.into())),
                ),
            ],
        );
        assert_eq!(
            g40.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Draw),
            "CR 104.4b / 733.4: `DividedEvenly` with empty damage source and growing total MUST auto-draw!"
        );

        // 41. `DividedAmong` with a damageable 1/1 creature, growing `total = ControllerLife`,
        // and an EMPTY battlefield land source query MUST auto-draw!
        let g41 = run_creature_trigger(
            "DividedAmong Empty Source Growing Total Loop",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                make_deal_damage(
                    empty_land_source(),
                    spellwake_engine::toolbox::DamageTargetQuery::DividedAmong {
                        objects: Box::new(spellwake_engine::toolbox::ObjectQuery::Source),
                        chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                        total: Box::new(ValueExpr::PlayerStat(PlayerStatExpr::ControllerLife)),
                    },
                    spellwake_engine::program::DamageAmountSpec::Expr(ValueExpr::Literal(0.into())),
                ),
            ],
        );
        assert_eq!(
            g41.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Draw),
            "CR 104.4b / 733.4: `DividedAmong` with empty damage source and growing total MUST auto-draw!"
        );

        // 42–44. Empty damage recipients with growing Expr / HalfUnits / PiUnits amounts MUST auto-draw!
        for (label, amount) in [
            (
                "Empty Recipients Growing Expr Damage Loop",
                spellwake_engine::program::DamageAmountSpec::Expr(ValueExpr::PlayerStat(
                    PlayerStatExpr::ControllerLife,
                )),
            ),
            (
                "Empty Recipients Growing HalfUnits Damage Loop",
                spellwake_engine::program::DamageAmountSpec::HalfUnits(ValueExpr::PlayerStat(
                    PlayerStatExpr::ControllerLife,
                )),
            ),
            (
                "Empty Recipients Growing PiUnits Damage Loop",
                spellwake_engine::program::DamageAmountSpec::PiUnits(ValueExpr::PlayerStat(
                    PlayerStatExpr::ControllerLife,
                )),
            ),
        ] {
            let g = run_trigger(
                label,
                vec![
                    Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                        players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                        op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                        bind_amount: None,
                    })),
                    make_deal_damage(
                        spellwake_engine::toolbox::DamageSourceQuery::EntrySource,
                        spellwake_engine::toolbox::DamageTargetQuery::Objects(
                            spellwake_engine::toolbox::ObjectQuery::Empty,
                        ),
                        amount,
                    ),
                ],
            );
            assert_eq!(
                g.conclusion()
                    .map(spellwake_engine::game::GameConclusion::outcome),
                Some(GameOutcome::Draw),
                "CR 104.4b / 733.4: `{label}` MUST auto-draw!"
            );
        }

        // 45. Non-damageable (enchantment-only) recipient with growing damage amount MUST auto-draw!
        let g45 = run_trigger(
            "Enchantment Only Recipient Growing Damage Loop",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                make_deal_damage(
                    spellwake_engine::toolbox::DamageSourceQuery::EntrySource,
                    spellwake_engine::toolbox::DamageTargetQuery::Objects(
                        spellwake_engine::toolbox::ObjectQuery::Source,
                    ),
                    spellwake_engine::program::DamageAmountSpec::Expr(ValueExpr::PlayerStat(
                        PlayerStatExpr::ControllerLife,
                    )),
                ),
            ],
        );
        assert_eq!(
            g45.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Draw),
            "CR 104.4b / 733.4: enchantment-only damage recipient with growing amount MUST auto-draw!"
        );

        // 46. `DividedEvenly` with unused growing `spec.amount = Expr(ControllerLife)` MUST auto-draw!
        let g46 = run_trigger(
            "DividedEvenly Unused Growing Amount Loop",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                make_deal_damage(
                    spellwake_engine::toolbox::DamageSourceQuery::EntrySource,
                    spellwake_engine::toolbox::DamageTargetQuery::DividedEvenly {
                        objects: Box::new(spellwake_engine::toolbox::ObjectQuery::Empty),
                        total: Box::new(ValueExpr::Literal(1.into())),
                    },
                    spellwake_engine::program::DamageAmountSpec::Expr(ValueExpr::PlayerStat(
                        PlayerStatExpr::ControllerLife,
                    )),
                ),
            ],
        );
        assert_eq!(
            g46.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Draw),
            "CR 104.4b / 733.4: `DividedEvenly` must ignore unused growing `spec.amount` and auto-draw!"
        );

        // 47. `BoundTargets` bound via `ExecValue::Targets([TargetRef::Player(ALICE)])`:
        // Gain 1, deal `(life >= 33 ? 100 : 0)` to `BoundTargets` -> Bob wins at -67 life!
        let g47 = run_trigger(
            "BoundTargets ExecValue Targets Threshold At 33",
            vec![
                Instruction::BindEnv {
                    binding: spellwake_engine::toolbox::BindingId(1),
                    value: Box::new(spellwake_engine::toolbox::ExecValue::Targets(vec![
                        spellwake_engine::targets::TargetRef::Player(ALICE),
                    ])),
                },
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                make_deal_damage(
                    spellwake_engine::toolbox::DamageSourceQuery::EntrySource,
                    spellwake_engine::toolbox::DamageTargetQuery::BoundTargets(
                        spellwake_engine::toolbox::BindingId(1),
                    ),
                    spellwake_engine::program::DamageAmountSpec::Expr(ValueExpr::Conditional {
                        left: Box::new(ValueExpr::PlayerStat(PlayerStatExpr::ControllerLife)),
                        comparison: Comparison::GreaterOrEqual,
                        right: Box::new(ValueExpr::Literal(33.into())),
                        then_value: Box::new(ValueExpr::Literal(100.into())),
                        else_value: Box::new(ValueExpr::Literal(0.into())),
                    }),
                ),
            ],
        );
        assert_eq!(
            g47.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Winner(BOB)),
            "`BoundTargets` with `ExecValue::Targets([Player(ALICE)])` must NOT falsely draw at 29!"
        );
        assert_eq!(
            g47.execution().life_total(ALICE),
            Some(&RulesInteger::from(-67)),
            "ALICE must take 100 damage at 33 life via `BoundTargets(Targets)` to end at -67!"
        );

        // 48–50. Empty / non-damageable `Relative` recipients with growing `Expr(ControllerLife)`
        // (`AbilitySource` on enchantment, `Group(Creatures)` with no creatures, `CreatedTokens`
        // with no tokens) MUST all auto-draw!
        for (label, rel) in [
            (
                "Relative AbilitySource Enchantment Growing Damage Loop",
                spellwake_engine::program::DamageRecipientsRef::AbilitySource,
            ),
            (
                "Relative Group Creatures Empty Growing Damage Loop",
                spellwake_engine::program::DamageRecipientsRef::Group(
                    spellwake_engine::program::DamageGroup::Creatures,
                ),
            ),
            (
                "Relative CreatedTokens Empty Growing Damage Loop",
                spellwake_engine::program::DamageRecipientsRef::CreatedTokens,
            ),
        ] {
            let g = run_trigger(
                label,
                vec![
                    Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                        players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                        op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                        bind_amount: None,
                    })),
                    make_deal_damage(
                        spellwake_engine::toolbox::DamageSourceQuery::EntrySource,
                        spellwake_engine::toolbox::DamageTargetQuery::Relative(Box::new(rel)),
                        spellwake_engine::program::DamageAmountSpec::Expr(ValueExpr::PlayerStat(
                            PlayerStatExpr::ControllerLife,
                        )),
                    ),
                ],
            );
            assert_eq!(
                g.conclusion()
                    .map(spellwake_engine::game::GameConclusion::outcome),
                Some(GameOutcome::Draw),
                "CR 104.4b / 733.4: `{label}` MUST auto-draw!"
            );
        }

        let run_targeted_opponent_trigger = |name: &str, instructions: Vec<Instruction>| {
            let mut enchanter = compile_card(
                &vocab,
                name,
                Some("{1}{W}"),
                "Enchantment",
                "Whenever you gain life, target opponent loses 1 life.",
                None,
            );
            enchanter.triggered[0].condition.intervening_if = None;
            enchanter.triggered[0].body.instructions = instructions;
            let mut game = init_game(
                Arc::clone(&vocab),
                vec![ALICE, BOB],
                ALICE,
                vec![
                    SeedCard {
                        card: CardId(1),
                        owner: ALICE,
                        destination: ObjectDestination::Battlefield { controller: ALICE },
                        program: enchanter,
                    },
                    SeedCard {
                        card: CardId(2),
                        owner: ALICE,
                        destination: ObjectDestination::Hand,
                        program: spark.clone(),
                    },
                ],
                vec![FloatingMana {
                    player: ALICE,
                    mana_type: ManaType::White,
                    amount: 1.into(),
                }],
                20,
                Step::PrecombatMain,
            );
            let spark_id = find_obj(&game, CardId(2));
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: ALICE,
                    command: GameCommand::CastWithResources {
                        spell: spark_id,
                        target: None,
                        payment: CastingPayment {
                            mana: Some(ManaPayment {
                                spend: vec![ManaSpend {
                                    mana_type: ManaType::White,
                                    amount: 1.into(),
                                }],
                                from_lots: BTreeMap::new(),
                            }),
                            ..Default::default()
                        },
                    },
                })
                .expect("cast Gain One Test")
                .into_state();
            drive_mandatory_loop_until_settle(game, 256)
        };

        let dmg_100_at_33 = || {
            spellwake_engine::program::DamageAmountSpec::Expr(ValueExpr::Conditional {
                left: Box::new(ValueExpr::PlayerStat(PlayerStatExpr::ControllerLife)),
                comparison: Comparison::GreaterOrEqual,
                right: Box::new(ValueExpr::Literal(33.into())),
                then_value: Box::new(ValueExpr::Literal(100.into())),
                else_value: Box::new(ValueExpr::Literal(0.into())),
            })
        };

        // 51. `TargetControllersCreatures { include_target: true }` with forced opponent target
        // (player target) -> Alice wins at 33 life!
        let g51 = run_targeted_opponent_trigger(
            "TargetControllersCreatures Forced Opponent Target At 33",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                make_deal_damage(
                    spellwake_engine::toolbox::DamageSourceQuery::EntrySource,
                    spellwake_engine::toolbox::DamageTargetQuery::TargetControllersCreatures {
                        include_target: true,
                        require_damaged_creatures_to_attack: false,
                    },
                    dmg_100_at_33(),
                ),
            ],
        );
        assert_eq!(
            g51.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Winner(ALICE)),
            "`TargetControllersCreatures` with forced opponent target must NOT falsely draw at 29!"
        );

        // 52. `AnnouncedTargets` resolves its source via `resolution_damage_source(entry)` even
        // when `spec.source == Objects(Empty)` -> Alice wins at 33 life!
        let g52 = run_targeted_opponent_trigger(
            "AnnouncedTargets With Empty Object Source At 33",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                make_deal_damage(
                    spellwake_engine::toolbox::DamageSourceQuery::Objects(
                        spellwake_engine::toolbox::ObjectQuery::Empty,
                    ),
                    spellwake_engine::toolbox::DamageTargetQuery::AnnouncedTargets {
                        min_targets: 1,
                        max_targets: 1,
                    },
                    dmg_100_at_33(),
                ),
            ],
        );
        assert_eq!(
            g52.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Winner(ALICE)),
            "`AnnouncedTargets` with `Objects(Empty)` source must NOT falsely draw at 29!"
        );

        let prime_filtered_source = || {
            spellwake_engine::toolbox::DamageSourceQuery::Objects(
                spellwake_engine::toolbox::ObjectQuery::zone(
                    spellwake_engine::toolbox::QueryZone::BattlefieldControlledBy(Box::new(
                        PlayerSelector::Filtered {
                            base: Box::new(PlayerSelector::Resolving(ResolvingPlayer::Controller)),
                            condition: Box::new(ConditionExpr::Resolution(Box::new(
                                ResolutionCondition {
                                    left: ValueExpr::PlayerStat(PlayerStatExpr::ControllerLife),
                                    comparison: Comparison::IsPrime,
                                    right: ValueExpr::Literal(0.into()),
                                },
                            ))),
                        },
                    )),
                    spellwake_engine::program::ObjectFilter::any(),
                ),
            )
        };

        // 53–55. Branches that ignore `spec.source` (`TargetControllersCreatures`, wrapped in
        // `ExcessToController`, and `AnnouncedTargets` with zero damage) MUST NOT collect guards
        // from an unused dynamic `spec.source` and MUST all auto-draw!
        for (label, recipients, amount) in [
            (
                "TargetControllersCreatures Ignored Dynamic Source Loop",
                spellwake_engine::toolbox::DamageTargetQuery::TargetControllersCreatures {
                    include_target: false,
                    require_damaged_creatures_to_attack: false,
                },
                spellwake_engine::program::DamageAmountSpec::Expr(ValueExpr::Literal(1.into())),
            ),
            (
                "ExcessToController TargetControllersCreatures Ignored Dynamic Source Loop",
                spellwake_engine::toolbox::DamageTargetQuery::ExcessToController {
                    inner: Box::new(
                        spellwake_engine::toolbox::DamageTargetQuery::TargetControllersCreatures {
                            include_target: false,
                            require_damaged_creatures_to_attack: false,
                        },
                    ),
                    require_trample: false,
                    excess_rider: None,
                },
                spellwake_engine::program::DamageAmountSpec::Expr(ValueExpr::Literal(1.into())),
            ),
            (
                "AnnouncedTargets Zero Damage Ignored Dynamic Source Loop",
                spellwake_engine::toolbox::DamageTargetQuery::AnnouncedTargets {
                    min_targets: 1,
                    max_targets: 1,
                },
                spellwake_engine::program::DamageAmountSpec::Expr(ValueExpr::Literal(0.into())),
            ),
        ] {
            let g = run_targeted_opponent_trigger(
                label,
                vec![
                    Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                        players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                        op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                        bind_amount: None,
                    })),
                    make_deal_damage(prime_filtered_source(), recipients, amount),
                ],
            );
            assert_eq!(
                g.conclusion()
                    .map(spellwake_engine::game::GameConclusion::outcome),
                Some(GameOutcome::Draw),
                "CR 104.4b / 733.4: `{label}` must ignore unused dynamic `spec.source` and auto-draw!"
            );
        }

        // 56–59. Inert damage ops (empty recipients OR zero total) with a dynamic
        // `prime_filtered_source()` MUST NOT stall and MUST all auto-draw via conjunctive
        // precondition certification!
        for (label, use_creature, recipients, amount) in [
            (
                "Inert DividedEvenly Empty Recipients Dynamic Source Loop",
                false,
                spellwake_engine::toolbox::DamageTargetQuery::DividedEvenly {
                    objects: Box::new(spellwake_engine::toolbox::ObjectQuery::Empty),
                    total: Box::new(ValueExpr::Literal(1.into())),
                },
                spellwake_engine::program::DamageAmountSpec::Expr(ValueExpr::Literal(0.into())),
            ),
            (
                "Inert DividedEvenly Zero Total Dynamic Source Loop",
                true,
                spellwake_engine::toolbox::DamageTargetQuery::DividedEvenly {
                    objects: Box::new(spellwake_engine::toolbox::ObjectQuery::Source),
                    total: Box::new(ValueExpr::Literal(0.into())),
                },
                spellwake_engine::program::DamageAmountSpec::Expr(ValueExpr::Literal(0.into())),
            ),
            (
                "Inert DividedAmong Empty Recipients Dynamic Source Loop",
                false,
                spellwake_engine::toolbox::DamageTargetQuery::DividedAmong {
                    objects: Box::new(spellwake_engine::toolbox::ObjectQuery::Empty),
                    chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    total: Box::new(ValueExpr::Literal(1.into())),
                },
                spellwake_engine::program::DamageAmountSpec::Expr(ValueExpr::Literal(0.into())),
            ),
            (
                "Inert Objects Empty Damage 1 Dynamic Source Loop",
                false,
                spellwake_engine::toolbox::DamageTargetQuery::Objects(
                    spellwake_engine::toolbox::ObjectQuery::Empty,
                ),
                spellwake_engine::program::DamageAmountSpec::Expr(ValueExpr::Literal(1.into())),
            ),
        ] {
            let body = vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                make_deal_damage(prime_filtered_source(), recipients, amount),
            ];
            let g = if use_creature {
                run_creature_trigger(label, body)
            } else {
                run_trigger(label, body)
            };
            assert_eq!(
                g.conclusion()
                    .map(spellwake_engine::game::GameConclusion::outcome),
                Some(GameOutcome::Draw),
                "CR 104.4b / 733.4: `{label}` is inert and MUST auto-draw despite dynamic source!"
            );
        }

        // 60–64. Per-source `DamageTargetQuery::Relative` variants with a dynamically filtered
        // battlefield source (`life >= 33`) MUST preserve `source_guard` for recipient
        // availability and NEVER falsely draw at 29!
        let g60 = run_trigger(
            "Relative EachSourceController Filtered Source Threshold",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                make_deal_damage(
                    spellwake_engine::toolbox::DamageSourceQuery::Objects(
                        filtered_battlefield_query(),
                    ),
                    spellwake_engine::toolbox::DamageTargetQuery::Relative(Box::new(
                        spellwake_engine::program::DamageRecipientsRef::EachSourceController,
                    )),
                    spellwake_engine::program::DamageAmountSpec::Expr(ValueExpr::Literal(
                        100.into(),
                    )),
                ),
            ],
        );
        assert_eq!(
            g60.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Winner(BOB)),
            "`Relative(EachSourceController)` with filtered source must NOT falsely draw at 29!"
        );

        let g61 = run_trigger(
            "Relative EachOtherPlayer Filtered Source Threshold",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                make_deal_damage(
                    spellwake_engine::toolbox::DamageSourceQuery::Objects(
                        filtered_battlefield_query(),
                    ),
                    spellwake_engine::toolbox::DamageTargetQuery::Relative(Box::new(
                        spellwake_engine::program::DamageRecipientsRef::EachOtherPlayer,
                    )),
                    spellwake_engine::program::DamageAmountSpec::Expr(ValueExpr::Literal(
                        100.into(),
                    )),
                ),
            ],
        );
        assert_eq!(
            g61.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Winner(ALICE)),
            "`Relative(EachOtherPlayer)` with filtered source must NOT falsely draw at 29!"
        );

        let g62 = run_trigger(
            "Relative EachOtherOpponent Filtered Source Threshold",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                make_deal_damage(
                    spellwake_engine::toolbox::DamageSourceQuery::Objects(
                        filtered_battlefield_query(),
                    ),
                    spellwake_engine::toolbox::DamageTargetQuery::Relative(Box::new(
                        spellwake_engine::program::DamageRecipientsRef::EachOtherOpponent,
                    )),
                    spellwake_engine::program::DamageAmountSpec::Expr(ValueExpr::Literal(
                        100.into(),
                    )),
                ),
            ],
        );
        assert_eq!(
            g62.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Winner(ALICE)),
            "`Relative(EachOtherOpponent)` with filtered source must NOT falsely draw at 29!"
        );

        let g63 = run_creature_trigger(
            "Relative EachSourceToItself Filtered Source Threshold",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                make_deal_damage(
                    spellwake_engine::toolbox::DamageSourceQuery::Objects(
                        filtered_battlefield_query(),
                    ),
                    spellwake_engine::toolbox::DamageTargetQuery::Relative(Box::new(
                        spellwake_engine::program::DamageRecipientsRef::EachSourceToItself,
                    )),
                    spellwake_engine::program::DamageAmountSpec::Expr(ValueExpr::Literal(
                        100.into(),
                    )),
                ),
            ],
        );
        assert_eq!(
            g63.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            None,
            "`Relative(EachSourceToItself)` with filtered creature source must settle normally at 34!"
        );
        assert_eq!(
            g63.execution().life_total(ALICE),
            Some(&RulesInteger::from(34))
        );

        let g64 = run_trigger(
            "Relative OtherCreaturesAndEachPlayer Filtered Source Threshold",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                make_deal_damage(
                    spellwake_engine::toolbox::DamageSourceQuery::Objects(
                        filtered_battlefield_query(),
                    ),
                    spellwake_engine::toolbox::DamageTargetQuery::Relative(Box::new(
                        spellwake_engine::program::DamageRecipientsRef::OtherCreaturesAndEachPlayer,
                    )),
                    spellwake_engine::program::DamageAmountSpec::Expr(ValueExpr::Literal(
                        100.into(),
                    )),
                ),
            ],
        );
        assert_eq!(
            g64.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Draw),
            "`Relative(OtherCreaturesAndEachPlayer)` must reach simultaneous lethal draw at 33!"
        );
        assert_eq!(
            g64.execution().life_total(ALICE),
            Some(&RulesInteger::from(-67)),
            "`Relative(OtherCreaturesAndEachPlayer)` must NOT prematurely auto-draw at 29!"
        );
        assert_eq!(
            g64.execution().life_total(BOB),
            Some(&RulesInteger::from(-80))
        );

        // 65–66. Zero-power and zero-toughness `DealDamage` on an enchantment-only battlefield
        // with `prime_filtered_source()` MUST NOT stall and MUST auto-draw!
        for (label, amount) in [
            (
                "Enchantment SourcePower Prime Dynamic Source Loop",
                spellwake_engine::program::DamageAmountSpec::SourcePower,
            ),
            (
                "Enchantment SourceToughness Prime Dynamic Source Loop",
                spellwake_engine::program::DamageAmountSpec::SourceToughness,
            ),
        ] {
            let g = run_trigger(
                label,
                vec![
                    Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                        players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                        op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                        bind_amount: None,
                    })),
                    make_deal_damage(
                        prime_filtered_source(),
                        spellwake_engine::toolbox::DamageTargetQuery::Players(
                            PlayerSelector::Resolving(ResolvingPlayer::Controller),
                        ),
                        amount,
                    ),
                ],
            );
            assert_eq!(
                g.conclusion()
                    .map(spellwake_engine::game::GameConclusion::outcome),
                Some(GameOutcome::Draw),
                "CR 104.4b / 733.4: `{label}` deals 0 damage (no P/T) and MUST auto-draw!"
            );
        }

        // 67. Permanently unaffordable `Gain(1), Pay(ControllerLife + 1)` has constant
        // affordability margin `-1` and MUST auto-draw!
        let g67 = run_trigger(
            "Unaffordable Pay ControllerLife Plus One Loop",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Pay(ValueExpr::Add(
                        Box::new(ValueExpr::PlayerStat(
                            spellwake_engine::program::PlayerStatExpr::ControllerLife,
                        )),
                        Box::new(ValueExpr::Literal(1.into())),
                    )),
                    bind_amount: None,
                })),
            ],
        );
        assert_eq!(
            g67.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Draw),
            "CR 104.4b / 733.4: permanently unaffordable `Pay(ControllerLife + 1)` MUST auto-draw!"
        );

        // 68. Nonlinear payment cost in constant atoms (`Pay(OpponentMaxLife + 13)` = 33 with
        // Bob fixed at 20) MUST retain payer-life margin progress and let Bob win at Alice 0!
        let g68 = run_trigger(
            "Nonlinear Constant Pay OpponentMaxLife Plus 13 Threshold",
            vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Pay(ValueExpr::Add(
                        Box::new(ValueExpr::PlayerStat(
                            spellwake_engine::program::PlayerStatExpr::OpponentMaxLife,
                        )),
                        Box::new(ValueExpr::Literal(13.into())),
                    )),
                    bind_amount: None,
                })),
            ],
        );
        assert_eq!(
            g68.conclusion()
                .map(spellwake_engine::game::GameConclusion::outcome),
            Some(GameOutcome::Winner(BOB)),
            "`Pay(OpponentMaxLife + 13)` must NOT prematurely draw at 29!"
        );
        assert_eq!(
            g68.execution().life_total(ALICE),
            Some(&RulesInteger::from(0))
        );

        // 69–71. Unreachable opponent creature on the battlefield MUST NOT suppress mandatory
        // auto-draw for `SourcePower`, `SourceToughness`, or `Relative(EachSourceToItself)` when
        // `prime_filtered_source()` only ever selects Alice's enchantment!
        let run_trigger_with_bob_creature = |name: &str, instructions: Vec<Instruction>| {
            let mut ench = compile_card(
                &vocab,
                name,
                Some("{1}{W}"),
                "Enchantment",
                "Whenever you gain life, you gain 1 life.",
                None,
            );
            ench.triggered[0].condition.intervening_if = None;
            ench.triggered[0].body.instructions = instructions;
            let bob_bear = compile_card(
                &vocab,
                "Bob Unrelated One One",
                Some("{W}"),
                "Creature — Soldier",
                "",
                Some(("1", "1")),
            );
            let mut game = init_game(
                Arc::clone(&vocab),
                vec![ALICE, BOB],
                ALICE,
                vec![
                    SeedCard {
                        card: CardId(1),
                        owner: ALICE,
                        destination: ObjectDestination::Battlefield { controller: ALICE },
                        program: ench,
                    },
                    SeedCard {
                        card: CardId(2),
                        owner: ALICE,
                        destination: ObjectDestination::Hand,
                        program: spark.clone(),
                    },
                    SeedCard {
                        card: CardId(3),
                        owner: BOB,
                        destination: ObjectDestination::Battlefield { controller: BOB },
                        program: bob_bear,
                    },
                ],
                vec![FloatingMana {
                    player: ALICE,
                    mana_type: ManaType::White,
                    amount: 1.into(),
                }],
                20,
                Step::PrecombatMain,
            );
            let spark_id = find_obj(&game, CardId(2));
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: ALICE,
                    command: GameCommand::CastWithResources {
                        spell: spark_id,
                        target: None,
                        payment: CastingPayment {
                            mana: Some(ManaPayment {
                                spend: vec![ManaSpend {
                                    mana_type: ManaType::White,
                                    amount: 1.into(),
                                }],
                                from_lots: BTreeMap::new(),
                            }),
                            ..Default::default()
                        },
                    },
                })
                .expect("cast Gain One Test")
                .into_state();
            drive_mandatory_loop_until_settle(game, 256)
        };

        for (label, recipients, amount) in [
            (
                "Enchantment SourcePower With Unreachable Bob Creature Loop",
                spellwake_engine::toolbox::DamageTargetQuery::Players(PlayerSelector::Resolving(
                    ResolvingPlayer::Controller,
                )),
                spellwake_engine::program::DamageAmountSpec::SourcePower,
            ),
            (
                "Enchantment SourceToughness With Unreachable Bob Creature Loop",
                spellwake_engine::toolbox::DamageTargetQuery::Players(PlayerSelector::Resolving(
                    ResolvingPlayer::Controller,
                )),
                spellwake_engine::program::DamageAmountSpec::SourceToughness,
            ),
            (
                "Enchantment EachSourceToItself With Unreachable Bob Creature Loop",
                spellwake_engine::toolbox::DamageTargetQuery::Relative(Box::new(
                    spellwake_engine::program::DamageRecipientsRef::EachSourceToItself,
                )),
                spellwake_engine::program::DamageAmountSpec::Expr(ValueExpr::Literal(100.into())),
            ),
        ] {
            let g = run_trigger_with_bob_creature(
                label,
                vec![
                    Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                        players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                        op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                        bind_amount: None,
                    })),
                    make_deal_damage(prime_filtered_source(), recipients, amount),
                ],
            );
            assert_eq!(
                g.conclusion()
                    .map(spellwake_engine::game::GameConclusion::outcome),
                Some(GameOutcome::Draw),
                "CR 104.4b / 733.4: `{label}` must ignore unreachable Bob creature and auto-draw!"
            );
        }

        // 72–74. Life-dependent `ObjectFilter` (`PowerFilter::CompareAnchor { LessOrEqual,
        // ControllerLife }`) on a 33/33 creature dealing `SourcePower`, `SourceToughness`, or
        // `Literal(33)` to Alice MUST progress and let Bob win at Alice 0 (never falsely draw at 29)!
        let mut power_le_life_clause = spellwake_engine::program::ObjectClause::any();
        power_le_life_clause.power = spellwake_engine::program::PowerFilter::CompareAnchor {
            op: Comparison::LessOrEqual,
            anchor: spellwake_engine::program::DynamicStatAnchor::ControllerLife,
        };
        let power_le_life_source = spellwake_engine::toolbox::DamageSourceQuery::Objects(
            spellwake_engine::toolbox::ObjectQuery::zone(
                spellwake_engine::toolbox::QueryZone::BattlefieldControlledBy(Box::new(
                    PlayerSelector::Resolving(ResolvingPlayer::Controller),
                )),
                spellwake_engine::program::ObjectFilter::Clause(power_le_life_clause),
            ),
        );
        for (label, amount) in [
            (
                "CompareAnchor Power <= Life SourcePower 33/33",
                spellwake_engine::program::DamageAmountSpec::SourcePower,
            ),
            (
                "CompareAnchor Power <= Life SourceToughness 33/33",
                spellwake_engine::program::DamageAmountSpec::SourceToughness,
            ),
            (
                "CompareAnchor Power <= Life Literal 33 33/33",
                spellwake_engine::program::DamageAmountSpec::Expr(ValueExpr::Literal(33.into())),
            ),
        ] {
            let mut giant = compile_card(
                &vocab,
                label,
                Some("{1}{W}"),
                "Creature — Giant",
                "Whenever you gain life, you gain 1 life.",
                Some(("33", "33")),
            );
            giant.triggered[0].condition.intervening_if = None;
            giant.triggered[0].body.instructions = vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                make_deal_damage(
                    power_le_life_source.clone(),
                    spellwake_engine::toolbox::DamageTargetQuery::Players(
                        PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    ),
                    amount,
                ),
            ];
            let mut game = init_game(
                Arc::clone(&vocab),
                vec![ALICE, BOB],
                ALICE,
                vec![
                    SeedCard {
                        card: CardId(1),
                        owner: ALICE,
                        destination: ObjectDestination::Battlefield { controller: ALICE },
                        program: giant,
                    },
                    SeedCard {
                        card: CardId(2),
                        owner: ALICE,
                        destination: ObjectDestination::Hand,
                        program: spark.clone(),
                    },
                ],
                vec![FloatingMana {
                    player: ALICE,
                    mana_type: ManaType::White,
                    amount: 1.into(),
                }],
                20,
                Step::PrecombatMain,
            );
            let spark_id = find_obj(&game, CardId(2));
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: ALICE,
                    command: GameCommand::CastWithResources {
                        spell: spark_id,
                        target: None,
                        payment: CastingPayment {
                            mana: Some(ManaPayment {
                                spend: vec![ManaSpend {
                                    mana_type: ManaType::White,
                                    amount: 1.into(),
                                }],
                                from_lots: BTreeMap::new(),
                            }),
                            ..Default::default()
                        },
                    },
                })
                .expect("cast Gain One Test")
                .into_state();
            let g = drive_mandatory_loop_until_settle(game, 256);
            assert_eq!(
                g.conclusion()
                    .map(spellwake_engine::game::GameConclusion::outcome),
                Some(GameOutcome::Winner(BOB)),
                "`{label}` must NOT prematurely draw at 29!"
            );
            assert_eq!(
                g.execution().life_total(ALICE),
                Some(&RulesInteger::from(0))
            );
        }

        // 75–83. Extended unreachable-source relaxation regressions across `Difference(Union(prime,
        // Bob), Bob)`, token-only filter with no tokens, and `Take(Union(prime, Bob), 0)` for all
        // three damage modes (`SourcePower`, `SourceToughness`, `Relative(EachSourceToItself)`):
        // all 9 MUST auto-draw (`GameOutcome::Draw`)!
        let spellwake_engine::toolbox::DamageSourceQuery::Objects(prime_obj_q) =
            prime_filtered_source()
        else {
            unreachable!();
        };
        let bob_bf_q = spellwake_engine::toolbox::ObjectQuery::zone(
            spellwake_engine::toolbox::QueryZone::BattlefieldControlledBy(Box::new(
                PlayerSelector::Group(spellwake_engine::program::AffectedPlayers::EachOpponent),
            )),
            spellwake_engine::program::ObjectFilter::any(),
        );
        let union_prime_bob = spellwake_engine::toolbox::ObjectQuery::Union(vec![
            prime_obj_q.clone(),
            bob_bf_q.clone(),
        ]);
        let diff_prime_bob = spellwake_engine::toolbox::ObjectQuery::Difference(
            Box::new(union_prime_bob.clone()),
            Box::new(bob_bf_q),
        );
        let mut token_only_clause = spellwake_engine::program::ObjectClause::any();
        token_only_clause.token = Some(true);
        let token_only_q = spellwake_engine::toolbox::ObjectQuery::Filtered {
            source: Box::new(union_prime_bob.clone()),
            filter: Box::new(spellwake_engine::program::ObjectFilter::Clause(
                token_only_clause,
            )),
        };
        let take_zero_q = spellwake_engine::toolbox::ObjectQuery::Take {
            source: Box::new(union_prime_bob),
            count: Box::new(ValueExpr::Literal(0.into())),
        };
        for (q_label, src_q) in [
            ("Difference(Union(prime, Bob), Bob)", diff_prime_bob),
            ("Token-Only Filter With No Tokens", token_only_q),
            ("Take(Union(prime, Bob), 0)", take_zero_q),
        ] {
            for (d_label, recipients, amount) in [
                (
                    "SourcePower",
                    spellwake_engine::toolbox::DamageTargetQuery::Players(
                        PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    ),
                    spellwake_engine::program::DamageAmountSpec::SourcePower,
                ),
                (
                    "SourceToughness",
                    spellwake_engine::toolbox::DamageTargetQuery::Players(
                        PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    ),
                    spellwake_engine::program::DamageAmountSpec::SourceToughness,
                ),
                (
                    "EachSourceToItself",
                    spellwake_engine::toolbox::DamageTargetQuery::Relative(Box::new(
                        spellwake_engine::program::DamageRecipientsRef::EachSourceToItself,
                    )),
                    spellwake_engine::program::DamageAmountSpec::Expr(ValueExpr::Literal(
                        100.into(),
                    )),
                ),
            ] {
                let full_label = format!("{q_label} x {d_label}");
                let g = run_trigger_with_bob_creature(
                    &full_label,
                    vec![
                        Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                            players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                            op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                            bind_amount: None,
                        })),
                        make_deal_damage(
                            spellwake_engine::toolbox::DamageSourceQuery::Objects(src_q.clone()),
                            recipients,
                            amount,
                        ),
                    ],
                );
                assert_eq!(
                    g.conclusion()
                        .map(spellwake_engine::game::GameConclusion::outcome),
                    Some(GameOutcome::Draw),
                    "CR 104.4b / 733.4: `{full_label}` must auto-draw!"
                );
            }
        }

        // 84–86. `QuerySlice::UntilMatch` carrying life-dependent `Power <= ControllerLife`
        // (`count = 1`, `include_non_matches = false`) on a 33/33 creature across `SourcePower`,
        // `SourceToughness`, and `Literal(33)` MUST let Bob win at Alice 0 (never draw at 29)!
        let until_match_source = spellwake_engine::toolbox::DamageSourceQuery::Objects(
            spellwake_engine::toolbox::ObjectQuery::ZoneScan {
                zone: spellwake_engine::toolbox::QueryZone::BattlefieldControlledBy(Box::new(
                    PlayerSelector::Resolving(ResolvingPlayer::Controller),
                )),
                filter: Box::new(spellwake_engine::program::ObjectFilter::any()),
                slice: spellwake_engine::toolbox::QuerySlice::UntilMatch {
                    filter: Box::new(spellwake_engine::program::ObjectFilter::Clause(
                        power_le_life_clause,
                    )),
                    count: Box::new(ValueExpr::Literal(1.into())),
                    include_non_matches: false,
                    max_cards: None,
                },
            },
        );
        for (label, amount) in [
            (
                "UntilMatch Power <= Life SourcePower 33/33",
                spellwake_engine::program::DamageAmountSpec::SourcePower,
            ),
            (
                "UntilMatch Power <= Life SourceToughness 33/33",
                spellwake_engine::program::DamageAmountSpec::SourceToughness,
            ),
            (
                "UntilMatch Power <= Life Literal 33 33/33",
                spellwake_engine::program::DamageAmountSpec::Expr(ValueExpr::Literal(33.into())),
            ),
        ] {
            let mut giant = compile_card(
                &vocab,
                label,
                Some("{1}{W}"),
                "Creature — Giant",
                "Whenever you gain life, you gain 1 life.",
                Some(("33", "33")),
            );
            giant.triggered[0].condition.intervening_if = None;
            giant.triggered[0].body.instructions = vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                    bind_amount: None,
                })),
                make_deal_damage(
                    until_match_source.clone(),
                    spellwake_engine::toolbox::DamageTargetQuery::Players(
                        PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    ),
                    amount,
                ),
            ];
            let mut game = init_game(
                Arc::clone(&vocab),
                vec![ALICE, BOB],
                ALICE,
                vec![
                    SeedCard {
                        card: CardId(1),
                        owner: ALICE,
                        destination: ObjectDestination::Battlefield { controller: ALICE },
                        program: giant,
                    },
                    SeedCard {
                        card: CardId(2),
                        owner: ALICE,
                        destination: ObjectDestination::Hand,
                        program: spark.clone(),
                    },
                ],
                vec![FloatingMana {
                    player: ALICE,
                    mana_type: ManaType::White,
                    amount: 1.into(),
                }],
                20,
                Step::PrecombatMain,
            );
            let spark_id = find_obj(&game, CardId(2));
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: ALICE,
                    command: GameCommand::CastWithResources {
                        spell: spark_id,
                        target: None,
                        payment: CastingPayment {
                            mana: Some(ManaPayment {
                                spend: vec![ManaSpend {
                                    mana_type: ManaType::White,
                                    amount: 1.into(),
                                }],
                                from_lots: BTreeMap::new(),
                            }),
                            ..Default::default()
                        },
                    },
                })
                .expect("cast Gain One Test")
                .into_state();
            let g = drive_mandatory_loop_until_settle(game, 256);
            assert_eq!(
                g.conclusion()
                    .map(spellwake_engine::game::GameConclusion::outcome),
                Some(GameOutcome::Winner(BOB)),
                "`{label}` must NOT prematurely draw at 29!"
            );
            assert_eq!(
                g.execution().life_total(ALICE),
                Some(&RulesInteger::from(0))
            );
        }

        // 87–92. Static subqueries (`UntilTotalManaValue(0)` on Bob's battlefield and static
        // `Take(Union(Alice, Bob), 1)`) unioned with `prime_filtered_source()` MUST NOT admit
        // Bob's unreachable 1/1 and MUST auto-draw across all 3 damage modes!
        let alice_bf_q = spellwake_engine::toolbox::ObjectQuery::zone(
            spellwake_engine::toolbox::QueryZone::BattlefieldControlledBy(Box::new(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
            )),
            spellwake_engine::program::ObjectFilter::any(),
        );
        let bob_until_mv_zero = spellwake_engine::toolbox::ObjectQuery::ZoneScan {
            zone: spellwake_engine::toolbox::QueryZone::BattlefieldControlledBy(Box::new(
                PlayerSelector::Group(spellwake_engine::program::AffectedPlayers::EachOpponent),
            )),
            filter: Box::new(spellwake_engine::program::ObjectFilter::any()),
            slice: spellwake_engine::toolbox::QuerySlice::UntilTotalManaValue(Box::new(
                ValueExpr::Literal(0.into()),
            )),
        };
        let union_prime_mv0 = spellwake_engine::toolbox::ObjectQuery::Union(vec![
            prime_obj_q.clone(),
            bob_until_mv_zero,
        ]);
        let static_take_one = spellwake_engine::toolbox::ObjectQuery::Take {
            source: Box::new(spellwake_engine::toolbox::ObjectQuery::Union(vec![
                alice_bf_q,
                spellwake_engine::toolbox::ObjectQuery::zone(
                    spellwake_engine::toolbox::QueryZone::BattlefieldControlledBy(Box::new(
                        PlayerSelector::Group(
                            spellwake_engine::program::AffectedPlayers::EachOpponent,
                        ),
                    )),
                    spellwake_engine::program::ObjectFilter::any(),
                ),
            ])),
            count: Box::new(ValueExpr::Literal(1.into())),
        };
        let union_prime_take1 = spellwake_engine::toolbox::ObjectQuery::Union(vec![
            prime_obj_q.clone(),
            static_take_one,
        ]);
        // 93–101. Static scan limits (`UntilMatch` with `max_cards = Some(1)`, `AllButBottom(1)`
        // on Bob's sole permanent) MUST be preserved independently of dynamic outer/match filters!
        let static_until_match_dynamic_outer = spellwake_engine::toolbox::ObjectQuery::Union(vec![
            prime_obj_q.clone(),
            spellwake_engine::toolbox::ObjectQuery::ZoneScan {
                zone: spellwake_engine::toolbox::QueryZone::Battlefield,
                filter: Box::new(spellwake_engine::program::ObjectFilter::Clause(
                    power_le_life_clause,
                )),
                slice: spellwake_engine::toolbox::QuerySlice::UntilMatch {
                    filter: Box::new(spellwake_engine::program::ObjectFilter::any()),
                    count: Box::new(ValueExpr::Literal(1.into())),
                    include_non_matches: false,
                    max_cards: Some(Box::new(ValueExpr::Literal(1.into()))),
                },
            },
        ]);
        let dynamic_until_match_fixed_cap = spellwake_engine::toolbox::ObjectQuery::Union(vec![
            prime_obj_q.clone(),
            spellwake_engine::toolbox::ObjectQuery::ZoneScan {
                zone: spellwake_engine::toolbox::QueryZone::Battlefield,
                filter: Box::new(spellwake_engine::program::ObjectFilter::any()),
                slice: spellwake_engine::toolbox::QuerySlice::UntilMatch {
                    filter: Box::new(spellwake_engine::program::ObjectFilter::Clause(
                        power_le_life_clause,
                    )),
                    count: Box::new(ValueExpr::Literal(1.into())),
                    include_non_matches: false,
                    max_cards: Some(Box::new(ValueExpr::Literal(1.into()))),
                },
            },
        ]);
        let bob_all_but_bottom_dynamic_outer = spellwake_engine::toolbox::ObjectQuery::Union(vec![
            prime_obj_q.clone(),
            spellwake_engine::toolbox::ObjectQuery::ZoneScan {
                zone: spellwake_engine::toolbox::QueryZone::BattlefieldControlledBy(Box::new(
                    PlayerSelector::Group(spellwake_engine::program::AffectedPlayers::EachOpponent),
                )),
                filter: Box::new(spellwake_engine::program::ObjectFilter::Clause(
                    power_le_life_clause,
                )),
                slice: spellwake_engine::toolbox::QuerySlice::AllButBottom(Box::new(
                    ValueExpr::Literal(1.into()),
                )),
            },
        ]);
        // 102–104. Static `(match_filter, count = 1)` stopping condition with a dynamic
        // `max_cards = Some(ControllerLife)` cap MUST preserve the static match stop and NOT
        // admit Bob's creature!
        let static_until_match_dynamic_cap = spellwake_engine::toolbox::ObjectQuery::Union(vec![
            prime_obj_q,
            spellwake_engine::toolbox::ObjectQuery::ZoneScan {
                zone: spellwake_engine::toolbox::QueryZone::Battlefield,
                filter: Box::new(spellwake_engine::program::ObjectFilter::Clause(
                    power_le_life_clause,
                )),
                slice: spellwake_engine::toolbox::QuerySlice::UntilMatch {
                    filter: Box::new(spellwake_engine::program::ObjectFilter::any()),
                    count: Box::new(ValueExpr::Literal(1.into())),
                    include_non_matches: false,
                    max_cards: Some(Box::new(ValueExpr::PlayerStat(
                        spellwake_engine::program::PlayerStatExpr::ControllerLife,
                    ))),
                },
            },
        ]);
        for (q_label, src_q) in [
            ("Union(prime, Bob UntilTotalManaValue(0))", union_prime_mv0),
            (
                "Union(prime, Take(Union(Alice, Bob), 1))",
                union_prime_take1,
            ),
            (
                "Union(prime, Static UntilMatch max_cards=1 + Dynamic Outer Filter)",
                static_until_match_dynamic_outer,
            ),
            (
                "Union(prime, Dynamic UntilMatch + Fixed max_cards=1 Cap)",
                dynamic_until_match_fixed_cap,
            ),
            (
                "Union(prime, Bob AllButBottom(1) + Dynamic Outer Filter)",
                bob_all_but_bottom_dynamic_outer,
            ),
            (
                "Union(prime, Static UntilMatch + Dynamic max_cards=ControllerLife)",
                static_until_match_dynamic_cap,
            ),
        ] {
            for (d_label, recipients, amount) in [
                (
                    "SourcePower",
                    spellwake_engine::toolbox::DamageTargetQuery::Players(
                        PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    ),
                    spellwake_engine::program::DamageAmountSpec::SourcePower,
                ),
                (
                    "SourceToughness",
                    spellwake_engine::toolbox::DamageTargetQuery::Players(
                        PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    ),
                    spellwake_engine::program::DamageAmountSpec::SourceToughness,
                ),
                (
                    "EachSourceToItself",
                    spellwake_engine::toolbox::DamageTargetQuery::Relative(Box::new(
                        spellwake_engine::program::DamageRecipientsRef::EachSourceToItself,
                    )),
                    spellwake_engine::program::DamageAmountSpec::Expr(ValueExpr::Literal(
                        100.into(),
                    )),
                ),
            ] {
                let full_label = format!("{q_label} x {d_label}");
                let g = run_trigger_with_bob_creature(
                    &full_label,
                    vec![
                        Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                            players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                            op: LifeOp::Gain(ValueExpr::Literal(1.into())),
                            bind_amount: None,
                        })),
                        make_deal_damage(
                            spellwake_engine::toolbox::DamageSourceQuery::Objects(src_q.clone()),
                            recipients,
                            amount,
                        ),
                    ],
                );
                assert_eq!(
                    g.conclusion()
                        .map(spellwake_engine::game::GameConclusion::outcome),
                    Some(GameOutcome::Draw),
                    "CR 104.4b / 733.4: `{full_label}` must auto-draw!"
                );
            }
        }
    });
}

// ============================================================================
// SECTION 2: EXECUTABLE METAMORPHIC INVARIANTS
// ============================================================================

#[derive(Debug, PartialEq, Eq)]
struct CanonicalSeatView {
    life: Option<RulesInteger>,
    hand_count: usize,
    graveyard_names: Vec<String>,
    mana_pool: BTreeMap<ManaType, RulesInteger>,
    battlefield_creatures: Vec<(String, RulesInteger, RulesInteger)>,
}

#[derive(Debug, PartialEq, Eq)]
struct Canonical4pState {
    active_logical: usize,
    priority_logical: Option<usize>,
    apnap_decision_order: Vec<usize>,
    seats: Vec<CanonicalSeatView>,
}

fn canonical_4p_snapshot(
    game: &GameState,
    rot: usize,
    apnap_decision_order: Vec<usize>,
) -> Canonical4pState {
    let eval = game.execution().evaluated_characteristics().expect("eval");
    let to_logical = |seat: SeatId| ((seat.0 as usize) + 4 - (rot % 4)) % 4;
    let active_logical = to_logical(game.execution().window().active_player());
    let priority_logical = match game.execution().window().phase() {
        WindowPhase::Priority(PriorityPhase::Ready { holder }) => Some(to_logical(holder)),
        _ => None,
    };
    let seats = (0..4)
        .map(|logical_idx| {
            let physical = SeatId(((logical_idx + rot) % 4) as u32);
            let cards = game.execution().window().cards();
            let hand_count = cards
                .iter()
                .filter(|o| o.zone() == ObjectZone::Hand(physical))
                .count();
            let graveyard_names: Vec<String> = cards
                .graveyard(physical)
                .iter()
                .map(|oid| {
                    eval.objects
                        .get(oid)
                        .and_then(|o| o.current_names.iter().next())
                        .map(|n| n.as_str().to_owned())
                        .unwrap_or_default()
                })
                .collect();
            let mut mana_pool = BTreeMap::new();
            for mt in [
                ManaType::White,
                ManaType::Blue,
                ManaType::Black,
                ManaType::Red,
                ManaType::Green,
                ManaType::Colourless,
            ] {
                let amt = game.execution().mana(physical, mt);
                if amt.is_positive() {
                    mana_pool.insert(mt, amt);
                }
            }
            let mut battlefield_creatures: Vec<(String, RulesInteger, RulesInteger)> = eval
                .objects
                .values()
                .filter(|o| {
                    o.zone == ObjectZone::Battlefield
                        && o.controller == Some(physical)
                        && o.current_types.contains(&CardType::Creature)
                })
                .map(|o| {
                    let name = o
                        .current_names
                        .iter()
                        .next()
                        .map(|n| n.as_str().to_owned())
                        .unwrap_or_default();
                    let (p, t) = o
                        .power_toughness
                        .as_ref()
                        .map(|pt| (pt.derived.power.clone(), pt.derived.toughness.clone()))
                        .unwrap_or_else(|| (0.into(), 0.into()));
                    (name, p, t)
                })
                .collect();
            battlefield_creatures.sort();
            CanonicalSeatView {
                life: game.execution().life_total(physical).cloned(),
                hand_count,
                graveyard_names,
                mana_pool,
                battlefield_creatures,
            }
        })
        .collect();
    Canonical4pState {
        active_logical,
        priority_logical,
        apnap_decision_order,
        seats,
    }
}

#[test]
fn metamorphic_4p_seat_rotation_symmetry() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let syphon = compile_card(
            &vocab,
            "Syphon Mind",
            Some("{3}{B}"),
            "Sorcery",
            "Each other player discards a card. You draw a card for each card discarded this way.",
            None,
        );
        let fleshbag = compile_card(
            &vocab,
            "Fleshbag Marauder",
            Some("{2}{B}"),
            "Creature — Zombie Warrior",
            "When this creature enters, each player sacrifices a creature of their choice.",
            Some(("3", "1")),
        );
        let bear = compile_card(
            &vocab,
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            Some(("2", "2")),
        );
        let bolt = compile_card(
            &vocab,
            "Lightning Bolt",
            Some("{R}"),
            "Instant",
            "Lightning Bolt deals 3 damage to any target.",
            None,
        );
        let swamp = compile_card(&vocab, "Swamp", None, "Basic Land — Swamp", "", None);

        let mut baseline: Option<Canonical4pState> = None;
        for rot in 0..4usize {
            let seat = |logical: usize| SeatId(((logical + rot) % 4) as u32);
            let to_logical = |s: SeatId| ((s.0 as usize) + 4 - (rot % 4)) % 4;
            let active = seat(0);
            let target_opp = seat(2);
            let mut apnap_log: Vec<usize> = Vec::new();
            let mut cid = 1u64;
            let mut cards = Vec::new();
            let mut next_cid = || {
                let id = CardId(cid);
                cid += 1;
                id
            };

            let syphon_cid = next_cid();
            cards.push(SeedCard {
                card: syphon_cid,
                owner: active,
                destination: ObjectDestination::Hand,
                program: syphon.clone(),
            });
            let fleshbag_cid = next_cid();
            cards.push(SeedCard {
                card: fleshbag_cid,
                owner: active,
                destination: ObjectDestination::Hand,
                program: fleshbag.clone(),
            });
            let bolt_cid = next_cid();
            cards.push(SeedCard {
                card: bolt_cid,
                owner: active,
                destination: ObjectDestination::Hand,
                program: bolt.clone(),
            });
            // Every seat gets 1 Bear on BF, 2 Swamps in hand, and 5 Swamps in library.
            for logical in 0..4 {
                let s = seat(logical);
                cards.push(SeedCard {
                    card: next_cid(),
                    owner: s,
                    destination: ObjectDestination::Battlefield { controller: s },
                    program: bear.clone(),
                });
                for _ in 0..2 {
                    cards.push(SeedCard {
                        card: next_cid(),
                        owner: s,
                        destination: ObjectDestination::Hand,
                        program: swamp.clone(),
                    });
                }
                for _ in 0..5 {
                    cards.push(SeedCard {
                        card: next_cid(),
                        owner: s,
                        destination: ObjectDestination::LibraryTop,
                        program: swamp.clone(),
                    });
                }
            }

            let seats = vec![ALICE, BOB, CAROL, DAVE];
            let mut game = init_game(
                Arc::clone(&vocab),
                seats,
                active,
                cards,
                vec![
                    FloatingMana {
                        player: active,
                        mana_type: ManaType::Black,
                        amount: 7.into(),
                    },
                    FloatingMana {
                        player: active,
                        mana_type: ManaType::Red,
                        amount: 1.into(),
                    },
                ],
                40,
                Step::PrecombatMain,
            );

            // 1. Cast Syphon Mind (each other player discards; active draws 3).
            let s_id = find_obj(&game, syphon_cid);
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: active,
                    command: GameCommand::CastWithResources {
                        spell: s_id,
                        target: None,
                        payment: CastingPayment {
                            mana: Some(mana_pay(vec![(ManaType::Black, 4)])),
                            ..Default::default()
                        },
                    },
                })
                .expect("cast Syphon Mind")
                .into_state();
            let (g1, log1) = drive_to_empty_stack_logged(game, &vocab);
            game = g1;
            apnap_log.extend(log1.into_iter().map(to_logical));

            // 2. Cast Fleshbag Marauder (each player sacrifices a creature).
            let f_id = find_obj(&game, fleshbag_cid);
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: active,
                    command: GameCommand::CastWithResources {
                        spell: f_id,
                        target: None,
                        payment: CastingPayment {
                            mana: Some(mana_pay(vec![(ManaType::Black, 3)])),
                            ..Default::default()
                        },
                    },
                })
                .expect("cast Fleshbag Marauder")
                .into_state();
            let (g2, log2) = drive_to_empty_stack_logged(game, &vocab);
            game = g2;
            apnap_log.extend(log2.into_iter().map(to_logical));

            // 3. Cast Lightning Bolt targeting logical seat 2.
            let b_id = find_obj(&game, bolt_cid);
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: active,
                    command: GameCommand::CastWithResources {
                        spell: b_id,
                        target: Some(TargetRef::Player(target_opp)),
                        payment: CastingPayment {
                            mana: Some(mana_pay(vec![(ManaType::Red, 1)])),
                            ..Default::default()
                        },
                    },
                })
                .expect("cast Bolt")
                .into_state();
            let (g3, log3) = drive_to_empty_stack_logged(game, &vocab);
            game = g3;
            apnap_log.extend(log3.into_iter().map(to_logical));

            let snap = canonical_4p_snapshot(&game, rot, apnap_log);
            // Sanity check outcomes & APNAP prompt order happened!
            assert_eq!(snap.active_logical, 0);
            assert_eq!(snap.priority_logical, Some(0));
            assert!(
                !snap.apnap_decision_order.is_empty(),
                "expected recorded APNAP decision prompts"
            );
            assert_eq!(snap.seats[0].life, Some(40.into()));
            assert_eq!(snap.seats[2].life, Some(37.into()));
            assert_eq!(
                snap.seats[0].hand_count, 5,
                "2 initial + 3 drawn from Syphon Mind"
            );
            assert_eq!(snap.seats[1].hand_count, 1, "2 initial - 1 discarded");
            assert_eq!(
                snap.seats[1].battlefield_creatures.len(),
                0,
                "sacrificed Bears"
            );
            if let Some(ref base) = baseline {
                assert_eq!(
                    &snap, base,
                    "4-player seat-rotation symmetry violated at rotation {rot}"
                );
            } else {
                baseline = Some(snap);
            }
        }
    });
}

#[test]
fn metamorphic_illegal_command_atomic_rejection_fuzz() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let bolt = compile_card(
            &vocab,
            "Lightning Bolt",
            Some("{R}"),
            "Instant",
            "Lightning Bolt deals 3 damage to any target.",
            None,
        );
        let syphon = compile_card(
            &vocab,
            "Syphon Mind",
            Some("{3}{B}"),
            "Sorcery",
            "Each other player discards a card. You draw a card for each card discarded this way.",
            None,
        );
        let bogle = compile_card(
            &vocab,
            "Slippery Bogle",
            Some("{G/U}"),
            "Creature — Beast",
            "Hexproof (This creature can't be the target of spells or abilities your opponents control.)",
            Some(("1", "1")),
        );
        let bear = compile_card(
            &vocab,
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            Some(("2", "2")),
        );
        let mountain = compile_card(&vocab, "Mountain", None, "Basic Land — Mountain", "", None);
        let elf = compile_card(
            &vocab,
            "Llanowar Elves",
            Some("{G}"),
            "Creature — Elf Druid",
            "{T}: Add {G}.",
            Some(("1", "1")),
        );
        let elf_mana_ab = elf.mana[0].id;

        let mut game = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: bolt.clone(),
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: syphon,
                },
                SeedCard {
                    card: CardId(3),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: bogle,
                },
                SeedCard {
                    card: CardId(4),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: mountain.clone(),
                },
                SeedCard {
                    card: CardId(5),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: mountain.clone(),
                },
                SeedCard {
                    card: CardId(6),
                    owner: ALICE,
                    destination: ObjectDestination::Graveyard,
                    program: bolt,
                },
                SeedCard {
                    card: CardId(7),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: elf,
                },
                SeedCard {
                    card: CardId(8),
                    owner: ALICE,
                    destination: ObjectDestination::LibraryTop,
                    program: bear,
                },
            ],
            vec![
                FloatingMana {
                    player: ALICE,
                    mana_type: ManaType::Red,
                    amount: 1.into(),
                },
                FloatingMana {
                    player: ALICE,
                    mana_type: ManaType::Green,
                    amount: 1.into(),
                },
                FloatingMana {
                    player: ALICE,
                    mana_type: ManaType::Black,
                    amount: 4.into(),
                },
            ],
            20,
            Step::PrecombatMain,
        );

        // Play first Mountain and cast Llanowar Elves (entering summoning sick!).
        let m1 = find_obj(&game, CardId(4));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::PlayLand { land: m1 },
            })
            .expect("play first Mountain")
            .into_state();
        let elf_hand = find_obj(&game, CardId(7));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: elf_hand,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(mana_pay(vec![(ManaType::Green, 1)])),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Llanowar Elves")
            .into_state();
        game = resolve_all_simple(game, 16);

        let bolt_id = find_obj(&game, CardId(1));
        let syphon_id = find_obj(&game, CardId(2));
        let bogle_id = find_obj(&game, CardId(3));
        let m2 = find_obj(&game, CardId(5));
        let gy_bolt = find_obj(&game, CardId(6));
        let elf_bf = find_obj(&game, CardId(7));
        let lib_bear = find_obj(&game, CardId(8));

        let illegal_inputs: Vec<(&str, SeatId, GameCommand, &[&str])> = vec![
            // 1. Wrong actor passing priority
            (
                "wrong-actor-pass",
                BOB,
                GameCommand::Pass,
                &["Priority", "WrongActor", "NotPriorityHolder"],
            ),
            // 2. Targeting hexproof opponent creature with Bolt
            (
                "hexproof-target",
                ALICE,
                GameCommand::CastWithResources {
                    spell: bolt_id,
                    target: Some(TargetRef::Object(bogle_id)),
                    payment: CastingPayment {
                        mana: Some(mana_pay(vec![(ManaType::Red, 1)])),
                        ..Default::default()
                    },
                },
                &["Target", "Hexproof", "IllegalTarget"],
            ),
            // 3. Casting Bolt with missing target
            (
                "missing-target",
                ALICE,
                GameCommand::CastWithResources {
                    spell: bolt_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(mana_pay(vec![(ManaType::Red, 1)])),
                        ..Default::default()
                    },
                },
                &["Target", "MissingTarget"],
            ),
            // 4. Underpaying mana for Syphon Mind ({3}{B} paying only 1 Red)
            (
                "underpaid-mana",
                ALICE,
                GameCommand::CastWithResources {
                    spell: syphon_id,
                    target: None,
                    payment: CastingPayment {
                        mana: Some(mana_pay(vec![(ManaType::Red, 1)])),
                        ..Default::default()
                    },
                },
                &["Mana", "Payment", "Cost"],
            ),
            // 5. Casting Bolt with unowned color (Blue not in pool)
            (
                "unowned-mana-color",
                ALICE,
                GameCommand::CastWithResources {
                    spell: bolt_id,
                    target: Some(TargetRef::Player(BOB)),
                    payment: CastingPayment {
                        mana: Some(mana_pay(vec![(ManaType::Blue, 1)])),
                        ..Default::default()
                    },
                },
                &["Mana", "Pool", "Payment"],
            ),
            // 6. Second land play in same turn
            (
                "second-land-play",
                ALICE,
                GameCommand::PlayLand { land: m2 },
                &["Land", "Timing", "Limit"],
            ),
            // 7. Casting card from graveyard without flashback/permission
            (
                "cast-from-graveyard-illegal",
                ALICE,
                GameCommand::CastWithResources {
                    spell: gy_bolt,
                    target: Some(TargetRef::Player(BOB)),
                    payment: CastingPayment {
                        mana: Some(mana_pay(vec![(ManaType::Red, 1)])),
                        ..Default::default()
                    },
                },
                &["Zone", "Hand", "NotInHand", "Cast"],
            ),
            // 8. Casting card from library without permission
            (
                "cast-from-library-illegal",
                ALICE,
                GameCommand::CastWithResources {
                    spell: lib_bear,
                    target: None,
                    payment: CastingPayment::default(),
                },
                &["Zone", "Hand", "NotInHand", "Cast"],
            ),
            // 9. Tapping summoning-sick Llanowar Elves for mana
            (
                "summoning-sick-mana-tap",
                ALICE,
                GameCommand::ActivateMana {
                    source: elf_bf,
                    ability: ManaAbilityRef::Printed(elf_mana_ab),
                },
                &["Tap", "Summoning", "Restricted"],
            ),
            // 10. Playing a nonland spell as a land
            (
                "play-spell-as-land",
                ALICE,
                GameCommand::PlayLand { land: bolt_id },
                &["Land", "NotALand", "CardType"],
            ),
            // 11. Casting opponent's battlefield permanent
            (
                "cast-opponent-permanent",
                ALICE,
                GameCommand::CastWithResources {
                    spell: bogle_id,
                    target: None,
                    payment: CastingPayment::default(),
                },
                &["Zone", "Hand", "Owner", "Controller", "Cast"],
            ),
            // 12. Replying when no decision is pending
            (
                "spurious-decision-reply",
                ALICE,
                GameCommand::Reply {
                    decision: spellwake_engine::game::DecisionId(999),
                    choice: DecisionReply::OptionalEffect(OptionalEffectChoice::Decline),
                },
                &["NoDecision", "Decision"],
            ),
        ];

        for (label, actor, cmd, expected_tokens) in illegal_inputs {
            let before = game.clone();
            let before_dbg = format!("{before:?}");
            let res = game.advance(GameInput {
                basis: game.basis().clone(),
                actor,
                command: cmd,
            });
            let err = res.expect_err(&format!("Illegal command '{label}' MUST be rejected"));
            let err_dbg = format!("{err:?}");
            assert!(
                expected_tokens.iter().any(|tok| err_dbg.contains(tok)),
                "Illegal command '{label}' failed with unexpected error '{err_dbg}'; expected one of {expected_tokens:?}"
            );
            assert_eq!(game, before, "Atomic rejection violated on '{label}'");
            assert_eq!(format!("{game:?}"), before_dbg);
        }

        // 13. Sorcery cast while a spell is on the stack WITH full legal {3}{B} mana payment
        //     (proves rejection is strictly CR 307.1 sorcery timing, NOT insufficient mana).
        let with_stack = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: bolt_id,
                    target: Some(TargetRef::Player(BOB)),
                    payment: CastingPayment {
                        mana: Some(mana_pay(vec![(ManaType::Red, 1)])),
                        ..Default::default()
                    },
                },
            })
            .expect("cast Bolt onto stack")
            .into_state();
        let before_stack = with_stack.clone();
        let sorcery_on_stack = with_stack.advance(GameInput {
            basis: with_stack.basis().clone(),
            actor: ALICE,
            command: GameCommand::CastWithResources {
                spell: syphon_id,
                target: None,
                payment: CastingPayment {
                    mana: Some(mana_pay(vec![(ManaType::Black, 4)])),
                    ..Default::default()
                },
            },
        });
        let sorcery_err = sorcery_on_stack
            .expect_err("CR 307.1: Sorcery cast while stack is non-empty MUST be rejected");
        let sorcery_err_dbg = format!("{sorcery_err:?}");
        assert!(
            sorcery_err_dbg.contains("Timing")
                || sorcery_err_dbg.contains("Sorcery")
                || sorcery_err_dbg.contains("Stack"),
            "Expected CR 307.1 timing error for sorcery on non-empty stack, got: {sorcery_err_dbg}"
        );
        assert_eq!(with_stack, before_stack);
    });
}

#[test]
fn metamorphic_cr_613_dependency_and_timestamp_determinism() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let blood_moon = compile_card(
            &vocab,
            "Blood Moon",
            Some("{2}{R}"),
            "Enchantment",
            "Nonbasic lands are Mountains.",
            None,
        );
        let urborg = compile_card(
            &vocab,
            "Urborg, Tomb of Yawgmoth",
            None,
            "Legendary Land",
            "Each land is a Swamp in addition to its other land types.",
            None,
        );
        let pool = compile_card(
            &vocab,
            "Breeding Pool",
            None,
            "Land — Forest Island",
            "({T}: Add {G} or {U}.)\nAs this land enters, you may pay 2 life. If you don't, it enters tapped.",
            None,
        );
        let humility = compile_card(
            &vocab,
            "Humility",
            Some("{2}{W}{W}"),
            "Enchantment",
            "All creatures lose all abilities and have base power and toughness 1/1.",
            None,
        );
        let opalescence = compile_card(
            &vocab,
            "Opalescence",
            Some("{2}{W}{W}"),
            "Enchantment",
            "Each other non-Aura enchantment is a creature in addition to its other types and has base power and base toughness each equal to its mana value.",
            None,
        );

        // 1. CR 613.8 Dependency: Blood Moon + Urborg MUST yield identical nonbasic land subtypes
        //    (Mountain ONLY, NOT Swamp) regardless of which entered first!
        let run_moon_urborg = |moon_first: bool| -> (BTreeSet<LandType>, BTreeSet<LandType>) {
            let mut cards = vec![SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: pool.clone(),
            }];
            if moon_first {
                cards.push(SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: blood_moon.clone(),
                });
                cards.push(SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: urborg.clone(),
                });
            } else {
                cards.push(SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: urborg.clone(),
                });
                cards.push(SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: blood_moon.clone(),
                });
            }
            let game = init_game(
                Arc::clone(&vocab),
                vec![ALICE, BOB],
                ALICE,
                cards,
                vec![],
                20,
                Step::PrecombatMain,
            );
            let eval1 = game.execution().evaluated_characteristics().expect("eval1");
            let eval2 = game.execution().evaluated_characteristics().expect("eval2");
            assert_eq!(
                eval1, eval2,
                "evaluated_characteristics must be deterministic"
            );
            let pool_id = find_obj(&game, CardId(1));
            let urborg_id = find_obj(&game, CardId(3));
            let pool_lands = eval1.objects[&pool_id].current_land_subtypes.clone();
            let urborg_lands = eval1.objects[&urborg_id].current_land_subtypes.clone();
            (pool_lands, urborg_lands)
        };

        let (pool_a, urborg_a) = run_moon_urborg(true);
        let (pool_b, urborg_b) = run_moon_urborg(false);
        let only_mountain: BTreeSet<LandType> = [LandType::Mountain].into_iter().collect();
        assert_eq!(
            pool_a, only_mountain,
            "Blood Moon first: Breeding Pool must be only Mountain"
        );
        assert_eq!(
            urborg_a, only_mountain,
            "Blood Moon first: Urborg must be only Mountain"
        );
        assert_eq!(
            (pool_a, urborg_a),
            (pool_b, urborg_b),
            "CR 613.8: Blood Moon + Urborg dependency must override timestamp order"
        );

        // 2. Humility + Opalescence timestamp order (CR 613.7a):
        //    - Humility enters BEFORE Opalescence -> Opalescence's Layer 7b applies AFTER Humility -> Humility is 4/4!
        //    - Opalescence enters BEFORE Humility -> Humility's Layer 7b applies AFTER Opalescence -> Humility is 1/1!
        let run_humility_opal = |humility_first: bool| -> (RulesInteger, RulesInteger) {
            let cards = if humility_first {
                vec![
                    SeedCard {
                        card: CardId(1),
                        owner: ALICE,
                        destination: ObjectDestination::Battlefield { controller: ALICE },
                        program: humility.clone(),
                    },
                    SeedCard {
                        card: CardId(2),
                        owner: ALICE,
                        destination: ObjectDestination::Battlefield { controller: ALICE },
                        program: opalescence.clone(),
                    },
                ]
            } else {
                vec![
                    SeedCard {
                        card: CardId(2),
                        owner: ALICE,
                        destination: ObjectDestination::Battlefield { controller: ALICE },
                        program: opalescence.clone(),
                    },
                    SeedCard {
                        card: CardId(1),
                        owner: ALICE,
                        destination: ObjectDestination::Battlefield { controller: ALICE },
                        program: humility.clone(),
                    },
                ]
            };
            let game = init_game(
                Arc::clone(&vocab),
                vec![ALICE, BOB],
                ALICE,
                cards,
                vec![],
                20,
                Step::PrecombatMain,
            );
            let eval = game.execution().evaluated_characteristics().expect("eval");
            let hum_id = find_obj(&game, CardId(1));
            let pt = eval.objects[&hum_id]
                .power_toughness
                .as_ref()
                .expect("Humility animated as creature by Opalescence");
            (pt.derived.power.clone(), pt.derived.toughness.clone())
        };

        assert_eq!(
            run_humility_opal(true),
            (4.into(), 4.into()),
            "Humility before Opalescence -> Humility is 4/4"
        );
        assert_eq!(
            run_humility_opal(false),
            (1.into(), 1.into()),
            "Opalescence before Humility -> Humility is 1/1"
        );
    });
}

#[test]
fn metamorphic_mid_resolution_clone_and_replay_idempotence() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let thoughtseize = compile_card(
            &vocab,
            "Thoughtseize",
            Some("{B}"),
            "Sorcery",
            "Target player reveals their hand. You choose a nonland card from it. That player discards that card. You lose 2 life.",
            None,
        );
        let bear = compile_card(
            &vocab,
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            Some(("2", "2")),
        );
        let elf = compile_card(
            &vocab,
            "Llanowar Elves",
            Some("{G}"),
            "Creature — Elf Druid",
            "{T}: Add {G}.",
            Some(("1", "1")),
        );
        let swamp = compile_card(&vocab, "Swamp", None, "Basic Land — Swamp", "", None);

        let initial = init_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: thoughtseize,
                },
                SeedCard {
                    card: CardId(2),
                    owner: BOB,
                    destination: ObjectDestination::Hand,
                    program: bear,
                },
                SeedCard {
                    card: CardId(3),
                    owner: BOB,
                    destination: ObjectDestination::Hand,
                    program: elf,
                },
                SeedCard {
                    card: CardId(4),
                    owner: BOB,
                    destination: ObjectDestination::Hand,
                    program: swamp,
                },
            ],
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::Black,
                amount: 1.into(),
            }],
            20,
            Step::PrecombatMain,
        );

        let mut recorded: Vec<(SeatId, GameCommand)> = Vec::new();
        let ts_id = find_obj(&initial, CardId(1));
        let bear_id = find_obj(&initial, CardId(2));

        let cast_cmd = GameCommand::CastWithResources {
            spell: ts_id,
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: Some(mana_pay(vec![(ManaType::Black, 1)])),
                ..Default::default()
            },
        };
        recorded.push((ALICE, cast_cmd.clone()));
        let mut g = initial
            .advance(GameInput {
                basis: initial.basis().clone(),
                actor: ALICE,
                command: cast_cmd,
            })
            .expect("cast")
            .into_state();

        for actor in [ALICE, BOB] {
            recorded.push((actor, GameCommand::Pass));
            g = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor,
                    command: GameCommand::Pass,
                })
                .expect("pass")
                .into_state();
        }

        // Pause mid-resolution at pending PromptChoice, clone snapshot, advance BOTH identically.
        let dec = g
            .pending_decision()
            .expect("pending mid-resolution prompt")
            .clone();
        let snapshot = g.clone();
        let reply_cmd = GameCommand::Reply {
            decision: dec.id(),
            choice: DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![bear_id])),
        };
        recorded.push((ALICE, reply_cmd.clone()));

        let g_after = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: ALICE,
                command: reply_cmd.clone(),
            })
            .expect("advance original")
            .into_state();
        let snap_after = snapshot
            .advance(GameInput {
                basis: snapshot.basis().clone(),
                actor: ALICE,
                command: reply_cmd,
            })
            .expect("advance snapshot")
            .into_state();
        assert_eq!(
            g_after, snap_after,
            "Mid-resolution snapshot clone must yield identical state"
        );

        // Full replay from initial seed using recorded command log.
        let mut replayed = initial;
        for (actor, cmd) in recorded {
            replayed = replayed
                .advance(GameInput {
                    basis: replayed.basis().clone(),
                    actor,
                    command: cmd,
                })
                .expect("replay step")
                .into_state();
        }
        assert_eq!(
            replayed, g_after,
            "Deterministic command-log replay must reproduce exact final GameState"
        );
    });
}

// ============================================================================
// SECTION 3: REAL CRUCIBLE 18-DECK METAGAME SOAK (1v1 & 4-PLAYER FFA)
// ============================================================================

#[derive(Deserialize)]
struct CrucibleDeckFile {
    name: String,
    cards: Vec<CrucibleDeckEntry>,
}

#[derive(Deserialize)]
struct CrucibleDeckEntry {
    name: String,
    quantity: usize,
    #[serde(default = "default_main")]
    section: String,
}

fn default_main() -> String {
    "main".to_owned()
}

#[derive(Deserialize)]
struct ScryfallCard {
    name: String,
    #[serde(default = "default_layout")]
    layout: String,
    #[serde(default = "default_rarity")]
    rarity: String,
    #[serde(default)]
    mana_cost: Option<String>,
    #[serde(default)]
    type_line: Option<String>,
    #[serde(default)]
    oracle_text: Option<String>,
    #[serde(default)]
    power: Option<String>,
    #[serde(default)]
    toughness: Option<String>,
    #[serde(default)]
    loyalty: Option<String>,
    #[serde(default)]
    defense: Option<String>,
    #[serde(default)]
    color_indicator: Option<Vec<String>>,
    #[serde(default)]
    card_faces: Option<Vec<ScryfallFace>>,
}

#[derive(Deserialize)]
struct ScryfallFace {
    name: String,
    #[serde(default)]
    mana_cost: Option<String>,
    #[serde(default)]
    type_line: Option<String>,
    #[serde(default)]
    oracle_text: Option<String>,
    #[serde(default)]
    power: Option<String>,
    #[serde(default)]
    toughness: Option<String>,
    #[serde(default)]
    loyalty: Option<String>,
    #[serde(default)]
    defense: Option<String>,
    #[serde(default)]
    color_indicator: Option<Vec<String>>,
}

fn default_layout() -> String {
    "normal".to_owned()
}
fn default_rarity() -> String {
    "common".to_owned()
}

fn locate_scryfall_snapshot() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("SPELLWAKE_SCRYFALL_SNAPSHOT") {
        let pb = PathBuf::from(p);
        if pb.is_file() {
            return Some(pb);
        }
    }
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    let pb = PathBuf::from(home).join(".cache/sw-scryfall-seed/default-cards.jsonl.gz");
    pb.is_file().then_some(pb)
}

type CrucibleDeckList = Vec<(String, Vec<Program>)>;
static CRUCIBLE_DECKS_CACHE: OnceLock<Option<CrucibleDeckList>> = OnceLock::new();

fn cached_crucible_decks(vocab: &CreatureTypeVocabulary) -> Option<Vec<(String, Vec<Program>)>> {
    CRUCIBLE_DECKS_CACHE
        .get_or_init(|| load_crucible_decks(vocab))
        .clone()
}

fn load_crucible_decks(vocab: &CreatureTypeVocabulary) -> Option<Vec<(String, Vec<Program>)>> {
    let snapshot = locate_scryfall_snapshot()?;
    let decks_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../formats/crucible/decks");
    let mut deck_paths: Vec<PathBuf> = std::fs::read_dir(&decks_dir)
        .expect("read formats/crucible/decks")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("json"))
        .collect();
    deck_paths.sort();
    assert!(
        deck_paths.len() >= 18,
        "Expected >= 18 Crucible decks, found {}",
        deck_paths.len()
    );

    let mut raw_decks: Vec<CrucibleDeckFile> = Vec::new();
    let mut needed: BTreeSet<String> = BTreeSet::new();
    for path in &deck_paths {
        let text = std::fs::read_to_string(path).expect("read deck json");
        let parsed: CrucibleDeckFile = serde_json::from_str(&text).expect("parse deck json");
        for entry in &parsed.cards {
            if entry.section == "main" {
                needed.insert(entry.name.clone());
            }
        }
        raw_decks.push(parsed);
    }

    let mut compiled_map: BTreeMap<String, Program> = BTreeMap::new();
    let gz = GzDecoder::new(File::open(&snapshot).expect("open snapshot"));
    for line in BufReader::new(gz).lines() {
        let line = line.expect("read snapshot line");
        if line.trim().is_empty() {
            continue;
        }
        // Fast string pre-filter before full JSON parse.
        let Some(name_pos) = line.find("\"name\":\"") else {
            continue;
        };
        let rest = &line[name_pos + 8..];
        let Some(end_q) = rest.find('"') else {
            continue;
        };
        let raw_name = &rest[..end_q];
        if !needed.contains(raw_name) || compiled_map.contains_key(raw_name) {
            continue;
        }
        let Ok(card) = serde_json::from_str::<ScryfallCard>(&line) else {
            continue;
        };
        if !needed.contains(&card.name) || compiled_map.contains_key(&card.name) {
            continue;
        }
        let faces: Vec<CustomCardFaceRules> = if let Some(fs) = card.card_faces {
            fs.into_iter()
                .map(|f| CustomCardFaceRules {
                    name: f.name,
                    mana_cost: f.mana_cost.filter(|s| !s.is_empty()),
                    type_line: f.type_line.unwrap_or_default(),
                    oracle_text: f.oracle_text.unwrap_or_default(),
                    power: f.power,
                    toughness: f.toughness,
                    loyalty: f.loyalty,
                    defense: f.defense,
                    color_indicator: f.color_indicator,
                })
                .collect()
        } else {
            vec![CustomCardFaceRules {
                name: card.name.clone(),
                mana_cost: card.mana_cost.filter(|s| !s.is_empty()),
                type_line: card.type_line.unwrap_or_default(),
                oracle_text: card.oracle_text.unwrap_or_default(),
                power: card.power,
                toughness: card.toughness,
                loyalty: card.loyalty,
                defense: card.defense,
                color_indicator: card.color_indicator,
            }]
        };
        let input = CustomCardCompileInput {
            layout: card.layout,
            rarity: card.rarity,
            faces,
            set_plugin: None,
        };
        let res = compile_custom_card(&input, vocab);
        let prog = res.program.unwrap_or_else(|| {
            panic!(
                "Crucible card '{}' failed to compile: {:?}",
                card.name, res.report
            )
        });
        prog.validate(vocab)
            .unwrap_or_else(|e| panic!("Crucible card '{}' failed validate: {e:?}", card.name));
        compiled_map.insert(card.name, *prog);
        if compiled_map.len() == needed.len() {
            break;
        }
    }
    assert_eq!(
        compiled_map.len(),
        needed.len(),
        "Every Crucible deck card must exist & compile (found {}/{})",
        compiled_map.len(),
        needed.len()
    );

    let decks = raw_decks
        .into_iter()
        .map(|d| {
            let mut list = Vec::new();
            for entry in d.cards {
                if entry.section == "main" {
                    let prog = compiled_map
                        .get(&entry.name)
                        .unwrap_or_else(|| panic!("missing compiled {}", entry.name));
                    for _ in 0..entry.quantity {
                        list.push(prog.clone());
                    }
                }
            }
            (d.name, list)
        })
        .collect();
    Some(decks)
}

struct XorShift64(u64);
impl XorShift64 {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn shuffle<T>(&mut self, slice: &mut [T]) {
        for i in (1..slice.len()).rev() {
            let j = (self.next() as usize) % (i + 1);
            slice.swap(i, j);
        }
    }
}

fn program_for_object(game: &GameState, obj_id: ObjectId) -> Option<&Program> {
    let cid = game.execution().window().cards().get(obj_id)?.card_id()?;
    game.execution()
        .programs()
        .find_map(|(id, p)| (id == cid).then_some(p))
}

fn build_candidate_replies(
    frame: &RuleFrame,
    vocab: &CreatureTypeVocabulary,
    chooser: SeatId,
) -> Vec<DecisionReply> {
    let mut out = Vec::new();
    match frame {
        RuleFrame::PromptChoice(f) => match &f.domain {
            ResolvedPromptDomain::Objects {
                candidates,
                min,
                max,
                ..
            } => {
                let lo = (*min).min(candidates.len());
                let hi = (*max).min(candidates.len());
                out.push(DecisionReply::PromptChoice(PromptChoiceReply::Objects(
                    candidates.iter().take(lo).copied().collect(),
                )));
                out.push(DecisionReply::PromptChoice(PromptChoiceReply::Objects(
                    candidates.iter().take(hi).copied().collect(),
                )));
            }
            ResolvedPromptDomain::Players {
                candidates,
                min,
                max,
            } => {
                let lo = usize::from(*min).min(candidates.len());
                let hi = usize::from(*max).min(candidates.len());
                out.push(DecisionReply::PromptChoice(PromptChoiceReply::Players(
                    candidates.iter().take(lo).copied().collect(),
                )));
                out.push(DecisionReply::PromptChoice(PromptChoiceReply::Players(
                    candidates.iter().take(hi).copied().collect(),
                )));
            }
            ResolvedPromptDomain::Options { labels, min, .. } => {
                if let Some(stop_idx) = labels.iter().position(|l| {
                    let low = l.to_ascii_lowercase();
                    low == "stop" || low == "no" || low.contains("decline")
                }) {
                    out.push(DecisionReply::PromptChoice(PromptChoiceReply::Options(
                        vec![stop_idx as u8],
                    )));
                }
                let take = usize::from(*min).min(labels.len());
                out.push(DecisionReply::PromptChoice(PromptChoiceReply::Options(
                    (0..take).map(|i| i as u8).collect(),
                )));
            }
            ResolvedPromptDomain::Color { allowed } => {
                if let Some(&c) = allowed.iter().next() {
                    out.push(DecisionReply::PromptChoice(PromptChoiceReply::Color(c)));
                }
            }
            ResolvedPromptDomain::CardType { allowed } => {
                if let Some(&ct) = allowed.first() {
                    out.push(DecisionReply::PromptChoice(PromptChoiceReply::CardType(ct)));
                }
            }
            ResolvedPromptDomain::CreatureType { allowed } => {
                if let Some(&ct) = allowed.first() {
                    out.push(DecisionReply::PromptChoice(
                        PromptChoiceReply::CreatureType(ct),
                    ));
                }
            }
            ResolvedPromptDomain::BasicLandType { allowed } => {
                if let Some(&blt) = allowed.first() {
                    out.push(DecisionReply::PromptChoice(
                        PromptChoiceReply::BasicLandType(blt),
                    ));
                }
            }
            ResolvedPromptDomain::Number { min, .. } => {
                out.push(DecisionReply::PromptChoice(PromptChoiceReply::Number(
                    min.clone(),
                )));
            }
            ResolvedPromptDomain::CardName { .. } => {
                out.push(DecisionReply::PromptChoice(PromptChoiceReply::CardName(
                    "Island".to_owned(),
                )));
            }
            ResolvedPromptDomain::Targets {
                candidates,
                min,
                max,
            } => {
                let take = (*min).min(*max).min(candidates.len());
                out.push(DecisionReply::PromptChoice(PromptChoiceReply::Targets(
                    candidates.iter().take(take).copied().collect(),
                )));
            }
            _ => {}
        },
        RuleFrame::EntryChoice(f) => {
            let wrap = DecisionReply::EntryChoice;
            match f.rule() {
                EntryTap::UnlessPayLife(_) => {
                    out.push(wrap(EntryChoice::PayLife(false)));
                    out.push(wrap(EntryChoice::PayLife(true)));
                }
                EntryTap::ChooseColor | EntryTap::AlwaysChooseColor => {
                    out.push(wrap(EntryChoice::Color(ManaType::Green)));
                }
                EntryTap::ChooseCreatureType => {
                    if let Some(ct) = vocab
                        .resolve_label("Human")
                        .or_else(|| vocab.resolve_label("Bear"))
                    {
                        out.push(wrap(EntryChoice::CreatureType(ct)));
                    }
                }
                EntryTap::ChooseOpponent | EntryTap::ChoosePlayer => {
                    let opp = if chooser == ALICE { BOB } else { ALICE };
                    out.push(wrap(EntryChoice::Opponent(opp)));
                    out.push(wrap(EntryChoice::Opponent(chooser)));
                }
                EntryTap::ChoosePermanent { .. } => {
                    if let Some(&obj) = f.eligible_reveals().first() {
                        out.push(wrap(EntryChoice::Reveal(Some(obj))));
                    }
                    out.push(wrap(EntryChoice::Reveal(None)));
                }
                _ => {
                    out.push(wrap(EntryChoice::Reveal(None)));
                    out.push(wrap(EntryChoice::PayLife(false)));
                    out.push(wrap(EntryChoice::OptionIndex(0)));
                    out.push(wrap(EntryChoice::Color(ManaType::Green)));
                }
            }
        }
        RuleFrame::OptionalEffect(_) => {
            out.push(DecisionReply::OptionalEffect(OptionalEffectChoice::Decline));
            out.push(DecisionReply::OptionalEffect(OptionalEffectChoice::Take));
        }
        RuleFrame::ResolutionPayment(_) => {
            out.push(DecisionReply::ResolutionPayment(
                ResolutionPaymentReply::Decline,
            ));
        }
        RuleFrame::TriggerTarget(tgt) => {
            if let Some((min, _)) = tgt
                .permanent_target_bounds()
                .or_else(|| tgt.ordered_any_target_bounds())
            {
                let cands: Vec<TargetRef> = tgt.domain().iter().take(min).copied().collect();
                out.push(DecisionReply::TriggerPermanentTargets(cands));
            }
            if let Some(&first) = tgt.domain().first() {
                out.push(DecisionReply::TriggerTarget(first));
            }
        }
        RuleFrame::Triggers(order) => {
            out.push(DecisionReply::OrderTriggers(order.instances().to_vec()));
        }
        RuleFrame::ZoneReplacement(_) => {
            out.push(DecisionReply::ZoneReplacement(
                ZoneReplacementReply::EntryCopy(None),
            ));
        }
        RuleFrame::ReplacementChooser(rc) => {
            if let Some(&seat) = rc.candidates().first() {
                out.push(DecisionReply::ReplacementChooser(seat));
            }
        }
        RuleFrame::ResolutionSelect(rs) => {
            let mut cands = rs.domain().to_vec();
            cands.truncate(rs.required().min(cands.len()));
            out.push(DecisionReply::SelectResolution(cands));
        }
        RuleFrame::ResolutionGraveyardOrder(rgo) => {
            out.push(DecisionReply::OrderResolutionGraveyard(
                rgo.domain().to_vec(),
            ));
        }
        RuleFrame::LibraryTop(lt) => match lt.kind() {
            LibraryChoiceKind::Scry => {
                out.push(DecisionReply::LibraryTop(LibraryTopReply::Scry {
                    top_first: lt.domain_top_first().to_vec(),
                    bottom_top_first: Vec::new(),
                }));
            }
            LibraryChoiceKind::Surveil => {
                out.push(DecisionReply::LibraryTop(LibraryTopReply::Surveil {
                    top_first: lt.domain_top_first().to_vec(),
                    to_graveyard: Vec::new(),
                }));
            }
            LibraryChoiceKind::Search => {
                out.push(DecisionReply::LibraryTop(LibraryTopReply::Search {
                    selected: lt.eligible_results().first().copied(),
                }));
                out.push(DecisionReply::LibraryTop(LibraryTopReply::Search {
                    selected: None,
                }));
            }
        },
        RuleFrame::Combat(combat) => match combat {
            CombatDecision::Attackers(atk) => {
                if let Some(&def) = atk.defenders().first() {
                    let decls: Vec<AttackDeclaration> = atk
                        .eligible_attackers()
                        .iter()
                        .take(2)
                        .map(|&attacker| AttackDeclaration {
                            attacker,
                            defender: def,
                            defending_planeswalker: None,
                        })
                        .collect();
                    out.push(DecisionReply::DeclareAttackers(decls));
                }
                out.push(DecisionReply::DeclareAttackers(Vec::new()));
            }
            CombatDecision::Blockers(blk) => {
                if let (Some(&b), Some(&a)) =
                    (blk.eligible_blockers().first(), blk.attackers().first())
                {
                    out.push(DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                        blocker: b,
                        attacker: a,
                    }]));
                }
                out.push(DecisionReply::DeclareBlockers(Vec::new()));
            }
            CombatDecision::DamageAssignments(frame) => {
                let mut assigns = Vec::new();
                for dom in frame.domains() {
                    let rem = dom.power().to_usize().unwrap_or(0) as i64;
                    if rem > 0
                        && let Some(&first) = dom.recipients().first()
                    {
                        assigns.push(CombatDamageAssignment {
                            source: dom.source(),
                            target: first,
                            amount: RulesInteger::from(rem),
                        });
                    }
                }
                out.push(DecisionReply::AssignCombatDamage(assigns));
            }
        },
        RuleFrame::Checks(check) => match check {
            CheckDecision::CleanupDiscard(d) | CheckDecision::CleanupSelect(d) => {
                let mut hand = d.domain().to_vec();
                hand.truncate(d.required().min(hand.len()));
                out.push(DecisionReply::Discard(hand));
            }
            CheckDecision::Legend(frame) => {
                if let Some(conflict) = frame.conflicts().first()
                    && let Some(&keep) = conflict.domain().first()
                {
                    out.push(DecisionReply::KeepLegend {
                        conflict: conflict.id(),
                        keep,
                    });
                }
            }
            CheckDecision::GraveyardOrder(og) => {
                out.push(DecisionReply::OrderGraveyard(og.domain().to_vec()));
            }
            _ => {}
        },
        RuleFrame::ManaColor(mc) => {
            if let Some(&c) = mc.colors().iter().next() {
                out.push(DecisionReply::ManaColor(c));
            }
        }
        RuleFrame::ResolutionManaColor(rmc) => {
            if let Some(&c) = rmc.colors().iter().next() {
                out.push(DecisionReply::ManaColor(c));
            }
        }
        RuleFrame::OptionIndex(oi) => {
            for idx in 0..oi.labels().len().min(3) {
                out.push(DecisionReply::OptionIndex(idx as u8));
            }
        }
        RuleFrame::TimestampOrder(ts) => {
            out.push(DecisionReply::TimestampOrder(
                ts.members().iter().map(|m| m.member).collect(),
            ));
        }
        _ => {}
    }
    out
}

fn answer_pending_decision(
    game: GameState,
    decision_id: DecisionId,
    chooser: SeatId,
    frame: &RuleFrame,
    vocab: &CreatureTypeVocabulary,
) -> Result<GameState, String> {
    let candidates = build_candidate_replies(frame, vocab, chooser);
    let mut last_err = None;
    for choice in candidates {
        match game.advance(GameInput {
            basis: game.basis().clone(),
            actor: chooser,
            command: GameCommand::Reply {
                decision: decision_id,
                choice,
            },
        }) {
            Ok(tr) => return Ok(tr.into_state()),
            Err(e) => last_err = Some(format!("{e:?}")),
        }
    }
    Err(format!(
        "no legal reply for {frame:?}; last_err={last_err:?}"
    ))
}

fn drive_to_empty_stack_logged(
    mut game: GameState,
    vocab: &CreatureTypeVocabulary,
) -> (GameState, Vec<SeatId>) {
    let mut choosers = Vec::new();
    let mut drained = false;
    for _ in 0..96 {
        if game.outcome().is_some() {
            drained = true;
            break;
        }
        if let Some(dec) = game.pending_decision().cloned() {
            choosers.push(dec.chooser());
            game = answer_pending_decision(game, dec.id(), dec.chooser(), dec.frame(), vocab)
                .expect("prompt reply");
            continue;
        }
        let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
            game.execution().window().phase()
        else {
            panic!(
                "drive_to_empty_stack encountered unexpected non-priority phase: {:?}",
                game.execution().window().phase()
            );
        };
        if game.execution().window().entries().is_empty() {
            drained = true;
            break;
        }
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: holder,
                command: GameCommand::Pass,
            })
            .expect("pass")
            .into_state();
    }
    assert!(
        drained && (game.outcome().is_some() || game.execution().window().entries().is_empty()),
        "drive_to_empty_stack_logged did not drain within 96 iterations"
    );
    (game, choosers)
}

fn collect_nontoken_card_ids(game: &GameState) -> BTreeSet<CardId> {
    game.execution()
        .window()
        .cards()
        .iter()
        .filter_map(|o| o.card_id())
        .collect()
}

#[derive(Default, Debug, Clone, Copy)]
struct SoakStats {
    steps: usize,
    lands_played: usize,
    mana_activations: usize,
    spells_cast: usize,
    ability_activations: usize,
    attacks_declared: usize,
    blocks_declared: usize,
}

impl SoakStats {
    fn add_assign(&mut self, other: SoakStats) {
        self.steps += other.steps;
        self.lands_played += other.lands_played;
        self.mana_activations += other.mana_activations;
        self.spells_cast += other.spells_cast;
        self.ability_activations += other.ability_activations;
        self.attacks_declared += other.attacks_declared;
        self.blocks_declared += other.blocks_declared;
    }
}

fn try_pick_legal_action(
    game: &GameState,
    holder: SeatId,
    seats: &[SeatId],
    rng: &mut XorShift64,
) -> Option<GameCommand> {
    let cards = game.execution().window().cards();
    let eval = game.execution().evaluated_characteristics().ok()?;
    let active = game.execution().window().active_player();
    let is_main = matches!(
        game.turn().map(|t| t.position().step),
        Some(Step::PrecombatMain | Step::PostcombatMain)
    );
    let stack_empty = game.execution().window().entries().is_empty();

    // 1. Try playing a land from hand in main phase.
    if holder == active && is_main && stack_empty {
        for obj in cards.iter() {
            if obj.zone() == ObjectZone::Hand(holder)
                && let Some(c) = eval.objects.get(&obj.id())
                && c.current_types.contains(&CardType::Land)
            {
                let cmd = GameCommand::PlayLand { land: obj.id() };
                if game
                    .advance(GameInput {
                        basis: game.basis().clone(),
                        actor: holder,
                        command: cmd.clone(),
                    })
                    .is_ok()
                {
                    return Some(cmd);
                }
            }
        }
    }

    let opp = seats
        .iter()
        .copied()
        .find(|&s| s != holder)
        .unwrap_or(holder);

    // 2. Try casting a nonland spell from hand using already-available floating mana first.
    let mut hand_spells: Vec<ObjectId> = cards
        .iter()
        .filter(|o| {
            o.zone() == ObjectZone::Hand(holder)
                && eval
                    .objects
                    .get(&o.id())
                    .is_some_and(|c| !c.current_types.contains(&CardType::Land))
        })
        .map(|o| o.id())
        .collect();
    rng.shuffle(&mut hand_spells);

    for &spell_id in &hand_spells {
        let Some(prog) = program_for_object(game, spell_id) else {
            continue;
        };
        let cost = match &prog.kind {
            ProgramKind::Spell(sp) => Some(&sp.cost),
            ProgramKind::Permanent(pm) => pm.casting_cost.as_ref(),
        };
        let Some(cost) = cost else {
            continue;
        };
        let Some(payment) = build_available_mana_payment(game, holder, cost) else {
            continue;
        };
        let target_candidates: Vec<Option<TargetRef>> = match &prog.kind {
            ProgramKind::Permanent(_) => vec![None],
            ProgramKind::Spell(sp) => match &*sp.body.target {
                BodyTarget::None => vec![None],
                BodyTarget::Player { .. } => {
                    vec![
                        Some(TargetRef::Player(opp)),
                        Some(TargetRef::Player(holder)),
                    ]
                }
                BodyTarget::AnyTarget(_) => {
                    let mut cands = vec![Some(TargetRef::Player(opp))];
                    for o in cards.iter() {
                        if o.zone() == ObjectZone::Battlefield {
                            cands.push(Some(TargetRef::Object(o.id())));
                        }
                    }
                    cands
                }
                BodyTarget::Object { zone, .. } => cards
                    .iter()
                    .filter(|o| match zone {
                        TargetZone::Battlefield => o.zone() == ObjectZone::Battlefield,
                        TargetZone::OwnGraveyard | TargetZone::AnyGraveyard { .. } => {
                            matches!(o.zone(), ObjectZone::Graveyard(_))
                        }
                        _ => o.zone() == ObjectZone::Battlefield,
                    })
                    .take(6)
                    .map(|o| Some(TargetRef::Object(o.id())))
                    .collect(),
                _ => vec![None],
            },
        };
        for target in target_candidates {
            let cmd = GameCommand::CastWithResources {
                spell: spell_id,
                target,
                payment: CastingPayment {
                    mana: Some(payment.clone()),
                    ..Default::default()
                },
            };
            if game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: holder,
                    command: cmd.clone(),
                })
                .is_ok()
            {
                return Some(cmd);
            }
        }
    }

    // 3. Only inside our own Main phase (when sorceries/creatures are castable), tap an untapped
    //    mana source — covering BOTH intrinsic `ManaAbilityRef::BasicLand` (Plains/Island/Swamp/
    //    Mountain/Forest) AND printed `ManaAbilityRef::Printed` mana abilities!
    if holder == active && is_main && stack_empty && !hand_spells.is_empty() {
        for obj in cards.iter() {
            if obj.zone() == ObjectZone::Battlefield
                && obj.controller() == Some(holder)
                && obj.tapped() == Some(false)
                && let Some(c) = eval.objects.get(&obj.id())
            {
                for lt in &c.current_land_subtypes {
                    if let Some(basic) = lt.basic() {
                        let cmd = GameCommand::ActivateMana {
                            source: obj.id(),
                            ability: ManaAbilityRef::BasicLand(basic),
                        };
                        if game
                            .advance(GameInput {
                                basis: game.basis().clone(),
                                actor: holder,
                                command: cmd.clone(),
                            })
                            .is_ok()
                        {
                            return Some(cmd);
                        }
                    }
                }
                if let Some(p) = program_for_object(game, obj.id()) {
                    for ma in &p.mana {
                        let cmd = GameCommand::ActivateMana {
                            source: obj.id(),
                            ability: ManaAbilityRef::Printed(ma.id),
                        };
                        if game
                            .advance(GameInput {
                                basis: game.basis().clone(),
                                actor: holder,
                                command: cmd.clone(),
                            })
                            .is_ok()
                        {
                            return Some(cmd);
                        }
                    }
                }
            }
        }
    }

    // 4. Try activating a legal non-mana activated ability on a controlled permanent when
    //    affordable with currently floating mana (or zero-mana abilities).
    if holder == active && is_main && stack_empty {
        for obj in cards.iter() {
            if obj.zone() != ObjectZone::Battlefield || obj.controller() != Some(holder) {
                continue;
            }
            let Some(p) = program_for_object(game, obj.id()) else {
                continue;
            };
            for ab in &p.activated {
                let pay = if !ab.mana_cost.generic.is_positive() && ab.mana_cost.required.is_empty()
                {
                    None
                } else {
                    match build_available_mana_payment(game, holder, &ab.mana_cost) {
                        Some(mp) => Some(mp),
                        None => continue,
                    }
                };
                let cmd = match &*ab.body.target {
                    BodyTarget::None => GameCommand::ActivateUntargetedAbility {
                        source: obj.id(),
                        ability: ab.id,
                        payment: pay,
                    },
                    BodyTarget::Player { .. } | BodyTarget::AnyTarget(_) => {
                        GameCommand::ActivateAbility {
                            source: obj.id(),
                            ability: ab.id,
                            target: TargetRef::Player(opp),
                            payment: pay,
                        }
                    }
                    _ => continue,
                };
                if game
                    .advance(GameInput {
                        basis: game.basis().clone(),
                        actor: holder,
                        command: cmd.clone(),
                    })
                    .is_ok()
                {
                    return Some(cmd);
                }
            }
        }
    }

    None
}

fn build_available_mana_payment(
    game: &GameState,
    seat: SeatId,
    cost: &spellwake_engine::mana::ManaCost,
) -> Option<ManaPayment> {
    let mut pool: BTreeMap<ManaType, usize> = BTreeMap::new();
    for mt in [
        ManaType::White,
        ManaType::Blue,
        ManaType::Black,
        ManaType::Red,
        ManaType::Green,
        ManaType::Colourless,
    ] {
        let amt = game.execution().mana(seat, mt);
        let n = amt.to_usize().unwrap_or(0);
        if n > 0 {
            pool.insert(mt, n);
        }
    }
    let mut spend: BTreeMap<ManaType, usize> = BTreeMap::new();
    for (mt, req) in &cost.required {
        let need = req.to_usize().unwrap_or(0);
        let have = pool.get(mt).copied().unwrap_or(0);
        if have < need {
            return None;
        }
        *pool.entry(*mt).or_insert(0) -= need;
        *spend.entry(*mt).or_insert(0) += need;
    }
    let mut rem_generic = cost.generic.to_usize().unwrap_or(0);
    for mt in [
        ManaType::Colourless,
        ManaType::White,
        ManaType::Blue,
        ManaType::Black,
        ManaType::Red,
        ManaType::Green,
    ] {
        if rem_generic == 0 {
            break;
        }
        let have = pool.get(&mt).copied().unwrap_or(0);
        let use_amt = have.min(rem_generic);
        if use_amt > 0 {
            *pool.entry(mt).or_insert(0) -= use_amt;
            *spend.entry(mt).or_insert(0) += use_amt;
            rem_generic -= use_amt;
        }
    }
    if rem_generic > 0 {
        return None;
    }
    Some(ManaPayment {
        spend: spend
            .into_iter()
            .filter(|(_, a)| *a > 0)
            .map(|(mana_type, amount)| ManaSpend {
                mana_type,
                amount: RulesInteger::from_usize(amount),
            })
            .collect(),
        from_lots: BTreeMap::new(),
    })
}

fn assert_live_state_invariants(
    game: &GameState,
    initial_ids: &BTreeSet<CardId>,
    match_label: &str,
    seed_val: u64,
    phase_tag: &str,
) {
    let cur_ids = collect_nontoken_card_ids(game);
    assert_eq!(
        &cur_ids, initial_ids,
        "[{match_label} seed={seed_val} {phase_tag}] Non-token CardId identity set conservation violated!"
    );
    game.execution()
        .evaluated_characteristics()
        .unwrap_or_else(|e| {
            panic!(
                "[{match_label} seed={seed_val} {phase_tag}] Characteristic invariant fault: {e:?}"
            )
        });
}

fn run_soak_match(
    vocab: &Arc<CreatureTypeVocabulary>,
    seat_decks: Vec<(SeatId, Vec<Program>)>,
    seed_val: u64,
    max_steps: usize,
    match_label: &str,
) -> SoakStats {
    let mut rng = XorShift64(seed_val);
    let seats: Vec<SeatId> = seat_decks.iter().map(|(s, _)| *s).collect();
    let mut cards = Vec::new();
    let mut next_cid = 1u64;
    for (seat, mut deck) in seat_decks {
        rng.shuffle(&mut deck);
        for (idx, prog) in deck.into_iter().enumerate() {
            let dest = if idx < 7 {
                ObjectDestination::Hand
            } else {
                ObjectDestination::LibraryTop
            };
            cards.push(SeedCard {
                card: CardId(next_cid),
                owner: seat,
                destination: dest,
                program: prog,
            });
            next_cid += 1;
        }
    }
    let initial = init_game(
        Arc::clone(vocab),
        seats.clone(),
        seats[0],
        cards,
        vec![],
        if seats.len() > 2 { 40 } else { 20 },
        Step::PrecombatMain,
    );
    let initial_ids = collect_nontoken_card_ids(&initial);
    let mut game = initial.clone();
    let mut history: Vec<(SeatId, GameCommand)> = Vec::new();
    let mut stats = SoakStats::default();

    for step in 0..max_steps {
        if game.outcome().is_some() {
            break;
        }
        assert_live_state_invariants(
            &game,
            &initial_ids,
            match_label,
            seed_val,
            &format!("step={step}"),
        );

        if let Some(dec) = game.pending_decision().cloned() {
            let chooser = dec.chooser();
            let candidates = build_candidate_replies(dec.frame(), vocab, chooser);
            let mut advanced = None;
            let mut last_err = None;
            for choice in candidates {
                let is_attack =
                    matches!(&choice, DecisionReply::DeclareAttackers(v) if !v.is_empty());
                let is_block =
                    matches!(&choice, DecisionReply::DeclareBlockers(v) if !v.is_empty());
                let cmd = GameCommand::Reply {
                    decision: dec.id(),
                    choice,
                };
                match game.advance(GameInput {
                    basis: game.basis().clone(),
                    actor: chooser,
                    command: cmd.clone(),
                }) {
                    Ok(tr) => {
                        if is_attack {
                            stats.attacks_declared += 1;
                        }
                        if is_block {
                            stats.blocks_declared += 1;
                        }
                        advanced = Some((chooser, cmd, tr.into_state()));
                        break;
                    }
                    Err(e) => last_err = Some(e),
                }
            }
            let Some((actor, cmd, next)) = advanced else {
                panic!(
                    "[{match_label} seed={seed_val} step={step}] Prompt stall on {:?}; last_err={last_err:?}",
                    dec.frame()
                );
            };
            history.push((actor, cmd));
            game = next;
            continue;
        }

        let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
            game.execution().window().phase()
        else {
            panic!(
                "[{match_label} seed={seed_val} step={step}] Unexpected non-priority phase without game outcome: {:?}",
                game.execution().window().phase()
            );
        };
        let cmd = if let Some(act) = try_pick_legal_action(&game, holder, &seats, &mut rng) {
            match &act {
                GameCommand::PlayLand { .. } => stats.lands_played += 1,
                GameCommand::ActivateMana { .. } => stats.mana_activations += 1,
                GameCommand::CastWithResources { .. } => stats.spells_cast += 1,
                GameCommand::ActivateUntargetedAbility { .. }
                | GameCommand::ActivateAbility { .. } => stats.ability_activations += 1,
                _ => {}
            }
            act
        } else {
            GameCommand::Pass
        };
        history.push((holder, cmd.clone()));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: holder,
                command: cmd,
            })
            .unwrap_or_else(|e| {
                panic!("[{match_label} seed={seed_val} step={step}] Advance failed: {e:?}")
            })
            .into_state();
    }

    // Bounded final drain: ensure no unresolved stack entries or pending decisions remain at end.
    let mut drained = false;
    for drain_step in 0..96 {
        if game.outcome().is_some() {
            drained = true;
            break;
        }
        if let Some(dec) = game.pending_decision().cloned() {
            let chooser = dec.chooser();
            let candidates = build_candidate_replies(dec.frame(), vocab, chooser);
            let mut advanced = None;
            let mut last_err = None;
            for choice in candidates {
                let cmd = GameCommand::Reply {
                    decision: dec.id(),
                    choice,
                };
                match game.advance(GameInput {
                    basis: game.basis().clone(),
                    actor: chooser,
                    command: cmd.clone(),
                }) {
                    Ok(tr) => {
                        advanced = Some((chooser, cmd, tr.into_state()));
                        break;
                    }
                    Err(e) => last_err = Some(e),
                }
            }
            let Some((actor, cmd, next)) = advanced else {
                panic!(
                    "[{match_label} seed={seed_val} drain={drain_step}] Prompt stall during drain on {:?}; last_err={last_err:?}",
                    dec.frame()
                );
            };
            history.push((actor, cmd));
            game = next;
            continue;
        }
        let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
            game.execution().window().phase()
        else {
            panic!(
                "[{match_label} seed={seed_val} drain={drain_step}] Unexpected non-priority phase during drain: {:?}",
                game.execution().window().phase()
            );
        };
        if game.execution().window().entries().is_empty() {
            drained = true;
            break;
        }
        history.push((holder, GameCommand::Pass));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: holder,
                command: GameCommand::Pass,
            })
            .unwrap_or_else(|e| {
                panic!(
                    "[{match_label} seed={seed_val} drain={drain_step}] Drain pass failed: {e:?}"
                )
            })
            .into_state();
    }
    assert!(
        drained
            && (game.outcome().is_some()
                || (game.execution().window().entries().is_empty()
                    && game.pending_decision().is_none())),
        "[{match_label} seed={seed_val}] Final bounded drain failed to settle stack/prompts"
    );

    // Final-state invariants after the last transition!
    assert_live_state_invariants(&game, &initial_ids, match_label, seed_val, "final");

    // Exact deterministic replay from initial seed.
    let mut replayed = initial;
    for (i, (actor, cmd)) in history.iter().enumerate() {
        replayed = replayed
            .advance(GameInput {
                basis: replayed.basis().clone(),
                actor: *actor,
                command: cmd.clone(),
            })
            .unwrap_or_else(|e| {
                panic!("[{match_label} seed={seed_val}] Replay step {i} failed: {e:?}")
            })
            .into_state();
    }
    assert_eq!(
        replayed, game,
        "[{match_label} seed={seed_val}] Replay divergence detected!"
    );

    stats.steps = history.len();
    stats
}

fn synthetic_soak_decks(vocab: &CreatureTypeVocabulary) -> Vec<(String, Vec<Program>)> {
    let mountain = compile_card(vocab, "Mountain", None, "Basic Land — Mountain", "", None);
    let forest = compile_card(vocab, "Forest", None, "Basic Land — Forest", "", None);
    let bolt = compile_card(
        vocab,
        "Lightning Bolt",
        Some("{R}"),
        "Instant",
        "Lightning Bolt deals 3 damage to any target.",
        None,
    );
    let bear = compile_card(
        vocab,
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );
    let mut red = Vec::new();
    let mut green = Vec::new();
    for _ in 0..24 {
        red.push(mountain.clone());
        green.push(forest.clone());
    }
    for _ in 0..36 {
        red.push(bolt.clone());
        green.push(bear.clone());
    }
    vec![
        ("Synthetic Red".into(), red),
        ("Synthetic Green".into(), green),
    ]
}

/// Self-contained synthetic soak smoke test (always runnable in CI without a Scryfall snapshot).
#[test]
fn synthetic_soak_smoke_with_conservation_and_replay() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let decks = synthetic_soak_decks(&vocab);
        let stats = run_soak_match(
            &vocab,
            vec![(ALICE, decks[0].1.clone()), (BOB, decks[1].1.clone())],
            0x5110_0001,
            180,
            "synthetic:Red_vs_Green",
        );
        assert!(stats.lands_played > 0, "expected lands played: {stats:?}");
        assert!(
            stats.mana_activations > 0,
            "expected basic-land mana activations: {stats:?}"
        );
        assert!(
            stats.spells_cast > 0,
            "expected real spells cast: {stats:?}"
        );
        assert!(
            stats.attacks_declared > 0,
            "expected combat attacks declared: {stats:?}"
        );
        eprintln!("Synthetic soak smoke passed: {stats:?}");
    });
}

/// Real Crucible 18-deck 1v1 qualification soak (REQUIRES local Scryfall snapshot — run with `--ignored`).
#[test]
#[ignore = "requires local Scryfall snapshot"]
fn crucible_all_18_decks_compile_and_1v1_soak_with_conservation_and_replay() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let decks = cached_crucible_decks(&vocab).expect(
            "Real Crucible 18-deck soak requires SPELLWAKE_SCRYFALL_SNAPSHOT or local default-cards.jsonl.gz (no silent fallback)",
        );
        assert!(decks.len() >= 18, "Expected >= 18 real Crucible decks");
        let mut totals = SoakStats::default();
        for pair_idx in 0..(decks.len() / 2) {
            let (name_a, deck_a) = &decks[pair_idx * 2];
            let (name_b, deck_b) = &decks[pair_idx * 2 + 1];
            let label = format!("1v1:{name_a}_vs_{name_b}");
            let s = run_soak_match(
                &vocab,
                vec![(ALICE, deck_a.clone()), (BOB, deck_b.clone())],
                0x00C0_FFEE_0001 + pair_idx as u64,
                200,
                &label,
            );
            assert!(s.lands_played > 0, "[{label}] expected lands played: {s:?}");
            totals.add_assign(s);
        }
        assert!(
            totals.mana_activations > 0,
            "1v1 soak must tap mana sources: {totals:?}"
        );
        assert!(
            totals.spells_cast > 0,
            "1v1 soak must cast real spells: {totals:?}"
        );
        assert!(
            totals.attacks_declared > 0,
            "1v1 soak must declare combat attacks: {totals:?}"
        );
        eprintln!(
            "Crucible 1v1 soak passed: {} decks ({} pairings), totals={totals:?}, 0 faults, 100% replay match",
            decks.len(),
            decks.len() / 2,
        );
    });
}

/// Real Crucible 4-player FFA qualification soak (REQUIRES local Scryfall snapshot — run with `--ignored`).
#[test]
#[ignore = "requires local Scryfall snapshot"]
fn crucible_4player_ffa_metagame_soak_with_conservation_and_replay() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let decks = cached_crucible_decks(&vocab).expect(
            "Real Crucible 4p FFA soak requires SPELLWAKE_SCRYFALL_SNAPSHOT or local default-cards.jsonl.gz (no silent fallback)",
        );
        assert!(
            decks.len() >= 8,
            "Expected >= 8 real Crucible decks for 2 4p pods"
        );
        let pods = (decks.len() / 4).min(2);
        let mut totals = SoakStats::default();
        for pod in 0..pods {
            let base = pod * 4;
            let label = format!(
                "4p_pod_{pod}:{}/{}/{}/{}",
                decks[base].0,
                decks[base + 1].0,
                decks[base + 2].0,
                decks[base + 3].0
            );
            let s = run_soak_match(
                &vocab,
                vec![
                    (ALICE, decks[base].1.clone()),
                    (BOB, decks[base + 1].1.clone()),
                    (CAROL, decks[base + 2].1.clone()),
                    (DAVE, decks[base + 3].1.clone()),
                ],
                0xF00D_4001 + pod as u64,
                440,
                &label,
            );
            assert!(s.lands_played > 0, "[{label}] expected lands played: {s:?}");
            totals.add_assign(s);
        }
        assert!(
            totals.mana_activations > 0,
            "4p soak must tap mana sources: {totals:?}"
        );
        assert!(
            totals.spells_cast > 0,
            "4p soak must cast real spells: {totals:?}"
        );
        assert!(
            totals.attacks_declared > 0,
            "4p soak must declare combat attacks: {totals:?}"
        );
        eprintln!(
            "Crucible 4p FFA soak passed: {pods} pods ({} decks), totals={totals:?}, 0 faults, 100% replay match",
            pods * 4,
        );
    });
}
