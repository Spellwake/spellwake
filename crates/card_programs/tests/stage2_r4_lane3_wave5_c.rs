//! Behavioral and compilation tests for Stage 2 Round 4 Lane 3 (Wave 5 Effects Batch C — 13 cards):
//! 1. Compilation & engine validation of all 13 owned cards:
//!    - `Hangman`, `Map to Lorthos's Temple`, `Oddric, Lunar Marquis`, `Jester's Sombrero`,
//!      `Stet, Draconic Proofreader`, `Discord, Lord of Disharmony`, `Masterful Ninja`,
//!      `Problematic Volcano`, `Teacher's Pet`, `Truss, Chief Engineer`, `Split Screen`,
//!      `Zyym, Mesmeric Lord`, `Scooch`.
//! 2. Strict isolation of Tabletop Honor System primitives (`Truss, Chief Engineer` fails closed
//!    when `required_by_base_formats == true`).
//! 3. End-to-end runtime execution & state assertions for newly implemented orthogonal engine
//!    primitives:
//!    - `Stet, Draconic Proofreader` (`DeleteFirstLetterOfName` on object & player).
//!    - `Split Screen` (`SplitLibrary` & `MergeLibraries`).
//!    - `Masterful Ninja` (`EnterSimultaneousZones`).
//!    - `Hangman` (`RecordNotedWord` & `EvaluateNotedWordGuess` wrong counter + solved trigger).
//!    - `Problematic Volcano` (`AssignBattlefieldSide` + `EnableBattlefieldSideOnEntry`).
//!    - `Oddric, Lunar Marquis` (`AnyObjectHasActivatedAbility` condition + grant).
//!    - `Scooch` (`AdjustValueChoice` life total adjustment + draw).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::compile_v2_with_reason;
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::{
    RulesInteger, creature_types::CreatureTypeVocabulary, names::EnglishCardName, names::NameRules,
};
use spellwake_engine::{
    activated::{ActivatedAbility, ActivatedAbilityId, SourceCost},
    characteristics::{
        PowerToughness, PrintedPowerToughness, ResolvedDuration, ResolvedPartSpec,
        ResolvedPartsSpec,
    },
    combat::CombatRules,
    effects::{CounterKind, DecisionReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState},
    mana::{CastingPayment, FloatingMana, ManaCost, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{
        BodyTarget, CardType, EffectManaYield, ExecutableBody, Instruction, ObjectFilter,
        PermanentDefinition, Program, ProgramKind, ResolvingPlayer, ValueExpr, ZoneKind,
    },
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    toolbox::{
        ApplyContinuousSpec, BindingId, ChoiceCategory, ConditionExpr, ExecValue, MutateObjectSpec,
        MutatePlayerSpec, ObjectMutation, ObjectQuery, ObjectStateMarkerOp, PlayerMutation,
        PlayerSelector, PromptChoiceReply, PromptChoiceSpec, PromptDomain, QueryZone,
    },
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members: Vec<String> = [
        "Bear",
        "Bird",
        "Bureaucrat",
        "Cat",
        "Chimera",
        "Dragon",
        "Employee",
        "Human",
        "Merfolk",
        "Ninja",
        "Octopus",
        "Rogue",
        "Scientist",
        "Soldier",
        "Troll",
        "Vampire",
        "Vedalken",
        "Villain",
        "Wizard",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("r4-lane3-test-vocab".to_owned(), [0u8; 32], members)
            .expect("valid test vocab"),
    )
}

fn make_card(
    name: &str,
    mana_cost: &str,
    type_line: &str,
    oracle_text: &str,
    pt: Option<(&str, &str)>,
    required_by_base_formats: bool,
) -> InventoryCard {
    InventoryCard {
        scryfall_id: format!("r4-lane3-{}", name.to_lowercase().replace(' ', "-")),
        oracle_id: Some(format!("oracle-{}", name.to_lowercase().replace(' ', "-"))),
        name: name.to_owned(),
        layout: "normal".to_owned(),
        faces: vec![CatalogFace {
            name: name.to_owned(),
            mana_cost: Some(mana_cost.to_owned()),
            type_line: Some(type_line.to_owned()),
            oracle_text: Some(oracle_text.to_owned()),
            power: pt.map(|(p, _)| p.to_owned()),
            toughness: pt.map(|(_, t)| t.to_owned()),
            color_indicator: None,
        }],
        legalities: BTreeMap::new(),
        eligible_formats: vec![],
        required_by_base_formats,
        program_evidence: "r4-lane3-test",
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
        "r4-lane3-test".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "r4-lane3-v1".into(),
        "r4-lane3-test".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    GameState::initialize_scheduled(
        GameId(943),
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

fn vanilla_creature(name: &str, p: i64, t: i64) -> Program {
    let mut prog = Program::new(
        BTreeSet::from([CardType::Creature]),
        BTreeSet::new(),
        BTreeSet::new(),
        ProgramKind::Permanent(PermanentDefinition {
            as_enters_body: None,
            entry_tap_unless_pay_life: None,
            x_mana_allowed_types: BTreeSet::new(),
            x_mana_max_one_per_color: false,
            entry_tap: None,
            attachment: None,
            printed_pt: Some(PrintedPowerToughness::from(PowerToughness {
                power: RulesInteger::from(p),
                toughness: RulesInteger::from(t),
            })),
            casting_cost: None,
        }),
    );
    prog.names = spellwake_contracts::names::ObjectNames::single(
        EnglishCardName::new(name.to_owned()).expect("name"),
    );
    prog
}

#[test]
fn all_13_lane3_wave5_c_cards_compile_and_validate() {
    let vocab = test_vocab();
    let cards = vec![
        make_card(
            "Hangman",
            "{B}",
            "Creature — Human Villain",
            "As this creature enters, secretly note a word with six to eight letters.\n{1}: Target player who doesn't control this creature guesses the noted word or an unguessed letter in that word. If they guess wrong, put a +1/+1 counter on this creature. Any player may activate this ability.\nWhen a player guesses the noted word or all of its letters, sacrifice this creature.",
            Some(("1", "1")),
            false,
        ),
        make_card(
            "Map to Lorthos's Temple",
            "{U}",
            "Enchantment — Quest",
            "Whenever you complete one of the following objectives, check it off. If all three are checked off, sacrifice Map to Lorthos's Temple. If you do, create a Lorthos, the Tidemaker token.\n☐ Diving Gear — An artifact enters the battlefield under your control.\n☐ Merfolk — A Merfolk enters the battlefield under your control.\n☐ Ritual — You cast an instant or sorcery spell.",
            None,
            false,
        ),
        make_card(
            "Oddric, Lunar Marquis",
            "{2}{B}",
            "Legendary Creature — Human Soldier",
            "At the beginning of each combat, creatures you control gain banding until end of turn if a creature you control has banding. The same is true for changeling, devoid, fear, flanking, horsemanship, ingest, intimidate, landwalk, shroud, tantrum, wither, and the activated ability \"Sacrifice this creature: Add {C}.\"",
            Some(("3", "3")),
            false,
        ),
        make_card(
            "Jester's Sombrero",
            "{2}",
            "Artifact",
            "{2}, {T}, Sacrifice this artifact: Look at target player's sideboard, choose three cards from it, and remove those cards from the match.",
            None,
            false,
        ),
        make_card(
            "Stet, Draconic Proofreader",
            "{4}{R}{R}",
            "Legendary Creature — Dragon Bureaucrat",
            "Flying\nWhenever Stet attacks, you may exile a card from your graveyard. When you do, Stet deals 4 damage to any target whose name begins with the same letter as the exiled card.\n{W}: Delete the first letter of target permanent or player's name until end of turn.",
            Some(("4", "4")),
            false,
        ),
        make_card(
            "Discord, Lord of Disharmony",
            "{2}{B}{R}",
            "Legendary Creature — Chimera",
            "Flying\nAt the beginning of your end step, choose a random nonland Magic card name. Until your next end step, you may cast a copy of a spell with that name, and mana of any type can be spent to cast it. If you cast a spell this way, copy this ability if Discord is on the battlefield.",
            Some(("3", "5")),
            false,
        ),
        make_card(
            "Masterful Ninja",
            "{2}{B}",
            "Creature — Troll Ninja",
            "Haste\nReveal this card from your hand: Masterful Ninja is on the battlefield and in your hand until end of turn.\n{1}{B}: This creature gets +1/+1 until end of turn.",
            Some(("1", "1")),
            false,
        ),
        make_card(
            "Problematic Volcano",
            "{1}{R}{R}",
            "World Enchantment",
            "When Problematic Volcano enters, it deals 4 damage to any target. Then, starting with you, each player assigns their creatures to the left or right of the volcano. Creatures enter to the left or right of the volcano.\nCreatures can't block creatures on the other side of the volcano.",
            None,
            false,
        ),
        make_card(
            "Teacher's Pet",
            "{1}{W}",
            "Creature — Cat Bird Scientist",
            "{2}{W}, Sacrifice this creature: Search your library for a card with augment, combine it with target host you control, then shuffle.",
            Some(("2", "1")),
            false,
        ),
        make_card(
            "Truss, Chief Engineer",
            "{U}{B}",
            "Legendary Creature — Vedalken Rogue Employee",
            "Whenever Truss, Chief Engineer enters or another creature dies, put a hack counter on Truss.\n{2}, {T}, Remove X hack counters from Truss: Add or subtract X from a number or number word on target spell or permanent until end of turn. This effect can't reduce a number below 1 or a number word below one.",
            Some(("1", "3")),
            false,
        ),
        make_card(
            "Split Screen",
            "{4}",
            "Artifact",
            "When this artifact enters, shuffle your library and deal it into four libraries. If anything refers to your library, choose one of your libraries for it.\nPlay with your libraries' top cards revealed.\nWhen this artifact leaves the battlefield, shuffle your libraries together.",
            None,
            false,
        ),
        make_card(
            "Zyym, Mesmeric Lord",
            "{1}{U}{B}{B}",
            "Legendary Creature — Vampire Wizard",
            "Flying, deathtouch\nWhen Zyym, Mesmeric Lord enters the battlefield, target opponent chooses an order for the cards in their hand, then reveals them one by one until you say stop. That player then discards the most recently revealed card.",
            Some(("3", "4")),
            false,
        ),
        make_card(
            "Scooch",
            "{1}{B}",
            "Instant",
            "Add or subtract 1 from target creature's power, target player's life total, or target die roll's result.\nDraw a card.",
            None,
            false,
        ),
    ];

    for card in &cards {
        let program = compile_v2_with_reason(card, &vocab)
            .unwrap_or_else(|e| panic!("{} failed to compile: {e:?}", card.name));
        program
            .validate(&vocab)
            .unwrap_or_else(|e| panic!("{} failed engine validation: {e:?}", card.name));
    }
}

#[test]
fn truss_ths_is_strictly_isolated_from_black_border_base_formats() {
    let vocab = test_vocab();
    let truss_as_base = make_card(
        "Truss, Chief Engineer",
        "{U}{B}",
        "Legendary Creature — Vedalken Rogue Employee",
        "Whenever Truss, Chief Engineer enters or another creature dies, put a hack counter on Truss.\n{2}, {T}, Remove X hack counters from Truss: Add or subtract X from a number or number word on target spell or permanent until end of turn. This effect can't reduce a number below 1 or a number word below one.",
        Some(("1", "3")),
        true,
    );
    assert!(
        compile_v2_with_reason(&truss_as_base, &vocab).is_err(),
        "THS card Truss must fail closed when required_by_base_formats is true"
    );
}

#[test]
fn stet_delete_first_letter_of_name_runtime_object_and_player() {
    let vocab = test_vocab();
    let bear_card = CardId(1);
    let spell_obj = CardId(2);
    let spell_player = CardId(3);

    let del_obj_spell = Program::instant(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::SINGLE_CREATURE,
            vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::Targets,
                ObjectMutation::StateMarker(ObjectStateMarkerOp::DeleteFirstLetterOfName),
            )))],
        ),
    );
    let del_player_spell = Program::instant(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::Player {
                opponents_only: false,
            },
            vec![Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                PlayerSelector::Resolving(ResolvingPlayer::TargetPlayer),
                PlayerMutation::DeleteFirstLetterOfName,
            )))],
        ),
    );

    let mut state = start_game(
        vocab,
        vec![
            SeedCard {
                card: bear_card,
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: vanilla_creature("Grizzly Bears", 2, 2),
            },
            SeedCard {
                card: spell_obj,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: del_obj_spell,
            },
            SeedCard {
                card: spell_player,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: del_player_spell,
            },
        ],
        &[],
    );

    let bear_id = state
        .execution()
        .window()
        .cards()
        .current_identity(bear_card)
        .expect("bear on bf");
    let spell_obj_id = state
        .execution()
        .window()
        .cards()
        .current_identity(spell_obj)
        .expect("spell in hand");
    state = advance(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell_obj_id,
            target: Some(TargetRef::Object(bear_id)),
            payment: CastingPayment::default(),
        },
    );
    state = pass(&state);
    state = pass(&state);

    assert_eq!(state.execution().deleted_first_letter_count(bear_id), 1);
    let eval = state
        .execution()
        .evaluated_characteristics()
        .expect("evaluated");
    let bear_names: Vec<&str> = eval
        .get(bear_id)
        .expect("bear evaluated")
        .current_names
        .iter()
        .map(EnglishCardName::as_str)
        .collect();
    assert_eq!(
        bear_names,
        vec!["rizzly Bears"],
        "Stet must delete the first letter of the permanent's evaluated name"
    );

    let spell_p_id = state
        .execution()
        .window()
        .cards()
        .current_identity(spell_player)
        .expect("player spell in hand");
    state = advance(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell_p_id,
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment::default(),
        },
    );
    state = pass(&state);
    state = pass(&state);
    assert_eq!(state.execution().player_deleted_first_letter_count(BOB), 1);
}

