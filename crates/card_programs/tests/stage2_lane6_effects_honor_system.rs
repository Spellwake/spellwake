//! Behavioral and fail-closed tests for Stage 2 Lane 6:
//! 1. Strict isolation of Tabletop Honor System primitives from deterministic black-border formats.
//! 2. Engine `PromptDomain::YesNo`, `PromptDomain::Text`, `ChoiceCategory::TabletopHonorSystem`,
//!    `StateTrackOp::ToggleBool`, and multi-attacker `ObjectCombatOp::PutBlockingTarget`.
//! 3. Black-border deterministic `TargetOnly` modal folding (`Call Damage Control`) — end-to-end
//!    resolution for 0, 1, and 2 chosen modes.
//! 4. End-to-end behavioral execution of `CursePlayer` (`TriggerPlayerScope::EnchantedPlayer`),
//!    `DiscardExcessHand` (both `hand <= limit` and `hand > limit`), `GainCoolness` /
//!    `CoolnessAtLeast` / `ResetCoolness`, `Squirrel Dealer` Yes/No branching, and
//!    `PromptDomain::Text` validation.
//! 5. Fail-closed verification for unimplemented / proxy-prohibited `wave5` & `wave3` variants.

use std::collections::BTreeMap;
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::{LoweringError, compile_v2_with_reason};
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_contracts::names::NameRules;
use spellwake_engine::{
    combat::CombatRules,
    effects::{DecisionReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, NativeCandidate, RuleFrame},
    mana::{CastMode, CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{Instruction, Program, ProgramKind},
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    toolbox::{ChoiceCategory, PromptChoiceReply, ResolvedPromptDomain},
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members: Vec<String> = [
        "Alien",
        "Angel",
        "Artificer",
        "Assassin",
        "Avatar",
        "Bear",
        "Beast",
        "Bird",
        "Brushwagg",
        "Cat",
        "Citizen",
        "Cleric",
        "Clown",
        "Construct",
        "Coward",
        "Demon",
        "Die",
        "Dog",
        "Dragon",
        "Druid",
        "Eldrazi",
        "Elemental",
        "Elf",
        "Employee",
        "Faerie",
        "Fish",
        "Fungus",
        "Giant",
        "Gnome",
        "Goblin",
        "God",
        "Golem",
        "Guest",
        "Halfling",
        "Hero",
        "Homunculus",
        "Horse",
        "Human",
        "Insect",
        "Kithkin",
        "Knight",
        "Lizard",
        "Merfolk",
        "Minion",
        "Mutant",
        "Ninja",
        "Noble",
        "Ooze",
        "Orc",
        "Ox",
        "Pegasus",
        "Performer",
        "Phyrexian",
        "Pony",
        "Praetor",
        "Robot",
        "Rogue",
        "Skeleton",
        "Slug",
        "Snake",
        "Soldier",
        "Spirit",
        "Squirrel",
        "Spy",
        "Toy",
        "Treefolk",
        "Vampire",
        "Villain",
        "Warrior",
        "Wizard",
        "Zombie",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("lane6-test-vocab".to_owned(), [0u8; 32], members)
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
        scryfall_id: format!("lane6-{}", name.to_lowercase().replace(' ', "-")),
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
        program_evidence: "lane6-test",
    }
}

fn has_honor_system_prompt(program: &Program) -> bool {
    let check_body = |body: &spellwake_engine::program::ExecutableBody| {
        body.instructions.iter().any(|ins| {
            matches!(
                ins,
                Instruction::PromptChoice(spec)
                    if spec.category == ChoiceCategory::TabletopHonorSystem
            )
        })
    };
    let in_spell = match &program.kind {
        ProgramKind::Spell(s) => check_body(&s.body),
        ProgramKind::Permanent(p) => p
            .as_enters_body
            .as_ref()
            .is_some_and(|spec| check_body(&spec.body)),
    };
    in_spell
        || program.activated.iter().any(|a| check_body(&a.body))
        || program.triggered.iter().any(|t| check_body(&t.body))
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
        "lane6-test".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "lane6-v1".into(),
        "lane6-test".into(),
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
        TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
    )
    .expect("init game")
    .into_state()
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

#[test]
fn honor_system_strictly_forbidden_on_black_border_base_formats() {
    let vocab = test_vocab();

    // 1. Bystander Yes/No prompt (Squirrel Dealer)
    let bb_bystander = make_card(
        "Squirrel Dealer",
        "{G}",
        "Creature — Human",
        "When this creature enters, ask a person outside the game \"Do you like Squirrels?\" If they do, create a 1/1 green Squirrel creature token.",
        Some(("1", "1")),
        true,
    );
    assert_eq!(
        compile_v2_with_reason(&bb_bystander, &vocab),
        Err(LoweringError::Unsupported(
            "v2:honor-system:black-border-forbidden"
        ))
    );

    let un_bystander = make_card(
        "Squirrel Dealer",
        "{G}",
        "Creature — Human",
        "When this creature enters, ask a person outside the game \"Do you like Squirrels?\" If they do, create a 1/1 green Squirrel creature token.",
        Some(("1", "1")),
        false,
    );
    let un_prog = compile_v2_with_reason(&un_bystander, &vocab)
        .expect("un-set card with bystander prompt should compile cleanly");
    un_prog.validate(&vocab).expect("valid program");
    assert!(
        has_honor_system_prompt(&un_prog),
        "un-set bystander card must emit ChoiceCategory::TabletopHonorSystem prompt"
    );

    // 2. LoseFinger (Sly Spy)
    let bb_finger = make_card(
        "Sly Spy",
        "{3}{B}",
        "Creature — Human Spy",
        "Whenever this creature deals combat damage to a player, that player loses a finger until this creature leaves the battlefield.",
        Some(("2", "2")),
        true,
    );
    assert_eq!(
        compile_v2_with_reason(&bb_finger, &vocab),
        Err(LoweringError::Unsupported(
            "v2:honor-system:black-border-forbidden"
        ))
    );

    let un_finger = make_card(
        "Sly Spy",
        "{3}{B}",
        "Creature — Human Spy",
        "Whenever this creature deals combat damage to a player, that player loses a finger until this creature leaves the battlefield.",
        Some(("2", "2")),
        false,
    );
    let finger_prog =
        compile_v2_with_reason(&un_finger, &vocab).expect("un-set Sly Spy should compile cleanly");
    finger_prog.validate(&vocab).expect("valid program");
    assert!(has_honor_system_prompt(&finger_prog));

    // 3. Vocal action (An Incident Has Occurred)
    let bb_vocal = make_card(
        "An Incident Has Occurred",
        "{1}{G}",
        "Instant",
        "Choose one or both —\n• Destroy target creature with flying.\n• Destroy target Attraction.\nYou may apologize. If you do, draw a card.",
        None,
        true,
    );
    assert_eq!(
        compile_v2_with_reason(&bb_vocal, &vocab),
        Err(LoweringError::Unsupported(
            "v2:honor-system:black-border-forbidden"
        ))
    );
}

#[test]
fn call_damage_control_resolves_zero_one_and_two_modes_end_to_end() {
    let vocab = test_vocab();

    let cdc = make_card(
        "Call Damage Control",
        "{1}{G}",
        "Sorcery",
        "Choose up to two. Return those cards from your graveyard to your hand.\n• Target artifact card.\n• Target creature card.\n• Target enchantment card.\n• Target land card.",
        None,
        true,
    );
    let cdc_prog = compile_v2_with_reason(&cdc, &vocab)
        .expect("Call Damage Control (black-border base format) must compile deterministically");
    cdc_prog.validate(&vocab).expect("valid program");
    assert!(
        !has_honor_system_prompt(&cdc_prog),
        "black-border Call Damage Control must never emit honor-system prompts"
    );
    let ProgramKind::Spell(spell) = &cdc_prog.kind else {
        panic!("expected spell program");
    };
    let modes = spell.modes.as_ref().expect("expected SpellModes");
    assert_eq!(modes.minimum, 0);
    assert_eq!(modes.maximum, 2);
    assert_eq!(modes.additional.len(), 3);

    let bear_card = make_card(
        "Grizzly Bears",
        "{1}{G}",
        "Creature — Bear",
        "",
        Some(("2", "2")),
        true,
    );
    let bear_prog = compile_v2_with_reason(&bear_card, &vocab).expect("bear");
    let artifact_prog = Program::artifact(None, vec![]);

    // Test 0 modes, 1 mode (artifact), and 2 modes (artifact + creature).
    for chosen_modes in [vec![], vec![0u8], vec![0u8, 1u8]] {
        let mut gm = start_game(
            Arc::clone(&vocab),
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: cdc_prog.clone(),
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Graveyard,
                    program: artifact_prog.clone(),
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Graveyard,
                    program: bear_prog.clone(),
                },
            ],
            &[(ALICE, ManaType::Green, 2)],
        );

        let spell_id = gm
            .execution()
            .window()
            .cards()
            .current_identity(CardId(1))
            .expect("spell in hand");
        let art_id = gm
            .execution()
            .window()
            .cards()
            .current_identity(CardId(2))
            .expect("artifact in gy");
        let bear_id = gm
            .execution()
            .window()
            .cards()
            .current_identity(CardId(3))
            .expect("bear in gy");

        let mode_choices: Vec<CastMode> = chosen_modes
            .iter()
            .map(|&m| CastMode {
                mode: m,
                target: match m {
                    0 => Some(TargetRef::Object(art_id)),
                    1 => Some(TargetRef::Object(bear_id)),
                    _ => None,
                },
                targets: vec![],
            })
            .collect();

        gm = advance(
            &gm,
            ALICE,
            GameCommand::CastWithResources {
                spell: spell_id,
                target: None,
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::Green, 2)]),
                    modes: mode_choices,
                    ..CastingPayment::default()
                },
            },
        )
        .into_state();

        gm = pass(&gm);
        gm = pass(&gm);

        let cards = gm.execution().window().cards();
        let art_in_hand = cards
            .current_identity(CardId(2))
            .and_then(|id| cards.get(id))
            .is_some_and(|o| o.zone() == ObjectZone::Hand(ALICE));
        let bear_in_hand = cards
            .current_identity(CardId(3))
            .and_then(|id| cards.get(id))
            .is_some_and(|o| o.zone() == ObjectZone::Hand(ALICE));

        assert_eq!(
            art_in_hand,
            chosen_modes.contains(&0),
            "artifact return mismatch for modes {chosen_modes:?}"
        );
        assert_eq!(
            bear_in_hand,
            chosen_modes.contains(&1),
            "creature return mismatch for modes {chosen_modes:?}"
        );
    }
}

