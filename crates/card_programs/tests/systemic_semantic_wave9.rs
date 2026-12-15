//! Live `GameState` E2E regression suite for Wave 9 Keeping It Casual systemic CR,
//! compiler, lowering, and engine fixes across `oracle_compiler`, `card_programs`,
//! and `engine`:
//!
//! 1. CR 2026-09-25 605.1a (`Chromatic Sphere` & `Millikin` are NOT mana abilities; they use the stack)
//! 2. CR 301.7 / Layer 4 (`Swift Reconfiguration` on `Devoted Druid`: loses Creature type, retains
//!    mana + untap abilities, survives 3 `-1/-1` counters without dying to toughness SBA 704.5f)
//! 3. CR 118.12 / 118.12a (`Library of Leng` cannot replace resolution-time discard costs like
//!    `Thirst for Knowledge`'s `"unless you discard an artifact"`, but DOES replace its fallback
//!    effect discard `"discard two cards"`)
//! 4. CR 119.5 / 104.4b (`Lich's Mirror` + `Sulfuric Vortex`: `LifeAdjustment::Set(20)` from 0 is
//!    life gain skipped by `Sulfuric Vortex`, producing an infinite SBA draw)
//! 5. CR 119.9 (`Dagger Caster` with lifelink triggers `Heliod, Sun-Crowned` ONCE across simultaneous
//!    damage to opponent and opponent's creature, not twice)
//! 6. CR 401.2 / 701.24a (`Birthing Ritual`: mid-resolution `Darksteel Colossus` replacement shuffle
//!    invalidates looked-at cards so `Blightsteel Colossus` stays in library, whereas `Ulamog, the
//!    Infinite Gyre`'s triggered shuffle lets `Blightsteel Colossus` enter first)
//! 7. CR 123.8 (`Reveillark` + `1/4` P/T sticker persists in graveyard so `Reveillark` targets and
//!    returns itself to the battlefield)
//! 8. CR 605.1a / 602.2b / 601.2g-h (`Wall of Roots` lowers as a true mana ability and survives
//!    inline activation to 0/0 during `Tayam, Luminous Enigma`'s activation cost payment before SBAs)
//! 9. CR 707.10 / 702.88a (`Return the Favor` copying an opponent's `Ephemerate` Rebound trigger
//!    casts `Ephemerate` from exile under the copier's control)
//! 10. CR 205.3i (`Trenchpost` with full pinned vocabulary including playtest `"Locus"` lowers
//!     `"for each Locus you control"` to `LandType::Locus`, milling `Kozilek, Butcher of Truth` so
//!     `Mikokoro, Center of the Sea` forces a lethal draw before Kozilek's shuffle trigger resolves)
//! 11. CR 810.9a / 810.9e (`TwoHeadedGiant`: `Agate Instigator` deals 1 damage to each opponent for
//!     2 shared team life loss; `Pox Plague` halves each teammate's life simultaneously rounded down)
//! 12. CR 700.16 (`Mjölnir, Hammer of Thor` `Equip worthy {1}` accepts a legendary non-Villain R/W
//!     creature and rejects a Villain, a non-R/W legendary creature, and a non-legendary W creature)

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use spellwake_card_programs::catalog_support::vocabulary_with_extra_subtypes;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardFaceRules, compile_custom_card,
};
use spellwake_card_programs::v2_lowering::compile_v2_with_reason;
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::RulesInteger;
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_contracts::names::NameRules;
use spellwake_engine::{
    activated::ActivationOrigin,
    combat::CombatRules,
    draw::GameOutcome,
    effects::{
        CounterKind, DecisionReply, OptionalEffectChoice, SeedCard, ZoneOptionalAnswer,
        ZoneReplacementReply, ZoneReplacementRequest,
    },
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    land::LandType,
    mana::{
        CastManaActivation, CastMode, CastingPayment, FloatingMana, ManaAbilityRef, ManaPayment,
        ManaSpend, ManaType,
    },
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{CardType, Program},
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    toolbox::{PromptChoiceReply, ResolvedPromptDomain},
    turn::{Step, TurnStart},
    variants::{TableVariant, TeamId},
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

fn compile_from_faces_json(vocab: &CreatureTypeVocabulary, name: &str) -> Program {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/domains/rules-engine/benchmarks/benchmark-oracle-faces.json");
    let raw = std::fs::read_to_string(&path).expect("read benchmark-oracle-faces.json");
    let db: serde_json::Value = serde_json::from_str(&raw).expect("parse json");
    for (_oid, rec) in db.as_object().expect("json object") {
        let faces = rec["faces"].as_array().expect("faces array");
        if faces[0]["name"].as_str() == Some(name) {
            let layout = rec["layout"].as_str().unwrap_or("normal").to_owned();
            let card_faces: Vec<CatalogFace> = faces
                .iter()
                .map(|f| CatalogFace {
                    name: f["name"].as_str().expect("face name").to_owned(),
                    mana_cost: f["manaCost"].as_str().map(ToOwned::to_owned),
                    type_line: f["typeLine"].as_str().map(ToOwned::to_owned),
                    oracle_text: f["oracleText"].as_str().map(ToOwned::to_owned),
                    power: f["power"].as_str().map(ToOwned::to_owned),
                    toughness: f["toughness"].as_str().map(ToOwned::to_owned),
                    color_indicator: f["colorIndicator"].as_array().map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_str().map(ToOwned::to_owned))
                            .collect()
                    }),
                })
                .collect();
            let card = InventoryCard {
                scryfall_id: "00000000-0000-0000-0000-000000000000".to_string(),
                oracle_id: Some("00000000-0000-0000-0000-000000000099".to_string()),
                name: faces[0]["name"].as_str().expect("card name").to_owned(),
                layout,
                faces: card_faces,
                legalities: BTreeMap::new(),
                eligible_formats: Vec::new(),
                required_by_base_formats: true,
                program_evidence: "wave9-e2e-test",
            };
            let prog = compile_v2_with_reason(&card, vocab)
                .unwrap_or_else(|e| panic!("compile {name} failed: {e:?}"));
            prog.validate(vocab)
                .unwrap_or_else(|e| panic!("validate {name} failed: {e:?}"));
            return prog;
        }
    }
    panic!("card {name} not found in benchmark-oracle-faces.json");
}

fn compile_custom(
    vocab: &CreatureTypeVocabulary,
    name: &str,
    mana_cost: Option<&str>,
    type_line: &str,
    oracle_text: &str,
    power: Option<&str>,
    toughness: Option<&str>,
) -> Program {
    let input = CustomCardCompileInput {
        layout: "normal".to_owned(),
        rarity: "rare".to_owned(),
        faces: vec![CustomCardFaceRules {
            name: name.to_owned(),
            mana_cost: mana_cost.map(str::to_owned),
            type_line: type_line.to_owned(),
            oracle_text: oracle_text.to_owned(),
            power: power.map(str::to_owned),
            toughness: toughness.map(str::to_owned),
            loyalty: None,
            defense: None,
            color_indicator: None,
        }],
        set_plugin: None,
    };
    let compiled = compile_custom_card(&input, vocab);
    let prog = compiled
        .program
        .unwrap_or_else(|| panic!("compile custom {name} failed: {:?}", compiled.report));
    prog.validate(vocab)
        .unwrap_or_else(|e| panic!("validate custom {name} failed: {e:?}"));
    *prog
}

fn seed(card: u64, owner: SeatId, destination: ObjectDestination, program: Program) -> SeedCard {
    SeedCard {
        card: CardId(card),
        owner,
        destination,
        program,
    }
}