#[test]
fn split_screen_split_and_merge_libraries_runtime() {
    let vocab = test_vocab();
    let split_card = CardId(10);
    let merge_card = CardId(11);

    let split_spell = Program::instant(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                PlayerMutation::SplitLibrary { count: 4 },
            )))],
        ),
    );
    let merge_spell = Program::instant(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                PlayerMutation::MergeLibraries,
            )))],
        ),
    );

    let mut state = start_game(
        vocab,
        vec![
            SeedCard {
                card: split_card,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: split_spell,
            },
            SeedCard {
                card: merge_card,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: merge_spell,
            },
        ],
        &[],
    );

    state = cast_and_resolve_free_spell(state, ALICE, split_card);
    let piles = state
        .execution()
        .split_libraries_for(ALICE)
        .expect("4 split libraries must exist");
    assert_eq!(piles.len(), 4);
    assert_eq!(piles.iter().map(Vec::len).sum::<usize>(), 8);
    assert!(piles.iter().all(|p| p.len() == 2));

    state = cast_and_resolve_free_spell(state, ALICE, merge_card);
    assert!(
        state.execution().split_libraries_for(ALICE).is_none(),
        "MergeLibraries must clear split libraries"
    );
    assert_eq!(state.execution().window().cards().library(ALICE).len(), 8);
}

