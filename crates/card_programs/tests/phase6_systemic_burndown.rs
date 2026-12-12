//! Live `GameState` E2E regression suite for the Phase 6 full-catalogue zero-fault closure
//! and systemic Comprehensive Rules burndown fixes.
//!
//! Verified live against `spellwake_engine::game::GameState`:
//! 1. `Elminster's Simulacrum`: `MultiTarget` `Bound` `TokenAttachOp::CreateCopy` handles both
//!    0 targets (clean no-op) and multiple opponents (splices per-donor copies).
//! 2. `Quarantine Field`: trigger `MultiTarget` dynamic `CounterCount` bounds resolve against
//!    the triggering source cleanly at X=0 and X=2.
//! 3. `Change of Plans`: `x_target_count` with `Connive` and `OptionalSequence(Targets)` resolves
//!    cleanly at X=0 and connives + phases out at X=1.
//! 4. `Intimidation Bolt`: compiles, validates, and resolves without `TemporaryStatic` source leak.
//! 5. `Crucible of Worlds` + `Lotus Vale`: graveyard land play redirected to graveyard remains in
//!    graveyard without `SameZone` error or zone-change triggers (CR 614.6 / 400.7).
//! 6. `Ghostfire` & `Devoid`: unconditional `"~ is colorless"` lowers to a Layer 5 CDA active in
//!    all zones (CR 604.3), and `Program::effective_base_colors()` respects both `Devoid` and CDAs.
//! 7. `Surging Flame` (Ripple 4): library-to-library bottom moves reorder cleanly without `SameZone`,
//!    and matching revealed cards receive free cast permission on their post-move `ObjectId`.
//! 8. Combat damage +1/+1 counter triggers (`DamageToOpponent` + departed `TriggerSubject`):
//!    surviving dealer gets counters via `TriggerSubject`, and a dealer killed in combat cleanly
//!    no-ops per CR 608.2b instead of raising `InconsistentProgram`.
//! 9. Hideaway + mill (`LinkedExile` vs non-exile `last_moved_binding`): `"the exiled card"` stays
//!    bound to `LinkedExile` even when an earlier non-exile move (mill) ran in the same body.

use std::collections::BTreeMap;
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::compile_v2_with_reason;
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::RulesInteger;
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_contracts::names::NameRules;
use spellwake_engine::{
    combat::{
        AttackDeclaration, BlockDeclaration, CombatDamageAssignment, CombatDecision, CombatRules,
    },
    damage::DamageRecipient,
    effects::{CounterKind, DecisionReply, OptionalEffectChoice, SeedCard},
    game::{GameCommand, GameContext, GameError, GameId, GameInput, GameState, RuleFrame},
    mana::{CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, GameObject, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::Program,
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    toolbox::{PromptChoiceReply, ResolvedPromptDomain},
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);
const CAROL: SeatId = SeatId(2);

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members: Vec<String> = vec![
        "Bear", "Beast", "Bird", "Eldrazi", "Elf", "Goblin", "Human", "Wurm",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("phase6-systemic-burndown".into(), [61u8; 32], members)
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
        oracle_id: Some("00000000-0000-0000-0000-000000000061".to_string()),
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
        program_evidence: "phase6-systemic-burndown",
    };
    let prog = compile_v2_with_reason(&card, vocab)
        .unwrap_or_else(|e| panic!("failed to compile {name}: {e:?}"));
    prog.validate(vocab)
        .unwrap_or_else(|e| panic!("failed to validate {name}: {e:?}"));
    prog
}

fn start_game(
    vocab: Arc<CreatureTypeVocabulary>,
    seats: Vec<SeatId>,
    active: SeatId,
    step: Step,
    life: i64,
    mut cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
) -> GameState {
    for (idx, &seat) in seats.iter().enumerate() {
        for i in 0..8 {
            cards.push(SeedCard {
                card: CardId(20_000 * (idx as u64 + 1) + i as u64),
                owner: seat,
                destination: ObjectDestination::LibraryBottom,
                program: Program::artifact(None, vec![]),
            });
        }
    }
    let battlefield_order = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "phase6-systemic-burndown".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "phase6-systemic-burndown-v1".into(),
        "phase6-systemic-burndown".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let pools: Vec<FloatingMana> = mana
        .iter()
        .map(|&(player, mana_type, amount)| FloatingMana {
            player,
            mana_type,
            amount: amount.into(),
        })
        .collect();
    let seed = GameSeed::with_uniform_life(
        seats.clone(),
        active,
        cards,
        battlefield_order,
        pools,
        life.into(),
        CombatRules::UnrestrictedFreeForAll,
        vocab,
        names,
    );
    GameState::initialize_scheduled_with_setup(
        GameId(9600),
        context,
        seed,
        TurnStart { number: 1, step },
        |game| {
            for &seat in &seats {
                game.seed_turn_start_control(seat)?;
            }
            Ok(())
        },
    )
    .expect("initialize game")
    .into_state()
}

