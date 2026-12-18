//! Live `GameState` E2E regression tests for rules-engine hardening audit fixes.
//!
//! Section 1 (Legacy-vs-`v2_lowering` shadowing & optional-cost/replacement CR 118.11–12 / 121.2b):
//! 1. `Bloodchief Ascension`: triggers on opponents' end steps (CR 513.1); second ability
//!    cannot be chosen under `Platinum Emperion` (CR 608.2d/119.8) yet STILL gains 2 life when
//!    loss is legally replaced by `Enduring Angel` (CR 118.11–12).
//! 2. `chosen_type_mana` / `ordinary_triggers` draw-then-discard: choosing to draw 0 cards or
//!    having a draw replaced STILL discards (CR 118.12 / Sanctum of Calm Waters ruling), while
//!    optional multi-card draws are unavailable under `Narset, Parter of Veils` (CR 121.2b).
//! 3. `Feed the Pack`: `"If you do"` guards Wolf token creation on actual sacrifice success and
//!    preserves sacrificed toughness LKI even through `Rest in Peace` exile replacement.
//! 4. `Erebos, Bleak-Hearted`: `"If you do"` guards card draw on actually paying 2 life; enforces
//!    CR 119.4 / Ashiok release notes (cannot pay 2 life at 1 life even with Ashiok, CAN pay at
//!    >= 2 life through Ashiok), respects `Platinum Emperion` without error, and is NOT blocked
//!    by cast/activation-only prohibitions (`Yasharn, Implacable Earth`).
//! 5. Legacy Evoke & Living Weapon tokens: use `effect_defined_colors` rather than a printed
//!    `color_indicator` (CR 111.3 / 204.2).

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
    characteristics::Color,
    combat::{AttackDeclaration, CombatRules},
    effects::{
        CounterKind, DecisionReply, DrawReplacementChoice, DrawReplacementDomain,
        OptionalEffectChoice, SeedCard,
    },
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    land::EntryChoice,
    mana::{FloatingMana, ManaAbilityRef, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{
        AffectedPlayers, AttackTriggerMode, BodyTarget, DamageAmountSpec, DamageGroup,
        DamageRecipientsRef, ExecutableBody, Instruction, ObjectFilter, Program, ProgramKind,
        ResolvingPlayer, TriggerGrouping, TriggerSpec, TriggeredAbility, TriggeredAbilityId,
        ValueExpr,
    },
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    toolbox::{
        AdjustLifeSpec, BindingId, DamageSourceQuery, DamageTargetQuery, DealDamageSpec,
        DrawCardsSpec, ExecValue, ExileIfDiesMode, LifeOp, ObjectMutation, PlayerSelector,
        PromptChoiceReply, ResolvedPromptDomain, TokenAttachOp,
    },
    turn::{Step, TurnStart},
};

#[path = "../../../crates/engine/test_support/creature_vocabulary.rs"]
mod test_vocabulary;

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);
const CAROL: SeatId = SeatId(2);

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

fn setup_multiplayer_game_with_life(
    vocab: Arc<CreatureTypeVocabulary>,
    seats: Vec<SeatId>,
    active: SeatId,
    cards: Vec<SeedCard>,
    mana: Vec<(SeatId, Vec<(ManaType, i64)>)>,
    life_by_seat: Vec<(SeatId, i64)>,
    step: Step,
    post_setup: impl FnOnce(&mut GameState) -> Result<(), spellwake_engine::game::GameError>,
) -> GameState {
    let battlefield_order = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let names = Arc::new(NameRules::literal_names());
    let ctx = GameContext::new(
        "hardening-audit-test".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "hardening-audit-v1".into(),
        "hardening-audit".into(),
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
    let seats_for_setup = seats.clone();
    let mut game_seed = GameSeed::with_uniform_life(
        seats,
        active,
        cards,
        battlefield_order,
        floating,
        RulesInteger::from(20),
        CombatRules::UnrestrictedFreeForAll,
        vocab,
        names,
    );
    game_seed.life = life_by_seat
        .into_iter()
        .map(|(player, amount)| spellwake_engine::setup::StartingLife {
            player,
            total: RulesInteger::from(amount),
        })
        .collect();
    GameState::initialize_scheduled_with_setup(
        GameId(101),
        ctx,
        game_seed,
        TurnStart { number: 4, step },
        |game| {
            for seat in &seats_for_setup {
                game.seed_turn_start_control(*seat)?;
            }
            post_setup(game)?;
            Ok(())
        },
    )
    .expect("initialize game")
    .into_state()
    .with_entropy(spellwake_engine::shuffle::EntropyTape::new(vec![1; 32]))
}

fn setup_multiplayer_game(
    vocab: Arc<CreatureTypeVocabulary>,
    seats: Vec<SeatId>,
    active: SeatId,
    cards: Vec<SeedCard>,
    mana: Vec<(SeatId, Vec<(ManaType, i64)>)>,
    life: i64,
    step: Step,
    post_setup: impl FnOnce(&mut GameState) -> Result<(), spellwake_engine::game::GameError>,
) -> GameState {
    let battlefield_order = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let names = Arc::new(NameRules::literal_names());
    let ctx = GameContext::new(
        "hardening-audit-test".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "hardening-audit-v1".into(),
        "hardening-audit".into(),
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
    let seats_for_setup = seats.clone();
    let game_seed = GameSeed::with_uniform_life(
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
    GameState::initialize_scheduled_with_setup(
        GameId(101),
        ctx,
        game_seed,
        TurnStart { number: 4, step },
        |game| {
            for seat in &seats_for_setup {
                game.seed_turn_start_control(*seat)?;
            }
            post_setup(game)?;
            Ok(())
        },
    )
    .expect("initialize game")
    .into_state()
    .with_entropy(spellwake_engine::shuffle::EntropyTape::new(vec![1; 32]))
}

fn setup_game_with_post_setup(
    vocab: Arc<CreatureTypeVocabulary>,
    active: SeatId,
    cards: Vec<SeedCard>,
    mana: Vec<(SeatId, Vec<(ManaType, i64)>)>,
    life: i64,
    step: Step,
    post_setup: impl FnOnce(&mut GameState) -> Result<(), spellwake_engine::game::GameError>,
) -> GameState {
    setup_multiplayer_game(
        vocab,
        vec![ALICE, BOB],
        active,
        cards,
        mana,
        life,
        step,
        post_setup,
    )
}

fn setup_game(
    vocab: Arc<CreatureTypeVocabulary>,
    active: SeatId,
    cards: Vec<SeedCard>,
    mana: Vec<(SeatId, Vec<(ManaType, i64)>)>,
    life: i64,
    step: Step,
) -> GameState {
    setup_game_with_post_setup(vocab, active, cards, mana, life, step, |_| Ok(()))
}

fn find_card(game: &GameState, card: CardId) -> ObjectId {
    game.execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.card_id() == Some(card))
        .unwrap_or_else(|| panic!("card {card:?} not found"))
        .id()
}

fn life_of(game: &GameState, seat: SeatId) -> RulesInteger {
    game.execution().life_total(seat).expect("life").clone()
}

fn hand_count(game: &GameState, seat: SeatId) -> usize {
    game.execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Hand(seat))
        .count()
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

fn advance(game: &GameState, actor: SeatId, command: GameCommand) -> GameState {
    let dbg = format!("{command:?}");
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command,
    })
    .unwrap_or_else(|e| panic!("command {dbg} failed: {e:?}"))
    .into_state()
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

fn compile_custom_planeswalker(
    vocab: &CreatureTypeVocabulary,
    name: &str,
    mana_cost: &str,
    type_line: &str,
    loyalty: &str,
    oracle_text: &str,
) -> Program {
    let input = CustomCardCompileInput {
        layout: "normal".to_owned(),
        rarity: "mythic".to_owned(),
        faces: vec![CustomCardFaceRules {
            name: name.to_owned(),
            mana_cost: Some(mana_cost.to_owned()),
            type_line: type_line.to_owned(),
            oracle_text: oracle_text.to_owned(),
            power: None,
            toughness: None,
            loyalty: Some(loyalty.to_owned()),
            defense: None,
            color_indicator: None,
        }],
        set_plugin: None,
    };
    let compiled = compile_custom_card(&input, vocab);
    let prog = compiled
        .program
        .unwrap_or_else(|| panic!("compile custom pw {name} failed: {:?}", compiled.report));
    prog.validate(vocab)
        .unwrap_or_else(|e| panic!("validate custom pw {name} failed: {e:?}"));
    *prog
}

fn compile_custom_transform(
    vocab: &CreatureTypeVocabulary,
    front: CustomCardFaceRules,
    back: CustomCardFaceRules,
) -> Program {
    let name = format!("{} // {}", front.name, back.name);
    let input = CustomCardCompileInput {
        layout: "transform".to_owned(),
        rarity: "mythic".to_owned(),
        faces: vec![front, back],
        set_plugin: None,
    };
    let compiled = compile_custom_card(&input, vocab);
    let prog = compiled
        .program
        .unwrap_or_else(|| panic!("compile custom dfc {name} failed: {:?}", compiled.report));
    prog.validate(vocab)
        .unwrap_or_else(|e| panic!("validate custom dfc {name} failed: {e:?}"));
    *prog
}

fn exile_count(game: &GameState, owner: SeatId) -> usize {
    game.execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Exile && o.owner() == owner)
        .count()
}

fn resolve_stack_with_auto_choices(
    game: &mut GameState,
    take_optional: bool,
    max_steps: usize,
) -> Vec<bool> {
    let mut optional_take_offered = Vec::new();
    for _ in 0..max_steps {
        if let Some(decision) = game.pending_decision() {
            let reply = match decision.frame() {
                RuleFrame::OptionalEffect(frame) => {
                    let take_available = frame.options().contains(&OptionalEffectChoice::Take);
                    optional_take_offered.push(take_available);
                    let choice = if take_optional && take_available {
                        OptionalEffectChoice::Take
                    } else {
                        OptionalEffectChoice::Decline
                    };
                    DecisionReply::OptionalEffect(choice)
                }
                RuleFrame::DrawReplacement(frame) => {
                    let choice = match &frame.domain {
                        DrawReplacementDomain::LandKind => DrawReplacementChoice::Nonland,
                        DrawReplacementDomain::Bottom(cards) => {
                            DrawReplacementChoice::Bottom(cards.clone())
                        }
                        other => panic!("unexpected draw replacement domain: {other:?}"),
                    };
                    DecisionReply::DrawReplacement(choice)
                }
                RuleFrame::PromptChoice(frame) => match &frame.domain {
                    ResolvedPromptDomain::CreatureType { allowed, .. } => {
                        DecisionReply::PromptChoice(PromptChoiceReply::CreatureType(allowed[0]))
                    }
                    ResolvedPromptDomain::Objects {
                        candidates, min, ..
                    } => DecisionReply::PromptChoice(PromptChoiceReply::Objects(
                        candidates.iter().take(*min).copied().collect(),
                    )),
                    other => panic!("unexpected prompt domain: {other:?}"),
                },
                RuleFrame::CreatureType(frame) => {
                    let vocab = full_vocab();
                    let chosen = vocab
                        .members()
                        .iter()
                        .filter_map(|m| vocab.resolve_label(m))
                        .find(|cid| !frame.excluding().contains(cid))
                        .expect("creature type option");
                    DecisionReply::CreatureType(chosen)
                }
                RuleFrame::EntryChoice(frame) => {
                    let vocab = full_vocab();
                    let chosen = vocab.resolve_label("Elf").expect("Elf creature type");
                    let _ = frame;
                    DecisionReply::EntryChoice(EntryChoice::CreatureType(chosen))
                }
                RuleFrame::ResolutionSelect(frame) => {
                    let dom = frame.domain();
                    let need = frame.required().min(dom.len());
                    let chosen: Vec<_> = dom.iter().take(need).copied().collect();
                    DecisionReply::SelectResolution(chosen)
                }
                RuleFrame::TimestampOrder(frame) => {
                    let ordered: Vec<_> = frame.members().iter().map(|m| m.member).collect();
                    DecisionReply::TimestampOrder(ordered)
                }
                RuleFrame::Triggers(frame) => {
                    DecisionReply::OrderTriggers(frame.instances().to_vec())
                }
                other => panic!("unexpected pending frame: {other:?}"),
            };
            *game = advance(
                game,
                decision.chooser(),
                GameCommand::Reply {
                    decision: decision.id(),
                    choice: reply,
                },
            );
            continue;
        }
        if game.execution().window().entries().is_empty() {
            break;
        }
        if priority_holder(game).is_some() {
            *game = pass_priority(game);
            continue;
        }
        panic!(
            "stalled while resolving stack with {} entries remaining and no priority holder",
            game.execution().window().entries().len()
        );
    }
    assert!(
        game.pending_decision().is_none(),
        "expected no pending decision after resolution, found {:?}",
        game.pending_decision()
    );
    assert!(
        game.execution().window().entries().is_empty(),
        "expected empty stack after resolution, found {} entries",
        game.execution().window().entries().len()
    );
    optional_take_offered
}

fn advance_to_step(game: &mut GameState, target: Step, max_steps: usize) {
    for _ in 0..max_steps {
        if game.turn().expect("turn").position().step == target {
            break;
        }
        if priority_holder(game).is_some() {
            *game = pass_priority(game);
            continue;
        }
        panic!(
            "stalled while advancing to {target:?} (stuck at {:?})",
            game.turn().map(|t| t.position().step)
        );
    }
    assert_eq!(
        game.turn().expect("turn").position().step,
        target,
        "failed to reach step {target:?} within {max_steps} steps"
    );
}

#[test]
fn s1_bloodchief_ascension_triggers_on_opponents_end_step_and_respects_platinum_emperion() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let ascension = compile_custom(
            &vocab,
            "Bloodchief Ascension",
            Some("{B}"),
            "Enchantment",
            "At the beginning of each end step, if an opponent lost 2 or more life this turn, you may put a quest counter on this enchantment.\nWhenever a card is put into an opponent's graveyard from anywhere, if this enchantment has three or more quest counters on it, you may have that player lose 2 life. If you do, you gain 2 life.",
            None,
            None,
        );
        let bolt = compile_custom(
            &vocab,
            "Lightning Bolt",
            Some("{R}"),
            "Instant",
            "Lightning Bolt deals 3 damage to any target.",
            None,
            None,
        );
        let emperion = compile_custom(
            &vocab,
            "Platinum Emperion",
            Some("{8}"),
            "Artifact Creature — Golem",
            "Your life total can't change.",
            Some("8"),
            Some("8"),
        );
        let bear = compile_custom(
            &vocab,
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            Some("2"),
            Some("2"),
        );
        let murder = compile_custom(
            &vocab,
            "Murder",
            Some("{1}{B}{B}"),
            "Instant",
            "Destroy target creature.",
            None,
            None,
        );

        // Part A: On BOB's turn (postcombat main -> end step), Alice deals 3 damage to Bob,
        // then advances into Bob's end step. Bloodchief Ascension MUST trigger on Bob's end step.
        let mut game = setup_game(
            vocab.clone(),
            BOB,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    ascension.clone(),
                ),
                seed(2, ALICE, ObjectDestination::Hand, bolt),
                seed(3, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(4, BOB, ObjectDestination::LibraryTop, bear.clone()),
            ],
            vec![(ALICE, vec![(ManaType::Red, 1)])],
            20,
            Step::PostcombatMain,
        );
        let asc_id = find_card(&game, CardId(1));
        let bolt_id = find_card(&game, CardId(2));

        // Bob passes priority in his postcombat main so Alice can cast Lightning Bolt at Bob.
        game = pass_priority(&game);
        game = advance(
            &game,
            ALICE,
            GameCommand::CastPaid {
                spell: bolt_id,
                target: TargetRef::Player(BOB),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        resolve_stack_with_auto_choices(&mut game, true, 16);
        assert_eq!(life_of(&game, BOB), RulesInteger::from(17));

        // Advance into Bob's End Step -> Bloodchief Ascension MUST trigger!
        advance_to_step(&mut game, Step::End, 8);
        assert_eq!(game.turn().expect("turn").position().step, Step::End);
        assert!(
            !game.execution().window().entries().is_empty(),
            "Bloodchief Ascension must trigger on opponent's end step (CR 513.1)"
        );
        resolve_stack_with_auto_choices(&mut game, true, 16);
        assert_eq!(
            game.execution()
                .counters_of_kind(asc_id, CounterKind::Quest),
            RulesInteger::from(1),
            "Bloodchief Ascension must gain a quest counter on opponent's end step"
        );

        // Part B: With 3 quest counters on Bloodchief Ascension AND Bob controlling Platinum
        // Emperion ("Your life total can't change"), destroying Bob's Grizzly Bears triggers
        // Ascension's second ability. Because Bob cannot lose life (CR 119.8 / 608.2d), Alice
        // cannot legally choose Take, so Bob stays at 20 and Alice stays at 20.
        let mut game_emp = setup_game_with_post_setup(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    ascension.clone(),
                ),
                seed(
                    2,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    emperion,
                ),
                seed(
                    3,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    bear.clone(),
                ),
                seed(4, ALICE, ObjectDestination::Hand, murder.clone()),
                seed(5, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(6, BOB, ObjectDestination::LibraryTop, bear.clone()),
            ],
            vec![(ALICE, vec![(ManaType::Black, 3)])],
            20,
            Step::PrecombatMain,
            |game| {
                let asc = find_card(game, CardId(1));
                game.seed_permanent_counter(asc, CounterKind::Quest, RulesInteger::from(3))
            },
        );
        let bear_id = find_card(&game_emp, CardId(3));
        let murder_id = find_card(&game_emp, CardId(4));

        game_emp = advance(
            &game_emp,
            ALICE,
            GameCommand::CastPaid {
                spell: murder_id,
                target: TargetRef::Object(bear_id),
                payment: spend(&[(ManaType::Black, 3)]),
            },
        );
        let emp_optionals = resolve_stack_with_auto_choices(&mut game_emp, true, 32);
        assert_eq!(
            emp_optionals,
            vec![false],
            "Platinum Emperion must make Bloodchief Ascension's optional life-loss Take unavailable (CR 608.2d)"
        );
        assert_eq!(
            life_of(&game_emp, BOB),
            RulesInteger::from(20),
            "Platinum Emperion prevents Bob's life loss"
        );
        assert_eq!(
            life_of(&game_emp, ALICE),
            RulesInteger::from(20),
            "Bloodchief Ascension must not gain life when life loss is prohibited (CR 608.2d)"
        );

        // Part C: Normal case (no Platinum Emperion) -> Bob loses 2 life and Alice gains 2 life.
        let mut game_norm = setup_game_with_post_setup(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    ascension.clone(),
                ),
                seed(
                    2,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    bear.clone(),
                ),
                seed(3, ALICE, ObjectDestination::Hand, murder.clone()),
                seed(4, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(5, BOB, ObjectDestination::LibraryTop, bear.clone()),
            ],
            vec![(ALICE, vec![(ManaType::Black, 3)])],
            20,
            Step::PrecombatMain,
            |game| {
                let asc = find_card(game, CardId(1));
                game.seed_permanent_counter(asc, CounterKind::Quest, RulesInteger::from(3))
            },
        );
        let bear_id = find_card(&game_norm, CardId(2));
        let murder_id = find_card(&game_norm, CardId(3));
        game_norm = advance(
            &game_norm,
            ALICE,
            GameCommand::CastPaid {
                spell: murder_id,
                target: TargetRef::Object(bear_id),
                payment: spend(&[(ManaType::Black, 3)]),
            },
        );
        let norm_optionals = resolve_stack_with_auto_choices(&mut game_norm, true, 32);
        assert_eq!(norm_optionals, vec![true]);
        assert_eq!(life_of(&game_norm, BOB), RulesInteger::from(18));
        assert_eq!(life_of(&game_norm, ALICE), RulesInteger::from(22));

        // Part D: Replacement effect (Enduring Angel) at 2 life -> Bob's legal life loss is
        // replaced so Enduring Angel transforms and Bob's life becomes 3; under CR 118.11-12,
        // Alice chose to pay the optional cost so Alice MUST STILL gain 2 life (2 -> 4)!
        let enduring_angel = compile_custom_transform(
            &vocab,
            CustomCardFaceRules {
                name: "Enduring Angel".to_owned(),
                mana_cost: Some("{2}{W}{W}{W}".to_owned()),
                type_line: "Creature — Angel".to_owned(),
                oracle_text: "Flying, double strike\nYou have hexproof.\nIf your life total would be reduced to 0 or less, instead transform this creature and your life total becomes 3. Then if this creature didn't transform this way, you lose the game.".to_owned(),
                power: Some("3".to_owned()),
                toughness: Some("3".to_owned()),
                loyalty: None,
                defense: None,
                color_indicator: None,
            },
            CustomCardFaceRules {
                name: "Angelic Enforcer".to_owned(),
                mana_cost: Some(String::new()),
                type_line: "Creature — Angel".to_owned(),
                oracle_text: "Flying\nYou have hexproof.\nAngelic Enforcer's power and toughness are each equal to your life total.\nWhenever this creature attacks, double your life total.".to_owned(),
                power: Some("*".to_owned()),
                toughness: Some("*".to_owned()),
                loyalty: None,
                defense: None,
                color_indicator: None,
            },
        );
        let mut game_rep = setup_game_with_post_setup(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    ascension,
                ),
                seed(
                    2,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    enduring_angel,
                ),
                seed(
                    3,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    bear.clone(),
                ),
                seed(4, ALICE, ObjectDestination::Hand, murder),
                seed(5, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(6, BOB, ObjectDestination::LibraryTop, bear),
            ],
            vec![(ALICE, vec![(ManaType::Black, 3)])],
            2,
            Step::PrecombatMain,
            |game| {
                let asc = find_card(game, CardId(1));
                game.seed_permanent_counter(asc, CounterKind::Quest, RulesInteger::from(3))
            },
        );
        let bear_id = find_card(&game_rep, CardId(3));
        let murder_id = find_card(&game_rep, CardId(4));
        game_rep = advance(
            &game_rep,
            ALICE,
            GameCommand::CastPaid {
                spell: murder_id,
                target: TargetRef::Object(bear_id),
                payment: spend(&[(ManaType::Black, 3)]),
            },
        );
        let rep_optionals = resolve_stack_with_auto_choices(&mut game_rep, true, 32);
        assert_eq!(
            rep_optionals,
            vec![true],
            "Enduring Angel is a replacement, not a prohibition: Take must remain available"
        );
        assert_eq!(
            life_of(&game_rep, BOB),
            RulesInteger::from(3),
            "Enduring Angel replaces Bob's life total reduction to 0 with becoming 3"
        );
        assert_eq!(
            life_of(&game_rep, ALICE),
            RulesInteger::from(4),
            "Bloodchief Ascension must STILL gain 2 life after a legal replacement (CR 118.11-12)"
        );
    });
}

#[test]
fn s1_draw_then_discard_cr_118_12_and_narset_121_2b() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let kinship_creature = compile_custom(
            &vocab,
            "Kinship Scholar",
            Some("{2}{U}"),
            "Creature — Shapeshifter",
            "As this creature enters, choose a creature type.\nThis creature is the chosen type in addition to its other types.\nWhenever this creature enters or attacks, you may draw a card for each other creature you control that shares a creature type with it. If you do, discard a card.",
            Some("2"),
            Some("2"),
        );
        let bear = compile_custom(
            &vocab,
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            Some("2"),
            Some("2"),
        );

        // Part A: Accepting when X = 0 still discards a card (CR 118.12 / Sanctum of Calm Waters).
        let mut game_accept = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(1, ALICE, ObjectDestination::Hand, kinship_creature.clone()),
                seed(2, ALICE, ObjectDestination::Hand, bear.clone()),
                seed(3, ALICE, ObjectDestination::Hand, bear.clone()),
                seed(4, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(5, BOB, ObjectDestination::LibraryTop, bear.clone()),
            ],
            vec![(ALICE, vec![(ManaType::Blue, 3)])],
            20,
            Step::PrecombatMain,
        );
        let scholar_id = find_card(&game_accept, CardId(1));
        game_accept = advance(
            &game_accept,
            ALICE,
            GameCommand::CastUntargeted {
                spell: scholar_id,
                payment: Some(spend(&[(ManaType::Blue, 3)])),
            },
        );
        let accept_opt = resolve_stack_with_auto_choices(&mut game_accept, true, 32);
        assert_eq!(accept_opt, vec![true]);
        assert_eq!(
            hand_count(&game_accept, ALICE),
            1,
            "accepting an optional draw of 0 cards still satisfies 'If you do, discard a card' (CR 118.12)"
        );

        // Part B: Declining leaves both cards in hand.
        let mut game_decline = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(1, ALICE, ObjectDestination::Hand, kinship_creature),
                seed(2, ALICE, ObjectDestination::Hand, bear.clone()),
                seed(3, ALICE, ObjectDestination::Hand, bear.clone()),
                seed(4, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(5, BOB, ObjectDestination::LibraryTop, bear.clone()),
            ],
            vec![(ALICE, vec![(ManaType::Blue, 3)])],
            20,
            Step::PrecombatMain,
        );
        let scholar_id = find_card(&game_decline, CardId(1));
        game_decline = advance(
            &game_decline,
            ALICE,
            GameCommand::CastUntargeted {
                spell: scholar_id,
                payment: Some(spend(&[(ManaType::Blue, 3)])),
            },
        );
        let decline_opt = resolve_stack_with_auto_choices(&mut game_decline, false, 32);
        assert_eq!(decline_opt, vec![true]);
        assert_eq!(
            hand_count(&game_decline, ALICE),
            2,
            "declining the optional draw leaves both cards in hand"
        );

        // Part C: Replaced draw (Abundance) with a land-only library while choosing Nonland puts
        // 0 cards into hand, yet STILL satisfies 'If you do, discard a card' (CR 118.11-12),
        // dropping Alice's hand from 1 -> 0 (distinguishable from an ordinary draw+discard -> 1).
        let loot_etb = compile_custom(
            &vocab,
            "Study Drake",
            Some("{2}{U}"),
            "Creature — Drake",
            "When this creature enters, you may draw a card. If you do, discard a card.",
            Some("2"),
            Some("2"),
        );
        let abundance = compile_custom(
            &vocab,
            "Abundance",
            Some("{2}{G}{G}"),
            "Enchantment",
            "If you would draw a card, you may instead choose land or nonland and reveal cards from the top of your library until you reveal a card of the chosen kind. Put that card into your hand and put all other cards revealed this way on the bottom of your library in any order.",
            None,
            None,
        );
        let forest = compile_custom(
            &vocab,
            "Forest",
            None,
            "Basic Land — Forest",
            "",
            None,
            None,
        );
        let mut game_ab = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    abundance,
                ),
                seed(2, ALICE, ObjectDestination::Hand, loot_etb),
                seed(3, ALICE, ObjectDestination::Hand, bear.clone()),
                seed(4, ALICE, ObjectDestination::LibraryTop, forest),
                seed(5, BOB, ObjectDestination::LibraryTop, bear.clone()),
            ],
            vec![(ALICE, vec![(ManaType::Blue, 3)])],
            20,
            Step::PrecombatMain,
        );
        let drake_id = find_card(&game_ab, CardId(2));
        game_ab = advance(
            &game_ab,
            ALICE,
            GameCommand::CastUntargeted {
                spell: drake_id,
                payment: Some(spend(&[(ManaType::Blue, 3)])),
            },
        );
        // Pass priority twice to resolve Study Drake, then twice to enter its ETB trigger,
        // accept the optional draw, and verify Abundance's LandKind replacement prompt fires.
        let mut saw_land_kind = false;
        let mut ab_opt = Vec::new();
        for _ in 0..32 {
            if let Some(decision) = game_ab.pending_decision() {
                let reply = match decision.frame() {
                    RuleFrame::OptionalEffect(frame) => {
                        let take_avail = frame.options().contains(&OptionalEffectChoice::Take);
                        ab_opt.push(take_avail);
                        DecisionReply::OptionalEffect(OptionalEffectChoice::Take)
                    }
                    RuleFrame::DrawReplacement(frame) => match &frame.domain {
                        DrawReplacementDomain::LandKind => {
                            saw_land_kind = true;
                            DecisionReply::DrawReplacement(DrawReplacementChoice::Nonland)
                        }
                        DrawReplacementDomain::Bottom(cards) => DecisionReply::DrawReplacement(
                            DrawReplacementChoice::Bottom(cards.clone()),
                        ),
                        other => panic!("unexpected draw replacement domain: {other:?}"),
                    },
                    RuleFrame::ResolutionSelect(frame) => {
                        let dom = frame.domain();
                        let need = frame.required().min(dom.len());
                        DecisionReply::SelectResolution(dom.iter().take(need).copied().collect())
                    }
                    other => panic!("unexpected frame in Abundance case: {other:?}"),
                };
                game_ab = advance(
                    &game_ab,
                    decision.chooser(),
                    GameCommand::Reply {
                        decision: decision.id(),
                        choice: reply,
                    },
                );
                continue;
            }
            if game_ab.execution().window().entries().is_empty() {
                break;
            }
            game_ab = pass_priority(&game_ab);
        }
        assert!(game_ab.pending_decision().is_none());
        assert!(game_ab.execution().window().entries().is_empty());
        assert_eq!(ab_opt, vec![true]);
        assert!(
            saw_land_kind,
            "Abundance must prompt LandKind draw replacement"
        );
        assert_eq!(
            hand_count(&game_ab, ALICE),
            0,
            "Abundance revealing no nonland puts 0 cards in hand, yet mandatory discard still drops hand 1 -> 0 (CR 118.11-12)"
        );

        // Part D: Optional multi-card draw under Narset, Parter of Veils BEFORE first draw of turn
        // MUST NOT be choosable (CR 121.2b).
        let draw_two_loot = compile_custom(
            &vocab,
            "Scholar of Two",
            Some("{2}{U}"),
            "Creature — Wizard",
            "When this creature enters, you may draw two cards. If you do, discard a card.",
            Some("2"),
            Some("2"),
        );
        let narset = compile_custom_planeswalker(
            &vocab,
            "Narset, Parter of Veils",
            "{1}{U}{U}",
            "Legendary Planeswalker — Narset",
            "5",
            "Each opponent can't draw more than one card each turn.\n−2: Look at the top four cards of your library. You may reveal a noncreature, nonland card from among them and put it into your hand. Put the rest on the bottom of your library in a random order.",
        );
        let mut game_narset = setup_game_with_post_setup(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    narset,
                ),
                seed(2, ALICE, ObjectDestination::Hand, draw_two_loot),
                seed(3, ALICE, ObjectDestination::Hand, bear.clone()),
                seed(4, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(5, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(6, BOB, ObjectDestination::LibraryTop, bear),
            ],
            vec![(ALICE, vec![(ManaType::Blue, 3)])],
            20,
            Step::PrecombatMain,
            |game| {
                let narset_id = find_card(game, CardId(1));
                game.seed_permanent_counter(narset_id, CounterKind::Loyalty, RulesInteger::from(5))
            },
        );
        let wiz_id = find_card(&game_narset, CardId(2));
        game_narset = advance(
            &game_narset,
            ALICE,
            GameCommand::CastUntargeted {
                spell: wiz_id,
                payment: Some(spend(&[(ManaType::Blue, 3)])),
            },
        );
        let narset_opt = resolve_stack_with_auto_choices(&mut game_narset, true, 32);
        assert_eq!(
            narset_opt,
            vec![false],
            "under Narset, optional draw of 2 cards cannot be chosen even before the first draw of the turn (CR 121.2b)"
        );
        assert_eq!(
            hand_count(&game_narset, ALICE),
            1,
            "Alice neither drew nor discarded when optional draw-2 was prohibited by Narset"
        );
    });
}

