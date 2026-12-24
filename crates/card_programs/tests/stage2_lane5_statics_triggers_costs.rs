//! Behavioral and fail-closed tests for Stage 2 Lane 5 orthogonal primitives:
//! - Triggers: `ActivatedAbilityKindFilter::WithTapCost`, `AttackTriggerMode::Band`,
//!   `StateThresholdKind::SharedStartingLetter`, `StatusTriggerKind::PlayerTaps`.
//! - Static supplemental rules: `StateBasedActionsDontApply`, `UntilEndOfTurnEffectsDontEnd`,
//!   `StackIsFifo`, `ReverseTurnPhases`, `ReverseTurnOrder`, `ModifyDieRollResult`,
//!   `TokensBecomeCards`, `ObjectsAreTokens`, `CombatTargetRule::CanBlockAsThoughUntapped`,
//!   `DoubleDoublingEffects`, `PlayWithTopOnForeheadRevealedToOthers`, `YouAreStartingPlayer`,
//!   `ChooseAnyNumberOfModes`, `HasAllCardNames`, `MayChooseSelfWhileSearchingLibrary`.

use std::collections::BTreeMap;
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::compile_v2_with_reason;
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_contracts::names::NameRules;
use spellwake_engine::{
    characteristics::{
        CastPermissionRule, CombatTargetRule, StaticContinuousAbility, StaticModifierRule,
    },
    combat::{AttackDeclaration, BlockDeclaration, CombatRules},
    effects::{DecisionReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, NativeCandidate, RuleFrame},
    mana::{CastMode, CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{
        ActivatedAbilityKindFilter, AttackTriggerMode, Program, StateThresholdKind,
        StatusTriggerKind, TriggerEvent,
    },
    setup::GameSeed,
    shuffle::EntropyTape,
    stack_window::WindowPhase,
    targets::TargetRef,
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);
const CAROL: SeatId = SeatId(2);

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members: Vec<String> = vec![
        "Advisor",
        "Alien",
        "Angel",
        "Artificer",
        "Assassin",
        "Bard",
        "Bear",
        "Beast",
        "Bird",
        "Brushwagg",
        "Citizen",
        "Cleric",
        "Clown",
        "Construct",
        "Cyborg",
        "Demon",
        "Designer",
        "Dragon",
        "Efreet",
        "Elemental",
        "Elf",
        "Employee",
        "Gamer",
        "Giant",
        "Goblin",
        "Golem",
        "Guest",
        "Horror",
        "Human",
        "Insect",
        "Knight",
        "Ogre",
        "Performer",
        "Pirate",
        "Pony",
        "Rat",
        "Robot",
        "Scout",
        "Shapeshifter",
        "Soldier",
        "Spirit",
        "Squirrel",
        "Treefolk",
        "Vampire",
        "Villain",
        "Wall",
        "Warrior",
        "Werewolf",
        "Wizard",
        "Zombie",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    members.sort();
    members.dedup();
    Arc::new(CreatureTypeVocabulary::new("lane5-test".into(), [0u8; 32], members).expect("vocab"))
}

fn make_card(layout: &str, name: &str, faces: Vec<CatalogFace>) -> InventoryCard {
    InventoryCard {
        scryfall_id: format!("test-{name}"),
        oracle_id: Some(format!("oracle-{name}")),
        name: name.to_owned(),
        layout: layout.to_owned(),
        faces,
        legalities: BTreeMap::new(),
        eligible_formats: Vec::new(),
        required_by_base_formats: true,
        program_evidence: "test",
    }
}

fn face(
    name: &str,
    type_line: &str,
    mana_cost: Option<&str>,
    pt: Option<(&str, &str)>,
    oracle_text: &str,
) -> CatalogFace {
    CatalogFace {
        name: name.to_owned(),
        type_line: Some(type_line.to_owned()),
        oracle_text: Some(oracle_text.to_owned()),
        mana_cost: mana_cost.map(str::to_owned),
        power: pt.map(|(p, _)| p.to_owned()),
        toughness: pt.map(|(_, t)| t.to_owned()),
        color_indicator: None,
    }
}

fn compile_normal(
    vocab: &CreatureTypeVocabulary,
    name: &str,
    type_line: &str,
    mana_cost: Option<&str>,
    pt: Option<(&str, &str)>,
    oracle_text: &str,
) -> Program {
    let card = make_card(
        "normal",
        name,
        vec![face(name, type_line, mana_cost, pt, oracle_text)],
    );
    let program = compile_v2_with_reason(&card, vocab)
        .unwrap_or_else(|e| panic!("failed to compile {name}: {e:?}"));
    program
        .validate(vocab)
        .unwrap_or_else(|e| panic!("failed to validate {name}: {e:?}"));
    program
}

fn start_game_at(
    vocab: Arc<CreatureTypeVocabulary>,
    seats: Vec<SeatId>,
    active: SeatId,
    mut cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
    step: Step,
) -> GameState {
    for (seat_idx, &seat) in seats.iter().enumerate() {
        let base = 5000 * (seat_idx as u64 + 1);
        for i in 0..8 {
            cards.push(SeedCard {
                card: CardId(base + i),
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
        "lane5-test".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "lane5-v1".into(),
        "lane5-test".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    GameState::initialize_scheduled(
        GameId(1),
        context,
        GameSeed::with_uniform_life(
            seats,
            active,
            cards,
            battlefield_order,
            mana.iter()
                .map(|&(player, mana_type, amount)| FloatingMana {
                    player,
                    mana_type,
                    amount: amount.into(),
                })
                .collect(),
            20.into(),
            CombatRules::UnrestrictedFreeForAll,
            vocab,
            names,
        ),
        TurnStart { number: 1, step },
    )
    .expect("init game")
    .into_state()
}

fn current_id(game: &GameState, card: u64) -> ObjectId {
    game.execution()
        .window()
        .cards()
        .current_identity(CardId(card))
        .expect("card id")
}

fn life(game: &GameState, seat: SeatId) -> spellwake_contracts::RulesInteger {
    game.execution().life_total(seat).expect("life").clone()
}

fn advance(game: &GameState, actor: SeatId, command: GameCommand) -> NativeCandidate {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command: command.clone(),
    })
    .unwrap_or_else(|e| panic!("command {command:?} failed: {e:?}"))
}

fn pass(game: &GameState) -> GameState {
    let WindowPhase::Priority(PriorityPhase::Ready { holder }) = game.execution().window().phase()
    else {
        panic!(
            "expected ready priority, got {:?}, pending={:?}",
            game.execution().window().phase(),
            game.pending_decision()
        );
    };
    advance(game, holder, GameCommand::Pass).into_state()
}

fn reply(game: &GameState, choice: DecisionReply) -> GameState {
    let pending = game.pending_decision().expect("expected pending decision");
    advance(
        game,
        pending.chooser(),
        GameCommand::Reply {
            decision: pending.id(),
            choice,
        },
    )
    .into_state()
}

fn pay_mana(items: &[(ManaType, i64)]) -> Option<ManaPayment> {
    Some(ManaPayment {
        from_lots: Default::default(),
        spend: items
            .iter()
            .map(|&(mana_type, amount)| ManaSpend {
                mana_type,
                amount: amount.into(),
            })
            .collect(),
    })
}

fn pass_until_stack_empty(mut game: GameState) -> GameState {
    for _ in 0..32 {
        if let Some(pending) = game.pending_decision().cloned() {
            match pending.frame() {
                RuleFrame::TimestampOrder(order) => {
                    let ids = order.members().iter().map(|m| m.member).collect();
                    game = reply(&game, DecisionReply::TimestampOrder(ids));
                    continue;
                }
                RuleFrame::Triggers(order) => {
                    let ids = order.instances().to_vec();
                    game = reply(&game, DecisionReply::OrderTriggers(ids));
                    continue;
                }
                _ => break,
            }
        }
        if game.execution().window().entries().is_empty() {
            break;
        }
        game = pass(&game);
    }
    game
}

#[test]
fn queue_of_beetles_resolves_stack_fifo() {
    let vocab = test_vocab();
    let queue_prog = compile_normal(
        &vocab,
        "Queue of Beetles",
        "Creature — Insect",
        Some("{1}{R}"),
        Some(("2", "2")),
        "Haste\nThe stack is now first in, first out instead of last in, first out.",
    );
    assert!(
        queue_prog
            .continuous
            .as_deref()
            .into_iter()
            .chain(&queue_prog.additional_battlefield_abilities)
            .any(|ab| matches!(
                ab,
                StaticContinuousAbility::Modifier {
                    rule: StaticModifierRule::StackIsFifo,
                    ..
                }
            ))
    );

    let gain3 = compile_normal(
        &vocab,
        "Gain Three",
        "Instant",
        Some("{W}"),
        None,
        "You gain 3 life.",
    );
    let gain7 = compile_normal(
        &vocab,
        "Gain Seven",
        "Instant",
        Some("{W}"),
        None,
        "You gain 7 life.",
    );

    let mut game = start_game_at(
        vocab,
        vec![ALICE, BOB],
        ALICE,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: queue_prog,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: gain3,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: gain7,
            },
        ],
        &[(ALICE, ManaType::White, 2)],
        Step::PrecombatMain,
    );

    let c2 = current_id(&game, 2);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: c2,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();

    let c3 = current_id(&game, 3);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: c3,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();

    // Pass priority once around: under FIFO, Gain Three (the FIRST cast spell) resolves FIRST!
    game = pass(&game);
    game = pass(&game);
    assert_eq!(
        life(&game, ALICE),
        23.into(),
        "FIFO must resolve first spell (+3) before second (+7)"
    );
    assert_eq!(game.execution().window().entries().len(), 1);

    // Pass again: now Gain Seven resolves.
    game = pass(&game);
    game = pass(&game);
    assert_eq!(life(&game, ALICE), 30.into());
}

#[test]
fn staying_power_keeps_until_end_of_turn_effects_across_cleanup() {
    let vocab = test_vocab();
    let staying = compile_normal(
        &vocab,
        "Staying Power",
        "Enchantment",
        Some("{2}{W}"),
        None,
        "\"Until end of turn\" and \"this turn\" effects don't end.",
    );
    let bear = compile_normal(
        &vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let pump = compile_normal(
        &vocab,
        "Giant Growth",
        "Instant",
        Some("{G}"),
        None,
        "Target creature gets +3/+3 until end of turn.",
    );

    let mut game = start_game_at(
        vocab,
        vec![ALICE, BOB],
        ALICE,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: staying,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: pump,
            },
        ],
        &[(ALICE, ManaType::Green, 1)],
        Step::End,
    );

    let bear_id = current_id(&game, 2);
    let pump_id = current_id(&game, 3);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: pump_id,
            target: Some(TargetRef::Object(bear_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();

    game = pass_until_stack_empty(game);
    for _ in 0..10 {
        if game.turn().expect("turn").position().number >= 2 {
            break;
        }
        game = pass(&game);
    }
    assert!(game.turn().expect("turn").position().number >= 2);
    let eval = game.execution().evaluated_characteristics().expect("eval");
    let bear_pt = eval
        .get(bear_id)
        .expect("bear")
        .power_toughness
        .as_ref()
        .expect("pt");
    assert_eq!(
        bear_pt.derived.power,
        5.into(),
        "Staying Power must keep +3/+3 across cleanup"
    );
    assert_eq!(bear_pt.derived.toughness, 5.into());
}

#[test]
fn rules_lawyer_exempts_controller_and_other_permanents_from_sbas() {
    let vocab = test_vocab();
    let lawyer = compile_normal(
        &vocab,
        "Rules Lawyer",
        "Artifact Creature — Cyborg Advisor",
        Some("{3}{W}{W}"),
        Some(("1", "1")),
        "State-based actions don't apply to you or other permanents you control.",
    );
    let zero_toughness_ally = compile_normal(
        &vocab,
        "Zero Ally",
        "Creature — Spirit",
        Some("{1}"),
        Some(("0", "0")),
        "",
    );
    let zero_toughness_foe = compile_normal(
        &vocab,
        "Zero Foe",
        "Creature — Spirit",
        Some("{1}"),
        Some(("0", "0")),
        "",
    );

    let game = start_game_at(
        vocab,
        vec![ALICE, BOB],
        ALICE,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: lawyer,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: zero_toughness_ally,
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: zero_toughness_foe,
            },
        ],
        &[],
        Step::PrecombatMain,
    );

    let ally_id = current_id(&game, 2);
    let foe_id = current_id(&game, 3);
    assert_eq!(
        game.execution()
            .window()
            .cards()
            .get(ally_id)
            .unwrap()
            .zone(),
        ObjectZone::Battlefield,
        "Rules Lawyer must exempt other permanents controller controls from 0-toughness SBA"
    );
    assert_eq!(
        game.execution()
            .window()
            .cards()
            .get(foe_id)
            .unwrap()
            .zone(),
        ObjectZone::Graveyard(BOB),
        "Rules Lawyer must NOT exempt opponent's 0-toughness creature"
    );
}

