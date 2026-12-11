//! End-to-end regression tests for Wave 4 batch `38_wave4_batch_04`:
//! 1. `class_level_static_abilities_ungated`:
//!    - Innkeeper's Talent (Level 2 ward {1} on permanents with counters, Level 3 DoublePlacedCounters)
//!    - Artist's Talent (Level 2 noncreature spell cost {1} less, Level 3 +2 noncombat damage to opponents/their permanents)
//! 2. `custom_token_name_and_legendary_dropped`:
//!    - Abby, Merciless Soldier (tokens named "Cordyceps Infected" per CR 111.4)
//!    - The Coming of Galactus (Legendary token named "Galactus", enforcing CR 111.4 + CR 704.5j)
//! 3. `deals_damage_trigger_splits_simultaneous_recipients`:
//!    - Phantom Nishoba (trample across blocker + player stacks ONE grouped trigger gaining 7 life per CR 603.2c)
//!    - Cecil, Dark Knight // Cecil, Redeemed Paladin (double-blocked 1+1 damage stacks ONE Darkness trigger, loses 2 life, and transforms ONCE to 4/4 Redeemed Paladin)

use std::sync::Arc;

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    characteristics::KeywordAbility,
    checks::CheckDecision,
    combat::{
        AttackDeclaration, BlockDeclaration, CombatDamageAssignment, CombatDecision, CombatRules,
    },
    damage::DamageRecipient,
    effects::{CounterKind, DecisionReply, OptionalEffectChoice, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    mana::{CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, GameObject, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{Program, Supertype},
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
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

fn compile_transform_dfc(front: CustomCardFaceRules, back: CustomCardFaceRules) -> Program {
    let name = format!("{} // {}", front.name, back.name);
    let input = CustomCardCompileInput {
        layout: "transform".to_owned(),
        rarity: "rare".to_owned(),
        faces: vec![front, back],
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
    compile_single("Forest", None, "Basic Land — Forest", "{T}: Add {G}.", None)
}

fn seed(id: u64, owner: SeatId, destination: ObjectDestination, program: Program) -> SeedCard {
    SeedCard {
        card: CardId(id),
        owner,
        destination,
        program,
    }
}

fn start_game(mut cards: Vec<SeedCard>, mana: &[(SeatId, ManaType, i64)]) -> GameState {
    let filler = forest_program();
    let mut next_id = 9000u64;
    for owner in [ALICE, BOB] {
        for _ in 0..10 {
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
        "wave4-batch-04-e2e".into(),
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
        GameId(4004),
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

fn try_submit(
    state: &GameState,
    actor: SeatId,
    command: GameCommand,
) -> Result<GameState, spellwake_engine::game::GameError> {
    state
        .advance(GameInput {
            basis: state.basis().clone(),
            actor,
            command,
        })
        .map(|t| t.into_state())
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

fn pass_until_prompt_or_empty_stack(mut state: GameState) -> GameState {
    for _ in 0..40 {
        if let Some(decision) = state.pending_decision() {
            if let RuleFrame::TimestampOrder(order) = decision.frame() {
                let choice = DecisionReply::TimestampOrder(
                    order.members().iter().map(|m| m.member).collect(),
                );
                state = reply(&state, choice);
                continue;
            }
            return state;
        }
        if state.execution().window().entries().is_empty() {
            return state;
        }
        state = pass(&state);
    }
    state
}

fn object_of_card(state: &GameState, card: u64) -> GameObject {
    state
        .execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.card_id() == Some(CardId(card)))
        .unwrap_or_else(|| panic!("missing CardId({card})"))
        .clone()
}

fn obj_id(state: &GameState, card: u64) -> ObjectId {
    object_of_card(state, card).id()
}

fn advance_to_step(mut state: GameState, active: SeatId, target_step: Step) -> GameState {
    for _ in 0..120 {
        let cur_active = state.execution().window().active_player();
        let pos = state.turn().expect("turn state").position();
        if cur_active == active && pos.step == target_step {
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
                other => panic!("unexpected decision while advancing: {other:?}"),
            }
            continue;
        }
        state = pass(&state);
    }
    panic!("did not reach ({active:?}, {target_step:?}) within 120 steps");
}

fn advance_to_attackers_prompt_for(mut state: GameState, attacker_seat: SeatId) -> GameState {
    for _ in 0..120 {
        if let Some(decision) = state.pending_decision() {
            match decision.frame() {
                RuleFrame::Combat(CombatDecision::Attackers(_))
                    if decision.chooser() == attacker_seat =>
                {
                    return state;
                }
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
                other => panic!("unexpected decision while advancing to attackers: {other:?}"),
            }
            continue;
        }
        state = pass(&state);
    }
    panic!("never reached attackers prompt for {attacker_seat:?}");
}

// ============================================================================
// 1. class_level_static_abilities_ungated
// ============================================================================

#[test]
fn innkeepers_talent_level_2_ward_and_level_3_counter_doubling_are_gated() {
    let innkeepers = compile_single(
        "Innkeeper's Talent",
        Some("{1}{G}"),
        "Enchantment — Class",
        "(Gain the next level as a sorcery to add its ability.)\n\
         At the beginning of combat on your turn, put a +1/+1 counter on target creature you control.\n\
         {G}: Level 2\n\
         Permanents you control with counters on them have ward {1}.\n\
         {3}{G}: Level 3\n\
         If you would put one or more counters on a permanent or player, put twice that many of each of those kinds of counters on that permanent or player instead.",
        None,
    );
    assert!(
        innkeepers.static_conditions.len() >= 2,
        "Innkeeper's Talent must gate BOTH Level 2 (ward) and Level 3 (DoublePlacedCounters) in static_conditions; got {:?}",
        innkeepers.static_conditions
    );
    let level2_id = innkeepers.activated[0].id;
    let level3_id = innkeepers.activated[1].id;

    let bear = compile_single(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );

    let mut state = start_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                innkeepers.clone(),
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
                forest_program(),
            ),
        ],
        &[],
    );
    let talent_obj = obj_id(&state, 1);
    let bear_obj = obj_id(&state, 2);
    let forest_obj = obj_id(&state, 3);

    // Turn 1 (Level 1): advance to Beginning of Combat -> trigger puts ONLY 1 +1/+1 counter on Bear.
    state = advance_to_step(state, ALICE, Step::BeginningCombat);
    if matches!(
        state.pending_decision().map(|d| d.frame()),
        Some(RuleFrame::TriggerTarget(_))
    ) {
        state = reply(
            &state,
            DecisionReply::TriggerTarget(TargetRef::Object(bear_obj)),
        );
    }
    state = pass_until_prompt_or_empty_stack(state);

    assert_eq!(
        state
            .execution()
            .counters_of_kind(bear_obj, CounterKind::PlusOne),
        1.into(),
        "At Class Level 1, Innkeeper's Talent must place 1 +1/+1 counter (NOT 2)"
    );
    let eval_l1 = state
        .execution()
        .evaluated_characteristics()
        .expect("eval l1");
    assert!(
        eval_l1
            .get(bear_obj)
            .expect("bear")
            .granted_triggers
            .is_empty(),
        "At Class Level 1, permanents with counters must NOT have Ward {{1}}"
    );

    // Advance to Alice's PostcombatMain, tap Forest for {G}, and level up to Level 2 ({G}).
    state = advance_to_step(state, ALICE, Step::PostcombatMain);
    state = submit(
        &state,
        ALICE,
        GameCommand::ActivateMana {
            source: forest_obj,
            ability: spellwake_engine::mana::ManaAbilityRef::BasicLand(
                spellwake_engine::land::BasicLandType::Forest,
            ),
        },
    );
    state = submit(
        &state,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: talent_obj,
            ability: level2_id,
            payment: pay_mana(&[(ManaType::Green, 1)]),
        },
    );
    state = pass_until_prompt_or_empty_stack(state);

    let eval_l2 = state
        .execution()
        .evaluated_characteristics()
        .expect("eval l2");
    assert!(
        !eval_l2
            .get(bear_obj)
            .expect("bear")
            .granted_triggers
            .is_empty(),
        "At Class Level 2, Bear with a +1/+1 counter MUST have Ward {{1}}"
    );

    // Advance to Alice's next turn Beginning of Combat (still Level 2): must still place ONLY 1 counter (1 -> 2).
    state = advance_to_step(state, BOB, Step::PrecombatMain);
    state = advance_to_step(state, ALICE, Step::BeginningCombat);
    if matches!(
        state.pending_decision().map(|d| d.frame()),
        Some(RuleFrame::TriggerTarget(_))
    ) {
        state = reply(
            &state,
            DecisionReply::TriggerTarget(TargetRef::Object(bear_obj)),
        );
    }
    state = pass_until_prompt_or_empty_stack(state);
    assert_eq!(
        state
            .execution()
            .counters_of_kind(bear_obj, CounterKind::PlusOne),
        2.into(),
        "At Class Level 2, Innkeeper's Talent must still place 1 +1/+1 counter (total 2, NOT 3)"
    );

    // Fresh game: Level 1 -> Level 2 -> Level 3 in PrecombatMain, then Beginning of Combat places 2 counters!
    let mut state = start_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                innkeepers,
            ),
            seed(
                2,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                bear,
            ),
        ],
        &[(ALICE, ManaType::Green, 10)],
    );
    let talent_obj = obj_id(&state, 1);
    let bear_obj = obj_id(&state, 2);

    state = submit(
        &state,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: talent_obj,
            ability: level2_id,
            payment: pay_mana(&[(ManaType::Green, 1)]),
        },
    );
    state = pass_until_prompt_or_empty_stack(state);
    state = submit(
        &state,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: talent_obj,
            ability: level3_id,
            payment: pay_mana(&[(ManaType::Green, 4)]),
        },
    );
    state = pass_until_prompt_or_empty_stack(state);

    state = advance_to_step(state, ALICE, Step::BeginningCombat);
    if matches!(
        state.pending_decision().map(|d| d.frame()),
        Some(RuleFrame::TriggerTarget(_))
    ) {
        state = reply(
            &state,
            DecisionReply::TriggerTarget(TargetRef::Object(bear_obj)),
        );
    }
    state = pass_until_prompt_or_empty_stack(state);
    assert_eq!(
        state
            .execution()
            .counters_of_kind(bear_obj, CounterKind::PlusOne),
        2.into(),
        "At Class Level 3, Innkeeper's Talent MUST double placed counters (1 -> 2)"
    );
}

