//! End-to-end regression tests for Stage 3 CR bug cluster `19_cast_copy_recover_morbid_pt`.
//!
//! Compiles real Scryfall Oracle texts through `spellwake-oracle-compiler` ->
//! `spellwake-card-programs` (`compile_custom_card`) -> live `GameState` execution,
//! verifying all 7 bug tags:
//! 1. `immediate_cast_caps_at_one_spell` (Etali, Primal Storm)
//! 2. `copy_spell_missing_interactive_retarget` (Cloven Casting, Reflective Golem)
//! 3. `optional_discard_hand_and_draw_fails_on_empty_hand` (Will of the Jeskai)
//! 4. `recover_checks_controller_instead_of_owner` (Icefall)
//! 5. `reflexive_trigger_checks_wrong_binding_id` (Nimble Hobbit, Anthropede)
//! 6. `morbid_missing_creature_filter` (Grim Reaper's Sprint, Blacksnag Buzzard)
//! 7. `base_pt_filter_checks_current_pt` (Angelic Aberration, Sword of the Squeak)

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardCompiled, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{RulesInteger, creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    combat::{AttackDeclaration, CombatRules},
    effects::{
        CopyTargetChoice, DecisionReply, OptionalEffectChoice, Program, ResolutionPaymentReply,
        SeedCard,
    },
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    mana::{CastMode, CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    setup::GameSeed,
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
        .expect("spawn compiler thread")
        .join()
        .expect("join compiler thread")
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

fn setup_game_at(cards: Vec<SeedCard>, mana: Vec<FloatingMana>, step: Step) -> GameState {
    let vocab = load_vocab();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "release".into(),
        vocab.rules_revision().into(),
        "catalogue".into(),
        "programs".into(),
        "cast-copy-recover-morbid-pt-e2e".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let battlefield_order = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let seed = GameSeed::with_uniform_life(
        vec![ALICE, BOB],
        ALICE,
        cards,
        battlefield_order,
        mana,
        20.into(),
        CombatRules::UnrestrictedFreeForAll,
        vocab,
        names,
    );
    GameState::initialize_scheduled(GameId(2019), context, seed, TurnStart { number: 2, step })
        .expect("init")
        .into_state()
        .with_entropy(spellwake_engine::shuffle::EntropyTape::new(vec![1; 64]))
}

fn setup_game(cards: Vec<SeedCard>, mana: Vec<FloatingMana>) -> GameState {
    setup_game_at(cards, mana, Step::PrecombatMain)
}

fn seed(card: u64, owner: SeatId, destination: ObjectDestination, program: Program) -> SeedCard {
    SeedCard {
        card: CardId(card),
        owner,
        destination,
        program,
    }
}

fn obj(game: &GameState, card: u64) -> ObjectId {
    game.execution()
        .window()
        .cards()
        .current_identity(CardId(card))
        .unwrap_or_else(|| panic!("CardId({card}) not found"))
}

fn zone_of(game: &GameState, card: u64) -> ObjectZone {
    let oid = obj(game, card);
    game.execution()
        .window()
        .cards()
        .get(oid)
        .expect("object exists")
        .zone()
}

fn floating(player: SeatId, mana_type: ManaType, amount: i64) -> FloatingMana {
    FloatingMana {
        player,
        mana_type,
        amount: RulesInteger::from(amount),
    }
}

fn pay(entries: &[(ManaType, i64)]) -> ManaPayment {
    let spend = entries
        .iter()
        .map(|&(mana_type, amount)| ManaSpend {
            mana_type,
            amount: RulesInteger::from(amount),
        })
        .collect();
    ManaPayment {
        spend,
        from_lots: Default::default(),
    }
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

fn submit(game: &GameState, actor: SeatId, command: GameCommand) -> GameState {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command: command.clone(),
    })
    .unwrap_or_else(|e| panic!("command {command:?} by {actor:?} failed: {e:?}"))
    .into_state()
}

fn reply(game: &GameState, choice: DecisionReply) -> GameState {
    let pending = game
        .pending_decision()
        .expect("expected pending decision for reply");
    let id = pending.id();
    let chooser = pending.chooser();
    submit(
        game,
        chooser,
        GameCommand::Reply {
            decision: id,
            choice,
        },
    )
}

fn pass_until_decision_or_empty_stack(mut game: GameState) -> GameState {
    for _ in 0..32 {
        if game.pending_decision().is_some() {
            return game;
        }
        if game.execution().window().entries().is_empty() {
            return game;
        }
        let holder = priority_holder(&game);
        game = submit(&game, holder, GameCommand::Pass);
    }
    game
}

fn pass_both_once(mut game: GameState) -> GameState {
    let first = priority_holder(&game);
    game = submit(&game, first, GameCommand::Pass);
    if game.pending_decision().is_some() {
        return game;
    }
    let second = priority_holder(&game);
    submit(&game, second, GameCommand::Pass)
}

fn advance_to_declare_attackers(mut game: GameState) -> GameState {
    for _ in 0..16 {
        if let Some(d) = game.pending_decision()
            && matches!(d.frame(), RuleFrame::Combat(_))
        {
            return game;
        }
        let holder = priority_holder(&game);
        game = submit(&game, holder, GameCommand::Pass);
    }
    panic!("failed to reach DeclareAttackers combat decision");
}

fn hand_count(game: &GameState, seat: SeatId) -> usize {
    game.execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Hand(seat))
        .count()
}