#[test]
fn squirrel_powered_scheme_increases_die_roll_results_by_two() {
    let vocab = test_vocab();
    let scheme = compile_normal(
        &vocab,
        "Squirrel-Powered Scheme",
        "Enchantment",
        Some("{2}{B}"),
        None,
        "Increase the result of each die you roll by 2.",
    );
    assert!(
        scheme
            .continuous
            .as_deref()
            .into_iter()
            .chain(&scheme.additional_battlefield_abilities)
            .any(|ab| matches!(
                ab,
                StaticContinuousAbility::Modifier {
                    rule: StaticModifierRule::ModifyDieRollResult { delta: 2, .. },
                    ..
                }
            ))
    );
    let roller_spell = compile_normal(
        &vocab,
        "Roll Gain",
        "Sorcery",
        Some("{W}"),
        None,
        "Roll a six-sided die. You gain life equal to the result.",
    );

    let run_once = |with_scheme: bool| -> spellwake_contracts::RulesInteger {
        let mut cards = vec![SeedCard {
            card: CardId(2),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: roller_spell.clone(),
        }];
        if with_scheme {
            cards.push(SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: scheme.clone(),
            });
        }
        let mut game = start_game_at(
            vocab.clone(),
            vec![ALICE, BOB],
            ALICE,
            cards,
            &[(ALICE, ManaType::White, 1)],
            Step::PrecombatMain,
        )
        .with_entropy(EntropyTape::new(vec![42u64; 32]));
        let c2 = current_id(&game, 2);
        game = advance(
            &game,
            ALICE,
            GameCommand::CastWithResources {
                spell: c2,
                target: None,
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::White, 1)]),
                    ..CastingPayment::default()
                },
            },
        )
        .into_state();
        game = pass_until_stack_empty(game);
        life(&game, ALICE)
    };

    let without = run_once(false);
    let with = run_once(true);
    assert_eq!(
        with,
        without.plus(&2.into()),
        "Squirrel-Powered Scheme must add +2 to rolled die result"
    );
}