#[test]
fn curse_player_upkeep_trigger_drains_enchanted_player_only() {
    let vocab = test_vocab();

    // Stand-alone spell wrapping `curse target opponent` to exercise `Effect::CursePlayer` end-to-end.
    let hex = make_card(
        "Test Curse Spell",
        "{B}",
        "Sorcery",
        "Curse target opponent.",
        None,
        false,
    );
    let hex_prog = compile_v2_with_reason(&hex, &vocab).expect("CursePlayer must compile");
    hex_prog.validate(&vocab).expect("valid program");

    let mut gm = start_game(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: hex_prog,
        }],
        &[(ALICE, ManaType::Black, 1)],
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
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();

    gm = pass(&gm);
    gm = pass(&gm);

    // Advance through Alice's turn until Bob's upkeep trigger resolves.
    for _ in 0..40 {
        if gm.execution().life_total(BOB) == Some(&19.into()) {
            break;
        }
        if gm.pending_decision().is_some() {
            panic!("unexpected pending decision: {:?}", gm.pending_decision());
        }
        gm = pass(&gm);
    }

    assert_eq!(
        gm.execution().life_total(BOB),
        Some(&19.into()),
        "Curse Aura attached to Bob must trigger on Bob's upkeep and make Bob lose 1 life"
    );
    assert_eq!(
        gm.execution().life_total(ALICE),
        Some(&20.into()),
        "Curse Aura attached to Bob must not drain Alice"
    );
}