#[allow(clippy::too_many_arguments)]
fn setup_game_with_seed_mut(
    vocab: Arc<CreatureTypeVocabulary>,
    seats: Vec<SeatId>,
    active: SeatId,
    cards: Vec<SeedCard>,
    mana: Vec<(SeatId, Vec<(ManaType, i64)>)>,
    life: i64,
    step: Step,
    mutate_seed: impl FnOnce(&mut GameSeed),
    post_setup: impl FnOnce(&mut GameState) -> Result<(), spellwake_engine::game::GameError>,
) -> GameState {
    let battlefield_order = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let names = Arc::new(NameRules::literal_names());
    let ctx = GameContext::new(
        "wave9-test".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "wave9-test-v1".into(),
        "wave9-test".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let mut floating = Vec::new();
    for (seat, colors) in mana {
        for (mana_type, amount) in colors {
            floating.push(FloatingMana {
                player: seat,
                mana_type,
                amount: RulesInteger::from(amount),
            });
        }
    }
    let mut game_seed = GameSeed::with_uniform_life(
        seats.clone(),
        active,
        cards,
        battlefield_order,
        floating,
        RulesInteger::from(life),
        CombatRules::UnrestrictedFreeForAll,
        vocab,
        names,
    );
    mutate_seed(&mut game_seed);
    GameState::initialize_scheduled_with_setup(
        GameId(99),
        ctx,
        game_seed,
        TurnStart { number: 6, step },
        |game| {
            for &seat in &seats {
                game.seed_turn_start_control(seat)?;
            }
            post_setup(game)?;
            Ok(())
        },
    )
    .expect("initialize game")
    .into_state()
    .with_entropy(spellwake_engine::shuffle::EntropyTape::new(vec![1; 32]))
}

fn setup_game(
    vocab: Arc<CreatureTypeVocabulary>,
    cards: Vec<SeedCard>,
    mana: Vec<(SeatId, Vec<(ManaType, i64)>)>,
    step: Step,
) -> GameState {
    setup_game_with_seed_mut(
        vocab,
        vec![ALICE, BOB],
        ALICE,
        cards,
        mana,
        20,
        step,
        |_| {},
        |_| Ok(()),
    )
}

fn find_card(game: &GameState, card_id: CardId) -> ObjectId {
    game.execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.card_id() == Some(card_id))
        .unwrap_or_else(|| panic!("missing card {card_id:?}"))
        .id()
}

fn find_card_zone(game: &GameState, card_id: CardId) -> ObjectZone {
    game.execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.card_id() == Some(card_id))
        .unwrap_or_else(|| panic!("missing card {card_id:?}"))
        .zone()
}

fn try_advance(
    game: &GameState,
    actor: SeatId,
    command: GameCommand,
) -> Result<GameState, spellwake_engine::game::GameError> {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command,
    })
    .map(spellwake_engine::game::NativeCandidate::into_state)
}

fn advance(game: &GameState, actor: SeatId, command: GameCommand) -> GameState {
    let dbg = format!("{command:?}");
    try_advance(game, actor, command).unwrap_or_else(|e| panic!("command {dbg} failed: {e:?}"))
}

fn spend(pairs: &[(ManaType, i64)]) -> ManaPayment {
    ManaPayment {
        spend: pairs
            .iter()
            .map(|&(mana_type, amount)| ManaSpend {
                mana_type,
                amount: RulesInteger::from(amount),
            })
            .collect(),
        from_lots: BTreeMap::new(),
    }
}

fn priority_holder(game: &GameState) -> Option<SeatId> {
    match game.execution().window().phase() {
        WindowPhase::Priority(PriorityPhase::Ready { holder }) => Some(holder),
        _ => None,
    }
}

fn pass_priority(game: &GameState) -> GameState {
    let holder = priority_holder(game).expect("priority holder");
    advance(game, holder, GameCommand::Pass)
}

fn life_of(game: &GameState, seat: SeatId) -> RulesInteger {
    game.execution().life_total(seat).expect("life").clone()
}

#[test]
fn wave9_cr605_1a_chromatic_sphere_and_millikin_use_the_stack() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let sphere_p = compile_from_faces_json(&vocab, "Chromatic Sphere");
        let millikin_p = compile_custom(
            &vocab,
            "Millikin",
            Some("{2}"),
            "Artifact Creature — Construct",
            "{T}, Mill a card: Add {C}.",
            Some("0"),
            Some("1"),
        );
        let bears_p = compile_from_faces_json(&vocab, "Grizzly Bears");

        // CR 2026-09-25 605.1a: Neither Chromatic Sphere (draws a card) nor Millikin
        // (mills a card as a cost) is a mana ability; both compile into `activated`, not `mana`.
        assert!(
            sphere_p.mana.is_empty() && !sphere_p.activated.is_empty(),
            "Chromatic Sphere must be a stack-using activated ability under CR 2026-09-25 605.1a"
        );
        assert!(
            millikin_p.mana.is_empty() && !millikin_p.activated.is_empty(),
            "Millikin must be a stack-using activated ability under CR 2026-09-25 605.1a"
        );

        let sphere_ab = sphere_p.activated[0].id;
        let mut game = setup_game(
            vocab,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    sphere_p,
                ),
                seed(2, ALICE, ObjectDestination::LibraryTop, bears_p),
            ],
            vec![(ALICE, vec![(ManaType::Colourless, 1)])],
            Step::PrecombatMain,
        );
        let sphere = find_card(&game, CardId(1));

        // Activating Chromatic Sphere sacrifices it as a cost and puts its ability on the stack!
        game = advance(
            &game,
            ALICE,
            GameCommand::ActivateUntargetedAbility {
                source: sphere,
                ability: sphere_ab,
                payment: Some(spend(&[(ManaType::Colourless, 1)])),
            },
        );
        assert_eq!(
            find_card_zone(&game, CardId(1)),
            ObjectZone::Graveyard(ALICE)
        );
        assert_eq!(
            game.execution().window().entries().len(),
            1,
            "Chromatic Sphere ability must use the stack so opponents can respond"
        );
        assert_eq!(
            find_card_zone(&game, CardId(2)),
            ObjectZone::Library(ALICE),
            "Card is NOT drawn until Chromatic Sphere's stack ability resolves"
        );

        // Pass priority from Alice -> Bob (Bob gets priority before resolution!), then resolve.
        game = pass_priority(&game);
        assert_eq!(
            priority_holder(&game),
            Some(BOB),
            "Opponent must receive priority to respond to Chromatic Sphere on the stack"
        );
        game = pass_priority(&game);
        for _ in 0..8 {
            if let Some(dec) = game.pending_decision().cloned() {
                let reply = match dec.frame() {
                    RuleFrame::ResolutionManaColor(frame) => {
                        let c = *frame.colors().iter().next().expect("allowed mana color");
                        DecisionReply::ManaColor(c)
                    }
                    RuleFrame::PromptChoice(frame) => match &frame.domain {
                        ResolvedPromptDomain::Color { allowed, .. } => {
                            let c = *allowed.iter().next().expect("allowed color");
                            DecisionReply::PromptChoice(PromptChoiceReply::Color(c))
                        }
                        _ => panic!("unexpected prompt: {:?}", frame.domain),
                    },
                    other => panic!("unexpected decision: {other:?}"),
                };
                game = advance(
                    &game,
                    dec.chooser(),
                    GameCommand::Reply {
                        decision: dec.id(),
                        choice: reply,
                    },
                );
            } else {
                break;
            }
        }
        assert!(game.execution().window().entries().is_empty());
        assert_eq!(find_card_zone(&game, CardId(2)), ObjectZone::Hand(ALICE));
    });
}