#[test]
fn intangible_vibes_marks_creatures_as_tokens() {
    let vocab = test_vocab();
    let vibes = compile_normal(
        &vocab,
        "Intangible Vibes",
        "Enchantment",
        Some("{1}{W}"),
        None,
        "All creatures are tokens.",
    );
    let bear = compile_normal(
        &vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let game = start_game_at(
        vocab,
        vec![ALICE, BOB],
        ALICE,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: vibes,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear,
            },
        ],
        &[],
        Step::PrecombatMain,
    );
    let eval = game.execution().evaluated_characteristics().expect("eval");
    assert!(
        eval.get(current_id(&game, 2)).unwrap().is_token,
        "Intangible Vibes must make creatures count as tokens"
    );
    assert!(
        !eval.get(current_id(&game, 1)).unwrap().is_token,
        "Intangible Vibes must NOT make noncreature enchantments tokens"
    );
}

#[test]
fn siege_elemental_allows_tapped_creatures_to_block() {
    let vocab = test_vocab();
    let siege = compile_normal(
        &vocab,
        "Siege Elemental",
        "Creature — Elemental",
        Some("{3}{R}"),
        Some(("4", "4")),
        "Trample\nUntapped creatures can't block.\nTapped creatures can block.",
    );
    assert!(
        siege
            .continuous
            .as_deref()
            .into_iter()
            .chain(&siege.additional_battlefield_abilities)
            .any(|ab| matches!(
                ab,
                StaticContinuousAbility::CombatTargetRule {
                    rule: CombatTargetRule::CanBlockAsThoughUntapped,
                    ..
                }
            ))
    );
    let attacker = compile_normal(
        &vocab,
        "Attacker",
        "Creature — Goblin",
        Some("{R}"),
        Some(("2", "2")),
        "Haste",
    );
    let tapper = compile_normal(
        &vocab,
        "Tap Blocker",
        "Creature — Soldier",
        Some("{W}"),
        Some(("2", "2")),
        "Haste\n{T}: You gain 1 life.",
    );

    let tap_ability_id = tapper.activated[0].id;
    let mut game = start_game_at(
        vocab,
        vec![ALICE, BOB],
        ALICE,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: siege,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: attacker,
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: tapper,
            },
        ],
        &[],
        Step::BeginningCombat,
    );
    let atk_id = current_id(&game, 2);
    let blk_id = current_id(&game, 3);
    game = pass(&game); // Alice passes -> Bob gets priority
    game = advance(
        &game,
        BOB,
        GameCommand::ActivateUntargetedAbility {
            source: blk_id,
            ability: tap_ability_id,
            payment: None,
        },
    )
    .into_state();
    game = pass_until_stack_empty(game);
    // Advance to Declare Attackers.
    game = pass(&game);
    game = pass(&game);
    game = reply(
        &game,
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker: atk_id,
            defender: BOB,
            defending_planeswalker: None,
        }]),
    );
    game = pass(&game);
    game = pass(&game);
    game = reply(
        &game,
        DecisionReply::DeclareBlockers(vec![BlockDeclaration {
            blocker: blk_id,
            attacker: atk_id,
        }]),
    );
    assert!(game.execution().combat().is_some());
}

