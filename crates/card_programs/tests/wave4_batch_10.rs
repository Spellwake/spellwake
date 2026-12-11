//! End-to-end regression tests for Wave 4 batch `44_wave4_batch_10`:
//! 1. `non_intervening_if_lowered_as_intervening_if` (CR 603.4):
//!    - Stormbeacon Blade: `"Whenever equipped creature attacks, draw a card if you control three
//!      or more attacking creatures."` has a trailing `if` clause checked only on resolution, so
//!      attacking with equipped Hanweir Garrison alone stacks BOTH triggers; ordering Hanweir first
//!      creates 2 attacking tokens (3 attackers total) so Stormbeacon Blade draws a card, whereas
//!      ordering Stormbeacon Blade first resolves without drawing.
//!    - Viv Vision, Teen Synthezoid: `"Whenever Viv Vision attacks, draw a card if her power is 4
//!      or greater."` stacks even when Viv attacks at power 2, so pumping her to 5/6 in response
//!      causes her trigger to draw a card on resolution (while not pumping resolves without drawing).
//! 2. `noncreature_nonland_filter_drops_creature`:
//!    - Mardu Charm (mode 3): `"Target opponent reveals their hand. You choose a noncreature,
//!      nonland card from it. That player discards that card."` excludes both Creature and Land
//!      cards from the `PromptChoice` candidates (forbidden_types = Creature | Land).
//!    - Elspeth's Nightmare (Chapter II): same filter excludes both Creature and Land cards from
//!      the `PromptChoice` candidates.
//! 3. `one_or_more_attacks_triggers_per_creature` (CR 508.3a):
//!    - Alibou, Ancient Witness: `"Whenever one or more artifact creatures you control attack, ..."`
//!      fires a single trigger instance when two artifact creatures attack simultaneously.
//!    - Dollmaker's Shop // Porcelain Gallery: `"Whenever one or more non-Toy creatures you control
//!      attack a player, create a 1/1 white Toy artifact creature token."` fires a single trigger
//!      instance and creates one Toy token when two non-Toy creatures attack simultaneously.

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    combat::{AttackDeclaration, CombatDecision, CombatRules},
    effects::{DecisionReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    mana::{CastMode, CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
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

fn grizzly_bears_program() -> Program {
    compile_single(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    )
}

fn lightning_bolt_program() -> Program {
    compile_single(
        "Lightning Bolt",
        Some("{R}"),
        "Instant",
        "Lightning Bolt deals 3 damage to any target.",
        None,
    )
}

fn giant_growth_program() -> Program {
    compile_single(
        "Giant Growth",
        Some("{G}"),
        "Instant",
        "Target creature gets +3/+3 until end of turn.",
        None,
    )
}

fn seed(id: u64, owner: SeatId, dest: ObjectDestination, program: Program) -> SeedCard {
    SeedCard {
        card: CardId(id),
        owner,
        destination: dest,
        program,
    }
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

fn start_game_at_step(
    mut cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
    filler_per_player: usize,
    step: Step,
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
        "wave4-batch-10-e2e".into(),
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
    GameState::initialize_scheduled(GameId(4410), context, seed, TurnStart { number: 1, step })
        .expect("init")
        .into_state()
        .with_entropy(spellwake_engine::shuffle::EntropyTape::new(vec![1; 64]))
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

fn resolve_top(state: &GameState) -> GameState {
    let mut s = pass(state);
    s = pass(&s);
    while let Some(dec) = s.pending_decision() {
        match dec.frame() {
            RuleFrame::TimestampOrder(order) => {
                let ids = order.members().iter().map(|m| m.member).collect();
                s = reply(&s, DecisionReply::TimestampOrder(ids));
            }
            _ => break,
        }
    }
    s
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

fn hand_count(state: &GameState, owner: SeatId) -> usize {
    state
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Hand(owner))
        .count()
}

fn battlefield_count(state: &GameState) -> usize {
    state
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Battlefield)
        .count()
}

fn advance_to_attackers(mut state: GameState) -> GameState {
    for _ in 0..200 {
        if let Some(dec) = state.pending_decision() {
            match dec.frame() {
                RuleFrame::Combat(CombatDecision::Attackers(_)) => return state,
                RuleFrame::Combat(CombatDecision::Blockers(_)) => {
                    state = reply(&state, DecisionReply::DeclareBlockers(vec![]));
                    continue;
                }
                RuleFrame::Triggers(order) => {
                    state = reply(
                        &state,
                        DecisionReply::OrderTriggers(order.instances().to_vec()),
                    );
                    continue;
                }
                other => panic!("unexpected decision while advancing to attackers: {other:?}"),
            }
        }
        state = pass(&state);
    }
    panic!("did not reach DeclareAttackers decision");
}

fn advance_to_turn_step(mut state: GameState, target_turn: u64, target_step: Step) -> GameState {
    for _ in 0..300 {
        let pos = state.turn().expect("turn").position();
        if pos.number == target_turn
            && pos.step == target_step
            && state.pending_decision().is_none()
        {
            return state;
        }
        if let Some(dec) = state.pending_decision() {
            match dec.frame() {
                RuleFrame::Combat(CombatDecision::Attackers(_)) => {
                    state = reply(&state, DecisionReply::DeclareAttackers(vec![]));
                }
                RuleFrame::Combat(CombatDecision::Blockers(_)) => {
                    state = reply(&state, DecisionReply::DeclareBlockers(vec![]));
                }
                RuleFrame::Triggers(order) => {
                    state = reply(
                        &state,
                        DecisionReply::OrderTriggers(order.instances().to_vec()),
                    );
                }
                other => panic!("unexpected decision while advancing: {other:?}"),
            }
            continue;
        }
        state = pass(&state);
    }
    panic!("did not reach turn {target_turn} step {target_step:?}");
}

// =========================================================================
// 1. non_intervening_if_lowered_as_intervening_if (CR 603.4)
// =========================================================================

#[test]
fn stormbeacon_blade_trailing_if_stacks_and_checks_on_resolution() {
    let blade = compile_single(
        "Stormbeacon Blade",
        Some("{1}{W}"),
        "Artifact — Equipment",
        "Equipped creature gets +3/+0.\nWhenever equipped creature attacks, draw a card if you control three or more attacking creatures.\nEquip {2}",
        None,
    );
    assert_eq!(blade.triggered.len(), 1);
    assert!(
        blade.triggered[0].condition.intervening_if.is_none(),
        "CR 603.4: Stormbeacon Blade trailing `if` must NOT be lowered as intervening_if"
    );
    assert!(
        !blade.triggered[0].condition.recheck_on_resolution,
        "CR 603.4: Stormbeacon Blade trailing `if` must NOT set recheck_on_resolution"
    );

    let garrison = compile_single(
        "Hanweir Garrison",
        Some("{2}{R}"),
        "Creature — Human Soldier",
        "Whenever Hanweir Garrison attacks, create two 1/1 red Human creature tokens that are tapped and attacking.",
        Some(("2", "3")),
    );

    let setup_attack = || {
        let mut s = start_game_at_step(
            vec![
                seed(
                    1,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    blade.clone(),
                ),
                seed(
                    2,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    garrison.clone(),
                ),
            ],
            &[(ALICE, ManaType::Colourless, 2)],
            5,
            Step::PrecombatMain,
        );
        let blade_id = obj_id(&s, 1);
        let garrison_id = obj_id(&s, 2);
        let equip_id = blade.activated[0].id;

        // Activate Equip {2} targeting Hanweir Garrison on Turn 1 and resolve.
        s = submit(
            &s,
            ALICE,
            GameCommand::ActivateAbility {
                source: blade_id,
                ability: equip_id,
                target: TargetRef::Object(garrison_id),
                payment: pay_mana(&[(ManaType::Colourless, 2)]),
            },
        );
        s = resolve_top(&s);

        // Advance to Turn 3 DeclareAttackers so Hanweir Garrison does not have summoning sickness.
        s = advance_to_turn_step(s, 3, Step::PrecombatMain);
        s = advance_to_attackers(s);

        // Attack with Hanweir Garrison ALONE (1 declared attacker).
        s = reply(
            &s,
            DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                attacker: garrison_id,
                defender: BOB,
                defending_planeswalker: None,
            }]),
        );
        (s, garrison_id, blade_id)
    };

    // Case A & Case B: Order the two triggers in both possible orders.
    // Whichever order resolves Garrison first (creating 2 attacking tokens -> 3 attackers total)
    // must cause Stormbeacon Blade to draw a card; the reverse order (Blade resolves first with
    // only 1 attacker) must resolve cleanly without drawing a card.
    let mut saw_garrison_first_drew = false;
    let mut saw_blade_first_no_draw = false;
    for reverse in [false, true] {
        let (mut s, _garrison_id, _blade_id) = setup_attack();
        let mut order = match s.pending_decision().map(|d| d.frame()) {
            Some(RuleFrame::Triggers(to)) => to.instances().to_vec(),
            other => panic!(
                "CR 603.4: BOTH Garrison and Stormbeacon Blade must trigger (expected RuleFrame::Triggers with 2 instances), got {other:?}"
            ),
        };
        assert_eq!(order.len(), 2, "both attack triggers must stack");
        if reverse {
            order.reverse();
        }
        s = reply(&s, DecisionReply::OrderTriggers(order));
        assert_eq!(s.execution().window().entries().len(), 2);

        let bf_before = battlefield_count(&s);
        let hand_before = hand_count(&s, ALICE);
        // Resolve top trigger.
        s = resolve_top(&s);
        let garrison_resolved_first = battlefield_count(&s) == bf_before + 2;
        // Resolve bottom trigger.
        s = resolve_top(&s);
        assert_eq!(battlefield_count(&s), bf_before + 2);
        if garrison_resolved_first {
            assert_eq!(
                hand_count(&s, ALICE),
                hand_before + 1,
                "Stormbeacon Blade must draw a card when Garrison resolves first (3 attackers on resolution)"
            );
            saw_garrison_first_drew = true;
        } else {
            assert_eq!(
                hand_count(&s, ALICE),
                hand_before,
                "Stormbeacon Blade must NOT draw when Blade resolves first (only 1 attacker on resolution)"
            );
            saw_blade_first_no_draw = true;
        }
    }
    assert!(saw_garrison_first_drew && saw_blade_first_no_draw);
}

