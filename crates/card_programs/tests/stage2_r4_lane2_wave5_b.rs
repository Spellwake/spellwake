//! Behavioral and compilation tests for Stage 2 Round 4 Lane 2 (Wave 5 Effects Batch B — 13 cards):
//! 1. `Everythingamajig` & `Giant Fan` (`ConvertLastMovedCounter`)
//! 2. `Do-Over` (`TurnFlowOp::RestartTurn`)
//! 3. `Bombardment` (`TransformOwnedOffBattlefieldCards`)
//! 4. `Memory Test` (`ExileFromLibraryBottomUntil` + THS isolation for `NamedCardsCorrectly`)
//! 5. `Zombified` (`CombineWithHost`)
//! 6. `Whammy Burn` (`ShuffleWhammyDeck` + `RevealNextWhammyCard`)
//! 7. `Trigger Happy` (`TriggerChosenAbility`)
//! 8. `Chronobot` (`SwitchStepWithOpponent`)
//! 9. `Werewhat` (`SetBackFaceFromExiled`)
//! 10. `Very Cryptic Command` (`WordTextChange::AdjustNumber`)
//! 11. `The Grand Calcutron` (`HandBecomesProgram` + `PlaceInProgram` + `EnterHand` replacement)
//! 12. `Bucket List` (`CoverChecklistTypeFromTrigger` + `ObjectStatKind::ChecklistAllMarked`)

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::compile_v2_with_reason;
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::{
    RulesInteger,
    creature_types::CreatureTypeVocabulary,
    names::{EnglishCardName, NameRules, ObjectNames},
};
use spellwake_engine::{
    characteristics::{
        KeywordAbility, ResolvedDuration, ResolvedPartSpec, ResolvedPartsSpec, WordTextChangeSpec,
    },
    combat::CombatRules,
    effects::{CounterKind, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState},
    mana::{CastingPayment, FloatingMana, ManaCost, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{
        BodyTarget, CardType, ExecutableBody, Instruction, ObjectFilter, Program, ResolvingPlayer,
        TriggerEvent, TriggerGrouping, TriggerPlayerScope, TriggerSpec, TriggeredAbility,
        TriggeredAbilityId, ValueExpr,
    },
    setup::GameSeed,
    stack_window::WindowPhase,
    toolbox::{
        AdjustLifeSpec, ApplyContinuousSpec, BindingId, CounterOp, ExecValue, LifeOp,
        MutateObjectSpec, MutatePlayerSpec, ObjectMutation, ObjectQuery, ObjectStateMarkerOp,
        OrientationOp, PlayerMutation, PlayerSelector, QueryZone, TurnFlowOp, ZoneDest, ZoneOpSpec,
    },
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members: Vec<String> = [
        "Balloon",
        "Bear",
        "Construct",
        "Creature",
        "Elf",
        "Goblin",
        "Human",
        "Rogue",
        "Werewolf",
        "Zombie",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("r4-lane2-test-vocab".to_owned(), [0u8; 32], members)
            .expect("valid test vocab"),
    )
}

fn make_card(
    name: &str,
    layout: &str,
    mana_cost: Option<&str>,
    type_line: &str,
    oracle_text: &str,
    pt: Option<(&str, &str)>,
    required_by_base_formats: bool,
) -> InventoryCard {
    InventoryCard {
        scryfall_id: format!("r4-lane2-{}", name.to_lowercase().replace(' ', "-")),
        oracle_id: Some(format!("oracle-{}", name.to_lowercase().replace(' ', "-"))),
        name: name.to_owned(),
        layout: layout.to_owned(),
        faces: vec![CatalogFace {
            name: name.to_owned(),
            mana_cost: mana_cost.map(str::to_owned),
            type_line: Some(type_line.to_owned()),
            oracle_text: Some(oracle_text.to_owned()),
            power: pt.map(|(p, _)| p.to_owned()),
            toughness: pt.map(|(_, t)| t.to_owned()),
            color_indicator: None,
        }],
        legalities: BTreeMap::new(),
        eligible_formats: vec![],
        required_by_base_formats,
        program_evidence: "r4-lane2-test",
    }
}

fn start_game(
    vocab: Arc<CreatureTypeVocabulary>,
    mut cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
) -> GameState {
    for (seat_idx, &seat) in [ALICE, BOB].iter().enumerate() {
        let base = 1000 * (seat_idx as u64 + 1);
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
        "r4-lane2-test".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "r4-lane2-v1".into(),
        "r4-lane2-test".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    GameState::initialize_scheduled(
        GameId(942),
        context,
        GameSeed::with_uniform_life(
            vec![ALICE, BOB],
            ALICE,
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
        TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
    )
    .expect("init game")
    .into_state()
    .with_entropy(spellwake_engine::shuffle::EntropyTape::new(vec![1; 64]))
}

fn advance(game: &GameState, actor: SeatId, command: GameCommand) -> GameState {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command: command.clone(),
    })
    .unwrap_or_else(|e| panic!("command {command:?} failed: {e:?}"))
    .into_state()
}

fn pass(game: &GameState) -> GameState {
    let WindowPhase::Priority(PriorityPhase::Ready { holder }) = game.execution().window().phase()
    else {
        panic!(
            "expected priority, got {:?}, pending={:?}",
            game.execution().window().phase(),
            game.pending_decision()
        );
    };
    advance(game, holder, GameCommand::Pass)
}

fn cast_and_resolve_free_spell(mut state: GameState, caster: SeatId, card: CardId) -> GameState {
    let obj = state
        .execution()
        .window()
        .cards()
        .current_identity(card)
        .expect("spell card in hand");
    state = advance(
        &state,
        caster,
        GameCommand::CastWithResources {
            spell: obj,
            target: None,
            payment: CastingPayment::default(),
        },
    );
    state = pass(&state);
    state = pass(&state);
    state
}

#[test]
fn compiles_all_13_owned_cards() {
    let vocab = test_vocab();
    let cards = vec![
        make_card(
            "Everythingamajig",
            "normal",
            Some("{5}"),
            "Artifact",
            "{2}, {T}: Move a counter from one permanent onto another. If the second permanent refers to any kind of counter, the moved counter becomes one of those counters. Otherwise, it becomes a +1/+1 counter.\n{3}, {T}: Put a +1/+1 counter on target creature.\n{4}, {T}: Proliferate. (Choose any number of permanents and/or players, then give each another counter of each kind already there.)",
            None,
            false,
        ),
        make_card(
            "Giant Fan",
            "normal",
            Some("{4}"),
            "Artifact",
            "{2}, {T}: Move a counter from one permanent onto another. If the second permanent refers to any kind of counter, the moved counter becomes one of those counters. Otherwise, it becomes a +1/+1 counter.",
            None,
            false,
        ),
        make_card(
            "Do-Over",
            "normal",
            Some("{1}{U}"),
            "Instant",
            "Restart the turn, except with Do-Over in exile. (First, return all cards to where they were as the turn began. For information from hidden zones like the hand, reconstruct as best you can, and do the rest at random.)",
            None,
            false,
        ),
        make_card(
            "Bombardment",
            "normal",
            Some("{R}"),
            "Sorcery",
            "Until end of turn, cards you own that aren't on the battlefield lose all card types, costs, names, and abilities and become red sorceries named Missile that cost {R} with \"Missile deals 2 damage to any target.\"",
            None,
            false,
        ),
        make_card(
            "Memory Test",
            "normal",
            None,
            "Artifact — Attraction",
            "When this Attraction enters, target opponent exiles cards from the bottom of their library until they exile five nonland cards, then turns those nonland cards face down.\nVisit — Name the exiled face-down cards, then look at them. If you named them correctly, turn them face up, then claim the prize!\nPrize — Create three 1/1 red Balloon creature tokens with flying, then sacrifice this Attraction and open an Attraction.",
            None,
            false,
        ),
        make_card(
            "Zombified",
            "augment",
            None,
            "Creature — Zombie",
            "{4}{B}: Combine this card from your graveyard with target host.\n{2}{B}, Exile a creature card from your graveyard:\nAugment {4}{B} ({4}{B}, Reveal this card from your hand: Combine it with target host. Augment only as a sorcery.)",
            Some(("+2", "+2")),
            false,
        ),
        make_card(
            "Whammy Burn",
            "normal",
            Some("{R}"),
            "Instant",
            "Shuffle your whammy deck, then reveal cards from the top of your whammy deck until you reveal an Island or choose to stop. Then, if no Islands were revealed this way, Whammy Burn deals X damage to any target, where X is the number of cards revealed. (A whammy deck consists of a Plains, Island, Swamp, Mountain, and Forest.)",
            None,
            false,
        ),
        make_card(
            "Trigger Happy",
            "normal",
            Some("{1}{R}"),
            "Instant",
            "Choose a triggered ability of target permanent. It triggers. You control that ability.",
            None,
            false,
        ),
        make_card(
            "Chronobot",
            "normal",
            Some("{2}"),
            "Artifact Creature — Construct",
            "When Chronobot enters, switch upkeep steps with target opponent for as long as it remains on the battlefield. (You take your upkeep on their turn, and they take their upkeep on your turn.)",
            Some(("2", "2")),
            false,
        ),
        make_card(
            "Werewhat",
            "normal",
            Some("{3}{G}"),
            "Creature — Werewolf",
            "Daybound\nAs Werewhat enters the battlefield, you may exile a creature card from your graveyard or hand. If you do, that card becomes this creature's back face and that back face has nightbound. If you exiled a card from your hand this way, draw a card.",
            Some(("3", "3")),
            false,
        ),
        make_card(
            "Very Cryptic Command",
            "normal",
            Some("{1}{U}{U}{U}"),
            "Instant",
            "Choose two —\n• Scry 3.\n• Create a 2/2 black Rogue creature token with menace.\n• Add or subtract 1 or one from a number or number word on target spell or permanent until end of turn.\n• Return all artifacts target player controls to their owner's hand.",
            None,
            false,
        ),
        make_card(
            "The Grand Calcutron",
            "normal",
            Some("{W}{U}"),
            "Legendary Artifact",
            "When The Grand Calcutron enters, each player's hand becomes a program (an ordered row of revealed cards).\nPlayers can play only the first card of their program.\nIf a card would be put into a player's hand from anywhere, that player reveals it and places it anywhere within their program instead.\nAt the beginning of each player's end step, if that player's program has fewer than five cards, they draw cards equal to the difference.\nThe Grand Calcutron can be your commander.",
            None,
            false,
        ),
        make_card(
            "Bucket List",
            "normal",
            Some("{1}{U}{R}"),
            "Enchantment",
            "Whenever you cast a spell of a type showing on Bucket List, put a counter over that type and draw a card. If all five types on Bucket List have counters over them, sacrifice it and draw one more card.\n☐ artifact ☐ creature ☐ enchantment ☐ instant ☐ sorcery",
            None,
            false,
        ),
    ];

    let mut failures = Vec::new();
    for card in &cards {
        match compile_v2_with_reason(card, &vocab) {
            Ok(prog) => {
                if let Err(e) = prog.validate(&vocab) {
                    failures.push(format!("{} (validate): {e:?}", card.name));
                }
            }
            Err(e) => {
                failures.push(format!("{} (compile): {e:?}", card.name));
            }
        }
    }
    assert!(failures.is_empty(), "failures:\n{}", failures.join("\n"));
}

#[test]
fn memory_test_honor_system_isolated_from_black_border_base_formats() {
    let vocab = test_vocab();
    let card = make_card(
        "Memory Test",
        "normal",
        None,
        "Artifact — Attraction",
        "When this Attraction enters, target opponent exiles cards from the bottom of their library until they exile five nonland cards, then turns those nonland cards face down.\nVisit — Name the exiled face-down cards, then look at them. If you named them correctly, turn them face up, then claim the prize!\nPrize — Create three 1/1 red Balloon creature tokens with flying, then sacrifice this Attraction and open an Attraction.",
        None,
        true,
    );
    let err = compile_v2_with_reason(&card, &vocab).expect_err("must reject THS on base format");
    assert!(
        format!("{err:?}").contains("v2:honor-system:black-border-forbidden"),
        "unexpected error: {err:?}"
    );
}

#[test]
fn runtime_convert_last_moved_counter_converts_to_plus_one() {
    let vocab = test_vocab();
    let donor = CardId(10);
    let recipient = CardId(11);
    let spell = CardId(12);

    let body = ExecutableBody::new(
        BodyTarget::None,
        vec![
            Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::zone(QueryZone::Battlefield, ObjectFilter::artifact()),
                ObjectMutation::Counters(CounterOp::Add {
                    kind: CounterKind::Charge,
                    amount: ValueExpr::literal(RulesInteger::from(1)),
                }),
            ))),
            Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::zone(QueryZone::Battlefield, ObjectFilter::artifact()),
                ObjectMutation::Counters(CounterOp::Move {
                    to: ObjectQuery::zone(QueryZone::Battlefield, ObjectFilter::enchantment()),
                    kind: None,
                    amount: Some(ValueExpr::literal(RulesInteger::from(1))),
                }),
            ))),
            Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::Source,
                ObjectMutation::StateMarker(ObjectStateMarkerOp::ConvertLastMovedCounter {
                    to: Some(CounterKind::PlusOne),
                }),
            ))),
        ],
    );
    let spell_prog = Program::sorcery(ManaCost::free(), body);

    let mut recip_prog = Program::artifact(None, vec![]);
    recip_prog.card_types = BTreeSet::from([CardType::Enchantment]);
    let state = start_game(
        vocab,
        vec![
            SeedCard {
                card: donor,
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: Program::artifact(None, vec![]),
            },
            SeedCard {
                card: recipient,
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: recip_prog,
            },
            SeedCard {
                card: spell,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: spell_prog,
            },
        ],
        &[],
    );

    let state = cast_and_resolve_free_spell(state, ALICE, spell);
    let recip_obj = state
        .execution()
        .window()
        .cards()
        .current_identity(recipient)
        .expect("recipient on battlefield");
    assert_eq!(
        state
            .execution()
            .counters_of_kind(recip_obj, CounterKind::Charge),
        RulesInteger::from(0)
    );
    assert_eq!(
        state
            .execution()
            .counters_of_kind(recip_obj, CounterKind::PlusOne),
        RulesInteger::from(1)
    );
}

