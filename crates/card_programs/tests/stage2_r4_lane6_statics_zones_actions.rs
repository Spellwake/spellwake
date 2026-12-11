//! Behavioral, compilation, and fail-closed tests for Stage 2 Round 4 Lane 6
//! (Final Push: Statics, Replacements, Zones & Actions — 10 cards):
//! 1. `All-Star Kicker` (`PlayerKeywordAction::PassTheBall`)
//! 2. `Your Wish Is My Command` (`ImmediateCastSpec::bonus_max_modes`)
//! 3. `The Countdown Is at One` (`StaticDamageRecipient::SubgameNonWinners`)
//! 4. `Personal Decoy` (`StaticModifierRule::ExileSelfIfWouldLeaveBattlefield`)
//! 5. `Trial and Error` (`StackTargetSelector::Source` + `StackOpKind::Copy` on `SelfSpellCounteredOrFizzled`)
//! 6. `Exit Through the Grift Shop` (`UnGamePlayer` THS `BidLife` + `AnnounceCardName` graveyard binding)
//! 7. `Space Beleren` (`BlockingRestriction::BlockedOnlyBySameSector`)
//! 8. `Ambiguity` (`PromptDomain::Options` with `min: 0, max: 1` and 2 non-empty branches)
//! 9. `Plant a Sapling // Fully-Grown Treefolk` (`LibraryOrderPos::ShuffleIntoTransformed`)
//! 10. `Yawgmoth's Testament` (`PublicZoneDestination::Exile -> PublicZoneDestination::Library`)

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::{
    LoweringError, compile_v2_with_inventory, compile_v2_with_reason,
};
use spellwake_content::{CatalogFace, Inventory, InventoryCard};
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_contracts::names::NameRules;
use spellwake_engine::{
    characteristics::{
        BlockingRestriction, StaticContinuousAbility, StaticModifierRule, StaticPart,
    },
    combat::{AttackDeclaration, BlockDeclaration, CombatDecision, CombatRules},
    effects::{DecisionReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, NativeCandidate, RuleFrame},
    mana::{CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{
        Instruction, ObjectFilter, Program, ProgramKind, PublicZoneDestination, TemporaryRuleKind,
    },
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    toolbox::{
        ContinuousPayload, LibraryOrderPos, ObjectQuery, PlayerKeywordAction, PlayerMutation,
        PromptChoiceReply, QuerySlice, QueryZone, ResolvedPromptDomain, StackOpKind, TagKey,
        TagValue, ZoneDest, ZoneOpSpec,
    },
    turn::{Step, TurnStart},
    variants::TeamId,
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);
const CAROL: SeatId = SeatId(2);
const DAVE: SeatId = SeatId(3);
const SPACE_SECTOR_PARTITION_ID: u16 = 0x5350;

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members: Vec<String> = vec![
        "Athlete",
        "Bear",
        "Duck",
        "Elemental",
        "Human",
        "Jace",
        "Orc",
        "Soldier",
        "Treefolk",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("r4-lane6-vocab".to_owned(), [0u8; 32], members)
            .expect("valid vocab"),
    )
}

fn make_card(
    name: &str,
    type_line: &str,
    mana_cost: Option<&str>,
    pt: Option<(&str, &str)>,
    oracle_text: &str,
    required_by_base_formats: bool,
) -> InventoryCard {
    InventoryCard {
        scryfall_id: format!("r4-lane6-{name}"),
        oracle_id: Some(format!("oracle-{name}")),
        name: name.to_owned(),
        layout: "normal".to_owned(),
        faces: vec![CatalogFace {
            name: name.to_owned(),
            type_line: Some(type_line.to_owned()),
            oracle_text: Some(oracle_text.to_owned()),
            mana_cost: mana_cost.map(str::to_owned),
            power: pt.map(|(p, _)| p.to_owned()),
            toughness: pt.map(|(_, t)| t.to_owned()),
            color_indicator: None,
        }],
        legalities: BTreeMap::new(),
        eligible_formats: Vec::new(),
        required_by_base_formats,
        program_evidence: "test",
    }
}

fn compile_non_base(
    vocab: &CreatureTypeVocabulary,
    name: &str,
    type_line: &str,
    mana_cost: Option<&str>,
    pt: Option<(&str, &str)>,
    oracle_text: &str,
) -> Program {
    let card = make_card(name, type_line, mana_cost, pt, oracle_text, false);
    let program = compile_v2_with_reason(&card, vocab)
        .unwrap_or_else(|e| panic!("expected `{name}` to compile, got: {e:?}"));
    program
        .validate(vocab)
        .unwrap_or_else(|e| panic!("expected `{name}` to validate, got: {e:?}"));
    program
}

fn compile_planeswalker(
    vocab: &CreatureTypeVocabulary,
    name: &str,
    type_line: &str,
    mana_cost: &str,
    loyalty: &str,
    colors: Vec<&str>,
    oracle_text: &str,
) -> Program {
    let card = make_card(name, type_line, Some(mana_cost), None, oracle_text, false);
    let inv = Inventory::single_custom(
        card.clone(),
        vec![Some(loyalty.to_owned())],
        vec![None],
        None,
        colors.into_iter().map(str::to_owned).collect(),
    );
    let program = compile_v2_with_inventory(&card, Some(&inv), vocab, true)
        .unwrap_or_else(|e| panic!("expected planeswalker `{name}` to compile, got: {e:?}"));
    program
        .validate(vocab)
        .unwrap_or_else(|e| panic!("expected planeswalker `{name}` to validate, got: {e:?}"));
    program
}

fn mana_pay(mana_type: ManaType, amount: i64) -> CastingPayment {
    CastingPayment {
        mana: Some(ManaPayment {
            spend: vec![ManaSpend {
                mana_type,
                amount: amount.into(),
            }],
            from_lots: BTreeMap::new(),
        }),
        ..CastingPayment::default()
    }
}

fn spell_instructions(program: &Program) -> &[Instruction] {
    match &program.kind {
        ProgramKind::Spell(spell) => &spell.body.instructions,
        _ => panic!("expected Spell program"),
    }
}

