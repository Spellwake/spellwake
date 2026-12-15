//! End-to-end regression tests for Wave 3 Stage 3 CR bug batch `29_wave3_batch_10`.
//!
//! Compiles real Oracle texts through `spellwake-oracle-compiler` ->
//! `spellwake-card-programs` (`compile_custom_card`) -> live `GameState` execution,
//! verifying all 3 bug tags:
//! 1. `immediate_cast_auto_targets_instead_of_prompting_caster` (Sword of Once and Future, Extract Brain)
//! 2. `impulse_until_end_of_next_turn_expires_at_turn_start` (Armory Paladin, Bruse Tarl, Roving Rancher)
//! 3. `join_forces_uses_mana_spent_to_cast_instead_of_total_paid` (Minds Aglow, Alliance of Arms)

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardCompiled, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{RulesInteger, creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    combat::{AttackDeclaration, CombatDecision, CombatRules},
    effects::{DecisionReply, LibraryTopReply, Program, ResolutionPaymentReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    mana::{CastingPayment, FloatingMana, ManaAbilityRef, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    setup::GameSeed,
    shuffle::EntropyTape,
    stack_window::WindowPhase,
    targets::TargetRef,
    toolbox::{PromptChoiceReply, ResolvedPromptDomain},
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

fn seed(card: u64, owner: SeatId, destination: ObjectDestination, program: Program) -> SeedCard {
    SeedCard {
        card: CardId(card),
        owner,
        destination,
        program,
    }
}

fn bf(controller: SeatId) -> ObjectDestination {
    ObjectDestination::Battlefield { controller }
}

fn pay(entries: &[(ManaType, i64)]) -> ManaPayment {
    ManaPayment {
        spend: entries
            .iter()
            .map(|&(mana_type, amount)| ManaSpend {
                mana_type,
                amount: RulesInteger::from(amount),
            })
            .collect(),
        from_lots: Default::default(),
    }
}

fn start_game(
    active: SeatId,
    mut cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
) -> GameState {
    let next_id = cards
        .iter()
        .map(|c| c.card.0)
        .max()
        .unwrap_or(0)
        .saturating_add(100);
    for i in 0..30 {
        cards.push(seed(
            next_id + i,
            ALICE,
            ObjectDestination::LibraryBottom,
            Program::creature(None, 1.into(), 1.into(), Default::default()),
        ));
        cards.push(seed(
            next_id + 100 + i,
            BOB,
            ObjectDestination::LibraryBottom,
            Program::creature(None, 1.into(), 1.into(), Default::default()),
        ));
    }
    let vocab = load_vocab();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "release".into(),
        vocab.rules_revision().into(),
        "catalogue".into(),
        "programs".into(),
        "wave3-batch-10-e2e".into(),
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
    let seed_data = GameSeed::with_uniform_life(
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
    GameState::initialize_scheduled(
        GameId(9310),
        context,
        seed_data,
        TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
    )
    .expect("init game")
    .into_state()
    .with_entropy(EntropyTape::new(vec![1; 64]))
}

fn obj(state: &GameState, card: u64) -> ObjectId {
    state
        .execution()
        .window()
        .cards()
        .current_identity(CardId(card))
        .unwrap_or_else(|| panic!("CardId({card}) not found"))
}

fn card_zone(state: &GameState, card: u64) -> ObjectZone {
    let id = obj(state, card);
    state
        .execution()
        .window()
        .cards()
        .get(id)
        .unwrap_or_else(|| panic!("card {card} not found"))
        .zone()
}

fn life_of(game: &GameState, seat: SeatId) -> RulesInteger {
    game.execution()
        .life_total(seat)
        .cloned()
        .unwrap_or_else(|| RulesInteger::from(0))
}

fn hand_size(game: &GameState, seat: SeatId) -> usize {
    let eval = game.execution().evaluated_characteristics().unwrap();
    eval.objects
        .values()
        .filter(|o| o.zone == ObjectZone::Hand(seat))
        .count()
}

fn battlefield_creatures(game: &GameState, controller: SeatId) -> usize {
    let eval = game.execution().evaluated_characteristics().unwrap();
    eval.objects
        .values()
        .filter(|o| {
            o.zone == ObjectZone::Battlefield
                && o.controller == Some(controller)
                && o.defined
                    .types
                    .contains(&spellwake_engine::program::CardType::Creature)
        })
        .count()
}

fn submit(state: &GameState, actor: SeatId, command: GameCommand) -> GameState {
    state
        .advance(GameInput {
            basis: state.basis().clone(),
            actor,
            command: command.clone(),
        })
        .unwrap_or_else(|e| {
            panic!(
                "command {command:?} by {actor:?} failed: {e:?} (phase={:?}, pending={:?})",
                state.execution().window().phase(),
                state.pending_decision()
            )
        })
        .into_state()
}

fn priority_holder(game: &GameState) -> SeatId {
    match game.execution().window().phase() {
        WindowPhase::Priority(PriorityPhase::Ready { holder })
        | WindowPhase::Priority(PriorityPhase::RequiresChecks { candidate: holder }) => holder,
        other => panic!(
            "expected priority, got {other:?}, pending={:?}",
            game.pending_decision()
        ),
    }
}

fn pass_priority(game: GameState) -> GameState {
    let holder = priority_holder(&game);
    submit(&game, holder, GameCommand::Pass)
}

fn reply_decision(state: &GameState, actor: SeatId, choice: DecisionReply) -> GameState {
    let decision = state.pending_decision().expect("pending decision").id();
    submit(state, actor, GameCommand::Reply { decision, choice })
}

fn advance_until(mut game: GameState, target_turn: u64, target_step: Step) -> GameState {
    for _ in 0..400 {
        let pos = game.turn().expect("turn active").position();
        if pos.number == target_turn && pos.step == target_step && game.pending_decision().is_none()
        {
            return game;
        }
        if let Some(decision) = game.pending_decision() {
            let chooser = decision.chooser();
            let reply = match decision.frame() {
                RuleFrame::Combat(CombatDecision::Attackers(_)) => {
                    DecisionReply::DeclareAttackers(Vec::new())
                }
                RuleFrame::Combat(CombatDecision::Blockers(_)) => {
                    DecisionReply::DeclareBlockers(Vec::new())
                }
                other => panic!("unexpected decision while advancing turns: {other:?}"),
            };
            game = reply_decision(&game, chooser, reply);
        } else {
            game = pass_priority(game);
        }
    }
    panic!(
        "did not reach turn {target_turn} step {target_step:?}; stuck at {:?}",
        game.turn().map(|t| t.position())
    );
}

// ============================================================================
// Tag 1: immediate_cast_auto_targets_instead_of_prompting_caster
// ============================================================================

#[test]
fn sword_of_once_and_future_prompts_caster_for_graveyard_spell_target() {
    let sword = compile_program(
        "Sword of Once and Future",
        Some("{3}"),
        "Artifact — Equipment",
        "Equipped creature gets +2/+2 and has protection from blue and from black.\nWhenever equipped creature deals combat damage to a player, surveil 2. Then you may cast an instant or sorcery spell with mana value 2 or less from your graveyard without paying its mana cost. If that spell would be put into your graveyard, exile it instead.\nEquip {2}",
        None,
    );
    let bear = compile_program(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );
    let bolt = compile_program(
        "Lightning Bolt",
        Some("{R}"),
        "Instant",
        "Lightning Bolt deals 3 damage to any target.",
        None,
    );

    let equip_id = sword.activated[0].id;
    let mut game = start_game(
        ALICE,
        vec![
            seed(1, ALICE, bf(ALICE), bear),
            seed(2, ALICE, bf(ALICE), sword),
            seed(3, ALICE, ObjectDestination::Graveyard, bolt),
        ],
        &[(ALICE, ManaType::Colourless, 2)],
    );

    // Equip Sword of Once and Future onto Grizzly Bears.
    let bear_id = obj(&game, 1);
    let sword_id = obj(&game, 2);
    let bolt_id = obj(&game, 3);
    game = submit(
        &game,
        ALICE,
        GameCommand::ActivateAbility {
            source: sword_id,
            ability: equip_id,
            target: TargetRef::Object(bear_id),
            payment: Some(pay(&[(ManaType::Colourless, 2)])),
        },
    );
    game = pass_priority(game);
    game = pass_priority(game);

    // Advance to Declare Attackers and attack Bob with the equipped Bear (4/4).
    for _ in 0..40 {
        if let Some(pending) = game.pending_decision()
            && matches!(
                pending.frame(),
                RuleFrame::Combat(CombatDecision::Attackers(_))
            )
        {
            let chooser = pending.chooser();
            game = reply_decision(
                &game,
                chooser,
                DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                    attacker: bear_id,
                    defender: BOB,
                    defending_planeswalker: None,
                }]),
            );
            break;
        }
        game = pass_priority(game);
    }

    // Drive through Declare Blockers (no blockers), Combat Damage, Sword trigger, Surveil 2,
    // ImmediateCast card choice, AND verify we receive a Targets prompt for Lightning Bolt!
    let mut saw_target_prompt = false;
    for _ in 0..80 {
        if let Some(pending) = game.pending_decision() {
            let chooser = pending.chooser();
            match pending.frame() {
                RuleFrame::Combat(CombatDecision::Blockers(_)) => {
                    game =
                        reply_decision(&game, chooser, DecisionReply::DeclareBlockers(Vec::new()));
                }
                RuleFrame::LibraryTop(req) => {
                    let top_first = req.domain_top_first().to_vec();
                    game = reply_decision(
                        &game,
                        chooser,
                        DecisionReply::LibraryTop(LibraryTopReply::Surveil {
                            top_first,
                            to_graveyard: Vec::new(),
                        }),
                    );
                }
                RuleFrame::PromptChoice(p) => match &p.domain {
                    ResolvedPromptDomain::Objects { candidates, .. } => {
                        assert!(
                            candidates.contains(&bolt_id),
                            "ImmediateCast must offer Lightning Bolt; got {candidates:?}"
                        );
                        game = reply_decision(
                            &game,
                            chooser,
                            DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![bolt_id])),
                        );
                    }
                    ResolvedPromptDomain::Targets {
                        candidates,
                        min,
                        max,
                    } => {
                        assert_eq!(*min, 1);
                        assert_eq!(*max, 1);
                        assert_eq!(chooser, ALICE);
                        assert!(
                            candidates.contains(&TargetRef::Player(BOB)),
                            "target domain must include Bob; got {candidates:?}"
                        );
                        assert!(
                            candidates.contains(&TargetRef::Player(ALICE)),
                            "target domain must include Alice; got {candidates:?}"
                        );
                        saw_target_prompt = true;
                        game = reply_decision(
                            &game,
                            chooser,
                            DecisionReply::PromptChoice(PromptChoiceReply::Targets(vec![
                                TargetRef::Player(BOB),
                            ])),
                        );
                    }
                    other => panic!("unexpected PromptChoice domain: {other:?}"),
                },
                other => panic!("unexpected decision during Sword trigger: {other:?}"),
            }
        } else {
            if saw_target_prompt && game.execution().window().entries().is_empty() {
                break;
            }
            game = pass_priority(game);
        }
    }

    assert!(
        saw_target_prompt,
        "Sword of Once and Future's ImmediateCast MUST prompt Alice to choose Lightning Bolt's target"
    );
    // Bear dealt 4 combat damage + Lightning Bolt dealt 3 damage = 7 total damage to Bob (20 -> 13).
    assert_eq!(life_of(&game, BOB), RulesInteger::from(13));
    assert_eq!(
        life_of(&game, ALICE),
        RulesInteger::from(20),
        "Alice must NOT bolt herself"
    );
}