#[test]
fn runtime_trigger_chosen_ability_fires_under_spell_controller() {
    let vocab = test_vocab();
    let bob_perm = CardId(20);
    let spell = CardId(21);

    let mut perm_prog = Program::artifact(None, vec![]);
    perm_prog.triggered.push(TriggeredAbility {
        id: TriggeredAbilityId(0),
        condition: TriggerSpec::new(TriggerEvent::StepBegan {
            step: Step::Upkeep,
            player: TriggerPlayerScope::Relation(
                spellwake_engine::program::PlayerRelation::Controller,
            ),
        }),
        grouping: TriggerGrouping::EachOccurrence,
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                op: LifeOp::Gain(ValueExpr::literal(RulesInteger::from(3))),
                bind_amount: None,
            }))],
        ),
    });

    let spell_prog = Program::sorcery(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::zone(QueryZone::Battlefield, ObjectFilter::artifact()),
                ObjectMutation::StateMarker(ObjectStateMarkerOp::TriggerChosenAbility {
                    controller: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    ability_index: None,
                }),
            )))],
        ),
    );

    let state = start_game(
        vocab,
        vec![
            SeedCard {
                card: bob_perm,
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: perm_prog,
            },
            SeedCard {
                card: spell,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: spell_prog,
            },
        ],
        &[],
    );

    let alice_life_before = state
        .execution()
        .life_total(ALICE)
        .cloned()
        .expect("alice life");
    let bob_life_before = state
        .execution()
        .life_total(BOB)
        .cloned()
        .expect("bob life");
    let mut state = cast_and_resolve_free_spell(state, ALICE, spell);
    // Resolve the forced triggered ability now on the stack under Alice's control.
    state = pass(&state);
    state = pass(&state);

    assert_eq!(
        state
            .execution()
            .life_total(ALICE)
            .cloned()
            .expect("alice life"),
        alice_life_before.plus(&RulesInteger::from(3))
    );
    assert_eq!(
        state
            .execution()
            .life_total(BOB)
            .cloned()
            .expect("bob life"),
        bob_life_before
    );
}

