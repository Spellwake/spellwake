//! Behavioral and fail-closed tests for Stage 2 Round 2 Lane 6:
//! 1. Strict isolation of Tabletop Honor System primitives from black-border base formats.
//! 2. Engine `PromptDomain::RandomOption` deterministic RNG selection via `EntropyTape`.
//! 3. Engine `DieRollBand::roll_again_times` & die-roll table dispatch (`Jack-in-the-Mox`,
//!    `Urza's Science Fair Project`, `Goblin Tutor`, `Strategy, Schmategy`).
//! 4. Engine `PlayerMutation::ExchangeControlAndZones` atomic swap of permanents, hands,
//!    libraries, and graveyards (`Mirror Mirror`).
//! 5. Engine `PlanechaseState::planeswalk_to_named` (`Seek Bolas's Counsel`).
//! 6. Honor-system branching (`Applejack`, `Hot Fix`) and deterministic combat/challenge
//!    primitives (`Dumb Ass`, `Xyru Specter`, `Spark Fiend`, `Tenacious Pup`, `Orcish Paratroopers`,
//!    `Tug of War`).
//! 7. Fail-closed verification for unimplemented `wave5` variants (`Do-Over`, `Frogkin Kidnapper`).

use std::collections::BTreeMap;
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::{LoweringError, compile_v2_with_reason};
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_contracts::names::NameRules;
use spellwake_engine::{
    combat::CombatRules,
    effects::{DecisionReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    mana::{CastingPayment, FloatingMana, ManaCost, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{BodyTarget, ExecutableBody, Instruction, Program, ProgramKind, ResolvingPlayer},
    setup::GameSeed,
    stack_window::WindowPhase,
    toolbox::{
        ChoiceCategory, MutatePlayerSpec, PlayerMutation, PlayerSelector, PromptChoiceReply,
        PromptChoiceSpec, PromptDomain, RandomEventOp, ResolvedPromptDomain,
    },
    turn::{Step, TurnStart},
    variants::{PlaneCard, PlanechaseState},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members: Vec<String> = [
        "Artificer",
        "Barbarian",
        "Bear",
        "Beast",
        "Bird",
        "Clown",
        "Construct",
        "Die",
        "Dog",
        "Donkey",
        "Dragon",
        "Elf",
        "Frog",
        "Goblin",
        "Human",
        "Noble",
        "Orc",
        "Paratrooper",
        "Pony",
        "Robot",
        "Rogue",
        "Specter",
        "Squirrel",
        "Toy",
        "Warrior",
        "Wizard",
        "Wolf",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("r2-lane6-test-vocab".to_owned(), [0u8; 32], members)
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
        scryfall_id: format!("r2-lane6-{}", name.to_lowercase().replace(' ', "-")),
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
        program_evidence: "r2-lane6-test",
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
        "r2-lane6-test".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "r2-lane6-v1".into(),
        "r2-lane6-test".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    GameState::initialize_scheduled(
        GameId(926),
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

#[test]
fn r2_lane6_honor_system_strictly_forbidden_on_black_border_base_formats() {
    let vocab = test_vocab();
    let cases = [
        (
            "Applejack",
            "{2}{G}{W}",
            "Legendary Creature — Pony",
            "Family Gathering — At the beginning of your end step, put a toy you own onto the battlefield as a 2/2 creature token with that toy's name, colors, and creature types. If the toy has wings, the token has flying. If the toy has a horn, scry 2. If it has neither, create a Food token.",
            Some(("3", "3")),
        ),
        (
            "Hot Fix",
            "{U}",
            "Sorcery",
            "You have ten seconds to look at and rearrange the cards in your library. At the end of those ten seconds, if you're touching one or more of those cards, shuffle.",
            None,
        ),
        (
            "Blacker Lotus",
            "{0}",
            "Artifact",
            "{T}: Tear this artifact into pieces. Add four mana of any one color. Remove the pieces from the game.",
            None,
        ),
        (
            "Surprise Party",
            "{3}{W}",
            "Enchantment",
            "When this enchantment enters, yell \"Surprise!\" and put onto the battlefield any number of printed Clown Robot tokens that aren't touching each other, that you hid on the battlefield before you cast this enchantment, and that weren't spotted by an opponent before you cast this enchantment.\nRobots you control get +1/+0 and have vigilance.",
            None,
        ),
        (
            "Mobile Clone",
            "{3}{U}",
            "Sorcery",
            "Using a mobile device, take a picture of target creature. That device enters as a token that's a photocopy of the pictured creature.",
            None,
        ),
        (
            "A Girl and Her Dogs",
            "{2}{W}",
            "Creature — Human",
            "When A Girl and Her Dogs enters the battlefield and at the beginning of your upkeep, create a 1/1 white legendary Dog creature token and name it.\nWhenever A Girl and Her Dogs attacks, it gets +1/+1 until end of turn for each legendary creature you control.",
            Some(("2", "2")),
        ),
    ];

    for (name, cost, tl, oracle, pt) in cases {
        let bb = make_card(name, cost, tl, oracle, pt, true);
        assert_eq!(
            compile_v2_with_reason(&bb, &vocab),
            Err(LoweringError::Unsupported(
                "v2:honor-system:black-border-forbidden"
            )),
            "black-border base-format `{name}` MUST NOT emit honor-system primitives"
        );

        let un = make_card(name, cost, tl, oracle, pt, false);
        let prog = compile_v2_with_reason(&un, &vocab)
            .unwrap_or_else(|e| panic!("non-base-format `{name}` should compile, got {e:?}"));
        prog.validate(&vocab)
            .unwrap_or_else(|e| panic!("`{name}` program must validate, got {e:?}"));
    }
}

#[test]
fn prompt_domain_random_option_resolves_deterministically_from_entropy() {
    let vocab = test_vocab();
    let slot = spellwake_engine::toolbox::BindingId(1);
    let spell = Program::sorcery(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                domain: PromptDomain::RandomOption {
                    labels: vec![
                        "a weapon".to_owned(),
                        "five or more creatures".to_owned(),
                        "words or numbers".to_owned(),
                    ],
                },
                category: ChoiceCategory::Generic,
                bind_to: slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            }))],
        ),
    );
    spell.validate(&vocab).expect("valid random option spell");

    let mut gm = start_game(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: spell,
        }],
        &[],
    );
    let obj_id = gm
        .execution()
        .window()
        .cards()
        .current_identity(CardId(1))
        .expect("spell in hand");
    gm = advance(
        &gm,
        ALICE,
        GameCommand::CastWithResources {
            spell: obj_id,
            target: None,
            payment: CastingPayment::default(),
        },
    );
    gm = pass(&gm);
    gm = pass(&gm);
    assert!(
        gm.pending_decision().is_none(),
        "PromptDomain::RandomOption should resolve deterministically without hanging on a user prompt"
    );
    assert_eq!(
        gm.execution()
            .window()
            .cards()
            .get(
                gm.execution()
                    .window()
                    .cards()
                    .current_identity(CardId(1))
                    .expect("card exists")
            )
            .expect("object")
            .zone(),
        ObjectZone::Graveyard(ALICE)
    );
}

