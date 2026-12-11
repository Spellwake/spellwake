//! End-to-end oracle-compiled gameplay regression tests for Stage 3 cluster
//! `05_modal_multitarget_uncastable`:
//! Covers representative cards whose modal options compile to `BodyTarget::MultiTarget`:
//! - Boros Charm (1-slot player or planeswalker)
//! - Lorehold Command (2-slot any target + target player, combined with untargeted mode)
//! - Archdruid's Charm (2-slot creature you control + creature you don't control)
//! - Compel Brutality (2-slot creature you control + creature/planeswalker opponent controls)
//! - Markov Retribution (2-slot Vampire you control + DistinctFromSlot(0) creature)
//! - Energy Bolt (1-slot player or planeswalker with {X})
//! - Thunderbolt (1-slot player or planeswalker)
//! - Giantfall (2-slot creature you control + creature opponent controls)

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::compile_v2_with_reason;
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_contracts::names::NameRules;
use spellwake_engine::{
    combat::CombatRules,
    effects::{EffectError, SeedCard},
    game::{GameCommand, GameContext, GameError, GameId, GameInput, GameState},
    mana::{CastMode, CastingPayment, FloatingMana, ManaCost, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    priority::SeatId,
    program::Program,
    setup::GameSeed,
    targets::TargetRef,
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members = vec![
        "Bear".to_string(),
        "Elf".to_string(),
        "Giant".to_string(),
        "Spirit".to_string(),
        "Vampire".to_string(),
    ];
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("modal-multitarget-vocab".to_string(), [5u8; 32], members)
            .expect("test vocab"),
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
        oracle_id: Some("00000000-0000-0000-0000-000000000001".to_string()),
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
        program_evidence: "stage3-modal-multitarget",
    };
    let program = compile_v2_with_reason(&card, vocab)
        .unwrap_or_else(|e| panic!("failed to compile {name}: {e:?}"));
    program
        .validate(vocab)
        .unwrap_or_else(|e| panic!("failed to validate {name}: {e:?}"));
    program
}

fn start_game(
    vocab: Arc<CreatureTypeVocabulary>,
    cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
) -> GameState {
    let context = GameContext::new(
        "release".into(),
        vocab.rules_revision().into(),
        "catalogue".into(),
        "programs".into(),
        "modal-multitarget-regression".into(),
        vocab.id(),
        NameRules::literal_names().id(),
    )
    .unwrap();
    let initial_bf: Vec<CardId> = cards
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
        initial_bf,
        floating,
        20.into(),
        CombatRules::UnrestrictedFreeForAll,
        vocab,
        Arc::new(NameRules::literal_names()),
    );
    GameState::initialize_scheduled(
        GameId(9050),
        context,
        seed,
        TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
    )
    .unwrap()
    .into_state()
}

fn object_of(state: &GameState, card: u64) -> ObjectId {
    state
        .execution()
        .window()
        .cards()
        .current_identity(CardId(card))
        .expect("card object present")
}

fn try_submit(
    state: &GameState,
    actor: SeatId,
    command: GameCommand,
) -> Result<GameState, GameError> {
    state
        .advance(GameInput {
            basis: state.basis().clone(),
            actor,
            command,
        })
        .map(spellwake_engine::game::NativeCandidate::into_state)
}

fn submit(state: &GameState, actor: SeatId, command: GameCommand) -> GameState {
    try_submit(state, actor, command.clone())
        .unwrap_or_else(|err| panic!("command {command:?} failed: {err:?}"))
}

fn resolve_stack(mut state: GameState) -> GameState {
    for _ in 0..64 {
        if state.execution().window().entries().is_empty() && state.pending_decision().is_none() {
            return state;
        }
        let spellwake_engine::stack_window::WindowPhase::Priority(
            spellwake_engine::priority::PriorityPhase::Ready { holder },
        ) = state.execution().window().phase()
        else {
            panic!("unexpected phase {:?}", state.execution().window().phase());
        };
        state = submit(&state, holder, GameCommand::Pass);
    }
    panic!("stack did not drain");
}