fn vanilla_creature(name: &str, cost: &str, p: &str, t: &str) -> Program {
    compile_program(name, Some(cost), "Creature — Bear", "", Some((p, t)))
}

fn shock_program() -> Program {
    compile_program(
        "Shock",
        Some("{R}"),
        "Instant",
        "Shock deals 2 damage to any target.",
        None,
    )
}

fn basic_mountain() -> Program {
    compile_program("Mountain", None, "Basic Land — Mountain", "", None)
}

fn fervor_program() -> Program {
    compile_program(
        "Fervor",
        Some("{2}{R}"),
        "Enchantment",
        "Creatures you control have haste.",
        None,
    )
}

// =============================================================================
// 1. `immediate_cast_caps_at_one_spell` — Etali, Primal Storm
// =============================================================================

#[test]
fn e2e_etali_primal_storm_casts_multiple_exiled_spells() {
    let etali = compile_program(
        "Etali, Primal Storm",
        Some("{4}{R}{R}"),
        "Legendary Creature — Elder Dinosaur",
        "Whenever Etali, Primal Storm attacks, exile the top card of each player's library, then you may cast any number of spells from among those cards without paying their mana costs.",
        Some(("6", "6")),
    );
    let bear_a = vanilla_creature("Grizzly Bears", "{1}{G}", "2", "2");
    let bear_b = vanilla_creature("Runeclaw Bear", "{1}{G}", "2", "2");

    let mut game = setup_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                etali,
            ),
            seed(2, ALICE, ObjectDestination::LibraryTop, bear_a),
            seed(3, BOB, ObjectDestination::LibraryTop, bear_b),
            seed(
                4,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                fervor_program(),
            ),
        ],
        vec![],
    );

    let etali_oid = obj(&game, 1);
    game = advance_to_declare_attackers(game);
    game = reply(
        &game,
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker: etali_oid,
            defender: BOB,
            defending_planeswalker: None,
        }]),
    );
    // Pass priority so Etali's attack trigger begins resolving.
    game = pass_until_decision_or_empty_stack(game);

    let frame = match game.pending_decision().map(|d| d.frame()) {
        Some(RuleFrame::PromptChoice(f)) => f.clone(),
        other => panic!("expected PromptChoice for Etali immediate cast, got {other:?}"),
    };
    let (candidates, min, max) = match &frame.domain {
        ResolvedPromptDomain::Objects {
            candidates,
            min,
            max,
            ..
        } => (candidates.clone(), *min, *max),
        other => panic!("expected Objects prompt domain for Etali, got {other:?}"),
    };
    assert_eq!(min, 0, "Etali immediate cast must allow casting 0 spells");
    assert_eq!(
        max, 2,
        "Etali immediate cast must allow casting all 2 exiled spells (not capped at 1)"
    );
    assert_eq!(
        candidates.len(),
        2,
        "both exiled creatures must be eligible"
    );

    // Choose BOTH exiled spells to cast without paying their mana costs.
    game = reply(
        &game,
        DecisionReply::PromptChoice(PromptChoiceReply::Objects(candidates)),
    );

    assert_eq!(
        game.execution().window().entries().len(),
        2,
        "both exiled spells must be placed onto the stack"
    );

    // Resolve both spells onto the battlefield under Alice's control.
    game = pass_until_decision_or_empty_stack(game);
    assert_eq!(
        zone_of(&game, 2),
        ObjectZone::Battlefield,
        "Alice's exiled creature must resolve onto the battlefield"
    );
    assert_eq!(
        zone_of(&game, 3),
        ObjectZone::Battlefield,
        "Bob's exiled creature must also resolve onto the battlefield (not stranded in exile)"
    );
}

// =============================================================================
// 2. `copy_spell_missing_interactive_retarget` — Cloven Casting & Reflective Golem
// =============================================================================

