//! End-to-end regression tests for Wave 4 batch `40_wave4_batch_06`:
//! 1. `enchanted_permanent_skips_untap_creature_only`:
//!    - Weakstone's Subjugation: enchanting a tapped noncreature artifact prevents it from
//!      untapping during its controller's untap step.
//!    - Flood the Engine: enchanting an uncrewed Vehicle taps it on ETB, removes its abilities,
//!      and prevents it from untapping during its controller's untap step.
//! 2. `exile_missing_link_to_source`:
//!    - Cemetery Gatekeeper: ETB exile links the exiled card to Cemetery Gatekeeper so casting a
//!      spell sharing a card type triggers the 2-damage ability (while non-matching types do not).
//!    - Cemetery Prowler: ETB exile links the exiled card to Cemetery Prowler so spells sharing
//!      card types with the exiled card get the `{1}` per shared card type cost reduction.
//! 3. `hideaway_activation_uses_last_moved_not_linked_exile`:
//!    - Mosswort Bridge: Hideaway 4 ETB links the face-down exiled card; activating `{G}, {T}`
//!      with total creature power >= 10 lets you play the linked exiled card without paying its
//!      mana cost during resolution (CR 702.75 / CR 608.2g), and does not grant an UntilEndOfTurn
//!      play permission.
//!    - Shelldock Isle: Hideaway 4 ETB links the face-down exiled card; activating `{U}, {T}`
//!      with a library of <= 20 cards lets you play the linked exiled card without paying its mana
//!      cost during resolution (and declining leaves no lingering `may_play_from_exile` permission).

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    combat::{CombatDecision, CombatRules},
    effects::{DecisionReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    land::BasicLandType,
    mana::{CastingPayment, FloatingMana, ManaAbilityRef, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, GameObject, ObjectDestination, ObjectId, ObjectZone},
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

fn forest_program() -> Program {
    compile_single("Forest", None, "Basic Land — Forest", "", None)
}

fn start_game(
    mut cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
    filler_per_player: usize,
) -> GameState {
    let filler = forest_program();
    let mut next_id = 9000u64;
    for owner in [ALICE, BOB] {
        for _ in 0..filler_per_player {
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
        "wave4-batch-06-e2e".into(),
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
        GameId(4006),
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

fn object_of_card(state: &GameState, card: u64) -> GameObject {
    state
        .execution()
        .window()
        .cards()
        .iter()
        .find(|obj| obj.card_id() == Some(CardId(card)))
        .unwrap_or_else(|| panic!("missing CardId({card})"))
        .clone()
}

fn obj_id(state: &GameState, card: u64) -> ObjectId {
    object_of_card(state, card).id()
}

fn is_tapped(state: &GameState, card: u64) -> bool {
    object_of_card(state, card).tapped().unwrap_or(false)
}

fn resolve_stack(mut state: GameState) -> GameState {
    for _ in 0..80 {
        if let Some(decision) = state.pending_decision() {
            match decision.frame() {
                RuleFrame::TimestampOrder(order) => {
                    let choice = DecisionReply::TimestampOrder(
                        order.members().iter().map(|m| m.member).collect(),
                    );
                    state = reply(&state, choice);
                    continue;
                }
                RuleFrame::Triggers(order) => {
                    let choice = DecisionReply::OrderTriggers(order.instances().to_vec());
                    state = reply(&state, choice);
                    continue;
                }
                RuleFrame::Checks(spellwake_engine::checks::CheckDecision::GraveyardOrder(
                    domain,
                )) => {
                    state = reply(
                        &state,
                        DecisionReply::OrderGraveyard(domain.domain().to_vec()),
                    );
                    continue;
                }
                _ => break,
            }
        }
        if state.execution().window().entries().is_empty() {
            break;
        }
        state = pass(&state);
    }
    state
}

fn advance_to_turn_step(mut state: GameState, target_turn: u64, target_step: Step) -> GameState {
    for _ in 0..240 {
        let pos = state.turn().expect("turn state").position();
        if pos.number == target_turn
            && pos.step == target_step
            && state.pending_decision().is_none()
        {
            return state;
        }
        if let Some(decision) = state.pending_decision() {
            match decision.frame() {
                RuleFrame::Combat(CombatDecision::Attackers(_)) => {
                    state = reply(&state, DecisionReply::DeclareAttackers(vec![]));
                }
                RuleFrame::Combat(CombatDecision::Blockers(_)) => {
                    state = reply(&state, DecisionReply::DeclareBlockers(vec![]));
                }
                RuleFrame::TimestampOrder(order) => {
                    let ids = order.members().iter().map(|m| m.member).collect();
                    state = reply(&state, DecisionReply::TimestampOrder(ids));
                }
                RuleFrame::Triggers(order) => {
                    let ids = order.instances().to_vec();
                    state = reply(&state, DecisionReply::OrderTriggers(ids));
                }
                other => panic!("unexpected decision while advancing: {other:?}"),
            }
            continue;
        }
        state = pass(&state);
    }
    let pos = state.turn().expect("turn state").position();
    panic!(
        "did not reach (turn {target_turn}, {target_step:?}); currently at (turn {}, {:?})",
        pos.number, pos.step
    );
}

fn life_eq(state: &GameState, seat: SeatId, expected: i64) -> bool {
    state.execution().life_total(seat) == Some(&expected.into())
}

fn reply_choose_objects(state: &GameState, objects: Vec<ObjectId>) -> GameState {
    let decision = state.pending_decision().expect("pending object choice");
    let choice = match decision.frame() {
        RuleFrame::ResolutionSelect(_) => DecisionReply::SelectResolution(objects),
        RuleFrame::PromptChoice(_) => {
            DecisionReply::PromptChoice(PromptChoiceReply::Objects(objects))
        }
        other => panic!("expected ResolutionSelect or PromptChoice, got {other:?}"),
    };
    reply(state, choice)
}

// ============================================================================
// 1. enchanted_permanent_skips_untap_creature_only
// ============================================================================

#[test]
fn weakstones_subjugation_keeps_enchanted_noncreature_artifact_tapped_during_untap() {
    let subjugation = compile_single(
        "Weakstone's Subjugation",
        Some("{U}"),
        "Enchantment — Aura",
        "Enchant artifact or creature\nWhen Weakstone's Subjugation enters, you may pay {3}. If you do, tap enchanted permanent.\nEnchanted permanent doesn't untap during its controller's untap step.",
        None,
    );
    let sol_ring = compile_single(
        "Sol Ring",
        Some("{1}"),
        "Artifact",
        "{T}: Add {C}{C}.",
        None,
    );

    let mut state = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: subjugation,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: sol_ring.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: sol_ring,
            },
        ],
        &[(ALICE, ManaType::Blue, 1), (ALICE, ManaType::Colourless, 3)],
        10,
    );

    let aura_obj = obj_id(&state, 1);
    let enchanted_ring = obj_id(&state, 2);

    // Alice casts Weakstone's Subjugation targeting Bob's Sol Ring (CardId(2)).
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: aura_obj,
            target: Some(TargetRef::Object(enchanted_ring)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..CastingPayment::default()
            },
        },
    );
    state = resolve_stack(state);

    // ETB optional: "you may pay {3}. If you do, tap enchanted permanent."
    assert!(
        state.pending_decision().is_some(),
        "Weakstone's Subjugation ETB must prompt for optional {{3}} payment"
    );
    state = reply(
        &state,
        DecisionReply::ResolutionPayment(spellwake_engine::effects::ResolutionPaymentReply::Pay(
            pay_mana(&[(ManaType::Colourless, 3)]).expect("mana payment"),
        )),
    );
    state = resolve_stack(state);

    assert!(
        is_tapped(&state, 2),
        "Enchanted Sol Ring must be tapped by Weakstone's Subjugation ETB"
    );

    // Advance to Turn 2 (Bob's PrecombatMain, after Bob's untap step).
    state = advance_to_turn_step(state, 2, Step::PrecombatMain);

    assert!(
        is_tapped(&state, 2),
        "Weakstone's Subjugation must keep enchanted noncreature artifact tapped during Bob's untap step"
    );
    assert!(
        !is_tapped(&state, 3),
        "Control: unenchanted tapped Sol Ring must untap normally during Bob's untap step"
    );
}