#[test]
fn viv_vision_trailing_if_stacks_at_power_2_and_draws_if_pumped_in_response() {
    let viv = compile_single(
        "Viv Vision, Teen Synthezoid",
        Some("{2}{U}"),
        "Legendary Artifact Creature — Robot Hero",
        "Whenever Viv Vision attacks, draw a card if her power is 4 or greater.\n{7}: Put two +1/+1 counters on Viv Vision. This ability costs {3} less to activate if Viv Vision entered this turn. Activate only once.",
        Some(("2", "3")),
    );
    assert_eq!(viv.triggered.len(), 1);
    assert!(
        viv.triggered[0].condition.intervening_if.is_none(),
        "CR 603.4: Viv Vision trailing `if` must NOT be lowered as intervening_if"
    );
    assert!(
        !viv.triggered[0].condition.recheck_on_resolution,
        "CR 603.4: Viv Vision trailing `if` must NOT set recheck_on_resolution"
    );

    let growth = giant_growth_program();

    let setup_viv_attack = |with_growth: bool| {
        let mut cards = vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                viv.clone(),
            ),
            seed(
                3,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                forest_program(),
            ),
        ];
        if with_growth {
            cards.push(seed(2, ALICE, ObjectDestination::Hand, growth.clone()));
        }
        let mut s = start_game_at_step(cards, &[], 5, Step::PrecombatMain);
        // Advance to Turn 3 so Viv Vision does not have summoning sickness.
        s = advance_to_turn_step(s, 3, Step::PrecombatMain);
        s = advance_to_attackers(s);
        let viv_id = obj_id(&s, 1);
        s = reply(
            &s,
            DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                attacker: viv_id,
                defender: BOB,
                defending_planeswalker: None,
            }]),
        );
        (s, viv_id)
    };

    // Case A: Viv attacks at power 2 -> trigger MUST stack -> Alice casts Giant Growth in response
    // (Viv becomes 5/6) -> Viv's trigger resolves and draws a card!
    {
        let (mut s, viv_id) = setup_viv_attack(true);
        assert_eq!(
            s.execution().window().entries().len(),
            1,
            "CR 603.4: Viv Vision's trigger must stack even when attacking with power 2"
        );
        let growth_id = obj_id(&s, 2);
        let forest_id = obj_id(&s, 3);
        // Tap Forest for {G} before casting Giant Growth in response to Viv's attack trigger.
        s = submit(
            &s,
            ALICE,
            GameCommand::ActivateMana {
                source: forest_id,
                ability: spellwake_engine::mana::ManaAbilityRef::BasicLand(
                    spellwake_engine::land::BasicLandType::Forest,
                ),
            },
        );
        s = submit(
            &s,
            ALICE,
            GameCommand::CastWithResources {
                spell: growth_id,
                target: Some(TargetRef::Object(viv_id)),
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::Green, 1)]),
                    ..Default::default()
                },
            },
        );
        let hand_before_draw = hand_count(&s, ALICE);
        // Resolve Giant Growth (+3/+3 -> Viv is 5/6).
        s = resolve_top(&s);
        // Resolve Viv's attack trigger -> power is 5 >= 4 -> Alice draws a card!
        s = resolve_top(&s);
        assert_eq!(
            hand_count(&s, ALICE),
            hand_before_draw + 1,
            "Viv Vision must draw a card when pumped to power >= 4 before resolution"
        );
    }

    // Case B: Viv attacks at power 2 without pump -> trigger stacks and resolves without drawing.
    {
        let (mut s, _viv_id) = setup_viv_attack(false);
        assert_eq!(s.execution().window().entries().len(), 1);
        let hand_before = hand_count(&s, ALICE);
        s = resolve_top(&s);
        assert_eq!(
            hand_count(&s, ALICE),
            hand_before,
            "Viv Vision must NOT draw when her power is still 2 on resolution"
        );
    }
}