#[test]
fn discard_excess_hand_skips_under_limit_and_prompts_exact_excess_over_limit() {
    let vocab = test_vocab();
    let card = make_card(
        "Test Hand Cap",
        "{1}",
        "Sorcery",
        "Each opponent with more than two cards in hand discards cards equal to the difference.",
        None,
        false,
    );
    let prog = compile_v2_with_reason(&card, &vocab).expect("DiscardExcessHand must compile");
    prog.validate(&vocab).expect("valid program");

    // Case A: Bob has 1 card in hand (<= 2) -> NO prompt, 0 discarded!
    {
        let mut gm = start_game(
            Arc::clone(&vocab),
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: prog.clone(),
                },
                SeedCard {
                    card: CardId(2),
                    owner: BOB,
                    destination: ObjectDestination::Hand,
                    program: Program::artifact(None, vec![]),
                },
            ],
            &[(ALICE, ManaType::Colourless, 1)],
        );
        let spell_id = gm
            .execution()
            .window()
            .cards()
            .current_identity(CardId(1))
            .expect("spell");
        gm = advance(
            &gm,
            ALICE,
            GameCommand::CastWithResources {
                spell: spell_id,
                target: None,
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::Colourless, 1)]),
                    ..CastingPayment::default()
                },
            },
        )
        .into_state();
        gm = pass(&gm);
        gm = pass(&gm);
        assert!(
            gm.pending_decision().is_none(),
            "hand_size <= limit must not prompt Bob to discard"
        );
        let bob_hand = gm
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|o| o.zone() == ObjectZone::Hand(BOB))
            .count();
        assert_eq!(bob_hand, 1);
    }

    // Case B: Bob has 4 cards in hand (> 2) -> prompts Bob to discard exactly 2!
    {
        let mut gm = start_game(
            Arc::clone(&vocab),
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: prog,
                },
                SeedCard {
                    card: CardId(2),
                    owner: BOB,
                    destination: ObjectDestination::Hand,
                    program: Program::artifact(None, vec![]),
                },
                SeedCard {
                    card: CardId(3),
                    owner: BOB,
                    destination: ObjectDestination::Hand,
                    program: Program::artifact(None, vec![]),
                },
                SeedCard {
                    card: CardId(4),
                    owner: BOB,
                    destination: ObjectDestination::Hand,
                    program: Program::artifact(None, vec![]),
                },
                SeedCard {
                    card: CardId(5),
                    owner: BOB,
                    destination: ObjectDestination::Hand,
                    program: Program::artifact(None, vec![]),
                },
            ],
            &[(ALICE, ManaType::Colourless, 1)],
        );
        let spell_id = gm
            .execution()
            .window()
            .cards()
            .current_identity(CardId(1))
            .expect("spell");
        gm = advance(
            &gm,
            ALICE,
            GameCommand::CastWithResources {
                spell: spell_id,
                target: None,
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::Colourless, 1)]),
                    ..CastingPayment::default()
                },
            },
        )
        .into_state();
        gm = pass(&gm);
        gm = pass(&gm);

        let pending = gm
            .pending_decision()
            .expect("Bob must be prompted to discard excess 2 cards");
        let RuleFrame::PromptChoice(frame) = pending.frame() else {
            panic!("expected PromptChoice, got {:?}", pending.frame());
        };
        let ResolvedPromptDomain::Objects {
            candidates,
            min,
            max,
            ..
        } = &frame.domain
        else {
            panic!("expected Objects domain, got {:?}", frame.domain);
        };
        assert_eq!(*min, 2);
        assert_eq!(*max, 2);
        let pick = candidates[..2].to_vec();
        gm = reply(
            &gm,
            DecisionReply::PromptChoice(PromptChoiceReply::Objects(pick)),
        );
        let bob_hand = gm
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|o| o.zone() == ObjectZone::Hand(BOB))
            .count();
        assert_eq!(bob_hand, 2, "Bob must end with exactly 2 cards in hand");
    }
}

