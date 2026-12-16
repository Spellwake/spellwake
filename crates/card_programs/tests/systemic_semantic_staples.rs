//! Live `GameState` E2E regression suite for the Top-1,069 Format Staples semantic audit.
//!
//! Every test compiles synthetic MTG rules text through the real `compile_custom_card` ->
//! `oracle_compiler` -> `v2_lowering` -> `Program::validate` pipeline and verifies behavior in
//! live `GameState` execution. Zero per-card shortcuts; every case locks in a generic CR rule,
//! lowering invariant, or engine primitive.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use spellwake_card_programs::catalog_support::vocabulary_with_extra_subtypes;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::RulesInteger;
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_contracts::names::NameRules;
use spellwake_engine::{
    combat::{AttackDeclaration, CombatRules},
    effects::{CounterKind, DecisionReply, LibraryTopReply, OptionalEffectChoice, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    mana::{CastResource, CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{CardType, Instruction, Program, ProgramKind},
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    toolbox::{PlayerMutation, PromptChoiceReply, ResolvedPromptDomain, TurnFlowOp},
    turn::{Step, TurnStart},
};

#[path = "../../../crates/engine/test_support/creature_vocabulary.rs"]
mod test_vocabulary;

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);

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

#[allow(clippy::too_many_arguments)]
fn compile_card(
    vocab: &CreatureTypeVocabulary,
    name: &str,
    mana_cost: Option<&str>,
    type_line: &str,
    oracle_text: &str,
    power: Option<&str>,
    toughness: Option<&str>,
    loyalty: Option<&str>,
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
            loyalty: loyalty.map(str::to_owned),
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

fn vanilla_creature(
    vocab: &CreatureTypeVocabulary,
    name: &str,
    cost: &str,
    p: &str,
    t: &str,
) -> Program {
    compile_card(
        vocab,
        name,
        Some(cost),
        "Creature — Bear",
        "",
        Some(p),
        Some(t),
        None,
    )
}

fn basic_land(vocab: &CreatureTypeVocabulary, name: &str, subtype: &str) -> Program {
    compile_card(
        vocab,
        name,
        None,
        &format!("Basic Land — {subtype}"),
        "",
        None,
        None,
        None,
    )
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
fn setup_game_at(
    vocab: Arc<CreatureTypeVocabulary>,
    seats: Vec<SeatId>,
    active: SeatId,
    turn_number: u64,
    cards: Vec<SeedCard>,
    mana: Vec<(SeatId, Vec<(ManaType, i64)>)>,
    step: Step,
) -> GameState {
    let battlefield_order = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let names = Arc::new(NameRules::literal_names());
    let ctx = GameContext::new(
        "staples-e2e".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "staples-e2e-v1".into(),
        "staples-e2e".into(),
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
    let game_seed = GameSeed::with_uniform_life(
        seats.clone(),
        active,
        cards,
        battlefield_order,
        floating,
        RulesInteger::from(20),
        CombatRules::UnrestrictedFreeForAll,
        vocab,
        names,
    );
    GameState::initialize_scheduled_with_setup(
        GameId(101),
        ctx,
        game_seed,
        TurnStart {
            number: turn_number,
            step,
        },
        |game| {
            for &seat in &seats {
                game.seed_turn_start_control(seat)?;
            }
            Ok(())
        },
    )
    .expect("initialize game")
    .into_state()
    .with_entropy(spellwake_engine::shuffle::EntropyTape::new(vec![1; 64]))
}

fn setup_game(
    vocab: Arc<CreatureTypeVocabulary>,
    cards: Vec<SeedCard>,
    mana: Vec<(SeatId, Vec<(ManaType, i64)>)>,
    step: Step,
) -> GameState {
    setup_game_at(vocab, vec![ALICE, BOB], ALICE, 6, cards, mana, step)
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

fn reply_pending(game: &GameState, choice: DecisionReply) -> GameState {
    let dec = game
        .pending_decision()
        .expect("expected pending decision")
        .clone();
    advance(
        game,
        dec.chooser(),
        GameCommand::Reply {
            decision: dec.id(),
            choice,
        },
    )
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

fn advance_past_step(mut game: GameState, target: impl Fn(&GameState) -> bool) -> GameState {
    for _ in 0..200 {
        if target(&game) {
            return game;
        }
        if let Some(dec) = game.pending_decision().cloned() {
            match dec.frame() {
                RuleFrame::Combat(spellwake_engine::combat::CombatDecision::Attackers(_)) => {
                    game = reply_pending(&game, DecisionReply::DeclareAttackers(vec![]));
                }
                RuleFrame::Combat(spellwake_engine::combat::CombatDecision::Blockers(_)) => {
                    game = reply_pending(&game, DecisionReply::DeclareBlockers(vec![]));
                }
                RuleFrame::Triggers(order) => {
                    game = reply_pending(
                        &game,
                        DecisionReply::OrderTriggers(order.instances().to_vec()),
                    );
                }
                _ => break,
            }
            continue;
        }
        if priority_holder(&game).is_some() {
            game = pass_priority(&game);
        } else {
            break;
        }
    }
    game
}

fn resolve_stack(mut game: GameState) -> GameState {
    for _ in 0..40 {
        if game.execution().window().entries().is_empty() && game.pending_decision().is_none() {
            break;
        }
        if let Some(dec) = game.pending_decision().cloned() {
            if let RuleFrame::Triggers(order) = dec.frame() {
                game = reply_pending(
                    &game,
                    DecisionReply::OrderTriggers(order.instances().to_vec()),
                );
                continue;
            }
            break;
        }
        if priority_holder(&game).is_some() {
            game = pass_priority(&game);
        } else {
            break;
        }
    }
    game
}

fn life_of(game: &GameState, seat: SeatId) -> RulesInteger {
    game.execution().life_total(seat).expect("life").clone()
}

fn counters_of(game: &GameState, obj: ObjectId, kind: CounterKind) -> RulesInteger {
    game.execution().permanent_counter_count(obj, kind)
}

fn turn_number(game: &GameState) -> u64 {
    game.turn().expect("turn").position().number
}

fn step_of(game: &GameState) -> Step {
    game.turn().expect("turn").position().step
}

fn active_of(game: &GameState) -> SeatId {
    game.execution().window().active_player()
}

#[test]
fn granted_emerge_reduces_generic_mana_and_triggers_only_for_the_emerged_creature() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let source = compile_card(
            &vocab,
            "Deepwater Herald",
            Some("{1}{B}{G}{U}"),
            "Legendary Creature — Squid Warlock",
            "Each sea monster spell you cast has emerge. The emerge cost is equal to its mana cost.\nWhenever a creature you control enters, if it emerged, draw two cards, then discard a card.",
            Some("3"),
            Some("3"),
            None,
        );
        let kraken = compile_card(
            &vocab,
            "Deepwater Giant",
            Some("{3}{U}"),
            "Creature — Kraken",
            "",
            Some("4"),
            Some("4"),
            None,
        );
        let bear = vanilla_creature(&vocab, "Woodland Bear", "{3}", "2", "2");
        let island = basic_land(&vocab, "Island", "Island");
        let field = ObjectDestination::Battlefield { controller: ALICE };
        let full_price = [(ManaType::Blue, 1), (ManaType::Colourless, 3)];
        let game = setup_game(
            vocab,
            vec![
                seed(1, ALICE, field, source),
                seed(2, ALICE, field, bear.clone()),
                seed(3, ALICE, ObjectDestination::Hand, kraken),
                seed(4, ALICE, ObjectDestination::Hand, bear),
                seed(5, ALICE, ObjectDestination::LibraryTop, island.clone()),
                seed(6, ALICE, ObjectDestination::LibraryTop, island),
            ],
            vec![(ALICE, full_price.to_vec())],
            Step::PrecombatMain,
        );
        let cast = |id, use_alternative, objects, mana| GameCommand::CastWithResources {
            spell: find_card(&game, CardId(id)),
            target: None,
            payment: CastingPayment {
                use_alternative,
                objects,
                mana: Some(mana),
                ..Default::default()
            },
        };
        let sac = CastResource::Emerge(find_card(&game, CardId(2)));
        let reduced = || spend(&[(ManaType::Blue, 1)]);
        for invalid in [
            cast(3, true, vec![], reduced()),
            cast(3, false, vec![sac], reduced()),
            cast(3, true, vec![sac, sac], reduced()),
            cast(3, true, vec![sac], spend(&[(ManaType::Colourless, 1)])),
            cast(4, true, vec![sac], spend(&[])),
        ] {
            assert!(try_advance(&game, ALICE, invalid).is_err());
        }
        let normal = resolve_stack(advance(
            &game,
            ALICE,
            cast(3, false, vec![], spend(&full_price)),
        ));
        assert_eq!(find_card_zone(&normal, CardId(3)), ObjectZone::Battlefield);
        assert_eq!(
            find_card_zone(&normal, CardId(5)),
            ObjectZone::Library(ALICE)
        );
        assert_eq!(
            find_card_zone(&normal, CardId(6)),
            ObjectZone::Library(ALICE)
        );

        let emerged = advance(&game, ALICE, cast(3, true, vec![sac], reduced()));
        assert_eq!(
            find_card_zone(&emerged, CardId(2)),
            ObjectZone::Graveyard(ALICE)
        );
        let entered = pass_priority(&pass_priority(&emerged));
        assert_eq!(entered.execution().window().entries().len(), 1);
        let drawn = resolve_stack(entered);
        assert_eq!(find_card_zone(&drawn, CardId(3)), ObjectZone::Battlefield);
        for n in [5, 6] {
            assert_eq!(find_card_zone(&drawn, CardId(n)), ObjectZone::Hand(ALICE));
        }
        let discard = find_card(&drawn, CardId(4));
        let done = resolve_stack(reply_pending(
            &drawn,
            DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![discard])),
        ));
        assert_eq!(
            find_card_zone(&done, CardId(4)),
            ObjectZone::Graveyard(ALICE)
        );
        assert!(done.pending_decision().is_none());
        assert!(done.execution().window().entries().is_empty());
    });
}

// ============================================================================
// 1. CR 701.40a: Manifest blocked by library/graveyard creature entry restriction
// ============================================================================
#[test]
fn staples_cr701_40a_manifest_blocked_by_cage_no_same_zone_error() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let cage_p = compile_card(
            &vocab,
            "Grave Library Cage",
            Some("{1}"),
            "Artifact",
            "Creature cards in graveyards and libraries can't enter the battlefield.\nPlayers can't cast spells from graveyards or libraries.",
            None,
            None,
            None,
        );
        let shift_p = compile_card(
            &vocab,
            "Manifest Exile",
            Some("{1}{U}"),
            "Instant",
            "Exile target creature. Its controller manifests the top card of their library.",
            None,
            None,
            None,
        );
        let bear_p = vanilla_creature(&vocab, "Grizzly Target", "{1}{G}", "2", "2");
        let top_card_p = vanilla_creature(&vocab, "Top Bear", "{1}{G}", "2", "2");

        let mut game = setup_game(
            vocab,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    cage_p,
                ),
                seed(2, ALICE, ObjectDestination::Hand, shift_p),
                seed(
                    3,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    bear_p,
                ),
                seed(4, BOB, ObjectDestination::LibraryTop, top_card_p),
            ],
            vec![(ALICE, vec![(ManaType::Blue, 1), (ManaType::Colourless, 1)])],
            Step::PrecombatMain,
        );
        let shift = find_card(&game, CardId(2));
        let bear = find_card(&game, CardId(3));

        game = advance(
            &game,
            ALICE,
            GameCommand::CastPaid {
                spell: shift,
                target: TargetRef::Object(bear),
                payment: spend(&[(ManaType::Blue, 1), (ManaType::Colourless, 1)]),
            },
        );
        game = resolve_stack(game);

        assert_eq!(find_card_zone(&game, CardId(3)), ObjectZone::Exile);
        assert_eq!(
            find_card_zone(&game, CardId(4)),
            ObjectZone::Library(BOB),
            "CR 701.40a: manifest face-down entry must be blocked by cage without SameZone error"
        );
    });
}