#[test]
fn s1_feed_the_pack_and_erebos_enforce_if_you_do_guards() {
    with_large_stack(|| {
        let vocab = full_vocab();

        let feed_the_pack = compile_custom(
            &vocab,
            "Feed the Pack",
            Some("{5}{G}"),
            "Enchantment",
            "At the beginning of your end step, you may sacrifice a nontoken creature. If you do, create X 2/2 green Wolf creature tokens, where X is the sacrificed creature's toughness.",
            None,
            None,
        );
        let giant_tortoise = compile_custom(
            &vocab,
            "Horned Turtle",
            Some("{2}{U}"),
            "Creature — Turtle",
            "",
            Some("1"),
            Some("4"),
        );
        let bear = compile_custom(
            &vocab,
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            Some("2"),
            Some("2"),
        );
        let rest_in_peace = compile_custom(
            &vocab,
            "Rest in Peace",
            Some("{1}{W}"),
            "Enchantment",
            "When Rest in Peace enters, exile all graveyards.\nIf a card or token would be put into a graveyard from anywhere, exile it instead.",
            None,
            None,
        );

        // Part A: Feed the Pack creates 4 Wolves for a 1/4 creature.
        let mut game = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    feed_the_pack.clone(),
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    giant_tortoise.clone(),
                ),
                seed(3, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(4, BOB, ObjectDestination::LibraryTop, bear.clone()),
            ],
            vec![],
            20,
            Step::PostcombatMain,
        );
        advance_to_step(&mut game, Step::End, 8);
        let ftp_opt = resolve_stack_with_auto_choices(&mut game, true, 32);
        assert_eq!(ftp_opt, vec![true]);
        let wolf_count = game
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|o| o.zone() == ObjectZone::Battlefield && o.card_id().is_none())
            .count();
        assert_eq!(
            wolf_count, 4,
            "Feed the Pack creates 4 Wolves for a 1/4 creature"
        );

        // Part B: Feed the Pack + Rest in Peace -> sacrificed turtle is exiled, still creates 4 Wolves!
        let mut game_rip = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    feed_the_pack,
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    giant_tortoise,
                ),
                seed(
                    3,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    rest_in_peace,
                ),
                seed(4, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(5, BOB, ObjectDestination::LibraryTop, bear.clone()),
            ],
            vec![],
            20,
            Step::PostcombatMain,
        );
        advance_to_step(&mut game_rip, Step::End, 8);
        let rip_opt = resolve_stack_with_auto_choices(&mut game_rip, true, 32);
        assert_eq!(rip_opt, vec![true]);
        let rip_wolf_count = game_rip
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|o| o.zone() == ObjectZone::Battlefield && o.card_id().is_none())
            .count();
        assert_eq!(
            rip_wolf_count, 4,
            "Feed the Pack must preserve sacrificed toughness LKI through Rest in Peace exile replacement"
        );
        assert_eq!(
            exile_count(&game_rip, ALICE),
            1,
            "Rest in Peace exiled the sacrificed turtle"
        );

        // Erebos, Bleak-Hearted tests
        let erebos = compile_custom(
            &vocab,
            "Erebos, Bleak-Hearted",
            Some("{3}{B}"),
            "Legendary Enchantment Creature — God",
            "Indestructible\nAs long as your devotion to black is less than five, Erebos isn't a creature.\nWhenever another creature you control dies, you may pay 2 life. If you do, draw a card.\n{1}{B}, Sacrifice another creature: Target creature gets -2/-1 until end of turn.",
            Some("5"),
            Some("6"),
        );
        let murder = compile_custom(
            &vocab,
            "Murder",
            Some("{1}{B}{B}"),
            "Instant",
            "Destroy target creature.",
            None,
            None,
        );
        let ashiok = compile_custom_planeswalker(
            &vocab,
            "Ashiok, Wicked Manipulator",
            "{3}{B}{B}",
            "Legendary Planeswalker — Ashiok",
            "5",
            "If you would pay life while your library has at least that many cards in it, exile that many cards from the top of your library instead.\n+1: Look at the top two cards of your library. Exile one of them and put the other into your hand.\n−2: Create two 1/1 black Nightmare creature tokens with \"At the beginning of combat on your turn, if a card was put into exile this turn, put a +1/+1 counter on this token.\"\n−7: Target player exiles the top X cards of their library, where X is the total mana value of cards you own in exile.",
        );
        let emperion = compile_custom(
            &vocab,
            "Platinum Emperion",
            Some("{8}"),
            "Artifact Creature — Golem",
            "Your life total can't change.",
            Some("8"),
            Some("8"),
        );
        let yasharn = compile_custom(
            &vocab,
            "Yasharn, Implacable Earth",
            Some("{2}{G}{W}"),
            "Legendary Creature — Elemental Boar",
            "When Yasharn enters, search your library for a basic Forest card and a basic Plains card, reveal those cards, put them into your hand, then shuffle.\nPlayers can't pay life or sacrifice nonland permanents to cast spells or activate abilities.",
            Some("4"),
            Some("4"),
        );

        // Part C: Erebos at 20 life -> pays 2 life and draws 1 card.
        let mut game_erebos_ok = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    erebos.clone(),
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
                seed(3, BOB, ObjectDestination::Hand, murder.clone()),
                seed(4, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(5, BOB, ObjectDestination::LibraryTop, bear.clone()),
            ],
            vec![(BOB, vec![(ManaType::Black, 3)])],
            20,
            Step::PrecombatMain,
        );
        let bear_id = find_card(&game_erebos_ok, CardId(2));
        let murder_id = find_card(&game_erebos_ok, CardId(3));
        game_erebos_ok = pass_priority(&game_erebos_ok);
        game_erebos_ok = advance(
            &game_erebos_ok,
            BOB,
            GameCommand::CastPaid {
                spell: murder_id,
                target: TargetRef::Object(bear_id),
                payment: spend(&[(ManaType::Black, 3)]),
            },
        );
        let ok_opt = resolve_stack_with_auto_choices(&mut game_erebos_ok, true, 32);
        assert_eq!(ok_opt, vec![true]);
        assert_eq!(life_of(&game_erebos_ok, ALICE), RulesInteger::from(18));
        assert_eq!(hand_count(&game_erebos_ok, ALICE), 1);

        // Part D: Erebos at 1 life -> cannot pay 2 life, must not draw a card.
        let mut game_erebos_low = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    erebos.clone(),
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
                seed(3, BOB, ObjectDestination::Hand, murder.clone()),
                seed(4, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(5, BOB, ObjectDestination::LibraryTop, bear.clone()),
            ],
            vec![(BOB, vec![(ManaType::Black, 3)])],
            1,
            Step::PrecombatMain,
        );
        let bear_id = find_card(&game_erebos_low, CardId(2));
        let murder_id = find_card(&game_erebos_low, CardId(3));
        game_erebos_low = pass_priority(&game_erebos_low);
        game_erebos_low = advance(
            &game_erebos_low,
            BOB,
            GameCommand::CastPaid {
                spell: murder_id,
                target: TargetRef::Object(bear_id),
                payment: spend(&[(ManaType::Black, 3)]),
            },
        );
        let low_opt = resolve_stack_with_auto_choices(&mut game_erebos_low, true, 32);
        assert_eq!(low_opt, vec![false]);
        assert_eq!(life_of(&game_erebos_low, ALICE), RulesInteger::from(1));
        assert_eq!(hand_count(&game_erebos_low, ALICE), 0);

        // Part E: Erebos + Ashiok at 1 life (with 4 cards in library) -> CANNOT pay 2 life (WOE release notes).
        let mut game_ashiok_illegal = setup_game_with_post_setup(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    erebos.clone(),
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
                seed(
                    3,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    ashiok.clone(),
                ),
                seed(4, BOB, ObjectDestination::Hand, murder.clone()),
                seed(5, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(6, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(7, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(8, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(9, BOB, ObjectDestination::LibraryTop, bear.clone()),
            ],
            vec![(BOB, vec![(ManaType::Black, 3)])],
            1,
            Step::PrecombatMain,
            |game| {
                let ashiok_id = find_card(game, CardId(3));
                game.seed_permanent_counter(ashiok_id, CounterKind::Loyalty, RulesInteger::from(5))
            },
        );
        let bear_id = find_card(&game_ashiok_illegal, CardId(2));
        let murder_id = find_card(&game_ashiok_illegal, CardId(4));
        game_ashiok_illegal = pass_priority(&game_ashiok_illegal);
        game_ashiok_illegal = advance(
            &game_ashiok_illegal,
            BOB,
            GameCommand::CastPaid {
                spell: murder_id,
                target: TargetRef::Object(bear_id),
                payment: spend(&[(ManaType::Black, 3)]),
            },
        );
        let ashiok_illegal_opt =
            resolve_stack_with_auto_choices(&mut game_ashiok_illegal, true, 32);
        assert_eq!(
            ashiok_illegal_opt,
            vec![false],
            "Ashiok must NOT allow paying 2 life at 1 life (WOE release notes / CR 119.4)"
        );
        assert_eq!(life_of(&game_ashiok_illegal, ALICE), RulesInteger::from(1));
        assert_eq!(exile_count(&game_ashiok_illegal, ALICE), 0);
        assert_eq!(hand_count(&game_ashiok_illegal, ALICE), 0);

        // Part F: Erebos + Ashiok at 5 life (with 4 cards in library) -> legal payment replaced by
        // exiling 2 cards from library; life stays 5 and Erebos STILL draws a card (CR 118.11).
        let mut game_ashiok_legal = setup_game_with_post_setup(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    erebos.clone(),
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
                seed(
                    3,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    ashiok,
                ),
                seed(4, BOB, ObjectDestination::Hand, murder.clone()),
                seed(5, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(6, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(7, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(8, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(9, BOB, ObjectDestination::LibraryTop, bear.clone()),
            ],
            vec![(BOB, vec![(ManaType::Black, 3)])],
            5,
            Step::PrecombatMain,
            |game| {
                let ashiok_id = find_card(game, CardId(3));
                game.seed_permanent_counter(ashiok_id, CounterKind::Loyalty, RulesInteger::from(5))
            },
        );
        let bear_id = find_card(&game_ashiok_legal, CardId(2));
        let murder_id = find_card(&game_ashiok_legal, CardId(4));
        game_ashiok_legal = pass_priority(&game_ashiok_legal);
        game_ashiok_legal = advance(
            &game_ashiok_legal,
            BOB,
            GameCommand::CastPaid {
                spell: murder_id,
                target: TargetRef::Object(bear_id),
                payment: spend(&[(ManaType::Black, 3)]),
            },
        );
        let ashiok_legal_opt = resolve_stack_with_auto_choices(&mut game_ashiok_legal, true, 32);
        assert_eq!(ashiok_legal_opt, vec![true]);
        assert_eq!(life_of(&game_ashiok_legal, ALICE), RulesInteger::from(5));
        assert_eq!(exile_count(&game_ashiok_legal, ALICE), 2);
        assert_eq!(hand_count(&game_ashiok_legal, ALICE), 1);

        // Part G: Erebos + Platinum Emperion at 20 life -> Take is unavailable (no InvalidCastResource).
        let mut game_erebos_emp = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    erebos.clone(),
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
                seed(
                    3,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    emperion,
                ),
                seed(4, BOB, ObjectDestination::Hand, murder.clone()),
                seed(5, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(6, BOB, ObjectDestination::LibraryTop, bear.clone()),
            ],
            vec![(BOB, vec![(ManaType::Black, 3)])],
            20,
            Step::PrecombatMain,
        );
        let bear_id = find_card(&game_erebos_emp, CardId(2));
        let murder_id = find_card(&game_erebos_emp, CardId(4));
        game_erebos_emp = pass_priority(&game_erebos_emp);
        game_erebos_emp = advance(
            &game_erebos_emp,
            BOB,
            GameCommand::CastPaid {
                spell: murder_id,
                target: TargetRef::Object(bear_id),
                payment: spend(&[(ManaType::Black, 3)]),
            },
        );
        let emp_erebos_opt = resolve_stack_with_auto_choices(&mut game_erebos_emp, true, 32);
        assert_eq!(
            emp_erebos_opt,
            vec![false],
            "Platinum Emperion must make Erebos's optional pay-life Take unavailable without erroring"
        );
        assert_eq!(life_of(&game_erebos_emp, ALICE), RulesInteger::from(20));
        assert_eq!(hand_count(&game_erebos_emp, ALICE), 0);

        // Part H: Erebos + Yasharn at 20 life -> Yasharn only prohibits cast/activation costs, NOT
        // resolving triggered abilities! Alice MUST be able to pay 2 life and draw a card.
        let mut game_erebos_yasharn = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    erebos.clone(),
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
                seed(
                    3,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    yasharn.clone(),
                ),
                seed(4, BOB, ObjectDestination::Hand, murder.clone()),
                seed(5, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(6, BOB, ObjectDestination::LibraryTop, bear.clone()),
            ],
            vec![(BOB, vec![(ManaType::Black, 3)])],
            20,
            Step::PrecombatMain,
        );
        let bear_id = find_card(&game_erebos_yasharn, CardId(2));
        let murder_id = find_card(&game_erebos_yasharn, CardId(4));
        game_erebos_yasharn = pass_priority(&game_erebos_yasharn);
        game_erebos_yasharn = advance(
            &game_erebos_yasharn,
            BOB,
            GameCommand::CastPaid {
                spell: murder_id,
                target: TargetRef::Object(bear_id),
                payment: spend(&[(ManaType::Black, 3)]),
            },
        );
        let yasharn_opt = resolve_stack_with_auto_choices(&mut game_erebos_yasharn, true, 32);
        assert_eq!(
            yasharn_opt,
            vec![true],
            "Yasharn only restricts cast/activation costs, not resolving triggered abilities like Erebos"
        );
        assert_eq!(life_of(&game_erebos_yasharn, ALICE), RulesInteger::from(18));
        assert_eq!(hand_count(&game_erebos_yasharn, ALICE), 1);

        // Part I: Erebos + Enduring Angel + Yasharn at EXACTLY 2 life -> Alice legally pays 2 life
        // (permitted by Yasharn), Enduring Angel replaces reducing life to 0 by transforming and
        // setting Alice's life to 3, and Alice STILL draws a card (CR 118.11-12 / 119.4 / 614.6).
        let enduring_angel = compile_custom_transform(
            &vocab,
            CustomCardFaceRules {
                name: "Enduring Angel".to_owned(),
                mana_cost: Some("{2}{W}{W}{W}".to_owned()),
                type_line: "Creature — Angel".to_owned(),
                oracle_text: "Flying, double strike\nYou have hexproof.\nIf your life total would be reduced to 0 or less, instead transform this creature and your life total becomes 3. Then if this creature didn't transform this way, you lose the game.".to_owned(),
                power: Some("3".to_owned()),
                toughness: Some("3".to_owned()),
                loyalty: None,
                defense: None,
                color_indicator: None,
            },
            CustomCardFaceRules {
                name: "Angelic Enforcer".to_owned(),
                mana_cost: Some(String::new()),
                type_line: "Creature — Angel".to_owned(),
                oracle_text: "Flying\nYou have hexproof.\nAngelic Enforcer's power and toughness are each equal to your life total.\nWhenever this creature attacks, double your life total.".to_owned(),
                power: Some("*".to_owned()),
                toughness: Some("*".to_owned()),
                loyalty: None,
                defense: None,
                color_indicator: None,
            },
        );
        let mut game_erebos_angel = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    erebos,
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
                seed(
                    3,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    enduring_angel,
                ),
                seed(
                    4,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    yasharn,
                ),
                seed(5, BOB, ObjectDestination::Hand, murder),
                seed(6, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(7, BOB, ObjectDestination::LibraryTop, bear),
            ],
            vec![(BOB, vec![(ManaType::Black, 3)])],
            2,
            Step::PrecombatMain,
        );
        let bear_id = find_card(&game_erebos_angel, CardId(2));
        let murder_id = find_card(&game_erebos_angel, CardId(5));
        game_erebos_angel = pass_priority(&game_erebos_angel);
        game_erebos_angel = advance(
            &game_erebos_angel,
            BOB,
            GameCommand::CastPaid {
                spell: murder_id,
                target: TargetRef::Object(bear_id),
                payment: spend(&[(ManaType::Black, 3)]),
            },
        );
        let angel_opt = resolve_stack_with_auto_choices(&mut game_erebos_angel, true, 32);
        assert_eq!(angel_opt, vec![true]);
        assert_eq!(
            life_of(&game_erebos_angel, ALICE),
            RulesInteger::from(3),
            "Paying 2 life at 2 life must trigger Enduring Angel replacement to set life to 3 (CR 119.4 / 614.1a)"
        );
        assert_eq!(
            hand_count(&game_erebos_angel, ALICE),
            1,
            "Erebos must still draw a card when paying 2 life is replaced by Enduring Angel (CR 118.11-12)"
        );
    });
}

#[test]
fn s1_optional_availability_preserves_cursor_across_concession_and_enforces_collective_costs() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let bear = compile_custom(
            &vocab,
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            Some("2"),
            Some("2"),
        );
        let narset = compile_custom_planeswalker(
            &vocab,
            "Narset, Parter of Veils",
            "{1}{U}{U}",
            "Legendary Planeswalker — Narset",
            "5",
            "Each opponent can't draw more than one card each turn.\n−2: Look at the top four cards of your library. You may reveal a noncreature, nonland card from among them and put it into your hand. Put the rest on the bottom of your library in a random order.",
        );
        let emperion = compile_custom(
            &vocab,
            "Platinum Emperion",
            Some("{8}"),
            "Artifact Creature — Golem",
            "Your life total can't change.",
            Some("8"),
            Some("8"),
        );

        // Case A: 3-player game. Spell binds BindingId(1) = 2 then offers optional draw of
        // BoundInt(1) cards. Bob controls Narset -> Take is unavailable. Carol concedes while
        // the OptionalEffect prompt is pending -> refresh MUST preserve cursor so BoundInt(1)
        // stays 2 and Take remains unavailable!
        let mut bound_draw_spell = compile_custom(
            &vocab,
            "Bound Insight",
            Some("{U}"),
            "Sorcery",
            "Draw a card.",
            None,
            None,
        );
        let ProgramKind::Spell(ref mut def) = bound_draw_spell.kind else {
            panic!("expected spell program");
        };
        def.body = ExecutableBody::new(
            BodyTarget::None,
            vec![
                Instruction::BindEnv {
                    binding: BindingId(1),
                    value: Box::new(ExecValue::Int(RulesInteger::from(2))),
                },
                Instruction::OptionalSequence {
                    chooser: ResolvingPlayer::Controller,
                    instructions: 1,
                },
                Instruction::DrawCards(Box::new(DrawCardsSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    amount: ValueExpr::BoundInt(BindingId(1)),
                    library_owner: None,
                    bind_drawn: None,
                })),
            ],
        );
        bound_draw_spell
            .validate(&vocab)
            .expect("valid bound_draw_spell");

        let mut game_a = setup_multiplayer_game(
            vocab.clone(),
            vec![ALICE, BOB, CAROL],
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    narset,
                ),
                seed(2, ALICE, ObjectDestination::Hand, bound_draw_spell),
                seed(3, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(4, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(5, BOB, ObjectDestination::LibraryTop, bear.clone()),
                seed(6, CAROL, ObjectDestination::LibraryTop, bear.clone()),
            ],
            vec![(ALICE, vec![(ManaType::Blue, 1)])],
            20,
            Step::PrecombatMain,
            |game| {
                let narset_id = find_card(game, CardId(1));
                game.seed_permanent_counter(narset_id, CounterKind::Loyalty, RulesInteger::from(5))
            },
        );
        let spell_id = find_card(&game_a, CardId(2));
        game_a = advance(
            &game_a,
            ALICE,
            GameCommand::CastUntargeted {
                spell: spell_id,
                payment: Some(spend(&[(ManaType::Blue, 1)])),
            },
        );
        // All 3 players pass priority to begin resolving Bound Insight.
        game_a = pass_priority(&game_a);
        game_a = pass_priority(&game_a);
        game_a = pass_priority(&game_a);
        let before_concede = game_a
            .pending_decision()
            .expect("OptionalEffect pending before Carol concedes");
        let RuleFrame::OptionalEffect(frame_before) = before_concede.frame() else {
            panic!(
                "expected OptionalEffect frame, got {:?}",
                before_concede.frame()
            );
        };
        assert!(
            !frame_before.options().contains(&OptionalEffectChoice::Take),
            "BoundInt(1)==2 under Narset must disallow Take before concession"
        );
        // Carol concedes while OptionalEffect is pending!
        game_a = advance(&game_a, CAROL, GameCommand::Concede);
        let after_concede = game_a
            .pending_decision()
            .expect("OptionalEffect must remain pending after unrelated player concedes");
        let RuleFrame::OptionalEffect(frame_after) = after_concede.frame() else {
            panic!(
                "expected OptionalEffect frame, got {:?}",
                after_concede.frame()
            );
        };
        assert!(
            !frame_after.options().contains(&OptionalEffectChoice::Take),
            "Concession refresh must preserve cursor so BoundInt(1)==2 under Narset keeps Take unavailable (CR 121.2b)"
        );
        resolve_stack_with_auto_choices(&mut game_a, true, 16);
        assert_eq!(hand_count(&game_a, ALICE), 0);

        // Case B: 3-player game. ForEachPlayerQuery over EachOpponent binds LoopPlayer = Bob,
        // offers optional "LoopPlayer loses 2 life". Carol concedes while OptionalEffect is
        // pending -> refresh MUST preserve cursor so LoopPlayer stays Bob and Take stays available!
        let mut loop_life_spell = compile_custom(
            &vocab,
            "Loop Drain",
            Some("{B}"),
            "Sorcery",
            "Draw a card.",
            None,
            None,
        );
        let ProgramKind::Spell(ref mut def) = loop_life_spell.kind else {
            panic!("expected spell program");
        };
        def.body = ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::ForEachPlayerQuery {
                selector: Box::new(PlayerSelector::Group(AffectedPlayers::EachOpponent)),
                bind_player: BindingId(1),
                body: Box::new(ExecutableBody::new(
                    BodyTarget::None,
                    vec![
                        Instruction::OptionalSequence {
                            chooser: ResolvingPlayer::Controller,
                            instructions: 1,
                        },
                        Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                            players: PlayerSelector::Resolving(ResolvingPlayer::LoopPlayer),
                            op: LifeOp::Lose(ValueExpr::Literal(RulesInteger::from(2))),
                            bind_amount: None,
                        })),
                    ],
                )),
            }],
        );
        loop_life_spell
            .validate(&vocab)
            .expect("valid loop_life_spell");

        let mut game_b = setup_multiplayer_game(
            vocab.clone(),
            vec![ALICE, BOB, CAROL],
            ALICE,
            vec![
                seed(1, ALICE, ObjectDestination::Hand, loop_life_spell),
                seed(2, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(3, BOB, ObjectDestination::LibraryTop, bear.clone()),
                seed(4, CAROL, ObjectDestination::LibraryTop, bear.clone()),
            ],
            vec![(ALICE, vec![(ManaType::Black, 1)])],
            20,
            Step::PrecombatMain,
            |_| Ok(()),
        );
        let spell_b = find_card(&game_b, CardId(1));
        game_b = advance(
            &game_b,
            ALICE,
            GameCommand::CastUntargeted {
                spell: spell_b,
                payment: Some(spend(&[(ManaType::Black, 1)])),
            },
        );
        game_b = pass_priority(&game_b);
        game_b = pass_priority(&game_b);
        game_b = pass_priority(&game_b);
        let b_before = game_b
            .pending_decision()
            .expect("OptionalEffect pending for Bob");
        let RuleFrame::OptionalEffect(b_frame_before) = b_before.frame() else {
            panic!("expected OptionalEffect frame, got {:?}", b_before.frame());
        };
        assert!(
            b_frame_before
                .options()
                .contains(&OptionalEffectChoice::Take)
        );
        // Carol concedes while Bob's loop iteration OptionalEffect is pending!
        game_b = advance(&game_b, CAROL, GameCommand::Concede);
        let b_after = game_b
            .pending_decision()
            .expect("OptionalEffect must remain pending for Bob after Carol concedes");
        let RuleFrame::OptionalEffect(b_frame_after) = b_after.frame() else {
            panic!("expected OptionalEffect frame, got {:?}", b_after.frame());
        };
        assert!(
            b_frame_after
                .options()
                .contains(&OptionalEffectChoice::Take),
            "Concession refresh must preserve LoopPlayer cursor so Bob's optional life loss remains available"
        );
        resolve_stack_with_auto_choices(&mut game_b, true, 16);
        assert_eq!(life_of(&game_b, BOB), RulesInteger::from(18));

        // Case C: Collective multi-player optional cost ("you may have each opponent gain 2 life;
        // if you do, draw a card") when Bob controls Platinum Emperion and Carol does not ->
        // collective cost cannot be paid in full (CR 118.3 / 608.2d), so Take is unavailable!
        let mut collective_spell = compile_custom(
            &vocab,
            "Collective Gift",
            Some("{W}"),
            "Sorcery",
            "Draw a card.",
            None,
            None,
        );
        let ProgramKind::Spell(ref mut def) = collective_spell.kind else {
            panic!("expected spell program");
        };
        def.body = ExecutableBody::new(
            BodyTarget::None,
            vec![
                Instruction::OptionalSequence {
                    chooser: ResolvingPlayer::Controller,
                    instructions: 2,
                },
                Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Group(AffectedPlayers::EachOpponent),
                    op: LifeOp::Gain(ValueExpr::Literal(RulesInteger::from(2))),
                    bind_amount: None,
                })),
                Instruction::DrawCards(Box::new(DrawCardsSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    amount: ValueExpr::Literal(RulesInteger::from(1)),
                    library_owner: None,
                    bind_drawn: None,
                })),
            ],
        );
        collective_spell
            .validate(&vocab)
            .expect("valid collective_spell");

        let mut game_c = setup_multiplayer_game(
            vocab.clone(),
            vec![ALICE, BOB, CAROL],
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    emperion,
                ),
                seed(2, ALICE, ObjectDestination::Hand, collective_spell),
                seed(3, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(4, BOB, ObjectDestination::LibraryTop, bear.clone()),
                seed(5, CAROL, ObjectDestination::LibraryTop, bear.clone()),
            ],
            vec![(ALICE, vec![(ManaType::White, 1)])],
            20,
            Step::PrecombatMain,
            |_| Ok(()),
        );
        let spell_c = find_card(&game_c, CardId(2));
        game_c = advance(
            &game_c,
            ALICE,
            GameCommand::CastUntargeted {
                spell: spell_c,
                payment: Some(spend(&[(ManaType::White, 1)])),
            },
        );
        let c_opt = resolve_stack_with_auto_choices(&mut game_c, true, 32);
        assert_eq!(
            c_opt,
            vec![false],
            "Collective optional cost requiring each opponent to gain 2 life must be unavailable when one opponent has Platinum Emperion (CR 118.3 / 608.2d)"
        );
        assert_eq!(life_of(&game_c, BOB), RulesInteger::from(20));
        assert_eq!(life_of(&game_c, CAROL), RulesInteger::from(20));
        assert_eq!(hand_count(&game_c, ALICE), 0);

        // Case D: SearchLibrary optional availability must reject a departed searcher after
        // concession (CR 608.2d / 800.4g-i). Alice chooses whether target player (Bob) searches
        // their library; Bob concedes while the OptionalEffect prompt is pending -> Take must
        // become unavailable instead of failing at SearchLibrary execution.
        let mut ramp_template = compile_custom(
            &vocab,
            "Rampant Growth",
            Some("{1}{G}"),
            "Sorcery",
            "Search your library for a basic land card, put that card onto the battlefield tapped, then shuffle.",
            None,
            None,
        );
        let ProgramKind::Spell(ref mut ramp_def) = ramp_template.kind else {
            panic!("expected spell program");
        };
        let search_ins = ramp_def
            .body
            .instructions
            .iter()
            .find_map(|ins| match ins {
                Instruction::SearchLibrary { filter } => {
                    let mut f = (**filter).clone();
                    f.searcher = ResolvingPlayer::TargetPlayer;
                    Some(Instruction::SearchLibrary {
                        filter: Box::new(f),
                    })
                }
                _ => None,
            })
            .expect("Rampant Growth should compile to SearchLibrary");
        ramp_def.body = ExecutableBody::new(
            BodyTarget::Player {
                opponents_only: false,
            },
            vec![
                Instruction::OptionalSequence {
                    chooser: ResolvingPlayer::Controller,
                    instructions: 1,
                },
                search_ins,
            ],
        );
        ramp_template.validate(&vocab).expect("valid search spell");

        let mut game_d = setup_multiplayer_game(
            vocab.clone(),
            vec![ALICE, BOB, CAROL],
            ALICE,
            vec![
                seed(1, ALICE, ObjectDestination::Hand, ramp_template),
                seed(2, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(3, BOB, ObjectDestination::LibraryTop, bear.clone()),
                seed(4, CAROL, ObjectDestination::LibraryTop, bear),
            ],
            vec![(ALICE, vec![(ManaType::Green, 2)])],
            20,
            Step::PrecombatMain,
            |_| Ok(()),
        );
        let spell_d = find_card(&game_d, CardId(1));
        game_d = advance(
            &game_d,
            ALICE,
            GameCommand::CastPaid {
                spell: spell_d,
                target: TargetRef::Player(BOB),
                payment: spend(&[(ManaType::Green, 2)]),
            },
        );
        game_d = pass_priority(&game_d);
        game_d = pass_priority(&game_d);
        game_d = pass_priority(&game_d);
        let d_before = game_d
            .pending_decision()
            .expect("OptionalEffect pending before Bob concedes");
        let RuleFrame::OptionalEffect(d_frame_before) = d_before.frame() else {
            panic!("expected OptionalEffect frame, got {:?}", d_before.frame());
        };
        assert!(
            d_frame_before
                .options()
                .contains(&OptionalEffectChoice::Take),
            "Take must be available while targeted searcher Bob is still in the game"
        );
        // Targeted searcher Bob concedes while Alice's OptionalEffect prompt is pending!
        game_d = advance(&game_d, BOB, GameCommand::Concede);
        let d_after = game_d
            .pending_decision()
            .expect("OptionalEffect remains pending for Alice after Bob concedes");
        let RuleFrame::OptionalEffect(d_frame_after) = d_after.frame() else {
            panic!("expected OptionalEffect frame, got {:?}", d_after.frame());
        };
        assert!(
            !d_frame_after
                .options()
                .contains(&OptionalEffectChoice::Take),
            "After searcher Bob concedes, SearchLibrary Take must become unavailable (CR 608.2d / 800.4g-i)"
        );
        resolve_stack_with_auto_choices(&mut game_d, true, 16);
    });
}

#[test]
fn s2_capture_defender_attack_trigger_hits_attacked_planeswalker() {
    with_large_stack(|| {
        let vocab = full_vocab();
        // Self-attack trigger with capture_defender: true dealing damage to the player or
        // planeswalker it's attacking (exercises matching.rs self_object() AttackGroup emission).
        let mut striker = compile_custom(
            &vocab,
            "Cinder Striker",
            Some("{2}{R}"),
            "Creature — Elemental",
            "",
            Some("2"),
            Some("2"),
        );
        striker.triggered.push(TriggeredAbility {
            id: TriggeredAbilityId(0),
            condition: TriggerSpec::attacks(
                ObjectFilter::self_object(),
                AttackTriggerMode::Individual {
                    capture_defender: true,
                },
            ),
            grouping: TriggerGrouping::EachOccurrence,
            body: ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::DealDamage(Box::new(DealDamageSpec {
                    source: DamageSourceQuery::EntrySource,
                    recipients: DamageTargetQuery::Relative(Box::new(DamageRecipientsRef::Group(
                        DamageGroup::CapturedAttackedPlayerOrPlaneswalker,
                    ))),
                    amount: DamageAmountSpec::Expr(ValueExpr::Literal(RulesInteger::from(2))),
                    exile_if_dies: ExileIfDiesMode::None,
                }))],
            ),
        });
        striker.validate(&vocab).expect("valid striker");
        let jace = compile_custom_planeswalker(
            &vocab,
            "Jace, the Mind Sculptor",
            "{2}{U}{U}",
            "Legendary Planeswalker — Jace",
            "5",
            "+2: Look at the top card of target player's library. You may put that card on the bottom of that player's library.\n0: Draw three cards, then put two cards from your hand on top of your library in any order.\n−1: Return target creature to its owner's hand.\n−12: Exile all cards from target player's library, then that player shuffles their hand into their library.",
        );
        let bear = compile_custom(
            &vocab,
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            Some("2"),
            Some("2"),
        );

        let mut game = setup_game_with_post_setup(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    striker,
                ),
                seed(
                    2,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    jace,
                ),
                seed(3, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(4, BOB, ObjectDestination::LibraryTop, bear.clone()),
            ],
            vec![],
            20,
            Step::BeginningCombat,
            |game| {
                let jace_id = find_card(game, CardId(2));
                game.seed_permanent_counter(jace_id, CounterKind::Loyalty, RulesInteger::from(5))
            },
        );
        let striker_id = find_card(&game, CardId(1));
        let jace_id = find_card(&game, CardId(2));

        advance_to_step(&mut game, Step::DeclareAttackers, 8);
        let pending = game
            .pending_decision()
            .expect("DeclareAttackers decision expected");
        game = advance(
            &game,
            ALICE,
            GameCommand::Reply {
                decision: pending.id(),
                choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                    attacker: striker_id,
                    defender: BOB,
                    defending_planeswalker: Some(jace_id),
                }]),
            },
        );
        resolve_stack_with_auto_choices(&mut game, true, 32);

        assert_eq!(
            game.execution()
                .counters_of_kind(jace_id, CounterKind::Loyalty),
            RulesInteger::from(3),
            "Self-attack trigger with capture_defender:true must damage the attacked planeswalker (5 -> 3)"
        );
        assert_eq!(
            life_of(&game, BOB),
            RulesInteger::from(20),
            "Attacking Bob's planeswalker must not damage Bob directly"
        );
    });
}