#[test]
fn runtime_exile_from_library_bottom_until_exiles_exact_count() {
    let vocab = test_vocab();
    let spell = CardId(30);

    let spell_prog = Program::sorcery(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                PlayerMutation::ExileFromLibraryBottomUntil {
                    filter: Box::new(ObjectFilter::nonland()),
                    count: 3,
                },
            )))],
        ),
    );

    let state = start_game(
        vocab,
        vec![SeedCard {
            card: spell,
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: spell_prog,
        }],
        &[],
    );

    let lib_before = state.execution().window().cards().library(ALICE).len();
    let state = cast_and_resolve_free_spell(state, ALICE, spell);

    assert_eq!(
        state.execution().window().cards().library(ALICE).len(),
        lib_before - 3
    );
    let exiled_count = state
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.owner() == ALICE && c.zone() == ObjectZone::Exile)
        .count();
    assert_eq!(exiled_count, 3);
}

#[test]
fn runtime_bombardment_transforms_owned_hand_cards_into_missiles() {
    let vocab = test_vocab();
    let hand_card = CardId(40);
    let spell = CardId(41);

    let mut missile = Program::sorcery(
        ManaCost::one(ManaType::Red),
        ExecutableBody::new(BodyTarget::None, vec![]),
    );
    missile.card_types = BTreeSet::from([CardType::Sorcery]);
    missile.names = ObjectNames::single(EnglishCardName::new("Missile".to_owned()).unwrap());

    let spell_prog = Program::sorcery(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                PlayerMutation::TransformOwnedOffBattlefieldCards {
                    replacement: Arc::new(missile),
                    until_end_of_turn: true,
                },
            )))],
        ),
    );

    let state = start_game(
        vocab,
        vec![
            SeedCard {
                card: hand_card,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: Program::artifact(None, vec![]),
            },
            SeedCard {
                card: spell,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: spell_prog,
            },
        ],
        &[],
    );

    let state = cast_and_resolve_free_spell(state, ALICE, spell);
    let hand_obj = state
        .execution()
        .window()
        .cards()
        .current_identity(hand_card)
        .expect("hand card");
    let evaluated = state.execution().evaluated_characteristics().expect("eval");
    let view = evaluated.get(hand_obj).expect("hand card view");
    assert!(view.current_types.contains(&CardType::Sorcery));
    assert!(!view.current_types.contains(&CardType::Artifact));
    assert!(view.current_names.iter().any(|n| n.as_str() == "Missile"));
}