#[test]
fn e2e_cloven_casting_prompts_interactive_retarget_for_copy() {
    let cloven = compile_program(
        "Cloven Casting",
        Some("{5}{U}{R}"),
        "Enchantment",
        "Whenever you cast a multicolored instant or sorcery spell, you may pay {1}. If you do, copy that spell. You may choose new targets for the copy.",
        None,
    );
    let helix = compile_program(
        "Lightning Helix",
        Some("{R}{W}"),
        "Instant",
        "Lightning Helix deals 3 damage to any target and you gain 3 life.",
        None,
    );
    let bob_bear = vanilla_creature("Grizzly Bears", "{1}{G}", "2", "2");

    let mut game = setup_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                cloven,
            ),
            seed(2, ALICE, ObjectDestination::Hand, helix),
            seed(
                3,
                BOB,
                ObjectDestination::Battlefield { controller: BOB },
                bob_bear,
            ),
        ],
        vec![
            floating(ALICE, ManaType::Red, 1),
            floating(ALICE, ManaType::White, 1),
            floating(ALICE, ManaType::Colourless, 1),
        ],
    );

    let helix_oid = obj(&game, 2);
    let bear_oid = obj(&game, 3);
    game = submit(
        &game,
        ALICE,
        GameCommand::CastPaid {
            spell: helix_oid,
            target: TargetRef::Player(BOB),
            payment: pay(&[(ManaType::Red, 1), (ManaType::White, 1)]),
        },
    );
    // Resolve Cloven Casting's trigger -> offers optional {1} payment.
    game = pass_until_decision_or_empty_stack(game);
    assert!(
        matches!(
            game.pending_decision().map(|d| d.frame()),
            Some(RuleFrame::ResolutionPayment(_))
        ),
        "Cloven Casting must prompt to pay {{1}}, got {:?}",
        game.pending_decision()
    );
    game = reply(
        &game,
        DecisionReply::ResolutionPayment(ResolutionPaymentReply::Pay(pay(&[(
            ManaType::Colourless,
            1,
        )]))),
    );
    // Must now prompt for CopyTargets (interactive retarget, CR 707.10c)!
    assert!(
        matches!(
            game.pending_decision().map(|d| d.frame()),
            Some(RuleFrame::CopyTargets(_))
        ),
        "Cloven Casting must emit CopyTargets decision, got {:?}",
        game.pending_decision()
    );
    // Retarget the copy to Bob's Grizzly Bears instead of Bob.
    game = reply(
        &game,
        DecisionReply::CopyTargets(CopyTargetChoice::Change(TargetRef::Object(bear_oid))),
    );

    // Resolve both the copy (kills Bob's Bear) and original Lightning Helix (3 damage to Bob).
    game = pass_until_decision_or_empty_stack(game);
    assert_eq!(
        zone_of(&game, 3),
        ObjectZone::Graveyard(BOB),
        "retargeted Lightning Helix copy must destroy Bob's Grizzly Bears"
    );
    assert_eq!(
        game.execution().life_total(BOB),
        Some(&RulesInteger::from(17)),
        "original Lightning Helix must deal 3 damage to Bob (20 -> 17)"
    );
}

#[test]
fn e2e_reflective_golem_prompts_interactive_retarget_for_copy() {
    let golem = compile_program(
        "Reflective Golem",
        Some("{3}"),
        "Artifact Creature — Golem",
        "Whenever you cast an instant or sorcery spell that targets only Reflective Golem, you may pay {2}. If you do, copy that spell. You may choose new targets for the copy.",
        Some(("2", "3")),
    );
    let growth = compile_program(
        "Giant Growth",
        Some("{G}"),
        "Instant",
        "Target creature gets +3/+3 until end of turn.",
        None,
    );
    let bear = vanilla_creature("Grizzly Bears", "{1}{G}", "2", "2");

    let mut game = setup_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                golem,
            ),
            seed(2, ALICE, ObjectDestination::Hand, growth),
            seed(
                3,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                bear,
            ),
        ],
        vec![
            floating(ALICE, ManaType::Green, 1),
            floating(ALICE, ManaType::Colourless, 2),
        ],
    );

    let golem_oid = obj(&game, 1);
    let growth_oid = obj(&game, 2);
    let bear_oid = obj(&game, 3);
    game = submit(
        &game,
        ALICE,
        GameCommand::CastPaid {
            spell: growth_oid,
            target: TargetRef::Object(golem_oid),
            payment: pay(&[(ManaType::Green, 1)]),
        },
    );
    game = pass_until_decision_or_empty_stack(game);
    // Accept paying {2}.
    game = reply(
        &game,
        DecisionReply::ResolutionPayment(ResolutionPaymentReply::Pay(pay(&[(
            ManaType::Colourless,
            2,
        )]))),
    );
    // Must prompt for CopyTargets!
    assert!(
        matches!(
            game.pending_decision().map(|d| d.frame()),
            Some(RuleFrame::CopyTargets(_))
        ),
        "Reflective Golem must emit CopyTargets decision, got {:?}",
        game.pending_decision()
    );
    // Retarget the Giant Growth copy onto Grizzly Bears.
    game = reply(
        &game,
        DecisionReply::CopyTargets(CopyTargetChoice::Change(TargetRef::Object(bear_oid))),
    );
    game = pass_until_decision_or_empty_stack(game);

    let eval = game.execution().evaluated_characteristics().expect("eval");
    let golem_pt = eval
        .get(golem_oid)
        .unwrap()
        .power_toughness
        .as_ref()
        .unwrap();
    let bear_pt = eval
        .get(bear_oid)
        .unwrap()
        .power_toughness
        .as_ref()
        .unwrap();
    assert_eq!(
        golem_pt.derived.power,
        5.into(),
        "Golem gets +3/+3 (2 -> 5)"
    );
    assert_eq!(
        bear_pt.derived.power,
        5.into(),
        "Bear gets retargeted copy +3/+3 (2 -> 5)"
    );
}

// =============================================================================
// 3. `optional_discard_hand_and_draw_fails_on_empty_hand` — Will of the Jeskai
// =============================================================================