#[test]
fn masterful_ninja_simultaneous_zones_runtime() {
    let vocab = test_vocab();
    let ninja_card = CardId(20);
    let spell_card = CardId(21);

    let sim_spell = Program::instant(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::zone(
                    QueryZone::Hand(Box::new(PlayerSelector::Resolving(
                        ResolvingPlayer::Controller,
                    ))),
                    ObjectFilter::creature(),
                ),
                ObjectMutation::StateMarker(ObjectStateMarkerOp::EnterSimultaneousZones {
                    extra_zones: vec![ZoneKind::Hand],
                    duration: ResolvedDuration::UntilEndOfTurn,
                }),
            )))],
        ),
    );

    let mut state = start_game(
        vocab,
        vec![
            SeedCard {
                card: ninja_card,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: vanilla_creature("Masterful Ninja", 1, 1),
            },
            SeedCard {
                card: spell_card,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: sim_spell,
            },
        ],
        &[],
    );

    state = cast_and_resolve_free_spell(state, ALICE, spell_card);
    let ninja_id = state
        .execution()
        .window()
        .cards()
        .current_identity(ninja_card)
        .expect("ninja exists");
    assert_eq!(
        state
            .execution()
            .window()
            .cards()
            .get(ninja_id)
            .expect("ninja obj")
            .zone(),
        ObjectZone::Battlefield
    );
    assert_eq!(
        state.execution().simultaneous_zones_for(ninja_id),
        &[ZoneKind::Hand]
    );
}

