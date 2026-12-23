//! Live `GameState` regression tests for Phase B4 systemic CR fixes:
//! 1. Resolved continuous effects (`allows_stack` in `evaluation.rs`) apply to stack spells:
//!    *Judith, Carnage Connoisseur* granting deathtouch + lifelink and *Blind Seer* changing color.
//! 2. Player-only vs planeswalker attack taxes (`AttackRequirement::PayPerAttacker`):
//!    *Propaganda* taxes attacking the player but NOT their planeswalkers, while
//!    player+planeswalker taxes cover both (CR 508.1d).
//! 3. `ConditionalCastCost::MutateHybrid` / `MayhemHybrid` accepts every hybrid variant via
//!    explicit `hybrid_choices`, explicit `ManaPayment`, or auto-pay from the floating pool
//!    (*Regal Leosaur*).
//! 4. CR 111.8 departed token guard in `zone_op.rs`: flickering a token (*Cloudshift* on a Soldier
//!    token) exiles it without crashing (`UnexpectedUnchangedMove`) and does not return it, while
//!    flickering a real creature card returns it cleanly.
//! 5. `EventValueKind::ManaSpentToCast` (and sibling cast-summary event values) fall back to
//!    `explicit_source` in `characteristics.cast_summaries` during entry-counter evaluation
//!    (*Marath, Will of the Wild*).
//! 6. `ZoneCastExt::max_mv` enforcement across `library_access.rs` (`LibraryTop` and temporary
//!    `Exile` cast permissions).
//! 7. `ObjectFilterFlags::SUSPECTED` LKI in death triggers (`occurrence/matching.rs`) AND
//!    `MinimumLifeTotal` filtering out inactive higher floors (`f <= current_life`) so an active
//!    lower floor (*Ali from Cairo*) still caps lethal damage.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::compile_v2_with_reason;
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::RulesInteger;
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_contracts::names::NameRules;
use spellwake_engine::{
    characteristics::{Color, KeywordAbility},
    combat::{AttackDeclaration, CombatDecision, CombatRules},
    effects::{CounterKind, DecisionReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, NativeCandidate, RuleFrame},
    mana::{CastMode, CastingPayment, FloatingMana, HybridSide, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, GameObject, ObjectDestination, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::Program,
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    toolbox::PromptChoiceReply,
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members = vec![
        "Beast",
        "Bear",
        "Cat",
        "Dinosaur",
        "Elemental",
        "Human",
        "Imp",
        "Shaman",
        "Soldier",
        "Wizard",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect::<Vec<_>>();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("stage3-phase-b4-fixes".into(), [14u8; 32], members)
            .expect("vocab"),
    )
}

fn compile_card(
    vocab: &CreatureTypeVocabulary,
    name: &str,
    type_line: &str,
    mana_cost: Option<&str>,
    pt: Option<(&str, &str)>,
    oracle_text: &str,
) -> Program {
    let card = InventoryCard {
        scryfall_id: "00000000-0000-0000-0000-000000000000".to_string(),
        oracle_id: Some("00000000-0000-0000-0000-000000000005".to_string()),
        name: name.to_string(),
        layout: "normal".to_string(),
        faces: vec![CatalogFace {
            name: name.to_string(),
            type_line: Some(type_line.to_string()),
            oracle_text: Some(oracle_text.to_string()),
            mana_cost: mana_cost.map(str::to_string),
            power: pt.map(|(p, _)| p.to_string()),
            toughness: pt.map(|(_, t)| t.to_string()),
            color_indicator: None,
        }],
        legalities: BTreeMap::new(),
        eligible_formats: Vec::new(),
        required_by_base_formats: true,
        program_evidence: "stage3-phase-b4-fixes",
    };
    let program = compile_v2_with_reason(&card, vocab)
        .unwrap_or_else(|e| panic!("failed to compile {name}: {e:?}"));
    program
        .validate(vocab)
        .unwrap_or_else(|e| panic!("failed to validate {name}: {e:?}"));
    program
}

fn make_planeswalker(vocab: &CreatureTypeVocabulary, loyalty: i64) -> Program {
    let mut program = compile_card(vocab, "Test Walker", "Artifact", Some("{0}"), None, "Flash");
    program.card_types = BTreeSet::from([spellwake_engine::program::CardType::Planeswalker]);
    program.printed_loyalty = Some(loyalty.into());
    program
        .validate(vocab)
        .unwrap_or_else(|e| panic!("failed to validate planeswalker: {e:?}"));
    program
}

fn start_game_at(
    vocab: Arc<CreatureTypeVocabulary>,
    active: SeatId,
    step: Step,
    life: i64,
    mut cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
) -> GameState {
    for i in 0..8 {
        cards.push(SeedCard {
            card: CardId(1000 + i as u64),
            owner: ALICE,
            destination: ObjectDestination::LibraryBottom,
            program: Program::artifact(None, vec![]),
        });
        cards.push(SeedCard {
            card: CardId(2000 + i as u64),
            owner: BOB,
            destination: ObjectDestination::LibraryBottom,
            program: Program::artifact(None, vec![]),
        });
    }
    let battlefield_order = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "stage3-phase-b4-fixes".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "stage3-phase-b4-fixes-v1".into(),
        "stage3-phase-b4-fixes".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let seed = GameSeed::with_uniform_life(
        vec![ALICE, BOB],
        active,
        cards,
        battlefield_order,
        mana.iter()
            .map(|&(player, mana_type, amount)| FloatingMana {
                player,
                mana_type,
                amount: amount.into(),
            })
            .collect(),
        life.into(),
        CombatRules::UnrestrictedFreeForAll,
        vocab,
        names,
    );
    GameState::initialize_scheduled(GameId(1), context, seed, TurnStart { number: 1, step })
        .expect("init game")
        .into_state()
}

fn object(game: &GameState, card: u64) -> &GameObject {
    let cards = game.execution().window().cards();
    cards
        .get(cards.current_identity(CardId(card)).expect("card id"))
        .expect("object")
}

fn try_advance(
    game: &GameState,
    actor: SeatId,
    command: GameCommand,
) -> Result<NativeCandidate, spellwake_engine::game::GameError> {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command,
    })
}