// =========================================================================
// 2. noncreature_nonland_filter_drops_creature
// =========================================================================

#[test]
fn mardu_charm_mode3_excludes_both_creatures_and_lands() {
    let mardu = compile_single(
        "Mardu Charm",
        Some("{R}{W}{B}"),
        "Instant",
        "Choose one —\n• Mardu Charm deals 4 damage to target creature.\n• Create two 1/1 white Warrior creature tokens. They gain first strike until end of turn.\n• Target opponent reveals their hand. You choose a noncreature, nonland card from it. That player discards that card.",
        None,
    );

    // Case A: Bob holds Creature (Grizzly Bears), Land (Forest), and two noncreature, nonland
    // cards (Lightning Bolt and Giant Growth). PromptChoice candidates must contain ONLY Bolt and
    // Giant Growth (excluding both Bears and Forest).
    {
        let mut s = start_game_at_step(
            vec![
                seed(1, ALICE, ObjectDestination::Hand, mardu.clone()),
                seed(2, BOB, ObjectDestination::Hand, grizzly_bears_program()),
                seed(3, BOB, ObjectDestination::Hand, forest_program()),
                seed(4, BOB, ObjectDestination::Hand, lightning_bolt_program()),
                seed(5, BOB, ObjectDestination::Hand, giant_growth_program()),
            ],
            &[
                (ALICE, ManaType::Red, 1),
                (ALICE, ManaType::White, 1),
                (ALICE, ManaType::Black, 1),
            ],
            3,
            Step::PrecombatMain,
        );
        let mardu_id = obj_id(&s, 1);
        let bears_id = obj_id(&s, 2);
        let forest_id = obj_id(&s, 3);
        let bolt_id = obj_id(&s, 4);
        let growth_id = obj_id(&s, 5);

        s = submit(
            &s,
            ALICE,
            GameCommand::CastWithResources {
                spell: mardu_id,
                target: None,
                payment: CastingPayment {
                    mana: pay_mana(&[
                        (ManaType::Red, 1),
                        (ManaType::White, 1),
                        (ManaType::Black, 1),
                    ]),
                    modes: vec![CastMode {
                        mode: 2, // Mode 3 (0-indexed)
                        target: Some(TargetRef::Player(BOB)),
                        targets: vec![],
                    }],
                    ..Default::default()
                },
            },
        );
        s = resolve_top(&s);

        let candidates = match s.pending_decision().map(|d| d.frame()) {
            Some(RuleFrame::PromptChoice(pc)) => match &pc.domain {
                ResolvedPromptDomain::Objects { candidates, .. } => candidates.clone(),
                other => panic!("expected Objects prompt domain, got {other:?}"),
            },
            other => panic!("expected PromptChoice for Mardu Charm mode 3, got {other:?}"),
        };
        assert_eq!(
            candidates.len(),
            2,
            "Mardu Charm mode 3 must offer ONLY the 2 noncreature, nonland cards; got {candidates:?}"
        );
        assert!(candidates.contains(&bolt_id));
        assert!(candidates.contains(&growth_id));
        assert!(!candidates.contains(&bears_id));
        assert!(!candidates.contains(&forest_id));

        s = reply(
            &s,
            DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![bolt_id])),
        );
        assert_eq!(
            object_of_card(&s, 4).zone(),
            ObjectZone::Graveyard(BOB),
            "chosen noncreature, nonland card (Bolt) must be discarded"
        );
        assert_eq!(object_of_card(&s, 2).zone(), ObjectZone::Hand(BOB));
        assert_eq!(object_of_card(&s, 3).zone(), ObjectZone::Hand(BOB));
        assert_eq!(object_of_card(&s, 5).zone(), ObjectZone::Hand(BOB));
    }

    // Case B: Bob holds ONLY a Creature and a Land -> no legal card to choose, nothing discarded.
    {
        let mut s = start_game_at_step(
            vec![
                seed(1, ALICE, ObjectDestination::Hand, mardu),
                seed(2, BOB, ObjectDestination::Hand, grizzly_bears_program()),
                seed(3, BOB, ObjectDestination::Hand, forest_program()),
            ],
            &[
                (ALICE, ManaType::Red, 1),
                (ALICE, ManaType::White, 1),
                (ALICE, ManaType::Black, 1),
            ],
            3,
            Step::PrecombatMain,
        );
        let mardu_id = obj_id(&s, 1);

        s = submit(
            &s,
            ALICE,
            GameCommand::CastWithResources {
                spell: mardu_id,
                target: None,
                payment: CastingPayment {
                    mana: pay_mana(&[
                        (ManaType::Red, 1),
                        (ManaType::White, 1),
                        (ManaType::Black, 1),
                    ]),
                    modes: vec![CastMode {
                        mode: 2,
                        target: Some(TargetRef::Player(BOB)),
                        targets: vec![],
                    }],
                    ..Default::default()
                },
            },
        );
        s = resolve_top(&s);
        assert!(
            s.pending_decision().is_none(),
            "no prompt should be presented when opponent holds only creatures and lands"
        );
        assert_eq!(
            object_of_card(&s, 2).zone(),
            ObjectZone::Hand(BOB),
            "Grizzly Bears must NOT be discarded by Mardu Charm mode 3"
        );
        assert_eq!(object_of_card(&s, 3).zone(), ObjectZone::Hand(BOB));
    }
}