#[test]
fn e2e_will_of_the_jeskai_discard_empty_hand_still_draws_five() {
    let will = compile_program(
        "Will of the Jeskai",
        Some("{3}{R}"),
        "Sorcery",
        "Choose one. If you control a commander as you cast this spell, you may choose both instead.\n• Each player may discard their hand and draw five cards.\n• Instant and sorcery cards in your graveyard gain flashback until end of turn. The flashback cost is equal to that card's mana cost.",
        None,
    );
    let mut cards = vec![seed(1, ALICE, ObjectDestination::Hand, will)];
    for i in 0..6u64 {
        cards.push(seed(
            10 + i,
            ALICE,
            ObjectDestination::LibraryTop,
            basic_mountain(),
        ));
        cards.push(seed(
            20 + i,
            BOB,
            ObjectDestination::LibraryTop,
            basic_mountain(),
        ));
    }

    let mut game = setup_game(
        cards,
        vec![
            floating(ALICE, ManaType::Red, 1),
            floating(ALICE, ManaType::Colourless, 3),
        ],
    );
    let will_oid = obj(&game, 1);
    game = submit(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: will_oid,
            target: None,
            payment: CastingPayment {
                mana: Some(pay(&[(ManaType::Red, 1), (ManaType::Colourless, 3)])),
                modes: vec![CastMode {
                    mode: 0,
                    target: None,
                    targets: vec![],
                }],
                ..CastingPayment::default()
            },
        },
    );
    // Alice now has 0 cards in hand!
    assert_eq!(hand_count(&game, ALICE), 0);

    // Begin resolving Will of the Jeskai -> prompts Alice Take/Decline.
    game = pass_until_decision_or_empty_stack(game);
    assert!(
        matches!(
            game.pending_decision().map(|d| d.frame()),
            Some(RuleFrame::OptionalEffect(_))
        ),
        "expected OptionalEffect prompt for Alice, got {:?}",
        game.pending_decision()
    );
    // Alice accepts discarding her empty hand and drawing 5 (CR 701.8).
    game = reply(
        &game,
        DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
    );
    // Prompts Bob Take/Decline; Bob declines.
    assert!(
        matches!(
            game.pending_decision().map(|d| d.frame()),
            Some(RuleFrame::OptionalEffect(_))
        ),
        "expected OptionalEffect prompt for Bob, got {:?}",
        game.pending_decision()
    );
    game = reply(
        &game,
        DecisionReply::OptionalEffect(OptionalEffectChoice::Decline),
    );
    game = pass_until_decision_or_empty_stack(game);

    assert_eq!(
        hand_count(&game, ALICE),
        5,
        "CR 701.8: Alice chose to discard her empty hand and must still draw 5 cards"
    );
    assert_eq!(
        hand_count(&game, BOB),
        0,
        "Bob declined and must draw 0 cards"
    );
}

// =============================================================================
// 4. `recover_checks_controller_instead_of_owner` — Icefall
// =============================================================================

#[test]
fn e2e_recover_triggers_on_owned_creature_controlled_by_opponent() {
    let icefall = compile_program(
        "Icefall",
        Some("{2}{R}{R}"),
        "Sorcery",
        "Destroy target artifact or land.\nRecover {R}{R}",
        None,
    );
    let alice_owned_bob_controlled_bear = vanilla_creature("Grizzly Bears", "{1}{G}", "2", "2");
    let bob_owned_alice_controlled_bear = vanilla_creature("Runeclaw Bear", "{1}{G}", "2", "2");

    let mut game = setup_game(
        vec![
            seed(1, ALICE, ObjectDestination::Graveyard, icefall),
            // Owned by ALICE, controlled by BOB!
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: BOB },
                alice_owned_bob_controlled_bear,
            ),
            // Owned by BOB, controlled by ALICE!
            seed(
                3,
                BOB,
                ObjectDestination::Battlefield { controller: ALICE },
                bob_owned_alice_controlled_bear,
            ),
            seed(4, ALICE, ObjectDestination::Hand, shock_program()),
            seed(5, ALICE, ObjectDestination::Hand, shock_program()),
        ],
        vec![floating(ALICE, ManaType::Red, 4)],
    );

    // First kill Bob-owned, Alice-controlled bear (card 3) -> goes to BOB's graveyard.
    // Recover on Alice's Icefall must NOT trigger!
    let shock1 = obj(&game, 4);
    let bob_bear = obj(&game, 3);
    game = submit(
        &game,
        ALICE,
        GameCommand::CastPaid {
            spell: shock1,
            target: TargetRef::Object(bob_bear),
            payment: pay(&[(ManaType::Red, 1)]),
        },
    );
    game = pass_both_once(game);
    assert_eq!(zone_of(&game, 3), ObjectZone::Graveyard(BOB));
    assert!(
        game.execution().window().entries().is_empty(),
        "Recover must NOT trigger when a Bob-owned creature dies into Bob's graveyard"
    );

    // Now kill Alice-owned, Bob-controlled bear (card 2) -> goes to ALICE's graveyard.
    // CR 702.59a: Recover MUST trigger!
    let shock2 = obj(&game, 5);
    let alice_bear = obj(&game, 2);
    game = submit(
        &game,
        ALICE,
        GameCommand::CastPaid {
            spell: shock2,
            target: TargetRef::Object(alice_bear),
            payment: pay(&[(ManaType::Red, 1)]),
        },
    );
    game = pass_both_once(game);
    assert_eq!(zone_of(&game, 2), ObjectZone::Graveyard(ALICE));
    assert_eq!(
        game.execution().window().entries().len(),
        1,
        "CR 702.59a: Recover must trigger when an Alice-owned, Bob-controlled creature dies into Alice's graveyard"
    );

    // Resolve Recover trigger and pay {R}{R} to return Icefall to hand.
    game = pass_until_decision_or_empty_stack(game);
    game = reply(
        &game,
        DecisionReply::ResolutionPayment(ResolutionPaymentReply::Pay(pay(&[(ManaType::Red, 2)]))),
    );
    game = pass_until_decision_or_empty_stack(game);
    assert_eq!(
        zone_of(&game, 1),
        ObjectZone::Hand(ALICE),
        "Paying Recover must return Icefall from graveyard to hand"
    );
}