fn advance(game: &GameState, actor: SeatId, command: GameCommand) -> NativeCandidate {
    try_advance(game, actor, command.clone())
        .unwrap_or_else(|e| panic!("command {command:?} failed: {e:?}"))
}

fn pass(game: &GameState) -> GameState {
    let WindowPhase::Priority(PriorityPhase::Ready { holder }) = game.execution().window().phase()
    else {
        panic!(
            "expected priority, got {:?}, pending={:?}",
            game.execution().window().phase(),
            game.pending_decision()
        );
    };
    advance(game, holder, GameCommand::Pass).into_state()
}

fn resolve_top(game: &GameState) -> GameState {
    let mut g = game.clone();
    for _ in 0..2 {
        g = pass(&g);
    }
    g
}

fn reply(game: &GameState, choice: DecisionReply) -> GameState {
    let pending = game.pending_decision().expect("expected pending decision");
    advance(
        game,
        pending.chooser(),
        GameCommand::Reply {
            decision: pending.id(),
            choice,
        },
    )
    .into_state()
}

fn pay_mana(items: &[(ManaType, i64)]) -> ManaPayment {
    ManaPayment {
        from_lots: Default::default(),
        spend: items
            .iter()
            .map(|&(mana_type, amount)| ManaSpend {
                mana_type,
                amount: amount.into(),
            })
            .collect(),
    }
}

fn hand_count(game: &GameState, seat: SeatId) -> usize {
    game.execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Hand(seat))
        .count()
}

fn life_of(game: &GameState, seat: SeatId) -> RulesInteger {
    game.execution()
        .life_total(seat)
        .expect("life total")
        .clone()
}

// =========================================================================
// 1. Stack spell continuous effects (Judith, Carnage Connoisseur & Blind Seer)
// =========================================================================