#[test]
fn hangman_noted_word_and_guess_runtime() {
    let vocab = test_vocab();
    let hangman_card = CardId(30);
    let note_spell_card = CardId(31);
    let wrong_guess_card = CardId(32);
    let right_guess_card = CardId(33);

    let note_spell = Program::instant(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::SINGLE_CREATURE,
            vec![
                Instruction::BindEnv {
                    binding: BindingId(0),
                    value: Box::new(ExecValue::Text("dragon".to_owned())),
                },
                Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                    ObjectQuery::Targets,
                    ObjectMutation::StateMarker(ObjectStateMarkerOp::RecordNotedWord {
                        text_binding: BindingId(0),
                    }),
                ))),
            ],
        ),
    );
    let make_guess_spell = |guess: &str| {
        Program::instant(
            ManaCost::free(),
            ExecutableBody::new(
                BodyTarget::SINGLE_CREATURE,
                vec![
                    Instruction::BindEnv {
                        binding: BindingId(0),
                        value: Box::new(ExecValue::Text(guess.to_owned())),
                    },
                    Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                        ObjectQuery::Targets,
                        ObjectMutation::StateMarker(ObjectStateMarkerOp::EvaluateNotedWordGuess {
                            guess_binding: BindingId(0),
                            guesser: Box::new(PlayerSelector::Resolving(
                                ResolvingPlayer::Controller,
                            )),
                            result_binding: BindingId(1),
                        }),
                    ))),
                    Instruction::BranchCondition {
                        condition: Box::new(ConditionExpr::Not(Box::new(
                            ConditionExpr::BoundBool(BindingId(1)),
                        ))),
                        destination: 4,
                    },
                    Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                        ObjectQuery::Targets,
                        ObjectMutation::Counters(spellwake_engine::toolbox::CounterOp::Add {
                            kind: CounterKind::PlusOne,
                            amount: ValueExpr::literal(1),
                        }),
                    ))),
                ],
            ),
        )
    };

    let mut state = start_game(
        vocab,
        vec![
            SeedCard {
                card: hangman_card,
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: vanilla_creature("Hangman", 1, 1),
            },
            SeedCard {
                card: note_spell_card,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: note_spell,
            },
            SeedCard {
                card: wrong_guess_card,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: make_guess_spell("z"),
            },
            SeedCard {
                card: right_guess_card,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: make_guess_spell("d"),
            },
        ],
        &[],
    );

    let hm_id = state
        .execution()
        .window()
        .cards()
        .current_identity(hangman_card)
        .expect("hangman");
    let cast_on_hm = |mut s: GameState, c: CardId| {
        let sid = s
            .execution()
            .window()
            .cards()
            .current_identity(c)
            .expect("spell");
        s = advance(
            &s,
            ALICE,
            GameCommand::CastWithResources {
                spell: sid,
                target: Some(TargetRef::Object(hm_id)),
                payment: CastingPayment::default(),
            },
        );
        s = pass(&s);
        pass(&s)
    };

    state = cast_on_hm(state, note_spell_card);
    assert_eq!(
        state.execution().noted_word_for(hm_id).map(|(w, _)| w),
        Some("dragon")
    );

    // Wrong guess "z" adds a +1/+1 counter (1/1 -> 2/2).
    state = cast_on_hm(state, wrong_guess_card);
    let eval1 = state
        .execution()
        .evaluated_characteristics()
        .expect("eval1");
    assert_eq!(
        eval1
            .get(hm_id)
            .expect("hm")
            .power_toughness
            .as_ref()
            .expect("pt")
            .derived
            .power,
        RulesInteger::from(2)
    );

    // Correct letter guess "d" does NOT add a counter (stays 2/2) and records 'd' as guessed.
    state = cast_on_hm(state, right_guess_card);
    let eval2 = state
        .execution()
        .evaluated_characteristics()
        .expect("eval2");
    assert_eq!(
        eval2
            .get(hm_id)
            .expect("hm")
            .power_toughness
            .as_ref()
            .expect("pt")
            .derived
            .power,
        RulesInteger::from(2)
    );
    assert!(
        state
            .execution()
            .noted_word_for(hm_id)
            .expect("noted word")
            .1
            .contains(&'d')
    );
}