#[test]
fn wave9_cr301_7_swift_reconfiguration_preserves_abilities_on_devoted_druid() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let druid_p = compile_from_faces_json(&vocab, "Devoted Druid");
        let swift_p = compile_from_faces_json(&vocab, "Swift Reconfiguration");

        let untap_ab = druid_p.activated[0].id;
        let mana_ab = ManaAbilityRef::Printed(druid_p.mana[0].id);

        let mut game = setup_game(
            vocab,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    druid_p,
                ),
                seed(2, ALICE, ObjectDestination::Hand, swift_p),
            ],
            vec![(ALICE, vec![(ManaType::White, 1)])],
            Step::PrecombatMain,
        );
        let druid = find_card(&game, CardId(1));
        let swift = find_card(&game, CardId(2));

        // Cast and resolve Swift Reconfiguration targeting Devoted Druid.
        game = advance(
            &game,
            ALICE,
            GameCommand::CastPaid {
                spell: swift,
                target: TargetRef::Object(druid),
                payment: spend(&[(ManaType::White, 1)]),
            },
        );
        game = pass_priority(&game);
        game = pass_priority(&game);

        let eval = game.execution().evaluated_characteristics().expect("eval");
        let druid_view = eval.get(druid).expect("druid view");
        assert!(
            !druid_view.current_types.contains(&CardType::Creature),
            "Swift Reconfiguration must remove Creature type"
        );
        assert!(
            druid_view.current_types.contains(&CardType::Artifact),
            "Swift Reconfiguration must make enchanted permanent an Artifact"
        );
        assert!(
            !druid_view.printed_text.mana.is_empty()
                && !druid_view.printed_text.activated.is_empty(),
            "Swift Reconfiguration must NOT strip Devoted Druid's abilities"
        );

        // Tap Druid for {G}, then put 3 -1/-1 counters via its untap ability: as a noncreature
        // Vehicle artifact, it survives with 3 -1/-1 counters on the battlefield!
        for _ in 0..3 {
            game = advance(
                &game,
                ALICE,
                GameCommand::ActivateMana {
                    source: druid,
                    ability: mana_ab,
                },
            );
            game = advance(
                &game,
                ALICE,
                GameCommand::ActivateUntargetedAbility {
                    source: druid,
                    ability: untap_ab,
                    payment: None,
                },
            );
            game = pass_priority(&game);
            game = pass_priority(&game);
        }
        assert_eq!(
            find_card_zone(&game, CardId(1)),
            ObjectZone::Battlefield,
            "Noncreature Vehicle Devoted Druid must survive 3 -1/-1 counters"
        );
        assert_eq!(
            game.execution()
                .permanent_counter_count(druid, CounterKind::MinusOne),
            RulesInteger::from(3)
        );
    });
}

#[test]
fn wave9_cr118_12_library_of_leng_blocks_cost_discard_allows_effect_discard() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let leng_p = compile_from_faces_json(&vocab, "Library of Leng");
        let thirst_p = compile_from_faces_json(&vocab, "Thirst for Knowledge");
        let bears_p = compile_from_faces_json(&vocab, "Grizzly Bears");
        let sol_ring_p = compile_custom(
            &vocab,
            "Sol Ring",
            Some("{1}"),
            "Artifact",
            "{T}: Add {C}{C}.",
            None,
            None,
        );

        // Run A: Pay the resolution-time cost ("unless you discard an artifact card") ->
        // CR 118.12 / 118.12a: Library of Leng CANNOT replace a cost discard!
        let mut game_a = setup_game(
            vocab.clone(),
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    leng_p.clone(),
                ),
                seed(2, ALICE, ObjectDestination::Hand, thirst_p.clone()),
                seed(3, ALICE, ObjectDestination::Hand, sol_ring_p.clone()),
                seed(4, ALICE, ObjectDestination::LibraryTop, bears_p.clone()),
                seed(5, ALICE, ObjectDestination::LibraryTop, bears_p.clone()),
                seed(6, ALICE, ObjectDestination::LibraryTop, bears_p.clone()),
            ],
            vec![(ALICE, vec![(ManaType::Blue, 1), (ManaType::Colourless, 2)])],
            Step::PrecombatMain,
        );
        let thirst_a = find_card(&game_a, CardId(2));
        let sol_ring_a = find_card(&game_a, CardId(3));
        game_a = advance(
            &game_a,
            ALICE,
            GameCommand::CastUntargeted {
                spell: thirst_a,
                payment: Some(spend(&[(ManaType::Blue, 1), (ManaType::Colourless, 2)])),
            },
        );
        game_a = pass_priority(&game_a);
        game_a = pass_priority(&game_a);

        let mut saw_leng_on_cost = false;
        for _ in 0..10 {
            let Some(dec) = game_a.pending_decision().cloned() else {
                break;
            };
            let reply = match dec.frame() {
                RuleFrame::PromptChoice(frame) => match &frame.domain {
                    ResolvedPromptDomain::Objects { candidates, .. } => {
                        assert!(candidates.contains(&sol_ring_a));
                        DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![sol_ring_a]))
                    }
                    other => panic!("unexpected prompt in cost run: {other:?}"),
                },
                RuleFrame::OptionalEffect(_) => {
                    DecisionReply::OptionalEffect(OptionalEffectChoice::Take)
                }
                RuleFrame::ZoneReplacement(frame) => {
                    saw_leng_on_cost = true;
                    match frame.request() {
                        ZoneReplacementRequest::ConfirmOptional { .. } => {
                            DecisionReply::ZoneReplacement(ZoneReplacementReply::Optional(
                                ZoneOptionalAnswer::Decline,
                            ))
                        }
                        ZoneReplacementRequest::Select { applications } => {
                            DecisionReply::ZoneReplacement(ZoneReplacementReply::Select(
                                applications[0],
                            ))
                        }
                        other => panic!("unexpected zone replacement request: {other:?}"),
                    }
                }
                other => panic!("unexpected decision in cost run: {other:?}"),
            };
            game_a = advance(
                &game_a,
                dec.chooser(),
                GameCommand::Reply {
                    decision: dec.id(),
                    choice: reply,
                },
            );
        }
        assert!(
            !saw_leng_on_cost,
            "Library of Leng must NOT trigger on Thirst for Knowledge's resolution-time artifact discard cost"
        );
        assert_eq!(
            find_card_zone(&game_a, CardId(3)),
            ObjectZone::Graveyard(ALICE)
        );

        // Run B: Decline the artifact discard cost -> fallback effect discards 2 cards ->
        // Library of Leng MUST offer top-of-library replacement!
        let mut game_b = setup_game(
            vocab,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    leng_p,
                ),
                seed(2, ALICE, ObjectDestination::Hand, thirst_p),
                seed(3, ALICE, ObjectDestination::Hand, sol_ring_p),
                seed(4, ALICE, ObjectDestination::LibraryTop, bears_p.clone()),
                seed(5, ALICE, ObjectDestination::LibraryTop, bears_p.clone()),
                seed(6, ALICE, ObjectDestination::LibraryTop, bears_p),
            ],
            vec![(ALICE, vec![(ManaType::Blue, 1), (ManaType::Colourless, 2)])],
            Step::PrecombatMain,
        );
        let thirst_b = find_card(&game_b, CardId(2));
        game_b = advance(
            &game_b,
            ALICE,
            GameCommand::CastUntargeted {
                spell: thirst_b,
                payment: Some(spend(&[(ManaType::Blue, 1), (ManaType::Colourless, 2)])),
            },
        );
        game_b = pass_priority(&game_b);
        game_b = pass_priority(&game_b);

        let mut saw_leng_on_effect = false;
        let mut declined_artifact_cost = false;
        for _ in 0..12 {
            let Some(dec) = game_b.pending_decision().cloned() else {
                break;
            };
            let reply = match dec.frame() {
                RuleFrame::PromptChoice(frame) => match &frame.domain {
                    ResolvedPromptDomain::Objects {
                        candidates, min, ..
                    } => {
                        if !declined_artifact_cost && *min == 0 {
                            declined_artifact_cost = true;
                            DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![]))
                        } else {
                            DecisionReply::PromptChoice(PromptChoiceReply::Objects(
                                candidates.iter().take((*min).max(2)).copied().collect(),
                            ))
                        }
                    }
                    ResolvedPromptDomain::Options { labels, .. } => {
                        if labels
                            .iter()
                            .any(|l| l.to_ascii_lowercase().contains("top of library"))
                        {
                            saw_leng_on_effect = true;
                            let idx = labels
                                .iter()
                                .position(|l| l.to_ascii_lowercase().contains("top of library"))
                                .unwrap();
                            DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![idx as u8]))
                        } else {
                            DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![0]))
                        }
                    }
                    other => panic!("unexpected prompt in effect run: {other:?}"),
                },
                RuleFrame::OptionalEffect(_) => {
                    declined_artifact_cost = true;
                    DecisionReply::OptionalEffect(OptionalEffectChoice::Decline)
                }
                RuleFrame::ZoneReplacement(frame) => {
                    saw_leng_on_effect = true;
                    match frame.request() {
                        ZoneReplacementRequest::ConfirmOptional { .. } => {
                            DecisionReply::ZoneReplacement(ZoneReplacementReply::Optional(
                                ZoneOptionalAnswer::Apply,
                            ))
                        }
                        ZoneReplacementRequest::Select { applications } => {
                            DecisionReply::ZoneReplacement(ZoneReplacementReply::Select(
                                applications[0],
                            ))
                        }
                        other => panic!("unexpected zone replacement request: {other:?}"),
                    }
                }
                other => panic!("unexpected decision in effect run: {other:?}"),
            };
            game_b = advance(
                &game_b,
                dec.chooser(),
                GameCommand::Reply {
                    decision: dec.id(),
                    choice: reply,
                },
            );
        }
        assert!(
            saw_leng_on_effect,
            "Library of Leng MUST offer replacement on Thirst for Knowledge's fallback effect discard"
        );
    });
}

