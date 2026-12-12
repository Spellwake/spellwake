//! End-to-end regression tests for Wave 3 Stage 3 CR bug batch `24_wave3_batch_05`.
//!
//! Compiles real Oracle texts through `spellwake-oracle-compiler` ->
//! `spellwake-card-programs` (`compile_custom_card`) -> live `GameState` execution,
//! verifying all 3 bug tags:
//! 1. `aura_sacrifice_attached_host_lki_missing` (Briar Shield, Phantom Wings)
//! 2. `charge_counter_mana_ability_uses_stack` (Vivid Grove, Vivid Crag)
//! 3. `color_or_colors_choice_restricted_to_single_color` (Quickchange, Prismwake Merrow)

use std::{collections::BTreeSet, sync::Arc};

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardCompiled, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    characteristics::{Color, KeywordAbility},
    combat::{CombatDecision, CombatRules},
    effects::{CounterKind, DecisionReply, Program, SeedCard},
    game::{GameCommand, GameContext, GameError, GameId, GameInput, GameState, RuleFrame},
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
        rarity: "uncommon".to_owned(),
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

fn start_game(cards: Vec<SeedCard>, mana: &[(SeatId, ManaType, i64)]) -> GameState {
    let vocab = load_vocab();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "release".into(),
        vocab.rules_revision().into(),
        "catalogue".into(),
        "programs".into(),
        "wave3-batch-05-e2e".into(),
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
        GameId(9305),
        context,
        seed,
        TurnStart {
            number: 2,
            step: Step::PrecombatMain,
        },
    )
    .expect("initialize game")
    .into_state()
    .with_entropy(EntropyTape::new(vec![1; 64]))
}

fn pay_mana_payment(spends: &[(ManaType, i64)]) -> ManaPayment {
    let items: Vec<ManaSpend> = spends
        .iter()
        .map(|&(mana_type, amount)| ManaSpend {
            mana_type,
            amount: amount.into(),
        })
        .collect();
    ManaPayment {
        spend: items,
        from_lots: std::collections::BTreeMap::new(),
    }
}

fn pay_casting(spends: &[(ManaType, i64)]) -> CastingPayment {
    CastingPayment {
        mana: Some(pay_mana_payment(spends)),
        ..CastingPayment::default()
    }
}

fn object_id(g: &GameState, card: u64) -> ObjectId {
    g.execution()
        .window()
        .cards()
        .iter()
        .find(|c| c.card_id() == Some(CardId(card)))
        .map(|c| c.id())
        .unwrap_or_else(|| panic!("CardId({card}) not found in game"))
}

fn card_zone(g: &GameState, card: u64) -> ObjectZone {
    g.execution()
        .window()
        .cards()
        .iter()
        .find(|c| c.card_id() == Some(CardId(card)))
        .map(|c| c.zone())
        .unwrap_or_else(|| panic!("CardId({card}) not found in game"))
}

fn pt_of(
    g: &GameState,
    id: ObjectId,
) -> (
    spellwake_contracts::RulesInteger,
    spellwake_contracts::RulesInteger,
) {
    let ev = g.execution().evaluated_characteristics().expect("eval");
    let ch = ev.get(id).expect("object characteristics");
    let pt = ch.power_toughness.as_ref().expect("creature P/T");
    (pt.derived.power.clone(), pt.derived.toughness.clone())
}

fn submit(state: &GameState, actor: SeatId, command: GameCommand) -> GameState {
    state
        .advance(GameInput {
            basis: state.basis().clone(),
            actor,
            command: command.clone(),
        })
        .unwrap_or_else(|err| {
            panic!(
                "command {command:?} by {actor:?} failed: {err:?} (turn={:?}, phase={:?})",
                state.turn().map(|t| t.position()),
                state.execution().window().phase()
            )
        })
        .into_state()
}

fn try_reply(state: &GameState, choice: DecisionReply) -> Result<GameState, GameError> {
    let pending = state.pending_decision().expect("pending decision");
    state
        .advance(GameInput {
            basis: state.basis().clone(),
            actor: pending.chooser(),
            command: GameCommand::Reply {
                decision: pending.id(),
                choice,
            },
        })
        .map(|t| t.into_state())
}