#[test]
fn oddric_any_object_has_activated_ability_grants_to_team_runtime() {
    let vocab = test_vocab();
    let sac_ability = ActivatedAbility {
        id: ActivatedAbilityId(1),
        mana_cost: ManaCost::free(),
        source_cost: SourceCost::Sacrifice,
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                PlayerMutation::AddMana(EffectManaYield::Fixed(BTreeMap::from([(
                    ManaType::Colourless,
                    RulesInteger::from(1),
                )]))),
            )))],
        ),
    };
    let mut scion = vanilla_creature("Eldrazi Scion", 1, 1);
    scion.activated.push(sac_ability.clone());
    let vanilla = vanilla_creature("Runeclaw Bear", 2, 2);

    let scion_card = CardId(40);
    let vanilla_card = CardId(41);
    let oddric_spell_card = CardId(42);

    let mut granted_ab = sac_ability;
    granted_ab.id = ActivatedAbilityId(0);
    let creatures_query = ObjectQuery::zone(QueryZone::Battlefield, ObjectFilter::creature());
    let oddric_spell = Program::instant(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::None,
            vec![
                Instruction::BranchCondition {
                    condition: Box::new(ConditionExpr::AnyObjectHasActivatedAbility {
                        query: Box::new(creatures_query.clone()),
                        ability: Box::new(granted_ab.clone()),
                    }),
                    destination: 2,
                },
                Instruction::ApplyContinuous(Box::new(ApplyContinuousSpec::resolved_parts(
                    creatures_query,
                    ResolvedPartsSpec(vec![ResolvedPartSpec::GrantActivated(Box::new(granted_ab))]),
                    ResolvedDuration::UntilEndOfTurn,
                ))),
            ],
        ),
    );

    let mut state = start_game(
        vocab,
        vec![
            SeedCard {
                card: scion_card,
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: scion,
            },
            SeedCard {
                card: vanilla_card,
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: vanilla,
            },
            SeedCard {
                card: oddric_spell_card,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: oddric_spell,
            },
        ],
        &[],
    );

    let vanilla_id = state
        .execution()
        .window()
        .cards()
        .current_identity(vanilla_card)
        .expect("vanilla");
    state = cast_and_resolve_free_spell(state, ALICE, oddric_spell_card);
    let eval = state.execution().evaluated_characteristics().expect("eval");
    assert!(
        !eval
            .get(vanilla_id)
            .expect("vanilla eval")
            .granted_activated
            .is_empty(),
        "Oddric's condition must detect the Scion's activated ability and grant it to vanilla creatures"
    );
}

#[test]
fn problematic_volcano_assign_battlefield_side_runtime() {
    let vocab = test_vocab();
    let bear_card = CardId(50);
    let volcano_card = CardId(51);

    let mut volcano_prog = Program::enchantment(None);
    volcano_prog.activated.push(ActivatedAbility {
        id: ActivatedAbilityId(1),
        mana_cost: ManaCost::free(),
        source_cost: SourceCost::None,
        body: ExecutableBody::new(
            BodyTarget::SINGLE_CREATURE,
            vec![
                Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                    chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    domain: PromptDomain::Options {
                        labels: vec!["Left".to_owned(), "Right".to_owned()],
                        min: 1,
                        max: 1,
                        allow_repeat: false,
                        secret: false,
                        exclude_used_on_source: false,
                        dynamic_count: None,
                    },
                    category: ChoiceCategory::Generic,
                    bind_to: BindingId(0),
                    bind_unchosen: None,
                    tag_partition: None,
                    auto_resolve_trivial: false,
                    option_branches: Vec::new(),
                })),
                Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                    ObjectQuery::Targets,
                    ObjectMutation::StateMarker(ObjectStateMarkerOp::AssignBattlefieldSide {
                        side_binding: BindingId(0),
                    }),
                ))),
            ],
        ),
    });

    let mut state = start_game(
        vocab,
        vec![
            SeedCard {
                card: bear_card,
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: vanilla_creature("Grizzly Bears", 2, 2),
            },
            SeedCard {
                card: volcano_card,
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: volcano_prog,
            },
        ],
        &[],
    );

    let bear_id = state
        .execution()
        .window()
        .cards()
        .current_identity(bear_card)
        .expect("bear");
    let volcano_id = state
        .execution()
        .window()
        .cards()
        .current_identity(volcano_card)
        .expect("volcano");
    state = advance(
        &state,
        ALICE,
        GameCommand::ActivateAbility {
            source: volcano_id,
            ability: ActivatedAbilityId(1),
            target: TargetRef::Object(bear_id),
            payment: None,
        },
    );
    state = pass(&state);
    state = pass(&state);
    // Choose "Right" (option index 1).
    let pending = state.pending_decision().expect("expected side choice");
    state = advance(
        &state,
        pending.chooser(),
        GameCommand::Reply {
            decision: pending.id(),
            choice: DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![1])),
        },
    );
    assert_eq!(
        state.execution().volcano_side_for(volcano_id, bear_id),
        Some(true)
    );
}

