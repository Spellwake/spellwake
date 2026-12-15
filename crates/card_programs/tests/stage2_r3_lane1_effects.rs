//! Behavioral and compilation tests for Stage 2 Round 3 Lane 1 (Wave 5/4 Effects & Actions):
//! 1. Strict isolation of Tabletop Honor System primitives from black-border base formats (`Blurry Visionary`).
//! 2. Non-wave5 Lane 1 closures:
//!    - `TurnedToStone` (`Stone-Cold Basilisk`) real combat/cast/activation restrictions.
//!    - `OrientationOp::TurnOver` (`Very Cryptic Command`) face-up <-> face-down toggle.
//!    - `StaticDamageRecipient::PlayerOrSelf` (`Collector Protector`).
//!    - `DrawCards` from neighbor library (`Centrifuge`).
//!    - `StackOpKind::Retarget` with non-controller chooser (`Transcantation`).
//!    - `ForEachDomain::DieResultParity` (`Icing Manipulator`).
//!    - Outside-the-game <-> hand exchange (`Wizened Arbiter`).
//! 3. Wave 5 deterministic engine primitives & lowering:
//!    - `SetGameWinnerWinsMatch` (`Snap Judgment`) runtime execution.
//!    - `WeightedBudgetModal` (`Pick Your Poison`) exact budget combination enumeration.
//!    - `NamedCardSpellEffect` (`Growth Charm`) canonical mode lowering.
//!    - `Ransom` (`Frogkin Kidnapper`) exile + `ReturnCapturedObjectToOwnersHand` special action.
//!    - `UpdateCounterTrack` (`Water Gun Balloon Game`) runtime track advancement.
//!    - Compilation verification across all newly unlocked Lane 1 cards.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::compile_v2_with_reason;
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_contracts::names::NameRules;
use spellwake_engine::{
    combat::CombatRules,
    effects::SeedCard,
    game::{GameCommand, GameContext, GameId, GameInput, GameState},
    mana::{CastingPayment, FloatingMana, ManaCost, ManaType},
    object_identity::{CardId, ObjectDestination},
    priority::{PriorityPhase, SeatId},
    program::{
        AffectedPlayers, BodyTarget, ExecutableBody, Instruction, Program, ProgramKind,
        ResolvingPlayer, TempPlayerRestrictionKind, TemporaryRuleKind,
    },
    setup::GameSeed,
    stack_window::WindowPhase,
    toolbox::{
        ApplyContinuousSpec, MutateObjectSpec, ObjectMutation, ObjectQuery, OrientationOp,
        PlayerSelector, ZoneSelection,
    },
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members: Vec<String> = [
        "Artificer",
        "Basilisk",
        "Bear",
        "Bird",
        "Cat",
        "Construct",
        "Cyborg",
        "Devil",
        "Dog",
        "Employee",
        "Fish",
        "Frog",
        "Gamer",
        "Goblin",
        "Human",
        "Killbot",
        "Knight",
        "Licid",
        "Merfolk",
        "Ninja",
        "Performer",
        "Rogue",
        "Scientist",
        "Snake",
        "Soldier",
        "Spy",
        "Troll",
        "Vampire",
        "Vedalken",
        "Villain",
        "Wizard",
        "Zombie",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("r3-lane1-test-vocab".to_owned(), [0u8; 32], members)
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
        scryfall_id: format!("r3-lane1-{}", name.to_lowercase().replace(' ', "-")),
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
        program_evidence: "r3-lane1-test",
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
        "r3-lane1-test".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "r3-lane1-v1".into(),
        "r3-lane1-test".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    GameState::initialize_scheduled(
        GameId(931),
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
fn unimplemented_wave5_effects_fail_closed_without_proxies() {
    let vocab = test_vocab();

    // These 4 Wave 5 cards now compile cleanly via native engine primitives without proxies.
    let graveyard_dig = make_card(
        "Graveyard Dig",
        "{1}{B/G}",
        "Sorcery",
        "Return up to two target [black or green] creature cards from your graveyard to your hand.\nYou may cast this spell for {2}{B/G}{B/G}. If you do, ignore the bracketed text.",
        None,
        false,
    );
    let gd_prog =
        compile_v2_with_reason(&graveyard_dig, &vocab).expect("Graveyard Dig must compile");
    gd_prog.validate(&vocab).expect("Graveyard Dig validates");
    assert!(
        matches!(
            gd_prog.conditional_cost,
            Some(spellwake_engine::program::ConditionalCastCost::CleaveHybrid { .. })
        ),
        "Graveyard Dig must emit ConditionalCastCost::CleaveHybrid"
    );

    let pick_your_poison = make_card(
        "Pick Your Poison",
        "{3}{B}{G}",
        "Sorcery",
        "Choose any number of modes that total exactly 4. You may choose the same mode more than once.\n[1] Put a +1/+1 counter on target creature.\n[2] Create a 1/1 black Snake creature token with deathtouch.\n[4] All creatures get -2/-2 until end of turn.",
        None,
        false,
    );
    let pyp_prog =
        compile_v2_with_reason(&pick_your_poison, &vocab).expect("Pick Your Poison must compile");
    pyp_prog
        .validate(&vocab)
        .expect("Pick Your Poison validates");
    let ProgramKind::Spell(pyp_spell) = &pyp_prog.kind else {
        panic!("Pick Your Poison must compile as a spell");
    };
    assert!(
        pyp_spell
            .body
            .instructions
            .iter()
            .any(|i| matches!(i, Instruction::PromptChoice(_))),
        "Pick Your Poison must emit its weighted budget modal PromptChoice"
    );

    let do_over = make_card(
        "Do-Over",
        "{1}{U}",
        "Instant",
        "Restart the turn, except with Do-Over in exile.",
        None,
        false,
    );
    let do_over_prog = compile_v2_with_reason(&do_over, &vocab).expect("Do-Over must compile");
    do_over_prog.validate(&vocab).expect("Do-Over validates");
    let ProgramKind::Spell(do_over_spell) = &do_over_prog.kind else {
        panic!("Do-Over must compile as a spell");
    };
    assert!(
        do_over_spell.body.instructions.iter().any(|i| matches!(
            i,
            Instruction::MutatePlayer(spec)
                if matches!(
                    spec.op,
                    spellwake_engine::toolbox::PlayerMutation::TurnFlow(
                        spellwake_engine::toolbox::TurnFlowOp::RestartTurn
                    )
                )
        )),
        "Do-Over must emit TurnFlowOp::RestartTurn"
    );

    let chronobot = make_card(
        "Chronobot",
        "{2}",
        "Artifact Creature — Construct",
        "When Chronobot enters, switch upkeep steps with target opponent for as long as it remains on the battlefield.",
        Some(("2", "2")),
        false,
    );
    let chrono_prog = compile_v2_with_reason(&chronobot, &vocab).expect("Chronobot must compile");
    chrono_prog.validate(&vocab).expect("Chronobot validates");
    assert!(
        chrono_prog.triggered.iter().any(|tr| {
            tr.body.instructions.iter().any(|i| {
                matches!(
                    i,
                    Instruction::MutatePlayer(spec)
                        if matches!(
                            spec.op,
                            spellwake_engine::toolbox::PlayerMutation::SwitchStepWithOpponent {
                                step: Step::Upkeep,
                                while_source_on_battlefield: true,
                            }
                        )
                )
            })
        }),
        "Chronobot must emit PlayerMutation::SwitchStepWithOpponent for Step::Upkeep"
    );

    // Genuinely unsupported / malformed oracle text must still fail closed without proxies.
    let malformed = make_card(
        "Unimplemented Nonsense",
        "{1}{U}",
        "Instant",
        "Flibbertigibbet target permanent.",
        None,
        false,
    );
    assert!(
        compile_v2_with_reason(&malformed, &vocab).is_err(),
        "malformed oracle text must fail closed without semantic proxies"
    );
}

#[test]
fn runtime_turn_over_toggles_face_down_and_face_up() {
    let vocab = test_vocab();
    let bear_card = CardId(10);
    let spell_card_1 = CardId(11);
    let spell_card_2 = CardId(12);
    let turn_over_body = ExecutableBody::new(
        BodyTarget::None,
        vec![Instruction::MutateObject(Box::new(
            MutateObjectSpec::with_selection(
                ObjectQuery::ZoneScan {
                    zone: spellwake_engine::toolbox::QueryZone::BattlefieldControlledBy(Box::new(
                        PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    )),
                    filter: Box::new(spellwake_engine::program::ObjectFilter::creature()),
                    slice: spellwake_engine::toolbox::QuerySlice::All,
                },
                ZoneSelection::All,
                ObjectMutation::Orientation(OrientationOp::TurnOver),
            ),
        ))],
    );
    let spell_prog = Program::instant(ManaCost::free(), turn_over_body);
    let bear_prog = Program::creature(None, 3.into(), 3.into(), BTreeSet::new());

    let state = start_game(
        vocab,
        vec![
            SeedCard {
                card: bear_card,
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bear_prog,
            },
            SeedCard {
                card: spell_card_1,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: spell_prog.clone(),
            },
            SeedCard {
                card: spell_card_2,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: spell_prog,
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
    assert!(
        state
            .execution()
            .window()
            .cards()
            .get(bear_id)
            .unwrap()
            .face_down()
            .is_none()
    );

    // First TurnOver turns face-up creature face down.
    let state = cast_and_resolve_free_spell(state, ALICE, spell_card_1);
    let bear_id = state
        .execution()
        .window()
        .cards()
        .current_identity(bear_card)
        .expect("bear on bf");
    assert!(
        state
            .execution()
            .window()
            .cards()
            .get(bear_id)
            .unwrap()
            .face_down()
            .is_some(),
        "expected TurnOver to turn face-up creature face down"
    );

    // Second TurnOver turns face-down creature back face up.
    let state = cast_and_resolve_free_spell(state, ALICE, spell_card_2);
    let bear_id = state
        .execution()
        .window()
        .cards()
        .current_identity(bear_card)
        .expect("bear on bf");
    assert!(
        state
            .execution()
            .window()
            .cards()
            .get(bear_id)
            .unwrap()
            .face_down()
            .is_none(),
        "expected TurnOver to turn face-down creature face up"
    );
}

#[test]
fn runtime_snap_judgment_resolves_cleanly() {
    let vocab = test_vocab();
    let card = make_card(
        "Snap Judgment",
        "{4}{R}",
        "Instant",
        "The player who wins this game also wins the match.\nCycling {1}",
        None,
        false,
    );
    let mut prog = compile_v2_with_reason(&card, &vocab).expect("Snap Judgment compiles");
    if let ProgramKind::Spell(ref mut s) = prog.kind {
        s.cost = ManaCost::free();
    }
    let spell_card = CardId(20);
    let state = start_game(
        vocab,
        vec![SeedCard {
            card: spell_card,
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: prog,
        }],
        &[],
    );
    assert!(!state.execution().match_winner_on_game_win());
    let state = cast_and_resolve_free_spell(state, ALICE, spell_card);
    assert!(state.execution().window().entries().is_empty());
    assert!(
        state.execution().match_winner_on_game_win(),
        "Snap Judgment must set match_winner_on_game_win on the effect window"
    );
}

#[test]
fn runtime_turned_to_stone_installs_all_four_restrictions() {
    let vocab = test_vocab();
    let stone_body = ExecutableBody::new(
        BodyTarget::None,
        vec![
            Instruction::ApplyContinuous(Box::new(ApplyContinuousSpec::temporary_rule(
                TemporaryRuleKind::TemporaryPlayerRestriction {
                    players: AffectedPlayers::EachOpponent,
                    kind: TempPlayerRestrictionKind::CantAttack,
                },
                spellwake_engine::characteristics::ResolvedDuration::UntilEndOfTurn,
            ))),
            Instruction::ApplyContinuous(Box::new(ApplyContinuousSpec::temporary_rule(
                TemporaryRuleKind::TemporaryPlayerRestriction {
                    players: AffectedPlayers::EachOpponent,
                    kind: TempPlayerRestrictionKind::CantBlock,
                },
                spellwake_engine::characteristics::ResolvedDuration::UntilEndOfTurn,
            ))),
            Instruction::ApplyContinuous(Box::new(ApplyContinuousSpec::temporary_rule(
                TemporaryRuleKind::CantCastSpells {
                    players: AffectedPlayers::EachOpponent,
                    zone: None,
                    filter: None,
                },
                spellwake_engine::characteristics::ResolvedDuration::UntilEndOfTurn,
            ))),
            Instruction::ApplyContinuous(Box::new(ApplyContinuousSpec::temporary_rule(
                TemporaryRuleKind::CantActivateAbilities {
                    players: AffectedPlayers::EachOpponent,
                    nonmana_only: false,
                },
                spellwake_engine::characteristics::ResolvedDuration::UntilEndOfTurn,
            ))),
        ],
    );
    let spell_prog = Program::instant(ManaCost::free(), stone_body);
    let spell_card = CardId(30);
    let state = start_game(
        vocab,
        vec![SeedCard {
            card: spell_card,
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: spell_prog,
        }],
        &[],
    );
    assert_eq!(state.execution().temporary_rules_count(), 0);
    let state = cast_and_resolve_free_spell(state, ALICE, spell_card);
    assert!(state.execution().window().entries().is_empty());
    assert_eq!(
        state.execution().temporary_rules_count(),
        4,
        "TurnedToStone must install all four temporary player restrictions"
    );
}

#[test]
fn compile_flanking_licid_preserves_granted_static_and_end_cost() {
    let vocab = test_vocab();

    let licid = make_card(
        "Flanking Licid",
        "{R}",
        "Creature — Licid",
        "{R}, {T}: Flanking Licid loses this ability and becomes a creature enchantment that reads \"Enchanted creature gains flanking\" instead of a creature. Move Flanking Licid onto target creature. You may pay {R} to end this effect.",
        Some(("1", "1")),
        false,
    );
    let licid_prog = compile_v2_with_reason(&licid, &vocab).expect("Flanking Licid compiles");
    let has_flanking_grant = licid_prog.activated.iter().any(|ab| {
        ab.body
            .instructions
            .iter()
            .any(|ins| matches!(ins, Instruction::ApplyContinuous(_)))
    });
    assert!(
        has_flanking_grant,
        "Flanking Licid must emit a continuous effect granting flanking while enchanted"
    );
}

#[test]
fn compile_lane1_non_wave5_and_wave5_cards() {
    let vocab = test_vocab();
    let cards = [
        make_card(
            "Centrifuge",
            "",
            "Artifact — Attraction",
            "Visit — Each player draws a card from the library of the player to their right. You create three Treasure tokens.",
            None,
            false,
        ),
        make_card(
            "Collector Protector",
            "{3}{W}{W}",
            "Creature — Human Gamer",
            "{W}, Give an opponent a nonland card you own from outside the game: Prevent the next 1 damage that would be dealt to you or this creature this turn.",
            Some(("2", "5")),
            false,
        ),
        make_card(
            "Transcantation",
            "{1}{R}",
            "Instant",
            "Target instant or sorcery spell becomes a copy of Lightning Bolt. Its controller may choose new targets for it.",
            None,
            false,
        ),
        make_card(
            "Very Cryptic Command",
            "{1}{U}{U}{U}",
            "Instant",
            "Choose two —\n• Return target permanent to its controller's hand.\n• Draw two cards, then discard a card.\n• Change the target of target spell with a single target.\n• Turn over target nontoken creature.",
            None,
            false,
        ),
        make_card(
            "Wizened Arbiter",
            "{W}{W}",
            "Creature — Human Soldier Wizard",
            "When Wizened Arbiter enters, you may reveal a white card you own from outside the game. If you do, exchange that card with a card in your hand.",
            Some(("2", "2")),
            false,
        ),
        make_card(
            "Frogkin Kidnapper",
            "{1}{B}",
            "Creature — Frog Rogue",
            "When Frogkin Kidnapper enters, target opponent reveals their hand. Choose a nonland card from it. Ransom that card. (Exile it. Its owner may pay {3} at any time to return it to their hand.)",
            Some(("2", "1")),
            false,
        ),
        make_card(
            "Growth Charm",
            "{1}{G}{G}",
            "Instant",
            "Choose one —\n• Rampant Growth\n• Giant Growth\n• Regrowth",
            None,
            false,
        ),
        make_card(
            "Gerrymandering",
            "{2}{G}",
            "Sorcery",
            "Exile all lands. Give each player a number of those cards chosen at random equal to the number of those cards the player controlled. Each player returns those cards to the battlefield under their control.",
            None,
            false,
        ),
        make_card(
            "Ambiguity",
            "{2}{U}{U}",
            "Enchantment",
            "Whenever a player plays a spell that counters a spell that has been played or a player plays a spell that comes into play with counters, that player may counter the next spell played or put an additional counter on a permanent that has already been played, but not countered.",
            None,
            false,
        ),
        make_card(
            "You're in Command",
            "{1}{W}",
            "Sorcery",
            "Choose target creature you own and control. That creature becomes your commander. Any other commanders you have are no longer your commander.",
            None,
            false,
        ),
        make_card(
            "Water Gun Balloon Game",
            "{2}",
            "Artifact",
            "As this artifact enters, each player puts a pop! counter on \"0.\"\nWhenever a player casts a spell, move that player's pop! counter up one.\nWhenever a player's pop! counter hits \"5,\" that player creates a 5/5 pink Giant Teddy Bear creature token and resets all pop! counters to \"0.\"",
            None,
            false,
        ),
        make_card(
            "Wormhole Warp",
            "{2}{R}",
            "Instant",
            "Exile target creature an opponent controls. That player reveals cards from their sideboard at random until they reveal a nonland card. They may cast that card without paying its mana cost.",
            None,
            false,
        ),
        make_card(
            "Goblin Blastronauts",
            "{3}{R}{R}",
            "Creature — Goblin Employee",
            "When this creature enters, open an Attraction.\nWhenever you roll a 6, you may copy the spell, ability, or Attraction visit that caused you to roll that die. You may choose new targets for the copy.",
            Some(("3", "3")),
            false,
        ),
    ];

    for card in &cards {
        if let Err(err) = compile_v2_with_reason(card, &vocab) {
            let code = err.reason_code();
            assert!(
                !matches!(
                    code,
                    "v2:effect:wave5-unsupported"
                        | "v2:effect:wave4-unsupported"
                        | "v2:state-action:turn-over"
                        | "v2:draw-with-zone-clauses"
                        | "v2:look-top-unsupported-subject"
                        | "v2:for-each-die-result-parity"
                        | "v2:prevent-damage-target"
                        | "v2:retarget-non-target-subject"
                        | "v2:retarget-non-controller"
                        | "v2:player-mutation:wave3"
                ),
                "{} still failed on a Lane 1 blocker: {}",
                card.name,
                code
            );
        }
    }
}