fn start_game(
    vocab: Arc<CreatureTypeVocabulary>,
    active: SeatId,
    mut cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
    step: Step,
) -> GameState {
    for (seat_idx, seat) in [ALICE, BOB].into_iter().enumerate() {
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
        "r4-lane6-test".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "r4-lane6-v1".into(),
        "r4-lane6-test".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    GameState::initialize_scheduled(
        GameId(1),
        context,
        GameSeed::with_uniform_life(
            vec![ALICE, BOB],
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
    .expect("initialize game")
    .into_state()
    .with_entropy(spellwake_engine::shuffle::EntropyTape::new(vec![0u64; 64]))
}

fn start_team_game(
    vocab: Arc<CreatureTypeVocabulary>,
    active: SeatId,
    mut cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
    step: Step,
) -> GameState {
    for (seat_idx, seat) in [ALICE, BOB, CAROL, DAVE].into_iter().enumerate() {
        let base = 5000 * (seat_idx as u64 + 1);
        for i in 0..6 {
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
        "r4-lane6-team-test".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "r4-lane6-v1".into(),
        "r4-lane6-team-test".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let mut seed = GameSeed::with_uniform_life(
        vec![ALICE, BOB, CAROL, DAVE],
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
    );
    seed.table_variant = spellwake_engine::variants::TableVariant::TwoHeadedGiant;
    seed.seat_teams = BTreeMap::from([
        (ALICE, TeamId(0)),
        (CAROL, TeamId(0)),
        (BOB, TeamId(1)),
        (DAVE, TeamId(1)),
    ]);
    GameState::initialize_scheduled(GameId(2), context, seed, TurnStart { number: 1, step })
        .expect("initialize team game")
        .into_state()
        .with_entropy(spellwake_engine::shuffle::EntropyTape::new(vec![0u64; 64]))
}

fn current_id(game: &GameState, card: u64) -> ObjectId {
    game.execution()
        .window()
        .cards()
        .current_identity(CardId(card))
        .expect("card id")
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

fn resolve_stack(mut state: GameState) -> GameState {
    for _ in 0..64 {
        if let Some(pending) = state.pending_decision() {
            match pending.frame() {
                RuleFrame::TimestampOrder(order) => {
                    let decision = pending.id();
                    let chooser = order.chooser();
                    let members = order.members().iter().map(|m| m.member).collect();
                    state = advance(
                        &state,
                        chooser,
                        GameCommand::Reply {
                            decision,
                            choice: DecisionReply::TimestampOrder(members),
                        },
                    )
                    .into_state();
                    continue;
                }
                other => panic!("unexpected pending decision while resolving stack: {other:?}"),
            }
        }
        if state.execution().window().entries().is_empty() {
            break;
        }
        state = pass(&state);
    }
    state
}

fn pass_until_decision_or_empty(mut state: GameState) -> GameState {
    for _ in 0..16 {
        if state.pending_decision().is_some() || state.execution().window().entries().is_empty() {
            break;
        }
        state = pass(&state);
    }
    state
}

fn hand_count(game: &GameState, seat: SeatId) -> usize {
    game.execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Hand(seat))
        .count()
}

// ============================================================================
// 1. All-Star Kicker (`PlayerKeywordAction::PassTheBall`)
// ============================================================================

#[test]
fn all_star_kicker_pass_the_ball_transfers_permanent_to_teammate() {
    let vocab = test_vocab();
    let kicker = compile_non_base(
        &vocab,
        "All-Star Kicker",
        "Creature — Orc Athlete",
        Some("{1}{R}"),
        Some(("2", "2")),
        "Assist kicker {3} (You and up to one other player can spend mana to pay this kicker cost.)\nWhen All-Star Kicker enters the battlefield, your team may pass the ball. Then if All-Star Kicker was kicked, creatures your team controls get +1/+1 and gain haste until end of turn. (To pass the ball, one of the players on your team gives a permanent or card in hand to another player on your team.)",
    );
    assert!(
        kicker
            .triggered
            .iter()
            .any(|t| { format!("{:?}", t.body.instructions).contains("PassTheBall") }),
        "All-Star Kicker must lower PassTheBall to PlayerKeywordAction::PassTheBall"
    );

    let bear = compile_non_base(
        &vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let mut game = start_team_game(
        Arc::clone(&vocab),
        ALICE,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: kicker,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear,
            },
        ],
        &[(ALICE, ManaType::Red, 2)],
        Step::PrecombatMain,
    );

    let kicker_obj = current_id(&game, 1);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: kicker_obj,
            target: None,
            payment: mana_pay(ManaType::Red, 2),
        },
    )
    .into_state();

    // Resolve All-Star Kicker onto battlefield and advance to ETB prompt.
    game = pass_until_decision_or_empty(game);
    let mut transferred = false;
    for _ in 0..8 {
        let Some(pending) = game.pending_decision() else {
            break;
        };
        let decision = pending.id();
        match pending.frame().clone() {
            RuleFrame::PromptChoice(pf) => {
                let reply = match &pf.domain {
                    ResolvedPromptDomain::Options { labels, .. } => {
                        let bear_obj = current_id(&game, 2);
                        let target_label =
                            format!("Give {bear_obj:?} (permanent) to seat {}", CAROL.0);
                        let idx = labels
                            .iter()
                            .position(|l| l == &target_label)
                            .unwrap_or_else(|| {
                                panic!(
                                    "expected `{target_label}` in pass-the-ball options: {labels:?}"
                                )
                            });
                        transferred = true;
                        PromptChoiceReply::Options(vec![u8::try_from(idx).unwrap()])
                    }
                    other => panic!("unexpected prompt domain: {other:?}"),
                };
                game = advance(
                    &game,
                    pf.chooser,
                    GameCommand::Reply {
                        decision,
                        choice: DecisionReply::PromptChoice(reply),
                    },
                )
                .into_state();
            }
            RuleFrame::OptionIndex(oc) => {
                let bear_obj = current_id(&game, 2);
                let target_label = format!("Give {bear_obj:?} (permanent) to seat {}", CAROL.0);
                let idx = oc
                    .labels()
                    .iter()
                    .position(|l| l == &target_label)
                    .unwrap_or_else(|| {
                        panic!(
                            "expected `{target_label}` in pass-the-ball option frame: {:?}",
                            oc.labels()
                        )
                    });
                transferred = true;
                game = advance(
                    &game,
                    oc.chooser(),
                    GameCommand::Reply {
                        decision,
                        choice: DecisionReply::OptionIndex(u8::try_from(idx).unwrap()),
                    },
                )
                .into_state();
            }
            RuleFrame::OptionalEffect(oc) => {
                let choice = if transferred {
                    spellwake_engine::effects::OptionalEffectChoice::Decline
                } else {
                    spellwake_engine::effects::OptionalEffectChoice::Take
                };
                game = advance(
                    &game,
                    oc.chooser(),
                    GameCommand::Reply {
                        decision,
                        choice: DecisionReply::OptionalEffect(choice),
                    },
                )
                .into_state();
            }
            other => panic!("unexpected rule frame: {other:?}"),
        }
        game = pass_until_decision_or_empty(game);
    }
    assert!(
        transferred,
        "must have prompted and selected Grizzly Bears to pass to Carol"
    );
    let bear_obj = current_id(&game, 2);
    let eval = game.execution().evaluated_characteristics().expect("eval");
    assert_eq!(
        eval.get(bear_obj).and_then(|c| c.controller),
        Some(CAROL),
        "Grizzly Bears must now be controlled by teammate Carol after passing the ball"
    );
}

// ============================================================================
// 2. Your Wish Is My Command (`ImmediateCastSpec::bonus_max_modes`)
// ============================================================================

#[test]
fn your_wish_is_my_command_casts_modal_from_sideboard_with_additional_mode() {
    let vocab = test_vocab();
    let wish = compile_non_base(
        &vocab,
        "Your Wish Is My Command",
        "Sorcery",
        Some("{1}{U}"),
        None,
        "You may cast an instant or sorcery spell from your sideboard. If you cast a modal spell this way, you may choose an additional mode. (A modal spell lets you choose one or more modes from a bulleted list.)",
    );
    assert!(
        spell_instructions(&wish).iter().any(|ins| matches!(
            ins,
            Instruction::StackOp(spec)
                if matches!(&spec.op, StackOpKind::ImmediateCast(imm) if imm.bonus_max_modes == 1)
        )),
        "Your Wish Is My Command must emit ImmediateCast with bonus_max_modes == 1"
    );

    let modal_spell = compile_non_base(
        &vocab,
        "Dual Charm",
        "Sorcery",
        Some("{U}"),
        None,
        "Choose one —\n• You gain 3 life.\n• Draw a card.",
    );

    let mut game = start_game(
        Arc::clone(&vocab),
        ALICE,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: wish,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::OutsideTheGame,
                program: modal_spell,
            },
        ],
        &[(ALICE, ManaType::Blue, 3)],
        Step::PrecombatMain,
    );

    let hand_before = hand_count(&game, ALICE);
    let wish_obj = current_id(&game, 1);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: wish_obj,
            target: None,
            payment: mana_pay(ManaType::Blue, 2),
        },
    )
    .into_state();

    game = pass_until_decision_or_empty(game);
    let mut saw_boosted_modal_prompt = false;
    for _ in 0..6 {
        let Some(pending) = game.pending_decision() else {
            break;
        };
        let decision = pending.id();
        match pending.frame().clone() {
            RuleFrame::PromptChoice(pf) => {
                let reply = match &pf.domain {
                    ResolvedPromptDomain::Objects { candidates, .. } => {
                        let charm_id = current_id(&game, 2);
                        assert!(candidates.contains(&charm_id));
                        PromptChoiceReply::Objects(vec![charm_id])
                    }
                    ResolvedPromptDomain::Options { max, labels, .. } => {
                        assert_eq!(labels.len(), 2);
                        assert_eq!(*max, 2, "bonus_max_modes must boost max modes from 1 to 2");
                        saw_boosted_modal_prompt = true;
                        PromptChoiceReply::Options(vec![0, 1])
                    }
                    other => panic!("unexpected prompt domain: {other:?}"),
                };
                game = advance(
                    &game,
                    pf.chooser,
                    GameCommand::Reply {
                        decision,
                        choice: DecisionReply::PromptChoice(reply),
                    },
                )
                .into_state();
            }
            other => panic!("unexpected frame: {other:?}"),
        }
    }
    assert!(
        saw_boosted_modal_prompt,
        "must have prompted for boosted modal selection"
    );

    // Resolve Dual Charm on the stack.
    game = resolve_stack(game);
    assert_eq!(
        game.execution().life_total(ALICE).cloned(),
        Some(23.into()),
        "Mode 1 (+3 life) must have resolved"
    );
    assert_eq!(
        hand_count(&game, ALICE),
        hand_before,
        "Mode 2 (draw a card) must have resolved"
    );
}