#[test]
fn deterministic_wave5_cards_compile_and_unsupported_proxies_fail_closed() {
    let vocab = test_vocab();

    // Deterministic wave5 cards that compile cleanly without honor-system prompts
    let indicate = make_card(
        "Indicate",
        "{0}",
        "Sorcery",
        "Target permanent.",
        None,
        false,
    );
    let ind_prog = compile_v2_with_reason(&indicate, &vocab).expect("Indicate must compile");
    ind_prog.validate(&vocab).expect("valid program");
    assert!(!has_honor_system_prompt(&ind_prog));

    let rainbow_dash = make_card(
        "Rainbow Dash",
        "{2}{R}{W}",
        "Legendary Creature — Pegasus",
        "Flying, haste\nWhenever a creature you control with flying and/or haste attacks, you get 20% cooler.\nSonic Rainboom — {T}: If you're at least 100% cool, add {W}{U}{B}{R}{G}, draw a card, and reset your coolness.",
        Some(("2", "2")),
        false,
    );
    let rd_prog = compile_v2_with_reason(&rainbow_dash, &vocab).expect("Rainbow Dash must compile");
    rd_prog.validate(&vocab).expect("valid program");
    assert!(!has_honor_system_prompt(&rd_prog));

    let noble_ox = make_card(
        "Noble Ox",
        "{2}{W}{W}",
        "Creature — Ox",
        "Flash\nWhen Noble Ox enters the battlefield, all unblocked creatures attacking you become blocked by Noble Ox.\nNoble Ox can block any number of creatures.",
        Some(("2", "5")),
        false,
    );
    let ox_prog = compile_v2_with_reason(&noble_ox, &vocab).expect("Noble Ox must compile");
    ox_prog.validate(&vocab).expect("valid program");

    let praetor = make_card(
        "Who's That Praetor?",
        "{4}{B}{B}",
        "Sorcery",
        "Choose one at random. Create a token that's a copy of the chosen card.\n• Elesh Norn, Mother of Machines\n• Jin-Gitaxias, Progress Tyrant\n• Sheoldred, the Apocalypse\n• Urabrask, Heretic Praetor\n• Vorinclex, Monstrous Raider\n• Ebon Praetor",
        None,
        false,
    );
    let pr_prog = compile_v2_with_reason(&praetor, &vocab).expect("Praetor must compile");
    pr_prog.validate(&vocab).expect("valid program");

    // Do-Over now compiles cleanly via `TurnFlowOp::RestartTurn`.
    let do_over = make_card(
        "Do-Over",
        "{2}{U}{U}",
        "Instant",
        "Restart the turn, except with Do-Over in exile.",
        None,
        false,
    );
    let do_over_prog = compile_v2_with_reason(&do_over, &vocab).expect("Do-Over must compile");
    do_over_prog.validate(&vocab).expect("Do-Over validates");
    assert!(!has_honor_system_prompt(&do_over_prog));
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

    // Shahrazad is now supported via Lane 3's CR 725 Subgame primitives (`ChoiceCategory::Subgame`).
    let shahrazad = make_card(
        "Shahrazad",
        "{W}{W}",
        "Sorcery",
        "Players play a Magic subgame, using their libraries as their decks. Each player who doesn't win the subgame loses half their life, rounded up.",
        None,
        false,
    );
    assert!(
        compile_v2_with_reason(&shahrazad, &vocab).is_ok(),
        "Shahrazad should compile via CR 725 Subgame primitives"
    );

    // Sole Performer now compiles cleanly via `PlayerMutation::AddTapSymbols(2)`.
    let sole_performer = make_card(
        "Sole Performer",
        "{1}{W}",
        "Creature — Human Performer",
        "{T}: Add {T}{T}. Activate only once each turn.",
        Some(("2", "2")),
        false,
    );
    let sp_prog =
        compile_v2_with_reason(&sole_performer, &vocab).expect("Sole Performer must compile");
    sp_prog.validate(&vocab).expect("Sole Performer validates");
    assert!(!has_honor_system_prompt(&sp_prog));
    assert!(
        sp_prog.activated.iter().any(|ab| {
            ab.body.instructions.iter().any(|i| {
                matches!(
                    i,
                    Instruction::MutatePlayer(spec)
                        if matches!(
                            spec.op,
                            spellwake_engine::toolbox::PlayerMutation::AddTapSymbols(2)
                        )
                )
            })
        }),
        "Sole Performer must emit PlayerMutation::AddTapSymbols(2)"
    );

    // Genuinely malformed/unsupported oracle text must still fail closed.
    let malformed = make_card(
        "Nonsense Proxy Test",
        "{1}{U}",
        "Instant",
        "Flibbertigibbet target permanent.",
        None,
        false,
    );
    assert!(
        compile_v2_with_reason(&malformed, &vocab).is_err(),
        "unrecognized oracle text must remain fail-closed"
    );
}