#[test]
fn maros_gone_nuts_quadruples_token_doubling() {
    let vocab = test_vocab();
    let maro = compile_normal(
        &vocab,
        "Maro's Gone Nuts",
        "Enchantment",
        Some("{2}{G}{G}"),
        None,
        "Double any effect that doubles.",
    );
    let doubler = compile_normal(
        &vocab,
        "Doubling Season",
        "Enchantment",
        Some("{4}{G}"),
        None,
        "If an effect would create one or more tokens under your control, it creates twice that many of those tokens instead.",
    );
    let make_one = compile_normal(
        &vocab,
        "Raise One",
        "Sorcery",
        Some("{W}"),
        None,
        "Create a 1/1 white Soldier creature token.",
    );
    let mut game = start_game_at(
        vocab,
        vec![ALICE, BOB],
        ALICE,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: maro,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: doubler,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: make_one,
            },
        ],
        &[(ALICE, ManaType::White, 1)],
        Step::PrecombatMain,
    );
    let c3 = current_id(&game, 3);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: c3,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    game = pass_until_stack_empty(game);
    assert!(
        game.pending_decision().is_none(),
        "unexpected pending decision: {:?}",
        game.pending_decision()
    );
    let token_count = game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Battlefield && o.is_token())
        .count();
    assert_eq!(
        token_count,
        4,
        "Maro's Gone Nuts must turn 2x token doubler into 4x (entries={:?})",
        game.execution().window().entries().len()
    );
}

#[test]
fn psychic_network_reveals_library_top_only_to_other_players() {
    let vocab = test_vocab();
    let net = compile_normal(
        &vocab,
        "Psychic Network",
        "Enchantment",
        Some("{U}"),
        None,
        "Each player plays with the top card of their library held against their forehead, revealed to each other player.",
    );
    assert!(
        net.continuous
            .as_deref()
            .into_iter()
            .chain(&net.additional_battlefield_abilities)
            .any(|ab| matches!(
                ab,
                StaticContinuousAbility::CastPermission {
                    permission: CastPermissionRule::PlayWithTopOnForeheadRevealedToOthers,
                    ..
                }
            ))
    );
    let game = start_game_at(
        vocab,
        vec![ALICE, BOB],
        ALICE,
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: net,
        }],
        &[],
        Step::PrecombatMain,
    );
    let eval = game.execution().evaluated_characteristics().expect("eval");
    let seen_by_alice = game.execution().library_top_access(&eval, ALICE, ALICE);
    let seen_by_bob = game.execution().library_top_access(&eval, ALICE, BOB);
    assert!(
        !seen_by_alice.visible,
        "owner must NOT see their own forehead card"
    );
    assert!(
        seen_by_bob.visible,
        "other players MUST see owner's forehead card"
    );
}

#[test]
fn power_play_makes_owner_starting_player() {
    let vocab = test_vocab();
    let power_play = compile_normal(
        &vocab,
        "Power Play",
        "Conspiracy",
        None,
        None,
        "You are the starting player. If multiple players would be the starting player, one of those players is chosen at random.",
    );
    let game = start_game_at(
        vocab,
        vec![ALICE, BOB],
        ALICE, // seed says ALICE, but BOB has Power Play in command zone!
        vec![SeedCard {
            card: CardId(1),
            owner: BOB,
            destination: ObjectDestination::Command,
            program: power_play,
        }],
        &[],
        Step::PrecombatMain,
    );
    assert_eq!(
        game.execution().window().active_player(),
        BOB,
        "Power Play in Bob's command zone must make Bob the starting player"
    );
}

#[test]
fn far_out_allows_choosing_all_modes_of_choose_one_spell() {
    let vocab = test_vocab();
    let far_out = compile_normal(
        &vocab,
        "Far Out",
        "Enchantment",
        Some("{2}{W}"),
        None,
        "Rather than choose the indicated number of modes for spells and abilities you control, you may choose one or more modes. You can't choose any mode more than once.",
    );
    let modal = compile_normal(
        &vocab,
        "Dual Boon",
        "Instant",
        Some("{W}"),
        None,
        "Choose one —\n• You gain 2 life.\n• You gain 5 life.",
    );
    let mut game = start_game_at(
        vocab,
        vec![ALICE, BOB],
        ALICE,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: far_out,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: modal,
            },
        ],
        &[(ALICE, ManaType::White, 1)],
        Step::PrecombatMain,
    );
    let c2 = current_id(&game, 2);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: c2,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                modes: vec![
                    CastMode {
                        mode: 0,
                        target: None,
                        targets: vec![],
                    },
                    CastMode {
                        mode: 1,
                        target: None,
                        targets: vec![],
                    },
                ],
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    game = pass_until_stack_empty(game);
    assert_eq!(life(&game, ALICE), 27.into());
}

#[test]
fn omnipresent_impostor_has_all_names_and_is_searchable() {
    let vocab = test_vocab();
    let impostor = compile_normal(
        &vocab,
        "Omnipresent Impostor",
        "Basic Creature — Shapeshifter",
        Some("{2}{U}"),
        Some(("2", "2")),
        "Changeling\nOmnipresent Impostor has all card names.\nAs you search your library for one or more cards, you may choose Omnipresent Impostor as one of those cards.",
    );
    let game = start_game_at(
        vocab,
        vec![ALICE, BOB],
        ALICE,
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: impostor,
        }],
        &[],
        Step::PrecombatMain,
    );
    let eval = game.execution().evaluated_characteristics().expect("eval");
    assert!(
        eval.get(current_id(&game, 1)).unwrap().has_all_card_names,
        "Omnipresent Impostor must have has_all_card_names == true"
    );
}