// =============================================================================
// 5. `reflexive_trigger_checks_wrong_binding_id` — Nimble Hobbit & Anthropede
// =============================================================================

#[test]
fn e2e_nimble_hobbit_reflexive_trigger_fires_after_paying_mana() {
    let hobbit = compile_program(
        "Nimble Hobbit",
        Some("{1}{W}"),
        "Creature — Halfling Peasant",
        "Whenever Nimble Hobbit attacks, you may sacrifice a Food or pay {2}{W}. When you do, tap target creature an opponent controls.",
        Some(("1", "3")),
    );
    let bob_bear = vanilla_creature("Grizzly Bears", "{1}{G}", "2", "2");

    let mut game = setup_game_at(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                hobbit,
            ),
            seed(
                2,
                BOB,
                ObjectDestination::Battlefield { controller: BOB },
                bob_bear,
            ),
            seed(
                3,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                fervor_program(),
            ),
        ],
        vec![
            floating(ALICE, ManaType::White, 1),
            floating(ALICE, ManaType::Colourless, 2),
        ],
        Step::DeclareAttackers,
    );

    let hobbit_oid = obj(&game, 1);
    let bear_oid = obj(&game, 2);
    game = advance_to_declare_attackers(game);
    game = reply(
        &game,
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker: hobbit_oid,
            defender: BOB,
            defending_planeswalker: None,
        }]),
    );
    // Begin resolving Nimble Hobbit's attack trigger -> prompts option choice (sacrifice Food / pay {2}{W} / decline).
    game = pass_until_decision_or_empty_stack(game);
    let pay_opt = match game.pending_decision().map(|d| d.frame()) {
        Some(RuleFrame::PromptChoice(f)) => {
            let ResolvedPromptDomain::Options { labels, .. } = &f.domain else {
                panic!("expected Options domain, got {:?}", f.domain);
            };
            labels
                .iter()
                .position(|l| l.contains("{2}{W}") || l.to_ascii_lowercase().contains("pay"))
                .unwrap_or(1)
        }
        other => panic!("expected PromptChoice for Nimble Hobbit, got {other:?}"),
    };
    game = reply(
        &game,
        DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![pay_opt as u8])),
    );
    if matches!(
        game.pending_decision().map(|d| d.frame()),
        Some(RuleFrame::ResolutionPayment(_))
    ) {
        game = reply(
            &game,
            DecisionReply::ResolutionPayment(ResolutionPaymentReply::Pay(pay(&[
                (ManaType::White, 1),
                (ManaType::Colourless, 2),
            ]))),
        );
    }

    // Reflexive trigger must fire and prompt for target (or put trigger on stack targeting Bob's bear)!
    if matches!(
        game.pending_decision().map(|d| d.frame()),
        Some(RuleFrame::TriggerTarget(_))
    ) {
        game = reply(
            &game,
            DecisionReply::TriggerTarget(TargetRef::Object(bear_oid)),
        );
    }
    assert!(
        !game.execution().window().entries().is_empty(),
        "Nimble Hobbit's reflexive trigger must be placed on the stack after paying {{2}}{{W}}"
    );
    game = pass_until_decision_or_empty_stack(game);

    assert_eq!(
        game.execution()
            .window()
            .cards()
            .get(bear_oid)
            .expect("bear exists")
            .tapped(),
        Some(true),
        "Nimble Hobbit's reflexive trigger must resolve and tap Bob's Grizzly Bears"
    );
}