#[test]
fn elspeths_nightmare_chapter2_excludes_both_creatures_and_lands() {
    let nightmare = compile_single(
        "Elspeth's Nightmare",
        Some("{2}{B}"),
        "Enchantment — Saga",
        "(As this Saga enters and after your draw step, add a lore counter. Sacrifice after III.)\nI — Destroy target creature an opponent controls with power 2 or less.\nII — Target opponent reveals their hand. You choose a noncreature, nonland card from it. That player discards that card.\nIII — Exile target opponent's graveyard.",
        None,
    );

    let mut s = start_game_at_step(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, nightmare),
            seed(2, BOB, ObjectDestination::Hand, grizzly_bears_program()),
            seed(3, BOB, ObjectDestination::Hand, forest_program()),
            seed(4, BOB, ObjectDestination::Hand, lightning_bolt_program()),
            seed(5, BOB, ObjectDestination::Hand, giant_growth_program()),
        ],
        &[
            (ALICE, ManaType::Colourless, 2),
            (ALICE, ManaType::Black, 1),
        ],
        6,
        Step::PrecombatMain,
    );
    let nightmare_id = obj_id(&s, 1);
    let bears_id = obj_id(&s, 2);
    let forest_id = obj_id(&s, 3);
    let bolt_id = obj_id(&s, 4);
    let growth_id = obj_id(&s, 5);

    // Cast Elspeth's Nightmare on Turn 1 (enters with 1 lore counter; Chapter I has no legal
    // creature target on battlefield, so it does not go on the stack).
    s = submit(
        &s,
        ALICE,
        GameCommand::CastWithResources {
            spell: nightmare_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Colourless, 2), (ManaType::Black, 1)]),
                ..Default::default()
            },
        },
    );
    s = resolve_top(&s);

    // Advance through Turn 1 (Alice) -> Turn 2 (Bob) -> Turn 3 (Alice PrecombatMain) where Saga
    // gets its 2nd lore counter and triggers Chapter II.
    let mut saw_chapter2_target = false;
    for _ in 0..200 {
        if let Some(dec) = s.pending_decision() {
            match dec.frame() {
                RuleFrame::TriggerTarget(_) => {
                    s = reply(&s, DecisionReply::TriggerTarget(TargetRef::Player(BOB)));
                    saw_chapter2_target = true;
                    break;
                }
                RuleFrame::Combat(CombatDecision::Attackers(_)) => {
                    s = reply(&s, DecisionReply::DeclareAttackers(vec![]));
                    continue;
                }
                RuleFrame::Combat(CombatDecision::Blockers(_)) => {
                    s = reply(&s, DecisionReply::DeclareBlockers(vec![]));
                    continue;
                }
                other => panic!("unexpected decision while advancing to Chapter II: {other:?}"),
            }
        }
        s = pass(&s);
    }
    assert!(
        saw_chapter2_target,
        "Chapter II must trigger on Alice's next PrecombatMain"
    );

    // Resolve Chapter II trigger.
    s = resolve_top(&s);

    let candidates = match s.pending_decision().map(|d| d.frame()) {
        Some(RuleFrame::PromptChoice(pc)) => match &pc.domain {
            ResolvedPromptDomain::Objects { candidates, .. } => candidates.clone(),
            other => panic!("expected Objects prompt domain, got {other:?}"),
        },
        other => panic!("expected PromptChoice for Elspeth's Nightmare Chapter II, got {other:?}"),
    };
    assert_eq!(
        candidates.len(),
        2,
        "Elspeth's Nightmare Chapter II must offer ONLY the 2 noncreature, nonland cards; got {candidates:?}"
    );
    assert!(candidates.contains(&bolt_id));
    assert!(candidates.contains(&growth_id));
    assert!(!candidates.contains(&bears_id));
    assert!(!candidates.contains(&forest_id));

    s = reply(
        &s,
        DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![bolt_id])),
    );
    assert_eq!(object_of_card(&s, 4).zone(), ObjectZone::Graveyard(BOB));
    assert_eq!(object_of_card(&s, 2).zone(), ObjectZone::Hand(BOB));
    assert_eq!(object_of_card(&s, 3).zone(), ObjectZone::Hand(BOB));
}