fn pay(spends: &[(ManaType, i64)]) -> Option<ManaPayment> {
    Some(ManaPayment {
        spend: spends
            .iter()
            .map(|&(mana_type, amount)| ManaSpend {
                mana_type,
                amount: amount.into(),
            })
            .collect(),
        ..ManaPayment::default()
    })
}

fn vanilla_creature(
    power: i64,
    toughness: i64,
    subtypes: BTreeSet<spellwake_contracts::creature_types::CreatureTypeId>,
) -> Program {
    Program::creature(
        Some(ManaCost::free()),
        power.into(),
        toughness.into(),
        subtypes,
    )
}

#[test]
fn boros_charm_thunderbolt_and_energy_bolt_single_slot_multitarget_modes() {
    let vocab = test_vocab();
    let boros_charm = compile_card(
        &vocab,
        "Boros Charm",
        "Instant",
        Some("{R}{W}"),
        None,
        "Choose one —\n• Boros Charm deals 4 damage to target player or planeswalker.\n• Permanents you control gain indestructible until end of turn.\n• Target creature gains double strike until end of turn.",
    );
    let thunderbolt = compile_card(
        &vocab,
        "Thunderbolt",
        "Instant",
        Some("{1}{R}"),
        None,
        "Choose one —\n• Thunderbolt deals 3 damage to target player or planeswalker.\n• Thunderbolt deals 4 damage to target creature with flying.",
    );
    let energy_bolt = compile_card(
        &vocab,
        "Energy Bolt",
        "Sorcery",
        Some("{X}{R}{W}"),
        None,
        "Choose one —\n• Energy Bolt deals X damage to target player or planeswalker.\n• Target player gains X life.",
    );

    let state = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: boros_charm,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: thunderbolt,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: energy_bolt,
            },
        ],
        &[
            (ALICE, ManaType::Red, 3),
            (ALICE, ManaType::White, 2),
            (ALICE, ManaType::Colourless, 4),
        ],
    );

    // 1. Boros Charm mode 0 via CastMode.target -> 4 damage to Bob (20 -> 16).
    let state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: object_of(&state, 1),
            target: None,
            payment: CastingPayment {
                mana: pay(&[(ManaType::Red, 1), (ManaType::White, 1)]),
                modes: vec![CastMode {
                    mode: 0,
                    target: Some(TargetRef::Player(BOB)),
                    targets: Vec::new(),
                }],
                ..CastingPayment::default()
            },
        },
    );
    let state = resolve_stack(state);
    assert_eq!(state.execution().life_total(BOB), Some(&16.into()));

    // 2. Thunderbolt mode 0 via CastMode.targets -> 3 damage to Bob (16 -> 13).
    let state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: object_of(&state, 2),
            target: None,
            payment: CastingPayment {
                mana: pay(&[(ManaType::Red, 1), (ManaType::Colourless, 1)]),
                modes: vec![CastMode {
                    mode: 0,
                    target: None,
                    targets: vec![TargetRef::Player(BOB)],
                }],
                ..CastingPayment::default()
            },
        },
    );
    let state = resolve_stack(state);
    assert_eq!(state.execution().life_total(BOB), Some(&13.into()));

    // 3. Energy Bolt mode 0 with X=3 via CastMode.target -> 3 damage to Bob (13 -> 10).
    let state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: object_of(&state, 3),
            target: None,
            payment: CastingPayment {
                chosen_x: Some(3.into()),
                mana: pay(&[
                    (ManaType::Red, 1),
                    (ManaType::White, 1),
                    (ManaType::Colourless, 3),
                ]),
                modes: vec![CastMode {
                    mode: 0,
                    target: Some(TargetRef::Player(BOB)),
                    targets: Vec::new(),
                }],
                ..CastingPayment::default()
            },
        },
    );
    let state = resolve_stack(state);
    assert_eq!(state.execution().life_total(BOB), Some(&10.into()));
}