#[test]
fn wave9_cr119_5_lichs_mirror_with_sulfuric_vortex_ends_in_sba_draw() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let mirror_p = compile_from_faces_json(&vocab, "Lich's Mirror");
        let vortex_p = compile_from_faces_json(&vocab, "Sulfuric Vortex");
        let bolt_p = compile_from_faces_json(&vocab, "Lightning Bolt");

        let mut game = setup_game_with_seed_mut(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: ALICE },
                    mirror_p,
                ),
                seed(
                    2,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    vortex_p,
                ),
                seed(3, ALICE, ObjectDestination::Hand, bolt_p),
            ],
            vec![(ALICE, vec![(ManaType::Red, 1)])],
            3,
            Step::PrecombatMain,
            |_| {},
            |_| Ok(()),
        );
        let bolt = find_card(&game, CardId(3));

        // Alice bolts herself from 3 -> 0 life while controlling Bob's Lich's Mirror under
        // Sulfuric Vortex: Mirror cannot shuffle itself (Bob owns it), cannot raise Alice's
        // life from 0 to 20 (CR 119.5 life gain blocked by Sulfuric Vortex) -> mandatory SBA draw!
        game = advance(
            &game,
            ALICE,
            GameCommand::CastPaid {
                spell: bolt,
                target: TargetRef::Player(ALICE),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        game = pass_priority(&game);
        game = pass_priority(&game);

        assert!(
            matches!(game.outcome(), Some(GameOutcome::Draw)),
            "Expected mandatory SBA draw (CR 104.4b / 119.5), got {:?}",
            game.outcome()
        );
    });
}

#[test]
fn wave9_cr119_9_dagger_caster_lifelink_triggers_heliod_once() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let dagger_p = compile_from_faces_json(&vocab, "Dagger Caster");
        let heliod_p = compile_from_faces_json(&vocab, "Heliod, Sun-Crowned");
        let bears_p = compile_from_faces_json(&vocab, "Grizzly Bears");

        let lifelink_ab = heliod_p.activated[0].id;
        let mut game = setup_game(
            vocab,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    heliod_p,
                ),
                seed(2, ALICE, ObjectDestination::Hand, dagger_p),
                seed(
                    3,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    bears_p,
                ),
            ],
            vec![(
                ALICE,
                vec![
                    (ManaType::Red, 1),
                    (ManaType::White, 1),
                    (ManaType::Colourless, 4),
                ],
            )],
            Step::PrecombatMain,
        );
        let heliod = find_card(&game, CardId(1));
        let dagger_hand = find_card(&game, CardId(2));

        // Cast Dagger Caster and let it enter (ETB goes on stack).
        game = advance(
            &game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: dagger_hand,
                payment: Some(spend(&[(ManaType::Red, 1), (ManaType::Colourless, 3)])),
            },
        );
        game = pass_priority(&game);
        game = pass_priority(&game);
        let dagger = find_card(&game, CardId(2));
        assert_eq!(game.execution().window().entries().len(), 1);

        // Respond to Dagger Caster's ETB by giving it Lifelink with Heliod.
        game = advance(
            &game,
            ALICE,
            GameCommand::ActivateAbility {
                source: heliod,
                ability: lifelink_ab,
                target: TargetRef::Object(dagger),
                payment: Some(spend(&[(ManaType::White, 1), (ManaType::Colourless, 1)])),
            },
        );
        game = pass_priority(&game);
        game = pass_priority(&game);
        // Now resolve Dagger Caster's ETB (1 damage to Bob + 1 damage to Bob's Grizzly Bears).
        game = pass_priority(&game);
        game = pass_priority(&game);

        assert_eq!(
            life_of(&game, ALICE),
            RulesInteger::from(22),
            "Alice gains 2 total life from lifelink"
        );
        assert_eq!(
            life_of(&game, BOB),
            RulesInteger::from(19),
            "Bob takes 1 damage"
        );
        assert_eq!(
            game.execution().window().entries().len(),
            1,
            "CR 119.9: simultaneous lifelink from Dagger Caster is ONE life-gain event, triggering Heliod ONCE"
        );
    });
}

#[test]
fn wave9_cr401_2_birthing_ritual_look_only_shuffle_invalidation_vs_ulamog_trigger() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let ritual_p = compile_from_faces_json(&vocab, "Birthing Ritual");
        let darksteel_p = compile_from_faces_json(&vocab, "Darksteel Colossus");
        let ulamog_p = compile_from_faces_json(&vocab, "Ulamog, the Infinite Gyre");
        let blightsteel_p = compile_from_faces_json(&vocab, "Blightsteel Colossus");

        // Part A: Sacrificing Darksteel Colossus triggers its replacement shuffle MID-RESOLUTION,
        // invalidating the looked-at cards (CR 401.2 / 701.24a) so Blightsteel Colossus cannot enter.
        let mut game_a = setup_game(
            vocab.clone(),
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    ritual_p.clone(),
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    darksteel_p,
                ),
                seed(
                    3,
                    ALICE,
                    ObjectDestination::LibraryTop,
                    blightsteel_p.clone(),
                ),
            ],
            vec![],
            Step::PostcombatMain,
        );
        let darksteel = find_card(&game_a, CardId(2));
        // Advance from PostcombatMain into End step so Birthing Ritual triggers.
        game_a = pass_priority(&game_a);
        game_a = pass_priority(&game_a);
        assert_eq!(game_a.turn().expect("turn").position().step, Step::End);
        game_a = pass_priority(&game_a);
        game_a = pass_priority(&game_a);
        for _ in 0..8 {
            let Some(dec) = game_a.pending_decision().cloned() else {
                break;
            };
            let reply = match dec.frame() {
                RuleFrame::PromptChoice(frame) => match &frame.domain {
                    ResolvedPromptDomain::Objects { candidates, .. } => {
                        if candidates.contains(&darksteel) {
                            DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![darksteel]))
                        } else {
                            DecisionReply::PromptChoice(PromptChoiceReply::Objects(
                                candidates.iter().take(1).copied().collect(),
                            ))
                        }
                    }
                    other => panic!("unexpected prompt: {other:?}"),
                },
                RuleFrame::OptionalEffect(_) => {
                    DecisionReply::OptionalEffect(OptionalEffectChoice::Take)
                }
                other => panic!("unexpected decision: {other:?}"),
            };
            game_a = advance(
                &game_a,
                dec.chooser(),
                GameCommand::Reply {
                    decision: dec.id(),
                    choice: reply,
                },
            );
        }
        assert_eq!(
            find_card_zone(&game_a, CardId(2)),
            ObjectZone::Library(ALICE)
        );
        assert_eq!(
            find_card_zone(&game_a, CardId(3)),
            ObjectZone::Library(ALICE),
            "Mid-resolution shuffle from Darksteel Colossus invalidates Birthing Ritual's looked-at pool"
        );

        // Part B: Sacrificing Ulamog, the Infinite Gyre puts Ulamog into the graveyard and queues
        // a TRIGGERED shuffle for AFTER Birthing Ritual finishes, so Blightsteel Colossus ENTERS!
        let mut game_b = setup_game(
            vocab,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    ritual_p,
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    ulamog_p,
                ),
                seed(3, ALICE, ObjectDestination::LibraryTop, blightsteel_p),
            ],
            vec![],
            Step::PostcombatMain,
        );
        let ulamog = find_card(&game_b, CardId(2));
        let blightsteel = find_card(&game_b, CardId(3));
        // Advance from PostcombatMain into End step so Birthing Ritual triggers.
        game_b = pass_priority(&game_b);
        game_b = pass_priority(&game_b);
        assert_eq!(game_b.turn().expect("turn").position().step, Step::End);
        game_b = pass_priority(&game_b);
        game_b = pass_priority(&game_b);
        for _ in 0..8 {
            let Some(dec) = game_b.pending_decision().cloned() else {
                break;
            };
            let reply = match dec.frame() {
                RuleFrame::PromptChoice(frame) => match &frame.domain {
                    ResolvedPromptDomain::Objects { candidates, .. } => {
                        if candidates.contains(&ulamog) {
                            DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![ulamog]))
                        } else if candidates.contains(&blightsteel) {
                            DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![
                                blightsteel,
                            ]))
                        } else {
                            DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![]))
                        }
                    }
                    other => panic!("unexpected prompt: {other:?}"),
                },
                RuleFrame::OptionalEffect(_) => {
                    DecisionReply::OptionalEffect(OptionalEffectChoice::Take)
                }
                other => panic!("unexpected decision: {other:?}"),
            };
            game_b = advance(
                &game_b,
                dec.chooser(),
                GameCommand::Reply {
                    decision: dec.id(),
                    choice: reply,
                },
            );
        }
        assert_eq!(
            find_card_zone(&game_b, CardId(3)),
            ObjectZone::Battlefield,
            "Ulamog's shuffle is triggered (not mid-resolution), so Blightsteel Colossus enters the battlefield"
        );
    });
}

