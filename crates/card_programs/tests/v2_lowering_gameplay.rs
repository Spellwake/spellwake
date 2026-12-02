//! Live `GameState` execution tests for Stage 4.0 `v2_lowering` waves.
//!
//! Each test compiles card rules strictly through `v2 -> v2_lowering -> Program`,
//! seeds a live `spellwake_engine::GameState`, executes casts/activations/triggers/decisions,
//! and asserts actual board, zone, life, mana, or stat outcomes.

use std::collections::BTreeMap;
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::compile_v2_with_reason;
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_contracts::names::NameRules;
use spellwake_engine::{
    combat::CombatRules,
    damage::DamageSourceId,
    effects::{
        CopyTargetChoice, DecisionReply, LibraryTopReply, OptionalEffectChoice,
        ResolutionPaymentReply, SeedCard,
    },
    game::{GameCommand, GameContext, GameId, GameInput, GameState, NativeCandidate, RuleFrame},
    mana::{CastResource, CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, GameObject, ObjectDestination, ObjectZone},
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

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members = vec![
        "Army".to_string(),
        "Assassin".to_string(),
        "Bear".to_string(),
        "Beast".to_string(),
        "Berserker".to_string(),
        "Bird".to_string(),
        "Cat".to_string(),
        "Angel".to_string(),
        "Army".to_string(),
        "Centaur".to_string(),
        "Cleric".to_string(),
        "Construct".to_string(),
        "Demon".to_string(),
        "Dragon".to_string(),
        "Druid".to_string(),
        "Elemental".to_string(),
        "Elf".to_string(),
        "Frog".to_string(),
        "Giant".to_string(),
        "Goblin".to_string(),
        "Golem".to_string(),
        "Lhurgoyf".to_string(),
        "Noble".to_string(),
        "Scout".to_string(),
        "Human".to_string(),
        "Insect".to_string(),
        "Knight".to_string(),
        "Kobold".to_string(),
        "Kor".to_string(),
        "Mercenary".to_string(),
        "Orc".to_string(),
        "Peasant".to_string(),
        "Pirate".to_string(),
        "Rat".to_string(),
        "Rogue".to_string(),
        "Shaman".to_string(),
        "Shapeshifter".to_string(),
        "Snake".to_string(),
        "Soldier".to_string(),
        "Spirit".to_string(),
        "Turtle".to_string(),
        "Warlock".to_string(),
        "Warrior".to_string(),
        "Weird".to_string(),
        "Eldrazi".to_string(),
        "Hellion".to_string(),
        "Illusion".to_string(),
        "Octopus".to_string(),
        "Processor".to_string(),
        "Sphinx".to_string(),
        "Vampire".to_string(),
        "Werewolf".to_string(),
        "Wizard".to_string(),
        "Wolf".to_string(),
        "Zombie".to_string(),
    ];
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("v2-lowering-gameplay-vocab".to_string(), [1u8; 32], members)
            .expect("test vocab"),
    )
}

fn try_compile_card(
    vocab: &CreatureTypeVocabulary,
    name: &str,
    type_line: &str,
    mana_cost: Option<&str>,
    pt: Option<(&str, &str)>,
    oracle_text: &str,
) -> Result<Program, spellwake_card_programs::v2_lowering::LoweringError> {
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
        }],
        legalities: BTreeMap::new(),
        eligible_formats: Vec::new(),
        required_by_base_formats: true,
        program_evidence: "v2-gameplay-test",
    };
    compile_v2_with_reason(&card, vocab)
}

fn compile_card(
    vocab: &CreatureTypeVocabulary,
    name: &str,
    type_line: &str,
    mana_cost: Option<&str>,
    pt: Option<(&str, &str)>,
    oracle_text: &str,
) -> Program {
    let program = try_compile_card(vocab, name, type_line, mana_cost, pt, oracle_text)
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
    start_game_with_padding(vocab, cards, mana, 8)
}

fn start_game_with_padding(
    vocab: Arc<CreatureTypeVocabulary>,
    cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
    library_padding: u64,
) -> GameState {
    start_game_at(vocab, cards, mana, library_padding, Step::PrecombatMain)
}

fn start_game_at(
    vocab: Arc<CreatureTypeVocabulary>,
    mut cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
    library_padding: u64,
    step: Step,
) -> GameState {
    for i in 0..library_padding {
        cards.push(SeedCard {
            card: CardId(1000 + i),
            owner: ALICE,
            destination: ObjectDestination::LibraryBottom,
            program: Program::artifact(None, vec![]),
        });
        cards.push(SeedCard {
            card: CardId(2000 + i),
            owner: BOB,
            destination: ObjectDestination::LibraryBottom,
            program: Program::artifact(None, vec![]),
        });
    }
    let battlefield_order = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "v2-lowering-gameplay".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "v2-lowering-gameplay-v1".into(),
        "v2-lowering-gameplay".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    GameState::initialize_scheduled(
        GameId(1),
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
        TurnStart { number: 1, step },
    )
    .expect("init game")
    .into_state()
}

fn object(game: &GameState, card: u64) -> &GameObject {
    let cards = game.execution().window().cards();
    cards
        .get(cards.current_identity(CardId(card)).expect("card id"))
        .expect("object")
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
            "expected priority, got {:?}, pending={:?}",
            game.execution().window().phase(),
            game.pending_decision()
        );
    };
    advance(game, holder, GameCommand::Pass).into_state()
}

fn resolve_top(game: &GameState) -> GameState {
    let g = pass(game);
    pass(&g)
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

fn life(game: &GameState, seat: SeatId) -> spellwake_contracts::RulesInteger {
    game.execution()
        .life_total(seat)
        .expect("life total")
        .clone()
}

fn first_activated_id(
    game: &GameState,
    card: u64,
) -> spellwake_engine::activated::ActivatedAbilityId {
    game.execution()
        .programs()
        .find(|&(c, _)| c == CardId(card))
        .expect("program")
        .1
        .activated
        .first()
        .expect("activated ability")
        .id
}

fn hand_count(game: &GameState, seat: SeatId) -> usize {
    game.execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Hand(seat))
        .count()
}

#[test]
fn wave1_self_antecedent_activated_sacrifice_deals_damage() {
    let vocab = test_vocab();
    let aeolipile = compile_card(
        &vocab,
        "Aeolipile",
        "Artifact",
        Some("{2}"),
        None,
        "{1}, {T}, Sacrifice this artifact: It deals 2 damage to any target.",
    );
    let game = start_game(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: aeolipile,
        }],
        &[(ALICE, ManaType::Colourless, 1)],
    );

    let act = advance(
        &game,
        ALICE,
        GameCommand::ActivateAbility {
            source: object(&game, 1).id(),
            ability: first_activated_id(&game, 1),
            target: TargetRef::Player(BOB),
            payment: pay_mana(&[(ManaType::Colourless, 1)]),
        },
    )
    .into_state();
    assert_eq!(object(&act, 1).zone(), ObjectZone::Graveyard(ALICE));

    let after = resolve_top(&act);
    assert_eq!(life(&after, BOB), 18.into());
}

#[test]
fn wave1_forward_target_branch_and_mixed_compound_subject() {
    let vocab = test_vocab();
    let branch_pump = compile_card(
        &vocab,
        "Goblin Boost",
        "Instant",
        Some("{R}"),
        None,
        "If you control a Goblin, target creature gets +3/+3 until end of turn. Otherwise, target creature gets +1/+1 until end of turn.",
    );
    let goblin = compile_card(
        &vocab,
        "Raging Goblin",
        "Creature \u{2014} Goblin",
        Some("{R}"),
        Some(("1", "1")),
        "Haste",
    );
    let compound_exile = compile_card(
        &vocab,
        "Mutual Banish",
        "Artifact",
        Some("{1}"),
        None,
        "{T}: Exile this artifact and target creature.",
    );
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Beast",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );

    let game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: branch_pump,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: goblin,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: compound_exile,
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear,
            },
        ],
        &[(ALICE, ManaType::Red, 1)],
    );

    let cast = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: Some(TargetRef::Object(object(&game, 4).id())),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let after_pump = resolve_top(&cast);
    let bear_pt = after_pump
        .execution()
        .current_characteristics(object(&after_pump, 4).id())
        .expect("chars")
        .expect("present")
        .power_toughness
        .expect("pt");
    assert_eq!(bear_pt.derived.power, 5.into());
    assert_eq!(bear_pt.derived.toughness, 5.into());

    let act = advance(
        &after_pump,
        ALICE,
        GameCommand::ActivateAbility {
            source: object(&after_pump, 3).id(),
            ability: first_activated_id(&after_pump, 3),
            target: TargetRef::Object(object(&after_pump, 4).id()),
            payment: None,
        },
    )
    .into_state();
    let after_exile = resolve_top(&act);
    assert_eq!(object(&after_exile, 3).zone(), ObjectZone::Exile);
    assert_eq!(object(&after_exile, 4).zone(), ObjectZone::Exile);
}

#[test]
fn wave1_delayed_end_step_tagged_anaphora_destroys_target() {
    let vocab = test_vocab();
    let doomed_pump = compile_card(
        &vocab,
        "Reckless Surge",
        "Instant",
        Some("{R}"),
        None,
        "Target creature gets +2/+0 until end of turn. Destroy it at the beginning of the next end step.",
    );
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Beast",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: doomed_pump,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear,
            },
        ],
        &[(ALICE, ManaType::Red, 1)],
    );

    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: Some(TargetRef::Object(object(&game, 2).id())),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(object(&game, 2).zone(), ObjectZone::Battlefield);
    let pt = game
        .execution()
        .current_characteristics(object(&game, 2).id())
        .unwrap()
        .unwrap()
        .power_toughness
        .unwrap();
    assert_eq!(pt.derived.power, 4.into());

    for _ in 0..30 {
        if object(&game, 2).zone() == ObjectZone::Graveyard(BOB) {
            break;
        }
        if let Some(pending) = game.pending_decision() {
            match pending.frame() {
                RuleFrame::Combat(_) => {
                    game = reply(&game, DecisionReply::DeclareAttackers(vec![]));
                }
                other => panic!("unexpected decision while advancing to end step: {other:?}"),
            }
        } else {
            game = pass(&game);
        }
    }
    assert_eq!(
        object(&game, 2).zone(),
        ObjectZone::Graveyard(BOB),
        "delayed end-step trigger should destroy the tagged creature"
    );
}

#[test]
fn wave2_unless_effect_and_choose_branch_target_hoisting_and_sacrifice_cast_cost() {
    let vocab = test_vocab();
    let tax_burn = compile_card(
        &vocab,
        "Taxing Bolt",
        "Sorcery",
        Some("{B}"),
        None,
        "Target opponent loses 4 life unless they pay {2}.",
    );
    let twiddle_tap = compile_card(
        &vocab,
        "Frost Twiddler",
        "Creature \u{2014} Human Wizard",
        Some("{U}"),
        Some(("1", "1")),
        "{U}: Tap or untap target creature.",
    );
    let sac_draw = compile_card(
        &vocab,
        "Blood Harvest",
        "Sorcery",
        Some("{1}{B}"),
        None,
        "As an additional cost to cast this spell, sacrifice a creature.\nDraw cards equal to the sacrificed creature's power.",
    );
    let fodder = compile_card(
        &vocab,
        "Big Beast",
        "Creature \u{2014} Beast",
        Some("{2}{G}"),
        Some(("3", "3")),
        "",
    );

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: tax_burn,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: twiddle_tap,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: sac_draw,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: fodder,
            },
        ],
        &[
            (ALICE, ManaType::Black, 2),
            (ALICE, ManaType::Blue, 1),
            (ALICE, ManaType::Colourless, 1),
        ],
    );

    // 1. UnlessEffect: Bob declines payment -> loses 4 life (20 -> 16).
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    if let Some(pending) = game.pending_decision() {
        assert_eq!(pending.chooser(), BOB);
        game = reply(
            &game,
            DecisionReply::ResolutionPayment(ResolutionPaymentReply::Decline),
        );
    }
    assert_eq!(life(&game, BOB), 16.into());

    // 2. ChooseBranch with hoisted target: tap Big Beast via option 0.
    assert_eq!(object(&game, 4).tapped(), Some(false));
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateAbility {
            source: object(&game, 2).id(),
            ability: first_activated_id(&game, 2),
            target: TargetRef::Object(object(&game, 4).id()),
            payment: pay_mana(&[(ManaType::Blue, 1)]),
        },
    )
    .into_state();
    game = resolve_top(&game);
    if let Some(pending) = game.pending_decision() {
        match pending.frame() {
            RuleFrame::PromptChoice(_) => {
                game = reply(
                    &game,
                    DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![0])),
                );
            }
            RuleFrame::OptionIndex(_) => {
                game = reply(&game, DecisionReply::OptionIndex(0));
            }
            other => panic!("unexpected twiddle decision: {other:?}"),
        }
    }
    assert_eq!(
        object(&game, 4).tapped(),
        Some(true),
        "branch 0 should tap Big Beast via hoisted shared target"
    );

    // 3. Spell with additional sacrifice cost: sacrifice 3/3 Big Beast -> draw 3 cards.
    let hand_before = hand_count(&game, ALICE);
    let fodder_id = object(&game, 4).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 3).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1), (ManaType::Colourless, 1)]),
                objects: vec![CastResource::SacrificeForSpell(fodder_id)],
                ..Default::default()
            },
        },
    )
    .into_state();
    assert_eq!(object(&game, 4).zone(), ObjectZone::Graveyard(ALICE));
    game = resolve_top(&game);
    let hand_after = hand_count(&game, ALICE);
    assert_eq!(hand_after, hand_before + 2);
}

#[test]
fn wave2_redirect_next_damage_and_spell_cast_copy_retarget() {
    let vocab = test_vocab();
    let en_kor = compile_card(
        &vocab,
        "Shield Bearer",
        "Creature \u{2014} Human Knight",
        Some("{W}{W}"),
        Some(("2", "2")),
        "{0}: The next 1 damage that would be dealt to this creature this turn is dealt to target creature you control instead.",
    );
    let ally = compile_card(
        &vocab,
        "Tough Ally",
        "Creature \u{2014} Human Soldier",
        Some("{1}{W}"),
        Some(("1", "4")),
        "",
    );
    let ping = compile_card(
        &vocab,
        "Spark Ping",
        "Instant",
        Some("{R}"),
        None,
        "Spark Ping deals 2 damage to any target.",
    );
    let copier = compile_card(
        &vocab,
        "Spell Echo",
        "Creature \u{2014} Human Wizard",
        Some("{2}{U}"),
        Some(("2", "2")),
        "Whenever you cast an instant or sorcery spell, you may copy it. You may choose new targets for the copy.",
    );

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: en_kor,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: ally,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: ping,
            },
        ],
        &[(ALICE, ManaType::Red, 1)],
    );

    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateAbility {
            source: object(&game, 1).id(),
            ability: first_activated_id(&game, 1),
            target: TargetRef::Object(object(&game, 2).id()),
            payment: None,
        },
    )
    .into_state();
    game = resolve_top(&game);

    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 3).id(),
            target: Some(TargetRef::Object(object(&game, 1).id())),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(object(&game, 1).zone(), ObjectZone::Battlefield);
    assert_eq!(
        game.execution()
            .battlefield_marked_damage(object(&game, 1).id()),
        Some(1.into())
    );
    assert_eq!(
        game.execution()
            .battlefield_marked_damage(object(&game, 2).id()),
        Some(1.into())
    );

    // SpellCast copy + retarget fusion: casting a 2-damage spell at Bob deals 4 total.
    let ping2 = compile_card(
        &vocab,
        "Spark Ping",
        "Instant",
        Some("{R}"),
        None,
        "Spark Ping deals 2 damage to any target.",
    );
    let mut game2 = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: copier,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: ping2,
            },
        ],
        &[(ALICE, ManaType::Red, 1)],
    );
    game2 = advance(
        &game2,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game2, 2).id(),
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    for _ in 0..20 {
        if let Some(pending) = game2.pending_decision() {
            match pending.frame() {
                RuleFrame::OptionalEffect(_) => {
                    game2 = reply(
                        &game2,
                        DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
                    );
                }
                RuleFrame::CopyTargets(_) => {
                    game2 = reply(&game2, DecisionReply::CopyTargets(CopyTargetChoice::Retain));
                }
                other => panic!("unexpected copy decision: {other:?}"),
            }
        } else if game2.execution().window().entries().is_empty() {
            break;
        } else {
            game2 = pass(&game2);
        }
    }
    assert_eq!(
        life(&game2, BOB),
        16.into(),
        "original 2 damage + copied 2 damage should leave Bob at 16 life"
    );
}

#[test]
fn wave3_fabled_passage_search_last_moved_untaps_land() {
    let vocab = test_vocab();
    let fabled_passage = compile_card(
        &vocab,
        "Fabled Passage",
        "Land",
        None,
        None,
        "{T}, Sacrifice this land: Search your library for a basic land card, put it onto the battlefield tapped, then shuffle. Then if you control four or more lands, untap that land.",
    );
    let plains = compile_card(
        &vocab,
        "Plains",
        "Basic Land \u{2014} Plains",
        None,
        None,
        "",
    );
    let mountain = compile_card(
        &vocab,
        "Mountain",
        "Basic Land \u{2014} Mountain",
        None,
        None,
        "",
    );

    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: fabled_passage,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: plains.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: plains.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: plains,
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: mountain,
            },
        ],
        &[],
        1,
    );

    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: object(&game, 1).id(),
            ability: first_activated_id(&game, 1),
            payment: None,
        },
    )
    .into_state();
    assert_eq!(object(&game, 1).zone(), ObjectZone::Graveyard(ALICE));

    game = resolve_top(&game);
    let mountain_lib_id = object(&game, 5).id();
    let pending = game.pending_decision().expect("expected library search");
    assert!(matches!(pending.frame(), RuleFrame::LibraryTop(_)));
    game = reply(
        &game,
        DecisionReply::LibraryTop(LibraryTopReply::Search {
            selected: Some(mountain_lib_id),
        }),
    );

    assert_eq!(
        object(&game, 5).zone(),
        ObjectZone::Battlefield,
        "searched basic land should enter battlefield"
    );
    assert_eq!(
        object(&game, 5).tapped(),
        Some(false),
        "with 4 lands on battlefield, ObjectQuery::LastMoved should untap the fetched land"
    );
}

#[test]
fn wave3_converge_player_hexproof_adapt_and_support() {
    let vocab = test_vocab();
    let converge_draw = compile_card(
        &vocab,
        "Painful Truths",
        "Sorcery",
        Some("{2}{B}"),
        None,
        "Converge \u{2014} You draw X cards and you lose X life, where X is the number of colors of mana spent to cast this spell.",
    );
    let hexproof_spell = compile_card(
        &vocab,
        "Aegis Ward",
        "Instant",
        Some("{W}"),
        None,
        "You gain 2 life. You gain hexproof until end of turn.",
    );
    let adapter = compile_card(
        &vocab,
        "Simic Ooze",
        "Creature \u{2014} Beast",
        Some("{1}{G}"),
        Some(("2", "2")),
        "{1}{G}: Adapt 2.",
    );
    let supporter = compile_card(
        &vocab,
        "Rally Support",
        "Sorcery",
        Some("{1}{W}"),
        None,
        "Support 2.",
    );
    let ally = compile_card(
        &vocab,
        "Field Ally",
        "Creature \u{2014} Soldier",
        Some("{W}"),
        Some(("1", "1")),
        "",
    );
    let bolt = compile_card(
        &vocab,
        "Spark Ping",
        "Instant",
        Some("{R}"),
        None,
        "Spark Ping deals 2 damage to any target.",
    );

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: converge_draw,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: hexproof_spell,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: adapter,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: supporter,
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: ally,
            },
            SeedCard {
                card: CardId(6),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: bolt,
            },
        ],
        &[
            (ALICE, ManaType::White, 3),
            (ALICE, ManaType::Blue, 1),
            (ALICE, ManaType::Black, 1),
            (ALICE, ManaType::Green, 2),
            (ALICE, ManaType::Colourless, 3),
            (BOB, ManaType::Red, 1),
        ],
    );

    // 1. Converge with 3 colors ({W}{U}{B}): draw 3 cards, lose 3 life (20 -> 17).
    let hand_before = hand_count(&game, ALICE);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[
                    (ManaType::White, 1),
                    (ManaType::Blue, 1),
                    (ManaType::Black, 1),
                ]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(life(&game, ALICE), 17.into());
    assert_eq!(hand_count(&game, ALICE), hand_before + 2);

    // 2. PlayerGrantKeyword (hexproof): Alice gains 2 life (17 -> 19) and Bob cannot target Alice.
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 2).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(life(&game, ALICE), 19.into());
    let bob_prio = pass(&game);
    let illegal_bolt = bob_prio.advance(GameInput {
        basis: bob_prio.basis().clone(),
        actor: BOB,
        command: GameCommand::CastWithResources {
            spell: object(&bob_prio, 6).id(),
            target: Some(TargetRef::Player(ALICE)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    });
    assert!(
        illegal_bolt.is_err(),
        "Bob must not be able to target Alice while Alice has hexproof"
    );

    // 3. Adapt 2: first activation adds two +1/+1 counters (2/2 -> 4/4); second activation adds 0.
    for _ in 0..2 {
        game = advance(
            &game,
            ALICE,
            GameCommand::ActivateUntargetedAbility {
                source: object(&game, 3).id(),
                ability: first_activated_id(&game, 3),
                payment: pay_mana(&[(ManaType::Green, 1), (ManaType::Colourless, 1)]),
            },
        )
        .into_state();
        game = resolve_top(&game);
    }
    let ooze_pt = game
        .execution()
        .current_characteristics(object(&game, 3).id())
        .unwrap()
        .unwrap()
        .power_toughness
        .unwrap();
    assert_eq!(ooze_pt.derived.power, 4.into());
    assert_eq!(ooze_pt.derived.toughness, 4.into());

    // 4. Support 2: puts one +1/+1 counter on each of two target creatures (4/4 -> 5/5, 1/1 -> 2/2).
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 4).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1), (ManaType::Colourless, 1)]),
                permanent_targets: vec![
                    TargetRef::Object(object(&game, 3).id()),
                    TargetRef::Object(object(&game, 5).id()),
                ],
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    let ooze_pt2 = game
        .execution()
        .current_characteristics(object(&game, 3).id())
        .unwrap()
        .unwrap()
        .power_toughness
        .unwrap();
    let ally_pt = game
        .execution()
        .current_characteristics(object(&game, 5).id())
        .unwrap()
        .unwrap()
        .power_toughness
        .unwrap();
    assert_eq!(ooze_pt2.derived.power, 5.into());
    assert_eq!(ally_pt.derived.power, 2.into());
}

#[test]
fn wave3_conditional_alt_cost_and_chosen_source_damage_prevention() {
    let vocab = test_vocab();
    let snuff_out = compile_card(
        &vocab,
        "Snuff Out",
        "Instant",
        Some("{3}{B}"),
        None,
        "If you control a Swamp, you may pay 4 life rather than pay this spell's mana cost.\nDestroy target nonblack creature. It can't be regenerated.",
    );
    let swamp = compile_card(&vocab, "Swamp", "Basic Land \u{2014} Swamp", None, None, "");
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Beast",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let pentagram = compile_card(
        &vocab,
        "Pentagram of the Ages",
        "Artifact",
        Some("{4}"),
        None,
        "{4}, {T}: Prevent all damage that would be dealt to you this turn by a source of your choice.",
    );
    let pinger = compile_card(
        &vocab,
        "Goblin Pinger",
        "Creature \u{2014} Goblin",
        Some("{R}"),
        Some(("1", "1")),
        "Haste\n{T}: This creature deals 3 damage to any target.",
    );

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: snuff_out,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: swamp,
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: pentagram,
            },
            SeedCard {
                card: CardId(5),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: pinger,
            },
        ],
        &[(ALICE, ManaType::Colourless, 4)],
    );

    // 1. Cast Snuff Out for 0 mana + 4 life via conditional alternative cost.
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: Some(TargetRef::Object(object(&game, 3).id())),
            payment: CastingPayment {
                use_alternative: true,
                ..Default::default()
            },
        },
    )
    .into_state();
    assert_eq!(life(&game, ALICE), 16.into());
    game = resolve_top(&game);
    assert_eq!(object(&game, 3).zone(), ObjectZone::Graveyard(BOB));

    // 2. Activate Pentagram of the Ages, choosing Bob's Goblin Pinger as the prevented source.
    let pinger_id = object(&game, 5).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: object(&game, 4).id(),
            ability: first_activated_id(&game, 4),
            payment: pay_mana(&[(ManaType::Colourless, 4)]),
        },
    )
    .into_state();
    game = resolve_top(&game);
    let pending = game
        .pending_decision()
        .expect("expected damage source choice");
    assert!(matches!(pending.frame(), RuleFrame::DamageSourceChoice(_)));
    game = reply(
        &game,
        DecisionReply::ChooseDamageSource(DamageSourceId::Object(pinger_id)),
    );

    // Bob activates Goblin Pinger targeting Alice -> all 3 damage prevented (Alice stays at 16).
    game = pass(&game);
    game = advance(
        &game,
        BOB,
        GameCommand::ActivateAbility {
            source: object(&game, 5).id(),
            ability: first_activated_id(&game, 5),
            target: TargetRef::Player(ALICE),
            payment: None,
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        life(&game, ALICE),
        16.into(),
        "chosen-source turn prevention should prevent all 3 damage from Goblin Pinger"
    );
}

#[test]
fn wave4_they_gain_keywords_and_pillar_exile_if_dies_and_scent_reveal() {
    let vocab = test_vocab();
    let haste_tokens = compile_card(
        &vocab,
        "Hasty Reinforcements",
        "Sorcery",
        Some("{1}{R}"),
        None,
        "Create two 1/1 white Soldier creature tokens. They gain haste until end of turn.",
    );
    let pillar = compile_card(
        &vocab,
        "Pillar of Flame",
        "Sorcery",
        Some("{R}"),
        None,
        "Pillar of Flame deals 2 damage to any target. If a creature dealt damage this way would die this turn, exile it instead.",
    );
    let scent = compile_card(
        &vocab,
        "Scent of Jasmine",
        "Instant",
        Some("{W}"),
        None,
        "Reveal any number of white cards in your hand. You gain 2 life for each card revealed this way.",
    );
    let white_card_a = compile_card(
        &vocab,
        "Savannah Lions",
        "Creature \u{2014} Soldier",
        Some("{W}"),
        Some(("2", "1")),
        "",
    );
    let white_card_b = compile_card(
        &vocab,
        "Squire",
        "Creature \u{2014} Human Soldier",
        Some("{1}{W}"),
        Some(("1", "2")),
        "",
    );
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Beast",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: haste_tokens,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: pillar,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: scent,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: white_card_a,
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: white_card_b,
            },
            SeedCard {
                card: CardId(6),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear,
            },
        ],
        &[
            (ALICE, ManaType::Red, 2),
            (ALICE, ManaType::White, 1),
            (ALICE, ManaType::Colourless, 1),
        ],
    );

    // 1. Create two tokens with "They gain haste until end of turn" -> both tokens have Haste.
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    if let Some(pending) = game.pending_decision()
        && let RuleFrame::TimestampOrder(order) = pending.frame()
    {
        let members = order.members().iter().map(|m| m.member).collect();
        game = reply(&game, DecisionReply::TimestampOrder(members));
    }
    let tokens: Vec<_> = game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Battlefield && o.is_token())
        .map(|o| o.id())
        .collect();
    assert_eq!(tokens.len(), 2, "should have created two Soldier tokens");
    for tok_id in tokens {
        let chars = game
            .execution()
            .current_characteristics(tok_id)
            .unwrap()
            .unwrap();
        assert!(
            chars
                .keywords
                .contains(&spellwake_engine::characteristics::KeywordAbility::Haste),
            "tokens created before 'They gain haste' should gain Haste"
        );
    }

    // 2. Pillar of Flame deals 2 damage to Bob's 2/2 Bear -> exiled instead of graveyard!
    let bear_id = object(&game, 6).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 2).id(),
            target: Some(TargetRef::Object(bear_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 6).zone(),
        ObjectZone::Exile,
        "Pillar of Flame should exile a creature dealt lethal damage this way"
    );

    // 3. Scent of Jasmine reveals 2 white cards from Alice's hand -> Alice gains 4 life (20 -> 24).
    let w1 = object(&game, 4).id();
    let w2 = object(&game, 5).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 3).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    let pending = game
        .pending_decision()
        .expect("expected prompt to choose white cards to reveal");
    assert!(matches!(pending.frame(), RuleFrame::PromptChoice(_)));
    game = reply(
        &game,
        DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![w1, w2])),
    );
    assert_eq!(
        life(&game, ALICE),
        24.into(),
        "revealing 2 white cards with Scent of Jasmine should gain 4 life"
    );
}

#[test]
fn wave4_kodamas_reach_split_search_and_scaled_energy_cost_and_restricted_mana() {
    let vocab = test_vocab();
    let kodama = compile_card(
        &vocab,
        "Kodama's Reach",
        "Sorcery \u{2014} Arcane",
        Some("{2}{G}"),
        None,
        "Search your library for up to two basic land cards, reveal those cards, put one onto the battlefield tapped and the other into your hand, then shuffle.",
    );
    let forest = compile_card(
        &vocab,
        "Forest",
        "Basic Land \u{2014} Forest",
        None,
        None,
        "{T}: Add {G}.",
    );
    let plains = compile_card(
        &vocab,
        "Plains",
        "Basic Land \u{2014} Plains",
        None,
        None,
        "",
    );
    let energy_spell = compile_card(
        &vocab,
        "Aether Surge",
        "Sorcery",
        Some("{U}"),
        None,
        "You get {E}{E}{E}{E}{E}{E}.",
    );
    let energy_engine = compile_card(
        &vocab,
        "Aether Reservoir",
        "Artifact",
        Some("{3}"),
        None,
        "{T}, Pay six {E}: Draw a card.",
    );
    let untaidake = compile_card(
        &vocab,
        "Untaidake, the Cloud Keeper",
        "Legendary Land",
        None,
        None,
        "Untaidake enters tapped.\n{T}, Pay 2 life: Add {C}{C}. Spend this mana only to cast legendary spells.",
    );

    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: kodama,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: forest,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: plains,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: energy_spell,
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: energy_engine,
            },
            SeedCard {
                card: CardId(6),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: untaidake,
            },
        ],
        &[
            (ALICE, ManaType::Green, 1),
            (ALICE, ManaType::Blue, 1),
            (ALICE, ManaType::Colourless, 2),
        ],
        1,
    );

    // 1. Kodama's Reach searches 2 basic lands: Forest to battlefield tapped, Plains to hand.
    let forest_id = object(&game, 2).id();
    let plains_id = object(&game, 3).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1), (ManaType::Colourless, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    let pending = game.pending_decision().expect("expected library search");
    assert!(matches!(pending.frame(), RuleFrame::LibraryTop(_)));
    game = reply(
        &game,
        DecisionReply::LibraryTop(LibraryTopReply::SearchSplit {
            battlefield: Some(forest_id),
            hand: Some(plains_id),
        }),
    );
    assert_eq!(
        object(&game, 2).zone(),
        ObjectZone::Battlefield,
        "Forest should enter the battlefield"
    );
    assert_eq!(
        object(&game, 2).tapped(),
        Some(true),
        "Forest should enter tapped from Kodama's Reach"
    );
    assert_eq!(
        object(&game, 3).zone(),
        ObjectZone::Hand(ALICE),
        "Plains should go to hand from Kodama's Reach"
    );

    // 2. Gain 6 energy then activate `{T}, Pay six {E}: Draw two cards`.
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 4).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    let hand_before_draw = hand_count(&game, ALICE);
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: object(&game, 5).id(),
            ability: first_activated_id(&game, 5),
            payment: None,
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert!(
        hand_count(&game, ALICE) > hand_before_draw,
        "Pay six {{E}} activated ability should draw cards"
    );

    // 3. Activate Untaidake (`{T}, Pay 2 life: Add {C}{C}` restricted to legendary spells)
    //    as a CR 605.1a mana ability (resolves immediately without using the stack).
    let life_before = life(&game, ALICE);
    let untaidake_id = object(&game, 6).id();
    let untaidake_mana = game
        .execution()
        .current_characteristics(untaidake_id)
        .expect("eval")
        .expect("view")
        .mana_abilities()
        .into_iter()
        .next()
        .expect("Untaidake exposes a CR 605.1a mana ability");
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateMana {
            source: untaidake_id,
            ability: untaidake_mana,
        },
    )
    .into_state();
    assert_eq!(
        life(&game, ALICE),
        life_before.minus(&2.into()),
        "Untaidake should pay 2 life on activation"
    );
    assert!(
        !game.execution().restricted_mana().is_empty(),
        "Untaidake should add restricted colorless mana for legendary spells"
    );
}

#[test]
fn wave5_spell_targeting_object_repartee_and_intervene() {
    let vocab = test_vocab();
    let scornmage = compile_card(
        &vocab,
        "Lecturing Scornmage",
        "Creature \u{2014} Human Wizard",
        Some("{1}{B}"),
        Some(("2", "2")),
        "Whenever you cast an instant or sorcery spell that targets a creature, put a +1/+1 counter on this creature.",
    );
    let bolt = compile_card(
        &vocab,
        "Lightning Bolt",
        "Instant",
        Some("{R}"),
        None,
        "Lightning Bolt deals 3 damage to any target.",
    );
    let intervene = compile_card(
        &vocab,
        "Intervene",
        "Instant",
        Some("{U}"),
        None,
        "Counter target spell that targets a creature.",
    );
    let bear = compile_card(
        &vocab,
        "Sturdy Beast",
        "Creature \u{2014} Beast",
        Some("{2}{G}"),
        Some(("3", "3")),
        "",
    );

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: scornmage,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bolt.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bolt,
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: intervene,
            },
            SeedCard {
                card: CardId(5),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear,
            },
        ],
        &[(ALICE, ManaType::Red, 2), (BOB, ManaType::Blue, 1)],
    );

    // 1. Cast Lightning Bolt targeting Bob (a player):
    //    - Repartee must NOT trigger (Scornmage stays 2/2).
    //    - Intervene must NOT be able to target Bolt on the stack.
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 2).id(),
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    assert_eq!(
        game.execution().window().entries().len(),
        1,
        "spell targeting a player must not trigger Repartee"
    );
    let bolt1_entry = game.execution().window().entries()[0].id();
    let bob_prio = pass(&game);
    let illegal_intervene = bob_prio.advance(GameInput {
        basis: bob_prio.basis().clone(),
        actor: BOB,
        command: GameCommand::CastWithResources {
            spell: object(&bob_prio, 4).id(),
            target: Some(TargetRef::Stack(bolt1_entry)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    });
    assert!(
        illegal_intervene.is_err(),
        "Intervene must reject a spell that only targets a player"
    );
    game = resolve_top(&game);
    assert_eq!(life(&game, BOB), 17.into());
    let scornmage_pt = game
        .execution()
        .current_characteristics(object(&game, 1).id())
        .unwrap()
        .unwrap()
        .power_toughness
        .unwrap();
    assert_eq!(scornmage_pt.derived.power, 2.into());

    // 2. Cast Lightning Bolt targeting Bob's 3/3 Beast:
    //    - Repartee DOES trigger on top of Bolt (stack len == 2).
    //    - Bob casts Intervene targeting Bolt -> Bolt is countered and Beast survives.
    //    - Repartee resolves -> Scornmage grows from 2/2 to 3/3.
    let bear_id = object(&game, 5).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 3).id(),
            target: Some(TargetRef::Object(bear_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    assert_eq!(
        game.execution().window().entries().len(),
        2,
        "spell targeting a creature must trigger Repartee"
    );
    let bolt2_entry = game.execution().window().entries()[0].id();
    // Pass Alice's priority so Bob can respond with Intervene targeting Bolt.
    game = pass(&game);
    game = advance(
        &game,
        BOB,
        GameCommand::CastWithResources {
            spell: object(&game, 4).id(),
            target: Some(TargetRef::Stack(bolt2_entry)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    // Resolve Intervene (counters Bolt), then Repartee (+1/+1 counter on Scornmage).
    game = resolve_top(&game);
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 3).zone(),
        ObjectZone::Graveyard(ALICE),
        "Intervene should counter Lightning Bolt targeting a creature"
    );
    assert_eq!(
        object(&game, 5).zone(),
        ObjectZone::Battlefield,
        "Bob's Beast should survive after Bolt is countered"
    );
    let scornmage_pt2 = game
        .execution()
        .current_characteristics(object(&game, 1).id())
        .unwrap()
        .unwrap()
        .power_toughness
        .unwrap();
    assert_eq!(
        scornmage_pt2.derived.power,
        3.into(),
        "Repartee should put a +1/+1 counter on Lecturing Scornmage"
    );
}

#[test]
fn wave5_shares_creature_type_trigger_attached_to_source_and_both_directions_prevention() {
    let vocab = test_vocab();
    let mana_echoes = compile_card(
        &vocab,
        "Mana Echoes",
        "Enchantment",
        Some("{2}{R}{R}"),
        None,
        "Whenever a creature enters, you may add an amount of {C} equal to the number of creatures you control that share a creature type with it.",
    );
    let goblin1 = compile_card(
        &vocab,
        "Goblin Scout",
        "Creature \u{2014} Goblin",
        Some("{R}"),
        Some(("1", "1")),
        "",
    );
    let goblin2 = compile_card(
        &vocab,
        "Goblin Recruit",
        "Creature \u{2014} Goblin",
        Some("{R}"),
        Some(("1", "1")),
        "",
    );
    let elf = compile_card(
        &vocab,
        "Forest Elf",
        "Creature \u{2014} Elf",
        Some("{G}"),
        Some(("1", "1")),
        "",
    );
    let arms_master = compile_card(
        &vocab,
        "Arms Master",
        "Creature \u{2014} Human Soldier",
        Some("{2}{W}"),
        Some(("2", "2")),
        "Haste\n{T}: Create a 1/1 white Soldier creature token for each Equipment attached to this creature.",
    );
    let short_sword = compile_card(
        &vocab,
        "Test Blade",
        "Artifact \u{2014} Equipment",
        Some("{1}"),
        None,
        "Equipped creature gets +1/+1.\nEquip {1}",
    );
    let chariot = compile_card(
        &vocab,
        "Soratami Cloud Chariot",
        "Artifact",
        Some("{5}"),
        None,
        "{2}: Target creature you control gains flying until end of turn.\n{2}: Prevent all combat damage that would be dealt to and dealt by target creature you control this turn.",
    );

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: mana_echoes,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: goblin1,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: elf,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: goblin2,
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: arms_master,
            },
            SeedCard {
                card: CardId(6),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: short_sword,
            },
            SeedCard {
                card: CardId(7),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: chariot,
            },
        ],
        &[(ALICE, ManaType::Red, 1), (ALICE, ManaType::Colourless, 3)],
    );

    // 1. Cast second Goblin: Mana Echoes triggers; accepting adds 2 {C} (two Goblins, not the Elf).
    let colorless_before = game.execution().mana(ALICE, ManaType::Colourless);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 4).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    // Resolve Goblin Recruit (triggers Mana Echoes).
    game = resolve_top(&game);
    // Resolve Mana Echoes trigger and accept optional mana addition.
    game = resolve_top(&game);
    if let Some(pending) = game.pending_decision() {
        assert!(matches!(pending.frame(), RuleFrame::OptionalEffect(_)));
        game = reply(
            &game,
            DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
        );
    }
    let colorless_after = game.execution().mana(ALICE, ManaType::Colourless);
    assert_eq!(
        colorless_after,
        colorless_before.plus(&2.into()),
        "Mana Echoes should add exactly 2 {{C}} for the 2 Goblins (excluding the Elf)"
    );

    // 2. Equip Test Blade to Arms Master, then activate `{T}: Create a 1/1 Soldier for each Equipment attached to this creature`.
    let bf_before_equip = game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Battlefield)
        .count();
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateAbility {
            source: object(&game, 6).id(),
            ability: first_activated_id(&game, 6),
            target: TargetRef::Object(object(&game, 5).id()),
            payment: pay_mana(&[(ManaType::Colourless, 1)]),
        },
    )
    .into_state();
    game = resolve_top(&game);
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: object(&game, 5).id(),
            ability: first_activated_id(&game, 5),
            payment: None,
        },
    )
    .into_state();
    game = resolve_top(&game);
    let bf_after_equip = game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Battlefield)
        .count();
    assert_eq!(
        bf_after_equip,
        bf_before_equip + 1,
        "ATTACHED_TO_SOURCE should count the 1 attached Equipment and create 1 Soldier token"
    );
    // Soldier token entering also triggers Mana Echoes; resolve and decline it to clear the stack.
    game = resolve_top(&game);
    if let Some(pending) = game.pending_decision() {
        assert!(matches!(pending.frame(), RuleFrame::OptionalEffect(_)));
        game = reply(
            &game,
            DecisionReply::OptionalEffect(OptionalEffectChoice::Decline),
        );
    }

    // 3. Activate Soratami Cloud Chariot's second ability (both_directions combat damage prevention).
    let chariot_prev_ability = game
        .execution()
        .programs()
        .find_map(|(cid, prog)| (cid == CardId(7)).then(|| prog.activated[1].id))
        .expect("chariot program");
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateAbility {
            source: object(&game, 7).id(),
            ability: chariot_prev_ability,
            target: TargetRef::Object(object(&game, 2).id()),
            payment: pay_mana(&[(ManaType::Colourless, 2)]),
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert!(
        game.execution().window().entries().is_empty(),
        "Soratami Cloud Chariot both_directions damage prevention should resolve cleanly"
    );
}

#[test]
fn wave6_sleight_of_hand_wave_goodbye_and_sun_droplet() {
    let vocab = test_vocab();
    let sleight = compile_card(
        &vocab,
        "Sleight of Hand",
        "Sorcery",
        Some("{U}"),
        None,
        "Look at the top two cards of your library. Put one of them into your hand and the other on the bottom of your library.",
    );
    let wave_goodbye = compile_card(
        &vocab,
        "Wave Goodbye",
        "Sorcery",
        Some("{2}{U}{U}"),
        None,
        "Return each creature without a +1/+1 counter on it to its owner's hand.",
    );
    let sun_droplet = compile_card(
        &vocab,
        "Sun Droplet",
        "Artifact",
        Some("{2}"),
        None,
        "Whenever you're dealt damage, put that many charge counters on this artifact.",
    );
    let bear_plain = compile_card(
        &vocab,
        "Plain Beast",
        "Creature \u{2014} Beast",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let bear_counter = compile_card(
        &vocab,
        "Countered Beast",
        "Creature \u{2014} Beast",
        Some("{1}{G}"),
        Some(("2", "2")),
        "This creature enters with a +1/+1 counter on it.",
    );
    let bolt = compile_card(
        &vocab,
        "Lightning Bolt",
        "Instant",
        Some("{R}"),
        None,
        "Lightning Bolt deals 3 damage to any target.",
    );

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: sleight,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: bear_plain.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: bear_plain.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: wave_goodbye,
            },
            SeedCard {
                card: CardId(5),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear_plain,
            },
            SeedCard {
                card: CardId(6),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bear_counter,
            },
            SeedCard {
                card: CardId(7),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: sun_droplet,
            },
            SeedCard {
                card: CardId(8),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: bolt,
            },
        ],
        &[
            (ALICE, ManaType::Blue, 3),
            (ALICE, ManaType::Green, 1),
            (ALICE, ManaType::Colourless, 3),
            (BOB, ManaType::Red, 1),
        ],
    );

    // 1. Sleight of Hand: look at top 2 (CardId(3), CardId(2)), choose CardId(3) for hand, CardId(2) goes to bottom.
    let card3_id = object(&game, 3).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    let pending = game
        .pending_decision()
        .expect("expected Sleight of Hand object choice");
    assert!(matches!(pending.frame(), RuleFrame::PromptChoice(_)));
    game = reply(
        &game,
        DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![card3_id])),
    );
    assert_eq!(
        object(&game, 3).zone(),
        ObjectZone::Hand(ALICE),
        "chosen card from Sleight of Hand must enter hand"
    );
    assert_eq!(
        object(&game, 2).zone(),
        ObjectZone::Library(ALICE),
        "OtherPile card from Sleight of Hand must remain in library (bottom)"
    );

    // 2. Cast Countered Beast (enters with a +1/+1 counter), then Wave Goodbye:
    //    Plain Beast (CardId(5), no counters) bounces to Bob's hand; Countered Beast (CardId(6)) stays on battlefield!
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 6).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(object(&game, 6).zone(), ObjectZone::Battlefield);

    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 4).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 2), (ManaType::Colourless, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 5).zone(),
        ObjectZone::Hand(BOB),
        "Wave Goodbye must return creature without a +1/+1 counter to owner's hand"
    );
    assert_eq!(
        object(&game, 6).zone(),
        ObjectZone::Battlefield,
        "Wave Goodbye must leave creature with a +1/+1 counter on the battlefield"
    );

    // 3. Bob bolts Alice for 3 -> Sun Droplet triggers on DealtDamage(Player(You)) and gets 3 charge counters.
    game = pass(&game);
    game = advance(
        &game,
        BOB,
        GameCommand::CastWithResources {
            spell: object(&game, 8).id(),
            target: Some(TargetRef::Player(ALICE)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    // Resolve Lightning Bolt (triggers Sun Droplet), then resolve Sun Droplet trigger.
    game = resolve_top(&game);
    assert_eq!(life(&game, ALICE), 17.into());
    assert_eq!(
        game.execution().window().entries().len(),
        1,
        "Sun Droplet should trigger when its controller is dealt damage"
    );
    game = resolve_top(&game);
    let charge_count = game
        .execution()
        .current_characteristics(object(&game, 7).id())
        .unwrap()
        .unwrap()
        .charge_counters
        .clone();
    assert_eq!(
        charge_count,
        3.into(),
        "Sun Droplet should gain 3 charge counters when controller is dealt 3 damage"
    );
}

#[test]
fn wave6_untap_lock_duration_and_colossus_library_replacement_and_cant_attack_unless() {
    let vocab = test_vocab();
    let frost_keeper = compile_card(
        &vocab,
        "Frost Keeper",
        "Creature \u{2014} Wizard",
        Some("{1}{U}"),
        Some(("2", "2")),
        "When this creature enters, tap target creature an opponent controls. That creature doesn't untap during its controller's untap step for as long as you control this creature.",
    );
    let shuffler = compile_card(
        &vocab,
        "Iron Colossus",
        "Artifact Creature \u{2014} Warrior",
        Some("{6}"),
        Some(("6", "6")),
        "If Iron Colossus would be put into a graveyard from anywhere, reveal Iron Colossus and shuffle it into its owner's library instead.",
    );
    let murder = compile_card(
        &vocab,
        "Doom Blade Test",
        "Instant",
        Some("{1}{B}"),
        None,
        "Destroy target creature.",
    );
    let castaway = compile_card(
        &vocab,
        "Desperate Castaways",
        "Creature \u{2014} Human Soldier",
        Some("{1}{B}"),
        Some(("2", "3")),
        "This creature can't attack unless you control an artifact.",
    );
    let bear = compile_card(
        &vocab,
        "Target Bear",
        "Creature \u{2014} Beast",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );

    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: frost_keeper,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: shuffler,
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: murder,
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: castaway,
            },
        ],
        &[
            (ALICE, ManaType::Blue, 1),
            (ALICE, ManaType::Colourless, 1),
            (BOB, ManaType::Black, 1),
            (BOB, ManaType::Colourless, 1),
        ],
        0,
    );

    // 1. While Alice controls Iron Colossus (an artifact), Desperate Castaways does NOT have CannotAttack.
    let castaway_chars_with_art = game
        .execution()
        .current_characteristics(object(&game, 5).id())
        .unwrap()
        .unwrap();
    assert!(
        !castaway_chars_with_art
            .blocking_restrictions
            .contains(&spellwake_engine::characteristics::BlockingRestriction::CannotAttack),
        "Desperate Castaways should be able to attack while controller controls an artifact"
    );

    // 2. Cast Frost Keeper -> ETB targets Bob's Bear -> taps it AND sets doesnt_untap_during_untap_step!
    let bear_id = object(&game, 2).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    if let Some(pending) = game.pending_decision() {
        assert!(matches!(pending.frame(), RuleFrame::TriggerTarget(_)));
        game = reply(
            &game,
            DecisionReply::TriggerTarget(TargetRef::Object(bear_id)),
        );
    }
    game = resolve_top(&game);
    assert_eq!(object(&game, 2).tapped(), Some(true));
    let bear_chars = game
        .execution()
        .current_characteristics(object(&game, 2).id())
        .unwrap()
        .unwrap();
    assert!(
        bear_chars.doesnt_untap_during_untap_step,
        "Frost Keeper must apply doesnt_untap_during_untap_step while controller controls it"
    );

    // 3. Bob destroys Iron Colossus: instead of graveyard, Iron Colossus is shuffled into Alice's library!
    //    AND now Alice controls no artifact -> Desperate Castaways gains CannotAttack!
    game = pass(&game);
    game = advance(
        &game,
        BOB,
        GameCommand::CastWithResources {
            spell: object(&game, 4).id(),
            target: Some(TargetRef::Object(object(&game, 3).id())),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 3).zone(),
        ObjectZone::Library(ALICE),
        "Iron Colossus replacement must shuffle it into owner's library instead of graveyard"
    );
    let castaway_chars_no_art = game
        .execution()
        .current_characteristics(object(&game, 5).id())
        .unwrap()
        .unwrap();
    assert!(
        castaway_chars_no_art
            .blocking_restrictions
            .contains(&spellwake_engine::characteristics::BlockingRestriction::CannotAttack),
        "Desperate Castaways must gain CannotAttack once Alice no longer controls an artifact"
    );
}

#[test]
fn wave7_always_choose_color_exile_with_counters_and_greatest_stat() {
    let vocab = test_vocab();
    let coldsteel = compile_card(
        &vocab,
        "Coldsteel Heart",
        "Snow Artifact",
        Some("{2}"),
        None,
        "This artifact enters tapped.\nAs this artifact enters, choose a color.\n{T}: Add one mana of the chosen color.",
    );
    let exile_time = compile_card(
        &vocab,
        "Chrono Banish",
        "Sorcery",
        Some("{1}{U}"),
        None,
        "Exile target creature with three time counters on it.",
    );
    let greatest_check = compile_card(
        &vocab,
        "Artificer's Insight",
        "Sorcery",
        Some("{U}"),
        None,
        "If you control the artifact with the greatest mana value or tied for the greatest mana value, draw a card.",
    );
    let bear = compile_card(
        &vocab,
        "Target Bear",
        "Creature \u{2014} Beast",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: coldsteel,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: exile_time,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: greatest_check,
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear,
            },
        ],
        &[(ALICE, ManaType::Blue, 2), (ALICE, ManaType::Colourless, 3)],
    );

    // 1. Cast Coldsteel Heart -> EntryChoice::Color(Green) -> enters battlefield tapped.
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Colourless, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    let pending = game
        .pending_decision()
        .expect("expected Coldsteel Heart color entry choice");
    assert!(matches!(pending.frame(), RuleFrame::EntryChoice(_)));
    game = reply(
        &game,
        DecisionReply::EntryChoice(spellwake_engine::land::EntryChoice::Color(ManaType::Green)),
    );
    assert_eq!(object(&game, 1).zone(), ObjectZone::Battlefield);
    assert_eq!(
        object(&game, 1).tapped(),
        Some(true),
        "Coldsteel Heart (AlwaysChooseColor) must enter tapped"
    );

    // 2. Exile Bob's Bear with 3 time counters -> Bear is in Exile with 3 time counters.
    let bear_id = object(&game, 4).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 2).id(),
            target: Some(TargetRef::Object(bear_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 4).zone(),
        ObjectZone::Exile,
        "Chrono Banish must exile target creature"
    );
    let exiled_bear_id = object(&game, 4).id();
    assert_eq!(
        game.execution()
            .counters_of_kind(exiled_bear_id, spellwake_engine::effects::CounterKind::Time),
        3.into(),
        "exiled creature must receive 3 time counters"
    );

    // 3. Alice controls Coldsteel Heart (MV 2, greatest among artifacts) -> Artificer's Insight draws 1.
    let hand_before = game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Hand(ALICE))
        .count();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 3).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    let hand_after = game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Hand(ALICE))
        .count();
    assert_eq!(
        hand_after, hand_before,
        "casting Artificer's Insight (-1) and drawing (+1) should keep hand size equal"
    );
}

#[test]
fn wave7_search_any_number_optional_if_previous_and_prevent_damage_compound() {
    let vocab = test_vocab();
    let land_surge = compile_card(
        &vocab,
        "Land Surge",
        "Sorcery",
        Some("{1}{G}"),
        None,
        "Search your library for any number of basic land cards, reveal those cards, put them into your hand, then shuffle.",
    );
    let forest = compile_card(
        &vocab,
        "Forest",
        "Basic Land \u{2014} Forest",
        None,
        None,
        "{T}: Add {G}.",
    );
    let optional_draw = compile_card(
        &vocab,
        "Dark Bargain Test",
        "Sorcery",
        Some("{B}"),
        None,
        "You may pay 2 life. If you do, draw a card.",
    );
    let safe_passage = compile_card(
        &vocab,
        "Safe Passage Test",
        "Instant",
        Some("{1}{W}"),
        None,
        "Prevent all damage that would be dealt to you and creatures you control this turn.",
    );
    let bolt = compile_card(
        &vocab,
        "Lightning Bolt",
        "Instant",
        Some("{R}"),
        None,
        "Lightning Bolt deals 3 damage to any target.",
    );

    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: land_surge,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: forest.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: forest,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: optional_draw.clone(),
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: optional_draw,
            },
            SeedCard {
                card: CardId(6),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: safe_passage,
            },
            SeedCard {
                card: CardId(7),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: bolt,
            },
        ],
        &[
            (ALICE, ManaType::Green, 1),
            (ALICE, ManaType::Black, 2),
            (ALICE, ManaType::White, 1),
            (ALICE, ManaType::Colourless, 2),
            (BOB, ManaType::Red, 1),
        ],
        1,
    );

    // 1. Land Surge searches any number of basic lands (picks both Forests).
    let f1 = object(&game, 2).id();
    let f2 = object(&game, 3).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    let pending = game
        .pending_decision()
        .expect("expected any-number library search");
    assert!(matches!(pending.frame(), RuleFrame::LibraryTop(_)));
    game = reply(
        &game,
        DecisionReply::LibraryTop(LibraryTopReply::SearchWithEntryColors {
            selected: vec![f1, f2],
            colors: vec![],
        }),
    );
    assert_eq!(object(&game, 2).zone(), ObjectZone::Hand(ALICE));
    assert_eq!(object(&game, 3).zone(), ObjectZone::Hand(ALICE));

    // 2. Dark Bargain Test #1: accept optional pay 2 life -> life 20 -> 18, draws 1 card!
    let hand_before_accept = game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Hand(ALICE))
        .count();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 4).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert!(matches!(
        game.pending_decision().unwrap().frame(),
        RuleFrame::OptionalEffect(_)
    ));
    game = reply(
        &game,
        DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
    );
    assert_eq!(life(&game, ALICE), 18.into());
    let hand_after_accept = game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Hand(ALICE))
        .count();
    assert_eq!(
        hand_after_accept, hand_before_accept,
        "accepting optional pay 2 life must trigger IfPrevious draw (+1 after -1 cast)"
    );

    // 3. Dark Bargain Test #2: decline optional -> life stays 18, draws 0 cards!
    let hand_before_decline = hand_after_accept;
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 5).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    game = reply(
        &game,
        DecisionReply::OptionalEffect(OptionalEffectChoice::Decline),
    );
    assert_eq!(life(&game, ALICE), 18.into());
    let hand_after_decline = game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Hand(ALICE))
        .count();
    assert_eq!(
        hand_after_decline,
        hand_before_decline - 1,
        "declining optional must NOT draw a card"
    );

    // 4. Cast Safe Passage Test (Compound target: you and creatures you control),
    //    then Bob casts Lightning Bolt at Alice -> damage prevented, life stays 18!
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 6).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    game = pass(&game);
    game = advance(
        &game,
        BOB,
        GameCommand::CastWithResources {
            spell: object(&game, 7).id(),
            target: Some(TargetRef::Player(ALICE)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        life(&game, ALICE),
        18.into(),
        "Safe Passage compound prevention shield must prevent Lightning Bolt to Alice"
    );
}

#[test]
fn wave8_overload_graveyard_trigger_and_token_sorcery_restriction() {
    let vocab = test_vocab();
    let weapon_surge = compile_card(
        &vocab,
        "Weapon Surge",
        "Instant",
        Some("{R}"),
        None,
        "Target creature you control gets +1/+0 and gains first strike until end of turn.\nOverload {1}{R}",
    );
    let punishing_fire = compile_card(
        &vocab,
        "Punishing Fire",
        "Instant",
        Some("{1}{R}"),
        None,
        "Punishing Fire deals 2 damage to any target.\nWhenever an opponent gains life, you may pay {R}. If you do, return this card from your graveyard to your hand.",
    );
    let life_spell = compile_card(
        &vocab,
        "Revitalize Test",
        "Instant",
        Some("{W}"),
        None,
        "You gain 3 life.",
    );
    let merc_maker = compile_card(
        &vocab,
        "Hire Mercenary Test",
        "Sorcery",
        Some("{1}{R}"),
        None,
        "Create a 1/1 red Mercenary creature token with \"{T}: Target creature you control gets +1/+0 until end of turn. Activate only as a sorcery.\"",
    );
    let bear = compile_card(
        &vocab,
        "Target Bear",
        "Creature \u{2014} Beast",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: weapon_surge,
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
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: punishing_fire,
            },
            SeedCard {
                card: CardId(5),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: life_spell,
            },
            SeedCard {
                card: CardId(6),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: merc_maker,
            },
        ],
        &[
            (ALICE, ManaType::Red, 3),
            (ALICE, ManaType::Colourless, 2),
            (BOB, ManaType::White, 1),
        ],
    );

    // 1. Cast Weapon Surge with Overload {1}{R} (use_alternative = true, no target) -> BOTH Bears become 3/2 First Strike!
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1), (ManaType::Colourless, 1)]),
                use_alternative: true,
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    for card_num in [2u64, 3u64] {
        let chars = game
            .execution()
            .current_characteristics(object(&game, card_num).id())
            .unwrap()
            .unwrap();
        let pt = chars.power_toughness.as_ref().unwrap();
        assert_eq!(pt.derived.power, 3.into());
        assert_eq!(pt.derived.toughness, 2.into());
        assert!(chars.has_keyword(spellwake_engine::characteristics::KeywordAbility::FirstStrike));
    }

    // 2. Cast Hire Mercenary Test -> creates a 1/1 red Mercenary token with its sorcery-restricted activated ability!
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 6).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    let merc_token = game
        .execution()
        .window()
        .cards()
        .iter()
        .find(|c| c.zone() == ObjectZone::Battlefield && c.is_token())
        .expect("expected Mercenary token on battlefield");
    let merc_chars = game
        .execution()
        .current_characteristics(merc_token.id())
        .unwrap()
        .unwrap();
    assert_eq!(merc_chars.printed_text.activated.len(), 1);
    assert_eq!(
        merc_chars.printed_text.activation_tables.restrictions.len(),
        1,
        "Mercenary token must preserve its sorcery activation restriction"
    );

    // 3. Bob casts Revitalize Test (gains 3 life) -> Punishing Fire triggers from Alice's GRAVEYARD!
    //    Alice pays {R} -> Punishing Fire returns from graveyard to Alice's hand!
    game = pass(&game);
    game = advance(
        &game,
        BOB,
        GameCommand::CastWithResources {
            spell: object(&game, 5).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(life(&game, BOB), 23.into());
    assert_eq!(
        game.execution().window().entries().len(),
        1,
        "Punishing Fire must trigger from graveyard when opponent gains life"
    );
    game = resolve_top(&game);
    // Pay {R} when prompted for optional mana payment.
    let pending = game
        .pending_decision()
        .expect("expected Punishing Fire {R} payment prompt");
    match pending.frame() {
        RuleFrame::ResolutionPayment(_) => {
            game = reply(
                &game,
                DecisionReply::ResolutionPayment(ResolutionPaymentReply::Pay(
                    pay_mana(&[(ManaType::Red, 1)]).unwrap(),
                )),
            );
        }
        RuleFrame::OptionalEffect(_) => {
            game = reply(
                &game,
                DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
            );
            if matches!(
                game.pending_decision().map(|d| d.frame()),
                Some(RuleFrame::ResolutionPayment(_))
            ) {
                game = reply(
                    &game,
                    DecisionReply::ResolutionPayment(ResolutionPaymentReply::Pay(
                        pay_mana(&[(ManaType::Red, 1)]).unwrap(),
                    )),
                );
            }
        }
        other => panic!("unexpected decision frame for Punishing Fire: {other:?}"),
    }
    assert_eq!(
        object(&game, 4).zone(),
        ObjectZone::Hand(ALICE),
        "Punishing Fire must return from graveyard to Alice's hand"
    );
}

#[test]
fn wave8_werewolf_spells_cast_last_turn_and_didnt_put_in_zone() {
    let vocab = test_vocab();
    let werewolf_watch = compile_card(
        &vocab,
        "Moon Watch",
        "Creature \u{2014} Human Werewolf",
        Some("{1}{G}"),
        Some(("2", "2")),
        "At the beginning of each upkeep, if no spells were cast last turn, you gain 2 life.",
    );
    let courier = compile_card(
        &vocab,
        "Forest Courier Test",
        "Sorcery",
        Some("{G}"),
        None,
        "You may search your library for a Forest card, reveal it, put it into your hand, then shuffle. If you don't put a card into your hand this way, you gain 3 life.",
    );
    let forest = compile_card(
        &vocab,
        "Forest",
        "Basic Land \u{2014} Forest",
        None,
        None,
        "{T}: Add {G}.",
    );

    // Part A: Pass Turn 1 with ZERO spells cast -> at Turn 2 Upkeep, Moon Watch triggers (20 -> 22)!
    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: werewolf_watch,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: courier.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: courier,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: forest,
            },
        ],
        &[(ALICE, ManaType::Green, 2)],
        1,
    );

    // Advance from Turn 1 PrecombatMain through end of Turn 1 to Turn 2 Upkeep (no spells cast!).
    for _ in 0..40 {
        if game.turn().is_some_and(|t| t.position().number == 2)
            && !game.execution().window().entries().is_empty()
        {
            break;
        }
        if matches!(
            game.execution().window().phase(),
            WindowPhase::Priority(PriorityPhase::Ready { .. })
        ) {
            game = pass(&game);
        } else {
            break;
        }
    }
    assert_eq!(
        game.turn().unwrap().position().number,
        2,
        "should have reached Turn 2"
    );
    assert_eq!(
        game.execution().window().entries().len(),
        1,
        "Moon Watch must trigger on Turn 2 upkeep when no spells were cast on Turn 1"
    );
    game = resolve_top(&game);
    assert_eq!(
        life(&game, ALICE),
        22.into(),
        "Moon Watch trigger should gain 2 life (20 -> 22)"
    );

    // Part B: Test DidntPutInZone on a fresh Turn 1 PrecombatMain game:
    //   1) Decline optional Forest search -> DidntPutInZone(Hand) is TRUE -> gain 3 life (20 -> 23).
    //   2) Accept optional Forest search and find Forest -> DidntPutInZone(Hand) is FALSE -> stays 23!
    let mut game2 = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: compile_card(
                    &vocab,
                    "Forest Courier Test",
                    "Sorcery",
                    Some("{G}"),
                    None,
                    "You may search your library for a Forest card, reveal it, put it into your hand, then shuffle. If you don't put a card into your hand this way, you gain 3 life.",
                ),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: compile_card(
                    &vocab,
                    "Forest Courier Test 2",
                    "Sorcery",
                    Some("{G}"),
                    None,
                    "You may search your library for a Forest card, reveal it, put it into your hand, then shuffle. If you don't put a card into your hand this way, you gain 3 life.",
                ),
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: compile_card(
                    &vocab,
                    "Forest",
                    "Basic Land \u{2014} Forest",
                    None,
                    None,
                    "",
                ),
            },
        ],
        &[(ALICE, ManaType::Green, 2)],
        1,
    );

    // Cast Courier #1 and DECLINE search -> DidntPutInZone(Hand) fires -> 20 -> 23!
    game2 = advance(
        &game2,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game2, 2).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game2 = resolve_top(&game2);
    game2 = reply(
        &game2,
        DecisionReply::OptionalEffect(OptionalEffectChoice::Decline),
    );
    assert_eq!(
        life(&game2, ALICE),
        23.into(),
        "declining Forest search must trigger DidntPutInZone(Hand) -> +3 life"
    );

    // Cast Courier #2, ACCEPT search and pick Forest -> Forest in hand, life stays 23!
    let forest_id = object(&game2, 4).id();
    game2 = advance(
        &game2,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game2, 3).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game2 = resolve_top(&game2);
    game2 = reply(
        &game2,
        DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
    );
    game2 = reply(
        &game2,
        DecisionReply::LibraryTop(LibraryTopReply::Search {
            selected: Some(forest_id),
        }),
    );
    assert_eq!(object(&game2, 4).zone(), ObjectZone::Hand(ALICE));
    assert_eq!(
        life(&game2, ALICE),
        23.into(),
        "finding Forest must NOT trigger DidntPutInZone(Hand)"
    );
}

#[test]
fn wave9_outlaw_batching_multicolor_protection_and_any_combination_mana() {
    let vocab = test_vocab();
    let shoot = compile_card(
        &vocab,
        "Shoot the Sheriff",
        "Instant",
        Some("{1}{B}"),
        None,
        "Destroy target non-outlaw creature.",
    );
    let posse_boss = compile_card(
        &vocab,
        "Outlaw Marshal Test",
        "Creature \u{2014} Human Mercenary",
        Some("{2}{R}"),
        Some(("2", "2")),
        "Other outlaws you control have haste.",
    );
    let pirate = compile_card(
        &vocab,
        "Corsair Test",
        "Creature \u{2014} Human Pirate",
        Some("{1}{R}"),
        Some(("2", "1")),
        "",
    );
    let rogue = compile_card(
        &vocab,
        "Bobs Rogue",
        "Creature \u{2014} Human Rogue",
        Some("{1}{U}"),
        Some(("2", "1")),
        "",
    );
    let bear = compile_card(
        &vocab,
        "Bobs Bear",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let crusader = compile_card(
        &vocab,
        "Mirran Crusader",
        "Creature \u{2014} Human Knight",
        Some("{1}{W}{W}"),
        Some(("2", "2")),
        "Double strike, protection from black and from green",
    );
    let manamorphose = compile_card(
        &vocab,
        "Mana Mix Test",
        "Instant",
        Some("{1}{R}"),
        None,
        "Add two mana in any combination of colors.",
    );
    let gu_spell = compile_card(
        &vocab,
        "Simic Check Test",
        "Sorcery",
        Some("{G}{U}"),
        None,
        "You gain 3 life.",
    );

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: shoot,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: posse_boss,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: pirate,
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: rogue,
            },
            SeedCard {
                card: CardId(5),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear,
            },
            SeedCard {
                card: CardId(6),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: crusader,
            },
            SeedCard {
                card: CardId(7),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: manamorphose,
            },
            SeedCard {
                card: CardId(8),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: gu_spell,
            },
        ],
        &[
            (ALICE, ManaType::Black, 1),
            (ALICE, ManaType::Red, 1),
            (ALICE, ManaType::Colourless, 2),
        ],
    );

    // 1. Outlaw batching static: Alice's Pirate gains Haste; Bob's Bear does not.
    let pirate_kw = game
        .execution()
        .current_characteristics(object(&game, 3).id())
        .unwrap()
        .unwrap()
        .keywords;
    assert!(
        pirate_kw.contains(&spellwake_engine::characteristics::KeywordAbility::Haste),
        "Other outlaws you control should grant Haste to Alice's Pirate"
    );
    let bear_kw = game
        .execution()
        .current_characteristics(object(&game, 5).id())
        .unwrap()
        .unwrap()
        .keywords;
    assert!(
        !bear_kw.contains(&spellwake_engine::characteristics::KeywordAbility::Haste),
        "Non-outlaw creature should not gain Haste"
    );

    // 2. Multi-color Protection: Mirran Crusader has both ProtectionFromBlack and ProtectionFromGreen.
    let crusader_kw = game
        .execution()
        .current_characteristics(object(&game, 6).id())
        .unwrap()
        .unwrap()
        .keywords;
    assert!(
        crusader_kw
            .contains(&spellwake_engine::characteristics::KeywordAbility::ProtectionFromBlack)
            && crusader_kw
                .contains(&spellwake_engine::characteristics::KeywordAbility::ProtectionFromGreen),
        "Mirran Crusader must project both ProtectionFromBlack and ProtectionFromGreen"
    );

    // 3. Shoot the Sheriff cannot target Bob's Rogue (an outlaw) or Mirran Crusader (pro-black),
    //    but CAN target and destroy Bob's Bear.
    let rogue_id = object(&game, 4).id();
    let bear_id = object(&game, 5).id();
    let crusader_id = object(&game, 6).id();
    assert!(
        game.advance(GameInput {
            basis: game.basis().clone(),
            actor: ALICE,
            command: GameCommand::CastWithResources {
                spell: object(&game, 1).id(),
                target: Some(TargetRef::Object(rogue_id)),
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::Black, 1), (ManaType::Colourless, 1)]),
                    ..Default::default()
                },
            },
        })
        .is_err(),
        "Shoot the Sheriff must reject targeting a Rogue (outlaw)"
    );
    assert!(
        game.advance(GameInput {
            basis: game.basis().clone(),
            actor: ALICE,
            command: GameCommand::CastWithResources {
                spell: object(&game, 1).id(),
                target: Some(TargetRef::Object(crusader_id)),
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::Black, 1), (ManaType::Colourless, 1)]),
                    ..Default::default()
                },
            },
        })
        .is_err(),
        "Shoot the Sheriff must reject targeting Mirran Crusader (protection from black)"
    );
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: Some(TargetRef::Object(bear_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 5).zone(),
        ObjectZone::Graveyard(BOB),
        "Shoot the Sheriff must destroy Bob's non-outlaw Bear"
    );

    // 4. Any-combination mana: cast Mana Mix Test -> choose Green then Blue -> cast {G}{U} spell!
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 7).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert!(matches!(
        game.pending_decision()
            .expect("first mana color choice")
            .frame(),
        RuleFrame::ResolutionManaColor(_)
    ));
    game = reply(&game, DecisionReply::ManaColor(ManaType::Green));
    assert!(matches!(
        game.pending_decision()
            .expect("second mana color choice")
            .frame(),
        RuleFrame::ResolutionManaColor(_)
    ));
    game = reply(&game, DecisionReply::ManaColor(ManaType::Blue));
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 8).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1), (ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        life(&game, ALICE),
        23.into(),
        "spending the {{G}}{{U}} produced by any-combination mana should cast Simic Check Test (20 -> 23)"
    );
}

#[test]
fn wave9_first_spell_discount_target_object_stat_and_copy_keeps_ability() {
    let vocab = test_vocab();
    let melek = compile_card(
        &vocab,
        "First Spell Scholar",
        "Creature \u{2014} Weird Wizard",
        Some("{3}{U}{R}"),
        Some(("2", "2")),
        "The first instant or sorcery spell you cast each turn costs {3} less to cast.",
    );
    let draw_spell = compile_card(
        &vocab,
        "Expensive Insight",
        "Sorcery",
        Some("{3}{U}"),
        None,
        "Draw a card.",
    );
    let reverence = compile_card(
        &vocab,
        "Power Blessing",
        "Sorcery",
        Some("{W}"),
        None,
        "You gain life equal to the power of target creature you control.",
    );
    let beast = compile_card(
        &vocab,
        "Giant Beast",
        "Creature \u{2014} Beast",
        Some("{3}{G}"),
        Some(("4", "4")),
        "",
    );
    let imitator = compile_card(
        &vocab,
        "Shapeshift Mimic",
        "Creature \u{2014} Shapeshifter",
        Some("{1}{U}"),
        Some(("1", "1")),
        "{U}: This creature becomes a copy of target creature, except it has this ability.",
    );

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: melek,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: draw_spell.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: draw_spell,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: reverence,
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: beast,
            },
            SeedCard {
                card: CardId(6),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: imitator,
            },
        ],
        &[
            (ALICE, ManaType::Blue, 4),
            (ALICE, ManaType::White, 1),
            (ALICE, ManaType::Colourless, 3),
        ],
    );

    // 1. First instant/sorcery spell ({3}{U}) costs only {U} thanks to {3} discount!
    let hand_before = hand_count(&game, ALICE);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 2).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        hand_count(&game, ALICE),
        hand_before,
        "first sorcery should cast for {{U}} (discounted by {{3}}) and draw a card"
    );

    // Second sorcery this turn is NOT discounted: paying only {U} fails, paying {3}{U} succeeds.
    assert!(
        game.advance(GameInput {
            basis: game.basis().clone(),
            actor: ALICE,
            command: GameCommand::CastWithResources {
                spell: object(&game, 3).id(),
                target: None,
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::Blue, 1)]),
                    ..Default::default()
                },
            },
        })
        .is_err(),
        "second sorcery this turn must NOT receive the first-spell {{3}} discount"
    );
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 3).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1), (ManaType::Colourless, 3)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);

    // 2. ObjectStat on TargetObject: Power Blessing targeting 4/4 Beast gains 4 life (20 -> 24).
    let beast_id = object(&game, 5).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 4).id(),
            target: Some(TargetRef::Object(beast_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        life(&game, ALICE),
        24.into(),
        "Power Blessing targeting 4/4 Beast must gain 4 life (20 -> 24)"
    );

    // 3. CopyException::HasThisAbility: Shapeshift Mimic becomes a 4/4 Beast copy AND keeps its ability!
    let mimic_id = object(&game, 6).id();
    let melek_id = object(&game, 1).id();
    let ability_id = first_activated_id(&game, 6);
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateAbility {
            source: mimic_id,
            ability: ability_id,
            target: TargetRef::Object(beast_id),
            payment: pay_mana(&[(ManaType::Blue, 1)]),
        },
    )
    .into_state();
    game = resolve_top(&game);
    let projected = game
        .execution()
        .current_characteristics(mimic_id)
        .unwrap()
        .unwrap();
    let pt = projected.power_toughness.as_ref().unwrap();
    assert_eq!(
        pt.derived.power,
        4.into(),
        "mimic should copy Beast's power"
    );
    assert_eq!(
        pt.derived.toughness,
        4.into(),
        "mimic should copy Beast's toughness"
    );
    // Activate the retained copy ability a second time targeting Melek (2/2) to prove HasThisAbility!
    // CopyExceptions::keep_abilities renumbers kept abilities sequentially from ActivatedAbilityId(0).
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateAbility {
            source: mimic_id,
            ability: spellwake_engine::activated::ActivatedAbilityId(0),
            target: TargetRef::Object(melek_id),
            payment: pay_mana(&[(ManaType::Blue, 1)]),
        },
    )
    .into_state();
    game = resolve_top(&game);
    let projected2 = game
        .execution()
        .current_characteristics(mimic_id)
        .unwrap()
        .unwrap();
    let pt2 = projected2.power_toughness.as_ref().unwrap();
    assert_eq!(
        pt2.derived.power,
        2.into(),
        "mimic must retain its copy ability via HasThisAbility and re-copy into a 2/2"
    );
}

#[test]
fn wave10_celebration_graveyard_activated_spell_and_retained_mana() {
    let vocab = test_vocab();
    let guest = compile_card(
        &vocab,
        "Grand Ball Guest",
        "Creature \u{2014} Human Peasant",
        Some("{1}{R}"),
        Some(("2", "2")),
        "Celebration \u{2014} This creature gets +1/+1 and has trample as long as two or more nonland permanents entered the battlefield under your control this turn.",
    );
    let forest = compile_card(
        &vocab,
        "Forest",
        "Basic Land \u{2014} Forest",
        None,
        None,
        "{T}: Add {G}.",
    );
    let trinket = compile_card(&vocab, "Bauble Test", "Artifact", Some("{0}"), None, "");
    let recurring_burn = compile_card(
        &vocab,
        "Recurring Flame Test",
        "Sorcery",
        Some("{R}"),
        None,
        "Recurring Flame Test deals 2 damage to any target.\n{1}{R}: Return this card from your graveyard to your hand.",
    );
    let construct = compile_card(
        &vocab,
        "Mana Construct Test",
        "Artifact Creature \u{2014} Construct",
        Some("{4}"),
        Some(("2", "2")),
        "When this creature dies, add {C}{C}. Until end of turn, you don't lose this mana as steps and phases end.",
    );
    let kill = compile_card(
        &vocab,
        "Shatter Test",
        "Instant",
        Some("{B}"),
        None,
        "Destroy target creature.",
    );
    let two_drop = compile_card(&vocab, "Relic Test", "Artifact", Some("{2}"), None, "");

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: guest,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: forest,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: trinket.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: trinket,
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: recurring_burn,
            },
            SeedCard {
                card: CardId(6),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: construct,
            },
            SeedCard {
                card: CardId(7),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: kill,
            },
            SeedCard {
                card: CardId(8),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: two_drop,
            },
        ],
        &[
            (ALICE, ManaType::Red, 1),
            (ALICE, ManaType::Black, 1),
            (ALICE, ManaType::Colourless, 1),
        ],
    );

    // 1. Celebration: 0 entered -> 2/2 without trample.
    let guest_id = object(&game, 1).id();
    let chars0 = game
        .execution()
        .current_characteristics(guest_id)
        .unwrap()
        .unwrap();
    assert_eq!(
        chars0.power_toughness.as_ref().unwrap().derived.power,
        2.into()
    );
    assert!(
        !chars0
            .keywords
            .contains(&spellwake_engine::characteristics::KeywordAbility::Trample)
    );

    // Play 1 Land + cast 1 Artifact -> only 1 nonland entered -> STILL 2/2 without trample!
    game = advance(
        &game,
        ALICE,
        GameCommand::PlayLand {
            land: object(&game, 2).id(),
        },
    )
    .into_state();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 3).id(),
            target: None,
            payment: CastingPayment::default(),
        },
    )
    .into_state();
    game = resolve_top(&game);
    let chars1 = game
        .execution()
        .current_characteristics(guest_id)
        .unwrap()
        .unwrap();
    assert_eq!(
        chars1.power_toughness.as_ref().unwrap().derived.power,
        2.into(),
        "1 land + 1 nonland must NOT trigger Celebration (requires 2 nonlands)"
    );

    // Cast 2nd Artifact -> 2 nonlands entered -> Celebration active (3/3 with Trample)!
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 4).id(),
            target: None,
            payment: CastingPayment::default(),
        },
    )
    .into_state();
    game = resolve_top(&game);
    let chars2 = game
        .execution()
        .current_characteristics(guest_id)
        .unwrap()
        .unwrap();
    assert_eq!(
        chars2.power_toughness.as_ref().unwrap().derived.power,
        3.into(),
        "2 nonlands entered this turn must activate Celebration (+1/+1)"
    );
    assert!(
        chars2
            .keywords
            .contains(&spellwake_engine::characteristics::KeywordAbility::Trample),
        "Celebration must grant Trample"
    );

    // 2. Graveyard-activated spell: activate `{1}{R}: Return this card from your graveyard to your hand.`
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: object(&game, 5).id(),
            ability: first_activated_id(&game, 5),
            payment: pay_mana(&[(ManaType::Red, 1), (ManaType::Colourless, 1)]),
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 5).zone(),
        ObjectZone::Hand(ALICE),
        "graveyard-activated sorcery ability must return the card to Alice's hand"
    );

    // 3. Retained mana across steps: destroy Mana Construct -> adds {C}{C} retained until end of turn
    //    -> advance through Combat into PostcombatMain -> cast {2} Relic using retained {C}{C}!
    let construct_id = object(&game, 6).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 7).id(),
            target: Some(TargetRef::Object(construct_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game); // Shatter resolves -> Construct dies -> dies trigger on stack
    game = resolve_top(&game); // Dies trigger resolves -> adds {C}{C} retained until end of turn
    for _ in 0..20 {
        if game
            .turn()
            .is_some_and(|t| t.position().step == Step::PostcombatMain)
        {
            break;
        }
        game = pass(&game);
    }
    assert_eq!(
        game.turn().unwrap().position().step,
        Step::PostcombatMain,
        "should have advanced across combat to PostcombatMain"
    );
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 8).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Colourless, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 8).zone(),
        ObjectZone::Battlefield,
        "retained {{C}}{{C}} mana must survive across combat steps to cast Relic in PostcombatMain"
    );
}

#[test]
fn wave10_cda_token_suspect_exclude_basic_land_and_reanimate_under_owner_control() {
    let vocab = test_vocab();
    let voice_spell = compile_card(
        &vocab,
        "Elemental Call Test",
        "Sorcery",
        Some("{G}"),
        None,
        "Create a green and white Elemental creature token with \"This token's power and toughness are each equal to the number of creatures you control.\"",
    );
    let suspect_spell = compile_card(
        &vocab,
        "Suspect Warrant Test",
        "Instant",
        Some("{R}"),
        None,
        "Suspect target creature.",
    );
    let purge_nonbasic = compile_card(
        &vocab,
        "Graveyard Purge Test",
        "Sorcery",
        Some("{B}"),
        None,
        "Exile all cards from target player's graveyard other than basic land cards.",
    );
    let jailbreak = compile_card(
        &vocab,
        "Jailbreak Test",
        "Sorcery",
        Some("{W}"),
        None,
        "Return target creature card in an opponent's graveyard to the battlefield under their control.",
    );
    let bear = compile_card(
        &vocab,
        "Forest Bear",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let basic_forest = compile_card(
        &vocab,
        "Forest",
        "Basic Land \u{2014} Forest",
        None,
        None,
        "",
    );
    let nonbasic_land = compile_card(&vocab, "Wastes Manor", "Land", None, None, "");

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: voice_spell,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: suspect_spell,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: purge_nonbasic,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: jailbreak,
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(6),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: basic_forest,
            },
            SeedCard {
                card: CardId(7),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: nonbasic_land,
            },
            SeedCard {
                card: CardId(8),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: bear,
            },
        ],
        &[
            (ALICE, ManaType::Green, 1),
            (ALICE, ManaType::Red, 1),
            (ALICE, ManaType::Black, 1),
            (ALICE, ManaType::White, 1),
        ],
    );

    // 1. CDA `*/*` token: Alice has 1 Bear -> creating Elemental token gives 2 creatures -> token is 2/2!
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    let token_id = game
        .execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.zone() == ObjectZone::Battlefield && o.is_token())
        .expect("Elemental CDA token should be on battlefield")
        .id();
    let tok_chars = game
        .execution()
        .current_characteristics(token_id)
        .unwrap()
        .unwrap();
    assert_eq!(
        tok_chars.power_toughness.as_ref().unwrap().derived.power,
        2.into(),
        "CDA Elemental token must have power equal to creatures you control (2)"
    );
    assert_eq!(
        tok_chars
            .power_toughness
            .as_ref()
            .unwrap()
            .derived
            .toughness,
        2.into(),
        "CDA Elemental token must have toughness equal to creatures you control (2)"
    );

    // 2. Suspect: Suspect Warrant targeting Alice's Bear marks it suspected and grants Menace!
    let bear_id = object(&game, 5).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 2).id(),
            target: Some(TargetRef::Object(bear_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    let bear_chars = game
        .execution()
        .current_characteristics(bear_id)
        .unwrap()
        .unwrap();
    assert!(bear_chars.suspected, "Suspect must mark Bear as suspected");
    assert!(
        bear_chars
            .keywords
            .contains(&spellwake_engine::characteristics::KeywordAbility::Menace),
        "Suspected creature must gain Menace (CR 701.60a)"
    );

    // 3. Reanimate under opponent's control (`lower_move` target before dest): Jailbreak Test
    //    returns Bob's Bear from Bob's graveyard onto battlefield under BOB's control!
    let bob_bear_id = object(&game, 8).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 4).id(),
            target: Some(TargetRef::Object(bob_bear_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(object(&game, 8).zone(), ObjectZone::Battlefield);
    assert_eq!(
        object(&game, 8).controller(),
        Some(BOB),
        "Jailbreak must return Bob's creature under Bob's control"
    );

    // 4. De Morgan `Exclude(Basic Land)`: exile all cards from Bob's graveyard other than basic land cards.
    //    Basic Forest (CardId 6) stays in Bob's graveyard; Nonbasic Land (CardId 7) is exiled!
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 3).id(),
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 6).zone(),
        ObjectZone::Graveyard(BOB),
        "basic Forest must NOT be exiled by 'other than basic land cards'"
    );
    assert_eq!(
        object(&game, 7).zone(),
        ObjectZone::Exile,
        "nonbasic Land MUST be exiled by 'other than basic land cards'"
    );
}

#[test]
fn gate4_engine_e1_e2_and_b1_b4_live_gameplay() {
    let vocab = test_vocab();

    // E2: Graveyard replacement with LibraryPlacement::Bottom places the card on LibraryBottom
    // without shuffling (so a 2-card library with zero entropy succeeds and preserves top card!).
    let bottom_guardian = compile_card(
        &vocab,
        "Bottom Graveyard Guardian",
        "Creature \u{2014} Beast",
        Some("{2}{G}"),
        Some(("2", "2")),
        "If this creature would be put into a graveyard from anywhere, put it on the bottom of its owner's library instead.",
    );
    let destroy_spell = compile_card(
        &vocab,
        "Clean Destroy Test",
        "Instant",
        Some("{B}"),
        None,
        "Destroy target creature.",
    );
    let top_marker = compile_card(&vocab, "Top Marker", "Artifact", Some("{1}"), None, "");
    let mid_marker = compile_card(&vocab, "Mid Marker", "Artifact", Some("{2}"), None, "");

    let mut game_e2 = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bottom_guardian,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: destroy_spell,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::LibraryBottom,
                program: top_marker,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::LibraryBottom,
                program: mid_marker,
            },
        ],
        &[(ALICE, ManaType::Black, 1)],
        0,
    );
    let guardian_id = object(&game_e2, 1).id();
    game_e2 = advance(
        &game_e2,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game_e2, 2).id(),
            target: Some(TargetRef::Object(guardian_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    // Resolves cleanly with ZERO shuffle entropy because LibraryPlacement::Bottom does not shuffle!
    game_e2 = resolve_top(&game_e2);
    assert_eq!(
        object(&game_e2, 1).zone(),
        ObjectZone::Library(ALICE),
        "E2: destroyed creature with bottom-of-library replacement must go to Alice's library"
    );
    let lib_order: Vec<CardId> = game_e2
        .execution()
        .window()
        .cards()
        .library(ALICE)
        .iter()
        .filter_map(|id| game_e2.execution().window().cards().get(*id)?.card_id())
        .collect();
    assert_eq!(
        lib_order.first().copied(),
        Some(CardId(3)),
        "E2: top card of library must stay untouched (no shuffle, not placed on top)"
    );
    assert_eq!(
        lib_order.last().copied(),
        Some(CardId(1)),
        "E2: replaced card must be placed on the bottom of Alice's library"
    );

    // E1 live gameplay: Destroy target creature (populates cursor.results.last_action_lki), then
    // SearchLibrary (must clear last_action_lki), then AdjustLife(Gain(LastActionMatchingCount(any))).
    // With E1 fixed, Alice gains 0 life (stays at 20); without E1, stale LKI would gain 1 life.
    let mut e1_spell = compile_card(
        &vocab,
        "Destroy Then Search",
        "Sorcery",
        Some("{1}{B}"),
        None,
        "Destroy target creature. Search your library for a basic land card, put it into your hand, then shuffle.",
    );
    if let spellwake_engine::program::ProgramKind::Spell(ref mut spell) = e1_spell.kind {
        spell
            .body
            .instructions
            .push(spellwake_engine::program::Instruction::AdjustLife(
                Box::new(spellwake_engine::toolbox::AdjustLifeSpec::new(
                    spellwake_engine::toolbox::PlayerSelector::Resolving(
                        spellwake_engine::program::ResolvingPlayer::Controller,
                    ),
                    spellwake_engine::toolbox::LifeOp::Gain(
                        spellwake_engine::program::ValueExpr::LastActionMatchingCount(
                            Box::default(),
                        ),
                    ),
                )),
            ));
    } else {
        panic!("expected spell program for E1");
    }
    assert!(
        e1_spell.validate(&vocab).is_ok(),
        "E1 test program must validate"
    );
    let victim = compile_card(
        &vocab,
        "E1 Victim",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let forest = compile_card(
        &vocab,
        "Forest",
        "Basic Land \u{2014} Forest",
        None,
        None,
        "{T}: Add {G}.",
    );
    let mut game_e1 = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: e1_spell,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: victim,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::LibraryBottom,
                program: forest,
            },
        ],
        &[(ALICE, ManaType::Black, 2)],
        1,
    );
    let victim_id = object(&game_e1, 2).id();
    let forest_id = object(&game_e1, 3).id();
    game_e1 = advance(
        &game_e1,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game_e1, 1).id(),
            target: Some(TargetRef::Object(victim_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game_e1 = resolve_top(&game_e1);
    assert!(
        matches!(
            game_e1.pending_decision().map(|p| p.frame()),
            Some(RuleFrame::LibraryTop(_))
        ),
        "E1: expected library search prompt after destroying creature"
    );
    game_e1 = reply(
        &game_e1,
        DecisionReply::LibraryTop(LibraryTopReply::Search {
            selected: Some(forest_id),
        }),
    );
    assert_eq!(
        object(&game_e1, 2).zone(),
        ObjectZone::Graveyard(BOB),
        "E1: target creature must have been destroyed"
    );
    assert_eq!(
        object(&game_e1, 3).zone(),
        ObjectZone::Hand(ALICE),
        "E1: searched Forest must be in Alice's hand"
    );
    assert_eq!(
        life(&game_e1, ALICE),
        20.into(),
        "E1: SearchLibrary must clear last_action_lki so stale destroyed creature does not leak into LastActionMatchingCount"
    );

    // B1 + B4 live gameplay:
    //  - B1: Casting a sorcery triggers "Whenever you cast an instant or sorcery spell, create a
    //    token that's a copy of this creature." -> creates a battlefield creature token copy!
    //  - B4: "Exile target creature. Return that card to the battlefield under its owner's control
    //    at the beginning of the next end step." -> returns the tagged creature from Exile!
    let clone_mage = compile_card(
        &vocab,
        "Spell Clone Mage",
        "Creature \u{2014} Shapeshifter",
        Some("{2}{U}"),
        Some(("2", "2")),
        "Whenever you cast an instant or sorcery spell, create a token that's a copy of this creature.",
    );
    let blink_spell = compile_card(
        &vocab,
        "Delayed Blink Test",
        "Instant",
        Some("{W}"),
        None,
        "Exile target creature. Return that card to the battlefield under its owner's control at the beginning of the next end step.",
    );
    let bear = compile_card(
        &vocab,
        "Forest Bear",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: clone_mage,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: blink_spell,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear,
            },
        ],
        &[(ALICE, ManaType::White, 1)],
    );

    let bear_id = object(&game, 3).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 2).id(),
            target: Some(TargetRef::Object(bear_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    // Top of stack is Spell Clone Mage's SpellCast trigger (creates a token copy of Spell Clone Mage).
    game = resolve_top(&game);
    let token_count = game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Battlefield && o.is_token())
        .count();
    assert_eq!(
        token_count, 1,
        "B1: SpellCast trigger with TokenSpec::CopyOf(SelfObject) must create 1 battlefield token copy"
    );

    // Next on stack is Delayed Blink Test -> exiles Bear and schedules end-step return from Exile.
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 3).zone(),
        ObjectZone::Exile,
        "B4: Bear must be exiled before the end step"
    );

    // Advance to End Step; delayed trigger fires and returns Bear from Exile to Battlefield!
    for _ in 0..30 {
        if game.turn().is_some_and(|t| t.position().step == Step::End)
            && !game.execution().window().entries().is_empty()
        {
            break;
        }
        game = pass(&game);
    }
    assert_eq!(
        game.turn().unwrap().position().step,
        Step::End,
        "should reach End step"
    );
    assert_eq!(
        game.execution().window().entries().len(),
        1,
        "B4: delayed end-step return trigger should be on the stack"
    );
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 3).zone(),
        ObjectZone::Battlefield,
        "B4: delayed end-step trigger must find the tagged Bear in Exile and return it to the battlefield"
    );
}

#[test]
fn stage4a_slice_a1_filtered_mana_production_and_restrictions() {
    use spellwake_engine::mana::{ManaAbilityRef, ManaRestriction, RestrictedManaSpend};

    let first_mana_id = |game: &GameState, card: u64| {
        game.execution()
            .programs()
            .find(|&(c, _)| c == CardId(card))
            .expect("program")
            .1
            .mana
            .first()
            .expect("mana ability")
            .id
    };

    let vocab = test_vocab();

    // 1. Mox Amber: 0 mana with no colored legendary creature/planeswalker, {G} when controlling one.
    let mox_amber = compile_card(
        &vocab,
        "Mox Amber",
        "Legendary Artifact",
        Some("{0}"),
        None,
        "{T}: Add one mana of any color among legendary creatures and planeswalkers you control.",
    );
    let green_legend = compile_card(
        &vocab,
        "Nissa, Vastwood Seer",
        "Legendary Creature \u{2014} Elf",
        Some("{2}{G}"),
        Some(("2", "2")),
        "",
    );
    // Test empty domain first: tapping Mox Amber produces 0 mana without error.
    let game_empty = start_game(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: mox_amber.clone(),
        }],
        &[],
    );
    let mox_id = object(&game_empty, 1).id();
    let res_empty = advance(
        &game_empty,
        ALICE,
        GameCommand::ActivateMana {
            source: mox_id,
            ability: ManaAbilityRef::Printed(first_mana_id(&game_empty, 1)),
        },
    );
    assert!(
        res_empty.mana_production().unwrap().produced.is_empty(),
        "Mox Amber with no colored legendary creatures/planeswalkers must produce 0 mana"
    );

    // Now with a green legendary creature: Mox Amber offers only Green and adds {G}.
    let mut game_mox = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: mox_amber,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: green_legend,
            },
        ],
        &[],
    );
    let mox_id2 = object(&game_mox, 1).id();
    let mox_ab2 = first_mana_id(&game_mox, 1);
    game_mox = advance(
        &game_mox,
        ALICE,
        GameCommand::ActivateMana {
            source: mox_id2,
            ability: ManaAbilityRef::Printed(mox_ab2),
        },
    )
    .into_state();
    game_mox = reply(&game_mox, DecisionReply::ManaColor(ManaType::Green));
    assert_eq!(
        game_mox.execution().mana(ALICE, ManaType::Green),
        1.into(),
        "Mox Amber must add {{G}} when controlling a green legendary creature"
    );

    // 2. Chrome Mox: Imprint ETB exiles a red card from hand, then {T} adds {R}.
    let chrome_mox = compile_card(
        &vocab,
        "Chrome Mox",
        "Artifact",
        Some("{0}"),
        None,
        "Imprint \u{2014} When this artifact enters, you may exile a nonartifact, nonland card from your hand.\n{T}: Add one mana of any of the exiled card's colors.",
    );
    let red_spell = compile_card(
        &vocab,
        "Lightning Bolt",
        "Instant",
        Some("{R}"),
        None,
        "Lightning Bolt deals 3 damage to any target.",
    );
    let mut game_cmox = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: chrome_mox,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: red_spell,
            },
        ],
        &[],
    );
    let cmox_hand_id = object(&game_cmox, 1).id();
    game_cmox = advance(
        &game_cmox,
        ALICE,
        GameCommand::CastWithResources {
            spell: cmox_hand_id,
            target: None,
            payment: CastingPayment::default(),
        },
    )
    .into_state();
    // Resolve Chrome Mox -> enters battlefield, puts Imprint ETB trigger on stack.
    game_cmox = resolve_top(&game_cmox);
    // Resolve Imprint ETB -> accept optional exile and pick Lightning Bolt.
    game_cmox = resolve_top(&game_cmox);
    if game_cmox.pending_decision().is_some() {
        game_cmox = reply(
            &game_cmox,
            DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
        );
    }
    if game_cmox.pending_decision().is_some() {
        let bolt_id = object(&game_cmox, 2).id();
        game_cmox = reply(
            &game_cmox,
            DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![bolt_id])),
        );
    }
    assert_eq!(
        object(&game_cmox, 2).zone(),
        ObjectZone::Exile,
        "Chrome Mox ETB must exile the imprinted card"
    );
    let cmox_bf_id = object(&game_cmox, 1).id();
    let cmox_ab = first_mana_id(&game_cmox, 1);
    game_cmox = advance(
        &game_cmox,
        ALICE,
        GameCommand::ActivateMana {
            source: cmox_bf_id,
            ability: ManaAbilityRef::Printed(cmox_ab),
        },
    )
    .into_state();
    game_cmox = reply(&game_cmox, DecisionReply::ManaColor(ManaType::Red));
    assert_eq!(
        game_cmox.execution().mana(ALICE, ManaType::Red),
        1.into(),
        "Chrome Mox must produce {{R}} matching the imprinted red card"
    );

    // 3. Relic of Sauron: {T}: Add two mana in any combination of {U}, {B}, and/or {R}.
    let relic = compile_card(
        &vocab,
        "Relic of Sauron",
        "Artifact",
        Some("{4}"),
        None,
        "{T}: Add two mana in any combination of {U}, {B}, and/or {R}.\n{3}, {T}: Draw two cards, then discard a card.",
    );
    let mut game_relic = start_game(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: relic,
        }],
        &[],
    );
    let relic_id = object(&game_relic, 1).id();
    let relic_ab = first_mana_id(&game_relic, 1);
    // Reject illegal color {G}.
    let bad_bundle = BTreeMap::from([(ManaType::Green, 2.into())]);
    assert!(
        game_relic
            .advance(GameInput {
                basis: game_relic.basis().clone(),
                actor: ALICE,
                command: GameCommand::ActivateManaWithBundle {
                    source: relic_id,
                    ability: ManaAbilityRef::Printed(relic_ab),
                    bundle: bad_bundle,
                },
            })
            .is_err(),
        "Relic of Sauron must reject {{G}} outside {{U}}/{{B}}/{{R}}"
    );
    // Accept valid combination {U}{R}.
    let good_bundle = BTreeMap::from([(ManaType::Blue, 1.into()), (ManaType::Red, 1.into())]);
    game_relic = advance(
        &game_relic,
        ALICE,
        GameCommand::ActivateManaWithBundle {
            source: relic_id,
            ability: ManaAbilityRef::Printed(relic_ab),
            bundle: good_bundle,
        },
    )
    .into_state();
    assert_eq!(game_relic.execution().mana(ALICE, ManaType::Blue), 1.into());
    assert_eq!(game_relic.execution().mana(ALICE, ManaType::Red), 1.into());

    // 4. Rosheen Meanderer: {T}: Add {C}{C}{C}{C}. Spend this mana only on costs that contain {X}.
    let rosheen = compile_card(
        &vocab,
        "Rosheen Meanderer",
        "Legendary Creature \u{2014} Giant Shaman",
        Some("{3}{R/G}"),
        Some(("4", "4")),
        "{T}: Add {C}{C}{C}{C}. Spend this mana only on costs that contain {X}.",
    );
    let fireball = compile_card(
        &vocab,
        "Blaze",
        "Sorcery",
        Some("{X}{R}"),
        None,
        "Blaze deals X damage to any target.",
    );
    let bear = compile_card(
        &vocab,
        "Iron Bear",
        "Artifact Creature \u{2014} Bear",
        Some("{2}"),
        Some(("2", "2")),
        "",
    );
    let mountain = compile_card(
        &vocab,
        "Mountain",
        "Basic Land \u{2014} Mountain",
        None,
        None,
        "{T}: Add {R}.",
    );
    let mut game_rosheen = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: rosheen,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: fireball,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bear,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: mountain,
            },
        ],
        &[],
    );
    // Advance to Alice's next PrecombatMain so Rosheen has no summoning sickness.
    for _ in 0..80 {
        if game_rosheen
            .turn()
            .is_some_and(|t| t.position().number >= 3 && t.position().step == Step::PrecombatMain)
        {
            break;
        }
        game_rosheen = pass(&game_rosheen);
    }
    let mtn_id = object(&game_rosheen, 4).id();
    let mtn_ab = first_mana_id(&game_rosheen, 4);
    game_rosheen = advance(
        &game_rosheen,
        ALICE,
        GameCommand::ActivateMana {
            source: mtn_id,
            ability: ManaAbilityRef::Printed(mtn_ab),
        },
    )
    .into_state();
    let rosheen_id = object(&game_rosheen, 1).id();
    let rosheen_ab = first_mana_id(&game_rosheen, 1);
    game_rosheen = advance(
        &game_rosheen,
        ALICE,
        GameCommand::ActivateMana {
            source: rosheen_id,
            ability: ManaAbilityRef::Printed(rosheen_ab),
        },
    )
    .into_state();
    // Cannot spend Rosheen's restricted mana on non-X Iron Bear.
    let bear_id = object(&game_rosheen, 3).id();
    assert!(
        game_rosheen
            .advance(GameInput {
                basis: game_rosheen.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: bear_id,
                    target: None,
                    payment: CastingPayment {
                        mana: pay_mana(&[(ManaType::Colourless, 2)]),
                        restricted_mana: vec![RestrictedManaSpend {
                            mana_type: ManaType::Colourless,
                            restriction: ManaRestriction::CostContainingX,
                            amount: 2.into(),
                        }],
                        ..Default::default()
                    },
                },
            })
            .is_err(),
        "Rosheen Meanderer mana must not pay for a spell without {{X}}"
    );
    // Can spend Rosheen's {C}{C}{C}{C} + {R} to cast Blaze for X=4 at Bob!
    let blaze_id = object(&game_rosheen, 2).id();
    game_rosheen = advance(
        &game_rosheen,
        ALICE,
        GameCommand::CastWithResources {
            spell: blaze_id,
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                chosen_x: Some(4.into()),
                mana: pay_mana(&[(ManaType::Red, 1), (ManaType::Colourless, 4)]),
                restricted_mana: vec![RestrictedManaSpend {
                    mana_type: ManaType::Colourless,
                    restriction: ManaRestriction::CostContainingX,
                    amount: 4.into(),
                }],
                ..Default::default()
            },
        },
    )
    .into_state();
    game_rosheen = resolve_top(&game_rosheen);
    assert_eq!(
        life(&game_rosheen, BOB),
        16.into(),
        "Rosheen Meanderer mana must cast Blaze for X=4 dealing 4 damage to Bob"
    );

    // 5. Arcane Signet & Command Tower compile & lower with CommanderColorIdentity.
    let arcane_signet = compile_card(
        &vocab,
        "Arcane Signet",
        "Artifact",
        Some("{2}"),
        None,
        "{T}: Add one mana of any color in your commander's color identity.",
    );
    assert_eq!(arcane_signet.mana.len(), 1);
    let command_tower = compile_card(
        &vocab,
        "Command Tower",
        "Land",
        None,
        None,
        "{T}: Add one mana of any color in your commander's color identity.",
    );
    assert_eq!(command_tower.mana.len(), 1);
}

#[test]
fn stage4a_slice_a2_activation_cost_mana_exceptions_typecycling_and_main_step() {
    use spellwake_engine::mana::ManaAbilityRef;

    let first_mana_id = |game: &GameState, card: u64| {
        game.execution()
            .programs()
            .find(|&(c, _)| c == CardId(card))
            .expect("program")
            .1
            .mana
            .first()
            .expect("mana ability")
            .id
    };

    let vocab = test_vocab();

    // 1. Training Grounds: reduces creature activated ability {3} -> {1}, floor at 1 mana for {1} ability!
    let training_grounds = compile_card(
        &vocab,
        "Training Grounds",
        "Enchantment",
        Some("{U}"),
        None,
        "Activated abilities of creatures you control cost {2} less to activate. This effect can't reduce the mana in that cost to less than one mana.",
    );
    let big_scholar = compile_card(
        &vocab,
        "Big Scholar",
        "Creature \u{2014} Human Wizard",
        Some("{1}{U}"),
        Some(("1", "3")),
        "{3}: Draw a card.",
    );
    let tiny_scholar = compile_card(
        &vocab,
        "Tiny Scholar",
        "Creature \u{2014} Human Wizard",
        Some("{U}"),
        Some(("1", "1")),
        "{1}: Draw a card.",
    );
    let filler = compile_card(
        &vocab,
        "Filler Plains",
        "Basic Land \u{2014} Plains",
        None,
        None,
        "{T}: Add {W}.",
    );

    let mut game_tg = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: training_grounds,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: big_scholar,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: tiny_scholar,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: filler.clone(),
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: filler.clone(),
            },
        ],
        &[(ALICE, ManaType::Colourless, 1)],
    );
    // Big Scholar {3}: Draw a card is discounted to {1} by Training Grounds!
    game_tg = advance(
        &game_tg,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: object(&game_tg, 2).id(),
            ability: first_activated_id(&game_tg, 2),
            payment: pay_mana(&[(ManaType::Colourless, 1)]),
        },
    )
    .into_state();
    game_tg = resolve_top(&game_tg);
    assert_eq!(
        hand_count(&game_tg, ALICE),
        1,
        "Training Grounds must discount Big Scholar {{3}} activation to {{1}}"
    );
    // Tiny Scholar {1}: Draw a card CANNOT be activated for {0} (floor is 1 mana)!
    assert!(
        game_tg
            .advance(GameInput {
                basis: game_tg.basis().clone(),
                actor: ALICE,
                command: GameCommand::ActivateUntargetedAbility {
                    source: object(&game_tg, 3).id(),
                    ability: first_activated_id(&game_tg, 3),
                    payment: None,
                },
            })
            .is_err(),
        "Training Grounds must enforce minimum 1 mana floor on Tiny Scholar"
    );

    // 2. Damping Matrix: suppresses non-mana activated abilities of artifacts/creatures, allows mana abilities!
    let damping_matrix = compile_card(
        &vocab,
        "Damping Matrix",
        "Artifact",
        Some("{3}"),
        None,
        "Activated abilities of artifacts and creatures can't be activated unless they're mana abilities.",
    );
    let mana_artifact = compile_card(
        &vocab,
        "Mana Rock",
        "Artifact",
        Some("{2}"),
        None,
        "{T}: Add {G}.",
    );
    let draw_artifact = compile_card(
        &vocab,
        "Draw Rock",
        "Artifact",
        Some("{2}"),
        None,
        "{T}: Draw a card.",
    );
    let game_dm = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: damping_matrix,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: mana_artifact,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: draw_artifact,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: filler.clone(),
            },
        ],
        &[],
    );
    // Non-mana activated ability on Draw Rock is blocked by Damping Matrix!
    assert!(
        game_dm
            .advance(GameInput {
                basis: game_dm.basis().clone(),
                actor: ALICE,
                command: GameCommand::ActivateUntargetedAbility {
                    source: object(&game_dm, 3).id(),
                    ability: first_activated_id(&game_dm, 3),
                    payment: None,
                },
            })
            .is_err(),
        "Damping Matrix must block non-mana activated ability of Draw Rock"
    );
    // Mana ability on Mana Rock is STILL allowed by Damping Matrix!
    let rock_id = object(&game_dm, 2).id();
    let rock_ab = first_mana_id(&game_dm, 2);
    let res_dm = advance(
        &game_dm,
        ALICE,
        GameCommand::ActivateMana {
            source: rock_id,
            ability: ManaAbilityRef::Printed(rock_ab),
        },
    );
    assert_eq!(
        res_dm
            .mana_production()
            .unwrap()
            .produced
            .get(&ManaType::Green),
        Some(&1.into()),
        "Damping Matrix must allow mana abilities of artifacts"
    );

    // 3. Plainscycling {2} (Typecycling with typed prefix) + PrecombatMain trigger!
    let eagle = compile_card(
        &vocab,
        "Sky Eagle",
        "Creature \u{2014} Bird",
        Some("{5}{W}"),
        Some(("3", "3")),
        "Flying\nPlainscycling {2}",
    );
    let forest = compile_card(
        &vocab,
        "Forest",
        "Basic Land \u{2014} Forest",
        None,
        None,
        "{T}: Add {G}.",
    );
    let main_lifegain = compile_card(
        &vocab,
        "First Main Fountain",
        "Artifact",
        Some("{2}"),
        None,
        "At the beginning of your first main phase, you gain 2 life.",
    );
    let mut game_tc = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: eagle,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: filler,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: forest.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: main_lifegain,
            },
            SeedCard {
                card: CardId(5),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: forest.clone(),
            },
            SeedCard {
                card: CardId(6),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: forest,
            },
        ],
        &[(ALICE, ManaType::Colourless, 2)],
        0,
    );
    // Activate Plainscycling {2} from hand -> searches library for Plains (CardId 2), puts it into hand!
    game_tc = advance(
        &game_tc,
        ALICE,
        GameCommand::Cycle {
            source: object(&game_tc, 1).id(),
            ability: first_activated_id(&game_tc, 1),
            payment: pay_mana(&[(ManaType::Colourless, 2)]),
        },
    )
    .into_state();
    game_tc = resolve_top(&game_tc);
    assert!(
        matches!(
            game_tc.pending_decision().map(|d| d.frame()),
            Some(RuleFrame::LibraryTop(_))
        ),
        "Plainscycling must open a LibraryTop search decision"
    );
    let plains_id = object(&game_tc, 2).id();
    game_tc = reply(
        &game_tc,
        DecisionReply::LibraryTop(LibraryTopReply::Search {
            selected: Some(plains_id),
        }),
    );
    assert_eq!(
        object(&game_tc, 2).zone(),
        ObjectZone::Hand(ALICE),
        "Plainscycling must put the searched Plains into Alice's hand"
    );
    assert_eq!(
        object(&game_tc, 1).zone(),
        ObjectZone::Graveyard(ALICE),
        "Plainscycling must discard the cycled card"
    );

    // Advance through Turn 1 PostcombatMain (should NOT trigger) into Turn 3 PrecombatMain (MUST trigger -> 22 life)!
    let life_before_postcombat = life(&game_tc, ALICE);
    for _ in 0..80 {
        if game_tc
            .turn()
            .is_some_and(|t| t.position().number == 1 && t.position().step == Step::PostcombatMain)
        {
            break;
        }
        game_tc = pass(&game_tc);
    }
    assert_eq!(
        life(&game_tc, ALICE),
        life_before_postcombat,
        "First main phase trigger must NOT fire in PostcombatMain"
    );
    for _ in 0..120 {
        if game_tc
            .turn()
            .is_some_and(|t| t.position().number == 3 && t.position().step == Step::PrecombatMain)
            && game_tc.execution().window().entries().is_empty()
            && life(&game_tc, ALICE) > life_before_postcombat
        {
            break;
        }
        game_tc = pass(&game_tc);
    }
    assert_eq!(
        life(&game_tc, ALICE),
        life_before_postcombat.plus(&2.into()),
        "At the beginning of your first main phase must trigger in Turn 3 PrecombatMain and gain 2 life"
    );
}

#[test]
fn stage4a_slice_a3_compositional_triggers_reflexive_and_legacy_etb() {
    let vocab = test_vocab();

    // 1. Kher Keep (preprocess named-token span guard) + Syr Konrad, the Grim (Oxford-comma
    //    multi-clause trigger + `from anywhere other than the battlefield` non-double-triggering)!
    let kher_keep = compile_card(
        &vocab,
        "Kher Keep",
        "Legendary Land",
        None,
        None,
        "{T}: Add {C}.\n{1}{R}, {T}: Create a 0/1 red Kobold creature token named Kobolds of Kher Keep.",
    );
    let syr_konrad = compile_card(
        &vocab,
        "Syr Konrad, the Grim",
        "Legendary Creature \u{2014} Human Knight",
        Some("{3}{B}{B}"),
        Some(("5", "4")),
        "Whenever another creature dies, or a creature card is put into a graveyard from anywhere other than the battlefield, or a creature card leaves your graveyard, Syr Konrad deals 1 damage to each opponent.\n{1}{B}: Each player mills a card.",
    );
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let bolt = compile_card(
        &vocab,
        "Shock Test",
        "Instant",
        Some("{R}"),
        None,
        "Shock Test deals 2 damage to any target.",
    );
    let exile_gy = compile_card(
        &vocab,
        "Grave Exile Test",
        "Sorcery",
        Some("{B}"),
        None,
        "Exile target card from a graveyard.",
    );
    let island = compile_card(
        &vocab,
        "Island",
        "Basic Land \u{2014} Island",
        None,
        None,
        "{T}: Add {U}.",
    );

    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: kher_keep,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: syr_konrad,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(5),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: island.clone(),
            },
            SeedCard {
                card: CardId(6),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bolt,
            },
            SeedCard {
                card: CardId(7),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: exile_gy,
            },
        ],
        &[
            (ALICE, ManaType::Red, 2),
            (ALICE, ManaType::Black, 2),
            (ALICE, ManaType::Colourless, 2),
        ],
        0,
    );

    // 1a. Activate Kher Keep's {1}{R}, {T} ability -> creates a 0/1 red Kobold token!
    let kher_id = object(&game, 1).id();
    let kher_ab = first_activated_id(&game, 1);
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: kher_id,
            ability: kher_ab,
            payment: pay_mana(&[(ManaType::Red, 1), (ManaType::Colourless, 1)]),
        },
    )
    .into_state();
    game = resolve_top(&game);
    let kobold_exists = game
        .execution()
        .window()
        .cards()
        .iter()
        .any(|c| c.zone() == ObjectZone::Battlefield && c.is_token());
    assert!(
        kobold_exists,
        "Kher Keep must create a 0/1 Kobold creature token"
    );

    // 1b. Activate Syr Konrad's {1}{B}: Each player mills a card -> Alice mills Grizzly Bears (CardId 4)
    //     from library to graveyard -> Syr Konrad triggers ONCE for non-battlefield creature card -> Bob at 19!
    let konrad_id = object(&game, 2).id();
    let konrad_ab = first_activated_id(&game, 2);
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: konrad_id,
            ability: konrad_ab,
            payment: pay_mana(&[(ManaType::Black, 1), (ManaType::Colourless, 1)]),
        },
    )
    .into_state();
    game = resolve_top(&game);
    // Resolve Syr Konrad's mill trigger.
    game = resolve_top(&game);
    assert_eq!(
        life(&game, BOB),
        19.into(),
        "Syr Konrad must trigger once when a creature card is milled from library"
    );

    // 1c. Shock Grizzly Bears (CardId 3) on battlefield -> dies -> Syr Konrad triggers EXACTLY ONCE
    //     (exclude_battlefield prevents double-triggering with PutIntoGraveyard) -> Bob at 18!
    let bear_id = object(&game, 3).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 6).id(),
            target: Some(TargetRef::Object(bear_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        game.execution().window().entries().len(),
        1,
        "another creature dying must put EXACTLY ONE Syr Konrad trigger on the stack"
    );
    game = resolve_top(&game);
    assert_eq!(
        life(&game, BOB),
        18.into(),
        "Syr Konrad must deal exactly 1 damage when another creature dies"
    );

    // 1d. Exile milled Grizzly Bears (CardId 4) from Alice's graveyard -> leaves graveyard triggers Syr Konrad -> Bob at 17!
    let gy_bear_id = object(&game, 4).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 7).id(),
            target: Some(TargetRef::Object(gy_bear_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    game = resolve_top(&game);
    assert_eq!(
        life(&game, BOB),
        17.into(),
        "Syr Konrad must trigger when a creature card leaves your graveyard"
    );

    // 2. Trouble in Pairs (shared-player Oxford-comma 3-clause trigger) + legacy "enters the battlefield"!
    let trouble = compile_card(
        &vocab,
        "Trouble in Pairs",
        "Enchantment",
        Some("{2}{W}{W}"),
        None,
        "If an opponent would begin an extra turn, that player skips that turn instead.\nWhenever an opponent attacks you with two or more creatures, draws their second card each turn, or casts their second spell each turn, you draw a card.",
    );
    let legacy_etb = compile_card(
        &vocab,
        "Legacy Shrine",
        "Enchantment",
        Some("{1}{W}"),
        None,
        "Whenever a creature enters the battlefield under your control, you gain 2 life.",
    );
    let opt_draw = compile_card(
        &vocab,
        "Cantrip Test",
        "Instant",
        Some("{U}"),
        None,
        "Draw a card.",
    );
    let mut game_tip = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: trouble,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: legacy_etb,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: island.clone(),
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: island.clone(),
            },
            SeedCard {
                card: CardId(6),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: island.clone(),
            },
            SeedCard {
                card: CardId(7),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: opt_draw.clone(),
            },
            SeedCard {
                card: CardId(8),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: opt_draw,
            },
            SeedCard {
                card: CardId(9),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: island.clone(),
            },
            SeedCard {
                card: CardId(10),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: island.clone(),
            },
            SeedCard {
                card: CardId(11),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: island.clone(),
            },
            SeedCard {
                card: CardId(12),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(13),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear,
            },
            SeedCard {
                card: CardId(14),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: island.clone(),
            },
            SeedCard {
                card: CardId(15),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: island,
            },
        ],
        &[
            (ALICE, ManaType::Green, 1),
            (ALICE, ManaType::Colourless, 1),
        ],
        0,
    );

    // 2a. Alice casts Grizzly Bears -> Legacy Shrine ("enters the battlefield") triggers -> Alice at 22 life!
    game_tip = advance(
        &game_tip,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game_tip, 3).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game_tip = resolve_top(&game_tip);
    game_tip = resolve_top(&game_tip);
    assert_eq!(
        life(&game_tip, ALICE),
        22.into(),
        "Legacy 'enters the battlefield' trigger must gain 2 life when Grizzly Bears enters"
    );

    // 2b. Advance to Turn 2 (Bob's PrecombatMain; Bob drew 1 card in his draw step).
    for _ in 0..80 {
        if game_tip
            .turn()
            .is_some_and(|t| t.position().number == 2 && t.position().step == Step::PrecombatMain)
        {
            break;
        }
        game_tip = pass(&game_tip);
    }
    // Bob taps 2 Islands for {U}{U} on Turn 2!
    for island_num in [14u64, 15u64] {
        let land_id = object(&game_tip, island_num).id();
        let land_ab = game_tip
            .execution()
            .programs()
            .find(|&(c, _)| c == CardId(island_num))
            .expect("program")
            .1
            .mana
            .first()
            .expect("mana ability")
            .id;
        game_tip = advance(
            &game_tip,
            BOB,
            GameCommand::ActivateMana {
                source: land_id,
                ability: spellwake_engine::mana::ManaAbilityRef::Printed(land_ab),
            },
        )
        .into_state();
    }
    let alice_hand_0 = game_tip
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Hand(ALICE))
        .count();
    // Bob casts Cantrip #1 -> Bob draws his 2nd card this turn -> Trouble in Pairs triggers -> Alice draws 1!
    game_tip = advance(
        &game_tip,
        BOB,
        GameCommand::CastWithResources {
            spell: object(&game_tip, 7).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game_tip = resolve_top(&game_tip);
    game_tip = resolve_top(&game_tip);
    let alice_hand_1 = game_tip
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Hand(ALICE))
        .count();
    assert_eq!(
        alice_hand_1,
        alice_hand_0 + 1,
        "Trouble in Pairs must trigger when opponent draws their second card"
    );

    // Bob casts Cantrip #2 -> Bob's 2nd spell this turn -> Trouble in Pairs triggers -> Alice draws 1!
    game_tip = advance(
        &game_tip,
        BOB,
        GameCommand::CastWithResources {
            spell: object(&game_tip, 8).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    // Trouble in Pairs triggers on cast (above Cantrip #2 on the stack), resolve both!
    game_tip = resolve_top(&game_tip);
    game_tip = resolve_top(&game_tip);
    let alice_hand_2 = game_tip
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Hand(ALICE))
        .count();
    assert_eq!(
        alice_hand_2,
        alice_hand_1 + 1,
        "Trouble in Pairs must trigger when opponent casts their second spell"
    );

    // Advance to Bob's DeclareAttackers and attack Alice with 2 Bears -> Trouble in Pairs triggers -> Alice draws 1!
    for _ in 0..20 {
        if matches!(
            game_tip.pending_decision().map(|d| d.frame()),
            Some(RuleFrame::Combat(_))
        ) {
            break;
        }
        game_tip = pass(&game_tip);
    }
    let atk1 = object(&game_tip, 12).id();
    let atk2 = object(&game_tip, 13).id();
    game_tip = reply(
        &game_tip,
        DecisionReply::DeclareAttackers(vec![
            spellwake_engine::combat::AttackDeclaration {
                attacker: atk1,
                defender: ALICE,
                defending_planeswalker: None,
            },
            spellwake_engine::combat::AttackDeclaration {
                attacker: atk2,
                defender: ALICE,
                defending_planeswalker: None,
            },
        ]),
    );
    game_tip = resolve_top(&game_tip);
    let alice_hand_3 = game_tip
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Hand(ALICE))
        .count();
    assert_eq!(
        alice_hand_3,
        alice_hand_2 + 1,
        "Trouble in Pairs must trigger when opponent attacks you with two or more creatures"
    );
}

#[test]
fn stage4a_wave_a4_1_counter_exile_set_card_types_attached_scale_and_noncombat_trigger() {
    let vocab = test_vocab();

    // 1. Deny the Divine (CounterSpell + "If that spell is countered this way, exile it instead of putting it into its owner's graveyard.")
    let deny = compile_card(
        &vocab,
        "Deny the Divine",
        "Instant",
        Some("{2}{U}"),
        None,
        "Counter target creature or enchantment spell. If that spell is countered this way, exile it instead of putting it into its owner's graveyard.",
    );
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    // 2. Kor Spiritdancer (ContinuousModifyPT self_antecedent: "+2/+2 for each Aura attached to it")
    let spiritdancer = compile_card(
        &vocab,
        "Kor Spiritdancer",
        "Creature \u{2014} Kor Wizard",
        Some("{1}{W}"),
        Some(("0", "2")),
        "This creature gets +2/+2 for each Aura attached to it.\nWhenever you cast an Aura spell, you may draw a card.",
    );
    let aura = compile_card(
        &vocab,
        "Simple Aura Test",
        "Enchantment \u{2014} Aura",
        Some("{W}"),
        None,
        "Enchant creature\nEnchanted creature gets +1/+1.",
    );
    // 3. Ensoul Artifact (SetCardTypes(CREATURE) + SetBasePT(5, 5))
    let ensoul = compile_card(
        &vocab,
        "Ensoul Artifact",
        "Enchantment \u{2014} Aura",
        Some("{1}{U}"),
        None,
        "Enchant artifact\nEnchanted artifact is a creature with base power and toughness 5/5 in addition to its other types.",
    );
    let relic = compile_card(&vocab, "Blank Relic", "Artifact", Some("{1}"), None, "");
    // 4. Noncombat damage trigger (DealsDamage { noncombat_only: true } -> EngineTriggerEvent::DealsNoncombatDamage)
    let pyro_watcher = compile_card(
        &vocab,
        "Pyro Watcher Test",
        "Enchantment",
        Some("{1}{R}"),
        None,
        "Whenever a source you control deals noncombat damage to an opponent, you gain 2 life.",
    );
    let shock = compile_card(
        &vocab,
        "Shock Test",
        "Instant",
        Some("{R}"),
        None,
        "Shock Test deals 2 damage to any target.",
    );

    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: deny,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: bear,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: spiritdancer,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: aura,
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: relic,
            },
            SeedCard {
                card: CardId(6),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: ensoul,
            },
            SeedCard {
                card: CardId(7),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: pyro_watcher,
            },
            SeedCard {
                card: CardId(8),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: shock,
            },
        ],
        &[
            (ALICE, ManaType::White, 1),
            (ALICE, ManaType::Blue, 2),
            (ALICE, ManaType::Red, 1),
            (ALICE, ManaType::Colourless, 3),
            (BOB, ManaType::Green, 1),
            (BOB, ManaType::Colourless, 1),
        ],
        2,
    );

    // 1. Alice casts Simple Aura targeting Kor Spiritdancer -> Spiritdancer gets +2/+2 (Aura count) +1/+1 (Aura) = 3/5!
    let sd_id = object(&game, 3).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 4).id(),
            target: Some(TargetRef::Object(sd_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    // Resolve Kor Spiritdancer's cast trigger (decline optional draw) then the Aura itself.
    game = resolve_top(&game);
    if matches!(
        game.pending_decision().map(|d| d.frame()),
        Some(RuleFrame::OptionalEffect(_))
    ) {
        game = reply(
            &game,
            DecisionReply::OptionalEffect(OptionalEffectChoice::Decline),
        );
    }
    game = resolve_top(&game);
    let sd_chars = game
        .execution()
        .current_characteristics(sd_id)
        .unwrap()
        .unwrap();
    let sd_pt = sd_chars.power_toughness.as_ref().unwrap();
    assert_eq!(
        sd_pt.derived.power,
        3.into(),
        "Kor Spiritdancer must be 3/5 with 1 +1/+1 Aura"
    );
    assert_eq!(sd_pt.derived.toughness, 5.into());

    // 2. Alice casts Ensoul Artifact on Blank Relic -> Blank Relic becomes a 5/5 Artifact Creature!
    let relic_id = object(&game, 5).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 6).id(),
            target: Some(TargetRef::Object(relic_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    // Resolve Kor Spiritdancer's Aura cast trigger (decline optional draw), then Ensoul Artifact.
    game = resolve_top(&game);
    if matches!(
        game.pending_decision().map(|d| d.frame()),
        Some(RuleFrame::OptionalEffect(_))
    ) {
        game = reply(
            &game,
            DecisionReply::OptionalEffect(OptionalEffectChoice::Decline),
        );
    }
    game = resolve_top(&game);
    let relic_chars = game
        .execution()
        .current_characteristics(relic_id)
        .unwrap()
        .unwrap();
    assert!(
        relic_chars.is_creature(),
        "Ensoul Artifact must add Creature card type to Blank Relic"
    );
    assert!(
        relic_chars.has_type(spellwake_engine::characteristics::CardType::Artifact),
        "Ensoul Artifact must preserve Artifact card type"
    );
    let relic_pt = relic_chars.power_toughness.as_ref().unwrap();
    assert_eq!(relic_pt.derived.power, 5.into());
    assert_eq!(relic_pt.derived.toughness, 5.into());

    // 3. Alice casts Shock targeting Bob -> DealsNoncombatDamage triggers Pyro Watcher -> Alice gains 2 life (22)!
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 8).id(),
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    game = resolve_top(&game);
    assert_eq!(life(&game, BOB), 18.into());
    assert_eq!(
        life(&game, ALICE),
        22.into(),
        "DealsNoncombatDamage trigger must gain 2 life when Shock damages Bob"
    );

    // 4. Advance to Turn 2 Bob's main phase (give Bob a fresh game or cast on Turn 1? Bob's Grizzly Bears is a creature spell,
    //    so test Deny the Divine cleanly in a focused subgame!).
    let mut game_deny = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: compile_card(
                    &vocab,
                    "Deny the Divine",
                    "Instant",
                    Some("{2}{U}"),
                    None,
                    "Counter target creature or enchantment spell. If that spell is countered this way, exile it instead of putting it into its owner's graveyard.",
                ),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: compile_card(
                    &vocab,
                    "Grizzly Bears",
                    "Creature \u{2014} Bear",
                    Some("{1}{G}"),
                    Some(("2", "2")),
                    "",
                ),
            },
        ],
        &[
            (ALICE, ManaType::Green, 1),
            (ALICE, ManaType::Blue, 1),
            (ALICE, ManaType::Colourless, 3),
        ],
        0,
    );
    let bear_spell_id = object(&game_deny, 2).id();
    game_deny = advance(
        &game_deny,
        ALICE,
        GameCommand::CastWithResources {
            spell: bear_spell_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let bear_entry = game_deny.execution().window().entries()[0].id();
    game_deny = advance(
        &game_deny,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game_deny, 1).id(),
            target: Some(TargetRef::Stack(bear_entry)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1), (ManaType::Colourless, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game_deny = resolve_top(&game_deny);
    assert_eq!(
        object(&game_deny, 2).zone(),
        ObjectZone::Exile,
        "Deny the Divine must exile the countered creature spell instead of putting it into graveyard"
    );
}

#[test]
fn stage4a_mega_wave_a4_2_divided_damage_draw_double_lose_flying_max_per_turn_and_possessive_owner()
{
    let vocab = test_vocab();

    // 1. Teferi's Ageless Insight (DrawMultiply with except_first_draw_step)
    let insight = compile_card(
        &vocab,
        "Teferi's Ageless Insight",
        "Legendary Enchantment",
        Some("{2}{U}{U}"),
        None,
        "You have no maximum hand size.\nIf you would draw a card except the first one you draw in each of your draw steps, draw two cards instead.",
    );
    // 2. Electrolyze (AnyTargetCounted + DamageTargetQuery::Divided + Draw)
    let electrolyze = compile_card(
        &vocab,
        "Electrolyze",
        "Instant",
        Some("{1}{U}{R}"),
        None,
        "Electrolyze deals 2 damage divided as you choose among one or two targets.\nDraw a card.",
    );
    // 3. Sky Tether (SubjectStaticRule::LoseKeywords)
    let sky_tether = compile_card(
        &vocab,
        "Sky Tether",
        "Enchantment \u{2014} Aura",
        Some("{W}"),
        None,
        "Enchant creature\nEnchanted creature has defender and loses flying.",
    );
    // 4. Pit Imp (ActivationRestriction::MaxTimesPerTurn(2))
    let pit_imp = compile_card(
        &vocab,
        "Pit Imp Test",
        "Creature \u{2014} Goblin",
        Some("{B}"),
        Some(("0", "1")),
        "Flying\n{B}: Pit Imp Test gets +1/+0 until end of turn. Activate no more than twice each turn.",
    );
    // 5. Misleading Motes (possessive TargetObject owner -> Library TopOrBottom)
    let motes = compile_card(
        &vocab,
        "Misleading Motes",
        "Instant",
        Some("{3}{U}"),
        None,
        "Target creature's owner puts it on their choice of the top or bottom of their library.",
    );
    let flier_small = compile_card(
        &vocab,
        "Small Flier",
        "Creature \u{2014} Elf",
        Some("{U}"),
        Some(("1", "1")),
        "Flying",
    );
    let flier_big = compile_card(
        &vocab,
        "Big Flier",
        "Creature \u{2014} Elf",
        Some("{2}{U}"),
        Some(("2", "2")),
        "Flying",
    );
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );

    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: insight,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: electrolyze,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: sky_tether,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: pit_imp,
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: motes,
            },
            SeedCard {
                card: CardId(6),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: flier_small,
            },
            SeedCard {
                card: CardId(7),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: flier_big,
            },
            SeedCard {
                card: CardId(8),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear,
            },
        ],
        &[
            (ALICE, ManaType::White, 1),
            (ALICE, ManaType::Blue, 2),
            (ALICE, ManaType::Black, 3),
            (ALICE, ManaType::Red, 1),
            (ALICE, ManaType::Colourless, 4),
        ],
        6,
    );

    // 1. Electrolyze divides 2 damage (1 to Bob, 1 to Small Flier) and draws 2 cards via Teferi's Ageless Insight!
    let small_flier_id = object(&game, 6).id();
    let hand_before_elec = hand_count(&game, ALICE);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 2).id(),
            target: None,
            payment: CastingPayment {
                permanent_targets: vec![TargetRef::Player(BOB), TargetRef::Object(small_flier_id)],
                target_division: vec![1, 1],
                mana: pay_mana(&[
                    (ManaType::Blue, 1),
                    (ManaType::Red, 1),
                    (ManaType::Colourless, 1),
                ]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        life(&game, BOB),
        19.into(),
        "Electrolyze must deal 1 divided damage to Bob"
    );
    assert_eq!(
        object(&game, 6).zone(),
        ObjectZone::Graveyard(BOB),
        "Electrolyze must kill Small Flier with 1 divided damage"
    );
    let hand_after_elec = hand_count(&game, ALICE);
    assert_eq!(
        hand_after_elec,
        hand_before_elec - 1 + 2,
        "Teferi's Ageless Insight must double Electrolyze's draw to 2 cards"
    );

    // 2. Sky Tether enchants Big Flier -> Big Flier gains defender and loses flying!
    use spellwake_engine::characteristics::KeywordAbility;
    let big_flier_id = object(&game, 7).id();
    assert!(
        game.execution()
            .current_characteristics(big_flier_id)
            .unwrap()
            .unwrap()
            .keywords
            .contains(&KeywordAbility::Flying)
    );
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 3).id(),
            target: Some(TargetRef::Object(big_flier_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    let tethered_chars = game
        .execution()
        .current_characteristics(big_flier_id)
        .unwrap()
        .unwrap();
    assert!(
        tethered_chars.keywords.contains(&KeywordAbility::Defender),
        "Sky Tether must grant defender"
    );
    assert!(
        !tethered_chars.keywords.contains(&KeywordAbility::Flying),
        "Sky Tether must suppress flying via LoseKeywords"
    );

    // 3. Pit Imp activates twice (+2/+0 -> 2/1), then 3rd activation is rejected by MaxPerTurn(2)!
    let imp_id = object(&game, 4).id();
    let imp_ab = first_activated_id(&game, 4);
    for _ in 0..2 {
        game = advance(
            &game,
            ALICE,
            GameCommand::ActivateUntargetedAbility {
                source: imp_id,
                ability: imp_ab,
                payment: pay_mana(&[(ManaType::Black, 1)]),
            },
        )
        .into_state();
        game = resolve_top(&game);
    }
    assert_eq!(
        game.execution()
            .current_characteristics(imp_id)
            .unwrap()
            .unwrap()
            .power_toughness
            .as_ref()
            .unwrap()
            .derived
            .power,
        2.into(),
        "Pit Imp must reach 2 power after two activations"
    );
    let third_try = game.advance(GameInput {
        basis: game.basis().clone(),
        actor: ALICE,
        command: GameCommand::ActivateUntargetedAbility {
            source: imp_id,
            ability: imp_ab,
            payment: pay_mana(&[(ManaType::Black, 1)]),
        },
    });
    assert!(
        third_try.is_err(),
        "Pit Imp's 3rd activation in one turn must be rejected by MaxPerTurn(2)"
    );

    // 4. Misleading Motes targets Bob's Grizzly Bears -> Bob chooses top/bottom -> Bear moves to Bob's library!
    let bear_id = object(&game, 8).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 5).id(),
            target: Some(TargetRef::Object(bear_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1), (ManaType::Colourless, 3)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    if let Some(pending) = game.pending_decision() {
        let dec_reply = match pending.frame() {
            RuleFrame::PromptChoice(_) => {
                DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![0]))
            }
            _ => DecisionReply::OptionIndex(0),
        };
        game = reply(&game, dec_reply);
    }
    assert_eq!(
        object(&game, 8).zone(),
        ObjectZone::Library(BOB),
        "Misleading Motes must put Bob's Grizzly Bears into Bob's library"
    );
}

#[test]
fn stage4a_mega_wave_a4_3_optional_fixed_target_colored_tax_repeatable_modal_gy_mv_and_alms_collector()
 {
    use spellwake_engine::mana::CastMode;

    let vocab = test_vocab();

    // 1. Conduct Electricity: mandatory target + trailing up-to-one target in FixedTargetClause.
    let conduct = compile_card(
        &vocab,
        "Conduct Electricity",
        "Instant",
        Some("{4}{R}"),
        None,
        "Conduct Electricity deals 6 damage to target creature and 2 damage to up to one target creature token.",
    );
    // 2. Andradite Leech: colored SpellCostModifier::IncreaseMana ({B} more for black spells).
    let leech = compile_card(
        &vocab,
        "Andradite Leech",
        "Creature \u{2014} Goblin",
        Some("{2}{B}"),
        Some(("2", "2")),
        "Black spells you cast cost {B} more to cast.",
    );
    let black_probe = compile_card(
        &vocab,
        "Black Probe",
        "Sorcery",
        Some("{B}"),
        None,
        "Draw a card.",
    );
    // 3. Verdant Confluence: Choose three, repeatable modes (allow_repeat: true).
    let confluence = compile_card(
        &vocab,
        "Verdant Confluence",
        "Sorcery",
        Some("{4}{G}{G}"),
        None,
        "Choose three. You may choose the same mode more than once.\n\
         \u{2022} Put two +1/+1 counters on target creature.\n\
         \u{2022} Return target permanent card from your graveyard to your hand.\n\
         \u{2022} Search your library for a basic land card, put it onto the battlefield tapped, then shuffle.",
    );
    // 4. Drown in the Loch compiles cleanly now that v2 IR preserves ZoneOwner::ItsController;
    //    ItsOwner graveyard comparisons must still fail closed (never conflated with ItsController).
    let _drown_in_the_loch = compile_card(
        &vocab,
        "Drown in the Loch",
        "Instant",
        Some("{U}{B}"),
        None,
        "Choose one \u{2014}\n\
         \u{2022} Counter target spell with mana value less than or equal to the number of cards in its controller's graveyard.\n\
         \u{2022} Destroy target creature with mana value less than or equal to the number of cards in its controller's graveyard.",
    );
    assert!(
        try_compile_card(
            &vocab,
            "Owner Graveyard Comparison Probe",
            "Instant",
            Some("{U}{B}"),
            None,
            "Destroy target creature with mana value less than or equal to the number of cards in its owner's graveyard.",
        )
        .is_err(),
        "ItsOwner graveyard comparison must remain fail-closed (never conflating ItsOwner with ItsController)"
    );
    // 5. Alms Collector: StaticDrawRule::SplitOpponentsMultipleDraw.
    let alms = compile_card(
        &vocab,
        "Alms Collector",
        "Creature \u{2014} Elf",
        Some("{3}{W}"),
        Some(("3", "4")),
        "Flash\nIf an opponent would draw two or more cards, instead you and that player each draw a card.",
    );
    let inspiration = compile_card(
        &vocab,
        "Inspiration",
        "Instant",
        Some("{3}{U}"),
        None,
        "Target player draws two cards.",
    );
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let big_wurm = compile_card(
        &vocab,
        "Craw Wurm",
        "Creature \u{2014} Bear",
        Some("{4}{G}{G}"),
        Some(("6", "4")),
        "",
    );
    let mountain = compile_card(
        &vocab,
        "Mountain",
        "Basic Land \u{2014} Mountain",
        None,
        None,
        "",
    );

    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: conduct,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: leech,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: black_probe,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: confluence,
            },
            SeedCard {
                card: CardId(6),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: alms,
            },
            SeedCard {
                card: CardId(7),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(8),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: big_wurm,
            },
            SeedCard {
                card: CardId(9),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear,
            },
            SeedCard {
                card: CardId(10),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: mountain,
            },
            SeedCard {
                card: CardId(11),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: inspiration,
            },
        ],
        &[
            (ALICE, ManaType::Red, 1),
            (ALICE, ManaType::Black, 4),
            (ALICE, ManaType::Green, 2),
            (ALICE, ManaType::Blue, 2),
            (ALICE, ManaType::Colourless, 11),
        ],
        6,
    );

    // 1. Cast Conduct Electricity with ONLY 1 fixed target (skipping trailing up-to-one creature token).
    let wurm_id = object(&game, 8).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: None,
            payment: CastingPayment {
                slot_targets: vec![vec![TargetRef::Object(wurm_id)], vec![]],
                mana: pay_mana(&[(ManaType::Red, 1), (ManaType::Colourless, 4)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 8).zone(),
        ObjectZone::Graveyard(BOB),
        "Conduct Electricity with 1 target must kill Bob's 6/4 Craw Wurm while skipping optional token target"
    );

    // 2. Andradite Leech taxes Alice's black spell by an extra {B}: paying {B} fails, paying {B}{B} succeeds.
    let probe_id = object(&game, 3).id();
    let cheap_try = game.advance(GameInput {
        basis: game.basis().clone(),
        actor: ALICE,
        command: GameCommand::CastWithResources {
            spell: probe_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1)]),
                ..Default::default()
            },
        },
    });
    assert!(
        cheap_try.is_err(),
        "Andradite Leech must reject paying only {{B}} for a {{B}} black spell"
    );
    let alice_hand_before_probe = hand_count(&game, ALICE);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: probe_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        hand_count(&game, ALICE),
        alice_hand_before_probe,
        "Black Probe cast for {{B}}{{B}} must resolve and draw a card"
    );

    // 3. Verdant Confluence: pick mode 0 three times on Alice's Grizzly Bears -> 6 +1/+1 counters (8/8)!
    let alice_bear_id = object(&game, 7).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 4).id(),
            target: None,
            payment: CastingPayment {
                modes: vec![
                    CastMode {
                        mode: 0,
                        target: Some(TargetRef::Object(alice_bear_id)),
                        targets: Vec::new(),
                    },
                    CastMode {
                        mode: 0,
                        target: Some(TargetRef::Object(alice_bear_id)),
                        targets: Vec::new(),
                    },
                    CastMode {
                        mode: 0,
                        target: Some(TargetRef::Object(alice_bear_id)),
                        targets: Vec::new(),
                    },
                ],
                mana: pay_mana(&[(ManaType::Green, 2), (ManaType::Colourless, 4)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        game.execution()
            .current_characteristics(alice_bear_id)
            .unwrap()
            .unwrap()
            .power_toughness
            .as_ref()
            .unwrap()
            .derived
            .power,
        8.into(),
        "Verdant Confluence choosing mode 0 three times must buff 2/2 Bear to 8/8"
    );

    // 5. Alms Collector: Alice casts Inspiration targeting Bob (Bob would draw 2 cards) ->
    //    Alms Collector replaces it so Alice draws 1 card and Bob draws 1 card!
    let alice_hand_pre = hand_count(&game, ALICE);
    let bob_hand_pre = hand_count(&game, BOB);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 11).id(),
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1), (ManaType::Colourless, 3)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        hand_count(&game, ALICE),
        alice_hand_pre,
        "Alms Collector must draw Alice 1 card (net 0 after casting Inspiration)"
    );
    assert_eq!(
        hand_count(&game, BOB),
        bob_hand_pre + 1,
        "Alms Collector must replace Bob's draw-2 with draw-1"
    );
}

#[test]
fn stage4a_mega_wave_a4_4_syncopate_ground_seal_curse_of_the_swine_favored_hoplite_and_jeskas_will()
{
    use spellwake_engine::mana::CastMode;

    let vocab = test_vocab();

    // 1. Syncopate: Unless(CounterSpell) + IfPrevious(Exile) fusion.
    let syncopate = compile_card(
        &vocab,
        "Syncopate",
        "Instant",
        Some("{X}{U}"),
        None,
        "Counter target spell unless its controller pays {X}. If that spell is countered this way, exile it instead of putting it into its owner's graveyard.",
    );
    // 2. Ground Seal: StaticRestriction::PreventGraveyardTargeting.
    let ground_seal = compile_card(
        &vocab,
        "Ground Seal",
        "Enchantment",
        Some("{1}{G}"),
        None,
        "When Ground Seal enters, draw a card.\nCards in graveyards can't be the targets of spells or abilities.",
    );
    let gy_exile = compile_card(
        &vocab,
        "Cremate Test",
        "Instant",
        Some("{B}"),
        None,
        "Exile target card from a graveyard.",
    );
    // 3. Curse of the Swine: DestroyedPermanentControllers token creation under exiled creature's controller.
    let curse_swine = compile_card(
        &vocab,
        "Curse of the Swine",
        "Sorcery",
        Some("{X}{U}{U}"),
        None,
        "Exile X target creatures. For each creature exiled this way, its controller creates a 2/2 green Bear creature token.",
    );
    // 4. Favored Hoplite: Heroic puts +1/+1 counter and prevents all damage dealt to it this turn.
    let hoplite = compile_card(
        &vocab,
        "Favored Hoplite",
        "Creature \u{2014} Elf",
        Some("{W}"),
        Some(("1", "2")),
        "Heroic \u{2014} Whenever you cast a spell that targets Favored Hoplite, put a +1/+1 counter on Favored Hoplite and prevent all damage that would be dealt to it this turn.",
    );
    let bolt = compile_card(
        &vocab,
        "Lightning Bolt",
        "Instant",
        Some("{R}"),
        None,
        "Lightning Bolt deals 3 damage to any target.",
    );
    // 5. Jeska's Will: modal AddMana target patching (`Add {R} for each card in target opponent's hand`).
    let jeskas_will = compile_card(
        &vocab,
        "Jeska's Will",
        "Sorcery",
        Some("{2}{R}"),
        None,
        "Choose one. If you control a commander as you cast this spell, you may choose both instead.\n\
         \u{2022} Add {R} for each card in target opponent's hand.\n\
         \u{2022} Exile the top three cards of your library. You may play them this turn.",
    );
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let mountain = compile_card(
        &vocab,
        "Mountain",
        "Basic Land \u{2014} Mountain",
        None,
        None,
        "",
    );

    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: syncopate,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: ground_seal,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: gy_exile,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: curse_swine,
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: hoplite,
            },
            SeedCard {
                card: CardId(6),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bolt.clone(),
            },
            SeedCard {
                card: CardId(7),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: jeskas_will,
            },
            SeedCard {
                card: CardId(8),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(9),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: mountain.clone(),
            },
            SeedCard {
                card: CardId(10),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: mountain.clone(),
            },
            SeedCard {
                card: CardId(11),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: mountain,
            },
            SeedCard {
                card: CardId(12),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bolt,
            },
        ],
        &[
            (ALICE, ManaType::Blue, 3),
            (ALICE, ManaType::Black, 1),
            (ALICE, ManaType::Red, 3),
            (ALICE, ManaType::Colourless, 6),
        ],
        6,
    );

    // 1. Ground Seal rejects targeting Bob's Mountain (#9) in graveyard.
    let gy_card_id = object(&game, 9).id();
    let gy_try = game.advance(GameInput {
        basis: game.basis().clone(),
        actor: ALICE,
        command: GameCommand::CastWithResources {
            spell: object(&game, 3).id(),
            target: Some(TargetRef::Object(gy_card_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1)]),
                ..Default::default()
            },
        },
    });
    assert!(
        gy_try.is_err(),
        "Ground Seal must reject targeting cards in graveyards"
    );

    // 2. Curse of the Swine (X=1) exiles Bob's Grizzly Bears (#8) and gives Bob a 2/2 Bear token!
    let bob_bear_id = object(&game, 8).id();
    let bob_bf_before = game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Battlefield && o.controller() == Some(BOB))
        .count();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 4).id(),
            target: None,
            payment: CastingPayment {
                chosen_x: Some(1.into()),
                permanent_targets: vec![TargetRef::Object(bob_bear_id)],
                mana: pay_mana(&[(ManaType::Blue, 2), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 8).zone(),
        ObjectZone::Exile,
        "Curse of the Swine must exile Bob's Grizzly Bears"
    );
    let bob_bf_after = game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Battlefield && o.controller() == Some(BOB))
        .count();
    assert_eq!(
        bob_bf_after, bob_bf_before,
        "Curse of the Swine must create a 2/2 Bear token under Bob's control to replace his exiled Bear"
    );

    // 3. Favored Hoplite targeted by Alice's Lightning Bolt -> Heroic resolves FIRST (+1/+1 counter + prevent all damage this turn),
    //    so Lightning Bolt deals 0 damage and Favored Hoplite survives as a 2/3!
    let hoplite_id = object(&game, 5).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 6).id(),
            target: Some(TargetRef::Object(hoplite_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    // Resolve Heroic trigger, then resolve Lightning Bolt.
    game = resolve_top(&game);
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 5).zone(),
        ObjectZone::Battlefield,
        "Favored Hoplite's Heroic prevention must save it from Lightning Bolt"
    );
    assert_eq!(
        game.execution()
            .current_characteristics(hoplite_id)
            .unwrap()
            .unwrap()
            .power_toughness
            .as_ref()
            .unwrap()
            .derived
            .power,
        2.into(),
        "Favored Hoplite must be 2/3 after Heroic counter"
    );

    // 4. Syncopate (X=2) counters Alice's own Lightning Bolt (#12) on the stack when Alice declines to pay {2},
    //    sending Lightning Bolt to EXILE instead of graveyard!
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 12).id(),
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let bolt_on_stack = game.execution().window().entries()[0].id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: Some(TargetRef::Stack(bolt_on_stack)),
            payment: CastingPayment {
                chosen_x: Some(2.into()),
                mana: pay_mana(&[(ManaType::Blue, 1), (ManaType::Colourless, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    if game.pending_decision().is_some() {
        game = reply(
            &game,
            DecisionReply::ResolutionPayment(ResolutionPaymentReply::Decline),
        );
    }
    assert_eq!(
        object(&game, 12).zone(),
        ObjectZone::Exile,
        "Syncopate must exile the countered spell instead of putting it into graveyard"
    );

    // 5. Jeska's Will mode 0 targets Bob (2 cards in hand) -> adds {R}{R} to Alice's mana pool!
    let red_before = game.execution().mana(ALICE, ManaType::Red);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 7).id(),
            target: None,
            payment: CastingPayment {
                modes: vec![CastMode {
                    mode: 0,
                    target: Some(TargetRef::Player(BOB)),
                    targets: Vec::new(),
                }],
                mana: pay_mana(&[(ManaType::Red, 1), (ManaType::Colourless, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        game.execution().mana(ALICE, ManaType::Red),
        red_before.minus(&1.into()).plus(&2.into()),
        "Jeska's Will mode 0 must add {{R}} for each of Bob's 2 cards in hand"
    );
}

#[test]
fn stage4a_mega_wave_a4_5_strive_optional_additional_cost_vorinclex_attached_host_and_greatest_power()
 {
    let vocab = test_vocab();

    // 1. Strive: Blinding Flare (per_extra_target_cost = {R})
    let blinding_flare = compile_card(
        &vocab,
        "Blinding Flare",
        "Sorcery",
        Some("{R}"),
        None,
        "Strive \u{2014} This spell costs {R} more to cast for each target beyond the first.\nAny number of target creatures can't block this turn.",
    );
    assert!(
        blinding_flare.per_extra_target_cost.is_some(),
        "Strive must lower into Program::per_extra_target_cost"
    );

    // 2. Optional Additional Cost: Voltage Surge (KickerExtra sacrifice artifact -> 4 damage vs 2 damage)
    let voltage_surge = compile_card(
        &vocab,
        "Voltage Surge",
        "Instant",
        Some("{R}"),
        None,
        "As an additional cost to cast this spell, you may sacrifice an artifact.\nVoltage Surge deals 2 damage to target creature or planeswalker. If this spell's additional cost was paid, Voltage Surge deals 4 damage instead.",
    );
    assert!(
        !voltage_surge.additional_cast_costs.is_empty(),
        "Voltage Surge must lower optional additional cost into AdditionalCastCost"
    );

    // 3. ATTACHED_TO_HOST: Golem-Skin Gauntlets (+1/+0 per Equipment attached to equipped creature)
    let gauntlets = compile_card(
        &vocab,
        "Golem-Skin Gauntlets",
        "Artifact \u{2014} Equipment",
        Some("{1}"),
        None,
        "Equipped creature gets +1/+0 for each Equipment attached to it.\nEquip {2}",
    );
    let short_sword = compile_card(
        &vocab,
        "Short Sword",
        "Artifact \u{2014} Equipment",
        Some("{1}"),
        None,
        "Equipped creature gets +1/+1.\nEquip {1}",
    );

    // 4. Vorinclex, Monstrous Raider: HalveOpponentCounters parsed & lowered
    let vorinclex = compile_card(
        &vocab,
        "Vorinclex, Monstrous Raider",
        "Legendary Creature \u{2014} Beast",
        Some("{4}{G}{G}"),
        Some(("6", "6")),
        "Trample, haste\nIf you would put one or more counters on a permanent or player, put twice that many of each of those kinds of counters on that permanent or player instead.\nIf an opponent would put one or more counters on a permanent or player, they put half that many of each of those kinds of counters on that permanent or player instead, rounded down.",
    );

    // 5. GREATEST_POWER: Triumph of Gerrard (Saga I, II -> +1/+1 counter on target creature you control with greatest power)
    let grow_greatest = compile_card(
        &vocab,
        "Champion's Favor",
        "Sorcery",
        Some("{G}"),
        None,
        "Put two +1/+1 counters on target creature you control with the greatest power.",
    );

    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let hill_giant = compile_card(
        &vocab,
        "Hill Giant",
        "Creature \u{2014} Giant",
        Some("{3}{R}"),
        Some(("3", "3")),
        "",
    );
    let relic = compile_card(&vocab, "Darksteel Relic", "Artifact", Some("{0}"), None, "");

    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: blinding_flare,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: voltage_surge,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: gauntlets,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: short_sword,
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(6),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: hill_giant,
            },
            SeedCard {
                card: CardId(7),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: relic,
            },
            SeedCard {
                card: CardId(8),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: vorinclex,
            },
            SeedCard {
                card: CardId(9),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear,
            },
            SeedCard {
                card: CardId(10),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: grow_greatest,
            },
        ],
        &[
            (ALICE, ManaType::Red, 5),
            (ALICE, ManaType::Green, 2),
            (ALICE, ManaType::Colourless, 5),
        ],
        4,
    );

    // A. Equip Short Sword (#4) and Golem-Skin Gauntlets (#3) to Alice's Bear (#5):
    //    Bear starts 2/2 -> +1/+1 from Short Sword + +2/+0 (2 Equipment attached to host!) = 5/3!
    let bear_id = object(&game, 5).id();
    let short_sword_id = object(&game, 4).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateAbility {
            source: short_sword_id,
            ability: first_activated_id(&game, 4),
            target: TargetRef::Object(bear_id),
            payment: pay_mana(&[(ManaType::Colourless, 1)]),
        },
    )
    .into_state();
    game = resolve_top(&game);

    let gauntlets_id = object(&game, 3).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateAbility {
            source: gauntlets_id,
            ability: first_activated_id(&game, 3),
            target: TargetRef::Object(bear_id),
            payment: pay_mana(&[(ManaType::Colourless, 2)]),
        },
    )
    .into_state();
    game = resolve_top(&game);
    let bear_pt = game
        .execution()
        .current_characteristics(bear_id)
        .unwrap()
        .unwrap()
        .power_toughness
        .as_ref()
        .unwrap()
        .derived
        .clone();
    assert_eq!(
        bear_pt.power,
        5.into(),
        "Golem-Skin Gauntlets ATTACHED_TO_HOST must grant +2/+0 for 2 attached Equipment (2 base + 1 Short Sword + 2 Gauntlets = 5)"
    );
    assert_eq!(bear_pt.toughness, 3.into());

    // B. Champion's Favor (GREATEST_POWER): Hill Giant (#6, power 3) is ILLEGAL target while Bear (#5) has power 5!
    //    Targeting Bear (#5) succeeds AND Bob's Vorinclex (#8) halves 2 counters -> 1 counter (Bear becomes 6/4)!
    let giant_id = object(&game, 6).id();
    let bad_greatest = game.advance(GameInput {
        basis: game.basis().clone(),
        actor: ALICE,
        command: GameCommand::CastWithResources {
            spell: object(&game, 10).id(),
            target: Some(TargetRef::Object(giant_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1)]),
                ..Default::default()
            },
        },
    });
    assert!(
        bad_greatest.is_err(),
        "GREATEST_POWER must reject Hill Giant (power 3) when Bear has power 5"
    );
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 10).id(),
            target: Some(TargetRef::Object(bear_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    let bear_pt_after = game
        .execution()
        .current_characteristics(bear_id)
        .unwrap()
        .unwrap()
        .power_toughness
        .as_ref()
        .unwrap()
        .derived
        .clone();
    assert_eq!(
        bear_pt_after.power,
        6.into(),
        "Bob's Vorinclex (HalveOpponentCounters) must halve Alice's two +1/+1 counters to 1 (5 -> 6 power)"
    );

    // C. Strive: Blinding Flare targeting BOTH of Bob's creatures (#8 and #9) requires {R}{R} (1 base + 1 extra);
    //    paying only {R} must fail, paying {R}{R} must succeed!
    let bob_v_id = object(&game, 8).id();
    let bob_bear_id = object(&game, 9).id();
    let underpaid_strive = game.advance(GameInput {
        basis: game.basis().clone(),
        actor: ALICE,
        command: GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: None,
            payment: CastingPayment {
                permanent_targets: vec![
                    TargetRef::Object(bob_v_id),
                    TargetRef::Object(bob_bear_id),
                ],
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    });
    assert!(
        underpaid_strive.is_err(),
        "Strive must reject casting Blinding Flare with 2 targets for only {{R}}"
    );
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: None,
            payment: CastingPayment {
                permanent_targets: vec![
                    TargetRef::Object(bob_v_id),
                    TargetRef::Object(bob_bear_id),
                ],
                mana: pay_mana(&[(ManaType::Red, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(object(&game, 1).zone(), ObjectZone::Graveyard(ALICE));

    // D. Optional Additional Cost: Voltage Surge sacrificing Darksteel Relic (#7) deals 4 damage to Hill Giant (#6, 3/3) and kills it!
    let relic_id = object(&game, 7).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 2).id(),
            target: Some(TargetRef::Object(giant_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                additional: [(0, 1.into())].into_iter().collect(),
                objects: vec![CastResource::ExtraCost(relic_id)],
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 7).zone(),
        ObjectZone::Graveyard(ALICE),
        "Voltage Surge optional additional cost must sacrifice Darksteel Relic"
    );
    assert_eq!(
        object(&game, 6).zone(),
        ObjectZone::Graveyard(ALICE),
        "Voltage Surge with additional cost paid must deal 4 damage and destroy 3/3 Hill Giant"
    );
}

#[test]
fn stage4a_mega_wave_a4_6_coven_distinct_names_exert_filtered_entered_and_multi_zone_any_number() {
    let vocab = test_vocab();

    // 1. Coven (ControlledDistinctCreaturePowers): Might of the Old Ways
    let might = compile_card(
        &vocab,
        "Might of the Old Ways",
        "Instant",
        Some("{1}{G}"),
        None,
        "Target creature gets +2/+2 until end of turn.\nCoven \u{2014} Then if you control three or more creatures with different powers, draw a card.",
    );

    // 2. FilteredEnteredThisTurn: Swordsworn Cavalier (Knight entered this turn -> first strike)
    let cavalier = compile_card(
        &vocab,
        "Swordsworn Cavalier",
        "Creature \u{2014} Human Knight",
        Some("{1}{W}"),
        Some(("2", "2")),
        "This creature has first strike as long as another Knight entered the battlefield under your control this turn.",
    );
    let squire = compile_card(
        &vocab,
        "Silver Knight",
        "Creature \u{2014} Human Knight",
        Some("{W}"),
        Some(("1", "1")),
        "",
    );

    // 3. ControlledDistinctNames: check distinct names (2 Bears + 1 Elf = 2 distinct names, NOT 3!)
    let distinct_check = compile_card(
        &vocab,
        "Unique Census",
        "Sorcery",
        Some("{W}"),
        None,
        "If you control three or more creatures with different names, you gain 5 life.",
    );

    // 4. MayExertOnAttack: Vizier of the True (exert on attack + whenever you exert a creature, tap target creature)
    let vizier = compile_card(
        &vocab,
        "Vizier of the True",
        "Creature \u{2014} Human",
        Some("{3}{W}"),
        Some(("3", "2")),
        "You may exert this creature as it attacks.\nWhenever you exert a creature, tap target creature an opponent controls.",
    );
    assert!(
        vizier.triggered.len() >= 2,
        "Vizier of the True must lower MayExertOnAttack into a self-attacks trigger alongside its exert trigger"
    );

    // 5. SearchSource::MultiZone + any_number: Sowing Salt compiles cleanly!
    let sowing_salt = compile_card(
        &vocab,
        "Sowing Salt",
        "Sorcery",
        Some("{2}{R}{R}"),
        None,
        "Exile target nonbasic land. Search its controller's graveyard, hand, and library for all cards with the same name as that land and exile them. Then that player shuffles.",
    );
    assert!(
        matches!(
            sowing_salt.kind,
            spellwake_engine::program::ProgramKind::Spell(_)
        ),
        "Sowing Salt must lower cleanly with MultiZone + any_number search"
    );

    // 6. SearchPairConstraint::DifferentNames: Reach the Horizon compiles cleanly!
    let reach_horizon = compile_card(
        &vocab,
        "Reach the Horizon",
        "Sorcery",
        Some("{3}{G}"),
        None,
        "Search your library for up to two basic land cards with different names, put them onto the battlefield tapped, then shuffle.",
    );
    assert!(
        matches!(
            reach_horizon.kind,
            spellwake_engine::program::ProgramKind::Spell(_)
        ),
        "Reach the Horizon must lower cleanly with SearchPairConstraint::DifferentNames"
    );

    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let giant = compile_card(
        &vocab,
        "Hill Giant",
        "Creature \u{2014} Giant",
        Some("{3}{R}"),
        Some(("3", "3")),
        "",
    );

    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: might.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: might,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: cavalier,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: squire,
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(6),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear,
            },
            SeedCard {
                card: CardId(7),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: distinct_check.clone(),
            },
            SeedCard {
                card: CardId(8),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: distinct_check,
            },
            SeedCard {
                card: CardId(9),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: giant,
            },
        ],
        &[
            (ALICE, ManaType::White, 4),
            (ALICE, ManaType::Green, 4),
            (ALICE, ManaType::Red, 1),
            (ALICE, ManaType::Colourless, 8),
        ],
        6,
    );

    // A. Before another Knight enters this turn, Swordsworn Cavalier (#3, 2/2) does NOT have first strike.
    let cavalier_id = object(&game, 3).id();
    assert!(
        !game
            .execution()
            .current_characteristics(cavalier_id)
            .unwrap()
            .unwrap()
            .has_keyword(spellwake_engine::characteristics::KeywordAbility::FirstStrike),
        "Swordsworn Cavalier must NOT have first strike before another Knight enters this turn"
    );

    // B. ControlledDistinctNames: Alice controls 3 creatures (Cavalier, Bear #5, Bear #6),
    //    which is only 2 DISTINCT names! Casting Unique Census (#7) must NOT gain 5 life!
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 7).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        life(&game, ALICE),
        20.into(),
        "ControlledDistinctNames must count 2 distinct names (Cavalier + 2x Grizzly Bears), NOT 3"
    );

    // C. Cast Silver Knight (#4, 1/1 Knight) -> NOW:
    //    (1) Another Knight entered this turn -> Swordsworn Cavalier (#3) gains FIRST STRIKE!
    //    (2) Alice controls 3 distinct names (Cavalier, Grizzly Bears, Silver Knight) -> Unique Census (#8) gains 5 life (20 -> 25)!
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 4).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert!(
        game.execution()
            .current_characteristics(cavalier_id)
            .unwrap()
            .unwrap()
            .has_keyword(spellwake_engine::characteristics::KeywordAbility::FirstStrike),
        "Swordsworn Cavalier (FilteredEnteredThisTurn) must gain first strike after Silver Knight enters this turn"
    );
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 8).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        life(&game, ALICE),
        25.into(),
        "ControlledDistinctNames must now see 3 distinct names and gain 5 life (20 -> 25)"
    );

    // D. Coven (ControlledDistinctCreaturePowers):
    //    Currently Alice controls powers {1, 2, 2, 2} = ONLY 2 distinct powers!
    //    Cast Might of the Old Ways (#1) targeting Silver Knight (#4, 1/1 -> 3/3):
    //    NOW powers are {3, 2, 2, 2} -> still ONLY 2 distinct powers -> NO card drawn!
    let hand_before_coven1 = game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Hand(ALICE))
        .count();
    let knight_id = object(&game, 4).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: Some(TargetRef::Object(knight_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    let hand_after_coven1 = game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Hand(ALICE))
        .count();
    assert_eq!(
        hand_after_coven1,
        hand_before_coven1 - 1,
        "Coven must NOT draw when Alice only has 2 distinct powers (3 and 2)"
    );

    //    Now cast Might of the Old Ways (#2) targeting Bear #5 (2/2 -> 4/4):
    //    Powers are now {3, 4, 2, 2} = 3 DISTINCT POWERS -> Coven triggers and draws 1 card!
    let bear5_id = object(&game, 5).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 2).id(),
            target: Some(TargetRef::Object(bear5_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    let hand_after_coven2 = game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Hand(ALICE))
        .count();
    assert_eq!(
        hand_after_coven2, hand_after_coven1,
        "Coven must draw 1 card when Alice has 3 distinct powers (2, 3, and 4)"
    );
}

#[test]
fn stage4a_mega_wave_a4_7_leveler_damage_dealt_flip_commander_gy_cast_and_not_enchanted() {
    let vocab = test_vocab();

    // 1. Leveler band lowering: Student of Warfare (LEVEL 2-6 -> 3/3 First strike; LEVEL 7+ -> 4/4 Double strike)
    let student = compile_card(
        &vocab,
        "Student of Warfare",
        "Creature \u{2014} Human Knight",
        Some("{W}"),
        Some(("1", "1")),
        "Level up {W}\nLEVEL 2-6\n3/3\nFirst strike\nLEVEL 7+\n4/4\nDouble strike",
    );
    assert!(
        student.static_conditions.len() >= 2,
        "Leveler must lower both LEVEL 2-6 and LEVEL 7+ bands with static source conditions"
    );

    // 2. DamageDealtThisResolution: Corrupt (deals damage equal to Swamps you control; gain life equal to damage dealt)
    let corrupt = compile_card(
        &vocab,
        "Corrupt",
        "Sorcery",
        Some("{5}{B}"),
        None,
        "Corrupt deals damage to any target equal to the number of Swamps you control. You gain life equal to the damage dealt this way.",
    );

    // 3. Program::can_be_commander: Teferi, Temporal Archmage-style static flag
    let commander_pw = compile_card(
        &vocab,
        "Commander Sage",
        "Legendary Creature \u{2014} Human",
        Some("{2}{U}"),
        Some(("2", "2")),
        "Commander Sage can be your commander.",
    );
    assert!(
        commander_pw.can_be_commander,
        "CanBeCommander static flag must set Program::can_be_commander"
    );

    // 4. GraveyardSelfCast::WithAlternativeCost: Raffine's Guidance
    let guidance = compile_card(
        &vocab,
        "Raffine's Guidance",
        "Enchantment \u{2014} Aura",
        Some("{W}"),
        None,
        "Enchant creature\nEnchanted creature gets +1/+1.\nYou may cast this card from your graveyard by paying {2}{W} rather than paying its mana cost.",
    );
    assert!(
        matches!(
            guidance.graveyard_self_cast,
            Some(spellwake_engine::program::GraveyardSelfCast::WithAlternativeCost { .. })
        ),
        "Raffine's Guidance must lower into GraveyardSelfCast::WithAlternativeCost"
    );

    // 5. NOT_ENCHANTED: Winds of Rath (destroys unenchanted creatures, spares enchanted ones!)
    let winds = compile_card(
        &vocab,
        "Winds of Rath",
        "Sorcery",
        Some("{3}{W}{W}"),
        None,
        "Destroy all creatures that aren't enchanted. They can't be regenerated.",
    );

    // 6. ScheduleDelayedEventTrigger { bind_target: true }: Cryptek-style delayed dies trigger
    let cryptek = compile_card(
        &vocab,
        "Cryptek",
        "Artifact Creature \u{2014} Human",
        Some("{3}{B}"),
        Some(("3", "3")),
        "{1}{B}, {T}: Choose another target artifact creature you control. When that creature dies this turn, return it to the battlefield tapped under your control.",
    );
    assert_eq!(
        cryptek.activated.len(),
        1,
        "Cryptek must lower its target-bound delayed dies trigger without PhantomTarget"
    );

    // 7. Conditional inline activation cost reduction: Esquire of the King
    let esquire = compile_card(
        &vocab,
        "Esquire of the King",
        "Creature \u{2014} Human Soldier",
        Some("{W}"),
        Some(("1", "1")),
        "{4}{W}, {T}: Creatures you control get +1/+1 until end of turn. This ability costs {2} less to activate if you control a legendary creature.",
    );
    assert!(
        !esquire.activation_tables.cost_reductions.is_empty(),
        "Esquire of the King must lower its conditional activation cost reduction"
    );

    let swamp = compile_card(
        &vocab,
        "Swamp",
        "Basic Land \u{2014} Swamp",
        None,
        None,
        "{T}: Add {B}.",
    );
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let giant = compile_card(
        &vocab,
        "Hill Giant",
        "Creature \u{2014} Giant",
        Some("{3}{R}"),
        Some(("3", "3")),
        "",
    );
    let aura = compile_card(
        &vocab,
        "Holy Strength",
        "Enchantment \u{2014} Aura",
        Some("{W}"),
        None,
        "Enchant creature\nEnchanted creature gets +1/+2.",
    );

    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: swamp.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: swamp.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: swamp,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: corrupt,
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear,
            },
            SeedCard {
                card: CardId(6),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: giant,
            },
            SeedCard {
                card: CardId(7),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: aura,
            },
            SeedCard {
                card: CardId(8),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: winds,
            },
        ],
        &[
            (ALICE, ManaType::Black, 2),
            (ALICE, ManaType::White, 4),
            (ALICE, ManaType::Colourless, 10),
        ],
        5,
    );

    // Live gameplay test A: Corrupt with 3 Swamps deals 3 damage to Bob AND heals Alice by 3!
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 4).id(),
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1), (ManaType::Colourless, 5)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        life(&game, BOB),
        17.into(),
        "Corrupt with 3 Swamps must deal 3 damage to Bob"
    );
    assert_eq!(
        life(&game, ALICE),
        23.into(),
        "Corrupt must gain Alice life equal to DamageDealtThisResolution (3)"
    );

    // Live gameplay test B: Enchant Alice's Bear (#5) with Holy Strength (#7), then cast Winds of Rath (#8):
    // Bob's unenchanted Hill Giant (#6) must be destroyed while Alice's enchanted Bear (#5) survives!
    let bear_id = object(&game, 5).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 7).id(),
            target: Some(TargetRef::Object(bear_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);

    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 8).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 2), (ManaType::Colourless, 3)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 5).zone(),
        ObjectZone::Battlefield,
        "Winds of Rath must spare Alice's enchanted Grizzly Bears"
    );
    assert_eq!(
        object(&game, 6).zone(),
        ObjectZone::Graveyard(BOB),
        "Winds of Rath must destroy Bob's unenchanted Hill Giant"
    );
}

#[test]
fn stage4a_mega_wave_a4_8_dynamic_mv_distinct_mv_flashback_filter_and_self_damage() {
    let vocab = test_vocab();

    // Verify compilation and validation of headline Mega-Wave A4-8 cards across categories.
    for (name, type_line, mana, pt, oracle) in [
        (
            "Torment of Scarabs",
            "Enchantment \u{2014} Aura Curse",
            Some("{3}{B}"),
            None,
            "Enchant player\nAt the beginning of enchanted player's upkeep, that player loses 3 life unless they sacrifice a nonland permanent of their choice or discard a card.",
        ),
        (
            "Erosion",
            "Enchantment \u{2014} Aura",
            Some("{U}{U}{U}"),
            None,
            "Enchant land\nAt the beginning of the upkeep of enchanted land's controller, destroy that land unless that player pays {1} or 1 life.",
        ),
        (
            "Pyromancer Ascension",
            "Enchantment",
            Some("{1}{R}"),
            None,
            "Whenever you cast an instant or sorcery spell that has the same name as a card in your graveyard, you may put a quest counter on this enchantment.\nWhenever you cast an instant or sorcery spell while this enchantment has two or more quest counters on it, you may copy that spell. You may choose new targets for the copy.",
        ),
        (
            "Containment Priest",
            "Creature \u{2014} Human Cleric",
            Some("{1}{W}"),
            Some(("2", "2")),
            "Flash\nIf a nontoken creature would enter and it wasn't cast, exile it instead.",
        ),
        (
            "Warbringer",
            "Creature \u{2014} Orc Berserker",
            Some("{3}{R}"),
            Some(("3", "3")),
            "Dash costs you pay cost {2} less (as long as this creature is on the battlefield).\nDash {2}{R}",
        ),
        (
            "Pollywog Symbiote",
            "Creature \u{2014} Frog",
            Some("{1}{U}"),
            Some(("1", "3")),
            "Each creature spell you cast costs {1} less to cast if it has mutate.\nWhenever you cast a creature spell, if it has mutate, draw a card, then discard a card.",
        ),
        (
            "Shifting Woodland",
            "Land",
            None,
            None,
            "This land enters tapped unless you control a Forest.\n{T}: Add {G}.\nDelirium \u{2014} {2}{G}{G}: This land becomes a copy of target permanent card in your graveyard until end of turn. Activate only if there are four or more card types among cards in your graveyard.",
        ),
        (
            "Mizzix of the Izmagnus",
            "Legendary Creature \u{2014} Goblin Wizard",
            Some("{2}{U}{R}"),
            Some(("2", "2")),
            "Whenever you cast an instant or sorcery spell with mana value greater than the number of experience counters you have, you get an experience counter.\nInstant and sorcery spells you cast cost {1} less to cast for each experience counter you have.",
        ),
    ] {
        let prog = compile_card(&vocab, name, type_line, mana, pt, oracle);
        assert!(
            prog.validate(&vocab).is_ok(),
            "{name} must validate cleanly in Mega-Wave A4-8"
        );
    }

    // Stage 4B B1: Frostpyre Arcanist now compiles cleanly with self_spell: true cost reduction,
    // and Berserk Murlodont now compiles cleanly with unambiguous CombatState::Blocking!
    let frostpyre = compile_card(
        &vocab,
        "Frostpyre Arcanist",
        "Creature \u{2014} Giant Wizard",
        Some("{4}{U}"),
        Some(("2", "5")),
        "This spell costs {1} less to cast if you control a Giant or a Wizard.\nWhen this creature enters, search your library for an instant or sorcery card with the same name as a card in your graveyard, reveal it, put it into your hand, then shuffle.",
    );
    assert!(
        !frostpyre.cast_reductions.is_empty(),
        "Frostpyre Arcanist must lower its self-spell cost reduction into cast_reductions"
    );
    let murlodont = compile_card(
        &vocab,
        "Berserk Murlodont",
        "Creature \u{2014} Beast",
        Some("{4}{G}"),
        Some(("3", "3")),
        "Whenever a Beast becomes blocked, it gets +1/+1 until end of turn for each creature blocking it.",
    );
    assert!(
        murlodont.validate(&vocab).is_ok(),
        "Berserk Murlodont must validate cleanly with disambiguated Blocking filter"
    );

    let plains = compile_card(
        &vocab,
        "Plains",
        "Basic Land \u{2014} Plains",
        None,
        None,
        "",
    );
    let lay_down_arms = compile_card(
        &vocab,
        "Lay Down Arms",
        "Sorcery",
        Some("{W}"),
        None,
        "Exile target creature with mana value less than or equal to the number of Plains you control. Its controller gains 3 life.",
    );
    let lunar_insight = compile_card(
        &vocab,
        "Lunar Insight",
        "Sorcery",
        Some("{2}{U}"),
        None,
        "Draw a card for each different mana value among nonland permanents you control.",
    );
    let tombfire = compile_card(
        &vocab,
        "Tombfire",
        "Sorcery",
        Some("{B}"),
        None,
        "Target player exiles all cards with flashback from their graveyard.",
    );
    let wave_of_reckoning = compile_card(
        &vocab,
        "Wave of Reckoning",
        "Sorcery",
        Some("{4}{W}"),
        None,
        "Each creature deals damage to itself equal to its power.",
    );
    let lions = compile_card(
        &vocab,
        "Savannah Lions",
        "Creature \u{2014} Cat",
        Some("{W}"),
        Some(("2", "1")),
        "",
    );
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let centaur = compile_card(
        &vocab,
        "Centaur Courser",
        "Creature \u{2014} Centaur Warrior",
        Some("{2}{G}"),
        Some(("3", "3")),
        "",
    );
    let turtle = compile_card(
        &vocab,
        "Horned Turtle",
        "Creature \u{2014} Turtle",
        Some("{2}{U}"),
        Some(("1", "4")),
        "",
    );
    let think_twice = compile_card(
        &vocab,
        "Think Twice",
        "Instant",
        Some("{1}{U}"),
        None,
        "Draw a card.\nFlashback {2}{U}",
    );

    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: plains,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: lions.clone(), // MV 1
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: centaur, // MV 3, 3/3
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: turtle, // MV 3 (duplicate MV!), 1/4
            },
            SeedCard {
                card: CardId(5),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: lions, // MV 1 (legal target for Lay Down Arms with 1 Plains)
            },
            SeedCard {
                card: CardId(6),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear.clone(), // MV 2 (illegal target for Lay Down Arms with 1 Plains)
            },
            SeedCard {
                card: CardId(7),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: think_twice, // has Flashback
            },
            SeedCard {
                card: CardId(8),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: bear, // no Flashback
            },
            SeedCard {
                card: CardId(9),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: lay_down_arms,
            },
            SeedCard {
                card: CardId(10),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: lunar_insight,
            },
            SeedCard {
                card: CardId(11),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: tombfire,
            },
            SeedCard {
                card: CardId(12),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: wave_of_reckoning,
            },
        ],
        &[
            (ALICE, ManaType::White, 3),
            (ALICE, ManaType::Blue, 2),
            (ALICE, ManaType::Black, 2),
            (ALICE, ManaType::Colourless, 10),
        ],
        6,
    );

    // 1. Lay Down Arms (DynamicStatAnchor::ControllerLandSubtypeCount(Plains)):
    // With 1 Plains, targeting Bob's MV-2 Bear (#6) must fail; targeting Bob's MV-1 Lions (#5) exiles it and gains Bob 3 life.
    assert!(
        game.advance(GameInput {
            basis: game.basis().clone(),
            actor: ALICE,
            command: GameCommand::CastWithResources {
                spell: object(&game, 9).id(),
                target: Some(TargetRef::Object(object(&game, 6).id())),
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::White, 1)]),
                    ..Default::default()
                },
            },
        })
        .is_err(),
        "Lay Down Arms with 1 Plains must reject MV-2 Grizzly Bears"
    );
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 9).id(),
            target: Some(TargetRef::Object(object(&game, 5).id())),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 5).zone(),
        ObjectZone::Exile,
        "Lay Down Arms must exile MV-1 Savannah Lions"
    );
    assert_eq!(
        life(&game, BOB),
        23.into(),
        "Lay Down Arms must gain exiled creature's controller 3 life (20 -> 23)"
    );

    // 2. Lunar Insight (PlayerStatExpr::DistinctManaValuesMatching):
    // Alice controls nonland permanents with MVs {1, 3, 3} -> exactly 2 distinct mana values -> draws 2 cards.
    let hand_before = hand_count(&game, ALICE);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 10).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1), (ManaType::Colourless, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    let hand_after = hand_count(&game, ALICE);
    assert_eq!(
        hand_after,
        hand_before - 1 + 2,
        "Lunar Insight must draw exactly 2 cards for distinct MVs {{1, 3}}"
    );

    // 3. Tombfire (ObjectFilterFlags::HAS_FLASHBACK):
    // Bob's Think Twice (#7, flashback) is exiled; Bob's Grizzly Bears (#8, no flashback) stays in graveyard.
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 11).id(),
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 7).zone(),
        ObjectZone::Exile,
        "Tombfire must exile Think Twice (has flashback) from Bob's graveyard"
    );
    assert_eq!(
        object(&game, 8).zone(),
        ObjectZone::Graveyard(BOB),
        "Tombfire must leave Grizzly Bears (no flashback) in Bob's graveyard"
    );

    // 4. Wave of Reckoning (EachSourceToItself + SourcePower):
    // Alice's 3/3 Centaur (#3) deals 3 to itself and dies; Alice's 1/4 Turtle (#4) deals 1 to itself and survives.
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 12).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1), (ManaType::Colourless, 4)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    // Both Alice's 2/1 Lions (#2) and 3/3 Centaur (#3) take lethal self-damage simultaneously (CR 404.3).
    game = reply(
        &game,
        DecisionReply::OrderGraveyard(vec![object(&game, 2).id(), object(&game, 3).id()]),
    );
    assert_eq!(
        object(&game, 2).zone(),
        ObjectZone::Graveyard(ALICE),
        "Wave of Reckoning must make 2/1 Savannah Lions deal 2 damage to itself and die"
    );
    assert_eq!(
        object(&game, 3).zone(),
        ObjectZone::Graveyard(ALICE),
        "Wave of Reckoning must make 3/3 Centaur deal 3 damage to itself and die"
    );
    assert_eq!(
        object(&game, 6).zone(),
        ObjectZone::Graveyard(BOB),
        "Wave of Reckoning must make Bob's 2/2 Grizzly Bears deal 2 damage to itself and die"
    );
    assert_eq!(
        object(&game, 4).zone(),
        ObjectZone::Battlefield,
        "Wave of Reckoning must leave 1/4 Horned Turtle alive after 1 self-damage"
    );
}

#[test]
fn stage4a_mega_wave_a4_9_exsanguinate_detain_excess_damage_endure_and_pact_live_gameplay() {
    let vocab = test_vocab();

    // 1. Live gameplay: Exsanguinate (v2:value:life-lost-this-way via AdjustLifeSpec.bind_amount)
    let exsanguinate = compile_card(
        &vocab,
        "Exsanguinate",
        "Sorcery",
        Some("{X}{B}{B}"),
        None,
        "Each opponent loses X life. You gain life equal to the life lost this way.",
    );
    // 2. Live gameplay: Inaction Injunction (v2:state-action-detain: CannotAttackOrBlock + ActivationSuppression::All until next turn + draw)
    let inaction_injunction = compile_card(
        &vocab,
        "Inaction Injunction",
        "Sorcery",
        Some("{1}{U}"),
        None,
        "Detain target creature an opponent controls.\nDraw a card.",
    );
    // 3. Live gameplay: Goblin Negotiation (v2:value:prior-excess-damage via ExcessDamageDealtThisResolution)
    let goblin_negotiation = compile_card(
        &vocab,
        "Goblin Negotiation",
        "Sorcery",
        Some("{X}{R}{R}"),
        None,
        "Goblin Negotiation deals X damage to target creature. Create a number of 1/1 red Goblin creature tokens equal to the amount of excess damage dealt to that creature this way.",
    );
    // 4. Live gameplay: Dusyut Earthcarver (v2:object-keyword-action-endure: PromptChoice between counters and Spirit token)
    let dusyut_earthcarver = compile_card(
        &vocab,
        "Dusyut Earthcarver",
        "Creature \u{2014} Beast",
        Some("{5}{G}"),
        Some(("4", "4")),
        "Reach\nWhen this creature enters, it endures 3.",
    );
    // 5. Live gameplay: Slaughter Pact (v2:validate:triggered-source: spell delayed upkeep trigger)
    let slaughter_pact = compile_card(
        &vocab,
        "Slaughter Pact",
        "Instant",
        Some("{0}"),
        None,
        "Destroy target nonblack creature.\nAt the beginning of your next upkeep, pay {2}{B}. If you don't, you lose the game.",
    );

    // Additional A4-9 headline compile + validate coverage across newly unlocked buckets:
    for (name, ty, cost, pt, text) in [
        (
            "Aurelia, the Warleader",
            "Legendary Creature \u{2014} Human",
            Some("{2}{R}{R}{W}{W}"),
            Some(("3", "4")),
            "Flying, vigilance, haste\nWhenever Aurelia attacks for the first time each turn, untap all creatures you control. After this phase, there is an additional combat phase.",
        ),
        (
            "Case of the Filched Falcon",
            "Enchantment \u{2014} Case",
            Some("{U}"),
            None,
            "When this Case enters, investigate.\nTo solve \u{2014} You control three or more artifacts.\nSolved \u{2014} {2}{U}, Sacrifice this Case: Put four +1/+1 counters on target noncreature artifact you control. It becomes a 0/0 Bird creature with flying in addition to its other types.",
        ),
        (
            "Thriving Isle",
            "Land",
            None,
            None,
            "This land enters tapped.\nAs this land enters, choose a color other than blue.\n{T}: Add {U} or one mana of the chosen color.",
        ),
        (
            "Ox of Agonas",
            "Creature \u{2014} Beast",
            Some("{3}{R}{R}"),
            Some(("4", "2")),
            "When this creature enters, discard your hand, then draw three cards.\nEscape\u{2014}{R}{R}, Exile eight other cards from your graveyard.\nThis creature escapes with a +1/+1 counter on it.",
        ),
        (
            "Dromar, the Banisher",
            "Legendary Creature \u{2014} Beast",
            Some("{3}{W}{U}{B}"),
            Some(("6", "6")),
            "Flying\nWhenever Dromar deals combat damage to a player, you may pay {2}{U}. If you do, choose a color, then return all creatures of that color to their owners' hands.",
        ),
        (
            "Kindred Discovery",
            "Enchantment",
            Some("{3}{U}{U}"),
            None,
            "As this enchantment enters, choose a creature type.\nWhenever a creature you control of the chosen type enters or attacks, draw a card.",
        ),
        (
            "Blessing of the Nephilim",
            "Enchantment \u{2014} Aura",
            Some("{W}"),
            None,
            "Enchant creature\nEnchanted creature gets +1/+1 for each of its colors.",
        ),
        (
            "Wandering Wolf",
            "Creature \u{2014} Beast",
            Some("{1}{G}"),
            Some(("2", "1")),
            "Creatures with power less than this creature's power can't block it.",
        ),
        (
            "Dog Walker",
            "Creature \u{2014} Human",
            Some("{R}{W}"),
            Some(("3", "1")),
            "Vigilance\nDisguise {R/W}{R/W}\nWhen this creature is turned face up, create two tapped 1/1 white Beast creature tokens.",
        ),
        (
            "Hobgoblin Captain",
            "Creature \u{2014} Goblin",
            Some("{1}{R}"),
            Some(("3", "1")),
            "Pack tactics \u{2014} Whenever this creature attacks, if you attacked with creatures with total power 6 or greater this combat, this creature gains first strike until end of turn.",
        ),
        (
            "Null Profusion",
            "Enchantment",
            Some("{4}{B}{B}"),
            None,
            "Skip your draw step.\nWhenever you play a card, draw a card.\nYour maximum hand size is two.",
        ),
        (
            "Hydra Omnivore",
            "Creature \u{2014} Beast",
            Some("{4}{G}{G}"),
            Some(("8", "8")),
            "Whenever this creature deals combat damage to an opponent, it deals that much damage to each other opponent.",
        ),
        (
            "Retaliate",
            "Instant",
            Some("{2}{W}{W}"),
            None,
            "Destroy all creatures that dealt damage to you this turn.",
        ),
        (
            "Stormscape Battlemage",
            "Creature \u{2014} Human Wizard",
            Some("{2}{U}"),
            Some(("2", "2")),
            "Kicker {W} and/or {2}{B}\nWhen this creature enters, if it was kicked with its {W} kicker, you gain 3 life.\nWhen this creature enters, if it was kicked with its {2}{B} kicker, destroy target nonblack creature. That creature can't be regenerated.",
        ),
        (
            "Reckless Amplimancer",
            "Creature \u{2014} Elf",
            Some("{1}{G}"),
            Some(("2", "2")),
            "{4}{G}: Double this creature's power and toughness until end of turn.",
        ),
    ] {
        let _prog = compile_card(&vocab, name, ty, cost, pt, text);
    }

    let bob_bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let bob_elf = compile_card(
        &vocab,
        "Llanowar Elves",
        "Creature \u{2014} Elf",
        Some("{G}"),
        Some(("1", "1")),
        "{T}: Add {G}.",
    );
    let bob_soldier = compile_card(
        &vocab,
        "Squire",
        "Creature \u{2014} Human Soldier",
        Some("{1}{W}"),
        Some(("1", "2")),
        "",
    );

    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: exsanguinate,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: inaction_injunction,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: goblin_negotiation,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: dusyut_earthcarver,
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: slaughter_pact,
            },
            SeedCard {
                card: CardId(6),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bob_bear,
            },
            SeedCard {
                card: CardId(7),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bob_elf,
            },
            SeedCard {
                card: CardId(8),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bob_soldier,
            },
        ],
        &[
            (ALICE, ManaType::Black, 4),
            (ALICE, ManaType::Blue, 2),
            (ALICE, ManaType::Red, 3),
            (ALICE, ManaType::Green, 2),
            (ALICE, ManaType::Colourless, 15),
        ],
        4,
    );

    // 1. Exsanguinate with X=4: Bob loses 4 (20 -> 16), Alice gains 4 (20 -> 24).
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 2), (ManaType::Colourless, 4)]),
                chosen_x: Some(4.into()),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        life(&game, BOB),
        16.into(),
        "Exsanguinate X=4 must drain Bob by 4"
    );
    assert_eq!(
        life(&game, ALICE),
        24.into(),
        "Exsanguinate X=4 must gain Alice 4 life equal to life lost this way"
    );

    // 2. Inaction Injunction targeting Bob's Llanowar Elves (#7):
    // Detains it (CannotAttackOrBlock + suppressed activations) and Alice draws 1 card.
    let hand_before = hand_count(&game, ALICE);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 2).id(),
            target: Some(TargetRef::Object(object(&game, 7).id())),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        hand_count(&game, ALICE),
        hand_before - 1 + 1,
        "Inaction Injunction must draw 1 card"
    );
    let detained_elf = game
        .execution()
        .current_characteristics(object(&game, 7).id())
        .unwrap()
        .unwrap();
    assert!(
        detained_elf
            .blocking_restrictions
            .contains(&spellwake_engine::characteristics::BlockingRestriction::CannotAttackOrBlock),
        "Inaction Injunction must apply CannotAttackOrBlock to detained creature"
    );
    assert!(
        detained_elf.suppressed_activations.is_some(),
        "Inaction Injunction must suppress activated abilities of detained creature"
    );

    // 3. Goblin Negotiation with X=5 targeting Bob's 2/2 Grizzly Bears (#6):
    // Deals 5 damage -> 3 excess damage -> Bear dies and Alice creates 3 1/1 Goblin tokens!
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 3).id(),
            target: Some(TargetRef::Object(object(&game, 6).id())),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 2), (ManaType::Colourless, 5)]),
                chosen_x: Some(5.into()),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    // 3 simultaneous Goblin tokens trigger CR 613.7m timestamp ordering before resolution completes.
    game = reply(
        &game,
        DecisionReply::TimestampOrder(vec![
            spellwake_engine::token::TokenBatchMember::new(0),
            spellwake_engine::token::TokenBatchMember::new(1),
            spellwake_engine::token::TokenBatchMember::new(2),
        ]),
    );
    assert_eq!(
        object(&game, 6).zone(),
        ObjectZone::Graveyard(BOB),
        "Goblin Negotiation X=5 must destroy 2/2 Grizzly Bears"
    );
    let goblin_tokens = game
        .execution()
        .evaluated_characteristics()
        .unwrap()
        .objects
        .values()
        .filter(|o| {
            o.zone == ObjectZone::Battlefield
                && o.controller == Some(ALICE)
                && o.is_token
                && o.power_toughness.as_ref().is_some_and(|pt| {
                    pt.derived.power == 1.into() && pt.derived.toughness == 1.into()
                })
        })
        .count();
    assert_eq!(
        goblin_tokens, 3,
        "Goblin Negotiation X=5 on 2/2 Bear must create exactly 3 1/1 Goblin tokens for 3 excess damage"
    );

    // 4. Dusyut Earthcarver (Endure 3): cast, ETB triggers, choose Option 1 (create 3/3 Spirit token).
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 4).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1), (ManaType::Colourless, 5)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game); // Dusyut enters -> Endure 3 ETB goes on stack
    game = resolve_top(&game); // Prompts choice: 0 = put 3 +1/+1 counters, 1 = create 3/3 Spirit token
    let pending = game
        .pending_decision()
        .expect("Endure 3 must prompt controller for counters vs Spirit token");
    assert!(matches!(pending.frame(), RuleFrame::PromptChoice(_)));
    game = reply(
        &game,
        DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![1])),
    );
    let spirit_tokens = game
        .execution()
        .evaluated_characteristics()
        .unwrap()
        .objects
        .values()
        .filter(|o| {
            o.zone == ObjectZone::Battlefield
                && o.controller == Some(ALICE)
                && o.is_token
                && o.power_toughness.as_ref().is_some_and(|pt| {
                    pt.derived.power == 3.into() && pt.derived.toughness == 3.into()
                })
        })
        .count();
    assert_eq!(
        spirit_tokens, 1,
        "Endure 3 choosing Option 1 must create a 3/3 Spirit creature token"
    );

    // 5. Slaughter Pact targeting Bob's 1/2 Squire (#8): destroys Squire for {0} and schedules delayed upkeep trigger!
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 5).id(),
            target: Some(TargetRef::Object(object(&game, 8).id())),
            payment: CastingPayment::default(),
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 8).zone(),
        ObjectZone::Graveyard(BOB),
        "Slaughter Pact must destroy nonblack Squire for {{0}}"
    );
}

#[test]
fn stage4a_mega_wave_a4_10_free_cast_doubler_any_number_pay_life_and_counters_live_gameplay() {
    let vocab = test_vocab();

    // 1. Verify iconic A4-10 newly lowered staples bind & validate cleanly.
    let deadly_rollick = compile_card(
        &vocab,
        "Deadly Rollick",
        "Instant",
        Some("{3}{B}"),
        None,
        "If you control a commander, you may cast this spell without paying its mana cost.\nExile target creature.",
    );
    assert!(deadly_rollick.conditional_cost.is_some());

    let relentless_rats = compile_card(
        &vocab,
        "Relentless Rats",
        "Creature \u{2014} Beast",
        Some("{1}{B}{B}"),
        Some(("2", "2")),
        "This creature gets +1/+1 for each other creature on the battlefield named Relentless Rats.\nA deck can have any number of cards named Relentless Rats.",
    );
    assert!(
        relentless_rats.any_number_in_deck,
        "Relentless Rats must set any_number_in_deck = true"
    );

    let _flawless = compile_card(
        &vocab,
        "Flawless Maneuver",
        "Instant",
        Some("{2}{W}"),
        None,
        "If you control a commander, you may cast this spell without paying its mana cost.\nCreatures you control gain indestructible until end of turn.",
    );
    let _bowmasters = compile_card(
        &vocab,
        "Orcish Bowmasters",
        "Creature \u{2014} Orc Warrior",
        Some("{1}{B}"),
        Some(("1", "1")),
        "Flash\nWhen this creature enters and whenever an opponent draws a card except the first one they draw in each of their draw steps, this creature deals 1 damage to any target. Then amass Orcs 1.",
    );
    // Counterbalance is unlocked in Stage 4B Mega-Wave B2 (live positive+negative gameplay verified in stage4b_mega_wave_b2_pillar2_live_gameplay).
    let _counterbalance = compile_card(
        &vocab,
        "Counterbalance",
        "Enchantment",
        Some("{U}{U}"),
        None,
        "Whenever an opponent casts a spell, you may reveal the top card of your library. If you do, counter that spell if it has the same mana value as the revealed card.",
    );
    let _curator = compile_card(
        &vocab,
        "Keen-Eyed Curator",
        "Creature \u{2014} Beast",
        Some("{G}{G}"),
        Some(("3", "3")),
        "As long as there are four or more card types among cards exiled with this creature, it gets +4/+4 and has trample.\n{1}: Exile target card from a graveyard.",
    );
    let _wail = compile_card(
        &vocab,
        "Wail of the Forgotten",
        "Sorcery",
        Some("{U}{B}"),
        None,
        "Descend 8 \u{2014} Choose one. If there are eight or more permanent cards in your graveyard as you cast this spell, choose one or more instead.\n\u{2022} Return target nonland permanent to its owner's hand.\n\u{2022} Target opponent discards a card.\n\u{2022} Look at the top three cards of your library. Put one of them into your hand and the rest into your graveyard.",
    );
    let _hope = compile_card(
        &vocab,
        "Hope Estheim",
        "Legendary Creature \u{2014} Human Wizard",
        Some("{W}{U}"),
        Some(("2", "2")),
        "Lifelink\nAt the beginning of your end step, each opponent mills X cards, where X is the amount of life you gained this turn.",
    );
    let _quartzwood = compile_card(
        &vocab,
        "Quartzwood Crasher",
        "Creature \u{2014} Beast",
        Some("{2}{R}{G}{G}"),
        Some(("6", "6")),
        "Trample\nWhenever one or more creatures you control with trample deal combat damage to a player, create an X/X green Beast creature token with trample, where X is the amount of damage those creatures dealt to that player.",
    );
    let _bloodbraid = compile_card(
        &vocab,
        "Bloodbraid Marauder",
        "Creature \u{2014} Human Berserker",
        Some("{1}{R}"),
        Some(("3", "1")),
        "This creature can't block.\nDelirium \u{2014} This spell has cascade as long as there are four or more card types among cards in your graveyard.",
    );
    let _searing_blaze = compile_card(
        &vocab,
        "Searing Blaze",
        "Instant",
        Some("{R}{R}"),
        None,
        "Searing Blaze deals 1 damage to target player or planeswalker and 1 damage to target creature that player or that planeswalker's controller controls.\nLandfall \u{2014} If you had a land enter the battlefield under your control this turn, Searing Blaze deals 3 damage to that player or planeswalker and 3 damage to that creature instead.",
    );
    let _aethersnatch = compile_card(
        &vocab,
        "Aethersnatch",
        "Instant",
        Some("{4}{U}{U}"),
        None,
        "Gain control of target spell. You may choose new targets for it.",
    );
    let _drivnod = compile_card(
        &vocab,
        "Drivnod, Carnage Dominus",
        "Legendary Creature \u{2014} Zombie",
        Some("{3}{B}{B}"),
        Some(("8", "3")),
        "If a creature dying causes a triggered ability of a permanent you control to trigger, that ability triggers an additional time.",
    );
    let _gandalf = compile_card(
        &vocab,
        "Gandalf the White",
        "Legendary Creature \u{2014} Human Wizard",
        Some("{3}{W}{W}"),
        Some(("4", "5")),
        "Flash\nYou may cast legendary spells and artifact spells as though they had flash.\nIf a legendary permanent or an artifact entering or leaving the battlefield causes a triggered ability of a permanent you control to trigger, that ability triggers an additional time.",
    );
    let _nimble = compile_card(
        &vocab,
        "Nimble Obstructionist",
        "Creature \u{2014} Bird Wizard",
        Some("{2}{U}"),
        Some(("3", "1")),
        "Flash\nFlying\nCycling {2}{U}\nWhen you cycle this card, counter target activated or triggered ability you don't control.",
    );
    // Note: Conflux intentionally fails closed (`v2:filter:pred:any-of-arity`) until Stage 4B
    // separates conjunctive multi-clause searches from disjunctive AnyOf searches in IR.
    let _sanctifier = compile_card(
        &vocab,
        "Sanctifier en-Vec",
        "Creature \u{2014} Human Cleric",
        Some("{W}{W}"),
        Some(("2", "2")),
        "Protection from black and from red\nWhen this creature enters, exile all cards that are black or red from all graveyards.\nIf a black or red permanent, spell, or card not on the battlefield would be put into a graveyard, exile it instead.",
    );
    let _so_tiny = compile_card(
        &vocab,
        "So Tiny",
        "Enchantment \u{2014} Aura",
        Some("{U}"),
        None,
        "Flash\nEnchant creature\nEnchanted creature gets -2/-0. It gets -6/-0 instead as long as its controller has seven or more cards in their graveyard.",
    );

    // 2. Live GameState execution of headline A4-10 mechanics:
    //    (a) Mogg Salvage conditional free cast when Alice controls Mountain and Bob controls Island.
    //    (b) Glademuse ("if it's not their turn") drawing Bob a card when Bob casts an instant on Alice's turn.
    //    (c) PayAnyAmountLife ("Pay any amount of life. Draw that many cards.") deducting life and drawing exact count.
    //    (d) Player counter removal ("Each opponent loses all counters.") clearing Bob's poison counters.
    let mogg_salvage = compile_card(
        &vocab,
        "Mogg Salvage",
        "Instant",
        Some("{2}{R}"),
        None,
        "If an opponent controls an Island and you control a Mountain, you may cast this spell without paying its mana cost.\nDestroy target artifact.",
    );
    let glademuse = compile_card(
        &vocab,
        "Glademuse",
        "Creature \u{2014} Beast",
        Some("{2}{G}"),
        Some(("2", "4")),
        "Whenever a player casts a spell, if it's not their turn, that player draws a card.",
    );
    let pay_life_draw = compile_card(
        &vocab,
        "Blood Bargain Test",
        "Sorcery",
        Some("{B}"),
        None,
        "Pay any amount of life. Draw that many cards.",
    );
    let poison_spell = compile_card(
        &vocab,
        "Toxic Dart Test",
        "Sorcery",
        Some("{G}"),
        None,
        "Target opponent gets two poison counters.",
    );
    let purge_counters = compile_card(
        &vocab,
        "Counter Purge Test",
        "Sorcery",
        Some("{W}"),
        None,
        "Each opponent loses all counters.",
    );
    let mountain = compile_card(
        &vocab,
        "Mountain",
        "Basic Land \u{2014} Mountain",
        None,
        None,
        "",
    );
    let island = compile_card(
        &vocab,
        "Island",
        "Basic Land \u{2014} Island",
        None,
        None,
        "",
    );
    let relic = compile_card(&vocab, "Sol Ring Test", "Artifact", Some("{1}"), None, "");
    let bob_instant = compile_card(
        &vocab,
        "Healing Salve Test",
        "Instant",
        Some("{W}"),
        None,
        "You gain 1 life.",
    );
    let filler = compile_card(
        &vocab,
        "Plains",
        "Basic Land \u{2014} Plains",
        None,
        None,
        "",
    );

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: mountain,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: island,
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: relic,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: mogg_salvage,
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: glademuse,
            },
            SeedCard {
                card: CardId(6),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: bob_instant,
            },
            SeedCard {
                card: CardId(7),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: pay_life_draw,
            },
            SeedCard {
                card: CardId(8),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: poison_spell,
            },
            SeedCard {
                card: CardId(9),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: purge_counters,
            },
            SeedCard {
                card: CardId(10),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: filler.clone(),
            },
            SeedCard {
                card: CardId(11),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: filler.clone(),
            },
            SeedCard {
                card: CardId(12),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: filler,
            },
        ],
        &[
            (ALICE, ManaType::Black, 1),
            (ALICE, ManaType::Green, 1),
            (ALICE, ManaType::White, 1),
            (BOB, ManaType::White, 1),
        ],
    );

    // (a) Mogg Salvage cast for FREE ({0} mana) destroying Bob's Sol Ring Test (#3).
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 4).id(),
            target: Some(TargetRef::Object(object(&game, 3).id())),
            payment: CastingPayment {
                use_alternative: true,
                ..Default::default()
            },
        },
    )
    .into_state();
    // Alice passes priority to Bob while Mogg Salvage is on stack.
    game = pass(&game);

    // (b) Bob casts Healing Salve Test (#6) on ALICE's turn -> Glademuse triggers ("if it's not their turn")!
    let bob_hand_before = hand_count(&game, BOB);
    game = advance(
        &game,
        BOB,
        GameCommand::CastWithResources {
            spell: object(&game, 6).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game); // Glademuse trigger resolves -> Bob draws 1 card!
    assert_eq!(
        hand_count(&game, BOB),
        bob_hand_before - 1 + 1,
        "Glademuse must draw Bob a card when Bob casts a spell on Alice's turn"
    );
    game = resolve_top(&game); // Healing Salve resolves (+1 life to Bob).
    game = resolve_top(&game); // Mogg Salvage resolves -> destroys Bob's Artifact!
    assert_eq!(
        object(&game, 3).zone(),
        ObjectZone::Graveyard(BOB),
        "Mogg Salvage cast for free via conditional cost must destroy Bob's artifact"
    );

    // (c) PayAnyAmountLife ("Pay any amount of life. Draw that many cards."):
    // Alice pays 2 life and draws 2 cards from library.
    let alice_life_before = life(&game, ALICE);
    let alice_hand_before = hand_count(&game, ALICE);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 7).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game); // Prompts PromptChoice(Number) for amount of life to pay
    let pending = game
        .pending_decision()
        .expect("PayAnyAmountLife must prompt for number of life to pay");
    assert!(matches!(pending.frame(), RuleFrame::PromptChoice(_)));
    game = reply(
        &game,
        DecisionReply::PromptChoice(PromptChoiceReply::Number(2.into())),
    );
    assert_eq!(
        life(&game, ALICE),
        alice_life_before.minus(&2.into()),
        "PayAnyAmountLife choosing 2 must deduct 2 life from Alice"
    );
    assert_eq!(
        hand_count(&game, ALICE),
        alice_hand_before - 1 + 2,
        "PayAnyAmountLife followed by Draw(ThatMany) must draw exactly 2 cards"
    );

    // (d) Player counter removal: give Bob 2 poison counters, then cast "Each opponent loses all counters."
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 8).id(),
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        game.execution().poison_counters(BOB),
        2.into(),
        "Bob must have 2 poison counters before counter purge"
    );
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 9).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        game.execution().poison_counters(BOB),
        0.into(),
        "Each opponent loses all counters must clear Bob's poison counters to 0"
    );
}

#[test]
fn stage4a_mega_wave_a4_11_cut_down_ward_retention_discount_mana_spend_any_color_and_untap_cap_live_gameplay()
 {
    let vocab = test_vocab();

    // 1. Cut Down: PowerFilter::TotalPtAtMost(5)
    let cut_down = compile_card(
        &vocab,
        "Cut Down Test",
        "Instant",
        Some("{B}"),
        None,
        "Destroy target creature with total power and toughness 5 or less.",
    );
    let small_bear = compile_card(
        &vocab,
        "Small Goblin",
        "Creature \u{2014} Goblin",
        Some("{1}{R}"),
        Some(("2", "3")),
        "",
    );
    let big_beast = compile_card(
        &vocab,
        "Big Goblin",
        "Creature \u{2014} Goblin",
        Some("{2}{G}"),
        Some(("3", "3")),
        "",
    );

    // 2. White Ward compiles cleanly via RetainAttachmentScope::SelfOnly;
    //    Spectra Ward ("This effect doesn't remove Auras.") must still fail closed.
    let _white_ward = compile_card(
        &vocab,
        "White Ward",
        "Enchantment \u{2014} Aura",
        Some("{W}"),
        None,
        "Enchant creature\nEnchanted creature has protection from white. This effect doesn't remove this Aura.",
    );
    assert!(
        try_compile_card(
            &vocab,
            "Spectra Ward",
            "Enchantment \u{2014} Aura",
            Some("{3}{W}{W}"),
            None,
            "Enchant creature\nEnchanted creature gets +2/+2 and has protection from each color. This effect doesn't remove Auras.",
        )
        .is_err(),
        "Spectra Ward ('This effect doesn't remove Auras.') must remain fail-closed"
    );

    // 3. Colored-only spell cost reduction (Ragemonger-style: DiscountMana { colored_only: true })
    let goblin_discount = compile_card(
        &vocab,
        "Goblin Discount Test",
        "Creature \u{2014} Goblin",
        Some("{1}{B}{R}"),
        Some(("2", "3")),
        "Goblin spells you cast cost {B}{R} less to cast. This effect reduces only the amount of colored mana you pay.",
    );
    let costly_goblin = compile_card(
        &vocab,
        "Costly Goblin",
        "Creature \u{2014} Goblin",
        Some("{2}{B}{R}"),
        Some(("4", "4")),
        "",
    );

    // 4. Chromatic Orrery now compiles cleanly with distinct AnyColor (any_type: false) vs AnyType (any_type: true).
    let orrery_color = compile_card(
        &vocab,
        "Chromatic Orrery Test",
        "Artifact",
        Some("{7}"),
        None,
        "You may spend mana as though it were mana of any color.",
    );
    assert!(
        matches!(
            orrery_color.continuous,
            Some(
                spellwake_engine::characteristics::StaticContinuousAbility::Modifier {
                    rule:
                        spellwake_engine::characteristics::StaticModifierRule::SpendManaAsAnyColor {
                            any_type: false,
                            ..
                        },
                    ..
                }
            )
        ),
        "Chromatic Orrery ('any color') must lower to SpendManaAsAnyColor with any_type: false"
    );
    let orrery_type = compile_card(
        &vocab,
        "Any Type Spend Probe",
        "Artifact",
        Some("{7}"),
        None,
        "You may spend mana as though it were mana of any type.",
    );
    assert!(
        matches!(
            orrery_type.continuous,
            Some(
                spellwake_engine::characteristics::StaticContinuousAbility::Modifier {
                    rule:
                        spellwake_engine::characteristics::StaticModifierRule::SpendManaAsAnyColor {
                            any_type: true,
                            ..
                        },
                    ..
                }
            )
        ),
        "Any Type Spend Probe ('any type') must lower to SpendManaAsAnyColor with any_type: true"
    );

    // 5. Gaea's Revenge: StaticRestriction::CantBeTargetedByExtended (non-green)
    let gaeas_revenge = compile_card(
        &vocab,
        "Gaea Revenge Test",
        "Creature \u{2014} Elemental",
        Some("{5}{G}{G}"),
        Some(("8", "5")),
        "This creature can't be the target of nongreen spells or abilities from nongreen sources.",
    );
    let black_kill = compile_card(
        &vocab,
        "Black Kill Test",
        "Instant",
        Some("{B}"),
        None,
        "Destroy target creature.",
    );
    let green_pump = compile_card(
        &vocab,
        "Green Pump Test",
        "Instant",
        Some("{G}"),
        None,
        "Target creature gets +1/+1 until end of turn.",
    );

    // 6. Winter Orb: StaticUntapRule::UntapCap (max 1 land per untap step)
    let winter_orb = compile_card(
        &vocab,
        "Winter Orb Test",
        "Artifact",
        Some("{2}"),
        None,
        "Players can't untap more than one land during their untap steps.",
    );
    let forest = compile_card(
        &vocab,
        "Forest",
        "Basic Land \u{2014} Forest",
        None,
        None,
        "{T}: Add {G}.",
    );

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: cut_down,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: small_bear,
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: big_beast,
            },
            SeedCard {
                card: CardId(6),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: goblin_discount,
            },
            SeedCard {
                card: CardId(7),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: costly_goblin,
            },
            SeedCard {
                card: CardId(10),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: gaeas_revenge,
            },
            SeedCard {
                card: CardId(11),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: black_kill,
            },
            SeedCard {
                card: CardId(12),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: green_pump,
            },
            SeedCard {
                card: CardId(13),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: winter_orb,
            },
            SeedCard {
                card: CardId(14),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: forest.clone(),
            },
            SeedCard {
                card: CardId(15),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: forest.clone(),
            },
            SeedCard {
                card: CardId(16),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: forest,
            },
        ],
        &[
            (ALICE, ManaType::Black, 2),
            (ALICE, ManaType::White, 1),
            (ALICE, ManaType::Green, 1),
            (ALICE, ManaType::Colourless, 4),
            (BOB, ManaType::White, 1),
        ],
    );

    // (a) Cut Down rejects 3/3 (total P+T 6 > 5) and destroys 2/3 (total P+T 5 <= 5).
    assert!(
        game.advance(GameInput {
            basis: game.basis().clone(),
            actor: ALICE,
            command: GameCommand::CastWithResources {
                spell: object(&game, 1).id(),
                target: Some(TargetRef::Object(object(&game, 3).id())),
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::Black, 1)]),
                    ..Default::default()
                },
            },
        })
        .is_err(),
        "Cut Down must reject targeting a 3/3 creature (total P+T = 6 > 5)"
    );
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: Some(TargetRef::Object(object(&game, 2).id())),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 2).zone(),
        ObjectZone::Graveyard(BOB),
        "Cut Down must destroy the 2/3 creature (total P+T = 5)"
    );

    // (b) Colored-only spell discount: Costly Goblin (2BR) discounted by BR colored-only
    //     costs exactly 2 generic (cannot be cast for 1, succeeds for 2 colorless).
    assert!(
        game.advance(GameInput {
            basis: game.basis().clone(),
            actor: ALICE,
            command: GameCommand::CastWithResources {
                spell: object(&game, 7).id(),
                target: None,
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::Colourless, 1)]),
                    ..Default::default()
                },
            },
        })
        .is_err(),
        "Colored-only BR discount must still require 2 generic mana"
    );
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 7).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Colourless, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 7).zone(),
        ObjectZone::Battlefield,
        "Costly Goblin (2BR) must resolve for 2 colorless with Goblin Discount active"
    );

    // (d) Gaea's Revenge: rejects black spell, accepts green spell!
    assert!(
        game.advance(GameInput {
            basis: game.basis().clone(),
            actor: ALICE,
            command: GameCommand::CastWithResources {
                spell: object(&game, 11).id(),
                target: Some(TargetRef::Object(object(&game, 10).id())),
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::Black, 1)]),
                    ..Default::default()
                },
            },
        })
        .is_err(),
        "Gaea's Revenge must reject nongreen spells"
    );
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 12).id(),
            target: Some(TargetRef::Object(object(&game, 10).id())),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    let gaea_chars = game
        .execution()
        .current_characteristics(object(&game, 10).id())
        .unwrap()
        .unwrap();
    assert_eq!(
        gaea_chars
            .power_toughness
            .as_ref()
            .map(|pt| pt.derived.power.clone()),
        Some(9.into()),
        "Green spell must legally target and pump Gaea's Revenge to 9/6"
    );

    // (f) Winter Orb UntapCap: tap all 3 of Bob's Forests, advance to Bob's untap step,
    //     verify UntapKeepTapped rejects untapping > 1 land and accepts keeping 2 tapped!
    let f1 = object(&game, 14).id();
    let f2 = object(&game, 15).id();
    let f3 = object(&game, 16).id();
    while !(game.execution().window().active_player() == BOB
        && game.turn().expect("turn").position().step == Step::PrecombatMain
        && matches!(
            game.execution().window().phase(),
            WindowPhase::Priority(PriorityPhase::Ready { holder }) if holder == BOB
        ))
    {
        if matches!(
            game.pending_decision().map(|p| p.frame()),
            Some(RuleFrame::Combat(_))
        ) {
            game = reply(&game, DecisionReply::DeclareAttackers(vec![]));
        } else {
            game = pass(&game);
        }
    }
    for land_id in [f1, f2, f3] {
        let land_chars = game
            .execution()
            .current_characteristics(land_id)
            .unwrap()
            .unwrap();
        let mana_id = land_chars
            .printed_text
            .mana
            .first()
            .expect("Forest mana ability")
            .id;
        game = advance(
            &game,
            BOB,
            GameCommand::ActivateMana {
                source: land_id,
                ability: spellwake_engine::mana::ManaAbilityRef::Printed(mana_id),
            },
        )
        .into_state();
    }
    let mut saw_untap_cap = false;
    for _ in 0..80 {
        if let Some(pending) = game.pending_decision() {
            match pending.frame() {
                RuleFrame::Combat(_) => {
                    game = reply(&game, DecisionReply::DeclareAttackers(vec![]));
                    continue;
                }
                RuleFrame::UntapKeepTapped(frame) => {
                    saw_untap_cap = true;
                    assert_eq!(frame.chooser(), BOB);
                    assert_eq!(frame.untap_caps().len(), 1);
                    assert_eq!(frame.untap_caps()[0].1, 1);
                    // Reject keeping only 1 land tapped (would untap 2 > cap 1).
                    assert!(
                        game.advance(GameInput {
                            basis: game.basis().clone(),
                            actor: BOB,
                            command: GameCommand::Reply {
                                decision: pending.id(),
                                choice: DecisionReply::UntapKeepTapped(vec![f1]),
                            },
                        })
                        .is_err(),
                        "Winter Orb UntapCap(1) must reject untapping 2 of 3 tapped lands"
                    );
                    // Accept keeping f1 and f2 tapped -> only f3 untaps!
                    game = reply(&game, DecisionReply::UntapKeepTapped(vec![f1, f2]));
                    break;
                }
                other => {
                    panic!("unexpected pending decision while advancing to Bob's untap: {other:?}")
                }
            }
        }
        game = pass(&game);
    }
    assert!(
        saw_untap_cap,
        "Winter Orb must emit UntapKeepTapped frame when Bob has 3 tapped lands"
    );
    assert_eq!(object(&game, 14).tapped(), Some(true));
    assert_eq!(object(&game, 15).tapped(), Some(true));
    assert_eq!(object(&game, 16).tapped(), Some(false));
}

#[test]
fn stage4a_mega_wave_a4_12_protection_qualities_noncombat_draw_rethink_and_exile_on_death_live_gameplay()
 {
    let vocab = test_vocab();

    // 1. Protection from mana value 3 or less (Reaver Titan-style)
    let mv_protected = compile_card(
        &vocab,
        "MV Shield Goblin",
        "Creature \u{2014} Goblin",
        Some("{4}"),
        Some(("4", "4")),
        "Protection from mana value 3 or less",
    );
    let mv1_kill = compile_card(
        &vocab,
        "Small Kill Test",
        "Instant",
        Some("{B}"),
        None,
        "Destroy target creature.",
    );
    let mv4_kill = compile_card(
        &vocab,
        "Big Kill Test",
        "Instant",
        Some("{3}{B}"),
        None,
        "Destroy target creature.",
    );

    // 2. Empty-Shrine Kannushi now lowers cleanly via `KeywordParam::ColorsAmong` and
    //    `ProtectionClause::FLAG_COLORS_AMONG_PERMANENTS_YOU_CONTROL`.
    assert!(
        try_compile_card(
            &vocab,
            "Kannushi Test",
            "Creature \u{2014} Human Cleric",
            Some("{W}"),
            Some(("1", "1")),
            "This creature has protection from each color among permanents you control.",
        )
        .is_ok(),
        "Kannushi should lower via ColorsAmong -> FLAG_COLORS_AMONG_PERMANENTS_YOU_CONTROL"
    );

    // 3. Noncombat damage to opponent draws that many cards (Niv-Mizzet, Visionary-style)
    let niv_mizzet = compile_card(
        &vocab,
        "Visionary Test",
        "Creature \u{2014} Wizard",
        Some("{4}{U}{R}"),
        Some(("5", "5")),
        "Whenever a source you control deals noncombat damage to an opponent, you draw that many cards.",
    );
    let bolt = compile_card(
        &vocab,
        "Bolt Test",
        "Instant",
        Some("{R}"),
        None,
        "Bolt Test deals 3 damage to target opponent.",
    );

    // 4. Can't Stay Away-style graveyard return + granted self-exile replacement
    let cant_stay_away = compile_card(
        &vocab,
        "Cant Stay Away Test",
        "Sorcery",
        Some("{W}{B}"),
        None,
        "Return target creature card with mana value 3 or less from your graveyard to the battlefield. It gains \"If this creature would die, exile it instead.\"",
    );
    let gy_goblin = compile_card(
        &vocab,
        "GY Goblin",
        "Creature \u{2014} Goblin",
        Some("{1}{R}"),
        Some(("2", "2")),
        "",
    );

    // 5. Rethink-style counter unless controller pays X where X is spell's mana value
    let rethink = compile_card(
        &vocab,
        "Rethink Test",
        "Instant",
        Some("{2}{U}"),
        None,
        "Counter target spell unless its controller pays {X}, where X is its mana value.",
    );
    let bob_spell = compile_card(
        &vocab,
        "Bob Three Drop",
        "Instant",
        Some("{2}{W}"),
        None,
        "You gain 3 life.",
    );

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: mv_protected,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: mv1_kill.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: mv4_kill,
            },
            SeedCard {
                card: CardId(7),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: niv_mizzet,
            },
            SeedCard {
                card: CardId(8),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bolt,
            },
            SeedCard {
                card: CardId(9),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: cant_stay_away,
            },
            SeedCard {
                card: CardId(10),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: gy_goblin,
            },
            SeedCard {
                card: CardId(11),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: mv1_kill,
            },
            SeedCard {
                card: CardId(12),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: rethink,
            },
            SeedCard {
                card: CardId(13),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: bob_spell,
            },
        ],
        &[
            (ALICE, ManaType::Black, 4),
            (ALICE, ManaType::White, 1),
            (ALICE, ManaType::Green, 1),
            (ALICE, ManaType::Red, 1),
            (ALICE, ManaType::Blue, 1),
            (ALICE, ManaType::Colourless, 5),
            (BOB, ManaType::White, 1),
            (BOB, ManaType::Colourless, 2),
        ],
    );

    // (a) Protection from MV <= 3 rejects MV-1 kill, accepts MV-4 kill!
    assert!(
        game.advance(GameInput {
            basis: game.basis().clone(),
            actor: ALICE,
            command: GameCommand::CastWithResources {
                spell: object(&game, 2).id(),
                target: Some(TargetRef::Object(object(&game, 1).id())),
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::Black, 1)]),
                    ..Default::default()
                },
            },
        })
        .is_err(),
        "Protection from mana value 3 or less must reject MV-1 spell"
    );
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 3).id(),
            target: Some(TargetRef::Object(object(&game, 1).id())),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1), (ManaType::Colourless, 3)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 1).zone(),
        ObjectZone::Graveyard(BOB),
        "MV-4 spell must legally target and destroy creature with protection from MV <= 3"
    );

    // (c) Niv-Mizzet, Visionary: 3 noncombat damage to Bob draws 3 cards for Alice!
    let alice_hand_before = hand_count(&game, ALICE);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 8).id(),
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game); // Bolt deals 3 noncombat damage to Bob -> triggers Visionary!
    assert_eq!(life(&game, BOB), 17.into());
    assert_eq!(
        game.execution().window().entries().len(),
        1,
        "Visionary must trigger on noncombat damage dealt to opponent"
    );
    game = resolve_top(&game); // Visionary trigger resolves -> Alice draws 3 cards!
    assert_eq!(
        hand_count(&game, ALICE),
        alice_hand_before - 1 + 3,
        "Visionary must draw exactly 3 cards matching the 3 noncombat damage dealt"
    );

    // (d) Can't Stay Away: returns GY Goblin (#10) to battlefield; killing it exiles it instead!
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 9).id(),
            target: Some(TargetRef::Object(object(&game, 10).id())),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1), (ManaType::Black, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(object(&game, 10).zone(), ObjectZone::Battlefield);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 11).id(),
            target: Some(TargetRef::Object(object(&game, 10).id())),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 10).zone(),
        ObjectZone::Exile,
        "Creature returned by Can't Stay Away must be exiled when it would die"
    );

    // (e) Rethink: Bob casts 3-MV spell, Alice casts Rethink targeting it; Bob has 0 mana left -> countered!
    game = pass(&game); // Priority to Bob
    game = advance(
        &game,
        BOB,
        GameCommand::CastWithResources {
            spell: object(&game, 13).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1), (ManaType::Colourless, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let bob_spell_entry = game
        .execution()
        .window()
        .entries()
        .last()
        .expect("Bob spell on stack")
        .id();
    game = pass(&game); // Priority to Alice
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 12).id(),
            target: Some(TargetRef::Stack(bob_spell_entry)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1), (ManaType::Colourless, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game); // Rethink resolves -> counters Bob's 3-MV spell!
    if matches!(
        game.pending_decision().map(|d| d.frame()),
        Some(RuleFrame::ResolutionPayment(_))
    ) {
        game = reply(
            &game,
            DecisionReply::ResolutionPayment(ResolutionPaymentReply::Decline),
        );
    }
    assert_eq!(
        object(&game, 13).zone(),
        ObjectZone::Graveyard(BOB),
        "Rethink must counter Bob's 3-MV spell when Bob cannot pay 3"
    );
    assert_eq!(
        life(&game, BOB),
        17.into(),
        "Countered Bob Three Drop must not gain Bob life"
    );
}

#[test]
fn stage4a_adversarial_remediation_live_gameplay() {
    let vocab = test_vocab();

    // 1. Training Grounds (except_mana: false) applies to creature mana abilities with a 1-mana floor.
    let training_grounds = compile_card(
        &vocab,
        "Training Grounds",
        "Enchantment",
        Some("{U}"),
        None,
        "Activated abilities of creatures you control cost {2} less to activate. This effect can't reduce the mana in that cost to less than one mana.",
    );
    let mana_dork = compile_card(
        &vocab,
        "Costly Mana Dork",
        "Creature \u{2014} Elf",
        Some("{1}{G}"),
        Some(("1", "1")),
        "Haste\n{3}, {T}: Add {G}{G}.",
    );

    // 2. Spectral Shield (HIGH-1): targeting-only restriction must NOT detach Aura on SBA.
    let spectral_shield = compile_card(
        &vocab,
        "Spectral Shield Test",
        "Enchantment \u{2014} Aura",
        Some("{1}{W}{U}"),
        None,
        "Enchant creature\nEnchanted creature gets +0/+2 and can't be the target of spells.",
    );
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let shock = compile_card(
        &vocab,
        "Shock",
        "Instant",
        Some("{R}"),
        None,
        "Shock deals 2 damage to target creature.",
    );

    // 3. Can't Stay Away (HIGH-2 / Audit 2 #1): permanent Dies exile replacement survives cleanup into Turn 2.
    let cant_stay_away = compile_card(
        &vocab,
        "Cant Stay Away Test",
        "Sorcery",
        Some("{W}{B}"),
        None,
        "Return target creature card with mana value 3 or less from your graveyard to the battlefield. It gains \"If this creature would die, exile it instead.\"",
    );
    let murder = compile_card(
        &vocab,
        "Murder Test",
        "Instant",
        Some("{B}"),
        None,
        "Destroy target creature.",
    );

    // 4. OpponentsCardsDrawnThisTurn (HIGH-3): draw counts tracked unconditionally without draw-ordinal triggers.
    let draw_discount = compile_card(
        &vocab,
        "Heliod Discount Test",
        "Creature \u{2014} Wizard",
        Some("{3}{U}"),
        Some(("4", "4")),
        "Spells you cast cost {1} less to cast for each card your opponents have drawn this turn.",
    );
    let opponent_draw2 = compile_card(
        &vocab,
        "Opponent Draw Two",
        "Sorcery",
        Some("{U}"),
        None,
        "Target opponent draws two cards.",
    );
    let expensive_cantrip = compile_card(
        &vocab,
        "Four Drop Gain",
        "Instant",
        Some("{3}{U}"),
        None,
        "You gain 1 life.",
    );

    // 5. Poison counter mirroring into world_eval (HIGH-4): Corrupted static reads non-zero poison counters.
    let give_poison = compile_card(
        &vocab,
        "Infectious Inquiry Test",
        "Sorcery",
        Some("{B}"),
        None,
        "Target opponent gets three poison counters.",
    );
    let corrupted_creature = compile_card(
        &vocab,
        "Corrupted Knight",
        "Creature \u{2014} Knight",
        Some("{1}{W}"),
        Some(("2", "2")),
        "Corrupted \u{2014} This creature gets +2/+2 as long as an opponent has three or more poison counters.",
    );

    // 6. Winter Orb (HIGH-5): cannot keep non-optional permanents tapped when untapping satisfies all caps.
    let winter_orb = compile_card(
        &vocab,
        "Winter Orb Test",
        "Artifact",
        Some("{2}"),
        None,
        "Players can't untap more than one land during their untap steps.",
    );
    let forest = compile_card(
        &vocab,
        "Forest",
        "Basic Land \u{2014} Forest",
        None,
        None,
        "{T}: Add {G}.",
    );

    // 7. Rethink on {X} spell (HIGH-8): CR 202.3e includes chosen X in stack spell mana value.
    let rethink = compile_card(
        &vocab,
        "Rethink Test",
        "Instant",
        Some("{2}{U}"),
        None,
        "Counter target spell unless its controller pays {X}, where X is its mana value.",
    );
    let x_gain = compile_card(
        &vocab,
        "Stream of Life Test",
        "Instant",
        Some("{X}{W}"),
        None,
        "You gain X life.",
    );

    // 8. Niv-Mizzet, Visionary on self-sacrificing noncombat damage source (HIGH-10).
    let niv_mizzet = compile_card(
        &vocab,
        "Visionary Test",
        "Creature \u{2014} Wizard",
        Some("{4}{U}{R}"),
        Some(("5", "5")),
        "Whenever a source you control deals noncombat damage to an opponent, you draw that many cards.",
    );
    let sac_pinger = compile_card(
        &vocab,
        "Mogg Fanatic Test",
        "Creature \u{2014} Goblin",
        Some("{R}"),
        Some(("1", "1")),
        "Sacrifice this creature: This creature deals 2 damage to target opponent.",
    );

    // 9. LoseKeywords Layer 6 timestamp order (S12): losing flying does not suppress a later flying grant.
    let flier = compile_card(
        &vocab,
        "Wind Drake",
        "Creature \u{2014} Bird",
        Some("{2}{U}"),
        Some(("2", "2")),
        "Flying",
    );
    let lose_flying = compile_card(
        &vocab,
        "Grounded Test",
        "Instant",
        Some("{G}"),
        None,
        "Target creature loses flying until end of turn.",
    );
    let gain_flying = compile_card(
        &vocab,
        "Jump Test",
        "Instant",
        Some("{U}"),
        None,
        "Target creature gains flying until end of turn.",
    );

    // 10. Triggered ForEach ItsController (Audit 2 #2): applies per looped creature's controller, not trigger controller.
    let etb_foreach_life = compile_card(
        &vocab,
        "Generous Herald",
        "Creature \u{2014} Human",
        Some("{1}{W}"),
        Some(("1", "1")),
        "When this creature enters, for each creature, its controller gains 1 life.",
    );

    // --- Part A: Training Grounds mana ability, Spectral Shield SBA, Heliod draw discount, Poison static,
    //             Niv-Mizzet departed source, LoseKeywords Layer 6 timestamp, Triggered ForEach ItsController ---
    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: training_grounds,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: mana_dork,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: spectral_shield,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: shock,
            },
            SeedCard {
                card: CardId(6),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: draw_discount,
            },
            SeedCard {
                card: CardId(7),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: opponent_draw2,
            },
            SeedCard {
                card: CardId(8),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: expensive_cantrip,
            },
            SeedCard {
                card: CardId(9),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: give_poison,
            },
            SeedCard {
                card: CardId(10),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: corrupted_creature,
            },
            SeedCard {
                card: CardId(11),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: niv_mizzet,
            },
            SeedCard {
                card: CardId(12),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: sac_pinger,
            },
            SeedCard {
                card: CardId(13),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: flier,
            },
            SeedCard {
                card: CardId(14),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: lose_flying,
            },
            SeedCard {
                card: CardId(15),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: gain_flying,
            },
            SeedCard {
                card: CardId(16),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: etb_foreach_life,
            },
            SeedCard {
                card: CardId(17),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear.clone(),
            },
        ],
        &[
            (ALICE, ManaType::White, 4),
            (ALICE, ManaType::Blue, 5),
            (ALICE, ManaType::Black, 2),
            (ALICE, ManaType::Red, 2),
            (ALICE, ManaType::Green, 2),
            (ALICE, ManaType::Colourless, 5),
        ],
        10,
    );

    // (1) Training Grounds discounts Costly Mana Dork's {3}, {T}: Add {G}{G} to {1}, and rejects {0}.
    let dork_id = object(&game, 2).id();
    let dork_mana_id = game
        .execution()
        .current_characteristics(dork_id)
        .unwrap()
        .unwrap()
        .printed_text
        .mana
        .first()
        .expect("dork mana ability")
        .id;
    assert!(
        game.advance(GameInput {
            basis: game.basis().clone(),
            actor: ALICE,
            command: GameCommand::ActivateMana {
                source: dork_id,
                ability: spellwake_engine::mana::ManaAbilityRef::Printed(dork_mana_id),
            },
        })
        .is_err(),
        "Training Grounds must not reduce mana ability cost below 1 mana"
    );
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateManaWithPayment {
            source: dork_id,
            ability: spellwake_engine::mana::ManaAbilityRef::Printed(dork_mana_id),
            payment: pay_mana(&[(ManaType::Colourless, 1)]).unwrap(),
        },
    )
    .into_state();
    assert_eq!(
        object(&game, 2).tapped(),
        Some(true),
        "Training Grounds must allow activating {{3}},{{T}} creature mana ability for {{1}}"
    );

    // (2) Spectral Shield attaches to Alice's Bear (#4), stays on battlefield on SBA, and blocks Shock (#5).
    let alice_bear_id = object(&game, 4).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 3).id(),
            target: Some(TargetRef::Object(alice_bear_id)),
            payment: CastingPayment {
                mana: pay_mana(&[
                    (ManaType::White, 1),
                    (ManaType::Blue, 1),
                    (ManaType::Colourless, 1),
                ]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 3).zone(),
        ObjectZone::Battlefield,
        "Spectral Shield must remain attached on SBA despite targeting-only spell restriction"
    );
    assert!(
        game.advance(GameInput {
            basis: game.basis().clone(),
            actor: ALICE,
            command: GameCommand::CastWithResources {
                spell: object(&game, 5).id(),
                target: Some(TargetRef::Object(alice_bear_id)),
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::Red, 1)]),
                    ..Default::default()
                },
            },
        })
        .is_err(),
        "Spectral Shield must block Shock from targeting enchanted creature"
    );

    // (3) OpponentsCardsDrawnThisTurn: Bob draws 2 -> Four Drop Gain ({3}{U}) costs only {1}{U}!
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 7).id(),
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    let alice_life_pre_cantrip = life(&game, ALICE);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 8).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        life(&game, ALICE),
        alice_life_pre_cantrip.plus(&1.into()),
        "OpponentsCardsDrawnThisTurn must discount {{3}}{{U}} spell to {{1}}{{U}} after opponent draws 2 cards"
    );

    // (4) Poison counter mirroring: Bob gets 3 poison -> Corrupted Knight grows from 2/2 to 4/4.
    let corrupted_id = object(&game, 10).id();
    assert_eq!(
        game.execution()
            .current_characteristics(corrupted_id)
            .unwrap()
            .unwrap()
            .power_toughness
            .as_ref()
            .unwrap()
            .derived
            .power,
        2.into()
    );
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 9).id(),
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        game.execution()
            .current_characteristics(corrupted_id)
            .unwrap()
            .unwrap()
            .power_toughness
            .as_ref()
            .unwrap()
            .derived
            .power,
        4.into(),
        "Corrupted static must observe mirrored Poison counters and buff 2/2 to 4/4"
    );

    // (5) Niv-Mizzet, Visionary triggers when self-sacrificing creature deals 2 noncombat damage to Bob.
    let pinger_id = object(&game, 12).id();
    let pinger_ability = game
        .execution()
        .current_characteristics(pinger_id)
        .unwrap()
        .unwrap()
        .printed_text
        .activated
        .first()
        .expect("sac pinger ability")
        .id;
    let alice_hand_pre_niv = hand_count(&game, ALICE);
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateAbility {
            source: pinger_id,
            ability: pinger_ability,
            target: TargetRef::Player(BOB),
            payment: None,
        },
    )
    .into_state();
    assert_eq!(
        object(&game, 12).zone(),
        ObjectZone::Graveyard(ALICE),
        "Mogg Fanatic Test must be in graveyard before its ability resolves"
    );
    game = resolve_top(&game); // Deals 2 noncombat damage from departed source -> triggers Visionary!
    assert_eq!(
        game.execution().window().entries().len(),
        1,
        "Niv-Mizzet, Visionary must trigger on noncombat damage from a departed controlled source"
    );
    game = resolve_top(&game);
    assert_eq!(
        hand_count(&game, ALICE),
        alice_hand_pre_niv + 2,
        "Niv-Mizzet, Visionary must draw 2 cards from departed source damage"
    );

    // (6) LoseKeywords Layer 6 timestamp order: Wind Drake loses flying, then regains flying via Jump.
    let drake_id = object(&game, 13).id();
    assert!(
        game.execution()
            .current_characteristics(drake_id)
            .unwrap()
            .unwrap()
            .keywords
            .contains(&spellwake_engine::characteristics::KeywordAbility::Flying)
    );
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 14).id(),
            target: Some(TargetRef::Object(drake_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert!(
        !game
            .execution()
            .current_characteristics(drake_id)
            .unwrap()
            .unwrap()
            .keywords
            .contains(&spellwake_engine::characteristics::KeywordAbility::Flying),
        "Grounded must remove printed Flying"
    );
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 15).id(),
            target: Some(TargetRef::Object(drake_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert!(
        game.execution()
            .current_characteristics(drake_id)
            .unwrap()
            .unwrap()
            .keywords
            .contains(&spellwake_engine::characteristics::KeywordAbility::Flying),
        "Jump cast after Grounded must restore Flying per CR 613.7 Layer 6 timestamp order"
    );

    // (7) Triggered ForEach ItsController: Generous Herald ETB gains life for EACH creature's controller.
    // Alice controls: Mana Dork (#2), Bear (#4), Heliod (#6), Corrupted Knight (#10), Visionary (#11) + Herald (#16) = 6 creatures.
    // Bob controls: Wind Drake (#13), Bear (#17) = 2 creatures.
    let alice_life_pre_herald = life(&game, ALICE);
    let bob_life_pre_herald = life(&game, BOB);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 16).id(),
            target: None,
            payment: CastingPayment {
                // Heliod Discount Test discounts {1}{W} by 2 (Bob drew 2 cards) down to {W}.
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game); // Herald enters -> ETB trigger on stack
    game = resolve_top(&game); // ForEach creature, its controller gains 1 life
    assert_eq!(
        life(&game, ALICE),
        alice_life_pre_herald.plus(&6.into()),
        "Alice must gain 1 life for each of her 6 creatures"
    );
    assert_eq!(
        life(&game, BOB),
        bob_life_pre_herald.plus(&2.into()),
        "Bob must gain 1 life for each of his 2 creatures (ItsController must not bind to TriggerSubjectController)"
    );

    // --- Part B: Can't Stay Away surviving past Turn 1 cleanup, Winter Orb rejecting keeping 3/3 tapped,
    //             and Rethink reading {X} spell MV (CR 202.3e) ---
    let swamp = compile_card(
        &vocab,
        "Swamp",
        "Basic Land \u{2014} Swamp",
        None,
        None,
        "{T}: Add {B}.",
    );
    let mut game_b = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: cant_stay_away,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: bear,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: murder,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: winter_orb,
            },
            SeedCard {
                card: CardId(5),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: forest.clone(),
            },
            SeedCard {
                card: CardId(6),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: forest.clone(),
            },
            SeedCard {
                card: CardId(7),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: forest,
            },
            SeedCard {
                card: CardId(8),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: rethink,
            },
            SeedCard {
                card: CardId(9),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: x_gain,
            },
            SeedCard {
                card: CardId(10),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: swamp,
            },
        ],
        &[
            (ALICE, ManaType::White, 1),
            (ALICE, ManaType::Black, 2),
            (ALICE, ManaType::Blue, 1),
            (ALICE, ManaType::Colourless, 2),
            (BOB, ManaType::White, 1),
            (BOB, ManaType::Colourless, 6),
        ],
        8,
    );

    // (8) Cast Can't Stay Away on Turn 1 to return Alice's GY Bear (#2).
    game_b = advance(
        &game_b,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game_b, 1).id(),
            target: Some(TargetRef::Object(object(&game_b, 2).id())),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1), (ManaType::Black, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game_b = resolve_top(&game_b);
    assert_eq!(object(&game_b, 2).zone(), ObjectZone::Battlefield);

    // (9) Rethink on Bob's {X}{W} spell with X=3 (stack MV = 4 per CR 202.3e):
    // Bob spends {3}{W} leaving 3 colorless floating (enough for MV 1, NOT enough for MV 4!).
    game_b = pass(&game_b); // Priority to Bob
    game_b = advance(
        &game_b,
        BOB,
        GameCommand::CastWithResources {
            spell: object(&game_b, 9).id(),
            target: None,
            payment: CastingPayment {
                chosen_x: Some(3.into()),
                mana: pay_mana(&[(ManaType::White, 1), (ManaType::Colourless, 3)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let x_spell_entry = game_b
        .execution()
        .window()
        .entries()
        .last()
        .expect("Bob X spell on stack")
        .id();
    game_b = pass(&game_b); // Priority to Alice
    game_b = advance(
        &game_b,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game_b, 8).id(),
            target: Some(TargetRef::Stack(x_spell_entry)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1), (ManaType::Colourless, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game_b = resolve_top(&game_b);
    // If Rethink prompted, paying only 3 mana must fail because X=3 makes MV = 4!
    if let Some(pending) = game_b.pending_decision()
        && let RuleFrame::ResolutionPayment(frame) = pending.frame()
    {
        assert_eq!(
            frame.cost(),
            &spellwake_engine::mana::ManaCost::generic(4.into()),
            "Rethink on {{X}}{{W}} with X=3 must ask for {{4}}, got {:?}",
            frame.cost()
        );
        assert!(
            game_b
                .advance(GameInput {
                    basis: game_b.basis().clone(),
                    actor: BOB,
                    command: GameCommand::Reply {
                        decision: pending.id(),
                        choice: DecisionReply::ResolutionPayment(ResolutionPaymentReply::Pay(
                            pay_mana(&[(ManaType::Colourless, 3)]).unwrap(),
                        )),
                    },
                })
                .is_err(),
            "Rethink on {{X}}{{W}} with X=3 must require {{4}}, rejecting {{3}}"
        );
        game_b = reply(
            &game_b,
            DecisionReply::ResolutionPayment(ResolutionPaymentReply::Decline),
        );
    }
    assert_eq!(
        object(&game_b, 9).zone(),
        ObjectZone::Graveyard(BOB),
        "Rethink must counter X=3 spell when Bob only has 3 mana left (MV = 4)"
    );

    // Advance past Turn 1 cleanup into Bob's Turn 2 PrecombatMain.
    while !(game_b.execution().window().active_player() == BOB
        && game_b.turn().expect("turn").position().step == Step::PrecombatMain
        && matches!(
            game_b.execution().window().phase(),
            WindowPhase::Priority(PriorityPhase::Ready { holder }) if holder == BOB
        ))
    {
        if matches!(
            game_b.pending_decision().map(|p| p.frame()),
            Some(RuleFrame::Combat(_))
        ) {
            game_b = reply(&game_b, DecisionReply::DeclareAttackers(vec![]));
        } else {
            game_b = pass(&game_b);
        }
    }

    // (8 cont.) Now on Turn 2 (after Turn 1 cleanup!), Alice taps her Swamp and casts Murder
    // on the Bear (#2) returned by Can't Stay Away. Its permanent Dies exile replacement MUST STILL exile it!
    game_b = pass(&game_b); // Bob passes priority to Alice
    let swamp_id = object(&game_b, 10).id();
    let swamp_mana_id = game_b
        .execution()
        .current_characteristics(swamp_id)
        .unwrap()
        .unwrap()
        .printed_text
        .mana
        .first()
        .expect("Swamp mana ability")
        .id;
    game_b = advance(
        &game_b,
        ALICE,
        GameCommand::ActivateMana {
            source: swamp_id,
            ability: spellwake_engine::mana::ManaAbilityRef::Printed(swamp_mana_id),
        },
    )
    .into_state();
    game_b = advance(
        &game_b,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game_b, 3).id(),
            target: Some(TargetRef::Object(object(&game_b, 2).id())),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game_b = resolve_top(&game_b);
    assert_eq!(
        object(&game_b, 2).zone(),
        ObjectZone::Exile,
        "Can't Stay Away permanent Dies exile replacement must survive past cleanup into Turn 2"
    );

    // (10) Winter Orb (HIGH-5): tap all 3 of Bob's Forests, advance to Bob's next untap step,
    // verify keeping ALL 3 lands tapped is REJECTED (must untap 1 land!).
    let f1 = object(&game_b, 5).id();
    let f2 = object(&game_b, 6).id();
    let f3 = object(&game_b, 7).id();
    for land_id in [f1, f2, f3] {
        let mana_id = game_b
            .execution()
            .current_characteristics(land_id)
            .unwrap()
            .unwrap()
            .printed_text
            .mana
            .first()
            .expect("Forest mana ability")
            .id;
        game_b = advance(
            &game_b,
            BOB,
            GameCommand::ActivateMana {
                source: land_id,
                ability: spellwake_engine::mana::ManaAbilityRef::Printed(mana_id),
            },
        )
        .into_state();
    }
    let mut saw_winter_orb = false;
    for _ in 0..80 {
        if let Some(pending) = game_b.pending_decision() {
            match pending.frame() {
                RuleFrame::Combat(_) => {
                    game_b = reply(&game_b, DecisionReply::DeclareAttackers(vec![]));
                    continue;
                }
                RuleFrame::UntapKeepTapped(frame) => {
                    saw_winter_orb = true;
                    assert_eq!(frame.chooser(), BOB);
                    // Reject keeping ALL 3 lands tapped (none of them has "you may choose not to untap").
                    assert!(
                        game_b
                            .advance(GameInput {
                                basis: game_b.basis().clone(),
                                actor: BOB,
                                command: GameCommand::Reply {
                                    decision: pending.id(),
                                    choice: DecisionReply::UntapKeepTapped(vec![f1, f2, f3]),
                                },
                            })
                            .is_err(),
                        "Winter Orb must reject keeping all 3 lands tapped when untapping 1 satisfies the cap"
                    );
                    // Accept keeping 2 tapped -> 1 untaps!
                    game_b = reply(&game_b, DecisionReply::UntapKeepTapped(vec![f1, f2]));
                    break;
                }
                other => {
                    panic!("unexpected pending decision while advancing to Bob's untap: {other:?}")
                }
            }
        }
        game_b = pass(&game_b);
    }
    assert!(
        saw_winter_orb,
        "Winter Orb must emit UntapKeepTapped frame on Bob's untap step"
    );
    assert_eq!(object(&game_b, 5).tapped(), Some(true));
    assert_eq!(object(&game_b, 6).tapped(), Some(true));
    assert_eq!(object(&game_b, 7).tapped(), Some(false));
}

#[test]
fn stage4a_gate4a_blocker_regression_live_gameplay() {
    let vocab = test_vocab();

    // Stage 4B B1: Search for Glory and Monument to Perfection now lower cleanly as single-card
    // disjunctive 3-way ObjectFilter::AnyOf searches (never 3-card tutors), and Curse of Conformity
    // lowers cleanly with true ControllerSelector::EnchantedPlayer.
    let search_for_glory = compile_card(
        &vocab,
        "Search for Glory",
        "Sorcery",
        Some("{2}{W}"),
        None,
        "Search your library for a snow permanent card, a legendary card, or a Saga card, reveal it, put it into your hand, then shuffle.",
    );
    assert!(
        matches!(
            &search_for_glory.kind,
            spellwake_engine::program::ProgramKind::Spell(spell)
                if matches!(
                    spell.body.instructions.first(),
                    Some(spellwake_engine::program::Instruction::SearchLibrary { filter })
                        if filter.count == spellwake_engine::program::SearchCount::UpTo(1)
                            && filter.conjunctive_slots.is_empty()
                )
        ),
        "Search for Glory must lower as a single-card (UpTo(1)) disjunctive search"
    );
    let monument = compile_card(
        &vocab,
        "Monument to Perfection",
        "Artifact",
        Some("{2}"),
        None,
        "{3}, {T}: Search your library for a basic land card, a Sphere card, or a Locus card, reveal it, put it into your hand, then shuffle.",
    );
    assert!(monument.validate(&vocab).is_ok());
    let curse_of_conformity = compile_card(
        &vocab,
        "Curse of Conformity",
        "Enchantment \u{2014} Aura Curse",
        Some("{4}{W}"),
        None,
        "Enchant player\nNonlegendary creatures enchanted player controls have base power and toughness 3/3 and lose all creature types.",
    );
    assert!(curse_of_conformity.validate(&vocab).is_ok());

    // Blocker 2: Trigger doublers must enforce event-source controller AND SpellCopied filter/copier!
    let naban = compile_card(
        &vocab,
        "Wizard ETB Doubler Test",
        "Legendary Creature \u{2014} Human Wizard",
        Some("{1}{U}"),
        Some(("2", "1")),
        "If a Wizard you control entering causes a triggered ability of a permanent you control to trigger, that ability triggers an additional time.",
    );
    let wizard_watcher = compile_card(
        &vocab,
        "Wizard Watcher",
        "Enchantment",
        Some("{W}"),
        None,
        "Whenever a Wizard enters, you gain 1 life.",
    );
    let simple_wizard = compile_card(
        &vocab,
        "Simple Wizard",
        "Creature \u{2014} Human Wizard",
        Some("{U}"),
        Some(("1", "1")),
        "",
    );
    let wulfgar = compile_card(
        &vocab,
        "Wulfgar Test",
        "Legendary Creature \u{2014} Human Warrior",
        Some("{3}{R}{G}"),
        Some(("4", "4")),
        "If a creature you control attacking causes a triggered ability of a permanent you control to trigger, that ability triggers an additional time.",
    );
    let attack_watcher = compile_card(
        &vocab,
        "Attack Watcher",
        "Enchantment",
        Some("{W}"),
        None,
        "Whenever a creature attacks, you gain 1 life.",
    );
    let felix = compile_card(
        &vocab,
        "Felix Test",
        "Legendary Creature \u{2014} Human Rogue",
        Some("{2}{B}{G}{U}"),
        Some(("5", "4")),
        "If a creature you control dealing combat damage to a player causes a triggered ability of a permanent you control to trigger, that ability triggers an additional time.",
    );
    let combat_dmg_watcher = compile_card(
        &vocab,
        "Combat Damage Watcher",
        "Enchantment",
        Some("{W}"),
        None,
        "Whenever a creature deals combat damage to a player, you gain 1 life.",
    );
    let veyran = compile_card(
        &vocab,
        "Veyran Test",
        "Legendary Creature \u{2014} Human Wizard",
        Some("{1}{U}{R}"),
        Some(("2", "2")),
        "If you casting or copying an instant or sorcery spell causes a triggered ability of a permanent you control to trigger, that ability triggers an additional time.",
    );
    let spell_watcher = compile_card(
        &vocab,
        "Spell Watcher",
        "Enchantment",
        Some("{W}"),
        None,
        "Whenever a player casts or copies an instant or sorcery spell, you gain 1 life.",
    );
    let ping_instant = compile_card(
        &vocab,
        "Tiny Instant",
        "Instant",
        Some("{U}"),
        None,
        "You gain 1 life.",
    );
    let copy_instant = compile_card(
        &vocab,
        "Twincast Test",
        "Instant",
        Some("{U}{U}"),
        None,
        "Copy target instant or sorcery spell.",
    );
    let haste_bear = compile_card(
        &vocab,
        "Haste Bear",
        "Creature \u{2014} Bear",
        Some("{1}{R}"),
        Some(("2", "2")),
        "Haste",
    );

    // --- Part A: Naban (Enters) & Veyran (SpellCast + SpellCopied) ---
    let mut game_a = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: naban,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: wizard_watcher,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: simple_wizard.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: simple_wizard,
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: veyran,
            },
            SeedCard {
                card: CardId(6),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: spell_watcher,
            },
            SeedCard {
                card: CardId(7),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: ping_instant.clone(),
            },
            SeedCard {
                card: CardId(8),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: ping_instant,
            },
            SeedCard {
                card: CardId(9),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: copy_instant.clone(),
            },
            SeedCard {
                card: CardId(10),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: copy_instant,
            },
        ],
        &[(ALICE, ManaType::Blue, 6), (BOB, ManaType::Blue, 6)],
        8,
    );

    let flush_triggers = |mut g: GameState| -> GameState {
        while let Some(RuleFrame::Triggers(order)) = g.pending_decision().map(|p| p.frame().clone())
        {
            g = reply(&g, DecisionReply::OrderTriggers(order.instances().to_vec()));
        }
        g
    };

    // 1. Naban positive: Alice casts Simple Wizard (#3) -> Wizard Watcher triggers TWICE (+2 life).
    let alice_life_0 = life(&game_a, ALICE);
    game_a = advance(
        &game_a,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game_a, 3).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game_a = flush_triggers(resolve_top(&game_a)); // Wizard enters -> 2 triggers on stack
    assert_eq!(
        game_a.execution().window().entries().len(),
        2,
        "Naban must double Alice's Wizard Watcher when Alice's Wizard enters"
    );
    game_a = resolve_top(&game_a);
    game_a = resolve_top(&game_a);
    assert_eq!(life(&game_a, ALICE), alice_life_0.plus(&2.into()));

    // 2. Veyran positive (Cast + Copy): Alice casts Tiny Instant (#7) -> Spell Watcher triggers TWICE (+2).
    //    Before Tiny Instant resolves, Alice casts Twincast Test (#9) targeting Tiny Instant:
    //    casting Twincast triggers Spell Watcher TWICE (+2), and Twincast copying Tiny Instant triggers TWICE (+2)!
    let alice_life_1 = life(&game_a, ALICE);
    game_a = flush_triggers(
        advance(
            &game_a,
            ALICE,
            GameCommand::CastWithResources {
                spell: object(&game_a, 7).id(),
                target: None,
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::Blue, 1)]),
                    ..Default::default()
                },
            },
        )
        .into_state(),
    );
    // Stack: [Tiny Instant, Trigger, Trigger]
    assert_eq!(
        game_a.execution().window().entries().len(),
        3,
        "Veyran must double Spell Watcher when Alice casts Tiny Instant"
    );
    let tiny_instant_entry = game_a.execution().window().entries()[0].id();
    game_a = resolve_top(&game_a);
    game_a = resolve_top(&game_a);
    assert_eq!(life(&game_a, ALICE), alice_life_1.plus(&2.into()));

    // Alice casts Twincast (#9) targeting Tiny Instant on stack -> 2 cast triggers, then resolving Twincast
    // creates a spell copy -> 2 copy triggers!
    let alice_life_2 = life(&game_a, ALICE);
    game_a = flush_triggers(
        advance(
            &game_a,
            ALICE,
            GameCommand::CastWithResources {
                spell: object(&game_a, 9).id(),
                target: Some(TargetRef::Stack(tiny_instant_entry)),
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::Blue, 2)]),
                    ..Default::default()
                },
            },
        )
        .into_state(),
    );
    // Stack: [Tiny Instant, Twincast, Trigger, Trigger]
    assert_eq!(game_a.execution().window().entries().len(), 4);
    game_a = resolve_top(&game_a); // cast trigger 1
    game_a = resolve_top(&game_a); // cast trigger 2
    assert_eq!(life(&game_a, ALICE), alice_life_2.plus(&2.into()));
    game_a = flush_triggers(resolve_top(&game_a)); // Twincast resolves -> copies Tiny Instant -> 2 copy triggers!
    // Stack: [Tiny Instant, Tiny Instant Copy, Copy Trigger 1, Copy Trigger 2]
    assert_eq!(
        game_a.execution().window().entries().len(),
        4,
        "Veyran must double Spell Watcher when Alice copies an instant spell"
    );
    while !game_a.execution().window().entries().is_empty() {
        game_a = resolve_top(&game_a);
    }
    // +2 (cast triggers) + 2 (copy triggers) + 1 (copy resolves) + 1 (original resolves) = +6
    assert_eq!(life(&game_a, ALICE), alice_life_2.plus(&6.into()));

    // 3. Veyran NEGATIVE (Bob casts & Bob copies): Bob casts Tiny Instant (#8) and Bob copies it (#10).
    //    Alice's Veyran MUST NOT double either Bob's cast or Bob's copy!
    let alice_life_3 = life(&game_a, ALICE);
    game_a = pass(&game_a); // Priority to Bob
    game_a = flush_triggers(
        advance(
            &game_a,
            BOB,
            GameCommand::CastWithResources {
                spell: object(&game_a, 8).id(),
                target: None,
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::Blue, 1)]),
                    ..Default::default()
                },
            },
        )
        .into_state(),
    );
    // Stack: [Bob Tiny Instant, 1 Trigger (NOT 2!)]
    assert_eq!(
        game_a.execution().window().entries().len(),
        2,
        "Veyran MUST NOT double Spell Watcher when opponent Bob casts an instant"
    );
    let bob_tiny_entry = game_a.execution().window().entries()[0].id();
    game_a = resolve_top(&game_a); // 1 trigger resolves (+1)
    assert_eq!(life(&game_a, ALICE), alice_life_3.plus(&1.into()));

    // Bob casts Twincast (#10) targeting Bob's Tiny Instant -> 1 cast trigger, then 1 copy trigger!
    game_a = pass(&game_a); // Priority to Bob
    game_a = flush_triggers(
        advance(
            &game_a,
            BOB,
            GameCommand::CastWithResources {
                spell: object(&game_a, 10).id(),
                target: Some(TargetRef::Stack(bob_tiny_entry)),
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::Blue, 2)]),
                    ..Default::default()
                },
            },
        )
        .into_state(),
    );
    assert_eq!(
        game_a.execution().window().entries().len(),
        3,
        "Veyran MUST NOT double Spell Watcher when opponent Bob casts Twincast"
    );
    game_a = resolve_top(&game_a); // 1 cast trigger (+1)
    game_a = flush_triggers(resolve_top(&game_a)); // Bob's Twincast resolves -> copies Tiny Instant -> ONLY 1 copy trigger!
    assert_eq!(
        game_a.execution().window().entries().len(),
        3,
        "Veyran MUST NOT double Spell Watcher when opponent Bob copies an instant"
    );
    while !game_a.execution().window().entries().is_empty() {
        game_a = resolve_top(&game_a);
    }
    assert_eq!(
        life(&game_a, ALICE),
        alice_life_3.plus(&3.into()),
        "Alice must gain exactly 3 life total (1 + 1 + 1, zero doublings) from Bob's casts and copy"
    );

    // 4. Naban NEGATIVE: advance to Bob's PrecombatMain, give Bob a blue mana via Island? Wait:
    //    instead check Bob's Wizard entering on Bob's turn by seeding Bob an Island!
    let island = compile_card(
        &vocab,
        "Island",
        "Basic Land \u{2014} Island",
        None,
        None,
        "{T}: Add {U}.",
    );
    let mut game_naban_neg = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: compile_card(
                    &vocab,
                    "Wizard ETB Doubler Test",
                    "Legendary Creature \u{2014} Human Wizard",
                    Some("{1}{U}"),
                    Some(("2", "1")),
                    "If a Wizard you control entering causes a triggered ability of a permanent you control to trigger, that ability triggers an additional time.",
                ),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: compile_card(
                    &vocab,
                    "Wizard Watcher",
                    "Enchantment",
                    Some("{W}"),
                    None,
                    "Whenever a Wizard enters, you gain 1 life.",
                ),
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: compile_card(
                    &vocab,
                    "Simple Wizard",
                    "Creature \u{2014} Human Wizard",
                    Some("{U}"),
                    Some(("1", "1")),
                    "",
                ),
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: island,
            },
        ],
        &[],
        8,
    );
    while !(game_naban_neg.execution().window().active_player() == BOB
        && game_naban_neg.turn().expect("turn").position().step == Step::PrecombatMain
        && matches!(
            game_naban_neg.execution().window().phase(),
            WindowPhase::Priority(PriorityPhase::Ready { holder }) if holder == BOB
        ))
    {
        if matches!(
            game_naban_neg.pending_decision().map(|p| p.frame()),
            Some(RuleFrame::Combat(_))
        ) {
            game_naban_neg = reply(&game_naban_neg, DecisionReply::DeclareAttackers(vec![]));
        } else {
            game_naban_neg = pass(&game_naban_neg);
        }
    }
    let island_id = object(&game_naban_neg, 4).id();
    let island_mana = game_naban_neg
        .execution()
        .current_characteristics(island_id)
        .unwrap()
        .unwrap()
        .printed_text
        .mana
        .first()
        .expect("Island mana")
        .id;
    game_naban_neg = advance(
        &game_naban_neg,
        BOB,
        GameCommand::ActivateMana {
            source: island_id,
            ability: spellwake_engine::mana::ManaAbilityRef::Printed(island_mana),
        },
    )
    .into_state();
    let alice_life_naban = life(&game_naban_neg, ALICE);
    game_naban_neg = advance(
        &game_naban_neg,
        BOB,
        GameCommand::CastWithResources {
            spell: object(&game_naban_neg, 3).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game_naban_neg = resolve_top(&game_naban_neg); // Bob's Wizard enters -> ONLY 1 trigger!
    assert_eq!(
        game_naban_neg.execution().window().entries().len(),
        1,
        "Naban MUST NOT double Alice's Wizard Watcher when opponent Bob's Wizard enters"
    );
    game_naban_neg = resolve_top(&game_naban_neg);
    assert_eq!(
        life(&game_naban_neg, ALICE),
        alice_life_naban.plus(&1.into())
    );

    // --- Part B: Wulfgar (Attacks) & Felix Five-Boots (CombatDamageToPlayer) positive + negative ---
    let mut game_b = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: wulfgar,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: attack_watcher,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: felix,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: combat_dmg_watcher,
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: haste_bear.clone(),
            },
            SeedCard {
                card: CardId(6),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: haste_bear,
            },
        ],
        &[],
        8,
    );

    // 5. Wulfgar + Felix POSITIVE: Alice attacks Bob with Haste Bear (#5) (unblocked).
    //    Attack Watcher triggers TWICE (+2) and Combat Damage Watcher triggers TWICE (+2)!
    let alice_bear_id = object(&game_b, 5).id();
    let alice_life_b0 = life(&game_b, ALICE);
    while !matches!(
        game_b.pending_decision().map(|p| p.frame()),
        Some(RuleFrame::Combat(
            spellwake_engine::combat::CombatDecision::Attackers(_)
        ))
    ) {
        game_b = pass(&game_b);
    }
    game_b = flush_triggers(reply(
        &game_b,
        DecisionReply::DeclareAttackers(vec![spellwake_engine::combat::AttackDeclaration {
            attacker: alice_bear_id,
            defender: BOB,
            defending_planeswalker: None,
        }]),
    ));
    assert_eq!(
        game_b.execution().window().entries().len(),
        2,
        "Wulfgar must double Attack Watcher when Alice's creature attacks"
    );
    game_b = resolve_top(&game_b);
    game_b = resolve_top(&game_b);
    assert_eq!(life(&game_b, ALICE), alice_life_b0.plus(&2.into()));

    // Advance through blockers (Bob declines) to combat damage -> Felix doubles Combat Damage Watcher (+2)!
    let alice_life_b1 = life(&game_b, ALICE);
    while !matches!(
        game_b.pending_decision().map(|p| p.frame()),
        Some(RuleFrame::Combat(
            spellwake_engine::combat::CombatDecision::Blockers(_)
        ))
    ) {
        game_b = pass(&game_b);
    }
    game_b = flush_triggers(reply(&game_b, DecisionReply::DeclareBlockers(vec![])));
    while game_b.execution().window().entries().is_empty() {
        game_b = flush_triggers(pass(&game_b));
    }
    assert_eq!(
        game_b.execution().window().entries().len(),
        2,
        "Felix Five-Boots must double Combat Damage Watcher when Alice's creature deals combat damage"
    );
    game_b = resolve_top(&game_b);
    game_b = resolve_top(&game_b);
    assert_eq!(life(&game_b, ALICE), alice_life_b1.plus(&2.into()));

    // 6. Wulfgar + Felix NEGATIVE: advance to Bob's Declare Attackers. Bob attacks Alice with Bob's Bear (#6).
    //    Attack Watcher triggers ONLY ONCE (+1) and Combat Damage Watcher triggers ONLY ONCE (+1)!
    let bob_bear_id = object(&game_b, 6).id();
    while !(game_b.execution().window().active_player() == BOB
        && matches!(
            game_b.pending_decision().map(|p| p.frame()),
            Some(RuleFrame::Combat(
                spellwake_engine::combat::CombatDecision::Attackers(_)
            ))
        ))
    {
        if matches!(
            game_b.pending_decision().map(|p| p.frame()),
            Some(RuleFrame::Combat(
                spellwake_engine::combat::CombatDecision::Attackers(_)
            ))
        ) {
            game_b = reply(&game_b, DecisionReply::DeclareAttackers(vec![]));
        } else {
            game_b = pass(&game_b);
        }
    }
    let alice_life_b2 = life(&game_b, ALICE);
    game_b = flush_triggers(reply(
        &game_b,
        DecisionReply::DeclareAttackers(vec![spellwake_engine::combat::AttackDeclaration {
            attacker: bob_bear_id,
            defender: ALICE,
            defending_planeswalker: None,
        }]),
    ));
    assert_eq!(
        game_b.execution().window().entries().len(),
        1,
        "Wulfgar MUST NOT double Attack Watcher when opponent Bob's creature attacks"
    );
    game_b = resolve_top(&game_b);
    assert_eq!(life(&game_b, ALICE), alice_life_b2.plus(&1.into()));

    // Alice declares no blockers -> Bob's 2/2 deals 2 combat damage to Alice (-2) -> Combat Damage Watcher triggers ONCE (+1)!
    let alice_life_b3 = life(&game_b, ALICE);
    while !matches!(
        game_b.pending_decision().map(|p| p.frame()),
        Some(RuleFrame::Combat(
            spellwake_engine::combat::CombatDecision::Blockers(_)
        ))
    ) {
        game_b = pass(&game_b);
    }
    game_b = flush_triggers(reply(&game_b, DecisionReply::DeclareBlockers(vec![])));
    while game_b.execution().window().entries().is_empty() {
        game_b = flush_triggers(pass(&game_b));
    }
    assert_eq!(
        game_b.execution().window().entries().len(),
        1,
        "Felix Five-Boots MUST NOT double Combat Damage Watcher when opponent Bob's creature deals combat damage"
    );
    game_b = resolve_top(&game_b);
    assert_eq!(
        life(&game_b, ALICE),
        alice_life_b3.minus(&2.into()).plus(&1.into()),
        "Alice must lose 2 from combat damage and gain exactly 1 (NOT 2) from Combat Damage Watcher"
    );
}

#[test]
fn stage4b_mega_wave_b1_pillar1_live_gameplay() {
    let vocab = test_vocab();
    const CHARLIE: SeatId = SeatId(2);

    // 1. Self-spell cost modifier: Cryptic Serpent ({5}{U}{U}, -1 per instant/sorcery in your GY)
    //    must discount ITSELF (2 instants -> {3}{U}{U}) and NEVER discount other spells!
    let serpent = compile_card(
        &vocab,
        "Cryptic Serpent Test",
        "Creature \u{2014} Elemental",
        Some("{5}{U}{U}"),
        Some(("6", "5")),
        "This spell costs {1} less to cast for each instant and sorcery card in your graveyard.",
    );
    let bolt_gy = compile_card(
        &vocab,
        "Bolt GY",
        "Instant",
        Some("{R}"),
        None,
        "Bolt GY deals 1 damage to any target.",
    );
    let plain_spell = compile_card(
        &vocab,
        "Two Drop Gain",
        "Instant",
        Some("{1}{U}"),
        None,
        "You gain 1 life.",
    );

    // 2. Disjunctive 3-way ObjectFilter::AnyOf: Search for Glory (snow, legendary, or Saga -> UpTo(1))
    let search_for_glory = compile_card(
        &vocab,
        "Search for Glory",
        "Sorcery",
        Some("{2}{W}"),
        None,
        "Search your library for a snow permanent card, a legendary card, or a Saga card, reveal it, put it into your hand, then shuffle.",
    );
    let leg_elf = compile_card(
        &vocab,
        "Legendary Elf",
        "Legendary Creature \u{2014} Elf",
        Some("{G}"),
        Some(("1", "1")),
        "",
    );
    let snow_bear = compile_card(
        &vocab,
        "Snow Bear",
        "Snow Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let plain_goblin = compile_card(
        &vocab,
        "Plain Goblin",
        "Creature \u{2014} Goblin",
        Some("{R}"),
        Some(("1", "1")),
        "",
    );

    // 3. Conjunctive multi-slot LibrarySearch: Conflux (W, U, B, R, G)
    let conflux = compile_card(
        &vocab,
        "Conflux",
        "Sorcery",
        Some("{3}{W}{U}{B}{R}{G}"),
        None,
        "Search your library for a white card, a blue card, a black card, a red card, and a green card. Reveal those cards, put them into your hand, then shuffle.",
    );
    let white_a = compile_card(
        &vocab,
        "White Soldier A",
        "Creature \u{2014} Human Soldier",
        Some("{W}"),
        Some(("1", "1")),
        "",
    );
    let white_b = compile_card(
        &vocab,
        "White Soldier B",
        "Creature \u{2014} Human Soldier",
        Some("{W}"),
        Some(("1", "1")),
        "",
    );
    let uw_bird = compile_card(
        &vocab,
        "Azorius Bird",
        "Creature \u{2014} Bird",
        Some("{W}{U}"),
        Some(("2", "2")),
        "",
    );

    // 4. Disambiguated Blocking / BlockingOrBlockedBy: Battle-Scarred Goblin & Trial
    let scarred_goblin = compile_card(
        &vocab,
        "Battle-Scarred Goblin",
        "Creature \u{2014} Goblin Warrior",
        Some("{1}{R}"),
        Some(("2", "2")),
        "Haste\nWhenever this creature becomes blocked, it deals 1 damage to each creature blocking it.",
    );
    let trial = compile_card(
        &vocab,
        "Trial",
        "Instant",
        Some("{U}"),
        None,
        "Return all creatures blocking or blocked by target creature to their owners' hands.",
    );
    let blocker_elf = compile_card(
        &vocab,
        "Blocker Elf",
        "Creature \u{2014} Elf",
        Some("{G}"),
        Some(("1", "1")),
        "",
    );
    let bystander_elf = compile_card(
        &vocab,
        "Bystander Elf",
        "Creature \u{2014} Elf",
        Some("{G}"),
        Some(("1", "1")),
        "",
    );
    let tough_blocker = compile_card(
        &vocab,
        "Tough Blocker Bear",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );

    // --- Part A1: Cryptic Serpent self-cost reduction + Search for Glory (2-card library) ---
    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: serpent,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: bolt_gy.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: bolt_gy,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: plain_spell,
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: search_for_glory,
            },
            SeedCard {
                card: CardId(6),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: leg_elf,
            },
            SeedCard {
                card: CardId(8),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: plain_goblin,
            },
        ],
        &[
            (ALICE, ManaType::White, 4),
            (ALICE, ManaType::Blue, 6),
            (ALICE, ManaType::Colourless, 10),
        ],
        0,
    );
    let _ = snow_bear;

    // (1a) Cryptic Serpent with 2 instants in GY costs {3}{U}{U}: rejects {2}{U}{U}, accepts {3}{U}{U}.
    assert!(
        game.advance(GameInput {
            basis: game.basis().clone(),
            actor: ALICE,
            command: GameCommand::CastWithResources {
                spell: object(&game, 1).id(),
                target: None,
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::Blue, 2), (ManaType::Colourless, 2)]),
                    ..Default::default()
                },
            },
        })
        .is_err(),
        "Cryptic Serpent with 2 GY instants must reject 2UU (needs 3UU)"
    );
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 2), (ManaType::Colourless, 3)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(object(&game, 1).zone(), ObjectZone::Battlefield);

    // (1b) NEGATIVE: Cryptic Serpent on battlefield MUST NOT discount other spells (`Two Drop Gain` {1}{U} rejects {U}).
    assert!(
        game.advance(GameInput {
            basis: game.basis().clone(),
            actor: ALICE,
            command: GameCommand::CastWithResources {
                spell: object(&game, 4).id(),
                target: None,
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::Blue, 1)]),
                    ..Default::default()
                },
            },
        })
        .is_err(),
        "Cryptic Serpent's self-spell cost reduction MUST NOT discount other spells"
    );

    // (2) Search for Glory: disjunctive 3-way AnyOf search accepts 1 Legendary, rejects non-matching Goblin.
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 5).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1), (ManaType::Colourless, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = pass(&game);
    game = pass(&game);
    let sf_pending = game
        .pending_decision()
        .expect("Search for Glory search prompt");
    let goblin_id = object(&game, 8).id();
    let leg_id = object(&game, 6).id();
    assert!(
        game.advance(GameInput {
            basis: game.basis().clone(),
            actor: ALICE,
            command: GameCommand::Reply {
                decision: sf_pending.id(),
                choice: DecisionReply::LibraryTop(LibraryTopReply::Search {
                    selected: Some(goblin_id),
                }),
            },
        })
        .is_err(),
        "Search for Glory must reject non-snow, non-legendary, non-Saga Goblin"
    );
    game = reply(
        &game,
        DecisionReply::LibraryTop(LibraryTopReply::Search {
            selected: Some(leg_id),
        }),
    );
    assert_eq!(object(&game, 6).zone(), ObjectZone::Hand(ALICE));

    // --- Part A2: Conflux conjunctive 5-slot search (3-card library: W, W, UW) ---
    let mut game_cf = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(9),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: conflux,
            },
            SeedCard {
                card: CardId(10),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: white_a,
            },
            SeedCard {
                card: CardId(11),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: white_b,
            },
            SeedCard {
                card: CardId(12),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: uw_bird,
            },
        ],
        &[
            (ALICE, ManaType::White, 1),
            (ALICE, ManaType::Blue, 1),
            (ALICE, ManaType::Black, 1),
            (ALICE, ManaType::Red, 1),
            (ALICE, ManaType::Green, 1),
            (ALICE, ManaType::Colourless, 3),
        ],
        0,
    );
    game_cf = advance(
        &game_cf,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game_cf, 9).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[
                    (ManaType::White, 1),
                    (ManaType::Blue, 1),
                    (ManaType::Black, 1),
                    (ManaType::Red, 1),
                    (ManaType::Green, 1),
                    (ManaType::Colourless, 3),
                ]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game_cf = pass(&game_cf);
    game_cf = pass(&game_cf);
    let cf_pending = game_cf.pending_decision().expect("Conflux search prompt");
    let wa_id = object(&game_cf, 10).id();
    let wb_id = object(&game_cf, 11).id();
    let uw_id = object(&game_cf, 12).id();
    assert!(
        game_cf
            .advance(GameInput {
                basis: game_cf.basis().clone(),
                actor: ALICE,
                command: GameCommand::Reply {
                    decision: cf_pending.id(),
                    choice: DecisionReply::LibraryTop(LibraryTopReply::SearchWithEntryColors {
                        selected: vec![wa_id, wb_id],
                        colors: vec![],
                    }),
                },
            })
            .is_err(),
        "Conflux must reject two mono-white cards competing for the single white slot"
    );
    game_cf = reply(
        &game_cf,
        DecisionReply::LibraryTop(LibraryTopReply::SearchWithEntryColors {
            selected: vec![wa_id, uw_id],
            colors: vec![],
        }),
    );
    assert_eq!(object(&game_cf, 10).zone(), ObjectZone::Hand(ALICE));
    assert_eq!(object(&game_cf, 12).zone(), ObjectZone::Hand(ALICE));
    assert_eq!(object(&game_cf, 11).zone(), ObjectZone::Library(ALICE));

    // --- Part B: Battle-Scarred Goblin (Blocking) + Trial (BlockingOrBlockedBy) ---
    let island = compile_card(
        &vocab,
        "Island",
        "Basic Land \u{2014} Island",
        None,
        None,
        "{T}: Add {U}.",
    );
    let mut game_c = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: scarred_goblin,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: trial,
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: blocker_elf,
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bystander_elf,
            },
            SeedCard {
                card: CardId(5),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: tough_blocker,
            },
            SeedCard {
                card: CardId(6),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: island,
            },
        ],
        &[],
    );
    let gob_id = object(&game_c, 1).id();
    let blk_elf_id = object(&game_c, 3).id();
    let tough_blk_id = object(&game_c, 5).id();
    while !matches!(
        game_c.pending_decision().map(|p| p.frame()),
        Some(RuleFrame::Combat(
            spellwake_engine::combat::CombatDecision::Attackers(_)
        ))
    ) {
        game_c = pass(&game_c);
    }
    game_c = reply(
        &game_c,
        DecisionReply::DeclareAttackers(vec![spellwake_engine::combat::AttackDeclaration {
            attacker: gob_id,
            defender: BOB,
            defending_planeswalker: None,
        }]),
    );
    while !matches!(
        game_c.pending_decision().map(|p| p.frame()),
        Some(RuleFrame::Combat(
            spellwake_engine::combat::CombatDecision::Blockers(_)
        ))
    ) {
        game_c = pass(&game_c);
    }
    game_c = reply(
        &game_c,
        DecisionReply::DeclareBlockers(vec![
            spellwake_engine::combat::BlockDeclaration {
                blocker: blk_elf_id,
                attacker: gob_id,
            },
            spellwake_engine::combat::BlockDeclaration {
                blocker: tough_blk_id,
                attacker: gob_id,
            },
        ]),
    );
    assert_eq!(
        game_c.execution().window().entries().len(),
        1,
        "Battle-Scarred Goblin must trigger when blocked"
    );
    game_c = resolve_top(&game_c);
    assert_eq!(
        object(&game_c, 3).zone(),
        ObjectZone::Graveyard(BOB),
        "Battle-Scarred Goblin must deal 1 lethal damage to 1/1 Blocker Elf"
    );
    assert_eq!(
        object(&game_c, 4).zone(),
        ObjectZone::Battlefield,
        "Battle-Scarred Goblin must NOT damage uninvolved 1/1 Bystander Elf"
    );
    // Tap Alice's Island (#6) for {U}, then cast Trial targeting Tough Blocker Bear (#5) -> returns Goblin, leaves Bystander Elf!
    let island_id = object(&game_c, 6).id();
    let island_mana = game_c
        .execution()
        .current_characteristics(island_id)
        .unwrap()
        .unwrap()
        .printed_text
        .mana[0]
        .id;
    game_c = advance(
        &game_c,
        ALICE,
        GameCommand::ActivateMana {
            source: island_id,
            ability: spellwake_engine::mana::ManaAbilityRef::Printed(island_mana),
        },
    )
    .into_state();
    game_c = advance(
        &game_c,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game_c, 2).id(),
            target: Some(TargetRef::Object(tough_blk_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game_c = resolve_top(&game_c);
    assert_eq!(
        object(&game_c, 1).zone(),
        ObjectZone::Hand(ALICE),
        "Trial targeting Tough Blocker Bear must return Battle-Scarred Goblin (blocked by it)"
    );
    assert_eq!(
        object(&game_c, 4).zone(),
        ObjectZone::Battlefield,
        "Trial must NOT bounce uninvolved Bystander Elf"
    );

    // --- Part C: 3-player EnchantedPlayer test (Curse of Conformity + Trespasser's Curse) ---
    let curse_conf = compile_card(
        &vocab,
        "Curse of Conformity",
        "Enchantment \u{2014} Aura Curse",
        Some("{4}{W}"),
        None,
        "Enchant player\nNonlegendary creatures enchanted player controls have base power and toughness 3/3 and lose all creature types.",
    );
    let trespasser = compile_card(
        &vocab,
        "Trespasser's Curse",
        "Enchantment \u{2014} Aura Curse",
        Some("{1}{B}"),
        None,
        "Enchant player\nWhenever a creature enchanted player controls enters, that player loses 1 life and you gain 1 life.",
    );
    let elf_1_1 = compile_card(
        &vocab,
        "Llanowar Test Elf",
        "Creature \u{2014} Elf",
        Some("{G}"),
        Some(("1", "1")),
        "",
    );
    let forest = compile_card(
        &vocab,
        "Forest",
        "Basic Land \u{2014} Forest",
        None,
        None,
        "{T}: Add {G}.",
    );
    let mut mp_cards = vec![
        SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: curse_conf,
        },
        SeedCard {
            card: CardId(2),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: trespasser,
        },
        SeedCard {
            card: CardId(3),
            owner: BOB,
            destination: ObjectDestination::Battlefield { controller: BOB },
            program: elf_1_1.clone(),
        },
        SeedCard {
            card: CardId(4),
            owner: CHARLIE,
            destination: ObjectDestination::Battlefield {
                controller: CHARLIE,
            },
            program: elf_1_1.clone(),
        },
        SeedCard {
            card: CardId(5),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: elf_1_1.clone(),
        },
        SeedCard {
            card: CardId(6),
            owner: BOB,
            destination: ObjectDestination::Hand,
            program: elf_1_1.clone(),
        },
        SeedCard {
            card: CardId(7),
            owner: CHARLIE,
            destination: ObjectDestination::Hand,
            program: elf_1_1,
        },
        SeedCard {
            card: CardId(8),
            owner: BOB,
            destination: ObjectDestination::Battlefield { controller: BOB },
            program: forest.clone(),
        },
        SeedCard {
            card: CardId(9),
            owner: CHARLIE,
            destination: ObjectDestination::Battlefield {
                controller: CHARLIE,
            },
            program: forest,
        },
    ];
    for seat_idx in 0u32..3 {
        let owner = SeatId(seat_idx);
        for i in 0..4u64 {
            mp_cards.push(SeedCard {
                card: CardId(3000 + u64::from(seat_idx) * 100 + i),
                owner,
                destination: ObjectDestination::LibraryBottom,
                program: Program::artifact(None, vec![]),
            });
        }
    }
    let mp_bf_order: Vec<CardId> = mp_cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let mp_names = Arc::new(NameRules::literal_names());
    let mp_ctx = GameContext::new(
        "stage4b-b1-3p-curse".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "stage4b-b1-3p-curse-v1".into(),
        "stage4b-b1-3p-curse".into(),
        vocab.id(),
        mp_names.id(),
    )
    .expect("3p context");
    let mut mp = GameState::initialize_scheduled(
        GameId(99),
        mp_ctx,
        GameSeed::with_uniform_life(
            vec![ALICE, BOB, CHARLIE],
            ALICE,
            mp_cards,
            mp_bf_order,
            vec![
                FloatingMana {
                    player: ALICE,
                    mana_type: ManaType::White,
                    amount: 1.into(),
                },
                FloatingMana {
                    player: ALICE,
                    mana_type: ManaType::Black,
                    amount: 1.into(),
                },
                FloatingMana {
                    player: ALICE,
                    mana_type: ManaType::Colourless,
                    amount: 5.into(),
                },
                FloatingMana {
                    player: BOB,
                    mana_type: ManaType::Green,
                    amount: 1.into(),
                },
                FloatingMana {
                    player: CHARLIE,
                    mana_type: ManaType::Green,
                    amount: 1.into(),
                },
            ],
            20.into(),
            CombatRules::UnrestrictedFreeForAll,
            Arc::clone(&vocab),
            mp_names,
        ),
        TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
    )
    .expect("3p seeded game")
    .into_state();

    // Alice enchants BOB (not Charlie!) with both Curse of Conformity and Trespasser's Curse.
    mp = advance(
        &mp,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&mp, 1).id(),
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1), (ManaType::Colourless, 4)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    mp = pass(&mp);
    mp = pass(&mp);
    mp = pass(&mp);
    mp = advance(
        &mp,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&mp, 2).id(),
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    mp = pass(&mp);
    mp = pass(&mp);
    mp = pass(&mp);

    // POSITIVE: Bob's Elf (#3) is now 3/3 with NO creature types!
    let bob_elf = mp
        .execution()
        .current_characteristics(object(&mp, 3).id())
        .unwrap()
        .unwrap();
    assert_eq!(
        bob_elf
            .power_toughness
            .as_ref()
            .map(|pt| pt.derived.power.clone()),
        Some(3.into())
    );
    assert!(
        bob_elf.current_creature_subtypes.is_empty(),
        "Bob's Elf must lose all creature types under Curse of Conformity"
    );
    // NEGATIVE: Charlie's Elf (#4, another opponent!) and Alice's Elf (#5) stay 1/1 Elves!
    let charlie_elf = mp
        .execution()
        .current_characteristics(object(&mp, 4).id())
        .unwrap()
        .unwrap();
    assert_eq!(
        charlie_elf
            .power_toughness
            .as_ref()
            .map(|pt| pt.derived.power.clone()),
        Some(1.into())
    );
    assert!(
        !charlie_elf.current_creature_subtypes.is_empty(),
        "Charlie's Elf (un-enchanted opponent) MUST NOT be affected by Curse of Conformity"
    );
    let alice_elf = mp
        .execution()
        .current_characteristics(object(&mp, 5).id())
        .unwrap()
        .unwrap();
    assert_eq!(
        alice_elf
            .power_toughness
            .as_ref()
            .map(|pt| pt.derived.power.clone()),
        Some(1.into())
    );
    assert!(!alice_elf.current_creature_subtypes.is_empty());

    // Advance to Bob's PrecombatMain and cast Bob's Elf (#6) -> Trespasser's Curse triggers (Bob -1, Alice +1)!
    while !(mp.execution().window().active_player() == BOB
        && mp.turn().expect("turn").position().step == Step::PrecombatMain
        && matches!(
            mp.execution().window().phase(),
            WindowPhase::Priority(PriorityPhase::Ready { holder }) if holder == BOB
        ))
    {
        if matches!(
            mp.pending_decision().map(|p| p.frame()),
            Some(RuleFrame::Combat(_))
        ) {
            mp = reply(&mp, DecisionReply::DeclareAttackers(vec![]));
        } else {
            mp = pass(&mp);
        }
    }
    let alice_life_before = life(&mp, ALICE);
    let bob_life_before = life(&mp, BOB);
    let bob_forest_id = object(&mp, 8).id();
    let bob_forest_mana = mp
        .execution()
        .current_characteristics(bob_forest_id)
        .unwrap()
        .unwrap()
        .printed_text
        .mana[0]
        .id;
    mp = advance(
        &mp,
        BOB,
        GameCommand::ActivateMana {
            source: bob_forest_id,
            ability: spellwake_engine::mana::ManaAbilityRef::Printed(bob_forest_mana),
        },
    )
    .into_state();
    mp = advance(
        &mp,
        BOB,
        GameCommand::CastWithResources {
            spell: object(&mp, 6).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    mp = pass(&mp);
    mp = pass(&mp);
    mp = pass(&mp);
    assert_eq!(
        mp.execution().window().entries().len(),
        1,
        "Trespasser's Curse must trigger for enchanted player Bob"
    );
    mp = pass(&mp);
    mp = pass(&mp);
    mp = pass(&mp);
    assert_eq!(life(&mp, BOB), bob_life_before.minus(&1.into()));
    assert_eq!(life(&mp, ALICE), alice_life_before.plus(&1.into()));

    // NEGATIVE: Advance to Charlie's PrecombatMain and cast Charlie's Elf (#7) -> Trespasser's Curse MUST NOT trigger!
    while !(mp.execution().window().active_player() == CHARLIE
        && mp.turn().expect("turn").position().step == Step::PrecombatMain
        && matches!(
            mp.execution().window().phase(),
            WindowPhase::Priority(PriorityPhase::Ready { holder }) if holder == CHARLIE
        ))
    {
        if matches!(
            mp.pending_decision().map(|p| p.frame()),
            Some(RuleFrame::Combat(_))
        ) {
            mp = reply(&mp, DecisionReply::DeclareAttackers(vec![]));
        } else {
            mp = pass(&mp);
        }
    }
    let charlie_life_before = life(&mp, CHARLIE);
    let alice_life_mid = life(&mp, ALICE);
    let charlie_forest_id = object(&mp, 9).id();
    let charlie_forest_mana = mp
        .execution()
        .current_characteristics(charlie_forest_id)
        .unwrap()
        .unwrap()
        .printed_text
        .mana[0]
        .id;
    mp = advance(
        &mp,
        CHARLIE,
        GameCommand::ActivateMana {
            source: charlie_forest_id,
            ability: spellwake_engine::mana::ManaAbilityRef::Printed(charlie_forest_mana),
        },
    )
    .into_state();
    mp = advance(
        &mp,
        CHARLIE,
        GameCommand::CastWithResources {
            spell: object(&mp, 7).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    mp = pass(&mp);
    mp = pass(&mp);
    mp = pass(&mp);
    assert!(
        mp.execution().window().entries().is_empty(),
        "Trespasser's Curse MUST NOT trigger when un-enchanted opponent Charlie's creature enters"
    );
    assert_eq!(life(&mp, CHARLIE), charlie_life_before);
    assert_eq!(life(&mp, ALICE), alice_life_mid);
}

#[test]
fn stage4b_mega_wave_b2_pillar2_live_gameplay() {
    let vocab = test_vocab();

    // 1. Counterbalance (BoundObject LKI MV comparison after reveal: positive same-MV counters; negative different-MV resolves).
    let counterbalance2 = compile_card(
        &vocab,
        "Counterbalance",
        "Enchantment",
        Some("{U}{U}"),
        None,
        "Whenever an opponent casts a spell, you may reveal the top card of your library. If you do, counter that spell if it has the same mana value as the revealed card.",
    );
    let mv2_top2 = compile_card(
        &vocab,
        "Bear Cub",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let bob_instant_mv2 = compile_card(
        &vocab,
        "Shocking Surge",
        "Instant",
        Some("{1}{R}"),
        None,
        "This spell deals 2 damage to any target.",
    );
    let bob_instant_mv3 = compile_card(
        &vocab,
        "Greater Surge",
        "Instant",
        Some("{2}{R}"),
        None,
        "This spell deals 3 damage to any target.",
    );
    let mut cb = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: counterbalance2,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: mv2_top2,
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: bob_instant_mv2,
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: bob_instant_mv3,
            },
        ],
        &[(BOB, ManaType::Red, 5)],
        4,
    );
    // Alice passes priority to Bob in PrecombatMain.
    cb = pass(&cb);
    // POSITIVE: Bob casts MV-2 instant targeting Alice -> Counterbalance triggers, Alice reveals MV-2 Bear Cub -> countered!
    cb = advance(
        &cb,
        BOB,
        GameCommand::CastWithResources {
            spell: object(&cb, 3).id(),
            target: Some(TargetRef::Player(ALICE)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    // Resolve Counterbalance trigger (top of stack).
    cb = resolve_top(&cb);
    assert!(
        cb.pending_decision().is_some(),
        "Counterbalance should prompt Alice to reveal top card"
    );
    cb = reply(
        &cb,
        DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
    );
    assert_eq!(
        object(&cb, 3).zone(),
        ObjectZone::Graveyard(BOB),
        "Counterbalance positive: MV-2 spell must be countered when top revealed card has MV 2"
    );
    assert_eq!(
        life(&cb, ALICE),
        20.into(),
        "Counterbalance positive: countered spell must deal no damage to Alice"
    );
    assert!(
        cb.execution().window().entries().is_empty(),
        "Stack must be empty after Bob's MV-2 spell was countered"
    );

    // NEGATIVE: Bob casts MV-3 instant targeting Alice -> Counterbalance reveals MV-2 Bear Cub -> NOT countered!
    cb = pass(&cb); // Alice passes to Bob
    cb = advance(
        &cb,
        BOB,
        GameCommand::CastWithResources {
            spell: object(&cb, 4).id(),
            target: Some(TargetRef::Player(ALICE)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 3)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    // Resolve Counterbalance trigger.
    cb = resolve_top(&cb);
    cb = reply(
        &cb,
        DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
    );
    assert_eq!(
        cb.execution().window().entries().len(),
        1,
        "Counterbalance negative: MV-3 spell must remain on stack when top revealed card has MV 2"
    );
    // Now resolve Bob's MV-3 spell.
    cb = resolve_top(&cb);
    assert_eq!(
        life(&cb, ALICE),
        17.into(),
        "Counterbalance negative: uncountered MV-3 spell must resolve and deal 3 damage to Alice"
    );

    // 2. Dark Confidant (BoundObject LKI MV after reveal + put into hand: positive MV 4 loses 4 life; negative MV 0 land loses 0 life).
    let confidant = compile_card(
        &vocab,
        "Dark Confidant",
        "Creature \u{2014} Human Wizard",
        Some("{1}{B}"),
        Some(("2", "1")),
        "At the beginning of your upkeep, reveal the top card of your library and put that card into your hand. You lose life equal to its mana value.",
    );
    let big_card = compile_card(
        &vocab,
        "Hill Giant",
        "Creature \u{2014} Giant",
        Some("{3}{R}"),
        Some(("3", "3")),
        "",
    );
    let land_card = compile_card(
        &vocab,
        "Forest",
        "Basic Land \u{2014} Forest",
        None,
        None,
        "{T}: Add {G}.",
    );
    let mut dc = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: confidant.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: big_card,
            },
        ],
        &[],
        4,
    );
    // Advance until Alice's next Upkeep where Dark Confidant triggers!
    while !(dc.execution().window().active_player() == ALICE
        && dc.turn().expect("turn").position().step == Step::Upkeep
        && !dc.execution().window().entries().is_empty())
    {
        if matches!(
            dc.pending_decision().map(|p| p.frame()),
            Some(RuleFrame::Combat(_))
        ) {
            dc = reply(&dc, DecisionReply::DeclareAttackers(vec![]));
        } else {
            dc = pass(&dc);
        }
    }
    dc = resolve_top(&dc);
    assert_eq!(
        object(&dc, 2).zone(),
        ObjectZone::Hand(ALICE),
        "Dark Confidant positive: revealed MV-4 card must move to Alice's hand"
    );
    assert_eq!(
        life(&dc, ALICE),
        16.into(),
        "Dark Confidant positive: Alice must lose 4 life equal to revealed Hill Giant's MV"
    );

    // Negative: reveal MV-0 Forest -> enters hand and Alice loses 0 life!
    let mut dc_neg = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: confidant,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: land_card,
            },
        ],
        &[],
        4,
    );
    while !(dc_neg.execution().window().active_player() == ALICE
        && dc_neg.turn().expect("turn").position().step == Step::Upkeep
        && !dc_neg.execution().window().entries().is_empty())
    {
        if matches!(
            dc_neg.pending_decision().map(|p| p.frame()),
            Some(RuleFrame::Combat(_))
        ) {
            dc_neg = reply(&dc_neg, DecisionReply::DeclareAttackers(vec![]));
        } else {
            dc_neg = pass(&dc_neg);
        }
    }
    dc_neg = resolve_top(&dc_neg);
    assert_eq!(
        object(&dc_neg, 2).zone(),
        ObjectZone::Hand(ALICE),
        "Dark Confidant negative: revealed Forest must move to Alice's hand"
    );
    assert_eq!(
        life(&dc_neg, ALICE),
        20.into(),
        "Dark Confidant negative: Alice must lose 0 life for MV-0 Forest"
    );

    // 3. Yorvo, Lord of Garenbrig (enters with four +1/+1 counters; bigger green creature adds 2 counters, smaller adds 1).
    let yorvo = compile_card(
        &vocab,
        "Yorvo, Lord of Garenbrig",
        "Legendary Creature \u{2014} Giant",
        Some("{G}{G}{G}"),
        Some(("0", "0")),
        "This creature enters with four +1/+1 counters on it.\nWhenever another green creature you control enters, put a +1/+1 counter on this creature. Then if that creature's power is greater than this creature's power, put another +1/+1 counter on this creature.",
    );
    let big_beast = compile_card(
        &vocab,
        "Big Green Beast",
        "Creature \u{2014} Beast",
        Some("{3}{G}"),
        Some(("6", "6")),
        "",
    );
    let small_bear = compile_card(
        &vocab,
        "Small Green Bear",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let mut yv = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: yorvo,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: big_beast,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: small_bear,
            },
        ],
        &[(ALICE, ManaType::Green, 9)],
        4,
    );
    // Cast Yorvo -> enters as 4/4 (4 counters).
    yv = advance(
        &yv,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&yv, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 3)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    yv = resolve_top(&yv);
    let yorvo_id = object(&yv, 1).id();
    assert_eq!(
        yv.execution()
            .counters_of_kind(yorvo_id, spellwake_engine::effects::CounterKind::PlusOne),
        4.into(),
        "Yorvo must enter with four +1/+1 counters"
    );
    // POSITIVE: Cast 6/6 Big Green Beast (power 6 > Yorvo's 5 after first counter) -> Yorvo gets TWO counters (4 -> 6)!
    yv = advance(
        &yv,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&yv, 2).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 4)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    yv = resolve_top(&yv); // Beast enters, Yorvo triggers
    yv = resolve_top(&yv); // Yorvo trigger resolves
    assert_eq!(
        yv.execution()
            .counters_of_kind(yorvo_id, spellwake_engine::effects::CounterKind::PlusOne),
        6.into(),
        "Yorvo positive: 6/6 entering must grant 2 +1/+1 counters (4 -> 6)"
    );
    // NEGATIVE: Cast 2/2 Small Green Bear (power 2 <= Yorvo's 7) -> Yorvo gets ONLY ONE counter (6 -> 7)!
    yv = advance(
        &yv,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&yv, 3).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    yv = resolve_top(&yv); // Bear enters, Yorvo triggers
    yv = resolve_top(&yv); // Yorvo trigger resolves
    assert_eq!(
        yv.execution()
            .counters_of_kind(yorvo_id, spellwake_engine::effects::CounterKind::PlusOne),
        7.into(),
        "Yorvo negative: 2/2 entering must grant only 1 +1/+1 counter (6 -> 7, not 8)"
    );

    // 4. Flare of Malice (GREATEST_STAT_PER_CONTROLLER: Bob sacrifices MV-5 Giant, MV-2 Bear survives).
    let flare = compile_card(
        &vocab,
        "Flare of Malice",
        "Instant",
        Some("{2}{B}{B}"),
        None,
        "Each opponent sacrifices a creature or planeswalker of their choice with the greatest mana value among creatures and planeswalkers they control.",
    );
    let bob_small = compile_card(
        &vocab,
        "Bob Bear",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let bob_big = compile_card(
        &vocab,
        "Bob Giant",
        "Creature \u{2014} Giant",
        Some("{4}{R}"),
        Some(("5", "5")),
        "",
    );
    let mut fm = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: flare,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bob_small,
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bob_big,
            },
        ],
        &[(ALICE, ManaType::Black, 4)],
        4,
    );
    let bob_small_id = object(&fm, 2).id();
    let bob_big_id = object(&fm, 3).id();
    fm = advance(
        &fm,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&fm, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 4)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    fm = resolve_top(&fm);
    if fm.pending_decision().is_some() {
        // NEGATIVE: Bob must NOT be allowed to sacrifice MV-2 Bear when MV-5 Giant exists!
        let pending = fm.pending_decision().expect("sacrifice choice");
        assert!(
            fm.advance(GameInput {
                basis: fm.basis().clone(),
                actor: pending.chooser(),
                command: GameCommand::Reply {
                    decision: pending.id(),
                    choice: DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![
                        bob_small_id,
                    ])),
                },
            })
            .is_err(),
            "Flare of Malice negative: MV-2 Bear must be illegal when MV-5 Giant has greatest MV"
        );
        fm = reply(
            &fm,
            DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![bob_big_id])),
        );
    }
    assert_eq!(
        object(&fm, 3).zone(),
        ObjectZone::Graveyard(BOB),
        "Flare of Malice positive: Bob's MV-5 Giant must be sacrificed"
    );
    assert_eq!(
        object(&fm, 2).zone(),
        ObjectZone::Battlefield,
        "Flare of Malice negative: Bob's MV-2 Bear must remain on battlefield"
    );

    // 5. Consuming Tide (NotChosenThisWay via ObjectQuery::difference: chosen permanents stay, unchosen bounce to hand).
    let tide = compile_card(
        &vocab,
        "Consuming Tide",
        "Sorcery",
        Some("{2}{U}{U}"),
        None,
        "Each player chooses a nonland permanent they control. Return all nonland permanents not chosen this way to their owners' hands. Then you draw a card for each opponent who has more cards in hand than you.",
    );
    let bear_tpl = compile_card(
        &vocab,
        "Tide Bear",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let mut ct = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: tide,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear_tpl.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear_tpl.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear_tpl.clone(),
            },
            SeedCard {
                card: CardId(5),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear_tpl,
            },
        ],
        &[(ALICE, ManaType::Blue, 4)],
        4,
    );
    let a_keep = object(&ct, 2).id();
    let b_keep = object(&ct, 4).id();
    ct = advance(
        &ct,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&ct, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 4)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    ct = resolve_top(&ct);
    while let Some(pending) = ct.pending_decision() {
        let pick = if pending.chooser() == ALICE {
            a_keep
        } else {
            b_keep
        };
        ct = reply(
            &ct,
            DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![pick])),
        );
    }
    assert_eq!(
        object(&ct, 2).zone(),
        ObjectZone::Battlefield,
        "Consuming Tide: Alice's chosen permanent must remain on battlefield"
    );
    assert_eq!(
        object(&ct, 3).zone(),
        ObjectZone::Hand(ALICE),
        "Consuming Tide: Alice's unchosen permanent must return to Alice's hand"
    );
    assert_eq!(
        object(&ct, 4).zone(),
        ObjectZone::Battlefield,
        "Consuming Tide: Bob's chosen permanent must remain on battlefield"
    );
    assert_eq!(
        object(&ct, 5).zone(),
        ObjectZone::Hand(BOB),
        "Consuming Tide: Bob's unchosen permanent must return to Bob's hand"
    );

    // 6. Additional Pillar 2 compile-and-validate regressions (LKI stats, prior action count, forward target, anaphora).
    let _lost_days = compile_card(
        &vocab,
        "Lost Days",
        "Instant",
        Some("{4}{U}"),
        None,
        "The owner of target creature or enchantment puts it on the top or bottom of their library.",
    );
    let _disrupting_shoal = compile_card(
        &vocab,
        "Disrupting Shoal",
        "Instant",
        Some("{X}{U}{U}"),
        None,
        "Counter target spell if its mana value is X.",
    );
    let _gutsplitter = compile_card(
        &vocab,
        "Gutsplitter Gang",
        "Creature \u{2014} Goblin",
        Some("{3}{R}"),
        Some(("3", "3")),
        "When this creature enters, you may sacrifice an artifact or creature. If you do, this creature deals damage equal to the sacrificed permanent's mana value to target opponent.",
    );
    let _barbarian_bully = compile_card(
        &vocab,
        "Barbarian Bully",
        "Creature \u{2014} Human Berserker",
        Some("{2}{R}"),
        Some(("2", "2")),
        "Discard a card at random: This creature gets +2/+2 until end of turn unless a player has this creature deal 4 damage to them. Activate only once each turn.",
    );
}

#[test]
fn stage4b_mega_wave_b3_pillar3_live_gameplay() {
    let vocab = test_vocab();

    // 1. Non-controller stack copying: Chain of Smog (positive: Bob copies and controls copy; negative: Bob declines).
    let chain_of_smog = compile_card(
        &vocab,
        "Chain of Smog",
        "Sorcery",
        Some("{1}{B}"),
        None,
        "Target player discards two cards. That player may copy this spell and may choose a new target for that copy.",
    );
    let filler_bear = compile_card(
        &vocab,
        "Filler Bear",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let mut cos = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: chain_of_smog.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: filler_bear.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: filler_bear.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: filler_bear.clone(),
            },
        ],
        &[(ALICE, ManaType::Black, 2)],
        4,
    );
    cos = advance(
        &cos,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&cos, 1).id(),
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    cos = resolve_top(&cos);
    // Bob discarded his 2 cards and now gets the OptionalEffect prompt to copy Chain of Smog!
    let pending_copy = cos.pending_decision().expect("Bob copy optional prompt");
    assert_eq!(
        pending_copy.chooser(),
        BOB,
        "Chain of Smog: target player Bob (not caster Alice) must decide whether to copy"
    );
    // POSITIVE: Bob accepts copy -> Bob controls a copy of Chain of Smog on the stack!
    cos = reply(
        &cos,
        DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
    );
    assert_eq!(
        cos.execution().window().entries().len(),
        1,
        "Chain of Smog positive: copy must be on the stack"
    );
    assert_eq!(
        cos.execution().window().entries()[0].controller(),
        BOB,
        "Chain of Smog positive: Bob must control the stack copy"
    );

    // NEGATIVE: Bob declines copy -> stack is empty and Alice keeps her card in hand.
    let mut cos_neg = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: chain_of_smog,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: filler_bear.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: filler_bear.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: filler_bear.clone(),
            },
        ],
        &[(ALICE, ManaType::Black, 2)],
        4,
    );
    cos_neg = advance(
        &cos_neg,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&cos_neg, 1).id(),
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    cos_neg = resolve_top(&cos_neg);
    cos_neg = reply(
        &cos_neg,
        DecisionReply::OptionalEffect(OptionalEffectChoice::Decline),
    );
    assert!(
        cos_neg.execution().window().entries().is_empty(),
        "Chain of Smog negative: declining copy must leave stack empty"
    );
    assert_eq!(
        object(&cos_neg, 4).zone(),
        ObjectZone::Hand(ALICE),
        "Chain of Smog negative: Alice's hand must be untouched"
    );

    // 2. Generalized ResolvedDuration::WhileTargetHasCounter: Shield Broker
    //    Positive: Alice gains control of Bob's Bear while it has a shield counter.
    //    Negative: Removing the shield counter (via Lightning Bolt damage replacement) immediately returns control to Bob!
    let shield_broker = compile_card(
        &vocab,
        "Shield Broker",
        "Creature \u{2014} Beast",
        Some("{3}{U}{U}"),
        Some(("3", "4")),
        "When this creature enters, put a shield counter on target noncommander creature you don't control. You gain control of that creature for as long as it has a shield counter on it.",
    );
    let bolt = compile_card(
        &vocab,
        "Lightning Bolt",
        "Instant",
        Some("{R}"),
        None,
        "Lightning Bolt deals 3 damage to any target.",
    );
    let mut sb = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: shield_broker,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: filler_bear.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bolt.clone(),
            },
        ],
        &[(ALICE, ManaType::Blue, 5), (ALICE, ManaType::Red, 1)],
        4,
    );
    let bob_bear_id = object(&sb, 2).id();
    sb = advance(
        &sb,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&sb, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 5)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    sb = resolve_top(&sb); // Shield Broker enters, ETB trigger needs target
    if sb.pending_decision().is_some() {
        sb = reply(
            &sb,
            DecisionReply::TriggerTarget(TargetRef::Object(bob_bear_id)),
        );
    }
    sb = resolve_top(&sb); // Resolve ETB trigger
    assert_eq!(
        sb.execution()
            .current_characteristics(bob_bear_id)
            .unwrap()
            .unwrap()
            .controller,
        Some(ALICE),
        "Shield Broker positive: Alice must control Bob's Bear while it has a shield counter"
    );
    // NEGATIVE: Bolt Bob's Bear -> shield counter prevents damage and is removed -> control reverts to Bob!
    sb = advance(
        &sb,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&sb, 3).id(),
            target: Some(TargetRef::Object(bob_bear_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    sb = resolve_top(&sb);
    assert_eq!(
        object(&sb, 2).zone(),
        ObjectZone::Battlefield,
        "Shield Broker: shield counter must save Bear from Lightning Bolt"
    );
    assert_eq!(
        sb.execution()
            .current_characteristics(bob_bear_id)
            .unwrap()
            .unwrap()
            .controller,
        Some(BOB),
        "Shield Broker negative: removing the shield counter must immediately return control to Bob"
    );

    // 3. Non-battlefield zone statics: Yixlid Jailer (cards in graveyards lose all abilities).
    //    Positive: While Yixlid Jailer is on battlefield, Flashback sorcery in Alice's graveyard CANNOT be cast.
    //    Negative: After Yixlid Jailer dies, Alice CAN cast the Flashback sorcery from her graveyard!
    let jailer = compile_card(
        &vocab,
        "Yixlid Jailer",
        "Creature \u{2014} Zombie Wizard",
        Some("{1}{B}"),
        Some(("2", "1")),
        "Cards in graveyards lose all abilities.",
    );
    let fb_spell = compile_card(
        &vocab,
        "Firebolt",
        "Sorcery",
        Some("{R}"),
        None,
        "Firebolt deals 2 damage to any target.\nFlashback {4}{R}",
    );
    let mut yj = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: jailer,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: fb_spell,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bolt.clone(),
            },
        ],
        &[(ALICE, ManaType::Red, 6)],
        4,
    );
    let fb_id = object(&yj, 2).id();
    let jailer_id = object(&yj, 1).id();
    // POSITIVE: Casting Firebolt via Flashback while Yixlid Jailer is on the battlefield must fail!
    assert!(
        yj.advance(GameInput {
            basis: yj.basis().clone(),
            actor: ALICE,
            command: GameCommand::CastWithResources {
                spell: fb_id,
                target: Some(TargetRef::Player(BOB)),
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::Red, 5)]),
                    ..Default::default()
                },
            },
        })
        .is_err(),
        "Yixlid Jailer positive: Flashback must be suppressed while Yixlid Jailer is on battlefield"
    );
    // Destroy Yixlid Jailer with Lightning Bolt.
    yj = advance(
        &yj,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&yj, 3).id(),
            target: Some(TargetRef::Object(jailer_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    yj = resolve_top(&yj);
    assert_eq!(object(&yj, 1).zone(), ObjectZone::Graveyard(BOB));
    // NEGATIVE: Now that Yixlid Jailer is gone, Firebolt CAN be cast via Flashback!
    yj = advance(
        &yj,
        ALICE,
        GameCommand::CastWithResources {
            spell: fb_id,
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 5)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    yj = resolve_top(&yj);
    assert_eq!(
        life(&yj, BOB),
        18.into(),
        "Yixlid Jailer negative: Firebolt flashback must resolve once Yixlid Jailer leaves"
    );

    // 4. Entry CardName Choice: Gideon's Intervention.
    //    Positive: Choosing "Lightning Bolt" prevents Bob from casting Lightning Bolt.
    //    Negative: Bob can still cast a differently named spell (Shock).
    let gideon = compile_card(
        &vocab,
        "Gideon's Intervention",
        "Enchantment",
        Some("{2}{W}{W}"),
        None,
        "As this enchantment enters, choose a card name.\nYour opponents can't cast spells with the chosen name.\nPrevent all damage that would be dealt to you and permanents you control by sources with the chosen name.",
    );
    let shock = compile_card(
        &vocab,
        "Shock",
        "Instant",
        Some("{R}"),
        None,
        "Shock deals 2 damage to any target.",
    );
    let mut gi = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: gideon,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: bolt.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: shock,
            },
        ],
        &[(ALICE, ManaType::White, 4), (BOB, ManaType::Red, 2)],
        4,
    );
    gi = advance(
        &gi,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&gi, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 4)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    gi = resolve_top(&gi);
    let bolt_idx = match gi
        .pending_decision()
        .expect("entry card name prompt")
        .frame()
    {
        RuleFrame::EntryChoice(frame) => frame
            .card_names()
            .iter()
            .position(|n| n.as_str() == "Lightning Bolt")
            .expect("Lightning Bolt must be in entry card names"),
        other => panic!("expected EntryChoice frame, got {other:?}"),
    };
    gi = reply(
        &gi,
        DecisionReply::EntryChoice(spellwake_engine::land::EntryChoice::CardName(
            spellwake_engine::land::CardNameIndex(bolt_idx),
        )),
    );
    // Alice passes priority to Bob.
    gi = pass(&gi);
    // POSITIVE: Bob CANNOT cast Lightning Bolt!
    assert!(
        gi.advance(GameInput {
            basis: gi.basis().clone(),
            actor: BOB,
            command: GameCommand::CastWithResources {
                spell: object(&gi, 2).id(),
                target: Some(TargetRef::Player(ALICE)),
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::Red, 1)]),
                    ..Default::default()
                },
            },
        })
        .is_err(),
        "Gideon's Intervention positive: Bob must not be allowed to cast chosen card name Lightning Bolt"
    );
    // NEGATIVE: Bob CAN still cast Shock!
    gi = advance(
        &gi,
        BOB,
        GameCommand::CastWithResources {
            spell: object(&gi, 3).id(),
            target: Some(TargetRef::Player(ALICE)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    gi = resolve_top(&gi);
    assert_eq!(
        life(&gi, ALICE),
        18.into(),
        "Gideon's Intervention negative: Shock (un-named) must resolve and deal 2 damage to Alice"
    );

    // 5. Generalized EventReplacement: Phytohydra (damage dealt to self -> +1/+1 counters instead)
    //    and Eruth, Tormented Prophet (draw -> exile top 2 and play this turn).
    let phytohydra = compile_card(
        &vocab,
        "Phytohydra",
        "Creature \u{2014} Beast",
        Some("{1}{G}{W}{W}"),
        Some(("1", "1")),
        "If damage would be dealt to this creature, put that many +1/+1 counters on it instead.",
    );
    let mut ph = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: phytohydra,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bolt,
            },
        ],
        &[(ALICE, ManaType::Red, 1)],
        4,
    );
    let ph_id = object(&ph, 1).id();
    ph = advance(
        &ph,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&ph, 2).id(),
            target: Some(TargetRef::Object(ph_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    ph = resolve_top(&ph);
    assert_eq!(
        object(&ph, 1).zone(),
        ObjectZone::Battlefield,
        "Phytohydra: must survive Lightning Bolt via damage-to-counters replacement"
    );
    assert_eq!(
        ph.execution()
            .counters_of_kind(ph_id, spellwake_engine::effects::CounterKind::PlusOne),
        3.into(),
        "Phytohydra: 3 damage must become three +1/+1 counters"
    );

    // 6. As-Enters ChooseBranch (Primal Plasma: choose 2/2 with flying).
    let primal_plasma = compile_card(
        &vocab,
        "Primal Plasma",
        "Creature \u{2014} Elemental Shapeshifter",
        Some("{3}{U}"),
        Some(("0", "0")),
        "As this creature enters, it becomes your choice of a 3/3 creature, a 2/2 creature with flying, or a 1/6 creature with defender.",
    );
    let mut pp = start_game_with_padding(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: primal_plasma,
        }],
        &[(ALICE, ManaType::Blue, 4)],
        4,
    );
    pp = advance(
        &pp,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&pp, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 4)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    pp = resolve_top(&pp);
    pp = reply(
        &pp,
        DecisionReply::EntryChoice(spellwake_engine::land::EntryChoice::OptionIndex(1)),
    );
    let pp_id = object(&pp, 1).id();
    let pp_chars = pp
        .execution()
        .current_characteristics(pp_id)
        .unwrap()
        .unwrap();
    let pp_pt = pp_chars.power_toughness.as_ref().expect("Primal Plasma pt");
    assert_eq!(pp_pt.derived.power, 2.into());
    assert_eq!(pp_pt.derived.toughness, 2.into());
    assert!(
        pp_chars
            .keywords
            .contains(&spellwake_engine::characteristics::KeywordAbility::Flying),
        "Primal Plasma option 1 must enter as 2/2 with flying"
    );

    // 7. Compile-and-validate regressions across all Pillar 3 unlocked staples.
    let _asmodeus = compile_card(
        &vocab,
        "Asmodeus the Archfiend",
        "Legendary Creature \u{2014} Giant",
        Some("{4}{B}{B}"),
        Some(("6", "6")),
        "Binding Contract \u{2014} If you would draw a card, exile the top card of your library face down instead.\n{B}{B}{B}: Draw seven cards.\n{B}: Return all cards exiled with Asmodeus to their owner's hand and you lose that much life.",
    );
    let _tectonic = compile_card(
        &vocab,
        "Tectonic Reformation",
        "Enchantment",
        Some("{1}{R}"),
        None,
        "Each land card in your hand has cycling {R}.\nCycling {2}",
    );
    let _underworld_breach = compile_card(
        &vocab,
        "Underworld Breach",
        "Enchantment",
        Some("{1}{R}"),
        None,
        "Each nonland card in your graveyard has escape. The escape cost is equal to the card's mana cost plus exile three other cards from your graveyard.\nAt the beginning of the end step, sacrifice this enchantment.",
    );
    let _dream_devourer = compile_card(
        &vocab,
        "Dream Devourer",
        "Creature \u{2014} Giant Cleric",
        Some("{1}{B}"),
        Some(("0", "3")),
        "Each nonland card in your hand without foretell has foretell. Its foretell cost is equal to its mana cost reduced by {2}.\nWhenever you foretell a card, this creature gets +2/+0 until end of turn.",
    );
    let _rootpath = compile_card(
        &vocab,
        "Rootpath Purifier",
        "Creature \u{2014} Elf Druid",
        Some("{3}{G}"),
        Some(("3", "4")),
        "Lands you control and land cards in your library are basic.",
    );
    let _sedris = compile_card(
        &vocab,
        "Sedris, the Traitor King",
        "Legendary Creature \u{2014} Zombie Warrior",
        Some("{3}{U}{B}{R}"),
        Some(("5", "5")),
        "Each creature card in your graveyard has unearth {2}{B}.",
    );
    let _aven_mimeomancer = compile_card(
        &vocab,
        "Aven Mimeomancer",
        "Creature \u{2014} Bird Wizard",
        Some("{1}{W}{U}"),
        Some(("3", "1")),
        "Flying\nAt the beginning of your upkeep, you may put a feather counter on target creature. If you do, that creature has base power and toughness 3/1 and has flying for as long as it has a feather counter on it.",
    );
    let _rootwater = compile_card(
        &vocab,
        "Rootwater Matriarch",
        "Creature \u{2014} Wizard",
        Some("{2}{U}{U}"),
        Some(("2", "3")),
        "{T}: Gain control of target creature for as long as that creature is enchanted.",
    );
    let _mercurial = compile_card(
        &vocab,
        "Mercurial Transformation",
        "Sorcery",
        Some("{1}{U}"),
        None,
        "Until end of turn, target nonland permanent loses all abilities and becomes your choice of a blue Frog creature with base power and toughness 1/1 or a blue Beast creature with base power and toughness 4/4.",
    );
    let _grimdancer = compile_card(
        &vocab,
        "Grimdancer",
        "Creature \u{2014} Beast",
        Some("{1}{B}{B}"),
        Some(("3", "3")),
        "This creature enters with your choice of two different counters on it from among menace, deathtouch, and lifelink.",
    );
    let _bonus_round = compile_card(
        &vocab,
        "Bonus Round",
        "Sorcery",
        Some("{1}{R}{R}"),
        None,
        "Until end of turn, whenever a player casts an instant or sorcery spell, that player copies it and may choose new targets for the copy.",
    );
    let _meletis = compile_card(
        &vocab,
        "Meletis Charlatan",
        "Creature \u{2014} Human Wizard",
        Some("{2}{U}"),
        Some(("2", "3")),
        "{2}{U}, {T}: The controller of target instant or sorcery spell copies it. That player may choose new targets for the copy.",
    );
}

#[test]
fn stage4b_mega_wave_b4_pillar4_live_gameplay() {
    let vocab = test_vocab();

    // 1. BodyTarget::SpellOrPermanent: Venser, Shaper Savant bounces a spell on the stack
    //    AND can also bounce a permanent on the battlefield.
    let venser = compile_card(
        &vocab,
        "Venser, Shaper Savant",
        "Legendary Creature \u{2014} Human Wizard",
        Some("{2}{U}{U}"),
        Some(("2", "2")),
        "Flash\nWhen Venser, Shaper Savant enters, return target spell or permanent to its owner's hand.",
    );
    let bolt = compile_card(
        &vocab,
        "Lightning Bolt",
        "Instant",
        Some("{R}"),
        None,
        "Lightning Bolt deals 3 damage to any target.",
    );
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let mut g_spell = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: venser.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: bolt.clone(),
            },
        ],
        &[(ALICE, ManaType::Blue, 4), (BOB, ManaType::Red, 1)],
        4,
    );
    g_spell = advance(&g_spell, ALICE, GameCommand::Pass).into_state();
    g_spell = advance(
        &g_spell,
        BOB,
        GameCommand::CastWithResources {
            spell: object(&g_spell, 2).id(),
            target: Some(TargetRef::Player(ALICE)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let bolt_stack_id = g_spell.execution().window().entries()[0].id();
    g_spell = advance(&g_spell, BOB, GameCommand::Pass).into_state();
    g_spell = advance(
        &g_spell,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&g_spell, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 4)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    g_spell = resolve_top(&g_spell);
    if g_spell.pending_decision().is_some() {
        g_spell = reply(
            &g_spell,
            DecisionReply::TriggerTarget(TargetRef::Stack(bolt_stack_id)),
        );
    }
    g_spell = resolve_top(&g_spell);
    assert_eq!(
        g_spell.execution().window().entries().len(),
        0,
        "Venser ETB must remove targeted Lightning Bolt from the stack"
    );
    assert_eq!(
        object(&g_spell, 2).zone(),
        ObjectZone::Hand(BOB),
        "Lightning Bolt must return to Bob's hand"
    );
    assert_eq!(
        life(&g_spell, ALICE),
        20.into(),
        "Bounced Lightning Bolt must not deal damage"
    );

    // Positive B: Venser bouncing a permanent on the battlefield.
    let mut g_perm = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: venser,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear.clone(),
            },
        ],
        &[(ALICE, ManaType::Blue, 4)],
        4,
    );
    let opp_bear = object(&g_perm, 2).id();
    g_perm = advance(
        &g_perm,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&g_perm, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 4)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    g_perm = resolve_top(&g_perm);
    if g_perm.pending_decision().is_some() {
        g_perm = reply(
            &g_perm,
            DecisionReply::TriggerTarget(TargetRef::Object(opp_bear)),
        );
    }
    g_perm = resolve_top(&g_perm);
    assert_eq!(
        object(&g_perm, 2).zone(),
        ObjectZone::Hand(BOB),
        "Venser ETB must bounce targeted battlefield permanent to owner's hand"
    );

    // 2. StackTargetKind::FilteredAbility: Rust counters an artifact activated ability (positive)
    //    and rejects a creature activated ability (negative).
    let rust = compile_card(
        &vocab,
        "Rust",
        "Instant",
        Some("{G}"),
        None,
        "Counter target activated ability from an artifact source.",
    );
    let rod = compile_card(
        &vocab,
        "Ping Rod",
        "Artifact",
        Some("{2}"),
        None,
        "{T}: Ping Rod deals 1 damage to any target.",
    );
    let hasty_pinger = compile_card(
        &vocab,
        "Hasty Pinger",
        "Creature \u{2014} Wizard",
        Some("{2}{R}"),
        Some(("1", "1")),
        "Haste\n{T}: Hasty Pinger deals 1 damage to any target.",
    );
    let mut g_rust = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: rust.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: rod,
            },
        ],
        &[(ALICE, ManaType::Green, 1)],
        4,
    );
    g_rust = advance(&g_rust, ALICE, GameCommand::Pass).into_state();
    g_rust = advance(
        &g_rust,
        BOB,
        GameCommand::ActivateAbility {
            source: object(&g_rust, 2).id(),
            ability: first_activated_id(&g_rust, 2),
            target: TargetRef::Player(ALICE),
            payment: None,
        },
    )
    .into_state();
    let rod_ability_entry = g_rust.execution().window().entries()[0].id();
    g_rust = advance(&g_rust, BOB, GameCommand::Pass).into_state();
    g_rust = advance(
        &g_rust,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&g_rust, 1).id(),
            target: Some(TargetRef::Stack(rod_ability_entry)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    g_rust = resolve_top(&g_rust);
    assert_eq!(
        g_rust.execution().window().entries().len(),
        0,
        "Rust must counter artifact activated ability"
    );
    assert_eq!(
        life(&g_rust, ALICE),
        20.into(),
        "Countered Ping Rod ability must deal 0 damage"
    );

    // Negative: Rust must reject activated ability from a non-artifact creature source.
    let mut g_rust_neg = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: rust,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: hasty_pinger,
            },
        ],
        &[(ALICE, ManaType::Green, 1)],
        4,
    );
    g_rust_neg = advance(&g_rust_neg, ALICE, GameCommand::Pass).into_state();
    g_rust_neg = advance(
        &g_rust_neg,
        BOB,
        GameCommand::ActivateAbility {
            source: object(&g_rust_neg, 2).id(),
            ability: first_activated_id(&g_rust_neg, 2),
            target: TargetRef::Player(ALICE),
            payment: None,
        },
    )
    .into_state();
    let pinger_entry = g_rust_neg.execution().window().entries()[0].id();
    g_rust_neg = advance(&g_rust_neg, BOB, GameCommand::Pass).into_state();
    assert!(
        g_rust_neg
            .advance(GameInput {
                basis: g_rust_neg.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: object(&g_rust_neg, 1).id(),
                    target: Some(TargetRef::Stack(pinger_entry)),
                    payment: CastingPayment {
                        mana: pay_mana(&[(ManaType::Green, 1)]),
                        ..Default::default()
                    },
                },
            })
            .is_err(),
        "Rust must reject activated ability from a non-artifact creature source"
    );

    // 3. Empower: first cast creates a Jace token with 6 loyalty; second cast adds 2 loyalty
    //    to the existing Jace token without creating a second token.
    let empower_spell = compile_card(
        &vocab,
        "Protege's Awakening",
        "Sorcery",
        Some("{U}"),
        None,
        "Empower Jace 6.",
    );
    let empower_small = compile_card(
        &vocab,
        "Jace's Study",
        "Sorcery",
        Some("{U}"),
        None,
        "Empower Jace 2.",
    );
    let mut g_emp = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: empower_spell,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: empower_small,
            },
        ],
        &[(ALICE, ManaType::Blue, 2)],
        4,
    );
    g_emp = advance(
        &g_emp,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&g_emp, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    g_emp = resolve_top(&g_emp);
    let jace_tokens: Vec<_> = g_emp
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Battlefield && c.is_token())
        .map(|c| c.id())
        .collect();
    assert_eq!(
        jace_tokens.len(),
        1,
        "First Empower must create 1 Jace token"
    );
    assert_eq!(
        g_emp
            .execution()
            .loyalty_counters()
            .get(&jace_tokens[0])
            .cloned(),
        Some(6.into()),
        "First Empower Jace 6 must put 6 loyalty counters on the created Jace token"
    );
    g_emp = advance(
        &g_emp,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&g_emp, 2).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    g_emp = resolve_top(&g_emp);
    let jace_tokens_after: Vec<_> = g_emp
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Battlefield && c.is_token())
        .map(|c| c.id())
        .collect();
    assert_eq!(
        jace_tokens_after.len(),
        1,
        "Second Empower must NOT create a second Jace token"
    );
    assert_eq!(
        g_emp
            .execution()
            .loyalty_counters()
            .get(&jace_tokens_after[0])
            .cloned(),
        Some(8.into()),
        "Second Empower Jace 2 must add 2 loyalty counters to existing Jace token (6 + 2 = 8)"
    );

    // 4. ManaSpendRider: Boseiju, Who Shelters All makes a sorcery uncounterable (positive),
    //    whereas ordinary mana does NOT protect it from Counterspell (negative).
    let boseiju = compile_card(
        &vocab,
        "Boseiju, Who Shelters All",
        "Legendary Land",
        None,
        None,
        "Boseiju, Who Shelters All enters tapped.\n{T}, Pay 2 life: Add {C}. If that mana is spent on an instant or sorcery spell, that spell can't be countered.",
    );
    let counterspell = compile_card(
        &vocab,
        "Counterspell",
        "Instant",
        Some("{U}{U}"),
        None,
        "Counter target spell.",
    );
    let hammer = compile_card(
        &vocab,
        "Volcanic Hammer",
        "Sorcery",
        Some("{1}{R}"),
        None,
        "Volcanic Hammer deals 3 damage to any target.",
    );
    let mut g_bos = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: boseiju.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: hammer.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: counterspell.clone(),
            },
        ],
        &[(ALICE, ManaType::Red, 1), (BOB, ManaType::Blue, 2)],
        4,
    );
    // Activate Boseiju's ability (pure mana ability or activated ability).
    if let Some(mana_ab) = boseiju.mana.first() {
        g_bos = advance(
            &g_bos,
            ALICE,
            GameCommand::ActivateMana {
                source: object(&g_bos, 1).id(),
                ability: spellwake_engine::mana::ManaAbilityRef::Printed(mana_ab.id),
            },
        )
        .into_state();
    } else {
        g_bos = advance(
            &g_bos,
            ALICE,
            GameCommand::ActivateUntargetedAbility {
                source: object(&g_bos, 1).id(),
                ability: first_activated_id(&g_bos, 1),
                payment: None,
            },
        )
        .into_state();
        g_bos = resolve_top(&g_bos);
    }
    let bos_lot_id = g_bos
        .execution()
        .floating_mana_lots()
        .next()
        .expect("Boseiju must record a floating mana lot with CantBeCountered")
        .0;
    let mut bos_pay = ManaPayment {
        spend: vec![
            ManaSpend {
                mana_type: ManaType::Colourless,
                amount: 1.into(),
            },
            ManaSpend {
                mana_type: ManaType::Red,
                amount: 1.into(),
            },
        ],
        from_lots: Default::default(),
    };
    bos_pay.from_lots.insert(bos_lot_id, 1.into());
    g_bos = advance(
        &g_bos,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&g_bos, 2).id(),
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: Some(bos_pay),
                ..Default::default()
            },
        },
    )
    .into_state();
    let hammer_entry = g_bos.execution().window().entries()[0].id();
    g_bos = advance(&g_bos, ALICE, GameCommand::Pass).into_state();
    g_bos = advance(
        &g_bos,
        BOB,
        GameCommand::CastWithResources {
            spell: object(&g_bos, 3).id(),
            target: Some(TargetRef::Stack(hammer_entry)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    g_bos = resolve_top(&g_bos); // Counterspell resolves but cannot counter Hammer
    g_bos = resolve_top(&g_bos); // Volcanic Hammer resolves and deals 3 to Bob
    assert_eq!(
        life(&g_bos, BOB),
        17.into(),
        "Boseiju mana must prevent Counterspell from countering Volcanic Hammer"
    );

    // Negative: Volcanic Hammer cast with ordinary mana IS countered by Counterspell.
    let mut g_bos_neg = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: hammer,
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: counterspell,
            },
        ],
        &[
            (ALICE, ManaType::Colourless, 1),
            (ALICE, ManaType::Red, 1),
            (BOB, ManaType::Blue, 2),
        ],
        4,
    );
    g_bos_neg = advance(
        &g_bos_neg,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&g_bos_neg, 2).id(),
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Colourless, 1), (ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let hammer_entry_neg = g_bos_neg.execution().window().entries()[0].id();
    g_bos_neg = advance(&g_bos_neg, ALICE, GameCommand::Pass).into_state();
    g_bos_neg = advance(
        &g_bos_neg,
        BOB,
        GameCommand::CastWithResources {
            spell: object(&g_bos_neg, 3).id(),
            target: Some(TargetRef::Stack(hammer_entry_neg)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    g_bos_neg = resolve_top(&g_bos_neg);
    assert_eq!(
        life(&g_bos_neg, BOB),
        20.into(),
        "Without Boseiju mana, Counterspell must counter Volcanic Hammer"
    );

    // 5. ManaSpendRider CastDraw: Gilanra, Caller of Wirewood draws on MV >= 6 (positive)
    //    and does NOT draw on MV 2 (negative).
    let gilanra = compile_card(
        &vocab,
        "Gilanra, Caller of Wirewood",
        "Legendary Creature \u{2014} Elf Druid",
        Some("{2}{G}"),
        Some(("1", "2")),
        "Haste\n{T}: Add {G}. When you spend this mana to cast a spell with mana value 6 or greater, draw a card.",
    );
    let wurm = compile_card(
        &vocab,
        "Colossal Beast",
        "Creature \u{2014} Beast",
        Some("{4}{G}{G}"),
        Some(("6", "4")),
        "",
    );
    let mut g_gil = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: gilanra.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: wurm,
            },
        ],
        &[(ALICE, ManaType::Green, 5)],
        4,
    );
    g_gil = advance(
        &g_gil,
        ALICE,
        GameCommand::ActivateMana {
            source: object(&g_gil, 1).id(),
            ability: spellwake_engine::mana::ManaAbilityRef::Printed(gilanra.mana[0].id),
        },
    )
    .into_state();
    let gil_lot = g_gil
        .execution()
        .floating_mana_lots()
        .next()
        .expect("Gilanra mana lot")
        .0;
    let hand_before = g_gil
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Hand(ALICE))
        .count();
    let mut gil_pay = ManaPayment {
        spend: vec![ManaSpend {
            mana_type: ManaType::Green,
            amount: 6.into(),
        }],
        from_lots: Default::default(),
    };
    gil_pay.from_lots.insert(gil_lot, 1.into());
    g_gil = advance(
        &g_gil,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&g_gil, 2).id(),
            target: None,
            payment: CastingPayment {
                mana: Some(gil_pay),
                ..Default::default()
            },
        },
    )
    .into_state();
    assert_eq!(
        g_gil.execution().window().entries().len(),
        2,
        "Gilanra cast trigger must be placed on stack above Craw Wurm"
    );
    g_gil = resolve_top(&g_gil);
    let hand_after = g_gil
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Hand(ALICE))
        .count();
    assert_eq!(
        hand_after, hand_before,
        "Casting Craw Wurm (-1) then resolving Gilanra draw (+1) must restore Alice's hand size"
    );

    // Negative: Gilanra mana spent on Grizzly Bears (MV 2) must NOT trigger draw.
    let gil_mana_id = gilanra.mana[0].id;
    let mut g_gil_neg = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: gilanra,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bear.clone(),
            },
        ],
        &[(ALICE, ManaType::Green, 1)],
        4,
    );
    g_gil_neg = advance(
        &g_gil_neg,
        ALICE,
        GameCommand::ActivateMana {
            source: object(&g_gil_neg, 1).id(),
            ability: spellwake_engine::mana::ManaAbilityRef::Printed(gil_mana_id),
        },
    )
    .into_state();
    let gil_lot_neg = g_gil_neg
        .execution()
        .floating_mana_lots()
        .next()
        .expect("Gilanra neg mana lot")
        .0;
    let mut gil_pay_neg = ManaPayment {
        spend: vec![ManaSpend {
            mana_type: ManaType::Green,
            amount: 2.into(),
        }],
        from_lots: Default::default(),
    };
    gil_pay_neg.from_lots.insert(gil_lot_neg, 1.into());
    g_gil_neg = advance(
        &g_gil_neg,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&g_gil_neg, 2).id(),
            target: None,
            payment: CastingPayment {
                mana: Some(gil_pay_neg),
                ..Default::default()
            },
        },
    )
    .into_state();
    assert_eq!(
        g_gil_neg.execution().window().entries().len(),
        1,
        "Gilanra mana spent on MV 2 Grizzly Bears must NOT put a draw trigger on the stack"
    );

    // 6. Champion (CR 702.72a): ETB exiles another creature; LTB returns it to the battlefield.
    let champ = compile_card(
        &vocab,
        "Changeling Titan",
        "Creature \u{2014} Shapeshifter",
        Some("{4}{G}"),
        Some(("7", "7")),
        "Changeling\nChampion a creature",
    );
    let murder = compile_card(
        &vocab,
        "Murder",
        "Instant",
        Some("{1}{B}{B}"),
        None,
        "Destroy target creature.",
    );
    let mut g_ch = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: champ,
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
                program: murder,
            },
        ],
        &[(ALICE, ManaType::Green, 5), (ALICE, ManaType::Black, 3)],
        4,
    );
    let ally_bear = object(&g_ch, 2).id();
    g_ch = advance(
        &g_ch,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&g_ch, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 5)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    g_ch = resolve_top(&g_ch); // Titan enters, Champion ETB trigger goes on stack
    g_ch = resolve_top(&g_ch); // Resolve Champion ETB trigger
    if g_ch.pending_decision().is_some() {
        g_ch = reply(
            &g_ch,
            DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![ally_bear])),
        );
    }
    assert_eq!(
        object(&g_ch, 2).zone(),
        ObjectZone::Exile,
        "Champion ETB must exile the championed creature"
    );
    let titan_bf = object(&g_ch, 1).id();
    g_ch = advance(
        &g_ch,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&g_ch, 3).id(),
            target: Some(TargetRef::Object(titan_bf)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 3)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    g_ch = resolve_top(&g_ch); // Murder destroys Titan -> Champion LTB trigger stacks
    g_ch = resolve_top(&g_ch); // Champion LTB trigger returns Grizzly Bears
    assert_eq!(
        object(&g_ch, 2).zone(),
        ObjectZone::Battlefield,
        "Champion LTB must return the exiled creature to the battlefield"
    );

    // 7. Compile-and-validate regressions for remaining Mega-Wave B4 Pillar 4 staples.
    let _mage_ring = compile_card(
        &vocab,
        "Mage-Ring Network",
        "Land",
        None,
        None,
        "{T}: Add {C}.\n{1}, {T}: Put a storage counter on Mage-Ring Network.\n{T}, Remove any number of storage counters from Mage-Ring Network: Add {C} for each storage counter removed this way.",
    );
    let _goryos = compile_card(
        &vocab,
        "Goryo's Vengeance",
        "Instant \u{2014} Arcane",
        Some("{1}{B}"),
        None,
        "Return target legendary creature card from your graveyard to the battlefield. That creature gains haste. Exile it at the beginning of the next end step.\nSplice onto Arcane {2}{B}",
    );
    let _slaughter = compile_card(
        &vocab,
        "Slaughter the Strong",
        "Sorcery",
        Some("{1}{W}{W}"),
        None,
        "Each player chooses any number of creatures they control with total power 4 or less, then sacrifices all other creatures they control.",
    );
    let _drakuseth = compile_card(
        &vocab,
        "Drakuseth, Maw of Flames",
        "Legendary Creature \u{2014} Dragon",
        Some("{4}{R}{R}{R}"),
        Some(("7", "7")),
        "Flying\nWhenever Drakuseth, Maw of Flames attacks, it deals 4 damage to any target and 3 damage to each of up to two other targets.",
    );
    let _hall_bandit = compile_card(
        &vocab,
        "Hall of the Bandit Lord",
        "Legendary Land",
        None,
        None,
        "Hall of the Bandit Lord enters tapped.\n{T}, Pay 3 life: Add {C}. If that mana is spent on a creature spell, it gains haste.",
    );
    let _jade_orb = compile_card(
        &vocab,
        "Jade Orb of Dragonkind",
        "Artifact",
        Some("{2}{G}"),
        None,
        "{T}: Add {G}. When you spend this mana to cast a Dragon creature spell, it enters with an additional +1/+1 counter on it and gains hexproof until your next turn.",
    );
    let _pyro_goggles = compile_card(
        &vocab,
        "Pyromancer's Goggles",
        "Legendary Artifact",
        Some("{5}"),
        None,
        "{T}: Add {R}. When that mana is spent to cast a red instant or sorcery spell, copy that spell and you may choose new targets for the copy.",
    );
    let _weaver = compile_card(
        &vocab,
        "Weaver of Harmony",
        "Enchantment Creature \u{2014} Snake Druid",
        Some("{1}{G}"),
        Some(("2", "2")),
        "Other enchantment creatures you control get +1/+1.\n{G}, {T}: Copy target activated or triggered ability you control from an enchantment source. You may choose new targets for the copy.",
    );
    let _reroute = compile_card(
        &vocab,
        "Reroute",
        "Instant",
        Some("{1}{R}"),
        None,
        "Change the target of target activated ability with a single target.\nDraw a card.",
    );
    let _fell_mighty = compile_card(
        &vocab,
        "Fell the Mighty",
        "Sorcery",
        Some("{4}{W}"),
        None,
        "Destroy all creatures with power greater than target creature's power.",
    );
}

#[test]
fn stage4b_mega_wave_b5_longtail_live_gameplay() {
    let vocab = test_vocab();

    // 1. IgnoreKeywordForBlocking: Quagmire lets Bob's Bear block a Swampwalk attacker (positive)
    //    whereas without Quagmire, Swampwalk prevents the block while Bob controls a Swamp (negative).
    let quagmire = compile_card(
        &vocab,
        "Quagmire",
        "Enchantment",
        Some("{2}{B}"),
        None,
        "Creatures with swampwalk can be blocked as though they didn't have swampwalk.",
    );
    let swampwalker = compile_card(
        &vocab,
        "Bog Wraith",
        "Creature \u{2014} Spirit",
        Some("{3}{B}"),
        Some(("3", "3")),
        "Haste\nSwampwalk",
    );
    let swamp = compile_card(&vocab, "Swamp", "Basic Land \u{2014} Swamp", None, None, "");
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    // Negative: without Quagmire, Bob's Bear cannot block Bog Wraith while Bob controls a Swamp.
    let mut g_swamp_neg = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: swampwalker.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: swamp.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear.clone(),
            },
        ],
        &[],
        4,
    );
    let wraith_neg = object(&g_swamp_neg, 1).id();
    while !matches!(
        g_swamp_neg.pending_decision().map(|p| p.frame()),
        Some(RuleFrame::Combat(
            spellwake_engine::combat::CombatDecision::Attackers(_)
        ))
    ) {
        g_swamp_neg = pass(&g_swamp_neg);
    }
    g_swamp_neg = reply(
        &g_swamp_neg,
        DecisionReply::DeclareAttackers(vec![spellwake_engine::combat::AttackDeclaration {
            attacker: wraith_neg,
            defender: BOB,
            defending_planeswalker: None,
        }]),
    );
    // Without Quagmire, Bob controls a Swamp so Swampwalk makes Bog Wraith unblockable:
    // the engine skips DeclareBlockers and Bog Wraith deals 3 unblocked combat damage to Bob!
    for _ in 0..10 {
        if life(&g_swamp_neg, BOB) == 17.into() {
            break;
        }
        assert!(
            !matches!(
                g_swamp_neg.pending_decision().map(|p| p.frame()),
                Some(RuleFrame::Combat(
                    spellwake_engine::combat::CombatDecision::Blockers(_)
                ))
            ),
            "Without Quagmire, Bob must not be offered a legal block against Swampwalk attacker"
        );
        g_swamp_neg = pass(&g_swamp_neg);
    }
    assert_eq!(
        life(&g_swamp_neg, BOB),
        17.into(),
        "Without Quagmire, Swampwalk attacker must deal 3 unblocked combat damage to Bob"
    );
    // Positive: with Quagmire on the battlefield, Bob's Bear CAN block Bog Wraith!
    let mut g_swamp_pos = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: swampwalker,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: swamp,
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: quagmire,
            },
        ],
        &[],
        4,
    );
    let wraith_pos = object(&g_swamp_pos, 1).id();
    let bob_bear_pos = object(&g_swamp_pos, 3).id();
    while !matches!(
        g_swamp_pos.pending_decision().map(|p| p.frame()),
        Some(RuleFrame::Combat(
            spellwake_engine::combat::CombatDecision::Attackers(_)
        ))
    ) {
        g_swamp_pos = pass(&g_swamp_pos);
    }
    g_swamp_pos = reply(
        &g_swamp_pos,
        DecisionReply::DeclareAttackers(vec![spellwake_engine::combat::AttackDeclaration {
            attacker: wraith_pos,
            defender: BOB,
            defending_planeswalker: None,
        }]),
    );
    while !matches!(
        g_swamp_pos.pending_decision().map(|p| p.frame()),
        Some(RuleFrame::Combat(
            spellwake_engine::combat::CombatDecision::Blockers(_)
        ))
    ) {
        g_swamp_pos = pass(&g_swamp_pos);
    }
    g_swamp_pos = reply(
        &g_swamp_pos,
        DecisionReply::DeclareBlockers(vec![spellwake_engine::combat::BlockDeclaration {
            blocker: bob_bear_pos,
            attacker: wraith_pos,
        }]),
    );
    assert!(
        g_swamp_pos
            .execution()
            .combat()
            .and_then(|c| c.blocker(bob_bear_pos))
            .is_some(),
        "With Quagmire, Bob's Bear must legally block Bog Wraith despite Swampwalk"
    );

    // 2. EvokeExtra (MH2 Pitch Elemental): Solitude cast via Pitch Evoke exiles a white card from hand,
    //    enters, exiles Bob's creature, and is sacrificed by the CR 702.74 Evoke trigger.
    //    Negative: trying to Pitch Evoke by exiling a non-white card (Grizzly Bears) is rejected!
    let solitude = compile_card(
        &vocab,
        "Solitude",
        "Creature \u{2014} Elemental",
        Some("{3}{W}{W}"),
        Some(("3", "2")),
        "Flash\nLifelink\nWhen this creature enters, exile up to one other target creature. That creature's controller gains life equal to its power.\nEvoke\u{2014}Exile a white card from your hand.",
    );
    let white_card = compile_card(
        &vocab,
        "Savannah Lions",
        "Creature \u{2014} Human",
        Some("{W}"),
        Some(("2", "1")),
        "",
    );
    let mut g_sol = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: solitude.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: white_card,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear.clone(),
            },
        ],
        &[],
        4,
    );
    let sol_id = object(&g_sol, 1).id();
    let lions_id = object(&g_sol, 2).id();
    let green_pitch_id = object(&g_sol, 3).id();
    // Negative: pitching a green card for Solitude's white Evoke cost must fail!
    assert!(
        g_sol
            .advance(GameInput {
                basis: g_sol.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: sol_id,
                    target: None,
                    payment: CastingPayment {
                        use_alternative: true,
                        objects: vec![CastResource::ExtraCost(green_pitch_id)],
                        ..Default::default()
                    },
                },
            })
            .is_err(),
        "Solitude Evoke must reject exiling a non-white card from hand"
    );
    // Positive: pitching a white card succeeds, exiles it, and evokes Solitude!
    g_sol = advance(
        &g_sol,
        ALICE,
        GameCommand::CastWithResources {
            spell: sol_id,
            target: None,
            payment: CastingPayment {
                use_alternative: true,
                objects: vec![CastResource::ExtraCost(lions_id)],
                ..Default::default()
            },
        },
    )
    .into_state();
    assert_eq!(
        object(&g_sol, 2).zone(),
        ObjectZone::Exile,
        "Pitched white card must be exiled as Solitude's Evoke cost"
    );
    g_sol = resolve_top(&g_sol);
    // Order & resolve the 2 ETB triggers (Evoke sacrifice + exile target creature).
    for _ in 0..8 {
        if let Some(pending) = g_sol.pending_decision() {
            match pending.frame() {
                RuleFrame::Triggers(order) => {
                    let ids = order.instances().to_vec();
                    g_sol = reply(&g_sol, DecisionReply::OrderTriggers(ids));
                }
                RuleFrame::TriggerTarget(t) => {
                    let target = object(&g_sol, 4).id();
                    if t.permanent_target_bounds().is_some() {
                        g_sol = reply(
                            &g_sol,
                            DecisionReply::TriggerPermanentTargets(vec![TargetRef::Object(target)]),
                        );
                    } else {
                        g_sol = reply(
                            &g_sol,
                            DecisionReply::TriggerTarget(TargetRef::Object(target)),
                        );
                    }
                }
                _ => break,
            }
        } else if !g_sol.execution().window().entries().is_empty() {
            g_sol = resolve_top(&g_sol);
        } else {
            break;
        }
    }
    assert_eq!(
        object(&g_sol, 4).zone(),
        ObjectZone::Exile,
        "Solitude ETB must exile Bob's Grizzly Bears"
    );
    assert_eq!(
        life(&g_sol, BOB),
        22.into(),
        "Bob must gain 2 life equal to exiled Grizzly Bears' power"
    );
    assert_eq!(
        object(&g_sol, 1).zone(),
        ObjectZone::Graveyard(ALICE),
        "Evoked Solitude must be sacrificed to its CR 702.74 Evoke trigger"
    );

    // 3. ExchangeControl two-same-targets (Switcheroo) + pairwise constraint (Modify Memory).
    let switcheroo = compile_card(
        &vocab,
        "Switcheroo",
        "Sorcery",
        Some("{4}{U}"),
        None,
        "Exchange control of two target creatures.",
    );
    let modify_memory = compile_card(
        &vocab,
        "Modify Memory",
        "Sorcery",
        Some("{4}{U}"),
        None,
        "Exchange control of two target creatures controlled by different players. If you control neither creature, draw three cards.",
    );
    let mut g_sw = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: switcheroo,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: modify_memory,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(5),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear.clone(),
            },
        ],
        &[(ALICE, ManaType::Blue, 10)],
        4,
    );
    let a_bear1 = object(&g_sw, 3).id();
    let a_bear2 = object(&g_sw, 4).id();
    let b_bear = object(&g_sw, 5).id();
    // Negative: Modify Memory must reject two creatures controlled by the same player (Alice).
    assert!(
        g_sw.advance(GameInput {
            basis: g_sw.basis().clone(),
            actor: ALICE,
            command: GameCommand::CastWithResources {
                spell: object(&g_sw, 2).id(),
                target: None,
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::Blue, 5)]),
                    permanent_targets: vec![
                        TargetRef::Object(a_bear1),
                        TargetRef::Object(a_bear2),
                    ],
                    ..Default::default()
                },
            },
        })
        .is_err(),
        "Modify Memory must reject two targets controlled by the same player"
    );
    // Positive: Switcheroo exchanges control of Alice's Bear1 and Bob's Bear!
    g_sw = advance(
        &g_sw,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&g_sw, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 5)]),
                permanent_targets: vec![TargetRef::Object(a_bear1), TargetRef::Object(b_bear)],
                ..Default::default()
            },
        },
    )
    .into_state();
    g_sw = resolve_top(&g_sw);
    assert_eq!(
        g_sw.execution()
            .current_characteristics(a_bear1)
            .unwrap()
            .unwrap()
            .controller,
        Some(BOB),
        "Switcheroo must transfer Alice's creature to Bob"
    );
    assert_eq!(
        g_sw.execution()
            .current_characteristics(b_bear)
            .unwrap()
            .unwrap()
            .controller,
        Some(ALICE),
        "Switcheroo must transfer Bob's creature to Alice"
    );

    // 4. Delayed step trigger skip_current_turn: Final Fortune gives Alice an extra turn and
    //    does NOT make Alice lose on Turn 1's end step; Alice loses on Turn 2's end step!
    let final_fortune = compile_card(
        &vocab,
        "Final Fortune",
        "Instant",
        Some("{R}{R}"),
        None,
        "Take an extra turn after this one. At the beginning of that turn's end step, you lose the game.",
    );
    let mut g_ff = start_game_with_padding(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: final_fortune,
        }],
        &[(ALICE, ManaType::Red, 2)],
        6,
    );
    g_ff = advance(
        &g_ff,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&g_ff, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    g_ff = resolve_top(&g_ff);
    // Advance to Turn 1's End step -> Alice must STILL be alive (no lose trigger yet)!
    let start_turn = g_ff.turn().unwrap().position().number;
    for _ in 0..40 {
        if g_ff
            .turn()
            .is_some_and(|t| t.position().number == start_turn && t.position().step == Step::End)
        {
            break;
        }
        if matches!(
            g_ff.pending_decision().map(|p| p.frame()),
            Some(RuleFrame::Combat(
                spellwake_engine::combat::CombatDecision::Attackers(_)
            ))
        ) {
            g_ff = reply(&g_ff, DecisionReply::DeclareAttackers(vec![]));
        } else {
            g_ff = pass(&g_ff);
        }
    }
    assert_eq!(g_ff.turn().unwrap().position().step, Step::End);
    assert!(
        g_ff.execution().window().entries().is_empty(),
        "Final Fortune must NOT trigger at the end step of the turn it was cast"
    );
    assert!(
        g_ff.execution().window().participants().contains(&ALICE),
        "Alice must still be in the game on Turn 1's end step"
    );
    // Advance into Alice's extra turn (start_turn + 1) and reach its End step -> lose trigger fires!
    for _ in 0..80 {
        if g_ff
            .turn()
            .is_some_and(|t| t.position().number > start_turn && t.position().step == Step::End)
            && !g_ff.execution().window().entries().is_empty()
        {
            break;
        }
        if matches!(
            g_ff.pending_decision().map(|p| p.frame()),
            Some(RuleFrame::Combat(
                spellwake_engine::combat::CombatDecision::Attackers(_)
            ))
        ) {
            g_ff = reply(&g_ff, DecisionReply::DeclareAttackers(vec![]));
        } else {
            g_ff = pass(&g_ff);
        }
    }
    assert_eq!(
        g_ff.execution().window().active_player(),
        ALICE,
        "Extra turn must belong to Alice"
    );
    assert_eq!(
        g_ff.turn().unwrap().position().step,
        Step::End,
        "Must reach the extra turn's End step"
    );
    assert_eq!(
        g_ff.execution().window().entries().len(),
        1,
        "Final Fortune delayed lose-game trigger must stack at the beginning of the extra turn's end step"
    );
    g_ff = resolve_top(&g_ff);
    assert_eq!(
        g_ff.outcome(),
        Some(spellwake_engine::draw::GameOutcome::Winner(BOB)),
        "Resolving Final Fortune's delayed trigger must make Alice lose the game (Bob wins)"
    );

    // 5. Compile-and-validate regressions across all Mega-Wave B5 unlocked staples.
    let _fury = compile_card(
        &vocab,
        "Fury",
        "Creature \u{2014} Elemental",
        Some("{3}{R}{R}"),
        Some(("3", "3")),
        "Double strike\nWhen this creature enters, it deals 4 damage divided as you choose among any number of target creatures and/or planeswalkers.\nEvoke\u{2014}Exile a red card from your hand.",
    );
    let _endurance = compile_card(
        &vocab,
        "Endurance",
        "Creature \u{2014} Elemental",
        Some("{1}{G}{G}"),
        Some(("3", "4")),
        "Flash\nReach\nWhen this creature enters, up to one target player puts all the cards from their graveyard on the bottom of their library in a random order.\nEvoke\u{2014}Exile a green card from your hand.",
    );
    let _grief = compile_card(
        &vocab,
        "Grief",
        "Creature \u{2014} Elemental",
        Some("{2}{B}{B}"),
        Some(("3", "2")),
        "Menace\nWhen this creature enters, target opponent reveals their hand. You choose a nonland card from it. That player discards that card.\nEvoke\u{2014}Exile a black card from your hand.",
    );
    let _zombie_cutthroat = compile_card(
        &vocab,
        "Zombie Cutthroat",
        "Creature \u{2014} Zombie",
        Some("{3}{B}{B}"),
        Some(("3", "4")),
        "Morph\u{2014}Pay 5 life.",
    );
    let _revoker = compile_card(
        &vocab,
        "Phyrexian Revoker",
        "Artifact Creature \u{2014} Construct",
        Some("{2}"),
        Some(("2", "1")),
        "As this creature enters, choose a nonland card name.\nActivated abilities of sources with the chosen name can't be activated.",
    );
    let _archon_wild_rose = compile_card(
        &vocab,
        "Archon of the Wild Rose",
        "Creature \u{2014} Angel",
        Some("{2}{W}{W}"),
        Some(("4", "4")),
        "Flying\nOther creatures you control that are enchanted by Auras you control have base power and toughness 4/4 and have flying.",
    );
    let _nerd_rage = compile_card(
        &vocab,
        "Nerd Rage",
        "Enchantment \u{2014} Aura",
        Some("{2}{U}"),
        None,
        "Enchant creature\nWhen this Aura enters, draw two cards.\nEnchanted creature has \"You have no maximum hand size\" and \"Whenever this creature attacks, if you have ten or more cards in hand, it gets +10/+10 until end of turn.\"",
    );
    let _inspiring_leader = compile_card(
        &vocab,
        "Inspiring Leader",
        "Legendary Enchantment \u{2014} Background",
        Some("{2}{W}"),
        None,
        "Commander creatures you own have \"Creature tokens you control get +2/+2.\"",
    );
    let _role_reversal = compile_card(
        &vocab,
        "Role Reversal",
        "Sorcery",
        Some("{U}{U}{R}"),
        None,
        "Exchange control of two target permanents that share a permanent type.",
    );
    let _ray_of_command = compile_card(
        &vocab,
        "Ray of Command",
        "Instant",
        Some("{3}{U}"),
        None,
        "Untap target creature an opponent controls and gain control of it until end of turn. That creature gains haste until end of turn. When you lose control of the creature, tap it.",
    );
    let _bronze_bombshell = compile_card(
        &vocab,
        "Bronze Bombshell",
        "Artifact Creature \u{2014} Construct",
        Some("{4}"),
        Some(("4", "1")),
        "When a player other than this creature's owner controls it, that player sacrifices it. If the player does, this creature deals 7 damage to them.",
    );
    let _lost_in_the_maze = compile_card(
        &vocab,
        "Lost in the Maze",
        "Enchantment",
        Some("{X}{U}{U}"),
        None,
        "Flash\nWhen this enchantment enters, tap X target creatures. Put a stun counter on each of those creatures you don't control.\nTapped creatures you control have hexproof.",
    );
    let _widespread = compile_card(
        &vocab,
        "Widespread Brutality",
        "Sorcery",
        Some("{1}{B}{R}{R}"),
        None,
        "Amass Zombies 2, then the Army you amassed deals damage equal to its power to each non-Army creature.",
    );
    let _foretold_soldier = compile_card(
        &vocab,
        "The Foretold Soldier",
        "Creature \u{2014} Zombie Soldier",
        Some("{2}{G}"),
        Some(("2", "2")),
        "This creature must be blocked if able.\nThis creature can't be blocked by more than one creature.\nWhenever this creature deals damage, exile it face down. It becomes foretold.\nForetell {1}{G}",
    );
    let _lilah = compile_card(
        &vocab,
        "Lilah, Undefeated Slickshot",
        "Legendary Creature \u{2014} Human Rogue",
        Some("{1}{U}{R}"),
        Some(("3", "3")),
        "Prowess\nWhenever you cast a multicolored instant or sorcery spell from your hand, exile that spell instead of putting it into your graveyard as it resolves. If you do, it becomes plotted.",
    );
    let _preston = compile_card(
        &vocab,
        "Preston Garvey, Minuteman",
        "Legendary Creature \u{2014} Human Soldier",
        Some("{2}{R}{G}{W}"),
        Some(("4", "4")),
        "At the beginning of combat on your turn, create a green Aura enchantment token named Settlement attached to up to one target land you control. It has enchant land and \"Enchanted land has '{T}: Add one mana of any color.'\"\nWhenever Preston Garvey attacks, untap each enchanted permanent you control.",
    );
    let _phytotitan = compile_card(
        &vocab,
        "Phytotitan",
        "Creature \u{2014} Elemental",
        Some("{4}{G}{G}"),
        Some(("7", "2")),
        "When this creature dies, return it to the battlefield tapped under its owner's control at the beginning of their next upkeep.",
    );
}

#[test]
fn stage4b_mega_wave_b6_pillar5_lockstep_live_gameplay() {
    let vocab = test_vocab();

    // 1. PlayFromZone { top_only: true } fix (Courser of Kruphix live + Elven Chorus / Melek compile)
    let courser = compile_card(
        &vocab,
        "Courser of Kruphix",
        "Enchantment Creature \u{2014} Centaur",
        Some("{1}{G}{G}"),
        Some(("2", "4")),
        "Play with the top card of your library revealed.\nYou may play lands from the top of your library.\nWhenever a land you control enters, you gain 1 life.",
    );
    let _elven_chorus = compile_card(
        &vocab,
        "Elven Chorus",
        "Enchantment",
        Some("{3}{G}"),
        None,
        "You may look at the top card of your library any time.\nYou may cast creature spells from the top of your library.\nCreatures you control have \"{T}: Add one mana of any color.\"",
    );
    let _melek = compile_card(
        &vocab,
        "Melek, Izzet Paragon",
        "Legendary Creature \u{2014} Weird Wizard",
        Some("{4}{U}{R}"),
        Some(("2", "4")),
        "Play with the top card of your library revealed.\nYou may cast instant and sorcery spells from the top of your library.\nWhenever you cast an instant or sorcery spell from your library, copy it. You may choose new targets for the copy.",
    );
    let forest = compile_card(
        &vocab,
        "Forest",
        "Basic Land \u{2014} Forest",
        None,
        None,
        "{T}: Add {G}.",
    );
    let bears = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let giant = compile_card(
        &vocab,
        "Hill Giant",
        "Creature \u{2014} Giant",
        Some("{2}{R}"),
        Some(("3", "3")),
        "",
    );

    // 2. Pillar 5 FilterPredicate::ManaValueParity { odd: true }
    let odd_kill = compile_card(
        &vocab,
        "Odd Removal Test",
        "Sorcery",
        Some("{B}"),
        None,
        "Destroy target creature with an odd mana value.",
    );

    // 3. Pillar 5 Effect::PutCardUnderLibraryTop (Unexpectedly Absent)
    let absent = compile_card(
        &vocab,
        "Unexpectedly Absent",
        "Instant",
        Some("{X}{W}{W}"),
        None,
        "Put target nonland permanent into its owner's library just beneath the top X cards of that library.",
    );

    // 4. Pillar 5 RuleRestrictionKind::CantBeSacrificed + PlayerRestrictionKind::CantGetPoisonCounters
    let shield_aura = compile_card(
        &vocab,
        "Sanctuary Shield Test",
        "Enchantment",
        Some("{2}{W}"),
        None,
        "Permanents you control can't be sacrificed.\nYou can't get poison counters.",
    );
    let toxic_edict = compile_card(
        &vocab,
        "Toxic Edict Test",
        "Sorcery",
        Some("{B}"),
        None,
        "Each player sacrifices a creature and gets a poison counter.",
    );

    // 5. Pillar 5 ConditionExpr::ValueParity
    let even_life_draw = compile_card(
        &vocab,
        "Even Life Draw Test",
        "Instant",
        Some("{U}"),
        None,
        "If your life total is even, draw a card.",
    );
    let lose_one = compile_card(
        &vocab,
        "Lose One Life Test",
        "Instant",
        Some("{B}"),
        None,
        "You lose 1 life.",
    );

    // Seed library bottom-to-top via LibraryTop pushes:
    // Alice library: CardId(3) Forest (bottom), CardId(4) Bears (middle), CardId(2) Forest (top)
    // Bob library: CardId(14) Forest (bottom), CardId(13) Forest (middle), CardId(12) Forest (top)
    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: courser,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: forest.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: bears.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: forest.clone(),
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: odd_kill,
            },
            SeedCard {
                card: CardId(6),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bears.clone(),
            },
            SeedCard {
                card: CardId(7),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: giant.clone(),
            },
            SeedCard {
                card: CardId(8),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: absent,
            },
            SeedCard {
                card: CardId(9),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: giant,
            },
            SeedCard {
                card: CardId(14),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: forest.clone(),
            },
            SeedCard {
                card: CardId(13),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: forest.clone(),
            },
            SeedCard {
                card: CardId(12),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: forest,
            },
            SeedCard {
                card: CardId(15),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: shield_aura,
            },
            SeedCard {
                card: CardId(16),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: toxic_edict,
            },
            SeedCard {
                card: CardId(17),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: even_life_draw.clone(),
            },
            SeedCard {
                card: CardId(18),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: lose_one,
            },
            SeedCard {
                card: CardId(19),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: even_life_draw,
            },
        ],
        &[
            (ALICE, ManaType::Black, 4),
            (ALICE, ManaType::White, 4),
            (ALICE, ManaType::Blue, 4),
            (ALICE, ManaType::Colourless, 4),
        ],
    );

    // (a) PlayFromZone { top_only: true }: negative (buried Forest CardId(3) rejected),
    //     positive (top Forest CardId(2) plays from library and triggers Courser +1 life).
    assert!(
        game.advance(GameInput {
            basis: game.basis().clone(),
            actor: ALICE,
            command: GameCommand::PlayLand {
                land: object(&game, 3).id(),
            },
        })
        .is_err(),
        "Courser of Kruphix must reject playing a non-top land from library"
    );
    game = advance(
        &game,
        ALICE,
        GameCommand::PlayLand {
            land: object(&game, 2).id(),
        },
    )
    .into_state();
    assert_eq!(
        object(&game, 2).zone(),
        ObjectZone::Battlefield,
        "Courser of Kruphix must allow playing the top land from library"
    );
    game = resolve_top(&game);
    assert_eq!(
        life(&game, ALICE),
        21.into(),
        "Courser of Kruphix landfall trigger must gain 1 life (20 -> 21)"
    );

    // (b) ManaValueParity { odd: true }: rejects MV 2 Bear (CardId(6)), destroys MV 3 Giant (CardId(7)).
    assert!(
        game.advance(GameInput {
            basis: game.basis().clone(),
            actor: ALICE,
            command: GameCommand::CastWithResources {
                spell: object(&game, 5).id(),
                target: Some(TargetRef::Object(object(&game, 6).id())),
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::Black, 1)]),
                    ..Default::default()
                },
            },
        })
        .is_err(),
        "Odd mana value removal must reject targeting a 2-MV creature"
    );
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 5).id(),
            target: Some(TargetRef::Object(object(&game, 7).id())),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 7).zone(),
        ObjectZone::Graveyard(BOB),
        "Odd mana value removal must destroy the 3-MV creature"
    );

    // (c) PutCardUnderLibraryTop (Unexpectedly Absent with X = 2 on Bob's CardId(9)):
    //     Bob's library [12, 13, 14] becomes [12, 13, 9, 14] (exact 0-based index 2).
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 8).id(),
            target: Some(TargetRef::Object(object(&game, 9).id())),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 2), (ManaType::Colourless, 2)]),
                chosen_x: Some(2.into()),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    let bob_lib: Vec<CardId> = game
        .execution()
        .window()
        .cards()
        .library(BOB)
        .iter()
        .filter_map(|id| game.execution().window().cards().get(*id)?.card_id())
        .collect();
    assert_eq!(
        &bob_lib[..4],
        &[CardId(12), CardId(13), CardId(9), CardId(14)],
        "Unexpectedly Absent (X=2) must tuck target strictly beneath the top 2 cards"
    );

    // (d) CantBeSacrificed + CantGetPoisonCounters:
    //     Alice keeps Courser (CardId(1)) and stays at 0 poison; Bob sacrifices Bear (CardId(6)) and gets 1 poison.
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 16).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 1).zone(),
        ObjectZone::Battlefield,
        "CantBeSacrificed must keep Alice's creature on the battlefield"
    );
    assert_eq!(
        object(&game, 6).zone(),
        ObjectZone::Graveyard(BOB),
        "Unprotected Bob must sacrifice his creature"
    );
    assert_eq!(
        game.execution().poison_counters(ALICE),
        0.into(),
        "CantGetPoisonCounters must keep Alice at 0 poison"
    );
    assert_eq!(
        game.execution().poison_counters(BOB),
        1.into(),
        "Unprotected Bob must receive 1 poison counter"
    );

    // (e) ConditionExpr::ValueParity:
    //     Alice is at 21 life (odd) -> Even Life Draw draws 0 cards.
    //     Lose 1 life -> 20 life (even) -> Even Life Draw draws 1 card (CardId(4)).
    let hand_before_odd = hand_count(&game, ALICE);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 17).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        hand_count(&game, ALICE),
        hand_before_odd - 1,
        "At 21 life (odd), even-life draw spell must draw 0 cards"
    );

    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 18).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(life(&game, ALICE), 20.into());

    let hand_before_even = hand_count(&game, ALICE);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 19).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        hand_count(&game, ALICE),
        hand_before_even,
        "At 20 life (even), casting the spell (-1) and drawing (+1) must preserve hand size"
    );
    assert_eq!(
        object(&game, 4).zone(),
        ObjectZone::Hand(ALICE),
        "At 20 life (even), Alice must have drawn CardId(4) from library"
    );

    // (f) Explicit fail-closed negative guards for unsupported Pillar 5 IR variants
    for (name, type_line, oracle) in [
        (
            "Rain of Gore Guard",
            "Enchantment",
            "If a spell or ability would cause its controller to gain life, that player loses that much life instead.",
        ),
        (
            "Cruel Entertainment Guard",
            "Sorcery",
            "Choose two target players. The first player controls the second player during the second player's next turn, and the second player controls the first player during the first player's next turn.",
        ),
        (
            "Library of Leng Guard",
            "Artifact",
            "You have no maximum hand size.\nIf an effect causes you to discard a card, discard it, but you may put it on top of your library instead of into your graveyard.",
        ),
    ] {
        assert!(
            try_compile_card(&vocab, name, type_line, Some("{2}"), None, oracle).is_err(),
            "Unsupported Pillar 5 card `{name}` must fail closed honestly"
        );
    }
}

#[test]
fn stage4b_adversarial_audit_remediation_live_gameplay() {
    let vocab = test_vocab();

    // 1. A2-BLOCKER #1 + A2-HIGH #4: Collect Evidence and Exhaust triggers are now genuinely emitted
    //    by the engine; unparsed scry-to-bottom phrasing and `ability that targets` still fail closed.
    for (name, oracle) in [
        (
            "Collect Evidence Trigger Probe",
            "Whenever you collect evidence, draw a card.",
        ),
        (
            "Exhaust Trigger Probe",
            "Whenever you activate an exhaust ability, draw a card.",
        ),
    ] {
        let watcher = compile_card(&vocab, name, "Enchantment", Some("{1}{U}"), None, oracle);
        assert!(
            !watcher.triggered.is_empty(),
            "`{name}` must compile now that engine genuinely emits its trigger event"
        );
    }
    for (name, type_line, oracle) in [
        (
            "Scry To Bottom Trigger Guard",
            "Enchantment",
            "Whenever you put a card on the bottom of your library while scrying, draw a card.",
        ),
        (
            "Ability Targeting Creature Guard",
            "Instant",
            "Counter target ability that targets a creature.",
        ),
    ] {
        assert!(
            try_compile_card(&vocab, name, type_line, Some("{1}{U}"), None, oracle).is_err(),
            "Audit guard `{name}` must fail closed honestly"
        );
    }

    // 2. A3-BLOCKER #1: `third from the top` (1-based ordinal -> 0-based index 2).
    let tuck_third = compile_card(
        &vocab,
        "Tuck Third Test",
        "Sorcery",
        Some("{1}{U}"),
        None,
        "Put target creature into its owner's library third from the top.",
    );

    // 3. A3-HIGH #5 + A2-HIGH #4: `FromSource` + LKI fallback after source sacrifices itself.
    let green_slime_spell = compile_card(
        &vocab,
        "Artifact Ability Counter Test",
        "Instant",
        Some("{1}{G}"),
        None,
        "Counter target activated or triggered ability from an artifact or enchantment source.",
    );
    let sac_artifact = compile_card(
        &vocab,
        "Sacrifice Draw Relic Test",
        "Artifact",
        Some("{1}"),
        None,
        "{T}, Sacrifice this artifact: Draw a card.",
    );

    // 4. A3-HIGH #3: CR 603.3d trigger with `targets_must_differ_in_controller` does not softlock
    //    when only one player controls creatures.
    let diff_ctrl_trigger = compile_card(
        &vocab,
        "Swap Entry Test",
        "Creature \u{2014} Shapeshifter",
        Some("{2}{U}"),
        Some(("2", "2")),
        "When this creature enters, exchange control of two target creatures controlled by different players.",
    );

    // 5. A1-M4: `"You may play cards from the top of your library."` allows casting spells (not just lands)
    //    AND rejects non-top library cards.
    let future_sight_test = compile_card(
        &vocab,
        "Play Cards Top Test",
        "Enchantment",
        Some("{2}{U}{U}{U}"),
        None,
        "Play with the top card of your library revealed.\nYou may play cards from the top of your library.",
    );

    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let forest = compile_card(
        &vocab,
        "Forest",
        "Basic Land \u{2014} Forest",
        None,
        None,
        "{T}: Add {G}.",
    );

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: tuck_third,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear.clone(),
            },
            // Bob library top-to-bottom: [12, 13, 14, ...]
            SeedCard {
                card: CardId(14),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: forest.clone(),
            },
            SeedCard {
                card: CardId(13),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: forest.clone(),
            },
            SeedCard {
                card: CardId(12),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: forest.clone(),
            },
            // LKI artifact ability counter test
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: green_slime_spell,
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: sac_artifact,
            },
            // Trigger softlock test: Alice will cast Swap Entry Test after Bob's Bear is tucked (Bob has 0 creatures).
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(6),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: diff_ctrl_trigger,
            },
            // Future Sight `play cards from the top of your library` (spells: true!)
            SeedCard {
                card: CardId(7),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: future_sight_test,
            },
            // Alice library top-to-bottom: [9 (Bear on top), 8 (Bear buried)]
            SeedCard {
                card: CardId(8),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(9),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: bear,
            },
        ],
        &[
            (ALICE, ManaType::Blue, 6),
            (ALICE, ManaType::Green, 6),
            (ALICE, ManaType::Colourless, 8),
        ],
    );

    // (a) `third from the top` places CardId(2) at exact 0-based index 2: [12, 13, 2, 14]
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: Some(TargetRef::Object(object(&game, 2).id())),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    let bob_lib: Vec<CardId> = game
        .execution()
        .window()
        .cards()
        .library(BOB)
        .iter()
        .filter_map(|id| game.execution().window().cards().get(*id)?.card_id())
        .collect();
    assert_eq!(
        &bob_lib[..4],
        &[CardId(12), CardId(13), CardId(2), CardId(14)],
        "`third from the top` must place CardId(2) at 0-based index 2 (not index 3)"
    );

    // (b) CR 603.3d ExchangeControl trigger with 0 opponent creatures resolves cleanly without softlock.
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 6).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1), (ManaType::Colourless, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 6).zone(),
        ObjectZone::Battlefield,
        "Swap Entry creature must enter cleanly without softlocking when no legal pair exists"
    );
    assert!(
        game.pending_decision().is_none(),
        "CR 603.3d must remove unfulfillable 2-target trigger without prompting"
    );

    // (c) `You may play cards from the top of your library`: rejects buried CardId(8), casts top Bear CardId(9).
    assert!(
        game.advance(GameInput {
            basis: game.basis().clone(),
            actor: ALICE,
            command: GameCommand::CastWithResources {
                spell: object(&game, 8).id(),
                target: None,
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::Green, 1), (ManaType::Colourless, 1)]),
                    ..Default::default()
                },
            },
        })
        .is_err(),
        "`play cards from the top of your library` must reject casting a buried library card"
    );
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 9).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 9).zone(),
        ObjectZone::Battlefield,
        "`play cards from the top of your library` must allow casting a creature spell from top of library"
    );

    // (d) StackTargetKind::FilteredAbility LKI fallback: Bob activates `{T}, Sacrifice ~: Draw a card`
    //     on his artifact (artifact moves to graveyard as cost!), then Alice counters it with Green Slime spell.
    let bob_hand_before = hand_count(&game, BOB);
    let sac_ab = first_activated_id(&game, 4);
    game = advance(&game, ALICE, GameCommand::Pass).into_state();
    game = advance(
        &game,
        BOB,
        GameCommand::ActivateUntargetedAbility {
            source: object(&game, 4).id(),
            ability: sac_ab,
            payment: None,
        },
    )
    .into_state();
    assert_eq!(
        object(&game, 4).zone(),
        ObjectZone::Graveyard(BOB),
        "Artifact must already be in graveyard after paying sacrifice cost"
    );
    let ability_entry_id = game
        .execution()
        .window()
        .entries()
        .last()
        .expect("activated ability on stack")
        .id();
    game = advance(&game, BOB, GameCommand::Pass).into_state();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 3).id(),
            target: Some(TargetRef::Stack(ability_entry_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        hand_count(&game, BOB),
        bob_hand_before,
        "Artifact ability counter must counter the sacrificed artifact's ability via LKI (Bob draws 0)"
    );
}

#[test]
fn gate4b_remediation_chained_one_of_them_and_objectless_trigger_anaphora() {
    let vocab = test_vocab();

    // (1) Blocker 2: Chained `OneOfThem` split (Gaze Over the Wilds exact oracle text)
    //     run under `initialize_opening` so real library shuffle entropy is available.
    let gaze_wilds = compile_card(
        &vocab,
        "Gaze Over the Wilds Test",
        "Sorcery",
        Some("{0}"),
        None,
        "Search your library for three land cards with different names, reveal them, then shuffle. Put one of those cards onto the battlefield, one into your hand, and one into your graveyard.",
    );
    let plains = compile_card(
        &vocab,
        "Plains",
        "Basic Land \u{2014} Plains",
        None,
        None,
        "",
    );
    let island = compile_card(
        &vocab,
        "Island",
        "Basic Land \u{2014} Island",
        None,
        None,
        "",
    );
    let forest = compile_card(
        &vocab,
        "Forest",
        "Basic Land \u{2014} Forest",
        None,
        None,
        "",
    );
    let mountain = compile_card(
        &vocab,
        "Mountain",
        "Basic Land \u{2014} Mountain",
        None,
        None,
        "",
    );
    {
        use spellwake_engine::{game::OpeningSetup, opening::MulliganChoice, shuffle::EntropyTape};
        let mut opening_cards = Vec::new();
        // Alice: 7 Gaze Over the Wilds on top (drawn in opening 7) + 4 distinct lands below.
        for i in 1..=7u64 {
            opening_cards.push(SeedCard {
                card: CardId(i),
                owner: ALICE,
                destination: ObjectDestination::LibraryBottom,
                program: gaze_wilds.clone(),
            });
        }
        opening_cards.push(SeedCard {
            card: CardId(11),
            owner: ALICE,
            destination: ObjectDestination::LibraryBottom,
            program: plains.clone(),
        });
        opening_cards.push(SeedCard {
            card: CardId(12),
            owner: ALICE,
            destination: ObjectDestination::LibraryBottom,
            program: island.clone(),
        });
        opening_cards.push(SeedCard {
            card: CardId(13),
            owner: ALICE,
            destination: ObjectDestination::LibraryBottom,
            program: forest.clone(),
        });
        opening_cards.push(SeedCard {
            card: CardId(14),
            owner: ALICE,
            destination: ObjectDestination::LibraryBottom,
            program: mountain.clone(),
        });
        // Bob: 11 Plains.
        for i in 101..=111u64 {
            opening_cards.push(SeedCard {
                card: CardId(i),
                owner: BOB,
                destination: ObjectDestination::LibraryBottom,
                program: plains.clone(),
            });
        }
        // Identity Fisher-Yates words for two 11-card decks (10..=1 each) plus extra zeros for later shuffle.
        let mut words: Vec<u64> = (1..=10u64).rev().collect();
        words.extend((1..=10u64).rev());
        words.extend(std::iter::repeat_n(0u64, 64));
        let names = Arc::new(NameRules::literal_names());
        let context = GameContext::new(
            "v2-lowering-gameplay".into(),
            vocab.rules_revision().into(),
            "0000000000000000000000000000000000000000000000000000000000000000".into(),
            "v2-lowering-gameplay-v1".into(),
            "v2-lowering-gameplay".into(),
            vocab.id(),
            names.id(),
        )
        .expect("context");
        let mut g_wilds = GameState::initialize_opening(
            GameId(2),
            context,
            OpeningSetup {
                seed: GameSeed::with_uniform_life(
                    vec![ALICE, BOB],
                    ALICE,
                    opening_cards,
                    vec![],
                    vec![],
                    20.into(),
                    CombatRules::UnrestrictedFreeForAll,
                    Arc::clone(&vocab),
                    names,
                ),
                entropy: EntropyTape::new(words),
            },
        )
        .expect("init opening game")
        .into_state();
        // Both players keep opening hands.
        for _ in 0..2 {
            g_wilds = reply(&g_wilds, DecisionReply::Mulligan(MulliganChoice::Keep));
        }
        // Advance to Turn 1 PrecombatMain.
        for _ in 0..20 {
            if g_wilds
                .turn()
                .is_some_and(|t| t.position().step == Step::PrecombatMain)
            {
                break;
            }
            g_wilds = pass(&g_wilds);
        }
        assert_eq!(g_wilds.turn().unwrap().position().step, Step::PrecombatMain);
        assert_eq!(object(&g_wilds, 1).zone(), ObjectZone::Hand(ALICE));
        assert_eq!(object(&g_wilds, 11).zone(), ObjectZone::Library(ALICE));
        assert_eq!(object(&g_wilds, 12).zone(), ObjectZone::Library(ALICE));
        assert_eq!(object(&g_wilds, 13).zone(), ObjectZone::Library(ALICE));
        assert_eq!(object(&g_wilds, 14).zone(), ObjectZone::Library(ALICE));

        // Cast Gaze Over the Wilds -> search Plains (11), Island (12), Forest (13).
        g_wilds = advance(
            &g_wilds,
            ALICE,
            GameCommand::CastWithResources {
                spell: object(&g_wilds, 1).id(),
                target: None,
                payment: CastingPayment::default(),
            },
        )
        .into_state();
        g_wilds = resolve_top(&g_wilds);
        let plains_id = object(&g_wilds, 11).id();
        let island_id = object(&g_wilds, 12).id();
        let forest_id = object(&g_wilds, 13).id();
        assert!(
            matches!(
                g_wilds.pending_decision().map(|p| p.frame()),
                Some(RuleFrame::LibraryTop(_))
            ),
            "Blocker 2: expected library search prompt for three lands with different names"
        );
        g_wilds = reply(
            &g_wilds,
            DecisionReply::LibraryTop(LibraryTopReply::SearchWithEntryColors {
                selected: vec![plains_id, island_id, forest_id],
                colors: vec![],
            }),
        );

        // Step 1 of chained OneOfThem: choose Plains -> Battlefield.
        assert!(
            matches!(
                g_wilds.pending_decision().map(|p| p.frame()),
                Some(RuleFrame::PromptChoice(_))
            ),
            "Blocker 2: expected prompt to choose 1 of 3 lands for battlefield"
        );
        g_wilds = reply(
            &g_wilds,
            DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![plains_id])),
        );
        assert_eq!(
            object(&g_wilds, 11).zone(),
            ObjectZone::Battlefield,
            "Blocker 2: first chosen land (Plains) must be on battlefield"
        );

        // Step 2 of chained OneOfThem: choose Island from the REMAINING 2 lands -> Hand.
        assert!(
            matches!(
                g_wilds.pending_decision().map(|p| p.frame()),
                Some(RuleFrame::PromptChoice(_))
            ),
            "Blocker 2: expected prompt to choose 1 of remaining 2 lands for hand"
        );
        g_wilds = reply(
            &g_wilds,
            DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![island_id])),
        );
        assert_eq!(
            object(&g_wilds, 12).zone(),
            ObjectZone::Hand(ALICE),
            "Blocker 2: second chosen land (Island) must be in Alice's hand"
        );

        // Step 3 of chained OneOfThem: final remaining land (Forest) -> Graveyard.
        if matches!(
            g_wilds.pending_decision().map(|p| p.frame()),
            Some(RuleFrame::PromptChoice(_))
        ) {
            g_wilds = reply(
                &g_wilds,
                DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![forest_id])),
            );
        }
        assert_eq!(
            object(&g_wilds, 11).zone(),
            ObjectZone::Battlefield,
            "Blocker 2: Plains must REMAIN on battlefield (never moved again)"
        );
        assert_eq!(
            object(&g_wilds, 12).zone(),
            ObjectZone::Hand(ALICE),
            "Blocker 2: Island must REMAIN in hand (never moved again)"
        );
        assert_eq!(
            object(&g_wilds, 13).zone(),
            ObjectZone::Graveyard(ALICE),
            "Blocker 2: third land (Forest) must be in Alice's graveyard"
        );
        assert_eq!(
            object(&g_wilds, 14).zone(),
            ObjectZone::Library(ALICE),
            "Blocker 2: unsearched Mountain must remain in library"
        );
    }

    // (2) Blocker 3: Object-less StepBegan trigger with `put a +1/+1 counter on this creature.
    //     Then if its power is 5 or greater, create a 4/4 white Angel Soldier creature token with flying.`
    let spellseeker_text = "At the beginning of each end step, if you've cast a noncreature spell this turn, put a +1/+1 counter on this creature. Then if its power is 5 or greater, create a 4/4 white Angel Soldier creature token with flying.";
    let seeker_small = compile_card(
        &vocab,
        "Small Spellseeker Test",
        "Creature \u{2014} Human Wizard",
        Some("{2}{W}"),
        Some(("3", "3")),
        spellseeker_text,
    );
    let seeker_large = compile_card(
        &vocab,
        "Large Spellseeker Test",
        "Creature \u{2014} Human Wizard",
        Some("{3}{W}"),
        Some(("4", "4")),
        spellseeker_text,
    );

    // (3) Cleanup 1: `just beneath the top two cards` places target at 0-based index 2 (3rd from top).
    let tuck_beneath_two = compile_card(
        &vocab,
        "Tuck Beneath Two Test",
        "Sorcery",
        Some("{1}{U}"),
        None,
        "Put target creature into its owner's library just beneath the top two cards of that library.",
    );
    let bob_bear = compile_card(
        &vocab,
        "Bob Bear Test",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );

    // (4) Negative fail-closed checks:
    //     (a) Object-less StepBegan trigger with unbound `its power` MUST fail closed.
    assert!(
        try_compile_card(
            &vocab,
            "Unbound Step Anaphora Test",
            "Creature \u{2014} Wizard",
            Some("{1}{U}"),
            Some(("3", "3")),
            "At the beginning of your end step, draw cards equal to its power.",
        )
        .is_err(),
        "Blocker 3 fail-closed: object-less StepBegan trigger with unbound `its power` must fail closed"
    );

    //     (b) Cleanup 2: Optional `you may exile it` mana spend rider MUST fail closed.
    assert!(
        try_compile_card(
            &vocab,
            "Optional Exile Mana Test",
            "Creature \u{2014} Elf Druid",
            Some("{1}{G}"),
            Some(("1", "1")),
            "{T}: Add {G}. When you spend this mana to cast a creature spell, you may exile it.",
        )
        .is_err(),
        "Cleanup 2 fail-closed: optional `you may exile it` mana spend rider must fail closed"
    );

    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: seeker_small,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: seeker_large,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: tuck_beneath_two,
            },
            SeedCard {
                card: CardId(5),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bob_bear,
            },
            // Bob's library: 3 cards for `just beneath the top two cards` verification.
            SeedCard {
                card: CardId(21),
                owner: BOB,
                destination: ObjectDestination::LibraryBottom,
                program: plains,
            },
            SeedCard {
                card: CardId(22),
                owner: BOB,
                destination: ObjectDestination::LibraryBottom,
                program: island,
            },
            SeedCard {
                card: CardId(23),
                owner: BOB,
                destination: ObjectDestination::LibraryBottom,
                program: forest,
            },
        ],
        &[(ALICE, ManaType::Blue, 1), (ALICE, ManaType::Colourless, 1)],
    );

    // (3) Cast Tuck Beneath Two targeting Bob's Bear -> placed strictly beneath top 2 cards!
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 4).id(),
            target: Some(TargetRef::Object(object(&game, 5).id())),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    let bob_lib: Vec<CardId> = game
        .execution()
        .window()
        .cards()
        .library(BOB)
        .iter()
        .filter_map(|id| game.execution().window().cards().get(*id)?.card_id())
        .collect();
    assert_eq!(
        &bob_lib[..4],
        &[CardId(21), CardId(22), CardId(5), CardId(23)],
        "Cleanup 1: `just beneath the top two cards` must place target at 0-based index 2"
    );

    // (2) Advance to End Step: Alice has cast noncreature spells this turn.
    //     Both Spellseekers trigger! Order triggers if prompted and resolve both.
    for _ in 0..40 {
        if game.turn().is_some_and(|t| t.position().step == Step::End)
            && (!game.execution().window().entries().is_empty()
                || game.pending_decision().is_some())
        {
            break;
        }
        if matches!(
            game.pending_decision().map(|p| p.frame()),
            Some(RuleFrame::Combat(
                spellwake_engine::combat::CombatDecision::Attackers(_)
            ))
        ) {
            game = reply(&game, DecisionReply::DeclareAttackers(vec![]));
        } else {
            game = pass(&game);
        }
    }
    if let Some(pending) = game.pending_decision()
        && let RuleFrame::Triggers(order) = pending.frame()
    {
        let ids = order.instances().to_vec();
        game = reply(&game, DecisionReply::OrderTriggers(ids));
    }
    assert_eq!(
        game.execution().window().entries().len(),
        2,
        "Blocker 3: both Spellseekers must trigger at end step after casting noncreature spell"
    );
    game = resolve_top(&game);
    game = resolve_top(&game);

    // Small Spellseeker (3/3 -> 4/4): +1/+1 counter placed, power 4 < 5 -> NO token.
    let small_chars = game
        .execution()
        .current_characteristics(object(&game, 2).id())
        .unwrap()
        .unwrap();
    assert_eq!(
        small_chars.power_toughness.as_ref().unwrap().derived.power,
        4.into(),
        "Blocker 3 negative: 3/3 Spellseeker must grow to 4/4"
    );
    // Large Spellseeker (4/4 -> 5/5): +1/+1 counter placed, power 5 >= 5 -> creates 1 4/4 Angel Soldier token!
    let large_chars = game
        .execution()
        .current_characteristics(object(&game, 3).id())
        .unwrap()
        .unwrap();
    assert_eq!(
        large_chars.power_toughness.as_ref().unwrap().derived.power,
        5.into(),
        "Blocker 3 positive: 4/4 Spellseeker must grow to 5/5"
    );
    let angel_tokens: Vec<_> = game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Battlefield && c.is_token())
        .collect();
    assert_eq!(
        angel_tokens.len(),
        1,
        "Blocker 3: ONLY the 5/5 Spellseeker must create a 4/4 Angel Soldier token (3/3->4/4 creates 0)"
    );
    let token_chars = game
        .execution()
        .current_characteristics(angel_tokens[0].id())
        .unwrap()
        .unwrap();
    assert_eq!(
        token_chars.power_toughness.as_ref().unwrap().derived.power,
        4.into()
    );
    assert_eq!(
        token_chars
            .power_toughness
            .as_ref()
            .unwrap()
            .derived
            .toughness,
        4.into()
    );
    assert!(token_chars.has_keyword(spellwake_engine::characteristics::KeywordAbility::Flying));
}

#[test]
fn stage4c_mega_wave_c1_lowering_live_gameplay() {
    let vocab = test_vocab();

    // (a) Skizzik: trigger intervening_if self-antecedent anaphora ("if this creature wasn't kicked").
    let skizzik = compile_card(
        &vocab,
        "Skizzik",
        "Creature \u{2014} Elemental",
        Some("{3}{R}"),
        Some(("5", "3")),
        "Kicker {R} (You may pay an additional {R} as you cast this spell.)\nTrample, haste\nAt the beginning of the end step, if this creature wasn't kicked, sacrifice it.",
    );

    // (b) Fractured Identity: for-each-players-matching PlayerOtherThanController.
    let fractured_identity = compile_card(
        &vocab,
        "Fractured Identity",
        "Sorcery",
        Some("{3}{W}{U}"),
        None,
        "Exile target nonland permanent. Each player other than its controller creates a token that's a copy of it.",
    );
    let wind_drake = compile_card(
        &vocab,
        "Storm Crow Test",
        "Creature \u{2014} Bird",
        Some("{1}{U}"),
        Some(("2", "2")),
        "Flying",
    );

    // (c) Gilt-Leaf Winnower: De Morgan self-relative P != T exclusion + non-Elf filter.
    let gilt_leaf_winnower = compile_card(
        &vocab,
        "Gilt-Leaf Winnower",
        "Creature \u{2014} Elf Warrior",
        Some("{3}{B}{B}"),
        Some(("4", "3")),
        "Menace (This creature can't be blocked except by two or more creatures.)\nWhen this creature enters, you may destroy target non-Elf creature whose power and toughness aren't equal.",
    );
    let bob_goblin_2_1 = compile_card(
        &vocab,
        "Goblin Piker",
        "Creature \u{2014} Goblin Warrior",
        Some("{1}{R}"),
        Some(("2", "1")),
        "",
    );
    let bob_bear_2_2 = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let bob_elf_2_1 = compile_card(
        &vocab,
        "Elvish Blade Test",
        "Creature \u{2014} Elf Warrior",
        Some("{1}{G}"),
        Some(("2", "1")),
        "",
    );

    // (d) Predefined tokens: Ginger, Queen of Sweets (Gingerbrute), Ral and the Implicit Maze (SpellgorgerWeird), Tarmogoyf Nest (Tarmogoyf).
    let ginger = compile_card(
        &vocab,
        "Ginger, Queen of Sweets",
        "Legendary Artifact Creature \u{2014} Food Noble",
        Some("{6}"),
        Some(("6", "4")),
        "When Ginger enters, you become the monarch.\n{2}, {T}, Sacrifice Ginger: You gain 6 life.\nAt the beginning of each upkeep, if you're the monarch, create a Gingerbrute token. (It's a {1} 1/1 Food Golem artifact creature with haste, \"{1}: This token can't be blocked this turn except by creatures with haste,\" and \"{2}, {T}, Sacrifice this token: You gain 3 life.\")",
    );
    let _ral_maze = compile_card(
        &vocab,
        "Ral and the Implicit Maze",
        "Enchantment \u{2014} Saga",
        Some("{3}{R}{R}"),
        None,
        "(As this Saga enters and after your draw step, add a lore counter. Sacrifice after III.)\nI \u{2014} This Saga deals 2 damage to each creature and planeswalker your opponents control.\nII \u{2014} You may discard a card. If you do, exile the top two cards of your library. You may play them until the end of your next turn.\nIII \u{2014} Create a Spellgorger Weird token. (It's a {2}{R} 2/2 Weird creature with \"Whenever you cast a noncreature spell, put a +1/+1 counter on Spellgorger Weird.\")",
    );
    let _tarmogoyf_nest = compile_card(
        &vocab,
        "Tarmogoyf Nest",
        "Kindred Enchantment \u{2014} Lhurgoyf Aura",
        Some("{2}{G}"),
        None,
        "Enchant land\nEnchanted land has \"{1}{G}, {T}: Create a Tarmogoyf token.\" (It's a {1}{G} Lhurgoyf creature with \"Tarmogoyf's power is equal to the number of card types among cards in all graveyards and its toughness is equal to that number plus 1.\")",
    );

    // (e) Honest fail-closed negative guards:
    //     1. Drown in the Loch now compiles cleanly via ZoneOwner::ItsController;
    //        ItsOwner graveyard comparisons must still fail closed (never conflating ItsOwner with ItsController).
    let _drown_in_the_loch = compile_card(
        &vocab,
        "Drown in the Loch",
        "Instant",
        Some("{U}{B}"),
        None,
        "Choose one \u{2014}\n\u{2022} Counter target spell with mana value less than or equal to the number of cards in its controller's graveyard.\n\u{2022} Destroy target creature with mana value less than or equal to the number of cards in its controller's graveyard.",
    );
    assert!(
        try_compile_card(
            &vocab,
            "Owner Graveyard Comparison Probe",
            "Instant",
            Some("{U}{B}"),
            None,
            "Destroy target creature with mana value less than or equal to the number of cards in its owner's graveyard.",
        )
        .is_err(),
        "Mega-Wave C1 fail-closed: ItsOwner graveyard comparison must remain rejected rather than conflating ItsOwner with ItsController"
    );
    //     2. Unemitted trigger / unsupported Stage 4C variant must remain fail-closed.
    assert!(
        try_compile_card(
            &vocab,
            "Unsupported Stage 4C Trigger Test",
            "Creature \u{2014} Wizard",
            Some("{2}{U}"),
            Some(("2", "2")),
            "Whenever you cast a spell with mana value equal to the number of cards in its owner's graveyard, create a Role token attached to it.",
        )
        .is_err(),
        "Mega-Wave C1 fail-closed: unsupported generic Role token / unlowered owner-graveyard comparison must fail closed"
    );

    // --- Live Gameplay Scenario A: Skizzik (unkicked sacrificed vs kicked survives end step) ---
    let mut g_skizzik = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: skizzik.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: skizzik,
            },
        ],
        &[(ALICE, ManaType::Red, 3), (ALICE, ManaType::Colourless, 6)],
    );
    // Cast CardId(1) unkicked ({3}{R}).
    g_skizzik = advance(
        &g_skizzik,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&g_skizzik, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1), (ManaType::Colourless, 3)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    g_skizzik = resolve_top(&g_skizzik);
    assert_eq!(object(&g_skizzik, 1).zone(), ObjectZone::Battlefield);

    // Cast CardId(2) kicked ({3}{R} + kicker {R}).
    g_skizzik = advance(
        &g_skizzik,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&g_skizzik, 2).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 2), (ManaType::Colourless, 3)]),
                additional: [(0, 1.into())].into_iter().collect(),
                ..Default::default()
            },
        },
    )
    .into_state();
    g_skizzik = resolve_top(&g_skizzik);
    assert_eq!(object(&g_skizzik, 2).zone(), ObjectZone::Battlefield);

    // Advance to Alice's End step.
    for _ in 0..40 {
        if g_skizzik
            .turn()
            .is_some_and(|t| t.position().step == Step::End)
            && (!g_skizzik.execution().window().entries().is_empty()
                || g_skizzik.pending_decision().is_some())
        {
            break;
        }
        if matches!(
            g_skizzik.pending_decision().map(|p| p.frame()),
            Some(RuleFrame::Combat(
                spellwake_engine::combat::CombatDecision::Attackers(_)
            ))
        ) {
            g_skizzik = reply(&g_skizzik, DecisionReply::DeclareAttackers(vec![]));
        } else {
            g_skizzik = pass(&g_skizzik);
        }
    }
    assert_eq!(
        g_skizzik.execution().window().entries().len(),
        1,
        "Skizzik intervening-if: only the unkicked Skizzik must trigger at end step"
    );
    g_skizzik = resolve_top(&g_skizzik);
    assert_eq!(
        object(&g_skizzik, 1).zone(),
        ObjectZone::Graveyard(ALICE),
        "Skizzik positive: unkicked Skizzik must be sacrificed at end step"
    );
    assert_eq!(
        object(&g_skizzik, 2).zone(),
        ObjectZone::Battlefield,
        "Skizzik negative: kicked Skizzik must NOT be sacrificed at end step"
    );

    // --- Live Gameplay Scenario B: Fractured Identity (PlayerOtherThanController) ---
    let mut g_frac = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(10),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: fractured_identity,
            },
            SeedCard {
                card: CardId(11),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: wind_drake,
            },
        ],
        &[
            (ALICE, ManaType::White, 1),
            (ALICE, ManaType::Blue, 1),
            (ALICE, ManaType::Colourless, 3),
        ],
    );
    let bob_drake_id = object(&g_frac, 11).id();
    g_frac = advance(
        &g_frac,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&g_frac, 10).id(),
            target: Some(TargetRef::Object(bob_drake_id)),
            payment: CastingPayment {
                mana: pay_mana(&[
                    (ManaType::White, 1),
                    (ManaType::Blue, 1),
                    (ManaType::Colourless, 3),
                ]),
                ..Default::default()
            },
        },
    )
    .into_state();
    g_frac = resolve_top(&g_frac);
    assert_eq!(
        object(&g_frac, 11).zone(),
        ObjectZone::Exile,
        "Fractured Identity: targeted opponent creature must be exiled"
    );
    let alice_tokens: Vec<_> = g_frac
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| {
            c.zone() == ObjectZone::Battlefield && c.is_token() && c.controller() == Some(ALICE)
        })
        .collect();
    let bob_tokens: Vec<_> = g_frac
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| {
            c.zone() == ObjectZone::Battlefield && c.is_token() && c.controller() == Some(BOB)
        })
        .collect();
    assert_eq!(
        alice_tokens.len(),
        1,
        "Fractured Identity positive: Alice (player other than its controller) must create 1 token copy"
    );
    assert_eq!(
        bob_tokens.len(),
        0,
        "Fractured Identity negative: Bob (its controller) must NOT create a token copy"
    );
    let copy_chars = g_frac
        .execution()
        .current_characteristics(alice_tokens[0].id())
        .unwrap()
        .unwrap();
    assert_eq!(
        copy_chars.power_toughness.as_ref().unwrap().derived.power,
        2.into()
    );
    assert_eq!(
        copy_chars
            .power_toughness
            .as_ref()
            .unwrap()
            .derived
            .toughness,
        2.into()
    );
    assert!(
        copy_chars.has_keyword(spellwake_engine::characteristics::KeywordAbility::Flying),
        "Fractured Identity: copied token must retain printed Flying"
    );

    // --- Live Gameplay Scenario C: Gilt-Leaf Winnower (De Morgan P != T + non-Elf) ---
    let mut g_winnower = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(20),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: gilt_leaf_winnower,
            },
            SeedCard {
                card: CardId(21),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bob_goblin_2_1,
            },
            SeedCard {
                card: CardId(22),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bob_bear_2_2,
            },
            SeedCard {
                card: CardId(23),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bob_elf_2_1,
            },
        ],
        &[
            (ALICE, ManaType::Black, 2),
            (ALICE, ManaType::Colourless, 3),
        ],
    );
    let goblin_id = object(&g_winnower, 21).id();
    let bear_id = object(&g_winnower, 22).id();
    let elf_id = object(&g_winnower, 23).id();

    g_winnower = advance(
        &g_winnower,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&g_winnower, 20).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 2), (ManaType::Colourless, 3)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    g_winnower = resolve_top(&g_winnower);

    let pending = g_winnower
        .pending_decision()
        .expect("Gilt-Leaf Winnower ETB must prompt for target");
    assert!(
        matches!(pending.frame(), RuleFrame::TriggerTarget(_)),
        "Gilt-Leaf Winnower ETB expected TriggerTarget frame, got {:?}",
        pending.frame()
    );

    // Negative 1: cannot target 2/2 non-Elf creature (P == T).
    assert!(
        g_winnower
            .advance(GameInput {
                basis: g_winnower.basis().clone(),
                actor: pending.chooser(),
                command: GameCommand::Reply {
                    decision: pending.id(),
                    choice: DecisionReply::TriggerTarget(TargetRef::Object(bear_id)),
                },
            })
            .is_err(),
        "Gilt-Leaf Winnower negative: must reject 2/2 non-Elf (power == toughness)"
    );

    // Negative 2: cannot target 2/1 Elf creature (is an Elf).
    assert!(
        g_winnower
            .advance(GameInput {
                basis: g_winnower.basis().clone(),
                actor: pending.chooser(),
                command: GameCommand::Reply {
                    decision: pending.id(),
                    choice: DecisionReply::TriggerTarget(TargetRef::Object(elf_id)),
                },
            })
            .is_err(),
        "Gilt-Leaf Winnower negative: must reject 2/1 Elf creature"
    );

    // Positive: CAN target 2/1 non-Elf creature and destroy it!
    g_winnower = reply(
        &g_winnower,
        DecisionReply::TriggerTarget(TargetRef::Object(goblin_id)),
    );
    g_winnower = resolve_top(&g_winnower);
    if let Some(opt) = g_winnower.pending_decision() {
        assert!(matches!(opt.frame(), RuleFrame::OptionalEffect(_)));
        g_winnower = reply(
            &g_winnower,
            DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
        );
    }
    assert_eq!(
        object(&g_winnower, 21).zone(),
        ObjectZone::Graveyard(BOB),
        "Gilt-Leaf Winnower positive: 2/1 non-Elf must be destroyed"
    );
    assert_eq!(
        object(&g_winnower, 22).zone(),
        ObjectZone::Battlefield,
        "Gilt-Leaf Winnower negative: 2/2 non-Elf must survive"
    );
    assert_eq!(
        object(&g_winnower, 23).zone(),
        ObjectZone::Battlefield,
        "Gilt-Leaf Winnower negative: 2/1 Elf must survive"
    );

    // --- Live Gameplay Scenario D: Ginger, Queen of Sweets -> live Gingerbrute token ---
    let mut g_ginger = start_game(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(30),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: ginger,
        }],
        &[(ALICE, ManaType::Colourless, 6)],
    );
    g_ginger = advance(
        &g_ginger,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&g_ginger, 30).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Colourless, 6)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    // Resolve Ginger -> ETB monarch trigger fires.
    g_ginger = resolve_top(&g_ginger);
    assert_eq!(
        g_ginger.execution().window().entries().len(),
        1,
        "Ginger ETB must trigger to make Alice the monarch"
    );
    g_ginger = resolve_top(&g_ginger);

    // Advance to next upkeep (Bob's upkeep) -> Ginger creates a live Gingerbrute token!
    for _ in 0..80 {
        let on_bob_upkeep = g_ginger
            .turn()
            .is_some_and(|t| t.position().number >= 2 && t.position().step == Step::Upkeep);
        if on_bob_upkeep && !g_ginger.execution().window().entries().is_empty() {
            break;
        }
        if matches!(
            g_ginger.pending_decision().map(|p| p.frame()),
            Some(RuleFrame::Combat(
                spellwake_engine::combat::CombatDecision::Attackers(_)
            ))
        ) {
            g_ginger = reply(&g_ginger, DecisionReply::DeclareAttackers(vec![]));
        } else {
            g_ginger = pass(&g_ginger);
        }
    }
    assert_eq!(
        g_ginger.execution().window().entries().len(),
        1,
        "Ginger upkeep trigger must fire while Alice is the monarch"
    );
    g_ginger = resolve_top(&g_ginger);

    let gingerbrute_tokens: Vec<_> = g_ginger
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| {
            c.zone() == ObjectZone::Battlefield && c.is_token() && c.controller() == Some(ALICE)
        })
        .collect();
    assert_eq!(
        gingerbrute_tokens.len(),
        1,
        "Ginger, Queen of Sweets must create 1 live Gingerbrute token"
    );
    let gb_id = gingerbrute_tokens[0].id();
    let gb_chars = g_ginger
        .execution()
        .current_characteristics(gb_id)
        .unwrap()
        .unwrap();
    assert!(
        gb_chars
            .current_types
            .contains(&spellwake_engine::program::CardType::Artifact),
        "Gingerbrute token must be an Artifact"
    );
    assert!(
        gb_chars
            .current_types
            .contains(&spellwake_engine::program::CardType::Creature),
        "Gingerbrute token must be a Creature"
    );
    assert!(
        gb_chars
            .current_artifact_subtypes
            .contains(&spellwake_engine::program::ArtifactSubtype::Food),
        "Gingerbrute token must have Food subtype"
    );
    let golem_id = vocab.resolve_label("Golem").expect("Golem in vocab");
    assert!(
        gb_chars.current_creature_subtypes.contains(&golem_id),
        "Gingerbrute token must have Golem creature type"
    );
    assert_eq!(
        gb_chars.power_toughness.as_ref().unwrap().derived.power,
        1.into(),
        "Gingerbrute token must be 1/1 (power)"
    );
    assert_eq!(
        gb_chars.power_toughness.as_ref().unwrap().derived.toughness,
        1.into(),
        "Gingerbrute token must be 1/1 (toughness)"
    );
    assert!(
        gb_chars.has_keyword(spellwake_engine::characteristics::KeywordAbility::Haste),
        "Gingerbrute token must have Haste"
    );
    assert_eq!(
        gb_chars.printed_text.activated.len(),
        2,
        "Gingerbrute token must have both printed activated abilities (haste evasion + Food lifegain)"
    );
}

#[test]
fn stage4c_mega_wave_c2_engine_and_ir_live_gameplay() {
    use spellwake_card_programs::v2_lowering::compile_v2_with_inventory;
    use spellwake_content::Inventory;
    use spellwake_engine::mana::CastMode;
    use spellwake_engine::toolbox::ResolvedPromptDomain;

    let vocab = test_vocab();

    // --- Shared vanilla / helper cards ---
    let grizzly_bears = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let centaur_courser = compile_card(
        &vocab,
        "Centaur Courser",
        "Creature — Centaur Warrior",
        Some("{2}{G}"),
        Some(("3", "3")),
        "",
    );
    let mountain = compile_card(
        &vocab,
        "Mountain",
        "Basic Land — Mountain",
        Some(""),
        None,
        "({T}: Add {R}.)",
    );
    let env_sciences = compile_card(
        &vocab,
        "Environmental Sciences",
        "Sorcery — Lesson",
        Some("{2}"),
        None,
        "Search your library for a basic land card, reveal it, put it into your hand, then shuffle. You gain 2 life.",
    );

    // =========================================================================
    // (a) Drown in the Loch (ZoneOwner::ItsController):
    //     2 cards in Bob's graveyard -> destroys Bob's 2-MV Grizzly Bears and
    //     CANNOT target Bob's 3-MV Centaur Courser.
    // =========================================================================
    let drown = compile_card(
        &vocab,
        "Drown in the Loch",
        "Instant",
        Some("{U}{B}"),
        None,
        "Choose one —\n\
         • Counter target spell with mana value less than or equal to the number of cards in its controller's graveyard.\n\
         • Destroy target creature with mana value less than or equal to the number of cards in its controller's graveyard.",
    );
    let g_drown = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: drown,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: grizzly_bears.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: centaur_courser.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: mountain.clone(),
            },
            SeedCard {
                card: CardId(5),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: mountain.clone(),
            },
        ],
        &[(ALICE, ManaType::Blue, 1), (ALICE, ManaType::Black, 1)],
    );

    let drown_id = object(&g_drown, 1).id();
    let bob_bear_id = object(&g_drown, 2).id();
    let bob_centaur_id = object(&g_drown, 3).id();

    // Negative: Bob has only 2 cards in graveyard -> 3-MV Centaur Courser is an illegal target.
    let illegal_drown = g_drown.advance(GameInput {
        basis: g_drown.basis().clone(),
        actor: ALICE,
        command: GameCommand::CastWithResources {
            spell: drown_id,
            target: None,
            payment: CastingPayment {
                modes: vec![CastMode {
                    mode: 1,
                    target: Some(TargetRef::Object(bob_centaur_id)),
                    targets: Vec::new(),
                }],
                mana: pay_mana(&[(ManaType::Blue, 1), (ManaType::Black, 1)]),
                ..Default::default()
            },
        },
    });
    assert!(
        illegal_drown.is_err(),
        "Drown in the Loch must reject Bob's 3-MV creature when Bob has only 2 cards in graveyard"
    );

    // Positive: Bob's 2-MV Grizzly Bears IS a legal target and is destroyed.
    let g_drown = advance(
        &g_drown,
        ALICE,
        GameCommand::CastWithResources {
            spell: drown_id,
            target: None,
            payment: CastingPayment {
                modes: vec![CastMode {
                    mode: 1,
                    target: Some(TargetRef::Object(bob_bear_id)),
                    targets: Vec::new(),
                }],
                mana: pay_mana(&[(ManaType::Blue, 1), (ManaType::Black, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let g_drown = resolve_top(&g_drown);
    assert_eq!(
        object(&g_drown, 2).zone(),
        ObjectZone::Graveyard(BOB),
        "Drown in the Loch must destroy Bob's 2-MV Grizzly Bears"
    );
    assert_eq!(
        object(&g_drown, 3).zone(),
        ObjectZone::Battlefield,
        "Bob's 3-MV Centaur Courser must remain untouched on the battlefield"
    );

    // =========================================================================
    // (b) Professor of Symbology (PlayerKeywordAction::Learn + OutsideTheGame):
    //     Path 1: Lesson card in OutsideTheGame(ALICE) -> Learn offers Lesson
    //             option -> moves Lesson from OutsideTheGame into Alice's Hand.
    //     Path 2: Empty OutsideTheGame -> Learn omits Lesson option and lets
    //             Alice discard a card to draw a card.
    // =========================================================================
    let prof = compile_card(
        &vocab,
        "Professor of Symbology",
        "Creature — Kor Cleric",
        Some("{1}{W}"),
        Some(("2", "1")),
        "When this creature enters, learn. (You may reveal a Lesson card you own from outside the game and put it into your hand, or discard a card to draw a card.)",
    );

    // Path 1: Lesson in OutsideTheGame(ALICE)
    let g_learn_lesson = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: prof.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::OutsideTheGame,
                program: env_sciences.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: grizzly_bears.clone(),
            },
        ],
        &[
            (ALICE, ManaType::White, 1),
            (ALICE, ManaType::Colourless, 1),
        ],
    );
    assert_eq!(
        object(&g_learn_lesson, 2).zone(),
        ObjectZone::OutsideTheGame(ALICE),
        "Lesson must start in OutsideTheGame(ALICE)"
    );
    let g_learn_lesson = advance(
        &g_learn_lesson,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&g_learn_lesson, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    // Resolve Professor -> ETB learn trigger goes on the stack.
    let g_learn_lesson = resolve_top(&g_learn_lesson);
    assert_eq!(
        g_learn_lesson.execution().window().entries().len(),
        1,
        "Professor of Symbology ETB learn trigger must be on the stack"
    );
    // Resolve ETB trigger -> Learn options prompt.
    let g_learn_lesson = resolve_top(&g_learn_lesson);
    let lesson_option_idx = match g_learn_lesson
        .pending_decision()
        .expect("Learn options prompt")
        .frame()
    {
        RuleFrame::PromptChoice(frame) => match &frame.domain {
            ResolvedPromptDomain::Options { labels, .. } => {
                assert!(
                    labels.iter().any(|l| l.contains("Lesson")),
                    "Learn must offer Lesson option when a Lesson is in OutsideTheGame; got {labels:?}"
                );
                labels
                    .iter()
                    .position(|l| l.contains("Lesson"))
                    .expect("Lesson option index") as u8
            }
            other => panic!("expected Options prompt for Learn, got {other:?}"),
        },
        other => panic!("expected PromptChoice for Learn, got {other:?}"),
    };
    let g_learn_lesson = reply(
        &g_learn_lesson,
        DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![lesson_option_idx])),
    );
    let lesson_obj_id = object(&g_learn_lesson, 2).id();
    let g_learn_lesson = reply(
        &g_learn_lesson,
        DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![lesson_obj_id])),
    );
    assert_eq!(
        object(&g_learn_lesson, 2).zone(),
        ObjectZone::Hand(ALICE),
        "Choosing Lesson in Learn must move Environmental Sciences from OutsideTheGame to Alice's Hand"
    );
    assert_eq!(
        object(&g_learn_lesson, 3).zone(),
        ObjectZone::Hand(ALICE),
        "Existing card in hand must remain untouched when choosing Lesson"
    );

    // Path 2: Empty OutsideTheGame -> rummage (discard a card to draw a card)
    let g_learn_rummage = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: prof,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: grizzly_bears.clone(),
            },
        ],
        &[
            (ALICE, ManaType::White, 1),
            (ALICE, ManaType::Colourless, 1),
        ],
    );
    let lib_before_rummage = g_learn_rummage
        .execution()
        .window()
        .cards()
        .library(ALICE)
        .len();
    let g_learn_rummage = advance(
        &g_learn_rummage,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&g_learn_rummage, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let g_learn_rummage = resolve_top(&g_learn_rummage);
    let g_learn_rummage = resolve_top(&g_learn_rummage);
    let discard_option_idx = match g_learn_rummage
        .pending_decision()
        .expect("Learn rummage options prompt")
        .frame()
    {
        RuleFrame::PromptChoice(frame) => match &frame.domain {
            ResolvedPromptDomain::Options { labels, .. } => {
                assert!(
                    !labels.iter().any(|l| l.contains("Lesson")),
                    "Learn must NOT offer Lesson option when OutsideTheGame is empty; got {labels:?}"
                );
                labels
                    .iter()
                    .position(|l| l.contains("Discard"))
                    .expect("Discard option index") as u8
            }
            other => panic!("expected Options prompt for Learn rummage, got {other:?}"),
        },
        other => panic!("expected PromptChoice for Learn rummage, got {other:?}"),
    };
    let g_learn_rummage = reply(
        &g_learn_rummage,
        DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![discard_option_idx])),
    );
    let discard_bear_id = object(&g_learn_rummage, 2).id();
    let g_learn_rummage = reply(
        &g_learn_rummage,
        DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![discard_bear_id])),
    );
    assert_eq!(
        object(&g_learn_rummage, 2).zone(),
        ObjectZone::Graveyard(ALICE),
        "Learn rummage path must discard the chosen card to Alice's graveyard"
    );
    assert_eq!(
        hand_count(&g_learn_rummage, ALICE),
        1,
        "Learn rummage path must draw 1 replacement card into Alice's hand"
    );
    assert_eq!(
        g_learn_rummage
            .execution()
            .window()
            .cards()
            .library(ALICE)
            .len(),
        lib_before_rummage - 1,
        "Learn rummage path must draw 1 card from Alice's library"
    );

    // =========================================================================
    // (c) Burning Wish (OutsideTheGame wish):
    //     Moves a Sorcery from OutsideTheGame(ALICE) into Alice's Hand and
    //     exiles Burning Wish; CANNOT pick a non-Sorcery from OutsideTheGame.
    // =========================================================================
    let burning_wish = compile_card(
        &vocab,
        "Burning Wish",
        "Sorcery",
        Some("{1}{R}"),
        None,
        "You may reveal a sorcery card you own from outside the game and put it into your hand. Exile Burning Wish.",
    );
    let divination = compile_card(
        &vocab,
        "Divination",
        "Sorcery",
        Some("{2}{U}"),
        None,
        "Draw two cards.",
    );
    let g_wish = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: burning_wish.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::OutsideTheGame,
                program: env_sciences.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::OutsideTheGame,
                program: grizzly_bears.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::OutsideTheGame,
                program: divination,
            },
        ],
        &[(ALICE, ManaType::Red, 1), (ALICE, ManaType::Colourless, 1)],
    );
    let g_wish = advance(
        &g_wish,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&g_wish, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let mut g_wish = resolve_top(&g_wish);
    if matches!(
        g_wish.pending_decision().map(|p| p.frame()),
        Some(RuleFrame::OptionalEffect(_))
    ) {
        g_wish = reply(
            &g_wish,
            DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
        );
    }
    let wish_sorcery_id = object(&g_wish, 2).id();
    let wish_creature_id = object(&g_wish, 3).id();
    let wish_pending = g_wish
        .pending_decision()
        .expect("Burning Wish object choice");
    match wish_pending.frame() {
        RuleFrame::PromptChoice(frame) => match &frame.domain {
            ResolvedPromptDomain::Objects { candidates, .. } => {
                assert!(
                    candidates.contains(&wish_sorcery_id),
                    "Burning Wish candidates must include Sorcery in OutsideTheGame"
                );
                assert!(
                    !candidates.contains(&wish_creature_id),
                    "Burning Wish candidates must NOT include non-Sorcery (Grizzly Bears)"
                );
            }
            other => panic!("expected Objects prompt for Burning Wish, got {other:?}"),
        },
        other => panic!("expected PromptChoice for Burning Wish, got {other:?}"),
    }
    // Negative: attempting to reply with the non-Sorcery creature must be rejected.
    let bad_wish_reply = g_wish.advance(GameInput {
        basis: g_wish.basis().clone(),
        actor: wish_pending.chooser(),
        command: GameCommand::Reply {
            decision: wish_pending.id(),
            choice: DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![wish_creature_id])),
        },
    });
    assert!(
        bad_wish_reply.is_err(),
        "Burning Wish must reject selecting a non-Sorcery from OutsideTheGame"
    );
    // Positive: pick the Sorcery -> moves to Hand, Burning Wish goes to Exile.
    let g_wish = reply(
        &g_wish,
        DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![wish_sorcery_id])),
    );
    assert_eq!(
        object(&g_wish, 2).zone(),
        ObjectZone::Hand(ALICE),
        "Burning Wish must move the chosen Sorcery from OutsideTheGame to Alice's Hand"
    );
    assert_eq!(
        object(&g_wish, 3).zone(),
        ObjectZone::OutsideTheGame(ALICE),
        "Unchosen non-Sorcery must remain OutsideTheGame"
    );
    assert_eq!(
        object(&g_wish, 4).zone(),
        ObjectZone::OutsideTheGame(ALICE),
        "Unchosen second Sorcery must remain OutsideTheGame"
    );
    assert_eq!(
        object(&g_wish, 1).zone(),
        ObjectZone::Exile,
        "Burning Wish must exile itself as part of resolution"
    );

    // Negative Burning Wish: only a non-Sorcery in OutsideTheGame -> nothing fetched, Burning Wish still exiles.
    let g_wish_empty = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: burning_wish,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::OutsideTheGame,
                program: grizzly_bears.clone(),
            },
        ],
        &[(ALICE, ManaType::Red, 1), (ALICE, ManaType::Colourless, 1)],
    );
    let g_wish_empty = advance(
        &g_wish_empty,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&g_wish_empty, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let mut g_wish_empty = resolve_top(&g_wish_empty);
    if matches!(
        g_wish_empty.pending_decision().map(|p| p.frame()),
        Some(RuleFrame::OptionalEffect(_))
    ) {
        g_wish_empty = reply(
            &g_wish_empty,
            DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
        );
    }
    assert_eq!(
        object(&g_wish_empty, 2).zone(),
        ObjectZone::OutsideTheGame(ALICE),
        "Burning Wish must NOT fetch a non-Sorcery when no Sorceries exist OutsideTheGame"
    );
    assert_eq!(
        hand_count(&g_wish_empty, ALICE),
        0,
        "Alice's hand must remain empty when Burning Wish finds no Sorcery"
    );
    assert_eq!(
        object(&g_wish_empty, 1).zone(),
        ObjectZone::Exile,
        "Burning Wish must still exile itself when no Sorcery is found"
    );

    // =========================================================================
    // (d) Countryside Crusher (RepeatLoop trampoline):
    //     Stack Alice's library with [Mountain, Mountain, Grizzly Bears] ->
    //     upkeep trigger reveals & mills BOTH Mountains, puts 2 +1/+1 counters
    //     on Countryside Crusher, and STOPS on Grizzly Bears (leaving Grizzly
    //     Bears on top of library).
    // =========================================================================
    let crusher = compile_card(
        &vocab,
        "Countryside Crusher",
        "Creature — Giant Warrior",
        Some("{1}{R}{R}"),
        Some(("3", "3")),
        "At the beginning of your upkeep, reveal the top card of your library. If it's a land card, put it into your graveyard and repeat this process.\n\
         Whenever a land card is put into your graveyard from anywhere, put a +1/+1 counter on this creature.",
    );
    // LibraryTop inserts at index 0, so seed bottom-most of the 3 first:
    // Grizzly Bears, then Mountain 2, then Mountain 1 -> [Mountain 1, Mountain 2, Grizzly Bears, ...]
    let mut g_crusher = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: crusher,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: grizzly_bears.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: mountain.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: mountain.clone(),
            },
        ],
        &[],
    );
    let m1_id = object(&g_crusher, 2).id();
    let m2_id = object(&g_crusher, 3).id();
    let bear_top_id = object(&g_crusher, 4).id();
    assert_eq!(
        &g_crusher.execution().window().cards().library(ALICE)[..3],
        &[m1_id, m2_id, bear_top_id],
        "Alice's library top must be stacked [Mountain 1, Mountain 2, Grizzly Bears]"
    );

    // Advance from Turn 1 PrecombatMain through Bob's Turn 2 to Alice's Turn 3 Upkeep.
    for _ in 0..120 {
        let on_alice_upkeep = g_crusher.turn().is_some_and(|t| {
            t.position().number >= 3
                && g_crusher.execution().window().active_player() == ALICE
                && t.position().step == Step::Upkeep
        });
        if on_alice_upkeep && !g_crusher.execution().window().entries().is_empty() {
            break;
        }
        if matches!(
            g_crusher.pending_decision().map(|p| p.frame()),
            Some(RuleFrame::Combat(
                spellwake_engine::combat::CombatDecision::Attackers(_)
            ))
        ) {
            g_crusher = reply(&g_crusher, DecisionReply::DeclareAttackers(vec![]));
        } else {
            g_crusher = pass(&g_crusher);
        }
    }
    assert_eq!(
        g_crusher.execution().window().entries().len(),
        1,
        "Countryside Crusher upkeep trigger must be on the stack on Alice's upkeep"
    );
    // Resolve the RepeatLoop upkeep trigger -> mills both Mountains and stops on Grizzly Bears.
    g_crusher = resolve_top(&g_crusher);
    assert_eq!(
        object(&g_crusher, 2).zone(),
        ObjectZone::Graveyard(ALICE),
        "First Mountain must be milled into Alice's graveyard by RepeatLoop"
    );
    assert_eq!(
        object(&g_crusher, 3).zone(),
        ObjectZone::Graveyard(ALICE),
        "Second Mountain must be milled into Alice's graveyard by RepeatLoop"
    );
    assert_eq!(
        object(&g_crusher, 4).zone(),
        ObjectZone::Library(ALICE),
        "Grizzly Bears must remain in Alice's library when RepeatLoop stops"
    );
    assert_eq!(
        g_crusher.execution().window().cards().library(ALICE)[0],
        bear_top_id,
        "Grizzly Bears must remain the top card of Alice's library"
    );
    // Simultaneous land-to-graveyard triggers require CR 603.3b ordering before stacking.
    while let Some(RuleFrame::Triggers(order)) =
        g_crusher.pending_decision().map(|p| p.frame().clone())
    {
        g_crusher = reply(
            &g_crusher,
            DecisionReply::OrderTriggers(order.instances().to_vec()),
        );
    }
    // Two land-to-graveyard triggers should now be on the stack; resolve both.
    assert_eq!(
        g_crusher.execution().window().entries().len(),
        2,
        "Milling 2 Mountains must queue 2 land-to-graveyard +1/+1 counter triggers"
    );
    g_crusher = resolve_top(&g_crusher);
    g_crusher = resolve_top(&g_crusher);
    assert_eq!(
        g_crusher.execution().counters_of_kind(
            object(&g_crusher, 1).id(),
            spellwake_engine::effects::CounterKind::PlusOne
        ),
        2.into(),
        "Countryside Crusher must have 2 +1/+1 counters after milling 2 Mountains"
    );
    let crusher_chars = g_crusher
        .execution()
        .current_characteristics(object(&g_crusher, 1).id())
        .unwrap()
        .unwrap();
    assert_eq!(
        crusher_chars
            .power_toughness
            .as_ref()
            .unwrap()
            .derived
            .power,
        5.into(),
        "Countryside Crusher must be 5/5 (power)"
    );
    assert_eq!(
        crusher_chars
            .power_toughness
            .as_ref()
            .unwrap()
            .derived
            .toughness,
        5.into(),
        "Countryside Crusher must be 5/5 (toughness)"
    );

    // =========================================================================
    // (e) Compile + validate checks for Mega-Wave C2 cards:
    //     Sowing Salt, Monastery Siege, Patron of the Nezumi,
    //     Nissa, Steward of Elements (loyalty_is_x),
    //     Arlinn Kord // Arlinn, Embraced by the Moon (DFC back without loyalty),
    //     Tamiyo, Compleated Sage ({G/U/P}), and White Ward.
    // =========================================================================
    let _sowing_salt = compile_card(
        &vocab,
        "Sowing Salt",
        "Sorcery",
        Some("{2}{R}{R}"),
        None,
        "Exile target nonbasic land. Search its controller's graveyard, hand, and library for all cards with the same name as that land and exile them. Then that player shuffles.",
    );
    // Khans/Dragons Sieges (EntryTap::ChooseKhansOrDragons):
    let _palace_siege = compile_card(
        &vocab,
        "Palace Siege",
        "Enchantment",
        Some("{3}{B}{B}"),
        None,
        "As this enchantment enters, choose Khans or Dragons.\n\
         • Khans — At the beginning of your upkeep, return target creature card from your graveyard to your hand.\n\
         • Dragons — At the beginning of your upkeep, each opponent loses 2 life and you gain 2 life.",
    );
    let _outpost_siege = compile_card(
        &vocab,
        "Outpost Siege",
        "Enchantment",
        Some("{3}{R}"),
        None,
        "As this enchantment enters, choose Khans or Dragons.\n\
         • Khans — At the beginning of your upkeep, exile the top card of your library. Until end of turn, you may play that card.\n\
         • Dragons — Whenever a creature you control leaves the battlefield, this enchantment deals 1 damage to any target.",
    );
    let _citadel_siege = compile_card(
        &vocab,
        "Citadel Siege",
        "Enchantment",
        Some("{2}{W}{W}"),
        None,
        "As this enchantment enters, choose Khans or Dragons.\n\
         • Khans — At the beginning of combat on your turn, put two +1/+1 counters on target creature you control.\n\
         • Dragons — At the beginning of combat on each opponent's turn, tap target creature that player controls.",
    );
    let _frontier_siege = compile_card(
        &vocab,
        "Frontier Siege",
        "Enchantment",
        Some("{3}{G}"),
        None,
        "As this enchantment enters, choose Khans or Dragons.\n\
         • Khans — At the beginning of each of your main phases, add {G}{G}.\n\
         • Dragons — Whenever a creature you control with flying enters, you may have it fight target creature you don't control.",
    );
    let _monastery_siege = compile_card(
        &vocab,
        "Monastery Siege",
        "Enchantment",
        Some("{2}{U}"),
        None,
        "As this enchantment enters, choose Khans or Dragons.\n\
         • Khans — At the beginning of your draw step, draw an additional card, then discard a card.\n\
         • Dragons — Spells your opponents cast that target you or a permanent you control cost {2} more to cast.",
    );
    let _patron_of_the_nezumi = compile_card(
        &vocab,
        "Patron of the Nezumi",
        "Legendary Creature — Spirit",
        Some("{5}{B}{B}"),
        Some(("6", "6")),
        "Rat offering (You may cast this spell any time you could cast an instant by sacrificing a Rat and paying the difference in mana costs between this and the sacrificed Rat. Mana cost includes color.)\n\
         Whenever a permanent is put into an opponent's graveyard, that player loses 1 life.",
    );
    let _white_ward = compile_card(
        &vocab,
        "White Ward",
        "Enchantment — Aura",
        Some("{W}"),
        None,
        "Enchant creature\nEnchanted creature has protection from white. This effect doesn't remove this Aura.",
    );

    // Nissa, Steward of Elements (loyalty_is_x: true)
    let nissa_card = InventoryCard {
        scryfall_id: "00000000-0000-0000-0000-00000000c201".to_string(),
        oracle_id: Some("00000000-0000-0000-0000-00000000c201".to_string()),
        name: "Nissa, Steward of Elements".to_string(),
        layout: "normal".to_string(),
        faces: vec![CatalogFace {
            name: "Nissa, Steward of Elements".to_string(),
            type_line: Some("Legendary Planeswalker — Nissa".to_string()),
            oracle_text: Some(
                "+2: Scry 2.\n\
                 0: Look at the top card of your library. If it's a land card or a creature card with mana value less than or equal to the number of loyalty counters on Nissa, you may put that card onto the battlefield.\n\
                 −6: Untap up to two target lands you control. They become 5/5 Elemental creatures with flying and haste until end of turn. They're still lands."
                    .to_string(),
            ),
            mana_cost: Some("{X}{G}{U}".to_string()),
            power: None,
            toughness: None,
        }],
        legalities: BTreeMap::new(),
        eligible_formats: Vec::new(),
        required_by_base_formats: true,
        program_evidence: "v2-gameplay-test",
    };
    let nissa_inv = Inventory::single_custom(
        nissa_card,
        vec![Some("X".to_string())],
        vec![None],
        None,
        vec!["G".to_string(), "U".to_string()],
    );
    let nissa_prog = compile_v2_with_inventory(&nissa_inv.cards[0], Some(&nissa_inv), &vocab, true)
        .expect("Nissa, Steward of Elements (loyalty_is_x) must compile cleanly");
    nissa_prog
        .validate(&vocab)
        .expect("Nissa, Steward of Elements must validate");
    assert!(
        nissa_prog.loyalty_is_x,
        "Nissa, Steward of Elements must set loyalty_is_x = true"
    );
    assert!(
        nissa_prog.printed_loyalty.is_none(),
        "Nissa, Steward of Elements must have printed_loyalty = None"
    );

    // Arlinn Kord // Arlinn, Embraced by the Moon (DFC back without loyalty)
    let arlinn_card = InventoryCard {
        scryfall_id: "00000000-0000-0000-0000-00000000c202".to_string(),
        oracle_id: Some("00000000-0000-0000-0000-00000000c202".to_string()),
        name: "Arlinn Kord // Arlinn, Embraced by the Moon".to_string(),
        layout: "transform".to_string(),
        faces: vec![
            CatalogFace {
                name: "Arlinn Kord".to_string(),
                type_line: Some("Legendary Planeswalker — Arlinn".to_string()),
                oracle_text: Some(
                    "+1: Until end of turn, up to one target creature gets +2/+2 and gains vigilance and haste.\n\
                     0: Create a 2/2 green Wolf creature token. Transform Arlinn Kord."
                        .to_string(),
                ),
                mana_cost: Some("{2}{R}{G}".to_string()),
                power: None,
                toughness: None,
            },
            CatalogFace {
                name: "Arlinn, Embraced by the Moon".to_string(),
                type_line: Some("Legendary Planeswalker — Arlinn".to_string()),
                oracle_text: Some(
                    "+1: Creatures you control get +1/+1 and gain trample until end of turn.\n\
                     −1: Arlinn deals 3 damage to any target. Transform Arlinn.\n\
                     −6: You get an emblem with \"Creatures you control have haste and '{T}: This creature deals damage equal to its power to any target.'\""
                        .to_string(),
                ),
                mana_cost: Some(String::new()),
                power: None,
                toughness: None,
            },
        ],
        legalities: BTreeMap::new(),
        eligible_formats: Vec::new(),
        required_by_base_formats: true,
        program_evidence: "v2-gameplay-test",
    };
    let arlinn_inv = Inventory::single_custom(
        arlinn_card,
        vec![Some("3".to_string()), None],
        vec![None, None],
        Some(vec!["G".to_string(), "R".to_string()]),
        vec!["G".to_string(), "R".to_string()],
    );
    let arlinn_prog =
        compile_v2_with_inventory(&arlinn_inv.cards[0], Some(&arlinn_inv), &vocab, true)
            .expect("Arlinn Kord // Arlinn, Embraced by the Moon must compile cleanly");
    arlinn_prog
        .validate(&vocab)
        .expect("Arlinn Kord // Arlinn, Embraced by the Moon must validate");
    assert_eq!(
        arlinn_prog.printed_loyalty,
        Some(3.into()),
        "Arlinn Kord front face must have printed loyalty 3"
    );

    // Tamiyo, Compleated Sage ({G/U/P})
    let tamiyo_card = InventoryCard {
        scryfall_id: "00000000-0000-0000-0000-00000000c203".to_string(),
        oracle_id: Some("00000000-0000-0000-0000-00000000c203".to_string()),
        name: "Tamiyo, Compleated Sage".to_string(),
        layout: "normal".to_string(),
        faces: vec![CatalogFace {
            name: "Tamiyo, Compleated Sage".to_string(),
            type_line: Some("Legendary Planeswalker — Tamiyo".to_string()),
            oracle_text: Some(
                "Compleated ({G/U/P} can be paid with {G}, {U}, or 2 life. If life was paid, this planeswalker enters with two fewer loyalty counters.)\n\
                 +1: Tap up to one target artifact or creature. It doesn't untap during its controller's next untap step.\n\
                 −X: Exile target nonland permanent card with mana value X from your graveyard. Create a token that's a copy of that card.\n\
                 −7: Create Tamiyo's Notebook, a legendary colorless Book artifact token with \"Spells you cast cost {2} less to cast\" and \"{T}: Draw a card.\""
                    .to_string(),
            ),
            mana_cost: Some("{2}{G}{G/U/P}{U}".to_string()),
            power: None,
            toughness: None,
        }],
        legalities: BTreeMap::new(),
        eligible_formats: Vec::new(),
        required_by_base_formats: true,
        program_evidence: "v2-gameplay-test",
    };
    let tamiyo_inv = Inventory::single_custom(
        tamiyo_card,
        vec![Some("5".to_string())],
        vec![None],
        None,
        vec!["G".to_string(), "U".to_string()],
    );
    // {G/U/P} hybrid-Phyrexian mana cost compiles and validates cleanly:
    let hybrid_phyrexian_probe = compile_card(
        &vocab,
        "Simic Phyrexian Probe",
        "Sorcery",
        Some("{2}{G}{G/U/P}{U}"),
        None,
        "Draw a card.",
    );
    assert!(
        hybrid_phyrexian_probe
            .hybrid_symbols
            .iter()
            .any(|h| matches!(
                h.alternative,
                spellwake_engine::mana::HybridAlternative::ManaOrTwoLife(_)
            )),
        "{{G/U/P}} must lower to HybridAlternative::ManaOrTwoLife"
    );
    // Full Tamiyo, Compleated Sage now compiles cleanly with {G/U/P} hybrid Phyrexian mana + engine-enforced `compleated`:
    let tamiyo_prog =
        compile_v2_with_inventory(&tamiyo_inv.cards[0], Some(&tamiyo_inv), &vocab, true)
            .expect("Tamiyo, Compleated Sage must compile cleanly with Compleated + {G/U/P}");
    assert!(
        tamiyo_prog.compleated,
        "Tamiyo, Compleated Sage must lower Compleated onto program.compleated"
    );
    assert_eq!(
        tamiyo_prog.printed_loyalty,
        Some(spellwake_contracts::RulesInteger::from(5))
    );
}

#[test]
fn wave23_x_cant_be_zero_cumulative_upkeep_and_phantom_target_lowering() {
    let vocab = CreatureTypeVocabulary::new(
        "test-wave23".to_string(),
        [0u8; 32],
        [
            "Beast",
            "Bird",
            "Cleric",
            "Elemental",
            "Giant",
            "Human",
            "Hydra",
            "Wall",
        ]
        .into_iter()
        .map(str::to_string)
        .collect(),
    )
    .expect("valid vocab");

    // 1. Activated X can't be 0 (top-level & uniform modal):
    let lair = compile_card(
        &vocab,
        "Lair of the Hydra",
        "Land",
        None,
        None,
        "If you control two or more other lands, this land enters tapped.
         {T}: Add {G}.
         {X}{G}: Until end of turn, this land becomes an X/X green Hydra creature. It's still a land. X can't be 0.",
    );
    assert!(
        lair.activated.iter().any(|a| {
            lair.activation_tables
                .restrictions
                .get(&a.id)
                .is_some_and(|r| {
                    matches!(
                        r,
                        spellwake_engine::activated::ActivationRestriction::XNonZero
                    )
                })
        }),
        "Lair of the Hydra must wire ActivationRestriction::XNonZero"
    );

    let marath = compile_card(
        &vocab,
        "Marath, Will of the Wild",
        "Legendary Creature — Elemental Beast",
        Some("{R}{G}{W}"),
        Some(("0", "0")),
        "Marath enters with a number of +1/+1 counters on it equal to the amount of mana spent to cast it.
         {X}, Remove X +1/+1 counters from Marath: Choose one —
         • Put X +1/+1 counters on target creature. X can't be 0.
         • Marath deals X damage to any target. X can't be 0.
         • Create an X/X green Elemental creature token. X can't be 0.",
    );
    assert!(
        marath.activated.iter().any(|a| {
            marath
                .activation_tables
                .restrictions
                .get(&a.id)
                .is_some_and(|r| {
                    matches!(
                        r,
                        spellwake_engine::activated::ActivationRestriction::XNonZero
                    )
                })
        }),
        "Marath, Will of the Wild must extract uniform modal XCantBeZero into ActivationRestriction::XNonZero"
    );

    // 2. Spell X can't be 0:
    let mind_grind = compile_card(
        &vocab,
        "Mind Grind",
        "Sorcery",
        Some("{X}{U}{B}"),
        None,
        "Each opponent reveals cards from the top of their library until they reveal X land cards, then puts all cards revealed this way into their graveyard. X can't be 0.",
    );
    assert_eq!(
        mind_grind.cast_timing,
        Some(spellwake_engine::program::CastTimingRestriction::XNonZero),
        "Mind Grind must wire CastTimingRestriction::XNonZero"
    );

    // 3. Hybrid cumulative upkeep lowers via RepeatLoop; snow {S} cumulative upkeep still fails closed:
    let owl_keeper = compile_card(
        &vocab,
        "Jötun Owl Keeper",
        "Creature — Giant",
        Some("{2}{W}"),
        Some(("3", "3")),
        "Cumulative upkeep {W} or {U}
         When this creature dies, create a 1/1 white Bird creature token with flying for each age counter on it.",
    );
    assert!(
        owl_keeper.triggered.iter().any(|t| {
            t.body
                .instructions
                .iter()
                .any(|ins| matches!(ins, spellwake_engine::program::Instruction::RepeatLoop(_)))
        }),
        "Jötun Owl Keeper must lower hybrid cumulative upkeep via RepeatLoop"
    );

    // 4. Phantom-target fixes (Avatar's Wrath, Glyph of Doom, Soldevi Heretic):
    let avatars_wrath = compile_card(
        &vocab,
        "Avatar's Wrath",
        "Sorcery",
        Some("{2}{W}{W}"),
        None,
        "Choose up to one target creature, then airbend all other creatures. (Exile them. While each one is exiled, its owner may cast it for {2} rather than its mana cost.)
         Until your next turn, your opponents can't cast spells from anywhere other than their hands.
         Exile Avatar's Wrath.",
    );
    assert!(matches!(
        avatars_wrath.kind,
        spellwake_engine::program::ProgramKind::Spell(_)
    ));

    let glyph = compile_card(
        &vocab,
        "Glyph of Doom",
        "Instant",
        Some("{B}"),
        None,
        "Choose target Wall creature. At this turn's next end of combat, destroy all creatures that were blocked by that creature this turn.",
    );
    assert!(matches!(
        glyph.kind,
        spellwake_engine::program::ProgramKind::Spell(_)
    ));

    let heretic = compile_card(
        &vocab,
        "Soldevi Heretic",
        "Creature — Human Cleric",
        Some("{1}{U}"),
        Some(("2", "2")),
        "{W}, {T}: Prevent the next 2 damage that would be dealt to target creature this turn. Target opponent may draw a card.",
    );
    assert_eq!(heretic.activated.len(), 1);
    if let spellwake_engine::program::BodyTarget::MultiTarget(spec) =
        &heretic.activated[0].body.target
    {
        assert_eq!(
            spec.slots.len(),
            2,
            "Soldevi Heretic must have exactly 2 target slots (creature + opponent), no duplicate phantom slot"
        );
    } else {
        panic!("Soldevi Heretic activated ability must use MultiTarget");
    }
}

#[test]
fn wave24_mana_rule_and_multi_target_lowering() {
    let vocab = test_vocab();

    // 1. Sunken Citadel: SourceChosenColor mana yield with land-ability spending restriction.
    let sunken_citadel = compile_card(
        &vocab,
        "Sunken Citadel",
        "Land — Cave",
        None,
        None,
        "This land enters tapped. As it enters, choose a color.
{T}: Add one mana of the chosen color.
{T}: Add two mana of the chosen color. Spend this mana only to activate abilities of land sources.",
    );
    assert_eq!(sunken_citadel.mana.len(), 1);
    assert_eq!(sunken_citadel.activated.len(), 1);
    assert!(
        sunken_citadel.activated[0]
            .body
            .instructions
            .iter()
            .any(|ins| matches!(
                ins,
                spellwake_engine::program::Instruction::MutatePlayer(spec)
                    if matches!(
                        spec.op,
                        spellwake_engine::toolbox::PlayerMutation::AddMana(
                            spellwake_engine::program::EffectManaYield::SourceChosenColor {
                                restriction: Some(_),
                                ..
                            }
                        )
                    )
            )),
        "Sunken Citadel second ability must carry SourceChosenColor with a land-ability restriction"
    );

    // 2. Klauth & Leyline Immersion: plain `any_spell` -> ManaRestriction::CastSpell, plus ColorCombination for 5-mana any-combination.
    let klauth = compile_card(
        &vocab,
        "Klauth, Unrivaled Ancient",
        "Legendary Creature — Dragon",
        Some("{5}{R}{G}"),
        Some(("4", "4")),
        "Flying, haste
Whenever Klauth attacks, add X mana in any combination of colors, where X is the total power of attacking creatures. Spend this mana only to cast spells. Until end of turn, you don't lose this mana as steps and phases end.",
    );
    assert_eq!(klauth.triggered.len(), 1);

    let leyline_immersion = compile_card(
        &vocab,
        "Leyline Immersion",
        "Enchantment — Aura",
        Some("{3}{G}"),
        None,
        "Enchant legendary creature
Enchanted creature has ward {2} and \"{T}: Add five mana in any combination of colors. Spend this mana only to cast spells.\"",
    );
    assert!(leyline_immersion.continuous.is_some());

    // 3. Thieving Varmint: `owner: NotYou` lowers via existing SpellCastMode::NotOwned.
    let thieving_varmint = compile_card(
        &vocab,
        "Thieving Varmint",
        "Creature — Rogue",
        Some("{1}{B}"),
        Some(("2", "1")),
        "Deathtouch, lifelink
{T}, Pay 1 life: Add two mana of any one color. Spend this mana only to cast spells you don't own.",
    );
    assert_eq!(thieving_varmint.mana.len(), 1);
    assert_eq!(thieving_varmint.activated.len(), 0);

    // 4. Compel Brutality: two-target planeswalker loyalty damage mode.
    let compel_brutality = compile_card(
        &vocab,
        "Compel Brutality",
        "Instant",
        Some("{1}{R}"),
        None,
        "Choose one —
• Target creature you control deals damage equal to its power to target creature or planeswalker an opponent controls.
• Target planeswalker you control deals damage equal to its loyalty to target creature or planeswalker an opponent controls.",
    );
    assert!(
        matches!(compel_brutality.kind, spellwake_engine::program::ProgramKind::Spell(ref s) if s.modes.is_some())
    );

    // 5. Shower of Coals: Threshold conditional damage sharing AnnouncedTargets.
    let shower_of_coals = compile_card(
        &vocab,
        "Shower of Coals",
        "Sorcery",
        Some("{3}{R}{R}"),
        None,
        "Shower of Coals deals 2 damage to each of up to three targets.
Threshold — Shower of Coals deals 4 damage to each of those permanents and/or players instead if there are seven or more cards in your graveyard.",
    );
    assert!(matches!(
        shower_of_coals.kind,
        spellwake_engine::program::ProgramKind::Spell(_)
    ));
}

#[test]
fn wave25_granted_extras_and_per_player_casting_restrictions() {
    let vocab = test_vocab();

    // 1. Granted activated abilities carrying hybrid symbols, snow mana, and unattach-grantor extra costs.
    let scourge = compile_card(
        &vocab,
        "Scourge of the Nobilis",
        "Enchantment — Aura",
        Some("{2}{R/W}"),
        None,
        "Enchant creature\nAs long as enchanted creature is red, it gets +1/+1 and has \"{R/W}: This creature gets +1/+0 until end of turn.\"\nAs long as enchanted creature is white, it gets +1/+1 and has lifelink.",
    );
    assert!(scourge.continuous.is_some());

    let rime_transfusion = compile_card(
        &vocab,
        "Rime Transfusion",
        "Snow Enchantment — Aura",
        Some("{1}{B}"),
        None,
        "Enchant creature\nEnchanted creature gets +2/+1 and has \"{S}: This creature can't be blocked this turn except by snow creatures.\"",
    );
    assert!(rime_transfusion.continuous.is_some());

    let blinding_powder = compile_card(
        &vocab,
        "Blinding Powder",
        "Artifact — Equipment",
        Some("{1}"),
        None,
        "Equipped creature has \"Unattach Blinding Powder: Prevent all combat damage that would be dealt to this creature this turn.\"\nEquip {2}",
    );
    assert!(blinding_powder.continuous.is_some());

    let heartseeker = compile_card(
        &vocab,
        "Heartseeker",
        "Artifact — Equipment",
        Some("{4}"),
        None,
        "Equipped creature gets +2/+1 and has \"{T}, Unattach Heartseeker: Destroy target creature.\"\nEquip {5}",
    );
    assert!(heartseeker.continuous.is_some());

    // 2. Per-player ProhibitCasting & CantPlayLands conditions + Anya life threshold.
    let deafening_silence = compile_card(
        &vocab,
        "Deafening Silence",
        "Enchantment",
        Some("{W}"),
        None,
        "Each player can't cast more than one noncreature spell each turn.",
    );
    assert!(matches!(
        deafening_silence.continuous,
        Some(
            spellwake_engine::characteristics::StaticContinuousAbility::Restriction {
                rule: spellwake_engine::characteristics::StaticRestriction::ProhibitCasting {
                    player_condition: Some(_),
                    ..
                },
                ..
            }
        )
    ));

    let ethersworn_canonist = compile_card(
        &vocab,
        "Ethersworn Canonist",
        "Artifact Creature — Human Cleric",
        Some("{1}{W}"),
        Some(("2", "2")),
        "Each player who has cast a nonartifact spell this turn can't cast additional nonartifact spells.",
    );
    assert!(ethersworn_canonist.continuous.is_some());

    let ward_of_bones = compile_card(
        &vocab,
        "Ward of Bones",
        "Artifact",
        Some("{6}"),
        None,
        "Each opponent who controls more creatures than you can't cast creature spells. The same is true for artifacts and enchantments.\nEach opponent who controls more lands than you can't play lands.",
    );
    assert!(ward_of_bones.continuous.is_some());

    let anya = compile_card(
        &vocab,
        "Anya, Merciless Angel",
        "Legendary Creature — Angel",
        Some("{3}{R}{W}"),
        Some(("4", "4")),
        "Flying\nAnya gets +3/+3 for each opponent whose life total is less than half their starting life total.\nAs long as an opponent's life total is less than half their starting life total, Anya has indestructible.",
    );
    assert!(anya.continuous.is_some());
}

#[test]
fn wave26_reserved_bindings_and_lowering_regressions() {
    let vocab = test_vocab();

    let zaffai = compile_card(
        &vocab,
        "Zaffai, Thunder Conductor",
        "Legendary Creature — Human Shaman",
        Some("{2}{U}{R}"),
        Some(("1", "4")),
        "Magecraft — Whenever you cast or copy an instant or sorcery spell, scry 1. If that spell's mana value is 5 or greater, create a 4/4 blue and red Elemental creature token. If that spell's mana value is 10 or greater, Zaffai deals 10 damage to an opponent chosen at random.",
    );
    assert_eq!(zaffai.triggered.len(), 1);

    let withdraw = compile_card(
        &vocab,
        "Withdraw",
        "Instant",
        Some("{U}{U}"),
        None,
        "Return target creature to its owner's hand. Then return another target creature to its owner's hand unless its controller pays {1}.",
    );
    assert!(matches!(
        &withdraw.kind,
        spellwake_engine::program::ProgramKind::Spell(body)
            if matches!(body.body.target, spellwake_engine::program::BodyTarget::MultiTarget(_))
    ));

    let eliminate = compile_card(
        &vocab,
        "Eliminate the Impossible",
        "Instant",
        Some("{1}{U}"),
        None,
        "Investigate. Creatures your opponents control get -2/-0 until end of turn. If any of them are suspected, they're no longer suspected.",
    );
    assert!(matches!(
        eliminate.kind,
        spellwake_engine::program::ProgramKind::Spell(_)
    ));

    let might = compile_card(
        &vocab,
        "Might Makes Right",
        "Enchantment",
        Some("{5}{R}"),
        None,
        "At the beginning of combat on your turn, if you control each creature on the battlefield with the greatest power, gain control of target creature an opponent controls until end of turn. Untap that creature. It gains haste until end of turn.",
    );
    assert_eq!(might.triggered.len(), 1);

    let aurelias_fury = compile_card(
        &vocab,
        "Aurelia's Fury",
        "Instant",
        Some("{X}{R}{W}"),
        None,
        "Aurelia's Fury deals X damage divided as you choose among any number of targets. Tap each creature dealt damage this way. Players dealt damage this way can't cast noncreature spells this turn.",
    );
    assert!(matches!(
        aurelias_fury.kind,
        spellwake_engine::program::ProgramKind::Spell(_)
    ));

    let mirkwood = compile_card(
        &vocab,
        "Mirkwood Trapper",
        "Creature — Elf Scout",
        Some("{2}{G}"),
        Some(("2", "3")),
        "Whenever a player attacks you, target attacking creature gets -2/-0 until end of turn.
Whenever a player attacks, if they aren't attacking you, that player chooses an attacking creature. It gets +2/+0 until end of turn.",
    );
    assert_eq!(mirkwood.triggered.len(), 2);
}

#[test]
fn wave27_damage_source_choice_and_turn_damage_history_compile() {
    let vocab = test_vocab();

    let cop_artifacts = compile_card(
        &vocab,
        "Circle of Protection: Artifacts",
        "Enchantment",
        Some("{1}{W}"),
        None,
        "{2}: The next time an artifact source of your choice would deal damage to you this turn, prevent that damage.",
    );
    assert_eq!(cop_artifacts.activated.len(), 1);

    let cop_shadow = compile_card(
        &vocab,
        "Circle of Protection: Shadow",
        "Enchantment",
        Some("{1}{W}"),
        None,
        "{1}: The next time a creature of your choice with shadow would deal damage to you this turn, prevent that damage.",
    );
    assert_eq!(cop_shadow.activated.len(), 1);

    let rune_lands = compile_card(
        &vocab,
        "Rune of Protection: Lands",
        "Enchantment",
        Some("{1}{W}"),
        None,
        "{W}: The next time a land source of your choice would deal damage to you this turn, prevent that damage.
Cycling {2}",
    );
    assert!(!rune_lands.activated.is_empty());

    let wicked_akuba = compile_card(
        &vocab,
        "Wicked Akuba",
        "Creature — Spirit",
        Some("{B}{B}"),
        Some(("2", "2")),
        "{B}: Target player dealt damage by this creature this turn loses 1 life.",
    );
    assert_eq!(wicked_akuba.activated.len(), 1);

    let blitzball = compile_card(
        &vocab,
        "Blitzball",
        "Artifact",
        Some("{3}"),
        None,
        "{T}: Add one mana of any color.
{T}, Sacrifice this artifact: Draw two cards. Activate only if an opponent was dealt combat damage by a creature you control this turn.",
    );
    assert!(!blitzball.activated.is_empty());

    let aegar = compile_card(
        &vocab,
        "Aegar, the Freezing Flame",
        "Legendary Creature — Giant Wizard",
        Some("{1}{U}{R}"),
        Some(("3", "3")),
        "Whenever a creature or planeswalker an opponent controls is dealt excess damage, if a Giant, Wizard, or spell you controlled dealt damage to it this turn, draw a card.",
    );
    assert_eq!(aegar.triggered.len(), 1);

    let thirsting_axe = compile_card(
        &vocab,
        "Thirsting Axe",
        "Artifact — Equipment",
        Some("{3}"),
        None,
        "Equipped creature gets +4/+0.
At the beginning of your end step, if equipped creature didn't deal combat damage to a creature this turn, sacrifice it.
Equip {2}",
    );
    assert_eq!(thirsting_axe.triggered.len(), 1);

    let zombie_damage_dies = compile_card(
        &vocab,
        "Zombie Damage Watcher",
        "Creature — Zombie",
        Some("{2}{B}"),
        Some(("2", "2")),
        "Whenever another creature dealt damage this turn by a Zombie you controlled dies, draw a card.",
    );
    assert_eq!(zombie_damage_dies.triggered.len(), 1);
}

#[test]
fn wave28_turn_history_graveyard_order_and_primality_lowering() {
    let vocab = CreatureTypeVocabulary::new(
        "test".to_string(),
        [0u8; 32],
        [
            "Elf", "Fractal", "Goblin", "Horror", "Human", "Snake", "Spirit", "Wizard", "Zombie",
        ]
        .into_iter()
        .map(str::to_string)
        .collect(),
    )
    .expect("test vocabulary");

    let time_to_reflect = compile_card(
        &vocab,
        "Time to Reflect",
        "Instant",
        Some("{W}"),
        None,
        "Exile target creature that blocked or was blocked by a Zombie this turn.",
    );
    assert!(matches!(
        time_to_reflect.kind,
        spellwake_engine::program::ProgramKind::Spell(_)
    ));

    let you_cannot_pass = compile_card(
        &vocab,
        "You Cannot Pass!",
        "Instant",
        Some("{W}"),
        None,
        "Destroy target creature that blocked or was blocked by a legendary creature this turn.",
    );
    assert!(matches!(
        you_cannot_pass.kind,
        spellwake_engine::program::ProgramKind::Spell(_)
    ));

    let ashen_ghoul = compile_card(
        &vocab,
        "Ashen Ghoul",
        "Creature — Zombie",
        Some("{3}{B}"),
        Some(("3", "1")),
        "Haste\n{B}: Return this card from your graveyard to the battlefield. Activate only during your upkeep and only if three or more creature cards are above this card.",
    );
    assert_eq!(ashen_ghoul.activated.len(), 1);

    let death_spark = compile_card(
        &vocab,
        "Death Spark",
        "Instant",
        Some("{R}"),
        None,
        "Death Spark deals 1 damage to any target.\nAt the beginning of your upkeep, if this card is in your graveyard with a creature card directly above it, you may pay {1}. If you do, return this card to your hand.",
    );
    assert_eq!(death_spark.triggered.len(), 1);

    let krovikan_horror = compile_card(
        &vocab,
        "Krovikan Horror",
        "Creature — Horror Spirit",
        Some("{3}{B}"),
        Some(("2", "2")),
        "At the beginning of the end step, if this card is in your graveyard with a creature card directly above it, you may return this card to your hand.\n{1}, Sacrifice a creature: This creature deals 1 damage to any target.",
    );
    assert_eq!(krovikan_horror.triggered.len(), 1);

    let nether_shadow = compile_card(
        &vocab,
        "Nether Shadow",
        "Creature — Spirit",
        Some("{B}{B}"),
        Some(("1", "1")),
        "Haste\nAt the beginning of your upkeep, if this card is in your graveyard with three or more creature cards above it, you may put this card onto the battlefield.",
    );
    assert_eq!(nether_shadow.triggered.len(), 1);

    let grisly_sigil = compile_card(
        &vocab,
        "Grisly Sigil",
        "Sorcery",
        Some("{B}"),
        None,
        "Casualty 1\nChoose target creature or planeswalker. If it was dealt noncombat damage this turn, Grisly Sigil deals 3 damage to it and you gain 3 life. Otherwise, Grisly Sigil deals 1 damage to it and you gain 1 life.",
    );
    assert!(matches!(
        grisly_sigil.kind,
        spellwake_engine::program::ProgramKind::Spell(_)
    ));

    let fractal_tender = compile_card(
        &vocab,
        "Fractal Tender",
        "Creature — Elf Wizard",
        Some("{2}{G}{U}"),
        Some(("2", "2")),
        "Ward {2}\nAt the beginning of each end step, if you put a counter on this creature this turn, create a 0/0 green and blue Fractal creature token and put three +1/+1 counters on it.",
    );
    assert_eq!(fractal_tender.triggered.len(), 2);

    let inferno_trap = compile_card(
        &vocab,
        "Inferno Trap",
        "Instant — Trap",
        Some("{3}{R}"),
        None,
        "If you've been dealt damage by two or more creatures this turn, you may pay {R} rather than pay this spell's mana cost.\nInferno Trap deals 4 damage to target creature.",
    );
    assert!(matches!(
        inferno_trap.kind,
        spellwake_engine::program::ProgramKind::Spell(_)
    ));

    let approach = compile_card(
        &vocab,
        "Approach of the Second Sun",
        "Sorcery",
        Some("{6}{W}"),
        None,
        "If this spell was cast from your hand and you've cast another spell named Approach of the Second Sun this game, you win the game. Otherwise, put Approach of the Second Sun into its owner's library seventh from the top and you gain 7 life.",
    );
    assert!(matches!(
        approach.kind,
        spellwake_engine::program::ProgramKind::Spell(_)
    ));

    let zimone = compile_card(
        &vocab,
        "Zimone, All-Questioning",
        "Legendary Creature — Human Wizard",
        Some("{1}{G}{U}"),
        Some(("1", "1")),
        "At the beginning of your end step, if a land entered the battlefield under your control this turn and you control a prime number of lands, create Primo, the Indivisible, a legendary 0/0 green and blue Fractal creature token, then put that many +1/+1 counters on it.",
    );
    assert_eq!(zimone.triggered.len(), 1);
}

#[test]
fn wave29_combat_declaration_tax_cards_compile_and_enforce() {
    let vocab = CreatureTypeVocabulary::new(
        "wave29-test".into(),
        [0u8; 32],
        [
            "Cleric",
            "Construct",
            "Horse",
            "Human",
            "Myr",
            "Ogre",
            "Phyrexian",
            "Warrior",
        ]
        .into_iter()
        .map(String::from)
        .collect(),
    )
    .expect("vocab");

    let behemoth = compile_card(
        &vocab,
        "Qal Sisma Behemoth",
        "Creature — Ogre Warrior",
        Some("{2}{R}"),
        Some(("5", "5")),
        "This creature can't attack or block unless you pay {2}.",
    );
    assert!(behemoth.continuous.is_some());

    let oppressive_rays = compile_card(
        &vocab,
        "Oppressive Rays",
        "Enchantment — Aura",
        Some("{W}"),
        None,
        "Enchant creature\nEnchanted creature can't attack or block unless its controller pays {3}.\nActivated abilities of enchanted creature cost {3} more to activate.",
    );
    assert!(oppressive_rays.continuous.is_some());

    let myr_prototype = compile_card(
        &vocab,
        "Myr Prototype",
        "Artifact Creature — Myr",
        Some("{5}"),
        Some(("2", "2")),
        "At the beginning of your upkeep, put a +1/+1 counter on this creature.\nThis creature can't attack or block unless you pay {1} for each +1/+1 counter on it.",
    );
    assert!(myr_prototype.continuous.is_some());

    let cowed = compile_card(
        &vocab,
        "Cowed by Wisdom",
        "Enchantment — Aura",
        Some("{W}"),
        None,
        "Enchant creature\nEnchanted creature can't attack or block unless its controller pays {1} for each card in your hand.",
    );
    assert!(cowed.continuous.is_some());

    let whipgrass = compile_card(
        &vocab,
        "Whipgrass Entangler",
        "Creature — Human Cleric",
        Some("{2}{W}"),
        Some(("1", "3")),
        "{1}{W}: Until end of turn, target creature gains \"This creature can't attack or block unless its controller pays {1} for each Cleric on the battlefield.\"",
    );
    assert_eq!(whipgrass.activated.len(), 1);

    let hipparion = compile_card(
        &vocab,
        "Hipparion",
        "Creature — Horse",
        Some("{1}{W}"),
        Some(("1", "3")),
        "This creature can't block creatures with power 3 or greater unless you pay {1}.",
    );
    assert!(hipparion.continuous.is_some());

    let awesome_presence = compile_card(
        &vocab,
        "Awesome Presence",
        "Enchantment — Aura",
        Some("{U}"),
        None,
        "Enchant creature\nEnchanted creature can't be blocked unless defending player pays {3} for each creature they control that's blocking it.",
    );
    assert!(awesome_presence.continuous.is_some());

    let heat_wave = compile_card(
        &vocab,
        "Heat Wave",
        "Enchantment",
        Some("{2}{R}"),
        None,
        "Cumulative upkeep {R}\nBlue creatures can't block creatures you control.\nNonblue creatures can't block creatures you control unless their controller pays 1 life for each blocking creature they control.",
    );
    assert!(heat_wave.continuous.is_some());

    let marauder = compile_card(
        &vocab,
        "Phyrexian Marauder",
        "Artifact Creature — Phyrexian Construct",
        Some("{X}"),
        Some(("0", "0")),
        "This creature enters with X +1/+1 counters on it.\nThis creature can't block.\nThis creature can't attack unless you pay {1} for each +1/+1 counter on it.",
    );
    assert!(marauder.continuous.is_some());

    let brainwash = compile_card(
        &vocab,
        "Brainwash",
        "Enchantment — Aura",
        Some("{W}"),
        None,
        "Enchant creature\nEnchanted creature can't attack unless its controller pays {3}.",
    );
    assert!(brainwash.continuous.is_some());
}

#[test]
fn wave30_as_enters_inline_replacement_lowering_and_gameplay() {
    let vocab = test_vocab();

    // 1. Verify Wave 30 AsEntersSpec lowering across counter-clear, optional-action,
    //    turn-face-down, and characteristic/card-name/number choices.
    let _thief = compile_card(
        &vocab,
        "Thief of Blood",
        "Creature — Vampire",
        Some("{4}{B}{B}"),
        Some(("1", "1")),
        "Flying\nAs this creature enters, remove all counters from all permanents. This creature enters with a +1/+1 counter on it for each counter removed this way.",
    );
    assert!(
        _thief
            .permanent()
            .and_then(|p| p.as_enters_body.as_ref())
            .is_some()
    );

    let hellion = compile_card(
        &vocab,
        "Devouring Hellion",
        "Creature — Hellion",
        Some("{2}{R}"),
        Some(("2", "2")),
        "As this creature enters, you may sacrifice any number of creatures and/or planeswalkers. If you do, it enters with twice that many +1/+1 counters on it.",
    );
    assert!(
        hellion
            .permanent()
            .and_then(|p| p.as_enters_body.as_ref())
            .is_some()
    );

    let thresher = compile_card(
        &vocab,
        "Arsenal Thresher",
        "Artifact Creature — Construct",
        Some("{2}{W/B}{U}"),
        Some(("2", "2")),
        "As this creature enters, you may reveal any number of other artifact cards from your hand. This creature enters with a +1/+1 counter on it for each card revealed this way.",
    );
    assert!(
        thresher
            .permanent()
            .and_then(|p| p.as_enters_body.as_ref())
            .is_some()
    );

    let sphinx = compile_card(
        &vocab,
        "Rescuer Sphinx",
        "Creature — Sphinx",
        Some("{2}{U}"),
        Some(("3", "2")),
        "Flying\nAs this creature enters, you may return a nonland permanent you control to its owner's hand. If you do, this creature enters with a +1/+1 counter on it.",
    );
    assert!(
        sphinx
            .permanent()
            .and_then(|p| p.as_enters_body.as_ref())
            .is_some()
    );

    let despoiler = compile_card(
        &vocab,
        "Ulamog's Despoiler",
        "Creature — Eldrazi Processor",
        Some("{6}"),
        Some(("5", "5")),
        "As this creature enters, you may put two cards your opponents own from exile into their owners' graveyards. If you do, this creature enters with four +1/+1 counters on it.",
    );
    assert!(
        despoiler
            .permanent()
            .and_then(|p| p.as_enters_body.as_ref())
            .is_some()
    );

    let ixidron = compile_card(
        &vocab,
        "Ixidron",
        "Creature — Illusion",
        Some("{3}{U}{U}"),
        Some(("*", "*")),
        "As this creature enters, turn all other nontoken creatures face down.\nIxidron's power and toughness are each equal to the number of face-down creatures on the battlefield.",
    );
    assert!(
        ixidron
            .permanent()
            .and_then(|p| p.as_enters_body.as_ref())
            .is_some()
    );

    let spyglass = compile_card(
        &vocab,
        "Sorcerous Spyglass",
        "Artifact",
        Some("{2}"),
        None,
        "As this artifact enters, look at an opponent's hand, then choose any card name.\nActivated abilities of sources with the chosen name can't be activated unless they're mana abilities.",
    );
    assert!(
        spyglass
            .permanent()
            .and_then(|p| p.as_enters_body.as_ref())
            .is_some()
    );

    let peacekeeper = compile_card(
        &vocab,
        "Anointed Peacekeeper",
        "Creature — Human Cleric",
        Some("{2}{W}"),
        Some(("3", "3")),
        "Vigilance\nAs this creature enters, look at an opponent's hand, then choose any card name.\nSpells your opponents cast with the chosen name cost {2} more to cast.\nActivated abilities of sources with the chosen name cost {2} more to activate unless they're mana abilities.",
    );
    assert!(
        peacekeeper
            .permanent()
            .and_then(|p| p.as_enters_body.as_ref())
            .is_some()
    );

    let oppressor = compile_card(
        &vocab,
        "Callous Oppressor",
        "Creature — Octopus",
        Some("{1}{U}{U}"),
        Some(("1", "2")),
        "You may choose not to untap this creature during your untap step.\nAs this creature enters, an opponent chooses a creature type.\n{T}: Gain control of target creature that isn't of the chosen type for as long as this creature remains tapped.",
    );
    assert!(
        oppressor
            .permanent()
            .and_then(|p| p.as_enters_body.as_ref())
            .is_some()
    );

    let prelate = compile_card(
        &vocab,
        "Sanctum Prelate",
        "Creature — Human Cleric",
        Some("{1}{W}{W}"),
        Some(("2", "2")),
        "As this creature enters, choose a number.\nNoncreature spells with mana value equal to the chosen number can't be cast.",
    );
    assert!(
        prelate
            .permanent()
            .and_then(|p| p.as_enters_body.as_ref())
            .is_some()
    );

    let alpine = compile_card(
        &vocab,
        "Alpine Moon",
        "Enchantment",
        Some("{R}"),
        None,
        "As this enchantment enters, choose a nonbasic land card name.\nLands your opponents control with the chosen name lose all land types and abilities, and they gain \"{T}: Add one mana of any color.\"",
    );
    assert!(
        alpine
            .permanent()
            .and_then(|p| p.as_enters_body.as_ref())
            .is_some()
    );

    // 2. Gameplay: Rescuer Sphinx enters with 0 +1/+1 counters when no other nonland permanent
    //    is controlled (OptionalSequence aborts honestly), and enters with a +1/+1 counter when
    //    another nonland permanent is returned to hand.
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let game_empty = start_game(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: sphinx.clone(),
        }],
        &[(ALICE, ManaType::Blue, 1), (ALICE, ManaType::Colourless, 2)],
    );
    let cast1 = advance(
        &game_empty,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game_empty, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1), (ManaType::Colourless, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let after1 = resolve_top(&cast1);
    let sphinx1 = after1
        .execution()
        .current_characteristics(object(&after1, 1).id())
        .expect("chars")
        .expect("sphinx1 present");
    assert_eq!(
        sphinx1.plus_one_counters,
        0.into(),
        "Rescuer Sphinx without another nonland permanent must enter with 0 +1/+1 counters"
    );

    let game_with_bear = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: sphinx,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear.clone(),
            },
        ],
        &[(ALICE, ManaType::Blue, 1), (ALICE, ManaType::Colourless, 2)],
    );
    let cast2 = advance(
        &game_with_bear,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game_with_bear, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1), (ManaType::Colourless, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let after2 = resolve_top(&cast2);
    assert_eq!(
        object(&after2, 2).zone(),
        ObjectZone::Hand(ALICE),
        "Rescuer Sphinx should return Grizzly Bears to its owner's hand"
    );
    let sphinx2 = after2
        .execution()
        .current_characteristics(object(&after2, 1).id())
        .expect("chars")
        .expect("sphinx2 present");
    assert_eq!(
        sphinx2.plus_one_counters,
        1.into(),
        "Rescuer Sphinx returning a controlled nonland permanent must enter with 1 +1/+1 counter"
    );

    // 3. Gameplay: Ixidron turns other nontoken creatures face down as it enters.
    let game_ixidron = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: ixidron,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear,
            },
        ],
        &[(ALICE, ManaType::Blue, 2), (ALICE, ManaType::Colourless, 3)],
    );
    let cast3 = advance(
        &game_ixidron,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game_ixidron, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 2), (ManaType::Colourless, 3)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let after3 = resolve_top(&cast3);
    assert!(
        object(&after3, 2).face_down().is_some(),
        "Ixidron must turn other nontoken creatures face down as it enters"
    );

    // 4. Gameplay: Thief of Blood removes all counters from permanents and enters with that many
    //    +1/+1 counters staged via prospective_as_enters_counters.
    let game_thief = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: compile_card(
                    &vocab,
                    "Thief of Blood",
                    "Creature — Vampire",
                    Some("{4}{B}{B}"),
                    Some(("1", "1")),
                    "Flying
As this creature enters, remove all counters from all permanents. This creature enters with a +1/+1 counter on it for each counter removed this way.",
                ),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: compile_card(
                    &vocab,
                    "Countered Bear",
                    "Creature — Bear",
                    Some("{1}{G}"),
                    Some(("2", "2")),
                    "This creature enters with three +1/+1 counters on it.",
                ),
            },
        ],
        &[
            (ALICE, ManaType::Black, 2),
            (ALICE, ManaType::Green, 1),
            (ALICE, ManaType::Colourless, 5),
        ],
    );
    let cast_bear = advance(
        &game_thief,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game_thief, 2).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let after_bear = resolve_top(&cast_bear);
    assert_eq!(
        after_bear
            .execution()
            .current_characteristics(object(&after_bear, 2).id())
            .expect("chars")
            .expect("bear")
            .plus_one_counters,
        3.into(),
    );
    let cast_thief = advance(
        &after_bear,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&after_bear, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 2), (ManaType::Colourless, 4)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let after_thief = resolve_top(&cast_thief);
    assert_eq!(
        after_thief
            .execution()
            .current_characteristics(object(&after_thief, 2).id())
            .expect("chars")
            .expect("bear after thief")
            .plus_one_counters,
        0.into(),
        "Thief of Blood must remove all counters from all permanents as it enters"
    );
    assert_eq!(
        after_thief
            .execution()
            .current_characteristics(object(&after_thief, 1).id())
            .expect("chars")
            .expect("thief")
            .plus_one_counters,
        3.into(),
        "Thief of Blood must enter with +1/+1 counters equal to counters removed"
    );
}

#[test]
fn wave31_generalized_static_rule_restrictions_gameplay() {
    let vocab = Arc::new(
        CreatureTypeVocabulary::new(
            "wave31-test".to_owned(),
            [0u8; 32],
            [
                "Archon",
                "Bird",
                "Cat",
                "Dalek",
                "Demon",
                "Dog",
                "Eldrazi",
                "Goblin",
                "Human",
                "Nightmare",
                "Orc",
                "Pirate",
                "Sphinx",
                "Toy",
                "Warrior",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
        )
        .expect("vocab"),
    );

    // 1. Verify Wave 31 cards compile and lower cleanly.
    let _serra_bestiary = compile_card(
        &vocab,
        "Serra Bestiary",
        "Enchantment — Aura",
        Some("{W}{W}"),
        None,
        "Enchant creature
At the beginning of your upkeep, sacrifice this Aura unless you pay {W}{W}.
Enchanted creature can't attack or block, and its activated abilities with {T} in their costs can't be activated.",
    );
    let _bound_by_moonsilver = compile_card(
        &vocab,
        "Bound by Moonsilver",
        "Enchantment — Aura",
        Some("{2}{W}"),
        None,
        "Enchant creature
Enchanted creature can't attack, block, or transform.
Sacrifice another permanent: Attach this Aura to target creature. Activate only as a sorcery and only once each turn.",
    );
    let _unable_to_scream = compile_card(
        &vocab,
        "Unable to Scream",
        "Enchantment — Aura",
        Some("{U}"),
        None,
        "Enchant creature
Enchanted creature loses all abilities and is a Toy artifact creature with base power and toughness 0/2 in addition to its other types.
As long as enchanted creature is face down, it can't be turned face up.",
    );
    let _karlov_watchdog = compile_card(
        &vocab,
        "Karlov Watchdog",
        "Creature — Dog",
        Some("{3}{W}"),
        Some(("3", "2")),
        "Vigilance
Permanents your opponents control can't be turned face up during your turn.
Whenever you attack with three or more creatures, creatures you control get +1/+1 until end of turn.",
    );
    let _fear_of_sleep = compile_card(
        &vocab,
        "Fear of Sleep Paralysis",
        "Enchantment Creature — Nightmare",
        Some("{4}{U}{U}"),
        Some(("6", "6")),
        "Flying
Eerie — Whenever this creature or another enchantment you control enters and whenever you fully unlock a Room, tap up to one target creature and put a stun counter on it.
Stun counters can't be removed from permanents your opponents control.",
    );
    let _airtight_alibi = compile_card(
        &vocab,
        "Airtight Alibi",
        "Enchantment — Aura",
        Some("{2}{G}"),
        None,
        "Flash
Enchant creature
When this Aura enters, untap enchanted creature. It gains hexproof until end of turn. If it's suspected, it's no longer suspected.
Enchanted creature gets +2/+2 and can't become suspected.",
    );
    let _nacatl = compile_card(
        &vocab,
        "Nacatl War-Pride",
        "Creature — Cat Warrior",
        Some("{3}{G}{G}{G}"),
        Some(("3", "3")),
        "This creature must be blocked by exactly one creature if able.
Whenever this creature attacks, create X tokens that are copies of it and that are tapped and attacking, where X is the number of creatures defending player controls. Exile the tokens at the beginning of the next end step.",
    );
    let _medomai = compile_card(
        &vocab,
        "Medomai the Ageless",
        "Legendary Creature — Sphinx",
        Some("{4}{W}{U}"),
        Some(("4", "4")),
        "Flying
Whenever Medomai deals combat damage to a player, take an extra turn after this one.
Medomai can't attack during extra turns.",
    );
    let _port_razer = compile_card(
        &vocab,
        "Port Razer",
        "Creature — Orc Pirate",
        Some("{3}{R}{R}"),
        Some(("4", "4")),
        "Whenever this creature deals combat damage to a player, untap each creature you control. After this phase, there is an additional combat phase.
This creature can't attack a player it has already attacked this turn.",
    );
    let _bloodthirster = compile_card(
        &vocab,
        "Bloodthirster",
        "Creature — Demon",
        Some("{5}{R}"),
        Some(("6", "6")),
        "Flying, trample
Whenever this creature deals combat damage to a player, untap it. After this phase, there is an additional combat phase.
This creature can't attack a player it has already attacked this turn.",
    );
    let _slayers_cleaver = compile_card(
        &vocab,
        "Slayer's Cleaver",
        "Artifact — Equipment",
        Some("{3}"),
        None,
        "Equipped creature gets +3/+1 and must be blocked by an Eldrazi if able.
Equip {4}",
    );

    // 2. Katabatic Winds: blocks {T} activated abilities on flying creatures, allows non-tap abilities.
    let game_winds = start_game(
        vocab.clone(),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: compile_card(
                    &vocab,
                    "Katabatic Winds",
                    "Enchantment",
                    Some("{2}{G}"),
                    None,
                    "Phasing
Creatures with flying can't attack or block, and their activated abilities with {T} in their costs can't be activated.",
                ),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: compile_card(
                    &vocab,
                    "Dual-Ability Bird",
                    "Creature — Bird",
                    Some("{1}{U}"),
                    Some(("1", "1")),
                    "Flying
{T}: You gain 2 life.
{1}: You gain 1 life.",
                ),
            },
        ],
        &[(ALICE, ManaType::Colourless, 2)],
    );
    let bird_id = object(&game_winds, 2).id();
    let bird_chars = game_winds
        .execution()
        .current_characteristics(bird_id)
        .expect("chars")
        .expect("bird");
    let tap_ability_id = bird_chars
        .printed_text
        .activated
        .iter()
        .find(|ab| ab.source_cost.taps_source())
        .expect("tap ability")
        .id;
    let nontap_ability_id = bird_chars
        .printed_text
        .activated
        .iter()
        .find(|ab| !ab.source_cost.taps_source())
        .expect("non-tap ability")
        .id;
    let tap_res = game_winds.advance(GameInput {
        basis: game_winds.basis().clone(),
        actor: ALICE,
        command: GameCommand::ActivateUntargetedAbility {
            source: bird_id,
            ability: tap_ability_id,
            payment: None,
        },
    });
    assert!(
        tap_res.is_err(),
        "Katabatic Winds must block {{T}} activated abilities on flying creatures"
    );
    let nontap_game = advance(
        &game_winds,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: bird_id,
            ability: nontap_ability_id,
            payment: pay_mana(&[(ManaType::Colourless, 1)]),
        },
    )
    .into_state();
    let after_nontap = resolve_top(&nontap_game);
    assert_eq!(
        life(&after_nontap, ALICE),
        21.into(),
        "Non-tap activated ability on flying creature must still resolve under Katabatic Winds"
    );

    // 3. Archon of Coronation: while you're the monarch, damage doesn't cause you to lose life.
    let game_archon = start_game(
        vocab.clone(),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: compile_card(
                    &vocab,
                    "Archon of Coronation",
                    "Creature — Archon",
                    Some("{4}{W}{W}"),
                    Some(("5", "5")),
                    "Flying
When this creature enters, you become the monarch.
As long as you're the monarch, damage doesn't cause you to lose life.",
                ),
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: compile_card(
                    &vocab,
                    "Lightning Bolt",
                    "Instant",
                    Some("{R}"),
                    None,
                    "Lightning Bolt deals 3 damage to any target.",
                ),
            },
        ],
        &[
            (ALICE, ManaType::White, 2),
            (ALICE, ManaType::Colourless, 4),
            (BOB, ManaType::Red, 1),
        ],
    );
    let cast_archon = advance(
        &game_archon,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game_archon, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 2), (ManaType::Colourless, 4)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let after_archon = resolve_top(&cast_archon);
    let after_monarch = resolve_top(&after_archon);
    let pass_to_bob = advance(&after_monarch, ALICE, GameCommand::Pass).into_state();
    let bolt_alice = advance(
        &pass_to_bob,
        BOB,
        GameCommand::CastWithResources {
            spell: object(&pass_to_bob, 2).id(),
            target: Some(TargetRef::Player(ALICE)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let after_bolt = resolve_top(&bolt_alice);
    assert_eq!(
        life(&after_bolt, ALICE),
        20.into(),
        "Archon of Coronation must prevent damage from causing life loss while you are the monarch"
    );

    // 4. Goblin Brawler: can't be equipped.
    let game_brawler = start_game(
        vocab.clone(),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: compile_card(
                    &vocab,
                    "Goblin Brawler",
                    "Creature — Goblin Warrior",
                    Some("{2}{R}"),
                    Some(("2", "2")),
                    "First strike
This creature can't be equipped.",
                ),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: compile_card(
                    &vocab,
                    "Short Sword",
                    "Artifact — Equipment",
                    Some("{1}"),
                    None,
                    "Equipped creature gets +1/+1.
Equip {1}",
                ),
            },
        ],
        &[(ALICE, ManaType::Colourless, 2)],
    );
    let brawler_id = object(&game_brawler, 1).id();
    let sword_id = object(&game_brawler, 2).id();
    let equip_ability_id = game_brawler
        .execution()
        .current_characteristics(sword_id)
        .expect("chars")
        .expect("sword")
        .printed_text
        .activated
        .first()
        .expect("equip ability")
        .id;
    let equip_activated = advance(
        &game_brawler,
        ALICE,
        GameCommand::ActivateAbility {
            source: sword_id,
            ability: equip_ability_id,
            target: TargetRef::Object(brawler_id),
            payment: pay_mana(&[(ManaType::Colourless, 1)]),
        },
    )
    .into_state();
    let after_equip = resolve_top(&equip_activated);
    assert!(
        after_equip
            .execution()
            .current_characteristics(sword_id)
            .expect("chars")
            .expect("sword")
            .attached_to
            .is_none(),
        "Goblin Brawler must not become equipped by Short Sword"
    );
}

#[test]
fn wave33_fight_with_fire_and_razia_multi_target_gameplay() {
    let vocab = test_vocab();

    // 1. Fight with Fire unkicked (5 damage to target creature without explicit target_division)
    //    and kicked (10 damage divided 6 to creature + 4 to opponent).
    let mut game = start_game(
        vocab.clone(),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: compile_card(
                    &vocab,
                    "Fight with Fire",
                    "Sorcery",
                    Some("{2}{R}"),
                    None,
                    "Kicker {5}{R}\nFight with Fire deals 5 damage to target creature. If this spell was kicked, it deals 10 damage divided as you choose among any number of targets instead.",
                ),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: compile_card(
                    &vocab,
                    "Fight with Fire",
                    "Sorcery",
                    Some("{2}{R}"),
                    None,
                    "Kicker {5}{R}\nFight with Fire deals 5 damage to target creature. If this spell was kicked, it deals 10 damage divided as you choose among any number of targets instead.",
                ),
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: compile_card(
                    &vocab,
                    "Hill Giant",
                    "Creature \u{2014} Giant",
                    Some("{3}{R}"),
                    Some(("3", "5")),
                    "",
                ),
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: compile_card(
                    &vocab,
                    "Colossal Dreadmaw",
                    "Creature \u{2014} Beast",
                    Some("{4}{G}{G}"),
                    Some(("6", "6")),
                    "",
                ),
            },
        ],
        &[(ALICE, ManaType::Red, 3), (ALICE, ManaType::Colourless, 9)],
    );

    // Cast unkicked Fight with Fire targeting Hill Giant (3/5) — must kill it without requiring target_division.
    let giant_id = object(&game, 3).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: None,
            payment: CastingPayment {
                slot_targets: vec![vec![TargetRef::Object(giant_id)]],
                mana: pay_mana(&[(ManaType::Red, 1), (ManaType::Colourless, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 3).zone(),
        ObjectZone::Graveyard(BOB),
        "Unkicked Fight with Fire must deal 5 damage and kill Bob's 3/5"
    );

    // Cast kicked Fight with Fire dividing 6 damage to Colossal Dreadmaw (6/6) and 4 damage to Bob.
    let dreadmaw_id = object(&game, 4).id();
    let bob_life_before = life(&game, BOB);
    let mut additional = BTreeMap::new();
    additional.insert(0usize, 1.into());
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 2).id(),
            target: None,
            payment: CastingPayment {
                slot_targets: vec![vec![TargetRef::Object(dreadmaw_id), TargetRef::Player(BOB)]],
                target_division: vec![6, 4],
                additional,
                mana: pay_mana(&[(ManaType::Red, 2), (ManaType::Colourless, 7)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 4).zone(),
        ObjectZone::Graveyard(BOB),
        "Kicked Fight with Fire must deal 6 damage and kill Bob's 6/6"
    );
    assert_eq!(
        life(&game, BOB),
        bob_life_before.minus(&4.into()),
        "Kicked Fight with Fire must deal the remaining 4 divided damage to Bob"
    );

    // 2. Magma Opus: 4 divided damage (2 to creature + 2 to opponent) + tap 2 target permanents + 4/4 Elemental + draw 2.
    let mut game_opus = start_game(
        vocab.clone(),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: compile_card(
                    &vocab,
                    "Magma Opus",
                    "Instant",
                    Some("{6}{U}{R}"),
                    None,
                    "Magma Opus deals 4 damage divided as you choose among any number of targets. Tap two target permanents. Create a 4/4 blue and red Elemental creature token. Draw two cards.\n{U/R}{U/R}, Discard this card: Create a Treasure token.",
                ),
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: compile_card(
                    &vocab,
                    "Grizzly Beasts",
                    "Creature \u{2014} Beast",
                    Some("{1}{G}"),
                    Some(("2", "2")),
                    "",
                ),
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: compile_card(
                    &vocab,
                    "Forest",
                    "Basic Land \u{2014} Forest",
                    None,
                    None,
                    "",
                ),
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: compile_card(
                    &vocab,
                    "Island",
                    "Basic Land \u{2014} Island",
                    None,
                    None,
                    "",
                ),
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: compile_card(
                    &vocab,
                    "Mountain",
                    "Basic Land \u{2014} Mountain",
                    None,
                    None,
                    "",
                ),
            },
            SeedCard {
                card: CardId(6),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: compile_card(
                    &vocab,
                    "Mountain",
                    "Basic Land \u{2014} Mountain",
                    None,
                    None,
                    "",
                ),
            },
        ],
        &[
            (ALICE, ManaType::Blue, 1),
            (ALICE, ManaType::Red, 1),
            (ALICE, ManaType::Colourless, 6),
        ],
    );
    let bear_id = object(&game_opus, 2).id();
    let forest_id = object(&game_opus, 3).id();
    let island_id = object(&game_opus, 4).id();
    let bob_life_opus = life(&game_opus, BOB);
    game_opus = advance(
        &game_opus,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game_opus, 1).id(),
            target: None,
            payment: CastingPayment {
                slot_targets: vec![
                    vec![TargetRef::Object(bear_id), TargetRef::Player(BOB)],
                    vec![TargetRef::Object(forest_id), TargetRef::Object(island_id)],
                ],
                target_division: vec![2, 2],
                mana: pay_mana(&[
                    (ManaType::Blue, 1),
                    (ManaType::Red, 1),
                    (ManaType::Colourless, 6),
                ]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game_opus = resolve_top(&game_opus);
    assert_eq!(object(&game_opus, 2).zone(), ObjectZone::Graveyard(BOB));
    assert_eq!(life(&game_opus, BOB), bob_life_opus.minus(&2.into()));
    assert!(object(&game_opus, 3).tapped() == Some(true));
    assert!(object(&game_opus, 4).tapped() == Some(true));
}

#[test]
fn wave36_colored_cost_reductions_and_fixed_retarget() {
    let vocab = test_vocab();

    // 1. Scaled colored self-spell cost reduction: Khalni Hydra ({G}{G}{G}{G}{G}{G}{G}{G},
    //    costs {G} less to cast for each green creature you control).
    //    With 2 green creatures on the battlefield, it casts for 6 green mana.
    let khalni = compile_card(
        &vocab,
        "Khalni Hydra",
        "Creature \u{2014} Beast",
        Some("{G}{G}{G}{G}{G}{G}{G}{G}"),
        Some(("8", "8")),
        "This spell costs {G} less to cast for each green creature you control.\nTrample",
    );
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let mut g_hydra = start_game(
        vocab.clone(),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: khalni,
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
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear.clone(),
            },
        ],
        &[(ALICE, ManaType::Green, 6)],
    );
    g_hydra = advance(
        &g_hydra,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&g_hydra, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 6)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    g_hydra = resolve_top(&g_hydra);
    assert_eq!(object(&g_hydra, 1).zone(), ObjectZone::Battlefield);

    // 2. Conditional colored self-spell cost reduction: Discontinuity ({3}{U}{U}{U},
    //    "During your turn, this spell costs {2}{U}{U} less to cast.") casts for {1}{U} on Alice's turn.
    let discontinuity = compile_card(
        &vocab,
        "Discontinuity",
        "Instant",
        Some("{3}{U}{U}{U}"),
        None,
        "During your turn, this spell costs {2}{U}{U} less to cast.\nEnd the turn.",
    );
    let mut g_disc = start_game(
        vocab.clone(),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: discontinuity,
        }],
        &[(ALICE, ManaType::Blue, 1), (ALICE, ManaType::Colourless, 1)],
    );
    g_disc = advance(
        &g_disc,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&g_disc, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    assert!(!g_disc.execution().window().entries().is_empty());

    // 3. Target-gated colored self-spell cost reduction: Brush Off ({1}{U}{U},
    //    "This spell costs {1}{U} less to cast if it targets an instant or sorcery spell.")
    //    casts for {U} when targeting an instant on the stack.
    let brush_off = compile_card(
        &vocab,
        "Brush Off",
        "Instant",
        Some("{1}{U}{U}"),
        None,
        "This spell costs {1}{U} less to cast if it targets an instant or sorcery spell.\nCounter target spell.",
    );
    let shock = compile_card(
        &vocab,
        "Shock",
        "Instant",
        Some("{R}"),
        None,
        "Shock deals 2 damage to any target.",
    );
    let mut g_brush = start_game(
        vocab.clone(),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: shock.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: brush_off,
            },
        ],
        &[(ALICE, ManaType::Red, 1), (BOB, ManaType::Blue, 1)],
    );
    g_brush = advance(
        &g_brush,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&g_brush, 1).id(),
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let shock_entry = g_brush
        .execution()
        .window()
        .entries()
        .last()
        .expect("shock on stack")
        .id();
    g_brush = advance(&g_brush, ALICE, GameCommand::Pass).into_state();
    g_brush = advance(
        &g_brush,
        BOB,
        GameCommand::CastWithResources {
            spell: object(&g_brush, 2).id(),
            target: Some(TargetRef::Stack(shock_entry)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    g_brush = resolve_top(&g_brush);
    assert_eq!(object(&g_brush, 1).zone(), ObjectZone::Graveyard(ALICE));

    // 4. Deterministic fixed retarget: Spellskite redirects Shock from Grizzly Bears onto itself.
    let spellskite = compile_card(
        &vocab,
        "Spellskite",
        "Artifact Creature \u{2014} Construct",
        Some("{2}"),
        Some(("0", "4")),
        "{U/P}: Change a target of target spell or ability to this creature.",
    );
    let mut g_skite = start_game(
        vocab.clone(),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: shock,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear,
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: spellskite,
            },
        ],
        &[(ALICE, ManaType::Red, 1), (BOB, ManaType::Blue, 1)],
    );
    let bear_id = object(&g_skite, 2).id();
    let skite_id = object(&g_skite, 3).id();
    g_skite = advance(
        &g_skite,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&g_skite, 1).id(),
            target: Some(TargetRef::Object(bear_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let shock_on_stack = g_skite
        .execution()
        .window()
        .entries()
        .last()
        .expect("shock on stack")
        .id();
    g_skite = advance(&g_skite, ALICE, GameCommand::Pass).into_state();
    let skite_ability = first_activated_id(&g_skite, 3);
    g_skite = advance(
        &g_skite,
        BOB,
        GameCommand::ActivateAbility {
            source: skite_id,
            ability: skite_ability,
            target: TargetRef::Stack(shock_on_stack),
            payment: pay_mana(&[(ManaType::Blue, 1)]),
        },
    )
    .into_state();
    // Resolve Spellskite's ability, then resolve Shock.
    g_skite = resolve_top(&g_skite);
    g_skite = resolve_top(&g_skite);
    // Grizzly Bears survived; Spellskite absorbed the 2 damage (0/4 survives with 2 damage marked).
    assert_eq!(object(&g_skite, 2).zone(), ObjectZone::Battlefield);
    assert_eq!(object(&g_skite, 3).zone(), ObjectZone::Battlefield);
    assert_eq!(
        g_skite.execution().battlefield_marked_damage(skite_id),
        Some(2.into())
    );
}

#[test]
fn wave37_haunt_and_storied_gameplay() {
    use spellwake_engine::characteristics::KeywordAbility;
    let vocab = test_vocab();

    // 1. Haunt on a creature: Blind Hunter enters (drain 2), dies -> exiles haunting Grizzly Bears,
    //    then when Grizzly Bears dies, Blind Hunter's exile trigger drains 2 again.
    let blind_hunter = compile_card(
        &vocab,
        "Blind Hunter",
        "Creature \u{2014} Human",
        Some("{2}{W}{B}"),
        Some(("2", "2")),
        "Flying\nHaunt (When this creature dies, exile it haunting target creature.)\nWhen this creature enters or the creature it haunts dies, target player loses 2 life and you gain 2 life.",
    );
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let shock = compile_card(
        &vocab,
        "Shock",
        "Instant",
        Some("{R}"),
        None,
        "Shock deals 2 damage to any target.",
    );
    let mut g = start_game(
        vocab.clone(),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: blind_hunter,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: shock.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: shock.clone(),
            },
        ],
        &[
            (ALICE, ManaType::White, 1),
            (ALICE, ManaType::Black, 1),
            (ALICE, ManaType::Colourless, 2),
            (ALICE, ManaType::Red, 2),
        ],
    );
    let hunter_id = object(&g, 1).id();
    let bear_id = object(&g, 2).id();
    g = advance(
        &g,
        ALICE,
        GameCommand::CastWithResources {
            spell: hunter_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[
                    (ManaType::White, 1),
                    (ManaType::Black, 1),
                    (ManaType::Colourless, 2),
                ]),
                ..Default::default()
            },
        },
    )
    .into_state();
    g = resolve_top(&g);
    g = reply(&g, DecisionReply::TriggerTarget(TargetRef::Player(BOB)));
    g = resolve_top(&g);
    assert_eq!(life(&g, ALICE), 22.into());
    assert_eq!(life(&g, BOB), 18.into());

    // Shock Blind Hunter -> dies -> Haunt trigger targets Grizzly Bears.
    g = advance(
        &g,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&g, 3).id(),
            target: Some(TargetRef::Object(object(&g, 1).id())),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    g = resolve_top(&g);
    g = reply(&g, DecisionReply::TriggerTarget(TargetRef::Object(bear_id)));
    g = resolve_top(&g);
    assert_eq!(object(&g, 1).zone(), ObjectZone::Exile);

    // Shock Grizzly Bears -> dies -> Blind Hunter's exile trigger fires targeting Bob!
    g = advance(
        &g,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&g, 4).id(),
            target: Some(TargetRef::Object(bear_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    g = resolve_top(&g);
    g = reply(&g, DecisionReply::TriggerTarget(TargetRef::Player(BOB)));
    g = resolve_top(&g);
    assert_eq!(life(&g, ALICE), 24.into());
    assert_eq!(life(&g, BOB), 16.into());

    // 2. Haunt on a sorcery: Cry of Contrition resolves -> enters graveyard -> HauntSpellResolved
    //    exiles it haunting Grizzly Bears -> when Grizzly Bears dies, Bob discards again.
    let cry = compile_card(
        &vocab,
        "Cry of Contrition",
        "Sorcery",
        Some("{B}"),
        None,
        "Target player discards a card.\nHaunt (When this spell card is put into a graveyard after resolving, exile it haunting target creature.)\nWhen the creature this card haunts dies, target player discards a card.",
    );
    let mut g_cry = start_game(
        vocab.clone(),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: cry,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: bear,
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: shock,
            },
        ],
        &[(ALICE, ManaType::Black, 1), (ALICE, ManaType::Red, 1)],
    );
    let cry_id = object(&g_cry, 1).id();
    let cry_bear_id = object(&g_cry, 2).id();
    let bob_card_a = object(&g_cry, 3).id();
    let bob_card_b = object(&g_cry, 4).id();
    g_cry = advance(
        &g_cry,
        ALICE,
        GameCommand::CastWithResources {
            spell: cry_id,
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    g_cry = resolve_top(&g_cry);
    g_cry = reply(
        &g_cry,
        DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![bob_card_a])),
    );
    g_cry = reply(
        &g_cry,
        DecisionReply::TriggerTarget(TargetRef::Object(cry_bear_id)),
    );
    g_cry = resolve_top(&g_cry);
    assert_eq!(object(&g_cry, 1).zone(), ObjectZone::Exile);
    assert_eq!(object(&g_cry, 3).zone(), ObjectZone::Graveyard(BOB));

    // Kill Grizzly Bears -> Cry of Contrition's exile trigger forces Bob to discard his second card.
    g_cry = advance(
        &g_cry,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&g_cry, 5).id(),
            target: Some(TargetRef::Object(cry_bear_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    g_cry = resolve_top(&g_cry);
    g_cry = reply(&g_cry, DecisionReply::TriggerTarget(TargetRef::Player(BOB)));
    g_cry = resolve_top(&g_cry);
    if g_cry.pending_decision().is_some() {
        g_cry = reply(
            &g_cry,
            DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![bob_card_b])),
        );
    }
    assert_eq!(object(&g_cry, 4).zone(), ObjectZone::Graveyard(BOB));

    // 3. Storied / Enduring Story: Ori, Keeper of Songs earns enduring story at 3 historic
    //    permanents (Ori itself is legendary + 2 artifacts) and keeps it permanently.
    let ori = compile_card(
        &vocab,
        "Ori, Keeper of Songs",
        "Legendary Creature \u{2014} Human",
        Some("{1}{W}"),
        Some(("2", "2")),
        "Storied (If you control three or more artifacts, legendaries, and/or Sagas, you have an enduring story for the rest of the game.)\nAs long as you have an enduring story, Ori gets +1/+0 and has vigilance.",
    );
    let relic = compile_card(&vocab, "Darksteel Relic", "Artifact", Some("{0}"), None, "");
    let shatter = compile_card(
        &vocab,
        "Shatter",
        "Instant",
        Some("{1}{R}"),
        None,
        "Destroy target artifact.",
    );
    let mut g_ori = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: ori,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: relic.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: relic,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: shatter,
            },
        ],
        &[(ALICE, ManaType::Red, 1), (ALICE, ManaType::Colourless, 1)],
    );
    let ori_id = object(&g_ori, 1).id();
    let relic1_id = object(&g_ori, 2).id();
    let relic2_id = object(&g_ori, 3).id();
    assert!(!g_ori.execution().has_enduring_story(ALICE));
    let eval_before = g_ori.execution().evaluated_characteristics().unwrap();
    let ori_before = eval_before.get(ori_id).unwrap();
    assert_eq!(
        ori_before.power_toughness.as_ref().unwrap().derived.power,
        2.into()
    );
    assert!(!ori_before.has_keyword(KeywordAbility::Vigilance));

    // Cast second Darksteel Relic -> Alice now controls 3 historic permanents -> enduring story!
    g_ori = advance(
        &g_ori,
        ALICE,
        GameCommand::CastWithResources {
            spell: relic2_id,
            target: None,
            payment: CastingPayment::default(),
        },
    )
    .into_state();
    g_ori = resolve_top(&g_ori);
    assert!(g_ori.execution().has_enduring_story(ALICE));
    let eval_after = g_ori.execution().evaluated_characteristics().unwrap();
    let ori_after = eval_after.get(ori_id).unwrap();
    assert_eq!(
        ori_after.power_toughness.as_ref().unwrap().derived.power,
        3.into()
    );
    assert!(ori_after.has_keyword(KeywordAbility::Vigilance));

    // Destroy one artifact -> Alice drops back to 2 historic permanents, but enduring story persists.
    g_ori = advance(
        &g_ori,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&g_ori, 4).id(),
            target: Some(TargetRef::Object(relic1_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    g_ori = resolve_top(&g_ori);
    assert_eq!(object(&g_ori, 2).zone(), ObjectZone::Graveyard(ALICE));
    assert!(g_ori.execution().has_enduring_story(ALICE));
    let eval_persist = g_ori.execution().evaluated_characteristics().unwrap();
    let ori_persist = eval_persist.get(ori_id).unwrap();
    assert_eq!(
        ori_persist.power_toughness.as_ref().unwrap().derived.power,
        3.into()
    );
    assert!(ori_persist.has_keyword(KeywordAbility::Vigilance));
}

#[test]
fn wave38_excess_damage_scoped_combat_tax_and_opening_reveal() {
    let vocab = test_vocab();

    // 1. Excess damage overflow (CR 120.4a): Flame Spill deals 4 to a 2/2 -> 2 to creature, 2 to controller.
    let flame_spill = compile_card(
        &vocab,
        "Flame Spill",
        "Instant",
        Some("{2}{R}"),
        None,
        "Flame Spill deals 4 damage to target creature. Excess damage is dealt to that creature's controller instead.",
    );
    let grizzly_bears = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );

    let mut g = start_game(
        vocab.clone(),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: flame_spill,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: grizzly_bears.clone(),
            },
        ],
        &[(ALICE, ManaType::Red, 1), (ALICE, ManaType::Colourless, 2)],
    );
    let spill_id = object(&g, 1).id();
    let bear_id = object(&g, 2).id();
    g = advance(
        &g,
        ALICE,
        GameCommand::CastWithResources {
            spell: spill_id,
            target: Some(TargetRef::Object(bear_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1), (ManaType::Colourless, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    g = resolve_top(&g);
    assert_eq!(object(&g, 2).zone(), ObjectZone::Graveyard(BOB));
    assert_eq!(life(&g, BOB), 18.into());

    // 2. Temporary CombatDeclarationTax via ScopedDuration + Unless:
    //    Forbidding Spirit ETB taxes attacking Alice/her planeswalkers by {2} until Alice's next turn.
    let forbidding_spirit = compile_card(
        &vocab,
        "Forbidding Spirit",
        "Creature \u{2014} Spirit Cleric",
        Some("{1}{W}{W}"),
        Some(("3", "3")),
        "When this creature enters, until your next turn, creatures can't attack you or planeswalkers you control unless their controller pays {2} for each of those creatures.",
    );
    let _war_tax = compile_card(
        &vocab,
        "War Tax",
        "Enchantment",
        Some("{2}{U}"),
        None,
        "{X}{U}: This turn, creatures can't attack unless their controller pays {X} for each attacking creature they control.",
    );
    let _war_cadence = compile_card(
        &vocab,
        "War Cadence",
        "Enchantment",
        Some("{2}{R}"),
        None,
        "{X}{R}: This turn, creatures can't block unless their controller pays {X} for each blocking creature they control.",
    );

    let mut g_tax = start_game(
        vocab.clone(),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: forbidding_spirit,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: grizzly_bears.clone(),
            },
        ],
        &[
            (ALICE, ManaType::White, 2),
            (ALICE, ManaType::Colourless, 1),
        ],
    );
    let spirit_id = object(&g_tax, 1).id();
    let bob_bear_id = object(&g_tax, 2).id();
    g_tax = advance(
        &g_tax,
        ALICE,
        GameCommand::CastWithResources {
            spell: spirit_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 2), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    // Resolve Forbidding Spirit spell, then resolve its ETB trigger.
    g_tax = resolve_top(&g_tax);
    g_tax = resolve_top(&g_tax);
    let eval_tax = g_tax.execution().evaluated_characteristics().unwrap();
    let bear_view = eval_tax.get(bob_bear_id).unwrap();
    assert_eq!(bear_view.combat_declaration_taxes.len(), 1);
    assert!(bear_view.combat_declaration_taxes[0].applies_to_attack);
    assert_eq!(
        bear_view.combat_declaration_taxes[0].defender_scope,
        spellwake_engine::characteristics::CombatTaxDefenderScope::TaxControllerOrPlaneswalkers
    );
    assert_eq!(
        bear_view.combat_declaration_taxes[0].generic_mana,
        Some(spellwake_engine::program::ValueExpr::Literal(2.into()))
    );

    // 3. Pregame opening-hand reveal delayed trigger (CR 103.6): Providence reveals from opening hand,
    //    stays in hand, and sets Alice's life total to 26 at the beginning of the first upkeep.
    let providence = compile_card(
        &vocab,
        "Providence",
        "Sorcery",
        Some("{5}{W}{W}"),
        None,
        "You may reveal this card from your opening hand. If you do, at the beginning of the first upkeep, your life total becomes 26.\nYour life total becomes 26.",
    );
    assert!(matches!(
        providence.opening_hand_action,
        spellwake_engine::program::OpeningHandAction::RevealAndExecute(_)
    ));

    let mut cards = Vec::new();
    let mut cid = 1u64;
    // Put Providence in every Alice library slot so it is guaranteed in Alice's opening hand.
    for _ in 0..10 {
        cards.push(SeedCard {
            card: CardId(cid),
            owner: ALICE,
            destination: ObjectDestination::LibraryBottom,
            program: providence.clone(),
        });
        cid += 1;
    }
    for _ in 0..10 {
        cards.push(SeedCard {
            card: CardId(cid),
            owner: BOB,
            destination: ObjectDestination::LibraryBottom,
            program: grizzly_bears.clone(),
        });
        cid += 1;
    }
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "v2-lowering-gameplay".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "v2-lowering-gameplay-v1".into(),
        "v2-lowering-gameplay".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let seed = GameSeed::with_uniform_life(
        vec![ALICE, BOB],
        ALICE,
        cards,
        Vec::new(),
        Vec::new(),
        20.into(),
        CombatRules::UnrestrictedFreeForAll,
        vocab,
        names,
    );
    let setup = spellwake_engine::game::OpeningSetup {
        seed,
        entropy: spellwake_engine::shuffle::EntropyTape::new(vec![0; 10_000]),
    };
    let mut g_open = GameState::initialize_opening(GameId(1), context, setup)
        .expect("initialize_opening")
        .into_state();
    // Both players keep opening hands.
    g_open = reply(
        &g_open,
        DecisionReply::Mulligan(spellwake_engine::opening::MulliganChoice::Keep),
    );
    g_open = reply(
        &g_open,
        DecisionReply::Mulligan(spellwake_engine::opening::MulliganChoice::Keep),
    );
    // Alice is offered PregameBattlefield with all 7 opening-hand Providence cards eligible.
    let prov_id = match g_open.pending_decision().map(|d| d.frame()) {
        Some(spellwake_engine::game::RuleFrame::Opening(
            spellwake_engine::opening::OpeningDecision::PregameBattlefield { eligible, .. },
        )) => {
            assert_eq!(eligible.len(), 7);
            eligible[0]
        }
        other => panic!("expected PregameBattlefield decision, got {other:?}"),
    };
    g_open = reply(&g_open, DecisionReply::OpeningBattlefield(vec![prov_id]));
    // Providence stays in Alice's hand (not put onto battlefield).
    assert_eq!(
        g_open
            .execution()
            .window()
            .cards()
            .get(prov_id)
            .unwrap()
            .zone(),
        ObjectZone::Hand(ALICE)
    );
    // First upkeep trigger fires and sets Alice's life total to 26.
    g_open = resolve_top(&g_open);
    assert_eq!(life(&g_open, ALICE), 26.into());
}

#[test]
fn wave39_destroy_replacement_regeneration_respects_cant_be_regenerated() {
    let vocab = test_vocab();
    let clergy = compile_card(
        &vocab,
        "Clergy of the Holy Nimbus",
        "Creature \u{2014} Human Cleric",
        Some("{W}"),
        Some(("1", "1")),
        "If this creature would be destroyed, regenerate it.\n{1}: This creature can't be regenerated this turn. Only your opponents may activate this ability.",
    );
    let murder = compile_card(
        &vocab,
        "Murder",
        "Instant",
        Some("{1}{B}{B}"),
        None,
        "Destroy target creature.",
    );
    let _harm = compile_card(
        &vocab,
        "Harmonious Emergence",
        "Enchantment \u{2014} Aura",
        Some("{3}{G}"),
        None,
        "Enchant land you control\nEnchanted land is a 4/5 green Spirit creature with vigilance and haste. It's still a land.\nIf enchanted land would be destroyed, instead sacrifice this Aura and that land gains indestructible until end of turn.",
    );
    let _knight = compile_card(
        &vocab,
        "Knight of the Holy Nimbus",
        "Creature \u{2014} Human Knight",
        Some("{W}{W}"),
        Some(("2", "2")),
        "Flanking\nIf this creature would be destroyed, regenerate it.\n{2}: This creature can't be regenerated this turn. Only your opponents may activate this ability.",
    );

    let mut g = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: clergy,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: murder.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: murder,
            },
        ],
        &[(BOB, ManaType::Black, 4), (BOB, ManaType::Colourless, 3)],
    );
    let clergy_id = object(&g, 1).id();
    let murder1_id = object(&g, 2).id();
    let murder2_id = object(&g, 3).id();

    // Alice passes priority to Bob in main phase.
    g = pass(&g);
    // Bob casts first Murder targeting Clergy of the Holy Nimbus.
    g = advance(
        &g,
        BOB,
        GameCommand::CastWithResources {
            spell: murder1_id,
            target: Some(TargetRef::Object(clergy_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 2), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    g = resolve_top(&g);

    // Clergy is regenerated instead of destroyed: stays on battlefield and becomes tapped!
    assert_eq!(object(&g, 1).zone(), ObjectZone::Battlefield);
    assert_eq!(object(&g, 1).tapped(), Some(true));

    // Now Bob activates Clergy's opponent-only "{1}: This creature can't be regenerated this turn."
    let ab_id = first_activated_id(&g, 1);
    g = pass(&g);
    g = advance(
        &g,
        BOB,
        GameCommand::ActivateUntargetedAbility {
            source: clergy_id,
            ability: ab_id,
            payment: pay_mana(&[(ManaType::Colourless, 1)]),
        },
    )
    .into_state();
    g = resolve_top(&g);

    // Bob casts second Murder targeting Clergy; now it cannot be regenerated and dies.
    g = pass(&g);
    g = advance(
        &g,
        BOB,
        GameCommand::CastWithResources {
            spell: murder2_id,
            target: Some(TargetRef::Object(clergy_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 2), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    g = resolve_top(&g);

    assert_eq!(object(&g, 1).zone(), ObjectZone::Graveyard(ALICE));
}

#[test]
fn wave39_proliferate_replacement_tekuthal_proliferates_twice() {
    let vocab = test_vocab();
    let tekuthal = compile_card(
        &vocab,
        "Tekuthal, Inquiry Dominus",
        "Legendary Creature \u{2014} Human",
        Some("{2}{U}{U}"),
        Some(("3", "5")),
        "Flying\nIf you would proliferate, proliferate twice instead.",
    );
    let bear = compile_card(
        &vocab,
        "Runeclaw Bear",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let bolster = compile_card(
        &vocab,
        "Steady Progress",
        "Instant",
        Some("{2}{U}"),
        None,
        "Put a +1/+1 counter on target creature. Proliferate.",
    );

    let mut g = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: tekuthal,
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
                program: bolster,
            },
        ],
        &[(ALICE, ManaType::Blue, 1), (ALICE, ManaType::Colourless, 2)],
    );
    let bear_id = object(&g, 2).id();
    let bolster_id = object(&g, 3).id();

    g = advance(
        &g,
        ALICE,
        GameCommand::CastWithResources {
            spell: bolster_id,
            target: Some(TargetRef::Object(bear_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1), (ManaType::Colourless, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    g = pass(&g);
    g = pass(&g);

    // First proliferate prompt (from 1 counter -> 2 counters).
    assert!(g.pending_decision().is_some());
    g = reply(
        &g,
        DecisionReply::Proliferate(vec![TargetRef::Object(bear_id)]),
    );

    // Second proliferate prompt from Tekuthal (from 2 counters -> 3 counters).
    assert!(g.pending_decision().is_some());
    g = reply(
        &g,
        DecisionReply::Proliferate(vec![TargetRef::Object(bear_id)]),
    );

    assert!(g.pending_decision().is_none());
    let view = g
        .execution()
        .current_characteristics(bear_id)
        .unwrap()
        .unwrap();
    assert_eq!(view.plus_one_counters, 3.into());
}

#[test]
fn wave39_non_prevention_damage_replacement_crumbling_sanctuary_and_next_time_cards() {
    let vocab = test_vocab();
    let sanctuary = compile_card(
        &vocab,
        "Crumbling Sanctuary",
        "Artifact",
        Some("{5}"),
        None,
        "If damage would be dealt to a player, that player exiles that many cards from the top of their library instead.",
    );
    let _szadek = compile_card(
        &vocab,
        "Szadek, Lord of Secrets",
        "Legendary Creature \u{2014} Vampire",
        Some("{3}{U}{U}{B}{B}"),
        Some(("5", "5")),
        "Flying\nIf Szadek would deal combat damage to a player, instead put that many +1/+1 counters on Szadek and that player mills that many cards.",
    );
    let _impulsive = compile_card(
        &vocab,
        "Impulsive Maneuvers",
        "Enchantment",
        Some("{2}{R}{R}"),
        None,
        "Whenever a creature attacks, flip a coin. If you win the flip, the next time that creature would deal combat damage this turn, it deals double that damage instead. If you lose the flip, the next time that creature would deal combat damage this turn, prevent that damage.",
    );
    let _gambit = compile_card(
        &vocab,
        "Desperate Gambit",
        "Instant",
        Some("{R}"),
        None,
        "Choose a source you control and flip a coin. If you win the flip, the next time that source would deal damage this turn, it deals double that damage instead. If you lose the flip, the next time it would deal damage this turn, prevent that damage.",
    );
    let bolt = compile_card(
        &vocab,
        "Lightning Bolt",
        "Instant",
        Some("{R}"),
        None,
        "Lightning Bolt deals 3 damage to any target.",
    );
    let bear = compile_card(
        &vocab,
        "Runeclaw Bear",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );

    let mut g = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: sanctuary,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bolt,
            },
            SeedCard {
                card: CardId(10),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(11),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(12),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(13),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: bear,
            },
        ],
        &[(ALICE, ManaType::Red, 1)],
    );
    let bolt_id = object(&g, 2).id();

    g = advance(
        &g,
        ALICE,
        GameCommand::CastWithResources {
            spell: bolt_id,
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    g = resolve_top(&g);

    // Bob takes 0 damage and exiles 3 cards from the top of his library instead.
    assert_eq!(life(&g, BOB), 20.into());
    let exiled_count = (10..=13)
        .filter(|&cid| object(&g, cid).zone() == ObjectZone::Exile)
        .count();
    assert_eq!(exiled_count, 3);
}

#[test]
fn lane_c_wave1_pull_from_eternity_returns_exiled_card_to_graveyard() {
    let vocab = test_vocab();
    let pull = compile_card(
        &vocab,
        "Pull from Eternity",
        "Instant",
        Some("{W}"),
        None,
        "Put target face-up exiled card into its owner's graveyard.",
    );
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );

    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(10),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: pull,
            },
            SeedCard {
                card: CardId(11),
                owner: BOB,
                destination: ObjectDestination::Exile,
                program: bear,
            },
        ],
        &[(ALICE, ManaType::White, 1)],
        10,
    );
    let pull_id = object(&game, 10).id();
    let bear_id = object(&game, 11).id();

    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: pull_id,
            target: Some(TargetRef::Object(bear_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);

    assert_eq!(
        object(&game, 11).zone(),
        ObjectZone::Graveyard(BOB),
        "Pull from Eternity should move the targeted face-up exiled card into its owner's graveyard"
    );
}

#[test]
fn lane_c_wave1_death_or_glory_pile_split_and_choose_pile() {
    let vocab = test_vocab();
    let death_or_glory = compile_card(
        &vocab,
        "Death or Glory",
        "Sorcery",
        Some("{4}{W}"),
        None,
        "Separate all creature cards in your graveyard into two piles. Exile the pile of an opponent's choice and return the other to the battlefield.",
    );
    let mut seeds = vec![SeedCard {
        card: CardId(20),
        owner: ALICE,
        destination: ObjectDestination::Hand,
        program: death_or_glory,
    }];
    for i in 0..3u64 {
        seeds.push(SeedCard {
            card: CardId(21 + i),
            owner: ALICE,
            destination: ObjectDestination::Graveyard,
            program: compile_card(
                &vocab,
                "Grizzly Bears",
                "Creature \u{2014} Bear",
                Some("{1}{G}"),
                Some(("2", "2")),
                "",
            ),
        });
    }

    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        seeds,
        &[
            (ALICE, ManaType::White, 1),
            (ALICE, ManaType::Colourless, 4),
        ],
        10,
    );
    let spell_id = object(&game, 20).id();

    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1), (ManaType::Colourless, 4)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);

    // 1. Alice partitions the 3 graveyard creatures into Pile 0 (2 bears) and Pile 1 (1 bear).
    let partition_candidates = match game.pending_decision().map(|d| d.frame()) {
        Some(RuleFrame::PromptChoice(frame)) => match &frame.domain {
            spellwake_engine::toolbox::ResolvedPromptDomain::Partition { candidates, .. } => {
                assert_eq!(candidates.len(), 3);
                candidates.clone()
            }
            other => panic!("expected Partition prompt, got {other:?}"),
        },
        other => panic!("expected PromptChoice Partition, got {other:?}"),
    };
    let pile0 = partition_candidates[..2].to_vec();
    let pile1 = partition_candidates[2..].to_vec();
    game = reply(
        &game,
        DecisionReply::PromptChoice(PromptChoiceReply::Partition(vec![
            pile0.clone(),
            pile1.clone(),
        ])),
    );

    // 2. Opponent (Bob) chooses Pile 0 (index 0, 2 bears) to exile; Pile 1 (1 bear) returns to battlefield.
    match game.pending_decision().map(|d| d.frame()) {
        Some(RuleFrame::PromptChoice(frame)) => match &frame.domain {
            spellwake_engine::toolbox::ResolvedPromptDomain::Options { labels, .. } => {
                assert_eq!(labels.len(), 2);
            }
            other => panic!("expected Options prompt for pile choice, got {other:?}"),
        },
        other => panic!("expected PromptChoice Options, got {other:?}"),
    }
    game = reply(
        &game,
        DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![0])),
    );

    let exiled_bears = (21..24u64)
        .filter(|&c| object(&game, c).zone() == ObjectZone::Exile)
        .count();
    let bf_bears = (21..24u64)
        .filter(|&c| object(&game, c).zone() == ObjectZone::Battlefield)
        .count();
    assert_eq!(
        exiled_bears, 2,
        "chosen pile of 2 creatures should be exiled"
    );
    assert_eq!(
        bf_bears, 1,
        "other pile of 1 creature should return to the battlefield"
    );
}

#[test]
fn lane_b_wave_b1_everybody_lives_prevents_life_loss_and_damage_loss() {
    let vocab = test_vocab();
    let everybody_lives = compile_card(
        &vocab,
        "Everybody Lives!",
        "Instant",
        Some("{1}{W}"),
        None,
        "All creatures gain hexproof and indestructible until end of turn. Players gain hexproof until end of turn. Players can't lose life this turn and players can't lose the game or win the game this turn.",
    );
    let drain_bob = compile_card(
        &vocab,
        "Drain Bob",
        "Sorcery",
        Some("{B}"),
        None,
        "Each opponent loses 3 life.",
    );
    let heal_alice = compile_card(
        &vocab,
        "Heal Alice",
        "Sorcery",
        Some("{W}"),
        None,
        "You gain 4 life.",
    );
    let mut g = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: everybody_lives,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: drain_bob,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: heal_alice,
            },
        ],
        &[
            (ALICE, ManaType::White, 2),
            (ALICE, ManaType::Colourless, 1),
            (ALICE, ManaType::Black, 1),
        ],
    );
    let el_id = object(&g, 1).id();
    let drain_id = object(&g, 2).id();
    let heal_id = object(&g, 3).id();

    g = advance(
        &g,
        ALICE,
        GameCommand::CastWithResources {
            spell: el_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    g = resolve_top(&g);

    // Life loss is prevented while Everybody Lives! is active.
    g = advance(
        &g,
        ALICE,
        GameCommand::CastWithResources {
            spell: drain_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    g = resolve_top(&g);
    assert_eq!(life(&g, BOB), 20.into());

    // Life gain still works normally (only life loss is prohibited).
    g = advance(
        &g,
        ALICE,
        GameCommand::CastWithResources {
            spell: heal_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    g = resolve_top(&g);
    assert_eq!(life(&g, ALICE), 24.into());
}

#[test]
fn lane_b_wave_b1_palace_jailer_returns_exiled_creature_when_opponent_becomes_monarch() {
    let vocab = test_vocab();
    let jailer = compile_card(
        &vocab,
        "Palace Jailer",
        "Creature \u{2014} Human Soldier",
        Some("{2}{W}{W}"),
        Some(("2", "2")),
        "When this creature enters, you become the monarch.\nWhen this creature enters, exile target creature an opponent controls until an opponent becomes the monarch.",
    );
    let bears = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let crown_bob = compile_card(
        &vocab,
        "Crown Opponent",
        "Instant",
        Some("{W}"),
        None,
        "Target opponent becomes the monarch.",
    );
    let mut g = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: jailer,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bears,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: crown_bob,
            },
        ],
        &[
            (ALICE, ManaType::White, 3),
            (ALICE, ManaType::Colourless, 2),
        ],
    );
    let jailer_id = object(&g, 1).id();
    let bears_id = object(&g, 2).id();
    let crown_id = object(&g, 3).id();

    g = advance(
        &g,
        ALICE,
        GameCommand::CastWithResources {
            spell: jailer_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 2), (ManaType::Colourless, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    g = resolve_top(&g);

    // Order the two ETB triggers and target Bob's Grizzly Bears.
    while let Some(decision) = g.pending_decision() {
        match decision.frame() {
            spellwake_engine::game::RuleFrame::Triggers(order) => {
                g = reply(&g, DecisionReply::OrderTriggers(order.instances().to_vec()));
            }
            spellwake_engine::game::RuleFrame::TriggerTarget(_) => {
                g = reply(
                    &g,
                    DecisionReply::TriggerTarget(TargetRef::Object(bears_id)),
                );
            }
            other => panic!("unexpected decision after Palace Jailer ETB: {other:?}"),
        }
    }
    g = resolve_top(&g);
    g = resolve_top(&g);
    assert_eq!(g.execution().monarch(), Some(ALICE));
    assert_eq!(object(&g, 2).zone(), ObjectZone::Exile);

    // Make Bob become the monarch: Bob's exiled creature returns to the battlefield.
    g = advance(
        &g,
        ALICE,
        GameCommand::CastWithResources {
            spell: crown_id,
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    g = resolve_top(&g);
    assert_eq!(g.execution().monarch(), Some(BOB));
    assert_eq!(object(&g, 2).zone(), ObjectZone::Battlefield);
}

#[test]
fn lane_b_wave2_mana_production_replacements_nyxbloom_and_contamination() {
    let vocab = test_vocab();
    let forest = compile_card(
        &vocab,
        "Forest",
        "Basic Land \u{2014} Forest",
        None,
        None,
        "",
    );
    let nyxbloom = compile_card(
        &vocab,
        "Nyxbloom Ancient",
        "Enchantment Creature \u{2014} Elemental",
        Some("{4}{G}{G}{G}"),
        Some(("5", "5")),
        "Trample\nIf you tap a permanent for mana, it produces three times as much of that mana instead.",
    );
    let contamination = compile_card(
        &vocab,
        "Contamination",
        "Enchantment",
        Some("{2}{B}"),
        None,
        "At the beginning of your upkeep, sacrifice this enchantment unless you sacrifice a creature.\nIf a land is tapped for mana, it produces {B} instead of any other type and amount.",
    );

    // 1. Nyxbloom Ancient triples Forest mana from {G} to {G}{G}{G}.
    let game_nyx = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: forest.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: nyxbloom,
            },
        ],
        &[],
        10,
    );
    let forest_id = object(&game_nyx, 1).id();
    let game_nyx = advance(
        &game_nyx,
        ALICE,
        GameCommand::ActivateMana {
            source: forest_id,
            ability: spellwake_engine::mana::ManaAbilityRef::BasicLand(
                spellwake_engine::land::BasicLandType::Forest,
            ),
        },
    )
    .into_state();
    assert_eq!(
        game_nyx.execution().mana(ALICE, ManaType::Green),
        3.into(),
        "Nyxbloom Ancient must triple tapped land mana to 3 green"
    );

    // 2. Contamination overrides Forest mana from {G} to {B}.
    let game_cont = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: forest,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: contamination,
            },
        ],
        &[],
        10,
    );
    let forest_id2 = object(&game_cont, 1).id();
    let game_cont = advance(
        &game_cont,
        ALICE,
        GameCommand::ActivateMana {
            source: forest_id2,
            ability: spellwake_engine::mana::ManaAbilityRef::BasicLand(
                spellwake_engine::land::BasicLandType::Forest,
            ),
        },
    )
    .into_state();
    assert_eq!(
        game_cont.execution().mana(ALICE, ManaType::Green),
        0.into(),
        "Contamination must replace green mana"
    );
    assert_eq!(
        game_cont.execution().mana(ALICE, ManaType::Black),
        1.into(),
        "Contamination must produce black mana instead"
    );
}

#[test]
fn lane_b_wave2_vesuva_enters_tapped_as_copy_of_land() {
    let vocab = test_vocab();
    let forest = compile_card(
        &vocab,
        "Forest",
        "Basic Land \u{2014} Forest",
        None,
        None,
        "",
    );
    let vesuva = compile_card(
        &vocab,
        "Vesuva",
        "Land",
        None,
        None,
        "You may have this land enter tapped as a copy of any land on the battlefield.",
    );

    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: forest,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: vesuva,
            },
        ],
        &[],
        10,
    );
    let forest_id = object(&game, 1).id();
    let vesuva_id = object(&game, 2).id();
    game = advance(&game, ALICE, GameCommand::PlayLand { land: vesuva_id }).into_state();
    // Choose to copy the Forest on the battlefield.
    if let Some(decision) = game.pending_decision() {
        match decision.frame() {
            RuleFrame::ZoneReplacement(_) => {
                game = reply(
                    &game,
                    DecisionReply::ZoneReplacement(
                        spellwake_engine::effects::ZoneReplacementReply::EntryCopy(Some(forest_id)),
                    ),
                );
            }
            other => {
                panic!("expected ZoneReplacement EntryCopy decision for Vesuva, got {other:?}")
            }
        }
    }
    let vesuva_obj = object(&game, 2);
    assert_eq!(vesuva_obj.zone(), ObjectZone::Battlefield);
    assert_eq!(
        vesuva_obj.tapped(),
        Some(true),
        "Vesuva must enter tapped when copying a land"
    );
    let eval = game.execution().evaluated_characteristics().unwrap();
    let view = eval.get(vesuva_obj.id()).unwrap();
    assert!(
        view.current_land_subtypes
            .iter()
            .any(|lt| lt.basic() == Some(spellwake_engine::land::BasicLandType::Forest)),
        "Vesuva must have copied Forest land subtype"
    );
}

#[test]
fn lane_a_w1_relational_and_dynamic_bound_filters() {
    let vocab = test_vocab();

    // 1. DynamicStatBound: Devotion, ControllerDomain, ObjectControllerHandSize,
    //    CandidateCounters, AttachedHostStat, LastMovedStatOffset, OpponentsLifeLostThisTurn,
    //    TriggerSubjectStat(TotalPowerAndToughness).
    let _grim = compile_card(
        &vocab,
        "Grim Servant",
        "Creature — Zombie",
        Some("{3}{B}"),
        Some(("3", "2")),
        "Menace\nWhen this creature enters, search your library for a card with mana value less than or equal to your devotion to black, reveal it, put it into your hand, then shuffle. You lose 3 life.",
    );
    let _zar = compile_card(
        &vocab,
        "Zar Ojanen, Scion of Efrava",
        "Legendary Creature — Elf Warrior",
        Some("{3}{G}{W}"),
        Some(("4", "4")),
        "Domain — Whenever Zar Ojanen becomes tapped, put a +1/+1 counter on each creature you control with toughness less than the number of basic land types among lands you control.",
    );
    let _noetic = compile_card(
        &vocab,
        "Noetic Scales",
        "Artifact",
        Some("{4}"),
        None,
        "At the beginning of each player's upkeep, return to its owner's hand each creature that player controls with power greater than the number of cards in their hand.",
    );
    let _ironclaw = compile_card(
        &vocab,
        "Ironclaw Curse",
        "Enchantment — Aura",
        Some("{R}"),
        None,
        "Enchant creature\nEnchanted creature gets -0/-1.\nEnchanted creature can't block creatures with power equal to or greater than the enchanted creature's toughness.",
    );
    let _wild_pair = compile_card(
        &vocab,
        "Wild Pair",
        "Enchantment",
        Some("{4}{G}{G}"),
        None,
        "Whenever a creature enters, if you cast it from your hand, you may search your library for a creature card with the same total power and toughness, put it onto the battlefield, then shuffle.",
    );
    let _abaddon = compile_card(
        &vocab,
        "Abaddon the Despoiler",
        "Legendary Creature — Human Warrior",
        Some("{2}{U}{B}{R}"),
        Some(("5", "5")),
        "Trample\nMark of Chaos Ascendant — During your turn, spells you cast from your hand with mana value X or less have cascade, where X is the total amount of life your opponents have lost this turn.",
    );

    // 2. ObjectRelationPredicate: Cloudstone Curio, Winnowing, Eye of Singularity.
    let _curio = compile_card(
        &vocab,
        "Cloudstone Curio",
        "Artifact",
        Some("{3}"),
        None,
        "Whenever a nonartifact permanent you control enters, you may return another permanent you control that shares a permanent type with it to its owner's hand.",
    );
    let _winnowing = compile_card(
        &vocab,
        "Winnowing",
        "Sorcery",
        Some("{4}{W}{W}"),
        None,
        "Convoke\nFor each player, you choose a creature that player controls. Then each player sacrifices all other creatures they control that don't share a creature type with the chosen creature they control.",
    );
    let _eye = compile_card(
        &vocab,
        "Eye of Singularity",
        "World Enchantment",
        Some("{3}{W}"),
        None,
        "When this enchantment enters, destroy each permanent with the same name as another permanent, except for basic lands. They can't be regenerated.\nWhenever a permanent other than a basic land enters, destroy all other permanents with that name. They can't be regenerated.",
    );

    // 3. Multi-target relational constraints: SameController, DifferentControllers, NoSharedCreatureType.
    let _incriminate = compile_card(
        &vocab,
        "Incriminate",
        "Sorcery",
        Some("{1}{B}"),
        None,
        "Choose two target creatures controlled by the same player. That player sacrifices one of them of their choice.",
    );
    let _run_away = compile_card(
        &vocab,
        "Run Away Together",
        "Instant",
        Some("{1}{U}"),
        None,
        "Choose two target creatures controlled by different players. Return those creatures to their owners' hands.",
    );
    let _rivals = compile_card(
        &vocab,
        "Rivals' Duel",
        "Sorcery",
        Some("{3}{R}"),
        None,
        "Choose two target creatures that share no creature types. Those creatures fight each other.",
    );

    // 4. Activation restriction distinctness (Coven & Monument to Perfection),
    //    SearchPairConstraint (Myriad Landscape, Threats Undetected),
    //    negative power bound, color count, and min counters.
    let _candletrap = compile_card(
        &vocab,
        "Candletrap",
        "Enchantment — Aura",
        Some("{W}"),
        None,
        "Enchant creature\nEnchanted creature has defender.\nPrevent all combat damage that would be dealt by enchanted creature.\nCoven — {2}{W}, Sacrifice this Aura: Exile enchanted creature. Activate only if you control three or more creatures with different powers.",
    );
    let _monument = compile_card(
        &vocab,
        "Monument to Perfection",
        "Artifact",
        Some("{2}"),
        None,
        "{3}, {T}: Search your library for a basic, Sphere, or Locus land card, reveal it, put it into your hand, then shuffle.\n{3}: This artifact becomes a 9/9 Human artifact creature, loses all abilities, and gains indestructible and toxic 9. Activate only if there are nine or more lands with different names among the basic, Sphere, and Locus lands you control.",
    );
    let _myriad = compile_card(
        &vocab,
        "Myriad Landscape",
        "Land",
        None,
        None,
        "This land enters tapped.\n{T}: Add {C}.\n{2}, {T}, Sacrifice this land: Search your library for up to two basic land cards that share a land type, put them onto the battlefield tapped, then shuffle.",
    );
    let _threats = compile_card(
        &vocab,
        "Threats Undetected",
        "Sorcery",
        Some("{2}{G}"),
        None,
        "Search your library for up to four creature cards with different powers and reveal them. An opponent chooses two of those cards. Shuffle the chosen cards into your library and put the rest into your hand.",
    );
    let _wasp = compile_card(
        &vocab,
        "Wasp, Shrinking Savior",
        "Legendary Creature — Human",
        Some("{2}{U}"),
        Some(("2", "2")),
        "Flying\nWhenever Wasp attacks, up to one other target creature gets -3/-0 until your next turn. Then draw a card for each creature with power less than 0 on the battlefield.",
    );
    let _drake = compile_card(
        &vocab,
        "Champion's Drake",
        "Creature — Bird",
        Some("{1}{U}"),
        Some(("1", "1")),
        "Flying\nThis creature gets +3/+3 as long as you control a creature with three or more level counters on it.",
    );
}

#[test]
fn wave_c2_suspend_x_exiles_with_x_time_counters() {
    let vocab = test_vocab();
    let chronicler_prog = compile_card(
        &vocab,
        "Aeon Chronicler",
        "Creature \u{2014} Wizard",
        Some("{3}{U}{U}"),
        Some(("*", "*")),
        "Aeon Chronicler's power and toughness are each equal to the number of cards in your hand.\nSuspend X\u{2014}{X}{3}{U}. X can't be 0.\nWhenever a time counter is removed from this card while it's exiled, draw a card.",
    );
    let mut game = start_game(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(10),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: chronicler_prog,
        }],
        &[(ALICE, ManaType::Blue, 1), (ALICE, ManaType::Colourless, 5)],
    );
    let chronicler = object(&game, 10).id();

    // Suspend X={2}: total {2}{3}{U} = 6 mana -> exiled with 2 time counters.
    game = advance(
        &game,
        ALICE,
        GameCommand::Suspend {
            source: chronicler,
            payment: pay_mana(&[(ManaType::Blue, 1), (ManaType::Colourless, 5)]),
        },
    )
    .into_state();

    let exiled = object(&game, 10);
    assert_eq!(exiled.zone(), ObjectZone::Exile);
    assert_eq!(
        game.execution()
            .counters_of_kind(exiled.id(), spellwake_engine::effects::CounterKind::Time),
        2.into(),
        "Aeon Chronicler suspended for {{2}}{{3}}{{U}} should have 2 time counters"
    );
}

#[test]
fn wave_c2_epic_creates_emblem_and_prohibits_casting_spells() {
    let vocab = test_vocab();
    let swarm_prog = compile_card(
        &vocab,
        "Endless Swarm",
        "Sorcery",
        Some("{5}{G}{G}{G}"),
        None,
        "Create a 1/1 green Snake creature token for each card in your hand.\nEpic",
    );
    let bear = || {
        compile_card(
            &vocab,
            "Grizzly Bears",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            "",
        )
    };
    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(10),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: swarm_prog,
            },
            SeedCard {
                card: CardId(11),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bear(),
            },
            SeedCard {
                card: CardId(12),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bear(),
            },
        ],
        &[
            (ALICE, ManaType::Green, 5),
            (ALICE, ManaType::Colourless, 10),
        ],
    );
    let swarm = object(&game, 10).id();

    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: swarm,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 3), (ManaType::Colourless, 5)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    if let Some(RuleFrame::TimestampOrder(frame)) = game.pending_decision().map(|d| d.frame()) {
        let order: Vec<_> = frame.members().iter().map(|m| m.member).collect();
        game = reply(&game, DecisionReply::TimestampOrder(order));
    }

    // Endless Swarm created 2 Snake tokens (2 cards left in hand) and an Epic emblem.
    let snakes = game
        .execution()
        .evaluated_characteristics()
        .unwrap()
        .objects
        .values()
        .filter(|o| o.zone == ObjectZone::Battlefield && o.controller == Some(ALICE) && o.is_token)
        .count();
    assert_eq!(snakes, 2, "Endless Swarm should create 2 Snake tokens");
    assert_eq!(
        game.execution().emblems().count(),
        1,
        "Endless Swarm should create an Epic emblem"
    );

    // Attempting to cast Grizzly Bears now must fail because Epic prohibits casting spells.
    let bear_id = object(&game, 11).id();
    let res = game.advance(GameInput {
        basis: game.basis().clone(),
        actor: ALICE,
        command: GameCommand::CastWithResources {
            spell: bear_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    });
    assert!(
        res.is_err(),
        "Epic emblem must prohibit casting subsequent spells"
    );
}

#[test]
fn wave_c2_giver_of_runes_choose_colorless_or_color_protection() {
    let vocab = test_vocab();
    let giver_prog = compile_card(
        &vocab,
        "Giver of Runes",
        "Creature \u{2014} Kor Cleric",
        Some("{W}"),
        Some(("1", "2")),
        "Haste\n{T}: Another target creature you control gains protection from colorless or from the color of your choice until end of turn.",
    );
    let bear_prog = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(10),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: giver_prog,
            },
            SeedCard {
                card: CardId(11),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear_prog,
            },
        ],
        &[],
    );
    let giver = object(&game, 10).id();
    let bear = object(&game, 11).id();
    let ability = first_activated_id(&game, 10);

    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateAbility {
            source: giver,
            ability,
            target: TargetRef::Object(bear),
            payment: Default::default(),
        },
    )
    .into_state();
    game = resolve_top(&game);

    // Giver of Runes prompts for 6 options: Protection (colorless) + 5 colors.
    match game.pending_decision().map(|d| d.frame()) {
        Some(RuleFrame::PromptChoice(frame)) => match &frame.domain {
            spellwake_engine::toolbox::ResolvedPromptDomain::Options { labels, .. } => {
                assert_eq!(
                    labels.len(),
                    6,
                    "expected 6 options (colorless + 5 colors), got {labels:?}"
                );
            }
            other => panic!("expected Options prompt, got {other:?}"),
        },
        other => panic!("expected PromptChoice, got {other:?}"),
    }
    // Choose option 0 (Protection from colorless).
    game = reply(
        &game,
        DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![0])),
    );
    let bear_view = game
        .execution()
        .evaluated_characteristics()
        .unwrap()
        .get(bear)
        .unwrap()
        .clone();
    assert!(
        bear_view.has_keyword(
            spellwake_engine::characteristics::KeywordAbility::ProtectionFrom(
                spellwake_engine::characteristics::ProtectionFromQuality::Colorless
            )
        ),
        "Grizzly Bears should have protection from colorless"
    );
}

#[test]
fn lane_a_wave2_unified_selector_and_filter_predicates() {
    use spellwake_engine::characteristics::KeywordAbility;
    let vocab = test_vocab();

    // 1. Favor of the Mighty: greatest mana value creature gets protection from each color.
    let favor = compile_card(
        &vocab,
        "Favor of the Mighty",
        "Kindred Enchantment \u{2014} Giant",
        Some("{1}{W}"),
        None,
        "Each creature with the greatest mana value has protection from each color.",
    );
    let big_creature = compile_card(
        &vocab,
        "Hill Giant",
        "Creature \u{2014} Giant",
        Some("{3}{R}"),
        Some(("3", "3")),
        "",
    );
    let small_creature = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let game_favor = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: favor,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: big_creature,
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: small_creature.clone(),
            },
        ],
        &[],
    );
    let eval_favor = game_favor
        .execution()
        .evaluated_characteristics()
        .expect("evaluated characteristics");
    let big_id = object(&game_favor, 2).id();
    let small_id = object(&game_favor, 3).id();
    assert!(
        eval_favor.objects[&big_id]
            .keywords
            .contains(&KeywordAbility::ProtectionFromRed),
        "Favor of the Mighty must grant protection from each color to the greatest-MV creature"
    );
    assert!(
        !eval_favor.objects[&small_id]
            .keywords
            .contains(&KeywordAbility::ProtectionFromRed),
        "Favor of the Mighty must not grant protection to a lower-MV creature"
    );

    // 2. Crown of Convergence: creatures you control sharing a color with top card of library get +1/+1.
    let crown = compile_card(
        &vocab,
        "Crown of Convergence",
        "Artifact",
        Some("{2}"),
        None,
        "Play with the top card of your library revealed.\nAs long as the top card of your library is a creature card, creatures you control that share a color with that card get +1/+1.\n{G}{W}: Put the top card of your library on the bottom of your library.",
    );
    let red_goblin = compile_card(
        &vocab,
        "Mons's Goblin Raiders",
        "Creature \u{2014} Goblin",
        Some("{R}"),
        Some(("1", "1")),
        "",
    );
    let game_crown = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: crown,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: small_creature.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: red_goblin,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: small_creature,
            },
        ],
        &[],
    );
    let eval_crown = game_crown
        .execution()
        .evaluated_characteristics()
        .expect("evaluated characteristics");
    let green_id = object(&game_crown, 2).id();
    let red_id = object(&game_crown, 3).id();
    assert_eq!(
        eval_crown.objects[&green_id]
            .power_toughness
            .as_ref()
            .unwrap()
            .derived
            .power,
        3.into(),
        "Crown of Convergence must buff green creature when top of library is a green creature"
    );
    assert_eq!(
        eval_crown.objects[&red_id]
            .power_toughness
            .as_ref()
            .unwrap()
            .derived
            .power,
        1.into(),
        "Crown of Convergence must not buff red creature when top of library is green"
    );

    // 3. Iridian Maelstrom: destroys non-5-color creature, spares 5-color creature.
    let maelstrom = compile_card(
        &vocab,
        "Iridian Maelstrom",
        "Sorcery",
        Some("{W}{U}{B}{R}{G}"),
        None,
        "Destroy each creature that isn't all colors.",
    );
    let five_color = compile_card(
        &vocab,
        "Fusion Elemental",
        "Creature \u{2014} Giant",
        Some("{W}{U}{B}{R}{G}"),
        Some(("8", "8")),
        "",
    );
    let two_color = compile_card(
        &vocab,
        "Watchwolf",
        "Creature \u{2014} Bear",
        Some("{G}{W}"),
        Some(("3", "3")),
        "",
    );
    let mut game_mael = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: maelstrom,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: five_color,
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: two_color,
            },
        ],
        &[
            (ALICE, ManaType::White, 1),
            (ALICE, ManaType::Blue, 1),
            (ALICE, ManaType::Black, 1),
            (ALICE, ManaType::Red, 1),
            (ALICE, ManaType::Green, 1),
        ],
    );
    let mael_id = object(&game_mael, 1).id();
    game_mael = advance(
        &game_mael,
        ALICE,
        GameCommand::CastWithResources {
            spell: mael_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[
                    (ManaType::White, 1),
                    (ManaType::Blue, 1),
                    (ManaType::Black, 1),
                    (ManaType::Red, 1),
                    (ManaType::Green, 1),
                ]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game_mael = resolve_top(&game_mael);
    assert_eq!(
        object(&game_mael, 2).zone(),
        ObjectZone::Battlefield,
        "Iridian Maelstrom must spare a five-color creature"
    );
    assert_eq!(
        object(&game_mael, 3).zone(),
        ObjectZone::Graveyard(BOB),
        "Iridian Maelstrom must destroy a two-color creature"
    );
}

#[test]
fn lane_b_wave_b3_damping_sphere_taxes_subsequent_spells() {
    let vocab = test_vocab();
    let sphere = compile_card(
        &vocab,
        "Damping Sphere",
        "Artifact",
        Some("{2}"),
        None,
        "If a land is tapped for two or more mana, it produces {C} instead of any other type and amount.\nEach spell a player casts costs {1} more to cast for each other spell that player has cast this turn.",
    );
    let opt1 = compile_card(
        &vocab,
        "Opt",
        "Instant",
        Some("{U}"),
        None,
        "Scry 1. Draw a card.",
    );
    let opt2 = opt1.clone();

    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: sphere,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: opt1,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: opt2,
            },
        ],
        &[(ALICE, ManaType::Blue, 3)],
        10,
    );
    let o1 = object(&game, 2).id();
    let o2 = object(&game, 3).id();
    // Cast first Opt for {U} (0 prior spells -> no tax).
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: o1,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    // Trying to cast second Opt for only {U} must fail because Damping Sphere adds {1}!
    let cheap_second = game.advance(GameInput {
        basis: game.basis().clone(),
        actor: ALICE,
        command: GameCommand::CastWithResources {
            spell: o2,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    });
    assert!(
        cheap_second.is_err(),
        "Damping Sphere must tax the second spell cast this turn by {{1}}"
    );
    // Paying {1}{U} succeeds!
    let taxed_second = game.advance(GameInput {
        basis: game.basis().clone(),
        actor: ALICE,
        command: GameCommand::CastWithResources {
            spell: o2,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 2)]),
                ..Default::default()
            },
        },
    });
    assert!(
        taxed_second.is_ok(),
        "Second Opt should succeed once {{1}}{{U}} is paid: {taxed_second:?}"
    );
}

#[test]
fn lane_b_wave_b3_dragons_prey_costs_more_targeting_dragon() {
    let vocab = test_vocab();
    let prey = compile_card(
        &vocab,
        "Dragon's Prey",
        "Instant",
        Some("{2}{B}"),
        None,
        "This spell costs {2} more to cast if it targets a Dragon.\nDestroy target creature.",
    );
    let dragon = compile_card(
        &vocab,
        "Shivan Dragon",
        "Creature — Dragon",
        Some("{4}{R}{R}"),
        Some(("5", "5")),
        "Flying",
    );
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );

    let game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: prey,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: dragon,
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear,
            },
        ],
        &[(ALICE, ManaType::Black, 5)],
        10,
    );
    let prey_id = object(&game, 1).id();
    let dragon_id = object(&game, 2).id();
    let bear_id = object(&game, 3).id();
    assert!(
        game.advance(GameInput {
            basis: game.basis().clone(),
            actor: ALICE,
            command: GameCommand::CastWithResources {
                spell: prey_id,
                target: Some(TargetRef::Object(dragon_id)),
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::Black, 3)]),
                    ..Default::default()
                },
            },
        })
        .is_err(),
        "Dragon's Prey must require {{4}}{{B}} when targeting a Dragon"
    );
    assert!(
        game.advance(GameInput {
            basis: game.basis().clone(),
            actor: ALICE,
            command: GameCommand::CastWithResources {
                spell: prey_id,
                target: Some(TargetRef::Object(dragon_id)),
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::Black, 5)]),
                    ..Default::default()
                },
            },
        })
        .is_ok(),
        "Dragon's Prey should succeed when paying {{4}}{{B}} targeting a Dragon"
    );
    assert!(
        game.advance(GameInput {
            basis: game.basis().clone(),
            actor: ALICE,
            command: GameCommand::CastWithResources {
                spell: prey_id,
                target: Some(TargetRef::Object(bear_id)),
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::Black, 3)]),
                    ..Default::default()
                },
            },
        })
        .is_ok(),
        "Dragon's Prey should cost {{2}}{{B}} when targeting a non-Dragon"
    );
}

#[test]
fn lane_b_wave_b3_mana_short_empties_target_player_mana_pool() {
    let vocab = test_vocab();
    let mana_short = compile_card(
        &vocab,
        "Mana Short",
        "Instant",
        Some("{2}{U}"),
        None,
        "Tap all lands target player controls and that player loses all unspent mana.",
    );

    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: mana_short,
        }],
        &[(ALICE, ManaType::Blue, 3), (BOB, ManaType::Red, 2)],
        10,
    );
    let short_id = object(&game, 1).id();
    assert_eq!(game.execution().mana(BOB, ManaType::Red), 2.into());
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: short_id,
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 3)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        game.execution().mana(BOB, ManaType::Red),
        0.into(),
        "Mana Short must empty target player's unspent mana pool; zone={:?}, phase={:?}, pending={:?}",
        object(&game, 1).zone(),
        game.execution().window().phase(),
        game.pending_decision(),
    );
}

#[test]
fn lane_a_wave3_turn_event_query_lowering_and_gameplay() {
    let vocab = Arc::new(test_vocab());

    // 1. Verify A4 + A6 representative cards lower cleanly via ValueExpr::TurnEvent.
    let cases: &[(&str, &str, &str, &str)] = &[
        (
            "Final Punishment",
            "{3}{B}{B}",
            "Sorcery",
            "Target player loses life equal to the damage already dealt to that player this turn.",
        ),
        (
            "Chandra's Incinerator",
            "{5}{R}",
            "Creature — Elemental",
            "This spell costs {X} less to cast, where X is the total amount of noncombat damage dealt to your opponents this turn.\nTrample\nWhenever a source you control deals noncombat damage to an opponent, this creature deals that much damage to target creature or planeswalker that player controls.",
        ),
        (
            "Strefan, Maurer Progenitor",
            "{2}{B}{R}",
            "Legendary Creature — Elf",
            "Flying\nAt the beginning of your end step, create a Blood token for each player who lost life this turn.",
        ),
        (
            "Dream Salvage",
            "{U/B}",
            "Instant",
            "Draw cards equal to the number of cards target opponent discarded this turn.",
        ),
        (
            "Cruel Calculations",
            "{2}{U}",
            "Sorcery",
            "Draw X cards, where X is the number of cards that were put into target player's graveyard from their library this turn.",
        ),
        (
            "Iridescent Hornbeetle",
            "{4}{G}",
            "Creature — Elf",
            "At the beginning of your end step, create a 1/1 green Elf creature token for each +1/+1 counter you've put on creatures under your control this turn.",
        ),
        (
            "Reverse Polarity",
            "{W}{W}",
            "Instant",
            "You gain X life, where X is twice the damage dealt to you so far this turn by artifacts.",
        ),
        (
            "Coalition Relic",
            "{3}",
            "Artifact",
            "{T}: Add one mana of any color.\n{T}: Put a charge counter on this artifact.\nAt the beginning of your first main phase, remove all charge counters from this artifact. Add one mana of any color for each charge counter removed this way.",
        ),
        (
            "Celeborn the Wise",
            "{3}{G}",
            "Legendary Creature — Elf",
            "Whenever you attack with one or more Elves, scry 1.\nWhenever you scry, Celeborn gets +1/+1 until end of turn for each card looked at while scrying this way.",
        ),
        (
            "Sygg, River Cutthroat",
            "{U/B}{U/B}",
            "Legendary Creature — Elf",
            "At the beginning of each end step, if an opponent lost 3 or more life this turn, you may draw a card.",
        ),
        (
            "Ertai's Scorn",
            "{1}{U}{U}",
            "Instant",
            "This spell costs {U} less to cast if an opponent cast two or more spells this turn.\nCounter target spell.",
        ),
        (
            "Prized Amalgam",
            "{1}{U}{B}",
            "Creature — Zombie",
            "Whenever a creature enters, if it entered from your graveyard or you cast it from your graveyard, return this card from your graveyard to the battlefield tapped at the beginning of the next end step.",
        ),
        (
            "Rapid Augmenter",
            "{1}{U}{R}",
            "Creature — Elf",
            "Haste\nWhenever another creature you control enters, if it wasn't cast, put a +1/+1 counter on this creature.",
        ),
        (
            "Nix",
            "{U}",
            "Instant",
            "Counter target spell if no mana was spent to cast it.",
        ),
        (
            "Hellkite Hatchling",
            "{2}{R}{G}",
            "Creature — Dragon",
            "Devour 1\nThis creature has flying and trample if it devoured a creature.",
        ),
        (
            "Ludevic, Necro-Alchemist",
            "{1}{U}{R}",
            "Legendary Creature — Human Wizard",
            "At the beginning of each player's end step, that player may draw a card if a player other than you lost life this turn.",
        ),
    ];
    for &(name, cost, type_line, oracle) in cases {
        let pt = if type_line.contains("Creature") {
            Some(("2", "2"))
        } else {
            None
        };
        let _prog = compile_card(&vocab, name, type_line, Some(cost), pt, oracle);
    }

    // 2. Gameplay: Lightning Bolt deals 3 damage to Bob, then Final Punishment makes Bob lose 3 more life.
    let bolt = compile_card(
        &vocab,
        "Lightning Bolt",
        "Instant",
        Some("{R}"),
        None,
        "Lightning Bolt deals 3 damage to any target.",
    );
    let final_punishment = compile_card(
        &vocab,
        "Final Punishment",
        "Sorcery",
        Some("{3}{B}{B}"),
        None,
        "Target player loses life equal to the damage already dealt to that player this turn.",
    );
    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bolt,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: final_punishment,
            },
        ],
        &[(ALICE, ManaType::Red, 1), (ALICE, ManaType::Black, 5)],
    );
    let bolt_id = object(&game, 1).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: bolt_id,
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(life(&game, BOB), 17.into(), "Bolt should deal 3 to Bob");

    let fp_id = object(&game, 2).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: fp_id,
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 5)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        life(&game, BOB),
        14.into(),
        "Final Punishment should cause Bob to lose 3 life equal to damage dealt to Bob this turn"
    );
}

#[test]
fn lane_b_wave_b4_test_of_faith_prevents_damage_and_adds_plus_one_counters() {
    let vocab = test_vocab();
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let test_of_faith = compile_card(
        &vocab,
        "Test of Faith",
        "Instant",
        Some("{1}{W}"),
        None,
        "Prevent the next 3 damage that would be dealt to target creature this turn. For each 1 damage prevented this way, put a +1/+1 counter on that creature.",
    );
    let bolt = compile_card(
        &vocab,
        "Lightning Bolt",
        "Instant",
        Some("{R}"),
        None,
        "Lightning Bolt deals 3 damage to any target.",
    );

    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: test_of_faith,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bolt,
            },
        ],
        &[(ALICE, ManaType::White, 2), (ALICE, ManaType::Red, 1)],
        10,
    );
    let bear_id = object(&game, 1).id();
    let faith_id = object(&game, 2).id();
    let bolt_id = object(&game, 3).id();

    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: faith_id,
            target: Some(TargetRef::Object(bear_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);

    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: bolt_id,
            target: Some(TargetRef::Object(bear_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);

    assert_eq!(
        object(&game, 1).zone(),
        ObjectZone::Battlefield,
        "Test of Faith must prevent lethal damage to Grizzly Bears"
    );
    assert_eq!(
        game.execution()
            .counters_of_kind(bear_id, spellwake_engine::effects::CounterKind::PlusOne),
        3.into(),
        "Test of Faith must put three +1/+1 counters on the creature for 3 prevented damage"
    );
}

#[test]
fn wave_c4_croaking_counterpart_token_copy_replaces_subtypes_and_pt() {
    let vocab = test_vocab();
    let frog_id = vocab.resolve_label("Frog").expect("Frog in test vocab");
    let elf_id = vocab.resolve_label("Elf").expect("Elf in test vocab");
    let counterpart = compile_card(
        &vocab,
        "Croaking Counterpart",
        "Sorcery",
        Some("{1}{G}{U}"),
        None,
        "Create a token that's a copy of target non-Frog creature, except it's a 1/1 green Frog.\nFlashback {3}{G}{U}",
    );
    let elf = compile_card(
        &vocab,
        "Elvish Warrior",
        "Creature — Elf",
        Some("{G}{G}"),
        Some(("2", "3")),
        "",
    );
    let mut game = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: counterpart,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: elf,
            },
        ],
        &[(ALICE, ManaType::Green, 2), (ALICE, ManaType::Blue, 1)],
    );
    let spell_id = object(&game, 1).id();
    let target_id = object(&game, 2).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell_id,
            target: Some(TargetRef::Object(target_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 2), (ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    let token_ids: Vec<_> = game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Battlefield && o.is_token())
        .map(|o| o.id())
        .collect();
    assert_eq!(token_ids.len(), 1, "should create 1 Frog copy token");
    let tok = game
        .execution()
        .current_characteristics(token_ids[0])
        .expect("token chars")
        .expect("token on battlefield");
    assert!(
        tok.defined.creature_subtypes.contains(&frog_id),
        "token should be a Frog, got {:?}",
        tok.defined.creature_subtypes
    );
    assert!(
        !tok.defined.creature_subtypes.contains(&elf_id),
        "token should replace Elf subtype with Frog, got {:?}",
        tok.defined.creature_subtypes
    );
    let pt = tok.power_toughness.as_ref().expect("token P/T");
    assert_eq!(pt.derived.power, 1.into());
    assert_eq!(pt.derived.toughness, 1.into());
}

#[test]
fn wave_c4_tashas_hideous_laughter_exiles_until_total_mana_value() {
    let vocab = test_vocab();
    let laughter = compile_card(
        &vocab,
        "Tasha's Hideous Laughter",
        "Sorcery",
        Some("{1}{U}{U}"),
        None,
        "Each opponent exiles cards from the top of their library until that player has exiled cards with total mana value 20 or greater.",
    );
    let big_card = compile_card(
        &vocab,
        "Giant Ox",
        "Creature — Giant",
        Some("{5}{G}{G}"),
        Some(("7", "7")),
        "",
    );
    let mut seeds = vec![SeedCard {
        card: CardId(1),
        owner: ALICE,
        destination: ObjectDestination::Hand,
        program: laughter,
    }];
    // Put 5 7-MV cards in Bob's library: 3 cards = MV 21 >= 20, leaving 2 in library!
    for i in 0..5u64 {
        seeds.push(SeedCard {
            card: CardId(10 + i),
            owner: BOB,
            destination: ObjectDestination::LibraryTop,
            program: big_card.clone(),
        });
    }
    let mut game =
        start_game_with_padding(Arc::clone(&vocab), seeds, &[(ALICE, ManaType::Blue, 3)], 0);
    let spell_id = object(&game, 1).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 3)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    let bob_exiled = (10..15u64)
        .filter(|&cid| object(&game, cid).zone() == ObjectZone::Exile)
        .count();
    let bob_lib = (10..15u64)
        .filter(|&cid| object(&game, cid).zone() == ObjectZone::Library(BOB))
        .count();
    assert_eq!(bob_exiled, 3, "should exile 3 cards (total MV 21 >= 20)");
    assert_eq!(
        bob_lib, 2,
        "should leave remaining 2 cards in Bob's library"
    );
}

#[test]
fn wave_c4_exile_all_but_bottom_six_leaves_bottom_cards_in_library() {
    let vocab = test_vocab();
    let excruciator = compile_card(
        &vocab,
        "Doomsday Excruciator",
        "Creature — Demon",
        Some("{B}{B}{B}{B}{B}{B}"),
        Some(("6", "6")),
        "Flying\nWhen this creature enters, if it was cast, each player exiles all but the bottom six cards of their library face down.\nAt the beginning of your upkeep, draw a card.",
    );
    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: excruciator,
        }],
        &[(ALICE, ManaType::Black, 6)],
        10,
    );
    let spell_id = object(&game, 1).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 6)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    // Resolve creature spell -> ETB trigger goes on stack -> resolve ETB trigger
    game = resolve_top(&game);
    game = resolve_top(&game);
    assert_eq!(
        game.execution().window().cards().library(ALICE).len(),
        6,
        "Alice should have exactly 6 cards left in library"
    );
    assert_eq!(
        game.execution().window().cards().library(BOB).len(),
        6,
        "Bob should have exactly 6 cards left in library"
    );
}

#[test]
fn lane_a_wave4_generalized_value_expr_and_world_eval() {
    let vocab = Arc::new(test_vocab());

    let cases: &[(&str, &str, &str, &str)] = &[
        (
            "Wight of Precinct Six",
            "{1}{B}",
            "Creature — Zombie",
            "This creature gets +1/+1 for each creature card in your opponents' graveyards.",
        ),
        (
            "Consuming Aberration",
            "{3}{U}{B}",
            "Creature — Zombie",
            "Consuming Aberration's power and toughness are each equal to the number of cards in your opponents' graveyards.\nWhenever you cast a spell, each opponent reveals cards from the top of their library until they reveal a land card, then puts those cards into their graveyard.",
        ),
        (
            "Allied Strategies",
            "{4}{U}",
            "Sorcery",
            "Domain — Target player draws a card for each basic land type among lands they control.",
        ),
        (
            "Collapsing Borders",
            "{3}{R}",
            "Enchantment",
            "Domain — At the beginning of each player's upkeep, that player gains 1 life for each basic land type among lands they control. Then this enchantment deals 3 damage to that player.",
        ),
        (
            "Mask of Intolerance",
            "{2}",
            "Artifact",
            "At the beginning of each player's upkeep, if there are four or more basic land types among lands that player controls, this artifact deals 3 damage to that player.",
        ),
        (
            "Hundred-Battle Veteran",
            "{3}{B}",
            "Creature — Zombie",
            "As long as there are three or more different kinds of counters among creatures you control, this creature gets +2/+4.\nYou may cast this card from your graveyard. If you do, it enters with a finality counter on it.",
        ),
        (
            "Torture Chamber",
            "{3}",
            "Artifact",
            "At the beginning of your upkeep, put a pain counter on this artifact.\nAt the beginning of your end step, this artifact deals damage to you equal to the number of pain counters on it.\n{1}, {T}, Remove all pain counters from this artifact: This artifact deals damage equal to the number of pain counters removed this way to target creature.",
        ),
        (
            "Armageddon Clock",
            "{6}",
            "Artifact",
            "At the beginning of your upkeep, put a doom counter on this artifact.\nAt the beginning of your draw step, this artifact deals damage equal to the number of doom counters on it to each player.\n{4}: Remove a doom counter from this artifact. Any player may activate this ability but only during any upkeep step.",
        ),
        (
            "Lily Bowen, Raging Grandma",
            "{3}{G}",
            "Legendary Creature — Elf",
            "Vigilance\nLily Bowen enters with two +1/+1 counters on it.\nAt the beginning of your upkeep, double the number of +1/+1 counters on Lily Bowen if its power is 16 or less. Otherwise, remove all but one +1/+1 counter from it and you gain 16 life.",
        ),
        (
            "Gau, Feral Youth",
            "{1}{R}",
            "Legendary Creature — Human",
            "Rage — Whenever Gau attacks, put a +1/+1 counter on it.\nAt the beginning of each end step, if a card left your graveyard this turn, Gau deals damage equal to its power to each opponent.",
        ),
        (
            "Canopy Gargantuan",
            "{5}{G}{G}",
            "Creature — Elf",
            "Flying, ward {2}\nAt the beginning of your upkeep, put a number of +1/+1 counters on each other creature you control equal to that creature's toughness.",
        ),
        (
            "Enchanter's Bane",
            "{1}{R}",
            "Enchantment",
            "At the beginning of your end step, target enchantment deals damage equal to its mana value to its controller unless that player sacrifices it.",
        ),
        (
            "Living Lore",
            "{3}{U}",
            "Creature — Elf",
            "As this creature enters, exile an instant or sorcery card from your graveyard.\nLiving Lore's power and toughness are each equal to the exiled card's mana value.\nWhenever this creature deals combat damage, you may sacrifice it. If you do, you may cast the exiled card without paying its mana cost.",
        ),
        (
            "Sutured Ghoul",
            "{4}{B}{B}{B}",
            "Creature — Zombie",
            "Trample\nAs this creature enters, exile any number of creature cards from your graveyard.\nSutured Ghoul's power is equal to the total power of the exiled cards and its toughness is equal to their total toughness.",
        ),
        (
            "Phyrexian Ingester",
            "{6}{U}",
            "Creature — Elf",
            "Imprint — When this creature enters, you may exile target nontoken creature.\nThis creature gets +X/+Y, where X is the exiled creature card's power and Y is its toughness.",
        ),
        (
            "Drach'Nyen",
            "{4}{B}{R}",
            "Legendary Artifact — Equipment",
            "Echo of the First Murder — When Drach'Nyen enters, exile up to one target creature.\nDaemon Sword — Equipped creature has menace and gets +X/+0, where X is the exiled card's power.\nEquip {2}",
        ),
        (
            "Shapeshifter",
            "{6}",
            "Artifact Creature — Elf",
            "As this creature enters, choose a number between 0 and 7.\nAt the beginning of your upkeep, you may choose a number between 0 and 7.\nShapeshifter's power is equal to the last chosen number and its toughness is equal to 7 minus that number.",
        ),
        (
            "Porcuparrot",
            "{3}{R}",
            "Creature — Elf",
            "Mutate {2}{R}\n{T}: This creature deals X damage to any target, where X is the number of times this creature has mutated.",
        ),
        (
            "Glissa's Retriever",
            "{4}{G}{G}",
            "Creature — Elf",
            "Haste, toxic 3\nThis creature can't be blocked by creatures with power 2 or less.\nCorrupted — When this creature dies, exile it. When you do, return up to X target cards from your graveyard to your hand, where X is the number of opponents who have three or more poison counters.",
        ),
        (
            "_____ Bird Gets the Worm",
            "{2}{W}",
            "Creature — Elf",
            "Flying\nWhen this creature enters, you may put a name sticker on it. You gain X life, where X is the number of unique vowels on that sticker.",
        ),
        (
            "_____ Goblin",
            "{2}{R}",
            "Creature — Goblin",
            "When this creature enters, you may put a name sticker on it. Add {R} for each unique vowel on that sticker.",
        ),
        (
            "_____ Balls of Fire",
            "{3}{R}",
            "Enchantment",
            "When this enchantment enters, you may put a name sticker on it.\nWhenever you put a sticker on this enchantment, it deals damage equal to the number of o's in name stickers on this enchantment to any target.",
        ),
    ];

    for &(name, mana, type_line, oracle) in cases {
        let pt = if type_line.contains("Creature") {
            if oracle.contains("power and toughness are each equal")
                || oracle.contains("power is equal to")
            {
                Some(("*", "*"))
            } else {
                Some(("2", "2"))
            }
        } else {
            None
        };
        let _prog = compile_card(&vocab, name, type_line, Some(mana), pt, oracle);
    }

    // 2. Live gameplay: Allied Strategies counts TARGET player's basic land types, not controller's.
    let allied_prog = compile_card(
        &vocab,
        "Allied Strategies",
        "Sorcery",
        Some("{4}{U}"),
        None,
        "Domain — Target player draws a card for each basic land type among lands they control.",
    );
    let forest_prog = compile_card(&vocab, "Forest", "Basic Land — Forest", None, None, "");
    let island_prog = compile_card(&vocab, "Island", "Basic Land — Island", None, None, "");
    let filler_prog = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );

    let mut seeds = vec![
        SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: allied_prog,
        },
        SeedCard {
            card: CardId(2),
            owner: BOB,
            destination: ObjectDestination::Battlefield { controller: BOB },
            program: forest_prog,
        },
        SeedCard {
            card: CardId(3),
            owner: BOB,
            destination: ObjectDestination::Battlefield { controller: BOB },
            program: island_prog,
        },
    ];
    for id in 10..15 {
        seeds.push(SeedCard {
            card: CardId(id),
            owner: BOB,
            destination: ObjectDestination::LibraryTop,
            program: filler_prog.clone(),
        });
    }

    let mut game = start_game(Arc::clone(&vocab), seeds, &[(ALICE, ManaType::Blue, 5)]);
    let allied_id = object(&game, 1).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: allied_id,
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 5)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        hand_count(&game, BOB),
        2,
        "Allied Strategies targeting Bob (who controls Forest + Island) should make Bob draw 2 cards"
    );
}

#[test]
fn lane_b_w5_companions_b4_b5_statics_lower_cleanly() {
    let vocab = Arc::new(test_vocab());
    let cards = [
        (
            "Lutri, the Spellchaser",
            "Legendary Creature — Elemental",
            Some("{1}{U/R}{U/R}"),
            Some(("3", "2")),
            "Companion — Each nonland card in your starting deck has a different name.\nFlash\nWhen Lutri enters, if you cast it, copy target instant or sorcery spell you control. You may choose new targets for the copy.",
        ),
        (
            "Lurrus of the Dream-Den",
            "Legendary Creature — Cat",
            Some("{1}{W/B}{W/B}"),
            Some(("3", "2")),
            "Companion — Each permanent card in your starting deck has mana value 2 or less.\nLifelink\nOnce during each of your turns, you may cast a permanent spell with mana value 2 or less from your graveyard.",
        ),
        (
            "Yorion, Sky Nomad",
            "Legendary Creature — Bird",
            Some("{3}{W/U}{W/U}"),
            Some(("4", "5")),
            "Companion — Your starting deck contains at least twenty cards more than the minimum deck size.\nFlying\nWhen Yorion enters, exile any number of other nonland permanents you own and control. Return those cards to the battlefield at the beginning of the next end step.",
        ),
        (
            "Jegantha, the Wellspring",
            "Legendary Creature — Elemental",
            Some("{4}{R/G}"),
            Some(("5", "5")),
            "Companion — No card in your starting deck has more than one of the same mana symbol in its mana cost.",
        ),
        (
            "Obosh, the Preypiercer",
            "Legendary Creature — Elemental",
            Some("{3}{B/R}{B/R}"),
            Some(("3", "5")),
            "Companion — Your starting deck contains only cards with odd mana values and land cards.\nIf a source you control with an odd mana value would deal damage to a permanent or player, it deals double that damage to that permanent or player instead.",
        ),
        (
            "Fastbond",
            "Enchantment",
            Some("{G}"),
            None,
            "You may play any number of lands on each of your turns.",
        ),
        (
            "Enhanced Surveillance",
            "Enchantment",
            Some("{1}{U}"),
            None,
            "You may look at an additional two cards each time you surveil.\nExile this enchantment: Shuffle your graveyard into your library.",
        ),
        (
            "Cursed Rack",
            "Artifact",
            Some("{4}"),
            None,
            "As this artifact enters, choose an opponent.\nThe chosen player's maximum hand size is four.",
        ),
        (
            "Midnight Oil",
            "Enchantment",
            Some("{2}{B}{B}"),
            None,
            "This enchantment enters with seven hour counters on it.\nAt the beginning of your draw step, draw an additional card and remove two hour counters from this enchantment.\nYour maximum hand size is equal to the number of hour counters on this enchantment.\nWhenever you discard a card, you lose 1 life.",
        ),
        (
            "Crawlspace",
            "Artifact",
            Some("{3}"),
            None,
            "No more than two creatures can attack you each combat.",
        ),
        (
            "Caverns of Despair",
            "World Enchantment",
            Some("{2}{R}{R}"),
            None,
            "No more than two creatures can attack each combat.\nNo more than two creatures can block each combat.",
        ),
        (
            "Braid of Fire",
            "Enchantment",
            Some("{1}{R}"),
            None,
            "Cumulative upkeep—Add {R}.",
        ),
        (
            "Wall of Shards",
            "Snow Creature — Human",
            Some("{1}{W}"),
            Some(("1", "8")),
            "Defender, flying\nCumulative upkeep—An opponent gains 1 life.",
        ),
        (
            "Teferi Emblem",
            "Enchantment",
            Some("{2}{U}{U}"),
            None,
            "You may activate loyalty abilities of planeswalkers you control on any player's turn any time you could cast an instant.",
        ),
        (
            "Grafdigger's Cage",
            "Artifact",
            Some("{1}"),
            None,
            "Creature cards in graveyards and libraries can't enter the battlefield.\nPlayers can't cast spells from graveyards or libraries.",
        ),
        (
            "Weathered Runestone",
            "Artifact",
            Some("{2}"),
            None,
            "Nonland permanent cards in graveyards and libraries can't enter the battlefield.\nPlayers can't cast spells from graveyards or libraries.",
        ),
        (
            "Bloodthirsty Blade",
            "Artifact — Equipment",
            Some("{2}"),
            None,
            "Equipped creature gets +2/+0 and is goaded.\n{1}: Attach this Equipment to target creature an opponent controls. Activate only as a sorcery.",
        ),
        (
            "Display of Dominance",
            "Instant",
            Some("{1}{G}"),
            None,
            "Choose one —\n• Destroy target blue or black noncreature permanent.\n• Permanents you control can't be the targets of blue or black spells your opponents control this turn.",
        ),
    ];
    for (name, type_line, mana, pt, oracle) in cards {
        let _program = compile_card(&vocab, name, type_line, mana, pt, oracle);
    }
}

#[test]
fn lane_b_w5_fastbond_allows_multiple_land_plays_gameplay() {
    let vocab = Arc::new(test_vocab());
    let fastbond = compile_card(
        &vocab,
        "Fastbond",
        "Enchantment",
        Some("{G}"),
        None,
        "You may play any number of lands on each of your turns.",
    );
    let forest = compile_card(
        &vocab,
        "Forest",
        "Basic Land — Forest",
        None,
        None,
        "{T}: Add {G}.",
    );
    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: fastbond,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: forest.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: forest,
            },
        ],
        &[],
        20,
    );
    let land1 = object(&game, 2).id();
    let land2 = object(&game, 3).id();

    game = advance(&game, ALICE, GameCommand::PlayLand { land: land1 }).into_state();
    game = advance(&game, ALICE, GameCommand::PlayLand { land: land2 }).into_state();

    assert_eq!(object(&game, 2).zone(), ObjectZone::Battlefield);
    assert_eq!(object(&game, 3).zone(), ObjectZone::Battlefield);
}

#[test]
fn wave_c5_moment_of_silence_skips_combat_phase_this_turn() {
    let vocab = test_vocab();
    let moment = compile_card(
        &vocab,
        "Moment of Silence",
        "Instant",
        Some("{W}"),
        None,
        "Target player skips their next combat phase this turn.",
    );
    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: moment,
        }],
        &[(ALICE, ManaType::White, 1)],
        10,
    );
    let spell_id = object(&game, 1).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell_id,
            target: Some(TargetRef::Player(ALICE)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    // Pass priority in PrecombatMain; BeginningCombat (and combat) is skipped -> PostcombatMain!
    game = advance(&game, ALICE, GameCommand::Pass).into_state();
    game = advance(&game, BOB, GameCommand::Pass).into_state();
    assert_eq!(
        game.turn().expect("turn").position().step,
        Step::PostcombatMain,
        "Moment of Silence should skip Alice's combat phase this turn"
    );
}

#[test]
fn wave_c5_the_moment_phases_out_until_source_leaves() {
    let vocab = test_vocab();
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let the_moment = compile_card(
        &vocab,
        "The Moment",
        "Legendary Artifact",
        Some("{2}"),
        None,
        "At the beginning of your upkeep, put a time counter on The Moment.\n{2}, {T}: Untap target creature you control. It phases out until The Moment leaves the battlefield.\n{3}, {T}: Destroy each nonland permanent with mana value less than or equal to the number of time counters on The Moment. Then sacrifice The Moment. Activate only as a sorcery.",
    );
    let tapper = compile_card(
        &vocab,
        "Tapper",
        "Instant",
        Some("{U}"),
        None,
        "Tap target creature.",
    );
    let naturalize = compile_card(
        &vocab,
        "Naturalize",
        "Instant",
        Some("{1}{G}"),
        None,
        "Destroy target artifact or enchantment.",
    );
    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: the_moment,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: naturalize,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: tapper,
            },
        ],
        &[(ALICE, ManaType::Green, 4), (ALICE, ManaType::Blue, 1)],
        10,
    );
    let bear_id = object(&game, 1).id();
    let moment_id = object(&game, 2).id();
    let tap_spell = object(&game, 4).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: tap_spell,
            target: Some(TargetRef::Object(bear_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateAbility {
            source: moment_id,
            ability: first_activated_id(&game, 2),
            target: TargetRef::Object(bear_id),
            payment: pay_mana(&[(ManaType::Green, 2)]),
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert!(
        game.execution()
            .window()
            .cards()
            .phased_out_under(bear_id)
            .is_some(),
        "Bear should be phased out while The Moment is on the battlefield"
    );
    let nat_spell = object(&game, 3).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: nat_spell,
            target: Some(TargetRef::Object(moment_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert!(
        game.execution()
            .window()
            .cards()
            .phased_out_under(bear_id)
            .is_none(),
        "Bear should phase back in when The Moment leaves the battlefield"
    );
}

#[test]
fn lane_a_wave5_world_subject_player_conditions_lower_and_execute() {
    let vocab = test_vocab();

    // 1. Representative Wave A5 (A7) cards compile & validate cleanly through v2_lowering.
    let cases: &[(&str, &str, &str, &str)] = &[
        (
            "Crown-Hunter Hireling",
            "{4}{R}",
            "Creature — Human Warrior",
            "When this creature enters, you become the monarch.\nThis creature can't attack unless defending player is the monarch.",
        ),
        (
            "Gandalf, Friend of the Shire",
            "{3}{U}",
            "Legendary Creature — Human Wizard",
            "Flash\nYou may cast sorcery spells as though they had flash.\nWhenever the Ring tempts you, if you chose a creature other than Gandalf as your Ring-bearer, draw a card.",
        ),
        (
            "Celes, Rune Knight",
            "{1}{R}{W}{B}",
            "Legendary Creature — Human Wizard Knight",
            "When Celes enters, discard any number of cards, then draw that many cards plus one.\nWhenever one or more other creatures you control enter, if one or more of them entered from a graveyard or was cast from a graveyard, put a +1/+1 counter on each creature you control.",
        ),
        (
            "Spiny Starfish",
            "{2}{U}",
            "Creature — Beast",
            "{U}: Regenerate this creature.\nAt the beginning of each end step, if this creature regenerated this turn, create a 0/1 blue Beast creature token for each time it regenerated this turn.",
        ),
        (
            "Adrestia",
            "{2}{U}",
            "Legendary Artifact — Vehicle",
            "Islandwalk\nWhenever Adrestia attacks, if an Assassin crewed it this turn, draw a card. Adrestia becomes an Assassin in addition to its other types until end of turn.\nCrew 1",
        ),
        (
            "Ramses, Assassin Lord",
            "{2}{U}{B}",
            "Legendary Creature — Human Assassin",
            "Deathtouch\nOther Assassins you control get +1/+1.\nWhenever a player loses the game, if they were attacked this turn by an Assassin you controlled, you win the game.",
        ),
        (
            "Suppressor Skyguard",
            "{2}{W}{U}",
            "Creature — Human Knight",
            "Flying\nWhenever a player attacks you, if that player has another opponent who isn't being attacked, prevent all combat damage that would be dealt to you this combat.",
        ),
        (
            "Two-Headed Giant",
            "{2}{R}{R}",
            "Creature — Giant Warrior",
            "Whenever this creature attacks, flip two coins. If both coins come up heads, this creature gains double strike until end of turn. If both coins come up tails, this creature gains menace until end of turn.",
        ),
        (
            "The Ghoul, Gunslinger",
            "{3}{B}",
            "Legendary Creature — Zombie",
            "First strike\nWhenever The Ghoul or another nontoken Zombie or Warrior you control dies, target player gets two rad counters. If that player is you, create a Treasure token.",
        ),
        (
            "Grindstone",
            "{1}",
            "Artifact",
            "{3}, {T}: Target player mills two cards. If two cards that share a color were milled this way, repeat this process.",
        ),
        (
            "Sphinx's Tutelage",
            "{2}{U}",
            "Enchantment",
            "Whenever you draw a card, target opponent mills two cards. If two nonland cards that share a color were milled this way, repeat this process.\n{5}{U}: Draw a card, then discard a card.",
        ),
        (
            "Scalpelexis",
            "{4}{U}",
            "Creature — Beast",
            "Flying\nWhenever this creature deals combat damage to a player, that player exiles the top four cards of their library. If two or more of those cards have the same name, repeat this process.",
        ),
        (
            "Drop of Honey",
            "{G}",
            "Enchantment",
            "At the beginning of your upkeep, destroy the creature with the least power. It can't be regenerated. If two or more creatures are tied for least power, you choose one of them.\nWhen there are no creatures on the battlefield, sacrifice this enchantment.",
        ),
        (
            "Minion of Leshrac",
            "{4}{B}{B}{B}",
            "Creature — Demon",
            "Protection from black\nAt the beginning of your upkeep, this creature deals 5 damage to you unless you sacrifice a creature other than this creature. If this creature deals damage to you this way, tap it.\n{T}: Destroy target creature or land.",
        ),
        (
            "Winnow",
            "{1}{W}",
            "Instant",
            "Destroy target nonland permanent if another permanent with the same name is on the battlefield.\nDraw a card.",
        ),
        (
            "Cobra Trap",
            "{4}{G}{G}",
            "Instant — Trap",
            "If a noncreature permanent under your control was destroyed this turn by a spell or ability an opponent controlled, you may pay {G} rather than pay this spell's mana cost.\nCreate four 1/1 green Snake creature tokens.",
        ),
    ];

    for &(name, mana, type_line, oracle) in cases {
        let pt = if type_line.contains("Creature") || type_line.contains("Vehicle") {
            Some(("2", "2"))
        } else {
            None
        };
        let _prog = compile_card(&vocab, name, type_line, Some(mana), pt, oracle);
    }

    // 2. Live gameplay: Winnow destroys target nonland permanent iff another permanent with the same name is on the battlefield.
    let winnow_prog = compile_card(
        &vocab,
        "Winnow",
        "Instant",
        Some("{1}{W}"),
        None,
        "Destroy target nonland permanent if another permanent with the same name is on the battlefield.\nDraw a card.",
    );
    let bear_prog = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let elf_prog = compile_card(
        &vocab,
        "Llanowar Elves",
        "Creature — Elf Druid",
        Some("{G}"),
        Some(("1", "1")),
        "",
    );

    // Case A: Two Grizzly Bears on the battlefield -> Winnow destroys target Grizzly Bears and draws a card.
    let seeds_dup = vec![
        SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: winnow_prog.clone(),
        },
        SeedCard {
            card: CardId(2),
            owner: BOB,
            destination: ObjectDestination::Battlefield { controller: BOB },
            program: bear_prog.clone(),
        },
        SeedCard {
            card: CardId(3),
            owner: BOB,
            destination: ObjectDestination::Battlefield { controller: BOB },
            program: bear_prog.clone(),
        },
        SeedCard {
            card: CardId(4),
            owner: ALICE,
            destination: ObjectDestination::LibraryTop,
            program: elf_prog.clone(),
        },
    ];
    let mut game = start_game(
        Arc::clone(&vocab),
        seeds_dup,
        &[(ALICE, ManaType::White, 2)],
    );
    let winnow_id = object(&game, 1).id();
    let bear1_id = object(&game, 2).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: winnow_id,
            target: Some(TargetRef::Object(bear1_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert!(
        object(&game, 2).zone() != ObjectZone::Battlefield,
        "Winnow should destroy target Grizzly Bears when another Grizzly Bears is on the battlefield"
    );
    assert_eq!(hand_count(&game, ALICE), 1, "Winnow should draw a card");

    // Case B: Only one Grizzly Bears on the battlefield -> Winnow does NOT destroy it, still draws a card.
    let seeds_unique = vec![
        SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: winnow_prog,
        },
        SeedCard {
            card: CardId(2),
            owner: BOB,
            destination: ObjectDestination::Battlefield { controller: BOB },
            program: bear_prog,
        },
        SeedCard {
            card: CardId(3),
            owner: BOB,
            destination: ObjectDestination::Battlefield { controller: BOB },
            program: elf_prog.clone(),
        },
        SeedCard {
            card: CardId(4),
            owner: ALICE,
            destination: ObjectDestination::LibraryTop,
            program: elf_prog,
        },
    ];
    let mut game = start_game(
        Arc::clone(&vocab),
        seeds_unique,
        &[(ALICE, ManaType::White, 2)],
    );
    let winnow_id = object(&game, 1).id();
    let bear1_id = object(&game, 2).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: winnow_id,
            target: Some(TargetRef::Object(bear1_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert!(
        object(&game, 2).zone() == ObjectZone::Battlefield,
        "Winnow must not destroy target Grizzly Bears when no other permanent shares its name"
    );
    assert_eq!(
        hand_count(&game, ALICE),
        1,
        "Winnow should still draw a card"
    );
}

#[test]
fn wave_c6_worst_fears_controls_opponent_during_next_turn() {
    let vocab = test_vocab();
    let worst_fears = compile_card(
        &vocab,
        "Worst Fears",
        "Sorcery",
        Some("{B}"),
        None,
        "You control target player during that player's next turn. Exile Worst Fears.",
    );
    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: worst_fears,
        }],
        &[(ALICE, ManaType::Black, 1)],
        10,
    );
    assert_eq!(game.execution().effective_controller_of(BOB), BOB);
    let spell_id = object(&game, 1).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell_id,
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(game.execution().effective_controller_of(BOB), BOB);

    // Advance into Bob's next turn.
    let mut steps = 0;
    while game.execution().window().active_player() != BOB && steps < 40 {
        game = pass(&game);
        steps += 1;
    }
    assert_eq!(game.execution().window().active_player(), BOB);
    assert_eq!(
        game.execution().effective_controller_of(BOB),
        ALICE,
        "Alice should control Bob during Bob's next turn"
    );

    // Advance back to Alice's turn: control override clears.
    steps = 0;
    while game.execution().window().active_player() != ALICE && steps < 40 {
        game = pass(&game);
        steps += 1;
    }
    assert_eq!(game.execution().window().active_player(), ALICE);
    assert_eq!(game.execution().effective_controller_of(BOB), BOB);
}

#[test]
fn wave_c6_sphinx_of_the_second_sun_adds_beginning_phase() {
    let mut members: Vec<String> = test_vocab().members().to_vec();
    if !members.iter().any(|m| m == "Sphinx") {
        members.push("Sphinx".to_string());
        members.sort();
    }
    let vocab = Arc::new(
        CreatureTypeVocabulary::new("test".to_string(), [0u8; 32], members).expect("vocab"),
    );
    let sphinx = compile_card(
        &vocab,
        "Sphinx of the Second Sun",
        "Creature — Sphinx",
        Some("{6}{U}{U}"),
        Some(("6", "6")),
        "Flying\nAt the beginning of each of your postcombat main phases, there is an additional beginning phase after this phase.",
    );
    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: sphinx,
        }],
        &[],
        10,
    );
    let start_hand = hand_count(&game, ALICE);
    let mut saw_extra_upkeep = false;
    let mut saw_postcombat_main = false;
    for _ in 0..50 {
        if game.execution().window().active_player() != ALICE {
            break;
        }
        let step = game.turn().expect("turn").position().step;
        if step == Step::PostcombatMain {
            saw_postcombat_main = true;
        } else if saw_postcombat_main && step == Step::Upkeep {
            saw_extra_upkeep = true;
        }
        game = pass(&game);
    }
    assert!(saw_postcombat_main, "should reach postcombat main phase");
    assert!(
        saw_extra_upkeep,
        "Sphinx of the Second Sun should insert an additional beginning phase after postcombat main"
    );
    let end_hand = hand_count(&game, ALICE);
    assert_eq!(
        end_hand,
        start_hand + 1,
        "Alice should draw 1 card during the additional beginning phase's draw step"
    );
}

#[test]
fn lane_b_w6_tail_primitives_compile() {
    let mut members: Vec<String> = test_vocab().members().to_vec();
    for extra in [
        "Avatar",
        "Warrior",
        "Sphinx",
        "Detective",
        "Sliver",
        "Hellion",
        "Samurai",
        "Incarnation",
        "Ogre",
        "Turtle",
        "Gnome",
        "Monk",
        "Fractal",
        "Salamander",
    ] {
        members.push(extra.to_string());
    }
    members.sort();
    members.dedup();
    let vocab = Arc::new(
        CreatureTypeVocabulary::new("test".to_string(), [0u8; 32], members).expect("vocab"),
    );
    let cards = [
        (
            "Runed Halo",
            "Enchantment",
            Some("{W}{W}"),
            None,
            "As this enchantment enters, choose a card name.\nYou have protection from the chosen card name.",
        ),
        (
            "Serra's Emissary",
            "Creature — Angel",
            Some("{4}{W}{W}{W}"),
            Some(("7", "7")),
            "Flying\nAs this creature enters, choose a card type.\nYou and creatures you control have protection from the chosen card type.",
        ),
        (
            "Absolute Virtue",
            "Legendary Creature — Avatar Warrior",
            Some("{6}{W}{U}"),
            Some(("8", "8")),
            "This spell can't be countered.\nFlying\nYou have protection from each of your opponents.",
        ),
        (
            "Nissa, Worldsoul Speaker",
            "Legendary Creature — Elf Druid",
            Some("{3}{G}"),
            Some(("3", "3")),
            "Landfall — Whenever a land you control enters, you get {E}{E}.\nYou may pay eight {E} rather than pay the mana cost for permanent spells you cast.",
        ),
        (
            "Conspiracy Unraveler",
            "Creature — Sphinx Detective",
            Some("{5}{U}{U}"),
            Some(("6", "6")),
            "Flying\nYou may collect evidence 10 rather than pay the mana cost for spells you cast.",
        ),
        (
            "Festival of Embers",
            "Enchantment",
            Some("{4}{R}"),
            None,
            "During your turn, you may cast instant and sorcery spells from your graveyard by paying 1 life in addition to their other costs.\nIf a card or token would be put into your graveyard from anywhere, exile it instead.\n{1}{R}: Sacrifice this enchantment.",
        ),
        (
            "Sliver Gravemother",
            "Legendary Creature — Sliver",
            Some("{W}{U}{B}{R}{G}"),
            Some(("6", "6")),
            "The \"legend rule\" doesn't apply to Slivers you control.\nEach Sliver creature card in your graveyard has encore {X}, where X is its mana value.\nEncore {5}",
        ),
        (
            "Volcano Hellion",
            "Creature — Hellion",
            Some("{2}{R}{R}"),
            Some(("6", "5")),
            "This creature has echo {X}, where X is your life total.\nWhen this creature enters, it deals an amount of damage of your choice to you and target creature. The damage can't be prevented.",
        ),
        (
            "Kentaro, the Smiling Cat",
            "Legendary Creature — Human Samurai",
            Some("{1}{W}"),
            Some(("2", "1")),
            "Bushido 1\nYou may pay {X} rather than pay the mana cost for Samurai spells you cast, where X is that spell's mana value.",
        ),
        (
            "Minthara, Merciless Soul",
            "Legendary Creature — Elf Cleric",
            Some("{2}{W}{B}"),
            Some(("2", "2")),
            "Minthara has ward {X}, where X is the number of experience counters you have.\nAt the beginning of your end step, if a permanent you controlled left the battlefield this turn, you get an experience counter.\nCreatures you control get +1/+0 for each experience counter you have.",
        ),
        (
            "Idris, Soul of the TARDIS",
            "Legendary Creature — Human Incarnation",
            Some("{1}{W}{U}"),
            Some(("2", "2")),
            "Vanishing 3\nImprint — When Idris enters, exile another artifact you control until Idris leaves the battlefield.\nIdris has all activated and triggered abilities of the exiled card and gets +X/+X, where X is the exiled card's mana value.",
        ),
        (
            "Ogre Enforcer",
            "Creature — Ogre",
            Some("{3}{R}{R}"),
            Some(("4", "4")),
            "This creature can't be destroyed by lethal damage unless lethal damage dealt by a single source is marked on it.",
        ),
        (
            "Autumn Willow",
            "Legendary Creature — Avatar",
            Some("{4}{G}{G}"),
            Some(("4", "4")),
            "Shroud\n{G}: Until end of turn, Autumn Willow can be the target of spells and abilities controlled by target player as though it didn't have shroud.",
        ),
        (
            "Ancient Adamantoise",
            "Creature — Turtle",
            Some("{5}{G}{G}{G}"),
            Some(("8", "20")),
            "Vigilance, ward {3}\nDamage isn't removed from this creature during cleanup steps.\nAll damage that would be dealt to you and other permanents you control is dealt to this creature instead.\nWhen this creature dies, exile it and create ten tapped Treasure tokens.",
        ),
        (
            "Lava Burst",
            "Sorcery",
            Some("{X}{R}"),
            None,
            "Lava Burst deals X damage to any target. If Lava Burst would deal damage to a creature, that damage can't be prevented or dealt instead to another permanent or player.",
        ),
        (
            "Hall of Gemstone",
            "World Enchantment",
            Some("{1}{G}{G}"),
            None,
            "At the beginning of each player's upkeep, that player chooses a color. Until end of turn, lands tapped for mana produce mana of the chosen color instead of any other color.",
        ),
        (
            "Johan",
            "Legendary Creature — Human Wizard",
            Some("{3}{R}{G}{W}"),
            Some(("5", "4")),
            "At the beginning of combat on your turn, you may have Johan gain \"Johan can't attack\" until end of combat. If you do, attacking doesn't cause creatures you control to tap this combat if Johan is untapped.",
        ),
        (
            "Lumbering Laundry",
            "Artifact Creature — Golem",
            Some("{5}"),
            Some(("4", "5")),
            "{2}: Until end of turn, you may look at face-down creatures you don't control any time.\nDisguise {5}",
        ),
        (
            "Quarum Trench Gnomes",
            "Creature — Gnome",
            Some("{3}{R}"),
            Some(("1", "1")),
            "{T}: If target Plains is tapped for mana, it produces colorless mana instead of white mana.",
        ),
        (
            "Soulfire Grand Master",
            "Creature — Human Monk",
            Some("{1}{W}"),
            Some(("2", "2")),
            "Lifelink\nInstant and sorcery spells you control have lifelink.\n{2}{U/R}{U/R}: The next time you cast an instant or sorcery spell from your hand this turn, put that card into your hand instead of into your graveyard as it resolves.",
        ),
        (
            "Gluttonous Hellkite",
            "Creature — Dragon",
            Some("{X}{X}{B}{R}{G}"),
            Some(("3", "3")),
            "When you cast this spell, each player sacrifices X creatures. This creature enters with two +1/+1 counters on it for each creature sacrificed this way.\nFlying, trample",
        ),
        (
            "Naya Soulbeast",
            "Creature — Beast",
            Some("{6}{G}{G}"),
            Some(("0", "0")),
            "When you cast this spell, each player reveals the top card of their library. This creature enters with X +1/+1 counters on it, where X is the total mana value of all cards revealed this way.\nTrample",
        ),
        (
            "Runesword",
            "Artifact",
            Some("{6}"),
            None,
            "{3}, {T}: Target attacking creature gets +2/+0 until end of turn. When that creature leaves the battlefield this turn, sacrifice this artifact. If the creature deals damage to a creature this turn, the creature dealt damage can't be regenerated this turn. If a creature dealt damage by the targeted creature would die this turn, exile that creature instead.",
        ),
    ];
    let mut failures = Vec::new();
    for (name, type_line, mana, pt, oracle) in cards {
        let v = Arc::clone(&vocab);
        let res =
            std::panic::catch_unwind(move || compile_card(&v, name, type_line, mana, pt, oracle));
        if res.is_err() {
            failures.push(name.to_string());
        }
    }
    assert!(
        failures.is_empty(),
        "Wave B6 failures ({}/{}): {:?}",
        failures.len(),
        cards.len(),
        failures
    );
}

#[test]
fn lane_b_w6_player_protection_blocks_opponent_targeting_gameplay() {
    let mut members: Vec<String> = test_vocab().members().to_vec();
    for extra in ["Avatar", "Warrior"] {
        members.push(extra.to_string());
    }
    members.sort();
    members.dedup();
    let vocab = Arc::new(
        CreatureTypeVocabulary::new("test".to_string(), [0u8; 32], members).expect("vocab"),
    );
    let absolute_virtue = compile_card(
        &vocab,
        "Absolute Virtue",
        "Legendary Creature — Avatar Warrior",
        Some("{6}{W}{U}"),
        Some(("8", "8")),
        "This spell can't be countered.\nFlying\nYou have protection from each of your opponents.",
    );
    let bolt = compile_card(
        &vocab,
        "Lightning Bolt",
        "Instant",
        Some("{R}"),
        None,
        "Lightning Bolt deals 3 damage to any target.",
    );
    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: absolute_virtue,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bolt,
            },
        ],
        &[(ALICE, ManaType::Red, 1)],
        20,
    );
    let bolt_obj = object(&game, 2).id();
    let err = game.advance(GameInput {
        basis: game.basis().clone(),
        actor: ALICE,
        command: GameCommand::CastWithResources {
            spell: bolt_obj,
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..CastingPayment::default()
            },
        },
    });
    assert!(
        err.is_err(),
        "Opponent spell must not be able to target player with protection from opponents"
    );
    // Targeting self (not an opponent of BOB) is still legal for ALICE.
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: bolt_obj,
            target: Some(TargetRef::Player(ALICE)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    assert_eq!(object(&game, 2).zone(), ObjectZone::Stack);
}

#[test]
fn lane_a_wave_a7_fiery_bombardment_chroma_sacrificed_creature_deals_red_symbol_damage() {
    let vocab = Arc::new(
        CreatureTypeVocabulary::new("test".to_string(), [0u8; 32], vec!["Goblin".to_string()])
            .expect("vocab"),
    );
    let bombardment = compile_card(
        &vocab,
        "Fiery Bombardment",
        "Enchantment",
        Some("{1}{R}"),
        None,
        "Chroma — {2}, Sacrifice a creature: This enchantment deals damage to any target equal to the number of red mana symbols in the sacrificed creature's mana cost.",
    );
    let triple_red = compile_card(
        &vocab,
        "Goblin Chainwhirler",
        "Creature — Goblin",
        Some("{R}{R}{R}"),
        Some(("3", "3")),
        "",
    );
    let game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bombardment,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: triple_red,
            },
        ],
        &[(ALICE, ManaType::Red, 2)],
        10,
    );
    let start_life = life(&game, BOB);
    let act = advance(
        &game,
        ALICE,
        GameCommand::ActivateWithCostObjects {
            source: object(&game, 1).id(),
            ability: first_activated_id(&game, 1),
            granting_effect: None,
            target: Some(TargetRef::Player(BOB)),
            objects: vec![object(&game, 2).id()],
            payment: pay_mana(&[(ManaType::Red, 2)]),
        },
    )
    .into_state();
    assert_eq!(object(&act, 2).zone(), ObjectZone::Graveyard(ALICE));
    let after = resolve_top(&act);
    assert_eq!(
        life(&after, BOB),
        start_life.minus(&3.into()),
        "Fiery Bombardment should deal 3 damage for {{R}}{{R}}{{R}} sacrificed creature"
    );
}

#[test]
fn wave_c8_balance_equalizes_lands_creatures_and_hands() {
    let vocab = Arc::new(test_vocab());
    let balance = compile_card(
        &vocab,
        "Balance",
        "Sorcery",
        Some("{1}{W}"),
        None,
        "Each player chooses a number of lands they control equal to the number of lands controlled by the player who controls the fewest, then sacrifices the rest. Players discard cards and sacrifice creatures the same way.",
    );
    let plains = compile_card(
        &vocab,
        "Plains",
        "Basic Land — Plains",
        None,
        None,
        "{T}: Add {W}.",
    );
    let bears = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let filler = compile_card(
        &vocab,
        "Cancel",
        "Instant",
        Some("{1}{U}{U}"),
        None,
        "Counter target spell.",
    );

    // Alice: 3 Plains, 2 Bears, 3 cards in hand (Balance + 2 fillers -> 2 fillers left after casting Balance).
    // Bob:   1 Plains, 0 Bears, 1 card in hand.
    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: balance,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: plains.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: plains.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: plains.clone(),
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bears.clone(),
            },
            SeedCard {
                card: CardId(6),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bears,
            },
            SeedCard {
                card: CardId(7),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: filler.clone(),
            },
            SeedCard {
                card: CardId(8),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: filler.clone(),
            },
            SeedCard {
                card: CardId(9),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: plains,
            },
            SeedCard {
                card: CardId(10),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: filler,
            },
        ],
        &[(ALICE, ManaType::White, 2)],
        20,
    );

    let balance_id = object(&game, 1).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: balance_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 2)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    game = advance(&game, ALICE, GameCommand::Pass).into_state();
    game = advance(&game, BOB, GameCommand::Pass).into_state();

    let mut steps = 0usize;
    while let Some(decision) = game.pending_decision() {
        steps += 1;
        assert!(steps < 16, "too many Balance prompts");
        match decision.frame() {
            RuleFrame::PromptChoice(frame) => match &frame.domain {
                spellwake_engine::toolbox::ResolvedPromptDomain::Objects {
                    candidates,
                    min,
                    ..
                } => {
                    let keep: Vec<_> = candidates.iter().take(*min).copied().collect();
                    game = reply(
                        &game,
                        DecisionReply::PromptChoice(PromptChoiceReply::Objects(keep)),
                    );
                }
                other => panic!("unexpected Balance prompt domain: {other:?}"),
            },
            other => panic!("unexpected Balance decision: {other:?}"),
        }
    }

    let alice_lands = [2u64, 3, 4]
        .into_iter()
        .filter(|&c| object(&game, c).zone() == ObjectZone::Battlefield)
        .count();
    let alice_creatures = [5u64, 6]
        .into_iter()
        .filter(|&c| object(&game, c).zone() == ObjectZone::Battlefield)
        .count();
    let alice_hand = [7u64, 8]
        .into_iter()
        .filter(|&c| object(&game, c).zone() == ObjectZone::Hand(ALICE))
        .count();
    assert_eq!(alice_lands, 1, "Alice must keep 1 land to match Bob");
    assert_eq!(
        alice_creatures, 0,
        "Alice must sacrifice all creatures to match Bob's 0"
    );
    assert_eq!(
        alice_hand, 1,
        "Alice must discard down to 1 card to match Bob"
    );
    assert_eq!(
        object(&game, 9).zone(),
        ObjectZone::Battlefield,
        "Bob keeps his 1 land"
    );
    assert_eq!(
        object(&game, 10).zone(),
        ObjectZone::Hand(BOB),
        "Bob keeps his 1 card in hand"
    );
}

#[test]
fn wave_c8_well_of_lost_dreams_bounded_optional_pay_x_draws_x_cards() {
    let vocab = Arc::new(test_vocab());
    let well = compile_card(
        &vocab,
        "Well of Lost Dreams",
        "Artifact",
        Some("{4}"),
        None,
        "Whenever you gain life, you may pay {X}, where X is less than or equal to the amount of life you gained. If you do, draw X cards.",
    );
    let blessing = compile_card(
        &vocab,
        "Chaplain's Blessing",
        "Sorcery",
        Some("{W}"),
        None,
        "You gain 5 life.",
    );

    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: well,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: blessing,
            },
        ],
        &[(ALICE, ManaType::White, 3)],
        20,
    );

    let hand_before = hand_count(&game, ALICE);
    let blessing_id = object(&game, 2).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: blessing_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    // Resolve Chaplain's Blessing (queues Well of Lost Dreams trigger).
    game = resolve_top(&game);
    assert_eq!(life(&game, ALICE), 25.into(), "Alice should gain 5 life");

    // Resolve Well of Lost Dreams trigger: choose X = 2 (bounded by max = 5), then pay {2}.
    game = advance(&game, ALICE, GameCommand::Pass).into_state();
    game = advance(&game, BOB, GameCommand::Pass).into_state();

    let mut saw_number = false;
    let mut saw_mana = false;
    while let Some(decision) = game.pending_decision() {
        match decision.frame() {
            RuleFrame::PromptChoice(frame) => match &frame.domain {
                spellwake_engine::toolbox::ResolvedPromptDomain::Number { max, .. } => {
                    assert_eq!(*max, 5.into(), "X max bound must equal life gained (5)");
                    saw_number = true;
                    game = reply(
                        &game,
                        DecisionReply::PromptChoice(PromptChoiceReply::Number(2.into())),
                    );
                }
                other => panic!("unexpected Well of Lost Dreams prompt domain: {other:?}"),
            },
            RuleFrame::ResolutionPayment(_) => {
                saw_mana = true;
                game = reply(
                    &game,
                    DecisionReply::ResolutionPayment(
                        spellwake_engine::effects::ResolutionPaymentReply::Pay(
                            pay_mana(&[(ManaType::White, 2)]).unwrap(),
                        ),
                    ),
                );
            }
            other => panic!("unexpected Well of Lost Dreams decision: {other:?}"),
        }
    }
    assert!(saw_number, "expected ChooseNumber prompt for bounded X");
    assert!(saw_mana, "expected ResolutionPayment prompt for {{X}}");
    // Cast 1 spell (-1) and drew 2 cards (+2) => net +1 card in hand.
    assert_eq!(
        hand_count(&game, ALICE),
        hand_before + 1,
        "Alice should draw X = 2 cards after paying {{2}}"
    );
}

#[test]
fn lane_a_wave_a8_bat_colony_cave_mana_creates_bat_tokens() {
    let vocab = Arc::new(
        CreatureTypeVocabulary::new("test".to_string(), [0u8; 32], vec!["Bat".to_string()])
            .expect("vocab"),
    );
    let bat_colony = compile_card(
        &vocab,
        "Bat Colony",
        "Enchantment",
        Some("{2}{W}"),
        None,
        "When this enchantment enters, create a 1/1 black Bat creature token with flying for each mana from a Cave spent to cast it.",
    );
    let cave1 = compile_card(
        &vocab,
        "Hidden Courtyard",
        "Land — Cave",
        None,
        None,
        "{T}: Add {W}.",
    );
    let cave2 = compile_card(
        &vocab,
        "Captivating Cave",
        "Land — Cave",
        None,
        None,
        "{T}: Add {C}.",
    );
    let plains = compile_card(
        &vocab,
        "Plains",
        "Basic Land — Plains",
        None,
        None,
        "{T}: Add {W}.",
    );
    let game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bat_colony,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: cave1,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: cave2,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: plains,
            },
        ],
        &[],
        10,
    );
    let mana_id = |g: &GameState, card: u64| {
        let id = object(g, card).id();
        g.execution().copiable_program(id).expect("program").mana[0].id
    };
    let after_c1 = advance(
        &game,
        ALICE,
        GameCommand::ActivateMana {
            source: object(&game, 2).id(),
            ability: spellwake_engine::mana::ManaAbilityRef::Printed(mana_id(&game, 2)),
        },
    )
    .into_state();
    let after_c2 = advance(
        &after_c1,
        ALICE,
        GameCommand::ActivateMana {
            source: object(&after_c1, 3).id(),
            ability: spellwake_engine::mana::ManaAbilityRef::Printed(mana_id(&after_c1, 3)),
        },
    )
    .into_state();
    let after_p = advance(
        &after_c2,
        ALICE,
        GameCommand::ActivateMana {
            source: object(&after_c2, 4).id(),
            ability: spellwake_engine::mana::ManaAbilityRef::Printed(mana_id(&after_c2, 4)),
        },
    )
    .into_state();
    let cast = advance(
        &after_p,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&after_p, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 2), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let entered = resolve_top(&cast);
    let mut after_etb = resolve_top(&entered);
    if let Some(pending) = after_etb.pending_decision()
        && let spellwake_engine::game::RuleFrame::TimestampOrder(order) = pending.frame()
    {
        let ids = order.members().iter().map(|m| m.member).collect();
        after_etb = reply(&after_etb, DecisionReply::TimestampOrder(ids));
    }
    let bat_tokens = after_etb
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| {
            o.zone() == ObjectZone::Battlefield && o.controller() == Some(ALICE) && o.is_token()
        })
        .count();
    assert_eq!(
        bat_tokens, 2,
        "Bat Colony should create exactly 2 Bat tokens for 2 Cave mana spent to cast it"
    );
}

#[test]
fn wave_c9_grim_contest_and_blood_lust_live_gameplay() {
    let vocab = test_vocab();
    let turtle = compile_card(
        &vocab,
        "Horned Turtle",
        "Creature \u{2014} Beast",
        Some("{2}{U}"),
        Some(("1", "4")),
        "",
    );
    let giant = compile_card(
        &vocab,
        "Hill Giant",
        "Creature \u{2014} Goblin",
        Some("{3}{R}"),
        Some(("4", "3")),
        "",
    );
    let bears = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let grim_contest = compile_card(
        &vocab,
        "Grim Contest",
        "Instant",
        Some("{1}{B}{G}"),
        None,
        "Choose target creature you control and target creature an opponent controls. Each of those creatures deals damage equal to its toughness to the other.",
    );
    let blood_lust = compile_card(
        &vocab,
        "Blood Lust",
        "Instant",
        Some("{1}{R}"),
        None,
        "If target creature has toughness 5 or greater, it gets +4/-4 until end of turn. Otherwise, it gets +4/-X until end of turn, where X is its toughness minus 1.",
    );

    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: turtle,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: giant,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bears,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: grim_contest,
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: blood_lust,
            },
        ],
        &[
            (ALICE, ManaType::Black, 1),
            (ALICE, ManaType::Green, 1),
            (ALICE, ManaType::Red, 2),
            (ALICE, ManaType::Colourless, 2),
        ],
        20,
    );

    // 1. Cast Grim Contest targeting Alice's 1/4 Turtle (#1) and Bob's 4/3 Giant (#2).
    let turtle_id = object(&game, 1).id();
    let giant_id = object(&game, 2).id();
    let bears_id = object(&game, 3).id();
    let grim_id = object(&game, 4).id();
    let blood_id = object(&game, 5).id();

    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: grim_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[
                    (ManaType::Black, 1),
                    (ManaType::Green, 1),
                    (ManaType::Colourless, 1),
                ]),
                slot_targets: vec![
                    vec![TargetRef::Object(turtle_id)],
                    vec![TargetRef::Object(giant_id)],
                ],
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);

    assert_eq!(
        object(&game, 2).zone(),
        ObjectZone::Graveyard(BOB),
        "Grim Contest: 1/4 Turtle must deal 4 (toughness) damage to 4/3 Giant and kill it"
    );
    assert_eq!(
        object(&game, 1).zone(),
        ObjectZone::Battlefield,
        "Grim Contest: 4/3 Giant deals 3 (toughness) damage to 1/4 Turtle, which survives"
    );

    // 2. Cast Blood Lust on Alice's 2/2 Grizzly Bears (#3): toughness < 5 => X = 1 => +4/-1 => 6/1!
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: blood_id,
            target: Some(TargetRef::Object(bears_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1), (ManaType::Colourless, 1)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);

    assert_eq!(
        object(&game, 3).zone(),
        ObjectZone::Battlefield,
        "Blood Lust on 2/2 Bears must leave it alive at 6/1"
    );
    let chars = game
        .execution()
        .current_characteristics(bears_id)
        .expect("chars")
        .expect("present");
    let pt = chars.power_toughness.expect("Bears P/T");
    assert_eq!(pt.derived.power, 6.into(), "Blood Lust must give +4 power");
    assert_eq!(
        pt.derived.toughness,
        1.into(),
        "Blood Lust on toughness 2 must give -(2-1) = -1 toughness"
    );
}

#[test]
fn wave_c9_sunbringers_touch_dynamic_bolster_x_live_gameplay() {
    let vocab = test_vocab();
    let bears = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let centaur = compile_card(
        &vocab,
        "Centaur Courser",
        "Creature \u{2014} Beast",
        Some("{2}{G}"),
        Some(("3", "4")),
        "",
    );
    let filler1 = compile_card(
        &vocab,
        "Forest",
        "Basic Land \u{2014} Forest",
        None,
        None,
        "",
    );
    let filler2 = compile_card(
        &vocab,
        "Forest",
        "Basic Land \u{2014} Forest",
        None,
        None,
        "",
    );
    let filler3 = compile_card(
        &vocab,
        "Forest",
        "Basic Land \u{2014} Forest",
        None,
        None,
        "",
    );
    let sunbringers_touch = compile_card(
        &vocab,
        "Sunbringer's Touch",
        "Sorcery",
        Some("{2}{G}{G}"),
        None,
        "Bolster X, where X is the number of cards in your hand. Each creature you control with a +1/+1 counter on it gains trample until end of turn.",
    );

    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bears,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: centaur,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: filler1,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: filler2,
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: filler3,
            },
            SeedCard {
                card: CardId(6),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: sunbringers_touch,
            },
        ],
        &[(ALICE, ManaType::Green, 4)],
        20,
    );

    let bears_id = object(&game, 1).id();
    let touch_id = object(&game, 6).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: touch_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 4)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert!(
        game.pending_decision().is_none(),
        "unexpected pending decision: {:?}",
        game.pending_decision()
    );
    let chars = game
        .execution()
        .current_characteristics(bears_id)
        .expect("chars")
        .expect("present");
    let pt = chars.power_toughness.expect("bolstered Bears P/T");
    assert_eq!(
        pt.derived.power,
        5.into(),
        "Bolster 3 must put 3 +1/+1 counters on 2/2 Bears => 5 power"
    );
    assert_eq!(
        pt.derived.toughness,
        5.into(),
        "Bolster 3 must put 3 +1/+1 counters on 2/2 Bears => 5 toughness"
    );
    assert!(
        chars
            .keywords
            .contains(&spellwake_engine::characteristics::KeywordAbility::Trample),
        "Sunbringer's Touch must grant trample to the bolstered creature"
    );
}

#[test]
fn lane_b_wave_b8_primitive_etchings_inline_draw_reflexive_trigger() {
    let vocab = test_vocab();
    let etchings = compile_card(
        &vocab,
        "Primitive Etchings",
        "Enchantment",
        Some("{2}{G}{G}"),
        None,
        "Reveal the first card you draw each turn. Whenever you reveal a creature card this way, draw a card.",
    );
    let cantrip = compile_card(
        &vocab,
        "Optless Draw",
        "Sorcery",
        Some("{U}"),
        None,
        "Draw a card.",
    );
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let forest = compile_card(
        &vocab,
        "Forest",
        "Basic Land — Forest",
        None,
        None,
        "{T}: Add {G}.",
    );

    // LibraryTop pushes onto the top of the library, so seed Forest first, then Grizzly Bears on top.
    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: etchings,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: cantrip,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: forest,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: bear,
            },
        ],
        &[(ALICE, ManaType::Blue, 1)],
        0,
    );

    let cantrip_id = object(&game, 2).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: cantrip_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();

    // Resolve cantrip: Primitive Etchings replaces the first draw with Draw + Reveal + ReflexiveTrigger.
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 4).zone(),
        ObjectZone::Hand(ALICE),
        "first drawn card (Grizzly Bears) should be in Alice's hand"
    );
    assert_eq!(
        game.execution().window().entries().len(),
        1,
        "revealing a creature card via Primitive Etchings must queue its reflexive draw trigger"
    );

    // Resolve the reflexive trigger -> draws Forest too.
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 3).zone(),
        ObjectZone::Hand(ALICE),
        "resolving Primitive Etchings' reflexive trigger must draw the second card (Forest)"
    );
    assert_eq!(
        hand_count(&game, ALICE),
        2,
        "Alice should hold both Grizzly Bears and Forest"
    );
}

#[test]
fn lane_b_wave_b8_champion_behold_exile_and_ltb_return() {
    let vocab = test_vocab();
    let champion = compile_card(
        &vocab,
        "Champions of the Perfect",
        "Creature — Elf Warrior",
        Some("{3}{G}"),
        Some(("6", "6")),
        "As an additional cost to cast this spell, behold an Elf and exile it. (Exile an Elf you control or an Elf card from your hand.)\nWhenever you cast a creature spell, draw a card.\nWhen this creature leaves the battlefield, return the exiled card to its owner's hand.",
    );
    let elf = compile_card(
        &vocab,
        "Llanowar Scout",
        "Creature — Elf",
        Some("{G}"),
        Some(("1", "1")),
        "",
    );
    let murder = compile_card(
        &vocab,
        "Murder",
        "Instant",
        Some("{1}{B}{B}"),
        None,
        "Destroy target creature.",
    );

    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: champion,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: elf,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: murder,
            },
        ],
        &[(ALICE, ManaType::Green, 4), (ALICE, ManaType::Black, 3)],
        0,
    );

    let champ_id = object(&game, 1).id();
    let elf_id = object(&game, 2).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: champ_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 4)]),
                objects: vec![CastResource::ExtraCost(elf_id)],
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    assert_eq!(
        object(&game, 2).zone(),
        ObjectZone::Exile,
        "beholding and exiling an Elf from hand as an additional cast cost must exile it"
    );

    // Resolve Champions of the Perfect onto the battlefield (links the exiled Elf).
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 1).zone(),
        ObjectZone::Battlefield,
        "Champions of the Perfect should enter the battlefield"
    );

    // Destroy Champions of the Perfect -> its LTB trigger returns the exiled Elf to Alice's hand.
    let champ_bf_id = object(&game, 1).id();
    let murder_id = object(&game, 3).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: murder_id,
            target: Some(TargetRef::Object(champ_bf_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 3)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 1).zone(),
        ObjectZone::Graveyard(ALICE),
        "Murder must destroy Champions of the Perfect"
    );
    assert_eq!(
        game.execution().window().entries().len(),
        1,
        "Champions of the Perfect leaving the battlefield must queue its return trigger"
    );
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 2).zone(),
        ObjectZone::Hand(ALICE),
        "Champions of the Perfect LTB trigger must return the beheld-and-exiled Elf to Alice's hand"
    );
}

#[test]
fn wave_c10_guidelight_matrix_saddles_target_mount_end_to_end() {
    let mut members: Vec<String> = test_vocab().members().to_vec();
    for extra in ["Horse", "Mount"] {
        if !members.iter().any(|m| m == extra) {
            members.push(extra.to_string());
        }
    }
    members.sort();
    let vocab = Arc::new(
        CreatureTypeVocabulary::new("test".to_string(), [0u8; 32], members).expect("vocab"),
    );
    let matrix = compile_card(
        &vocab,
        "Guidelight Matrix",
        "Artifact",
        Some("{2}"),
        None,
        "When this artifact enters, draw a card.\n{2}, {T}: Target Mount you control becomes saddled until end of turn. Activate only as a sorcery.\n{2}, {T}: Target Vehicle you control becomes an artifact creature until end of turn.",
    );
    let mount = compile_card(
        &vocab,
        "Trained Steed",
        "Creature — Horse Mount",
        Some("{1}{W}"),
        Some(("2", "2")),
        "",
    );

    let game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: matrix,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: mount,
            },
        ],
        &[(ALICE, ManaType::Colourless, 2)],
        20,
    );

    let matrix_id = object(&game, 1).id();
    let mount_id = object(&game, 2).id();
    let before = game
        .execution()
        .current_characteristics(mount_id)
        .expect("chars")
        .expect("present");
    assert!(!before.saddled, "Mount should not start saddled");

    let game = advance(
        &game,
        ALICE,
        GameCommand::ActivateAbility {
            source: matrix_id,
            ability: first_activated_id(&game, 1),
            target: TargetRef::Object(mount_id),
            payment: pay_mana(&[(ManaType::Colourless, 2)]),
        },
    )
    .into_state();
    let game = resolve_top(&game);
    assert!(
        game.pending_decision().is_none(),
        "unexpected pending decision: {:?}",
        game.pending_decision()
    );
    let after = game
        .execution()
        .current_characteristics(mount_id)
        .expect("chars")
        .expect("present");
    assert!(
        after.saddled,
        "Guidelight Matrix must mark target Mount saddled until end of turn"
    );
}

#[test]
fn wave_c10_samite_elder_grants_protection_from_each_of_targets_colors() {
    let mut members: Vec<String> = test_vocab().members().to_vec();
    for extra in ["Human", "Cleric", "Knight", "Bear"] {
        if !members.iter().any(|m| m == extra) {
            members.push(extra.to_string());
        }
    }
    members.sort();
    let vocab = Arc::new(
        CreatureTypeVocabulary::new("test".to_string(), [0u8; 32], members).expect("vocab"),
    );
    let elder = compile_card(
        &vocab,
        "Samite Elder",
        "Creature — Human Cleric",
        Some("{2}{W}"),
        Some(("1", "2")),
        "Haste\n{T}: Choose target permanent you control. Creatures you control gain protection from each of that permanent's colors until end of turn.",
    );
    let boros_knight = compile_card(
        &vocab,
        "Boros Knight",
        "Creature — Human Knight",
        Some("{R}{W}"),
        Some(("2", "2")),
        "",
    );
    let bears = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );

    let game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: elder,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: boros_knight,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bears,
            },
        ],
        &[],
        20,
    );

    let elder_id = object(&game, 1).id();
    let knight_id = object(&game, 2).id();
    let bears_id = object(&game, 3).id();

    let game = advance(
        &game,
        ALICE,
        GameCommand::ActivateAbility {
            source: elder_id,
            ability: first_activated_id(&game, 1),
            target: TargetRef::Object(knight_id),
            payment: None,
        },
    )
    .into_state();
    let game = resolve_top(&game);
    assert!(
        game.pending_decision().is_none(),
        "unexpected pending decision: {:?}",
        game.pending_decision()
    );
    let bears_chars = game
        .execution()
        .current_characteristics(bears_id)
        .expect("chars")
        .expect("present");
    use spellwake_engine::characteristics::KeywordAbility;
    assert!(
        bears_chars
            .keywords
            .contains(&KeywordAbility::ProtectionFromWhite),
        "Samite Elder must grant Protection from White from R/W target"
    );
    assert!(
        bears_chars
            .keywords
            .contains(&KeywordAbility::ProtectionFromRed),
        "Samite Elder must grant Protection from Red from R/W target"
    );
    assert!(
        !bears_chars
            .keywords
            .contains(&KeywordAbility::ProtectionFromBlue)
            && !bears_chars
                .keywords
                .contains(&KeywordAbility::ProtectionFromBlack)
            && !bears_chars
                .keywords
                .contains(&KeywordAbility::ProtectionFromGreen),
        "Samite Elder must not grant protection from colors the target does not have"
    );
}

#[test]
fn lane_a_wave_a9_ability_source_mana_provenance_triggers_only_for_own_mana() {
    let vocab = Arc::new(
        CreatureTypeVocabulary::new(
            "test".to_string(),
            [0u8; 32],
            vec![
                "Cat".to_string(),
                "Gnome".to_string(),
                "Human".to_string(),
                "Soldier".to_string(),
            ],
        )
        .expect("vocab"),
    );
    let barracks = compile_card(
        &vocab,
        "Barracks of the Thousand",
        "Legendary Artifact Land",
        None,
        None,
        "{T}: Add {W}.\nWhenever you cast an artifact or creature spell using mana produced by Barracks of the Thousand, create a white Gnome Soldier artifact creature token with \"This token's power and toughness are each equal to the number of artifacts and/or creatures you control.\"",
    );
    let plains = compile_card(
        &vocab,
        "Plains",
        "Basic Land — Plains",
        None,
        None,
        "{T}: Add {W}.",
    );
    let bear = compile_card(
        &vocab,
        "Savannah Lions",
        "Creature — Cat",
        Some("{W}"),
        Some(("2", "1")),
        "",
    );
    let bear2 = compile_card(
        &vocab,
        "Elite Vanguard",
        "Creature — Human Soldier",
        Some("{W}"),
        Some(("2", "1")),
        "",
    );

    let game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bear,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bear2,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: barracks,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: plains,
            },
        ],
        &[],
        10,
    );
    let mana_id = |g: &GameState, card: u64| {
        let id = object(g, card).id();
        g.execution().copiable_program(id).expect("program").mana[0].id
    };

    // 1. Cast Savannah Lions using mana from a plain Plains -> Barracks should NOT trigger.
    let after_plains = advance(
        &game,
        ALICE,
        GameCommand::ActivateMana {
            source: object(&game, 4).id(),
            ability: spellwake_engine::mana::ManaAbilityRef::Printed(mana_id(&game, 4)),
        },
    )
    .into_state();
    let cast1 = advance(
        &after_plains,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&after_plains, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let after_cast1 = resolve_top(&cast1);
    let tokens_after_plains = after_cast1
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| {
            o.zone() == ObjectZone::Battlefield && o.controller() == Some(ALICE) && o.is_token()
        })
        .count();
    assert_eq!(
        tokens_after_plains, 0,
        "Barracks of the Thousand must not trigger when cast using mana from a different source"
    );

    // 2. Cast Elite Vanguard using mana produced by Barracks of the Thousand -> MUST trigger and create 1 Gnome Soldier token.
    let after_barracks = advance(
        &after_cast1,
        ALICE,
        GameCommand::ActivateMana {
            source: object(&after_cast1, 3).id(),
            ability: spellwake_engine::mana::ManaAbilityRef::Printed(mana_id(&after_cast1, 3)),
        },
    )
    .into_state();
    let cast2 = advance(
        &after_barracks,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&after_barracks, 2).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let after_trig = resolve_top(&cast2);
    let after_cast2 = resolve_top(&after_trig);
    let tokens_after_barracks = after_cast2
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| {
            o.zone() == ObjectZone::Battlefield && o.controller() == Some(ALICE) && o.is_token()
        })
        .count();
    assert_eq!(
        tokens_after_barracks, 1,
        "Barracks of the Thousand should create 1 Gnome Soldier token when mana it produced was spent to cast a creature spell"
    );
}

#[test]
fn wave_b9_filtered_enters_suppression_and_filtered_legend_rule() {
    let vocab = test_vocab();
    // Doorkeeper Thrull: "Artifacts and creatures entering don't cause abilities to trigger."
    let doorkeeper = compile_card(
        &vocab,
        "Doorkeeper Thrull",
        "Creature \u{2014} Human",
        Some("{1}{W}"),
        Some(("1", "2")),
        "Flash\nFlying\nArtifacts and creatures entering don't cause abilities to trigger.",
    );
    let etb_creature = compile_card(
        &vocab,
        "Soul Warden Test",
        "Creature \u{2014} Human",
        Some("{W}"),
        Some(("1", "1")),
        "When this creature enters, you gain 3 life.",
    );
    let etb_enchantment = compile_card(
        &vocab,
        "Blessed Aura Test",
        "Enchantment",
        Some("{W}"),
        None,
        "When this enchantment enters, you gain 3 life.",
    );
    // Council of Reeds: "The \"legend rule\" doesn't apply to creatures you control."
    let council = compile_card(
        &vocab,
        "Council of Reeds",
        "Legendary Creature \u{2014} Wizard",
        Some("{2}{U}"),
        Some(("2", "2")),
        "The \"legend rule\" doesn't apply to creatures you control.",
    );
    let legend_bear = compile_card(
        &vocab,
        "Isamaru Test",
        "Legendary Creature \u{2014} Bear",
        Some("{W}"),
        Some(("2", "2")),
        "",
    );

    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: doorkeeper,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: etb_creature,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: etb_enchantment,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: council,
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: legend_bear.clone(),
            },
            SeedCard {
                card: CardId(6),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: legend_bear,
            },
        ],
        &[(ALICE, ManaType::White, 4)],
        0,
    );

    // 1. Cast creature with ETB life gain -> Doorkeeper Thrull suppresses its trigger.
    let etb_c_id = object(&game, 2).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: etb_c_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(object(&game, 2).zone(), ObjectZone::Battlefield);
    assert_eq!(
        game.execution().window().entries().len(),
        0,
        "Doorkeeper Thrull must suppress creature ETB trigger"
    );
    assert_eq!(life(&game, ALICE), 20.into());

    // 2. Cast enchantment with ETB life gain -> NOT suppressed by Doorkeeper Thrull.
    let etb_e_id = object(&game, 3).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: etb_e_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        game.execution().window().entries().len(),
        1,
        "Doorkeeper Thrull must NOT suppress non-artifact, non-creature enchantment ETB trigger"
    );
    game = resolve_top(&game);
    assert_eq!(life(&game, ALICE), 23.into());

    // 3. Cast second copy of Isamaru Test -> Council of Reeds exempts controlled creatures from legend rule.
    let legend_2_id = object(&game, 6).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: legend_2_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(object(&game, 5).zone(), ObjectZone::Battlefield);
    assert_eq!(
        object(&game, 6).zone(),
        ObjectZone::Battlefield,
        "Council of Reeds must allow two legendary creatures with the same name to coexist"
    );
}

#[test]
fn wave_b9_attachment_restriction_and_graveyard_top_matching_cost() {
    let vocab = test_vocab();
    // Gate Smasher: "This Equipment can be attached only to a creature with toughness 4 or greater."
    let gate_smasher = compile_card(
        &vocab,
        "Gate Smasher",
        "Artifact \u{2014} Equipment",
        Some("{3}"),
        None,
        "This Equipment can be attached only to a creature with toughness 4 or greater.\nEquipped creature gets +3/+0 and has trample.\nEquip {3}",
    );
    let big_wall = compile_card(
        &vocab,
        "Sturdy Guard",
        "Creature \u{2014} Soldier",
        Some("{1}{W}"),
        Some(("1", "4")),
        "",
    );
    let small_bear = compile_card(
        &vocab,
        "Small Bear",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    // Necratog: "Exile the top creature card of your graveyard: this creature gets +2/+2 until end of turn."
    let necratog = compile_card(
        &vocab,
        "Necratog",
        "Creature \u{2014} Human",
        Some("{1}{B}{B}"),
        Some(("1", "2")),
        "Exile the top creature card of your graveyard: This creature gets +2/+2 until end of turn.",
    );
    let instant_card = compile_card(
        &vocab,
        "Dummy Instant",
        "Instant",
        Some("{U}"),
        None,
        "Draw a card.",
    );

    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: gate_smasher,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: big_wall,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: small_bear.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: necratog,
            },
            // Seeded into Alice's graveyard: creature below, instant on top (index 0 is top).
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: small_bear,
            },
            SeedCard {
                card: CardId(6),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: instant_card,
            },
        ],
        &[(ALICE, ManaType::Colourless, 6)],
        0,
    );

    // 1. Equip Gate Smasher onto Sturdy Guard (1/4, toughness >= 4) -> attaches and grants +3/+0.
    let equip_id = object(&game, 1).id();
    let guard_id = object(&game, 2).id();
    let small_id = object(&game, 3).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateAbility {
            source: equip_id,
            ability: first_activated_id(&game, 1),
            target: TargetRef::Object(guard_id),
            payment: pay_mana(&[(ManaType::Colourless, 3)]),
        },
    )
    .into_state();
    game = resolve_top(&game);
    let eval = game.execution().evaluated_characteristics().unwrap();
    assert_eq!(
        eval.get(equip_id).and_then(|o| o.attached_to),
        Some(TargetRef::Object(guard_id)),
        "Gate Smasher must attach to creature with toughness 4"
    );
    assert_eq!(
        eval.get(guard_id)
            .and_then(|o| o.power_toughness.as_ref())
            .map(|pt| pt.derived.power.clone()),
        Some(4.into()),
        "Gate Smasher must grant +3/+0 to Sturdy Guard"
    );

    // 2. Equipping Gate Smasher onto Small Bear (2/2, toughness < 4) must leave it attached to Guard.
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateAbility {
            source: equip_id,
            ability: first_activated_id(&game, 1),
            target: TargetRef::Object(small_id),
            payment: pay_mana(&[(ManaType::Colourless, 3)]),
        },
    )
    .into_state();
    game = resolve_top(&game);
    let eval2 = game.execution().evaluated_characteristics().unwrap();
    assert_eq!(
        eval2.get(equip_id).and_then(|o| o.attached_to),
        Some(TargetRef::Object(guard_id)),
        "Gate Smasher must NOT attach to creature with toughness < 4"
    );

    // 3. Activate Necratog -> deterministically exiles the creature card (CardId 5) from graveyard,
    // leaving Dummy Instant (CardId 6) in graveyard, and pumps Necratog to 3/4.
    let necratog_id = object(&game, 4).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: necratog_id,
            ability: first_activated_id(&game, 4),
            payment: None,
        },
    )
    .into_state();
    assert_eq!(
        object(&game, 5).zone(),
        ObjectZone::Exile,
        "Necratog must deterministically exile the top creature card of Alice's graveyard"
    );
    assert_eq!(
        object(&game, 6).zone(),
        ObjectZone::Graveyard(ALICE),
        "Noncreature instant card in graveyard must remain untouched"
    );
    game = resolve_top(&game);
    let eval3 = game.execution().evaluated_characteristics().unwrap();
    assert_eq!(
        eval3
            .get(necratog_id)
            .and_then(|o| o.power_toughness.as_ref())
            .map(|pt| (pt.derived.power.clone(), pt.derived.toughness.clone())),
        Some((3.into(), 4.into())),
        "Necratog must be 3/4 after resolving its +2/+2 ability"
    );
}
#[test]
fn wave_c11_must_attack_target_enforces_taunt_defender() {
    let mut members: Vec<String> = test_vocab().members().to_vec();
    if !members.iter().any(|m| m == "Bear") {
        members.push("Bear".to_string());
    }
    members.sort();
    let vocab = Arc::new(
        CreatureTypeVocabulary::new("test".to_string(), [0u8; 32], members).expect("vocab"),
    );
    let taunt = compile_card(
        &vocab,
        "Taunt",
        "Sorcery",
        Some("{U}"),
        None,
        "During target player's next turn, creatures that player controls attack you if able.",
    );
    let bears = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );

    let game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: taunt,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bears,
            },
        ],
        &[(ALICE, ManaType::Blue, 1)],
        20,
    );

    let taunt_id = object(&game, 1).id();
    let bears_id = object(&game, 2).id();

    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: taunt_id,
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let mut game = resolve_top(&game);
    assert!(game.pending_decision().is_none());

    // Advance to Bob's Declare Attackers decision.
    for _ in 0..80 {
        if game.execution().window().active_player() == BOB
            && matches!(
                game.pending_decision().map(|d| d.frame()),
                Some(RuleFrame::Combat(_))
            )
        {
            break;
        }
        if matches!(
            game.pending_decision().map(|d| d.frame()),
            Some(RuleFrame::Combat(_))
        ) {
            game = reply(&game, DecisionReply::DeclareAttackers(vec![]));
        } else {
            game = pass(&game);
        }
    }
    assert_eq!(game.execution().window().active_player(), BOB);
    assert!(matches!(
        game.pending_decision().map(|d| d.frame()),
        Some(RuleFrame::Combat(_))
    ));

    // Declaring no attackers must be rejected because Taunt forces Bob's creatures to attack Alice.
    let pending_id = game.pending_decision().expect("pending combat").id();
    assert!(
        game.advance(GameInput {
            basis: game.basis().clone(),
            actor: BOB,
            command: GameCommand::Reply {
                decision: pending_id,
                choice: DecisionReply::DeclareAttackers(vec![]),
            },
        })
        .is_err(),
        "Taunt must reject declaring 0 attackers when Bob has an able attacker"
    );

    // Declaring Grizzly Bears attacking Alice satisfies Taunt and succeeds.
    let game = reply(
        &game,
        DecisionReply::DeclareAttackers(vec![spellwake_engine::combat::AttackDeclaration {
            attacker: bears_id,
            defender: ALICE,
            defending_planeswalker: None,
        }]),
    );
    assert_eq!(
        game.execution().combat().map(|c| c.attackers().count()),
        Some(1)
    );
}

#[test]
fn wave_c11_phase_in_restores_phased_out_creature() {
    let mut members: Vec<String> = test_vocab().members().to_vec();
    if !members.iter().any(|m| m == "Bear") {
        members.push("Bear".to_string());
    }
    members.sort();
    let vocab = Arc::new(
        CreatureTypeVocabulary::new("test".to_string(), [0u8; 32], members).expect("vocab"),
    );
    let phase_out_spell = compile_card(
        &vocab,
        "Vanish Test",
        "Instant",
        Some("{U}"),
        None,
        "Target creature phases out.",
    );
    let time_and_tide = compile_card(
        &vocab,
        "Time and Tide",
        "Instant",
        Some("{U}{U}"),
        None,
        "Simultaneously, all phased-out creatures phase in and all creatures with phasing phase out.",
    );
    let bears = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );

    let game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: phase_out_spell,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: time_and_tide,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bears,
            },
        ],
        &[(ALICE, ManaType::Blue, 3)],
        20,
    );

    let phase_out_id = object(&game, 1).id();
    let time_and_tide_id = object(&game, 2).id();
    let bears_id = object(&game, 3).id();

    // Phase out Grizzly Bears.
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: phase_out_id,
            target: Some(TargetRef::Object(bears_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let game = resolve_top(&game);
    assert!(
        game.execution()
            .current_characteristics(bears_id)
            .expect("chars")
            .is_none(),
        "Grizzly Bears should be phased out"
    );

    // Cast Time and Tide to phase Grizzly Bears back in.
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: time_and_tide_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let game = resolve_top(&game);
    assert!(
        game.execution()
            .current_characteristics(bears_id)
            .expect("chars")
            .is_some(),
        "Time and Tide must phase Grizzly Bears back in"
    );
}

#[test]
fn wave_b10_mana_spend_conversion_and_non_mana_attack_tax_gameplay() {
    let vocab = test_vocab();
    let sunglasses = compile_card(
        &vocab,
        "Sunglasses of Urza",
        "Artifact",
        Some("{3}"),
        None,
        "You may spend white mana as though it were red mana.",
    );
    let bolt = compile_card(
        &vocab,
        "Lightning Bolt",
        "Instant",
        Some("{R}"),
        None,
        "Lightning Bolt deals 3 damage to any target.",
    );
    let exalted_dragon = compile_card(
        &vocab,
        "Exalted Dragon",
        "Creature — Dragon",
        Some("{4}{W}{W}"),
        Some(("5", "5")),
        "Flying, haste\nThis creature can't attack unless you sacrifice a land.",
    );
    let plains = compile_card(
        &vocab,
        "Plains",
        "Basic Land — Plains",
        None,
        None,
        "{T}: Add {W}.",
    );

    // 1. Sunglasses of Urza allows casting Lightning Bolt ({R}) with white mana ({W}).
    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: sunglasses,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bolt,
            },
        ],
        &[(ALICE, ManaType::White, 1)],
        0,
    );
    let bolt_id = object(&game, 2).id();
    let cast_payment = CastingPayment {
        mana: Some(ManaPayment {
            spend: vec![ManaSpend {
                mana_type: ManaType::White,
                amount: 1.into(),
            }],
            ..ManaPayment::default()
        }),
        ..CastingPayment::default()
    };
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: bolt_id,
            target: Some(TargetRef::Player(BOB)),
            payment: cast_payment,
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        life(&game, BOB),
        17.into(),
        "Sunglasses of Urza must allow spending white mana as red to cast Lightning Bolt"
    );

    // 2. Exalted Dragon attacking sacrifices Alice's Plains as its non-mana attack tax.
    let mut game_attack = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: exalted_dragon.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: plains,
            },
        ],
        &[],
        8,
    );
    let dragon_id = object(&game_attack, 3).id();
    while !matches!(
        game_attack.pending_decision().map(|p| p.frame()),
        Some(RuleFrame::Combat(
            spellwake_engine::combat::CombatDecision::Attackers(_)
        ))
    ) {
        game_attack = pass(&game_attack);
    }
    game_attack = reply(
        &game_attack,
        DecisionReply::DeclareAttackers(vec![spellwake_engine::combat::AttackDeclaration {
            attacker: dragon_id,
            defender: BOB,
            defending_planeswalker: None,
        }]),
    );
    assert_eq!(
        object(&game_attack, 4).zone(),
        ObjectZone::Graveyard(ALICE),
        "Declaring Exalted Dragon as an attacker must sacrifice Alice's Plains"
    );

    // 3. Without any lands, declaring Exalted Dragon as an attacker must be rejected.
    let mut game_no_land = start_game_with_padding(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(10),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: exalted_dragon,
        }],
        &[],
        8,
    );
    let dragon_no_land = object(&game_no_land, 10).id();
    while !matches!(
        game_no_land.pending_decision().map(|p| p.frame()),
        Some(RuleFrame::Combat(
            spellwake_engine::combat::CombatDecision::Attackers(_)
        ))
    ) {
        game_no_land = pass(&game_no_land);
    }
    let pending = game_no_land
        .pending_decision()
        .expect("expected attackers decision");
    let err = game_no_land.advance(GameInput {
        basis: game_no_land.basis().clone(),
        actor: ALICE,
        command: GameCommand::Reply {
            decision: pending.id(),
            choice: DecisionReply::DeclareAttackers(vec![
                spellwake_engine::combat::AttackDeclaration {
                    attacker: dragon_no_land,
                    defender: BOB,
                    defending_planeswalker: None,
                },
            ]),
        },
    });
    assert!(
        err.is_err(),
        "Exalted Dragon must not be able to attack when controller has no land to sacrifice"
    );
}

#[test]
fn wave_b10_ignorable_static_leonin_arbiter_gameplay() {
    let vocab = test_vocab();
    let arbiter = compile_card(
        &vocab,
        "Leonin Arbiter",
        "Creature — Cat Cleric",
        Some("{1}{W}"),
        Some(("2", "2")),
        "Players can't search libraries. Any player may pay {2} for that player to ignore this effect until end of turn.",
    );
    let ability_id = arbiter
        .continuous
        .iter()
        .chain(arbiter.additional_battlefield_abilities.iter())
        .find_map(|r| match r {
            spellwake_engine::characteristics::StaticContinuousAbility::IgnorableStatic {
                id,
                ..
            } => Some(*id),
            _ => None,
        })
        .expect("Leonin Arbiter must lower to IgnorableStatic");
    let game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(1),
            owner: BOB,
            destination: ObjectDestination::Battlefield { controller: BOB },
            program: arbiter,
        }],
        &[(ALICE, ManaType::Colourless, 2)],
        0,
    );
    let arbiter_id = object(&game, 1).id();

    assert!(
        game.execution()
            .player_cant_search_libraries(ALICE)
            .unwrap(),
        "Leonin Arbiter must prevent Alice from searching libraries before paying {{2}}"
    );
    let pay = ManaPayment {
        spend: vec![ManaSpend {
            mana_type: ManaType::Colourless,
            amount: 2.into(),
        }],
        ..ManaPayment::default()
    };
    let next_exec = game
        .execution()
        .pay_to_ignore_static(
            game.execution().revision(),
            ALICE,
            arbiter_id,
            ability_id,
            Some(&pay),
            None,
        )
        .expect("Alice must be able to pay {2} to ignore Leonin Arbiter")
        .into_state();
    assert!(
        !next_exec.player_cant_search_libraries(ALICE).unwrap(),
        "Alice must be allowed to search libraries after paying {{2}} to ignore Leonin Arbiter"
    );
    assert!(
        next_exec.player_cant_search_libraries(BOB).unwrap(),
        "Bob must still be prevented from searching libraries until Bob pays {{2}}"
    );
}

#[test]
fn wave_c12_unique_max_player_stat_extremum_upkeep_control_transfer() {
    let mut members: Vec<String> = test_vocab().members().to_vec();
    if !members.iter().any(|m| m == "Dog") {
        members.push("Dog".to_string());
    }
    members.sort();
    let vocab = Arc::new(
        CreatureTypeVocabulary::new("test".to_string(), [0u8; 32], members).expect("vocab"),
    );
    let wild_dogs = compile_card(
        &vocab,
        "Wild Dogs",
        "Creature — Dog",
        Some("{G}"),
        Some(("2", "1")),
        "At the beginning of your upkeep, if a player has more life than each other player, the player with the most life gains control of this creature.
Cycling {2}",
    );
    let bolt = compile_card(
        &vocab,
        "Zero Bolt",
        "Instant",
        Some("{0}"),
        None,
        "Zero Bolt deals 3 damage to any target.",
    );

    let game = start_game_with_padding(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: wild_dogs,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bolt,
            },
        ],
        &[],
        20,
    );

    let dogs_id = object(&game, 1).id();
    let bolt_id = object(&game, 2).id();

    let mut game = game;
    for _ in 0..80 {
        if matches!(
            game.pending_decision().map(|d| d.frame()),
            Some(RuleFrame::Combat(_))
        ) {
            game = reply(&game, DecisionReply::DeclareAttackers(vec![]));
        } else {
            game = pass(&game);
        }
        if game.execution().window().active_player() == ALICE
            && game.turn().expect("turn").position().step
                == spellwake_engine::turn::Step::PrecombatMain
            && game.turn().expect("turn").position().number >= 3
        {
            break;
        }
    }
    assert_eq!(
        game.execution()
            .current_characteristics(dogs_id)
            .expect("chars")
            .expect("on battlefield")
            .controller,
        Some(ALICE),
        "tied life totals must not trigger Wild Dogs control transfer"
    );

    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: bolt_id,
            target: Some(TargetRef::Player(ALICE)),
            payment: CastingPayment::default(),
        },
    )
    .into_state();
    let mut game = resolve_top(&game);
    assert_eq!(game.execution().life_total(ALICE), Some(&17.into()));
    assert_eq!(game.execution().life_total(BOB), Some(&20.into()));

    let start_turn = game.turn().expect("turn").position().number;
    for _ in 0..100 {
        if matches!(
            game.pending_decision().map(|d| d.frame()),
            Some(RuleFrame::Combat(_))
        ) {
            game = reply(&game, DecisionReply::DeclareAttackers(vec![]));
        } else {
            game = pass(&game);
        }
        if game.execution().window().active_player() == ALICE
            && game.turn().expect("turn").position().step
                == spellwake_engine::turn::Step::PrecombatMain
            && game.turn().expect("turn").position().number > start_turn
        {
            break;
        }
    }
    assert_eq!(
        game.execution()
            .current_characteristics(dogs_id)
            .expect("chars")
            .expect("on battlefield")
            .controller,
        Some(BOB),
        "Wild Dogs must transfer control to Bob when Bob uniquely has the most life"
    );
}

#[test]
fn wave_c12_loxodon_peacekeeper_lowest_life_auto_resolves_and_transfers_control() {
    let mut members: Vec<String> = test_vocab().members().to_vec();
    for extra in ["Elephant", "Soldier"] {
        if !members.iter().any(|m| m == extra) {
            members.push(extra.to_string());
        }
    }
    members.sort();
    let vocab = Arc::new(
        CreatureTypeVocabulary::new("test".to_string(), [0u8; 32], members).expect("vocab"),
    );
    let peacekeeper = compile_card(
        &vocab,
        "Loxodon Peacekeeper",
        "Creature — Elephant Soldier",
        Some("{1}{W}"),
        Some(("4", "4")),
        "At the beginning of your upkeep, the player with the lowest life total gains control of this creature. If two or more players are tied for lowest life total, you choose one of them, and that player gains control of this creature.",
    );
    let bolt = compile_card(
        &vocab,
        "Lightning Bolt",
        "Instant",
        Some("{R}"),
        None,
        "Lightning Bolt deals 3 damage to any target.",
    );

    let game = start_game_with_padding(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: peacekeeper,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bolt,
            },
        ],
        &[(ALICE, ManaType::Red, 1)],
        20,
    );

    let pk_id = object(&game, 1).id();
    let bolt_id = object(&game, 2).id();

    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: bolt_id,
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let mut game = resolve_top(&game);
    assert_eq!(game.execution().life_total(BOB), Some(&17.into()));

    let start_turn = game.turn().expect("turn").position().number;
    for _ in 0..100 {
        if matches!(
            game.pending_decision().map(|d| d.frame()),
            Some(RuleFrame::Combat(_))
        ) {
            game = reply(&game, DecisionReply::DeclareAttackers(vec![]));
        } else {
            game = pass(&game);
        }
        if game.execution().window().active_player() == ALICE
            && game.turn().expect("turn").position().step
                == spellwake_engine::turn::Step::PrecombatMain
            && game.turn().expect("turn").position().number > start_turn
        {
            break;
        }
    }
    assert_eq!(
        game.execution()
            .current_characteristics(pk_id)
            .expect("chars")
            .expect("on battlefield")
            .controller,
        Some(BOB),
        "Loxodon Peacekeeper must transfer control to Bob when Bob uniquely has the lowest life"
    );
}

#[test]
fn lane_a_wave_a10_repay_in_kind_sets_all_life_to_lowest() {
    let vocab = test_vocab();
    let lava_spike = compile_card(
        &vocab,
        "Lava Spike",
        "Sorcery",
        Some("{R}"),
        None,
        "Target player loses 3 life.",
    );
    let repay_in_kind = compile_card(
        &vocab,
        "Repay in Kind",
        "Sorcery",
        Some("{5}{B}{B}"),
        None,
        "Each player's life total becomes the lowest life total among all players.",
    );

    let game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: lava_spike,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: repay_in_kind,
            },
        ],
        &[(ALICE, ManaType::Red, 1), (ALICE, ManaType::Black, 7)],
        20,
    );

    let spike_id = object(&game, 1).id();
    let repay_id = object(&game, 2).id();

    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: spike_id,
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let game = resolve_top(&game);
    assert_eq!(life(&game, ALICE), 20.into());
    assert_eq!(life(&game, BOB), 17.into());

    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: repay_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 7)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let game = resolve_top(&game);
    assert_eq!(
        life(&game, ALICE),
        17.into(),
        "Alice life must drop to lowest (17)"
    );
    assert_eq!(
        life(&game, BOB),
        17.into(),
        "Bob life must remain at lowest (17)"
    );
}

#[test]
fn lane_a_wave_a10_hulkling_greater_toughness_triggers_counter() {
    let mut members: Vec<String> = test_vocab().members().to_vec();
    for extra in ["Shapeshifter", "Hero", "Turtle"] {
        if !members.iter().any(|m| m == extra) {
            members.push(extra.to_string());
        }
    }
    members.sort();
    let vocab = Arc::new(
        CreatureTypeVocabulary::new("test".to_string(), [0u8; 32], members).expect("vocab"),
    );
    let hulkling = compile_card(
        &vocab,
        "Hulkling, Burgeoning Bruiser",
        "Legendary Creature — Shapeshifter Hero",
        Some("{1}{G}"),
        Some(("2", "2")),
        "Vigilance\nWhenever another creature you control enters, if it has greater power or toughness than Hulkling, put a +1/+1 counter on Hulkling.",
    );
    let turtle = compile_card(
        &vocab,
        "Armored Turtle",
        "Creature — Turtle",
        Some("{G}"),
        Some(("1", "4")),
        "",
    );

    let game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: hulkling,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: turtle,
            },
        ],
        &[(ALICE, ManaType::Green, 1)],
        20,
    );

    let hulkling_id = object(&game, 1).id();
    let turtle_id = object(&game, 2).id();

    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: turtle_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    // Resolve creature spell, then resolve Hulkling's ETB trigger.
    let game = resolve_top(&game);
    let game = resolve_top(&game);
    let chars = game
        .execution()
        .current_characteristics(hulkling_id)
        .expect("chars")
        .expect("Hulkling on battlefield");
    let pt = chars.power_toughness.expect("Hulkling P/T");
    assert_eq!(pt.derived.power, 3.into());
    assert_eq!(pt.derived.toughness, 3.into());
}

#[test]
fn lane_a_wave_a10_wick_sacrifice_snail_deals_power_and_draws() {
    let mut members: Vec<String> = test_vocab().members().to_vec();
    for extra in ["Rat", "Warlock", "Snail"] {
        if !members.iter().any(|m| m == extra) {
            members.push(extra.to_string());
        }
    }
    members.sort();
    let vocab = Arc::new(
        CreatureTypeVocabulary::new("test".to_string(), [0u8; 32], members).expect("vocab"),
    );
    let wick = compile_card(
        &vocab,
        "Wick, the Whorled Mind",
        "Legendary Creature — Rat Warlock",
        Some("{3}{B}"),
        Some(("2", "4")),
        "Whenever Wick or another Rat you control enters, create a 1/1 black Snail creature token if you don't control a Snail. Otherwise, put a +1/+1 counter on a Snail you control.\n{U}{B}{R}, Sacrifice a Snail: Wick deals damage equal to the sacrificed creature's power to each opponent. Then draw cards equal to the sacrificed creature's power.",
    );
    let giant_snail = compile_card(
        &vocab,
        "Giant Snail",
        "Creature — Snail",
        Some("{2}{B}"),
        Some(("3", "3")),
        "",
    );

    let game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: wick,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: giant_snail,
            },
        ],
        &[
            (ALICE, ManaType::Blue, 1),
            (ALICE, ManaType::Black, 1),
            (ALICE, ManaType::Red, 1),
        ],
        20,
    );

    let wick_id = object(&game, 1).id();
    let snail_id = object(&game, 2).id();
    let initial_hand = hand_count(&game, ALICE);
    let ability_id = first_activated_id(&game, 1);

    let game = advance(
        &game,
        ALICE,
        GameCommand::ActivateWithCostObjects {
            source: wick_id,
            ability: ability_id,
            granting_effect: None,
            target: None,
            objects: vec![snail_id],
            payment: pay_mana(&[
                (ManaType::Blue, 1),
                (ManaType::Black, 1),
                (ManaType::Red, 1),
            ]),
        },
    )
    .into_state();
    let game = resolve_top(&game);
    assert_eq!(
        life(&game, BOB),
        17.into(),
        "Wick must deal 3 damage equal to the sacrificed Snail's power"
    );
    assert_eq!(
        hand_count(&game, ALICE),
        initial_hand + 3,
        "Wick must draw 3 cards equal to the sacrificed Snail's power"
    );
}

#[test]
fn wave_c13_animal_attendant_non_human_mana_rider_and_inscription_of_ruin_modal_range() {
    let vocab = Arc::new(
        CreatureTypeVocabulary::new(
            "wave-c13-gp".to_string(),
            [0u8; 32],
            ["Citizen", "Elf", "Human"]
                .into_iter()
                .map(str::to_string)
                .collect(),
        )
        .expect("vocab"),
    );

    let attendant = compile_card(
        &vocab,
        "Animal Attendant",
        "Creature — Human Citizen",
        Some("{1}{G}"),
        Some(("1", "2")),
        "Haste\n{T}: Add one mana of any color. If that mana is spent to cast a non-Human creature spell, that creature enters with an additional +1/+1 counter on it.",
    );
    let elf = compile_card(
        &vocab,
        "Llanowar Scout",
        "Creature — Elf",
        Some("{G}"),
        Some(("2", "2")),
        "",
    );
    let human = compile_card(
        &vocab,
        "Village Guard",
        "Creature — Human",
        Some("{G}"),
        Some(("2", "2")),
        "",
    );
    let inscription = compile_card(
        &vocab,
        "Inscription of Ruin",
        "Sorcery",
        Some("{2}{B}"),
        None,
        "Kicker {2}{B}{B}\nChoose one. If this spell was kicked, choose any number instead.\n• Target opponent discards two cards.\n• Return target creature card with mana value 2 or less from your graveyard to the battlefield.\n• Destroy target creature with mana value 3 or less.",
    );

    // Part 1: Animal Attendant mana spent on non-Human Elf gives +1/+1 counter; spent on Human gives 0 counters.
    let mut g_att = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: attendant.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: attendant,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: elf.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: human.clone(),
            },
        ],
        &[],
        20,
    );
    let att1 = object(&g_att, 1).id();
    let att1_ab = g_att
        .execution()
        .programs()
        .find(|(id, _)| *id == CardId(1))
        .expect("att")
        .1
        .mana[0]
        .id;
    g_att = advance(
        &g_att,
        ALICE,
        GameCommand::ActivateMana {
            source: att1,
            ability: spellwake_engine::mana::ManaAbilityRef::Printed(att1_ab),
        },
    )
    .into_state();
    if g_att.pending_decision().is_some() {
        g_att = reply(&g_att, DecisionReply::ManaColor(ManaType::Green));
    }
    let elf_id = object(&g_att, 3).id();
    g_att = advance(
        &g_att,
        ALICE,
        GameCommand::CastWithResources {
            spell: elf_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    g_att = resolve_top(&g_att);
    assert_eq!(
        g_att.execution().counters_of_kind(
            object(&g_att, 3).id(),
            spellwake_engine::effects::CounterKind::PlusOne
        ),
        1.into(),
        "Non-Human creature cast with Animal Attendant mana must enter with a +1/+1 counter"
    );

    let att2 = object(&g_att, 2).id();
    let att2_ab = g_att
        .execution()
        .programs()
        .find(|(id, _)| *id == CardId(2))
        .expect("att")
        .1
        .mana[0]
        .id;
    g_att = advance(
        &g_att,
        ALICE,
        GameCommand::ActivateMana {
            source: att2,
            ability: spellwake_engine::mana::ManaAbilityRef::Printed(att2_ab),
        },
    )
    .into_state();
    if g_att.pending_decision().is_some() {
        g_att = reply(&g_att, DecisionReply::ManaColor(ManaType::Green));
    }
    let human_id = object(&g_att, 4).id();
    g_att = advance(
        &g_att,
        ALICE,
        GameCommand::CastWithResources {
            spell: human_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    g_att = resolve_top(&g_att);
    assert_eq!(
        g_att.execution().counters_of_kind(
            object(&g_att, 4).id(),
            spellwake_engine::effects::CounterKind::PlusOne
        ),
        0.into(),
        "Human creature cast with Animal Attendant mana must NOT enter with a +1/+1 counter"
    );

    // Part 2: Inscription of Ruin kicked allows choosing 2 modes (DynamicModalCount::RangeExpr):
    // Mode 1 (reanimate 1-MV Elf from Alice's graveyard) + Mode 2 (destroy Bob's 1-MV Human).
    let g_ins = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: inscription,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: elf,
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: human,
            },
        ],
        &[
            (ALICE, ManaType::Black, 3),
            (ALICE, ManaType::Colourless, 4),
        ],
        20,
    );
    let ins_id = object(&g_ins, 1).id();
    let gy_elf_id = object(&g_ins, 2).id();
    let bob_human_id = object(&g_ins, 3).id();

    let g_ins = advance(
        &g_ins,
        ALICE,
        GameCommand::CastWithResources {
            spell: ins_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 3), (ManaType::Colourless, 4)]),
                modes: vec![
                    spellwake_engine::mana::CastMode {
                        mode: 1,
                        target: Some(TargetRef::Object(gy_elf_id)),
                        targets: vec![],
                    },
                    spellwake_engine::mana::CastMode {
                        mode: 2,
                        target: Some(TargetRef::Object(bob_human_id)),
                        targets: vec![],
                    },
                ],
                additional: std::collections::BTreeMap::from([(0, 1.into())]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let g_ins = resolve_top(&g_ins);
    assert_eq!(
        object(&g_ins, 2).zone(),
        ObjectZone::Battlefield,
        "Kicked Inscription of Ruin Mode 1 must reanimate Alice's 1-MV Elf"
    );
    assert_eq!(
        object(&g_ins, 3).zone(),
        ObjectZone::Graveyard(BOB),
        "Kicked Inscription of Ruin Mode 2 must destroy Bob's 1-MV Human"
    );
}

#[test]
fn wave_c13_golgari_brownscale_graveyard_to_hand_trigger_gains_life() {
    let vocab = Arc::new(
        CreatureTypeVocabulary::new(
            "wave-c13-gp2".to_string(),
            [0u8; 32],
            ["Lizard"].into_iter().map(str::to_string).collect(),
        )
        .expect("vocab"),
    );

    let brownscale = compile_card(
        &vocab,
        "Golgari Brownscale",
        "Creature — Lizard",
        Some("{1}{G}{G}"),
        Some(("2", "3")),
        "When this card is put into your hand from your graveyard, you gain 2 life.
Dredge 2",
    );
    let disentomb = compile_card(
        &vocab,
        "Disentomb",
        "Sorcery",
        Some("{B}"),
        None,
        "Return target creature card from your graveyard to your hand.",
    );

    let game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: brownscale,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: disentomb,
            },
        ],
        &[(ALICE, ManaType::Black, 1)],
        20,
    );
    let bs_id = object(&game, 1).id();
    let dis_id = object(&game, 2).id();

    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: dis_id,
            target: Some(TargetRef::Object(bs_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    // Resolve Disentomb -> Golgari Brownscale moves from graveyard to hand -> triggers gain 2 life!
    let game = resolve_top(&game);
    assert_eq!(object(&game, 1).zone(), ObjectZone::Hand(ALICE));
    let game = resolve_top(&game);
    assert_eq!(
        game.execution().life_total(ALICE),
        Some(&22.into()),
        "Golgari Brownscale must trigger when put into hand from graveyard and gain 2 life"
    );
}

#[test]
fn wave_b11_gather_specimens_and_mystic_reflection_runtime() {
    let vocab = test_vocab();
    let gather = compile_card(
        &vocab,
        "Gather Specimens",
        "Instant",
        Some("{3}{U}{U}{U}"),
        None,
        "If a creature would enter the battlefield under an opponent's control this turn, it enters under your control instead.",
    );
    let mystic = compile_card(
        &vocab,
        "Mystic Reflection",
        "Instant",
        Some("{1}{U}"),
        None,
        "Choose target nonlegendary creature. The next time one or more creatures or planeswalkers enter this turn, they enter as copies of the chosen creature.\nForetell {U}",
    );
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let flash_giant = compile_card(
        &vocab,
        "Flash Giant",
        "Creature — Giant",
        Some("{3}{R}"),
        Some(("4", "4")),
        "Flash",
    );

    // 1. Gather Specimens: Alice casts Gather Specimens, Bob casts Flash Giant, Alice gets control of it!
    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: gather,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: flash_giant.clone(),
            },
        ],
        &[
            (ALICE, ManaType::Blue, 3),
            (ALICE, ManaType::Colourless, 3),
            (BOB, ManaType::Red, 1),
            (BOB, ManaType::Colourless, 3),
        ],
        0,
    );
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 3), (ManaType::Colourless, 3)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    game = pass(&game);
    game = advance(
        &game,
        BOB,
        GameCommand::CastWithResources {
            spell: object(&game, 2).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1), (ManaType::Colourless, 3)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    let giant_obj = object(&game, 2);
    assert_eq!(giant_obj.zone(), ObjectZone::Battlefield);
    assert_eq!(
        giant_obj.controller(),
        Some(ALICE),
        "Gather Specimens must cause Bob's entering creature to enter under Alice's control"
    );

    // 2. Mystic Reflection: Alice casts Mystic Reflection targeting Grizzly Bears (2/2),
    //    then Bob casts Flash Giant (4/4) -> it enters as a copy of Grizzly Bears (2/2)!
    let mut game2 = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(10),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear,
            },
            SeedCard {
                card: CardId(11),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: mystic,
            },
            SeedCard {
                card: CardId(12),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: flash_giant,
            },
        ],
        &[
            (ALICE, ManaType::Blue, 1),
            (ALICE, ManaType::Colourless, 1),
            (BOB, ManaType::Red, 1),
            (BOB, ManaType::Colourless, 3),
        ],
        0,
    );
    let bear_id = object(&game2, 10).id();
    game2 = advance(
        &game2,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game2, 11).id(),
            target: Some(TargetRef::Object(bear_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game2 = resolve_top(&game2);
    game2 = pass(&game2);
    game2 = advance(
        &game2,
        BOB,
        GameCommand::CastWithResources {
            spell: object(&game2, 12).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1), (ManaType::Colourless, 3)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game2 = resolve_top(&game2);
    let copied_chars = game2
        .execution()
        .current_characteristics(object(&game2, 12).id())
        .unwrap()
        .unwrap();
    let pt = copied_chars.power_toughness.as_ref().unwrap();
    assert_eq!(
        pt.derived.power,
        2.into(),
        "Mystic Reflection must make the entering 4/4 Giant enter as a 2/2 copy of Grizzly Bears"
    );
    assert_eq!(pt.derived.toughness, 2.into());
}

#[test]
fn wave_b11_pyramids_replaces_land_destruction_one_shot() {
    let vocab = test_vocab();
    let pyramids = compile_card(
        &vocab,
        "Pyramids",
        "Artifact",
        Some("{6}"),
        None,
        "{2}: Choose one —\n• Destroy target Aura attached to a land.\n• The next time target land would be destroyed this turn, remove all damage marked on it instead.",
    );
    let forest = compile_card(&vocab, "Forest", "Basic Land — Forest", None, None, "");
    let stone_rain = compile_card(
        &vocab,
        "Stone Rain",
        "Sorcery",
        Some("{2}{R}"),
        None,
        "Destroy target land.",
    );
    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: pyramids,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: forest,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: stone_rain.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: stone_rain,
            },
        ],
        &[(ALICE, ManaType::Red, 2), (ALICE, ManaType::Colourless, 6)],
        0,
    );
    let pyramids_id = object(&game, 1).id();
    let forest_id = object(&game, 2).id();

    // Activate Pyramids mode 1 (0-indexed: mode 1 = "The next time target land would be destroyed this turn...")
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateModalAbility {
            source: pyramids_id,
            ability: first_activated_id(&game, 1),
            modes: vec![spellwake_engine::mana::CastMode {
                mode: 1,
                target: Some(TargetRef::Object(forest_id)),
                targets: Vec::new(),
            }],
            payment: pay_mana(&[(ManaType::Colourless, 2)]),
        },
    )
    .into_state();
    game = resolve_top(&game);

    // First Stone Rain targeting Forest -> destruction is replaced by Pyramids; Forest survives!
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 3).id(),
            target: Some(TargetRef::Object(forest_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1), (ManaType::Colourless, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 2).zone(),
        ObjectZone::Battlefield,
        "Pyramids must replace the first destruction of the targeted land"
    );

    // Second Stone Rain targeting Forest -> one-shot shield was consumed, so Forest is now destroyed!
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 4).id(),
            target: Some(TargetRef::Object(forest_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1), (ManaType::Colourless, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 2).zone(),
        ObjectZone::Graveyard(ALICE),
        "Pyramids replacement shield must be one-shot, allowing the second Stone Rain to destroy the land"
    );
}

#[test]
fn lane_a_wave_a11_swans_of_bryn_argoll_prevents_damage_and_source_controller_draws() {
    let mut members: Vec<String> = test_vocab().members().to_vec();
    for extra in ["Bird", "Spirit"] {
        if !members.iter().any(|m| m == extra) {
            members.push(extra.to_string());
        }
    }
    members.sort();
    let vocab = Arc::new(
        CreatureTypeVocabulary::new("test".to_string(), [0u8; 32], members).expect("vocab"),
    );
    let swans = compile_card(
        &vocab,
        "Swans of Bryn Argoll",
        "Creature — Bird Spirit",
        Some("{2}{W/U}{W/U}"),
        Some(("4", "3")),
        "Flying\nIf a source would deal damage to this creature, prevent that damage. The source's controller draws cards equal to the damage prevented this way.",
    );
    let shock = compile_card(
        &vocab,
        "Shock",
        "Instant",
        Some("{R}"),
        None,
        "Shock deals 2 damage to any target.",
    );

    let game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: swans,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: shock,
            },
        ],
        &[(ALICE, ManaType::Red, 1)],
        10,
    );

    let swans_id = object(&game, 1).id();
    let shock_id = object(&game, 2).id();
    let alice_hand_before = hand_count(&game, ALICE);
    let bob_hand_before = hand_count(&game, BOB);

    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: shock_id,
            target: Some(TargetRef::Object(swans_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let game = resolve_top(&game);

    assert_eq!(
        object(&game, 1).zone(),
        ObjectZone::Battlefield,
        "Swans of Bryn Argoll must prevent Shock damage and stay on the battlefield"
    );
    assert_eq!(
        hand_count(&game, ALICE),
        alice_hand_before - 1 + 2,
        "Damage source controller (Alice) must draw 2 cards for the 2 prevented damage"
    );
    assert_eq!(
        hand_count(&game, BOB),
        bob_hand_before,
        "Swans controller (Bob) must not draw cards when Alice's source is prevented"
    );
}

#[test]
fn lane_a_wave_a11_street_spasm_overload_x_scales_damage_and_cost() {
    let vocab = Arc::new(test_vocab());
    let street_spasm = compile_card(
        &vocab,
        "Street Spasm",
        "Instant",
        Some("{X}{R}"),
        None,
        "Street Spasm deals X damage to target creature without flying you don't control.\nOverload {X}{X}{R}{R}",
    );
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let flyer = compile_card(
        &vocab,
        "Cloud Angel",
        "Creature — Angel",
        Some("{2}{U}"),
        Some(("2", "2")),
        "Flying",
    );

    let game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: street_spasm,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear,
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: flyer,
            },
        ],
        &[(ALICE, ManaType::Red, 2), (ALICE, ManaType::Colourless, 4)],
        10,
    );

    let spasm_id = object(&game, 1).id();
    // Cast Street Spasm overloaded with X=2, paying {X}{X}{R}{R} = {4}{R}{R}.
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: spasm_id,
            target: None,
            payment: CastingPayment {
                use_alternative: true,
                chosen_x: Some(2.into()),
                mana: pay_mana(&[(ManaType::Red, 2), (ManaType::Colourless, 4)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let game = resolve_top(&game);

    assert_eq!(
        object(&game, 2).zone(),
        ObjectZone::Graveyard(BOB),
        "Overloaded Street Spasm with X=2 must deal 2 damage and kill Bob's 2/2 non-flying Bear"
    );
    assert_eq!(
        object(&game, 3).zone(),
        ObjectZone::Battlefield,
        "Overloaded Street Spasm must not damage Bob's flying creature"
    );
}

#[test]
fn lane_a_wave_a11_waterbend_x_pays_with_tapped_helpers_and_mana() {
    let vocab = Arc::new(test_vocab());
    let restoration = compile_card(
        &vocab,
        "Waterbender's Restoration",
        "Instant — Lesson",
        Some("{W}{U}"),
        None,
        "As an additional cost to cast this spell, waterbend {X}.\nExile X target creatures you control. Return those cards to the battlefield under their owner's control at the beginning of the next end step.",
    );
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );

    let game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: restoration,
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
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear,
            },
        ],
        &[
            (ALICE, ManaType::White, 1),
            (ALICE, ManaType::Blue, 1),
            (ALICE, ManaType::Colourless, 1),
        ],
        10,
    );

    let spell_id = object(&game, 1).id();
    let bear1_id = object(&game, 2).id();
    let bear2_id = object(&game, 3).id();

    // Waterbend {X} with X=2: pay {W}{U} for spell + tap bear1 for {1} + pay {1} generic.
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell_id,
            target: None,
            payment: CastingPayment {
                chosen_x: Some(2.into()),
                permanent_targets: vec![TargetRef::Object(bear1_id), TargetRef::Object(bear2_id)],
                objects: vec![CastResource::ExtraCost(bear1_id)],
                mana: pay_mana(&[(ManaType::White, 1), (ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let game = resolve_top(&game);

    assert_eq!(
        object(&game, 2).zone(),
        ObjectZone::Exile,
        "Waterbender's Restoration with X=2 must exile the first targeted creature"
    );
    assert_eq!(
        object(&game, 3).zone(),
        ObjectZone::Exile,
        "Waterbender's Restoration with X=2 must exile the second targeted creature"
    );
}

#[test]
fn lane_a_wave_a11_kicker_modal_inscription_of_ruin_bounds() {
    let vocab = Arc::new(test_vocab());
    let inscription = compile_card(
        &vocab,
        "Inscription of Ruin",
        "Sorcery",
        Some("{2}{B}"),
        None,
        "Kicker {2}{B}{B}\nChoose one. If this spell was kicked, choose any number instead.\n• Target opponent discards two cards.\n• Return target creature card with mana value 2 or less from your graveyard to the battlefield.\n• Destroy target creature with mana value 3 or less.",
    );
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );

    let game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: inscription,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: bear.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear,
            },
        ],
        &[
            (ALICE, ManaType::Black, 3),
            (ALICE, ManaType::Colourless, 4),
        ],
        10,
    );

    let spell_id = object(&game, 1).id();
    let alice_gy_bear = object(&game, 2).id();
    let bob_bf_bear = object(&game, 3).id();

    // Unkicked must reject choosing 2 modes.
    let unkicked_two = game.advance(GameInput {
        basis: game.basis().clone(),
        actor: ALICE,
        command: GameCommand::CastWithResources {
            spell: spell_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1), (ManaType::Colourless, 2)]),
                modes: vec![
                    spellwake_engine::mana::CastMode {
                        mode: 1,
                        target: Some(TargetRef::Object(alice_gy_bear)),
                        targets: Vec::new(),
                    },
                    spellwake_engine::mana::CastMode {
                        mode: 2,
                        target: Some(TargetRef::Object(bob_bf_bear)),
                        targets: Vec::new(),
                    },
                ],
                ..Default::default()
            },
        },
    });
    assert!(
        unkicked_two.is_err(),
        "Unkicked Inscription of Ruin must reject choosing 2 modes"
    );

    // Kicked ({2}{B} + {2}{B}{B} = {4}{B}{B}{B}) allows choosing 2 modes and resolves both.
    let mut kicked_additional = std::collections::BTreeMap::new();
    kicked_additional.insert(0usize, 1.into());
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 3), (ManaType::Colourless, 4)]),
                additional: kicked_additional,
                modes: vec![
                    spellwake_engine::mana::CastMode {
                        mode: 1,
                        target: Some(TargetRef::Object(alice_gy_bear)),
                        targets: Vec::new(),
                    },
                    spellwake_engine::mana::CastMode {
                        mode: 2,
                        target: Some(TargetRef::Object(bob_bf_bear)),
                        targets: Vec::new(),
                    },
                ],
                ..Default::default()
            },
        },
    )
    .into_state();
    let game = resolve_top(&game);

    assert_eq!(
        object(&game, 2).zone(),
        ObjectZone::Battlefield,
        "Kicked Inscription of Ruin mode 2 must reanimate Alice's MV 2 creature"
    );
    assert_eq!(
        object(&game, 3).zone(),
        ObjectZone::Graveyard(BOB),
        "Kicked Inscription of Ruin mode 3 must destroy Bob's MV 2 creature"
    );
}

#[test]
fn wave_b12_mana_maze_blocks_same_color_spell_and_allows_other_color_runtime() {
    let vocab = test_vocab();
    let mana_maze = compile_card(
        &vocab,
        "Mana Maze",
        "Enchantment",
        Some("{1}{U}"),
        None,
        "Players can't cast spells that share a color with the spell most recently cast this turn.",
    );
    let blue_spell = compile_card(
        &vocab,
        "Blue Cantrip",
        "Instant",
        Some("{U}"),
        None,
        "Draw a card.",
    );
    let red_spell = compile_card(
        &vocab,
        "Red Spark",
        "Instant",
        Some("{R}"),
        None,
        "Red Spark deals 1 damage to target player.",
    );
    let filler = compile_card(&vocab, "Plains", "Basic Land — Plains", None, None, "");

    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: mana_maze,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: blue_spell.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: blue_spell,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: red_spell,
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: filler,
            },
        ],
        &[(ALICE, ManaType::Blue, 2), (ALICE, ManaType::Red, 1)],
        0,
    );

    // First Blue spell succeeds and sets most_recent_spell_colors = {Blue}.
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 2).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);

    // Second Blue spell shares Blue with the most recently cast spell -> rejected by Mana Maze.
    let blocked = game.advance(GameInput {
        basis: game.basis().clone(),
        actor: ALICE,
        command: GameCommand::CastWithResources {
            spell: object(&game, 3).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1)]),
                ..Default::default()
            },
        },
    });
    assert!(
        blocked.is_err(),
        "Mana Maze must block a second Blue spell after a Blue spell was cast this turn"
    );

    // Red spell does not share a color with Blue -> allowed and resolves.
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 4).id(),
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(life(&game, BOB), 19.into());
}

#[test]
fn wave_b12_razor_boomerang_granting_source_runtime() {
    let vocab = test_vocab();
    let boomerang = compile_card(
        &vocab,
        "Razor Boomerang",
        "Artifact — Equipment",
        Some("{3}"),
        None,
        "Equipped creature has \"{T}, Unattach Razor Boomerang: It deals 1 damage to any target. Return Razor Boomerang to its owner's hand.\"\nEquip {2}",
    );
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "Haste",
    );

    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: boomerang,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear,
            },
        ],
        &[(ALICE, ManaType::Colourless, 2)],
        0,
    );
    let boom_id = object(&game, 1).id();
    let bear_id = object(&game, 2).id();

    // Equip Razor Boomerang onto Grizzly Bears.
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateAbility {
            source: boom_id,
            ability: first_activated_id(&game, 1),
            target: TargetRef::Object(bear_id),
            payment: pay_mana(&[(ManaType::Colourless, 2)]),
        },
    )
    .into_state();
    game = resolve_top(&game);

    // Find the granted activated ability on Grizzly Bears.
    let eval = game.execution().evaluated_characteristics().unwrap();
    let bear_char = eval.get(bear_id).expect("bear evaluated");
    let (&grant_key, _) = bear_char
        .granted_activated
        .iter()
        .next()
        .expect("Razor Boomerang must grant an activated ability to equipped creature");

    // Activate the granted ability targeting BOB.
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateGranted {
            source: bear_id,
            effect: grant_key,
            target: Some(TargetRef::Player(BOB)),
            payment: None,
        },
    )
    .into_state();
    game = resolve_top(&game);

    assert_eq!(
        life(&game, BOB),
        19.into(),
        "Razor Boomerang granted ability must deal 1 damage to BOB"
    );
    assert_eq!(
        object(&game, 2).zone(),
        ObjectZone::Battlefield,
        "Equipped creature must remain on the battlefield"
    );
    assert_eq!(
        object(&game, 2).tapped(),
        Some(true),
        "Equipped creature must be tapped by {{T}}"
    );
    assert_eq!(
        object(&game, 1).zone(),
        ObjectZone::Hand(ALICE),
        "Razor Boomerang (GrantingSource) must be returned to its owner's hand"
    );
}

#[test]
fn wave_c14_rhystic_cave_chooses_color_and_adds_mana_when_unpaid() {
    let vocab = Arc::new(
        CreatureTypeVocabulary::new(
            "wave-c14-gp1".to_string(),
            [0u8; 32],
            ["Bear"].into_iter().map(str::to_string).collect(),
        )
        .expect("vocab"),
    );

    let cave = compile_card(
        &vocab,
        "Rhystic Cave",
        "Land",
        None,
        None,
        "{T}: Choose a color. Add one mana of that color unless any player pays {1}. Activate only as an instant.",
    );

    let game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: cave,
        }],
        &[],
        8,
    );
    let cave_id = object(&game, 1).id();

    let game = advance(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: cave_id,
            ability: first_activated_id(&game, 1),
            payment: None,
        },
    )
    .into_state();
    let mut game = resolve_top(&game);
    // Choose Green for Rhystic Cave's color prompt.
    if let Some(pending) = game.pending_decision() {
        assert!(
            matches!(pending.frame(), RuleFrame::PromptChoice(_)),
            "expected PromptChoice for Rhystic Cave color choice, got {:?}",
            pending.frame()
        );
        game = reply(
            &game,
            DecisionReply::PromptChoice(PromptChoiceReply::Color(ManaType::Green)),
        );
    }
    // Decline any optional {1} payment prompts from players.
    while let Some(pending) = game.pending_decision() {
        match pending.frame() {
            RuleFrame::ResolutionPayment(_) => {
                game = reply(
                    &game,
                    DecisionReply::ResolutionPayment(ResolutionPaymentReply::Decline),
                );
            }
            RuleFrame::PromptChoice(_) => {
                game = reply(
                    &game,
                    DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![1])),
                );
            }
            RuleFrame::OptionIndex(_) => {
                game = reply(&game, DecisionReply::OptionIndex(1));
            }
            other => panic!("unexpected Rhystic Cave pending frame: {other:?}"),
        }
    }

    assert_eq!(
        game.execution().mana(ALICE, ManaType::Green),
        1.into(),
        "Rhystic Cave must add 1 Green mana when Green was chosen and nobody paid {{1}}"
    );
}

#[test]
fn wave_c14_flash_puts_creature_onto_battlefield_with_reduced_mana_cost() {
    let vocab = Arc::new(
        CreatureTypeVocabulary::new(
            "wave-c14-gp2".to_string(),
            [0u8; 32],
            ["Beast"].into_iter().map(str::to_string).collect(),
        )
        .expect("vocab"),
    );

    let flash = compile_card(
        &vocab,
        "Flash",
        "Instant",
        Some("{1}{U}"),
        None,
        "You may put a creature card from your hand onto the battlefield. If you do, sacrifice it unless you pay its mana cost reduced by {2}.",
    );
    let beast = compile_card(
        &vocab,
        "Rumbling Baloth",
        "Creature — Beast",
        Some("{2}{G}{G}"),
        Some(("4", "4")),
        "",
    );

    let game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: flash,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: beast,
            },
        ],
        &[
            (ALICE, ManaType::Blue, 1),
            (ALICE, ManaType::Colourless, 1),
            (ALICE, ManaType::Green, 2),
        ],
        8,
    );
    let flash_id = object(&game, 1).id();
    let beast_id = object(&game, 2).id();

    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: flash_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let mut game = resolve_top(&game);
    // Choose "Yes" (option 0) to put a creature card from hand onto the battlefield.
    if let Some(pending) = game.pending_decision() {
        match pending.frame() {
            RuleFrame::PromptChoice(_) => {
                game = reply(
                    &game,
                    DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![0])),
                );
            }
            RuleFrame::OptionalEffect(_) => {
                game = reply(
                    &game,
                    DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
                );
            }
            other => panic!("unexpected Flash optional frame: {other:?}"),
        }
    }
    // Choose Rumbling Baloth from hand if prompted.
    if let Some(pending) = game.pending_decision()
        && matches!(pending.frame(), RuleFrame::PromptChoice(_))
    {
        game = reply(
            &game,
            DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![beast_id])),
        );
    }
    // Pay the {2}-reduced mana cost of {2}{G}{G} => just {G}{G}!
    assert!(
        game.pending_decision()
            .is_some_and(|p| matches!(p.frame(), RuleFrame::ResolutionPayment(_))),
        "expected ResolutionPayment for Flash reduced mana cost, got {:?}; beast_zone={:?}; mana={:?}",
        game.pending_decision().map(|p| p.frame()),
        object(&game, 2).zone(),
        game.execution().mana(ALICE, ManaType::Green),
    );
    game = reply(
        &game,
        DecisionReply::ResolutionPayment(ResolutionPaymentReply::Pay(
            pay_mana(&[(ManaType::Green, 2)]).expect("green mana payment"),
        )),
    );

    assert_eq!(
        object(&game, 2).zone(),
        ObjectZone::Battlefield,
        "Rumbling Baloth must remain on the battlefield after paying its {{2}}-reduced mana cost ({{G}}{{G}})"
    );
}

#[test]
fn lane_a_wave_a12_bloatfly_swarm_prevents_damage_and_gives_rad_for_removed_counters() {
    use spellwake_engine::effects::CounterKind;
    let vocab = Arc::new(
        CreatureTypeVocabulary::new(
            "wave-a12-bloatfly".to_string(),
            [1u8; 32],
            vec!["Insect".to_string(), "Mutant".to_string()],
        )
        .expect("vocab"),
    );
    let bloatfly = compile_card(
        &vocab,
        "Bloatfly Swarm",
        "Creature — Insect Mutant",
        Some("{3}{B}"),
        Some(("0", "0")),
        "Flying\nThis creature enters with five +1/+1 counters on it.\nIf damage would be dealt to this creature while it has a +1/+1 counter on it, prevent that damage, remove that many +1/+1 counters from it, then give each player a rad counter for each +1/+1 counter removed this way.",
    );
    let bolt = compile_card(
        &vocab,
        "Lightning Bolt",
        "Instant",
        Some("{R}"),
        None,
        "Lightning Bolt deals 3 damage to any target.",
    );

    let game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bloatfly,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bolt.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bolt,
            },
        ],
        &[
            (ALICE, ManaType::Black, 1),
            (ALICE, ManaType::Red, 2),
            (ALICE, ManaType::Colourless, 3),
        ],
        10,
    );

    // Cast Bloatfly Swarm -> enters with 5 +1/+1 counters.
    let bloatfly_id = object(&game, 1).id();
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: bloatfly_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1), (ManaType::Colourless, 3)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let game = resolve_top(&game);
    let bloatfly_id = object(&game, 1).id();
    assert_eq!(
        game.execution()
            .counters_of_kind(bloatfly_id, CounterKind::PlusOne),
        5.into()
    );

    // First Bolt (3 damage): prevented, 3 counters removed (2 left), each player gets 3 rad.
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 2).id(),
            target: Some(TargetRef::Object(bloatfly_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let game = resolve_top(&game);
    assert_eq!(object(&game, 1).zone(), ObjectZone::Battlefield);
    assert_eq!(
        game.execution()
            .counters_of_kind(bloatfly_id, CounterKind::PlusOne),
        2.into()
    );
    assert_eq!(
        game.execution()
            .player_counters_of_kind(ALICE, CounterKind::Rad),
        3.into()
    );
    assert_eq!(
        game.execution()
            .player_counters_of_kind(BOB, CounterKind::Rad),
        3.into()
    );

    // Second Bolt (3 damage > 2 counters): prevented, only 2 counters removed, so +2 rad (total 5, not 6).
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 3).id(),
            target: Some(TargetRef::Object(bloatfly_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let game = resolve_top(&game);
    assert_eq!(
        game.execution()
            .player_counters_of_kind(ALICE, CounterKind::Rad),
        5.into(),
        "Bloatfly Swarm must give rad counters equal to +1/+1 counters actually removed"
    );
    assert_eq!(
        game.execution()
            .player_counters_of_kind(BOB, CounterKind::Rad),
        5.into()
    );
}

#[test]
fn lane_a_wave_a12_kharn_the_betrayer_prevents_damage_transfers_control_and_draws() {
    let vocab = Arc::new(
        CreatureTypeVocabulary::new(
            "wave-a12-kharn".to_string(),
            [1u8; 32],
            vec!["Astartes".to_string(), "Berserker".to_string()],
        )
        .expect("vocab"),
    );
    let kharn = compile_card(
        &vocab,
        "Khârn the Betrayer",
        "Legendary Creature — Astartes Berserker",
        Some("{3}{R}"),
        Some(("5", "1")),
        "Berzerker — Khârn the Betrayer attacks or blocks each combat if able.\nSigil of Corruption — When you lose control of Khârn the Betrayer, draw two cards.\nThe Betrayer — If damage would be dealt to Khârn the Betrayer, prevent that damage and an opponent of your choice gains control of it.",
    );
    let shock = compile_card(
        &vocab,
        "Shock",
        "Instant",
        Some("{R}"),
        None,
        "Shock deals 2 damage to any target.",
    );

    let game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: kharn,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: shock,
            },
        ],
        &[(ALICE, ManaType::Red, 1)],
        10,
    );

    let kharn_id = object(&game, 1).id();
    let alice_hand_before = game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Hand(ALICE))
        .count();

    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 2).id(),
            target: Some(TargetRef::Object(kharn_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    // Resolve Shock (damage prevented, Bob gains control of Kharn, Sigil of Corruption triggers).
    let game = resolve_top(&game);
    assert_eq!(object(&game, 1).zone(), ObjectZone::Battlefield);
    let kharn_chars = game
        .execution()
        .current_characteristics(kharn_id)
        .unwrap()
        .unwrap();
    assert_eq!(
        kharn_chars.controller,
        Some(BOB),
        "Kharn the Betrayer must transfer control to Bob when damage is prevented"
    );

    // Resolve Sigil of Corruption trigger.
    let game = resolve_top(&game);
    let alice_hand_after = game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Hand(ALICE))
        .count();
    assert_eq!(
        alice_hand_after,
        alice_hand_before - 1 + 2,
        "Alice must draw 2 cards from Sigil of Corruption after losing control of Kharn"
    );
}

#[test]
fn lane_a_wave_a12_xathrid_demon_upkeep_cant_sacrifice_taps_and_loses_life() {
    let vocab = test_vocab();
    let demon = compile_card(
        &vocab,
        "Xathrid Demon",
        "Creature — Demon",
        Some("{3}{B}{B}{B}"),
        Some(("7", "7")),
        "Flying, trample\nAt the beginning of your upkeep, sacrifice a creature other than this creature, then each opponent loses life equal to the sacrificed creature's power. If you can't sacrifice a creature, tap this creature and you lose 7 life.",
    );

    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: demon,
        }],
        &[],
        10,
    );

    // Advance from Turn 1 Alice Main1 through Bob's turn to Turn 3 Alice Upkeep.
    let mut safety = 0usize;
    while !game.turn().is_some_and(|t| {
        t.position().number >= 3
            && game.execution().window().active_player() == ALICE
            && t.position().step == Step::Upkeep
    }) {
        safety += 1;
        assert!(safety < 400, "failed to reach Alice's upkeep");
        if game.pending_decision().is_some() {
            panic!("unexpected decision while advancing to upkeep");
        }
        game = pass(&game);
    }

    game = resolve_top(&game);
    assert_eq!(
        object(&game, 1).tapped(),
        Some(true),
        "Xathrid Demon must tap when no other creature can be sacrificed"
    );
    assert_eq!(
        life(&game, ALICE),
        13.into(),
        "Alice must lose 7 life when Xathrid Demon cannot sacrifice another creature"
    );
    assert_eq!(life(&game, BOB), 20.into());
}

// ============================================================================
// Primitive Lifecycle Matrix Tests (CR 604.3, 605.1a/b, 608, 614.12, 616)
// ============================================================================

#[test]
fn lifecycle_matrix_cr604_3_grist_off_battlefield_vs_on_battlefield() {
    let vocab = test_vocab();
    let grist = try_compile_card(
        &vocab,
        "Grist, the Hunger Tide",
        "Legendary Artifact",
        Some("{1}{B}{G}"),
        None,
        "As long as Grist isn't on the battlefield, it's a 1/1 Insect creature in addition to its other types.",
    )
    .expect("off-battlefield CDA card must compile");

    let game = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: grist.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: grist.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: grist,
            },
        ],
        &[],
    );

    let hand_view = game
        .execution()
        .current_characteristics(object(&game, 1).id())
        .expect("eval")
        .expect("hand view");
    let gy_view = game
        .execution()
        .current_characteristics(object(&game, 2).id())
        .expect("eval")
        .expect("gy view");
    let bf_view = game
        .execution()
        .current_characteristics(object(&game, 3).id())
        .expect("eval")
        .expect("bf view");

    assert!(
        hand_view.is_creature(),
        "CR 604.3: Grist is a creature in hand"
    );
    assert_eq!(
        hand_view
            .power_toughness
            .as_ref()
            .map(|pt| (&pt.derived.power, &pt.derived.toughness)),
        Some((&1.into(), &1.into())),
        "CR 604.3: Grist is 1/1 in hand"
    );
    assert!(
        gy_view.is_creature(),
        "CR 604.3: Grist is a creature in graveyard"
    );
    assert!(
        !bf_view.is_creature(),
        "CR 604.3: Grist is NOT a creature while on the battlefield"
    );
}

#[test]
fn lifecycle_matrix_cr605_1a_lions_eye_diamond_mana_ability_discards_hand_and_sacrifices() {
    let vocab = test_vocab();
    let led = try_compile_card(
        &vocab,
        "Lion's Eye Diamond",
        "Artifact",
        Some("{0}"),
        None,
        "Discard your hand, Sacrifice this artifact: Add three mana of any one color. Activate only as an instant.",
    )
    .expect("Lion's Eye Diamond must compile");
    assert!(
        !led.mana.is_empty(),
        "CR 605.1a: Lion's Eye Diamond must lower as a mana ability, not a stack activated ability"
    );
    assert!(
        led.activated.is_empty(),
        "CR 605.1a: Lion's Eye Diamond must not fall back to stack-using activated abilities"
    );

    let bear = try_compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    )
    .expect("Grizzly Bears");

    let game = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: led,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bear,
            },
        ],
        &[],
    );

    let led_id = object(&game, 1).id();
    let mana_ref = game
        .execution()
        .current_characteristics(led_id)
        .expect("eval")
        .expect("view")
        .mana_abilities()
        .into_iter()
        .next()
        .expect("LED exposes an activatable mana ability");

    let game = advance(
        &game,
        ALICE,
        GameCommand::ActivateMana {
            source: led_id,
            ability: mana_ref,
        },
    )
    .into_state();
    let decision = game
        .pending_decision()
        .expect("LED prompts for mana color")
        .id();
    let game = advance(
        &game,
        ALICE,
        GameCommand::Reply {
            decision,
            choice: DecisionReply::ManaColor(ManaType::Blue),
        },
    )
    .into_state();

    assert_eq!(game.execution().mana(ALICE, ManaType::Blue), 3.into());
    assert_eq!(object(&game, 1).zone(), ObjectZone::Graveyard(ALICE));
    assert_eq!(object(&game, 2).zone(), ObjectZone::Graveyard(ALICE));
}

#[test]
fn lifecycle_matrix_cr608_ability_resolution_count_increments_at_start() {
    let vocab = test_vocab();
    let omnath = try_compile_card(
        &vocab,
        "Omnath, Locus of Creation",
        "Legendary Creature — Elemental",
        Some("{R}{G}{W}{U}"),
        Some(("4", "4")),
        "When Omnath, Locus of Creation enters, draw a card.\nLandfall — Whenever a land you control enters, you gain 4 life if this is the first time this ability has resolved this turn. If it's the second time, add {R}{G}{W}{U}. If it's the third time, Omnath deals 4 damage to each opponent and each planeswalker you don't control.",
    )
    .expect("Omnath must compile");
    let forest =
        try_compile_card(&vocab, "Forest", "Basic Land — Forest", None, None, "").expect("Forest");

    let game = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: omnath,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: forest,
            },
        ],
        &[],
    );

    let land_id = object(&game, 2).id();
    let game = advance(&game, ALICE, GameCommand::PlayLand { land: land_id }).into_state();
    let game = resolve_top(&game);
    assert_eq!(
        life(&game, ALICE),
        24.into(),
        "1st landfall resolution must see AbilityResolvedCountThisTurn == 1 and gain 4 life"
    );
}

#[test]
fn wave_c15_silhouette_prevents_targeting_spell_damage() {
    let vocab = Arc::new(
        CreatureTypeVocabulary::new(
            "wave-c15-gp1".to_string(),
            [0u8; 32],
            ["Bear"].into_iter().map(str::to_string).collect(),
        )
        .expect("vocab"),
    );
    let silhouette = compile_card(
        &vocab,
        "Silhouette",
        "Instant",
        Some("{1}{U}"),
        None,
        "Choose target creature. If a spell or ability that targets that creature would cause a source to deal damage to that creature this turn, prevent that damage.",
    );
    let bolt = compile_card(
        &vocab,
        "Lightning Bolt",
        "Instant",
        Some("{R}"),
        None,
        "Lightning Bolt deals 3 damage to any target.",
    );
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );

    let game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: silhouette,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bolt,
            },
        ],
        &[
            (ALICE, ManaType::Blue, 1),
            (ALICE, ManaType::Colourless, 1),
            (ALICE, ManaType::Red, 1),
        ],
        8,
    );
    let bear_id = object(&game, 1).id();
    let silhouette_id = object(&game, 2).id();
    let bolt_id = object(&game, 3).id();

    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: silhouette_id,
            target: Some(TargetRef::Object(bear_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let game = resolve_top(&game);

    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: bolt_id,
            target: Some(TargetRef::Object(bear_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let game = resolve_top(&game);

    assert_eq!(
        object(&game, 1).zone(),
        ObjectZone::Battlefield,
        "Grizzly Bears must survive Lightning Bolt because Silhouette prevented targeting spell damage"
    );
}

#[test]
fn wave_c15_overblaze_doubles_damage_dealt_by_target_permanent() {
    let vocab = Arc::new(
        CreatureTypeVocabulary::new(
            "wave-c15-gp2".to_string(),
            [0u8; 32],
            ["Human", "Wizard"]
                .into_iter()
                .map(str::to_string)
                .collect(),
        )
        .expect("vocab"),
    );
    let overblaze = compile_card(
        &vocab,
        "Overblaze",
        "Instant — Arcane",
        Some("{3}{R}"),
        None,
        "Each time target permanent would deal damage to a permanent or player this turn, it deals double that damage to that permanent or player instead.\nSplice onto Arcane {2}{R}{R}",
    );
    let pinger = compile_card(
        &vocab,
        "Prodigal Pyromancer",
        "Creature — Human Wizard",
        Some("{2}{R}"),
        Some(("1", "1")),
        "Haste\n{T}: This creature deals 2 damage to target opponent.",
    );

    let game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: pinger,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: overblaze,
            },
        ],
        &[(ALICE, ManaType::Red, 1), (ALICE, ManaType::Colourless, 3)],
        8,
    );
    let pinger_id = object(&game, 1).id();
    let overblaze_id = object(&game, 2).id();
    assert_eq!(life(&game, BOB), 20.into());

    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: overblaze_id,
            target: Some(TargetRef::Object(pinger_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1), (ManaType::Colourless, 3)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let game = resolve_top(&game);

    let game = advance(
        &game,
        ALICE,
        GameCommand::ActivateAbility {
            source: pinger_id,
            ability: first_activated_id(&game, 1),
            target: TargetRef::Player(BOB),
            payment: None,
        },
    )
    .into_state();
    let game = resolve_top(&game);

    assert_eq!(
        life(&game, BOB),
        16.into(),
        "Overblaze must double Prodigal Pyromancer's 2 damage to 4 damage"
    );
}

#[test]
fn lane_a_wave_a13_comeuppance_reflects_noncreature_to_controller_and_creature_to_itself() {
    let vocab = test_vocab();
    let comeuppance = compile_card(
        &vocab,
        "Comeuppance",
        "Instant",
        Some("{3}{W}"),
        None,
        "Prevent all damage that would be dealt to you and planeswalkers you control this turn by sources you don't control. If damage from a creature source is prevented this way, Comeuppance deals that much damage to that creature. If damage from a noncreature source is prevented this way, Comeuppance deals that much damage to the source's controller.",
    );
    let shock = compile_card(
        &vocab,
        "Shock",
        "Instant",
        Some("{R}"),
        None,
        "Shock deals 2 damage to any target.",
    );
    let pinger = compile_card(
        &vocab,
        "Prodigal Pyromancer",
        "Creature — Human Wizard",
        Some("{2}{R}"),
        Some(("1", "1")),
        "Haste\n{T}: This creature deals 1 damage to any target.",
    );
    let pinger_ab = pinger.activated[0].id;

    let game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: comeuppance,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: shock,
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: pinger,
            },
        ],
        &[(ALICE, ManaType::White, 4), (BOB, ManaType::Red, 1)],
        6,
    );

    // Alice casts and resolves Comeuppance with {3}{W}.
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 4)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let game = resolve_top(&game);

    // Pass priority to Bob so Bob casts Shock targeting Alice.
    let game = pass(&game);
    let game = advance(
        &game,
        BOB,
        GameCommand::CastWithResources {
            spell: object(&game, 2).id(),
            target: Some(TargetRef::Player(ALICE)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let game = resolve_top(&game);

    assert_eq!(
        life(&game, ALICE),
        20.into(),
        "Comeuppance must prevent Shock's 2 damage to Alice"
    );
    assert_eq!(
        life(&game, BOB),
        18.into(),
        "Comeuppance must deal 2 damage back to Shock's controller (Bob)"
    );

    // Now Bob activates Prodigal Pyromancer targeting Alice.
    let game = pass(&game);
    let pinger_id = object(&game, 3).id();
    let game = advance(
        &game,
        BOB,
        GameCommand::ActivateAbility {
            source: pinger_id,
            ability: pinger_ab,
            target: TargetRef::Player(ALICE),
            payment: None,
        },
    )
    .into_state();
    let game = resolve_top(&game);

    assert_eq!(
        life(&game, ALICE),
        20.into(),
        "Comeuppance must prevent Prodigal Pyromancer's 1 damage to Alice"
    );
    assert_eq!(
        life(&game, BOB),
        18.into(),
        "Comeuppance must not deal creature damage back to Bob"
    );
    assert_eq!(
        object(&game, 3).zone(),
        ObjectZone::Graveyard(BOB),
        "Comeuppance must deal 1 damage to Prodigal Pyromancer, killing it"
    );
}

#[test]
fn lane_a_wave_a13_tezzeret_first_artifact_activation_each_turn_costs_two_less() {
    let vocab = test_vocab();
    let tezzeret_card = InventoryCard {
        scryfall_id: "00000000-0000-0000-0000-00000000a131".to_string(),
        oracle_id: Some("00000000-0000-0000-0000-00000000a131".to_string()),
        name: "Tezzeret, Betrayer of Flesh".to_string(),
        layout: "normal".to_string(),
        faces: vec![CatalogFace {
            name: "Tezzeret, Betrayer of Flesh".to_string(),
            type_line: Some("Legendary Planeswalker — Tezzeret".to_string()),
            oracle_text: Some(
                "The first activated ability of an artifact you activate each turn costs {2} less to activate.\n+1: Draw two cards. Then discard two cards unless you discard an artifact card.\n−2: Target artifact becomes an artifact creature. If it isn't a Vehicle, it has base power and toughness 4/4.\n−6: You get an emblem with \"Whenever an artifact you control becomes tapped, draw a card.\"".to_string(),
            ),
            mana_cost: Some("{2}{U}{U}".to_string()),
            power: None,
            toughness: None,
        }],
        legalities: BTreeMap::new(),
        eligible_formats: Vec::new(),
        required_by_base_formats: true,
        program_evidence: "v2-gameplay-test",
    };
    let tezzeret_inv = spellwake_content::Inventory::single_custom(
        tezzeret_card,
        vec![Some("4".to_string())],
        vec![None],
        None,
        vec!["U".to_string()],
    );
    let tezzeret = spellwake_card_programs::v2_lowering::compile_v2_with_inventory(
        &tezzeret_inv.cards[0],
        Some(&tezzeret_inv),
        &vocab,
        true,
    )
    .expect("Tezzeret, Betrayer of Flesh must compile");
    let relic = compile_card(
        &vocab,
        "Healing Relic",
        "Artifact",
        Some("{2}"),
        None,
        "{2}: You gain 1 life.",
    );
    let relic_ab = relic.activated[0].id;

    let game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: tezzeret,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: relic,
            },
        ],
        &[(ALICE, ManaType::Blue, 4), (ALICE, ManaType::Colourless, 2)],
        6,
    );

    // Cast Tezzeret so it enters the battlefield with 4 loyalty counters.
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 4)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let game = resolve_top(&game);
    assert_eq!(object(&game, 1).zone(), ObjectZone::Battlefield);

    let relic_id = object(&game, 2).id();

    // First activation this turn costs {2} less -> free ({0}), leaving Alice's {2} untouched!
    let game = advance(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: relic_id,
            ability: relic_ab,
            payment: None,
        },
    )
    .into_state();
    let game = resolve_top(&game);
    assert_eq!(
        life(&game, ALICE),
        21.into(),
        "First artifact activation must be discounted by {{2}} and resolve for free"
    );

    // Second activation in the same turn must NOT get the {2} discount.
    let second_free = game.advance(GameInput {
        basis: game.basis().clone(),
        actor: ALICE,
        command: GameCommand::ActivateUntargetedAbility {
            source: relic_id,
            ability: relic_ab,
            payment: None,
        },
    });
    assert!(
        second_free.is_err(),
        "Second artifact activation in the same turn must fail without paying {{2}}"
    );

    // Paying the remaining {2} succeeds for the second activation.
    let game = advance(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: relic_id,
            ability: relic_ab,
            payment: pay_mana(&[(ManaType::Colourless, 2)]),
        },
    )
    .into_state();
    let game = resolve_top(&game);
    assert_eq!(life(&game, ALICE), 22.into());
}

#[test]
fn lane_a_wave_a13_cemetery_illuminator_casts_matching_type_from_top_of_library() {
    let vocab = test_vocab();
    let illuminator = compile_card(
        &vocab,
        "Cemetery Illuminator",
        "Creature — Spirit",
        Some("{1}{U}{U}"),
        Some(("2", "3")),
        "Flying\nWhenever this creature enters or attacks, exile a card from a graveyard.\nYou may look at the top card of your library any time.\nOnce each turn, you may cast a spell from the top of your library if it shares a card type with a card exiled with this creature.",
    );
    let gy_instant = compile_card(&vocab, "Opt", "Instant", Some("{U}"), None, "Draw a card.");
    let top_instant = compile_card(
        &vocab,
        "Shock",
        "Instant",
        Some("{R}"),
        None,
        "Shock deals 2 damage to any target.",
    );

    let game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: illuminator,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: gy_instant,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: top_instant,
            },
        ],
        &[(ALICE, ManaType::Blue, 3), (ALICE, ManaType::Red, 1)],
        6,
    );

    // Cast Cemetery Illuminator and resolve it + its ETB exile trigger (exiles Opt from Bob's graveyard).
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 3)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let game = resolve_top(&game);
    let game = resolve_top(&game);
    assert_eq!(
        object(&game, 2).zone(),
        ObjectZone::Exile,
        "Cemetery Illuminator ETB must exile Opt from Bob's graveyard"
    );

    // Now Alice can cast Shock (Instant) from the top of her library because Opt (Instant) is exiled with Illuminator.
    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 3).id(),
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let game = resolve_top(&game);
    assert_eq!(
        life(&game, BOB),
        18.into(),
        "Alice must be able to cast Shock from top of library sharing Instant with exiled Opt"
    );
}

#[test]
fn wave_c16_desertion_counters_creature_onto_your_battlefield() {
    let vocab = Arc::new(
        CreatureTypeVocabulary::new(
            "wave-c16-gp1".to_string(),
            [0u8; 32],
            ["Bear"].into_iter().map(str::to_string).collect(),
        )
        .expect("vocab"),
    );
    let desertion = compile_card(
        &vocab,
        "Desertion",
        "Instant",
        Some("{3}{U}{U}"),
        None,
        "Counter target spell. If an artifact or creature spell is countered this way, put that card onto the battlefield under your control instead of into its owner's graveyard.",
    );
    let bears = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );

    let game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bears,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: desertion,
            },
        ],
        &[
            (ALICE, ManaType::Green, 1),
            (ALICE, ManaType::Colourless, 1),
            (BOB, ManaType::Blue, 2),
            (BOB, ManaType::Colourless, 3),
        ],
        8,
    );
    let bears_id = object(&game, 1).id();
    let desertion_id = object(&game, 2).id();

    let game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: bears_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    // Alice passes priority so Bob can respond with Desertion.
    let game = pass(&game);
    let bears_stack_entry = game
        .execution()
        .window()
        .entries()
        .last()
        .expect("Grizzly Bears on stack")
        .id();
    let game = advance(
        &game,
        BOB,
        GameCommand::CastWithResources {
            spell: desertion_id,
            target: Some(TargetRef::Stack(bears_stack_entry)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 2), (ManaType::Colourless, 3)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let game = resolve_top(&game);

    assert_eq!(
        object(&game, 1).zone(),
        ObjectZone::Battlefield,
        "Desertion must put countered creature spell onto the battlefield"
    );
    let bears_ctrl = game
        .execution()
        .evaluated_characteristics()
        .expect("evaluated characteristics")
        .get(object(&game, 1).id())
        .and_then(|v| v.controller);
    assert_eq!(
        bears_ctrl,
        Some(BOB),
        "Desertion must put countered creature onto the battlefield under Desertion's controller"
    );
}

#[test]
fn wave_c16_memory_vessel_exiles_seven_and_blocks_playing_from_hand() {
    let vocab = Arc::new(
        CreatureTypeVocabulary::new(
            "wave-c16-gp2".to_string(),
            [0u8; 32],
            ["Bear"].into_iter().map(str::to_string).collect(),
        )
        .expect("vocab"),
    );
    let vessel = compile_card(
        &vocab,
        "Memory Vessel",
        "Artifact",
        Some("{5}"),
        None,
        "{T}, Exile this artifact: Each player exiles the top seven cards of their library. Until your next turn, players may play cards they exiled this way, and they can't play cards from their hand. Activate only as a sorcery.",
    );
    let bolt = compile_card(
        &vocab,
        "Lightning Bolt",
        "Instant",
        Some("{R}"),
        None,
        "Lightning Bolt deals 3 damage to any target.",
    );

    let game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: vessel,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: bolt,
            },
        ],
        &[(ALICE, ManaType::Red, 1)],
        10,
    );
    let vessel_id = object(&game, 1).id();
    let bolt_id = object(&game, 2).id();

    let game = advance(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: vessel_id,
            ability: first_activated_id(&game, 1),
            payment: None,
        },
    )
    .into_state();
    let game = resolve_top(&game);

    assert_eq!(
        object(&game, 1).zone(),
        ObjectZone::Exile,
        "Memory Vessel must be exiled as part of its activation cost"
    );
    let exiled_count = game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|obj| obj.zone() == ObjectZone::Exile)
        .count();
    assert!(
        exiled_count >= 15,
        "Memory Vessel itself plus 7 cards from each player's library must be exiled, got {exiled_count}"
    );

    let cast_from_hand_res = game.advance(GameInput {
        basis: game.basis().clone(),
        actor: ALICE,
        command: GameCommand::CastWithResources {
            spell: bolt_id,
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    });
    assert!(
        cast_from_hand_res.is_err(),
        "Memory Vessel must prohibit casting spells from hand until controller's next turn"
    );
}

#[path = "../../../tests/domains/rules-engine/benchmarks/reported-cards/gameplay.rs"]
mod reported_cards;
#[test]
fn wave_b13_cairn_wanderer_inherits_protection_and_landwalk_from_graveyard() {
    let vocab = test_vocab();
    let cairn_wanderer = compile_card(
        &vocab,
        "Cairn Wanderer",
        "Creature \u{2014} Shapeshifter",
        Some("{4}{B}"),
        Some(("4", "4")),
        "Changeling\nAs long as a creature card with flying is in a graveyard, this creature has flying. The same is true for fear, first strike, double strike, deathtouch, haste, landwalk, lifelink, protection, reach, trample, shroud, and vigilance.",
    );
    let donor = compile_card(
        &vocab,
        "Swamp Knight Donor",
        "Creature \u{2014} Knight",
        Some("{2}{W}"),
        Some(("2", "2")),
        "Protection from red, swampwalk",
    );

    let game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: cairn_wanderer,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: donor,
            },
        ],
        &[],
        0,
    );

    let eval = game.execution().evaluated_characteristics().unwrap();
    let cw = eval
        .get(object(&game, 1).id())
        .expect("cairn wanderer evaluated");
    assert!(
        cw.has_keyword(spellwake_engine::characteristics::KeywordAbility::ProtectionFromRed),
        "Cairn Wanderer must inherit ProtectionFromRed from creature card in graveyard"
    );
    assert!(
        cw.has_keyword(spellwake_engine::characteristics::KeywordAbility::Swampwalk),
        "Cairn Wanderer must inherit Swampwalk from creature card in graveyard"
    );
    assert!(
        !cw.has_keyword(spellwake_engine::characteristics::KeywordAbility::ProtectionFromBlue),
        "Cairn Wanderer must not inherit unrelated protection keywords"
    );
    assert!(
        !cw.has_keyword(spellwake_engine::characteristics::KeywordAbility::Islandwalk),
        "Cairn Wanderer must not inherit unrelated landwalk keywords"
    );
}

#[test]
fn wave_b13_deification_planeswalker_hexproof_and_leave_one_loyalty() {
    let vocab = test_vocab();
    let deification = compile_card(
        &vocab,
        "Deification",
        "Enchantment",
        Some("{1}{W}"),
        None,
        "As this enchantment enters, choose a planeswalker type.\nPlaneswalkers you control of the chosen type have hexproof.\nAs long as you control a creature, if damage dealt to a planeswalker you control of the chosen type would result in all loyalty counters on it being removed, instead all but one of those counters are removed.",
    );
    let mut jace = compile_card(&vocab, "Jace Test", "Artifact", Some("{2}{U}"), None, "");
    jace.card_types =
        std::collections::BTreeSet::from([spellwake_engine::program::CardType::Planeswalker]);
    jace.planeswalker_subtypes =
        std::collections::BTreeSet::from([spellwake_engine::program::PlaneswalkerSubtype::Jace]);
    jace.printed_loyalty = Some(3.into());
    let bear = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let burn = compile_card(
        &vocab,
        "Planeswalker Burn Test",
        "Sorcery",
        Some("{R}"),
        None,
        "Planeswalker Burn Test deals 5 damage to target planeswalker.",
    );

    let mut game = start_game_with_padding(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: deification,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: jace,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: burn,
            },
        ],
        &[
            (ALICE, ManaType::White, 1),
            (ALICE, ManaType::Blue, 1),
            (ALICE, ManaType::Colourless, 3),
            (ALICE, ManaType::Red, 1),
        ],
        0,
    );

    // Cast Jace Test so it enters the battlefield with 3 loyalty counters.
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 2).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1), (ManaType::Colourless, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(object(&game, 2).zone(), ObjectZone::Battlefield);

    // Cast Deification and choose planeswalker type Jace as it enters.
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::White, 1), (ManaType::Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    if let Some(pending) = game.pending_decision() {
        assert!(
            matches!(pending.frame(), RuleFrame::PromptChoice(_)),
            "expected Deification planeswalker-type PromptChoice, got {:?}",
            pending.frame()
        );
        game = reply(
            &game,
            DecisionReply::PromptChoice(
                spellwake_engine::toolbox::PromptChoiceReply::PlaneswalkerType(
                    spellwake_engine::program::PlaneswalkerSubtype::Jace,
                ),
            ),
        );
    }
    assert_eq!(object(&game, 1).zone(), ObjectZone::Battlefield);

    let jace_id = object(&game, 2).id();
    let jace_chars = game
        .execution()
        .current_characteristics(jace_id)
        .unwrap()
        .unwrap();
    assert!(
        jace_chars.has_keyword(spellwake_engine::characteristics::KeywordAbility::Hexproof),
        "Deification must grant Hexproof to planeswalkers you control of the chosen type"
    );

    // Alice deals 5 damage to her own 3-loyalty Jace while controlling Grizzly Bears.
    // Deification replaces removing all 3 loyalty counters with removing all but 1 -> Jace survives at 1 loyalty!
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&game, 4).id(),
            target: Some(TargetRef::Object(jace_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 2).zone(),
        ObjectZone::Battlefield,
        "Jace must survive lethal damage at 1 loyalty due to Deification"
    );
    assert_eq!(
        game.execution()
            .counters_of_kind(jace_id, spellwake_engine::effects::CounterKind::Loyalty),
        1.into(),
        "Deification must leave exactly 1 loyalty counter on Jace"
    );
}