// ============================================================================
// 2. CR 607.2d + ZoneObjectKind::Card: Replacement exile links to source, rejects unrelated exile
// ============================================================================
#[test]
fn staples_cr607_2d_linked_replacement_exile_and_card_only_filter() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let devourer_p = compile_card(
            &vocab,
            "Exile Devourer",
            Some("{6}{B}{B}{B}"),
            "Creature — Demon",
            "If a card you don't own would be put into a graveyard from anywhere, exile it instead.\nDuring your turn, you may play cards exiled with Exile Devourer.",
            Some("9"),
            Some("9"),
            None,
        );
        let unrelated_p = compile_card(
            &vocab,
            "Unrelated Spell",
            Some("{R}"),
            "Instant",
            "Unrelated Spell deals 1 damage to any target.",
            None,
            None,
            None,
        );
        let destroy_p = compile_card(
            &vocab,
            "Simple Doom",
            Some("{B}"),
            "Instant",
            "Destroy target creature.",
            None,
            None,
            None,
        );
        let opp_bear_p = vanilla_creature(&vocab, "Opp Bear", "{1}{G}", "2", "2");

        let mut game = setup_game(
            vocab,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    devourer_p,
                ),
                seed(2, ALICE, ObjectDestination::Hand, destroy_p),
                seed(
                    3,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    opp_bear_p,
                ),
                seed(4, BOB, ObjectDestination::Exile, unrelated_p),
            ],
            vec![(
                ALICE,
                vec![
                    (ManaType::Black, 1),
                    (ManaType::Green, 2),
                    (ManaType::Red, 1),
                ],
            )],
            Step::PrecombatMain,
        );
        let destroy = find_card(&game, CardId(2));
        let opp_bear = find_card(&game, CardId(3));
        let unrelated = find_card(&game, CardId(4));

        // Destroy Bob's bear -> replaced by Devourer into exile and linked to Devourer.
        game = advance(
            &game,
            ALICE,
            GameCommand::CastPaid {
                spell: destroy,
                target: TargetRef::Object(opp_bear),
                payment: spend(&[(ManaType::Black, 1)]),
            },
        );
        game = resolve_stack(game);
        assert_eq!(find_card_zone(&game, CardId(3)), ObjectZone::Exile);

        // Alice CANNOT cast the unrelated exiled card (linked_to_source: true).
        let bad = try_advance(
            &game,
            ALICE,
            GameCommand::CastPaid {
                spell: unrelated,
                target: TargetRef::Player(BOB),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        assert!(
            bad.is_err(),
            "CR 607.2d: unrelated card in exile must NOT be playable via linked cast permission"
        );

        // Alice CAN cast Bob's bear that was exiled via Devourer's linked replacement!
        let exiled_bear = find_card(&game, CardId(3));
        game = advance(
            &game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: exiled_bear,
                payment: Some(spend(&[(ManaType::Green, 2)])),
            },
        );
        game = resolve_stack(game);
        assert_eq!(find_card_zone(&game, CardId(3)), ObjectZone::Battlefield);
    });
}

// ============================================================================
// 3. CR 611.2a: "loses all abilities and becomes ..." without duration persists across turns
// ============================================================================
#[test]
fn staples_cr611_2a_loses_all_abilities_without_duration_is_permanent() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let elk_spell_p = compile_card(
            &vocab,
            "Elk Transmute",
            Some("{U}"),
            "Sorcery",
            "Target creature loses all abilities and becomes a green Elk creature with base power and toughness 3/3.",
            None,
            None,
            None,
        );
        let flyer_p = compile_card(
            &vocab,
            "Winged Bear",
            Some("{1}{U}"),
            "Creature — Bird",
            "Flying",
            Some("2"),
            Some("2"),
            None,
        );
        let pad_p = basic_land(&vocab, "Island", "Island");

        let mut game = setup_game(
            vocab,
            vec![
                seed(1, ALICE, ObjectDestination::Hand, elk_spell_p),
                seed(
                    2,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    flyer_p,
                ),
                seed(3, ALICE, ObjectDestination::LibraryTop, pad_p.clone()),
                seed(4, BOB, ObjectDestination::LibraryTop, pad_p),
            ],
            vec![(ALICE, vec![(ManaType::Blue, 1)])],
            Step::PrecombatMain,
        );
        let spell = find_card(&game, CardId(1));
        let bird = find_card(&game, CardId(2));

        game = advance(
            &game,
            ALICE,
            GameCommand::CastPaid {
                spell,
                target: TargetRef::Object(bird),
                payment: spend(&[(ManaType::Blue, 1)]),
            },
        );
        game = resolve_stack(game);

        // Advance into Bob's turn (past Alice's Cleanup step).
        let start_turn = turn_number(&game);
        for _ in 0..80 {
            if turn_number(&game) > start_turn && step_of(&game) == Step::PrecombatMain {
                break;
            }
            game = pass_priority(&game);
        }
        assert!(turn_number(&game) > start_turn);

        let eval = game.execution().evaluated_characteristics().expect("eval");
        let bird_view = eval.get(bird).expect("bird on battlefield");
        let pt = bird_view.power_toughness.as_ref().expect("bird P/T");
        assert_eq!(pt.derived.power, RulesInteger::from(3));
        assert_eq!(pt.derived.toughness, RulesInteger::from(3));
        assert!(
            bird_view.keywords.is_empty(),
            "CR 611.2a: 'loses all abilities' with no stated duration must persist past EOT cleanup"
        );
    });
}