// =========================================================================
// 3. one_or_more_attacks_triggers_per_creature (CR 508.3a)
// =========================================================================

#[test]
fn alibou_one_or_more_artifact_creatures_attack_triggers_once() {
    let alibou = compile_single(
        "Alibou, Ancient Witness",
        Some("{3}{R}{W}"),
        "Legendary Artifact Creature — Golem",
        "Other artifact creatures you control have haste.\nWhenever one or more artifact creatures you control attack, Alibou, Ancient Witness deals X damage to any target and you scry X, where X is the number of tapped artifacts you control.",
        Some(("4", "5")),
    );
    let myr = compile_single(
        "Memnite",
        Some("{0}"),
        "Artifact Creature — Construct",
        "",
        Some(("1", "1")),
    );

    let mut s = start_game_at_step(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                alibou,
            ),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                myr.clone(),
            ),
            seed(
                3,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                myr,
            ),
        ],
        &[],
        5,
        Step::DeclareAttackers,
    );
    let myr1_id = obj_id(&s, 2);
    let myr2_id = obj_id(&s, 3);

    // Attack with TWO artifact creatures simultaneously.
    s = reply(
        &s,
        DecisionReply::DeclareAttackers(vec![
            AttackDeclaration {
                attacker: myr1_id,
                defender: BOB,
                defending_planeswalker: None,
            },
            AttackDeclaration {
                attacker: myr2_id,
                defender: BOB,
                defending_planeswalker: None,
            },
        ]),
    );

    // Must NOT ask for TriggerOrder (only 1 trigger instance!); goes straight to TriggerTarget.
    assert!(
        s.pending_decision()
            .is_some_and(|d| matches!(d.frame(), RuleFrame::TriggerTarget(_))),
        "CR 508.3a: Alibou must trigger ONCE for two attacking artifact creatures (expected RuleFrame::TriggerTarget directly, got {:?})",
        s.pending_decision()
    );
    s = reply(&s, DecisionReply::TriggerTarget(TargetRef::Player(BOB)));
    assert_eq!(
        s.execution().window().entries().len(),
        1,
        "CR 508.3a: exactly one Alibou trigger must be on the stack"
    );

    // Resolve Alibou's trigger: 2 tapped artifacts (the two attacking Memnites) -> 2 damage + scry 2.
    s = resolve_top(&s);
    assert_eq!(
        s.execution().life_total(BOB).cloned(),
        Some(18.into()),
        "Bob must take 2 damage once (not 4 from two triggers)"
    );
}