#[test]
fn judith_and_blind_seer_apply_resolved_effects_to_stack_spells() {
    let vocab = test_vocab();
    let judith = compile_card(
        &vocab,
        "Judith, Carnage Connoisseur",
        "Legendary Creature \u{2014} Human Shaman",
        Some("{3}{B}{R}"),
        Some(("3", "4")),
        "Whenever you cast an instant or sorcery spell, choose one —\n\
         • That spell gains deathtouch and lifelink.\n\
         • Create a 2/2 red Imp creature token with \"When this creature dies, it deals 2 damage to each opponent.\"",
    );
    let shock = compile_card(
        &vocab,
        "Shock",
        "Instant",
        Some("{R}"),
        None,
        "Shock deals 2 damage to any target.",
    );
    let beast = compile_card(
        &vocab,
        "Hill Giant",
        "Creature \u{2014} Beast",
        Some("{3}{R}"),
        Some(("4", "4")),
        "",
    );

    // Part A: Judith grants deathtouch + lifelink to Shock on the stack.
    let mut game = start_game_at(
        vocab.clone(),
        ALICE,
        Step::PrecombatMain,
        20,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: judith,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: shock.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: beast,
            },
        ],
        &[(ALICE, ManaType::Red, 1)],
    );
    let shock_id = object(&game, 2).id();
    let beast_id = object(&game, 3).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: shock_id,
            target: Some(TargetRef::Object(beast_id)),
            payment: CastingPayment::default(),
        },
    )
    .into_state();
    // Judith's modal trigger asks Alice to choose mode 0 (deathtouch + lifelink).
    if game.pending_decision().is_some() {
        game = reply(
            &game,
            DecisionReply::TriggerModes(vec![CastMode {
                mode: 0,
                target: None,
                targets: vec![],
            }]),
        );
    }
    // Resolve Judith's trigger, then resolve Shock.
    let shock_stack_id = object(&game, 2).id();
    game = resolve_top(&game);
    let eval_mid = game
        .execution()
        .evaluated_characteristics()
        .expect("eval mid");
    let shock_mid = eval_mid.get(shock_stack_id).expect("shock on stack");
    assert!(
        shock_mid.has_keyword(KeywordAbility::Deathtouch)
            && shock_mid.has_keyword(KeywordAbility::Lifelink),
        "Judith trigger must grant Deathtouch and Lifelink to Shock while it is on the stack"
    );
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 3).zone(),
        ObjectZone::Graveyard(BOB),
        "deathtouch granted to Shock on the stack must kill the 4/4 Beast"
    );
    assert_eq!(
        life_of(&game, ALICE),
        RulesInteger::from(22),
        "lifelink granted to Shock on the stack must heal Alice from 20 to 22"
    );

    // Part B: Blind Seer changes Shock's color on the stack from Red to Blue.
    let blind_seer = compile_card(
        &vocab,
        "Blind Seer",
        "Legendary Creature \u{2014} Human Wizard",
        Some("{2}{U}{U}"),
        Some(("3", "3")),
        "{1}{U}: Target spell or permanent becomes the color of your choice until end of turn.",
    );
    let mut game = start_game_at(
        vocab,
        ALICE,
        Step::PrecombatMain,
        20,
        vec![
            SeedCard {
                card: CardId(10),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: blind_seer,
            },
            SeedCard {
                card: CardId(11),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: shock,
            },
        ],
        &[(ALICE, ManaType::Red, 1), (BOB, ManaType::Blue, 2)],
    );
    let shock2_id = object(&game, 11).id();
    let seer_id = object(&game, 10).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: shock2_id,
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment::default(),
        },
    )
    .into_state();
    let shock_stack_entry = game
        .execution()
        .window()
        .entries()
        .last()
        .expect("Shock on stack")
        .id();
    let shock_stack_obj = object(&game, 11).id();
    // Alice passes priority to Bob so Bob can activate Blind Seer targeting Shock on the stack.
    game = pass(&game);
    let seer_ab = game
        .execution()
        .evaluated_characteristics()
        .expect("eval")
        .get(seer_id)
        .expect("Blind Seer view")
        .printed_text
        .activated
        .first()
        .expect("Blind Seer activated ability")
        .id;
    game = advance(
        &game,
        BOB,
        GameCommand::ActivateAbility {
            source: seer_id,
            ability: seer_ab,
            target: TargetRef::Stack(shock_stack_entry),
            payment: Some(pay_mana(&[(ManaType::Blue, 2)])),
        },
    )
    .into_state();
    // Resolve Blind Seer's ability while Shock remains on the stack.
    game = resolve_top(&game);
    game = reply(
        &game,
        DecisionReply::PromptChoice(PromptChoiceReply::Color(ManaType::Blue)),
    );
    let eval = game
        .execution()
        .evaluated_characteristics()
        .expect("eval after Blind Seer");
    let shock_view = eval.get(shock_stack_obj).expect("Shock still on stack");
    assert_eq!(
        shock_view.current_colors,
        BTreeSet::from([Color::Blue]),
        "Blind Seer must change Shock's color on the stack to Blue (and not Red)"
    );
}

// =========================================================================
// 2. Player-only vs planeswalker attack taxes (Propaganda vs Norn's Annex)
// =========================================================================