// ============================================================================
// 4. CR 205.1b: "becomes an artifact creature" retains prior Land type
// ============================================================================
#[test]
fn staples_cr205_1b_artifact_creature_animation_retains_land_type() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let animate_p = compile_card(
            &vocab,
            "Animate Artifact",
            Some("{U}"),
            "Sorcery",
            "Until your next turn, target noncreature artifact becomes an artifact creature with power and toughness each equal to its mana value.",
            None,
            None,
            None,
        );
        let art_land_p = compile_card(
            &vocab,
            "Seat of Iron",
            None,
            "Artifact Land",
            "{T}: Add {U}.",
            None,
            None,
            None,
        );
        let boost_p = compile_card(
            &vocab,
            "Anthem",
            Some("{1}{W}"),
            "Enchantment",
            "Creatures you control get +1/+1.",
            None,
            None,
            None,
        );

        let mut game = setup_game(
            vocab,
            vec![
                seed(1, ALICE, ObjectDestination::Hand, animate_p),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    art_land_p,
                ),
                seed(
                    3,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    boost_p,
                ),
            ],
            vec![(ALICE, vec![(ManaType::Blue, 1)])],
            Step::PrecombatMain,
        );
        let spell = find_card(&game, CardId(1));
        let land = find_card(&game, CardId(2));

        game = advance(
            &game,
            ALICE,
            GameCommand::CastPaid {
                spell,
                target: TargetRef::Object(land),
                payment: spend(&[(ManaType::Blue, 1)]),
            },
        );
        game = resolve_stack(game);

        let eval = game.execution().evaluated_characteristics().expect("eval");
        let view = eval.get(land).expect("animated artifact land");
        assert!(view.current_types.contains(&CardType::Artifact));
        assert!(view.current_types.contains(&CardType::Creature));
        assert!(
            view.current_types.contains(&CardType::Land),
            "CR 205.1b: 'becomes an artifact creature' must retain prior Land type"
        );
    });
}

// ============================================================================
// 5. Indestructible target still causes life loss equal to its mana value
// ============================================================================
#[test]
fn staples_indestructible_target_life_loss_uses_object_stat() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let feed_p = compile_card(
            &vocab,
            "Swarm Feed",
            Some("{1}{B}"),
            "Sorcery",
            "Destroy target creature or enchantment an opponent controls. You lose life equal to that permanent's mana value.",
            None,
            None,
            None,
        );
        let titan_p = compile_card(
            &vocab,
            "Iron Sentinel",
            Some("{5}"),
            "Artifact Creature — Golem",
            "Indestructible",
            Some("4"),
            Some("4"),
            None,
        );

        let mut game = setup_game(
            vocab,
            vec![
                seed(1, ALICE, ObjectDestination::Hand, feed_p),
                seed(
                    2,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    titan_p,
                ),
            ],
            vec![(ALICE, vec![(ManaType::Black, 1), (ManaType::Colourless, 1)])],
            Step::PrecombatMain,
        );
        let spell = find_card(&game, CardId(1));
        let sentinel = find_card(&game, CardId(2));

        game = advance(
            &game,
            ALICE,
            GameCommand::CastPaid {
                spell,
                target: TargetRef::Object(sentinel),
                payment: spend(&[(ManaType::Black, 1), (ManaType::Colourless, 1)]),
            },
        );
        game = resolve_stack(game);

        assert_eq!(find_card_zone(&game, CardId(2)), ObjectZone::Battlefield);
        assert_eq!(
            life_of(&game, ALICE),
            RulesInteger::from(15),
            "Controller must still lose 5 life even when the indestructible target is not destroyed"
        );
    });
}

// ============================================================================
// 6. OwnTurnNumberIfActive: "your first, second, or third turn of the game"
// ============================================================================
#[test]
fn staples_own_turn_number_if_active_for_second_player() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let town_p = compile_card(
            &vocab,
            "Early Hamlet",
            None,
            "Land — Town",
            "This land enters tapped unless it's your first, second, or third turn of the game.\n{T}: Add {C}.",
            None,
            None,
            None,
        );

        let pad_p = basic_land(&vocab, "Plains", "Plains");
        let mut cards = vec![
            seed(1, ALICE, ObjectDestination::Hand, town_p.clone()),
            seed(2, BOB, ObjectDestination::Hand, town_p.clone()),
            seed(3, BOB, ObjectDestination::Hand, town_p),
        ];
        for i in 10..20 {
            cards.push(seed(i, ALICE, ObjectDestination::LibraryTop, pad_p.clone()));
            cards.push(seed(
                i + 20,
                BOB,
                ObjectDestination::LibraryTop,
                pad_p.clone(),
            ));
        }
        let mut game = setup_game_at(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            1,
            cards,
            vec![],
            Step::PrecombatMain,
        );

        // Turn 1 (Alice's 1st turn): enters UNTAPPED!
        let a_town = find_card(&game, CardId(1));
        game = advance(&game, ALICE, GameCommand::PlayLand { land: a_town });
        let a_town_bf = find_card(&game, CardId(1));
        assert_eq!(
            game.execution()
                .window()
                .cards()
                .get(a_town_bf)
                .expect("a_town")
                .tapped(),
            Some(false),
            "Must enter untapped on first player's 1st turn (global turn 1)"
        );

        // Advance to global Turn 6 (Bob's 3rd turn) -> enters UNTAPPED!
        game = advance_past_step(game, |g| {
            turn_number(g) == 6 && active_of(g) == BOB && step_of(g) == Step::PrecombatMain
        });
        let b_town3 = find_card(&game, CardId(2));
        game = advance(&game, BOB, GameCommand::PlayLand { land: b_town3 });
        let b_town3_bf = find_card(&game, CardId(2));
        assert_eq!(
            game.execution()
                .window()
                .cards()
                .get(b_town3_bf)
                .expect("b_town3")
                .tapped(),
            Some(false),
            "Must enter untapped on second player's 3rd turn (global turn 6)"
        );

        // Advance to global Turn 8 (Bob's 4th turn) -> enters TAPPED!
        game = advance_past_step(game, |g| {
            turn_number(g) == 8 && active_of(g) == BOB && step_of(g) == Step::PrecombatMain
        });
        let b_town4 = find_card(&game, CardId(3));
        game = advance(&game, BOB, GameCommand::PlayLand { land: b_town4 });
        let b_town4_bf = find_card(&game, CardId(3));
        assert_eq!(
            game.execution()
                .window()
                .cards()
                .get(b_town4_bf)
                .expect("b_town4")
                .tapped(),
            Some(true),
            "Must enter tapped on second player's 4th turn (global turn 8)"
        );
    });
}