#[test]
fn extract_brain_prompts_caster_for_target_of_stolen_spell() {
    let extract_brain = compile_program(
        "Extract Brain",
        Some("{X}{U}{B}"),
        "Sorcery",
        "Target opponent reveals X cards from their hand and you choose one of them. You may cast that card without paying its mana cost.",
        None,
    );
    let bolt = compile_program(
        "Lightning Bolt",
        Some("{R}"),
        "Instant",
        "Lightning Bolt deals 3 damage to any target.",
        None,
    );

    let mut game = start_game(
        ALICE,
        vec![
            seed(1, ALICE, ObjectDestination::Hand, extract_brain),
            seed(2, BOB, ObjectDestination::Hand, bolt),
        ],
        &[
            (ALICE, ManaType::Blue, 1),
            (ALICE, ManaType::Black, 1),
            (ALICE, ManaType::Colourless, 1),
        ],
    );

    let extract_id = obj(&game, 1);
    let bolt_id = obj(&game, 2);

    game = submit(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: extract_id,
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                chosen_x: Some(RulesInteger::from(1)),
                mana: Some(pay(&[
                    (ManaType::Blue, 1),
                    (ManaType::Black, 1),
                    (ManaType::Colourless, 1),
                ])),
                ..Default::default()
            },
        },
    );

    let mut saw_target_prompt = false;
    for _ in 0..40 {
        if let Some(pending) = game.pending_decision() {
            let chooser = pending.chooser();
            match pending.frame() {
                RuleFrame::PromptChoice(p) => match &p.domain {
                    ResolvedPromptDomain::Objects { candidates, .. } => {
                        let pick = if candidates.contains(&bolt_id) {
                            vec![bolt_id]
                        } else {
                            vec![candidates[0]]
                        };
                        game = reply_decision(
                            &game,
                            chooser,
                            DecisionReply::PromptChoice(PromptChoiceReply::Objects(pick)),
                        );
                    }
                    ResolvedPromptDomain::Targets {
                        candidates,
                        min,
                        max,
                    } => {
                        assert_eq!(*min, 1);
                        assert_eq!(*max, 1);
                        assert_eq!(chooser, ALICE);
                        assert!(candidates.contains(&TargetRef::Player(BOB)));
                        assert!(candidates.contains(&TargetRef::Player(ALICE)));
                        saw_target_prompt = true;
                        game = reply_decision(
                            &game,
                            chooser,
                            DecisionReply::PromptChoice(PromptChoiceReply::Targets(vec![
                                TargetRef::Player(BOB),
                            ])),
                        );
                    }
                    other => panic!("unexpected PromptChoice domain: {other:?}"),
                },
                other => panic!("unexpected decision during Extract Brain: {other:?}"),
            }
        } else {
            if saw_target_prompt && game.execution().window().entries().is_empty() {
                break;
            }
            game = pass_priority(game);
        }
    }

    assert!(
        saw_target_prompt,
        "Extract Brain's ImmediateCast MUST prompt Alice to choose Lightning Bolt's target"
    );
    assert_eq!(
        life_of(&game, BOB),
        RulesInteger::from(17),
        "Bob must take 3 damage from his stolen Lightning Bolt"
    );
    assert_eq!(
        life_of(&game, ALICE),
        RulesInteger::from(20),
        "Alice must NOT auto-target herself"
    );
}