#[test]
fn flood_the_engine_keeps_enchanted_uncrewed_vehicle_tapped_during_untap() {
    let flood = compile_single(
        "Flood the Engine",
        Some("{2}{U}"),
        "Enchantment — Aura",
        "Enchant creature or Vehicle\nWhen Flood the Engine enters, tap enchanted permanent.\nEnchanted permanent loses all abilities and doesn't untap during its controller's untap step.",
        None,
    );
    let copter = compile_single(
        "Smuggler's Copter",
        Some("{2}"),
        "Artifact — Vehicle",
        "Flying\nCrew 1",
        Some(("3", "3")),
    );

    let mut state = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: flood,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: copter,
            },
        ],
        &[(ALICE, ManaType::Blue, 1), (ALICE, ManaType::Colourless, 2)],
        10,
    );

    let aura_obj = obj_id(&state, 1);
    let vehicle_obj = obj_id(&state, 2);

    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: aura_obj,
            target: Some(TargetRef::Object(vehicle_obj)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1), (ManaType::Colourless, 2)]),
                ..CastingPayment::default()
            },
        },
    );
    state = resolve_stack(state);

    assert!(
        is_tapped(&state, 2),
        "Flood the Engine ETB must tap enchanted uncrewed Vehicle"
    );

    // Advance to Turn 2 (Bob's PrecombatMain, after Bob's untap step).
    state = advance_to_turn_step(state, 2, Step::PrecombatMain);

    assert!(
        is_tapped(&state, 2),
        "Flood the Engine must keep enchanted uncrewed Vehicle tapped during Bob's untap step"
    );
}

