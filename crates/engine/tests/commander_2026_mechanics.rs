#![forbid(unsafe_code)]
//! Rules-engine scenario tests for 2026 Commander mechanics and combos.
//!
//! Each test constructs faithful, self-contained `Program` fixtures for card
//! mechanisms discussed in "The Hottest Commander Cards of 2026" and puts
//! `spellwake-engine` through full multi-step gameplay sequences to verify
//! exact Comprehensive Rules compliance.

use spellwake_contracts::{
    RulesInteger,
    creature_types::{CreatureTypeId, CreatureTypeVocabulary},
    names::NameRules,
};
use spellwake_engine::{
    activated::{ActivatedAbility, ActivatedAbilityId, ActivationRestriction, SourceCost},
    characteristics::{
        AbilityChange, CastPermissionRule, ControllerSelector, KeywordAbility, NumericExpression,
        NumericPair, PermanentSelector, PowerToughness, ResolvedDuration, ResolvedPartSpec,
        ResolvedPartsSpec, StaticAbilityId, StaticContinuousAbility, StaticPart, StaticParts,
    },
    combat::{AttackDeclaration, BlockDeclaration, CombatDecision, CombatRules},
    effects::{CounterKind, LibraryTopReply, OptionalEffectChoice, SeedCard},
    game::{
        DecisionReply, GameCommand, GameContext, GameError, GameId, GameInput, GameState,
        NativeCandidate, RuleFrame,
    },
    mana::{
        CastingPayment, FloatingMana, ManaAbility, ManaAbilityId, ManaAbilityRef, ManaCost,
        ManaOutput, ManaPayment, ManaSacrificeCost, ManaSpend, ManaType,
    },
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{
        AffectedPlayers, ArtifactSubtype, BodyTarget, CardType, CardTypeMask, Comparison,
        ExecutableBody, Instruction, LibrarySearch, ObjectClause, ObjectFilter,
        PermanentDefinition, PlayerRelation, PlayerTriggerAction, Program, ProgramKind,
        ResolvingPlayer, SearchCardMatcher, SpellFilter, TargetSourceKind, TriggerEvent,
        TriggerFromZone, TriggerGrouping, TriggerSpec, TriggeredAbility, TriggeredAbilityId,
        ValueExpr,
    },
    setup::GameSeed,
    shuffle::EntropyTape,
    stack_window::WindowPhase,
    targets::TargetRef,
    token::{
        AttackingDefenderScope, TokenCreation, TokenDefinition, TokenName, TokenRecipients,
        TokenSubtype,
    },
    toolbox::{
        AdjustLifeSpec, ApplyContinuousSpec, BindingId, ChoiceCategory, ConditionExpr, ControlOp,
        CounterDestination, CounterOp, DamageSourceQuery, DamageTargetQuery, DealDamageSpec,
        DrawCardsSpec, GraveyardSemantics, MutateObjectSpec, MutatePlayerSpec, ObjectMutation,
        ObjectQuery, PlayerKeywordAction, PlayerMutation, PlayerSelector, PromptChoiceReply,
        QuerySlice, QueryZone, StackOpKind, StackOpSpec, StackTargetSelector, StateTrackKeySpec,
        StateTrackOp, StateTrackScope, TapStateOp, TokenCopyModification, TokenCopySpec,
        ZoneController, ZoneDest, ZoneOpSpec, ZoneSelection,
    },
    turn::{Step, TurnStart},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    num::NonZeroU16,
    sync::Arc,
};

const P0: SeatId = SeatId(0);
const P1: SeatId = SeatId(1);
const P2: SeatId = SeatId(2);
const P3: SeatId = SeatId(3);

fn test_vocabulary() -> Arc<CreatureTypeVocabulary> {
    Arc::new(
        CreatureTypeVocabulary::new(
            "cr-20260925".into(),
            [0; 32],
            vec![
                "Angel".into(),
                "Cat".into(),
                "Dog".into(),
                "Elemental".into(),
                "Elf".into(),
                "Goblin".into(),
                "Hero".into(),
                "Human".into(),
                "Sorcerer".into(),
                "Spy".into(),
                "Turtle".into(),
            ],
        )
        .expect("synthetic vocabulary must construct"),
    )
}

fn ctype(vocab: &CreatureTypeVocabulary, label: &str) -> CreatureTypeId {
    vocab
        .resolve_label(label)
        .unwrap_or_else(|| panic!("missing creature type {label}"))
}

fn validated(program: Program, vocab: &CreatureTypeVocabulary) -> Program {
    program
        .validate(vocab)
        .unwrap_or_else(|err| panic!("program failed validation: {err:?}"));
    program
}

fn context(vocab: &CreatureTypeVocabulary) -> GameContext {
    GameContext::new(
        "commander-2026-mechanics".into(),
        "cr-20260925".into(),
        "literal".into(),
        "scenario-tests".into(),
        "ffa".into(),
        vocab.id(),
        NameRules::literal_names().id(),
    )
    .expect("context must construct")
}

fn init_game(
    vocab: Arc<CreatureTypeVocabulary>,
    seats: Vec<SeatId>,
    life: i64,
    cards: Vec<SeedCard>,
    mana: Vec<FloatingMana>,
    step: Step,
) -> GameState {
    let initial_bf: Vec<CardId> = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let seed = GameSeed::with_uniform_life(
        seats,
        P0,
        cards,
        initial_bf,
        mana,
        life.into(),
        CombatRules::UnrestrictedFreeForAll,
        vocab.clone(),
        Arc::new(NameRules::literal_names()),
    );
    GameState::initialize_scheduled(
        GameId(2026),
        context(&vocab),
        seed,
        TurnStart { number: 2, step },
    )
    .expect("game must initialize")
    .into_state()
    .with_entropy(EntropyTape::new(vec![1; 64]))
}

fn bf(id: u64, owner: SeatId, program: Program) -> SeedCard {
    SeedCard {
        card: CardId(id),
        owner,
        destination: ObjectDestination::Battlefield { controller: owner },
        program,
    }
}

fn in_hand(id: u64, owner: SeatId, program: Program) -> SeedCard {
    SeedCard {
        card: CardId(id),
        owner,
        destination: ObjectDestination::Hand,
        program,
    }
}

fn in_graveyard(id: u64, owner: SeatId, program: Program) -> SeedCard {
    SeedCard {
        card: CardId(id),
        owner,
        destination: ObjectDestination::Graveyard,
        program,
    }
}

fn in_library_top(id: u64, owner: SeatId, program: Program) -> SeedCard {
    SeedCard {
        card: CardId(id),
        owner,
        destination: ObjectDestination::LibraryTop,
        program,
    }
}

fn vanilla_creature(
    power: i64,
    toughness: i64,
    subtypes: BTreeSet<CreatureTypeId>,
    vocab: &CreatureTypeVocabulary,
) -> Program {
    validated(
        Program::creature(
            Some(ManaCost::free()),
            power.into(),
            toughness.into(),
            subtypes,
        ),
        vocab,
    )
}

fn noop_sorcery(vocab: &CreatureTypeVocabulary) -> Program {
    validated(
        Program::sorcery(
            ManaCost::free(),
            ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                    PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    ValueExpr::literal(0),
                )))],
            ),
        ),
        vocab,
    )
}

fn noop_instant(vocab: &CreatureTypeVocabulary) -> Program {
    validated(
        Program::instant(
            ManaCost::free(),
            ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                    PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    ValueExpr::literal(0),
                )))],
            ),
        ),
        vocab,
    )
}

fn basic_land(vocab: &CreatureTypeVocabulary) -> Program {
    validated(
        Program::new(
            BTreeSet::from([CardType::Land]),
            BTreeSet::new(),
            BTreeSet::new(),
            ProgramKind::Permanent(PermanentDefinition {
                as_enters_body: None,
                entry_tap_unless_pay_life: None,
                x_mana_allowed_types: BTreeSet::new(),
                x_mana_max_one_per_color: false,
                entry_tap: None,
                attachment: None,
                printed_pt: None,
                casting_cost: None,
            }),
        ),
        vocab,
    )
}

fn object(game: &GameState, card: u64) -> ObjectId {
    game.execution()
        .window()
        .cards()
        .current_identity(CardId(card))
        .unwrap_or_else(|| panic!("CardId({card}) not found"))
}

fn zone_of(game: &GameState, card: u64) -> ObjectZone {
    let id = object(game, card);
    game.execution()
        .window()
        .cards()
        .get(id)
        .expect("object must exist")
        .zone()
}

fn is_tapped(game: &GameState, id: ObjectId) -> bool {
    game.execution()
        .window()
        .cards()
        .get(id)
        .expect("object must exist")
        .tapped()
        .unwrap_or(false)
}

fn life_of(game: &GameState, seat: SeatId) -> RulesInteger {
    game.execution()
        .life_total(seat)
        .expect("seat must exist")
        .clone()
}

fn hand_count(game: &GameState, seat: SeatId) -> usize {
    game.execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Hand(seat))
        .count()
}

fn battlefield_objects_controlled_by(game: &GameState, seat: SeatId) -> Vec<ObjectId> {
    game.execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Battlefield && c.controller() == Some(seat))
        .map(|c| c.id())
        .collect()
}

fn evaluated_pt(game: &GameState, id: ObjectId) -> (RulesInteger, RulesInteger) {
    let eval = game
        .execution()
        .evaluated_characteristics()
        .expect("evaluate characteristics");
    let pt = eval
        .get(id)
        .expect("object must exist in evaluated characteristics")
        .power_toughness
        .as_ref()
        .expect("creature must have P/T");
    (pt.derived.power.clone(), pt.derived.toughness.clone())
}

fn has_keyword(game: &GameState, id: ObjectId, kw: KeywordAbility) -> bool {
    let eval = game
        .execution()
        .evaluated_characteristics()
        .expect("evaluate characteristics");
    eval.get(id)
        .expect("object must exist in evaluated characteristics")
        .keywords
        .contains(&kw)
}

fn try_advance(
    game: &GameState,
    actor: SeatId,
    command: GameCommand,
) -> Result<NativeCandidate, GameError> {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command,
    })
}