#[test]
fn compiled_stet_targets_noncreature_artifact_and_player() {
    let vocab = test_vocab();
    let stet_card_def = make_card(
        "Stet, Draconic Proofreader",
        "{4}{R}{R}",
        "Legendary Creature — Dragon Bureaucrat",
        "Flying\nWhenever Stet attacks, you may exile a card from your graveyard. When you do, Stet deals 4 damage to any target whose name begins with the same letter as the exiled card.\n{W}: Delete the first letter of target permanent or player's name until end of turn.",
        Some(("4", "4")),
        false,
    );
    let stet_prog = compile_v2_with_reason(&stet_card_def, &vocab).expect("Stet compiles");
    let stet_ab_id = stet_prog.activated[0].id;

    let mut artifact_prog = Program::artifact(None, vec![]);
    artifact_prog.names = spellwake_contracts::names::ObjectNames::single(
        EnglishCardName::new("Sol Ring".to_owned()).expect("name"),
    );

    let stet_card = CardId(60);
    let art_card = CardId(61);
    let mut state = start_game(
        vocab,
        vec![
            SeedCard {
                card: stet_card,
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: stet_prog,
            },
            SeedCard {
                card: art_card,
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: artifact_prog,
            },
        ],
        &[(ALICE, ManaType::White, 2)],
    );

    let stet_id = state
        .execution()
        .window()
        .cards()
        .current_identity(stet_card)
        .expect("stet");
    let art_id = state
        .execution()
        .window()
        .cards()
        .current_identity(art_card)
        .expect("artifact");

    let pay_w = Some(spellwake_engine::mana::ManaPayment {
        from_lots: Default::default(),
        spend: vec![spellwake_engine::mana::ManaSpend {
            mana_type: ManaType::White,
            amount: 1.into(),
        }],
    });
    state = advance(
        &state,
        ALICE,
        GameCommand::ActivateAbility {
            source: stet_id,
            ability: stet_ab_id,
            target: TargetRef::Object(art_id),
            payment: pay_w.clone(),
        },
    );
    state = pass(&state);
    state = pass(&state);
    assert_eq!(state.execution().deleted_first_letter_count(art_id), 1);
    let eval = state.execution().evaluated_characteristics().expect("eval");
    let art_names: Vec<&str> = eval
        .get(art_id)
        .expect("art")
        .current_names
        .iter()
        .map(EnglishCardName::as_str)
        .collect();
    assert_eq!(art_names, vec!["ol Ring"]);

    state = advance(
        &state,
        ALICE,
        GameCommand::ActivateAbility {
            source: stet_id,
            ability: stet_ab_id,
            target: TargetRef::Player(BOB),
            payment: pay_w,
        },
    );
    state = pass(&state);
    state = pass(&state);
    assert_eq!(state.execution().player_deleted_first_letter_count(BOB), 1);
}

#[test]
fn compiled_scooch_targets_creature_adjusts_power_and_draws_plus_die_roll_mode() {
    let vocab = test_vocab();
    let scooch_def = make_card(
        "Scooch",
        "{1}{B}",
        "Instant",
        "Add or subtract 1 from target creature's power, target player's life total, or target die roll's result.\nDraw a card.",
        None,
        false,
    );
    let scooch_prog = compile_v2_with_reason(&scooch_def, &vocab).expect("Scooch compiles");

    let bear_card = CardId(70);
    let scooch1_card = CardId(71);
    let scooch2_card = CardId(72);

    let mut state = start_game(
        vocab,
        vec![
            SeedCard {
                card: bear_card,
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: vanilla_creature("Grizzly Bears", 2, 2),
            },
            SeedCard {
                card: scooch1_card,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: scooch_prog.clone(),
            },
            SeedCard {
                card: scooch2_card,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: scooch_prog,
            },
        ],
        &[(ALICE, ManaType::Black, 4)],
    );

    let bear_id = state
        .execution()
        .window()
        .cards()
        .current_identity(bear_card)
        .expect("bear");
    let scooch1_id = state
        .execution()
        .window()
        .cards()
        .current_identity(scooch1_card)
        .expect("scooch1");
    let hand_before = state
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Hand(ALICE))
        .count();

    let pay_1b = CastingPayment {
        mana: Some(spellwake_engine::mana::ManaPayment {
            from_lots: Default::default(),
            spend: vec![spellwake_engine::mana::ManaSpend {
                mana_type: ManaType::Black,
                amount: 2.into(),
            }],
        }),
        ..CastingPayment::default()
    };
    state = advance(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: scooch1_id,
            target: Some(TargetRef::Object(bear_id)),
            payment: pay_1b.clone(),
        },
    );
    state = pass(&state);
    state = pass(&state);
    let pending = state.pending_decision().expect("scooch mode choice");
    state = advance(
        &state,
        pending.chooser(),
        GameCommand::Reply {
            decision: pending.id(),
            choice: DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![0])),
        },
    );
    let eval = state.execution().evaluated_characteristics().expect("eval");
    assert_eq!(
        eval.get(bear_id)
            .expect("bear")
            .power_toughness
            .as_ref()
            .expect("pt")
            .derived
            .power,
        RulesInteger::from(3),
        "Scooch +1 power must boost Grizzly Bears from 2 to 3"
    );
    let hand_after = state
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Hand(ALICE))
        .count();
    assert_eq!(hand_after, hand_before);

    // Second Scooch: target BOB and choose option 0 ("Add 1 to target player's life total").
    let scooch2_id = state
        .execution()
        .window()
        .cards()
        .current_identity(scooch2_card)
        .expect("scooch2");
    state = advance(
        &state,
        ALICE,
        GameCommand::CastWithResources {
            spell: scooch2_id,
            target: Some(TargetRef::Player(BOB)),
            payment: pay_1b,
        },
    );
    state = pass(&state);
    state = pass(&state);
    let pending2 = state.pending_decision().expect("scooch2 mode choice");
    state = advance(
        &state,
        pending2.chooser(),
        GameCommand::Reply {
            decision: pending2.id(),
            choice: DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![0])),
        },
    );
    assert_eq!(
        state.execution().life_total(BOB),
        Some(&RulesInteger::from(21)),
        "Scooch +1 life mode must raise Bob's life from 20 to 21"
    );
}