fn reply_decision(state: &GameState, reply: DecisionReply) -> GameState {
    try_reply(state, reply).expect("decision reply")
}

fn pass(state: &GameState) -> GameState {
    let actor = match state.execution().window().phase() {
        WindowPhase::Priority(PriorityPhase::Ready { holder })
        | WindowPhase::Priority(PriorityPhase::RequiresChecks { candidate: holder }) => holder,
        other => panic!(
            "expected priority window, got {other:?}, pending={:?}",
            state.pending_decision()
        ),
    };
    submit(state, actor, GameCommand::Pass)
}

fn pass_until_idle_or_decision(mut g: GameState) -> GameState {
    for _ in 0..40 {
        if g.pending_decision().is_some() {
            break;
        }
        if g.execution().window().entries().is_empty() {
            break;
        }
        g = pass(&g);
    }
    g
}

fn advance_to_step(mut g: GameState, target_turn: u64, target_step: Step) -> GameState {
    for _ in 0..200 {
        let pos = g.turn().expect("turn active").position();
        if pos.number == target_turn
            && pos.step == target_step
            && g.pending_decision().is_none()
            && matches!(g.execution().window().phase(), WindowPhase::Priority(_))
        {
            return g;
        }
        if let Some(decision) = g.pending_decision() {
            let reply = match decision.frame() {
                RuleFrame::Combat(CombatDecision::Attackers(_)) => {
                    DecisionReply::DeclareAttackers(Vec::new())
                }
                RuleFrame::Combat(CombatDecision::Blockers(_)) => {
                    DecisionReply::DeclareBlockers(Vec::new())
                }
                other => panic!("unexpected decision while advancing turns: {other:?}"),
            };
            g = reply_decision(&g, reply);
        } else {
            g = pass(&g);
        }
    }
    panic!("did not reach turn {target_turn} {target_step:?}");
}

fn grizzly_bears_program() -> Program {
    compile_program(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    )
}

// ============================================================================
// Tag 1: `aura_sacrifice_attached_host_lki_missing`
// ============================================================================

#[test]
fn briar_shield_sacrifice_gives_enchanted_creature_plus_3_plus_3_via_lki() {
    let briar = compile_program(
        "Briar Shield",
        Some("{G}"),
        "Enchantment — Aura",
        "Enchant creature\nEnchanted creature gets +1/+1.\nSacrifice Briar Shield: Enchanted creature gets +3/+3 until end of turn.",
        None,
    );
    let sac_ab = briar
        .activated
        .first()
        .expect("Briar Shield must have sacrifice activated ability")
        .id;

    let mut game = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: grizzly_bears_program(),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: briar,
            },
        ],
        &[(ALICE, ManaType::Green, 1)],
    );

    let bear = object_id(&game, 1);
    let aura_in_hand = object_id(&game, 2);

    // Cast Briar Shield targeting Grizzly Bears.
    game = submit(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: aura_in_hand,
            target: Some(TargetRef::Object(bear)),
            payment: pay_casting(&[(ManaType::Green, 1)]),
        },
    );
    game = pass_until_idle_or_decision(game);

    let aura_on_bf = object_id(&game, 2);
    assert_eq!(
        game.execution().attached_to(aura_on_bf),
        Some(TargetRef::Object(bear)),
        "Briar Shield must be attached to Grizzly Bears"
    );
    assert_eq!(pt_of(&game, bear), (3.into(), 3.into()));

    // Activate "Sacrifice Briar Shield: Enchanted creature gets +3/+3 until end of turn."
    game = submit(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: aura_on_bf,
            ability: sac_ab,
            payment: None,
        },
    );
    game = pass_until_idle_or_decision(game);

    // Briar Shield is in the graveyard, static +1/+1 is gone, and LKI +3/+3 makes Bear 5/5.
    assert_eq!(card_zone(&game, 2), ObjectZone::Graveyard(ALICE));
    assert_eq!(
        pt_of(&game, bear),
        (5.into(), 5.into()),
        "sacrificed Briar Shield must still give enchanted Bear +3/+3 via LKI"
    );
}