// ============================================================================
// 7. CR 707.10: Storm copies prior cast count, not simultaneous stack count
// ============================================================================
#[test]
fn staples_thousand_year_prior_casts_count_independent_of_stack() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let storm_p = compile_card(
            &vocab,
            "Century Storm",
            Some("{4}{U}{R}"),
            "Enchantment",
            "Whenever you cast an instant or sorcery spell, copy it for each other instant and sorcery spell you've cast before it this turn. You may choose new targets for the copies.",
            None,
            None,
            None,
        );
        let ping_p = compile_card(
            &vocab,
            "Tiny Ping",
            Some("{R}"),
            "Instant",
            "Tiny Ping deals 1 damage to target player.",
            None,
            None,
            None,
        );

        let mut game = setup_game(
            vocab,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    storm_p,
                ),
                seed(2, ALICE, ObjectDestination::Hand, ping_p.clone()),
                seed(3, ALICE, ObjectDestination::Hand, ping_p),
            ],
            vec![(ALICE, vec![(ManaType::Red, 2)])],
            Step::PrecombatMain,
        );
        let p1 = find_card(&game, CardId(2));
        let p2 = find_card(&game, CardId(3));

        // Cast Ping #1 (0 prior instants this turn).
        game = advance(
            &game,
            ALICE,
            GameCommand::CastPaid {
                spell: p1,
                target: TargetRef::Player(BOB),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        // Respond IMMEDIATELY with Ping #2 (1 prior instant this turn).
        game = advance(
            &game,
            ALICE,
            GameCommand::CastPaid {
                spell: p2,
                target: TargetRef::Player(BOB),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        // Resolve stack (retaining copy targets whenever prompted).
        for _ in 0..40 {
            if let Some(dec) = game.pending_decision().cloned() {
                if matches!(dec.frame(), RuleFrame::CopyTargets(_)) {
                    game = reply_pending(
                        &game,
                        DecisionReply::CopyTargets(
                            spellwake_engine::effects::CopyTargetChoice::Retain,
                        ),
                    );
                    continue;
                }
                break;
            }
            if game.execution().window().entries().is_empty() {
                break;
            }
            game = pass_priority(&game);
        }

        // Ping #1 -> 0 copies (1 dmg). Ping #2 -> 1 copy (2 dmg). Total = 3 damage -> Bob at 17 life!
        assert_eq!(
            life_of(&game, BOB),
            RulesInteger::from(17),
            "1st instant gets 0 copies and 2nd instant gets 1 copy even when stacked simultaneously"
        );
    });
}

// ============================================================================
// 8. CR 122.6: DoubleActorPlacedCounters doubles controller's placements only
// ============================================================================
#[test]
fn staples_double_actor_placed_counters_controller_only() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let doubler_p = compile_card(
            &vocab,
            "Counter Doubler",
            Some("{1}{G}"),
            "Enchantment",
            "If you would put one or more counters on a permanent or player, put twice that many of each of those kinds of counters on that permanent or player instead.",
            None,
            None,
            None,
        );
        let put_p = compile_card(
            &vocab,
            "Add Counter",
            Some("{G}"),
            "Instant",
            "Put a +1/+1 counter on target creature.",
            None,
            None,
            None,
        );
        let bear_p = vanilla_creature(&vocab, "Target Bear", "{1}{G}", "2", "2");

        let mut game = setup_game(
            vocab,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    doubler_p,
                ),
                seed(
                    2,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    bear_p,
                ),
                seed(3, ALICE, ObjectDestination::Hand, put_p.clone()),
                seed(4, BOB, ObjectDestination::Hand, put_p),
            ],
            vec![
                (ALICE, vec![(ManaType::Green, 1)]),
                (BOB, vec![(ManaType::Green, 1)]),
            ],
            Step::PrecombatMain,
        );
        let bear = find_card(&game, CardId(2));
        let alice_put = find_card(&game, CardId(3));
        let bob_put = find_card(&game, CardId(4));

        // Alice puts 1 counter on Bob's creature -> DOUBLED to 2 because Alice is placing them!
        game = advance(
            &game,
            ALICE,
            GameCommand::CastPaid {
                spell: alice_put,
                target: TargetRef::Object(bear),
                payment: spend(&[(ManaType::Green, 1)]),
            },
        );
        game = resolve_stack(game);
        assert_eq!(
            counters_of(&game, bear, CounterKind::PlusOne),
            RulesInteger::from(2),
            "Alice placing a counter on Bob's creature must be doubled to 2"
        );

        // Pass priority to Bob; Bob puts 1 counter on his own creature -> NOT doubled (+1 -> 3 total)!
        game = pass_priority(&game);
        game = advance(
            &game,
            BOB,
            GameCommand::CastPaid {
                spell: bob_put,
                target: TargetRef::Object(bear),
                payment: spend(&[(ManaType::Green, 1)]),
            },
        );
        game = resolve_stack(game);
        assert_eq!(
            counters_of(&game, bear, CounterKind::PlusOne),
            RulesInteger::from(3),
            "Bob placing a counter on his own creature must NOT be doubled by Alice's doubler"
        );
    });
}

// ============================================================================
// 9. CR 508 + CR 603.4: OpponentsAtController excludes planeswalkers & rechecks on resolution
// ============================================================================
#[test]
fn staples_attack_triggers_exclude_planeswalkers_and_recheck_cr603_4() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let trouble_p = compile_card(
            &vocab,
            "Pair Watcher",
            Some("{2}{W}{W}"),
            "Enchantment",
            "Whenever an opponent attacks you with two or more creatures, draw a card.",
            None,
            None,
            None,
        );
        let diplomat_p = compile_card(
            &vocab,
            "Diplomat Watcher",
            Some("{3}{W}"),
            "Creature — Human",
            "Whenever an opponent attacks with creatures, if two or more of those creatures are attacking you, draw a card.",
            Some("2"),
            Some("4"),
            None,
        );
        let pw_p = compile_card(
            &vocab,
            "Loyal Ally",
            Some("{3}{W}"),
            "Legendary Planeswalker — Ally",
            "+1: You gain 1 life.",
            None,
            None,
            Some("4"),
        );
        let kill_p = compile_card(
            &vocab,
            "Spot Removal",
            Some("{B}"),
            "Instant",
            "Destroy target creature.",
            None,
            None,
            None,
        );
        let bear_p = vanilla_creature(&vocab, "Attacker Bear", "{1}{G}", "2", "2");
        let pad_p = basic_land(&vocab, "Plains", "Plains");

        // Subtest A: Bob attacks Alice's Planeswalker with 2 creatures -> Pair Watcher must NOT trigger!
        let mut g_pw = setup_game_at(
            vocab.clone(),
            vec![ALICE, BOB],
            BOB,
            6,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    trouble_p,
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    pw_p,
                ),
                seed(
                    3,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    bear_p.clone(),
                ),
                seed(
                    4,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    bear_p.clone(),
                ),
                seed(5, ALICE, ObjectDestination::LibraryTop, pad_p.clone()),
            ],
            vec![],
            Step::DeclareAttackers,
        );
        let pw = find_card(&g_pw, CardId(2));
        let b1 = find_card(&g_pw, CardId(3));
        let b2 = find_card(&g_pw, CardId(4));
        g_pw = reply_pending(
            &g_pw,
            DecisionReply::DeclareAttackers(vec![
                AttackDeclaration {
                    attacker: b1,
                    defender: ALICE,
                    defending_planeswalker: Some(pw),
                },
                AttackDeclaration {
                    attacker: b2,
                    defender: ALICE,
                    defending_planeswalker: Some(pw),
                },
            ]),
        );
        assert!(
            g_pw.execution().window().entries().is_empty(),
            "'attacks you with two or more creatures' must NOT trigger when attacking a planeswalker"
        );

        // Subtest B: Bob attacks Alice with 2 creatures -> Diplomat Watcher triggers -> Alice destroys
        // one attacker before resolution -> CR 603.4 intervening-if fails -> Alice does NOT draw!
        let mut g_recheck = setup_game_at(
            vocab,
            vec![ALICE, BOB],
            BOB,
            6,
            vec![
                seed(
                    10,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    diplomat_p,
                ),
                seed(11, ALICE, ObjectDestination::Hand, kill_p),
                seed(
                    12,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    bear_p.clone(),
                ),
                seed(
                    13,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    bear_p,
                ),
                seed(14, ALICE, ObjectDestination::LibraryTop, pad_p),
            ],
            vec![(ALICE, vec![(ManaType::Black, 1)])],
            Step::DeclareAttackers,
        );
        let kill = find_card(&g_recheck, CardId(11));
        let a1 = find_card(&g_recheck, CardId(12));
        let a2 = find_card(&g_recheck, CardId(13));
        g_recheck = reply_pending(
            &g_recheck,
            DecisionReply::DeclareAttackers(vec![
                AttackDeclaration {
                    attacker: a1,
                    defender: ALICE,
                    defending_planeswalker: None,
                },
                AttackDeclaration {
                    attacker: a2,
                    defender: ALICE,
                    defending_planeswalker: None,
                },
            ]),
        );
        assert_eq!(g_recheck.execution().window().entries().len(), 1);
        // Bob passes priority to Alice; Alice kills a1 in response.
        g_recheck = pass_priority(&g_recheck);
        g_recheck = advance(
            &g_recheck,
            ALICE,
            GameCommand::CastPaid {
                spell: kill,
                target: TargetRef::Object(a1),
                payment: spend(&[(ManaType::Black, 1)]),
            },
        );
        g_recheck = resolve_stack(g_recheck);
        assert_eq!(
            find_card_zone(&g_recheck, CardId(14)),
            ObjectZone::Library(ALICE),
            "CR 603.4: destroying one of two attackers before resolution must prevent drawing"
        );
    });
}