// ============================================================================
// 3. The Countdown Is at One (`StaticDamageRecipient::SubgameNonWinners`)
// ============================================================================

#[test]
fn countdown_is_at_one_doubles_damage_only_to_subgame_non_winners() {
    let vocab = test_vocab();
    let countdown = compile_non_base(
        &vocab,
        "The Countdown Is at One",
        "Sorcery",
        Some("{3}{R}{R}"),
        None,
        "Players play a Magic subgame, starting at 1 life and using their libraries as their decks. For the rest of the main game, if a source would deal damage to a player who didn't win the subgame, it deals double that damage to that player instead.",
    );
    assert!(
        format!("{:?}", spell_instructions(&countdown)).contains("SubgameNonWinners"),
        "The Countdown Is at One must apply ModifyDamage with StaticDamageRecipient::SubgameNonWinners"
    );

    let shock = compile_non_base(
        &vocab,
        "Shock",
        "Instant",
        Some("{R}"),
        None,
        "Shock deals 2 damage to any target.",
    );
    let mut game = start_game(
        Arc::clone(&vocab),
        ALICE,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: countdown,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: shock.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: shock,
            },
        ],
        &[(ALICE, ManaType::Red, 7)],
        Step::PrecombatMain,
    );

    let countdown_obj = current_id(&game, 1);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: countdown_obj,
            target: None,
            payment: mana_pay(ManaType::Red, 5),
        },
    )
    .into_state();

    game = pass_until_decision_or_empty(game);
    // Choose ALICE as the subgame winner (so BOB is a subgame non-winner).
    while let Some(pending) = game.pending_decision() {
        let decision = pending.id();
        match pending.frame().clone() {
            RuleFrame::PromptChoice(pf) => {
                let reply = match &pf.domain {
                    ResolvedPromptDomain::Players { .. } => PromptChoiceReply::Players(vec![ALICE]),
                    other => panic!("unexpected subgame prompt domain: {other:?}"),
                };
                game = advance(
                    &game,
                    pf.chooser,
                    GameCommand::Reply {
                        decision,
                        choice: DecisionReply::PromptChoice(reply),
                    },
                )
                .into_state();
            }
            other => panic!("unexpected frame: {other:?}"),
        }
    }

    // Shock BOB (subgame non-winner): 2 damage doubled to 4 (20 -> 16).
    let shock_bob = current_id(&game, 2);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: shock_bob,
            target: Some(TargetRef::Player(BOB)),
            payment: mana_pay(ManaType::Red, 1),
        },
    )
    .into_state();
    game = resolve_stack(game);
    assert_eq!(
        game.execution().life_total(BOB).cloned(),
        Some(16.into()),
        "damage to subgame non-winner Bob must be doubled (2 -> 4)"
    );

    // Shock ALICE (subgame winner): 2 damage NOT doubled (20 -> 18).
    let shock_alice = current_id(&game, 3);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: shock_alice,
            target: Some(TargetRef::Player(ALICE)),
            payment: mana_pay(ManaType::Red, 1),
        },
    )
    .into_state();
    game = resolve_stack(game);
    assert_eq!(
        game.execution().life_total(ALICE).cloned(),
        Some(18.into()),
        "damage to subgame winner Alice must NOT be doubled (2 -> 2)"
    );
}

// ============================================================================
// 4. Personal Decoy (`StaticModifierRule::ExileSelfIfWouldLeaveBattlefield`)
// ============================================================================