#[test]
fn runtime_adjust_number_word_text_change_modifies_literal() {
    let vocab = test_vocab();
    let perm = CardId(50);
    let spell = CardId(51);

    let mut perm_prog = Program::artifact(None, vec![]);
    perm_prog.triggered.push(TriggeredAbility {
        id: TriggeredAbilityId(0),
        condition: TriggerSpec::new(TriggerEvent::StepBegan {
            step: Step::Upkeep,
            player: TriggerPlayerScope::Relation(
                spellwake_engine::program::PlayerRelation::Controller,
            ),
        }),
        grouping: TriggerGrouping::EachOccurrence,
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                op: LifeOp::Gain(ValueExpr::literal(RulesInteger::from(2))),
                bind_amount: None,
            }))],
        ),
    });

    let spell_prog = Program::sorcery(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    ObjectQuery::zone(QueryZone::Battlefield, ObjectFilter::artifact()),
                    ResolvedPartsSpec(vec![ResolvedPartSpec::WordTextChange(
                        WordTextChangeSpec::AdjustNumberFixed { delta: 1 },
                    )]),
                    ResolvedDuration::UntilEndOfTurn,
                ),
            ))],
        ),
    );

    let state = start_game(
        vocab,
        vec![
            SeedCard {
                card: perm,
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: perm_prog,
            },
            SeedCard {
                card: spell,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: spell_prog,
            },
        ],
        &[],
    );

    let state = cast_and_resolve_free_spell(state, ALICE, spell);
    let perm_obj = state
        .execution()
        .window()
        .cards()
        .current_identity(perm)
        .expect("perm");
    let evaluated = state.execution().evaluated_characteristics().expect("eval");
    let view = evaluated.get(perm_obj).expect("perm view");
    let trig = view.printed_text.triggered.first().expect("triggered");
    match &trig.body.instructions[0] {
        Instruction::AdjustLife(spec) => match &spec.op {
            LifeOp::Gain(ValueExpr::Literal(n)) => assert_eq!(*n, RulesInteger::from(3)),
            other => panic!("unexpected life op: {other:?}"),
        },
        other => panic!("unexpected instruction: {other:?}"),
    }
}