// ============================================================================
// Tag 2: impulse_until_end_of_next_turn_expires_at_turn_start
// ============================================================================

#[test]
fn armory_paladin_impulse_until_end_of_next_turn_persists_through_turn_3() {
    let paladin = compile_program(
        "Armory Paladin",
        Some("{2}{R}{W}"),
        "Creature — Human Knight",
        "Trample\nWhenever an Aura or Equipment you control enters, exile the top card of your library. Until the end of your next turn, you may play that card.",
        Some(("3", "3")),
    );
    let equipment = compile_program(
        "Short Sword",
        Some("{1}"),
        "Artifact — Equipment",
        "Equipped creature gets +1/+1.\nEquip {1}",
        None,
    );
    let bolt = compile_program(
        "Lightning Bolt",
        Some("{R}"),
        "Instant",
        "Lightning Bolt deals 3 damage to any target.",
        None,
    );

    let mut game = start_game(
        ALICE,
        vec![
            seed(1, ALICE, bf(ALICE), paladin),
            seed(2, ALICE, ObjectDestination::Hand, equipment),
            seed(3, ALICE, ObjectDestination::LibraryTop, bolt),
        ],
        &[(ALICE, ManaType::Colourless, 1)],
    );

    let eq_id = obj(&game, 2);
    game = submit(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: eq_id,
            payment: Some(pay(&[(ManaType::Colourless, 1)])),
        },
    );

    // Resolve equipment + Armory Paladin's ETB trigger.
    for _ in 0..10 {
        if game.execution().window().entries().is_empty() {
            break;
        }
        game = pass_priority(game);
    }

    let bolt_id = obj(&game, 3);
    assert_eq!(
        card_zone(&game, 3),
        ObjectZone::Exile,
        "Armory Paladin must exile the top card of Alice's library"
    );
    assert!(
        game.execution().may_play_from_exile(bolt_id, ALICE),
        "Turn 1 (Alice): exiled card must be playable"
    );

    // Advance to Turn 2 (Bob's turn).
    game = advance_until(game, 2, Step::PrecombatMain);
    assert!(
        game.execution().may_play_from_exile(bolt_id, ALICE),
        "Turn 2 (Bob): exiled card must still be playable"
    );

    // Advance to Turn 3 (Alice's next turn).
    game = advance_until(game, 3, Step::PrecombatMain);
    assert!(
        game.execution().may_play_from_exile(bolt_id, ALICE),
        "Turn 3 (Alice's next turn): exiled card MUST still be playable until end of this turn (CR 611.2a)"
    );

    // Advance to Turn 4 (Bob's next turn): permission must have expired at end of Turn 3.
    game = advance_until(game, 4, Step::PrecombatMain);
    assert!(
        !game.execution().may_play_from_exile(bolt_id, ALICE),
        "Turn 4 (after Alice's next turn): play permission must have expired"
    );
}