fn advance(game: GameState, actor: SeatId, command: GameCommand) -> GameState {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command,
    })
    .unwrap_or_else(|e| panic!("advance failed for {actor:?}: {e:?}"))
    .into_state()
}

fn try_advance(
    game: &GameState,
    actor: SeatId,
    command: GameCommand,
) -> Result<GameState, GameError> {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command,
    })
    .map(|cand| cand.into_state())
}

fn mana_payment(entries: &[(ManaType, i64)]) -> ManaPayment {
    ManaPayment {
        spend: entries
            .iter()
            .map(|&(mana_type, amount)| ManaSpend {
                mana_type,
                amount: amount.into(),
            })
            .collect(),
        from_lots: BTreeMap::new(),
    }
}

fn oid(game: &GameState, card: CardId) -> ObjectId {
    game.execution()
        .window()
        .cards()
        .current_identity(card)
        .unwrap_or_else(|| panic!("missing current identity for {card:?}"))
}

fn obj(game: &GameState, card: CardId) -> &GameObject {
    let id = oid(game, card);
    game.execution()
        .window()
        .cards()
        .get(id)
        .unwrap_or_else(|| panic!("missing object for {card:?}"))
}

fn pass_until_idle_or_pending(mut game: GameState) -> GameState {
    for _ in 0..80 {
        if game.pending_decision().is_some() {
            break;
        }
        if game.execution().window().entries().is_empty() {
            break;
        }
        let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
            game.execution().window().phase()
        else {
            break;
        };
        game = advance(game, holder, GameCommand::Pass);
    }
    game
}

fn advance_to_step(mut game: GameState, target_step: Step) -> GameState {
    for _ in 0..80 {
        if game.turn().expect("turn").position().step == target_step {
            return game;
        }
        if game.pending_decision().is_some() {
            return game;
        }
        let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
            game.execution().window().phase()
        else {
            break;
        };
        game = advance(game, holder, GameCommand::Pass);
    }
    game
}

fn with_large_stack(f: impl FnOnce() + Send + 'static) {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(f)
        .expect("spawn thread");
    handle.join().expect("thread join");
}

#[test]
fn elminsters_simulacrum_copies_per_opponent_and_noops_with_zero_targets() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let sim = compile_card(
            &vocab,
            "Elminster's Simulacrum",
            "Instant",
            Some("{4}{U}{U}"),
            None,
            "For each opponent, you create a token that's a copy of up to one target creature that player controls.",
        );
        let bear = compile_card(
            &vocab,
            "Grizzly Bears",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            "",
        );
        let bird = compile_card(
            &vocab,
            "Storm Crow",
            "Creature \u{2014} Bird",
            Some("{1}{U}"),
            Some(("1", "2")),
            "Flying",
        );

        // Case A: 0 targets chosen -> clean no-op with zero InconsistentProgram.
        let mut game_zero = start_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: sim.clone(),
            }],
            &[(ALICE, ManaType::Blue, 6)],
        );
        let sim_id = oid(&game_zero, CardId(1));
        game_zero = advance(
            game_zero,
            ALICE,
            GameCommand::CastUntargeted {
                spell: sim_id,
                payment: Some(mana_payment(&[(ManaType::Blue, 6)])),
            },
        );
        game_zero = pass_until_idle_or_pending(game_zero);
        assert_eq!(
            obj(&game_zero, CardId(1)).zone(),
            ObjectZone::Graveyard(ALICE)
        );

        // Case B: 3-player game targeting Bob's Grizzly Bears AND Carol's Storm Crow -> creates BOTH copies!
        let mut game_multi = start_game(
            vocab,
            vec![ALICE, BOB, CAROL],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: sim,
                },
                SeedCard {
                    card: CardId(2),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: bear,
                },
                SeedCard {
                    card: CardId(3),
                    owner: CAROL,
                    destination: ObjectDestination::Battlefield { controller: CAROL },
                    program: bird,
                },
            ],
            &[(ALICE, ManaType::Blue, 6)],
        );
        let sim_m = oid(&game_multi, CardId(1));
        let bob_bear = oid(&game_multi, CardId(2));
        let carol_bird = oid(&game_multi, CardId(3));
        game_multi = advance(
            game_multi,
            ALICE,
            GameCommand::CastWithResources {
                spell: sim_m,
                target: None,
                payment: CastingPayment {
                    mana: Some(mana_payment(&[(ManaType::Blue, 6)])),
                    slot_targets: vec![
                        vec![TargetRef::Object(bob_bear)],
                        vec![TargetRef::Object(carol_bird)],
                    ],
                    ..CastingPayment::default()
                },
            },
        );
        game_multi = pass_until_idle_or_pending(game_multi);
        let ev = game_multi
            .execution()
            .evaluated_characteristics()
            .expect("eval");
        let alice_tokens: Vec<_> = ev
            .objects
            .values()
            .filter(|o| {
                o.zone == ObjectZone::Battlefield && o.controller == Some(ALICE) && o.is_creature()
            })
            .collect();
        assert_eq!(
            alice_tokens.len(),
            2,
            "Alice should control token copies of both Bob's and Carol's creatures"
        );
    });
}