fn submit(game: &GameState, actor: SeatId, command: GameCommand) -> NativeCandidate {
    try_advance(game, actor, command)
        .unwrap_or_else(|err| panic!("command by {actor:?} failed: {err:?}"))
}

fn reply_decision(game: &GameState, choice: DecisionReply) -> Result<NativeCandidate, GameError> {
    let pending = game
        .pending_decision()
        .expect("expected a pending decision");
    try_advance(
        game,
        pending.chooser(),
        GameCommand::Reply {
            decision: pending.id(),
            choice,
        },
    )
}

fn priority_holder(game: &GameState) -> SeatId {
    match game.execution().window().phase() {
        WindowPhase::Priority(PriorityPhase::Ready { holder }) => holder,
        other => panic!("expected priority ready, got {other:?}"),
    }
}

fn resolve_stack(mut game: GameState) -> GameState {
    let mut guard = 0;
    while !game.execution().window().entries().is_empty() && game.pending_decision().is_none() {
        guard += 1;
        assert!(guard < 64, "stack failed to drain after 64 priority passes");
        let holder = priority_holder(&game);
        game = submit(&game, holder, GameCommand::Pass).into_state();
    }
    game
}

fn advance_to_step(mut game: GameState, target: Step) -> GameState {
    let mut guard = 0;
    while game.turn().expect("scheduled turn").position().step != target {
        guard += 1;
        assert!(
            guard < 64,
            "failed to reach step {target:?}; stuck at {:?}",
            game.turn().unwrap().position().step
        );
        if let Some(pending) = game.pending_decision() {
            let choice = match pending.frame() {
                RuleFrame::Combat(CombatDecision::Attackers(_)) => {
                    DecisionReply::DeclareAttackers(vec![])
                }
                RuleFrame::Combat(CombatDecision::Blockers(_)) => {
                    DecisionReply::DeclareBlockers(vec![])
                }
                other => panic!("unexpected decision while advancing step: {other:?}"),
            };
            game = reply_decision(&game, choice).unwrap().into_state();
        } else {
            let holder = priority_holder(&game);
            game = submit(&game, holder, GameCommand::Pass).into_state();
        }
    }
    game
}

fn treasure_token_creation(vocab: &CreatureTypeVocabulary) -> TokenCreation {
    let mut def = Program::artifact(None, vec![]);
    def.artifact_subtypes.insert(ArtifactSubtype::Treasure);
    def.mana.push(ManaAbility {
        id: ManaAbilityId(1),
        output: ManaOutput::ChooseColor {
            amount: 1.into(),
            colors: ManaOutput::all_colors(),
        }
        .sacrifice(ManaSacrificeCost::Source { tap: true }),
    });
    let td = TokenDefinition::new(
        def,
        TokenName::Default {
            ordered_subtypes: vec![TokenSubtype::Artifact(ArtifactSubtype::Treasure)],
        },
        vocab,
    )
    .expect("treasure token definition must build");
    TokenCreation::one(td)
}

fn food_token_creation(vocab: &CreatureTypeVocabulary) -> TokenCreation {
    let mut def = Program::artifact(None, vec![]);
    def.artifact_subtypes.insert(ArtifactSubtype::Food);
    let td = TokenDefinition::new(
        def,
        TokenName::Default {
            ordered_subtypes: vec![TokenSubtype::Artifact(ArtifactSubtype::Food)],
        },
        vocab,
    )
    .expect("food token definition must build");
    TokenCreation::one(td)
}

fn pay_mana(items: &[(ManaType, i64)]) -> ManaPayment {
    ManaPayment {
        from_lots: Default::default(),
        spend: items
            .iter()
            .map(|&(mana_type, amount)| ManaSpend {
                mana_type,
                amount: amount.into(),
            })
            .collect(),
    }
}

fn token_only_filter() -> ObjectFilter {
    let mut clause = ObjectClause::any();
    clause.token = Some(true);
    ObjectFilter::Clause(clause)
}

fn permanent_card_filter() -> ObjectFilter {
    let mask = CardTypeMask::from_card_type(CardType::Artifact)
        .union(CardTypeMask::from_card_type(CardType::Creature))
        .union(CardTypeMask::from_card_type(CardType::Enchantment))
        .union(CardTypeMask::from_card_type(CardType::Land))
        .union(CardTypeMask::from_card_type(CardType::Planeswalker));
    ObjectFilter::any_types(mask)
}

fn zone_ctrl_controller() -> ZoneController {
    ZoneController::Player(Box::new(PlayerSelector::Resolving(
        ResolvingPlayer::Controller,
    )))
}

fn simple_token_copy_spec(
    recipients: TokenRecipients,
    haste: bool,
    sac_at_end: bool,
) -> TokenCopySpec {
    TokenCopySpec {
        count: ValueExpr::literal(1),
        recipients,
        enters_tapped: false,
        enters_attacking: false,
        haste,
        sacrifice_at_end_step: sac_at_end,
        exile_at_end_step: false,
        nonlegendary: false,
        extra_types: BTreeSet::new(),
        extra_subtypes: BTreeSet::new(),
        extra_keywords: BTreeSet::new(),
        override_pt: None,
        extra_colors: BTreeSet::new(),
        override_colors: None,
        strip_mana_cost: false,
        defender_scope: AttackingDefenderScope::AnyLegal,
        extra_activated: vec![],
        extra_triggered: vec![],
        extra_static: vec![],
        extra_mana: vec![],
        extra_counters: vec![],
        keep_name: false,
        replace_subtypes: false,
        replace_types: false,
        extra_supertypes: BTreeSet::new(),
        override_name: None,
        attach_to: None,
        mod_ext: TokenCopyModification::default(),
    }
}

// =============================================================================
// 1. Dack Fayden, Helping Hand + Felidar Guardian + Restoration Angel + Radiant Solar
// =============================================================================

#[test]
fn dack_fayden_helping_hand_goads_gifts_and_runs_radiant_solar_flicker_dungeon_loop() {
    let vocab = test_vocabulary();
    let angel = ctype(&vocab, "Angel");
    let cat = ctype(&vocab, "Cat");

    let mut radiant_solar = Program::creature(
        Some(ManaCost::free()),
        3.into(),
        6.into(),
        BTreeSet::from([angel]),
    );
    radiant_solar.triggered.push(TriggeredAbility {
        id: TriggeredAbilityId(1),
        condition: TriggerSpec::new(TriggerEvent::Enters {
            subject: ObjectFilter::creature().controlled().nontoken(),
            from_zone: TriggerFromZone::Any,
            cast_origin: None,
            attached_to_creature: false,
        }),
        grouping: TriggerGrouping::EachOccurrence,
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::MutatePlayer(Box::new(
                MutatePlayerSpec::venture_into_dungeon(ResolvingPlayer::Controller, false),
            ))],
        ),
    });
    let radiant_solar = validated(radiant_solar, &vocab);

    let mut exile_target = ZoneOpSpec::move_all(ObjectQuery::Targets, ZoneDest::exile());
    exile_target.bind_moved = Some(BindingId(1));
    let flicker_instant = validated(
        Program::instant(
            ManaCost::free(),
            ExecutableBody::new(
                BodyTarget::SINGLE_CREATURE,
                vec![
                    Instruction::ZoneOp(Box::new(exile_target)),
                    Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
                        ObjectQuery::Bound(BindingId(1)),
                        ZoneDest::battlefield(ZoneController::Owner),
                    ))),
                ],
            ),
        ),
        &vocab,
    );

    let mut dack_fayden =
        Program::creature(Some(ManaCost::free()), 4.into(), 6.into(), BTreeSet::new());
    let mut reveal_two_creatures = ZoneOpSpec::move_all(
        ObjectQuery::ZoneScan {
            zone: QueryZone::Library(Box::new(PlayerSelector::Resolving(
                ResolvingPlayer::Controller,
            ))),
            filter: Box::new(ObjectFilter::creature()),
            slice: QuerySlice::UntilMatch {
                filter: Box::new(ObjectFilter::creature()),
                count: Box::new(ValueExpr::literal(2)),
                include_non_matches: false,
                max_cards: None,
            },
        },
        ZoneDest::battlefield(zone_ctrl_controller()),
    );
    reveal_two_creatures.bind_moved = Some(BindingId(2));
    dack_fayden.triggered.push(TriggeredAbility {
        id: TriggeredAbilityId(10),
        condition: TriggerSpec::self_enters(),
        grouping: TriggerGrouping::EachOccurrence,
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![
                Instruction::ZoneOp(Box::new(reveal_two_creatures)),
                Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                    ObjectQuery::Bound(BindingId(2)),
                    ObjectMutation::Goad {
                        by: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                        duration: ResolvedDuration::NoStatedDuration,
                    },
                ))),
                Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                    ObjectQuery::Take {
                        source: Box::new(ObjectQuery::Bound(BindingId(2))),
                        count: Box::new(ValueExpr::literal(1)),
                    },
                    ObjectMutation::Control(ControlOp::Gain {
                        controller: PlayerSelector::Group(AffectedPlayers::EachOpponent),
                        duration: ResolvedDuration::NoStatedDuration,
                    }),
                ))),
            ],
        ),
    });
    let dack_fayden = validated(dack_fayden, &vocab);

    let felidar = vanilla_creature(1, 4, BTreeSet::from([cat]), &vocab);
    let gifted_a = vanilla_creature(2, 2, BTreeSet::new(), &vocab);
    let gifted_b = vanilla_creature(3, 3, BTreeSet::new(), &vocab);

    let mut game = init_game(
        vocab.clone(),
        vec![P0, P1, P2],
        40,
        vec![
            bf(1, P0, radiant_solar),
            bf(2, P0, felidar),
            in_hand(3, P0, dack_fayden),
            in_hand(4, P0, flicker_instant.clone()),
            in_hand(5, P0, flicker_instant.clone()),
            in_hand(6, P0, flicker_instant.clone()),
            in_hand(7, P0, flicker_instant),
            in_library_top(10, P0, vanilla_creature(1, 1, BTreeSet::new(), &vocab)),
            in_library_top(9, P0, gifted_b),
            in_library_top(8, P0, gifted_a),
        ],
        vec![],
        Step::PrecombatMain,
    );

    let resolve_ventures = |mut state: GameState, option_choices: &[u8]| -> GameState {
        let mut idx = 0;
        let mut guard = 0;
        while !state.execution().window().entries().is_empty() || state.pending_decision().is_some()
        {
            guard += 1;
            assert!(guard < 128, "venture resolution loop did not terminate");
            if let Some(pending) = state.pending_decision() {
                let choice = match pending.frame() {
                    RuleFrame::Triggers(order) => {
                        DecisionReply::OrderTriggers(order.instances().to_vec())
                    }
                    RuleFrame::OptionIndex(_) => {
                        let pick = option_choices.get(idx).copied().unwrap_or(0);
                        idx += 1;
                        DecisionReply::OptionIndex(pick)
                    }
                    RuleFrame::PromptChoice(_) => {
                        let pick = option_choices.get(idx).copied().unwrap_or(0);
                        idx += 1;
                        DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![pick]))
                    }
                    RuleFrame::LibraryTop(frame) => {
                        DecisionReply::LibraryTop(LibraryTopReply::Scry {
                            top_first: frame.domain_top_first().to_vec(),
                            bottom_top_first: vec![],
                        })
                    }
                    other => panic!("unexpected decision during venture: {other:?}"),
                };
                state = reply_decision(&state, choice).unwrap().into_state();
            } else {
                let holder = priority_holder(&state);
                state = submit(&state, holder, GameCommand::Pass).into_state();
            }
        }
        state
    };

    // Act 1: Cast Dack Fayden, Helping Hand.
    game = submit(
        &game,
        P0,
        GameCommand::CastUntargeted {
            spell: object(&game, 3),
            payment: Some(ManaPayment::default()),
        },
    )
    .into_state();
    // 1st venture: Lost Mine (0) -> Cave Entrance.
    // 2nd venture: Mine Tunnels (1) -> Treasure.
    // 3rd venture: Dark Pool (0) -> drains P1 & P2 for 1, P0 gains 1!
    game = resolve_ventures(game, &[0, 1, 0]);

    assert_eq!(zone_of(&game, 8), ObjectZone::Battlefield);
    assert_eq!(zone_of(&game, 9), ObjectZone::Battlefield);
    assert_eq!(battlefield_objects_controlled_by(&game, P1).len(), 1);
    assert_eq!(life_of(&game, P1), 39.into());
    assert_eq!(life_of(&game, P2), 39.into());
    assert_eq!(life_of(&game, P0), 41.into());

    // Act 2: Flicker Felidar Guardian 4 times -> completes Lost Mine #1 and loops Lost Mine #2
    // through Dark Pool to drain every opponent again!
    let per_flicker_choices: [&[u8]; 4] = [&[0], &[0], &[1], &[0]];
    for (spell_card, choices) in [4u64, 5, 6, 7].into_iter().zip(per_flicker_choices) {
        let felidar_before = object(&game, 2);
        game = submit(
            &game,
            P0,
            GameCommand::CastPaid {
                spell: object(&game, spell_card),
                target: TargetRef::Object(felidar_before),
                payment: ManaPayment::default(),
            },
        )
        .into_state();
        game = resolve_ventures(game, choices);
        assert_ne!(
            felidar_before,
            object(&game, 2),
            "flickering Felidar Guardian must assign a fresh ObjectId (CR 400.7)"
        );
    }

    assert_eq!(life_of(&game, P1), 38.into());
    assert_eq!(life_of(&game, P2), 38.into());
    assert_eq!(life_of(&game, P0), 42.into());
}