#[test]
fn propaganda_does_not_tax_planeswalker_attack_while_player_and_pw_tax_does() {
    let vocab = test_vocab();
    let propaganda = compile_card(
        &vocab,
        "Propaganda",
        "Enchantment",
        Some("{2}{U}"),
        None,
        "Creatures can't attack you unless their controller pays {2} for each creature they control that's attacking you.",
    );
    let pw_and_player_tax = compile_card(
        &vocab,
        "Tax Both",
        "Enchantment",
        Some("{2}{W}"),
        None,
        "Creatures can't attack you or planeswalkers you control unless their controller pays {2} for each creature they control that's attacking you or a planeswalker you control.",
    );
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "Haste",
    );
    let walker = make_planeswalker(&vocab, 5);

    // Part A: Propaganda taxes attacking Bob directly, NOT Bob's planeswalker.
    let game = start_game_at(
        vocab.clone(),
        ALICE,
        Step::DeclareAttackers,
        20,
        vec![
            SeedCard {
                card: CardId(1),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: propaganda,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: walker.clone(),
            },
        ],
        &[],
    );
    let bear_id = object(&game, 2).id();
    let pw_id = object(&game, 3).id();

    // Attacking Bob directly under Propaganda requires paying {2} (pending PayAttackCost).
    let attack_bob = reply(
        &game,
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker: bear_id,
            defender: BOB,
            defending_planeswalker: None,
        }]),
    );
    assert!(
        matches!(
            attack_bob.pending_decision().map(|p| p.frame()),
            Some(RuleFrame::Combat(CombatDecision::Attackers(frame))) if frame.payment().is_some()
        ),
        "Propaganda must demand attack tax when attacking Bob directly, got: {:?}",
        attack_bob.pending_decision()
    );
    // Trying to pay {0} fails.
    let pending_tax = attack_bob.pending_decision().expect("tax decision");
    assert!(
        try_advance(
            &attack_bob,
            ALICE,
            GameCommand::Reply {
                decision: pending_tax.id(),
                choice: DecisionReply::PayAttackCost {
                    selected_objects: vec![],
                    life_symbols: 0.into(),
                    mana: ManaPayment::default(),
                },
            },
        )
        .is_err(),
        "Propaganda must reject paying 0 mana when attacking Bob directly"
    );

    // Attacking Bob's planeswalker under Propaganda requires ZERO tax (proceeds cleanly without PayAttackCost).
    let attack_pw = reply(
        &game,
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker: bear_id,
            defender: BOB,
            defending_planeswalker: Some(pw_id),
        }]),
    );
    assert!(
        attack_pw.pending_decision().is_none(),
        "Propaganda must NOT tax attacking Bob's planeswalker, got: {:?}",
        attack_pw.pending_decision()
    );

    // Part B: Player+planeswalker tax demands {2} for BOTH Bob and Bob's planeswalker.
    let game_both = start_game_at(
        vocab,
        ALICE,
        Step::DeclareAttackers,
        20,
        vec![
            SeedCard {
                card: CardId(10),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: pw_and_player_tax,
            },
            SeedCard {
                card: CardId(11),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear,
            },
            SeedCard {
                card: CardId(12),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: walker,
            },
        ],
        &[(ALICE, ManaType::Colourless, 2)],
    );
    let bear2_id = object(&game_both, 11).id();
    let pw2_id = object(&game_both, 12).id();

    let attack_pw2 = reply(
        &game_both,
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker: bear2_id,
            defender: BOB,
            defending_planeswalker: Some(pw2_id),
        }]),
    );
    assert!(
        matches!(
            attack_pw2.pending_decision().map(|p| p.frame()),
            Some(RuleFrame::Combat(CombatDecision::Attackers(frame))) if frame.payment().is_some()
        ),
        "player+planeswalker tax must demand attack tax when attacking Bob's planeswalker"
    );
    let paid_pw = reply(
        &attack_pw2,
        DecisionReply::PayAttackCost {
            selected_objects: vec![],
            life_symbols: 0.into(),
            mana: pay_mana(&[(ManaType::Colourless, 2)]),
        },
    );
    assert!(
        paid_pw.pending_decision().is_none(),
        "paying {{2}} must satisfy the player+planeswalker attack tax"
    );
}

// =========================================================================
// 3. MutateHybrid accepts all hybrid color variants (Regal Leosaur)
// =========================================================================