// ============================================================================
// 10. CR 602.2b: {T}, Tap N untapped <X> excludes source from N
// ============================================================================
#[test]
fn staples_cr602_2b_tap_source_and_tap_n_permanents_excludes_source() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let elf_lord_p = compile_card(
            &vocab,
            "Elf Sovereign",
            Some("{2}{B}{G}"),
            "Creature — Elf Noble",
            "{T}, Tap two untapped Elves you control: Each opponent loses 2 life and you gain 2 life.",
            Some("2"),
            Some("3"),
            None,
        );
        let ab_id = elf_lord_p.activated[0].id;
        let elf_p = compile_card(
            &vocab,
            "Llanowar Helper",
            Some("{G}"),
            "Creature — Elf",
            "",
            Some("1"),
            Some("1"),
            None,
        );

        // Only Sovereign + 1 other Elf -> MUST FAIL (cannot double-count Sovereign)!
        let game_short = setup_game(
            vocab.clone(),
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    elf_lord_p.clone(),
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    elf_p.clone(),
                ),
            ],
            vec![],
            Step::PrecombatMain,
        );
        let lord1 = find_card(&game_short, CardId(1));
        let err = try_advance(
            &game_short,
            ALICE,
            GameCommand::ActivateUntargetedAbility {
                source: lord1,
                ability: ab_id,
                payment: None,
            },
        );
        assert!(
            err.is_err(),
            "Sovereign + 1 other Elf must NOT satisfy '{{T}}, Tap two untapped Elves'"
        );

        // Sovereign + 2 other Elves -> SUCCEEDS!
        let mut game_ok = setup_game(
            vocab,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    elf_lord_p,
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    elf_p.clone(),
                ),
                seed(
                    3,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    elf_p,
                ),
            ],
            vec![],
            Step::PrecombatMain,
        );
        let lord2 = find_card(&game_ok, CardId(1));
        let e2 = find_card(&game_ok, CardId(2));
        let e3 = find_card(&game_ok, CardId(3));
        game_ok = advance(
            &game_ok,
            ALICE,
            GameCommand::ActivateWithCostObjects {
                source: lord2,
                ability: ab_id,
                granting_effect: None,
                target: None,
                objects: vec![e2, e3],
                payment: None,
            },
        );
        game_ok = resolve_stack(game_ok);
        assert_eq!(life_of(&game_ok, BOB), RulesInteger::from(18));
        assert_eq!(life_of(&game_ok, ALICE), RulesInteger::from(22));
    });
}

// ============================================================================
// 11. CR 603.4: "five other Mountains" excludes entering Mountain from count
// ============================================================================
#[test]
fn staples_valakut_excludes_entering_mountain_from_other_count() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let pinnacle_p = compile_card(
            &vocab,
            "Molten Peak",
            None,
            "Land",
            "Molten Peak enters tapped.\nWhenever a Mountain you control enters, if you control at least five other Mountains, you may have Molten Peak deal 3 damage to any target.\n{T}: Add {R}.",
            None,
            None,
            None,
        );
        let mountain_p = basic_land(&vocab, "Mountain", "Mountain");

        // 4 prior Mountains + 1 entering Mountain (5 total, only 4 other) -> MUST NOT trigger!
        let mut g4 = setup_game(
            vocab.clone(),
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    pinnacle_p.clone(),
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    mountain_p.clone(),
                ),
                seed(
                    3,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    mountain_p.clone(),
                ),
                seed(
                    4,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    mountain_p.clone(),
                ),
                seed(
                    5,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    mountain_p.clone(),
                ),
                seed(6, ALICE, ObjectDestination::Hand, mountain_p.clone()),
            ],
            vec![],
            Step::PrecombatMain,
        );
        let m_hand4 = find_card(&g4, CardId(6));
        g4 = advance(&g4, ALICE, GameCommand::PlayLand { land: m_hand4 });
        assert!(
            g4.execution().window().entries().is_empty() && g4.pending_decision().is_none(),
            "4 prior Mountains + 1 entering Mountain = only 4 other Mountains -> must NOT trigger"
        );

        // 5 prior Mountains + 1 entering Mountain -> MUST trigger!
        let mut g5 = setup_game(
            vocab,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    pinnacle_p,
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    mountain_p.clone(),
                ),
                seed(
                    3,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    mountain_p.clone(),
                ),
                seed(
                    4,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    mountain_p.clone(),
                ),
                seed(
                    5,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    mountain_p.clone(),
                ),
                seed(
                    6,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    mountain_p.clone(),
                ),
                seed(7, ALICE, ObjectDestination::Hand, mountain_p),
            ],
            vec![],
            Step::PrecombatMain,
        );
        let m_hand5 = find_card(&g5, CardId(7));
        g5 = advance(&g5, ALICE, GameCommand::PlayLand { land: m_hand5 });
        assert!(
            g5.pending_decision().is_some() || !g5.execution().window().entries().is_empty(),
            "5 prior Mountains + 1 entering Mountain MUST trigger"
        );
    });
}

// ============================================================================
// 12. CR 707.10: Copy activated ability as well as instant/sorcery/triggered ability
// ============================================================================
#[test]
fn staples_copy_activated_or_triggered_ability() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let copy_p = compile_card(
            &vocab,
            "Favor Return",
            Some("{1}{R}"),
            "Instant",
            "Copy target instant spell, sorcery spell, or activated or triggered ability. You may choose new targets for the copy.",
            None,
            None,
            None,
        );
        let pinger_p = compile_card(
            &vocab,
            "Fire Slinger",
            Some("{1}{R}"),
            "Creature — Goblin",
            "{T}: Fire Slinger deals 1 damage to target player.",
            Some("1"),
            Some("1"),
            None,
        );
        let ping_ab = pinger_p.activated[0].id;

        let mut game = setup_game(
            vocab,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    pinger_p,
                ),
                seed(2, ALICE, ObjectDestination::Hand, copy_p),
            ],
            vec![(ALICE, vec![(ManaType::Red, 2)])],
            Step::PrecombatMain,
        );
        let pinger = find_card(&game, CardId(1));
        let copy_spell = find_card(&game, CardId(2));

        game = advance(
            &game,
            ALICE,
            GameCommand::ActivateAbility {
                source: pinger,
                ability: ping_ab,
                target: TargetRef::Player(BOB),
                payment: None,
            },
        );
        let ab_entry_id = game.execution().window().entries()[0].id();

        game = advance(
            &game,
            ALICE,
            GameCommand::CastPaid {
                spell: copy_spell,
                target: TargetRef::Stack(ab_entry_id),
                payment: spend(&[(ManaType::Red, 2)]),
            },
        );
        for _ in 0..30 {
            if let Some(dec) = game.pending_decision().cloned() {
                if matches!(dec.frame(), RuleFrame::CopyTargets(_)) {
                    game = reply_pending(
                        &game,
                        DecisionReply::CopyTargets(
                            spellwake_engine::effects::CopyTargetChoice::Retain,
                        ),
                    );
                    continue;
                }
                break;
            }
            if game.execution().window().entries().is_empty() {
                break;
            }
            game = pass_priority(&game);
        }

        assert_eq!(
            life_of(&game, BOB),
            RulesInteger::from(18),
            "Copying an activated ability must deal 1+1=2 damage to Bob"
        );
    });
}

// ============================================================================
// 13. Nonland permanent graveyard cast permission excludes instants/sorceries
// ============================================================================
#[test]
fn staples_nonland_permanent_gy_retrace_excludes_instants() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let tree_p = compile_card(
            &vocab,
            "Retrace Ancient",
            Some("{2}{G}"),
            "Creature — Treefolk",
            "As long as it's your turn, nonland permanent cards in your graveyard have retrace.",
            Some("2"),
            Some("4"),
            None,
        );
        let gy_bear_p = vanilla_creature(&vocab, "Grave Bear", "{1}{G}", "2", "2");
        let gy_bolt_p = compile_card(
            &vocab,
            "Grave Spark",
            Some("{R}"),
            "Instant",
            "Grave Spark deals 2 damage to target player.",
            None,
            None,
            None,
        );
        let land_p = basic_land(&vocab, "Forest", "Forest");

        let mut game = setup_game(
            vocab,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    tree_p,
                ),
                seed(2, ALICE, ObjectDestination::Graveyard, gy_bear_p),
                seed(3, ALICE, ObjectDestination::Graveyard, gy_bolt_p),
                seed(4, ALICE, ObjectDestination::Hand, land_p.clone()),
                seed(5, ALICE, ObjectDestination::Hand, land_p),
            ],
            vec![(ALICE, vec![(ManaType::Green, 2), (ManaType::Red, 1)])],
            Step::PrecombatMain,
        );
        let gy_bear = find_card(&game, CardId(2));
        let gy_bolt = find_card(&game, CardId(3));
        let land1 = find_card(&game, CardId(4));
        let land2 = find_card(&game, CardId(5));

        // Instant in graveyard MUST NOT get retrace!
        let bad_instant = try_advance(
            &game,
            ALICE,
            GameCommand::CastWithResources {
                spell: gy_bolt,
                target: Some(TargetRef::Player(BOB)),
                payment: CastingPayment {
                    mana: Some(spend(&[(ManaType::Red, 1)])),
                    objects: vec![CastResource::Retrace(land2)],
                    ..Default::default()
                },
            },
        );
        assert!(
            bad_instant.is_err(),
            "Nonland permanent graveyard retrace must NOT allow casting instants"
        );

        // Creature card in graveyard CAN be cast with retrace (discarding a land from hand)!
        game = advance(
            &game,
            ALICE,
            GameCommand::CastWithResources {
                spell: gy_bear,
                target: None,
                payment: CastingPayment {
                    mana: Some(spend(&[(ManaType::Green, 2)])),
                    objects: vec![CastResource::Retrace(land1)],
                    ..Default::default()
                },
            },
        );
        game = resolve_stack(game);
        assert_eq!(find_card_zone(&game, CardId(2)), ObjectZone::Battlefield);
    });
}