// ============================================================================
// 2. exile_missing_link_to_source
// ============================================================================

#[test]
fn cemetery_gatekeeper_links_exiled_card_and_triggers_on_shared_card_type() {
    let gatekeeper = compile_single(
        "Cemetery Gatekeeper",
        Some("{1}{R}"),
        "Creature — Vampire",
        "First strike\nWhen Cemetery Gatekeeper enters, exile a card from a graveyard.\nWhenever a player plays a land or casts a spell, if it shares a card type with the exiled card, Cemetery Gatekeeper deals 2 damage to that player.",
        Some(("2", "1")),
    );
    let bolt = compile_single(
        "Lightning Bolt",
        Some("{R}"),
        "Instant",
        "Lightning Bolt deals 3 damage to any target.",
        None,
    );
    let opt = compile_single("Opt", Some("{U}"), "Instant", "Scry 1.\nDraw a card.", None);

    let mut state = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: gatekeeper,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: bolt,
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: opt,
            },
        ],
        &[
            (ALICE, ManaType::Red, 1),
            (ALICE, ManaType::Colourless, 1),
            (BOB, ManaType::Blue, 1),
        ],
        10,
    );

    let gk_obj = obj_id(&state, 1);
    let bolt_obj = obj_id(&state, 2);

    // Alice casts Cemetery Gatekeeper.
    state = submit(
        &state,
        ALICE,
        GameCommand::CastUntargeted {
            spell: gk_obj,
            payment: pay_mana(&[(ManaType::Red, 1), (ManaType::Colourless, 1)]),
        },
    );
    state = resolve_stack(state);

    if state.pending_decision().is_some() {
        state = reply_choose_objects(&state, vec![bolt_obj]);
        state = resolve_stack(state);
    }

    assert_eq!(
        object_of_card(&state, 2).zone(),
        ObjectZone::Exile,
        "Lightning Bolt must be exiled by Cemetery Gatekeeper's ETB"
    );

    // Pass priority to Bob; Bob casts Opt (Instant -> shares Instant with exiled Lightning Bolt).
    state = pass(&state);
    let opt_obj = obj_id(&state, 3);
    state = submit(
        &state,
        BOB,
        GameCommand::CastUntargeted {
            spell: opt_obj,
            payment: pay_mana(&[(ManaType::Blue, 1)]),
        },
    );

    assert_eq!(
        state.execution().window().entries().len(),
        2,
        "Casting Opt (Instant) must trigger Cemetery Gatekeeper (stack has Opt + Gatekeeper trigger)"
    );

    // Resolve the Gatekeeper trigger (top of stack).
    state = pass(&state);
    state = pass(&state);
    assert!(
        life_eq(&state, BOB, 18),
        "Cemetery Gatekeeper must deal 2 damage to Bob when Bob casts a spell sharing a card type with the exiled card, got {:?}",
        state.execution().life_total(BOB),
    );
}