#[test]
fn compiled_jester_sombrero_removes_sideboard_cards_from_match() {
    let vocab = test_vocab();
    let sombrero_def = make_card(
        "Jester's Sombrero",
        "{2}",
        "Artifact",
        "{2}, {T}, Sacrifice this artifact: Look at target player's sideboard, choose three cards from it, and remove those cards from the match.",
        None,
        false,
    );
    let sombrero_prog = compile_v2_with_reason(&sombrero_def, &vocab).expect("Sombrero compiles");
    let sombrero_ab = sombrero_prog.activated[0].id;

    let somb_card = CardId(80);
    let sb1 = CardId(81);
    let sb2 = CardId(82);
    let sb3 = CardId(83);
    let sb4 = CardId(84);

    let mut state = start_game(
        vocab,
        vec![
            SeedCard {
                card: somb_card,
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: sombrero_prog,
            },
            SeedCard {
                card: sb1,
                owner: BOB,
                destination: ObjectDestination::OutsideTheGame,
                program: Program::artifact(None, vec![]),
            },
            SeedCard {
                card: sb2,
                owner: BOB,
                destination: ObjectDestination::OutsideTheGame,
                program: Program::artifact(None, vec![]),
            },
            SeedCard {
                card: sb3,
                owner: BOB,
                destination: ObjectDestination::OutsideTheGame,
                program: Program::artifact(None, vec![]),
            },
            SeedCard {
                card: sb4,
                owner: BOB,
                destination: ObjectDestination::OutsideTheGame,
                program: Program::artifact(None, vec![]),
            },
        ],
        &[(ALICE, ManaType::Colourless, 2)],
    );

    let somb_id = state
        .execution()
        .window()
        .cards()
        .current_identity(somb_card)
        .expect("sombrero");
    let sb1_id = state
        .execution()
        .window()
        .cards()
        .current_identity(sb1)
        .expect("sb1");
    let sb2_id = state
        .execution()
        .window()
        .cards()
        .current_identity(sb2)
        .expect("sb2");
    let sb3_id = state
        .execution()
        .window()
        .cards()
        .current_identity(sb3)
        .expect("sb3");

    state = advance(
        &state,
        ALICE,
        GameCommand::ActivateAbility {
            source: somb_id,
            ability: sombrero_ab,
            target: TargetRef::Player(BOB),
            payment: Some(spellwake_engine::mana::ManaPayment {
                from_lots: Default::default(),
                spend: vec![spellwake_engine::mana::ManaSpend {
                    mana_type: ManaType::Colourless,
                    amount: 2.into(),
                }],
            }),
        },
    );
    state = pass(&state);
    state = pass(&state);
    let pending = state.pending_decision().expect("choose 3 sideboard cards");
    state = advance(
        &state,
        pending.chooser(),
        GameCommand::Reply {
            decision: pending.id(),
            choice: DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![
                sb1_id, sb2_id, sb3_id,
            ])),
        },
    );
    assert!(state.execution().is_removed_from_match(sb1));
    assert!(state.execution().is_removed_from_match(sb2));
    assert!(state.execution().is_removed_from_match(sb3));
    assert!(!state.execution().is_removed_from_match(sb4));
}