#[test]
fn s2_multiplayer_defending_player_resolves_per_attacker_and_survives_attacker_death() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let watcher = compile_custom(
            &vocab,
            "Raid Banner",
            Some("{2}{B}"),
            "Enchantment",
            "Whenever a creature you control attacks, defending player loses 2 life.",
            None,
            None,
        );
        let bear = compile_custom(
            &vocab,
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            Some("2"),
            Some("2"),
        );
        let self_drain = compile_custom(
            &vocab,
            "Vengeful Raider",
            Some("{2}{B}"),
            "Creature — Human Warrior",
            "Whenever this creature attacks, defending player loses 3 life.",
            Some("2"),
            Some("2"),
        );
        let murder = compile_custom(
            &vocab,
            "Murder",
            Some("{1}{B}{B}"),
            "Instant",
            "Destroy target creature.",
            None,
            None,
        );

        // Part A: Watcher enchantment triggers for two creatures simultaneously attacking Bob and
        // Carol. Bob MUST lose 2 life AND Carol MUST lose 2 life (not 4 and 0!).
        let mut game_a = setup_multiplayer_game(
            vocab.clone(),
            vec![ALICE, BOB, CAROL],
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    watcher,
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
                seed(
                    3,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
                seed(4, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(5, BOB, ObjectDestination::LibraryTop, bear.clone()),
                seed(6, CAROL, ObjectDestination::LibraryTop, bear.clone()),
            ],
            vec![],
            20,
            Step::BeginningCombat,
            |_| Ok(()),
        );
        let bear1 = find_card(&game_a, CardId(2));
        let bear2 = find_card(&game_a, CardId(3));

        advance_to_step(&mut game_a, Step::DeclareAttackers, 8);
        let pending = game_a.pending_decision().expect("DeclareAttackers");
        game_a = advance(
            &game_a,
            ALICE,
            GameCommand::Reply {
                decision: pending.id(),
                choice: DecisionReply::DeclareAttackers(vec![
                    AttackDeclaration {
                        attacker: bear1,
                        defender: BOB,
                        defending_planeswalker: None,
                    },
                    AttackDeclaration {
                        attacker: bear2,
                        defender: CAROL,
                        defending_planeswalker: None,
                    },
                ]),
            },
        );
        resolve_stack_with_auto_choices(&mut game_a, true, 32);

        assert_eq!(
            life_of(&game_a, BOB),
            RulesInteger::from(18),
            "Watcher attack trigger for bear1 attacking Bob must drain Bob (CR 508.5 / 802.2)"
        );
        assert_eq!(
            life_of(&game_a, CAROL),
            RulesInteger::from(18),
            "Watcher attack trigger for bear2 attacking Carol must drain Carol (CR 508.5 / 802.2)"
        );

        // Part B: Vengeful Raider attacks Carol while Grizzly Bears attacks Bob. Bob destroys
        // Vengeful Raider in response to its attack trigger. When the trigger resolves, Carol
        // (its last-known defending player, NOT Bob!) MUST lose 3 life!
        let mut game_b = setup_multiplayer_game(
            vocab.clone(),
            vec![ALICE, BOB, CAROL],
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    self_drain,
                ),
                seed(3, BOB, ObjectDestination::Hand, murder),
                seed(4, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(5, BOB, ObjectDestination::LibraryTop, bear.clone()),
                seed(6, CAROL, ObjectDestination::LibraryTop, bear),
            ],
            vec![(BOB, vec![(ManaType::Black, 3)])],
            20,
            Step::DeclareAttackers,
            |_| Ok(()),
        );
        let bear_id = find_card(&game_b, CardId(1));
        let raider_id = find_card(&game_b, CardId(2));
        let murder_id = find_card(&game_b, CardId(3));

        let pending = game_b.pending_decision().expect("DeclareAttackers");
        game_b = advance(
            &game_b,
            ALICE,
            GameCommand::Reply {
                decision: pending.id(),
                choice: DecisionReply::DeclareAttackers(vec![
                    AttackDeclaration {
                        attacker: bear_id,
                        defender: BOB,
                        defending_planeswalker: None,
                    },
                    AttackDeclaration {
                        attacker: raider_id,
                        defender: CAROL,
                        defending_planeswalker: None,
                    },
                ]),
            },
        );
        // Alice passes priority; Bob responds by destroying Vengeful Raider before its trigger resolves.
        game_b = pass_priority(&game_b);
        game_b = advance(
            &game_b,
            BOB,
            GameCommand::CastPaid {
                spell: murder_id,
                target: TargetRef::Object(raider_id),
                payment: spend(&[(ManaType::Black, 3)]),
            },
        );
        resolve_stack_with_auto_choices(&mut game_b, true, 32);

        assert_eq!(
            life_of(&game_b, BOB),
            RulesInteger::from(20),
            "Bob must NOT lose life from Vengeful Raider's attack trigger against Carol"
        );
        assert_eq!(
            life_of(&game_b, CAROL),
            RulesInteger::from(17),
            "Even after Vengeful Raider dies in response, its defending player stays Carol (CR 508.5 / 802.2)"
        );
    });
}

#[test]
fn s2_prohibited_cost_scope_matrix_angel_yasharn_karns_sylex_and_shocklands() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let bear = compile_custom(
            &vocab,
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            Some("2"),
            Some("2"),
        );
        let angel = compile_custom(
            &vocab,
            "Angel of Jubilation",
            Some("{1}{W}{W}{W}"),
            "Creature — Angel",
            "Flying\nOther nonblack creatures you control get +1/+1.\nPlayers can't pay life or sacrifice creatures to cast spells or activate abilities.",
            Some("3"),
            Some("3"),
        );
        let yasharn = compile_custom(
            &vocab,
            "Yasharn, Implacable Earth",
            Some("{2}{G}{W}"),
            "Legendary Creature — Elemental Boar",
            "When Yasharn enters, search your library for a basic Forest card and a basic Plains card, reveal those cards, put them into your hand, then shuffle.\nPlayers can't pay life or sacrifice nonland permanents to cast spells or activate abilities.",
            Some("4"),
            Some("4"),
        );
        let karns_sylex = compile_custom(
            &vocab,
            "Karn's Sylex",
            Some("{3}"),
            "Legendary Artifact",
            "Karn's Sylex enters tapped.\nPlayers can't pay life to cast spells or to activate abilities that aren't mana abilities.\n{X}, {T}, Exile Karn's Sylex: Destroy each nonland permanent with mana value X or less. Activate only as a sorcery.",
            None,
            None,
        );
        let mana_confluence = compile_custom(
            &vocab,
            "Mana Confluence",
            None,
            "Land",
            "{T}, Pay 1 life: Add one mana of any color.",
            None,
            None,
        );
        let confluence_ab = ManaAbilityRef::Printed(mana_confluence.mana[0].id);
        let phyrexian_altar = compile_custom(
            &vocab,
            "Phyrexian Altar",
            Some("{3}"),
            "Artifact",
            "Sacrifice a creature: Add one mana of any color.",
            None,
            None,
        );
        let altar_ab = ManaAbilityRef::Printed(phyrexian_altar.mana[0].id);
        let lotus_petal = compile_custom(
            &vocab,
            "Lotus Petal",
            Some("{0}"),
            "Artifact",
            "{T}, Sacrifice Lotus Petal: Add one mana of any color.",
            None,
            None,
        );
        let petal_ab = ManaAbilityRef::Printed(lotus_petal.mana[0].id);
        let crystal_vein = compile_custom(
            &vocab,
            "Crystal Vein",
            None,
            "Land",
            "{T}: Add {C}.\n{T}, Sacrifice Crystal Vein: Add {C}{C}.",
            None,
            None,
        );
        let vein_sac_ab = ManaAbilityRef::Printed(crystal_vein.mana[1].id);
        let steam_vents = compile_custom(
            &vocab,
            "Steam Vents",
            None,
            "Land — Island Mountain",
            "({T}: Add {U} or {R}.)\nAs Steam Vents enters, you may pay 2 life. If you don't, it enters tapped.",
            None,
            None,
        );
        let emperion = compile_custom(
            &vocab,
            "Platinum Emperion",
            Some("{8}"),
            "Artifact Creature — Golem",
            "Your life total can't change.",
            Some("8"),
            Some("8"),
        );
        let ashiok = compile_custom_planeswalker(
            &vocab,
            "Ashiok, Wicked Manipulator",
            "{3}{B}{B}",
            "Legendary Planeswalker — Ashiok",
            "5",
            "If you would pay life while your library has at least that many cards in it, exile that many cards from the top of your library instead.\n+1: Look at the top two cards of your library. Exile one of them and put the other into your hand.\n−2: Create two 1/1 black Nightmare creature tokens with \"At the beginning of combat on your turn, if a card was put into exile this turn, put a +1/+1 counter on this token.\"\n−7: Target player exiles the top X cards of their library, where X is the total mana value of cards you own in exile.",
        );

        let try_advance = |game: &GameState, actor: SeatId, command: GameCommand| {
            game.advance(GameInput {
                basis: game.basis().clone(),
                actor,
                command,
            })
        };

        // Part A1: Angel of Jubilation blocks Mana Confluence (mana ability paying life) and
        // Phyrexian Altar (sacrificing creature), but ALLOWS Lotus Petal (noncreature artifact).
        let game_angel = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    angel,
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    mana_confluence.clone(),
                ),
                seed(
                    3,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    phyrexian_altar.clone(),
                ),
                seed(
                    4,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
                seed(
                    5,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    lotus_petal.clone(),
                ),
                seed(6, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(7, BOB, ObjectDestination::LibraryTop, bear.clone()),
            ],
            vec![],
            20,
            Step::PrecombatMain,
        );
        let conf_id = find_card(&game_angel, CardId(2));
        let altar_id = find_card(&game_angel, CardId(3));
        let bear_id = find_card(&game_angel, CardId(4));
        let petal_id = find_card(&game_angel, CardId(5));
        assert!(
            try_advance(
                &game_angel,
                ALICE,
                GameCommand::ActivateMana {
                    source: conf_id,
                    ability: confluence_ab,
                },
            )
            .is_err(),
            "Angel of Jubilation must prohibit paying life for mana abilities (Mana Confluence)"
        );
        assert!(
            try_advance(
                &game_angel,
                ALICE,
                GameCommand::ActivateManaWithCostObjects {
                    source: altar_id,
                    ability: altar_ab,
                    objects: vec![bear_id],
                },
            )
            .is_err(),
            "Angel of Jubilation must prohibit sacrificing creatures for mana abilities (Phyrexian Altar)"
        );
        let after_petal = try_advance(
            &game_angel,
            ALICE,
            GameCommand::ActivateMana {
                source: petal_id,
                ability: petal_ab,
            },
        )
        .expect("Angel of Jubilation must allow sacrificing noncreature artifacts (Lotus Petal)")
        .into_state();
        assert!(after_petal.pending_decision().is_some());

        // Part A2: Yasharn blocks Mana Confluence, Phyrexian Altar, AND Lotus Petal (nonland),
        // but ALLOWS Crystal Vein (land sacrifice) AND Steam Vents (replacement effect!).
        let game_yasharn = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    yasharn,
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    mana_confluence.clone(),
                ),
                seed(
                    3,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    lotus_petal,
                ),
                seed(
                    4,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    crystal_vein,
                ),
                seed(5, ALICE, ObjectDestination::Hand, steam_vents.clone()),
                seed(6, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(7, BOB, ObjectDestination::LibraryTop, bear.clone()),
            ],
            vec![],
            20,
            Step::PrecombatMain,
        );
        let conf_id = find_card(&game_yasharn, CardId(2));
        let petal_id = find_card(&game_yasharn, CardId(3));
        let vein_id = find_card(&game_yasharn, CardId(4));
        let vents_id = find_card(&game_yasharn, CardId(5));
        assert!(
            try_advance(
                &game_yasharn,
                ALICE,
                GameCommand::ActivateMana {
                    source: conf_id,
                    ability: confluence_ab,
                },
            )
            .is_err(),
            "Yasharn must prohibit paying life for mana abilities (Mana Confluence)"
        );
        assert!(
            try_advance(
                &game_yasharn,
                ALICE,
                GameCommand::ActivateMana {
                    source: petal_id,
                    ability: petal_ab,
                },
            )
            .is_err(),
            "Yasharn must prohibit sacrificing nonland permanents for mana abilities (Lotus Petal)"
        );
        assert!(
            try_advance(
                &game_yasharn,
                ALICE,
                GameCommand::ActivateMana {
                    source: vein_id,
                    ability: vein_sac_ab,
                },
            )
            .is_ok(),
            "Yasharn must ALLOW sacrificing lands for mana abilities (Crystal Vein)"
        );
        // Steam Vents under Yasharn: paying 2 life is a replacement effect, NOT a cast/activation cost!
        let mut game_vents_yasharn = advance(
            &game_yasharn,
            ALICE,
            GameCommand::PlayLand { land: vents_id },
        );
        let entry_dec = game_vents_yasharn
            .pending_decision()
            .expect("Steam Vents entry choice");
        game_vents_yasharn = advance(
            &game_vents_yasharn,
            ALICE,
            GameCommand::Reply {
                decision: entry_dec.id(),
                choice: DecisionReply::EntryChoice(EntryChoice::PayLife(true)),
            },
        );
        assert_eq!(
            life_of(&game_vents_yasharn, ALICE),
            RulesInteger::from(18),
            "Steam Vents replacement life payment must succeed under Yasharn"
        );
        assert_eq!(
            game_vents_yasharn
                .execution()
                .window()
                .cards()
                .get(find_card(&game_vents_yasharn, CardId(5)))
                .expect("vents")
                .tapped(),
            Some(false),
            "Steam Vents must enter untapped when 2 life is paid under Yasharn"
        );

        // Part A3: Karn's Sylex ALLOWS Mana Confluence (`except_mana: true`!).
        let game_sylex = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    karns_sylex,
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    mana_confluence,
                ),
                seed(3, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(4, BOB, ObjectDestination::LibraryTop, bear.clone()),
            ],
            vec![],
            20,
            Step::PrecombatMain,
        );
        let conf_id = find_card(&game_sylex, CardId(2));
        let mut game_sylex = advance(
            &game_sylex,
            ALICE,
            GameCommand::ActivateMana {
                source: conf_id,
                ability: confluence_ab,
            },
        );
        let color_dec = game_sylex
            .pending_decision()
            .expect("Mana Confluence color prompt");
        game_sylex = advance(
            &game_sylex,
            ALICE,
            GameCommand::Reply {
                decision: color_dec.id(),
                choice: DecisionReply::ManaColor(ManaType::Blue),
            },
        );
        assert_eq!(
            life_of(&game_sylex, ALICE),
            RulesInteger::from(19),
            "Karn's Sylex must ALLOW paying life to activate mana abilities (Mana Confluence)"
        );

        // Part B1: Steam Vents under Platinum Emperion -> PayLife(true) MUST be rejected,
        // PayLife(false) enters tapped at 20 life.
        let mut game_emp_vents = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    emperion,
                ),
                seed(2, ALICE, ObjectDestination::Hand, steam_vents.clone()),
                seed(3, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(4, BOB, ObjectDestination::LibraryTop, bear.clone()),
            ],
            vec![],
            20,
            Step::PrecombatMain,
        );
        let vents_emp = find_card(&game_emp_vents, CardId(2));
        game_emp_vents = advance(
            &game_emp_vents,
            ALICE,
            GameCommand::PlayLand { land: vents_emp },
        );
        let dec = game_emp_vents
            .pending_decision()
            .expect("Steam Vents entry choice");
        assert!(
            try_advance(
                &game_emp_vents,
                ALICE,
                GameCommand::Reply {
                    decision: dec.id(),
                    choice: DecisionReply::EntryChoice(EntryChoice::PayLife(true)),
                },
            )
            .is_err(),
            "Platinum Emperion must forbid paying 2 life for a shockland (CR 119.8)"
        );
        game_emp_vents = advance(
            &game_emp_vents,
            ALICE,
            GameCommand::Reply {
                decision: dec.id(),
                choice: DecisionReply::EntryChoice(EntryChoice::PayLife(false)),
            },
        );
        assert_eq!(life_of(&game_emp_vents, ALICE), RulesInteger::from(20));
        assert_eq!(
            game_emp_vents
                .execution()
                .window()
                .cards()
                .get(find_card(&game_emp_vents, CardId(2)))
                .expect("vents")
                .tapped(),
            Some(true)
        );

        // Part B2: Steam Vents + Ashiok at 20 life -> exiles top 2 cards of library, stays at 20
        // life, enters untapped, AND emits ExiledByEffect occurrences that fire exile triggers!
        let exile_watcher = compile_custom(
            &vocab,
            "Exile Watcher",
            Some("{1}{W}"),
            "Enchantment",
            "Whenever a card is put into exile from anywhere, you gain 1 life.",
            None,
            None,
        );
        let mut game_ashiok_vents = setup_game_with_post_setup(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    ashiok,
                ),
                seed(2, ALICE, ObjectDestination::Hand, steam_vents),
                seed(
                    3,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    exile_watcher,
                ),
                seed(4, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(5, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(6, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(7, BOB, ObjectDestination::LibraryTop, bear.clone()),
            ],
            vec![],
            20,
            Step::PrecombatMain,
            |game| {
                let ashiok_id = find_card(game, CardId(1));
                game.seed_permanent_counter(ashiok_id, CounterKind::Loyalty, RulesInteger::from(5))
            },
        );
        let vents_ashiok = find_card(&game_ashiok_vents, CardId(2));
        game_ashiok_vents = advance(
            &game_ashiok_vents,
            ALICE,
            GameCommand::PlayLand { land: vents_ashiok },
        );
        let dec = game_ashiok_vents
            .pending_decision()
            .expect("Steam Vents entry choice");
        game_ashiok_vents = advance(
            &game_ashiok_vents,
            ALICE,
            GameCommand::Reply {
                decision: dec.id(),
                choice: DecisionReply::EntryChoice(EntryChoice::PayLife(true)),
            },
        );
        assert_eq!(
            life_of(&game_ashiok_vents, ALICE),
            RulesInteger::from(20),
            "Ashiok replaces Steam Vents' 2-life payment with exiling top 2 library cards"
        );
        assert_eq!(exile_count(&game_ashiok_vents, ALICE), 2);
        assert_eq!(
            game_ashiok_vents
                .execution()
                .window()
                .cards()
                .get(find_card(&game_ashiok_vents, CardId(2)))
                .expect("vents")
                .tapped(),
            Some(false),
            "Steam Vents must enter untapped when Ashiok replaces the 2-life payment"
        );
        resolve_stack_with_auto_choices(&mut game_ashiok_vents, true, 32);
        assert_eq!(
            life_of(&game_ashiok_vents, ALICE),
            RulesInteger::from(22),
            "Ashiok's shockland replacement must emit ExiledByEffect occurrences that trigger exile abilities for both cards (CR 603.2 / 614.6)"
        );

        // Part B3: Steam Vents at exact 2 life with Enduring Angel -> Enduring Angel transforms
        // and sets Alice's life to 3, while Steam Vents enters untapped!
        let enduring_angel = compile_custom_transform(
            &vocab,
            CustomCardFaceRules {
                name: "Enduring Angel".to_owned(),
                mana_cost: Some("{2}{W}{W}{W}".to_owned()),
                type_line: "Creature — Angel".to_owned(),
                oracle_text: "Flying, double strike\nYou have hexproof.\nIf your life total would be reduced to 0 or less, instead transform this creature and your life total becomes 3. Then if this creature didn't transform this way, you lose the game.".to_owned(),
                power: Some("3".to_owned()),
                toughness: Some("3".to_owned()),
                loyalty: None,
                defense: None,
                color_indicator: None,
            },
            CustomCardFaceRules {
                name: "Angelic Enforcer".to_owned(),
                mana_cost: Some(String::new()),
                type_line: "Creature — Angel".to_owned(),
                oracle_text: "Flying\nYou have hexproof.\nAngelic Enforcer's power and toughness are each equal to your life total.\nWhenever this creature attacks, double your life total.".to_owned(),
                power: Some("*".to_owned()),
                toughness: Some("*".to_owned()),
                loyalty: None,
                defense: None,
                color_indicator: None,
            },
        );
        let steam_vents_2 = compile_custom(
            &vocab,
            "Steam Vents",
            None,
            "Land — Island Mountain",
            "({T}: Add {U} or {R}.)\nAs Steam Vents enters, you may pay 2 life. If you don't, it enters tapped.",
            None,
            None,
        );
        // Part B3: Steam Vents at exact 2 life with Enduring Angel AND a landfall trigger with
        // intervening-if "if you have 3 or more life" -> Enduring Angel's replacement MUST execute
        // BEFORE entry triggers evaluate, so Alice goes to 3 life, Steam Vents enters untapped,
        // AND the landfall trigger fires and draws a card (CR 603.4 / 614.6 / 614.12a)!
        let landfall_life_check = compile_custom(
            &vocab,
            "Angel's Beacon",
            Some("{1}{W}"),
            "Enchantment",
            "Whenever a land you control enters, if you have 3 or more life, draw a card.",
            None,
            None,
        );
        let mut game_angel_vents = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    enduring_angel,
                ),
                seed(2, ALICE, ObjectDestination::Hand, steam_vents_2.clone()),
                seed(
                    3,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    landfall_life_check,
                ),
                seed(4, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(5, BOB, ObjectDestination::LibraryTop, bear.clone()),
            ],
            vec![],
            2,
            Step::PrecombatMain,
        );
        let vents_angel = find_card(&game_angel_vents, CardId(2));
        game_angel_vents = advance(
            &game_angel_vents,
            ALICE,
            GameCommand::PlayLand { land: vents_angel },
        );
        let dec = game_angel_vents
            .pending_decision()
            .expect("Steam Vents entry choice");
        game_angel_vents = advance(
            &game_angel_vents,
            ALICE,
            GameCommand::Reply {
                decision: dec.id(),
                choice: DecisionReply::EntryChoice(EntryChoice::PayLife(true)),
            },
        );
        assert_eq!(
            life_of(&game_angel_vents, ALICE),
            RulesInteger::from(3),
            "Paying 2 life for Steam Vents at 2 life must trigger Enduring Angel replacement to set life to 3 (CR 119.4 / 614.6)"
        );
        assert_eq!(
            game_angel_vents
                .execution()
                .window()
                .cards()
                .get(find_card(&game_angel_vents, CardId(2)))
                .expect("vents")
                .tapped(),
            Some(false)
        );
        assert!(
            !game_angel_vents.execution().window().entries().is_empty(),
            "Enduring Angel's replacement (life -> 3) must complete BEFORE entry trigger intervening-if evaluates (CR 603.4 / 614.12a)"
        );
        resolve_stack_with_auto_choices(&mut game_angel_vents, true, 16);
        assert_eq!(hand_count(&game_angel_vents, ALICE), 1);

        // Part B4: Steam Vents life payment triggers ordinary life-loss triggers (CR 119.4 / 603.2).
        let life_loss_watcher = compile_custom(
            &vocab,
            "Pain Tracker",
            Some("{1}{B}"),
            "Enchantment",
            "Whenever you lose life, draw a card.",
            None,
            None,
        );
        let mut game_trigger_vents = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    life_loss_watcher,
                ),
                seed(2, ALICE, ObjectDestination::Hand, steam_vents_2),
                seed(3, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(4, BOB, ObjectDestination::LibraryTop, bear.clone()),
            ],
            vec![],
            20,
            Step::PrecombatMain,
        );
        let vents_trig = find_card(&game_trigger_vents, CardId(2));
        game_trigger_vents = advance(
            &game_trigger_vents,
            ALICE,
            GameCommand::PlayLand { land: vents_trig },
        );
        let dec = game_trigger_vents
            .pending_decision()
            .expect("Steam Vents entry choice");
        game_trigger_vents = advance(
            &game_trigger_vents,
            ALICE,
            GameCommand::Reply {
                decision: dec.id(),
                choice: DecisionReply::EntryChoice(EntryChoice::PayLife(true)),
            },
        );
        assert!(
            !game_trigger_vents.execution().window().entries().is_empty(),
            "Paying 2 life for Steam Vents must emit LifeChanged and trigger life-loss abilities (CR 603.2)"
        );
        resolve_stack_with_auto_choices(&mut game_trigger_vents, true, 16);
        assert_eq!(hand_count(&game_trigger_vents, ALICE), 1);

        // Part C: Combined pay-life + sacrifice mana ability ("Pay 1 life, Sacrifice this land: Add {C}{C}.")
        // must actually charge life, be blocked by Yasharn, and be allowed under Karn's Sylex!
        let blood_vein = compile_custom(
            &vocab,
            "Blood Vein",
            None,
            "Land",
            "Pay 1 life, Sacrifice this land: Add {C}{C}.",
            None,
            None,
        );
        let blood_vein_ab = ManaAbilityRef::Printed(blood_vein.mana[0].id);
        let yasharn_2 = compile_custom(
            &vocab,
            "Yasharn, Implacable Earth",
            Some("{2}{G}{W}"),
            "Legendary Creature — Elemental Boar",
            "When Yasharn enters, search your library for a basic Forest card and a basic Plains card, reveal those cards, put them into your hand, then shuffle.\nPlayers can't pay life or sacrifice nonland permanents to cast spells or activate abilities.",
            Some("4"),
            Some("4"),
        );
        let sylex_2 = compile_custom(
            &vocab,
            "Karn's Sylex",
            Some("{3}"),
            "Legendary Artifact",
            "Karn's Sylex enters tapped.\nPlayers can't pay life to cast spells or to activate abilities that aren't mana abilities.\n{X}, {T}, Exile Karn's Sylex: Destroy each nonland permanent with mana value X or less. Activate only as a sorcery.",
            None,
            None,
        );
        let game_bv_yasharn = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    yasharn_2,
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    blood_vein.clone(),
                ),
                seed(3, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(4, BOB, ObjectDestination::LibraryTop, bear.clone()),
            ],
            vec![],
            20,
            Step::PrecombatMain,
        );
        let bv_id = find_card(&game_bv_yasharn, CardId(2));
        assert!(
            try_advance(
                &game_bv_yasharn,
                ALICE,
                GameCommand::ActivateMana {
                    source: bv_id,
                    ability: blood_vein_ab,
                },
            )
            .is_err(),
            "Combined pay-life + sacrifice land mana ability must be prohibited by Yasharn (CR 602.2b / 605.3)"
        );
        let mut game_bv_sylex = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    sylex_2,
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    blood_vein,
                ),
                seed(3, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(4, BOB, ObjectDestination::LibraryTop, bear.clone()),
            ],
            vec![],
            20,
            Step::PrecombatMain,
        );
        let bv_sylex_id = find_card(&game_bv_sylex, CardId(2));
        game_bv_sylex = advance(
            &game_bv_sylex,
            ALICE,
            GameCommand::ActivateMana {
                source: bv_sylex_id,
                ability: blood_vein_ab,
            },
        );
        assert_eq!(
            life_of(&game_bv_sylex, ALICE),
            RulesInteger::from(19),
            "Combined pay-life + sacrifice mana ability must charge 1 life under Karn's Sylex"
        );
    });
}