#[test]
fn dollmakers_shop_one_or_more_non_toy_creatures_attack_triggers_once() {
    let shop = compile_single(
        "Dollmaker's Shop",
        Some("{1}{W}"),
        "Enchantment — Room",
        "Whenever one or more non-Toy creatures you control attack a player, create a 1/1 white Toy artifact creature token.",
        None,
    );
    let bears = grizzly_bears_program();

    let mut s = start_game_at_step(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                shop,
            ),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                bears.clone(),
            ),
            seed(
                3,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                bears,
            ),
        ],
        &[],
        5,
        Step::PrecombatMain,
    );
    // Advance to Turn 3 DeclareAttackers so the Bears do not have summoning sickness.
    s = advance_to_turn_step(s, 3, Step::PrecombatMain);
    s = advance_to_attackers(s);
    let bear1_id = obj_id(&s, 2);
    let bear2_id = obj_id(&s, 3);

    // Attack Bob with TWO non-Toy creatures simultaneously.
    s = reply(
        &s,
        DecisionReply::DeclareAttackers(vec![
            AttackDeclaration {
                attacker: bear1_id,
                defender: BOB,
                defending_planeswalker: None,
            },
            AttackDeclaration {
                attacker: bear2_id,
                defender: BOB,
                defending_planeswalker: None,
            },
        ]),
    );

    // Must NOT have TriggerOrder; exactly 1 trigger on stack.
    assert!(
        s.pending_decision().is_none(),
        "CR 508.3a: Dollmaker's Shop must trigger once (no TriggerOrder prompt), got {:?}",
        s.pending_decision()
    );
    assert_eq!(
        s.execution().window().entries().len(),
        1,
        "CR 508.3a: exactly one Dollmaker's Shop trigger must be on the stack"
    );

    let bf_before = battlefield_count(&s);
    s = resolve_top(&s);
    let bf_after = battlefield_count(&s);
    assert_eq!(
        bf_after,
        bf_before + 1,
        "Dollmaker's Shop must create exactly ONE 1/1 Toy token, not two"
    );
}