#[test]
fn personal_decoy_exiles_itself_instead_of_going_to_hand_or_graveyard() {
    let vocab = test_vocab();
    let decoy = compile_planeswalker(
        &vocab,
        "Personal Decoy",
        "Planeswalker — Duck",
        "{5}{W}{U}",
        "*",
        vec!["W", "U"],
        "Personal Decoy enters with a number of loyalty counters on it equal to your life total. If it would leave the battlefield, exile it instead of putting it anywhere else. You can't be attacked.\n+1: You gain 1 life.\n−4: Draw a card.",
    );
    assert!(
        decoy
            .continuous
            .iter()
            .chain(&decoy.additional_battlefield_abilities)
            .any(|ab| matches!(
                ab,
                StaticContinuousAbility::Modifier {
                    rule: StaticModifierRule::ExileSelfIfWouldLeaveBattlefield,
                    ..
                }
            )),
        "Personal Decoy must emit StaticModifierRule::ExileSelfIfWouldLeaveBattlefield"
    );

    let boomerang = compile_non_base(
        &vocab,
        "Boomerang",
        "Instant",
        Some("{U}{U}"),
        None,
        "Return target permanent to its owner's hand.",
    );
    let mut game = start_game(
        Arc::clone(&vocab),
        ALICE,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: decoy,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: boomerang,
            },
        ],
        &[(ALICE, ManaType::White, 1), (ALICE, ManaType::Blue, 8)],
        Step::PrecombatMain,
    );

    // Cast & resolve Personal Decoy so it enters with loyalty counters equal to Alice's life (20).
    let decoy_hand = current_id(&game, 1);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: decoy_hand,
            target: None,
            payment: CastingPayment {
                mana: Some(ManaPayment {
                    spend: vec![
                        ManaSpend {
                            mana_type: ManaType::White,
                            amount: 1.into(),
                        },
                        ManaSpend {
                            mana_type: ManaType::Blue,
                            amount: 6.into(),
                        },
                    ],
                    from_lots: BTreeMap::new(),
                }),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    game = resolve_stack(game);

    let decoy_obj = current_id(&game, 1);
    let boom_obj = current_id(&game, 2);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: boom_obj,
            target: Some(TargetRef::Object(decoy_obj)),
            payment: mana_pay(ManaType::Blue, 2),
        },
    )
    .into_state();
    game = resolve_stack(game);

    let decoy_after = current_id(&game, 1);
    let zone = game
        .execution()
        .window()
        .cards()
        .get(decoy_after)
        .expect("decoy object")
        .zone();
    assert_eq!(
        zone,
        ObjectZone::Exile,
        "Personal Decoy leaving the battlefield to hand must be exiled instead"
    );
}

#[test]
fn personal_decoy_prevents_controller_from_being_attacked() {
    let vocab = test_vocab();
    let decoy = compile_planeswalker(
        &vocab,
        "Personal Decoy",
        "Planeswalker — Duck",
        "{5}{W}{U}",
        "*",
        vec!["W", "U"],
        "Personal Decoy enters with a number of loyalty counters on it equal to your life total. If it would leave the battlefield, exile it instead of putting it anywhere else. You can't be attacked.\n+1: You gain 1 life.\n−4: Draw a card.",
    );
    let hasty_bear = compile_non_base(
        &vocab,
        "Hasty Bear",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "Haste",
    );
    let mut game = start_game(
        Arc::clone(&vocab),
        ALICE,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: decoy,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: hasty_bear,
            },
        ],
        &[(ALICE, ManaType::White, 1), (ALICE, ManaType::Blue, 6)],
        Step::PrecombatMain,
    );

    // Cast & resolve Personal Decoy on Alice's turn so it stays on battlefield with 20 loyalty.
    let decoy_hand = current_id(&game, 1);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: decoy_hand,
            target: None,
            payment: CastingPayment {
                mana: Some(ManaPayment {
                    spend: vec![
                        ManaSpend {
                            mana_type: ManaType::White,
                            amount: 1.into(),
                        },
                        ManaSpend {
                            mana_type: ManaType::Blue,
                            amount: 6.into(),
                        },
                    ],
                    from_lots: BTreeMap::new(),
                }),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    game = resolve_stack(game);

    // Advance to Bob's DeclareAttackers step (Turn 2).
    for _ in 0..40 {
        if let Some(pending) = game.pending_decision()
            && let RuleFrame::Combat(CombatDecision::Attackers(frame)) = pending.frame()
        {
            if frame.chooser() == BOB {
                break;
            }
            let decision = pending.id();
            game = advance(
                &game,
                frame.chooser(),
                GameCommand::Reply {
                    decision,
                    choice: DecisionReply::DeclareAttackers(vec![]),
                },
            )
            .into_state();
            continue;
        }
        game = pass(&game);
    }

    let pending = game
        .pending_decision()
        .expect("expected Bob's DeclareAttackers decision");
    assert!(matches!(
        pending.frame(),
        RuleFrame::Combat(CombatDecision::Attackers(frame)) if frame.chooser() == BOB
    ));
    let bob_bear = current_id(&game, 2);
    let err = game.advance(GameInput {
        basis: game.basis().clone(),
        actor: BOB,
        command: GameCommand::Reply {
            decision: pending.id(),
            choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                attacker: bob_bear,
                defender: ALICE,
                defending_planeswalker: None,
            }]),
        },
    });
    assert!(
        err.is_err(),
        "Bob must NOT be allowed to attack Alice while Alice controls Personal Decoy"
    );
}

// ============================================================================
// 5. Trial and Error (`SelfSpellCounteredOrFizzled` + `StackOpKind::Copy`)
// ============================================================================