#[test]
fn wave9_cr123_8_reveillark_pt_sticker_persists_in_graveyard() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let reveillark_p = compile_from_faces_json(&vocab, "Reveillark");
        let cmd_perf_p = compile_from_faces_json(&vocab, "Command Performance");
        let hot_dog_p = compile_from_faces_json(&vocab, "Ancestral Hot Dog Minotaur");
        let murder_p = compile_from_faces_json(&vocab, "Murder");

        let mut game = setup_game_with_seed_mut(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    reveillark_p,
                ),
                seed(2, ALICE, ObjectDestination::Hand, cmd_perf_p),
                seed(3, ALICE, ObjectDestination::OutsideTheGame, hot_dog_p),
                seed(4, BOB, ObjectDestination::Hand, murder_p),
            ],
            vec![
                (ALICE, vec![(ManaType::Blue, 1), (ManaType::Colourless, 1)]),
                (BOB, vec![(ManaType::Black, 2), (ManaType::Colourless, 1)]),
            ],
            20,
            Step::PrecombatMain,
            |_| {},
            |_| Ok(()),
        )
        .with_side_deck(
            Some(ALICE),
            spellwake_engine::toolbox::SideDeckKind::Sticker,
            vec![CardId(3)],
        );
        let reveillark = find_card(&game, CardId(1));
        let cmd_perf = find_card(&game, CardId(2));
        let murder = find_card(&game, CardId(4));

        // Cast Command Performance ({1}{U}) choosing mode 2 ("You get {TK}{TK}") and mode 3
        // ("You may put a sticker on a nonland permanent you own") -> places the 1/4 sticker on Reveillark.
        let payment = CastingPayment {
            mana: Some(spend(&[(ManaType::Blue, 1), (ManaType::Colourless, 1)])),
            modes: vec![
                CastMode {
                    mode: 2,
                    target: None,
                    targets: vec![],
                },
                CastMode {
                    mode: 3,
                    target: None,
                    targets: vec![],
                },
            ],
            ..Default::default()
        };
        game = advance(
            &game,
            ALICE,
            GameCommand::CastWithResources {
                spell: cmd_perf,
                target: None,
                payment,
            },
        );
        game = pass_priority(&game);
        game = pass_priority(&game);
        for _ in 0..8 {
            let Some(dec) = game.pending_decision().cloned() else {
                break;
            };
            let reply = match dec.frame() {
                RuleFrame::PromptChoice(frame) => match &frame.domain {
                    ResolvedPromptDomain::Objects { .. } => {
                        DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![reveillark]))
                    }
                    ResolvedPromptDomain::Options { labels, .. } => {
                        let pick = labels
                            .iter()
                            .position(|lbl| lbl.contains("1/4"))
                            .expect("1/4 P/T sticker option");
                        DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![pick as u8]))
                    }
                    other => panic!("unexpected sticker prompt: {other:?}"),
                },
                RuleFrame::OptionalEffect(_) => {
                    DecisionReply::OptionalEffect(OptionalEffectChoice::Take)
                }
                RuleFrame::OptionIndex(frame) => {
                    let pick = frame
                        .labels()
                        .iter()
                        .position(|lbl| lbl.contains("Power/Toughness") || lbl.contains("1/4"))
                        .unwrap_or(0);
                    DecisionReply::OptionIndex(pick as u8)
                }
                other => panic!("unexpected decision: {other:?}"),
            };
            game = advance(
                &game,
                dec.chooser(),
                GameCommand::Reply {
                    decision: dec.id(),
                    choice: reply,
                },
            );
        }

        // Bob destroys stickered Reveillark with Murder.
        game = pass_priority(&game);
        game = advance(
            &game,
            BOB,
            GameCommand::CastPaid {
                spell: murder,
                target: TargetRef::Object(reveillark),
                payment: spend(&[(ManaType::Black, 2), (ManaType::Colourless, 1)]),
            },
        );
        game = pass_priority(&game);
        game = pass_priority(&game);

        // CR 123.8: Reveillark's 1/4 sticker persists in the graveyard -> Reveillark has power 1
        // and its own leaves-battlefield trigger legally targets Reveillark itself!
        let dec = game
            .pending_decision()
            .cloned()
            .expect("Reveillark TriggerTarget decision");
        let reveillark_gy = find_card(&game, CardId(1));
        assert_eq!(
            find_card_zone(&game, CardId(1)),
            ObjectZone::Graveyard(ALICE)
        );
        match dec.frame() {
            RuleFrame::TriggerTarget(frame) => {
                assert!(
                    frame.domain().contains(&TargetRef::Object(reveillark_gy)),
                    "Stickered 1/4 Reveillark in graveyard must be a legal target for its own trigger"
                );
            }
            other => panic!("expected TriggerTarget, got {other:?}"),
        }
        game = advance(
            &game,
            dec.chooser(),
            GameCommand::Reply {
                decision: dec.id(),
                choice: DecisionReply::TriggerPermanentTargets(vec![TargetRef::Object(
                    reveillark_gy,
                )]),
            },
        );
        game = pass_priority(&game);
        game = pass_priority(&game);
        assert_eq!(
            find_card_zone(&game, CardId(1)),
            ObjectZone::Battlefield,
            "Reveillark must return itself to the battlefield"
        );
    });
}