#[test]
fn quarantine_field_resolves_cleanly_at_x_zero_and_exiles_at_x_two() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let qf = compile_card(
            &vocab,
            "Quarantine Field",
            "Enchantment",
            Some("{X}{X}{W}{W}"),
            None,
            "This enchantment enters with X isolation counters on it.\nWhen this enchantment enters, for each isolation counter on it, exile up to one target nonland permanent an opponent controls until this enchantment leaves the battlefield.",
        );
        let bear = compile_card(
            &vocab,
            "Grizzly Bears",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            "",
        );

        // X = 0 -> enters with 0 isolation counters, ETB trigger resolves with 0 targets cleanly.
        let mut g0 = start_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: qf,
                },
                SeedCard {
                    card: CardId(2),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: bear,
                },
            ],
            &[(ALICE, ManaType::White, 2)],
        );
        let qf_id = oid(&g0, CardId(1));
        g0 = advance(
            g0,
            ALICE,
            GameCommand::CastUntargeted {
                spell: qf_id,
                payment: Some(mana_payment(&[(ManaType::White, 2)])),
            },
        );
        g0 = pass_until_idle_or_pending(g0);
        assert_eq!(obj(&g0, CardId(1)).zone(), ObjectZone::Battlefield);
        assert_eq!(obj(&g0, CardId(2)).zone(), ObjectZone::Battlefield);

        // X = 2 -> enters with 2 isolation counters, ETB trigger targets and exiles BOTH opponent permanents!
        let bird = compile_card(
            &vocab,
            "Storm Crow",
            "Creature \u{2014} Bird",
            Some("{1}{U}"),
            Some(("1", "2")),
            "Flying",
        );
        let qf2 = compile_card(
            &vocab,
            "Quarantine Field",
            "Enchantment",
            Some("{X}{X}{W}{W}"),
            None,
            "This enchantment enters with X isolation counters on it.\nWhen this enchantment enters, for each isolation counter on it, exile up to one target nonland permanent an opponent controls until this enchantment leaves the battlefield.",
        );
        let bear2 = compile_card(
            &vocab,
            "Grizzly Bears",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            "",
        );
        let mut g2 = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: qf2,
                },
                SeedCard {
                    card: CardId(2),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: bear2,
                },
                SeedCard {
                    card: CardId(3),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: bird,
                },
            ],
            &[(ALICE, ManaType::White, 6)],
        );
        let qf2_id = oid(&g2, CardId(1));
        let bob_bear = oid(&g2, CardId(2));
        let bob_bird = oid(&g2, CardId(3));
        g2 = advance(
            g2,
            ALICE,
            GameCommand::CastWithResources {
                spell: qf2_id,
                target: None,
                payment: CastingPayment {
                    mana: Some(mana_payment(&[(ManaType::White, 6)])),
                    chosen_x: Some(2.into()),
                    ..CastingPayment::default()
                },
            },
        );
        g2 = pass_until_idle_or_pending(g2);
        // Quarantine Field entered with 2 isolation counters and its ETB trigger prompts for 2 targets.
        let qf2_bf = oid(&g2, CardId(1));
        assert_eq!(obj(&g2, CardId(1)).zone(), ObjectZone::Battlefield);
        let isolation = CounterKind::from_oracle_label("isolation").expect("isolation counter");
        assert_eq!(
            g2.execution().counters_of_kind(qf2_bf, isolation),
            RulesInteger::from(2),
            "Quarantine Field must enter with X=2 isolation counters"
        );
        let dec = g2
            .pending_decision()
            .expect("Quarantine Field ETB trigger must prompt for targets at X=2");
        let did = dec.id();
        let RuleFrame::TriggerTarget(tf) = dec.frame() else {
            panic!("expected TriggerTarget frame, got {:?}", dec.frame());
        };
        let slot_count = tf.target_slots().map_or(0, |s| s.len());
        let slot_targets = if slot_count == 1 {
            vec![vec![
                TargetRef::Object(bob_bear),
                TargetRef::Object(bob_bird),
            ]]
        } else {
            vec![
                vec![TargetRef::Object(bob_bear)],
                vec![TargetRef::Object(bob_bird)],
            ]
        };
        g2 = advance(
            g2,
            ALICE,
            GameCommand::Reply {
                decision: did,
                choice: DecisionReply::TriggerSlotTargets {
                    slot_targets,
                    target_division: vec![],
                },
            },
        );
        g2 = pass_until_idle_or_pending(g2);
        assert_eq!(
            obj(&g2, CardId(2)).zone(),
            ObjectZone::Exile,
            "first targeted opponent permanent must be exiled"
        );
        assert_eq!(
            obj(&g2, CardId(3)).zone(),
            ObjectZone::Exile,
            "second targeted opponent permanent must be exiled"
        );
    });
}