#[test]
fn phantom_wings_sacrifice_returns_enchanted_creature_to_hand_via_lki() {
    let wings = compile_program(
        "Phantom Wings",
        Some("{1}{U}"),
        "Enchantment — Aura",
        "Enchant creature\nEnchanted creature has flying.\nSacrifice Phantom Wings: Return enchanted creature to its owner's hand.",
        None,
    );
    let sac_ab = wings
        .activated
        .first()
        .expect("Phantom Wings must have sacrifice activated ability")
        .id;

    let mut game = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: grizzly_bears_program(),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: wings,
            },
        ],
        &[(ALICE, ManaType::Blue, 1), (ALICE, ManaType::Colourless, 1)],
    );

    let bear = object_id(&game, 1);
    let aura_in_hand = object_id(&game, 2);

    // Cast Phantom Wings targeting Grizzly Bears.
    game = submit(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: aura_in_hand,
            target: Some(TargetRef::Object(bear)),
            payment: pay_casting(&[(ManaType::Blue, 1), (ManaType::Colourless, 1)]),
        },
    );
    game = pass_until_idle_or_decision(game);

    let aura_on_bf = object_id(&game, 2);
    assert_eq!(
        game.execution().attached_to(aura_on_bf),
        Some(TargetRef::Object(bear))
    );
    let eval_before = game.execution().evaluated_characteristics().expect("eval");
    assert!(
        eval_before
            .get(bear)
            .expect("bear view")
            .has_keyword(KeywordAbility::Flying)
    );

    // Activate "Sacrifice Phantom Wings: Return enchanted creature to its owner's hand."
    game = submit(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: aura_on_bf,
            ability: sac_ab,
            payment: None,
        },
    );
    game = pass_until_idle_or_decision(game);

    // Phantom Wings is in graveyard and Grizzly Bears has been returned to Alice's hand.
    assert_eq!(card_zone(&game, 2), ObjectZone::Graveyard(ALICE));
    assert_eq!(
        card_zone(&game, 1),
        ObjectZone::Hand(ALICE),
        "sacrificed Phantom Wings must return enchanted Bear to owner's hand via LKI"
    );
}

// ============================================================================
// Tag 2: `charge_counter_mana_ability_uses_stack`
// ============================================================================