#[test]
fn wave9_cr602_2b_tayam_with_wall_of_roots_inline_mana_before_sba() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let tayam_p = compile_from_faces_json(&vocab, "Tayam, Luminous Enigma");
        let wall_p = compile_from_faces_json(&vocab, "Wall of Roots");
        let bears_p = compile_from_faces_json(&vocab, "Grizzly Bears");

        // CR 605.1a: Wall of Roots lowers as a true mana ability (PutCounters cost).
        assert!(
            !wall_p.mana.is_empty(),
            "Wall of Roots must compile as a CR 605.1a mana ability"
        );
        let wall_mana_ab = ManaAbilityRef::Printed(wall_p.mana[0].id);
        let tayam_ab = tayam_p.activated[0].id;
        let minus_zero_one = CounterKind::from_oracle_label("-0/-1").expect("-0/-1 counter");

        // Wall of Roots starts at 0/5 with four -0/-1 counters (currently 0/1);
        // Tayam activates inline using Wall of Roots (5th -0/-1 counter -> 0/0), then
        // removes 3 -0/-1 counters from Wall of Roots before SBAs check, leaving it at 0/3!
        let mut game = setup_game_with_seed_mut(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    tayam_p,
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    wall_p,
                ),
                seed(3, ALICE, ObjectDestination::LibraryTop, bears_p.clone()),
                seed(4, ALICE, ObjectDestination::LibraryTop, bears_p.clone()),
                seed(5, ALICE, ObjectDestination::LibraryTop, bears_p),
            ],
            vec![(ALICE, vec![(ManaType::Colourless, 2)])],
            20,
            Step::PrecombatMain,
            |_| {},
            |g| {
                let wall = find_card(g, CardId(2));
                g.seed_permanent_counter(wall, minus_zero_one, RulesInteger::from(4))?;
                Ok(())
            },
        );
        let tayam = find_card(&game, CardId(1));
        let wall = find_card(&game, CardId(2));

        // Activate Tayam using Wall of Roots inline during CR 602.2b / 601.2g-h:
        // Wall of Roots gets its 5th -0/-1 counter (becoming 0/0), yet SBAs do NOT check
        // until after activation finishes, so Tayam removes 3 counters from Wall of Roots,
        // returning Wall of Roots to 0/3 so it SURVIVES!
        game = advance(
            &game,
            ALICE,
            GameCommand::ActivateWithRestrictedMana {
                source: tayam,
                ability: tayam_ab,
                granting_effect: None,
                origin: ActivationOrigin::WithManaAbilities {
                    inner: Box::new(ActivationOrigin::SelectedCost {
                        target: None,
                        objects: vec![wall],
                    }),
                    mana_abilities: vec![CastManaActivation {
                        source: wall,
                        ability: wall_mana_ab,
                        payment: None,
                        bundle: None,
                        color: None,
                        cost_objects: vec![],
                        recipient: None,
                        restricted_mana: vec![],
                    }],
                },
                chosen_x: None,
                payment: Some(spend(&[(ManaType::Colourless, 2), (ManaType::Green, 1)])),
                restricted_mana: vec![],
            },
        );
        assert_eq!(game.execution().window().entries().len(), 1);
        assert_eq!(
            find_card_zone(&game, CardId(2)),
            ObjectZone::Battlefield,
            "Wall of Roots must survive because Tayam removed 3 -0/-1 counters before SBAs checked"
        );
        assert_eq!(
            game.execution()
                .permanent_counter_count(wall, minus_zero_one),
            RulesInteger::from(2)
        );

        // CR 602.2b / 601.2g negative check: inline mana abilities MUST be rejected when the
        // activated ability's total cost includes NO mana payment (e.g. Viscera Seer's 0-mana
        // "Sacrifice a creature: Scry 1.").
        let vocab2 = full_vocab();
        let seer_p = compile_custom(
            &vocab2,
            "Viscera Seer",
            Some("{B}"),
            "Creature — Vampire Wizard",
            "Sacrifice a creature: Scry 1.",
            Some("1"),
            Some("1"),
        );
        let wall_p2 = compile_from_faces_json(&vocab2, "Wall of Roots");
        let seer_ab = seer_p.activated[0].id;
        let wall_mana_ab2 = ManaAbilityRef::Printed(wall_p2.mana[0].id);
        let game_zero = setup_game_with_seed_mut(
            vocab2,
            vec![ALICE, BOB],
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    seer_p,
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    wall_p2,
                ),
            ],
            vec![],
            20,
            Step::PrecombatMain,
            |_| {},
            |g| {
                let wall_z = find_card(g, CardId(2));
                g.seed_permanent_counter(wall_z, minus_zero_one, RulesInteger::from(4))?;
                Ok(())
            },
        );
        let seer = find_card(&game_zero, CardId(1));
        let wall_z = find_card(&game_zero, CardId(2));
        assert!(
            try_advance(
                &game_zero,
                ALICE,
                GameCommand::ActivateWithRestrictedMana {
                    source: seer,
                    ability: seer_ab,
                    granting_effect: None,
                    origin: ActivationOrigin::WithManaAbilities {
                        inner: Box::new(ActivationOrigin::SelectedCost {
                            target: None,
                            objects: vec![wall_z],
                        }),
                        mana_abilities: vec![CastManaActivation {
                            source: wall_z,
                            ability: wall_mana_ab2,
                            payment: None,
                            bundle: None,
                            color: None,
                            cost_objects: vec![],
                            recipient: None,
                            restricted_mana: vec![],
                        }],
                    },
                    chosen_x: None,
                    payment: None,
                    restricted_mana: vec![],
                },
            )
            .is_err(),
            "CR 602.2b / 601.2g: inline mana abilities must be rejected on a 0-mana ability"
        );
    });
}

#[test]
fn wave9_cr707_10_return_the_favor_copies_opponent_rebound_trigger() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let ephem_p = compile_from_faces_json(&vocab, "Ephemerate");
        let rtf_p = compile_from_faces_json(&vocab, "Return the Favor");
        let bears_p = compile_from_faces_json(&vocab, "Grizzly Bears");

        let mut game = setup_game(
            vocab,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bears_p.clone(),
                ),
                seed(
                    2,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    bears_p.clone(),
                ),
                seed(3, ALICE, ObjectDestination::Hand, ephem_p),
                seed(4, BOB, ObjectDestination::Hand, rtf_p),
                seed(5, ALICE, ObjectDestination::LibraryTop, bears_p.clone()),
                seed(6, ALICE, ObjectDestination::LibraryTop, bears_p.clone()),
                seed(7, BOB, ObjectDestination::LibraryTop, bears_p.clone()),
                seed(8, BOB, ObjectDestination::LibraryTop, bears_p),
            ],
            vec![(ALICE, vec![(ManaType::White, 1)])],
            Step::PostcombatMain,
        );
        let alice_bear = find_card(&game, CardId(1));
        let bob_bear = find_card(&game, CardId(2));
        let ephem = find_card(&game, CardId(3));
        let rtf = find_card(&game, CardId(4));

        // Alice casts Ephemerate from hand -> resolves and exiles itself with Rebound.
        game = advance(
            &game,
            ALICE,
            GameCommand::CastPaid {
                spell: ephem,
                target: TargetRef::Object(alice_bear),
                payment: spend(&[(ManaType::White, 1)]),
            },
        );
        game = pass_priority(&game);
        game = pass_priority(&game);
        assert_eq!(find_card_zone(&game, CardId(3)), ObjectZone::Exile);

        // Advance to Alice's next upkeep so the Rebound delayed trigger fires.
        for _ in 0..80 {
            if game
                .turn()
                .is_some_and(|t| t.position().step == Step::Upkeep)
                && game.execution().window().active_player() == ALICE
                && !game.execution().window().entries().is_empty()
            {
                break;
            }
            if let Some(dec) = game.pending_decision().cloned() {
                let reply = match dec.frame() {
                    RuleFrame::Combat(_) => DecisionReply::DeclareAttackers(vec![]),
                    other => panic!("unexpected turn-advance decision: {other:?}"),
                };
                game = advance(
                    &game,
                    dec.chooser(),
                    GameCommand::Reply {
                        decision: dec.id(),
                        choice: reply,
                    },
                );
            } else {
                game = pass_priority(&game);
            }
        }
        assert_eq!(game.turn().expect("turn").position().step, Step::Upkeep);
        assert_eq!(game.execution().window().entries().len(), 1);
        let rebound_entry = game.execution().window().entries()[0].id();

        // Give Bob {1}{R}{R} (Spree base {R}{R} + mode 0 {1}) in upkeep and pass priority to Bob.
        game.seed_floating_mana(BOB, ManaType::Red, RulesInteger::from(2))
            .expect("seed bob red mana");
        game.seed_floating_mana(BOB, ManaType::Colourless, RulesInteger::from(1))
            .expect("seed bob colourless mana");
        game = pass_priority(&game);

        // Bob casts Return the Favor (mode 0: + {1}, copy target activated or triggered ability)
        // targeting Alice's Rebound trigger.
        let payment = CastingPayment {
            mana: Some(spend(&[(ManaType::Red, 2), (ManaType::Colourless, 1)])),
            modes: vec![CastMode {
                mode: 0,
                target: Some(TargetRef::Stack(rebound_entry)),
                targets: vec![],
            }],
            ..Default::default()
        };
        game = advance(
            &game,
            BOB,
            GameCommand::CastWithResources {
                spell: rtf,
                target: None,
                payment,
            },
        );
        // Resolve Return the Favor -> Bob's copy of the Rebound trigger goes on top of the stack.
        game = pass_priority(&game);
        game = pass_priority(&game);
        assert_eq!(game.execution().window().entries().len(), 2);
        assert_eq!(game.execution().window().entries()[1].controller(), BOB);

        // Resolve Bob's copied Rebound trigger: Bob casts Ephemerate from exile targeting Bob's bear!
        game = pass_priority(&game);
        game = pass_priority(&game);
        for _ in 0..6 {
            let Some(dec) = game.pending_decision().cloned() else {
                break;
            };
            let reply = match dec.frame() {
                RuleFrame::PromptChoice(frame) => match &frame.domain {
                    ResolvedPromptDomain::Objects { candidates, .. } => {
                        DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![candidates[0]]))
                    }
                    other => panic!("unexpected rebound prompt: {other:?}"),
                },
                RuleFrame::OptionalEffect(_) => DecisionReply::ReboundCast {
                    target: Some(TargetRef::Object(bob_bear)),
                    payment: CastingPayment::default(),
                },
                RuleFrame::TriggerTarget(_) => {
                    DecisionReply::TriggerTarget(TargetRef::Object(bob_bear))
                }
                other => panic!("unexpected rebound decision: {other:?}"),
            };
            game = advance(
                &game,
                dec.chooser(),
                GameCommand::Reply {
                    decision: dec.id(),
                    choice: reply,
                },
            );
        }
        // Ephemerate is now on the stack controlled by BOB (above Alice's original Rebound trigger).
        let top = game
            .execution()
            .window()
            .entries()
            .last()
            .expect("top entry");
        assert_eq!(
            top.controller(),
            BOB,
            "Bob must control the Ephemerate cast via the copied Rebound trigger (CR 707.10)"
        );
    });
}