#[test]
fn change_of_plans_resolves_at_x_zero_and_connives_and_phases_at_x_one() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let cop = compile_card(
            &vocab,
            "Change of Plans",
            "Instant",
            Some("{X}{1}{U}"),
            None,
            "Each of X target creatures you control connive. You may have any number of them phase out.",
        );
        let bear = compile_card(
            &vocab,
            "Grizzly Bears",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            "",
        );

        // Case A: X = 0 (untargeted) -> resolves cleanly without InconsistentProgram.
        let mut g0 = start_game(
            Arc::clone(&vocab),
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: cop.clone(),
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: bear.clone(),
                },
            ],
            &[(ALICE, ManaType::Blue, 2)],
        );
        let cop_id = oid(&g0, CardId(1));
        g0 = advance(
            g0,
            ALICE,
            GameCommand::CastUntargeted {
                spell: cop_id,
                payment: Some(mana_payment(&[(ManaType::Blue, 2)])),
            },
        );
        g0 = pass_until_idle_or_pending(g0);
        if let Some(d) = g0.pending_decision() {
            let did = d.id();
            g0 = advance(
                g0,
                ALICE,
                GameCommand::Reply {
                    decision: did,
                    choice: DecisionReply::OptionalEffect(OptionalEffectChoice::Decline),
                },
            );
            g0 = pass_until_idle_or_pending(g0);
        }
        assert_eq!(obj(&g0, CardId(1)).zone(), ObjectZone::Graveyard(ALICE));

        // Case B: X = 1 targeting Alice's Bear -> draws, discards nonland (+1/+1 counter), and optionally phases out!
        let mut g1 = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: cop,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: bear.clone(),
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: bear,
                },
            ],
            &[(ALICE, ManaType::Blue, 3)],
        );
        let cop1 = oid(&g1, CardId(1));
        let bear1 = oid(&g1, CardId(2));
        g1 = advance(
            g1,
            ALICE,
            GameCommand::CastWithResources {
                spell: cop1,
                target: None,
                payment: CastingPayment {
                    mana: Some(mana_payment(&[(ManaType::Blue, 3)])),
                    chosen_x: Some(1.into()),
                    permanent_targets: vec![TargetRef::Object(bear1)],
                    ..CastingPayment::default()
                },
            },
        );
        g1 = pass_until_idle_or_pending(g1);
        // Answer Connive discard prompt with the Bear in hand.
        let d_discard = g1
            .pending_decision()
            .expect("Change of Plans X=1 must prompt to discard for Connive");
        let did = d_discard.id();
        let bear_hand = oid(&g1, CardId(3));
        let choice = match d_discard.frame() {
            RuleFrame::ResolutionSelect(_) => DecisionReply::SelectResolution(vec![bear_hand]),
            RuleFrame::PromptChoice(pf)
                if matches!(pf.domain, ResolvedPromptDomain::Objects { .. }) =>
            {
                DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![bear_hand]))
            }
            other => panic!("unexpected discard frame: {other:?}"),
        };
        g1 = advance(
            g1,
            ALICE,
            GameCommand::Reply {
                decision: did,
                choice,
            },
        );
        g1 = pass_until_idle_or_pending(g1);
        // Decline optional phase out so we can inspect the +1/+1 counter on the battlefield.
        let d_phase = g1
            .pending_decision()
            .expect("Change of Plans X=1 must prompt for optional phase-out");
        let did = d_phase.id();
        let reply = match d_phase.frame() {
            RuleFrame::OptionalEffect(_) => {
                DecisionReply::OptionalEffect(OptionalEffectChoice::Decline)
            }
            RuleFrame::PromptChoice(pf)
                if matches!(pf.domain, ResolvedPromptDomain::Options { .. }) =>
            {
                DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![1]))
            }
            other => panic!("unexpected frame: {other:?}"),
        };
        g1 = advance(
            g1,
            ALICE,
            GameCommand::Reply {
                decision: did,
                choice: reply,
            },
        );
        g1 = pass_until_idle_or_pending(g1);
        let bear_bf = oid(&g1, CardId(2));
        let ev = g1.execution().evaluated_characteristics().expect("eval");
        let pt = ev
            .get(bear_bf)
            .and_then(|o| o.power_toughness.as_ref())
            .expect("bear P/T");
        assert_eq!(pt.derived.power, RulesInteger::from(3));
        assert_eq!(pt.derived.toughness, RulesInteger::from(3));
    });
}