// ============================================================================
// 14. Owner (not caster) chooses top or bottom for spell tuck
// ============================================================================
#[test]
fn staples_owner_chooses_top_or_bottom_for_tuck() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let tuck_p = compile_card(
            &vocab,
            "Subtle Tuck",
            Some("{1}{U}"),
            "Instant",
            "The owner of target spell puts it on the top or bottom of their library.",
            None,
            None,
            None,
        );
        let bear_p = vanilla_creature(&vocab, "Bob Bear", "{1}{G}", "2", "2");
        let pad_p = basic_land(&vocab, "Forest", "Forest");

        let mut game = setup_game_at(
            vocab,
            vec![ALICE, BOB],
            BOB,
            6,
            vec![
                seed(1, ALICE, ObjectDestination::Hand, tuck_p),
                seed(2, BOB, ObjectDestination::Hand, bear_p),
                seed(3, BOB, ObjectDestination::LibraryTop, pad_p),
            ],
            vec![
                (ALICE, vec![(ManaType::Blue, 1), (ManaType::Colourless, 1)]),
                (BOB, vec![(ManaType::Green, 2)]),
            ],
            Step::PrecombatMain,
        );
        let tuck = find_card(&game, CardId(1));
        let bear = find_card(&game, CardId(2));

        // Bob casts Bear; Bob passes priority to Alice; Alice casts Subtle Tuck targeting Bear.
        game = advance(
            &game,
            BOB,
            GameCommand::CastUntargeted {
                spell: bear,
                payment: Some(spend(&[(ManaType::Green, 2)])),
            },
        );
        game = pass_priority(&game);
        let bear_entry = game.execution().window().entries()[0].id();
        game = advance(
            &game,
            ALICE,
            GameCommand::CastPaid {
                spell: tuck,
                target: TargetRef::Stack(bear_entry),
                payment: spend(&[(ManaType::Blue, 1), (ManaType::Colourless, 1)]),
            },
        );
        game = resolve_stack(game);

        let pending = game
            .pending_decision()
            .expect("owner must be prompted for top or bottom");
        assert_eq!(
            pending.chooser(),
            BOB,
            "Target spell's OWNER (Bob), not caster (Alice), must choose top or bottom"
        );
    });
}

// ============================================================================
// 15. CR 603.2c: Individual sacrifice trigger fires once per sacrificed permanent
// ============================================================================
#[test]
fn staples_individual_sacrifice_trigger_fires_per_permanent() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let dragon_p = compile_card(
            &vocab,
            "Sacrifice Noble",
            Some("{2}{B}{R}{G}"),
            "Creature — Dragon",
            "Whenever you sacrifice a permanent, put a +1/+1 counter on Sacrifice Noble and draw a card.",
            Some("4"),
            Some("4"),
            None,
        );
        let sac2_p = compile_card(
            &vocab,
            "Double Offering",
            Some("{B}"),
            "Sorcery",
            "Sacrifice two creatures.",
            None,
            None,
            None,
        );
        let bear_p = vanilla_creature(&vocab, "Fodder Bear", "{1}{G}", "2", "2");
        let pad_p = basic_land(&vocab, "Swamp", "Swamp");

        let mut game = setup_game(
            vocab,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    dragon_p,
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear_p.clone(),
                ),
                seed(
                    3,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear_p,
                ),
                seed(4, ALICE, ObjectDestination::Hand, sac2_p),
                seed(5, ALICE, ObjectDestination::LibraryTop, pad_p.clone()),
                seed(6, ALICE, ObjectDestination::LibraryTop, pad_p),
            ],
            vec![(ALICE, vec![(ManaType::Black, 1)])],
            Step::PrecombatMain,
        );
        let dragon = find_card(&game, CardId(1));
        let b1 = find_card(&game, CardId(2));
        let b2 = find_card(&game, CardId(3));
        let sac2 = find_card(&game, CardId(4));

        game = advance(
            &game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: sac2,
                payment: Some(spend(&[(ManaType::Black, 1)])),
            },
        );
        game = resolve_stack(game);
        if game.pending_decision().is_some() {
            game = reply_pending(
                &game,
                DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![b1, b2])),
            );
        }
        game = resolve_stack(game);

        assert_eq!(
            counters_of(&game, dragon, CounterKind::PlusOne),
            RulesInteger::from(2),
            "Sacrificing 2 permanents simultaneously must trigger 'Whenever you sacrifice a permanent' TWICE"
        );
        assert_eq!(find_card_zone(&game, CardId(5)), ObjectZone::Hand(ALICE));
        assert_eq!(find_card_zone(&game, CardId(6)), ObjectZone::Hand(ALICE));
    });
}

// ============================================================================
// 16. Nonbasic land branch does NOT forbid basic artifacts/enchantments; rejects basic Forest
// ============================================================================
#[test]
fn staples_artifact_enchantment_or_nonbasic_land_branch_local_supertype() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let boseiju_p = compile_card(
            &vocab,
            "Channel Naturalize",
            Some("{1}{G}"),
            "Instant",
            "Destroy target artifact, enchantment, or nonbasic land.",
            None,
            None,
            None,
        );
        let forest_p = basic_land(&vocab, "Forest", "Forest");
        let nonbasic_p = compile_card(
            &vocab,
            "Dual Citadel",
            None,
            "Land",
            "{T}: Add {G}.",
            None,
            None,
            None,
        );
        let art_p = compile_card(
            &vocab,
            "Relic",
            Some("{1}"),
            "Artifact",
            "",
            None,
            None,
            None,
        );

        let mut game = setup_game(
            vocab,
            vec![
                seed(1, ALICE, ObjectDestination::Hand, boseiju_p.clone()),
                seed(2, ALICE, ObjectDestination::Hand, boseiju_p),
                seed(
                    3,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    forest_p,
                ),
                seed(
                    4,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    nonbasic_p,
                ),
                seed(
                    5,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    art_p,
                ),
            ],
            vec![(ALICE, vec![(ManaType::Green, 4)])],
            Step::PrecombatMain,
        );
        let sp1 = find_card(&game, CardId(1));
        let sp2 = find_card(&game, CardId(2));
        let forest = find_card(&game, CardId(3));
        let nonbasic = find_card(&game, CardId(4));
        let relic = find_card(&game, CardId(5));

        // Basic Forest MUST be rejected!
        assert!(
            try_advance(
                &game,
                ALICE,
                GameCommand::CastPaid {
                    spell: sp1,
                    target: TargetRef::Object(forest),
                    payment: spend(&[(ManaType::Green, 2)]),
                },
            )
            .is_err(),
            "Basic Forest must be rejected by 'artifact, enchantment, or nonbasic land'"
        );

        // Nonbasic land AND Artifact BOTH succeed!
        game = advance(
            &game,
            ALICE,
            GameCommand::CastPaid {
                spell: sp1,
                target: TargetRef::Object(nonbasic),
                payment: spend(&[(ManaType::Green, 2)]),
            },
        );
        game = resolve_stack(game);
        assert_eq!(find_card_zone(&game, CardId(4)), ObjectZone::Graveyard(BOB));

        game = advance(
            &game,
            ALICE,
            GameCommand::CastPaid {
                spell: sp2,
                target: TargetRef::Object(relic),
                payment: spend(&[(ManaType::Green, 2)]),
            },
        );
        game = resolve_stack(game);
        assert_eq!(find_card_zone(&game, CardId(5)), ObjectZone::Graveyard(BOB));
    });
}