fn assert_vivid_land_charge_counter_mana_ability_skips_stack(
    name: &str,
    native_symbol: &str,
    chosen_any_color: ManaType,
) {
    let oracle = format!(
        "This land enters tapped with two charge counters on it.\n{{T}}: Add {{{native_symbol}}}.\n{{T}}, Remove a charge counter from this land: Add one mana of any color."
    );
    let vivid = compile_program(name, None, "Land", &oracle, None);
    assert_eq!(
        vivid.mana.len(),
        2,
        "{name} must lower both abilities into Program.mana; mana={:?}, activated={:?}",
        vivid.mana,
        vivid.activated
    );
    assert!(
        vivid.activated.is_empty(),
        "{name} must NOT lower its charge-counter mana ability into Program.activated; activated={:?}",
        vivid.activated
    );
    let any_color_ab = ManaAbilityRef::Printed(vivid.mana[1].id);

    let mut game = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: vivid,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: grizzly_bears_program(),
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: grizzly_bears_program(),
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: grizzly_bears_program(),
            },
            SeedCard {
                card: CardId(5),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: grizzly_bears_program(),
            },
        ],
        &[],
    );

    let land_in_hand = object_id(&game, 1);
    game = submit(&game, ALICE, GameCommand::PlayLand { land: land_in_hand });
    let land_on_bf = object_id(&game, 1);
    assert_eq!(
        game.execution()
            .window()
            .cards()
            .get(land_on_bf)
            .expect("land")
            .tapped(),
        Some(true),
        "{name} must enter tapped"
    );
    assert_eq!(
        game.execution()
            .counters_of_kind(land_on_bf, CounterKind::Charge),
        2.into(),
        "{name} must enter with two charge counters"
    );

    // Advance to Turn 4 PrecombatMain (Alice's next turn after Turn 2) so the land untaps naturally.
    game = advance_to_step(game, 4, Step::PrecombatMain);
    assert_eq!(
        game.execution()
            .window()
            .cards()
            .get(land_on_bf)
            .expect("land")
            .tapped(),
        Some(false),
        "{name} must untap on Alice's next turn"
    );

    // Activate "{T}, Remove a charge counter from this land: Add one mana of any color."
    game = submit(
        &game,
        ALICE,
        GameCommand::ActivateMana {
            source: land_on_bf,
            ability: any_color_ab,
        },
    );
    assert!(
        game.execution().window().entries().is_empty(),
        "CR 605.1a / 605.3b: {name}'s charge-counter mana ability must NOT use the stack"
    );
    if game.pending_decision().is_some() {
        game = reply_decision(&game, DecisionReply::ManaColor(chosen_any_color));
    }
    assert!(game.pending_decision().is_none());
    assert!(
        game.execution().window().entries().is_empty(),
        "CR 605.1a / 605.3b: stack must remain empty after choosing mana color"
    );
    assert_eq!(
        game.execution().mana(ALICE, chosen_any_color),
        1.into(),
        "{name} must immediately add 1 {chosen_any_color:?} mana"
    );
    assert_eq!(
        game.execution()
            .counters_of_kind(land_on_bf, CounterKind::Charge),
        1.into(),
        "{name} must have 1 charge counter remaining"
    );
    assert_eq!(
        game.execution()
            .window()
            .cards()
            .get(land_on_bf)
            .expect("land")
            .tapped(),
        Some(true),
        "{name} must be tapped after activating its mana ability"
    );
}

#[test]
fn vivid_grove_charge_counter_mana_ability_does_not_use_stack() {
    assert_vivid_land_charge_counter_mana_ability_skips_stack("Vivid Grove", "G", ManaType::Red);
}

#[test]
fn vivid_crag_charge_counter_mana_ability_does_not_use_stack() {
    assert_vivid_land_charge_counter_mana_ability_skips_stack("Vivid Crag", "R", ManaType::Blue);
}

// ============================================================================
// Tag 3: `color_or_colors_choice_restricted_to_single_color`
// ============================================================================

#[test]
fn quickchange_allows_choosing_multiple_colors_and_rejects_empty_choice() {
    let quickchange = compile_program(
        "Quickchange",
        Some("{1}{U}"),
        "Instant",
        "Target creature becomes the color or colors of your choice until end of turn.\nDraw a card.",
        None,
    );

    let mut game = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: grizzly_bears_program(),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: quickchange,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: grizzly_bears_program(),
            },
        ],
        &[(ALICE, ManaType::Blue, 1), (ALICE, ManaType::Colourless, 1)],
    );

    let bear = object_id(&game, 1);
    let spell = object_id(&game, 2);

    // Confirm Bear starts Green only.
    let eval_before = game.execution().evaluated_characteristics().expect("eval");
    assert_eq!(
        eval_before.get(bear).expect("bear").current_colors,
        BTreeSet::from([Color::Green])
    );

    // Cast Quickchange targeting Bear.
    game = submit(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell,
            target: Some(TargetRef::Object(bear)),
            payment: pay_casting(&[(ManaType::Blue, 1), (ManaType::Colourless, 1)]),
        },
    );
    game = pass_until_idle_or_decision(game);

    // Must prompt for a nonempty subset of the 5 colors (min: 1, max: 5).
    let pending = game
        .pending_decision()
        .expect("Quickchange must prompt for color or colors");
    match pending.frame() {
        RuleFrame::PromptChoice(frame) => match &frame.domain {
            ResolvedPromptDomain::Options {
                labels, min, max, ..
            } => {
                assert_eq!(labels.len(), 5, "must offer all 5 MTG colors");
                assert_eq!(*min, 1, "CR 105.4: must choose at least 1 color");
                assert_eq!(*max, 5, "CR 105.4: may choose up to all 5 colors");
            }
            other => panic!("expected Options domain for color-or-colors choice, got {other:?}"),
        },
        other => panic!("expected PromptChoice frame, got {other:?}"),
    }

    // Choosing 0 colors (colorless) must be rejected per CR 105.4.
    assert!(
        try_reply(
            &game,
            DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![]))
        )
        .is_err(),
        "CR 105.4: choosing 0 colors must be rejected"
    );

    // Choose 2 colors: White (0) and Red (3).
    game = reply_decision(
        &game,
        DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![0, 3])),
    );
    game = pass_until_idle_or_decision(game);

    // Bear is now White and Red (and no longer Green), and Alice drew CardId(3).
    let eval_after = game.execution().evaluated_characteristics().expect("eval");
    assert_eq!(
        eval_after.get(bear).expect("bear after").current_colors,
        BTreeSet::from([Color::White, Color::Red]),
        "Quickchange must set target creature's colors to the chosen multi-color set"
    );
    assert_eq!(
        card_zone(&game, 3),
        ObjectZone::Hand(ALICE),
        "Quickchange must still draw a card after the multi-color choice resolves"
    );
}