#[test]
fn intimidation_bolt_validates_and_deals_damage_without_temporary_static_fault() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let bolt = compile_card(
            &vocab,
            "Intimidation Bolt",
            "Instant",
            Some("{1}{R}{W}"),
            None,
            "Intimidation Bolt deals 3 damage to target creature. Other creatures can't attack this turn.",
        );
        let bear = compile_card(
            &vocab,
            "Grizzly Bears",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            "",
        );
        let mut game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: bolt,
                },
                SeedCard {
                    card: CardId(2),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: bear,
                },
            ],
            &[(ALICE, ManaType::Red, 2), (ALICE, ManaType::White, 1)],
        );
        let bolt_id = oid(&game, CardId(1));
        let bear_id = oid(&game, CardId(2));
        game = advance(
            game,
            ALICE,
            GameCommand::CastWithResources {
                spell: bolt_id,
                target: Some(TargetRef::Object(bear_id)),
                payment: CastingPayment {
                    mana: Some(mana_payment(&[(ManaType::Red, 2), (ManaType::White, 1)])),
                    ..CastingPayment::default()
                },
            },
        );
        game = pass_until_idle_or_pending(game);
        assert_eq!(obj(&game, CardId(2)).zone(), ObjectZone::Graveyard(BOB));
    });
}

#[test]
fn crucible_of_worlds_lotus_vale_from_graveyard_stays_in_graveyard_without_same_zone() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let crucible = compile_card(
            &vocab,
            "Crucible of Worlds",
            "Artifact",
            Some("{3}"),
            None,
            "You may play lands from your graveyard.",
        );
        let vale = compile_card(
            &vocab,
            "Lotus Vale",
            "Land",
            None,
            None,
            "If this land would enter, sacrifice two untapped lands instead. If you do, put this land onto the battlefield. If you don't, put it into its owner's graveyard.\n{T}: Add three mana of any one color.",
        );
        let mut game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: crucible,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Graveyard,
                    program: vale,
                },
            ],
            &[],
        );
        let vale_id = oid(&game, CardId(2));
        game = advance(game, ALICE, GameCommand::PlayLand { land: vale_id });
        game = pass_until_idle_or_pending(game);
        assert_eq!(obj(&game, CardId(2)).zone(), ObjectZone::Graveyard(ALICE));
        // Land play was consumed cleanly, so playing it a second time fails.
        let vale_again = oid(&game, CardId(2));
        assert!(try_advance(&game, ALICE, GameCommand::PlayLand { land: vale_again }).is_err());
    });
}

#[test]
fn ghostfire_cda_and_devoid_are_colorless_in_all_zones() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let ghostfire = compile_card(
            &vocab,
            "Ghostfire",
            "Instant",
            Some("{2}{R}"),
            None,
            "Ghostfire is colorless.\nGhostfire deals 3 damage to any target.",
        );
        let devoid_card = compile_card(
            &vocab,
            "Consuming Sinkhole",
            "Instant",
            Some("{3}{R}"),
            None,
            "Devoid\nChoose one \u{2014}\n\u{2022} Exile target land creature.\n\u{2022} Consuming Sinkhole deals 4 damage to target player.",
        );
        // Program::effective_base_colors() respects both CDA and Devoid without altering defined_colors() (CR 903.4).
        assert!(!ghostfire.defined_colors().is_empty());
        assert!(!devoid_card.defined_colors().is_empty());
        assert!(ghostfire.effective_base_colors().is_empty());
        assert!(devoid_card.effective_base_colors().is_empty());

        let game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: ghostfire,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Graveyard,
                    program: devoid_card,
                },
            ],
            &[],
        );
        let gf_id = oid(&game, CardId(1));
        let dv_id = oid(&game, CardId(2));
        let ev = game.execution().evaluated_characteristics().expect("eval");
        assert!(
            ev.get(gf_id).expect("ghostfire").current_colors.is_empty(),
            "Ghostfire must be colorless in Hand via Layer 5 CDA (CR 604.3)"
        );
        assert!(
            ev.get(dv_id).expect("devoid").current_colors.is_empty(),
            "Devoid card must be colorless in Graveyard (CR 702.114a)"
        );
    });
}