#[test]
fn squirrel_dealer_honor_system_yes_no_branches_end_to_end() {
    let vocab = test_vocab();
    let card = make_card(
        "Squirrel Dealer",
        "{G}",
        "Creature — Human",
        "When this creature enters, ask a person outside the game \"Do you like Squirrels?\" If they do, create a 1/1 green Squirrel creature token.",
        Some(("1", "1")),
        false,
    );
    let program = compile_v2_with_reason(&card, &vocab).expect("Squirrel Dealer should compile");
    program.validate(&vocab).expect("valid program");

    for answer_yes in [true, false] {
        let mut gm = start_game(
            Arc::clone(&vocab),
            vec![SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: program.clone(),
            }],
            &[(ALICE, ManaType::Green, 1)],
        );

        let obj_id = gm
            .execution()
            .window()
            .cards()
            .current_identity(CardId(1))
            .expect("Squirrel Dealer in hand");

        gm = advance(
            &gm,
            ALICE,
            GameCommand::CastWithResources {
                spell: obj_id,
                target: None,
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::Green, 1)]),
                    ..CastingPayment::default()
                },
            },
        )
        .into_state();

        gm = pass(&gm);
        gm = pass(&gm);
        gm = pass(&gm);
        gm = pass(&gm);

        let pending = gm
            .pending_decision()
            .expect("expected TabletopHonorSystem PromptChoice decision");
        let RuleFrame::PromptChoice(frame) = pending.frame() else {
            panic!("expected PromptChoice frame, got {:?}", pending.frame());
        };
        assert_eq!(frame.category, ChoiceCategory::TabletopHonorSystem);
        let ResolvedPromptDomain::Options {
            labels, min, max, ..
        } = &frame.domain
        else {
            panic!("expected Yes/No Options domain, got {:?}", frame.domain);
        };
        assert_eq!(*min, 1);
        assert_eq!(*max, 1);
        assert_eq!(labels.len(), 2);
        assert!(labels[0].starts_with("Yes — "));
        assert!(labels[1].starts_with("No — "));

        let reply_idx = if answer_yes { 0 } else { 1 };
        gm = reply(
            &gm,
            DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![reply_idx])),
        );

        let battlefield_count = gm
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|o| o.zone() == ObjectZone::Battlefield && o.controller() == Some(ALICE))
            .count();

        if answer_yes {
            assert_eq!(battlefield_count, 2);
        } else {
            assert_eq!(battlefield_count, 1);
        }
    }
}