#[test]
fn e2e_anthropede_reflexive_trigger_fires_after_paying_mana() {
    let anthropede = compile_program(
        "Anthropede",
        Some("{3}{G}"),
        "Creature — Insect",
        "When Anthropede enters, you may discard a card or pay {2}. When you do, destroy target Room.",
        Some(("3", "4")),
    );
    let room = compile_program("Glassworks", Some("{2}{R}"), "Enchantment — Room", "", None);

    let mut game = setup_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, anthropede),
            seed(
                2,
                BOB,
                ObjectDestination::Battlefield { controller: BOB },
                room,
            ),
        ],
        vec![
            floating(ALICE, ManaType::Green, 1),
            floating(ALICE, ManaType::Colourless, 5),
        ],
    );

    let anth_oid = obj(&game, 1);
    let room_oid = obj(&game, 2);
    game = submit(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: anth_oid,
            payment: Some(pay(&[(ManaType::Green, 1), (ManaType::Colourless, 3)])),
        },
    );
    // Resolve Anthropede -> ETB trigger resolves -> prompts discard / pay {2} / decline.
    game = pass_until_decision_or_empty_stack(game);
    let pay_opt = match game.pending_decision().map(|d| d.frame()) {
        Some(RuleFrame::PromptChoice(f)) => {
            let ResolvedPromptDomain::Options { labels, .. } = &f.domain else {
                panic!("expected Options domain, got {:?}", f.domain);
            };
            labels
                .iter()
                .position(|l| l.contains("{2}") || l.to_ascii_lowercase().contains("pay"))
                .unwrap_or(1)
        }
        other => panic!("expected PromptChoice for Anthropede, got {other:?}"),
    };
    game = reply(
        &game,
        DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![pay_opt as u8])),
    );
    if matches!(
        game.pending_decision().map(|d| d.frame()),
        Some(RuleFrame::ResolutionPayment(_))
    ) {
        game = reply(
            &game,
            DecisionReply::ResolutionPayment(ResolutionPaymentReply::Pay(pay(&[(
                ManaType::Colourless,
                2,
            )]))),
        );
    }
    if matches!(
        game.pending_decision().map(|d| d.frame()),
        Some(RuleFrame::TriggerTarget(_))
    ) {
        game = reply(
            &game,
            DecisionReply::TriggerTarget(TargetRef::Object(room_oid)),
        );
    }
    assert!(
        !game.execution().window().entries().is_empty(),
        "Anthropede's reflexive trigger must be placed on the stack after paying {{2}}"
    );
    game = pass_until_decision_or_empty_stack(game);
    assert_eq!(
        zone_of(&game, 2),
        ObjectZone::Graveyard(BOB),
        "Anthropede's reflexive trigger must destroy target Room"
    );
}

// =============================================================================
// 6. `morbid_missing_creature_filter` — Grim Reaper's Sprint & Blacksnag Buzzard
// =============================================================================

#[test]
fn e2e_morbid_ignores_noncreature_artifact_dying_and_triggers_on_creature_death() {
    let sprint = compile_program(
        "Grim Reaper's Sprint",
        Some("{4}{R}"),
        "Enchantment — Aura",
        "Morbid — This spell costs {3} less to cast if a creature died this turn.\nEnchant creature\nWhen Grim Reaper's Sprint enters, untap all creatures that attacked this turn. After this main phase, there is an additional combat phase.\nEnchanted creature gets +2/+2 and has haste.",
        None,
    );
    let buzzard1 = compile_program(
        "Blacksnag Buzzard",
        Some("{1}{B}"),
        "Creature — Bird",
        "Flying\nThis creature enters with a +1/+1 counter on it if a creature died this turn.",
        Some(("2", "1")),
    );
    let buzzard2 = buzzard1.clone();
    let sac_artifact = compile_program(
        "Test Bauble",
        Some("{0}"),
        "Artifact",
        "Sacrifice Test Bauble: You gain 1 life.",
        None,
    );
    let bauble_ab = sac_artifact.activated[0].id;
    let bear = vanilla_creature("Grizzly Bears", "{1}{G}", "2", "2");
    let host = vanilla_creature("Hill Giant", "{3}{R}", "3", "3");

    let mut game = setup_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                sac_artifact,
            ),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                bear,
            ),
            seed(
                3,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                host,
            ),
            seed(4, ALICE, ObjectDestination::Hand, sprint),
            seed(5, ALICE, ObjectDestination::Hand, buzzard1),
            seed(6, ALICE, ObjectDestination::Hand, buzzard2),
            seed(7, ALICE, ObjectDestination::Hand, shock_program()),
        ],
        vec![
            floating(ALICE, ManaType::Red, 2),
            floating(ALICE, ManaType::Black, 2),
            floating(ALICE, ManaType::Colourless, 3),
        ],
    );

    // 1. Sacrifice a NONCREATURE artifact (Test Bauble).
    let bauble_oid = obj(&game, 1);
    game = submit(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: bauble_oid,
            ability: bauble_ab,
            payment: None,
        },
    );
    game = pass_until_decision_or_empty_stack(game);
    assert_eq!(zone_of(&game, 1), ObjectZone::Graveyard(ALICE));

    // 2. Grim Reaper's Sprint must NOT get the {3} morbid discount (cannot cast for {1}{R}).
    let sprint_oid = obj(&game, 4);
    let host_oid = obj(&game, 3);
    let discounted_attempt = game.advance(GameInput {
        basis: game.basis().clone(),
        actor: ALICE,
        command: GameCommand::CastPaid {
            spell: sprint_oid,
            target: TargetRef::Object(host_oid),
            payment: pay(&[(ManaType::Red, 1), (ManaType::Colourless, 1)]),
        },
    });
    assert!(
        discounted_attempt.is_err(),
        "CR 207.2c: Morbid must NOT discount Grim Reaper's Sprint after a noncreature artifact dies"
    );

    // 3. Cast Blacksnag Buzzard #1 after noncreature artifact died -> must enter with 0 +1/+1 counters.
    let buzz1_oid = obj(&game, 5);
    game = submit(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: buzz1_oid,
            payment: Some(pay(&[(ManaType::Black, 1), (ManaType::Colourless, 1)])),
        },
    );
    game = pass_until_decision_or_empty_stack(game);
    let buzz1_bf = obj(&game, 5);
    let buzz1_plus = game
        .execution()
        .power_toughness_counters(buzz1_bf)
        .map(|c| c.plus_one)
        .unwrap_or_else(|| 0.into());
    assert_eq!(
        buzz1_plus,
        0.into(),
        "Blacksnag Buzzard must enter with 0 +1/+1 counters when only a noncreature artifact died"
    );

    // 4. Now kill a CREATURE (Shock Grizzly Bears).
    let shock_oid = obj(&game, 7);
    let bear_oid = obj(&game, 2);
    game = submit(
        &game,
        ALICE,
        GameCommand::CastPaid {
            spell: shock_oid,
            target: TargetRef::Object(bear_oid),
            payment: pay(&[(ManaType::Red, 1)]),
        },
    );
    game = pass_until_decision_or_empty_stack(game);
    assert_eq!(zone_of(&game, 2), ObjectZone::Graveyard(ALICE));

    // 5. Cast Blacksnag Buzzard #2 -> must enter with 1 +1/+1 counter!
    let buzz2_oid = obj(&game, 6);
    game = submit(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: buzz2_oid,
            payment: Some(pay(&[(ManaType::Black, 1), (ManaType::Colourless, 1)])),
        },
    );
    game = pass_until_decision_or_empty_stack(game);
    let buzz2_bf = obj(&game, 6);
    let buzz2_plus = game
        .execution()
        .power_toughness_counters(buzz2_bf)
        .map(|c| c.plus_one)
        .unwrap_or_else(|| 0.into());
    assert_eq!(
        buzz2_plus,
        1.into(),
        "Blacksnag Buzzard must enter with 1 +1/+1 counter after a creature died this turn"
    );

    // 6. Now Grim Reaper's Sprint MUST get the {3} morbid discount and cast for {1}{R}!
    game = submit(
        &game,
        ALICE,
        GameCommand::CastPaid {
            spell: sprint_oid,
            target: TargetRef::Object(host_oid),
            payment: pay(&[(ManaType::Red, 1), (ManaType::Colourless, 1)]),
        },
    );
    game = pass_until_decision_or_empty_stack(game);
    assert_eq!(
        zone_of(&game, 4),
        ObjectZone::Battlefield,
        "Grim Reaper's Sprint must cast for {{1}}{{R}} with morbid active and resolve onto battlefield"
    );
}