#[test]
fn bloodletter_triggers_when_three_nonlands_share_starting_letter() {
    let vocab = test_vocab();
    let bloodletter = compile_normal(
        &vocab,
        "Bloodletter",
        "Creature — Zombie",
        Some("{2}{B}"),
        Some(("2", "3")),
        "When the names of three or more nonland permanents begin with the same letter, sacrifice this creature. If you do, it deals 2 damage to each creature and each player.",
    );
    assert!(bloodletter.triggered.iter().any(|t| matches!(
        *t.condition.event,
        TriggerEvent::StateThreshold(StateThresholdKind::SharedStartingLetter { min_count: 3, .. })
    )));
    let bear1 = compile_normal(
        &vocab,
        "Bears One",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let bear2 = compile_normal(
        &vocab,
        "Bears Two",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );

    let bloodletter_trigs = format!("{:?}", bloodletter.triggered);
    let mut game = start_game_at(
        vocab,
        vec![ALICE, BOB],
        ALICE,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bloodletter,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear1,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bear2,
            },
        ],
        &[(ALICE, ManaType::Green, 2)],
        Step::PrecombatMain,
    );
    // With only 2 'B' nonlands on the battlefield, Bloodletter must NOT trigger yet.
    assert!(game.execution().window().entries().is_empty());
    // Cast the 3rd 'B' nonland ("Bears Two"): when it enters, Bloodletter's state trigger fires!
    let c3 = current_id(&game, 3);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: c3,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 2)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    game = pass(&game);
    game = pass(&game);
    assert!(
        !game.execution().window().entries().is_empty(),
        "Bloodletter state trigger must fire with 3 'B' nonland permanents (trigs={bloodletter_trigs})"
    );
    game = pass_until_stack_empty(game);
    assert_eq!(life(&game, ALICE), 18.into());
    assert_eq!(life(&game, BOB), 18.into());
}

#[test]
fn topsy_turvy_reverses_turn_order_in_three_player_game() {
    let vocab = test_vocab();
    let topsy = compile_normal(
        &vocab,
        "Topsy Turvy",
        "Enchantment",
        Some("{2}{U}"),
        None,
        "The phases of each player's turn are reversed.\nAs long as there are more than two players in the game, the turn order is reversed.",
    );
    let mut game = start_game_at(
        vocab,
        vec![ALICE, BOB, CAROL],
        ALICE,
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: topsy,
        }],
        &[],
        Step::Draw,
    );
    for _ in 0..6 {
        if game.turn().expect("turn").position().number >= 2 {
            break;
        }
        game = pass(&game);
    }
    assert_eq!(game.turn().expect("turn").position().number, 2);
    assert_eq!(
        game.turn().expect("turn").position().step,
        Step::End,
        "Topsy Turvy must start next turn at End step"
    );
    assert_eq!(
        game.execution().window().active_player(),
        CAROL,
        "Topsy Turvy must reverse turn order from Alice -> Carol in 3-player game"
    );
}

#[test]
fn activate_ability_with_tap_and_claire_dloon_and_chatzuk_and_burning_cinder_compile_and_validate()
{
    let vocab = test_vocab();
    let tap_lock = compile_normal(
        &vocab,
        "Tap Counter Aura",
        "Enchantment — Aura",
        Some("{B}"),
        None,
        "Enchant creature\nWhenever a player activates an ability of enchanted creature with {T} in its activation cost that isn't a mana ability, you may pay {1}. If you do, counter that ability. If you don't, destroy this Aura.",
    );
    assert!(tap_lock.triggered.iter().any(|t| matches!(
        *t.condition.event,
        TriggerEvent::AbilityActivated {
            kind: ActivatedAbilityKindFilter::WithTapCost {
                non_mana_only: true,
            },
            ..
        }
    )));

    let claire = compile_normal(
        &vocab,
        "Claire D'Loon, Joy Sculptor",
        "Legendary Creature — Human Performer",
        Some("{2}{W}{U}"),
        Some(("2", "4")),
        "When Claire D'Loon, Joy Sculptor enters, for the rest of the game, tokens you own become cards that are still tokens.\n{1}{W}{U}, {T}: You may put a token from your graveyard or hand onto the battlefield.",
    );
    assert!(!claire.triggered.is_empty());

    let band_lord = compile_normal(
        &vocab,
        "Band Leader",
        "Legendary Creature — Human Bard",
        Some("{2}{W}"),
        Some(("2", "3")),
        "Banding\nWhenever two or more creatures you control attack in a band, you gain 2 life.",
    );
    assert!(band_lord.triggered.iter().any(|t| matches!(
        *t.condition.event,
        TriggerEvent::Attacks {
            mode: AttackTriggerMode::Band { min_count: 2 },
            ..
        }
    )));

    let tap_watcher = compile_normal(
        &vocab,
        "Tap Watcher",
        "Enchantment",
        Some("{3}{R}"),
        None,
        "Whenever any player taps a permanent, you gain 1 life.",
    );
    assert!(tap_watcher.triggered.iter().any(|t| matches!(
        *t.condition.event,
        TriggerEvent::StatusChanged {
            kind: StatusTriggerKind::PlayerTaps(_),
            ..
        }
    )));
}