#[test]
fn trial_and_error_copies_itself_with_new_target_when_countered() {
    let vocab = test_vocab();
    let trial = compile_non_base(
        &vocab,
        "Trial and Error",
        "Elemental Instant — Fire",
        Some("{R}{R}"),
        None,
        "Whenever Trial and Error is countered or fizzles, you may copy it and choose new targets for the copy.\nTrial and Error deals 3 damage to any target.",
    );
    let counterspell = compile_non_base(
        &vocab,
        "Counterspell",
        "Instant",
        Some("{U}{U}"),
        None,
        "Counter target spell.",
    );

    let mut game = start_game(
        Arc::clone(&vocab),
        ALICE,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: trial,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: counterspell,
            },
        ],
        &[(ALICE, ManaType::Red, 2), (BOB, ManaType::Blue, 2)],
        Step::PrecombatMain,
    );

    let trial_obj = current_id(&game, 1);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: trial_obj,
            target: Some(TargetRef::Player(BOB)),
            payment: mana_pay(ManaType::Red, 2),
        },
    )
    .into_state();

    // Alice passes priority; Bob counters Trial and Error.
    game = pass(&game);
    let trial_stack_id = game
        .execution()
        .window()
        .entries()
        .last()
        .expect("trial on stack")
        .id();
    let cs_obj = current_id(&game, 2);
    game = advance(
        &game,
        BOB,
        GameCommand::CastWithResources {
            spell: cs_obj,
            target: Some(TargetRef::Stack(trial_stack_id)),
            payment: mana_pay(ManaType::Blue, 2),
        },
    )
    .into_state();

    // Resolve Counterspell -> Trial and Error is countered and its trigger goes on the stack.
    game = pass(&game);
    game = pass(&game);
    assert_eq!(
        game.execution().window().entries().len(),
        1,
        "Trial and Error's countered trigger must be on the stack"
    );

    // Resolve the trigger: accept "may copy it" and choose Player 1 (Bob) as the new target.
    game = pass_until_decision_or_empty(game);
    let mut chose_copy_target = false;
    for _ in 0..6 {
        let Some(pending) = game.pending_decision() else {
            break;
        };
        let decision = pending.id();
        match pending.frame().clone() {
            RuleFrame::OptionalEffect(oc) => {
                game = advance(
                    &game,
                    oc.chooser(),
                    GameCommand::Reply {
                        decision,
                        choice: DecisionReply::OptionalEffect(
                            spellwake_engine::effects::OptionalEffectChoice::Take,
                        ),
                    },
                )
                .into_state();
            }
            RuleFrame::OptionIndex(oc) => {
                let bob_label = format!("Player {}", BOB.0);
                let idx = oc
                    .labels()
                    .iter()
                    .position(|l| l == &bob_label)
                    .unwrap_or_else(|| {
                        panic!("expected `{bob_label}` in copy targets: {:?}", oc.labels())
                    });
                chose_copy_target = true;
                game = advance(
                    &game,
                    oc.chooser(),
                    GameCommand::Reply {
                        decision,
                        choice: DecisionReply::OptionIndex(u8::try_from(idx).unwrap()),
                    },
                )
                .into_state();
            }
            RuleFrame::PromptChoice(pf) => {
                let reply = match &pf.domain {
                    ResolvedPromptDomain::Options { labels, .. } => {
                        let bob_label = format!("Player {}", BOB.0);
                        let idx =
                            labels
                                .iter()
                                .position(|l| l == &bob_label)
                                .unwrap_or_else(|| {
                                    panic!("expected `{bob_label}` in copy targets: {labels:?}")
                                });
                        chose_copy_target = true;
                        PromptChoiceReply::Options(vec![u8::try_from(idx).unwrap()])
                    }
                    other => panic!("unexpected prompt domain: {other:?}"),
                };
                game = advance(
                    &game,
                    pf.chooser,
                    GameCommand::Reply {
                        decision,
                        choice: DecisionReply::PromptChoice(reply),
                    },
                )
                .into_state();
            }
            other => panic!("unexpected frame: {other:?}"),
        }
    }
    assert!(
        chose_copy_target,
        "must have prompted to choose new target for Trial and Error copy"
    );

    // Resolve the Trial and Error copy on the stack -> deals 3 damage to Bob (20 -> 17).
    game = resolve_stack(game);
    assert_eq!(
        game.execution().life_total(BOB).cloned(),
        Some(17.into()),
        "Trial and Error copy must deal 3 damage to chosen target Bob"
    );
}

// ============================================================================
// 6. Exit Through the Grift Shop (Un-set THS isolation + BidLife + GY copy)
// ============================================================================

#[test]
fn exit_through_the_grift_shop_compiles_with_ths_and_rejects_black_border() {
    let vocab = test_vocab();
    let oracle = "Yell \"Who wants a souvenir?\" and announce the name of a nonland card in your graveyard. Each player in an Un-game who can hear you may bid life. You start the bidding at 0. The high bidder loses life equal to the high bid. They copy the card and may cast the copy without paying its mana cost. If you didn't win the bid, you gain life equal to the high bid and create that many Treasure tokens.";

    // Must fail closed in black-border base formats.
    let bb_card = make_card(
        "Exit Through the Grift Shop",
        "Sorcery",
        Some("{2}{B}"),
        None,
        oracle,
        true,
    );
    let err = compile_v2_with_reason(&bb_card, &vocab)
        .expect_err("black-border Exit Through the Grift Shop must fail closed");
    assert_eq!(
        err,
        LoweringError::Unsupported("v2:honor-system:black-border-forbidden")
    );

    // Must compile & validate in non-base (Un-set) format with BidLife + copy-cast instructions.
    let prog = compile_non_base(
        &vocab,
        "Exit Through the Grift Shop",
        "Sorcery",
        Some("{2}{B}"),
        None,
        oracle,
    );
    let insns = spell_instructions(&prog);
    assert!(
        insns.iter().any(|ins| matches!(
            ins,
            Instruction::MutatePlayer(spec)
                if matches!(
                    spec.op,
                    PlayerMutation::KeywordAction(PlayerKeywordAction::BidLife {
                        initial_bid: 0,
                        ..
                    })
                )
        )),
        "Exit Through the Grift Shop must emit PlayerKeywordAction::BidLife starting at 0"
    );
    assert!(
        insns.iter().any(|ins| matches!(
            ins,
            Instruction::StackOp(spec)
                if matches!(
                    &spec.op,
                    StackOpKind::ImmediateCast(imm)
                        if imm.copy_card && imm.without_paying_mana_cost
                )
        )),
        "Exit Through the Grift Shop must emit ImmediateCast with copy_card + without_paying_mana_cost"
    );

    // Runtime execution: Alice casts Exit Through the Grift Shop with Shock in her graveyard.
    // Bob outbids Alice (bid 2), loses 2 life, casts the free copy targeting Alice (20 -> 18),
    // and since Alice didn't win the bid, Alice gains 2 life (18 -> 20) and creates 2 Treasures!
    let shock = compile_non_base(
        &vocab,
        "Shock",
        "Instant",
        Some("{R}"),
        None,
        "Shock deals 2 damage to any target.",
    );
    let mut game = start_game(
        Arc::clone(&vocab),
        ALICE,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: prog,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: shock,
            },
        ],
        &[(ALICE, ManaType::Black, 3)],
        Step::PrecombatMain,
    );
    let grift_obj = current_id(&game, 1);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: grift_obj,
            target: None,
            payment: mana_pay(ManaType::Black, 3),
        },
    )
    .into_state();
    game = pass_until_decision_or_empty(game);

    let mut bob_bid_once = false;
    for _ in 0..12 {
        let Some(pending) = game.pending_decision() else {
            break;
        };
        let decision = pending.id();
        match pending.frame().clone() {
            RuleFrame::PromptChoice(pf) => {
                let reply = match &pf.domain {
                    ResolvedPromptDomain::Objects { candidates, .. } => {
                        let shock_id = current_id(&game, 2);
                        if candidates.contains(&shock_id) {
                            PromptChoiceReply::Objects(vec![shock_id])
                        } else {
                            PromptChoiceReply::Objects(vec![])
                        }
                    }
                    ResolvedPromptDomain::Options { labels, .. } => {
                        // THS YesNo for SayPhrase ("Yes" = 0)
                        assert!(!labels.is_empty());
                        PromptChoiceReply::Options(vec![0])
                    }
                    ResolvedPromptDomain::Text { .. } => {
                        PromptChoiceReply::Text("Who wants a souvenir?".to_owned())
                    }
                    ResolvedPromptDomain::Targets { candidates, .. } => {
                        PromptChoiceReply::Targets(vec![candidates[0]])
                    }
                    other => panic!("unexpected grift shop prompt domain: {other:?}"),
                };
                game = advance(
                    &game,
                    pf.chooser,
                    GameCommand::Reply {
                        decision,
                        choice: DecisionReply::PromptChoice(reply),
                    },
                )
                .into_state();
            }
            RuleFrame::OptionIndex(oc) => {
                // BidLife auction: Bob bids +2 (index 2 = "Bid 2"), Alice passes (index 0 = "Pass").
                let idx = if oc.chooser() == BOB && !bob_bid_once {
                    bob_bid_once = true;
                    2
                } else {
                    0
                };
                game = advance(
                    &game,
                    oc.chooser(),
                    GameCommand::Reply {
                        decision,
                        choice: DecisionReply::OptionIndex(idx),
                    },
                )
                .into_state();
            }
            RuleFrame::TimestampOrder(order) => {
                let members = order.members().iter().map(|m| m.member).collect();
                game = advance(
                    &game,
                    order.chooser(),
                    GameCommand::Reply {
                        decision,
                        choice: DecisionReply::TimestampOrder(members),
                    },
                )
                .into_state();
            }
            other => panic!("unexpected grift shop frame: {other:?}"),
        }
    }
    game = resolve_stack(game);

    assert_eq!(
        game.execution().life_total(BOB).cloned(),
        Some(18.into()),
        "High bidder Bob must lose life equal to the high bid (20 -> 18)"
    );
    let alice_treasures = game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Battlefield && c.is_token() && c.owner() == ALICE)
        .count();
    assert_eq!(
        alice_treasures, 2,
        "Non-winning controller Alice must create Treasure tokens equal to the high bid (2)"
    );
}