#[test]
fn runtime_trigger_chosen_ability_selects_second_ability_by_index() {
    let vocab = test_vocab();
    let bob_perm = CardId(25);
    let spell = CardId(26);

    let mut perm_prog = Program::artifact(None, vec![]);
    perm_prog.triggered.push(TriggeredAbility {
        id: TriggeredAbilityId(0),
        condition: TriggerSpec::new(TriggerEvent::StepBegan {
            step: Step::Upkeep,
            player: TriggerPlayerScope::Relation(
                spellwake_engine::program::PlayerRelation::Controller,
            ),
        }),
        grouping: TriggerGrouping::EachOccurrence,
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                op: LifeOp::Gain(ValueExpr::literal(RulesInteger::from(1))),
                bind_amount: None,
            }))],
        ),
    });
    perm_prog.triggered.push(TriggeredAbility {
        id: TriggeredAbilityId(1),
        condition: TriggerSpec::new(TriggerEvent::StepBegan {
            step: Step::Upkeep,
            player: TriggerPlayerScope::Relation(
                spellwake_engine::program::PlayerRelation::Controller,
            ),
        }),
        grouping: TriggerGrouping::EachOccurrence,
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                op: LifeOp::Gain(ValueExpr::literal(RulesInteger::from(5))),
                bind_amount: None,
            }))],
        ),
    });

    let idx_slot = BindingId(0);
    let spell_prog = Program::sorcery(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::None,
            vec![
                Instruction::BindEnv {
                    binding: idx_slot,
                    value: Box::new(ExecValue::Int(RulesInteger::from(2))),
                },
                Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                    ObjectQuery::zone(QueryZone::Battlefield, ObjectFilter::artifact()),
                    ObjectMutation::StateMarker(ObjectStateMarkerOp::TriggerChosenAbility {
                        controller: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                        ability_index: Some(idx_slot),
                    }),
                ))),
            ],
        ),
    );

    let state = start_game(
        vocab,
        vec![
            SeedCard {
                card: bob_perm,
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: perm_prog,
            },
            SeedCard {
                card: spell,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: spell_prog,
            },
        ],
        &[],
    );

    let alice_before = state
        .execution()
        .life_total(ALICE)
        .cloned()
        .expect("alice life");
    let mut state = cast_and_resolve_free_spell(state, ALICE, spell);
    state = pass(&state);
    state = pass(&state);
    assert_eq!(
        state
            .execution()
            .life_total(ALICE)
            .cloned()
            .expect("alice life"),
        alice_before.plus(&RulesInteger::from(5))
    );
}