#[test]
fn unsupported_physical_vocal_and_ante_cards_fail_closed() {
    let vocab = test_vocab();
    for (name, type_line, cost, pt, text) in [
        (
            "Stop That",
            "Instant",
            Some("{B}"),
            None,
            "Target player discards a card.\nGotcha — If an opponent audibly flicks the cards in their hand, you may say \"Gotcha!\" When you do, return this card from your graveyard to your hand.",
        ),
        (
            "R&D's Secret Lair",
            "Legendary Land",
            None,
            None,
            "Play cards as written. Ignore all errata.\n{T}: Add {C}.",
        ),
        (
            "Goblin Mime",
            "Creature — Goblin Mime",
            Some("{1}{R}"),
            Some(("2", "2")),
            "When you speak, sacrifice this creature.",
        ),
        (
            "Mesa Chicken",
            "Creature — Bird",
            Some("{W}"),
            Some(("1", "1")),
            "Stand up, Flap your arms, Cluck like a chicken: This creature gains flying until end of turn.",
        ),
    ] {
        let card = make_card("normal", name, vec![face(name, type_line, cost, pt, text)]);
        assert!(
            compile_v2_with_reason(&card, &vocab).is_err(),
            "{name} must fail closed"
        );
    }
    // Tempest Efreet is now supported via Lane 3's CR 407 Ante primitives with `requires_ante = true`.
    let efreet = compile_normal(
        &vocab,
        "Tempest Efreet",
        "Creature — Efreet",
        Some("{1}{R}{R}{R}"),
        Some(("3", "3")),
        "Remove this card from your deck before playing if you're not playing for ante.\n{T}, Sacrifice this creature: Target opponent may pay 10 life. If that player doesn't, they reveal a card at random from their hand. Exchange ownership of the revealed card and Tempest Efreet. Put the revealed card into your hand and Tempest Efreet from anywhere into that player's graveyard. This change in ownership is permanent.",
    );
    assert!(
        efreet.requires_ante,
        "Tempest Efreet must set requires_ante = true"
    );
}

#[test]
fn rules_lawyer_does_not_exempt_itself_and_exempts_controller_from_zero_life_loss() {
    let vocab = test_vocab();
    let lawyer = compile_normal(
        &vocab,
        "Rules Lawyer",
        "Artifact Creature — Cyborg Advisor",
        Some("{3}{W}{W}"),
        Some(("1", "1")),
        "State-based actions don't apply to you or other permanents you control.",
    );
    let burn_20 = compile_normal(
        &vocab,
        "Mega Burn",
        "Sorcery",
        Some("{R}"),
        None,
        "Mega Burn deals 20 damage to any target.",
    );
    let shrink = compile_normal(
        &vocab,
        "Shrink One",
        "Instant",
        Some("{B}"),
        None,
        "Target creature gets -1/-1 until end of turn.",
    );
    let mut game = start_game_at(
        vocab,
        vec![ALICE, BOB],
        ALICE,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: lawyer,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: burn_20,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: shrink,
            },
        ],
        &[(ALICE, ManaType::Red, 1), (ALICE, ManaType::Black, 1)],
        Step::PrecombatMain,
    );
    // Deal 20 damage to Alice: Alice drops to 0 life, but Rules Lawyer exempts Alice from SBA loss!
    let c2 = current_id(&game, 2);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: c2,
            target: Some(TargetRef::Player(ALICE)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    game = pass_until_stack_empty(game);
    assert_eq!(life(&game, ALICE), 0.into());
    assert!(
        game.execution().window().participants().contains(&ALICE),
        "Rules Lawyer must exempt controller from 0-life SBA loss"
    );

    // Shrink Rules Lawyer itself to 0/0: Rules Lawyer is NOT an "other permanent", so it MUST die!
    let lawyer_id = current_id(&game, 1);
    let c3 = current_id(&game, 3);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: c3,
            target: Some(TargetRef::Object(lawyer_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    game = pass_until_stack_empty(game);
    let new_lawyer_id = current_id(&game, 1);
    assert_eq!(
        game.execution()
            .window()
            .cards()
            .get(new_lawyer_id)
            .unwrap()
            .zone(),
        ObjectZone::Graveyard(ALICE),
        "Rules Lawyer must NOT exempt itself from 0-toughness SBA"
    );
}

#[test]
fn maros_gone_nuts_does_not_modify_tripling_effects() {
    let vocab = test_vocab();
    let maro = compile_normal(
        &vocab,
        "Maro's Gone Nuts",
        "Enchantment",
        Some("{2}{G}{G}"),
        None,
        "Double any effect that doubles.",
    );
    let tripler = compile_normal(
        &vocab,
        "Tripling Season",
        "Enchantment",
        Some("{4}{W}"),
        None,
        "If one or more creature tokens would be created under your control, three times that many of those tokens are created instead.",
    );
    let make_one = compile_normal(
        &vocab,
        "Raise One",
        "Sorcery",
        Some("{W}"),
        None,
        "Create a 1/1 white Soldier creature token.",
    );
    let mut game = start_game_at(
        vocab,
        vec![ALICE, BOB],
        ALICE,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: maro,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: tripler,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: make_one,
            },
        ],
        &[(ALICE, ManaType::White, 1)],
        Step::PrecombatMain,
    );
    let c3 = current_id(&game, 3);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: c3,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    game = pass_until_stack_empty(game);
    let token_count = game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Battlefield && o.is_token())
        .count();
    assert_eq!(
        token_count, 3,
        "Maro's Gone Nuts must NOT multiply a 3x tripling effect"
    );
}