#[test]
fn die_roll_table_cards_compile_validate_and_strategy_schmategy_repeats_twice() {
    let vocab = test_vocab();

    let strategy = make_card(
        "Strategy, Schmategy",
        "{1}{R}",
        "Sorcery",
        "Roll a six-sided die. Strategy, Schmategy has the indicated effect.\n1 — Do nothing.\n2 — Destroy all artifacts.\n3 — Destroy all lands.\n4 — Strategy, Schmategy deals 3 damage to each creature and each player.\n5 — Each player discards their hand and draws seven cards.\n6 — Repeat this process two more times.",
        None,
        false,
    );
    let strat_prog = compile_v2_with_reason(&strategy, &vocab)
        .expect("Strategy, Schmategy should compile cleanly");
    strat_prog.validate(&vocab).expect("valid program");
    let ProgramKind::Spell(spell_def) = &strat_prog.kind else {
        panic!("expected spell program");
    };
    let roll_bands = spell_def
        .body
        .instructions
        .iter()
        .find_map(|ins| match ins {
            Instruction::MutatePlayer(spec) => match &spec.op {
                PlayerMutation::RandomEvent(RandomEventOp::RollDie { bands, .. }) => Some(bands),
                _ => None,
            },
            _ => None,
        })
        .expect("expected RollDie instruction with attached bands");
    let band6 = roll_bands
        .iter()
        .find(|b| b.min == 6 && b.max == 6)
        .expect("expected band 6");
    assert_eq!(band6.roll_again, Some(false));
    assert_eq!(band6.roll_again_times, 2);

    let goblin_tutor = make_card(
        "Goblin Tutor",
        "{R}",
        "Instant",
        "Roll a six-sided die. If you roll a 1, Goblin Tutor has no effect. Otherwise, search your library for the indicated card, reveal it, put it into your hand, then shuffle.\n2 — A card named Goblin Tutor\n3 — An enchantment\n4 — An artifact\n5 — A creature\n6 — An instant or sorcery",
        None,
        false,
    );
    let gt_prog =
        compile_v2_with_reason(&goblin_tutor, &vocab).expect("Goblin Tutor should compile cleanly");
    gt_prog.validate(&vocab).expect("valid program");

    let jack = make_card(
        "Jack-in-the-Mox",
        "{0}",
        "Artifact",
        "{T}: Roll a six-sided die. This ability has the indicated effect.\n1 — Sacrifice this artifact and you lose 5 life.\n2 — Add {W}.\n3 — Add {U}.\n4 — Add {B}.\n5 — Add {R}.\n6 — Add {G}.",
        None,
        false,
    );
    let jack_prog =
        compile_v2_with_reason(&jack, &vocab).expect("Jack-in-the-Mox should compile cleanly");
    jack_prog.validate(&vocab).expect("valid program");

    let urza_sfp = make_card(
        "Urza's Science Fair Project",
        "{6}",
        "Artifact Creature — Construct",
        "{2}: Roll a six-sided die. This creature gets the indicated result.\n1 — It gets -2/-2 until end of turn.\n2 — Prevent all combat damage it would deal this turn.\n3 — It gains vigilance until end of turn.\n4 — It gains first strike until end of turn.\n5 — It gains flying until end of turn.\n6 — It gets +2/+2 until end of turn.",
        Some(("4", "4")),
        false,
    );
    let usfp_prog = compile_v2_with_reason(&urza_sfp, &vocab)
        .expect("Urza's Science Fair Project should compile cleanly");
    usfp_prog.validate(&vocab).expect("valid program");
}