// =============================================================================
// 7. `base_pt_filter_checks_current_pt` — Angelic Aberration & Sword of the Squeak
// =============================================================================

#[test]
fn e2e_angelic_aberration_checks_base_pt_not_current_pt() {
    let aberration = compile_program(
        "Angelic Aberration",
        Some("{5}{W}"),
        "Creature — Eldrazi Angel",
        "Flying\nWhen Angelic Aberration enters, you may sacrifice any number of creatures with base power or toughness 1 or less. For each creature sacrificed this way, create a 4/4 white Eldrazi Angel creature token with flying and vigilance.",
        Some(("4", "4")),
    );
    let anthem = compile_program(
        "Glorious Anthem",
        Some("{1}{W}{W}"),
        "Enchantment",
        "Creatures you control get +1/+1.",
        None,
    );
    let shrink = compile_program(
        "Shrivel",
        Some("{1}{B}"),
        "Sorcery",
        "Target creature gets -2/-2 until end of turn.",
        None,
    );
    // Base 1/1 -> with Anthem, current 2/2, base STILL 1/1 -> MUST be eligible!
    let one_one = vanilla_creature("Squire", "{W}", "1", "1");
    // Base 2/2 -> with Anthem (+1/+1) and -2/-2 -> current 1/1, base 2/2 -> MUST be EXCLUDED!
    let two_two = vanilla_creature("Grizzly Bears", "{1}{G}", "2", "2");

    let mut game = setup_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, aberration),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                anthem,
            ),
            seed(
                3,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                one_one,
            ),
            seed(
                4,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                two_two,
            ),
            seed(5, ALICE, ObjectDestination::Hand, shrink),
        ],
        vec![
            floating(ALICE, ManaType::White, 1),
            floating(ALICE, ManaType::Black, 1),
            floating(ALICE, ManaType::Colourless, 6),
        ],
    );

    // Shrink the 2/2 (which is 3/3 under Anthem) by -2/-2 -> current P/T is 1/1, base P/T is 2/2.
    let shrink_oid = obj(&game, 5);
    let bear_oid = obj(&game, 4);
    let one_one_oid = obj(&game, 3);
    game = submit(
        &game,
        ALICE,
        GameCommand::CastPaid {
            spell: shrink_oid,
            target: TargetRef::Object(bear_oid),
            payment: pay(&[(ManaType::Black, 1), (ManaType::Colourless, 1)]),
        },
    );
    game = pass_until_decision_or_empty_stack(game);

    // Sanity check current P/Ts before Angelic Aberration enters:
    // one_one: base 1/1, current 2/2
    // bear:    base 2/2, current 1/1
    let eval = game.execution().evaluated_characteristics().expect("eval");
    let one_pt = eval
        .get(one_one_oid)
        .unwrap()
        .power_toughness
        .as_ref()
        .unwrap();
    let bear_pt = eval
        .get(bear_oid)
        .unwrap()
        .power_toughness
        .as_ref()
        .unwrap();
    assert_eq!(
        one_pt.derived.power,
        2.into(),
        "1/1 is pumped to 2/2 by Anthem"
    );
    assert_eq!(bear_pt.derived.power, 1.into(), "2/2 is shrunk to 1/1");

    // Cast Angelic Aberration -> ETB sacrifice prompt must offer one_one (base 1/1) and NOT bear (base 2/2).
    let ab_oid = obj(&game, 1);
    game = submit(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: ab_oid,
            payment: Some(pay(&[(ManaType::White, 1), (ManaType::Colourless, 5)])),
        },
    );
    game = pass_until_decision_or_empty_stack(game);

    // Accept OptionalEffect if prompted before objects selection.
    if matches!(
        game.pending_decision().map(|d| d.frame()),
        Some(RuleFrame::OptionalEffect(_))
    ) {
        game = reply(
            &game,
            DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
        );
    }

    let candidates = match game.pending_decision().map(|d| d.frame()) {
        Some(RuleFrame::PromptChoice(f)) => match &f.domain {
            ResolvedPromptDomain::Objects { candidates, .. } => candidates.clone(),
            other => panic!("expected Objects prompt, got {other:?}"),
        },
        other => panic!("expected PromptChoice for Angelic Aberration, got {other:?}"),
    };
    assert!(
        candidates.contains(&one_one_oid),
        "CR 208.4: Anthem-pumped 1/1 (base 1/1, current 2/2) MUST be in sacrifice candidates; got {candidates:?}"
    );
    assert!(
        !candidates.contains(&bear_oid),
        "CR 208.4: Shrunk 2/2 (base 2/2, current 1/1) MUST NOT be in sacrifice candidates; got {candidates:?}"
    );
}