// ============================================================================
// 7. Space Beleren (`BlockingRestriction::BlockedOnlyBySameSector`)
// ============================================================================

#[test]
fn space_beleren_plus_one_restricts_blocking_to_same_sector() {
    let vocab = test_vocab();
    let space = compile_planeswalker(
        &vocab,
        "Space Beleren",
        "Legendary Planeswalker — Jace",
        "{2}{W}{U}",
        "4",
        vec!["W", "U"],
        "Space sculptor (Space Beleren divides the battlefield into alpha, beta, and gamma sectors. If a creature isn't assigned to a sector, its controller assigns it to one. Opponents assign first.)\n+1: Creatures in each sector can be blocked this turn only by creatures in the same sector.\n−1: Put a +1/+1 counter on each creature in the sector of your choice.\n−5: Destroy all creatures in the sector of your choice.",
    );
    assert!(
        space.activated.iter().any(|ab| {
            ab.body.instructions.iter().any(|ins| matches!(
                ins,
                Instruction::ApplyContinuous(spec)
                    if matches!(
                        &spec.payload,
                        ContinuousPayload::ResolvedParts(rp)
                            if rp.0.iter().any(|p| matches!(
                                p,
                                spellwake_engine::characteristics::ResolvedPartSpec::BlockingRestriction(
                                    BlockingRestriction::BlockedOnlyBySameSector
                                )
                            ))
                    ) || matches!(
                        &spec.payload,
                        ContinuousPayload::Static(st)
                            if matches!(
                                st.as_ref(),
                                StaticContinuousAbility::Battlefield { parts, .. }
                                    if parts.0.iter().any(|p| matches!(
                                        p,
                                        StaticPart::BlockingRestriction(
                                            BlockingRestriction::BlockedOnlyBySameSector
                                        )
                                    ))
                            )
                    )
            ))
        }),
        "Space Beleren +1 must emit BlockingRestriction::BlockedOnlyBySameSector"
    );

    // Live combat enforcement test: tag Alice's attacker & Bob's alpha blocker into sector 0
    // and Bob's beta blocker into sector 1, apply BlockedOnlyBySameSector, and verify
    // Beta cannot block Alpha while Alpha can block Alpha.
    let sector_key = TagKey::Partition(SPACE_SECTOR_PARTITION_ID);
    let mut tag_alpha_op = ZoneOpSpec::move_all(
        ObjectQuery::ZoneScan {
            zone: QueryZone::Battlefield,
            filter: Box::new(
                ObjectFilter::creature()
                    .with_subtype(vocab.resolve_label("Soldier").expect("Soldier")),
            ),
            slice: QuerySlice::All,
        },
        ZoneDest::None,
    );
    tag_alpha_op.tag_moved = Some((sector_key.clone(), TagValue::Int(0.into())));
    let mut tag_beta_op = ZoneOpSpec::move_all(
        ObjectQuery::ZoneScan {
            zone: QueryZone::Battlefield,
            filter: Box::new(
                ObjectFilter::creature().with_subtype(vocab.resolve_label("Bear").expect("Bear")),
            ),
            slice: QuerySlice::All,
        },
        ZoneDest::None,
    );
    tag_beta_op.tag_moved = Some((sector_key, TagValue::Int(1.into())));

    let tag_spell = Program::sorcery(
        spellwake_engine::mana::ManaCost::free(),
        spellwake_engine::program::ExecutableBody::new(
            spellwake_engine::program::BodyTarget::None,
            vec![
                Instruction::ZoneOp(Box::new(tag_alpha_op)),
                Instruction::ZoneOp(Box::new(tag_beta_op)),
                Instruction::ApplyContinuous(Box::new(
                    spellwake_engine::toolbox::ApplyContinuousSpec::resolved_parts(
                        ObjectQuery::ZoneScan {
                            zone: QueryZone::Battlefield,
                            filter: Box::new(ObjectFilter::creature()),
                            slice: QuerySlice::All,
                        },
                        spellwake_engine::characteristics::ResolvedPartsSpec(vec![
                            spellwake_engine::characteristics::ResolvedPartSpec::BlockingRestriction(
                                BlockingRestriction::BlockedOnlyBySameSector,
                            ),
                        ]),
                        spellwake_engine::characteristics::ResolvedDuration::UntilEndOfTurn,
                    ),
                )),
            ],
        ),
    );

    let soldier = compile_non_base(
        &vocab,
        "Alpha Soldier",
        "Creature — Soldier",
        Some("{1}{W}"),
        Some(("2", "2")),
        "Haste",
    );
    let bear = compile_non_base(
        &vocab,
        "Beta Bear",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );

    let mut game = start_game(
        Arc::clone(&vocab),
        ALICE,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: soldier.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: soldier,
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
                destination: ObjectDestination::Hand,
                program: tag_spell,
            },
        ],
        &[],
        Step::PrecombatMain,
    );

    // Cast & resolve sector-assignment + BlockedOnlyBySameSector spell.
    let spell_obj = current_id(&game, 4);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell_obj,
            target: None,
            payment: CastingPayment::default(),
        },
    )
    .into_state();
    game = resolve_stack(game);

    // Advance from PrecombatMain -> BeginCombat -> DeclareAttackers.
    for _ in 0..8 {
        if let Some(pending) = game.pending_decision()
            && matches!(
                pending.frame(),
                RuleFrame::Combat(CombatDecision::Attackers(_))
            )
        {
            break;
        }
        game = pass(&game);
    }

    let att = current_id(&game, 1);
    let alpha_blocker = current_id(&game, 2);
    let beta_blocker = current_id(&game, 3);
    let att_decision = game
        .pending_decision()
        .expect("expected DeclareAttackers decision")
        .id();
    game = advance(
        &game,
        ALICE,
        GameCommand::Reply {
            decision: att_decision,
            choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                attacker: att,
                defender: BOB,
                defending_planeswalker: None,
            }]),
        },
    )
    .into_state();
    game = pass(&game);
    game = pass(&game);

    let pending = game
        .pending_decision()
        .expect("expected DeclareBlockers decision");
    assert!(matches!(
        pending.frame(),
        RuleFrame::Combat(CombatDecision::Blockers(_))
    ));
    let blk_decision = pending.id();

    // Cross-sector block (Beta blocking Alpha) MUST be rejected.
    let cross_err = game.advance(GameInput {
        basis: game.basis().clone(),
        actor: BOB,
        command: GameCommand::Reply {
            decision: blk_decision,
            choice: DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                blocker: beta_blocker,
                attacker: att,
            }]),
        },
    });
    assert!(
        cross_err.is_err(),
        "creature in Beta sector must NOT be allowed to block creature in Alpha sector"
    );

    // Same-sector block (Alpha blocking Alpha) MUST succeed.
    let same_ok = game.advance(GameInput {
        basis: game.basis().clone(),
        actor: BOB,
        command: GameCommand::Reply {
            decision: blk_decision,
            choice: DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                blocker: alpha_blocker,
                attacker: att,
            }]),
        },
    });
    assert!(
        same_ok.is_ok(),
        "creature in Alpha sector MUST be allowed to block creature in Alpha sector: {:?}",
        same_ok.err()
    );
}