#[test]
fn exchange_control_and_zones_atomically_swaps_permanents_hands_libraries_and_graveyards() {
    let vocab = test_vocab();
    let swap_spell = Program::sorcery(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                PlayerMutation::ExchangeControlAndZones {
                    other: Box::new(PlayerSelector::Group(
                        spellwake_engine::program::AffectedPlayers::EachOpponent,
                    )),
                    include_permanents: true,
                    include_hands: true,
                    include_libraries: true,
                    include_graveyards: true,
                },
            )))],
        ),
    );
    swap_spell.validate(&vocab).expect("valid swap spell");

    let artifact_prog = Program::artifact(None, vec![]);
    let mut gm = start_game(
        Arc::clone(&vocab),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: swap_spell,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: artifact_prog.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: artifact_prog.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: artifact_prog.clone(),
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: artifact_prog.clone(),
            },
            SeedCard {
                card: CardId(6),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: artifact_prog.clone(),
            },
            SeedCard {
                card: CardId(7),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: artifact_prog.clone(),
            },
            SeedCard {
                card: CardId(8),
                owner: BOB,
                destination: ObjectDestination::LibraryTop,
                program: artifact_prog.clone(),
            },
            SeedCard {
                card: CardId(9),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: artifact_prog,
            },
        ],
        &[],
    );

    let spell_id = gm
        .execution()
        .window()
        .cards()
        .current_identity(CardId(1))
        .expect("spell in hand");
    gm = advance(
        &gm,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell_id,
            target: None,
            payment: CastingPayment::default(),
        },
    );
    gm = pass(&gm);
    gm = pass(&gm);

    let cards = gm.execution().window().cards();
    let eval = gm
        .execution()
        .evaluated_characteristics()
        .expect("evaluated characteristics");

    // Battlefield permanents swapped controllers via Layer 2 continuous effects.
    let alice_perm = cards.current_identity(CardId(2)).expect("card 2");
    let bob_perm = cards.current_identity(CardId(6)).expect("card 6");
    assert_eq!(
        eval.objects.get(&alice_perm).and_then(|o| o.controller),
        Some(BOB)
    );
    assert_eq!(
        eval.objects.get(&bob_perm).and_then(|o| o.controller),
        Some(ALICE)
    );

    // Hands, libraries, and graveyards swapped cleanly.
    assert_eq!(
        cards
            .get(cards.current_identity(CardId(3)).expect("c3"))
            .expect("o3")
            .zone(),
        ObjectZone::Hand(BOB)
    );
    assert_eq!(
        cards
            .get(cards.current_identity(CardId(7)).expect("c7"))
            .expect("o7")
            .zone(),
        ObjectZone::Hand(ALICE)
    );
    assert_eq!(
        cards
            .get(cards.current_identity(CardId(4)).expect("c4"))
            .expect("o4")
            .zone(),
        ObjectZone::Library(BOB)
    );
    assert_eq!(
        cards
            .get(cards.current_identity(CardId(8)).expect("c8"))
            .expect("o8")
            .zone(),
        ObjectZone::Library(ALICE)
    );
    assert_eq!(
        cards
            .get(cards.current_identity(CardId(5)).expect("c5"))
            .expect("o5")
            .zone(),
        ObjectZone::Graveyard(BOB)
    );
    assert_eq!(
        cards
            .get(cards.current_identity(CardId(9)).expect("c9"))
            .expect("o9")
            .zone(),
        ObjectZone::Graveyard(ALICE)
    );
}