#[test]
fn artists_talent_level_2_discount_and_level_3_damage_bonus_are_gated() {
    let artists = compile_single(
        "Artist's Talent",
        Some("{1}{R}"),
        "Enchantment — Class",
        "(Gain the next level as a sorcery to add its ability.)\n\
         Whenever you cast a noncreature spell, you may discard a card. If you do, draw a card.\n\
         {2}{R}: Level 2\n\
         Noncreature spells you cast cost {1} less to cast.\n\
         {2}{R}: Level 3\n\
         If a source you control would deal noncombat damage to an opponent or a permanent an opponent controls, it deals that much damage plus 2 instead.",
        None,
    );
    assert!(
        artists.static_conditions.len() >= 2,
        "Artist's Talent must gate BOTH Level 2 (CostModifier) and Level 3 (ModifyDamage) in static_conditions; got {:?}",
        artists.static_conditions
    );
    let level2_id = artists.activated[0].id;
    let level3_id = artists.activated[1].id;

    let burn = compile_single(
        "Searing Probe",
        Some("{1}{R}"),
        "Instant",
        "Searing Probe deals 2 damage to any target.",
        None,
    );

    let mut state = start_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                artists,
            ),
            seed(2, ALICE, ObjectDestination::Hand, burn.clone()),
            seed(3, ALICE, ObjectDestination::Hand, burn.clone()),
            seed(4, ALICE, ObjectDestination::Hand, burn),
        ],
        &[(ALICE, ManaType::Red, 20)],
    );
    let talent_obj = obj_id(&state, 1);
    let burn1 = obj_id(&state, 2);
    let burn2 = obj_id(&state, 3);
    let burn3 = obj_id(&state, 4);

    // At Level 1: {1}{R} noncreature spell must NOT get Level 2 {1} discount.
    let underpaid = try_submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: burn1,
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..CastingPayment::default()
            },
        },
    );
    assert!(
        underpaid.is_err(),
        "At Class Level 1, {{1}}{{R}} noncreature spell must NOT be castable for {{R}}"
    );

    // Cast burn1 for full {1}{R} at Level 1: must deal ONLY 2 damage (20 -> 18, NOT 4).
    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: burn1,
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 2)]),
                ..CastingPayment::default()
            },
        },
    );
    state = pass_until_prompt_or_empty_stack(state);
    if matches!(
        state.pending_decision().map(|d| d.frame()),
        Some(RuleFrame::OptionalEffect(_))
    ) {
        state = reply(
            &state,
            DecisionReply::OptionalEffect(OptionalEffectChoice::Decline),
        );
        state = pass_until_prompt_or_empty_stack(state);
    }
    assert_eq!(
        state.execution().life_total(BOB),
        Some(&18.into()),
        "At Class Level 1, 2-damage noncombat spell must deal 2 damage (NOT 4)"
    );

    // Level up to Level 2 ({2}{R}): now {1}{R} burn2 costs {R}, and STILL deals only 2 damage (18 -> 16).
    state = submit(
        &state,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: talent_obj,
            ability: level2_id,
            payment: pay_mana(&[(ManaType::Red, 3)]),
        },
    );
    state = pass_until_prompt_or_empty_stack(state);

    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: burn2,
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..CastingPayment::default()
            },
        },
    );
    state = pass_until_prompt_or_empty_stack(state);
    if matches!(
        state.pending_decision().map(|d| d.frame()),
        Some(RuleFrame::OptionalEffect(_))
    ) {
        state = reply(
            &state,
            DecisionReply::OptionalEffect(OptionalEffectChoice::Decline),
        );
        state = pass_until_prompt_or_empty_stack(state);
    }
    assert_eq!(
        state.execution().life_total(BOB),
        Some(&16.into()),
        "At Class Level 2, {{1}}{{R}} spell casts for {{R}} and still deals 2 damage (18 -> 16)"
    );

    // Level up to Level 3 ({2}{R}): now burn3 casts for {R} AND deals 4 damage (16 -> 12)!
    state = submit(
        &state,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: talent_obj,
            ability: level3_id,
            payment: pay_mana(&[(ManaType::Red, 3)]),
        },
    );
    state = pass_until_prompt_or_empty_stack(state);

    state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: burn3,
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..CastingPayment::default()
            },
        },
    );
    state = pass_until_prompt_or_empty_stack(state);
    if matches!(
        state.pending_decision().map(|d| d.frame()),
        Some(RuleFrame::OptionalEffect(_))
    ) {
        state = reply(
            &state,
            DecisionReply::OptionalEffect(OptionalEffectChoice::Decline),
        );
        state = pass_until_prompt_or_empty_stack(state);
    }
    assert_eq!(
        state.execution().life_total(BOB),
        Some(&12.into()),
        "At Class Level 3, 2-damage noncombat spell MUST deal 2 + 2 = 4 damage (16 -> 12)"
    );
}