#[test]
fn s2_defending_player_targeted_spell_and_intervening_if_attack_group() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let bear = compile_custom(
            &vocab,
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            Some("2"),
            Some("2"),
        );

        // Case A: In a 3-player game where Bear1 attacks Bob and Bear2 attacks Carol, casting a
        // spell targeting Bear2 ("Target creature gets +1/+1 until end of turn. Defending player
        // loses 3 life.") MUST drain Carol, NOT Bob!
        let mut target_drain = compile_custom(
            &vocab,
            "Targeted Raid",
            Some("{B}"),
            "Instant",
            "Target creature gets +1/+1 until end of turn.",
            None,
            None,
        );
        let ProgramKind::Spell(ref mut def) = target_drain.kind else {
            panic!("expected spell");
        };
        def.body
            .instructions
            .push(Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                players: PlayerSelector::Resolving(ResolvingPlayer::DefendingPlayer),
                op: LifeOp::Lose(ValueExpr::Literal(RulesInteger::from(3))),
                bind_amount: None,
            })));
        target_drain.validate(&vocab).expect("valid target_drain");

        let mut game_a = setup_multiplayer_game(
            vocab.clone(),
            vec![ALICE, BOB, CAROL],
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
                seed(3, ALICE, ObjectDestination::Hand, target_drain),
                seed(4, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(5, BOB, ObjectDestination::LibraryTop, bear.clone()),
                seed(6, CAROL, ObjectDestination::LibraryTop, bear.clone()),
            ],
            vec![(ALICE, vec![(ManaType::Black, 1)])],
            20,
            Step::DeclareAttackers,
            |_| Ok(()),
        );
        let bear1 = find_card(&game_a, CardId(1));
        let bear2 = find_card(&game_a, CardId(2));
        let spell_id = find_card(&game_a, CardId(3));
        let dec = game_a.pending_decision().expect("DeclareAttackers");
        game_a = advance(
            &game_a,
            ALICE,
            GameCommand::Reply {
                decision: dec.id(),
                choice: DecisionReply::DeclareAttackers(vec![
                    AttackDeclaration {
                        attacker: bear1,
                        defender: BOB,
                        defending_planeswalker: None,
                    },
                    AttackDeclaration {
                        attacker: bear2,
                        defender: CAROL,
                        defending_planeswalker: None,
                    },
                ]),
            },
        );
        game_a = advance(
            &game_a,
            ALICE,
            GameCommand::CastPaid {
                spell: spell_id,
                target: TargetRef::Object(bear2),
                payment: spend(&[(ManaType::Black, 1)]),
            },
        );
        resolve_stack_with_auto_choices(&mut game_a, true, 32);
        assert_eq!(life_of(&game_a, BOB), RulesInteger::from(20));
        assert_eq!(
            life_of(&game_a, CAROL),
            RulesInteger::from(17),
            "Spell targeting Bear2 (attacking Carol) must resolve DefendingPlayer to Carol (CR 508.5)"
        );

        // Case B: Self-attack trigger with capture_defender: true AND an intervening-if condition
        // inspecting trigger_subject's +1/+1 counters -> MUST trigger when it has a counter!
        let mut counter_striker = compile_custom(
            &vocab,
            "Charged Striker",
            Some("{2}{R}"),
            "Creature — Elemental",
            "",
            Some("2"),
            Some("2"),
        );
        counter_striker.triggered.push(TriggeredAbility {
            id: TriggeredAbilityId(0),
            condition: TriggerSpec::attacks(
                ObjectFilter::self_object(),
                AttackTriggerMode::Individual {
                    capture_defender: true,
                },
            )
            .only_if(spellwake_engine::toolbox::ConditionExpr::Compare {
                left: Box::new(ValueExpr::CounterCount {
                    subject: spellwake_engine::program::CounterSubjectRef::TriggerSubject,
                    kind: Some(CounterKind::PlusOne),
                }),
                op: spellwake_engine::program::Comparison::GreaterOrEqual,
                right: Box::new(ValueExpr::Literal(RulesInteger::from(1))),
            }),
            grouping: TriggerGrouping::EachOccurrence,
            body: ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::DealDamage(Box::new(DealDamageSpec {
                    source: DamageSourceQuery::EntrySource,
                    recipients: DamageTargetQuery::Relative(Box::new(DamageRecipientsRef::Group(
                        DamageGroup::CapturedAttackedPlayerOrPlaneswalker,
                    ))),
                    amount: DamageAmountSpec::Expr(ValueExpr::Literal(RulesInteger::from(2))),
                    exile_if_dies: ExileIfDiesMode::None,
                }))],
            ),
        });
        counter_striker
            .validate(&vocab)
            .expect("valid counter_striker");

        let mut game_b = setup_game_with_post_setup(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    counter_striker,
                ),
                seed(2, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(3, BOB, ObjectDestination::LibraryTop, bear.clone()),
            ],
            vec![],
            20,
            Step::DeclareAttackers,
            |game| {
                let s = find_card(game, CardId(1));
                game.seed_permanent_counter(s, CounterKind::PlusOne, RulesInteger::from(1))
            },
        );
        let striker_id = find_card(&game_b, CardId(1));
        let dec = game_b.pending_decision().expect("DeclareAttackers");
        game_b = advance(
            &game_b,
            ALICE,
            GameCommand::Reply {
                decision: dec.id(),
                choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                    attacker: striker_id,
                    defender: BOB,
                    defending_planeswalker: None,
                }]),
            },
        );
        assert!(
            !game_b.execution().window().entries().is_empty(),
            "Singleton AttackGroup must preserve trigger_subject for intervening-if conditions (CR 603.4)"
        );
        resolve_stack_with_auto_choices(&mut game_b, true, 32);
        assert_eq!(life_of(&game_b, BOB), RulesInteger::from(18));

        // Case C: Optional life-loss replacement during Steam Vents land play (Take AND Decline)
        // must suspend entry BEFORE triggers publish and resume without WrongPhase (CR 603.4 / 614.12a).
        let steam_vents = compile_custom(
            &vocab,
            "Steam Vents",
            None,
            "Land — Island Mountain",
            "({T}: Add {U} or {R}.)\nAs Steam Vents enters, you may pay 2 life. If you don't, it enters tapped.",
            None,
            None,
        );
        let landfall_life_check = compile_custom(
            &vocab,
            "Angel's Beacon",
            Some("{1}{W}"),
            "Enchantment",
            "Whenever a land you control enters, if you have 3 or more life, draw a card.",
            None,
            None,
        );
        let mut opt_life_rep = compile_custom(
            &vocab,
            "Optional Grace",
            Some("{1}{W}"),
            "Enchantment",
            "",
            None,
            None,
        );
        opt_life_rep.continuous = Some(
            spellwake_engine::characteristics::StaticContinuousAbility::EventReplacement {
                id: spellwake_engine::characteristics::StaticAbilityId(0),
                event: spellwake_engine::characteristics::ReplaceableEvent::LifeLoss {
                    player: AffectedPlayers::One(ResolvingPlayer::Controller),
                },
                condition: None,
                action:
                    spellwake_engine::characteristics::StaticReplacementAction::ReplaceWithBody {
                        optional: true,
                        body: Box::new(ExecutableBody::new(
                            BodyTarget::None,
                            vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                                players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                                op: LifeOp::Set(ValueExpr::Literal(RulesInteger::from(5))),
                                bind_amount: None,
                            }))],
                        )),
                    },
            },
        );
        opt_life_rep.validate(&vocab).expect("valid opt_life_rep");

        // Subcase C1: Accept optional replacement -> life becomes 5 BEFORE landfall evaluates -> draws 1!
        let mut game_c1 = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    opt_life_rep.clone(),
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    landfall_life_check,
                ),
                seed(3, ALICE, ObjectDestination::Hand, steam_vents.clone()),
                seed(4, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(5, BOB, ObjectDestination::LibraryTop, bear.clone()),
            ],
            vec![],
            2,
            Step::PrecombatMain,
        );
        let vents_c1 = find_card(&game_c1, CardId(3));
        game_c1 = advance(&game_c1, ALICE, GameCommand::PlayLand { land: vents_c1 });
        let entry_dec = game_c1
            .pending_decision()
            .expect("Steam Vents entry choice");
        game_c1 = advance(
            &game_c1,
            ALICE,
            GameCommand::Reply {
                decision: entry_dec.id(),
                choice: DecisionReply::EntryChoice(EntryChoice::PayLife(true)),
            },
        );
        let opt_dec = game_c1
            .pending_decision()
            .expect("Optional life replacement must pause BEFORE land enters");
        assert!(
            matches!(opt_dec.frame(), RuleFrame::OptionalEffect(_)),
            "expected OptionalEffect frame for optional life replacement, got {:?}",
            opt_dec.frame()
        );
        assert!(
            game_c1.execution().window().entries().is_empty(),
            "Entry triggers must not publish until optional life replacement settles"
        );
        game_c1 = advance(
            &game_c1,
            ALICE,
            GameCommand::Reply {
                decision: opt_dec.id(),
                choice: DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
            },
        );
        assert_eq!(life_of(&game_c1, ALICE), RulesInteger::from(5));
        assert!(
            !game_c1.execution().window().entries().is_empty(),
            "Landfall intervening-if must observe replaced life total 5 >= 3"
        );
        resolve_stack_with_auto_choices(&mut game_c1, true, 16);
        assert_eq!(hand_count(&game_c1, ALICE), 1);

        // Subcase C2: Decline optional replacement at 20 life -> resumes cleanly and loses 2 life (20 -> 18)!
        let mut game_c2 = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    opt_life_rep,
                ),
                seed(2, ALICE, ObjectDestination::Hand, steam_vents),
                seed(3, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(4, BOB, ObjectDestination::LibraryTop, bear.clone()),
            ],
            vec![],
            20,
            Step::PrecombatMain,
        );
        let vents_c2 = find_card(&game_c2, CardId(2));
        game_c2 = advance(&game_c2, ALICE, GameCommand::PlayLand { land: vents_c2 });
        let entry_dec = game_c2
            .pending_decision()
            .expect("Steam Vents entry choice");
        game_c2 = advance(
            &game_c2,
            ALICE,
            GameCommand::Reply {
                decision: entry_dec.id(),
                choice: DecisionReply::EntryChoice(EntryChoice::PayLife(true)),
            },
        );
        let opt_dec = game_c2
            .pending_decision()
            .expect("Optional life replacement pending");
        game_c2 = advance(
            &game_c2,
            ALICE,
            GameCommand::Reply {
                decision: opt_dec.id(),
                choice: DecisionReply::OptionalEffect(OptionalEffectChoice::Decline),
            },
        );
        assert!(game_c2.pending_decision().is_none());
        assert_eq!(
            life_of(&game_c2, ALICE),
            RulesInteger::from(18),
            "Declining optional life replacement during Steam Vents play must resume and subtract 2 life"
        );

        // Case D: CR 508.5a / 802.2a — multiplayer `GroupAtLeast` trigger when attackers split
        // across Bob and Carol prompts controller (Alice) to choose which defending player is
        // affected, instead of arbitrarily selecting the first attacker's defender.
        let mut group_drain = compile_custom(
            &vocab,
            "Split Group Drain",
            Some("{2}{B}"),
            "Enchantment",
            "",
            None,
            None,
        );
        group_drain.triggered.push(TriggeredAbility {
            id: spellwake_engine::program::TriggeredAbilityId(0),
            condition: TriggerSpec::attacks(
                ObjectFilter::creature().controlled(),
                spellwake_engine::program::AttackTriggerMode::GroupAtLeast(1),
            ),
            grouping: TriggerGrouping::EachOccurrence,
            body: ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::DefendingPlayer),
                    op: LifeOp::Lose(ValueExpr::Literal(RulesInteger::from(2))),
                    bind_amount: None,
                }))],
            ),
        });
        group_drain.validate(&vocab).expect("valid group_drain");

        let mut game_d = setup_multiplayer_game(
            vocab.clone(),
            vec![ALICE, BOB, CAROL],
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    group_drain,
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
                seed(
                    3,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
            ],
            vec![],
            20,
            Step::DeclareAttackers,
            |_| Ok(()),
        );
        let a1 = find_card(&game_d, CardId(2));
        let a2 = find_card(&game_d, CardId(3));
        let atk_dec = game_d.pending_decision().expect("DeclareAttackers pending");
        game_d = advance(
            &game_d,
            ALICE,
            GameCommand::Reply {
                decision: atk_dec.id(),
                choice: DecisionReply::DeclareAttackers(vec![
                    AttackDeclaration {
                        attacker: a1,
                        defender: BOB,
                        defending_planeswalker: None,
                    },
                    AttackDeclaration {
                        attacker: a2,
                        defender: CAROL,
                        defending_planeswalker: None,
                    },
                ]),
            },
        );
        // Pass priority around so Split Group Drain begins resolving and prompts Alice for defending player.
        let mut prompted_defending_player = false;
        for _ in 0..8 {
            if let Some(dec) = game_d.pending_decision() {
                if let spellwake_engine::game::RuleFrame::PromptChoice(pframe) = dec.frame() {
                    if let spellwake_engine::toolbox::ResolvedPromptDomain::Players {
                        candidates,
                        min: 1,
                        max: 1,
                    } = &pframe.domain
                    {
                        assert!(
                            candidates.contains(&BOB) && candidates.contains(&CAROL),
                            "CR 508.5a defending-player prompt must offer both Bob and Carol, got {candidates:?}"
                        );
                        prompted_defending_player = true;
                        game_d = advance(
                            &game_d,
                            ALICE,
                            GameCommand::Reply {
                                decision: dec.id(),
                                choice: DecisionReply::PromptChoice(
                                    spellwake_engine::toolbox::PromptChoiceReply::Players(vec![
                                        CAROL,
                                    ]),
                                ),
                            },
                        );
                        break;
                    }
                }
            }
            let actor = priority_holder(&game_d).expect("priority holder");
            game_d = advance(&game_d, actor, GameCommand::Pass);
        }
        assert!(
            prompted_defending_player,
            "Split Group Drain must prompt Alice to choose a defending player under CR 508.5a"
        );
        assert_eq!(
            life_of(&game_d, BOB),
            RulesInteger::from(20),
            "Bob must NOT lose life when Alice chose Carol as defending player under CR 508.5a"
        );
        assert_eq!(
            life_of(&game_d, CAROL),
            RulesInteger::from(18),
            "Carol must lose 2 life when Alice chose Carol as defending player under CR 508.5a"
        );

        // Case E: Nested `DefendingPlayer` inside `ValueExpr::PlayerStat(PlayerLife(DefendingPlayer))`
        // AND 4-player concession while a defending-player prompt is pending (CR 104.3a / 508.5a).
        const DAVE: SeatId = SeatId(3);
        let mut nested_def_gain = compile_custom(
            &vocab,
            "Split Nested Defender Life Gain",
            Some("{2}{W}"),
            "Enchantment",
            "",
            None,
            None,
        );
        nested_def_gain.triggered.push(TriggeredAbility {
            id: spellwake_engine::program::TriggeredAbilityId(0),
            condition: TriggerSpec::attacks(
                ObjectFilter::creature().controlled(),
                spellwake_engine::program::AttackTriggerMode::GroupAtLeast(1),
            ),
            grouping: TriggerGrouping::EachOccurrence,
            body: ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: LifeOp::Gain(ValueExpr::PlayerStat(
                        spellwake_engine::program::PlayerStatExpr::PlayerLife(
                            ResolvingPlayer::DefendingPlayer,
                        ),
                    )),
                    bind_amount: None,
                }))],
            ),
        });
        nested_def_gain
            .validate(&vocab)
            .expect("valid nested_def_gain");

        let mut game_e = setup_multiplayer_game_with_life(
            vocab.clone(),
            vec![ALICE, BOB, CAROL, DAVE],
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    nested_def_gain,
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
                seed(
                    3,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
                seed(
                    4,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
            ],
            vec![],
            vec![(ALICE, 20), (BOB, 20), (CAROL, 13), (DAVE, 7)],
            Step::DeclareAttackers,
            |_| Ok(()),
        );
        let ea1 = find_card(&game_e, CardId(2));
        let ea2 = find_card(&game_e, CardId(3));
        let ea3 = find_card(&game_e, CardId(4));
        let atk_e = game_e.pending_decision().expect("DeclareAttackers pending");
        game_e = advance(
            &game_e,
            ALICE,
            GameCommand::Reply {
                decision: atk_e.id(),
                choice: DecisionReply::DeclareAttackers(vec![
                    AttackDeclaration {
                        attacker: ea1,
                        defender: BOB,
                        defending_planeswalker: None,
                    },
                    AttackDeclaration {
                        attacker: ea2,
                        defender: CAROL,
                        defending_planeswalker: None,
                    },
                    AttackDeclaration {
                        attacker: ea3,
                        defender: DAVE,
                        defending_planeswalker: None,
                    },
                ]),
            },
        );
        // Pass priority around (ALICE, BOB, CAROL, DAVE) until the nested-DefendingPlayer prompt opens.
        let mut saw_initial_3def = false;
        for _ in 0..8 {
            if let Some(dec) = game_e.pending_decision() {
                if let spellwake_engine::game::RuleFrame::PromptChoice(pframe) = dec.frame() {
                    if let spellwake_engine::toolbox::ResolvedPromptDomain::Players {
                        candidates,
                        min: 1,
                        max: 1,
                    } = &pframe.domain
                    {
                        assert_eq!(
                            candidates.len(),
                            3,
                            "Nested DefendingPlayer ValueExpr must prompt across all 3 defenders, got {candidates:?}"
                        );
                        saw_initial_3def = true;
                        break;
                    }
                }
            }
            let actor = priority_holder(&game_e).expect("priority holder");
            game_e = advance(&game_e, actor, GameCommand::Pass);
        }
        assert!(
            saw_initial_3def,
            "Nested DefendingPlayer ValueExpr must trigger defending-player prompt"
        );
        // Dave concedes while the 3-defender prompt is pending! Refreshed prompt MUST still
        // be reissued with [BOB, CAROL] rather than falling through to a default defender.
        game_e = advance(&game_e, DAVE, GameCommand::Concede);
        let refreshed_dec = game_e
            .pending_decision()
            .expect("Refreshed defending-player prompt must still be pending after Dave concedes");
        match refreshed_dec.frame() {
            spellwake_engine::game::RuleFrame::PromptChoice(pframe) => match &pframe.domain {
                spellwake_engine::toolbox::ResolvedPromptDomain::Players {
                    candidates,
                    min: 1,
                    max: 1,
                } => {
                    assert_eq!(
                        candidates.as_slice(),
                        &[BOB, CAROL],
                        "Refreshed prompt must keep surviving defenders [BOB, CAROL]"
                    );
                }
                other => panic!("unexpected refreshed domain: {other:?}"),
            },
            other => panic!("unexpected refreshed frame: {other:?}"),
        }
        game_e = advance(
            &game_e,
            ALICE,
            GameCommand::Reply {
                decision: refreshed_dec.id(),
                choice: DecisionReply::PromptChoice(
                    spellwake_engine::toolbox::PromptChoiceReply::Players(vec![CAROL]),
                ),
            },
        );
        assert_eq!(
            life_of(&game_e, ALICE),
            RulesInteger::from(33),
            "Alice must gain Carol's distinct 13 life (20 -> 33, not Bob's 20 -> 40) after answering refreshed defending-player prompt"
        );
    });
}

#[test]
fn s1_legacy_evoke_and_living_weapon_tokens_use_effect_defined_colors() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let living_weapon = compile_custom(
            &vocab,
            "Flayer Husk",
            Some("{1}"),
            "Artifact — Equipment",
            "Living weapon\nEquipped creature gets +1/+1.\nEquip {2}",
            None,
            None,
        );
        let evoke_token_maker = compile_custom(
            &vocab,
            "Walker of the Grove",
            Some("{6}{G}{G}"),
            "Creature — Elemental",
            "When this creature leaves the battlefield, create a 4/4 green Elemental creature token.\nEvoke {4}{G}",
            Some("7"),
            Some("7"),
        );

        let inspect_tokens = |prog: &Program, expected: Color, label: &str| {
            let mut found = 0usize;
            for trig in &prog.triggered {
                for ins in &trig.body.instructions {
                    match ins {
                        Instruction::CreateTokens { creations } => {
                            for c in creations {
                                found += 1;
                                let def_prog = c.definition.program();
                                assert_eq!(
                                    def_prog.color_indicator, None,
                                    "{label} token must not carry a printed color_indicator (CR 111.3)"
                                );
                                assert_eq!(
                                    def_prog.effect_defined_colors,
                                    Some([expected].into()),
                                    "{label} token must define its color via effect_defined_colors"
                                );
                            }
                        }
                        Instruction::MutateObject(spec) => {
                            if let ObjectMutation::TokenAttach(TokenAttachOp::CreateAndAttach {
                                definition,
                            }) = &spec.op
                            {
                                found += 1;
                                let def_prog = definition.program();
                                assert_eq!(
                                    def_prog.color_indicator, None,
                                    "{label} token must not carry a printed color_indicator (CR 111.3)"
                                );
                                assert_eq!(
                                    def_prog.effect_defined_colors,
                                    Some([expected].into()),
                                    "{label} token must define its color via effect_defined_colors"
                                );
                            }
                        }
                        _ => {}
                    }
                }
            }
            assert!(
                found > 0,
                "{label} should contain at least one token creation instruction"
            );
        };

        inspect_tokens(&living_weapon, Color::Black, "Living weapon");
        inspect_tokens(&evoke_token_maker, Color::Green, "Evoke");
    });
}

#[test]
fn s3_v2_attacked_planeswalker_damage_hits_planeswalker_not_player() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let attacker_prog = compile_custom(
            &vocab,
            "Attacked PW Pinger",
            Some("{2}{R}"),
            "Creature — Devil",
            "Whenever this creature attacks, it deals 2 damage to the player or planeswalker it's attacking.",
            Some("2"),
            Some("2"),
        );
        let jace = compile_custom_planeswalker(
            &vocab,
            "Jace Beleren",
            "{1}{U}{U}",
            "Legendary Planeswalker — Jace",
            "3",
            "+2: Each player draws a card.",
        );

        // Case A: Attacking Bob's planeswalker hits Jace (3 -> 1 loyalty), NOT Bob (stays 20).
        let mut game_a = setup_game_with_post_setup(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    attacker_prog.clone(),
                ),
                seed(
                    2,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    jace,
                ),
            ],
            vec![],
            20,
            Step::DeclareAttackers,
            |game| {
                let pw = find_card(game, CardId(2));
                game.seed_permanent_counter(pw, CounterKind::Loyalty, RulesInteger::from(3))
            },
        );
        let atk = find_card(&game_a, CardId(1));
        let pw = find_card(&game_a, CardId(2));
        let dec = game_a.pending_decision().expect("DeclareAttackers pending");
        game_a = advance(
            &game_a,
            ALICE,
            GameCommand::Reply {
                decision: dec.id(),
                choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                    attacker: atk,
                    defender: BOB,
                    defending_planeswalker: Some(pw),
                }]),
            },
        );
        resolve_stack_with_auto_choices(&mut game_a, true, 16);
        assert_eq!(
            life_of(&game_a, BOB),
            RulesInteger::from(20),
            "Attacking a planeswalker with 'deals 2 damage to the player or planeswalker it's attacking' must NOT damage Bob"
        );
        let pw_loyalty = game_a
            .execution()
            .permanent_counter_count(pw, CounterKind::Loyalty);
        assert_eq!(
            pw_loyalty,
            RulesInteger::from(1),
            "Attacked planeswalker Jace must lose 2 loyalty (3 -> 1) from v2-compiled attack trigger"
        );

        // Case B: Attacking Bob directly deals 2 damage to Bob (20 -> 18).
        let mut game_b = setup_game(
            vocab.clone(),
            ALICE,
            vec![seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                attacker_prog.clone(),
            )],
            vec![],
            20,
            Step::DeclareAttackers,
        );
        let atk_b = find_card(&game_b, CardId(1));
        let dec_b = game_b.pending_decision().expect("DeclareAttackers pending");
        game_b = advance(
            &game_b,
            ALICE,
            GameCommand::Reply {
                decision: dec_b.id(),
                choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                    attacker: atk_b,
                    defender: BOB,
                    defending_planeswalker: None,
                }]),
            },
        );
        resolve_stack_with_auto_choices(&mut game_b, true, 16);
        assert_eq!(
            life_of(&game_b, BOB),
            RulesInteger::from(18),
            "Attacking Bob directly with 'deals 2 damage to the player or planeswalker it's attacking' must deal 2 damage to Bob"
        );

        // Case C: Departed attacker with BecomesBlocked trigger attacking a planeswalker (CR 508.7a / 608.2h).
        // Even if Murder destroys the attacker while its BecomesBlocked trigger is on the stack,
        // the trigger must NOT return InconsistentProgram and must still hit Jace (3 -> 1 loyalty).
        let blocked_pinger = compile_custom(
            &vocab,
            "Blocked PW Pinger",
            Some("{2}{R}"),
            "Creature — Devil",
            "Whenever this creature becomes blocked, it deals 2 damage to the player or planeswalker it's attacking.",
            Some("2"),
            Some("2"),
        );
        let bear = compile_custom(
            &vocab,
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            Some("2"),
            Some("2"),
        );
        let murder = compile_custom(
            &vocab,
            "Murder",
            Some("{1}{B}{B}"),
            "Instant",
            "Destroy target creature.",
            None,
            None,
        );
        let free_murder = compile_custom(
            &vocab,
            "Zero-Mana Removal",
            Some("{0}"),
            "Instant",
            "Destroy target creature.",
            None,
            None,
        );
        let jace_c = compile_custom_planeswalker(
            &vocab,
            "Jace Beleren",
            "{1}{U}{U}",
            "Legendary Planeswalker — Jace",
            "3",
            "+2: Each player draws a card.",
        );
        let mut game_c = setup_game_with_post_setup(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    blocked_pinger,
                ),
                seed(
                    2,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    jace_c.clone(),
                ),
                seed(
                    3,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    bear,
                ),
                seed(4, BOB, ObjectDestination::Hand, free_murder),
            ],
            vec![],
            20,
            Step::DeclareAttackers,
            |game| {
                let pw = find_card(game, CardId(2));
                game.seed_permanent_counter(pw, CounterKind::Loyalty, RulesInteger::from(3))
            },
        );
        let atk_c = find_card(&game_c, CardId(1));
        let pw_c = find_card(&game_c, CardId(2));
        let blocker_c = find_card(&game_c, CardId(3));
        let murder_c = find_card(&game_c, CardId(4));
        let dec_c = game_c.pending_decision().expect("DeclareAttackers pending");
        game_c = advance(
            &game_c,
            ALICE,
            GameCommand::Reply {
                decision: dec_c.id(),
                choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                    attacker: atk_c,
                    defender: BOB,
                    defending_planeswalker: Some(pw_c),
                }]),
            },
        );
        // Pass through DeclareAttackers priority to DeclareBlockers.
        game_c = pass_priority(&game_c);
        game_c = pass_priority(&game_c);
        let dec_blk = game_c.pending_decision().expect("DeclareBlockers pending");
        game_c = advance(
            &game_c,
            BOB,
            GameCommand::Reply {
                decision: dec_blk.id(),
                choice: DecisionReply::DeclareBlockers(vec![
                    spellwake_engine::combat::BlockDeclaration {
                        blocker: blocker_c,
                        attacker: atk_c,
                    },
                ]),
            },
        );
        // Alice passes priority; Bob kills the attacker with Zero-Mana Removal while BecomesBlocked is on stack.
        game_c = pass_priority(&game_c);
        game_c = advance(
            &game_c,
            BOB,
            GameCommand::CastPaid {
                spell: murder_c,
                target: TargetRef::Object(atk_c),
                payment: spend(&[]),
            },
        );
        resolve_stack_with_auto_choices(&mut game_c, true, 16);
        assert_eq!(
            life_of(&game_c, BOB),
            RulesInteger::from(20),
            "Departed BecomesBlocked attacker must NOT damage Bob when it was attacking Jace"
        );
        assert_eq!(
            game_c
                .execution()
                .permanent_counter_count(pw_c, CounterKind::Loyalty),
            RulesInteger::from(1),
            "Departed BecomesBlocked attacker must still hit Jace (3 -> 1 loyalty) using last_known_attacked_target"
        );

        // Case D: Redirected attacker that subsequently dies before its attack trigger resolves
        // (CR 508.7a / 608.2h). Alice attacks Bob directly; Bob redirects the attacker to Carol's
        // Jace and then kills the attacker with Murder. The trigger must hit Carol's Jace (3 -> 1),
        // NOT fall back to Bob!
        let mut redirect_spell = compile_custom(
            &vocab,
            "Combat Redirect",
            Some("{U}"),
            "Instant",
            "Destroy target creature.",
            None,
            None,
        );
        if let ProgramKind::Spell(ref mut def) = redirect_spell.kind {
            def.body = ExecutableBody::new(
                BodyTarget::filtered_permanent(ObjectFilter::creature().attacking()),
                vec![Instruction::MutateObject(Box::new(
                    spellwake_engine::toolbox::MutateObjectSpec::all(
                        spellwake_engine::toolbox::ObjectQuery::Targets,
                        ObjectMutation::Combat(
                            spellwake_engine::toolbox::ObjectCombatOp::ReselectAttackDefender,
                        ),
                    ),
                ))],
            );
        }
        redirect_spell
            .validate(&vocab)
            .expect("valid redirect_spell");
        let mut game_d = setup_multiplayer_game(
            vocab.clone(),
            vec![ALICE, BOB, CAROL],
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    attacker_prog.clone(),
                ),
                seed(
                    2,
                    CAROL,
                    ObjectDestination::Battlefield { controller: CAROL },
                    jace_c.clone(),
                ),
                seed(3, BOB, ObjectDestination::Hand, redirect_spell),
                seed(4, BOB, ObjectDestination::Hand, murder.clone()),
            ],
            vec![(BOB, vec![(ManaType::Blue, 1), (ManaType::Black, 3)])],
            20,
            Step::DeclareAttackers,
            |game| {
                let pw = find_card(game, CardId(2));
                game.seed_permanent_counter(pw, CounterKind::Loyalty, RulesInteger::from(3))
            },
        );
        let atk_d = find_card(&game_d, CardId(1));
        let pw_d = find_card(&game_d, CardId(2));
        let redirect_d = find_card(&game_d, CardId(3));
        let murder_d = find_card(&game_d, CardId(4));
        let dec_d = game_d.pending_decision().expect("DeclareAttackers pending");
        game_d = advance(
            &game_d,
            ALICE,
            GameCommand::Reply {
                decision: dec_d.id(),
                choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                    attacker: atk_d,
                    defender: BOB,
                    defending_planeswalker: None,
                }]),
            },
        );
        // Alice passes priority; Bob casts Combat Redirect targeting atk_d.
        game_d = pass_priority(&game_d);
        game_d = advance(
            &game_d,
            BOB,
            GameCommand::CastPaid {
                spell: redirect_d,
                target: TargetRef::Object(atk_d),
                payment: spend(&[(ManaType::Blue, 1)]),
            },
        );
        // All 3 players pass priority so Combat Redirect resolves and asks for new defender.
        game_d = pass_priority(&game_d);
        game_d = pass_priority(&game_d);
        game_d = pass_priority(&game_d);
        let reselect_dec = game_d
            .pending_decision()
            .expect("ReselectAttackDefender pending");
        assert!(
            matches!(reselect_dec.frame(), RuleFrame::ReselectAttackDefender(_)),
            "Expected ReselectAttackDefender frame, got {:?}",
            reselect_dec.frame()
        );
        game_d = advance(
            &game_d,
            BOB,
            GameCommand::Reply {
                decision: reselect_dec.id(),
                choice: DecisionReply::ReselectAttackDefender(Some(TargetRef::Object(pw_d))),
            },
        );
        // Now Alice passes priority and Bob kills the redirected attacker with Murder!
        game_d = pass_priority(&game_d);
        game_d = advance(
            &game_d,
            BOB,
            GameCommand::CastPaid {
                spell: murder_d,
                target: TargetRef::Object(atk_d),
                payment: spend(&[(ManaType::Black, 3)]),
            },
        );
        resolve_stack_with_auto_choices(&mut game_d, true, 24);
        assert_eq!(
            life_of(&game_d, BOB),
            RulesInteger::from(20),
            "Redirected-then-died attacker must NOT fall back to original defender Bob (CR 508.7a / 608.2h)"
        );
        assert_eq!(
            life_of(&game_d, CAROL),
            RulesInteger::from(20),
            "Redirected-then-died attacker targeting Carol's Jace must NOT damage Carol directly"
        );
        assert_eq!(
            game_d
                .execution()
                .permanent_counter_count(pw_d, CounterKind::Loyalty),
            RulesInteger::from(1),
            "Redirected-then-died attacker must hit redirected planeswalker Jace (3 -> 1 loyalty)"
        );

        // Case E (CR 506.4 / 608.2h): Attacker remains on the battlefield but is explicitly
        // removed from combat before its attack trigger resolves. Because it is still on the
        // battlefield and no longer attacking anything, it must deal 0 damage (NOT reuse LKI!).
        let mut remove_combat_spell = compile_custom(
            &vocab,
            "Combat Retreat",
            Some("{W}"),
            "Instant",
            "Destroy target creature.",
            None,
            None,
        );
        if let ProgramKind::Spell(ref mut def) = remove_combat_spell.kind {
            def.body = ExecutableBody::new(
                BodyTarget::filtered_permanent(ObjectFilter::creature().attacking()),
                vec![Instruction::MutateObject(Box::new(
                    spellwake_engine::toolbox::MutateObjectSpec::all(
                        spellwake_engine::toolbox::ObjectQuery::Targets,
                        ObjectMutation::Combat(
                            spellwake_engine::toolbox::ObjectCombatOp::RemoveFromCombat,
                        ),
                    ),
                ))],
            );
        }
        remove_combat_spell
            .validate(&vocab)
            .expect("valid remove_combat_spell");
        let mut game_e = setup_game_with_post_setup(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    attacker_prog.clone(),
                ),
                seed(
                    2,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    jace_c.clone(),
                ),
                seed(3, BOB, ObjectDestination::Hand, remove_combat_spell.clone()),
            ],
            vec![(BOB, vec![(ManaType::White, 1)])],
            20,
            Step::DeclareAttackers,
            |game| {
                let pw = find_card(game, CardId(2));
                game.seed_permanent_counter(pw, CounterKind::Loyalty, RulesInteger::from(3))
            },
        );
        let atk_e = find_card(&game_e, CardId(1));
        let pw_e = find_card(&game_e, CardId(2));
        let retreat_e = find_card(&game_e, CardId(3));
        let dec_e = game_e.pending_decision().expect("DeclareAttackers pending");
        game_e = advance(
            &game_e,
            ALICE,
            GameCommand::Reply {
                decision: dec_e.id(),
                choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                    attacker: atk_e,
                    defender: BOB,
                    defending_planeswalker: Some(pw_e),
                }]),
            },
        );
        game_e = pass_priority(&game_e);
        game_e = advance(
            &game_e,
            BOB,
            GameCommand::CastPaid {
                spell: retreat_e,
                target: TargetRef::Object(atk_e),
                payment: spend(&[(ManaType::White, 1)]),
            },
        );
        resolve_stack_with_auto_choices(&mut game_e, true, 16);
        assert_eq!(
            life_of(&game_e, BOB),
            RulesInteger::from(20),
            "Attacker removed from combat on battlefield must NOT damage Bob (CR 506.4 / 608.2h)"
        );
        assert_eq!(
            game_e
                .execution()
                .permanent_counter_count(pw_e, CounterKind::Loyalty),
            RulesInteger::from(3),
            "Attacker removed from combat on battlefield must NOT damage Jace (CR 506.4 / 608.2h)"
        );

        // Case F (CR 506.4 / 608.2h): Remove attacker from combat AND THEN destroy it with Murder
        // before its attack trigger resolves. Its last battlefield state was already non-attacking,
        // so subsequent departure must NOT resurrect stale attacking recipient information!
        let mut game_f = setup_game_with_post_setup(
            vocab,
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    attacker_prog,
                ),
                seed(
                    2,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    jace_c,
                ),
                seed(3, BOB, ObjectDestination::Hand, remove_combat_spell),
                seed(4, BOB, ObjectDestination::Hand, murder),
            ],
            vec![(BOB, vec![(ManaType::White, 1), (ManaType::Black, 3)])],
            20,
            Step::DeclareAttackers,
            |game| {
                let pw = find_card(game, CardId(2));
                game.seed_permanent_counter(pw, CounterKind::Loyalty, RulesInteger::from(3))
            },
        );
        let atk_f = find_card(&game_f, CardId(1));
        let pw_f = find_card(&game_f, CardId(2));
        let retreat_f = find_card(&game_f, CardId(3));
        let murder_f = find_card(&game_f, CardId(4));
        let dec_f = game_f.pending_decision().expect("DeclareAttackers pending");
        game_f = advance(
            &game_f,
            ALICE,
            GameCommand::Reply {
                decision: dec_f.id(),
                choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                    attacker: atk_f,
                    defender: BOB,
                    defending_planeswalker: Some(pw_f),
                }]),
            },
        );
        // Bob removes atk_f from combat, lets Combat Retreat resolve, then kills atk_f with Murder!
        game_f = pass_priority(&game_f);
        game_f = advance(
            &game_f,
            BOB,
            GameCommand::CastPaid {
                spell: retreat_f,
                target: TargetRef::Object(atk_f),
                payment: spend(&[(ManaType::White, 1)]),
            },
        );
        game_f = pass_priority(&game_f);
        game_f = pass_priority(&game_f);
        // Combat Retreat resolved; attack trigger is still on stack. Now Bob destroys atk_f!
        game_f = pass_priority(&game_f);
        game_f = advance(
            &game_f,
            BOB,
            GameCommand::CastPaid {
                spell: murder_f,
                target: TargetRef::Object(atk_f),
                payment: spend(&[(ManaType::Black, 3)]),
            },
        );
        resolve_stack_with_auto_choices(&mut game_f, true, 16);
        assert_eq!(
            life_of(&game_f, BOB),
            RulesInteger::from(20),
            "Removed-from-combat-then-destroyed attacker must NOT damage Bob (CR 506.4 / 608.2h)"
        );
        assert_eq!(
            game_f
                .execution()
                .permanent_counter_count(pw_f, CounterKind::Loyalty),
            RulesInteger::from(3),
            "Removed-from-combat-then-destroyed attacker must NOT resurrect stale Jace target (CR 506.4 / 608.2h)"
        );
    });
}