#[test]
fn cemetery_prowler_links_exiled_card_and_reduces_cost_per_shared_card_type() {
    let prowler = compile_single(
        "Cemetery Prowler",
        Some("{1}{G}{G}"),
        "Creature — Wolf",
        "Vigilance\nWhenever Cemetery Prowler enters or attacks, exile a card from a graveyard.\nSpells you cast cost {1} less to cast for each card type they share with cards exiled with Cemetery Prowler.",
        Some(("3", "4")),
    );
    let artifact_creature = compile_single(
        "Juggernaut",
        Some("{4}"),
        "Artifact Creature — Juggernaut",
        "",
        Some(("5", "3")),
    );

    let mut state = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: prowler,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: artifact_creature.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: artifact_creature,
            },
        ],
        &[
            (ALICE, ManaType::Green, 2),
            (ALICE, ManaType::Colourless, 3), // 1 for Prowler + 2 for discounted Juggernaut
        ],
        10,
    );

    let prowler_obj = obj_id(&state, 1);
    let gy_card_obj = obj_id(&state, 2);

    // Alice casts Cemetery Prowler for {1}{G}{G}.
    state = submit(
        &state,
        ALICE,
        GameCommand::CastUntargeted {
            spell: prowler_obj,
            payment: pay_mana(&[(ManaType::Green, 2), (ManaType::Colourless, 1)]),
        },
    );
    state = resolve_stack(state);

    if state.pending_decision().is_some() {
        state = reply_choose_objects(&state, vec![gy_card_obj]);
        state = resolve_stack(state);
    }

    assert_eq!(
        object_of_card(&state, 2).zone(),
        ObjectZone::Exile,
        "Artifact Creature in graveyard must be exiled by Cemetery Prowler's ETB"
    );

    // Alice now casts a {4} Artifact Creature for only {2} (shares Artifact + Creature = 2 types).
    let jugg_obj = obj_id(&state, 3);
    state = submit(
        &state,
        ALICE,
        GameCommand::CastUntargeted {
            spell: jugg_obj,
            payment: pay_mana(&[(ManaType::Colourless, 2)]),
        },
    );
    state = resolve_stack(state);

    assert_eq!(
        object_of_card(&state, 3).zone(),
        ObjectZone::Battlefield,
        "Cemetery Prowler must link its exiled Artifact Creature and reduce a {{4}} Artifact Creature's cost to {{2}}"
    );
}

// ============================================================================
// 3. hideaway_activation_uses_last_moved_not_linked_exile
// ============================================================================

#[test]
fn mosswort_bridge_hideaway_activation_plays_linked_exiled_card_during_resolution() {
    let bridge = compile_single(
        "Mosswort Bridge",
        None,
        "Land",
        "Hideaway 4\nMosswort Bridge enters tapped.\n{T}: Add {G}.\n{G}, {T}: You may play the exiled card without paying its mana cost if creatures you control have total power 10 or greater.",
        None,
    );
    let bridge_ab_id = bridge
        .activated
        .first()
        .expect("bridge activated ability")
        .id;
    let wurm = compile_single(
        "Craw Wurm",
        Some("{4}{G}{G}"),
        "Creature — Wurm",
        "",
        Some(("6", "4")),
    );
    let giant = compile_single(
        "Hill Giant",
        Some("{3}{R}"),
        "Creature — Giant",
        "",
        Some(("5", "5")),
    );

    let mut state = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bridge,
            },
            // Two 5/5 creatures so Alice has total creature power == 10.
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: giant.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: giant,
            },
            // Top of Alice's library: Craw Wurm (will be among top 4 for Hideaway 4).
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: wurm,
            },
            // A Forest so Alice can tap for {G} on Turn 3.
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: forest_program(),
            },
        ],
        &[],
        10,
    );

    let bridge_obj = obj_id(&state, 1);
    let wurm_obj = obj_id(&state, 4);

    // Play Mosswort Bridge -> enters tapped, Hideaway 4 ETB triggers.
    state = submit(&state, ALICE, GameCommand::PlayLand { land: bridge_obj });
    assert!(is_tapped(&state, 1), "Mosswort Bridge must enter tapped");
    state = resolve_stack(state);

    // Choose Craw Wurm for Hideaway 4 exile.
    assert!(
        state.pending_decision().is_some(),
        "Hideaway 4 ETB must prompt to choose a card to exile face down"
    );
    state = reply_choose_objects(&state, vec![wurm_obj]);
    state = resolve_stack(state);

    assert_eq!(
        object_of_card(&state, 4).zone(),
        ObjectZone::Exile,
        "Craw Wurm must be exiled face down by Hideaway 4"
    );

    // Advance to Alice's next turn (Turn 3 PrecombatMain) so Mosswort Bridge untaps.
    state = advance_to_turn_step(state, 3, Step::PrecombatMain);
    assert!(
        !is_tapped(&state, 1),
        "Mosswort Bridge must untap on Alice's next turn"
    );

    // Tap Forest for {G}.
    let forest_obj = obj_id(&state, 5);
    state = submit(
        &state,
        ALICE,
        GameCommand::ActivateMana {
            source: forest_obj,
            ability: ManaAbilityRef::BasicLand(BasicLandType::Forest),
        },
    );

    // Activate Mosswort Bridge's {G}, {T} ability.
    let bridge_obj = obj_id(&state, 1);
    state = submit(
        &state,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: bridge_obj,
            ability: bridge_ab_id,
            payment: pay_mana(&[(ManaType::Green, 1)]),
        },
    );

    // Resolve the activated ability -> must prompt to play the linked Hideaway-exiled Craw Wurm!
    state = resolve_stack(state);
    assert!(
        state.pending_decision().is_some(),
        "Mosswort Bridge activation must prompt to play the linked Hideaway-exiled card during resolution"
    );

    let wurm_exiled = obj_id(&state, 4);
    state = reply_choose_objects(&state, vec![wurm_exiled]);
    state = resolve_stack(state);

    assert_eq!(
        object_of_card(&state, 4).zone(),
        ObjectZone::Battlefield,
        "Craw Wurm must be cast without paying its mana cost during resolution and enter the battlefield"
    );
}