#[test]
fn lorehold_command_mode_0_and_mode_3_multitarget() {
    let vocab = test_vocab();
    let lorehold_command = compile_card(
        &vocab,
        "Lorehold Command",
        "Instant",
        Some("{3}{R}{W}"),
        None,
        "Choose two —\n• Create a 3/2 red and white Spirit creature token.\n• Creatures you control get +1/+0 and gain indestructible and haste until end of turn.\n• Lorehold Command deals 3 damage to any target. Target player gains 3 life.\n• Sacrifice a permanent, then draw two cards.",
    );

    let state = start_game(
        vocab,
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: lorehold_command,
        }],
        &[
            (ALICE, ManaType::Red, 1),
            (ALICE, ManaType::White, 1),
            (ALICE, ManaType::Colourless, 3),
        ],
    );

    // Choose mode 0 (Spirit token) + mode 2 (3 damage to Bob, Alice gains 3 life).
    let state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: object_of(&state, 1),
            target: None,
            payment: CastingPayment {
                mana: pay(&[
                    (ManaType::Red, 1),
                    (ManaType::White, 1),
                    (ManaType::Colourless, 3),
                ]),
                modes: vec![
                    CastMode {
                        mode: 0,
                        target: None,
                        targets: Vec::new(),
                    },
                    CastMode {
                        mode: 2,
                        target: None,
                        targets: vec![TargetRef::Player(BOB), TargetRef::Player(ALICE)],
                    },
                ],
                ..CastingPayment::default()
            },
        },
    );
    let state = resolve_stack(state);
    assert_eq!(state.execution().life_total(BOB), Some(&17.into()));
    assert_eq!(state.execution().life_total(ALICE), Some(&23.into()));
    let bf_count = state
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|obj| obj.zone() == ObjectZone::Battlefield && obj.controller() == Some(ALICE))
        .count();
    assert_eq!(bf_count, 1, "3/2 Spirit token should be on the battlefield");
}