// ============================================================================
// 17. CR 601.2f: Per-turn spell tax applies to non-active player as well as active player
// ============================================================================
#[test]
fn staples_damping_tax_applies_to_non_active_player() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let sphere_p = compile_card(
            &vocab,
            "Taxing Orb",
            Some("{2}"),
            "Artifact",
            "Each spell a player casts costs {1} more to cast for each other spell that player has cast this turn.",
            None,
            None,
            None,
        );
        let ping_p = compile_card(
            &vocab,
            "Quick Ping",
            Some("{R}"),
            "Instant",
            "Quick Ping deals 1 damage to target player.",
            None,
            None,
            None,
        );

        let mut game = setup_game(
            vocab,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    sphere_p,
                ),
                seed(2, BOB, ObjectDestination::Hand, ping_p.clone()),
                seed(3, BOB, ObjectDestination::Hand, ping_p),
            ],
            vec![(BOB, vec![(ManaType::Red, 2)])],
            Step::PrecombatMain,
        );
        let b_ping1 = find_card(&game, CardId(2));
        let b_ping2 = find_card(&game, CardId(3));

        // Alice passes priority to non-active player Bob.
        game = pass_priority(&game);
        // Bob casts 1st instant for {R} (0 prior spells -> no tax).
        game = advance(
            &game,
            BOB,
            GameCommand::CastPaid {
                spell: b_ping1,
                target: TargetRef::Player(ALICE),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        // Bob tries to cast 2nd instant paying only {R} (missing {1} tax) -> MUST FAIL!
        let untaxed = try_advance(
            &game,
            BOB,
            GameCommand::CastPaid {
                spell: b_ping2,
                target: TargetRef::Player(ALICE),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        assert!(
            untaxed.is_err(),
            "Taxing Orb must tax non-active player Bob's 2nd spell on Alice's turn by {{1}}"
        );
    });
}

// ============================================================================
// 18. CR 701 + CR 608.2h: Random 1..=3 mill (no prompt) + counter target LKI name check
// ============================================================================
#[test]
fn staples_random_number_no_prompt_and_counter_target_lki() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let trick_p = compile_card(
            &vocab,
            "Chaotic Counter",
            Some("{1}{R}"),
            "Instant",
            "Counter target spell. Choose 1, 2, or 3 at random. Its controller mills that many cards, then exiles cards from the top of their library until they exile a nonland card with a different name than that spell. They may cast that card without paying its mana cost. Then they put the exiled cards on the bottom of their library in a random order.",
            None,
            None,
            None,
        );
        let dup_p = compile_card(
            &vocab,
            "Clone Bolt",
            Some("{R}"),
            "Instant",
            "Clone Bolt deals 1 damage to target player.",
            None,
            None,
            None,
        );
        let hit_p = vanilla_creature(&vocab, "Unique Bear", "{1}{G}", "2", "2");
        let land_p = basic_land(&vocab, "Mountain", "Mountain");

        // Verify IR contains RandomNumber { values: [1, 2, 3] } (no interactive number prompt!).
        let ir_dbg = format!("{trick_p:?}");
        assert!(
            ir_dbg.contains("RandomNumber { values: [1, 2, 3] }"),
            "Choose 1, 2, or 3 at random must lower to PromptDomain::RandomNumber: {ir_dbg}"
        );

        // Library top-to-bottom: Mountain (1), Mountain (2), Mountain (3), Clone Bolt (same name -> skipped!), Unique Bear (hit!)
        let mut game = setup_game(
            vocab,
            vec![
                seed(1, ALICE, ObjectDestination::Hand, trick_p),
                seed(2, BOB, ObjectDestination::Hand, dup_p.clone()),
                seed(3, BOB, ObjectDestination::LibraryTop, hit_p),
                seed(4, BOB, ObjectDestination::LibraryTop, dup_p),
                seed(5, BOB, ObjectDestination::LibraryTop, land_p.clone()),
                seed(6, BOB, ObjectDestination::LibraryTop, land_p.clone()),
                seed(7, BOB, ObjectDestination::LibraryTop, land_p),
            ],
            vec![
                (ALICE, vec![(ManaType::Red, 2)]),
                (BOB, vec![(ManaType::Red, 1)]),
            ],
            Step::PrecombatMain,
        );
        let trick = find_card(&game, CardId(1));
        let bob_bolt = find_card(&game, CardId(2));

        game = pass_priority(&game);
        game = advance(
            &game,
            BOB,
            GameCommand::CastPaid {
                spell: bob_bolt,
                target: TargetRef::Player(ALICE),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        game = pass_priority(&game);
        let bolt_entry = game.execution().window().entries()[0].id();
        game = advance(
            &game,
            ALICE,
            GameCommand::CastPaid {
                spell: trick,
                target: TargetRef::Stack(bolt_entry),
                payment: spend(&[(ManaType::Red, 2)]),
            },
        );
        game = resolve_stack(game);

        // First prompt MUST be the cast prompt (NOT a number prompt!), offering Unique Bear (skipping same-name Clone Bolt!).
        let dec = game
            .pending_decision()
            .expect("should pause for optional cast of Unique Bear")
            .clone();
        assert_eq!(dec.chooser(), BOB);
        assert!(
            !matches!(
                dec.frame(),
                RuleFrame::PromptChoice(f) if matches!(f.domain, ResolvedPromptDomain::Number { .. })
            ),
            "Random 1..=3 choice must NOT interactively prompt for a number!"
        );
        // Decline the cast -> ALL remaining exiled cards (including skipped Clone Bolt and Unique Bear) go to bottom of library!
        let reply = match dec.frame() {
            RuleFrame::PromptChoice(f)
                if matches!(f.domain, ResolvedPromptDomain::Objects { .. }) =>
            {
                DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![]))
            }
            _ => DecisionReply::OptionalEffect(OptionalEffectChoice::Decline),
        };
        game = reply_pending(&game, reply);
        game = resolve_stack(game);

        assert_eq!(find_card_zone(&game, CardId(2)), ObjectZone::Graveyard(BOB));
        assert_eq!(
            find_card_zone(&game, CardId(3)),
            ObjectZone::Library(BOB),
            "Declined hit card must be put on bottom of library, not left in exile"
        );
        assert_eq!(
            find_card_zone(&game, CardId(4)),
            ObjectZone::Library(BOB),
            "Skipped same-name card must also be put on bottom of library, not left in exile"
        );
    });
}

// ============================================================================
// 19. CR 500.7 / CR 718: ControlPlayerTurn extra_turn_after without delayed trigger
// ============================================================================
#[test]
fn staples_cr500_7_turn_control_extra_turn_after_no_delayed_trigger() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let emrakul_like = compile_card(
            &vocab,
            "Mind Eldrazi",
            Some("{4}"),
            "Sorcery",
            "You gain control of target opponent during that player's next turn. After that turn, that player takes an extra turn.",
            None,
            None,
            None,
        );
        let ProgramKind::Spell(spell_def) = &emrakul_like.kind else {
            panic!("expected spell program");
        };
        let body = &spell_def.body;
        assert!(
            body.instructions.iter().any(|ins| matches!(
                ins,
                Instruction::MutatePlayer(spec)
                    if matches!(
                        spec.op,
                        PlayerMutation::TurnFlow(TurnFlowOp::ControlPlayerTurn {
                            extra_turn_after: true,
                            ..
                        })
                    )
            )),
            "Must lower to ControlPlayerTurn {{ extra_turn_after: true }}: {:?}",
            body.instructions
        );
        assert!(
            !body
                .instructions
                .iter()
                .any(|ins| matches!(ins, Instruction::ScheduleDelayedStepTrigger { .. })),
            "CR 500.7: Must NOT emit a counterable ScheduleDelayedStepTrigger"
        );

        let pad_p = basic_land(&vocab, "Plains", "Plains");
        let mut game = setup_game(
            vocab,
            vec![
                seed(1, ALICE, ObjectDestination::Hand, emrakul_like),
                seed(2, ALICE, ObjectDestination::LibraryTop, pad_p.clone()),
                seed(3, ALICE, ObjectDestination::LibraryTop, pad_p.clone()),
                seed(4, BOB, ObjectDestination::LibraryTop, pad_p.clone()),
                seed(5, BOB, ObjectDestination::LibraryTop, pad_p.clone()),
                seed(6, BOB, ObjectDestination::LibraryTop, pad_p),
            ],
            vec![(ALICE, vec![(ManaType::Colourless, 4)])],
            Step::PrecombatMain,
        );
        let spell = find_card(&game, CardId(1));

        game = advance(
            &game,
            ALICE,
            GameCommand::CastPaid {
                spell,
                target: TargetRef::Player(BOB),
                payment: spend(&[(ManaType::Colourless, 4)]),
            },
        );
        game = resolve_stack(game);

        // Advance to Bob's controlled turn (Turn 7).
        let t0 = turn_number(&game);
        for _ in 0..80 {
            if turn_number(&game) == t0 + 1 && step_of(&game) == Step::PrecombatMain {
                break;
            }
            game = pass_priority(&game);
        }
        assert_eq!(active_of(&game), BOB);
        assert_eq!(
            game.execution().effective_controller_of(BOB),
            ALICE,
            "Alice must control Bob during Bob's next turn"
        );

        // Advance to the next turn (Turn 8) -> MUST be Bob's extra turn, NOT Alice's!
        for _ in 0..80 {
            if turn_number(&game) == t0 + 2 && step_of(&game) == Step::PrecombatMain {
                break;
            }
            game = pass_priority(&game);
        }
        assert_eq!(
            active_of(&game),
            BOB,
            "CR 500.7: Bob must directly take an extra turn after the controlled turn"
        );
        assert_eq!(
            game.execution().effective_controller_of(BOB),
            BOB,
            "Bob must control himself during his own extra turn"
        );
    });
}