#[test]
fn bruse_tarl_roving_rancher_nonland_exile_castable_on_next_turn() {
    let bruse = compile_program(
        "Bruse Tarl, Roving Rancher",
        Some("{2}{R}{W}"),
        "Legendary Creature — Human Warrior",
        "Oxen you control have double strike.\nWhenever Bruse Tarl, Roving Rancher enters or attacks, exile the top card of your library. If it's a land card, create a 2/2 white Ox creature token. Otherwise, you may cast it until the end of your next turn.",
        Some(("4", "3")),
    );
    let bolt = compile_program(
        "Lightning Bolt",
        Some("{R}"),
        "Instant",
        "Lightning Bolt deals 3 damage to any target.",
        None,
    );
    let mountain = compile_program(
        "Mountain",
        None,
        "Basic Land — Mountain",
        "{T}: Add {R}.",
        None,
    );

    let mut game = start_game(
        ALICE,
        vec![
            seed(1, ALICE, ObjectDestination::Hand, bruse),
            seed(2, ALICE, ObjectDestination::LibraryTop, bolt),
            seed(3, ALICE, bf(ALICE), mountain),
        ],
        &[
            (ALICE, ManaType::Red, 1),
            (ALICE, ManaType::White, 1),
            (ALICE, ManaType::Colourless, 2),
        ],
    );

    let bruse_id = obj(&game, 1);
    game = submit(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: bruse_id,
            payment: Some(pay(&[
                (ManaType::Red, 1),
                (ManaType::White, 1),
                (ManaType::Colourless, 2),
            ])),
        },
    );

    for _ in 0..10 {
        if game.execution().window().entries().is_empty() {
            break;
        }
        game = pass_priority(game);
    }

    let bolt_id = obj(&game, 2);
    assert_eq!(
        card_zone(&game, 2),
        ObjectZone::Exile,
        "Bruse Tarl ETB must exile Lightning Bolt"
    );

    // Advance to Turn 2 (Bob), then Turn 3 (Alice's next turn, PrecombatMain).
    game = advance_until(game, 2, Step::PrecombatMain);
    assert!(game.execution().may_play_from_exile(bolt_id, ALICE));

    game = advance_until(game, 3, Step::PrecombatMain);
    assert!(
        game.execution().may_play_from_exile(bolt_id, ALICE),
        "Turn 3 (Alice's next turn): Bruse Tarl's exiled nonland card MUST still be castable"
    );

    // Tap Mountain for {R} and actually cast Lightning Bolt from exile on Turn 3!
    let mountain_id = obj(&game, 3);
    game = submit(
        &game,
        ALICE,
        GameCommand::ActivateMana {
            source: mountain_id,
            ability: ManaAbilityRef::BasicLand(spellwake_engine::land::BasicLandType::Mountain),
        },
    );

    game = submit(
        &game,
        ALICE,
        GameCommand::CastPaid {
            spell: bolt_id,
            target: TargetRef::Player(BOB),
            payment: pay(&[(ManaType::Red, 1)]),
        },
    );

    game = pass_priority(game);
    game = pass_priority(game);
    assert_eq!(life_of(&game, BOB), RulesInteger::from(17));
}