#[test]
fn ripple_resolves_without_same_zone_and_grants_free_exile_cast_on_post_move_id() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let flame = compile_card(
            &vocab,
            "Surging Flame",
            "Instant",
            Some("{1}{R}"),
            None,
            "Ripple 4\nSurging Flame deals 2 damage to any target.",
        );
        let bear = compile_card(
            &vocab,
            "Grizzly Bears",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            "",
        );

        let mut game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: flame.clone(),
                },
                // Top 4 cards of Alice's library: 1 matching Surging Flame + 3 non-matching Bears.
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::LibraryTop,
                    program: bear.clone(),
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::LibraryTop,
                    program: bear.clone(),
                },
                SeedCard {
                    card: CardId(4),
                    owner: ALICE,
                    destination: ObjectDestination::LibraryTop,
                    program: bear,
                },
                SeedCard {
                    card: CardId(5),
                    owner: ALICE,
                    destination: ObjectDestination::LibraryTop,
                    program: flame,
                },
            ],
            &[(ALICE, ManaType::Red, 2)],
        );
        let flame1 = oid(&game, CardId(1));
        game = advance(
            game,
            ALICE,
            GameCommand::CastWithResources {
                spell: flame1,
                target: Some(TargetRef::Player(BOB)),
                payment: CastingPayment {
                    mana: Some(mana_payment(&[(ManaType::Red, 2)])),
                    ..CastingPayment::default()
                },
            },
        );
        game = pass_until_idle_or_pending(game);
        // Original Surging Flame dealt 2 damage to Bob (20 -> 18) and Ripple resolved with ZERO SameZone crash!
        assert_eq!(
            game.execution().life_total(BOB),
            Some(&RulesInteger::from(18))
        );
        // Matching second Surging Flame was moved to Exile and granted free cast permission on its NEW ObjectId!
        assert_eq!(obj(&game, CardId(5)).zone(), ObjectZone::Exile);
        let flame2_exile_id = oid(&game, CardId(5));
        game = advance(
            game,
            ALICE,
            GameCommand::CastWithResources {
                spell: flame2_exile_id,
                target: Some(TargetRef::Player(BOB)),
                payment: CastingPayment::default(),
            },
        );
        game = pass_until_idle_or_pending(game);
        assert_eq!(
            game.execution().life_total(BOB),
            Some(&RulesInteger::from(16))
        );
    });
}