// =============================================================================
// 2. Gleaming Splendor: Opponent's 2nd draw -> Treasure & infinite-mana deck-out
// =============================================================================

#[test]
fn gleaming_splendor_makes_treasure_on_opponents_second_draw_and_decks_opponent_via_outlet() {
    let vocab = test_vocabulary();
    let mut splendor = Program::enchantment(Some(ManaCost::free()));
    splendor.triggered.push(TriggeredAbility {
        id: TriggeredAbilityId(1),
        condition: TriggerSpec::player_action(
            PlayerRelation::Opponent,
            PlayerTriggerAction::DrewCard {
                nth_each_turn: NonZeroU16::new(2),
            },
        ),
        grouping: TriggerGrouping::EachOccurrence,
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::CreateTokens {
                creations: vec![treasure_token_creation(&vocab)],
            }],
        ),
    });
    splendor.activated.push(ActivatedAbility {
        id: ActivatedAbilityId(1),
        mana_cost: ManaCost::generic(3.into()),
        source_cost: SourceCost::None,
        body: ExecutableBody::new(
            BodyTarget::SINGLE_PLAYER,
            vec![
                Instruction::DrawCards(Box::new(DrawCardsSpec::simple(
                    PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    ValueExpr::literal(1),
                ))),
                Instruction::DrawCards(Box::new(DrawCardsSpec::simple(
                    PlayerSelector::Resolving(ResolvingPlayer::TargetPlayer),
                    ValueExpr::literal(1),
                ))),
            ],
        ),
    });
    let splendor = validated(splendor, &vocab);

    let mut cards = vec![bf(1, P0, splendor)];
    for id in 10..20 {
        cards.push(in_library_top(id, P0, basic_land(&vocab)));
    }
    for id in 30..33 {
        cards.push(in_library_top(id, P1, basic_land(&vocab)));
    }

    let mut game = init_game(
        vocab,
        vec![P0, P1],
        40,
        cards,
        vec![FloatingMana {
            player: P0,
            mana_type: ManaType::Colourless,
            amount: 12.into(),
        }],
        Step::PrecombatMain,
    );

    let treasure_count = |g: &GameState| {
        let eval = g.execution().evaluated_characteristics().unwrap();
        battlefield_objects_controlled_by(g, P0)
            .into_iter()
            .filter(|&id| {
                eval.get(id).is_some_and(|c| {
                    c.current_artifact_subtypes
                        .contains(&ArtifactSubtype::Treasure)
                })
            })
            .count()
    };

    let splendor_id = object(&game, 1);

    // 1st activation -> P1's 1st draw -> 0 Treasures.
    game = submit(
        &game,
        P0,
        GameCommand::ActivateAbility {
            source: splendor_id,
            ability: ActivatedAbilityId(1),
            target: TargetRef::Player(P1),
            payment: Some(pay_mana(&[(ManaType::Colourless, 3)])),
        },
    )
    .into_state();
    game = resolve_stack(game);
    assert_eq!(treasure_count(&game), 0);

    // 2nd activation -> P1's 2nd draw -> 1 Treasure!
    game = submit(
        &game,
        P0,
        GameCommand::ActivateAbility {
            source: splendor_id,
            ability: ActivatedAbilityId(1),
            target: TargetRef::Player(P1),
            payment: Some(pay_mana(&[(ManaType::Colourless, 3)])),
        },
    )
    .into_state();
    game = resolve_stack(game);
    assert_eq!(treasure_count(&game), 1);

    // 3rd activation -> P1's 3rd draw -> still 1 Treasure.
    game = submit(
        &game,
        P0,
        GameCommand::ActivateAbility {
            source: splendor_id,
            ability: ActivatedAbilityId(1),
            target: TargetRef::Player(P1),
            payment: Some(pay_mana(&[(ManaType::Colourless, 3)])),
        },
    )
    .into_state();
    game = resolve_stack(game);
    assert_eq!(treasure_count(&game), 1);

    // 4th activation -> P1 attempts to draw from an empty library and loses (CR 704.5b)!
    game = submit(
        &game,
        P0,
        GameCommand::ActivateAbility {
            source: splendor_id,
            ability: ActivatedAbilityId(1),
            target: TargetRef::Player(P1),
            payment: Some(pay_mana(&[(ManaType::Colourless, 3)])),
        },
    )
    .into_state();
    game = resolve_stack(game);
    assert!(
        game.outcome().is_some(),
        "activating Gleaming Splendor into an empty opponent library must end the game via CR 704.5b"
    );
}

// =============================================================================
// 3. Black Widow: Opponent's 2nd draw -> +1/+1 counter + draw, plus Menace
// =============================================================================

#[test]
fn black_widow_grows_and_draws_on_opponents_second_draw_and_enforces_menace() {
    let vocab = test_vocabulary();
    let human = ctype(&vocab, "Human");
    let spy = ctype(&vocab, "Spy");
    let hero = ctype(&vocab, "Hero");

    let mut black_widow = Program::creature(
        Some(ManaCost::free()),
        2.into(),
        2.into(),
        BTreeSet::from([human, spy, hero]),
    );
    black_widow.printed_keywords.insert(KeywordAbility::Menace);
    black_widow.printed_keywords.insert(KeywordAbility::Haste);
    black_widow.triggered.push(TriggeredAbility {
        id: TriggeredAbilityId(1),
        condition: TriggerSpec::player_action(
            PlayerRelation::Opponent,
            PlayerTriggerAction::DrewCard {
                nth_each_turn: NonZeroU16::new(2),
            },
        ),
        grouping: TriggerGrouping::EachOccurrence,
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![
                Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                    ObjectQuery::Source,
                    ObjectMutation::Counters(CounterOp::Add {
                        kind: CounterKind::PlusOne,
                        amount: ValueExpr::literal(1),
                    }),
                ))),
                Instruction::DrawCards(Box::new(DrawCardsSpec::simple(
                    PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    ValueExpr::literal(1),
                ))),
            ],
        ),
    });
    let black_widow = validated(black_widow, &vocab);

    let opponent_draw_two = validated(
        Program::sorcery(
            ManaCost::free(),
            ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::DrawCards(Box::new(DrawCardsSpec::simple(
                    PlayerSelector::Group(AffectedPlayers::EachOpponent),
                    ValueExpr::literal(2),
                )))],
            ),
        ),
        &vocab,
    );

    let mut game = init_game(
        vocab.clone(),
        vec![P0, P1],
        40,
        vec![
            bf(1, P0, black_widow),
            bf(2, P1, vanilla_creature(1, 1, BTreeSet::new(), &vocab)),
            bf(3, P1, vanilla_creature(1, 1, BTreeSet::new(), &vocab)),
            in_hand(4, P0, opponent_draw_two),
            in_library_top(10, P0, basic_land(&vocab)),
            in_library_top(11, P0, basic_land(&vocab)),
            in_library_top(20, P1, basic_land(&vocab)),
            in_library_top(21, P1, basic_land(&vocab)),
        ],
        vec![],
        Step::PrecombatMain,
    );

    game = submit(
        &game,
        P0,
        GameCommand::CastUntargeted {
            spell: object(&game, 4),
            payment: Some(ManaPayment::default()),
        },
    )
    .into_state();
    game = resolve_stack(game);

    let bw_id = object(&game, 1);
    assert_eq!(evaluated_pt(&game, bw_id), (3.into(), 3.into()));
    assert_eq!(hand_count(&game, P0), 1);

    game = advance_to_step(game, Step::DeclareAttackers);
    game = reply_decision(
        &game,
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker: bw_id,
            defender: P1,
            defending_planeswalker: None,
        }]),
    )
    .unwrap()
    .into_state();

    game = advance_to_step(game, Step::DeclareBlockers);
    let blocker_a = object(&game, 2);
    let blocker_b = object(&game, 3);

    assert!(
        reply_decision(
            &game,
            DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                blocker: blocker_a,
                attacker: bw_id,
            }]),
        )
        .is_err(),
        "Menace must reject blocking Black Widow with only 1 creature"
    );
    assert!(
        reply_decision(
            &game,
            DecisionReply::DeclareBlockers(vec![
                BlockDeclaration {
                    blocker: blocker_a,
                    attacker: bw_id,
                },
                BlockDeclaration {
                    blocker: blocker_b,
                    attacker: bw_id,
                },
            ]),
        )
        .is_ok(),
        "Menace must allow blocking Black Widow with 2 creatures"
    );
}