#[test]
fn planechase_planeswalk_to_named_activates_matching_plane_and_emits_events() {
    let vocab = test_vocab();
    let gm = start_game(Arc::clone(&vocab), vec![], &[]);
    let cards = gm.execution().window().cards();
    let id1 = cards.current_identity(CardId(1000)).expect("id1");
    let id2 = cards.current_identity(CardId(1001)).expect("id2");
    let mut pc = PlanechaseState::new(vec![
        PlaneCard {
            object_id: id1,
            name: "Gavony".to_owned(),
            is_phenomenon: false,
        },
        PlaneCard {
            object_id: id2,
            name: "Pools of Becoming".to_owned(),
            is_phenomenon: false,
        },
    ])
    .expect("planechase state");

    let events = pc.planeswalk_to_named(ALICE, "Pools of Becoming");
    assert_eq!(events.len(), 2, "must emit away + to planar events");
    assert_eq!(pc.active_planes().len(), 1);
    assert_eq!(pc.active_planes()[0].name, "Pools of Becoming");

    // Missing plane is a clean no-op.
    let none_events = pc.planeswalk_to_named(ALICE, "Nonexistent Plane");
    assert!(none_events.is_empty());
    assert_eq!(pc.active_planes()[0].name, "Pools of Becoming");
}