#[test]
fn far_out_rejects_repeated_modes_and_works_on_modal_activated_abilities() {
    let vocab = test_vocab();
    let far_out = compile_normal(
        &vocab,
        "Far Out",
        "Enchantment",
        Some("{2}{W}"),
        None,
        "Rather than choose the indicated number of modes for spells and abilities you control, you may choose one or more modes. You can't choose any mode more than once.",
    );
    let modal_spell = compile_normal(
        &vocab,
        "Dual Boon",
        "Instant",
        Some("{W}"),
        None,
        "Choose one —\n• You gain 2 life.\n• You gain 5 life.",
    );
    let modal_artifact = compile_normal(
        &vocab,
        "Modal Relic",
        "Artifact",
        Some("{2}"),
        None,
        "{1}: Choose one —\n• You gain 2 life.\n• You gain 4 life.",
    );
    let modal_ab_id = modal_artifact.activated[0].id;
    let mut game = start_game_at(
        vocab,
        vec![ALICE, BOB],
        ALICE,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: far_out,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: modal_spell,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: modal_artifact,
            },
        ],
        &[(ALICE, ManaType::White, 2)],
        Step::PrecombatMain,
    );
    // Choosing the same mode twice [0, 0] MUST be rejected under Far Out (no_repeat_modes: true).
    let c2 = current_id(&game, 2);
    let repeat_res = game.advance(GameInput {
        basis: game.basis().clone(),
        actor: ALICE,
        command: GameCommand::CastWithResources {
            spell: c2,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                modes: vec![
                    CastMode {
                        mode: 0,
                        target: None,
                        targets: vec![],
                    },
                    CastMode {
                        mode: 0,
                        target: None,
                        targets: vec![],
                    },
                ],
                ..CastingPayment::default()
            },
        },
    });
    assert!(
        repeat_res.is_err(),
        "Far Out must reject choosing the same mode more than once"
    );

    // Modal activated ability: Far Out must allow choosing BOTH modes [0, 1] (+2 and +4 = +6 life).
    let c3 = current_id(&game, 3);
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateModalAbility {
            source: c3,
            ability: modal_ab_id,
            modes: vec![
                CastMode {
                    mode: 0,
                    target: None,
                    targets: vec![],
                },
                CastMode {
                    mode: 1,
                    target: None,
                    targets: vec![],
                },
            ],
            payment: pay_mana(&[(ManaType::White, 1)]),
        },
    )
    .into_state();
    game = pass_until_stack_empty(game);
    assert_eq!(
        life(&game, ALICE),
        26.into(),
        "Far Out must allow choosing both modes of a modal activated ability"
    );
}

#[test]
fn claire_dloon_persists_tokens_in_graveyard_and_reanimates_them() {
    let vocab = test_vocab();
    let claire = compile_normal(
        &vocab,
        "Claire D'Loon, Joy Sculptor",
        "Legendary Creature — Human Performer",
        Some("{2}{W}{U}"),
        Some(("2", "4")),
        "Haste\nWhen Claire D'Loon, Joy Sculptor enters, for the rest of the game, tokens you own become cards that are still tokens.\n{1}{W}{U}, {T}: You may put a token from your graveyard or hand onto the battlefield.",
    );
    let claire_reanimate_ab = claire.activated[0].id;
    let claire_ab_debug = format!("{:?}", claire.activated[0].body.instructions);
    let make_one = compile_normal(
        &vocab,
        "Raise One",
        "Sorcery",
        Some("{W}"),
        None,
        "Create a 1/1 white Soldier creature token.",
    );
    let kill = compile_normal(
        &vocab,
        "Murder One",
        "Instant",
        Some("{B}"),
        None,
        "Destroy target creature.",
    );
    let mut game = start_game_at(
        vocab,
        vec![ALICE, BOB],
        ALICE,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: claire,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: make_one,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: kill,
            },
        ],
        &[
            (ALICE, ManaType::White, 6),
            (ALICE, ManaType::Blue, 2),
            (ALICE, ManaType::Black, 1),
        ],
        Step::PrecombatMain,
    );
    // Cast Claire D'Loon -> ETB resolves -> rest-of-game TokensBecomeCards active.
    let c1 = current_id(&game, 1);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: c1,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 3), (ManaType::Blue, 1)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    game = pass_until_stack_empty(game);

    // Create a 1/1 Soldier token.
    let c2 = current_id(&game, 2);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: c2,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    game = pass_until_stack_empty(game);
    let token_id = game
        .execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.zone() == ObjectZone::Battlefield && o.is_token())
        .expect("token on battlefield")
        .id();

    // Destroy the token: under Claire D'Loon, it MUST persist in Alice's graveyard after SBAs!
    let c3 = current_id(&game, 3);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: c3,
            target: Some(TargetRef::Object(token_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    game = pass_until_stack_empty(game);
    let gy_token = game
        .execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.zone() == ObjectZone::Graveyard(ALICE) && o.is_token())
        .map(|o| o.id());
    let gy_token_id = gy_token
        .expect("Claire D'Loon must keep destroyed token in Alice's graveyard across SBA checks");

    // Activate Claire D'Loon's own ability to put the persisted token from graveyard back onto the battlefield!
    let claire_id = current_id(&game, 1);
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: claire_id,
            ability: claire_reanimate_ab,
            payment: pay_mana(&[(ManaType::White, 2), (ManaType::Blue, 1)]),
        },
    )
    .into_state();
    game = pass(&game);
    game = pass(&game);
    if let Some(pending) = game.pending_decision().cloned() {
        match pending.frame() {
            RuleFrame::OptionalEffect(opt) => {
                assert!(
                    opt.options()
                        .contains(&spellwake_engine::effects::OptionalEffectChoice::Take),
                    "expected Take in OptionalEffect options, got {:?} (frame={opt:?}, ab={claire_ab_debug})",
                    opt.options()
                );
                game = reply(
                    &game,
                    DecisionReply::OptionalEffect(
                        spellwake_engine::effects::OptionalEffectChoice::Take,
                    ),
                );
            }
            RuleFrame::PromptChoice(_) => {
                game = reply(
                    &game,
                    DecisionReply::PromptChoice(
                        spellwake_engine::toolbox::PromptChoiceReply::Objects(vec![gy_token_id]),
                    ),
                );
            }
            other => panic!("unexpected decision frame: {other:?}"),
        }
    }
    if let Some(pending) = game.pending_decision().cloned()
        && matches!(pending.frame(), RuleFrame::PromptChoice(_))
    {
        game = reply(
            &game,
            DecisionReply::PromptChoice(spellwake_engine::toolbox::PromptChoiceReply::Objects(
                vec![gy_token_id],
            )),
        );
    }
    game = pass_until_stack_empty(game);
    assert!(
        game.execution()
            .window()
            .cards()
            .iter()
            .any(|o| o.zone() == ObjectZone::Battlefield && o.is_token()),
        "Persisted token under Claire D'Loon must be able to move from graveyard back to battlefield"
    );
}