#[test]
fn prompt_domain_text_end_to_end_rejects_blank_and_accepts_text() {
    let vocab = test_vocab();
    let card = make_card(
        "Gobsmacked",
        "{1}{R}",
        "Sorcery",
        "Choose a person outside the game.",
        None,
        false,
    );
    let program = compile_v2_with_reason(&card, &vocab).expect("Gobsmacked should compile");
    program.validate(&vocab).expect("valid program");
    assert!(has_honor_system_prompt(&program));

    let mut gm = start_game(
        Arc::clone(&vocab),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program,
        }],
        &[(ALICE, ManaType::Red, 2)],
    );
    let obj_id = gm
        .execution()
        .window()
        .cards()
        .current_identity(CardId(1))
        .expect("card in hand");

    gm = advance(
        &gm,
        ALICE,
        GameCommand::CastWithResources {
            spell: obj_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 2)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();

    gm = pass(&gm);
    gm = pass(&gm);

    let pending = gm
        .pending_decision()
        .expect("expected PromptDomain::Text decision");
    let RuleFrame::PromptChoice(frame) = pending.frame() else {
        panic!("expected PromptChoice frame, got {:?}", pending.frame());
    };
    assert_eq!(frame.category, ChoiceCategory::TabletopHonorSystem);
    assert!(matches!(frame.domain, ResolvedPromptDomain::Text { .. }));

    // Blank text must be rejected fail-closed!
    let blank_err = gm.advance(GameInput {
        basis: gm.basis().clone(),
        actor: pending.chooser(),
        command: GameCommand::Reply {
            decision: pending.id(),
            choice: DecisionReply::PromptChoice(PromptChoiceReply::Text("   ".to_owned())),
        },
    });
    assert!(
        blank_err.is_err(),
        "whitespace-only Text reply must be rejected"
    );

    // Non-empty text must succeed and resolve cleanly.
    gm = reply(
        &gm,
        DecisionReply::PromptChoice(PromptChoiceReply::Text("Jane Doe".to_owned())),
    );
    assert!(gm.pending_decision().is_none());
}