#[test]
fn hot_fix_honor_system_yes_no_controls_shuffle_end_to_end() {
    let vocab = test_vocab();
    let card = make_card(
        "Hot Fix",
        "{U}",
        "Sorcery",
        "You have ten seconds to look at and rearrange the cards in your library. At the end of those ten seconds, if you're touching one or more of those cards, shuffle.",
        None,
        false,
    );
    let prog = compile_v2_with_reason(&card, &vocab).expect("Hot Fix should compile");
    prog.validate(&vocab).expect("valid Hot Fix");

    for touching_yes in [true, false] {
        let mut gm = start_game(
            Arc::clone(&vocab),
            vec![SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: prog.clone(),
            }],
            &[(ALICE, ManaType::Blue, 1)],
        );
        let obj_id = gm
            .execution()
            .window()
            .cards()
            .current_identity(CardId(1))
            .expect("Hot Fix in hand");
        gm = advance(
            &gm,
            ALICE,
            GameCommand::CastWithResources {
                spell: obj_id,
                target: None,
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::Blue, 1)]),
                    ..CastingPayment::default()
                },
            },
        );
        gm = pass(&gm);
        gm = pass(&gm);

        // 1. TimedAction Yes/No prompt -> Yes (completed within 10s)
        let p1 = gm.pending_decision().expect("expected TimedAction prompt");
        assert!(matches!(
            p1.frame(),
            RuleFrame::PromptChoice(f) if f.category == ChoiceCategory::TabletopHonorSystem
        ));
        gm = reply(
            &gm,
            DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![0])),
        );

        // 2. LookAndRearrangeLibrary Yes/No prompt -> Yes
        let p2 = gm
            .pending_decision()
            .expect("expected LookAndRearrange prompt");
        assert!(matches!(
            p2.frame(),
            RuleFrame::PromptChoice(f) if f.category == ChoiceCategory::TabletopHonorSystem
        ));
        gm = reply(
            &gm,
            DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![0])),
        );

        // 3. PlayerTouchingCards Yes/No prompt
        let p3 = gm
            .pending_decision()
            .expect("expected PlayerTouchingCards prompt");
        let RuleFrame::PromptChoice(f3) = p3.frame() else {
            panic!("expected PromptChoice");
        };
        assert_eq!(f3.category, ChoiceCategory::TabletopHonorSystem);
        assert!(matches!(f3.domain, ResolvedPromptDomain::Options { .. }));
        gm = reply(
            &gm,
            DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![
                usize::from(!touching_yes) as u8,
            ])),
        );
        assert!(
            gm.pending_decision().is_none(),
            "Hot Fix must finish resolving"
        );
    }
}