#[test]
fn s3_compound_ward_cost_enforces_cr_118_3_all_or_nothing() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let ward_mana_discard = compile_custom(
            &vocab,
            "Mana Discard Warder",
            Some("{2}{U}"),
            "Creature — Illusion",
            "Ward—{2}, Discard a card.",
            Some("3"),
            Some("3"),
        );
        let ward_life_discard = compile_custom(
            &vocab,
            "Life Discard Warder",
            Some("{2}{B}"),
            "Creature — Horror",
            "Ward—Pay 2 life, Discard a card.",
            Some("3"),
            Some("3"),
        );
        let shock = compile_custom(
            &vocab,
            "Shock",
            Some("{R}"),
            "Instant",
            "Shock deals 2 damage to any target.",
            None,
            None,
        );
        let bear = compile_custom(
            &vocab,
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            Some("2"),
            Some("2"),
        );

        // Case A: Ward—{2}, Discard a card; Alice has {R} + {2} floating mana and 0 other cards in hand.
        // Under CR 118.3, Alice cannot discard a card, so Ward must NOT offer Take or consume {2} mana,
        // and Shock must be countered!
        let mut game_a = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    ward_mana_discard.clone(),
                ),
                seed(2, ALICE, ObjectDestination::Hand, shock.clone()),
            ],
            vec![(ALICE, vec![(ManaType::Red, 1), (ManaType::Colourless, 2)])],
            20,
            Step::PrecombatMain,
        );
        let warder_a = find_card(&game_a, CardId(1));
        let shock_a = find_card(&game_a, CardId(2));
        game_a = advance(
            &game_a,
            ALICE,
            GameCommand::CastPaid {
                spell: shock_a,
                target: TargetRef::Object(warder_a),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        // Pass priority so Ward trigger resolves; because Alice has 0 cards in hand, Ward skips
        // Take without prompting for {2} mana and counters Shock.
        let mut saw_optional_take_a = false;
        for _ in 0..8 {
            if let Some(dec) = game_a.pending_decision() {
                if let spellwake_engine::game::RuleFrame::OptionalEffect(opt) = dec.frame() {
                    if opt.options().contains(&OptionalEffectChoice::Take) {
                        saw_optional_take_a = true;
                    }
                    game_a = advance(
                        &game_a,
                        ALICE,
                        GameCommand::Reply {
                            decision: dec.id(),
                            choice: DecisionReply::OptionalEffect(OptionalEffectChoice::Decline),
                        },
                    );
                    continue;
                }
                panic!(
                    "Unexpected pending decision during unpayable Ward: {:?}",
                    dec.frame()
                );
            }
            if game_a.execution().window().entries().is_empty() {
                break;
            }
            let actor = priority_holder(&game_a).expect("priority holder");
            game_a = advance(&game_a, actor, GameCommand::Pass);
        }
        assert!(
            !saw_optional_take_a,
            "Ward—{{2}}, Discard a card must NOT offer Take when opponent has 0 cards in hand (CR 118.3)"
        );
        let floating_c_after = game_a.execution().mana(ALICE, ManaType::Colourless);
        assert_eq!(
            floating_c_after,
            RulesInteger::from(2),
            "Unpayable Ward—{{2}}, Discard a card must NOT consume Alice's floating {{2}} mana"
        );
        assert_eq!(
            game_a
                .execution()
                .battlefield_marked_damage(warder_a)
                .unwrap_or_else(|| RulesInteger::from(0)),
            RulesInteger::from(0),
            "Shock must have been countered by Ward when opponent could not discard"
        );

        // Case B: Ward—{2}, Discard a card; Alice has {R} + {2} floating mana AND 1 card in hand.
        // Alice takes Ward, pays {2}, discards the card -> Shock resolves and deals 2 damage!
        let mut game_b = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    ward_mana_discard,
                ),
                seed(2, ALICE, ObjectDestination::Hand, shock.clone()),
                seed(3, ALICE, ObjectDestination::Hand, bear.clone()),
                seed(4, ALICE, ObjectDestination::Hand, bear.clone()),
            ],
            vec![(ALICE, vec![(ManaType::Red, 1), (ManaType::Colourless, 2)])],
            20,
            Step::PrecombatMain,
        );
        let warder_b = find_card(&game_b, CardId(1));
        let shock_b = find_card(&game_b, CardId(2));
        let bear_b = find_card(&game_b, CardId(3));
        game_b = advance(
            &game_b,
            ALICE,
            GameCommand::CastPaid {
                spell: shock_b,
                target: TargetRef::Object(warder_b),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        let mut paid_mana_b = false;
        let mut discarded_b = false;
        for _ in 0..16 {
            if let Some(dec) = game_b.pending_decision() {
                match dec.frame() {
                    spellwake_engine::game::RuleFrame::OptionalEffect(opt) => {
                        assert!(
                            opt.options().contains(&OptionalEffectChoice::Take),
                            "Payable Ward—{{2}}, Discard must offer Take"
                        );
                        game_b = advance(
                            &game_b,
                            ALICE,
                            GameCommand::Reply {
                                decision: dec.id(),
                                choice: DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
                            },
                        );
                    }
                    spellwake_engine::game::RuleFrame::ResolutionPayment(_) => {
                        paid_mana_b = true;
                        game_b = advance(
                            &game_b,
                            ALICE,
                            GameCommand::Reply {
                                decision: dec.id(),
                                choice: DecisionReply::ResolutionPayment(
                                    spellwake_engine::effects::ResolutionPaymentReply::Pay(spend(
                                        &[(ManaType::Colourless, 2)],
                                    )),
                                ),
                            },
                        );
                    }
                    spellwake_engine::game::RuleFrame::PromptChoice(pframe) => {
                        if let spellwake_engine::toolbox::ResolvedPromptDomain::Objects {
                            candidates,
                            ..
                        } = &pframe.domain
                        {
                            assert!(candidates.contains(&bear_b));
                            discarded_b = true;
                            game_b = advance(
                                &game_b,
                                ALICE,
                                GameCommand::Reply {
                                    decision: dec.id(),
                                    choice: DecisionReply::PromptChoice(
                                        spellwake_engine::toolbox::PromptChoiceReply::Objects(
                                            vec![bear_b],
                                        ),
                                    ),
                                },
                            );
                        } else {
                            panic!("unexpected prompt domain: {:?}", pframe.domain);
                        }
                    }
                    other => panic!("unexpected frame in Case B: {other:?}"),
                }
                continue;
            }
            if game_b.execution().window().entries().is_empty() {
                break;
            }
            let actor = priority_holder(&game_b).expect("priority holder");
            game_b = advance(&game_b, actor, GameCommand::Pass);
        }
        assert!(
            paid_mana_b && discarded_b,
            "Alice must pay both {{2}} and discard a card (paid_mana={paid_mana_b}, discarded={discarded_b})"
        );
        assert_eq!(hand_count(&game_b, ALICE), 1);
        assert_eq!(
            game_b
                .execution()
                .battlefield_marked_damage(warder_b)
                .unwrap_or_else(|| RulesInteger::from(0)),
            RulesInteger::from(2),
            "Shock must resolve and deal 2 damage after paying compound Ward cost"
        );

        // Case C: Ward—Pay 2 life, Discard a card; Alice has 1 life and 1 card in hand.
        // Because Alice cannot pay 2 life, Ward must NOT offer Take, Alice keeps her card in hand
        // and stays at 1 life, and Shock is countered (CR 118.3).
        let mut game_c = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    ward_life_discard,
                ),
                seed(2, ALICE, ObjectDestination::Hand, shock.clone()),
                seed(3, ALICE, ObjectDestination::Hand, bear.clone()),
            ],
            vec![(ALICE, vec![(ManaType::Red, 1)])],
            1,
            Step::PrecombatMain,
        );
        let warder_c = find_card(&game_c, CardId(1));
        let shock_c = find_card(&game_c, CardId(2));
        game_c = advance(
            &game_c,
            ALICE,
            GameCommand::CastPaid {
                spell: shock_c,
                target: TargetRef::Object(warder_c),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        let mut saw_optional_take_c = false;
        for _ in 0..8 {
            if let Some(dec) = game_c.pending_decision() {
                if let spellwake_engine::game::RuleFrame::OptionalEffect(opt) = dec.frame() {
                    if opt.options().contains(&OptionalEffectChoice::Take) {
                        saw_optional_take_c = true;
                    }
                    game_c = advance(
                        &game_c,
                        ALICE,
                        GameCommand::Reply {
                            decision: dec.id(),
                            choice: DecisionReply::OptionalEffect(OptionalEffectChoice::Decline),
                        },
                    );
                    continue;
                }
                panic!(
                    "Unexpected decision during unpayable life+discard Ward: {:?}",
                    dec.frame()
                );
            }
            if game_c.execution().window().entries().is_empty() {
                break;
            }
            let actor = priority_holder(&game_c).expect("priority holder");
            game_c = advance(&game_c, actor, GameCommand::Pass);
        }
        assert!(
            !saw_optional_take_c,
            "Ward—Pay 2 life, Discard must NOT offer Take at 1 life (CR 118.3)"
        );
        assert_eq!(life_of(&game_c, ALICE), RulesInteger::from(1));
        assert_eq!(
            hand_count(&game_c, ALICE),
            1,
            "Alice must NOT discard a card when compound Ward life cost was unpayable"
        );
        assert_eq!(
            game_c
                .execution()
                .battlefield_marked_damage(warder_c)
                .unwrap_or_else(|| RulesInteger::from(0)),
            RulesInteger::from(0),
            "Shock must be countered when compound Ward cost was unpayable"
        );

        // Case D: Overlapping non-life compound cost `Ward—Discard a card, Discard a card` when
        // Alice has only 1 other card in hand. Under CR 118.3 / 608.2d, both discards cannot be
        // paid simultaneously, so Take must NOT be offered, Alice keeps her card, and Shock is countered.
        let ward_double_discard = compile_custom(
            &vocab,
            "Double Discard Warder",
            Some("{2}{B}"),
            "Creature — Specter",
            "Ward—Discard a card, Discard a card.",
            Some("3"),
            Some("3"),
        );
        let mut game_d = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    ward_double_discard,
                ),
                seed(2, ALICE, ObjectDestination::Hand, shock.clone()),
                seed(3, ALICE, ObjectDestination::Hand, bear.clone()),
            ],
            vec![(ALICE, vec![(ManaType::Red, 1)])],
            20,
            Step::PrecombatMain,
        );
        let warder_d = find_card(&game_d, CardId(1));
        let shock_d = find_card(&game_d, CardId(2));
        game_d = advance(
            &game_d,
            ALICE,
            GameCommand::CastPaid {
                spell: shock_d,
                target: TargetRef::Object(warder_d),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        let mut saw_optional_take_d = false;
        for _ in 0..8 {
            if let Some(dec) = game_d.pending_decision() {
                if let spellwake_engine::game::RuleFrame::OptionalEffect(opt) = dec.frame() {
                    if opt.options().contains(&OptionalEffectChoice::Take) {
                        saw_optional_take_d = true;
                    }
                    game_d = advance(
                        &game_d,
                        ALICE,
                        GameCommand::Reply {
                            decision: dec.id(),
                            choice: DecisionReply::OptionalEffect(OptionalEffectChoice::Decline),
                        },
                    );
                    continue;
                }
                panic!(
                    "Unexpected decision during unpayable double-discard Ward: {:?}",
                    dec.frame()
                );
            }
            if game_d.execution().window().entries().is_empty() {
                break;
            }
            let actor = priority_holder(&game_d).expect("priority holder");
            game_d = advance(&game_d, actor, GameCommand::Pass);
        }
        assert!(
            !saw_optional_take_d,
            "Ward—Discard a card, Discard a card must NOT offer Take with only 1 card in hand (CR 118.3)"
        );
        assert_eq!(
            hand_count(&game_d, ALICE),
            1,
            "Alice must NOT lose her single hand card to a partially paid double-discard Ward"
        );
        assert_eq!(
            game_d
                .execution()
                .battlefield_marked_damage(warder_d)
                .unwrap_or_else(|| RulesInteger::from(0)),
            RulesInteger::from(0),
            "Shock must be countered when double-discard Ward was unpayable"
        );

        // Case E: Filtered discard compound cost `Ward—{2}, Discard a land card` when Alice has
        // {2} floating and 1 nonland creature card in hand. Take must NOT be offered and {2} must
        // NOT be consumed.
        let ward_mana_land_discard = compile_custom(
            &vocab,
            "Land Discard Warder",
            Some("{2}{G}"),
            "Creature — Elemental",
            "Ward—{2}, Discard a land card.",
            Some("3"),
            Some("3"),
        );
        let mut game_e = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    ward_mana_land_discard,
                ),
                seed(2, ALICE, ObjectDestination::Hand, shock.clone()),
                seed(3, ALICE, ObjectDestination::Hand, bear.clone()),
            ],
            vec![(ALICE, vec![(ManaType::Red, 1), (ManaType::Colourless, 2)])],
            20,
            Step::PrecombatMain,
        );
        let warder_e = find_card(&game_e, CardId(1));
        let shock_e = find_card(&game_e, CardId(2));
        game_e = advance(
            &game_e,
            ALICE,
            GameCommand::CastPaid {
                spell: shock_e,
                target: TargetRef::Object(warder_e),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        let mut saw_optional_take_e = false;
        for _ in 0..8 {
            if let Some(dec) = game_e.pending_decision() {
                if let spellwake_engine::game::RuleFrame::OptionalEffect(opt) = dec.frame() {
                    if opt.options().contains(&OptionalEffectChoice::Take) {
                        saw_optional_take_e = true;
                    }
                    game_e = advance(
                        &game_e,
                        ALICE,
                        GameCommand::Reply {
                            decision: dec.id(),
                            choice: DecisionReply::OptionalEffect(OptionalEffectChoice::Decline),
                        },
                    );
                    continue;
                }
                panic!(
                    "Unexpected decision during unpayable filtered-discard Ward: {:?}",
                    dec.frame()
                );
            }
            if game_e.execution().window().entries().is_empty() {
                break;
            }
            let actor = priority_holder(&game_e).expect("priority holder");
            game_e = advance(&game_e, actor, GameCommand::Pass);
        }
        assert!(
            !saw_optional_take_e,
            "Ward—{{2}}, Discard a land card must NOT offer Take when hand only holds a nonland creature (CR 118.3)"
        );
        assert_eq!(
            game_e.execution().mana(ALICE, ManaType::Colourless),
            RulesInteger::from(2),
            "Unpayable filtered-discard Ward must NOT spend Alice's floating {{2}} mana"
        );
        assert_eq!(hand_count(&game_e, ALICE), 1);
        assert_eq!(
            game_e
                .execution()
                .battlefield_marked_damage(warder_e)
                .unwrap_or_else(|| RulesInteger::from(0)),
            RulesInteger::from(0),
            "Shock must be countered when filtered-discard Ward was unpayable"
        );

        // Case F: MutateObject compound cost `Ward—{2}, Tap an untapped creature you control` when
        // Alice has {2} floating and 0 untapped creatures. Take must NOT be offered and {2} must
        // NOT be consumed.
        let ward_mana_tap = compile_custom(
            &vocab,
            "Tap Cost Warder",
            Some("{2}{W}"),
            "Creature — Knight",
            "Ward—{2}, Tap an untapped creature you control.",
            Some("3"),
            Some("3"),
        );
        let mut game_f = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    ward_mana_tap,
                ),
                seed(2, ALICE, ObjectDestination::Hand, shock.clone()),
            ],
            vec![(ALICE, vec![(ManaType::Red, 1), (ManaType::Colourless, 2)])],
            20,
            Step::PrecombatMain,
        );
        let warder_f = find_card(&game_f, CardId(1));
        let shock_f = find_card(&game_f, CardId(2));
        game_f = advance(
            &game_f,
            ALICE,
            GameCommand::CastPaid {
                spell: shock_f,
                target: TargetRef::Object(warder_f),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        let mut saw_optional_take_f = false;
        for _ in 0..8 {
            if let Some(dec) = game_f.pending_decision() {
                if let spellwake_engine::game::RuleFrame::OptionalEffect(opt) = dec.frame() {
                    if opt.options().contains(&OptionalEffectChoice::Take) {
                        saw_optional_take_f = true;
                    }
                    game_f = advance(
                        &game_f,
                        ALICE,
                        GameCommand::Reply {
                            decision: dec.id(),
                            choice: DecisionReply::OptionalEffect(OptionalEffectChoice::Decline),
                        },
                    );
                    continue;
                }
                panic!(
                    "Unexpected decision during unpayable tap-cost Ward: {:?}",
                    dec.frame()
                );
            }
            if game_f.execution().window().entries().is_empty() {
                break;
            }
            let actor = priority_holder(&game_f).expect("priority holder");
            game_f = advance(&game_f, actor, GameCommand::Pass);
        }
        assert!(
            !saw_optional_take_f,
            "Ward—{{2}}, Tap an untapped creature must NOT offer Take with 0 untapped creatures (CR 118.3 / 702.21a)"
        );
        assert_eq!(
            game_f.execution().mana(ALICE, ManaType::Colourless),
            RulesInteger::from(2),
            "Unpayable tap-cost Ward must NOT spend Alice's floating {{2}} mana"
        );
        assert_eq!(
            game_f
                .execution()
                .battlefield_marked_damage(warder_f)
                .unwrap_or_else(|| RulesInteger::from(0)),
            RulesInteger::from(0),
            "Shock must be countered when tap-cost Ward was unpayable"
        );

        // Case G (CR 118.3 / 608.2d / 702.21a): Filtered compound discard
        // `Ward—Discard a card, Discard a land card` when Alice holds {Forest, Bear}.
        // Step 1 must NOT allow picking Forest (which would strand Step 2); it must restrict
        // Step 1 to Bear so both discards complete cleanly and Shock resolves!
        let forest = compile_custom(
            &vocab,
            "Forest",
            None,
            "Basic Land — Forest",
            "{T}: Add {G}.",
            None,
            None,
        );
        let ward_card_then_land = compile_custom(
            &vocab,
            "Card Then Land Warder",
            Some("{2}{G}"),
            "Creature — Elemental",
            "Ward—Discard a card, Discard a land card.",
            Some("3"),
            Some("3"),
        );
        let mut game_g = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    ward_card_then_land,
                ),
                seed(2, ALICE, ObjectDestination::Hand, shock.clone()),
                seed(3, ALICE, ObjectDestination::Hand, forest),
                seed(4, ALICE, ObjectDestination::Hand, bear.clone()),
            ],
            vec![(ALICE, vec![(ManaType::Red, 1)])],
            20,
            Step::PrecombatMain,
        );
        let warder_g = find_card(&game_g, CardId(1));
        let shock_g = find_card(&game_g, CardId(2));
        let forest_g = find_card(&game_g, CardId(3));
        let bear_g = find_card(&game_g, CardId(4));
        game_g = advance(
            &game_g,
            ALICE,
            GameCommand::CastPaid {
                spell: shock_g,
                target: TargetRef::Object(warder_g),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        for _ in 0..12 {
            if let Some(dec) = game_g.pending_decision() {
                match dec.frame() {
                    RuleFrame::OptionalEffect(opt) => {
                        assert!(
                            opt.options().contains(&OptionalEffectChoice::Take),
                            "Payable Ward—Discard a card, Discard a land card must offer Take"
                        );
                        game_g = advance(
                            &game_g,
                            ALICE,
                            GameCommand::Reply {
                                decision: dec.id(),
                                choice: DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
                            },
                        );
                    }
                    RuleFrame::PromptChoice(pframe) => {
                        let ResolvedPromptDomain::Objects { candidates, .. } = &pframe.domain
                        else {
                            panic!("unexpected prompt domain in Case G: {:?}", pframe.domain);
                        };
                        assert!(
                            !candidates.contains(&forest_g),
                            "Step 1 of `Discard a card, Discard a land card` must NOT allow discarding the only land"
                        );
                        game_g = advance(
                            &game_g,
                            ALICE,
                            GameCommand::Reply {
                                decision: dec.id(),
                                choice: DecisionReply::PromptChoice(PromptChoiceReply::Objects(
                                    vec![bear_g],
                                )),
                            },
                        );
                    }
                    other => panic!("unexpected frame in Case G: {other:?}"),
                }
                continue;
            }
            if game_g.execution().window().entries().is_empty() {
                break;
            }
            let actor = priority_holder(&game_g).expect("priority holder");
            game_g = advance(&game_g, actor, GameCommand::Pass);
        }
        assert_eq!(hand_count(&game_g, ALICE), 0);
        assert_eq!(
            game_g
                .execution()
                .battlefield_marked_damage(warder_g)
                .unwrap_or_else(|| RulesInteger::from(0)),
            RulesInteger::from(2),
            "Shock must resolve after non-stranding filtered compound discard"
        );

        // Case H (CR 118.3 / 701.59a-b): Indivisible Collect Evidence cards.
        // `Ward—Collect evidence 3, Collect evidence 3` with a SINGLE MV-6 card in graveyard.
        // One MV-6 card cannot be split across two Collect Evidence payments -> Take NOT offered!
        let dreadmaw = compile_custom(
            &vocab,
            "Colossal Dreadmaw",
            Some("{4}{G}{G}"),
            "Creature — Dinosaur",
            "Trample",
            Some("6"),
            Some("6"),
        );
        let ward_double_evidence = compile_custom(
            &vocab,
            "Double Evidence Warder",
            Some("{2}{U}"),
            "Creature — Detective",
            "Ward—Collect evidence 3, Collect evidence 3.",
            Some("3"),
            Some("3"),
        );
        let mut game_h = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    ward_double_evidence,
                ),
                seed(2, ALICE, ObjectDestination::Hand, shock.clone()),
                seed(3, ALICE, ObjectDestination::Graveyard, dreadmaw),
            ],
            vec![(ALICE, vec![(ManaType::Red, 1)])],
            20,
            Step::PrecombatMain,
        );
        let warder_h = find_card(&game_h, CardId(1));
        let shock_h = find_card(&game_h, CardId(2));
        game_h = advance(
            &game_h,
            ALICE,
            GameCommand::CastPaid {
                spell: shock_h,
                target: TargetRef::Object(warder_h),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        let mut saw_optional_take_h = false;
        for _ in 0..8 {
            if let Some(dec) = game_h.pending_decision() {
                if let RuleFrame::OptionalEffect(opt) = dec.frame() {
                    if opt.options().contains(&OptionalEffectChoice::Take) {
                        saw_optional_take_h = true;
                    }
                    game_h = advance(
                        &game_h,
                        ALICE,
                        GameCommand::Reply {
                            decision: dec.id(),
                            choice: DecisionReply::OptionalEffect(OptionalEffectChoice::Decline),
                        },
                    );
                    continue;
                }
                panic!(
                    "Unexpected decision during unpayable double Collect Evidence Ward: {:?}",
                    dec.frame()
                );
            }
            if game_h.execution().window().entries().is_empty() {
                break;
            }
            let actor = priority_holder(&game_h).expect("priority holder");
            game_h = advance(&game_h, actor, GameCommand::Pass);
        }
        assert!(
            !saw_optional_take_h,
            "Ward—Collect evidence 3, Collect evidence 3 must NOT offer Take with a single MV-6 card (CR 118.3 / 701.59)"
        );
        assert_eq!(exile_count(&game_h, ALICE), 0);
        assert_eq!(
            game_h
                .execution()
                .battlefield_marked_damage(warder_h)
                .unwrap_or_else(|| RulesInteger::from(0)),
            RulesInteger::from(0),
            "Shock must be countered when double Collect Evidence cannot partition indivisible graveyard cards"
        );

        // Case I (CR 118.3 / 608.2d): Exact counter-removal cost.
        // `Ward—{2}, Remove two +1/+1 counters from a creature you control` when Alice's creature
        // has only 1 +1/+1 counter. Must NOT offer Take, spend {2}, or remove the 1 counter!
        let ward_two_counters = compile_custom(
            &vocab,
            "Counter Cost Warder",
            Some("{2}{B}"),
            "Creature — Vampire",
            "Ward—{2}, Remove two +1/+1 counters from a creature you control.",
            Some("3"),
            Some("3"),
        );
        let mut game_i = setup_game_with_post_setup(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    ward_two_counters,
                ),
                seed(2, ALICE, ObjectDestination::Hand, shock.clone()),
                seed(
                    3,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
            ],
            vec![(ALICE, vec![(ManaType::Red, 1), (ManaType::Colourless, 2)])],
            20,
            Step::PrecombatMain,
            |game| {
                let b = find_card(game, CardId(3));
                game.seed_permanent_counter(b, CounterKind::PlusOne, RulesInteger::from(1))
            },
        );
        let warder_i = find_card(&game_i, CardId(1));
        let shock_i = find_card(&game_i, CardId(2));
        let bear_i = find_card(&game_i, CardId(3));
        game_i = advance(
            &game_i,
            ALICE,
            GameCommand::CastPaid {
                spell: shock_i,
                target: TargetRef::Object(warder_i),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        let mut saw_optional_take_i = false;
        for _ in 0..8 {
            if let Some(dec) = game_i.pending_decision() {
                if let RuleFrame::OptionalEffect(opt) = dec.frame() {
                    if opt.options().contains(&OptionalEffectChoice::Take) {
                        saw_optional_take_i = true;
                    }
                    game_i = advance(
                        &game_i,
                        ALICE,
                        GameCommand::Reply {
                            decision: dec.id(),
                            choice: DecisionReply::OptionalEffect(OptionalEffectChoice::Decline),
                        },
                    );
                    continue;
                }
                panic!(
                    "Unexpected decision during unpayable counter-removal Ward: {:?}",
                    dec.frame()
                );
            }
            if game_i.execution().window().entries().is_empty() {
                break;
            }
            let actor = priority_holder(&game_i).expect("priority holder");
            game_i = advance(&game_i, actor, GameCommand::Pass);
        }
        assert!(
            !saw_optional_take_i,
            "Ward—{{2}}, Remove two +1/+1 counters must NOT offer Take with only 1 counter (CR 118.3)"
        );
        assert_eq!(
            game_i.execution().mana(ALICE, ManaType::Colourless),
            RulesInteger::from(2),
            "Unpayable counter-removal Ward must NOT spend Alice's floating {{2}} mana"
        );
        assert_eq!(
            game_i
                .execution()
                .permanent_counter_count(bear_i, CounterKind::PlusOne),
            RulesInteger::from(1),
            "Unpayable two-counter Ward must NOT partially remove the 1 counter"
        );
        assert_eq!(
            game_i
                .execution()
                .battlefield_marked_damage(warder_i)
                .unwrap_or_else(|| RulesInteger::from(0)),
            RulesInteger::from(0),
            "Shock must be countered when two-counter Ward was unpayable"
        );

        // Case J (CR 118.3 / 701.9a / 702.21a): Exact random discard cost.
        // `Ward—{2}, Discard two cards at random` when Alice has {2} floating and only 1 card in hand.
        // Must NOT offer Take, spend {2}, or discard the 1 card!
        let ward_random_two = compile_custom(
            &vocab,
            "Random Discard Warder",
            Some("{2}{R}"),
            "Creature — Goblin",
            "Ward—{2}, Discard two cards at random.",
            Some("3"),
            Some("3"),
        );
        let mut game_j = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    ward_random_two,
                ),
                seed(2, ALICE, ObjectDestination::Hand, shock.clone()),
                seed(3, ALICE, ObjectDestination::Hand, bear.clone()),
            ],
            vec![(ALICE, vec![(ManaType::Red, 1), (ManaType::Colourless, 2)])],
            20,
            Step::PrecombatMain,
        );
        let warder_j = find_card(&game_j, CardId(1));
        let shock_j = find_card(&game_j, CardId(2));
        game_j = advance(
            &game_j,
            ALICE,
            GameCommand::CastPaid {
                spell: shock_j,
                target: TargetRef::Object(warder_j),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        let mut saw_optional_take_j = false;
        for _ in 0..8 {
            if let Some(dec) = game_j.pending_decision() {
                if let RuleFrame::OptionalEffect(opt) = dec.frame() {
                    if opt.options().contains(&OptionalEffectChoice::Take) {
                        saw_optional_take_j = true;
                    }
                    game_j = advance(
                        &game_j,
                        ALICE,
                        GameCommand::Reply {
                            decision: dec.id(),
                            choice: DecisionReply::OptionalEffect(OptionalEffectChoice::Decline),
                        },
                    );
                    continue;
                }
                panic!(
                    "Unexpected decision during unpayable random-discard Ward: {:?}",
                    dec.frame()
                );
            }
            if game_j.execution().window().entries().is_empty() {
                break;
            }
            let actor = priority_holder(&game_j).expect("priority holder");
            game_j = advance(&game_j, actor, GameCommand::Pass);
        }
        assert!(
            !saw_optional_take_j,
            "Ward—{{2}}, Discard two cards at random must NOT offer Take with only 1 card in hand (CR 118.3 / 701.9a)"
        );
        assert_eq!(
            game_j.execution().mana(ALICE, ManaType::Colourless),
            RulesInteger::from(2),
            "Unpayable random-discard Ward must NOT spend Alice's floating {{2}} mana"
        );
        assert_eq!(
            hand_count(&game_j, ALICE),
            1,
            "Unpayable random-discard Ward must NOT partially discard the single card"
        );
        assert_eq!(
            game_j
                .execution()
                .battlefield_marked_damage(warder_j)
                .unwrap_or_else(|| RulesInteger::from(0)),
            RulesInteger::from(0),
            "Shock must be countered when two-card random discard Ward was unpayable"
        );

        // Case K (CR 101.2 / 118.3 / 608.2d): Tap-payment prompt excludes permanents that
        // `can't become tapped unless it's being declared as an attacker`.
        let ood_lock = compile_custom(
            &vocab,
            "Ood Lock",
            Some("{0}"),
            "Sorcery",
            "Until your next turn, target creature can't become tapped unless it's being declared as an attacker.",
            None,
            None,
        );
        let ward_tap_two = compile_custom(
            &vocab,
            "Tap Two Warder",
            Some("{2}{W}"),
            "Creature — Knight",
            "Ward—Tap two untapped creatures you control.",
            Some("3"),
            Some("3"),
        );
        // Subcase K1: 2 ordinary Bears + 1 Ood-locked Bear -> prompt MUST exclude the Ood-locked
        // creature (leaving only [Bear1, Bear2], auto-tapping both and keeping Ood-locked untapped!).
        let mut game_k1 = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    ward_tap_two.clone(),
                ),
                seed(2, ALICE, ObjectDestination::Hand, shock.clone()),
                seed(
                    3,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
                seed(
                    4,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
                seed(
                    5,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
                seed(6, ALICE, ObjectDestination::Hand, ood_lock.clone()),
            ],
            vec![(ALICE, vec![(ManaType::Red, 1)])],
            20,
            Step::PrecombatMain,
        );
        let warder_k1 = find_card(&game_k1, CardId(1));
        let shock_k1 = find_card(&game_k1, CardId(2));
        let ood_k1 = find_card(&game_k1, CardId(5));
        let lock_k1 = find_card(&game_k1, CardId(6));
        game_k1 = advance(
            &game_k1,
            ALICE,
            GameCommand::CastPaid {
                spell: lock_k1,
                target: TargetRef::Object(ood_k1),
                payment: spend(&[]),
            },
        );
        resolve_stack_with_auto_choices(&mut game_k1, true, 8);
        game_k1 = advance(
            &game_k1,
            ALICE,
            GameCommand::CastPaid {
                spell: shock_k1,
                target: TargetRef::Object(warder_k1),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        for _ in 0..12 {
            if let Some(dec) = game_k1.pending_decision() {
                match dec.frame() {
                    RuleFrame::OptionalEffect(opt) => {
                        assert!(opt.options().contains(&OptionalEffectChoice::Take));
                        game_k1 = advance(
                            &game_k1,
                            ALICE,
                            GameCommand::Reply {
                                decision: dec.id(),
                                choice: DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
                            },
                        );
                    }
                    RuleFrame::PromptChoice(pframe) => {
                        if let ResolvedPromptDomain::Objects { candidates, .. } = &pframe.domain {
                            assert!(
                                !candidates.contains(&ood_k1),
                                "Tap-payment prompt must exclude cant_become_tapped_except_attacking permanent (CR 101.2 / 118.3)"
                            );
                        }
                        panic!(
                            "With only 2 legally tappable creatures out of 3, Ood-locked Bear must be filtered out so prompt auto-resolves without offering it"
                        );
                    }
                    other => panic!("unexpected frame in Case K1: {other:?}"),
                }
                continue;
            }
            if game_k1.execution().window().entries().is_empty() {
                break;
            }
            let actor = priority_holder(&game_k1).expect("priority holder");
            game_k1 = advance(&game_k1, actor, GameCommand::Pass);
        }
        assert_eq!(
            game_k1
                .execution()
                .window()
                .cards()
                .get(ood_k1)
                .and_then(spellwake_engine::object_identity::GameObject::tapped),
            Some(false),
            "Ood-locked Bear must remain untapped"
        );
        assert_eq!(
            game_k1
                .execution()
                .battlefield_marked_damage(warder_k1)
                .unwrap_or_else(|| RulesInteger::from(0)),
            RulesInteger::from(2),
            "Shock must resolve after tapping the 2 legally tappable Bears"
        );

        // Subcase K2: 1 ordinary Bear + 1 Ood-locked Bear -> only 1 legally tappable creature, so
        // Ward—Tap two untapped creatures must NOT offer Take and Bear must stay untapped!
        let mut game_k2 = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    ward_tap_two,
                ),
                seed(2, ALICE, ObjectDestination::Hand, shock.clone()),
                seed(
                    3,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
                seed(
                    4,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
                seed(5, ALICE, ObjectDestination::Hand, ood_lock),
            ],
            vec![(ALICE, vec![(ManaType::Red, 1)])],
            20,
            Step::PrecombatMain,
        );
        let warder_k2 = find_card(&game_k2, CardId(1));
        let shock_k2 = find_card(&game_k2, CardId(2));
        let bear_k2 = find_card(&game_k2, CardId(3));
        let ood_k2 = find_card(&game_k2, CardId(4));
        let lock_k2 = find_card(&game_k2, CardId(5));
        game_k2 = advance(
            &game_k2,
            ALICE,
            GameCommand::CastPaid {
                spell: lock_k2,
                target: TargetRef::Object(ood_k2),
                payment: spend(&[]),
            },
        );
        resolve_stack_with_auto_choices(&mut game_k2, true, 8);
        game_k2 = advance(
            &game_k2,
            ALICE,
            GameCommand::CastPaid {
                spell: shock_k2,
                target: TargetRef::Object(warder_k2),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        let mut saw_optional_take_k2 = false;
        for _ in 0..8 {
            if let Some(dec) = game_k2.pending_decision() {
                if let RuleFrame::OptionalEffect(opt) = dec.frame() {
                    if opt.options().contains(&OptionalEffectChoice::Take) {
                        saw_optional_take_k2 = true;
                    }
                    game_k2 = advance(
                        &game_k2,
                        ALICE,
                        GameCommand::Reply {
                            decision: dec.id(),
                            choice: DecisionReply::OptionalEffect(OptionalEffectChoice::Decline),
                        },
                    );
                    continue;
                }
                panic!("Unexpected decision in Case K2: {:?}", dec.frame());
            }
            if game_k2.execution().window().entries().is_empty() {
                break;
            }
            let actor = priority_holder(&game_k2).expect("priority holder");
            game_k2 = advance(&game_k2, actor, GameCommand::Pass);
        }
        assert!(
            !saw_optional_take_k2,
            "Ward—Tap two untapped creatures must NOT offer Take when only 1 creature can legally become tapped (CR 101.2 / 118.3)"
        );
        assert_eq!(
            game_k2
                .execution()
                .window()
                .cards()
                .get(bear_k2)
                .and_then(spellwake_engine::object_identity::GameObject::tapped),
            Some(false),
            "Ordinary Bear must stay untapped when two-tap Ward was unpayable"
        );
        assert_eq!(
            game_k2
                .execution()
                .battlefield_marked_damage(warder_k2)
                .unwrap_or_else(|| RulesInteger::from(0)),
            RulesInteger::from(0),
            "Shock must be countered when two-tap Ward was unpayable"
        );

        // Case I2 (CR 118.1 / 118.3 / 608.2d): Singular counter-removal cost MUST NOT pool
        // across multiple permanents. `Ward—{2}, Remove two +1/+1 counters from a creature you
        // control` with TWO creatures carrying ONE +1/+1 counter each -> Take NOT offered!
        let ward_two_counters_2 = compile_custom(
            &vocab,
            "Singular Counter Warder",
            Some("{2}{B}"),
            "Creature — Vampire",
            "Ward—{2}, Remove two +1/+1 counters from a creature you control.",
            Some("3"),
            Some("3"),
        );
        let mut game_i2 = setup_game_with_post_setup(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    ward_two_counters_2,
                ),
                seed(2, ALICE, ObjectDestination::Hand, shock.clone()),
                seed(
                    3,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
                seed(
                    4,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
            ],
            vec![(ALICE, vec![(ManaType::Red, 1), (ManaType::Colourless, 2)])],
            20,
            Step::PrecombatMain,
            |game| {
                let b1 = find_card(game, CardId(3));
                let b2 = find_card(game, CardId(4));
                game.seed_permanent_counter(b1, CounterKind::PlusOne, RulesInteger::from(1))?;
                game.seed_permanent_counter(b2, CounterKind::PlusOne, RulesInteger::from(1))
            },
        );
        let warder_i2 = find_card(&game_i2, CardId(1));
        let shock_i2 = find_card(&game_i2, CardId(2));
        let b1_i2 = find_card(&game_i2, CardId(3));
        let b2_i2 = find_card(&game_i2, CardId(4));
        game_i2 = advance(
            &game_i2,
            ALICE,
            GameCommand::CastPaid {
                spell: shock_i2,
                target: TargetRef::Object(warder_i2),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        let mut saw_optional_take_i2 = false;
        for _ in 0..8 {
            if let Some(dec) = game_i2.pending_decision() {
                if let RuleFrame::OptionalEffect(opt) = dec.frame() {
                    if opt.options().contains(&OptionalEffectChoice::Take) {
                        saw_optional_take_i2 = true;
                    }
                    game_i2 = advance(
                        &game_i2,
                        ALICE,
                        GameCommand::Reply {
                            decision: dec.id(),
                            choice: DecisionReply::OptionalEffect(OptionalEffectChoice::Decline),
                        },
                    );
                    continue;
                }
                panic!("Unexpected decision in Case I2: {:?}", dec.frame());
            }
            if game_i2.execution().window().entries().is_empty() {
                break;
            }
            let actor = priority_holder(&game_i2).expect("priority holder");
            game_i2 = advance(&game_i2, actor, GameCommand::Pass);
        }
        assert!(
            !saw_optional_take_i2,
            "Singular `Remove two +1/+1 counters from a creature you control` must NOT pool 1+1 across two creatures (CR 118.1 / 118.3)"
        );
        assert_eq!(
            game_i2.execution().mana(ALICE, ManaType::Colourless),
            RulesInteger::from(2)
        );
        assert_eq!(
            game_i2
                .execution()
                .permanent_counter_count(b1_i2, CounterKind::PlusOne),
            RulesInteger::from(1)
        );
        assert_eq!(
            game_i2
                .execution()
                .permanent_counter_count(b2_i2, CounterKind::PlusOne),
            RulesInteger::from(1)
        );

        // Case L (CR 118.3 / 608.2d / 701.9b): Multi-card random discard followed by filtered
        // discard (`Ward—Discard two cards at random, Discard a land card`) with {Forest1, Forest2,
        // Bear}. Iterative random selection must NEVER pick both Forests and strand Step 2!
        let forest_l = compile_custom(
            &vocab,
            "Forest",
            None,
            "Basic Land — Forest",
            "{T}: Add {G}.",
            None,
            None,
        );
        let ward_rand2_land = compile_custom(
            &vocab,
            "Random2 Land Warder",
            Some("{2}{R}"),
            "Creature — Devil",
            "Ward—Discard two cards at random, Discard a land card.",
            Some("3"),
            Some("3"),
        );
        let mut game_l = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    ward_rand2_land,
                ),
                seed(2, ALICE, ObjectDestination::Hand, shock.clone()),
                seed(3, ALICE, ObjectDestination::Hand, forest_l.clone()),
                seed(4, ALICE, ObjectDestination::Hand, forest_l),
                seed(5, ALICE, ObjectDestination::Hand, bear.clone()),
            ],
            vec![(ALICE, vec![(ManaType::Red, 1)])],
            20,
            Step::PrecombatMain,
        );
        let warder_l = find_card(&game_l, CardId(1));
        let shock_l = find_card(&game_l, CardId(2));
        game_l = advance(
            &game_l,
            ALICE,
            GameCommand::CastPaid {
                spell: shock_l,
                target: TargetRef::Object(warder_l),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        resolve_stack_with_auto_choices(&mut game_l, true, 16);
        assert_eq!(hand_count(&game_l, ALICE), 0);
        assert_eq!(
            game_l
                .execution()
                .battlefield_marked_damage(warder_l)
                .unwrap_or_else(|| RulesInteger::from(0)),
            RulesInteger::from(2),
            "Iterative safe random multi-discard must preserve a land for Step 2 so Shock resolves (CR 118.3 / 701.9b)"
        );

        // Case M (CR 118.3 / 608.2d / 701.59a-b): Collect evidence + graveyard exile compete for
        // the SAME graveyard card (`Ward—Collect evidence 3, Exile a card from your graveyard` with
        // only ONE MV-3 card in Alice's graveyard) -> Take MUST NOT be offered!
        let mv3_card = compile_custom(
            &vocab,
            "Hill Giant",
            Some("{2}{R}"),
            "Creature — Giant",
            "",
            Some("3"),
            Some("3"),
        );
        let ward_ev_and_exile = compile_custom(
            &vocab,
            "Evidence Exile Warder",
            Some("{2}{B}"),
            "Creature — Detective",
            "Ward—Collect evidence 3, Exile a card from your graveyard.",
            Some("3"),
            Some("3"),
        );
        let mut game_m = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    ward_ev_and_exile,
                ),
                seed(2, ALICE, ObjectDestination::Hand, shock.clone()),
                seed(3, ALICE, ObjectDestination::Graveyard, mv3_card),
            ],
            vec![(ALICE, vec![(ManaType::Red, 1)])],
            20,
            Step::PrecombatMain,
        );
        let warder_m = find_card(&game_m, CardId(1));
        let shock_m = find_card(&game_m, CardId(2));
        game_m = advance(
            &game_m,
            ALICE,
            GameCommand::CastPaid {
                spell: shock_m,
                target: TargetRef::Object(warder_m),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        let mut saw_optional_take_m = false;
        for _ in 0..8 {
            if let Some(dec) = game_m.pending_decision() {
                if let RuleFrame::OptionalEffect(opt) = dec.frame() {
                    if opt.options().contains(&OptionalEffectChoice::Take) {
                        saw_optional_take_m = true;
                    }
                    game_m = advance(
                        &game_m,
                        ALICE,
                        GameCommand::Reply {
                            decision: dec.id(),
                            choice: DecisionReply::OptionalEffect(OptionalEffectChoice::Decline),
                        },
                    );
                    continue;
                }
                panic!("Unexpected decision in Case M: {:?}", dec.frame());
            }
            if game_m.execution().window().entries().is_empty() {
                break;
            }
            let actor = priority_holder(&game_m).expect("priority holder");
            game_m = advance(&game_m, actor, GameCommand::Pass);
        }
        assert!(
            !saw_optional_take_m,
            "Ward—Collect evidence 3, Exile a card from your graveyard must NOT double-count one MV-3 card (CR 118.3 / 701.59)"
        );
        assert_eq!(exile_count(&game_m, ALICE), 0);
        assert_eq!(
            game_m
                .execution()
                .battlefield_marked_damage(warder_m)
                .unwrap_or_else(|| RulesInteger::from(0)),
            RulesInteger::from(0)
        );

        // Case N (CR 118.3 / 608.2d): Tap invalidates later untapped-filtered ZoneOp.
        // `Ward—Tap an untapped creature you control, Sacrifice an untapped creature you control`
        // with only ONE untapped creature -> Take MUST NOT be offered!
        let ward_tap_then_sac_untapped = compile_custom(
            &vocab,
            "Tap Sac Untapped Warder",
            Some("{2}{B}"),
            "Creature — Demon",
            "Ward—Tap an untapped creature you control, Sacrifice an untapped creature you control.",
            Some("3"),
            Some("3"),
        );
        let mut game_n = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    ward_tap_then_sac_untapped,
                ),
                seed(2, ALICE, ObjectDestination::Hand, shock),
                seed(
                    3,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
            ],
            vec![(ALICE, vec![(ManaType::Red, 1)])],
            20,
            Step::PrecombatMain,
        );
        let warder_n = find_card(&game_n, CardId(1));
        let shock_n = find_card(&game_n, CardId(2));
        let bear_n = find_card(&game_n, CardId(3));
        game_n = advance(
            &game_n,
            ALICE,
            GameCommand::CastPaid {
                spell: shock_n,
                target: TargetRef::Object(warder_n),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        let mut saw_optional_take_n = false;
        for _ in 0..8 {
            if let Some(dec) = game_n.pending_decision() {
                if let RuleFrame::OptionalEffect(opt) = dec.frame() {
                    if opt.options().contains(&OptionalEffectChoice::Take) {
                        saw_optional_take_n = true;
                    }
                    game_n = advance(
                        &game_n,
                        ALICE,
                        GameCommand::Reply {
                            decision: dec.id(),
                            choice: DecisionReply::OptionalEffect(OptionalEffectChoice::Decline),
                        },
                    );
                    continue;
                }
                panic!("Unexpected decision in Case N: {:?}", dec.frame());
            }
            if game_n.execution().window().entries().is_empty() {
                break;
            }
            let actor = priority_holder(&game_n).expect("priority holder");
            game_n = advance(&game_n, actor, GameCommand::Pass);
        }
        assert!(
            !saw_optional_take_n,
            "Ward—Tap an untapped creature, Sacrifice an untapped creature must NOT offer Take with 1 creature (CR 118.3 / 608.2d)"
        );
        assert_eq!(
            game_n
                .execution()
                .window()
                .cards()
                .get(bear_n)
                .and_then(spellwake_engine::object_identity::GameObject::tapped),
            Some(false)
        );

        // Case O (CR 609.3 / 701.26a-b): Ordinary mandatory tap effect (`Tap two untapped creatures
        // you control.`) is NOT a cost (`require_exact_min == false`) and MUST still partially tap
        // 1 available creature when only 1 exists!
        let tap_two_spell = compile_custom(
            &vocab,
            "Partial Tap Two",
            Some("{U}"),
            "Sorcery",
            "Tap two untapped creatures you control.",
            None,
            None,
        );
        let mut game_o = setup_game(
            vocab,
            ALICE,
            vec![
                seed(1, ALICE, ObjectDestination::Hand, tap_two_spell),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear,
                ),
            ],
            vec![(ALICE, vec![(ManaType::Blue, 1)])],
            20,
            Step::PrecombatMain,
        );
        let tap_spell_o = find_card(&game_o, CardId(1));
        let bear_o = find_card(&game_o, CardId(2));
        game_o = advance(
            &game_o,
            ALICE,
            GameCommand::CastUntargeted {
                spell: tap_spell_o,
                payment: Some(spend(&[(ManaType::Blue, 1)])),
            },
        );
        resolve_stack_with_auto_choices(&mut game_o, true, 16);
        assert_eq!(
            game_o
                .execution()
                .window()
                .cards()
                .get(bear_o)
                .and_then(spellwake_engine::object_identity::GameObject::tapped),
            Some(true),
            "Ordinary mandatory 'Tap two untapped creatures' must still tap 1 available creature (CR 609.3 / 701.26)"
        );
    });
}

#[test]
fn s3_each_defending_player_affects_every_defender_in_multiplayer() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let each_def_drain = compile_custom(
            &vocab,
            "Multiplayer Defender Drain",
            Some("{2}{B}"),
            "Enchantment",
            "Whenever one or more creatures you control attack, each defending player loses 2 life.",
            None,
            None,
        );
        let bear = compile_custom(
            &vocab,
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            Some("2"),
            Some("2"),
        );

        let mut game = setup_multiplayer_game(
            vocab.clone(),
            vec![ALICE, BOB, CAROL],
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    each_def_drain.clone(),
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
                seed(
                    3,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
            ],
            vec![],
            20,
            Step::DeclareAttackers,
            |_| Ok(()),
        );
        let a1 = find_card(&game, CardId(2));
        let a2 = find_card(&game, CardId(3));
        let dec = game.pending_decision().expect("DeclareAttackers pending");
        game = advance(
            &game,
            ALICE,
            GameCommand::Reply {
                decision: dec.id(),
                choice: DecisionReply::DeclareAttackers(vec![
                    AttackDeclaration {
                        attacker: a1,
                        defender: BOB,
                        defending_planeswalker: None,
                    },
                    AttackDeclaration {
                        attacker: a2,
                        defender: CAROL,
                        defending_planeswalker: None,
                    },
                ]),
            },
        );
        resolve_stack_with_auto_choices(&mut game, true, 16);
        assert_eq!(
            life_of(&game, BOB),
            RulesInteger::from(18),
            "'each defending player loses 2 life' must affect Bob"
        );
        assert_eq!(
            life_of(&game, CAROL),
            RulesInteger::from(18),
            "'each defending player loses 2 life' must also affect Carol (not collapse to 1 defender)"
        );
        assert_eq!(life_of(&game, ALICE), RulesInteger::from(20));

        // Case B (CR 802.2): Attack-multiple-players multiplayer combat — Alice attacks ONLY Bob
        // while Carol is completely unattacked! Under CR 802.2, EVERY opponent of the active player
        // is a defending player throughout combat, so BOTH Bob and Carol must lose 2 life AND both
        // must receive {C} from scalar-looped `each defending player adds {C}`.
        let each_def_mana = compile_custom(
            &vocab,
            "Multiplayer Defender Mana",
            Some("{2}{G}"),
            "Enchantment",
            "Whenever one or more creatures you control attack, each defending player adds {C}.",
            None,
            None,
        );
        let mut game_b = setup_multiplayer_game(
            vocab,
            vec![ALICE, BOB, CAROL],
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    each_def_drain,
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    each_def_mana,
                ),
                seed(
                    3,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear,
                ),
            ],
            vec![],
            20,
            Step::DeclareAttackers,
            |_| Ok(()),
        );
        let atk_b = find_card(&game_b, CardId(3));
        let dec_b = game_b.pending_decision().expect("DeclareAttackers pending");
        game_b = advance(
            &game_b,
            ALICE,
            GameCommand::Reply {
                decision: dec_b.id(),
                choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                    attacker: atk_b,
                    defender: BOB,
                    defending_planeswalker: None,
                }]),
            },
        );
        resolve_stack_with_auto_choices(&mut game_b, true, 16);
        assert_eq!(
            life_of(&game_b, BOB),
            RulesInteger::from(18),
            "CR 802.2: attacked opponent Bob must lose 2 life"
        );
        assert_eq!(
            life_of(&game_b, CAROL),
            RulesInteger::from(18),
            "CR 802.2: unattacked opponent Carol is ALSO a defending player and must lose 2 life"
        );
        assert_eq!(
            game_b.execution().mana(BOB, ManaType::Colourless),
            RulesInteger::from(1),
            "CR 802.2: 'each defending player adds {{C}}' must add {{C}} to Bob"
        );
        assert_eq!(
            game_b.execution().mana(CAROL, ManaType::Colourless),
            RulesInteger::from(1),
            "CR 802.2: 'each defending player adds {{C}}' must also add {{C}} to unattacked Carol"
        );
        assert_eq!(life_of(&game_b, ALICE), RulesInteger::from(20));
        assert_eq!(
            game_b.execution().mana(ALICE, ManaType::Colourless),
            RulesInteger::from(0)
        );
    });
}