// ============================================================================
// Tag 3: join_forces_uses_mana_spent_to_cast_instead_of_total_paid
// ============================================================================

fn resolve_join_forces_payments(mut game: GameState, alice_pay: i64, bob_pay: i64) -> GameState {
    for _ in 0..40 {
        if let Some(pending) = game.pending_decision() {
            let chooser = pending.chooser();
            match pending.frame() {
                RuleFrame::PromptChoice(p) => match &p.domain {
                    ResolvedPromptDomain::Options { .. } => {
                        let amount = if chooser == ALICE { alice_pay } else { bob_pay };
                        let idx = u8::from(amount == 0);
                        game = reply_decision(
                            &game,
                            chooser,
                            DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![idx])),
                        );
                    }
                    ResolvedPromptDomain::Number { max, .. } => {
                        let amount = if chooser == ALICE { alice_pay } else { bob_pay };
                        assert!(
                            *max >= RulesInteger::from(amount),
                            "Join forces number prompt must allow paying {amount}, got max={max:?}"
                        );
                        game = reply_decision(
                            &game,
                            chooser,
                            DecisionReply::PromptChoice(PromptChoiceReply::Number(
                                RulesInteger::from(amount),
                            )),
                        );
                    }
                    other => panic!("unexpected PromptChoice domain in Join forces: {other:?}"),
                },
                RuleFrame::ResolutionPayment(_) => {
                    let amount = if chooser == ALICE { alice_pay } else { bob_pay };
                    let reply = if amount > 0 {
                        ResolutionPaymentReply::Pay(pay(&[(ManaType::Colourless, amount)]))
                    } else {
                        ResolutionPaymentReply::Decline
                    };
                    game = reply_decision(&game, chooser, DecisionReply::ResolutionPayment(reply));
                }
                RuleFrame::TimestampOrder(order) => {
                    let ids = order.members().iter().map(|m| m.member).collect();
                    game = reply_decision(&game, chooser, DecisionReply::TimestampOrder(ids));
                }
                other => panic!("unexpected decision in Join forces: {other:?}"),
            }
        } else {
            if game.execution().window().entries().is_empty() {
                break;
            }
            game = pass_priority(game);
        }
    }
    game
}