#[test]
fn prismwake_merrow_etb_allows_choosing_any_nonempty_color_subset() {
    let merrow = compile_program(
        "Prismwake Merrow",
        Some("{2}{U}"),
        "Creature — Merfolk Wizard",
        "Flash\nWhen Prismwake Merrow enters, target permanent becomes the color or colors of your choice until end of turn.",
        Some(("2", "1")),
    );

    let mut game = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: grizzly_bears_program(),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: merrow,
            },
        ],
        &[(ALICE, ManaType::Blue, 1), (ALICE, ManaType::Colourless, 2)],
    );

    let bear = object_id(&game, 1);
    let merrow_in_hand = object_id(&game, 2);

    // Cast Prismwake Merrow; when it enters, its ETB trigger prompts for target permanent.
    game = submit(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: merrow_in_hand,
            payment: Some(pay_mana_payment(&[
                (ManaType::Blue, 1),
                (ManaType::Colourless, 2),
            ])),
        },
    );
    game = pass_until_idle_or_decision(game);

    // Select Grizzly Bears as the ETB trigger target.
    if let Some(pending) = game.pending_decision()
        && matches!(pending.frame(), RuleFrame::TriggerTarget(_))
    {
        game = reply_decision(&game, DecisionReply::TriggerTarget(TargetRef::Object(bear)));
        game = pass_until_idle_or_decision(game);
    }

    // ETB resolves to PromptChoice(Options { min: 1, max: 5 }).
    let pending = game
        .pending_decision()
        .expect("Prismwake Merrow ETB must prompt for color or colors");
    match pending.frame() {
        RuleFrame::PromptChoice(frame) => match &frame.domain {
            ResolvedPromptDomain::Options {
                labels, min, max, ..
            } => {
                assert_eq!(labels.len(), 5);
                assert_eq!(*min, 1);
                assert_eq!(*max, 5);
            }
            other => panic!("expected Options domain, got {other:?}"),
        },
        other => panic!("expected PromptChoice frame, got {other:?}"),
    }

    // Empty choice rejected.
    assert!(
        try_reply(
            &game,
            DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![]))
        )
        .is_err(),
        "CR 105.4: empty color selection must be rejected"
    );

    // Choose 3 colors: White (0), Blue (1), Black (2).
    game = reply_decision(
        &game,
        DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![0, 1, 2])),
    );
    game = pass_until_idle_or_decision(game);

    let eval_after = game.execution().evaluated_characteristics().expect("eval");
    assert_eq!(
        eval_after.get(bear).expect("bear after").current_colors,
        BTreeSet::from([Color::White, Color::Blue, Color::Black]),
        "Prismwake Merrow ETB must set target permanent's colors to the chosen 3-color set"
    );
}