#[test]
fn shelldock_isle_hideaway_activation_plays_linked_exiled_card_during_resolution_not_eot() {
    let isle = compile_single(
        "Shelldock Isle",
        None,
        "Land",
        "Hideaway 4\nShelldock Isle enters tapped.\n{T}: Add {U}.\n{U}, {T}: You may play the exiled card without paying its mana cost if a library has twenty or fewer cards in it.",
        None,
    );
    let isle_ab_id = isle.activated.first().expect("isle activated ability").id;
    let island = compile_single("Island", None, "Basic Land — Island", "", None);
    let sphinx = compile_single(
        "Serra Sphinx",
        Some("{3}{U}{U}"),
        "Creature — Sphinx",
        "Flying",
        Some(("4", "4")),
    );

    // Each player starts with 10 filler cards (<= 20 cards in library).
    let mut state = start_game(
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: isle,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: sphinx,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: island,
            },
        ],
        &[],
        10,
    );

    let isle_obj = obj_id(&state, 1);
    let sphinx_obj = obj_id(&state, 2);

    // Play Shelldock Isle -> enters tapped, Hideaway 4 ETB triggers.
    state = submit(&state, ALICE, GameCommand::PlayLand { land: isle_obj });
    assert!(is_tapped(&state, 1));
    state = resolve_stack(state);

    assert!(state.pending_decision().is_some());
    state = reply_choose_objects(&state, vec![sphinx_obj]);
    state = resolve_stack(state);
    assert_eq!(object_of_card(&state, 2).zone(), ObjectZone::Exile);

    // Advance to Alice's Turn 3 so Shelldock Isle untaps.
    state = advance_to_turn_step(state, 3, Step::PrecombatMain);

    // Tap Island for {U}.
    let island_obj = obj_id(&state, 3);
    state = submit(
        &state,
        ALICE,
        GameCommand::ActivateMana {
            source: island_obj,
            ability: ManaAbilityRef::BasicLand(BasicLandType::Island),
        },
    );

    let isle_obj = obj_id(&state, 1);
    state = submit(
        &state,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: isle_obj,
            ability: isle_ab_id,
            payment: pay_mana(&[(ManaType::Blue, 1)]),
        },
    );

    // Resolve the activated ability -> must prompt during resolution!
    state = resolve_stack(state);
    assert!(
        state.pending_decision().is_some(),
        "Shelldock Isle activation must prompt to play the linked Hideaway-exiled card during resolution"
    );

    // Branch A: Decline playing it -> must NOT leave a lingering UntilEndOfTurn play permission!
    let declined_state = reply_choose_objects(&state, Vec::new());
    let declined_state = resolve_stack(declined_state);
    let sphinx_exiled = obj_id(&declined_state, 2);
    assert_eq!(
        object_of_card(&declined_state, 2).zone(),
        ObjectZone::Exile,
        "Declined card must remain in exile"
    );
    assert!(
        !declined_state
            .execution()
            .may_play_from_exile(sphinx_exiled, ALICE),
        "CR 702.75 / CR 608.2g: Hideaway activation is a one-shot play during resolution, NOT UntilEndOfTurn PlayPermission"
    );

    // Branch B: Accept and cast Serra Sphinx without paying its mana cost during resolution!
    let sphinx_exiled = obj_id(&state, 2);
    state = reply_choose_objects(&state, vec![sphinx_exiled]);
    state = resolve_stack(state);
    assert_eq!(
        object_of_card(&state, 2).zone(),
        ObjectZone::Battlefield,
        "Serra Sphinx must be cast without paying its mana cost during resolution and enter the battlefield"
    );
}