#[test]
fn activate_ability_with_tap_and_player_taps_and_attack_in_band_execute_behaviorally() {
    let vocab = test_vocab();
    // 1. ActivatedAbilityKindFilter::WithTapCost + StatusTriggerKind::PlayerTaps
    let tap_trigger_aura = compile_normal(
        &vocab,
        "Tap Trigger Aura",
        "Enchantment — Aura",
        Some("{B}"),
        None,
        "Enchant creature\nWhenever a player activates an ability of enchanted creature with {T} in its activation cost that isn't a mana ability, you gain 5 life.",
    );
    let dual_creature = compile_normal(
        &vocab,
        "Dual Activator",
        "Creature — Wizard",
        Some("{1}{U}"),
        Some(("1", "2")),
        "Haste\n{1}: You gain 1 life.\n{T}: You gain 1 life.",
    );
    let non_tap_ab = dual_creature.activated[0].id;
    let tap_ab = dual_creature.activated[1].id;
    let tap_watcher = compile_normal(
        &vocab,
        "Tap Watcher",
        "Enchantment",
        Some("{1}{R}"),
        None,
        "Whenever any player taps a permanent, you gain 2 life.",
    );

    let mut game = start_game_at(
        vocab.clone(),
        vec![ALICE, BOB],
        ALICE,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: dual_creature,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: tap_trigger_aura,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: tap_watcher,
            },
        ],
        &[(ALICE, ManaType::Black, 2)],
        Step::PrecombatMain,
    );
    let creature_id = current_id(&game, 1);
    let aura_id = current_id(&game, 2);
    // Enchant Dual Activator with Tap Trigger Aura.
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: aura_id,
            target: Some(TargetRef::Object(creature_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    game = pass_until_stack_empty(game);
    assert_eq!(life(&game, ALICE), 20.into());

    // Activate non-{T} ability: neither WithTapCost nor PlayerTaps should fire -> +1 life only.
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: creature_id,
            ability: non_tap_ab,
            payment: pay_mana(&[(ManaType::Black, 1)]),
        },
    )
    .into_state();
    game = pass_until_stack_empty(game);
    assert_eq!(
        life(&game, ALICE),
        21.into(),
        "non-{{T}} ability must NOT trigger WithTapCost or PlayerTaps"
    );

    // Activate {T} ability: BOTH WithTapCost (+5) and PlayerTaps (+2) + ability itself (+1) = +8 -> 29!
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: creature_id,
            ability: tap_ab,
            payment: None,
        },
    )
    .into_state();
    game = pass_until_stack_empty(game);
    assert_eq!(
        life(&game, ALICE),
        29.into(),
        "{{T}} ability must trigger both WithTapCost (+5) and PlayerTaps (+2) plus ability (+1)"
    );

    // 2. AttackTriggerMode::Band behavioral test
    let band_leader = compile_normal(
        &vocab,
        "Band Leader",
        "Legendary Creature — Human Bard",
        Some("{2}{W}"),
        Some(("2", "3")),
        "Haste\nBanding\nWhenever two or more creatures you control attack in a band, you gain 4 life.",
    );
    let buddy = compile_normal(
        &vocab,
        "Band Buddy",
        "Creature — Soldier",
        Some("{W}"),
        Some(("1", "1")),
        "Haste",
    );
    let mut band_game = start_game_at(
        vocab,
        vec![ALICE, BOB],
        ALICE,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: band_leader,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: buddy,
            },
        ],
        &[],
        Step::BeginningCombat,
    );
    let leader_id = current_id(&band_game, 1);
    let buddy_id = current_id(&band_game, 2);
    band_game = pass(&band_game);
    band_game = pass(&band_game);
    band_game = reply(
        &band_game,
        DecisionReply::DeclareBandedAttackers {
            attackers: vec![
                AttackDeclaration {
                    attacker: leader_id,
                    defender: BOB,
                    defending_planeswalker: None,
                },
                AttackDeclaration {
                    attacker: buddy_id,
                    defender: BOB,
                    defending_planeswalker: None,
                },
            ],
            bands: vec![vec![leader_id, buddy_id]],
        },
    );
    band_game = pass_until_stack_empty(band_game);
    assert_eq!(
        life(&band_game, ALICE),
        24.into(),
        "AttackTriggerMode::Band must fire when 2 creatures attack in a band"
    );
}

#[test]
fn omnipresent_impostor_is_selectable_in_own_library_search_only() {
    let vocab = test_vocab();
    let impostor = compile_normal(
        &vocab,
        "Omnipresent Impostor",
        "Basic Creature — Shapeshifter",
        Some("{2}{U}"),
        Some(("2", "2")),
        "Changeling\nOmnipresent Impostor has all card names.\nAs you search your library for one or more cards, you may choose Omnipresent Impostor as one of those cards.",
    );
    let rampant = compile_normal(
        &vocab,
        "Rampant Growth",
        "Sorcery",
        Some("{1}{G}"),
        None,
        "Search your library for a basic land card, put that card onto the battlefield tapped, then shuffle.",
    );
    let mut game = start_game_at(
        vocab,
        vec![ALICE, BOB],
        ALICE,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: impostor,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: rampant,
            },
        ],
        &[(ALICE, ManaType::Green, 2)],
        Step::PrecombatMain,
    );
    let impostor_id = current_id(&game, 1);
    let c2 = current_id(&game, 2);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: c2,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 2)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    game = pass(&game);
    game = pass(&game);
    let pending = game
        .pending_decision()
        .expect("library search must suspend for selection");
    let RuleFrame::LibraryTop(frame) = pending.frame() else {
        panic!(
            "expected LibraryTop search frame, got {:?}",
            pending.frame()
        );
    };
    assert!(
        frame.eligible_results().contains(&impostor_id),
        "Omnipresent Impostor must be selectable when owner searches their own library for a basic land"
    );
}