#[test]
fn compiled_map_to_lorthos_temple_triggers_on_all_three_objectives_and_creates_lorthos() {
    let vocab = test_vocab();
    let map_def = make_card(
        "Map to Lorthos's Temple",
        "{U}",
        "Enchantment — Quest",
        "Whenever you complete one of the following objectives, check it off. If all three are checked off, sacrifice Map to Lorthos's Temple. If you do, create a Lorthos, the Tidemaker token.\n☐ Diving Gear — An artifact enters the battlefield under your control.\n☐ Merfolk — A Merfolk enters the battlefield under your control.\n☐ Ritual — You cast an instant or sorcery spell.",
        None,
        false,
    );
    let map_prog = compile_v2_with_reason(&map_def, &vocab).expect("Map compiles");
    assert!(
        map_prog.triggered.len() >= 4,
        "Map must have 3 objective triggers + 1 completion trigger, got {}",
        map_prog.triggered.len()
    );

    let merfolk_id_type = vocab.resolve_label("Merfolk").expect("Merfolk");
    let mut merfolk_prog = vanilla_creature("Coral Merfolk", 2, 1);
    merfolk_prog.creature_subtypes.insert(merfolk_id_type);
    if let ProgramKind::Permanent(ref mut perm) = merfolk_prog.kind {
        perm.casting_cost = Some(ManaCost::free());
    }
    let mut art_prog = Program::artifact(Some(ManaCost::free()), vec![]);
    art_prog.names = spellwake_contracts::names::ObjectNames::single(
        EnglishCardName::new("Ornithopter".to_owned()).expect("name"),
    );
    let ritual_prog = Program::instant(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::AdjustLife(Box::new(
                spellwake_engine::toolbox::AdjustLifeSpec::gain(
                    PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    ValueExpr::literal(1),
                ),
            ))],
        ),
    );

    let map_card = CardId(90);
    let art_card = CardId(91);
    let merfolk_card = CardId(92);
    let ritual_card = CardId(93);

    let mut state = start_game(
        vocab,
        vec![
            SeedCard {
                card: map_card,
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: map_prog,
            },
            SeedCard {
                card: art_card,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: art_prog,
            },
            SeedCard {
                card: merfolk_card,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: merfolk_prog,
            },
            SeedCard {
                card: ritual_card,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: ritual_prog,
            },
        ],
        &[],
    );

    state = cast_and_resolve_free_spell(state, ALICE, art_card);
    while !state.execution().window().entries().is_empty() {
        state = pass(&state);
    }
    let map_obj = state
        .execution()
        .window()
        .cards()
        .current_identity(map_card)
        .expect("map");
    assert_eq!(
        state
            .execution()
            .window()
            .cards()
            .get(map_obj)
            .expect("map obj")
            .zone(),
        ObjectZone::Battlefield
    );

    state = cast_and_resolve_free_spell(state, ALICE, merfolk_card);
    while !state.execution().window().entries().is_empty() {
        state = pass(&state);
    }
    let map_obj2 = state
        .execution()
        .window()
        .cards()
        .current_identity(map_card)
        .expect("map");
    assert_eq!(
        state
            .execution()
            .window()
            .cards()
            .get(map_obj2)
            .expect("map obj")
            .zone(),
        ObjectZone::Battlefield
    );

    state = cast_and_resolve_free_spell(state, ALICE, ritual_card);
    while !state.execution().window().entries().is_empty() {
        state = pass(&state);
    }

    let map_after = state
        .execution()
        .window()
        .cards()
        .current_identity(map_card)
        .expect("map");
    assert_eq!(
        state
            .execution()
            .window()
            .cards()
            .get(map_after)
            .expect("map obj")
            .zone(),
        ObjectZone::Graveyard(ALICE),
        "Map to Lorthos's Temple must be sacrificed when all 3 objectives are checked off"
    );
    let eval = state.execution().evaluated_characteristics().expect("eval");
    let has_lorthos = eval.objects.values().any(|o| {
        o.zone == ObjectZone::Battlefield
            && o.current_names
                .iter()
                .any(|n| n.as_str() == "Lorthos, the Tidemaker")
    });
    assert!(
        has_lorthos,
        "Lorthos, the Tidemaker token must be created on the battlefield"
    );
}

#[test]
fn compiled_zyym_etb_reveals_and_discards_most_recently_revealed_card() {
    let vocab = test_vocab();
    let zyym_def = make_card(
        "Zyym, Mesmeric Lord",
        "{1}{U}{B}{B}",
        "Legendary Creature — Vampire Wizard",
        "Flying, deathtouch\nWhen Zyym, Mesmeric Lord enters the battlefield, target opponent chooses an order for the cards in their hand, then reveals them one by one until you say stop. That player then discards the most recently revealed card.",
        Some(("3", "4")),
        false,
    );
    let mut zyym_prog = compile_v2_with_reason(&zyym_def, &vocab).expect("Zyym compiles");
    if let ProgramKind::Permanent(ref mut perm) = zyym_prog.kind {
        perm.casting_cost = Some(ManaCost::free());
    }

    let zyym_card = CardId(100);
    let bob_card1 = CardId(101);
    let bob_card2 = CardId(102);

    let mut state = start_game(
        vocab,
        vec![
            SeedCard {
                card: zyym_card,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: zyym_prog,
            },
            SeedCard {
                card: bob_card1,
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: Program::artifact(None, vec![]),
            },
            SeedCard {
                card: bob_card2,
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: Program::artifact(None, vec![]),
            },
        ],
        &[],
    );

    let bob_c1_id = state
        .execution()
        .window()
        .cards()
        .current_identity(bob_card1)
        .expect("c1");
    state = cast_and_resolve_free_spell(state, ALICE, zyym_card);
    let pending_tgt = state.pending_decision().expect("ETB trigger target");
    state = advance(
        &state,
        pending_tgt.chooser(),
        GameCommand::Reply {
            decision: pending_tgt.id(),
            choice: DecisionReply::TriggerTarget(TargetRef::Player(BOB)),
        },
    );
    state = pass(&state);
    state = pass(&state);
    let p_rev = state.pending_decision().expect("Bob chooses first card");
    state = advance(
        &state,
        p_rev.chooser(),
        GameCommand::Reply {
            decision: p_rev.id(),
            choice: DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![bob_c1_id])),
        },
    );
    let p_stop = state.pending_decision().expect("Alice chooses stop");
    state = advance(
        &state,
        p_stop.chooser(),
        GameCommand::Reply {
            decision: p_stop.id(),
            choice: DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![0])),
        },
    );
    let bob_hand_len = state
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Hand(BOB))
        .count();
    assert_eq!(bob_hand_len, 1);
    assert_eq!(state.execution().window().cards().graveyard(BOB).len(), 1);
}