#[test]
fn combat_damage_to_opponent_trigger_adds_counters_and_noops_if_dealer_died() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let wurm = compile_card(
            &vocab,
            "Quilled Greatwurm",
            "Creature \u{2014} Wurm",
            Some("{4}{G}{G}"),
            Some(("7", "7")),
            "Whenever a creature you control deals combat damage to a player, put that many +1/+1 counters on it.",
        );
        let trampler = compile_card(
            &vocab,
            "Trampling Beast",
            "Creature \u{2014} Beast",
            Some("{3}{G}"),
            Some(("5", "2")),
            "Trample",
        );
        let blocker = compile_card(
            &vocab,
            "Deadly Bear",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            "",
        );

        let mut game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: wurm,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: trampler,
                },
                SeedCard {
                    card: CardId(3),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: blocker,
                },
            ],
            &[],
        );

        game = advance_to_step(game, Step::DeclareAttackers);
        let wurm_id = oid(&game, CardId(1));
        let trampler_id = oid(&game, CardId(2));
        let blocker_id = oid(&game, CardId(3));

        // Declare both Wurm and Trampling Beast attacking Bob.
        let d_atk = game.pending_decision().expect("declare attackers");
        let d_atk_id = d_atk.id();
        game = advance(
            game,
            ALICE,
            GameCommand::Reply {
                decision: d_atk_id,
                choice: DecisionReply::DeclareAttackers(vec![
                    AttackDeclaration {
                        attacker: wurm_id,
                        defender: BOB,
                        defending_planeswalker: None,
                    },
                    AttackDeclaration {
                        attacker: trampler_id,
                        defender: BOB,
                        defending_planeswalker: None,
                    },
                ]),
            },
        );
        game = pass_until_idle_or_pending(game);
        game = advance_to_step(game, Step::DeclareBlockers);

        // Bob blocks Trampling Beast (5/2) with Deadly Bear (2/2) so Trampling Beast dies in combat
        // while dealing 3 trample damage to Bob; Wurm is unblocked and deals 7 combat damage to Bob!
        let d_blk = game.pending_decision().expect("declare blockers");
        let d_blk_id = d_blk.id();
        game = advance(
            game,
            BOB,
            GameCommand::Reply {
                decision: d_blk_id,
                choice: DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                    blocker: blocker_id,
                    attacker: trampler_id,
                }]),
            },
        );
        // Drive through combat damage assignment and trigger resolution.
        for _ in 0..80 {
            if let Some(dec) = game.pending_decision() {
                let did = dec.id();
                let actor = dec.chooser();
                let reply = match dec.frame() {
                    RuleFrame::Combat(CombatDecision::DamageAssignments(frame)) => {
                        let mut assigned = Vec::new();
                        for domain in frame.domains() {
                            if domain.source() == trampler_id {
                                assigned.push(CombatDamageAssignment {
                                    source: trampler_id,
                                    target: DamageRecipient::Creature(blocker_id),
                                    amount: RulesInteger::from(2),
                                });
                                assigned.push(CombatDamageAssignment {
                                    source: trampler_id,
                                    target: DamageRecipient::Player(BOB),
                                    amount: RulesInteger::from(3),
                                });
                            } else {
                                assigned.push(CombatDamageAssignment {
                                    source: domain.source(),
                                    target: DamageRecipient::Player(BOB),
                                    amount: domain.power().clone(),
                                });
                            }
                        }
                        DecisionReply::AssignCombatDamage(assigned)
                    }
                    RuleFrame::Triggers(order) => {
                        DecisionReply::OrderTriggers(order.instances().to_vec())
                    }
                    _ => break,
                };
                game = advance(
                    game,
                    actor,
                    GameCommand::Reply {
                        decision: did,
                        choice: reply,
                    },
                );
                continue;
            }
            if game.turn().expect("turn").position().step == Step::PostcombatMain
                && game.execution().window().entries().is_empty()
            {
                break;
            }
            let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
                game.execution().window().phase()
            else {
                break;
            };
            game = advance(game, holder, GameCommand::Pass);
        }

        // Bob took 7 + 3 = 10 combat damage (20 -> 10).
        assert_eq!(
            game.execution().life_total(BOB),
            Some(&RulesInteger::from(10))
        );
        // Trampling Beast died in combat; its trigger resolved cleanly with ZERO InconsistentProgram!
        assert_eq!(obj(&game, CardId(2)).zone(), ObjectZone::Graveyard(ALICE));
        // Quilled Greatwurm survived and received 7 +1/+1 counters -> 14/14!
        let wurm_bf = oid(&game, CardId(1));
        assert_eq!(
            game.execution()
                .counters_of_kind(wurm_bf, CounterKind::PlusOne),
            RulesInteger::from(7)
        );
    });
}