#[test]
fn s3_cr_506_4c_destroyed_planeswalker_keeps_attacker_attacking_and_blockable() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let striker = compile_custom(
            &vocab,
            "Walker Raider",
            Some("{2}{R}"),
            "Creature — Goblin",
            "Whenever this creature attacks, it deals 2 damage to the player or planeswalker it's attacking.",
            Some("2"),
            Some("2"),
        );
        let jace = compile_custom_planeswalker(
            &vocab,
            "Jace Beleren",
            "{1}{U}{U}",
            "Legendary Planeswalker — Jace",
            "3",
            "+2: Each player draws a card.",
        );
        let hero_downfall = compile_custom(
            &vocab,
            "Hero's Downfall",
            Some("{1}{B}{B}"),
            "Instant",
            "Destroy target creature or planeswalker.",
            None,
            None,
        );
        let bear = compile_custom(
            &vocab,
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            Some("2"),
            Some("2"),
        );

        // Part A: Jace is destroyed while Walker Raider's attack trigger is on the stack.
        // CR 506.4c: Walker Raider stays an attacking creature (NOT removed from combat),
        // remains blockable by Bob, its attack trigger deals 0 damage to Bob, and if unblocked
        // it assigns 0 combat damage (CR 510.1b).
        let mut game_a = setup_game_with_post_setup(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    striker.clone(),
                ),
                seed(
                    2,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    jace.clone(),
                ),
                seed(3, BOB, ObjectDestination::Hand, hero_downfall.clone()),
                seed(4, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(5, BOB, ObjectDestination::LibraryTop, bear.clone()),
            ],
            vec![(BOB, vec![(ManaType::Black, 3)])],
            20,
            Step::DeclareAttackers,
            |game| {
                let jace_id = find_card(game, CardId(2));
                game.seed_permanent_counter(jace_id, CounterKind::Loyalty, RulesInteger::from(3))
            },
        );
        let raider_a = find_card(&game_a, CardId(1));
        let jace_a = find_card(&game_a, CardId(2));
        let downfall_a = find_card(&game_a, CardId(3));

        let dec_a = game_a.pending_decision().expect("DeclareAttackers");
        game_a = advance(
            &game_a,
            ALICE,
            GameCommand::Reply {
                decision: dec_a.id(),
                choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                    attacker: raider_a,
                    defender: BOB,
                    defending_planeswalker: Some(jace_a),
                }]),
            },
        );
        // Alice passes priority -> Bob destroys Jace before Raider's attack trigger resolves.
        game_a = pass_priority(&game_a);
        game_a = advance(
            &game_a,
            BOB,
            GameCommand::CastPaid {
                spell: downfall_a,
                target: TargetRef::Object(jace_a),
                payment: spend(&[(ManaType::Black, 3)]),
            },
        );
        // Resolve Hero's Downfall (destroys Jace) and then Raider's attack trigger.
        resolve_stack_with_auto_choices(&mut game_a, true, 16);
        assert_eq!(
            game_a
                .execution()
                .window()
                .cards()
                .get(find_card(&game_a, CardId(2)))
                .map(|c| c.zone()),
            Some(ObjectZone::Graveyard(BOB)),
            "Jace must be destroyed"
        );
        let live_raider = game_a
            .execution()
            .combat()
            .and_then(|c| c.attacker(raider_a))
            .expect("CR 506.4c: attacker must remain attacking after attacked planeswalker leaves");
        assert!(
            !live_raider.has_live_attacked_recipient(),
            "CR 506.4c: attacker must have no live attacked recipient once Jace left"
        );
        assert_eq!(
            life_of(&game_a, BOB),
            RulesInteger::from(20),
            "Attack trigger must deal 0 damage to Bob after attacked planeswalker left"
        );
        // Advance into Declare Blockers: Bob gets a Blockers decision (or no-creatures auto-unblock),
        // then advance through Combat Damage to PostcombatMain: unblocked Raider must deal 0 damage!
        advance_to_step(&mut game_a, Step::PostcombatMain, 16);
        assert_eq!(
            life_of(&game_a, BOB),
            RulesInteger::from(20),
            "CR 506.4c / 510.1b: unblocked attacker with no attacked recipient must assign 0 combat damage"
        );

        // Part B: Same scenario, EXCEPT Bob controls a 2/2 Bear and blocks the Raider after Jace dies!
        let mut game_b = setup_game_with_post_setup(
            vocab,
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    striker,
                ),
                seed(
                    2,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    jace,
                ),
                seed(3, BOB, ObjectDestination::Hand, hero_downfall),
                seed(
                    4,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    bear.clone(),
                ),
                seed(5, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(6, BOB, ObjectDestination::LibraryTop, bear),
            ],
            vec![(BOB, vec![(ManaType::Black, 3)])],
            20,
            Step::DeclareAttackers,
            |game| {
                let jace_id = find_card(game, CardId(2));
                game.seed_permanent_counter(jace_id, CounterKind::Loyalty, RulesInteger::from(3))
            },
        );
        let raider_b = find_card(&game_b, CardId(1));
        let jace_b = find_card(&game_b, CardId(2));
        let downfall_b = find_card(&game_b, CardId(3));
        let bear_b = find_card(&game_b, CardId(4));

        let dec_b = game_b.pending_decision().expect("DeclareAttackers");
        game_b = advance(
            &game_b,
            ALICE,
            GameCommand::Reply {
                decision: dec_b.id(),
                choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                    attacker: raider_b,
                    defender: BOB,
                    defending_planeswalker: Some(jace_b),
                }]),
            },
        );
        game_b = pass_priority(&game_b);
        game_b = advance(
            &game_b,
            BOB,
            GameCommand::CastPaid {
                spell: downfall_b,
                target: TargetRef::Object(jace_b),
                payment: spend(&[(ManaType::Black, 3)]),
            },
        );
        resolve_stack_with_auto_choices(&mut game_b, true, 16);
        // Pass priority to move from DeclareAttackers -> DeclareBlockers.
        let mut saw_block_decision = false;
        for _ in 0..8 {
            if let Some(dec) = game_b.pending_decision() {
                if matches!(dec.frame(), RuleFrame::Combat(_)) {
                    saw_block_decision = true;
                    game_b = advance(
                        &game_b,
                        BOB,
                        GameCommand::Reply {
                            decision: dec.id(),
                            choice: DecisionReply::DeclareBlockers(vec![
                                spellwake_engine::combat::BlockDeclaration {
                                    blocker: bear_b,
                                    attacker: raider_b,
                                },
                            ]),
                        },
                    );
                    break;
                }
                panic!(
                    "Unexpected decision before DeclareBlockers: {:?}",
                    dec.frame()
                );
            }
            game_b = pass_priority(&game_b);
        }
        assert!(
            saw_block_decision,
            "CR 506.4c: Bob must be able to block Raider after Jace leaves the battlefield"
        );
        advance_to_step(&mut game_b, Step::PostcombatMain, 16);
        assert_eq!(
            game_b
                .execution()
                .window()
                .cards()
                .get(find_card(&game_b, CardId(1)))
                .map(|c| c.zone()),
            Some(ObjectZone::Graveyard(ALICE)),
            "CR 506.4c: blocked Raider must trade with blocking 2/2 Bear in combat damage"
        );
        assert_eq!(
            game_b
                .execution()
                .window()
                .cards()
                .get(find_card(&game_b, CardId(4)))
                .map(|c| c.zone()),
            Some(ObjectZone::Graveyard(BOB)),
            "CR 506.4c: blocking 2/2 Bear must trade with Raider in combat damage"
        );
        assert_eq!(life_of(&game_b, BOB), RulesInteger::from(20));
    });
}