#[test]
fn e2e_sword_of_the_squeak_counts_base_pt_not_current_pt() {
    let sword = compile_program(
        "Sword of the Squeak",
        Some("{2}"),
        "Artifact — Equipment",
        "Equipped creature gets +1/+1 for each creature you control with base power or toughness 1.\nEquip {2}",
        None,
    );
    let equip_ab = sword.activated[0].id;
    let anthem = compile_program(
        "Glorious Anthem",
        Some("{1}{W}{W}"),
        "Enchantment",
        "Creatures you control get +1/+1.",
        None,
    );
    let shrink = compile_program(
        "Dead Weight Instant",
        Some("{B}"),
        "Instant",
        "Target creature gets -2/-2 until end of turn.",
        None,
    );
    // Wielder: base 4/4 (not base 1).
    let wielder = vanilla_creature("Hill Giant", "{3}{R}", "4", "4");
    // Base 1/1 (current 2/2 with Anthem) -> MUST be counted (+1/+1).
    let one_one = vanilla_creature("Squire", "{W}", "1", "1");
    // Base 2/2 (current 3/3 with Anthem, then -2/-2 -> current 1/1, base 2/2) -> MUST NOT be counted!
    let two_two = vanilla_creature("Grizzly Bears", "{1}{G}", "2", "2");

    let mut game = setup_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                sword,
            ),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                anthem,
            ),
            seed(
                3,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                wielder,
            ),
            seed(
                4,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                one_one,
            ),
            seed(
                5,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                two_two,
            ),
            seed(6, ALICE, ObjectDestination::Hand, shrink),
        ],
        vec![
            floating(ALICE, ManaType::Black, 1),
            floating(ALICE, ManaType::Colourless, 2),
        ],
    );

    // Equip Sword of the Squeak to Hill Giant (4/4).
    let sword_oid = obj(&game, 1);
    let wielder_oid = obj(&game, 3);
    let bear_oid = obj(&game, 5);
    game = submit(
        &game,
        ALICE,
        GameCommand::ActivateAbility {
            source: sword_oid,
            ability: equip_ab,
            target: TargetRef::Object(wielder_oid),
            payment: Some(pay(&[(ManaType::Colourless, 2)])),
        },
    );
    game = pass_until_decision_or_empty_stack(game);

    // Shrink the 2/2 (3/3 under Anthem) by -2/-2 -> current 1/1, base 2/2.
    let shrink_oid = obj(&game, 6);
    game = submit(
        &game,
        ALICE,
        GameCommand::CastPaid {
            spell: shrink_oid,
            target: TargetRef::Object(bear_oid),
            payment: pay(&[(ManaType::Black, 1)]),
        },
    );
    game = pass_until_decision_or_empty_stack(game);

    // Wielder should be: base 4/4 + Anthem (+1/+1) + Sword (+1/+1 for the single base-1/1 Squire) = 6/6.
    // (NOT 7/7 from erroneously counting the shrunk 2/2, and NOT 5/5 from missing the pumped 1/1!)
    let eval = game.execution().evaluated_characteristics().expect("eval");
    let wielder_pt = eval
        .get(wielder_oid)
        .unwrap()
        .power_toughness
        .as_ref()
        .unwrap();
    assert_eq!(
        wielder_pt.derived.power,
        6.into(),
        "Sword of the Squeak must grant +1/+1 for base-1/1 Squire (even when pumped) and +0/+0 for shrunk 2/2 Bear: 4 + 1 (Anthem) + 1 (Sword) = 6"
    );
    assert_eq!(wielder_pt.derived.toughness, 6.into());
}