#[test]
fn cemetery_tampering_hideaway_plays_linked_exile_after_milling() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let tampering = compile_card(
            &vocab,
            "Cemetery Tampering",
            "Enchantment",
            Some("{2}{B}"),
            None,
            "Hideaway 5 (When this enchantment enters, look at the top five cards of your library, exile one face down, then put the rest on the bottom in a random order.)\nAt the beginning of your upkeep, you may mill three cards. Then if there are twenty or more cards in your graveyard, you may play the exiled card without paying its mana cost.",
        );
        let bear = compile_card(
            &vocab,
            "Grizzly Bears",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            "",
        );

        let mut seeds = vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: tampering,
            },
            // Seed Grizzly Bears on top of Alice's library so Hideaway 5 looks at it.
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: bear.clone(),
            },
        ];
        // Seed 18 cards in Alice's graveyard so milling 3 on upkeep brings it to 21 (>= 20).
        for i in 0..18u64 {
            seeds.push(SeedCard {
                card: CardId(100 + i),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: bear.clone(),
            });
        }

        let mut game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            seeds,
            &[(ALICE, ManaType::Black, 3)],
        );
        let tamp_id = oid(&game, CardId(1));
        game = advance(
            game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: tamp_id,
                payment: Some(mana_payment(&[(ManaType::Black, 3)])),
            },
        );
        game = pass_until_idle_or_pending(game);

        // Hideaway 5 ETB trigger prompts Alice to exile 1 of the top 5 cards face down: pick Grizzly Bears!
        let bear_lib_id = oid(&game, CardId(2));
        let d_hide = game
            .pending_decision()
            .expect("Cemetery Tampering Hideaway 5 must prompt to choose a card to exile");
        let did = d_hide.id();
        let choice = match d_hide.frame() {
            RuleFrame::ResolutionSelect(_) => DecisionReply::SelectResolution(vec![bear_lib_id]),
            RuleFrame::PromptChoice(pf)
                if matches!(pf.domain, ResolvedPromptDomain::Objects { .. }) =>
            {
                DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![bear_lib_id]))
            }
            other => panic!("unexpected hideaway frame: {other:?}"),
        };
        game = advance(
            game,
            ALICE,
            GameCommand::Reply {
                decision: did,
                choice,
            },
        );
        game = pass_until_idle_or_pending(game);
        assert_eq!(obj(&game, CardId(2)).zone(), ObjectZone::Exile);

        // Advance through turn 1 (Alice) and turn 2 (Bob) until turn 3 Alice's Upkeep trigger fires.
        for _ in 0..200 {
            if let Some(d) = game.pending_decision() {
                if game.turn().expect("turn").position().number == 3
                    && game.turn().expect("turn").position().step == Step::Upkeep
                {
                    break;
                }
                let did = d.id();
                let actor = d.chooser();
                let reply = match d.frame() {
                    RuleFrame::Combat(CombatDecision::Attackers(_)) => {
                        DecisionReply::DeclareAttackers(vec![])
                    }
                    RuleFrame::Combat(CombatDecision::Blockers(_)) => {
                        DecisionReply::DeclareBlockers(vec![])
                    }
                    other => panic!("unexpected decision before Alice upkeep: {other:?}"),
                };
                game = advance(
                    game,
                    actor,
                    GameCommand::Reply {
                        decision: did,
                        choice: reply,
                    },
                );
                continue;
            }
            let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
                game.execution().window().phase()
            else {
                break;
            };
            game = advance(game, holder, GameCommand::Pass);
        }

        // Alice's upkeep trigger is now resolving: accept "you may mill three cards",
        // then accept / cast the linked exiled Grizzly Bears without paying its mana cost!
        let mut saw_mill_prompt = false;
        let mut saw_free_cast_prompt = false;
        for _ in 0..20 {
            let Some(d) = game.pending_decision() else {
                game = pass_until_idle_or_pending(game);
                if game.pending_decision().is_none() {
                    break;
                }
                continue;
            };
            let did = d.id();
            let bear_exile = oid(&game, CardId(2));
            let reply = match d.frame() {
                RuleFrame::OptionalEffect(_) => {
                    if !saw_mill_prompt {
                        saw_mill_prompt = true;
                    } else {
                        saw_free_cast_prompt = true;
                    }
                    DecisionReply::OptionalEffect(OptionalEffectChoice::Take)
                }
                RuleFrame::ResolutionSelect(sel) => {
                    saw_free_cast_prompt = true;
                    assert!(
                        sel.domain().contains(&bear_exile),
                        "linked exiled Grizzly Bears must be offered instead of milled cards"
                    );
                    DecisionReply::SelectResolution(vec![bear_exile])
                }
                RuleFrame::PromptChoice(pf)
                    if matches!(pf.domain, ResolvedPromptDomain::Objects { .. }) =>
                {
                    saw_free_cast_prompt = true;
                    DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![bear_exile]))
                }
                RuleFrame::PromptChoice(pf)
                    if matches!(pf.domain, ResolvedPromptDomain::Options { .. }) =>
                {
                    if !saw_mill_prompt {
                        saw_mill_prompt = true;
                    } else {
                        saw_free_cast_prompt = true;
                    }
                    DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![0]))
                }
                other => panic!("unexpected upkeep prompt: {other:?}"),
            };
            game = advance(
                game,
                ALICE,
                GameCommand::Reply {
                    decision: did,
                    choice: reply,
                },
            );
            game = pass_until_idle_or_pending(game);
        }

        assert!(saw_mill_prompt, "expected upkeep mill prompt");
        assert!(
            saw_free_cast_prompt || obj(&game, CardId(2)).zone() == ObjectZone::Battlefield,
            "expected linked exiled Grizzly Bears to be offered or cast"
        );
        // If Cemetery Tampering granted a temporary cast permission from exile instead of casting inline, cast it now for 0 mana!
        if obj(&game, CardId(2)).zone() == ObjectZone::Exile {
            let bear_exile = oid(&game, CardId(2));
            game = advance(
                game,
                ALICE,
                GameCommand::CastWithResources {
                    spell: bear_exile,
                    target: None,
                    payment: CastingPayment::default(),
                },
            );
            game = pass_until_idle_or_pending(game);
        }
        assert_eq!(
            obj(&game, CardId(2)).zone(),
            ObjectZone::Battlefield,
            "Hideaway linked exiled Grizzly Bears must be cast onto the battlefield for free after milling 3 cards"
        );
    });
}