// ============================================================================
// 2. custom_token_name_and_legendary_dropped
// ============================================================================

#[test]
fn abby_creates_tokens_named_cordyceps_infected() {
    let abby = compile_single(
        "Abby, Merciless Soldier",
        Some("{1}{B}{G}"),
        "Legendary Creature — Human Soldier",
        "When you cast this spell, create X 1/1 black Fungus Zombie creature tokens named Cordyceps Infected, where X is the amount of mana spent to cast this spell.",
        Some(("4", "3")),
    );

    let mut state = start_game(
        vec![seed(1, ALICE, ObjectDestination::Hand, abby)],
        &[(ALICE, ManaType::Black, 1), (ALICE, ManaType::Green, 2)],
    );
    let abby_card = obj_id(&state, 1);

    state = submit(
        &state,
        ALICE,
        GameCommand::CastUntargeted {
            spell: abby_card,
            payment: pay_mana(&[(ManaType::Black, 1), (ManaType::Green, 2)]),
        },
    );
    state = pass_until_prompt_or_empty_stack(state);

    let eval = state
        .execution()
        .evaluated_characteristics()
        .expect("eval after Abby");
    let tokens: Vec<_> = eval
        .objects
        .values()
        .filter(|o| o.zone == ObjectZone::Battlefield && o.is_token)
        .collect();
    assert_eq!(
        tokens.len(),
        3,
        "Abby cast trigger with 3 mana spent must create 3 tokens"
    );
    for tok in &tokens {
        let primary_name = tok
            .current_names
            .iter()
            .next()
            .map(|n| n.as_str())
            .unwrap_or("<unnamed>");
        assert_eq!(
            primary_name, "Cordyceps Infected",
            "CR 111.4: created token must be named 'Cordyceps Infected', got '{primary_name}'"
        );
    }
}