#[test]
fn runtime_very_cryptic_command_adjusts_number_on_spell_on_stack() {
    let vocab = test_vocab();
    let gain_spell = CardId(55);
    let mod_instant = CardId(56);

    let gain_prog = Program::sorcery(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                op: LifeOp::Gain(ValueExpr::literal(RulesInteger::from(2))),
                bind_amount: None,
            }))],
        ),
    );
    let mod_prog = Program::instant(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    ObjectQuery::zone(QueryZone::Stack, ObjectFilter::sorcery()),
                    ResolvedPartsSpec(vec![ResolvedPartSpec::WordTextChange(
                        WordTextChangeSpec::AdjustNumberFixed { delta: 1 },
                    )]),
                    ResolvedDuration::UntilEndOfTurn,
                ),
            ))],
        ),
    );

    let mut state = start_game(
        vocab,
        vec![
            SeedCard {
                card: gain_spell,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: gain_prog,
            },
            SeedCard {
                card: mod_instant,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: mod_prog,
            },
        ],
        &[],
    );

    let alice_before = state
        .execution()
        .life_total(ALICE)
        .cloned()
        .expect("alice life");
    let gain_obj = state
        .execution()
        .window()
        .cards()
        .current_identity(gain_spell)
        .expect("gain spell");
    state = advance(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: gain_obj,
            target: None,
            payment: CastingPayment::default(),
        },
    );
    let mod_obj = state
        .execution()
        .window()
        .cards()
        .current_identity(mod_instant)
        .expect("mod instant");
    state = advance(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: mod_obj,
            target: None,
            payment: CastingPayment::default(),
        },
    );
    state = pass(&state);
    state = pass(&state);
    state = pass(&state);
    state = pass(&state);

    assert_eq!(
        state
            .execution()
            .life_total(ALICE)
            .cloned()
            .expect("alice life"),
        alice_before.plus(&RulesInteger::from(3))
    );
}

#[test]
fn runtime_werewhat_grafts_dynamic_back_face_and_transforms_to_nightbound() {
    let vocab = test_vocab();
    let werewhat = CardId(60);
    let donor = CardId(61);
    let spell = CardId(62);

    let mut donor_prog = Program::artifact(None, vec![]);
    donor_prog.names = ObjectNames::single(EnglishCardName::new("Back Wolf".to_owned()).unwrap());

    let spell_prog = Program::sorcery(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::None,
            vec![
                Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                    ObjectQuery::zone(QueryZone::Battlefield, ObjectFilter::artifact()),
                    ObjectMutation::StateMarker(ObjectStateMarkerOp::SetBackFaceFromExiled {
                        source: Box::new(ObjectQuery::zone(QueryZone::Exile, ObjectFilter::any())),
                        grant_nightbound: true,
                    }),
                ))),
                Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                    ObjectQuery::zone(QueryZone::Battlefield, ObjectFilter::artifact()),
                    ObjectMutation::Orientation(OrientationOp::Transform),
                ))),
            ],
        ),
    );

    let state = start_game(
        vocab,
        vec![
            SeedCard {
                card: werewhat,
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: Program::artifact(None, vec![]),
            },
            SeedCard {
                card: donor,
                owner: ALICE,
                destination: ObjectDestination::Exile,
                program: donor_prog,
            },
            SeedCard {
                card: spell,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: spell_prog,
            },
        ],
        &[],
    );

    let state = cast_and_resolve_free_spell(state, ALICE, spell);
    let werewhat_obj = state
        .execution()
        .window()
        .cards()
        .current_identity(werewhat)
        .expect("werewhat");
    let phys = state
        .execution()
        .window()
        .cards()
        .get(werewhat_obj)
        .expect("physical");
    assert!(phys.transformed(), "Werewhat must be transformed");
    let eval = state.execution().evaluated_characteristics().expect("eval");
    let view = eval.get(werewhat_obj).expect("view");
    assert!(
        view.current_names.iter().any(|n| n.as_str() == "Back Wolf"),
        "transformed back face name must be Back Wolf, got {:?}",
        view.current_names
    );
    assert!(
        view.has_keyword(KeywordAbility::Nightbound),
        "transformed back face must have Nightbound"
    );
}