// =============================================================================
// 4. Flickering Hound: Creature cast triggers flicker; non-creature does not
// =============================================================================

#[test]
fn flickering_hound_flickers_creature_on_creature_cast_and_ignores_noncreature_spells() {
    let vocab = test_vocabulary();
    let dog = ctype(&vocab, "Dog");

    let mut hound = Program::creature(
        Some(ManaCost::free()),
        2.into(),
        2.into(),
        BTreeSet::from([dog]),
    );
    let mut exile_target = ZoneOpSpec::move_all(ObjectQuery::Targets, ZoneDest::exile());
    exile_target.bind_moved = Some(BindingId(1));
    hound.triggered.push(TriggeredAbility {
        id: TriggeredAbilityId(1),
        condition: TriggerSpec::spell_cast(PlayerRelation::Controller, SpellFilter::creature()),
        grouping: TriggerGrouping::EachOccurrence,
        body: ExecutableBody::new(
            BodyTarget::SINGLE_CREATURE,
            vec![
                Instruction::ZoneOp(Box::new(exile_target)),
                Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
                    ObjectQuery::Bound(BindingId(1)),
                    ZoneDest::battlefield(ZoneController::Owner),
                ))),
            ],
        ),
    });
    let hound = validated(hound, &vocab);

    let mut etb_healer =
        Program::creature(Some(ManaCost::free()), 1.into(), 1.into(), BTreeSet::new());
    etb_healer.triggered.push(TriggeredAbility {
        id: TriggeredAbilityId(1),
        condition: TriggerSpec::self_enters(),
        grouping: TriggerGrouping::EachOccurrence,
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                ValueExpr::literal(3),
            )))],
        ),
    });
    let etb_healer = validated(etb_healer, &vocab);

    let noncreature_spell = noop_sorcery(&vocab);

    let mut game = init_game(
        vocab.clone(),
        vec![P0, P1],
        40,
        vec![
            bf(1, P0, hound),
            bf(2, P0, etb_healer),
            in_hand(3, P0, noncreature_spell),
            in_hand(4, P0, vanilla_creature(2, 2, BTreeSet::new(), &vocab)),
        ],
        vec![],
        Step::PrecombatMain,
    );

    let healer_before = object(&game, 2);
    game = submit(
        &game,
        P0,
        GameCommand::CastUntargeted {
            spell: object(&game, 3),
            payment: Some(ManaPayment::default()),
        },
    )
    .into_state();
    assert_eq!(game.execution().window().entries().len(), 1);
    game = resolve_stack(game);
    assert_eq!(object(&game, 2), healer_before);
    assert_eq!(life_of(&game, P0), 40.into());

    game = submit(
        &game,
        P0,
        GameCommand::CastUntargeted {
            spell: object(&game, 4),
            payment: Some(ManaPayment::default()),
        },
    )
    .into_state();
    if game.pending_decision().is_some() {
        game = reply_decision(
            &game,
            DecisionReply::TriggerTarget(TargetRef::Object(healer_before)),
        )
        .unwrap()
        .into_state();
    }
    game = resolve_stack(game);

    assert_ne!(object(&game, 2), healer_before);
    assert_eq!(life_of(&game, P0), 43.into());
}

// =============================================================================
// 5. Deep Space Nine: Top-4 permanents onto battlefield untapped + Station anthem
// =============================================================================

#[test]
fn deep_space_nine_puts_top_four_permanents_untapped_and_station_anthem_survives_wrath() {
    let vocab = test_vocabulary();

    let mut ds9 = Program::artifact(Some(ManaCost::free()), vec![]);
    ds9.triggered.push(TriggeredAbility {
        id: TriggeredAbilityId(1),
        condition: TriggerSpec::self_enters(),
        grouping: TriggerGrouping::EachOccurrence,
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
                ObjectQuery::ZoneScan {
                    zone: QueryZone::Library(Box::new(PlayerSelector::Resolving(
                        ResolvingPlayer::Controller,
                    ))),
                    filter: Box::new(permanent_card_filter()),
                    slice: QuerySlice::Top(Box::new(ValueExpr::literal(4))),
                },
                ZoneDest::battlefield(zone_ctrl_controller()),
            )))],
        ),
    });
    ds9.continuous = Some(Box::new(StaticContinuousAbility::Battlefield {
        id: StaticAbilityId(1),
        selector: PermanentSelector {
            required_types: BTreeSet::from([CardType::Creature]),
            controller: ControllerSelector::SourceController,
            ..PermanentSelector::default()
        },
        parts: StaticParts(vec![StaticPart::ModifyPT(NumericPair {
            power: NumericExpression::Literal(3.into()),
            toughness: NumericExpression::Literal(3.into()),
        })]),
    }));
    let ds9 = validated(ds9, &vocab);

    let wrath = validated(
        Program::sorcery(
            ManaCost::free(),
            ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
                    ObjectQuery::zone(QueryZone::Battlefield, ObjectFilter::creature()),
                    ZoneDest::Graveyard {
                        semantics: GraveyardSemantics::Destroy {
                            allow_regenerate: true,
                        },
                    },
                )))],
            ),
        ),
        &vocab,
    );

    let dummy_instant = noop_instant(&vocab);

    let mut game = init_game(
        vocab.clone(),
        vec![P0, P1],
        40,
        vec![
            in_hand(1, P0, ds9),
            in_hand(2, P0, wrath),
            in_library_top(12, P0, dummy_instant.clone()),
            in_library_top(13, P0, dummy_instant),
            in_library_top(11, P0, vanilla_creature(2, 2, BTreeSet::new(), &vocab)),
            in_library_top(10, P0, basic_land(&vocab)),
        ],
        vec![],
        Step::PrecombatMain,
    );

    game = submit(
        &game,
        P0,
        GameCommand::CastUntargeted {
            spell: object(&game, 1),
            payment: Some(ManaPayment::default()),
        },
    )
    .into_state();
    game = resolve_stack(game);

    assert_eq!(zone_of(&game, 10), ObjectZone::Battlefield);
    assert_eq!(zone_of(&game, 11), ObjectZone::Battlefield);
    assert_eq!(zone_of(&game, 12), ObjectZone::Library(P0));
    assert_eq!(zone_of(&game, 13), ObjectZone::Library(P0));
    assert!(!is_tapped(&game, object(&game, 10)));
    assert_eq!(evaluated_pt(&game, object(&game, 11)), (5.into(), 5.into()));

    game = submit(
        &game,
        P0,
        GameCommand::CastUntargeted {
            spell: object(&game, 2),
            payment: Some(ManaPayment::default()),
        },
    )
    .into_state();
    game = resolve_stack(game);

    assert_eq!(zone_of(&game, 11), ObjectZone::Graveyard(P0));
    assert_eq!(zone_of(&game, 1), ObjectZone::Battlefield);
}

// =============================================================================
// 6. Anthropological Mission: First 2 non-creature spells loot; 3rd+ draws
// =============================================================================