#[test]
fn mutate_hybrid_accepts_all_hybrid_color_variants() {
    let vocab = test_vocab();
    let leosaur = compile_card(
        &vocab,
        "Regal Leosaur",
        "Creature \u{2014} Dinosaur Cat",
        Some("{R}{W}"),
        Some(("2", "2")),
        "Mutate {1}{R/W}\nWhenever this creature mutates, other creatures you control get +2/+1 until end of turn.",
    );
    let cat = compile_card(
        &vocab,
        "Savannah Lions",
        "Creature \u{2014} Cat",
        Some("{W}"),
        Some(("2", "1")),
        "",
    );

    let run_mutate = |mana: &[(SeatId, ManaType, i64)],
                      explicit_pay: Option<ManaPayment>,
                      hybrid_choices: Vec<HybridSide>| {
        let game = start_game_at(
            vocab.clone(),
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: leosaur.clone(),
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: cat.clone(),
                },
            ],
            mana,
        );
        let leo_id = object(&game, 1).id();
        let cat_id = object(&game, 2).id();
        try_advance(
            &game,
            ALICE,
            GameCommand::CastWithResources {
                spell: leo_id,
                target: Some(TargetRef::Object(cat_id)),
                payment: CastingPayment {
                    use_alternative: true,
                    hybrid_choices,
                    mana: explicit_pay,
                    ..CastingPayment::default()
                },
            },
        )
    };

    // First hybrid color ({1}{R}) succeeds via explicit ManaPayment without hybrid_choices.
    let res_r = run_mutate(
        &[(ALICE, ManaType::Colourless, 1), (ALICE, ManaType::Red, 1)],
        Some(pay_mana(&[(ManaType::Colourless, 1), (ManaType::Red, 1)])),
        vec![],
    );
    assert!(
        res_r.is_ok(),
        "Mutate {{1}}{{R/W}} with {{1}}{{R}} must succeed: {:?}",
        res_r.err()
    );

    // Second hybrid color ({1}{W}) also succeeds via explicit ManaPayment without hybrid_choices!
    let res_w = run_mutate(
        &[
            (ALICE, ManaType::Colourless, 1),
            (ALICE, ManaType::White, 1),
        ],
        Some(pay_mana(&[(ManaType::Colourless, 1), (ManaType::White, 1)])),
        vec![],
    );
    assert!(
        res_w.is_ok(),
        "Mutate {{1}}{{R/W}} with {{1}}{{W}} must succeed: {:?}",
        res_w.err()
    );

    // Explicit HybridSide::Second with both {R} and {W} floating consumes {W} and leaves {R}.
    let game_explicit = run_mutate(
        &[
            (ALICE, ManaType::Colourless, 1),
            (ALICE, ManaType::Red, 1),
            (ALICE, ManaType::White, 1),
        ],
        Some(pay_mana(&[(ManaType::Colourless, 1), (ManaType::White, 1)])),
        vec![HybridSide::Second],
    )
    .expect("explicit HybridSide::Second must succeed")
    .into_state();
    assert_eq!(
        game_explicit
            .execution()
            .unrestricted_mana(ALICE, ManaType::Red),
        RulesInteger::from(1),
        "choosing HybridSide::Second for {{1}}{{R/W}} must spend {{W}} and leave {{R}}"
    );
    assert_eq!(
        game_explicit
            .execution()
            .unrestricted_mana(ALICE, ManaType::White),
        RulesInteger::from(0)
    );

    // Wrong color ({1}{G}) is rejected.
    let res_g = run_mutate(
        &[
            (ALICE, ManaType::Colourless, 1),
            (ALICE, ManaType::Green, 1),
        ],
        Some(pay_mana(&[(ManaType::Colourless, 1), (ManaType::Green, 1)])),
        vec![],
    );
    assert!(
        res_g.is_err(),
        "Mutate {{1}}{{R/W}} with {{1}}{{G}} must fail"
    );

    // Pure-colored hybrid Mutate {R/W} succeeds via floating-pool auto-pay (`mana: None`).
    let pure_hybrid_mutate = compile_card(
        &vocab,
        "Pure Hybrid Mutate",
        "Creature \u{2014} Cat",
        Some("{1}{R}{W}"),
        Some(("2", "2")),
        "Mutate {R/W}",
    );
    let game_auto = start_game_at(
        vocab,
        ALICE,
        Step::PrecombatMain,
        20,
        vec![
            SeedCard {
                card: CardId(20),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: pure_hybrid_mutate,
            },
            SeedCard {
                card: CardId(21),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: cat,
            },
        ],
        &[(ALICE, ManaType::White, 1)],
    );
    let pure_id = object(&game_auto, 20).id();
    let cat2_id = object(&game_auto, 21).id();
    let res_auto = try_advance(
        &game_auto,
        ALICE,
        GameCommand::CastWithResources {
            spell: pure_id,
            target: Some(TargetRef::Object(cat2_id)),
            payment: CastingPayment {
                use_alternative: true,
                ..CastingPayment::default()
            },
        },
    );
    assert!(
        res_auto.is_ok(),
        "Mutate {{R/W}} must auto-pay {{W}} from floating pool with mana=None: {:?}",
        res_auto.err()
    );
}

// =========================================================================
// 4. CR 111.8 token flicker without UnexpectedUnchangedMove (Cloudshift)
// =========================================================================

#[test]
fn cloudshift_flickering_token_exiles_cleanly_while_real_card_returns() {
    let vocab = test_vocab();
    let raise_the_alarm = compile_card(
        &vocab,
        "Make Soldier",
        "Instant",
        Some("{W}"),
        None,
        "Create a 1/1 white Soldier creature token.",
    );
    let cloudshift = compile_card(
        &vocab,
        "Cloudshift",
        "Instant",
        Some("{W}"),
        None,
        "Exile target creature you control, then return that card to the battlefield under your control.",
    );
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );

    let mut game = start_game_at(
        vocab,
        ALICE,
        Step::PrecombatMain,
        20,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: raise_the_alarm,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: cloudshift.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: cloudshift,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear,
            },
        ],
        &[(ALICE, ManaType::White, 4)],
    );

    // Create a Soldier token.
    let rta_id = object(&game, 1).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: rta_id,
            target: None,
            payment: CastingPayment::default(),
        },
    )
    .into_state();
    game = resolve_top(&game);
    let tokens_before: Vec<_> = game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Battlefield && o.is_token())
        .map(|o| o.id())
        .collect();
    assert_eq!(tokens_before.len(), 1, "Make Soldier must create 1 token");

    // Flicker the Soldier token with Cloudshift: resolves cleanly without UnexpectedUnchangedMove
    // and leaves 0 tokens on the battlefield (CR 111.8).
    let cs_tok_id = object(&game, 2).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: cs_tok_id,
            target: Some(TargetRef::Object(tokens_before[0])),
            payment: CastingPayment::default(),
        },
    )
    .into_state();
    game = resolve_top(&game);
    let tokens_after: Vec<_> = game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Battlefield && o.is_token())
        .map(|o| o.id())
        .collect();
    assert!(
        tokens_after.is_empty(),
        "flickered token must not return to the battlefield (CR 111.8)"
    );

    // Flicker real Bear card with Cloudshift: returns as a fresh battlefield incarnation.
    let bear_before = object(&game, 4).id();
    let cs_bear_id = object(&game, 3).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: cs_bear_id,
            target: Some(TargetRef::Object(bear_before)),
            payment: CastingPayment::default(),
        },
    )
    .into_state();
    game = resolve_top(&game);
    let bear_after = object(&game, 4);
    assert_eq!(bear_after.zone(), ObjectZone::Battlefield);
    assert_ne!(
        bear_after.id(),
        bear_before,
        "flickered real creature card must return as a fresh battlefield incarnation"
    );
}