#[test]
fn runtime_grand_calcutron_enforces_play_only_first_card_of_program() {
    let vocab = test_vocab();
    let calcutron_spell = CardId(70);
    let first_spell = CardId(71);
    let second_spell = CardId(72);

    let calcutron_prog = Program::sorcery(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                PlayerMutation::HandBecomesProgram,
            )))],
        ),
    );
    let noop_spell = Program::sorcery(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                op: LifeOp::Gain(ValueExpr::literal(RulesInteger::from(1))),
                bind_amount: None,
            }))],
        ),
    );

    let state = start_game(
        vocab,
        vec![
            SeedCard {
                card: calcutron_spell,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: calcutron_prog,
            },
            SeedCard {
                card: first_spell,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: noop_spell.clone(),
            },
            SeedCard {
                card: second_spell,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: noop_spell,
            },
        ],
        &[],
    );

    let state = cast_and_resolve_free_spell(state, ALICE, calcutron_spell);
    let hand: Vec<_> = state
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Hand(ALICE))
        .map(|c| c.id())
        .collect();
    assert_eq!(hand.len(), 2);
    let first_id = hand[0];
    let second_id = hand[1];

    let illegal = state.advance(GameInput {
        basis: state.basis().clone(),
        actor: ALICE,
        command: GameCommand::CastWithResources {
            spell: second_id,
            target: None,
            payment: CastingPayment::default(),
        },
    });
    assert!(
        illegal.is_err(),
        "must reject casting non-first card of program"
    );

    let mut state = advance(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: first_id,
            target: None,
            payment: CastingPayment::default(),
        },
    );
    state = pass(&state);
    state = pass(&state);

    let second_now_first = state
        .execution()
        .window()
        .cards()
        .iter()
        .find(|c| c.zone() == ObjectZone::Hand(ALICE))
        .expect("second card in hand")
        .id();
    assert_eq!(second_now_first, second_id);
    let mut state = advance(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: second_now_first,
            target: None,
            payment: CastingPayment::default(),
        },
    );
    state = pass(&state);
    state = pass(&state);
    assert!(
        state
            .execution()
            .window()
            .cards()
            .iter()
            .all(|c| c.zone() != ObjectZone::Hand(ALICE))
    );
}

#[test]
fn runtime_do_over_restarts_turn_restores_life_and_exiles_self() {
    let vocab = test_vocab();
    let ping_spell = CardId(80);
    let do_over = CardId(81);

    let ping_prog = Program::sorcery(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                op: LifeOp::Lose(ValueExpr::literal(RulesInteger::from(4))),
                bind_amount: None,
            }))],
        ),
    );
    let do_over_prog = Program::instant(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::None,
            vec![
                Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
                    ObjectQuery::Source,
                    ZoneDest::Exile {
                        face_down: false,
                        viewer: None,
                        link_to_source: false,
                        delayed_return: None,
                        link_group: None,
                    },
                ))),
                Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                    PlayerSelector::Resolving(ResolvingPlayer::ActivePlayer),
                    PlayerMutation::TurnFlow(TurnFlowOp::RestartTurn),
                ))),
            ],
        ),
    );

    let state = start_game(
        vocab,
        vec![
            SeedCard {
                card: ping_spell,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: ping_prog,
            },
            SeedCard {
                card: do_over,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: do_over_prog,
            },
        ],
        &[],
    );

    let state = cast_and_resolve_free_spell(state, ALICE, ping_spell);
    assert_eq!(
        state
            .execution()
            .life_total(ALICE)
            .cloned()
            .expect("alice life"),
        RulesInteger::from(16)
    );

    let state = cast_and_resolve_free_spell(state, ALICE, do_over);
    let do_over_obj = state
        .execution()
        .window()
        .cards()
        .current_identity(do_over)
        .expect("do-over");
    assert_eq!(
        state
            .execution()
            .window()
            .cards()
            .get(do_over_obj)
            .expect("do-over obj")
            .zone(),
        ObjectZone::Exile
    );
    assert_eq!(
        state
            .execution()
            .life_total(ALICE)
            .cloned()
            .expect("alice life"),
        RulesInteger::from(20),
        "RestartTurn must restore Alice's life to turn-start 20"
    );
    let ping_obj = state
        .execution()
        .window()
        .cards()
        .current_identity(ping_spell)
        .expect("ping spell");
    assert_eq!(
        state
            .execution()
            .window()
            .cards()
            .get(ping_obj)
            .expect("ping obj")
            .zone(),
        ObjectZone::Hand(ALICE),
        "RestartTurn must restore ping_spell back to Alice's hand"
    );
}