#[test]
fn archdruids_charm_compel_brutality_giantfall_and_markov_retribution_two_slot_modes() {
    let vocab = test_vocab();
    let vampire_type = vocab.resolve_label("Vampire").expect("Vampire in vocab");
    let archdruids_charm = compile_card(
        &vocab,
        "Archdruid's Charm",
        "Instant",
        Some("{G}{G}{G}"),
        None,
        "Choose one —\n• Search your library for a creature or land card and reveal it. Put it onto the battlefield tapped if it's a land card. Otherwise, put it into your hand. Then shuffle.\n• Put a +1/+1 counter on target creature you control. It deals damage equal to its power to target creature you don't control.\n• Exile target artifact or enchantment.",
    );
    let compel_brutality = compile_card(
        &vocab,
        "Compel Brutality",
        "Instant",
        Some("{1}{R}"),
        None,
        "Choose one —\n• Target creature you control deals damage equal to its power to target creature or planeswalker an opponent controls.\n• Target planeswalker you control deals damage equal to its loyalty to target creature or planeswalker an opponent controls.",
    );
    let markov_retribution = compile_card(
        &vocab,
        "Markov Retribution",
        "Sorcery",
        Some("{1}{R}"),
        None,
        "Choose one —\n• Target Vampire you control gets +2/+0 and gains first strike until end of turn.\n• Target Vampire you control deals damage equal to its power to another target creature.",
    );
    let giantfall = compile_card(
        &vocab,
        "Giantfall",
        "Instant",
        Some("{1}{G}"),
        None,
        "Choose one —\n• Target creature you control deals damage equal to its power to target creature an opponent controls.\n• Destroy target artifact or enchantment.",
    );

    let state = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: archdruids_charm,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: compel_brutality,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: markov_retribution,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: giantfall,
            },
            // Alice's 3/3 Vampire
            SeedCard {
                card: CardId(10),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: vanilla_creature(3, 3, BTreeSet::from([vampire_type])),
            },
            // Bob's 2/10 wall-like creature to absorb bite damage
            SeedCard {
                card: CardId(11),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: vanilla_creature(2, 10, BTreeSet::new()),
            },
        ],
        &[
            (ALICE, ManaType::Green, 4),
            (ALICE, ManaType::Red, 2),
            (ALICE, ManaType::Colourless, 3),
        ],
    );
    let alice_vamp = object_of(&state, 10);
    let bob_target = object_of(&state, 11);

    // Markov Retribution mode 1 rejects targeting the same Vampire for both slots (DistinctFromSlot(0)).
    let dup_err = try_submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: object_of(&state, 3),
            target: None,
            payment: CastingPayment {
                mana: pay(&[(ManaType::Red, 1), (ManaType::Colourless, 1)]),
                modes: vec![CastMode {
                    mode: 1,
                    target: None,
                    targets: vec![TargetRef::Object(alice_vamp), TargetRef::Object(alice_vamp)],
                }],
                ..CastingPayment::default()
            },
        },
    )
    .unwrap_err();
    assert!(
        matches!(dup_err, GameError::Effect(EffectError::IllegalTarget)),
        "Markov Retribution must reject targeting the same creature twice, got {dup_err:?}"
    );

    // 1. Archdruid's Charm mode 1: +1/+1 counter on 3/3 Vampire (becomes 4/4), deals 4 damage to Bob's 2/10.
    let state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: object_of(&state, 1),
            target: None,
            payment: CastingPayment {
                mana: pay(&[(ManaType::Green, 3)]),
                modes: vec![CastMode {
                    mode: 1,
                    target: None,
                    targets: vec![TargetRef::Object(alice_vamp), TargetRef::Object(bob_target)],
                }],
                ..CastingPayment::default()
            },
        },
    );
    let state = resolve_stack(state);
    assert_eq!(
        state.execution().battlefield_marked_damage(bob_target),
        Some(4.into())
    );

    // 2. Compel Brutality mode 0: 4/4 Vampire deals 4 more damage (total 8).
    let state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: object_of(&state, 2),
            target: None,
            payment: CastingPayment {
                mana: pay(&[(ManaType::Red, 1), (ManaType::Colourless, 1)]),
                modes: vec![CastMode {
                    mode: 0,
                    target: None,
                    targets: vec![TargetRef::Object(alice_vamp), TargetRef::Object(bob_target)],
                }],
                ..CastingPayment::default()
            },
        },
    );
    let state = resolve_stack(state);
    assert_eq!(
        state.execution().battlefield_marked_damage(bob_target),
        Some(8.into())
    );

    // 3. Markov Retribution mode 1: 4/4 Vampire deals 4 more damage (12 >= 10, kills Bob's creature!).
    let state = submit(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: object_of(&state, 3),
            target: None,
            payment: CastingPayment {
                mana: pay(&[(ManaType::Red, 1), (ManaType::Colourless, 1)]),
                modes: vec![CastMode {
                    mode: 1,
                    target: None,
                    targets: vec![TargetRef::Object(alice_vamp), TargetRef::Object(bob_target)],
                }],
                ..CastingPayment::default()
            },
        },
    );
    let state = resolve_stack(state);
    let bob_card = state
        .execution()
        .window()
        .cards()
        .get(object_of(&state, 11))
        .unwrap();
    assert_eq!(bob_card.zone(), ObjectZone::Graveyard(BOB));

    // 4. Giantfall mode 0 is also castable (re-verify on fresh state with Bob's creature alive).
    let vocab2 = test_vocab();
    let giantfall2 = compile_card(
        &vocab2,
        "Giantfall",
        "Instant",
        Some("{1}{G}"),
        None,
        "Choose one —\n• Target creature you control deals damage equal to its power to target creature an opponent controls.\n• Destroy target artifact or enchantment.",
    );
    let state2 = start_game(
        vocab2,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: giantfall2,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: vanilla_creature(3, 3, BTreeSet::new()),
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: vanilla_creature(2, 5, BTreeSet::new()),
            },
        ],
        &[
            (ALICE, ManaType::Green, 1),
            (ALICE, ManaType::Colourless, 1),
        ],
    );
    let my_c = object_of(&state2, 2);
    let opp_c = object_of(&state2, 3);
    let state2 = submit(
        &state2,
        ALICE,
        GameCommand::CastWithResources {
            spell: object_of(&state2, 1),
            target: None,
            payment: CastingPayment {
                mana: pay(&[(ManaType::Green, 1), (ManaType::Colourless, 1)]),
                modes: vec![CastMode {
                    mode: 0,
                    target: None,
                    targets: vec![TargetRef::Object(my_c), TargetRef::Object(opp_c)],
                }],
                ..CastingPayment::default()
            },
        },
    );
    let state2 = resolve_stack(state2);
    assert_eq!(
        state2.execution().battlefield_marked_damage(opp_c),
        Some(3.into())
    );
}