#[test]
fn anthropological_mission_loots_first_two_noncreature_spells_then_draws_on_third() {
    let vocab = test_vocabulary();

    let mut mission = Program::enchantment(Some(ManaCost::free()));
    let track_spec = StateTrackKeySpec {
        scope: StateTrackScope::Object(Box::new(ObjectQuery::Source)),
        name: "noncreature_casts_this_turn".into(),
    };
    mission.triggered.push(TriggeredAbility {
        id: TriggeredAbilityId(1),
        condition: TriggerSpec::spell_cast(PlayerRelation::Controller, SpellFilter::noncreature()),
        grouping: TriggerGrouping::EachOccurrence,
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![
                Instruction::UpdateStateTrack {
                    key: Box::new(track_spec.clone()),
                    op: StateTrackOp::AddInt(Box::new(ValueExpr::literal(1))),
                },
                Instruction::DrawCards(Box::new(DrawCardsSpec::simple(
                    PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    ValueExpr::literal(1),
                ))),
                Instruction::BranchCondition {
                    condition: Box::new(ConditionExpr::Compare {
                        left: Box::new(ValueExpr::StateTrackInt(Box::new(track_spec))),
                        op: Comparison::LessOrEqual,
                        right: Box::new(ValueExpr::literal(2)),
                    }),
                    destination: 4,
                },
                Instruction::ZoneOp(Box::new(ZoneOpSpec::simple(
                    ObjectQuery::zone(
                        QueryZone::Hand(Box::new(PlayerSelector::Resolving(
                            ResolvingPlayer::Controller,
                        ))),
                        ObjectFilter::any(),
                    ),
                    ZoneSelection::Prompt {
                        chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                        min: Box::new(ValueExpr::literal(1)),
                        max: Box::new(ValueExpr::literal(1)),
                        constraint: None,
                        category: ChoiceCategory::Generic,
                        hidden: true,
                    },
                    ZoneDest::Graveyard {
                        semantics: GraveyardSemantics::Discard,
                    },
                ))),
            ],
        ),
    });
    let mission = validated(mission, &vocab);

    let cantrip = noop_sorcery(&vocab);

    let mut game = init_game(
        vocab.clone(),
        vec![P0, P1],
        40,
        vec![
            bf(1, P0, mission),
            in_hand(2, P0, cantrip.clone()),
            in_hand(3, P0, cantrip.clone()),
            in_hand(4, P0, vanilla_creature(1, 1, BTreeSet::new(), &vocab)),
            in_hand(5, P0, cantrip),
            in_library_top(10, P0, basic_land(&vocab)),
            in_library_top(11, P0, basic_land(&vocab)),
            in_library_top(12, P0, basic_land(&vocab)),
            in_library_top(13, P0, basic_land(&vocab)),
        ],
        vec![],
        Step::PrecombatMain,
    );

    let resolve_with_discard = |mut state: GameState, discard_card: u64| -> GameState {
        let mut guard = 0;
        while !state.execution().window().entries().is_empty() || state.pending_decision().is_some()
        {
            guard += 1;
            assert!(guard < 64);
            if state.pending_decision().is_some() {
                let obj = object(&state, discard_card);
                state = reply_decision(
                    &state,
                    DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![obj])),
                )
                .unwrap()
                .into_state();
            } else {
                let holder = priority_holder(&state);
                state = submit(&state, holder, GameCommand::Pass).into_state();
            }
        }
        state
    };

    // 1st non-creature spell -> loots (draws 13, discards 13).
    game = submit(
        &game,
        P0,
        GameCommand::CastUntargeted {
            spell: object(&game, 2),
            payment: Some(ManaPayment::default()),
        },
    )
    .into_state();
    game = resolve_with_discard(game, 13);
    assert_eq!(zone_of(&game, 13), ObjectZone::Graveyard(P0));

    // 2nd non-creature spell -> loots (draws 12, discards 12).
    game = submit(
        &game,
        P0,
        GameCommand::CastUntargeted {
            spell: object(&game, 3),
            payment: Some(ManaPayment::default()),
        },
    )
    .into_state();
    game = resolve_with_discard(game, 12);
    assert_eq!(zone_of(&game, 12), ObjectZone::Graveyard(P0));

    // Creature spell -> does NOT trigger or advance the counter.
    game = submit(
        &game,
        P0,
        GameCommand::CastUntargeted {
            spell: object(&game, 4),
            payment: Some(ManaPayment::default()),
        },
    )
    .into_state();
    assert_eq!(game.execution().window().entries().len(), 1);
    game = resolve_stack(game);

    // 3rd non-creature spell -> straight draw (card 11 stays in hand, no discard prompt)!
    game = submit(
        &game,
        P0,
        GameCommand::CastUntargeted {
            spell: object(&game, 5),
            payment: Some(ManaPayment::default()),
        },
    )
    .into_state();
    game = resolve_stack(game);
    assert!(game.pending_decision().is_none());
    assert_eq!(zone_of(&game, 11), ObjectZone::Hand(P0));
}

// =============================================================================
// 7. Lucy MacLean, Positively Armed: Once-per-turn token copy + draw
// =============================================================================

#[test]
fn lucy_maclean_copies_token_once_per_turn_for_opponent_and_draws_a_card() {
    let vocab = test_vocabulary();
    let human = ctype(&vocab, "Human");

    let mut lucy = Program::creature(
        Some(ManaCost::free()),
        2.into(),
        2.into(),
        BTreeSet::from([human]),
    );
    lucy.triggered.push(TriggeredAbility {
        id: TriggeredAbilityId(1),
        condition: TriggerSpec::new(TriggerEvent::Enters {
            subject: token_only_filter(),
            from_zone: TriggerFromZone::Any,
            cast_origin: None,
            attached_to_creature: false,
        }),
        grouping: TriggerGrouping::OneOrMoreOnceEachTurn,
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![
                Instruction::MutateObject(Box::new(MutateObjectSpec::create_token_copy(
                    ObjectQuery::TriggerSubject,
                    Box::new(simple_token_copy_spec(
                        TokenRecipients::EachOpponent,
                        false,
                        false,
                    )),
                ))),
                Instruction::DrawCards(Box::new(DrawCardsSpec::simple(
                    PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    ValueExpr::literal(1),
                ))),
            ],
        ),
    });
    let lucy = validated(lucy, &vocab);

    let make_treasure = validated(
        Program::sorcery(
            ManaCost::free(),
            ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::CreateTokens {
                    creations: vec![treasure_token_creation(&vocab)],
                }],
            ),
        ),
        &vocab,
    );

    let mut game = init_game(
        vocab.clone(),
        vec![P0, P1],
        40,
        vec![
            bf(1, P0, lucy),
            in_hand(2, P0, make_treasure.clone()),
            in_hand(3, P0, make_treasure),
            in_library_top(10, P0, basic_land(&vocab)),
            in_library_top(11, P0, basic_land(&vocab)),
        ],
        vec![],
        Step::PrecombatMain,
    );

    game = submit(
        &game,
        P0,
        GameCommand::CastUntargeted {
            spell: object(&game, 2),
            payment: Some(ManaPayment::default()),
        },
    )
    .into_state();
    game = resolve_stack(game);

    assert_eq!(battlefield_objects_controlled_by(&game, P1).len(), 1);
    assert_eq!(hand_count(&game, P0), 2);

    game = submit(
        &game,
        P0,
        GameCommand::CastUntargeted {
            spell: object(&game, 3),
            payment: Some(ManaPayment::default()),
        },
    )
    .into_state();
    game = resolve_stack(game);

    assert_eq!(battlefield_objects_controlled_by(&game, P1).len(), 1);
    assert_eq!(hand_count(&game, P0), 1);
}

// =============================================================================
// 8. Cool but Rude: Class levels -> discard deals 2 damage to each opponent
// =============================================================================

#[test]
fn cool_but_rude_class_level_two_burns_each_opponent_for_two_per_discarded_card() {
    let vocab = test_vocabulary();

    let mut class_ench = Program::enchantment(Some(ManaCost::free()));
    class_ench.activated.push(ActivatedAbility {
        id: ActivatedAbilityId(1),
        mana_cost: ManaCost::free(),
        source_cost: SourceCost::None,
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::MutateObject(Box::new(
                MutateObjectSpec::advance_class_level(2),
            ))],
        ),
    });
    class_ench.triggered.push(TriggeredAbility {
        id: TriggeredAbilityId(1),
        condition: TriggerSpec::player_action(
            PlayerRelation::Controller,
            PlayerTriggerAction::Discarded,
        ),
        grouping: TriggerGrouping::EachOccurrence,
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![
                Instruction::BranchCondition {
                    condition: Box::new(ConditionExpr::ClassLevel {
                        op: Comparison::GreaterOrEqual,
                        level: 2,
                    }),
                    destination: 2,
                },
                Instruction::DealDamage(Box::new(DealDamageSpec::new(
                    DamageSourceQuery::EntrySource,
                    DamageTargetQuery::Players(PlayerSelector::Group(
                        AffectedPlayers::EachOpponent,
                    )),
                    spellwake_engine::program::DamageAmountSpec::Expr(ValueExpr::literal(2)),
                ))),
            ],
        ),
    });
    let class_ench = validated(class_ench, &vocab);

    let discard_hand = validated(
        Program::sorcery(
            ManaCost::free(),
            ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
                    ObjectQuery::zone(
                        QueryZone::Hand(Box::new(PlayerSelector::Resolving(
                            ResolvingPlayer::Controller,
                        ))),
                        ObjectFilter::any(),
                    ),
                    ZoneDest::Graveyard {
                        semantics: GraveyardSemantics::Discard,
                    },
                )))],
            ),
        ),
        &vocab,
    );

    let mut game = init_game(
        vocab.clone(),
        vec![P0, P1, P2],
        40,
        vec![
            bf(1, P0, class_ench),
            in_hand(2, P0, discard_hand),
            in_hand(3, P0, basic_land(&vocab)),
            in_hand(4, P0, basic_land(&vocab)),
            in_hand(5, P0, basic_land(&vocab)),
        ],
        vec![],
        Step::PrecombatMain,
    );

    game = submit(
        &game,
        P0,
        GameCommand::ActivateUntargetedAbility {
            source: object(&game, 1),
            ability: ActivatedAbilityId(1),
            payment: Some(ManaPayment::default()),
        },
    )
    .into_state();
    game = resolve_stack(game);

    game = submit(
        &game,
        P0,
        GameCommand::CastUntargeted {
            spell: object(&game, 2),
            payment: Some(ManaPayment::default()),
        },
    )
    .into_state();

    let mut guard = 0;
    while !game.execution().window().entries().is_empty() || game.pending_decision().is_some() {
        guard += 1;
        assert!(guard < 64);
        if let Some(pending) = game.pending_decision() {
            match pending.frame() {
                RuleFrame::Triggers(order) => {
                    game = reply_decision(
                        &game,
                        DecisionReply::OrderTriggers(order.instances().to_vec()),
                    )
                    .unwrap()
                    .into_state();
                }
                other => panic!("unexpected decision in Cool but Rude: {other:?}"),
            }
        } else {
            let holder = priority_holder(&game);
            game = submit(&game, holder, GameCommand::Pass).into_state();
        }
    }

    assert_eq!(life_of(&game, P1), 34.into());
    assert_eq!(life_of(&game, P2), 34.into());
    assert_eq!(life_of(&game, P0), 40.into());
}

// =============================================================================
// 9. Ninja Pizza: Postcombat main Food creation + Foods tap/sac for any color
// =============================================================================