#[test]
fn runtime_zombified_combines_augment_with_host() {
    let vocab = test_vocab();
    let host = CardId(90);
    let augment = CardId(91);
    let spell = CardId(92);

    let mut aug_prog = Program::artifact(None, vec![]);
    aug_prog.printed_keywords.insert(KeywordAbility::Flying);
    aug_prog.triggered.push(TriggeredAbility {
        id: TriggeredAbilityId(0),
        condition: TriggerSpec::new(TriggerEvent::StepBegan {
            step: Step::Upkeep,
            player: TriggerPlayerScope::Relation(
                spellwake_engine::program::PlayerRelation::Controller,
            ),
        }),
        grouping: TriggerGrouping::EachOccurrence,
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                op: LifeOp::Gain(ValueExpr::literal(RulesInteger::from(1))),
                bind_amount: None,
            }))],
        ),
    });

    let mut host_prog = Program::artifact(None, vec![]);
    host_prog.card_types = BTreeSet::from([CardType::Enchantment]);

    let spell_prog = Program::sorcery(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::zone(QueryZone::Battlefield, ObjectFilter::artifact()),
                ObjectMutation::StateMarker(ObjectStateMarkerOp::CombineAugmentOntoHost {
                    host: Box::new(ObjectQuery::zone(
                        QueryZone::Battlefield,
                        ObjectFilter::enchantment(),
                    )),
                }),
            )))],
        ),
    );

    let state = start_game(
        vocab,
        vec![
            SeedCard {
                card: host,
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: host_prog,
            },
            SeedCard {
                card: augment,
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: aug_prog,
            },
            SeedCard {
                card: spell,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: spell_prog,
            },
        ],
        &[],
    );

    let state = cast_and_resolve_free_spell(state, ALICE, spell);
    let host_obj = state
        .execution()
        .window()
        .cards()
        .current_identity(host)
        .expect("host");
    let aug_obj = state
        .execution()
        .window()
        .cards()
        .current_identity(augment)
        .expect("augment");
    assert_eq!(
        state
            .execution()
            .window()
            .cards()
            .get(aug_obj)
            .expect("aug")
            .zone(),
        ObjectZone::Exile
    );
    let eval = state.execution().evaluated_characteristics().expect("eval");
    let view = eval.get(host_obj).expect("host view");
    assert!(view.is_combined, "host must be marked combined");
    assert!(
        view.has_keyword(KeywordAbility::Flying),
        "host must inherit augment's Flying keyword"
    );
    assert!(
        !view.granted_triggers.is_empty(),
        "host must inherit augment's triggered ability"
    );
}

#[test]
fn runtime_whammy_burn_shuffles_and_reveals_five_basic_lands() {
    let vocab = test_vocab();
    let spell = CardId(95);

    let spell_prog = Program::sorcery(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::None,
            vec![
                Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                    PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    PlayerMutation::ShuffleWhammyDeck,
                ))),
                Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                    PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    PlayerMutation::RevealNextWhammyCard {
                        stop_filter: Box::new(ObjectFilter::land()),
                    },
                ))),
            ],
        ),
    );

    let state = start_game(
        vocab,
        vec![SeedCard {
            card: spell,
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: spell_prog,
        }],
        &[],
    );

    let state = cast_and_resolve_free_spell(state, ALICE, spell);
    let outside_lands = state
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.owner() == ALICE && c.zone() == ObjectZone::OutsideTheGame(ALICE))
        .count();
    assert_eq!(
        outside_lands, 5,
        "whammy deck must materialize all 5 basic lands"
    );
}