#[test]
fn coming_of_galactus_creates_legendary_galactus_token_and_enforces_legend_rule() {
    let galactus_maker = compile_single(
        "Galactus Herald",
        Some("{B}"),
        "Sorcery",
        "Create Galactus, a legendary 16/16 black Elder Alien creature token with flying, trample, and \"Whenever Galactus attacks, destroy target land.\"",
        None,
    );

    let mut state = start_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, galactus_maker.clone()),
            seed(2, ALICE, ObjectDestination::Hand, galactus_maker),
        ],
        &[(ALICE, ManaType::Black, 4)],
    );
    let cast1 = obj_id(&state, 1);
    let cast2 = obj_id(&state, 2);

    state = submit(
        &state,
        ALICE,
        GameCommand::CastUntargeted {
            spell: cast1,
            payment: pay_mana(&[(ManaType::Black, 1)]),
        },
    );
    state = pass_until_prompt_or_empty_stack(state);

    let eval = state
        .execution()
        .evaluated_characteristics()
        .expect("eval after first Galactus");
    let galactus = eval
        .objects
        .values()
        .find(|o| o.zone == ObjectZone::Battlefield && o.is_token)
        .expect("Galactus token must be on the battlefield");
    let primary_name = galactus
        .current_names
        .iter()
        .next()
        .map(|n| n.as_str())
        .unwrap_or("<unnamed>");
    assert_eq!(
        primary_name, "Galactus",
        "CR 111.4: token must be named 'Galactus'"
    );
    assert!(
        galactus.current_supertypes.contains(&Supertype::Legendary),
        "CR 704.5j: Galactus token must have Legendary supertype; got {:?}",
        galactus.current_supertypes
    );
    assert!(galactus.has_keyword(KeywordAbility::Flying));
    assert!(galactus.has_keyword(KeywordAbility::Trample));
    let pt = galactus.power_toughness.as_ref().expect("Galactus has P/T");
    assert_eq!(pt.derived.power, 16.into());
    assert_eq!(pt.derived.toughness, 16.into());

    // Cast second spell -> creates second legendary Galactus -> CR 704.5j Legend Rule SBA must fire!
    state = submit(
        &state,
        ALICE,
        GameCommand::CastUntargeted {
            spell: cast2,
            payment: pay_mana(&[(ManaType::Black, 1)]),
        },
    );
    state = pass_until_prompt_or_empty_stack(state);
    assert!(
        matches!(
            state.pending_decision().map(|d| d.frame()),
            Some(RuleFrame::Checks(CheckDecision::Legend(_)))
        ),
        "CR 704.5j: controlling two legendary Galactus tokens must trigger LegendRule SBA; got {:?}",
        state.pending_decision()
    );
}