#[test]
fn wave9_cr205_3i_trenchpost_counts_locus_land_subtype_not_creature() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let trenchpost_p = compile_from_faces_json(&vocab, "Trenchpost");
        let mikokoro_p = compile_from_faces_json(&vocab, "Mikokoro, Center of the Sea");
        let kozilek_p = compile_from_faces_json(&vocab, "Kozilek, Butcher of Truth");
        let bears_p = compile_from_faces_json(&vocab, "Grizzly Bears");

        // Verify static IR uses LandType::Locus (NOT CreatureTypeId from playtest Swarm of Locus).
        assert!(trenchpost_p.land_subtypes.contains(&LandType::Locus));
        let ir_dbg = format!("{:?}", trenchpost_p.activated);
        assert!(
            ir_dbg.contains("Land(Locus)"),
            "Trenchpost activated ability must filter Land(Locus), got: {ir_dbg}"
        );

        let trench_mill_ab = trenchpost_p.activated[0].id;
        let mikokoro_draw_ab = mikokoro_p.activated[0].id;

        let mut game = setup_game(
            vocab,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    trenchpost_p,
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    mikokoro_p,
                ),
                seed(3, ALICE, ObjectDestination::LibraryTop, bears_p),
                seed(4, BOB, ObjectDestination::LibraryTop, kozilek_p),
            ],
            vec![(ALICE, vec![(ManaType::Colourless, 5)])],
            Step::PrecombatMain,
        );
        let trenchpost = find_card(&game, CardId(1));
        let mikokoro = find_card(&game, CardId(2));

        // Activate Trenchpost targeting Bob -> mills 1 card (Kozilek) because Alice controls 1 Locus!
        game = advance(
            &game,
            ALICE,
            GameCommand::ActivateAbility {
                source: trenchpost,
                ability: trench_mill_ab,
                target: TargetRef::Player(BOB),
                payment: Some(spend(&[(ManaType::Colourless, 3)])),
            },
        );
        game = pass_priority(&game);
        game = pass_priority(&game);

        assert_eq!(find_card_zone(&game, CardId(4)), ObjectZone::Graveyard(BOB));
        assert_eq!(
            game.execution().window().entries().len(),
            1,
            "Kozilek's shuffle trigger must be on the stack"
        );

        // In response to Kozilek's shuffle trigger, Alice activates Mikokoro -> Bob attempts to
        // draw from an empty library and loses to SBA 704.5b!
        game = advance(
            &game,
            ALICE,
            GameCommand::ActivateUntargetedAbility {
                source: mikokoro,
                ability: mikokoro_draw_ab,
                payment: Some(spend(&[(ManaType::Colourless, 2)])),
            },
        );
        game = pass_priority(&game);
        game = pass_priority(&game);

        assert_eq!(
            game.outcome(),
            Some(GameOutcome::Winner(ALICE)),
            "Bob must lose to SBA 704.5b drawing from empty library before Kozilek's shuffle trigger resolves"
        );
    });
}

#[test]
fn wave9_cr810_9_two_headed_giant_shared_life_half_rounding_and_each_opponent() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let agate_p = compile_custom(
            &vocab,
            "Agate Instigator",
            Some("{1}{R}"),
            "Creature — Lizard Rogue",
            "Whenever another creature you control enters, this creature deals 1 damage to each opponent.",
            Some("1"),
            Some("3"),
        );
        let pox_plague_p = compile_custom(
            &vocab,
            "Pox Plague",
            Some("{B}{B}{B}{B}{B}"),
            "Sorcery",
            "Each player loses half their life, then discards half the cards in their hand, then sacrifices half the permanents they control of their choice. Round down each time.",
            None,
            None,
        );
        let bears_p = compile_from_faces_json(&vocab, "Grizzly Bears");

        // Part A (CR 810.9a): In 2HG, Agate Instigator deals 1 damage to Bob AND 1 damage to Dave,
        // reducing Team 1's shared life total by 2 (30 -> 28).
        let mut game_a = setup_game_with_seed_mut(
            vocab.clone(),
            vec![ALICE, CAROL, BOB, DAVE],
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    agate_p,
                ),
                seed(2, ALICE, ObjectDestination::Hand, bears_p),
            ],
            vec![(ALICE, vec![(ManaType::Green, 1), (ManaType::Colourless, 1)])],
            30,
            Step::PrecombatMain,
            |s| {
                s.table_variant = TableVariant::TwoHeadedGiant;
                s.seat_teams = BTreeMap::from([
                    (ALICE, TeamId(0)),
                    (CAROL, TeamId(0)),
                    (BOB, TeamId(1)),
                    (DAVE, TeamId(1)),
                ]);
            },
            |_| Ok(()),
        );
        let bears = find_card(&game_a, CardId(2));
        game_a = advance(
            &game_a,
            ALICE,
            GameCommand::CastUntargeted {
                spell: bears,
                payment: Some(spend(&[(ManaType::Green, 1), (ManaType::Colourless, 1)])),
            },
        );
        while !game_a.execution().window().entries().is_empty() {
            game_a = pass_priority(&game_a);
        }
        assert_eq!(life_of(&game_a, ALICE), RulesInteger::from(30));
        assert_eq!(life_of(&game_a, CAROL), RulesInteger::from(30));
        assert_eq!(
            life_of(&game_a, BOB),
            RulesInteger::from(28),
            "2HG CR 810.9a: 1 damage to Bob + 1 damage to Dave = 2 shared team life lost"
        );
        assert_eq!(life_of(&game_a, DAVE), RulesInteger::from(28));

        // Part B (CR 810.9e): Pox Plague ("Each player loses half their life... Round down").
        // Team 0 at 25 life: each teammate loses floor(25/2) = 12 -> total 24 lost -> Team 0 at 1!
        // Team 1 at 24 life: each teammate loses floor(24/2) = 12 -> total 24 lost -> Team 1 at 0 (loses)!
        let mut game_b = setup_game_with_seed_mut(
            vocab,
            vec![ALICE, CAROL, BOB, DAVE],
            ALICE,
            vec![seed(1, ALICE, ObjectDestination::Hand, pox_plague_p)],
            vec![(ALICE, vec![(ManaType::Black, 5)])],
            25,
            Step::PrecombatMain,
            |s| {
                s.table_variant = TableVariant::TwoHeadedGiant;
                s.seat_teams = BTreeMap::from([
                    (ALICE, TeamId(0)),
                    (CAROL, TeamId(0)),
                    (BOB, TeamId(1)),
                    (DAVE, TeamId(1)),
                ]);
                for entry in &mut s.life {
                    if entry.player == BOB || entry.player == DAVE {
                        entry.total = RulesInteger::from(24);
                    }
                }
            },
            |_| Ok(()),
        );
        let pox = find_card(&game_b, CardId(1));
        game_b = advance(
            &game_b,
            ALICE,
            GameCommand::CastUntargeted {
                spell: pox,
                payment: Some(spend(&[(ManaType::Black, 5)])),
            },
        );
        for _ in 0..20 {
            if game_b.outcome().is_some() || game_b.execution().window().entries().is_empty() {
                break;
            }
            game_b = pass_priority(&game_b);
        }
        assert_eq!(
            life_of(&game_b, ALICE),
            RulesInteger::from(1),
            "CR 810.9e: Team 0 at 25 loses 12 + 12 = 24, surviving at 1 life"
        );
        assert_eq!(life_of(&game_b, CAROL), RulesInteger::from(1));
        assert_eq!(
            life_of(&game_b, BOB),
            RulesInteger::from(0),
            "CR 810.9e: Team 1 at 24 loses 12 + 12 = 24, dropping to 0 life"
        );
        assert_eq!(life_of(&game_b, DAVE), RulesInteger::from(0));
        assert!(
            game_b.outcome().is_some(),
            "Team 1 at 0 shared life must lose the 2HG game"
        );
    });
}