// ============================================================================
// 8. Ambiguity (`PromptDomain::Options` with `min: 0, max: 1`, 0 empty bodies)
// ============================================================================

#[test]
fn ambiguity_compiles_validates_and_has_no_empty_branches() {
    let vocab = test_vocab();
    let ambiguity = compile_non_base(
        &vocab,
        "Ambiguity",
        "Enchantment",
        Some("{2}{U}{U}"),
        None,
        "Whenever a player plays a spell that counters a spell that has been played or a player plays a spell that comes into play with counters, that player may counter the next spell played or put an additional counter on a permanent that has already been played, but not countered.",
    );
    assert_eq!(ambiguity.triggered.len(), 1);
    let trig = &ambiguity.triggered[0];
    let has_valid_modal = trig.body.instructions.iter().any(|ins| {
        matches!(
            ins,
            Instruction::PromptChoice(spec)
                if matches!(
                    spec.domain,
                    spellwake_engine::toolbox::PromptDomain::Options { min: 0, max: 1, .. }
                ) && spec.option_branches.len() == 2
                    && spec.option_branches.iter().all(|b| !b.instructions.is_empty())
        )
    });
    assert!(
        has_valid_modal,
        "Ambiguity must emit PromptDomain::Options(min: 0, max: 1) with 2 non-empty option branches"
    );

    // Runtime execution: Ambiguity triggers when Bob casts Counterspell (a spell that counters a
    // spell). Bob chooses option 0 ("Counter the next spell played"), and the next spell Alice
    // casts is automatically countered by Ambiguity's delayed trigger!
    let counterspell = compile_non_base(
        &vocab,
        "Counterspell",
        "Instant",
        Some("{U}{U}"),
        None,
        "Counter target spell.",
    );
    let shock = compile_non_base(
        &vocab,
        "Shock",
        "Instant",
        Some("{R}"),
        None,
        "Shock deals 2 damage to any target.",
    );
    let mut game = start_game(
        Arc::clone(&vocab),
        ALICE,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: ambiguity,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: shock.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: counterspell,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: shock,
            },
        ],
        &[(ALICE, ManaType::Red, 2), (BOB, ManaType::Blue, 2)],
        Step::PrecombatMain,
    );

    // Alice casts Shock #1 targeting Bob, passes; Bob casts Counterspell targeting Shock #1.
    let shock1 = current_id(&game, 2);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: shock1,
            target: Some(TargetRef::Player(BOB)),
            payment: mana_pay(ManaType::Red, 1),
        },
    )
    .into_state();
    game = pass(&game);
    let shock1_stack = game
        .execution()
        .window()
        .entries()
        .last()
        .expect("shock1 on stack")
        .id();
    let cs_obj = current_id(&game, 3);
    game = advance(
        &game,
        BOB,
        GameCommand::CastWithResources {
            spell: cs_obj,
            target: Some(TargetRef::Stack(shock1_stack)),
            payment: mana_pay(ManaType::Blue, 2),
        },
    )
    .into_state();

    // Ambiguity triggered on Counterspell! Advance to Bob's Ambiguity modal prompt and pick 0
    // ("Counter the next spell played").
    game = pass_until_decision_or_empty(game);
    let pending = game
        .pending_decision()
        .expect("expected Ambiguity modal prompt for Bob");
    let decision = pending.id();
    let RuleFrame::PromptChoice(pf) = pending.frame().clone() else {
        panic!(
            "expected PromptChoice for Ambiguity, got {:?}",
            pending.frame()
        );
    };
    assert_eq!(pf.chooser, BOB);
    game = advance(
        &game,
        BOB,
        GameCommand::Reply {
            decision,
            choice: DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![0])),
        },
    )
    .into_state();
    game = resolve_stack(game);

    // Now Alice casts Shock #2 targeting Bob -> Ambiguity's delayed trigger counters it!
    let shock2 = current_id(&game, 4);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: shock2,
            target: Some(TargetRef::Player(BOB)),
            payment: mana_pay(ManaType::Red, 1),
        },
    )
    .into_state();
    game = resolve_stack(game);

    assert_eq!(
        game.execution().life_total(BOB).cloned(),
        Some(20.into()),
        "Shock #2 must be countered by Ambiguity's delayed trigger, leaving Bob at 20 life"
    );
}

// ============================================================================
// 9. Plant a Sapling // Fully-Grown Treefolk (`LibraryOrderPos::ShuffleIntoTransformed`)
// ============================================================================