// ============================================================================
// 20. CR 701.19: Single BindOnly search with conditional destination (including Land Creature!)
// ============================================================================
#[test]
fn staples_single_search_conditional_destination_handles_land_creature() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let charm_p = compile_card(
            &vocab,
            "Druid Tutor",
            Some("{G}{G}{G}"),
            "Instant",
            "Search your library for a creature or land card and reveal it. Put it onto the battlefield tapped if it's a land card. Otherwise, put it into your hand. Then shuffle.",
            None,
            None,
            None,
        );
        // Must NOT emit a pre-search ChooseBranch / Options prompt!
        let ir_dbg = format!("{charm_p:?}");
        assert!(
            !ir_dbg.contains("Option 1"),
            "Single conditional-destination search must not split into pre-search Option 1 / Option 2 branches: {ir_dbg}"
        );

        let dryad_arbor_p = compile_card(
            &vocab,
            "Living Forest",
            None,
            "Land Creature — Forest Dryad",
            "{T}: Add {G}.",
            Some("1"),
            Some("1"),
            None,
        );
        let bear_p = vanilla_creature(&vocab, "Regular Bear", "{1}{G}", "2", "2");

        // Subtest A: pick Land Creature -> enters battlefield TAPPED!
        let mut g_land = setup_game(
            vocab.clone(),
            vec![
                seed(1, ALICE, ObjectDestination::Hand, charm_p.clone()),
                seed(2, ALICE, ObjectDestination::LibraryTop, dryad_arbor_p),
                seed(3, ALICE, ObjectDestination::LibraryTop, bear_p.clone()),
            ],
            vec![(ALICE, vec![(ManaType::Green, 3)])],
            Step::PrecombatMain,
        );
        let spell1 = find_card(&g_land, CardId(1));
        let dryad = find_card(&g_land, CardId(2));
        g_land = advance(
            &g_land,
            ALICE,
            GameCommand::CastUntargeted {
                spell: spell1,
                payment: Some(spend(&[(ManaType::Green, 3)])),
            },
        );
        g_land = resolve_stack(g_land);
        g_land = reply_pending(
            &g_land,
            DecisionReply::LibraryTop(LibraryTopReply::Search {
                selected: Some(dryad),
            }),
        );
        g_land = resolve_stack(g_land);
        assert_eq!(find_card_zone(&g_land, CardId(2)), ObjectZone::Battlefield);
        let dryad_bf = find_card(&g_land, CardId(2));
        assert_eq!(
            g_land
                .execution()
                .window()
                .cards()
                .get(dryad_bf)
                .expect("dryad")
                .tapped(),
            Some(true),
            "Land Creature must enter the battlefield tapped"
        );

        // Subtest B: pick nonland Creature -> goes to HAND!
        let mut g_cr = setup_game(
            vocab,
            vec![
                seed(1, ALICE, ObjectDestination::Hand, charm_p),
                seed(2, ALICE, ObjectDestination::LibraryTop, bear_p),
            ],
            vec![(ALICE, vec![(ManaType::Green, 3)])],
            Step::PrecombatMain,
        );
        let spell2 = find_card(&g_cr, CardId(1));
        let bear = find_card(&g_cr, CardId(2));
        g_cr = advance(
            &g_cr,
            ALICE,
            GameCommand::CastUntargeted {
                spell: spell2,
                payment: Some(spend(&[(ManaType::Green, 3)])),
            },
        );
        g_cr = resolve_stack(g_cr);
        g_cr = reply_pending(
            &g_cr,
            DecisionReply::LibraryTop(LibraryTopReply::Search {
                selected: Some(bear),
            }),
        );
        g_cr = resolve_stack(g_cr);
        assert_eq!(find_card_zone(&g_cr, CardId(2)), ObjectZone::Hand(ALICE));
    });
}

// ============================================================================
// 21. CR 122: Move any number of +1/+1 counters splits across multiple creatures
// ============================================================================
#[test]
fn staples_move_any_number_counters_splits_across_multiple_creatures() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let ancient_p = compile_card(
            &vocab,
            "Ancient Distributor",
            Some("{3}{G}"),
            "Creature — Elemental",
            "At the beginning of your upkeep, you may move any number of +1/+1 counters from Ancient Distributor onto other creatures.",
            Some("0"),
            Some("3"),
            None,
        );
        let add4_p = compile_card(
            &vocab,
            "Grow Four",
            Some("{G}"),
            "Instant",
            "Put four +1/+1 counters on target creature.",
            None,
            None,
            None,
        );
        let bear_p = vanilla_creature(&vocab, "Recipient Bear", "{1}{G}", "2", "2");
        let pad_p = basic_land(&vocab, "Forest", "Forest");

        let mut game = setup_game(
            vocab,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    ancient_p,
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear_p.clone(),
                ),
                seed(
                    3,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear_p,
                ),
                seed(4, ALICE, ObjectDestination::Hand, add4_p),
                seed(5, ALICE, ObjectDestination::LibraryTop, pad_p.clone()),
                seed(6, ALICE, ObjectDestination::LibraryTop, pad_p.clone()),
                seed(7, BOB, ObjectDestination::LibraryTop, pad_p),
            ],
            vec![(ALICE, vec![(ManaType::Green, 1)])],
            Step::PrecombatMain,
        );
        let ancient = find_card(&game, CardId(1));
        let bear_a = find_card(&game, CardId(2));
        let bear_b = find_card(&game, CardId(3));
        let add4 = find_card(&game, CardId(4));

        // Put 4 +1/+1 counters on Ancient Distributor.
        game = advance(
            &game,
            ALICE,
            GameCommand::CastPaid {
                spell: add4,
                target: TargetRef::Object(ancient),
                payment: spend(&[(ManaType::Green, 1)]),
            },
        );
        game = resolve_stack(game);
        assert_eq!(
            counters_of(&game, ancient, CounterKind::PlusOne),
            RulesInteger::from(4)
        );

        // Advance around to Alice's next Upkeep.
        let start_turn = turn_number(&game);
        game = advance_past_step(game, |g| {
            turn_number(g) > start_turn && active_of(g) == ALICE && step_of(g) == Step::Upkeep
        });
        assert_eq!(active_of(&game), ALICE);
        assert_eq!(step_of(&game), Step::Upkeep);

        // Pass priority to resolve the upkeep trigger -> accept OptionalSequence.
        game = resolve_stack(game);
        game = reply_pending(
            &game,
            DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
        );
        // Move 2 counters to Bear A.
        game = reply_pending(
            &game,
            DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![bear_a])),
        );
        game = reply_pending(
            &game,
            DecisionReply::PromptChoice(PromptChoiceReply::Number(RulesInteger::from(2))),
        );
        // Move 1 counter to Bear B.
        game = reply_pending(
            &game,
            DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![bear_b])),
        );
        game = reply_pending(
            &game,
            DecisionReply::PromptChoice(PromptChoiceReply::Number(RulesInteger::from(1))),
        );
        // Stop moving (choose 0 creatures -> keep final 1 counter on Ancient Distributor!).
        game = reply_pending(
            &game,
            DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![])),
        );
        game = resolve_stack(game);

        assert_eq!(
            counters_of(&game, ancient, CounterKind::PlusOne),
            RulesInteger::from(1)
        );
        assert_eq!(
            counters_of(&game, bear_a, CounterKind::PlusOne),
            RulesInteger::from(2)
        );
        assert_eq!(
            counters_of(&game, bear_b, CounterKind::PlusOne),
            RulesInteger::from(1)
        );
    });
}