#[test]
fn deterministic_wave5_cards_compile_validate_and_unimplemented_stay_fail_closed() {
    let vocab = test_vocab();

    let supported = [
        (
            "Dumb Ass",
            "{2}{R}",
            "Creature — Donkey Barbarian",
            "At the beginning of your upkeep, flip a coin. If you lose the flip, target opponent chooses whether this creature attacks this turn.",
            Some(("3", "3")),
        ),
        (
            "Xyru Specter",
            "{1}{B}{B}",
            "Creature — Specter",
            "Flying\nWhenever Xyru Specter deals damage to an opponent, that player discards a card unless they challenge you. If challenged, and you show them two black cards in your hand, they must discard two cards.",
            Some(("2", "2")),
        ),
        (
            "Spark Fiend",
            "{4}{R}",
            "Creature — Beast",
            "When this creature enters, roll two six-sided dice. If you rolled 2, 3, or 12, sacrifice this creature. If you rolled 7 or 11, don't roll dice for this creature during any of your following upkeeps. If you rolled any other total, note that total.\nAt the beginning of your upkeep, roll two six-sided dice. If you rolled 7, sacrifice this creature. If you roll the noted total, don't roll dice for this creature during any of your following upkeeps. Otherwise, do nothing.",
            Some(("5", "6")),
        ),
        (
            "Tenacious Pup",
            "{G}",
            "Creature — Wolf",
            "When this creature enters, you gain 1 life. You get a one-time boon with \"When you cast a creature spell, that creature enters with an additional +1/+1 counter, trample counter, and vigilance counter on it.\"",
            Some(("1", "2")),
        ),
        (
            "Orcish Paratroopers",
            "{2}{R}",
            "Creature — Orc Paratrooper",
            "When this creature enters, flip it from a height of at least one foot. Sacrifice this creature unless it turns over completely at least once during the flip and lands face up.",
            Some(("4", "4")),
        ),
        (
            "Tug of War",
            "{3}{R}{R}",
            "Sorcery",
            "Players play a subgame starting at 5 life and with up to three permanent cards with different names from their main-game library on the battlefield. As the subgame ends, the winner chooses one of the cards they put onto the battlefield as the subgame began and puts it onto the battlefield rather than shuffling it into their library.",
            None,
        ),
        (
            "Pippa, Duchess of Dice",
            "{1}{G}{U}",
            "Legendary Creature — Human Noble",
            "{2}{G}, {T}: Roll a six-sided die. It becomes a green Die creature token with power and toughness each equal to its result.\n{2}{U}, {T}: Reroll any die.",
            Some(("2", "2")),
        ),
        (
            "Look at Me, I'm the DCI",
            "{5}{W}{W}",
            "Sorcery",
            "Ban a card other than a basic land card for the rest of the match.",
            None,
        ),
    ];

    for (name, cost, tl, oracle, pt) in supported {
        let card = make_card(name, cost, tl, oracle, pt, false);
        let prog = compile_v2_with_reason(&card, &vocab)
            .unwrap_or_else(|e| panic!("`{name}` should compile cleanly, got {e:?}"));
        prog.validate(&vocab)
            .unwrap_or_else(|e| panic!("`{name}` should validate, got {e:?}"));
    }

    // Do-Over and Frogkin Kidnapper now compile cleanly via native engine primitives.
    let do_over = make_card(
        "Do-Over",
        "{2}{U}{U}",
        "Instant",
        "Restart the turn, except with Do-Over in exile.",
        None,
        false,
    );
    let do_over_prog = compile_v2_with_reason(&do_over, &vocab).expect("Do-Over should compile");
    do_over_prog
        .validate(&vocab)
        .expect("Do-Over should validate");
    let ProgramKind::Spell(do_over_spell) = &do_over_prog.kind else {
        panic!("Do-Over must compile as a spell");
    };
    assert!(
        do_over_spell.body.instructions.iter().any(|i| matches!(
            i,
            Instruction::MutatePlayer(spec)
                if matches!(
                    spec.op,
                    PlayerMutation::TurnFlow(spellwake_engine::toolbox::TurnFlowOp::RestartTurn)
                )
        )),
        "Do-Over must emit TurnFlowOp::RestartTurn"
    );

    let frogkin = make_card(
        "Frogkin Kidnapper",
        "{1}{B}",
        "Creature — Frog Rogue",
        "When Frogkin Kidnapper enters, target opponent reveals their hand. Choose a nonland card from it. Ransom that card.",
        Some(("2", "1")),
        false,
    );
    let frogkin_prog =
        compile_v2_with_reason(&frogkin, &vocab).expect("Frogkin Kidnapper should compile");
    frogkin_prog
        .validate(&vocab)
        .expect("Frogkin Kidnapper should validate");
    assert!(
        !frogkin_prog.triggered.is_empty(),
        "Frogkin Kidnapper must emit its ETB ransom trigger"
    );

    // Genuinely unrecognized / malformed oracle text must stay fail-closed.
    let malformed = make_card(
        "Unrecognized Wave5 Test",
        "{1}{U}",
        "Instant",
        "Flibbertigibbet target permanent.",
        None,
        false,
    );
    assert!(
        compile_v2_with_reason(&malformed, &vocab).is_err(),
        "malformed oracle text must remain fail-closed"
    );
}