// =========================================================================
// 5. ManaSpentToCast entry counters fallback to cast_summaries (Marath)
// =========================================================================

#[test]
fn marath_receives_mana_spent_to_cast_entry_counters() {
    let vocab = test_vocab();
    let marath = compile_card(
        &vocab,
        "Marath, Will of the Wild",
        "Legendary Creature \u{2014} Elemental Beast",
        Some("{R}{G}{W}"),
        Some(("0", "0")),
        "Marath, Will of the Wild enters with a number of +1/+1 counters on it equal to the amount of mana spent to cast it.",
    );
    let creature_tax = compile_card(
        &vocab,
        "Creature Tax",
        "Enchantment",
        Some("{2}"),
        None,
        "Creature spells cost {1} more to cast.",
    );

    // Cast normally for {R}{G}{W} (3 mana) -> enters with 3 +1/+1 counters.
    let mut game = start_game_at(
        vocab.clone(),
        ALICE,
        Step::PrecombatMain,
        20,
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: marath.clone(),
        }],
        &[
            (ALICE, ManaType::Red, 1),
            (ALICE, ManaType::Green, 1),
            (ALICE, ManaType::White, 1),
        ],
    );
    let marath_id = object(&game, 1).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: marath_id,
            target: None,
            payment: CastingPayment {
                mana: Some(pay_mana(&[
                    (ManaType::Red, 1),
                    (ManaType::Green, 1),
                    (ManaType::White, 1),
                ])),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    let marath_bf = object(&game, 1);
    assert_eq!(marath_bf.zone(), ObjectZone::Battlefield);
    assert_eq!(
        game.execution()
            .counters_of_kind(marath_bf.id(), CounterKind::PlusOne),
        RulesInteger::from(3),
        "Marath cast for {{R}}{{G}}{{W}} must enter with 3 +1/+1 counters"
    );

    // Cast with a {1} creature tax for {1}{R}{G}{W} (4 mana) -> enters with 4 +1/+1 counters.
    // Then flicker Marath with Cloudshift ({W}): Marath was NOT cast when returning from exile,
    // so it must NOT bleed Cloudshift's 1 spent mana -> enters with 0 counters and dies to SBA!
    let cloudshift = compile_card(
        &vocab,
        "Cloudshift",
        "Instant",
        Some("{W}"),
        None,
        "Exile target creature you control, then return that card to the battlefield under your control.",
    );
    let mut game2 = start_game_at(
        vocab,
        ALICE,
        Step::PrecombatMain,
        20,
        vec![
            SeedCard {
                card: CardId(10),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: marath,
            },
            SeedCard {
                card: CardId(11),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: creature_tax,
            },
            SeedCard {
                card: CardId(12),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: cloudshift,
            },
        ],
        &[
            (ALICE, ManaType::Colourless, 1),
            (ALICE, ManaType::Red, 1),
            (ALICE, ManaType::Green, 1),
            (ALICE, ManaType::White, 2),
        ],
    );
    let marath2_id = object(&game2, 10).id();
    game2 = advance(
        &game2,
        ALICE,
        GameCommand::CastWithResources {
            spell: marath2_id,
            target: None,
            payment: CastingPayment {
                mana: Some(pay_mana(&[
                    (ManaType::Colourless, 1),
                    (ManaType::Red, 1),
                    (ManaType::Green, 1),
                    (ManaType::White, 1),
                ])),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    game2 = resolve_top(&game2);
    let marath2_bf = object(&game2, 10);
    assert_eq!(marath2_bf.zone(), ObjectZone::Battlefield);
    assert_eq!(
        game2
            .execution()
            .counters_of_kind(marath2_bf.id(), CounterKind::PlusOne),
        RulesInteger::from(4),
        "Marath cast for {{1}}{{R}}{{G}}{{W}} under tax must enter with 4 +1/+1 counters"
    );

    let marath2_bf_id = marath2_bf.id();
    let cs_id = object(&game2, 12).id();
    game2 = advance(
        &game2,
        ALICE,
        GameCommand::CastWithResources {
            spell: cs_id,
            target: Some(TargetRef::Object(marath2_bf_id)),
            payment: CastingPayment::default(),
        },
    )
    .into_state();
    game2 = resolve_top(&game2);
    assert_eq!(
        object(&game2, 10).zone(),
        ObjectZone::Graveyard(ALICE),
        "flickering Marath with Cloudshift must NOT bleed Cloudshift's mana spent (0 counters -> dies to SBA)"
    );
}

// =========================================================================
// 6. ZoneCastExt::max_mv across LibraryTop and temporary Exile permissions
// =========================================================================

#[test]
fn library_top_and_exile_zone_cast_ext_enforce_max_mv() {
    let vocab = test_vocab();
    let lib_top_grant = compile_card(
        &vocab,
        "Small Top Oracle",
        "Enchantment",
        Some("{2}{G}"),
        None,
        "You may look at the top card of your library any time.\nYou may cast creature spells with mana value 2 or less from the top of your library.",
    );
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let big_beast = compile_card(
        &vocab,
        "Ravenous Baloth",
        "Creature \u{2014} Beast",
        Some("{2}{G}{G}"),
        Some(("4", "4")),
        "",
    );

    // LibraryTop: 4-MV Beast is rejected; 2-MV Bear succeeds.
    let game_big = start_game_at(
        vocab.clone(),
        ALICE,
        Step::PrecombatMain,
        20,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: lib_top_grant.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: big_beast.clone(),
            },
        ],
        &[(ALICE, ManaType::Green, 4)],
    );
    let big_id = object(&game_big, 2).id();
    assert!(
        try_advance(
            &game_big,
            ALICE,
            GameCommand::CastWithResources {
                spell: big_id,
                target: None,
                payment: CastingPayment {
                    mana: Some(pay_mana(&[(ManaType::Green, 4)])),
                    ..CastingPayment::default()
                },
            },
        )
        .is_err(),
        "LibraryTop ZoneCastExt max_mv=2 must reject casting a 4-MV creature from top of library"
    );

    let mut game_small = start_game_at(
        vocab.clone(),
        ALICE,
        Step::PrecombatMain,
        20,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: lib_top_grant,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: bear.clone(),
            },
        ],
        &[(ALICE, ManaType::Green, 2)],
    );
    let bear_id = object(&game_small, 3).id();
    game_small = advance(
        &game_small,
        ALICE,
        GameCommand::CastWithResources {
            spell: bear_id,
            target: None,
            payment: CastingPayment {
                mana: Some(pay_mana(&[(ManaType::Green, 2)])),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    game_small = resolve_top(&game_small);
    assert_eq!(
        object(&game_small, 3).zone(),
        ObjectZone::Battlefield,
        "LibraryTop ZoneCastExt max_mv=2 must allow casting a 2-MV creature from top of library"
    );

    // Temporary Exile ZoneCastExt with max_mv=2.
    let temp_exile_grant = compile_card(
        &vocab,
        "Small Exile Surge",
        "Sorcery",
        Some("{R}"),
        None,
        "Until end of turn, you may cast creature spells with mana value 2 or less from exile.",
    );
    let mut game_exile = start_game_at(
        vocab,
        ALICE,
        Step::PrecombatMain,
        20,
        vec![
            SeedCard {
                card: CardId(10),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: temp_exile_grant,
            },
            SeedCard {
                card: CardId(11),
                owner: ALICE,
                destination: ObjectDestination::Exile,
                program: big_beast,
            },
            SeedCard {
                card: CardId(12),
                owner: ALICE,
                destination: ObjectDestination::Exile,
                program: bear,
            },
        ],
        &[(ALICE, ManaType::Red, 1), (ALICE, ManaType::Green, 4)],
    );
    let surge_id = object(&game_exile, 10).id();
    game_exile = advance(
        &game_exile,
        ALICE,
        GameCommand::CastWithResources {
            spell: surge_id,
            target: None,
            payment: CastingPayment::default(),
        },
    )
    .into_state();
    game_exile = resolve_top(&game_exile);

    let exiled_big_id = object(&game_exile, 11).id();
    assert!(
        try_advance(
            &game_exile,
            ALICE,
            GameCommand::CastWithResources {
                spell: exiled_big_id,
                target: None,
                payment: CastingPayment {
                    mana: Some(pay_mana(&[(ManaType::Green, 4)])),
                    ..CastingPayment::default()
                },
            },
        )
        .is_err(),
        "temporary Exile ZoneCastExt max_mv=2 must reject casting a 4-MV creature from exile"
    );

    let exiled_bear_id = object(&game_exile, 12).id();
    game_exile = advance(
        &game_exile,
        ALICE,
        GameCommand::CastWithResources {
            spell: exiled_bear_id,
            target: None,
            payment: CastingPayment {
                mana: Some(pay_mana(&[(ManaType::Green, 2)])),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    game_exile = resolve_top(&game_exile);
    assert_eq!(
        object(&game_exile, 12).zone(),
        ObjectZone::Battlefield,
        "temporary Exile ZoneCastExt max_mv=2 must allow casting a 2-MV creature from exile"
    );
}

// =========================================================================
// 7. SUSPECTED death trigger LKI & MinimumLifeTotal active-floor filter
// =========================================================================

#[test]
fn suspected_death_trigger_uses_lki_and_lower_life_floor_survives_higher_inactive_floor() {
    let vocab = test_vocab();

    // Part A: Suspected creature death trigger fires via LKI.
    let watcher = compile_card(
        &vocab,
        "Suspect Watcher",
        "Enchantment",
        Some("{1}{B}"),
        None,
        "Whenever a suspected creature you control dies, draw a card.",
    );
    let suspect_spell = compile_card(
        &vocab,
        "Frame Up",
        "Sorcery",
        Some("{B}"),
        None,
        "Suspect target creature you control.",
    );
    let murder = compile_card(
        &vocab,
        "Murder",
        "Instant",
        Some("{1}{B}{B}"),
        None,
        "Destroy target creature.",
    );
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );

    let mut game = start_game_at(
        vocab.clone(),
        ALICE,
        Step::PrecombatMain,
        20,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: watcher,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: suspect_spell,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: murder.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: murder,
            },
            SeedCard {
                card: CardId(6),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear,
            },
        ],
        &[(ALICE, ManaType::Black, 7)],
    );
    let bear_id = object(&game, 4).id();
    let plain_bear_id = object(&game, 6).id();
    let suspect_id = object(&game, 2).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: suspect_id,
            target: Some(TargetRef::Object(bear_id)),
            payment: CastingPayment::default(),
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert!(
        game.execution()
            .evaluated_characteristics()
            .expect("eval")
            .get(bear_id)
            .expect("bear")
            .has_keyword(KeywordAbility::Menace),
        "suspected bear must have menace"
    );

    // Negative: destroying an UN-suspected creature must NOT trigger Suspect Watcher.
    let hand_before_plain = hand_count(&game, ALICE);
    let murder_plain_id = object(&game, 5).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: murder_plain_id,
            target: Some(TargetRef::Object(plain_bear_id)),
            payment: CastingPayment {
                mana: Some(pay_mana(&[(ManaType::Black, 3)])),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert!(
        game.execution().window().entries().is_empty(),
        "destroying an un-suspected creature must not trigger Suspect Watcher"
    );
    assert_eq!(hand_count(&game, ALICE), hand_before_plain - 1);

    // Positive: destroying the suspected creature DOES trigger Suspect Watcher via LKI.
    let hand_before = hand_count(&game, ALICE);
    let murder_id = object(&game, 3).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: murder_id,
            target: Some(TargetRef::Object(bear_id)),
            payment: CastingPayment {
                mana: Some(pay_mana(&[(ManaType::Black, 3)])),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    // Resolve Murder, then resolve the suspected death trigger.
    game = resolve_top(&game);
    game = resolve_top(&game);
    assert_eq!(
        hand_count(&game, ALICE),
        hand_before,
        "suspected creature death trigger must fire via LKI and draw a card"
    );

    // Part B: Inactive higher MinimumLifeTotal floor (5 at 3 life) must NOT mask Ali from Cairo (floor 1).
    let ali = compile_card(
        &vocab,
        "Ali from Cairo",
        "Creature \u{2014} Human",
        Some("{2}{R}{R}"),
        Some(("0", "1")),
        "Damage that would reduce your life total to less than 1 reduces it to 1 instead.",
    );
    let high_floor = compile_card(
        &vocab,
        "High Floor Ward",
        "Enchantment",
        Some("{2}{W}"),
        None,
        "Damage that would reduce your life total to less than 5 reduces it to 5 instead.",
    );
    let bolt = compile_card(
        &vocab,
        "Lightning Bolt",
        "Instant",
        Some("{R}"),
        None,
        "Lightning Bolt deals 3 damage to any target.",
    );

    let mut game_life = start_game_at(
        vocab,
        ALICE,
        Step::PrecombatMain,
        3,
        vec![
            SeedCard {
                card: CardId(20),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: ali,
            },
            SeedCard {
                card: CardId(21),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: high_floor,
            },
            SeedCard {
                card: CardId(22),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bolt,
            },
        ],
        &[(ALICE, ManaType::Red, 1)],
    );
    let bolt_id = object(&game_life, 22).id();
    game_life = advance(
        &game_life,
        ALICE,
        GameCommand::CastWithResources {
            spell: bolt_id,
            target: Some(TargetRef::Player(ALICE)),
            payment: CastingPayment::default(),
        },
    )
    .into_state();
    game_life = resolve_top(&game_life);
    assert_eq!(
        life_of(&game_life, ALICE),
        RulesInteger::from(1),
        "inactive floor=5 at 3 life must not mask Ali from Cairo's active floor=1"
    );
}