#[test]
fn ninja_pizza_makes_food_in_postcombat_main_and_grants_treasure_mana_ability() {
    let vocab = test_vocabulary();

    let mut ninja_pizza = Program::enchantment(Some(ManaCost::free()));
    ninja_pizza.triggered.push(TriggeredAbility {
        id: TriggeredAbilityId(1),
        condition: TriggerSpec::step_began(Step::PostcombatMain, PlayerRelation::Controller),
        grouping: TriggerGrouping::EachOccurrence,
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::CreateTokens {
                creations: vec![food_token_creation(&vocab)],
            }],
        ),
    });
    ninja_pizza.continuous = Some(Box::new(StaticContinuousAbility::Battlefield {
        id: StaticAbilityId(1),
        selector: PermanentSelector {
            controller: ControllerSelector::SourceController,
            artifact_subtype: Some(ArtifactSubtype::Food),
            ..PermanentSelector::default()
        },
        parts: StaticParts(vec![StaticPart::GrantMana(Box::new(
            ManaOutput::ChooseColor {
                amount: 1.into(),
                colors: ManaOutput::all_colors(),
            }
            .sacrifice(ManaSacrificeCost::Source { tap: true }),
        ))]),
    }));
    let ninja_pizza = validated(ninja_pizza, &vocab);

    let mut game = init_game(
        vocab,
        vec![P0, P1],
        40,
        vec![in_hand(1, P0, ninja_pizza)],
        vec![],
        Step::PrecombatMain,
    );

    game = submit(
        &game,
        P0,
        GameCommand::CastUntargeted {
            spell: object(&game, 1),
            payment: Some(ManaPayment::default()),
        },
    )
    .into_state();
    game = resolve_stack(game);

    game = advance_to_step(game, Step::PostcombatMain);
    game = resolve_stack(game);

    let eval = game.execution().evaluated_characteristics().unwrap();
    let food_id = battlefield_objects_controlled_by(&game, P0)
        .into_iter()
        .find(|&id| {
            eval.get(id)
                .is_some_and(|c| c.current_artifact_subtypes.contains(&ArtifactSubtype::Food))
        })
        .expect("Ninja Pizza must create a Food token at beginning of postcombat main");

    let food_chars = eval.get(food_id).expect("Food must exist");
    assert!(
        !food_chars.mana_abilities().is_empty(),
        "Ninja Pizza must grant Food tokens a Treasure-like mana ability"
    );
}

// =============================================================================
// 10. Hexing Squelcher: Uncounterable spells + Ward (Pay 2 life) on other creatures
// =============================================================================

#[test]
fn hexing_squelcher_blocks_counterspells_and_grants_ward_pay_two_life() {
    let vocab = test_vocabulary();
    let goblin = ctype(&vocab, "Goblin");
    let sorcerer = ctype(&vocab, "Sorcerer");

    let mut squelcher = Program::creature(
        Some(ManaCost::free()),
        2.into(),
        2.into(),
        BTreeSet::from([goblin, sorcerer]),
    );
    squelcher.continuous = Some(Box::new(StaticContinuousAbility::CastPermission {
        id: StaticAbilityId(1),
        permission: CastPermissionRule::ControllerSpellsCannotBeCounteredFiltered(Box::new(
            SpellFilter::any(),
        )),
    }));
    let ward_trigger = TriggeredAbility {
        id: TriggeredAbilityId(99),
        condition: TriggerSpec::new(TriggerEvent::Targeted {
            subject: ObjectFilter::self_object(),
            by_opponent: true,
            source_kind: TargetSourceKind::Any,
            source_filter: None,
            only_target: false,
        }),
        grouping: TriggerGrouping::EachOccurrence,
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![
                Instruction::OptionalSequence {
                    chooser: ResolvingPlayer::UniqueRelatedPlayer,
                    instructions: 2,
                },
                Instruction::AdjustLife(Box::new(AdjustLifeSpec::pay(
                    PlayerSelector::Resolving(ResolvingPlayer::UniqueRelatedPlayer),
                    ValueExpr::literal(2),
                ))),
                Instruction::Jump { destination: 4 },
                Instruction::StackOp(Box::new(StackOpSpec {
                    target: StackTargetSelector::Triggering,
                    op: StackOpKind::Counter {
                        destination: CounterDestination::Graveyard,
                        ward_source: true,
                    },
                })),
            ],
        ),
    };
    squelcher
        .additional_battlefield_abilities
        .push(StaticContinuousAbility::Battlefield {
            id: StaticAbilityId(2),
            selector: PermanentSelector {
                required_types: BTreeSet::from([CardType::Creature]),
                controller: ControllerSelector::SourceController,
                exclude_source: true,
                ..PermanentSelector::default()
            },
            parts: StaticParts(vec![StaticPart::GrantTrigger(Box::new(ward_trigger))]),
        });
    let squelcher = validated(squelcher, &vocab);

    let counterspell = validated(
        Program::instant(
            ManaCost::free(),
            ExecutableBody::new(
                BodyTarget::single_spell(SpellFilter::any()),
                vec![Instruction::StackOp(Box::new(
                    StackOpSpec::counter_targeted(CounterDestination::Graveyard),
                ))],
            ),
        ),
        &vocab,
    );

    let destroy_creature = validated(
        Program::instant(
            ManaCost::free(),
            ExecutableBody::new(
                BodyTarget::SINGLE_CREATURE,
                vec![Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
                    ObjectQuery::Targets,
                    ZoneDest::Graveyard {
                        semantics: GraveyardSemantics::Destroy {
                            allow_regenerate: true,
                        },
                    },
                )))],
            ),
        ),
        &vocab,
    );

    let mut game = init_game(
        vocab.clone(),
        vec![P0, P1],
        40,
        vec![
            bf(1, P0, squelcher),
            bf(2, P0, vanilla_creature(2, 2, BTreeSet::new(), &vocab)),
            in_hand(3, P0, vanilla_creature(3, 3, BTreeSet::new(), &vocab)),
            in_hand(4, P1, counterspell),
            in_hand(5, P1, destroy_creature),
        ],
        vec![],
        Step::PrecombatMain,
    );

    game = submit(
        &game,
        P0,
        GameCommand::CastUntargeted {
            spell: object(&game, 3),
            payment: Some(ManaPayment::default()),
        },
    )
    .into_state();
    game = submit(&game, P0, GameCommand::Pass).into_state();
    let stack_entry = game.execution().window().entries()[0].id();
    game = submit(
        &game,
        P1,
        GameCommand::CastPaid {
            spell: object(&game, 4),
            target: TargetRef::Stack(stack_entry),
            payment: ManaPayment::default(),
        },
    )
    .into_state();
    game = resolve_stack(game);
    assert_eq!(zone_of(&game, 3), ObjectZone::Battlefield);

    game = submit(&game, P0, GameCommand::Pass).into_state();
    game = submit(
        &game,
        P1,
        GameCommand::CastPaid {
            spell: object(&game, 5),
            target: TargetRef::Object(object(&game, 2)),
            payment: ManaPayment::default(),
        },
    )
    .into_state();

    let mut guard = 0;
    while !game.execution().window().entries().is_empty() || game.pending_decision().is_some() {
        guard += 1;
        assert!(guard < 64);
        if game.pending_decision().is_some() {
            game = reply_decision(
                &game,
                DecisionReply::OptionalEffect(OptionalEffectChoice::Decline),
            )
            .unwrap()
            .into_state();
        } else {
            let holder = priority_holder(&game);
            game = submit(&game, holder, GameCommand::Pass).into_state();
        }
    }

    assert_eq!(zone_of(&game, 2), ObjectZone::Battlefield);
    assert_eq!(life_of(&game, P1), 40.into());
}

// =============================================================================
// 11. High Perfect Morcant: Elf ETB -> each opponent Blights 1; Proliferate kills 2/2
// =============================================================================

#[test]
fn high_perfect_morcant_blights_opponent_on_elf_etb_and_proliferates_to_zero_toughness() {
    let vocab = test_vocabulary();
    let elf = ctype(&vocab, "Elf");

    let mut morcant = Program::creature(
        Some(ManaCost::free()),
        4.into(),
        4.into(),
        BTreeSet::from([elf]),
    );
    morcant.triggered.push(TriggeredAbility {
        id: TriggeredAbilityId(1),
        condition: TriggerSpec::new(TriggerEvent::Enters {
            subject: ObjectFilter::creature().controlled().with_subtype(elf),
            from_zone: TriggerFromZone::Any,
            cast_origin: None,
            attached_to_creature: false,
        }),
        grouping: TriggerGrouping::EachOccurrence,
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                PlayerSelector::Group(AffectedPlayers::EachOpponent),
                PlayerMutation::KeywordAction(PlayerKeywordAction::Blight {
                    amount: ValueExpr::literal(1),
                }),
            )))],
        ),
    });
    morcant.activated.push(ActivatedAbility {
        id: ActivatedAbilityId(1),
        mana_cost: ManaCost::free(),
        source_cost: SourceCost::None,
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                PlayerMutation::KeywordAction(PlayerKeywordAction::Proliferate),
            )))],
        ),
    });
    let morcant = validated(morcant, &vocab);

    let mut game = init_game(
        vocab.clone(),
        vec![P0, P1, P2],
        40,
        vec![
            bf(1, P0, morcant),
            in_hand(2, P0, vanilla_creature(1, 1, BTreeSet::from([elf]), &vocab)),
            bf(3, P1, vanilla_creature(2, 2, BTreeSet::new(), &vocab)),
            bf(4, P2, vanilla_creature(2, 2, BTreeSet::new(), &vocab)),
            bf(5, P2, vanilla_creature(2, 2, BTreeSet::new(), &vocab)),
        ],
        vec![],
        Step::PrecombatMain,
    );

    game = submit(
        &game,
        P0,
        GameCommand::CastUntargeted {
            spell: object(&game, 2),
            payment: Some(ManaPayment::default()),
        },
    )
    .into_state();

    let mut guard = 0;
    while !game.execution().window().entries().is_empty() || game.pending_decision().is_some() {
        guard += 1;
        assert!(guard < 64);
        if let Some(pending) = game.pending_decision() {
            let choice = match pending.frame() {
                RuleFrame::ResolutionSelect(_) => {
                    let chosen = if pending.chooser() == P1 {
                        object(&game, 3)
                    } else {
                        object(&game, 4)
                    };
                    DecisionReply::SelectResolution(vec![chosen])
                }
                other => panic!("unexpected decision during Blight: {other:?}"),
            };
            game = reply_decision(&game, choice).unwrap().into_state();
        } else {
            let holder = priority_holder(&game);
            game = submit(&game, holder, GameCommand::Pass).into_state();
        }
    }
    assert_eq!(evaluated_pt(&game, object(&game, 3)), (1.into(), 1.into()));
    assert_eq!(evaluated_pt(&game, object(&game, 4)), (1.into(), 1.into()));
    assert_eq!(evaluated_pt(&game, object(&game, 5)), (2.into(), 2.into()));

    game = submit(
        &game,
        P0,
        GameCommand::ActivateUntargetedAbility {
            source: object(&game, 1),
            ability: ActivatedAbilityId(1),
            payment: Some(ManaPayment::default()),
        },
    )
    .into_state();

    let mut guard = 0;
    while !game.execution().window().entries().is_empty() || game.pending_decision().is_some() {
        guard += 1;
        assert!(guard < 64);
        if game.pending_decision().is_some() {
            let targets = vec![
                TargetRef::Object(object(&game, 3)),
                TargetRef::Object(object(&game, 4)),
            ];
            game = reply_decision(&game, DecisionReply::Proliferate(targets))
                .unwrap()
                .into_state();
        } else {
            let holder = priority_holder(&game);
            game = submit(&game, holder, GameCommand::Pass).into_state();
        }
    }

    assert_eq!(zone_of(&game, 3), ObjectZone::Graveyard(P1));
    assert_eq!(zone_of(&game, 4), ObjectZone::Graveyard(P2));
    assert_eq!(zone_of(&game, 5), ObjectZone::Battlefield);
}