#[test]
fn plant_a_sapling_shuffles_into_library_transformed() {
    let vocab = test_vocab();
    let card = InventoryCard {
        scryfall_id: "r4-lane6-plant".to_owned(),
        oracle_id: Some("oracle-plant".to_owned()),
        name: "Plant a Sapling // Fully-Grown Treefolk".to_owned(),
        layout: "transform".to_owned(),
        faces: vec![
            CatalogFace {
                name: "Plant a Sapling".to_owned(),
                type_line: Some("Sorcery".to_owned()),
                oracle_text: Some("Search your library for a basic land card, reveal it, put it into your hand, then shuffle this spell into its owner's library transformed. (For playtesting purposes, put it into its sleeve upside down.)".to_owned()),
                mana_cost: Some("{G}".to_owned()),
                power: None,
                toughness: None,
                color_indicator: None,
            },
            CatalogFace {
                name: "Fully-Grown Treefolk".to_owned(),
                type_line: Some("Creature — Treefolk".to_owned()),
                oracle_text: Some("(You can't cast this face unless it's been transformed by the front face.)\nFully-Grown Treefolk's power and toughness are each equal to the number of lands you control.".to_owned()),
                mana_cost: Some("{G}".to_owned()),
                power: Some("*".to_owned()),
                toughness: Some("*".to_owned()),
                color_indicator: None,
            },
        ],
        legalities: BTreeMap::new(),
        eligible_formats: Vec::new(),
        required_by_base_formats: false,
        program_evidence: "test",
    };
    let plant = compile_v2_with_reason(&card, &vocab).expect("Plant a Sapling must compile");
    plant
        .validate(&vocab)
        .expect("Plant a Sapling must validate");
    assert!(
        spell_instructions(&plant).iter().any(|ins| matches!(
            ins,
            Instruction::ZoneOp(spec)
                if matches!(
                    spec.destination,
                    ZoneDest::Library { position: LibraryOrderPos::ShuffleIntoTransformed }
                )
        )),
        "Plant a Sapling must emit ZoneDest::Library {{ position: ShuffleIntoTransformed }}"
    );

    let mut game = start_game(
        Arc::clone(&vocab),
        ALICE,
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: plant,
        }],
        &[(ALICE, ManaType::Green, 1)],
        Step::PrecombatMain,
    );

    let plant_obj = current_id(&game, 1);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: plant_obj,
            target: None,
            payment: mana_pay(ManaType::Green, 1),
        },
    )
    .into_state();

    game = pass_until_decision_or_empty(game);
    while let Some(pending) = game.pending_decision() {
        let decision = pending.id();
        match pending.frame().clone() {
            RuleFrame::PromptChoice(pf) => {
                game = advance(
                    &game,
                    pf.chooser,
                    GameCommand::Reply {
                        decision,
                        choice: DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![])),
                    },
                )
                .into_state();
            }
            RuleFrame::LibraryTop(lt) => {
                game = advance(
                    &game,
                    lt.chooser(),
                    GameCommand::Reply {
                        decision,
                        choice: DecisionReply::LibraryTop(
                            spellwake_engine::effects::LibraryTopReply::Search { selected: None },
                        ),
                    },
                )
                .into_state();
            }
            other => panic!("unexpected frame: {other:?}"),
        }
    }

    let plant_after = current_id(&game, 1);
    let obj = game
        .execution()
        .window()
        .cards()
        .get(plant_after)
        .expect("plant card");
    assert_eq!(
        obj.zone(),
        ObjectZone::Library(ALICE),
        "Plant a Sapling must be shuffled into Alice's library"
    );
    assert!(
        obj.transformed(),
        "Plant a Sapling must be transformed in Alice's library"
    );
}

// ============================================================================
// 10. Yawgmoth's Testament (`Exile -> Library` zone replacement scope)
// ============================================================================

#[test]
fn yawgmoths_testament_replaces_both_graveyard_and_exile_with_library_bottom() {
    let vocab = test_vocab();
    let testament = compile_non_base(
        &vocab,
        "Yawgmoth's Testament",
        "Sorcery",
        Some("{2}{B}"),
        None,
        "Until end of turn, you may play face-up cards you own from exile.\nIf a card would be put into your graveyard or exile from anywhere this turn, put it on the bottom of your library instead.",
    );
    let replaced_destinations: BTreeSet<PublicZoneDestination> = spell_instructions(&testament)
        .iter()
        .filter_map(|ins| match ins {
            Instruction::ApplyContinuous(spec) => match &spec.payload {
                ContinuousPayload::TemporaryRule(rule) => match rule.as_ref() {
                    TemporaryRuleKind::TemporaryZoneReplacement { ability, .. }
                        if ability.replace_with == PublicZoneDestination::Library =>
                    {
                        Some(ability.destination)
                    }
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert!(
        replaced_destinations.contains(&PublicZoneDestination::Graveyard)
            && replaced_destinations.contains(&PublicZoneDestination::Exile),
        "Yawgmoth's Testament must install temporary zone replacements for both Graveyard -> Library and Exile -> Library, got: {replaced_destinations:?}"
    );

    let swords = compile_non_base(
        &vocab,
        "Swords to Plowshares",
        "Instant",
        Some("{W}"),
        None,
        "Exile target creature. Its controller gains life equal to its power.",
    );
    let bear = compile_non_base(
        &vocab,
        "Bear",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );

    let mut game = start_game(
        Arc::clone(&vocab),
        ALICE,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: testament,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: swords,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear,
            },
        ],
        &[(ALICE, ManaType::Black, 3), (ALICE, ManaType::White, 1)],
        Step::PrecombatMain,
    );

    // Cast & resolve Yawgmoth's Testament.
    let test_obj = current_id(&game, 1);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: test_obj,
            target: None,
            payment: mana_pay(ManaType::Black, 3),
        },
    )
    .into_state();
    game = resolve_stack(game);

    // Yawgmoth's Testament itself went to bottom of Alice's library instead of graveyard!
    let test_after = current_id(&game, 1);
    assert_eq!(
        game.execution()
            .window()
            .cards()
            .get(test_after)
            .unwrap()
            .zone(),
        ObjectZone::Library(ALICE),
        "card put into Alice's graveyard this turn must go to Alice's library instead"
    );

    // Now cast Swords to Plowshares targeting Alice's Bear (which would go to Exile).
    let swords_obj = current_id(&game, 2);
    let bear_obj = current_id(&game, 3);
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: swords_obj,
            target: Some(TargetRef::Object(bear_obj)),
            payment: mana_pay(ManaType::White, 1),
        },
    )
    .into_state();
    game = resolve_stack(game);

    let bear_after = current_id(&game, 3);
    assert_eq!(
        game.execution()
            .window()
            .cards()
            .get(bear_after)
            .unwrap()
            .zone(),
        ObjectZone::Library(ALICE),
        "Bear that would be put into exile this turn must be put on the bottom of Alice's library instead"
    );
}