#[test]
fn s3_v4_compound_cost_solver_and_ward_value_expr_regressions() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let shock = compile_custom(
            &vocab,
            "Shock",
            Some("{R}"),
            "Instant",
            "Shock deals 2 damage to any target.",
            None,
            None,
        );
        let bear = compile_custom(
            &vocab,
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            Some("2"),
            Some("2"),
        );
        let elf = compile_custom(
            &vocab,
            "Llanowar Elves",
            Some("{G}"),
            "Creature — Elf Druid",
            "",
            Some("1"),
            Some("1"),
        );
        let mv3_card = compile_custom(
            &vocab,
            "Divination",
            Some("{2}{U}"),
            "Sorcery",
            "Draw two cards.",
            None,
            None,
        );
        let mv1_card = compile_custom(
            &vocab,
            "Opt",
            Some("{U}"),
            "Instant",
            "Scry 1. Draw a card.",
            None,
            None,
        );

        // Case P (P1 #2a): Singular counter removal MUST NOT pool across creatures.
        // 3x `Remove two +1/+1 counters from a creature you control` with 2 creatures holding
        // 3 +1/+1 counters each (total 6, but max 1 payment per creature = 2 < 3) -> Take NOT offered!
        let ward_triple_remove2 = compile_custom(
            &vocab,
            "Triple Counter Warder",
            Some("{2}{G}"),
            "Creature — Hydra",
            "Ward—Remove two +1/+1 counters from a creature you control, Remove two +1/+1 counters from a creature you control, Remove two +1/+1 counters from a creature you control.",
            Some("3"),
            Some("3"),
        );
        let mut game_p = setup_game_with_post_setup(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    ward_triple_remove2,
                ),
                seed(2, ALICE, ObjectDestination::Hand, shock.clone()),
                seed(
                    3,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
                seed(
                    4,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
            ],
            vec![(ALICE, vec![(ManaType::Red, 1)])],
            20,
            Step::PrecombatMain,
            |game| {
                let c1 = find_card(game, CardId(3));
                let c2 = find_card(game, CardId(4));
                game.seed_permanent_counter(c1, CounterKind::PlusOne, RulesInteger::from(3))?;
                game.seed_permanent_counter(c2, CounterKind::PlusOne, RulesInteger::from(3))
            },
        );
        let warder_p = find_card(&game_p, CardId(1));
        let shock_p = find_card(&game_p, CardId(2));
        game_p = advance(
            &game_p,
            ALICE,
            GameCommand::CastPaid {
                spell: shock_p,
                target: TargetRef::Object(warder_p),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        let opt_p = resolve_stack_with_auto_choices(&mut game_p, true, 16);
        assert_eq!(
            opt_p,
            vec![false],
            "Case P: 3x singular 'Remove two +1/+1 counters from a creature' must NOT offer Take with two 3-counter creatures"
        );
        assert_eq!(
            game_p
                .execution()
                .battlefield_marked_damage(warder_p)
                .unwrap_or_else(|| RulesInteger::from(0)),
            RulesInteger::from(0)
        );

        // Case Q (P1 #2b): Singular counter removal prompt lookahead prevents stranding.
        // `Ward—Remove a +1/+1 counter from a creature you control, Remove two +1/+1 counters from a creature you control`
        // with Creature A (2 counters) and Creature B (1 counter) -> Step 1 must exclude A, remove 1 from B,
        // Step 2 removes 2 from A, and Shock resolves!
        let ward_remove1_then_remove2 = compile_custom(
            &vocab,
            "Staged Counter Warder",
            Some("{2}{G}"),
            "Creature — Hydra",
            "Ward—Remove a +1/+1 counter from a creature you control, Remove two +1/+1 counters from a creature you control.",
            Some("3"),
            Some("3"),
        );
        let mut game_q = setup_game_with_post_setup(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    ward_remove1_then_remove2,
                ),
                seed(2, ALICE, ObjectDestination::Hand, shock.clone()),
                seed(
                    3,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
                seed(
                    4,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    elf.clone(),
                ),
            ],
            vec![(ALICE, vec![(ManaType::Red, 1)])],
            20,
            Step::PrecombatMain,
            |game| {
                let c_two = find_card(game, CardId(3));
                let c_one = find_card(game, CardId(4));
                game.seed_permanent_counter(c_two, CounterKind::PlusOne, RulesInteger::from(2))?;
                game.seed_permanent_counter(c_one, CounterKind::PlusOne, RulesInteger::from(1))
            },
        );
        let warder_q = find_card(&game_q, CardId(1));
        let shock_q = find_card(&game_q, CardId(2));
        let c_two_q = find_card(&game_q, CardId(3));
        let c_one_q = find_card(&game_q, CardId(4));
        game_q = advance(
            &game_q,
            ALICE,
            GameCommand::CastPaid {
                spell: shock_q,
                target: TargetRef::Object(warder_q),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        let opt_q = resolve_stack_with_auto_choices(&mut game_q, true, 16);
        assert_eq!(
            opt_q,
            vec![true],
            "Case Q: Take must be offered when counter lookahead finds valid order (B then A)"
        );
        assert_eq!(
            game_q
                .execution()
                .counters_of_kind(c_two_q, CounterKind::PlusOne),
            RulesInteger::from(0)
        );
        assert_eq!(
            game_q
                .execution()
                .counters_of_kind(c_one_q, CounterKind::PlusOne),
            RulesInteger::from(0)
        );
        assert_eq!(
            game_q
                .execution()
                .battlefield_marked_damage(warder_q)
                .unwrap_or_else(|| RulesInteger::from(0)),
            RulesInteger::from(2),
            "Case Q: Shock must resolve after staged counter payments succeed"
        );

        // Case R (P1 #3): Tap + sacrifice joint stranding.
        // `Ward—Tap an untapped creature you control, Sacrifice an untapped creature you control, Sacrifice an Elf`
        // with {Bear (untapped), Elf (untapped)} -> only tapping Elf leaves Bear untapped to sacrifice
        // AND Elf live to sacrifice! Bear MUST be excluded from the tap prompt!
        let ward_tap_sac_untapped_sac_elf = compile_custom(
            &vocab,
            "Joint Tap Sac Warder",
            Some("{2}{B}"),
            "Creature — Demon",
            "Ward—Tap an untapped creature you control, Sacrifice an untapped creature you control, Sacrifice an Elf.",
            Some("3"),
            Some("3"),
        );
        let mut game_r = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    ward_tap_sac_untapped_sac_elf,
                ),
                seed(2, ALICE, ObjectDestination::Hand, shock.clone()),
                seed(
                    3,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
                seed(
                    4,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    elf.clone(),
                ),
            ],
            vec![(ALICE, vec![(ManaType::Red, 1)])],
            20,
            Step::PrecombatMain,
        );
        let warder_r = find_card(&game_r, CardId(1));
        let shock_r = find_card(&game_r, CardId(2));
        game_r = advance(
            &game_r,
            ALICE,
            GameCommand::CastPaid {
                spell: shock_r,
                target: TargetRef::Object(warder_r),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        let opt_r = resolve_stack_with_auto_choices(&mut game_r, true, 16);
        assert_eq!(
            opt_r,
            vec![true],
            "Case R: Take must be offered and joint lookahead must tap Elf, sac Bear, sac Elf"
        );
        assert_eq!(
            game_r
                .execution()
                .window()
                .cards()
                .get(find_card(&game_r, CardId(3)))
                .map(|c| c.zone()),
            Some(ObjectZone::Graveyard(ALICE))
        );
        assert_eq!(
            game_r
                .execution()
                .window()
                .cards()
                .get(find_card(&game_r, CardId(4)))
                .map(|c| c.zone()),
            Some(ObjectZone::Graveyard(ALICE))
        );
        assert_eq!(
            game_r
                .execution()
                .battlefield_marked_damage(warder_r)
                .unwrap_or_else(|| RulesInteger::from(0)),
            RulesInteger::from(2),
            "Case R: Shock must resolve after tapping Elf and sacrificing both Bear and Elf"
        );

        // Case S (P1 #4): Collect evidence 3 + Tap an untapped creature + Sacrifice a creature
        // with 1 MV-3 gy card + 1 untapped Bear -> Take offered, evidence reply MUST SUCCEED,
        // Bear is tapped then sacrificed, Shock resolves!
        let ward_ev_tap_sac = compile_custom(
            &vocab,
            "Evidence Tap Sac Warder",
            Some("{2}{B}"),
            "Creature — Detective",
            "Ward—Collect evidence 3, Tap an untapped creature you control, Sacrifice a creature you control.",
            Some("3"),
            Some("3"),
        );
        let mut game_s = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    ward_ev_tap_sac,
                ),
                seed(2, ALICE, ObjectDestination::Hand, shock.clone()),
                seed(3, ALICE, ObjectDestination::Graveyard, mv3_card.clone()),
                seed(
                    4,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
            ],
            vec![(ALICE, vec![(ManaType::Red, 1)])],
            20,
            Step::PrecombatMain,
        );
        let warder_s = find_card(&game_s, CardId(1));
        let shock_s = find_card(&game_s, CardId(2));
        game_s = advance(
            &game_s,
            ALICE,
            GameCommand::CastPaid {
                spell: shock_s,
                target: TargetRef::Object(warder_s),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        let opt_s = resolve_stack_with_auto_choices(&mut game_s, true, 16);
        assert_eq!(
            opt_s,
            vec![true],
            "Case S: Collect evidence 3 + Tap + Sacrifice on same creature must offer Take and accept evidence reply"
        );
        assert_eq!(exile_count(&game_s, ALICE), 1);
        assert_eq!(
            game_s
                .execution()
                .window()
                .cards()
                .get(find_card(&game_s, CardId(4)))
                .map(|c| c.zone()),
            Some(ObjectZone::Graveyard(ALICE))
        );
        assert_eq!(
            game_s
                .execution()
                .battlefield_marked_damage(warder_s)
                .unwrap_or_else(|| RulesInteger::from(0)),
            RulesInteger::from(2),
            "Case S: Shock must resolve after evidence + tap + sacrifice on the same creature"
        );

        // Case T (P1 #5): Joint evidence + competing non-graveyard demand.
        // `Ward—Collect evidence 3, Exile a card from your hand or graveyard, Exile a card from your hand`
        // with {1 card in hand, 1 MV-3 card in graveyard} -> Take MUST NOT be offered!
        let ward_ev_hand_or_gy_hand = compile_custom(
            &vocab,
            "Hand Gy Evidence Warder",
            Some("{2}{U}"),
            "Creature — Sphinx",
            "Ward—Collect evidence 3, Exile a card from your hand or graveyard, Exile a card from your hand.",
            Some("3"),
            Some("3"),
        );
        let mut game_t = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    ward_ev_hand_or_gy_hand,
                ),
                seed(2, ALICE, ObjectDestination::Hand, shock.clone()),
                seed(3, ALICE, ObjectDestination::Hand, mv1_card.clone()),
                seed(4, ALICE, ObjectDestination::Graveyard, mv3_card),
            ],
            vec![(ALICE, vec![(ManaType::Red, 1)])],
            20,
            Step::PrecombatMain,
        );
        let warder_t = find_card(&game_t, CardId(1));
        let shock_t = find_card(&game_t, CardId(2));
        game_t = advance(
            &game_t,
            ALICE,
            GameCommand::CastPaid {
                spell: shock_t,
                target: TargetRef::Object(warder_t),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        let opt_t = resolve_stack_with_auto_choices(&mut game_t, true, 16);
        assert_eq!(
            opt_t,
            vec![false],
            "Case T: Collect evidence 3 + Exile from hand or gy + Exile from hand must NOT offer Take with 1 hand card + 1 MV-3 gy card"
        );
        assert_eq!(exile_count(&game_t, ALICE), 0);

        // Case U (Additional #2): Factorial blowup guard.
        // `Ward—Collect evidence 3, Exile ten cards from your graveyard` with 12 MV-1 graveyard cards
        // -> Take MUST NOT be offered and solver must return immediately via equivalence classes!
        let ward_ev_exile_ten = compile_custom(
            &vocab,
            "Massive Graveyard Warder",
            Some("{2}{B}"),
            "Creature — Horror",
            "Ward—Collect evidence 3, Exile ten cards from your graveyard.",
            Some("3"),
            Some("3"),
        );
        let mut seeds_u = vec![
            seed(
                1,
                BOB,
                ObjectDestination::Battlefield { controller: BOB },
                ward_ev_exile_ten,
            ),
            seed(2, ALICE, ObjectDestination::Hand, shock.clone()),
        ];
        for i in 0..12u64 {
            seeds_u.push(seed(
                10 + i,
                ALICE,
                ObjectDestination::Graveyard,
                mv1_card.clone(),
            ));
        }
        let mut game_u = setup_game(
            vocab.clone(),
            ALICE,
            seeds_u,
            vec![(ALICE, vec![(ManaType::Red, 1)])],
            20,
            Step::PrecombatMain,
        );
        let warder_u = find_card(&game_u, CardId(1));
        let shock_u = find_card(&game_u, CardId(2));
        let start_u = std::time::Instant::now();
        game_u = advance(
            &game_u,
            ALICE,
            GameCommand::CastPaid {
                spell: shock_u,
                target: TargetRef::Object(warder_u),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        let opt_u = resolve_stack_with_auto_choices(&mut game_u, true, 16);
        assert!(
            start_u.elapsed() < std::time::Duration::from_secs(2),
            "Case U: equivalence-class solver must avoid factorial blowup on 12 MV-1 gy cards"
        );
        assert_eq!(
            opt_u,
            vec![false],
            "Case U: 12 MV-1 gy cards cannot pay both Collect evidence 3 and Exile ten cards"
        );

        // Case V (Additional #1): Ward `ValueExpr::Count` recursion (CR 702.21a).
        // `Ward—Pay life equal to the number of creatures you control` on Bob's creature.
        // Alice controls 2 creatures, Bob controls 5 creatures (warder + 4 bears).
        // Alice targets Bob's creature -> pays 2 life (20 -> 18), NOT 5!
        let ward_count_life = compile_custom(
            &vocab,
            "Horde Warder",
            Some("{3}{B}"),
            "Creature — Horror",
            "Ward—Pay life equal to the number of creatures you control.",
            Some("4"),
            Some("4"),
        );
        let mut game_v = setup_game(
            vocab,
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    ward_count_life,
                ),
                seed(2, ALICE, ObjectDestination::Hand, shock),
                // Alice controls 2 creatures
                seed(
                    3,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
                seed(
                    4,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    elf,
                ),
                // Bob controls 4 more creatures (total 5)
                seed(
                    5,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    bear.clone(),
                ),
                seed(
                    6,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    bear.clone(),
                ),
                seed(
                    7,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    bear.clone(),
                ),
                seed(
                    8,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    bear,
                ),
            ],
            vec![(ALICE, vec![(ManaType::Red, 1)])],
            20,
            Step::PrecombatMain,
        );
        let warder_v = find_card(&game_v, CardId(1));
        let shock_v = find_card(&game_v, CardId(2));
        game_v = advance(
            &game_v,
            ALICE,
            GameCommand::CastPaid {
                spell: shock_v,
                target: TargetRef::Object(warder_v),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        let opt_v = resolve_stack_with_auto_choices(&mut game_v, true, 16);
        assert_eq!(opt_v, vec![true]);
        assert_eq!(
            life_of(&game_v, ALICE),
            RulesInteger::from(18),
            "Case V (CR 702.21a): 'Ward—Pay life equal to the number of creatures you control' must count payer Alice's 2 creatures (20 -> 18), not Bob's 5"
        );
        assert_eq!(
            game_v
                .execution()
                .battlefield_marked_damage(warder_v)
                .unwrap_or_else(|| RulesInteger::from(0)),
            RulesInteger::from(2),
            "Case V: Shock must resolve after Alice pays 2 life"
        );
    });
}

#[test]
fn s3_v5_trample_pw_sequential_tap_pooled_counters_and_protected_counters() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let shock = compile_custom(
            &vocab,
            "Shock",
            Some("{R}"),
            "Instant",
            "Shock deals 2 damage to any target.",
            None,
            None,
        );
        let bear = compile_custom(
            &vocab,
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            Some("2"),
            Some("2"),
        );
        let jace = compile_custom_planeswalker(
            &vocab,
            "Jace Beleren",
            "{1}{U}{U}",
            "Legendary Planeswalker — Jace",
            "3",
            "+2: Each player draws a card.",
        );
        let hero_downfall = compile_custom(
            &vocab,
            "Hero's Downfall",
            Some("{1}{B}{B}"),
            "Instant",
            "Destroy target creature or planeswalker.",
            None,
            None,
        );

        // Case 1 (CR 702.19e & stale AttackingControllerOrPlaneswalker filter):
        // Trample over planeswalkers assigns combat damage to the defending player when the
        // attacked planeswalker left combat before damage, while a spell targeting "a creature
        // attacking you or a planeswalker you control" can NO LONGER target it!
        let thrasta = compile_custom(
            &vocab,
            "Trample Walker Beast",
            Some("{4}{G}"),
            "Creature — Beast",
            "Trample over planeswalkers",
            Some("5"),
            Some("5"),
        );
        let smite_attacker_or_pw = compile_custom(
            &vocab,
            "Defend the Walker",
            Some("{W}"),
            "Instant",
            "Destroy target creature attacking you or a planeswalker you control.",
            None,
            None,
        );
        let mut game_tpw = setup_game_with_post_setup(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    thrasta,
                ),
                seed(
                    2,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    jace,
                ),
                seed(3, BOB, ObjectDestination::Hand, hero_downfall),
                seed(4, ALICE, ObjectDestination::LibraryTop, bear.clone()),
                seed(5, BOB, ObjectDestination::LibraryTop, bear.clone()),
                seed(6, BOB, ObjectDestination::Hand, smite_attacker_or_pw),
            ],
            vec![(BOB, vec![(ManaType::Black, 3), (ManaType::White, 1)])],
            20,
            Step::DeclareAttackers,
            |game| {
                let jace_id = find_card(game, CardId(2));
                game.seed_permanent_counter(jace_id, CounterKind::Loyalty, RulesInteger::from(3))
            },
        );
        let beast_id = find_card(&game_tpw, CardId(1));
        let jace_id = find_card(&game_tpw, CardId(2));
        let downfall_id = find_card(&game_tpw, CardId(3));
        let smite_id = find_card(&game_tpw, CardId(6));
        let dec_atk = game_tpw.pending_decision().expect("DeclareAttackers");
        game_tpw = advance(
            &game_tpw,
            ALICE,
            GameCommand::Reply {
                decision: dec_atk.id(),
                choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                    attacker: beast_id,
                    defender: BOB,
                    defending_planeswalker: Some(jace_id),
                }]),
            },
        );
        game_tpw = pass_priority(&game_tpw);
        game_tpw = advance(
            &game_tpw,
            BOB,
            GameCommand::CastPaid {
                spell: downfall_id,
                target: TargetRef::Object(jace_id),
                payment: spend(&[(ManaType::Black, 3)]),
            },
        );
        resolve_stack_with_auto_choices(&mut game_tpw, true, 16);
        // Pass priority to Bob so Bob can attempt to cast "Destroy target creature attacking you
        // or a planeswalker you control" on beast_id — must be REJECTED once Jace left combat!
        let game_bob_prio = pass_priority(&game_tpw);
        assert!(
            game_bob_prio
                .advance(GameInput {
                    basis: game_bob_prio.basis().clone(),
                    actor: BOB,
                    command: GameCommand::CastPaid {
                        spell: smite_id,
                        target: TargetRef::Object(beast_id),
                        payment: spend(&[(ManaType::White, 1)]),
                    },
                })
                .is_err(),
            "AttackingControllerOrPlaneswalker spell must NOT be able to target an attacker whose planeswalker left combat"
        );
        // Advance through Combat Damage: CR 702.19e lets Trample over planeswalkers assign all 5
        // unblocked combat damage to Bob (20 -> 15)!
        advance_to_step(&mut game_tpw, Step::PostcombatMain, 16);
        assert_eq!(
            life_of(&game_tpw, BOB),
            RulesInteger::from(15),
            "CR 702.19e: unblocked creature with trample over planeswalkers must deal 5 damage to Bob after Jace leaves"
        );

        // Case 2 (P1 #4): Sequential eligibility (`Tap an untapped creature, Sacrifice a tapped creature`)
        // with ONLY ONE untapped Bear -> Take MUST be offered, Bear is tapped then sacrificed, Shock resolves!
        let ward_tap_then_sac_tapped = compile_custom(
            &vocab,
            "Sequential Tap Sac Warder",
            Some("{2}{B}"),
            "Creature — Demon",
            "Ward—Tap an untapped creature you control, Sacrifice a tapped creature you control.",
            Some("3"),
            Some("3"),
        );
        let mut game_seq = setup_game(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    ward_tap_then_sac_tapped,
                ),
                seed(2, ALICE, ObjectDestination::Hand, shock.clone()),
                seed(
                    3,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
            ],
            vec![(ALICE, vec![(ManaType::Red, 1)])],
            20,
            Step::PrecombatMain,
        );
        let warder_seq = find_card(&game_seq, CardId(1));
        let shock_seq = find_card(&game_seq, CardId(2));
        game_seq = advance(
            &game_seq,
            ALICE,
            GameCommand::CastPaid {
                spell: shock_seq,
                target: TargetRef::Object(warder_seq),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        let opt_seq = resolve_stack_with_auto_choices(&mut game_seq, true, 16);
        assert_eq!(
            opt_seq,
            vec![true],
            "Sequential eligibility: 'Tap an untapped creature, Sacrifice a tapped creature' must be payable with 1 untapped Bear"
        );
        assert_eq!(
            game_seq
                .execution()
                .window()
                .cards()
                .get(find_card(&game_seq, CardId(3)))
                .map(|c| c.zone()),
            Some(ObjectZone::Graveyard(ALICE))
        );
        assert_eq!(
            game_seq
                .execution()
                .battlefield_marked_damage(warder_seq)
                .unwrap_or_else(|| RulesInteger::from(0)),
            RulesInteger::from(2)
        );

        // Case 3 (P1 #6): Pooled counter removal with capacities [1, 2] followed by sacrificing both
        // creatures MUST be feasible (not pruned by `prev_take`).
        let ward_pool3_sac2 = compile_custom(
            &vocab,
            "Pooled Counter Sac Warder",
            Some("{2}{G}"),
            "Creature — Ooze",
            "Ward—Remove three +1/+1 counters from among creatures you control, Sacrifice two creatures.",
            Some("3"),
            Some("3"),
        );
        let mut game_p6 = setup_game_with_post_setup(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    ward_pool3_sac2,
                ),
                seed(2, ALICE, ObjectDestination::Hand, shock.clone()),
                seed(
                    3,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
                seed(
                    4,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
            ],
            vec![(ALICE, vec![(ManaType::Red, 1)])],
            20,
            Step::PrecombatMain,
            |game| {
                let c1 = find_card(game, CardId(3));
                let c2 = find_card(game, CardId(4));
                game.seed_permanent_counter(c1, CounterKind::PlusOne, RulesInteger::from(1))?;
                game.seed_permanent_counter(c2, CounterKind::PlusOne, RulesInteger::from(2))
            },
        );
        let warder_p6 = find_card(&game_p6, CardId(1));
        let shock_p6 = find_card(&game_p6, CardId(2));
        game_p6 = advance(
            &game_p6,
            ALICE,
            GameCommand::CastPaid {
                spell: shock_p6,
                target: TargetRef::Object(warder_p6),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        let opt_p6 = resolve_stack_with_auto_choices(&mut game_p6, true, 16);
        assert_eq!(
            opt_p6,
            vec![true],
            "Pooled counter removal of 3 from [1, 2] + sacrifice 2 creatures must be offered and succeed"
        );
        assert_eq!(
            game_p6
                .execution()
                .battlefield_marked_damage(warder_p6)
                .unwrap_or_else(|| RulesInteger::from(0)),
            RulesInteger::from(2)
        );

        // Case 4 (P1 #5): Pooled counter execution followed by singular counter removal must
        // execute a solver-feasible allocation (taking 1 from B instead of greedily taking 1 from A).
        let ward_pool1_then_sing2 = compile_custom(
            &vocab,
            "Pooled Then Singular Warder",
            Some("{2}{G}"),
            "Creature — Hydra",
            "Ward—Remove a +1/+1 counter from among creatures you control, Remove two +1/+1 counters from a creature you control.",
            Some("3"),
            Some("3"),
        );
        let mut game_p5 = setup_game_with_post_setup(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    ward_pool1_then_sing2,
                ),
                seed(2, ALICE, ObjectDestination::Hand, shock.clone()),
                // Creature A (lower ObjectId) has 2 counters; Creature B (higher ObjectId) has 1.
                seed(
                    3,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
                seed(
                    4,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
            ],
            vec![(ALICE, vec![(ManaType::Red, 1)])],
            20,
            Step::PrecombatMain,
            |game| {
                let c_a = find_card(game, CardId(3));
                let c_b = find_card(game, CardId(4));
                game.seed_permanent_counter(c_a, CounterKind::PlusOne, RulesInteger::from(2))?;
                game.seed_permanent_counter(c_b, CounterKind::PlusOne, RulesInteger::from(1))
            },
        );
        let warder_p5 = find_card(&game_p5, CardId(1));
        let shock_p5 = find_card(&game_p5, CardId(2));
        let c_a_p5 = find_card(&game_p5, CardId(3));
        let c_b_p5 = find_card(&game_p5, CardId(4));
        game_p5 = advance(
            &game_p5,
            ALICE,
            GameCommand::CastPaid {
                spell: shock_p5,
                target: TargetRef::Object(warder_p5),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        let opt_p5 = resolve_stack_with_auto_choices(&mut game_p5, true, 16);
        assert_eq!(
            opt_p5,
            vec![true],
            "Pooled remove-1 + singular remove-2 with [2, 1] must be offered and succeed"
        );
        assert_eq!(
            game_p5
                .execution()
                .counters_of_kind(c_a_p5, CounterKind::PlusOne),
            RulesInteger::from(0)
        );
        assert_eq!(
            game_p5
                .execution()
                .counters_of_kind(c_b_p5, CounterKind::PlusOne),
            RulesInteger::from(0)
        );
        assert_eq!(
            game_p5
                .execution()
                .battlefield_marked_damage(warder_p5)
                .unwrap_or_else(|| RulesInteger::from(0)),
            RulesInteger::from(2),
            "Pooled execution must take from B so singular remove-2 can remove 2 from A and Shock resolves"
        );

        // Case 5 (P1 #7): Protected counters (`+1/+1 counters can't be removed from creatures`)
        // must NOT be counted as payable for Ward counter-removal costs (CR 118.3).
        let counter_lock = compile_custom(
            &vocab,
            "Counter Lock Enchantment",
            Some("{2}{W}"),
            "Enchantment",
            "+1/+1 counters can't be removed from creatures you control.",
            None,
            None,
        );
        let ward_remove1 = compile_custom(
            &vocab,
            "Single Counter Warder",
            Some("{2}{G}"),
            "Creature — Beast",
            "Ward—Remove a +1/+1 counter from a creature you control.",
            Some("3"),
            Some("3"),
        );
        let mut game_p7 = setup_game_with_post_setup(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    ward_remove1,
                ),
                seed(2, ALICE, ObjectDestination::Hand, shock.clone()),
                seed(
                    3,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
                seed(
                    4,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    counter_lock,
                ),
            ],
            vec![(ALICE, vec![(ManaType::Red, 1)])],
            20,
            Step::PrecombatMain,
            |game| {
                let c = find_card(game, CardId(3));
                game.seed_permanent_counter(c, CounterKind::PlusOne, RulesInteger::from(2))
            },
        );
        let warder_p7 = find_card(&game_p7, CardId(1));
        let shock_p7 = find_card(&game_p7, CardId(2));
        game_p7 = advance(
            &game_p7,
            ALICE,
            GameCommand::CastPaid {
                spell: shock_p7,
                target: TargetRef::Object(warder_p7),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        let opt_p7 = resolve_stack_with_auto_choices(&mut game_p7, true, 16);
        assert_eq!(
            opt_p7,
            vec![false],
            "Protected +1/+1 counters must NOT allow Take on Ward counter-removal cost (CR 118.3)"
        );
        assert_eq!(
            game_p7
                .execution()
                .battlefield_marked_damage(warder_p7)
                .unwrap_or_else(|| RulesInteger::from(0)),
            RulesInteger::from(0)
        );

        // Case 6 (P1 #5 counter-kind allocation): Bear holds 1 +1/+1 counter and 1 quest counter.
        // `Ward—Remove a counter from a creature you control, Remove a +1/+1 counter from a creature you control`
        // Step 1 MUST remove the quest counter (preserving +1/+1 for Step 2), and Shock resolves!
        let ward_any_then_plus1 = compile_custom(
            &vocab,
            "Mixed Counter Warder",
            Some("{2}{G}"),
            "Creature — Beast",
            "Ward—Remove a counter from a creature you control, Remove a +1/+1 counter from a creature you control.",
            Some("3"),
            Some("3"),
        );
        let mut game_c6 = setup_game_with_post_setup(
            vocab.clone(),
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    ward_any_then_plus1,
                ),
                seed(2, ALICE, ObjectDestination::Hand, shock.clone()),
                seed(
                    3,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear.clone(),
                ),
            ],
            vec![(ALICE, vec![(ManaType::Red, 1)])],
            20,
            Step::PrecombatMain,
            |game| {
                let c = find_card(game, CardId(3));
                game.seed_permanent_counter(c, CounterKind::PlusOne, RulesInteger::from(1))?;
                game.seed_permanent_counter(c, CounterKind::Quest, RulesInteger::from(1))
            },
        );
        let warder_c6 = find_card(&game_c6, CardId(1));
        let shock_c6 = find_card(&game_c6, CardId(2));
        let bear_c6 = find_card(&game_c6, CardId(3));
        game_c6 = advance(
            &game_c6,
            ALICE,
            GameCommand::CastPaid {
                spell: shock_c6,
                target: TargetRef::Object(warder_c6),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        let opt_c6 = resolve_stack_with_auto_choices(&mut game_c6, true, 16);
        assert_eq!(
            opt_c6,
            vec![true],
            "Mixed counter-kind allocation must remove quest counter first, leaving +1/+1 for step 2"
        );
        assert_eq!(
            game_c6
                .execution()
                .counters_of_kind(bear_c6, CounterKind::PlusOne),
            RulesInteger::from(0)
        );
        assert_eq!(
            game_c6
                .execution()
                .counters_of_kind(bear_c6, CounterKind::Quest),
            RulesInteger::from(0)
        );
        assert_eq!(
            game_c6
                .execution()
                .battlefield_marked_damage(warder_c6)
                .unwrap_or_else(|| RulesInteger::from(0)),
            RulesInteger::from(2),
            "Shock must resolve after quest counter and +1/+1 counter are removed in order"
        );

        // Case 7 (P1 #4 sequential pooled tapped eligibility):
        // `Ward—Tap an untapped Elf you control, Remove a +1/+1 counter from among tapped creatures you control`
        // with {Elf (untapped, 0 counters), Bear (untapped, 1 +1/+1 counter)}:
        // Tapping the counterless Elf cannot make Bear tapped, so Take MUST NOT be offered!
        let elf = compile_custom(
            &vocab,
            "Llanowar Elves",
            Some("{G}"),
            "Creature — Elf Druid",
            "",
            Some("1"),
            Some("1"),
        );
        let ward_tap_elf_pool_tapped = compile_custom(
            &vocab,
            "Tapped Pool Warder",
            Some("{2}{G}"),
            "Creature — Beast",
            "Ward—Tap an untapped Elf you control, Remove a +1/+1 counter from among tapped creatures you control.",
            Some("3"),
            Some("3"),
        );
        let mut game_c7 = setup_game_with_post_setup(
            vocab,
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    ward_tap_elf_pool_tapped,
                ),
                seed(2, ALICE, ObjectDestination::Hand, shock),
                seed(
                    3,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    elf,
                ),
                seed(
                    4,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    bear,
                ),
            ],
            vec![(ALICE, vec![(ManaType::Red, 1)])],
            20,
            Step::PrecombatMain,
            |game| {
                let b = find_card(game, CardId(4));
                game.seed_permanent_counter(b, CounterKind::PlusOne, RulesInteger::from(1))
            },
        );
        let warder_c7 = find_card(&game_c7, CardId(1));
        let shock_c7 = find_card(&game_c7, CardId(2));
        game_c7 = advance(
            &game_c7,
            ALICE,
            GameCommand::CastPaid {
                spell: shock_c7,
                target: TargetRef::Object(warder_c7),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        let opt_c7 = resolve_stack_with_auto_choices(&mut game_c7, true, 16);
        assert_eq!(
            opt_c7,
            vec![false],
            "Tapping a counterless Elf must NOT unlock pooled counter removal from an untapped Bear"
        );
        assert_eq!(
            game_c7
                .execution()
                .battlefield_marked_damage(warder_c7)
                .unwrap_or_else(|| RulesInteger::from(0)),
            RulesInteger::from(0)
        );
    });
}

#[test]
fn s3_v7_ward_count_players_with_condition_uses_payer_not_controller() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let forest = compile_custom(
            &vocab,
            "Forest",
            None,
            "Basic Land — Forest",
            "",
            None,
            None,
        );
        let shock = compile_custom(
            &vocab,
            "Shock",
            Some("{R}"),
            "Instant",
            "Shock deals 2 damage to any target.",
            None,
            None,
        );
        let ward_more_lands = compile_custom(
            &vocab,
            "Land Tax Warder",
            Some("{3}{W}"),
            "Creature — Archon",
            "Ward—Pay life equal to the number of opponents who control more lands than you.",
            Some("4"),
            Some("4"),
        );

        // Part A: 3-player game with asymmetric land counts:
        // Alice (Ward payer) controls 1 Forest; Bob (Ward controller) controls 5 Forests;
        // Carol controls 3 Forests.
        // Relative to Bob (controller): 0 opponents have > 5 lands.
        // Relative to Alice (Ward payer): 2 opponents (Bob & Carol) have > 1 land!
        let mut game_a = setup_multiplayer_game(
            vocab.clone(),
            vec![ALICE, BOB, CAROL],
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    ward_more_lands,
                ),
                seed(2, ALICE, ObjectDestination::Hand, shock.clone()),
                // Alice: 1 land
                seed(
                    10,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    forest.clone(),
                ),
                // Bob: 5 lands
                seed(
                    20,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    forest.clone(),
                ),
                seed(
                    21,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    forest.clone(),
                ),
                seed(
                    22,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    forest.clone(),
                ),
                seed(
                    23,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    forest.clone(),
                ),
                seed(
                    24,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    forest.clone(),
                ),
                // Carol: 3 lands
                seed(
                    30,
                    CAROL,
                    ObjectDestination::Battlefield { controller: CAROL },
                    forest.clone(),
                ),
                seed(
                    31,
                    CAROL,
                    ObjectDestination::Battlefield { controller: CAROL },
                    forest.clone(),
                ),
                seed(
                    32,
                    CAROL,
                    ObjectDestination::Battlefield { controller: CAROL },
                    forest,
                ),
            ],
            vec![(ALICE, vec![(ManaType::Red, 1)])],
            20,
            Step::PrecombatMain,
            |_| Ok(()),
        );
        let warder_a = find_card(&game_a, CardId(1));
        let shock_a = find_card(&game_a, CardId(2));
        game_a = advance(
            &game_a,
            ALICE,
            GameCommand::CastPaid {
                spell: shock_a,
                target: TargetRef::Object(warder_a),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        let opt_a = resolve_stack_with_auto_choices(&mut game_a, true, 16);
        assert_eq!(opt_a, vec![true]);
        assert_eq!(
            life_of(&game_a, ALICE),
            RulesInteger::from(18),
            "CR 702.21a: Ward 'opponents who control more lands than you' must count Alice's 2 opponents (Bob=5, Carol=3 > Alice=1 -> pay 2 life), NOT Bob's 0 opponents"
        );
        assert_eq!(
            game_a
                .execution()
                .battlefield_marked_damage(warder_a)
                .unwrap_or_else(|| RulesInteger::from(0)),
            RulesInteger::from(2)
        );

        // Part B: 3-player asymmetric damage-dealt-this-turn Ward cost.
        // Bob controls a creature with "Ward—Pay life equal to the number of opponents who were dealt damage this turn."
        // Alice takes 2 damage from her own Shock targeting herself first (Alice 20 -> 18); neither Bob nor Carol
        // was dealt damage. Relative to Bob (controller): 1 opponent (Alice) was dealt damage.
        // Relative to Alice (Ward payer): 0 opponents were dealt damage -> Alice pays 0 life (stays at 18)!
        let ward_opp_damaged = compile_custom(
            &vocab,
            "Blood Debt Warder",
            Some("{3}{B}"),
            "Creature — Vampire",
            "Ward—Pay life equal to the number of opponents who were dealt damage this turn.",
            Some("4"),
            Some("4"),
        );
        let mut game_b = setup_multiplayer_game(
            vocab,
            vec![ALICE, BOB, CAROL],
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    ward_opp_damaged,
                ),
                seed(2, ALICE, ObjectDestination::Hand, shock.clone()),
                seed(3, ALICE, ObjectDestination::Hand, shock),
            ],
            vec![(ALICE, vec![(ManaType::Red, 2)])],
            20,
            Step::PrecombatMain,
            |_| Ok(()),
        );
        let warder_b = find_card(&game_b, CardId(1));
        let self_shock = find_card(&game_b, CardId(2));
        let ward_shock = find_card(&game_b, CardId(3));
        // Alice shocks herself -> Alice is dealt 2 damage this turn (20 -> 18).
        game_b = advance(
            &game_b,
            ALICE,
            GameCommand::CastPaid {
                spell: self_shock,
                target: TargetRef::Player(ALICE),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        resolve_stack_with_auto_choices(&mut game_b, true, 16);
        assert_eq!(life_of(&game_b, ALICE), RulesInteger::from(18));
        // Now Alice targets Bob's Warder: 0 of Alice's opponents were dealt damage this turn!
        game_b = advance(
            &game_b,
            ALICE,
            GameCommand::CastPaid {
                spell: ward_shock,
                target: TargetRef::Object(warder_b),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        resolve_stack_with_auto_choices(&mut game_b, true, 16);
        assert_eq!(
            life_of(&game_b, ALICE),
            RulesInteger::from(18),
            "CR 702.21a: Ward 'opponents who were dealt damage this turn' must count Alice's 0 damaged opponents (stay at 18), NOT Bob's 1 damaged opponent (Alice)"
        );
        assert_eq!(
            game_b
                .execution()
                .battlefield_marked_damage(warder_b)
                .unwrap_or_else(|| RulesInteger::from(0)),
            RulesInteger::from(2)
        );
    });
}

/// Section 3 (Re-Review v8):
/// Targeted regressions for:
/// - Part A: Ward `VotedRelativeToPlayer` uses Ward payer's vote (NOT controller's vote).
/// - Part B: 2HG teammate exclusion in `PlayersMatchingAnchorComparison` and `OpponentsDealtDamageThisTurn`.
/// - Part C: Inclusive `LifeAtMostHalfStarting` (`<=`) vs strict `LifeLessThanHalfStarting` (`<`) at exact 10/20 life.
#[test]
fn s3_v8_ward_voting_teammates_and_inclusive_half_starting_life() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let shock = compile_custom(
            &vocab,
            "Shock",
            Some("{R}"),
            "Instant",
            "Shock deals 2 damage to any target.",
            None,
            None,
        );
        let vote_spell = compile_custom(
            &vocab,
            "Council's Boon Test",
            Some("{W}"),
            "Sorcery",
            "Will of the council \u{2014} Starting with you, each player votes for grace or condemnation. If grace gets more votes, you gain 4 life.",
            None,
            None,
        );
        let ward_same_vote = compile_custom(
            &vocab,
            "Ballot Warder",
            Some("{3}{U}"),
            "Creature \u{2014} Advisor",
            "Ward\u{2014}Pay life equal to the number of opponents who voted for a choice you voted for.",
            Some("4"),
            Some("4"),
        );

        let resolve_vote_and_ward =
            |votes: [(SeatId, u8); 3], expected_life_after: i64, msg: &str| {
                let mut game = setup_multiplayer_game(
                    Arc::clone(&vocab),
                    vec![ALICE, BOB, CAROL],
                    ALICE,
                    vec![
                        seed(
                            1,
                            BOB,
                            ObjectDestination::Battlefield { controller: BOB },
                            ward_same_vote.clone(),
                        ),
                        seed(2, ALICE, ObjectDestination::Hand, vote_spell.clone()),
                        seed(3, ALICE, ObjectDestination::Hand, shock.clone()),
                    ],
                    vec![(ALICE, vec![(ManaType::White, 1), (ManaType::Red, 1)])],
                    20,
                    Step::PrecombatMain,
                    |_| Ok(()),
                );
                let warder = find_card(&game, CardId(1));
                let council = find_card(&game, CardId(2));
                let bolt = find_card(&game, CardId(3));

                game = advance(
                    &game,
                    ALICE,
                    GameCommand::CastWithResources {
                        spell: council,
                        target: None,
                        payment: spellwake_engine::mana::CastingPayment {
                            mana: Some(spend(&[(ManaType::White, 1)])),
                            ..Default::default()
                        },
                    },
                );
                // Pass priority around to start resolving Council's Boon Test, then answer each vote prompt.
                let vote_map: BTreeMap<SeatId, u8> = votes.into_iter().collect();
                for _ in 0..32 {
                    if let Some(decision) = game.pending_decision() {
                        let RuleFrame::OptionIndex(choice) = decision.frame() else {
                            panic!("expected vote OptionIndex, got {:?}", decision.frame());
                        };
                        let pick = vote_map[&choice.chooser()];
                        game = advance(
                            &game,
                            decision.chooser(),
                            GameCommand::Reply {
                                decision: decision.id(),
                                choice: DecisionReply::OptionIndex(pick),
                            },
                        );
                        continue;
                    }
                    if game.execution().window().entries().is_empty() {
                        break;
                    }
                    game = pass_priority(&game);
                }
                assert!(game.execution().window().entries().is_empty());

                // Now Alice targets Bob's Ballot Warder with Shock.
                game = advance(
                    &game,
                    ALICE,
                    GameCommand::CastPaid {
                        spell: bolt,
                        target: TargetRef::Object(warder),
                        payment: spend(&[(ManaType::Red, 1)]),
                    },
                );
                let opt = resolve_stack_with_auto_choices(&mut game, true, 16);
                assert_eq!(opt, vec![true]);
                assert_eq!(
                    life_of(&game, ALICE),
                    RulesInteger::from(expected_life_after),
                    "{msg}"
                );
                assert_eq!(
                    game.execution()
                        .battlefield_marked_damage(warder)
                        .unwrap_or_else(|| RulesInteger::from(0)),
                    RulesInteger::from(2)
                );
            };

        // Part A1: Alice=0, Bob=1, Carol=0 (grace wins 2-1 -> Alice 20->24).
        // Alice has 1 opponent (Carol) who voted 0 -> Alice pays 1 life (24->23).
        resolve_vote_and_ward(
            [(ALICE, 0), (BOB, 1), (CAROL, 0)],
            23,
            "Part A1: Alice (vote 0) matches opponent Carol (vote 0) -> must pay 1 life (24 -> 23)",
        );

        // Part A2: Alice=0, Bob=1, Carol=1 (condemnation wins 2-1 -> Alice stays at 20).
        // Alice has 0 opponents who voted 0 -> Alice pays 0 life (stays at 20), NOT Bob's 1-2 matches!
        resolve_vote_and_ward(
            [(ALICE, 0), (BOB, 1), (CAROL, 1)],
            20,
            "Part A2: Alice (vote 0) matches 0 opponents while Bob & Carol voted 1 -> must pay 0 life (stay at 20)",
        );

        // Part B: 2HG teammate exclusion (Team 0 = Alice & Carol, Team 1 = Bob & Dave).
        const DAVE: SeatId = SeatId(3);
        let forest = compile_custom(
            &vocab,
            "Forest",
            None,
            "Basic Land \u{2014} Forest",
            "",
            None,
            None,
        );
        let ward_more_lands = compile_custom(
            &vocab,
            "Borderland Warder",
            Some("{3}{G}"),
            "Creature \u{2014} Giant",
            "Ward\u{2014}Pay life equal to the number of opponents who control more lands than you.",
            Some("4"),
            Some("4"),
        );
        let ward_opp_damaged = compile_custom(
            &vocab,
            "Blood Debt Warder",
            Some("{3}{B}"),
            "Creature \u{2014} Vampire",
            "Ward\u{2014}Pay life equal to the number of opponents who were dealt damage this turn.",
            Some("4"),
            Some("4"),
        );
        let thg_cards = vec![
            seed(
                1,
                BOB,
                ObjectDestination::Battlefield { controller: BOB },
                ward_more_lands,
            ),
            seed(
                2,
                BOB,
                ObjectDestination::Battlefield { controller: BOB },
                ward_opp_damaged,
            ),
            seed(3, ALICE, ObjectDestination::Hand, shock.clone()),
            seed(4, ALICE, ObjectDestination::Hand, shock.clone()),
            seed(5, ALICE, ObjectDestination::Hand, shock.clone()),
            // Alice (Team 0): 1 land
            seed(
                10,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                forest.clone(),
            ),
            // Carol (Team 0 — Alice's TEAMMATE!): 5 lands (must NOT count as Alice's opponent!)
            seed(
                20,
                CAROL,
                ObjectDestination::Battlefield { controller: CAROL },
                forest.clone(),
            ),
            seed(
                21,
                CAROL,
                ObjectDestination::Battlefield { controller: CAROL },
                forest.clone(),
            ),
            seed(
                22,
                CAROL,
                ObjectDestination::Battlefield { controller: CAROL },
                forest.clone(),
            ),
            seed(
                23,
                CAROL,
                ObjectDestination::Battlefield { controller: CAROL },
                forest.clone(),
            ),
            seed(
                24,
                CAROL,
                ObjectDestination::Battlefield { controller: CAROL },
                forest.clone(),
            ),
            // Bob (Team 1 — opponent): 4 lands (> Alice's 1 -> counts!)
            seed(
                30,
                BOB,
                ObjectDestination::Battlefield { controller: BOB },
                forest.clone(),
            ),
            seed(
                31,
                BOB,
                ObjectDestination::Battlefield { controller: BOB },
                forest.clone(),
            ),
            seed(
                32,
                BOB,
                ObjectDestination::Battlefield { controller: BOB },
                forest.clone(),
            ),
            seed(
                33,
                BOB,
                ObjectDestination::Battlefield { controller: BOB },
                forest.clone(),
            ),
            // Dave (Team 1 — opponent): 1 land (== Alice's 1 -> does not count)
            seed(
                40,
                DAVE,
                ObjectDestination::Battlefield { controller: DAVE },
                forest,
            ),
        ];
        let bf_order: Vec<CardId> = thg_cards
            .iter()
            .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
            .map(|c| c.card)
            .collect();
        let names = Arc::new(NameRules::literal_names());
        let thg_ctx = GameContext::new(
            "hardening-audit-2hg".into(),
            vocab.rules_revision().into(),
            "0000000000000000000000000000000000000000000000000000000000000000".into(),
            "hardening-audit-2hg-v1".into(),
            "two_headed_giant".into(),
            vocab.id(),
            names.id(),
        )
        .expect("context");
        let mut thg_seed = GameSeed::with_uniform_life(
            vec![ALICE, CAROL, BOB, DAVE],
            ALICE,
            thg_cards,
            bf_order,
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::Red,
                amount: RulesInteger::from(3),
            }],
            RulesInteger::from(30),
            CombatRules::UnrestrictedFreeForAll,
            Arc::clone(&vocab),
            names,
        );
        thg_seed.table_variant = spellwake_engine::variants::TableVariant::TwoHeadedGiant;
        thg_seed.seat_teams = BTreeMap::from([
            (ALICE, spellwake_engine::variants::TeamId(0)),
            (CAROL, spellwake_engine::variants::TeamId(0)),
            (BOB, spellwake_engine::variants::TeamId(1)),
            (DAVE, spellwake_engine::variants::TeamId(1)),
        ]);
        let mut game_2hg = GameState::initialize_scheduled_with_setup(
            GameId(108),
            thg_ctx,
            thg_seed,
            TurnStart {
                number: 4,
                step: Step::PrecombatMain,
            },
            |game| {
                for seat in [ALICE, CAROL, BOB, DAVE] {
                    game.seed_turn_start_control(seat)?;
                }
                Ok(())
            },
        )
        .expect("initialize 2HG game")
        .into_state()
        .with_entropy(spellwake_engine::shuffle::EntropyTape::new(vec![1; 32]));

        let land_warder = find_card(&game_2hg, CardId(1));
        let dmg_warder = find_card(&game_2hg, CardId(2));
        let shock_1 = find_card(&game_2hg, CardId(3));
        let shock_2 = find_card(&game_2hg, CardId(4));
        let shock_3 = find_card(&game_2hg, CardId(5));

        // 2HG helper: in shared-team priority, pass for whichever seat currently needs to pass.
        let resolve_2hg = |g: &mut GameState| {
            for _ in 0..32 {
                if let Some(decision) = g.pending_decision() {
                    let reply = match decision.frame() {
                        RuleFrame::OptionalEffect(_) => {
                            DecisionReply::OptionalEffect(OptionalEffectChoice::Take)
                        }
                        other => panic!("unexpected 2HG decision: {other:?}"),
                    };
                    *g = advance(
                        g,
                        decision.chooser(),
                        GameCommand::Reply {
                            decision: decision.id(),
                            choice: reply,
                        },
                    );
                    continue;
                }
                if g.execution().window().entries().is_empty() {
                    break;
                }
                let passer = [ALICE, CAROL, BOB, DAVE]
                    .into_iter()
                    .find(|&seat| {
                        g.clone()
                            .advance(GameInput {
                                basis: g.basis().clone(),
                                actor: seat,
                                command: GameCommand::Pass,
                            })
                            .is_ok()
                    })
                    .expect("some 2HG seat must be able to pass priority");
                *g = advance(g, passer, GameCommand::Pass);
            }
            assert!(g.execution().window().entries().is_empty());
        };

        // Alice targets Bob's Borderland Warder: only Bob (4 > 1) counts as opponent, NOT teammate Carol (5 > 1)!
        game_2hg = advance(
            &game_2hg,
            ALICE,
            GameCommand::CastPaid {
                spell: shock_1,
                target: TargetRef::Object(land_warder),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        resolve_2hg(&mut game_2hg);
        assert_eq!(
            life_of(&game_2hg, ALICE),
            RulesInteger::from(29),
            "2HG CR 102.3: Ward 'opponents who control more lands than you' must exclude teammate Carol (5 lands) and count only Bob (4 lands) -> pay 1 life (30 -> 29)"
        );

        // Alice shocks her teammate Carol (Team 0 life 29 -> 27; Carol dealt damage this turn).
        game_2hg = advance(
            &game_2hg,
            ALICE,
            GameCommand::CastPaid {
                spell: shock_2,
                target: TargetRef::Player(CAROL),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        resolve_2hg(&mut game_2hg);
        assert_eq!(life_of(&game_2hg, ALICE), RulesInteger::from(27));

        // Now Alice targets Bob's Blood Debt Warder: teammate Carol was dealt damage, NOT opponents Bob/Dave -> pay 0!
        game_2hg = advance(
            &game_2hg,
            ALICE,
            GameCommand::CastPaid {
                spell: shock_3,
                target: TargetRef::Object(dmg_warder),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        resolve_2hg(&mut game_2hg);
        assert_eq!(
            life_of(&game_2hg, ALICE),
            RulesInteger::from(27),
            "2HG CR 102.3: Ward 'opponents who were dealt damage this turn' must exclude teammate Carol -> pay 0 life (stay at 27)"
        );

        // Part C: Inclusive `LifeAtMostHalfStarting` (<=) vs strict `LifeLessThanHalfStarting` (<) at exact 10/20 life.
        let burn_10 = compile_custom(
            &vocab,
            "Ten Bolt",
            Some("{R}"),
            "Instant",
            "Ten Bolt deals 10 damage to target player.",
            None,
            None,
        );
        let burn_9 = compile_custom(
            &vocab,
            "Nine Bolt",
            Some("{R}"),
            "Instant",
            "Nine Bolt deals 9 damage to target player.",
            None,
            None,
        );
        let ward_at_most_half = compile_custom(
            &vocab,
            "Inclusive Half Warder",
            Some("{3}{B}"),
            "Creature \u{2014} Horror",
            "Ward\u{2014}Pay life equal to the number of opponents whose life total is less than or equal to half their starting life total.",
            Some("4"),
            Some("4"),
        );
        let ward_strict_below_half = compile_custom(
            &vocab,
            "Strict Half Warder",
            Some("{3}{B}"),
            "Creature \u{2014} Horror",
            "Ward\u{2014}Pay life equal to the number of opponents whose life total is less than half their starting life total.",
            Some("4"),
            Some("4"),
        );
        let mut game_c = setup_multiplayer_game(
            vocab,
            vec![ALICE, BOB, CAROL],
            ALICE,
            vec![
                seed(
                    1,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    ward_at_most_half,
                ),
                seed(
                    2,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    ward_strict_below_half,
                ),
                seed(3, ALICE, ObjectDestination::Hand, burn_10),
                seed(4, ALICE, ObjectDestination::Hand, burn_9),
                seed(5, ALICE, ObjectDestination::Hand, shock.clone()),
                seed(6, ALICE, ObjectDestination::Hand, shock),
            ],
            vec![(ALICE, vec![(ManaType::Red, 4)])],
            20,
            Step::PrecombatMain,
            |_| Ok(()),
        );
        let inc_warder = find_card(&game_c, CardId(1));
        let strict_warder = find_card(&game_c, CardId(2));
        let b10 = find_card(&game_c, CardId(3));
        let b9 = find_card(&game_c, CardId(4));
        let s1 = find_card(&game_c, CardId(5));
        let s2 = find_card(&game_c, CardId(6));

        // Drop Bob to exact 10/20 (half starting life) and Carol to 11/20.
        game_c = advance(
            &game_c,
            ALICE,
            GameCommand::CastPaid {
                spell: b10,
                target: TargetRef::Player(BOB),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        resolve_stack_with_auto_choices(&mut game_c, true, 16);
        game_c = advance(
            &game_c,
            ALICE,
            GameCommand::CastPaid {
                spell: b9,
                target: TargetRef::Player(CAROL),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        resolve_stack_with_auto_choices(&mut game_c, true, 16);
        assert_eq!(life_of(&game_c, BOB), RulesInteger::from(10));
        assert_eq!(life_of(&game_c, CAROL), RulesInteger::from(11));

        // Inclusive `<= half starting life`: Bob at 10/20 MUST count -> Alice pays 1 life (20 -> 19).
        game_c = advance(
            &game_c,
            ALICE,
            GameCommand::CastPaid {
                spell: s1,
                target: TargetRef::Object(inc_warder),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        let opt_inc = resolve_stack_with_auto_choices(&mut game_c, true, 16);
        assert_eq!(opt_inc, vec![true]);
        assert_eq!(
            life_of(&game_c, ALICE),
            RulesInteger::from(19),
            "Inclusive 'less than or equal to half their starting life total' must count Bob at 10/20 -> pay 1 life (20 -> 19)"
        );

        // Strict `< half starting life`: Bob at 10/20 must NOT count -> Alice pays 0 life (stays at 19).
        game_c = advance(
            &game_c,
            ALICE,
            GameCommand::CastPaid {
                spell: s2,
                target: TargetRef::Object(strict_warder),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        let opt_strict = resolve_stack_with_auto_choices(&mut game_c, true, 16);
        assert_eq!(opt_strict, vec![true]);
        assert_eq!(
            life_of(&game_c, ALICE),
            RulesInteger::from(19),
            "Strict 'less than half their starting life total' must NOT count Bob at 10/20 -> pay 0 life (stay at 19)"
        );

        // Part D: Direct `AnyOpponent` inclusive half-starting-life condition (`condition.rs`) at exact 10/20 life.
        let direct_inclusive_spell = compile_custom(
            &full_vocab(),
            "Threshold Harvest",
            Some("{W}"),
            "Sorcery",
            "If an opponent has less than or equal to half their starting life total, you gain 3 life.",
            None,
            None,
        );
        let vocab_d = full_vocab();
        let mut game_d = setup_multiplayer_game(
            Arc::clone(&vocab_d),
            vec![ALICE, BOB, CAROL],
            ALICE,
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Hand,
                    compile_custom(
                        &vocab_d,
                        "Ten Bolt",
                        Some("{R}"),
                        "Instant",
                        "Ten Bolt deals 10 damage to target player.",
                        None,
                        None,
                    ),
                ),
                seed(2, ALICE, ObjectDestination::Hand, direct_inclusive_spell),
            ],
            vec![(ALICE, vec![(ManaType::Red, 1), (ManaType::White, 1)])],
            20,
            Step::PrecombatMain,
            |_| Ok(()),
        );
        let d_b10 = find_card(&game_d, CardId(1));
        let d_harvest = find_card(&game_d, CardId(2));
        game_d = advance(
            &game_d,
            ALICE,
            GameCommand::CastPaid {
                spell: d_b10,
                target: TargetRef::Player(BOB),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        resolve_stack_with_auto_choices(&mut game_d, true, 16);
        assert_eq!(life_of(&game_d, BOB), RulesInteger::from(10));
        game_d = advance(
            &game_d,
            ALICE,
            GameCommand::CastWithResources {
                spell: d_harvest,
                target: None,
                payment: spellwake_engine::mana::CastingPayment {
                    mana: Some(spend(&[(ManaType::White, 1)])),
                    ..Default::default()
                },
            },
        );
        resolve_stack_with_auto_choices(&mut game_d, true, 16);
        assert_eq!(
            life_of(&game_d, ALICE),
            RulesInteger::from(23),
            "Direct AnyOpponent LifeAtMostHalfStarting condition must evaluate <= at exact 10/20 (gain 3 life: 20 -> 23)"
        );

        // Part E: Non-Ward all-players count (`opponents_only: false`) in 2HG MUST include qualifying teammate.
        let all_players_below_half = compile_custom(
            &vocab_d,
            "Team Lifeline",
            Some("{W}"),
            "Sorcery",
            "You gain X life, where X is the number of players whose life total is less than half their starting life total.",
            None,
            None,
        );
        let self_burn_16 = compile_custom(
            &vocab_d,
            "Sixteen Bolt",
            Some("{R}"),
            "Instant",
            "Sixteen Bolt deals 16 damage to target player.",
            None,
            None,
        );
        let e_cards = vec![
            seed(1, ALICE, ObjectDestination::Hand, self_burn_16),
            seed(2, ALICE, ObjectDestination::Hand, all_players_below_half),
        ];
        let e_names = Arc::new(NameRules::literal_names());
        let e_ctx = GameContext::new(
            "hardening-audit-2hg-all-players".into(),
            vocab_d.rules_revision().into(),
            "0000000000000000000000000000000000000000000000000000000000000000".into(),
            "hardening-audit-2hg-e-v1".into(),
            "two_headed_giant".into(),
            vocab_d.id(),
            e_names.id(),
        )
        .expect("context");
        let mut e_seed = GameSeed::with_uniform_life(
            vec![ALICE, CAROL, BOB, DAVE],
            ALICE,
            e_cards,
            vec![],
            vec![
                FloatingMana {
                    player: ALICE,
                    mana_type: ManaType::Red,
                    amount: RulesInteger::from(1),
                },
                FloatingMana {
                    player: ALICE,
                    mana_type: ManaType::White,
                    amount: RulesInteger::from(1),
                },
            ],
            RulesInteger::from(30),
            CombatRules::UnrestrictedFreeForAll,
            Arc::clone(&vocab_d),
            e_names,
        );
        e_seed.table_variant = spellwake_engine::variants::TableVariant::TwoHeadedGiant;
        e_seed.seat_teams = BTreeMap::from([
            (ALICE, spellwake_engine::variants::TeamId(0)),
            (CAROL, spellwake_engine::variants::TeamId(0)),
            (BOB, spellwake_engine::variants::TeamId(1)),
            (DAVE, spellwake_engine::variants::TeamId(1)),
        ]);
        let mut game_e = GameState::initialize_scheduled_with_setup(
            GameId(109),
            e_ctx,
            e_seed,
            TurnStart {
                number: 4,
                step: Step::PrecombatMain,
            },
            |game| {
                for seat in [ALICE, CAROL, BOB, DAVE] {
                    game.seed_turn_start_control(seat)?;
                }
                Ok(())
            },
        )
        .expect("initialize 2HG all-players game")
        .into_state()
        .with_entropy(spellwake_engine::shuffle::EntropyTape::new(vec![1; 32]));
        let e_burn = find_card(&game_e, CardId(1));
        let e_lifeline = find_card(&game_e, CardId(2));
        // Drop Team 0 (Alice & Carol) from 30 -> 14 (< half of 30 = 15); Team 1 stays at 30.
        game_e = advance(
            &game_e,
            ALICE,
            GameCommand::CastPaid {
                spell: e_burn,
                target: TargetRef::Player(ALICE),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        resolve_2hg(&mut game_e);
        assert_eq!(life_of(&game_e, ALICE), RulesInteger::from(14));
        assert_eq!(life_of(&game_e, CAROL), RulesInteger::from(14));
        // Both Alice AND teammate Carol are below half starting life -> X = 2 -> Team 0 gains 2 (14 -> 16), NOT 1 (15)!
        game_e = advance(
            &game_e,
            ALICE,
            GameCommand::CastWithResources {
                spell: e_lifeline,
                target: None,
                payment: spellwake_engine::mana::CastingPayment {
                    mana: Some(spend(&[(ManaType::White, 1)])),
                    ..Default::default()
                },
            },
        );
        resolve_2hg(&mut game_e);
        assert_eq!(
            life_of(&game_e, ALICE),
            RulesInteger::from(16),
            "Non-Ward 'number of players whose life total is less than half their starting life total' in 2HG must count both Alice and teammate Carol (gain 2: 14 -> 16)"
        );

        // Part F: Range of Influence (CR 801) excludes out-of-range opponents from Ward opponent counts.
        // Seating [Alice, Bob, Carol, Dave] with RoI = 1: Alice's in-range opponents are Bob and Dave; Carol (distance 2) is out of range.
        let f_forest = compile_custom(
            &vocab_d,
            "Forest",
            None,
            "Basic Land \u{2014} Forest",
            "",
            None,
            None,
        );
        let f_ward = compile_custom(
            &vocab_d,
            "Borderland Warder",
            Some("{3}{G}"),
            "Creature \u{2014} Giant",
            "Ward\u{2014}Pay life equal to the number of opponents who control more lands than you.",
            Some("4"),
            Some("4"),
        );
        let f_shock = compile_custom(
            &vocab_d,
            "Shock",
            Some("{R}"),
            "Instant",
            "Shock deals 2 damage to any target.",
            None,
            None,
        );
        let f_cards = vec![
            seed(
                1,
                BOB,
                ObjectDestination::Battlefield { controller: BOB },
                f_ward,
            ),
            seed(2, ALICE, ObjectDestination::Hand, f_shock),
            // Alice: 1 land
            seed(
                10,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                f_forest.clone(),
            ),
            // Bob (distance 1, in range): 4 lands (> 1 -> counts!)
            seed(
                20,
                BOB,
                ObjectDestination::Battlefield { controller: BOB },
                f_forest.clone(),
            ),
            seed(
                21,
                BOB,
                ObjectDestination::Battlefield { controller: BOB },
                f_forest.clone(),
            ),
            seed(
                22,
                BOB,
                ObjectDestination::Battlefield { controller: BOB },
                f_forest.clone(),
            ),
            seed(
                23,
                BOB,
                ObjectDestination::Battlefield { controller: BOB },
                f_forest.clone(),
            ),
            // Carol (distance 2, OUT OF RANGE): 5 lands (> 1 -> MUST be excluded!)
            seed(
                30,
                CAROL,
                ObjectDestination::Battlefield { controller: CAROL },
                f_forest.clone(),
            ),
            seed(
                31,
                CAROL,
                ObjectDestination::Battlefield { controller: CAROL },
                f_forest.clone(),
            ),
            seed(
                32,
                CAROL,
                ObjectDestination::Battlefield { controller: CAROL },
                f_forest.clone(),
            ),
            seed(
                33,
                CAROL,
                ObjectDestination::Battlefield { controller: CAROL },
                f_forest.clone(),
            ),
            seed(
                34,
                CAROL,
                ObjectDestination::Battlefield { controller: CAROL },
                f_forest.clone(),
            ),
            // Dave (distance 1, in range): 1 land (== 1 -> does not count)
            seed(
                40,
                DAVE,
                ObjectDestination::Battlefield { controller: DAVE },
                f_forest,
            ),
        ];
        let f_bf: Vec<CardId> = f_cards
            .iter()
            .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
            .map(|c| c.card)
            .collect();
        let f_names = Arc::new(NameRules::literal_names());
        let f_ctx = GameContext::new(
            "hardening-audit-roi".into(),
            vocab_d.rules_revision().into(),
            "0000000000000000000000000000000000000000000000000000000000000000".into(),
            "hardening-audit-roi-v1".into(),
            "roi".into(),
            vocab_d.id(),
            f_names.id(),
        )
        .expect("context");
        let mut f_seed = GameSeed::with_uniform_life(
            vec![ALICE, BOB, CAROL, DAVE],
            ALICE,
            f_cards,
            f_bf,
            vec![FloatingMana {
                player: ALICE,
                mana_type: ManaType::Red,
                amount: RulesInteger::from(1),
            }],
            RulesInteger::from(20),
            CombatRules::UnrestrictedFreeForAll,
            vocab_d,
            f_names,
        );
        f_seed.range_of_influence = Some(1);
        let mut game_f = GameState::initialize_scheduled_with_setup(
            GameId(110),
            f_ctx,
            f_seed,
            TurnStart {
                number: 4,
                step: Step::PrecombatMain,
            },
            |game| {
                for seat in [ALICE, BOB, CAROL, DAVE] {
                    game.seed_turn_start_control(seat)?;
                }
                Ok(())
            },
        )
        .expect("initialize RoI game")
        .into_state()
        .with_entropy(spellwake_engine::shuffle::EntropyTape::new(vec![1; 32]));
        let f_warder = find_card(&game_f, CardId(1));
        let f_bolt = find_card(&game_f, CardId(2));
        game_f = advance(
            &game_f,
            ALICE,
            GameCommand::CastPaid {
                spell: f_bolt,
                target: TargetRef::Object(f_warder),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        let opt_f = resolve_stack_with_auto_choices(&mut game_f, true, 16);
        assert_eq!(opt_f, vec![true]);
        assert_eq!(
            life_of(&game_f, ALICE),
            RulesInteger::from(19),
            "CR 801: With range_of_influence=1, out-of-range Carol (5 lands) must be excluded; only Bob (4 lands) counts -> pay 1 life (20 -> 19)"
        );
    });
}