// =============================================================================
// 12. Ashling, the Limitless + Jubilation (Evoke double-ETB & 4-player Encore)
// =============================================================================

#[test]
fn ashling_evoke_jubilation_doubles_overrun_and_encore_pumps_six_six_in_four_player() {
    let vocab = test_vocabulary();
    let elemental = ctype(&vocab, "Elemental");

    let mut jubilation = Program::creature(
        Some(ManaCost::generic(6.into())),
        5.into(),
        5.into(),
        BTreeSet::from([elemental]),
    )
    .with_evoke(ManaCost::generic(4.into()), TriggeredAbilityId(2));

    jubilation.triggered.push(TriggeredAbility {
        id: TriggeredAbilityId(1),
        condition: TriggerSpec::self_enters(),
        grouping: TriggerGrouping::EachOccurrence,
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    ObjectQuery::zone(
                        QueryZone::Battlefield,
                        ObjectFilter::creature().controlled(),
                    ),
                    ResolvedPartsSpec(vec![
                        ResolvedPartSpec::ModifyPT(PowerToughness {
                            power: 2.into(),
                            toughness: 2.into(),
                        }),
                        ResolvedPartSpec::Abilities(AbilityChange::grant_keywords([
                            KeywordAbility::Trample,
                        ])),
                    ]),
                    ResolvedDuration::UntilEndOfTurn,
                ),
            ))],
        ),
    });

    jubilation.activated.push(ActivatedAbility {
        id: ActivatedAbilityId(10),
        mana_cost: ManaCost::generic(9.into()),
        source_cost: SourceCost::Exile {
            tap_source: false,
            from_graveyard: true,
        },
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::StackOp(Box::new(StackOpSpec::encore()))],
        ),
    });
    jubilation
        .activation_tables
        .restrictions
        .insert(ActivatedAbilityId(10), ActivationRestriction::Sorcery);
    let jubilation = validated(jubilation, &vocab);

    let mut ashling = Program::creature(
        Some(ManaCost::free()),
        2.into(),
        3.into(),
        BTreeSet::from([elemental]),
    );
    ashling.triggered.push(TriggeredAbility {
        id: TriggeredAbilityId(1),
        condition: TriggerSpec::player_action(
            PlayerRelation::Controller,
            PlayerTriggerAction::Sacrificed(
                ObjectFilter::creature().with_subtype(elemental).nontoken(),
            ),
        ),
        grouping: TriggerGrouping::EachOccurrence,
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::MutateObject(Box::new(
                MutateObjectSpec::create_token_copy(
                    ObjectQuery::TriggerSubject,
                    Box::new(simple_token_copy_spec(
                        TokenRecipients::Controller,
                        true,
                        true,
                    )),
                ),
            ))],
        ),
    });
    let ashling = validated(ashling, &vocab);

    // Part A: Evoke Jubilation with Ashling on board -> +4/+4 and trample!
    let mut game = init_game(
        vocab.clone(),
        vec![P0, P1, P2, P3],
        40,
        vec![
            bf(1, P0, ashling),
            bf(2, P0, vanilla_creature(1, 1, BTreeSet::new(), &vocab)),
            in_hand(3, P0, jubilation.clone()),
        ],
        vec![FloatingMana {
            player: P0,
            mana_type: ManaType::Colourless,
            amount: 13.into(),
        }],
        Step::PrecombatMain,
    );

    game = submit(
        &game,
        P0,
        GameCommand::CastWithResources {
            spell: object(&game, 3),
            target: None,
            payment: CastingPayment {
                use_alternative: true,
                mana: Some(pay_mana(&[(ManaType::Colourless, 4)])),
                ..Default::default()
            },
        },
    )
    .into_state();

    let mut guard = 0;
    while !game.execution().window().entries().is_empty() || game.pending_decision().is_some() {
        guard += 1;
        assert!(guard < 64);
        if let Some(pending) = game.pending_decision() {
            match pending.frame() {
                RuleFrame::Triggers(order) => {
                    game = reply_decision(
                        &game,
                        DecisionReply::OrderTriggers(order.instances().to_vec()),
                    )
                    .unwrap()
                    .into_state();
                }
                other => panic!("unexpected decision in Ashling+Jubilation: {other:?}"),
            }
        } else {
            let holder = priority_holder(&game);
            game = submit(&game, holder, GameCommand::Pass).into_state();
        }
    }

    assert_eq!(zone_of(&game, 3), ObjectZone::Graveyard(P0));
    assert_eq!(evaluated_pt(&game, object(&game, 2)), (5.into(), 5.into()));
    assert!(has_keyword(
        &game,
        object(&game, 2),
        KeywordAbility::Trample
    ));

    // Part B: Encore Jubilation from graveyard in 4-player pod -> 3 copies -> +6/+6 & trample!
    let mut encore_game = init_game(
        vocab.clone(),
        vec![P0, P1, P2, P3],
        40,
        vec![
            bf(1, P0, vanilla_creature(1, 1, BTreeSet::new(), &vocab)),
            in_graveyard(2, P0, jubilation),
        ],
        vec![FloatingMana {
            player: P0,
            mana_type: ManaType::Colourless,
            amount: 9.into(),
        }],
        Step::PrecombatMain,
    );

    encore_game = submit(
        &encore_game,
        P0,
        GameCommand::ActivateUntargetedAbility {
            source: object(&encore_game, 2),
            ability: ActivatedAbilityId(10),
            payment: Some(pay_mana(&[(ManaType::Colourless, 9)])),
        },
    )
    .into_state();

    let mut guard = 0;
    while !encore_game.execution().window().entries().is_empty()
        || encore_game.pending_decision().is_some()
    {
        guard += 1;
        assert!(guard < 64);
        if let Some(pending) = encore_game.pending_decision() {
            match pending.frame() {
                RuleFrame::Triggers(order) => {
                    encore_game = reply_decision(
                        &encore_game,
                        DecisionReply::OrderTriggers(order.instances().to_vec()),
                    )
                    .unwrap()
                    .into_state();
                }
                RuleFrame::TimestampOrder(order) => {
                    encore_game = reply_decision(
                        &encore_game,
                        DecisionReply::TimestampOrder(
                            order.members().iter().map(|m| m.member).collect(),
                        ),
                    )
                    .unwrap()
                    .into_state();
                }
                other => panic!("unexpected decision in Encore: {other:?}"),
            }
        } else {
            let holder = priority_holder(&encore_game);
            encore_game = submit(&encore_game, holder, GameCommand::Pass).into_state();
        }
    }

    assert_eq!(zone_of(&encore_game, 2), ObjectZone::Exile);
    assert_eq!(battlefield_objects_controlled_by(&encore_game, P0).len(), 4);
    assert_eq!(
        evaluated_pt(&encore_game, object(&encore_game, 1)),
        (7.into(), 7.into())
    );
    assert!(has_keyword(
        &encore_game,
        object(&encore_game, 1),
        KeywordAbility::Trample
    ));
}

// =============================================================================
// 13. Formidable Speaker: ETB discard any card -> tutor creature; {1},{T} untap land
// =============================================================================