#[test]
fn wave9_cr700_16_mjolnir_equip_worthy_predicate_enforcement() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let mjolnir_p = compile_custom(
            &vocab,
            "Mjölnir, Hammer of Thor",
            Some("{3}{R}"),
            "Legendary Artifact — Equipment",
            "When Mjölnir enters, it deals 4 damage to up to one target creature.\nDouble all damage equipped creature would deal.\nEquip worthy {1} (A creature is worthy if it's a legendary non-Villain that's red and/or white.)\n{2}{R}, Discard this card: It deals 2 damage to each creature.",
            None,
            None,
        );
        let worthy_hero = compile_custom(
            &vocab,
            "Thor, Worthy Hero",
            Some("{2}{R}{W}"),
            "Legendary Creature — God Warrior",
            "",
            Some("4"),
            Some("4"),
        );
        let red_villain = compile_custom(
            &vocab,
            "Loki, Red Villain",
            Some("{2}{R}"),
            "Legendary Creature — God Villain",
            "",
            Some("3"),
            Some("3"),
        );
        let green_legend = compile_custom(
            &vocab,
            "Eladamri, Green Legend",
            Some("{1}{G}"),
            "Legendary Creature — Elf Warrior",
            "",
            Some("2"),
            Some("2"),
        );
        let nonlegend_white = compile_custom(
            &vocab,
            "Ordinary Knight",
            Some("{1}{W}"),
            "Creature — Human Knight",
            "",
            Some("2"),
            Some("2"),
        );

        // Equip worthy {1} is the battlefield activated ability (the other is discard from hand).
        let equip_ab = mjolnir_p
            .activated
            .iter()
            .find(|ab| format!("{:?}", ab.body).contains("Attach"))
            .expect("Mjolnir Equip worthy ability")
            .id;

        let game = setup_game(
            vocab,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    mjolnir_p,
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    worthy_hero,
                ),
                seed(
                    3,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    red_villain,
                ),
                seed(
                    4,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    green_legend,
                ),
                seed(
                    5,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    nonlegend_white,
                ),
            ],
            vec![(ALICE, vec![(ManaType::Colourless, 4)])],
            Step::PrecombatMain,
        );
        let mjolnir = find_card(&game, CardId(1));
        let hero = find_card(&game, CardId(2));
        let villain = find_card(&game, CardId(3));
        let green = find_card(&game, CardId(4));
        let nonlegend = find_card(&game, CardId(5));

        // Unworthy targets MUST be rejected atomically!
        for (label, target) in [
            ("legendary red Villain", villain),
            ("legendary green non-R/W", green),
            ("non-legendary white", nonlegend),
        ] {
            assert!(
                try_advance(
                    &game,
                    ALICE,
                    GameCommand::ActivateAbility {
                        source: mjolnir,
                        ability: equip_ab,
                        target: TargetRef::Object(target),
                        payment: Some(spend(&[(ManaType::Colourless, 1)])),
                    },
                )
                .is_err(),
                "Equip worthy MUST reject {label}"
            );
        }

        // Worthy target (legendary, non-Villain, red/white) MUST succeed and attach Mjölnir!
        let mut game = advance(
            &game,
            ALICE,
            GameCommand::ActivateAbility {
                source: mjolnir,
                ability: equip_ab,
                target: TargetRef::Object(hero),
                payment: Some(spend(&[(ManaType::Colourless, 1)])),
            },
        );
        game = pass_priority(&game);
        game = pass_priority(&game);
        assert_eq!(
            game.execution().attached_to(mjolnir),
            Some(TargetRef::Object(hero)),
            "Equip worthy must attach Mjölnir to the legendary non-Villain R/W creature"
        );
    });
}

#[test]
fn wave9_cr118_12_obstinate_baloth_triggers_on_opponent_resolution_discard_cost() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let baloth_p = compile_custom(
            &vocab,
            "Obstinate Baloth",
            Some("{2}{G}{G}"),
            "Creature — Beast",
            "When this creature enters, you gain 4 life.\nIf a spell or ability an opponent controls causes you to discard this card, put it onto the battlefield instead of putting it into your graveyard.",
            Some("4"),
            Some("4"),
        );
        let opponent_ward_p = compile_custom(
            &vocab,
            "Discard Ward Test",
            Some("{1}{B}"),
            "Creature — Horror",
            "Ward—Discard a card.",
            Some("2"),
            Some("2"),
        );
        let bolt_p = compile_from_faces_json(&vocab, "Lightning Bolt");

        let mut game = setup_game(
            vocab,
            vec![
                seed(1, ALICE, ObjectDestination::Hand, baloth_p),
                seed(2, ALICE, ObjectDestination::Hand, bolt_p),
                seed(
                    3,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    opponent_ward_p,
                ),
            ],
            vec![(ALICE, vec![(ManaType::Red, 1)])],
            Step::PrecombatMain,
        );
        let baloth = find_card(&game, CardId(1));
        let bolt = find_card(&game, CardId(2));
        let ward_creature = find_card(&game, CardId(3));

        // Alice casts Lightning Bolt targeting Bob's Ward—Discard creature -> Bob's Ward trigger
        // goes on the stack. When Ward resolves, Alice pays the resolution-time discard cost by
        // discarding Obstinate Baloth -> CR 118.12 opponent-controlled ability still triggers
        // Obstinate Baloth's replacement, putting Baloth onto the battlefield!
        game = advance(
            &game,
            ALICE,
            GameCommand::CastPaid {
                spell: bolt,
                target: TargetRef::Object(ward_creature),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        // Resolve Bob's Ward trigger on top of the stack.
        game = pass_priority(&game);
        game = pass_priority(&game);
        for _ in 0..8 {
            let Some(dec) = game.pending_decision().cloned() else {
                break;
            };
            let reply = match dec.frame() {
                RuleFrame::OptionalEffect(_) => {
                    DecisionReply::OptionalEffect(OptionalEffectChoice::Take)
                }
                RuleFrame::PromptChoice(frame) => match &frame.domain {
                    ResolvedPromptDomain::Objects { candidates, .. } => {
                        assert!(candidates.contains(&baloth));
                        DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![baloth]))
                    }
                    other => panic!("unexpected ward prompt: {other:?}"),
                },
                other => panic!("unexpected ward decision: {other:?}"),
            };
            game = advance(
                &game,
                dec.chooser(),
                GameCommand::Reply {
                    decision: dec.id(),
                    choice: reply,
                },
            );
        }
        assert_eq!(
            find_card_zone(&game, CardId(1)),
            ObjectZone::Battlefield,
            "Obstinate Baloth must enter the battlefield when discarded to an opponent's Ward—Discard cost"
        );
    });
}