// ============================================================================
// 3. deals_damage_trigger_splits_simultaneous_recipients
// ============================================================================

#[test]
fn phantom_nishoba_trample_stacks_single_grouped_lifegain_trigger() {
    let nishoba = compile_single(
        "Phantom Nishoba",
        Some("{5}{G}{W}"),
        "Creature — Cat Beast Spirit",
        "Trample\n\
         This creature enters with seven +1/+1 counters on it.\n\
         Whenever this creature deals damage, you gain that much life.\n\
         If damage would be dealt to this creature, prevent that damage. Remove a +1/+1 counter from this creature.",
        Some(("0", "0")),
    );
    let bear = compile_single(
        "Grizzly Bears",
        Some("{1}{G}"),
        "Creature — Bear",
        "",
        Some(("2", "2")),
    );

    let mut state = start_game(
        vec![
            seed(1, ALICE, ObjectDestination::Hand, nishoba),
            seed(
                2,
                BOB,
                ObjectDestination::Battlefield { controller: BOB },
                bear,
            ),
        ],
        &[(ALICE, ManaType::Green, 6), (ALICE, ManaType::White, 1)],
    );
    let nishoba_hand = obj_id(&state, 1);
    let bear_obj = obj_id(&state, 2);

    // Cast Phantom Nishoba so its "enters with seven +1/+1 counters" replacement runs.
    state = submit(
        &state,
        ALICE,
        GameCommand::CastUntargeted {
            spell: nishoba_hand,
            payment: pay_mana(&[(ManaType::Green, 6), (ManaType::White, 1)]),
        },
    );
    state = pass_until_prompt_or_empty_stack(state);
    let nishoba_obj = obj_id(&state, 1);
    assert_eq!(
        state
            .execution()
            .counters_of_kind(nishoba_obj, CounterKind::PlusOne),
        7.into(),
        "Phantom Nishoba must enter with seven +1/+1 counters"
    );

    // Advance to Alice's next turn (Turn 3) so Nishoba has no summoning sickness.
    state = advance_to_attackers_prompt_for(state, ALICE);

    state = reply(
        &state,
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker: nishoba_obj,
            defender: BOB,
            defending_planeswalker: None,
        }]),
    );
    while !matches!(
        state.pending_decision().map(|d| d.frame()),
        Some(RuleFrame::Combat(CombatDecision::Blockers(_)))
    ) {
        state = pass(&state);
    }

    // Bob blocks 7/7 trample Nishoba with 2/2 Bear.
    state = reply(
        &state,
        DecisionReply::DeclareBlockers(vec![BlockDeclaration {
            blocker: bear_obj,
            attacker: nishoba_obj,
        }]),
    );

    // Advance to CombatDamage assignment prompt.
    while !matches!(
        state.pending_decision().map(|d| d.frame()),
        Some(RuleFrame::Combat(CombatDecision::DamageAssignments(_)))
    ) {
        state = pass(&state);
    }
    state = reply(
        &state,
        DecisionReply::AssignCombatDamage(vec![
            CombatDamageAssignment {
                source: nishoba_obj,
                target: DamageRecipient::Creature(bear_obj),
                amount: 2.into(),
            },
            CombatDamageAssignment {
                source: nishoba_obj,
                target: DamageRecipient::Player(BOB),
                amount: 5.into(),
            },
        ]),
    );
    // If Bear's combat damage assignment is prompted for Bob, submit it.
    if matches!(
        state.pending_decision().map(|d| d.frame()),
        Some(RuleFrame::Combat(CombatDecision::DamageAssignments(_)))
    ) {
        state = reply(
            &state,
            DecisionReply::AssignCombatDamage(vec![CombatDamageAssignment {
                source: bear_obj,
                target: DamageRecipient::Creature(nishoba_obj),
                amount: 2.into(),
            }]),
        );
    }

    // CR 603.2c: must NOT prompt RuleFrame::Triggers (OrderTriggers) for 2 separate triggers;
    // must stack EXACTLY ONE trigger!
    assert!(
        !matches!(
            state.pending_decision().map(|d| d.frame()),
            Some(RuleFrame::Triggers(_))
        ),
        "Phantom Nishoba trampling across blocker + player must stack ONE grouped trigger (no OrderTriggers); got {:?}",
        state.pending_decision()
    );
    assert_eq!(
        state.execution().window().entries().len(),
        1,
        "CR 603.2c: Phantom Nishoba must stack exactly 1 lifegain trigger for 2+5 simultaneous damage"
    );

    // Resolve the single trigger -> Alice gains 2 + 5 = 7 life (20 -> 27).
    state = pass_until_prompt_or_empty_stack(state);
    assert_eq!(
        state.execution().life_total(ALICE),
        Some(&27.into()),
        "Single grouped Phantom Nishoba trigger must gain total 2 + 5 = 7 life"
    );
    assert_eq!(
        state.execution().life_total(BOB),
        Some(&15.into()),
        "Bob took 5 trample damage"
    );
}