#[test]
fn formidable_speaker_tutors_creature_after_discard_and_untaps_tapped_land() {
    let vocab = test_vocabulary();

    let mut speaker =
        Program::creature(Some(ManaCost::free()), 2.into(), 4.into(), BTreeSet::new());
    speaker.triggered.push(TriggeredAbility {
        id: TriggeredAbilityId(1),
        condition: TriggerSpec::self_enters(),
        grouping: TriggerGrouping::EachOccurrence,
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![
                Instruction::ZoneOp(Box::new(ZoneOpSpec::simple(
                    ObjectQuery::zone(
                        QueryZone::Hand(Box::new(PlayerSelector::Resolving(
                            ResolvingPlayer::Controller,
                        ))),
                        ObjectFilter::any(),
                    ),
                    ZoneSelection::Prompt {
                        chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                        min: Box::new(ValueExpr::literal(1)),
                        max: Box::new(ValueExpr::literal(1)),
                        constraint: None,
                        category: ChoiceCategory::Generic,
                        hidden: true,
                    },
                    ZoneDest::Graveyard {
                        semantics: GraveyardSemantics::Discard,
                    },
                ))),
                Instruction::SearchLibrary {
                    filter: Box::new(LibrarySearch::to_hand(SearchCardMatcher::CardTypes(
                        BTreeSet::from([CardType::Creature]),
                    ))),
                },
            ],
        ),
    });
    speaker.activated.push(ActivatedAbility {
        id: ActivatedAbilityId(1),
        mana_cost: ManaCost::generic(1.into()),
        source_cost: SourceCost::Tap,
        body: ExecutableBody::new(
            BodyTarget::SINGLE_PERMANENT,
            vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::Targets,
                ObjectMutation::TapState(TapStateOp::Set(false)),
            )))],
        ),
    });
    let speaker = validated(speaker, &vocab);

    let mut cradle_land = basic_land(&vocab);
    cradle_land.mana.push(ManaAbility {
        id: ManaAbilityId(1),
        output: ManaOutput::Fixed(BTreeMap::from([(ManaType::Green, 2.into())])),
    });
    let cradle_land = validated(cradle_land, &vocab);

    let mut game = init_game(
        vocab.clone(),
        vec![P0, P1],
        40,
        vec![
            in_hand(1, P0, speaker),
            in_hand(2, P0, basic_land(&vocab)),
            bf(3, P0, cradle_land),
            in_library_top(4, P0, vanilla_creature(6, 6, BTreeSet::new(), &vocab)),
            in_library_top(10, P0, basic_land(&vocab)),
            in_library_top(11, P0, basic_land(&vocab)),
            in_library_top(20, P1, basic_land(&vocab)),
            in_library_top(21, P1, basic_land(&vocab)),
        ],
        vec![],
        Step::PrecombatMain,
    );

    game = submit(
        &game,
        P0,
        GameCommand::CastUntargeted {
            spell: object(&game, 1),
            payment: Some(ManaPayment::default()),
        },
    )
    .into_state();

    let mut guard = 0;
    while !game.execution().window().entries().is_empty() || game.pending_decision().is_some() {
        guard += 1;
        assert!(guard < 64);
        if let Some(pending) = game.pending_decision() {
            let choice = match pending.frame() {
                RuleFrame::PromptChoice(_) => {
                    DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![object(&game, 2)]))
                }
                RuleFrame::LibraryTop(_) => DecisionReply::LibraryTop(LibraryTopReply::Search {
                    selected: Some(object(&game, 4)),
                }),
                other => panic!("unexpected decision in Formidable Speaker: {other:?}"),
            };
            game = reply_decision(&game, choice).unwrap().into_state();
        } else {
            let holder = priority_holder(&game);
            game = submit(&game, holder, GameCommand::Pass).into_state();
        }
    }

    assert_eq!(zone_of(&game, 2), ObjectZone::Graveyard(P0));
    assert_eq!(zone_of(&game, 4), ObjectZone::Hand(P0));

    let target_turn = game.turn().unwrap().position().number + 2;
    let mut guard = 0;
    while game.turn().unwrap().position().number < target_turn
        || game.turn().unwrap().position().step != Step::PrecombatMain
    {
        guard += 1;
        assert!(guard < 128);
        if let Some(pending) = game.pending_decision() {
            let choice = match pending.frame() {
                RuleFrame::Combat(CombatDecision::Attackers(_)) => {
                    DecisionReply::DeclareAttackers(vec![])
                }
                RuleFrame::Combat(CombatDecision::Blockers(_)) => {
                    DecisionReply::DeclareBlockers(vec![])
                }
                other => panic!("unexpected decision advancing turn: {other:?}"),
            };
            game = reply_decision(&game, choice).unwrap().into_state();
        } else {
            let holder = priority_holder(&game);
            game = submit(&game, holder, GameCommand::Pass).into_state();
        }
    }

    let land_id = object(&game, 3);
    game = submit(
        &game,
        P0,
        GameCommand::ActivateMana {
            source: land_id,
            ability: ManaAbilityRef::Printed(ManaAbilityId(1)),
        },
    )
    .into_state();
    assert!(is_tapped(&game, land_id));

    game = submit(
        &game,
        P0,
        GameCommand::ActivateAbility {
            source: object(&game, 1),
            ability: ActivatedAbilityId(1),
            target: TargetRef::Object(land_id),
            payment: Some(pay_mana(&[(ManaType::Green, 1)])),
        },
    )
    .into_state();
    game = resolve_stack(game);

    assert!(!is_tapped(&game, land_id));
}

// =============================================================================
// 14. Raph and Mikey, Troublemakers: Attack -> reveal until creature -> tapped & attacking
// =============================================================================

#[test]
fn raph_and_mikey_attack_trigger_puts_first_library_creature_tapped_and_attacking() {
    let vocab = test_vocabulary();
    let turtle = ctype(&vocab, "Turtle");

    // Raph and Mikey: 7/7 Trample, Haste.
    // Whenever it attacks, reveal cards from top of library until a creature card is revealed,
    // put it onto the battlefield tapped and attacking the defending player.
    let mut raph_mikey = Program::creature(
        Some(ManaCost::free()),
        7.into(),
        7.into(),
        BTreeSet::from([turtle]),
    );
    raph_mikey.printed_keywords.insert(KeywordAbility::Haste);
    raph_mikey.printed_keywords.insert(KeywordAbility::Trample);
    let mut put_attacking = ZoneOpSpec::move_all(
        ObjectQuery::ZoneScan {
            zone: QueryZone::Library(Box::new(PlayerSelector::Resolving(
                ResolvingPlayer::Controller,
            ))),
            filter: Box::new(ObjectFilter::creature()),
            slice: QuerySlice::UntilMatch {
                filter: Box::new(ObjectFilter::creature()),
                count: Box::new(ValueExpr::literal(1)),
                include_non_matches: false,
                max_cards: None,
            },
        },
        ZoneDest::Battlefield {
            controller: zone_ctrl_controller(),
            tapped: true,
            attacking: true,
            transformed: false,
            face_down: None,
            entering_counters: vec![],
            attach_to: None,
        },
    );
    put_attacking.attacking_defender = Some(PlayerSelector::Group(AffectedPlayers::EachOpponent));
    raph_mikey.triggered.push(TriggeredAbility {
        id: TriggeredAbilityId(1),
        condition: TriggerSpec::self_attacks(),
        grouping: TriggerGrouping::EachOccurrence,
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::ZoneOp(Box::new(put_attacking))],
        ),
    });
    let raph_mikey = validated(raph_mikey, &vocab);

    // Library top-down: land (10), instant (11), 5/5 creature (12), 1/1 creature (13).
    let mut game = init_game(
        vocab.clone(),
        vec![P0, P1],
        40,
        vec![
            in_hand(1, P0, raph_mikey),
            in_library_top(13, P0, vanilla_creature(1, 1, BTreeSet::new(), &vocab)),
            in_library_top(12, P0, vanilla_creature(5, 5, BTreeSet::new(), &vocab)),
            in_library_top(11, P0, noop_instant(&vocab)),
            in_library_top(10, P0, basic_land(&vocab)),
        ],
        vec![],
        Step::PrecombatMain,
    );

    // Cast Raph and Mikey with Haste and immediately attack P1.
    game = submit(
        &game,
        P0,
        GameCommand::CastUntargeted {
            spell: object(&game, 1),
            payment: Some(ManaPayment::default()),
        },
    )
    .into_state();
    game = resolve_stack(game);

    game = advance_to_step(game, Step::DeclareAttackers);
    game = reply_decision(
        &game,
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker: object(&game, 1),
            defender: P1,
            defending_planeswalker: None,
        }]),
    )
    .unwrap()
    .into_state();
    game = resolve_stack(game);

    // Assert: 5/5 creature (12) entered tapped and attacking; deeper 1/1 (13) stayed in library!
    assert_eq!(zone_of(&game, 12), ObjectZone::Battlefield);
    assert!(is_tapped(&game, object(&game, 12)));
    assert_eq!(zone_of(&game, 13), ObjectZone::Library(P0));

    // Advance through unblocked combat damage -> 7 + 5 = 12 damage to P1 (40 -> 28)!
    game = advance_to_step(game, Step::PostcombatMain);
    assert_eq!(
        life_of(&game, P1),
        28.into(),
        "unblocked Raph & Mikey (7) + cheated 5/5 (5) must deal 12 combat damage (40 -> 28)"
    );
}

// =============================================================================
// 15. Improvisation Capstone: Exile until cumulative MV >= 4
// =============================================================================

#[test]
fn improvisation_capstone_exiles_until_total_mana_value_reaches_four() {
    let vocab = test_vocabulary();

    // Models Improvisation Capstone's top-of-library scan: exile cards from top of library
    // until total mana value of exiled cards is 4 or greater.
    let capstone = validated(
        Program::sorcery(
            ManaCost::free(),
            ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
                    ObjectQuery::ZoneScan {
                        zone: QueryZone::Library(Box::new(PlayerSelector::Resolving(
                            ResolvingPlayer::Controller,
                        ))),
                        filter: Box::new(ObjectFilter::any()),
                        slice: QuerySlice::UntilTotalManaValue(Box::new(ValueExpr::literal(4))),
                    },
                    ZoneDest::exile(),
                )))],
            ),
        ),
        &vocab,
    );

    let two_drop = validated(
        Program::creature(
            Some(ManaCost::generic(2.into())),
            2.into(),
            2.into(),
            BTreeSet::new(),
        ),
        &vocab,
    );
    let three_drop = validated(
        Program::creature(
            Some(ManaCost::generic(3.into())),
            3.into(),
            3.into(),
            BTreeSet::new(),
        ),
        &vocab,
    );

    // Library top-down: Land (MV 0, id 10), 2-drop (MV 2, id 11), 3-drop (MV 3, id 12 -> total 5 >= 4!),
    // then deeper 2-drop (id 13) which MUST remain in library!
    let mut game = init_game(
        vocab.clone(),
        vec![P0, P1],
        40,
        vec![
            in_hand(1, P0, capstone),
            in_library_top(13, P0, two_drop.clone()),
            in_library_top(12, P0, three_drop),
            in_library_top(11, P0, two_drop),
            in_library_top(10, P0, basic_land(&vocab)),
        ],
        vec![],
        Step::PrecombatMain,
    );

    game = submit(
        &game,
        P0,
        GameCommand::CastUntargeted {
            spell: object(&game, 1),
            payment: Some(ManaPayment::default()),
        },
    )
    .into_state();
    game = resolve_stack(game);

    assert_eq!(zone_of(&game, 10), ObjectZone::Exile);
    assert_eq!(zone_of(&game, 11), ObjectZone::Exile);
    assert_eq!(zone_of(&game, 12), ObjectZone::Exile);
    assert_eq!(
        zone_of(&game, 13),
        ObjectZone::Library(P0),
        "UntilTotalManaValue(4) must stop as soon as cumulative MV reaches >= 4 (0 + 2 + 3 = 5)"
    );
}