#[test]
fn minds_aglow_join_forces_draws_total_mana_paid_and_supports_over_20() {
    let minds_aglow = compile_program(
        "Minds Aglow",
        Some("{U}"),
        "Sorcery",
        "Join forces — Starting with you, each player may pay any amount of mana. Each player draws X cards, where X is the total amount of mana paid this way.",
        None,
    );

    // Case 1: Alice pays 2, Bob pays 3 -> total 5 cards drawn by each player (not 1!).
    let mut game = start_game(
        ALICE,
        vec![seed(1, ALICE, ObjectDestination::Hand, minds_aglow.clone())],
        &[
            (ALICE, ManaType::Blue, 1),
            (ALICE, ManaType::Colourless, 2),
            (BOB, ManaType::Colourless, 3),
        ],
    );
    let spell_id = obj(&game, 1);
    game = submit(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: spell_id,
            payment: Some(pay(&[(ManaType::Blue, 1)])),
        },
    );

    game = resolve_join_forces_payments(game, 2, 3);
    assert_eq!(
        hand_size(&game, ALICE),
        5,
        "Alice must draw 2 + 3 = 5 cards, not 1"
    );
    assert_eq!(
        hand_size(&game, BOB),
        5,
        "Bob must draw 2 + 3 = 5 cards, not 1"
    );

    // Case 2: Uncapped payment (> 20): Alice pays 22, Bob pays 0 -> each draws 22 cards.
    let mut game2 = start_game(
        ALICE,
        vec![seed(1, ALICE, ObjectDestination::Hand, minds_aglow)],
        &[
            (ALICE, ManaType::Blue, 1),
            (ALICE, ManaType::Colourless, 22),
        ],
    );
    let spell_id2 = obj(&game2, 1);
    game2 = submit(
        &game2,
        ALICE,
        GameCommand::CastUntargeted {
            spell: spell_id2,
            payment: Some(pay(&[(ManaType::Blue, 1)])),
        },
    );

    game2 = resolve_join_forces_payments(game2, 22, 0);
    assert_eq!(
        hand_size(&game2, ALICE),
        22,
        "Alice must draw 22 cards (no 20-mana cap)"
    );
    assert_eq!(
        hand_size(&game2, BOB),
        22,
        "Bob must draw 22 cards (no 20-mana cap)"
    );
}

#[test]
fn alliance_of_arms_join_forces_creates_tokens_equal_to_total_mana_paid() {
    let alliance = compile_program(
        "Alliance of Arms",
        Some("{W}"),
        "Sorcery",
        "Join forces — Starting with you, each player may pay any amount of mana. Each player creates X 1/1 white Soldier creature tokens, where X is the total amount of mana paid this way.",
        None,
    );

    let mut game = start_game(
        ALICE,
        vec![seed(1, ALICE, ObjectDestination::Hand, alliance)],
        &[
            (ALICE, ManaType::White, 1),
            (ALICE, ManaType::Colourless, 2),
            (BOB, ManaType::Colourless, 3),
        ],
    );

    let spell_id = obj(&game, 1);
    game = submit(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: spell_id,
            payment: Some(pay(&[(ManaType::White, 1)])),
        },
    );

    game = resolve_join_forces_payments(game, 2, 3);
    assert_eq!(
        battlefield_creatures(&game, ALICE),
        5,
        "Alice must get 2 + 3 = 5 Soldier tokens, not 1"
    );
    assert_eq!(
        battlefield_creatures(&game, BOB),
        5,
        "Bob must get 2 + 3 = 5 Soldier tokens, not 1"
    );
}