#[test]
fn cecil_dark_knight_double_blocked_stacks_single_trigger_and_transforms_once() {
    let cecil = compile_transform_dfc(
        CustomCardFaceRules {
            name: "Cecil, Dark Knight".to_owned(),
            mana_cost: Some("{B}".to_owned()),
            type_line: "Legendary Creature — Human Knight".to_owned(),
            oracle_text: "Deathtouch\n\
                Darkness — Whenever Cecil deals damage, you lose that much life. Then if your life total is less than or equal to half your starting life total, untap Cecil and transform it."
                .to_owned(),
            power: Some("2".to_owned()),
            toughness: Some("3".to_owned()),
            loyalty: None,
            defense: None,
            color_indicator: None,
        },
        CustomCardFaceRules {
            name: "Cecil, Redeemed Paladin".to_owned(),
            mana_cost: None,
            type_line: "Legendary Creature — Human Knight".to_owned(),
            oracle_text: "Lifelink\n\
                Protect — Whenever Cecil attacks, other attacking creatures gain indestructible until end of turn."
                .to_owned(),
            power: Some("4".to_owned()),
            toughness: Some("4".to_owned()),
            loyalty: None,
            defense: None,
            color_indicator: Some(vec!["W".to_owned()]),
        },
    );
    let blocker = compile_single(
        "Stormfront Soldier",
        Some("{1}{W}"),
        "Creature — Soldier",
        "",
        Some(("1", "2")),
    );
    let life_loss = compile_single(
        "Dark Bargain Probe",
        Some("{B}"),
        "Sorcery",
        "You lose 9 life.",
        None,
    );

    let mut state = start_game(
        vec![
            seed(
                1,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                cecil,
            ),
            seed(
                2,
                BOB,
                ObjectDestination::Battlefield { controller: BOB },
                blocker.clone(),
            ),
            seed(
                3,
                BOB,
                ObjectDestination::Battlefield { controller: BOB },
                blocker,
            ),
            seed(4, ALICE, ObjectDestination::Hand, life_loss),
        ],
        &[(ALICE, ManaType::Black, 2)],
    );
    let cecil_obj = obj_id(&state, 1);
    let blocker_a = obj_id(&state, 2);
    let blocker_b = obj_id(&state, 3);
    let loss_card = obj_id(&state, 4);

    // Drop Alice from 20 to 11 life.
    state = submit(
        &state,
        ALICE,
        GameCommand::CastUntargeted {
            spell: loss_card,
            payment: pay_mana(&[(ManaType::Black, 1)]),
        },
    );
    state = pass_until_prompt_or_empty_stack(state);
    assert_eq!(state.execution().life_total(ALICE), Some(&11.into()));

    // Advance to Alice's attackers prompt.
    state = advance_to_attackers_prompt_for(state, ALICE);

    state = reply(
        &state,
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker: cecil_obj,
            defender: BOB,
            defending_planeswalker: None,
        }]),
    );
    while !matches!(
        state.pending_decision().map(|d| d.frame()),
        Some(RuleFrame::Combat(CombatDecision::Blockers(_)))
    ) {
        state = pass(&state);
    }

    // Bob double-blocks Cecil with two 1/2 blockers.
    state = reply(
        &state,
        DecisionReply::DeclareBlockers(vec![
            BlockDeclaration {
                blocker: blocker_a,
                attacker: cecil_obj,
            },
            BlockDeclaration {
                blocker: blocker_b,
                attacker: cecil_obj,
            },
        ]),
    );

    // Advance to CombatDamage assignment prompt.
    while !matches!(
        state.pending_decision().map(|d| d.frame()),
        Some(RuleFrame::Combat(CombatDecision::DamageAssignments(_)))
    ) {
        state = pass(&state);
    }
    // Cecil (2/3 Deathtouch) assigns 1 combat damage to Blocker A and 1 to Blocker B simultaneously!
    state = reply(
        &state,
        DecisionReply::AssignCombatDamage(vec![
            CombatDamageAssignment {
                source: cecil_obj,
                target: DamageRecipient::Creature(blocker_a),
                amount: 1.into(),
            },
            CombatDamageAssignment {
                source: cecil_obj,
                target: DamageRecipient::Creature(blocker_b),
                amount: 1.into(),
            },
        ]),
    );
    // If Bob's blockers damage assignment is prompted, submit it.
    if matches!(
        state.pending_decision().map(|d| d.frame()),
        Some(RuleFrame::Combat(CombatDecision::DamageAssignments(_)))
    ) {
        state = reply(
            &state,
            DecisionReply::AssignCombatDamage(vec![
                CombatDamageAssignment {
                    source: blocker_a,
                    target: DamageRecipient::Creature(cecil_obj),
                    amount: 1.into(),
                },
                CombatDamageAssignment {
                    source: blocker_b,
                    target: DamageRecipient::Creature(cecil_obj),
                    amount: 1.into(),
                },
            ]),
        );
    }

    // If two blockers die simultaneously to Deathtouch, settle GraveyardOrder SBA before inspecting stack.
    if let Some(decision) = state.pending_decision()
        && let RuleFrame::Checks(CheckDecision::GraveyardOrder(order)) = decision.frame()
    {
        let ids = order.domain().to_vec();
        state = reply(&state, DecisionReply::OrderGraveyard(ids));
    }

    // CR 603.2c: must stack EXACTLY ONE Darkness trigger (NOT 2)!
    assert!(
        !matches!(
            state.pending_decision().map(|d| d.frame()),
            Some(RuleFrame::Triggers(_))
        ),
        "Double-blocked Cecil must stack ONE Darkness trigger (no OrderTriggers); got {:?}",
        state.pending_decision()
    );
    assert_eq!(
        state.execution().window().entries().len(),
        1,
        "CR 603.2c: double-blocked Cecil must stack exactly 1 Darkness trigger"
    );

    // Resolve the single Darkness trigger:
    // Alice loses 1 + 1 = 2 life (11 -> 9 <= 10), untaps Cecil, and transforms ONCE to 4/4 Redeemed Paladin!
    state = pass_until_prompt_or_empty_stack(state);
    assert_eq!(
        state.execution().life_total(ALICE),
        Some(&9.into()),
        "Single Darkness trigger must lose 1 + 1 = 2 life (11 -> 9)"
    );
    let eval = state
        .execution()
        .evaluated_characteristics()
        .expect("eval after Cecil transform");
    let cecil_view = eval.get(cecil_obj).expect("Cecil on battlefield");
    let primary_name = cecil_view
        .current_names
        .iter()
        .next()
        .map(|n| n.as_str())
        .unwrap_or("<unnamed>");
    assert_eq!(
        primary_name, "Cecil, Redeemed Paladin",
        "Cecil must transform ONCE and stay Cecil, Redeemed Paladin (NOT flip back to Dark Knight)"
    );
    let pt = cecil_view.power_toughness.as_ref().expect("Cecil P/T");
    assert_eq!(pt.derived.power, 4.into());
    assert_eq!(pt.derived.toughness, 4.into());
    assert_eq!(
        object_of_card(&state, 1).tapped(),
        Some(false),
        "Cecil must be untapped by Darkness"
    );
}
